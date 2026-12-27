//! niri's event stream (its IPC socket), read on a thread of its own; the state it describes.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::Value;

pub type Event = Value;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Workspace {
    pub id: u64,
    pub idx: u64,
    pub output: Option<String>,
    pub active: bool,
    pub focused: bool,
    pub has_windows: bool,
}

#[derive(Default)]
pub struct State {
    /// the windows met so far, and those that just opened with the app they are (apprules.rs), once
    /// the first list has come
    pub met: std::collections::HashSet<u64>, pub fresh: Vec<(u64, String)>, pub primed: bool,
    pub workspaces: Vec<Workspace>,
    /// window id -> (title, its workspace, its app id)
    windows: HashMap<u64, (String, Option<u64>, String)>,
    /// windows asking for you (the compositor's "urgent")
    asking: std::collections::HashSet<u64>,
    pub focused: Option<u64>,
    /// Hyprland: each window's place in its focus history (0: the one focused)
    hist: HashMap<u64, i64>,
    /// the keyboard layouts' names, the one in use
    pub layouts: Vec<String>,
    pub layout_idx: usize,
    /// each window's tile on its workspace's view (x, y, w, h), and whether it floats
    tiles: HashMap<u64, (Option<[f64; 4]>, bool)>,
    /// each window's tile size, also when niri gives no place for it (a fullscreen window has none)
    sizes: HashMap<u64, [f64; 2]>,
}

fn tile_size(l: &Value) -> Option<[f64; 2]> { l["tile_size"].as_array().and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])) }

fn tile_of(w: &Value) -> (Option<[f64; 4]>, bool) {
    let l = &w["layout"];
    let pos = l["tile_pos_in_workspace_view"].as_array().and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?]));
    let size = l["tile_size"].as_array().and_then(|p| Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])).unwrap_or([0.0, 0.0]);
    (pos.map(|p| [p[0], p[1], size[0], size[1]]), w["is_floating"].as_bool() == Some(true))
}

impl State {
    pub fn apply(&mut self, v: Value) {
        let Some((kind, body)) = v.as_object().and_then(|o| o.iter().next()) else { return };
        match kind.as_str() {
            "WorkspacesChanged" => {
                self.workspaces = body["workspaces"].as_array().map(|a| a.iter().map(|w| Workspace {
                    id: w["id"].as_u64().unwrap_or(0),
                    idx: w["idx"].as_u64().unwrap_or(0),
                    output: w["output"].as_str().map(String::from),
                    active: w["is_active"].as_bool().unwrap_or(false),
                    focused: w["is_focused"].as_bool().unwrap_or(false),
                    has_windows: false,
                }).collect()).unwrap_or_default();
                self.workspaces.sort_by_key(|w| (w.output.clone(), w.idx));
            }
            "WorkspaceActivated" => {
                let id = body["id"].as_u64().unwrap_or(0);
                let focused = body["focused"].as_bool().unwrap_or(false);
                let out = self.workspaces.iter().find(|w| w.id == id).and_then(|w| w.output.clone());
                for w in &mut self.workspaces {
                    if w.output == out { w.active = w.id == id; }
                    if focused { w.focused = w.id == id; }
                }
            }
            "WindowsChanged" => {
                // (those there when the shell starts aren't new)
                if !std::mem::replace(&mut self.primed, true) { for w in body["windows"].as_array().into_iter().flatten() { if let Some(id) = w["id"].as_u64() { self.met.insert(id); } } }
                self.windows.clear();
                self.asking.clear();
                self.tiles.clear();
                self.sizes.clear();
                for w in body["windows"].as_array().into_iter().flatten() { self.window(w); }
            }
            "WindowOpenedOrChanged" => self.window(&body["window"]),
            "WindowClosed" => { if let Some(id) = body["id"].as_u64() { self.windows.remove(&id); self.asking.remove(&id); self.tiles.remove(&id); self.sizes.remove(&id); } }
            "WindowLayoutsChanged" => {
                for c in body["changes"].as_array().into_iter().flatten() {
                    let (Some(id), Some(l)) = (c.get(0).and_then(|v| v.as_u64()), c.get(1)) else { continue };
                    let floating = self.tiles.get(&id).is_some_and(|t| t.1);
                    let (tile, _) = tile_of(&serde_json::json!({ "layout": l }));
                    self.tiles.insert(id, (tile, floating));
                    if let Some(sz) = tile_size(l) { self.sizes.insert(id, sz); }
                }
                return;
            }
            // (said on its own, with no word of the window's other things)
            "WindowUrgencyChanged" => { if let Some(id) = body["id"].as_u64() { if body["urgent"].as_bool() == Some(true) { self.asking.insert(id); } else { self.asking.remove(&id); } } }
            "WindowFocusChanged" => self.focused = body["id"].as_u64(),
            "KeyboardLayoutsChanged" => {
                let k = &body["keyboard_layouts"];
                self.layouts = k["names"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
                self.layout_idx = k["current_idx"].as_u64().unwrap_or(0) as usize;
                return;
            }
            "KeyboardLayoutSwitched" => { self.layout_idx = body["idx"].as_u64().unwrap_or(0) as usize; return; }
            _ => return,
        }
        // (a workspace with a window on it shows brighter)
        for w in &mut self.workspaces { w.has_windows = self.windows.values().any(|(_, ws, _)| *ws == Some(w.id)); }
    }

    fn window(&mut self, w: &Value) {
        let Some(id) = w["id"].as_u64() else { return };
        if helper_window(w["app_id"].as_str().unwrap_or("")) { stop_video_bridge(); self.windows.remove(&id); self.tiles.remove(&id); self.sizes.remove(&id); return; }
        self.windows.insert(id, (w["title"].as_str().unwrap_or("").to_string(), w["workspace_id"].as_u64(), w["app_id"].as_str().unwrap_or("").to_string()));
        // (new, once it says which app it is)
        let app = w["app_id"].as_str().unwrap_or("");
        if self.primed && !app.is_empty() && self.met.insert(id) { self.fresh.push((id, app.to_string())); }
        if w["is_urgent"].as_bool() == Some(true) { self.asking.insert(id); } else { self.asking.remove(&id); }
        self.tiles.insert(id, tile_of(w));
        if let Some(sz) = tile_size(&w["layout"]) { self.sizes.insert(id, sz); }
        if let Some(h) = w["focus_history"].as_i64() { self.hist.insert(id, h); }
        if w["is_focused"].as_bool() == Some(true) { self.focused = Some(id); }
    }

    /// the windows to frame on `output`'s active workspace: id, box (logical, on the screen), focused;
    /// back to front (the tiled ones, then the floating, the focused one last)
    pub fn frames_on(&self, output: &str) -> Vec<(u64, [f64; 4], bool)> {
        let Some(ws) = self.workspaces.iter().find(|w| w.output.as_deref() == Some(output) && w.active) else { return Vec::new() };
        let mut l: Vec<(u64, [f64; 4], bool, bool, i64)> = self.windows.iter().filter(|(_, win)| win.1 == Some(ws.id)).filter_map(|(id, _)| {
            let (Some(r), fl) = *self.tiles.get(id)? else { return None };
            (r[2] > 4.0 && r[3] > 4.0).then(|| (*id, r, self.focused == Some(*id), fl, self.hist.get(id).copied().unwrap_or(0)))
        }).collect();
        l.sort_by_key(|w| (w.2, w.3, -w.4, w.0));
        l.into_iter().map(|w| (w.0, w.1, w.2)).collect()
    }

    /// a window over this box (logical, on `output`'s active workspace), as the shell's
    /// Niri.overlaps: within 4 px; a tiled window with no place known counts
    pub fn overlaps(&self, output: &str, x: f64, y: f64, w: f64, h: f64) -> bool {
        let Some(ws) = self.workspaces.iter().find(|z| z.output.as_deref() == Some(output) && z.active) else { return false };
        let t = 4.0;
        self.windows.iter().filter(|(_, win)| win.1 == Some(ws.id)).any(|(id, _)| match self.tiles.get(id) {
            Some((Some([px, py, sw, sh]), _)) => *px < x + w + t && px + sw > x - t && *py < y + h + t && py + sh > y - t,
            Some((None, floating)) => !floating,
            None => true,
        })
    }

    /// a window wholly over this box (logical, on `output`'s active workspace), with room to spare
    /// (48 px each side: where a tile sits is known only about so well): what's in the box can't be seen
    /// (`tiled_only`: floating windows don't count. Hyprland says nothing while one is dragged, so
    /// where it was last told of is no proof it's still there; tiled ones move only with an event)
    pub fn hides(&self, output: &str, x: f64, y: f64, w: f64, h: f64, tiled_only: bool) -> bool {
        let Some(ws) = self.workspaces.iter().find(|z| z.output.as_deref() == Some(output) && z.active) else { return false };
        // (a little in from its edges: what a rounded window corner leaves uncovered)
        let t = 24.0;
        self.windows.iter().filter(|(_, win)| win.1 == Some(ws.id)).any(|(id, _)| match self.tiles.get(id) {
            Some((Some([px, py, sw, sh]), floating)) if !(tiled_only && *floating) => px + t <= x && py + t <= y && px + sw - t >= x + w && py + sh - t >= y + h,
            _ => false,
        })
    }

    /// a window as big as the whole screen (w × h) on `output`'s workspace now: fullscreen there
    pub fn covers(&self, output: &str, w: f64, h: f64) -> bool {
        let Some(ws) = self.workspaces.iter().find(|z| z.output.as_deref() == Some(output) && z.active) else { return false };
        // (niri gives a fullscreen window no place, only its size: tiled and the screen's size is enough)
        self.windows.iter().filter(|(_, win)| win.1 == Some(ws.id)).any(|(id, _)| match (self.tiles.get(id), self.sizes.get(id)) {
            (Some((Some([x, y, tw, th]), _)), _) => *x <= 1.0 && *y <= 1.0 && *tw >= w - 1.0 && *th >= h - 1.0,
            (Some((None, false)), Some([tw, th])) => *tw >= w - 1.0 && *th >= h - 1.0,
            _ => false,
        })
    }

    /// a window on the screen's shown workspace
    pub fn has_windows(&self, output: &str) -> bool {
        let Some(ws) = self.workspaces.iter().find(|z| z.output.as_deref() == Some(output) && z.active) else { return false };
        self.windows.values().any(|win| win.1 == Some(ws.id))
    }

    /// a window there filling most of the screen (maximised, or full screen)
    pub fn covers_most(&self, output: &str, w: f64, h: f64) -> bool {
        if self.covers(output, w, h) { return true; }
        let Some(ws) = self.workspaces.iter().find(|z| z.output.as_deref() == Some(output) && z.active) else { return false };
        self.windows.iter().filter(|(_, win)| win.1 == Some(ws.id)).any(|(id, _)| {
            let size = match (self.tiles.get(id), self.sizes.get(id)) { (Some((Some([_, _, tw, th]), _)), _) => Some((*tw, *th)), (_, Some([tw, th])) => Some((*tw, *th)), _ => None };
            size.is_some_and(|(tw, th)| tw >= w * 0.85 && th >= h * 0.8)
        })
    }

    /// every window: the workspace it's on and its app
    pub fn window_apps(&self) -> Vec<(Option<u64>, String)> { self.windows.values().map(|w| (w.1, w.2.clone())).collect() }

    pub fn debug_tiles(&self) -> String { format!("{:?} ws {:?}", self.tiles, self.windows.values().map(|w| w.1).collect::<Vec<_>>()) }

    pub fn layout(&self) -> String { self.layouts.get(self.layout_idx).cloned().unwrap_or_default() }

    /// the windows on workspaces (id, app, title), and their place in the focus history
    pub fn window_list(&self) -> Vec<(u64, String, String, i64)> {
        self.windows.iter().filter(|(_, w)| w.1.is_some()).map(|(id, w)| (*id, w.2.clone(), w.0.clone(), self.hist.get(id).copied().unwrap_or(1_000_000))).collect()
    }
    /// the number of the workspace a window's on
    pub fn workspace_of(&self, id: u64) -> Option<u64> { let ws = self.windows.get(&id)?.1?; self.workspaces.iter().find(|w| w.id == ws).map(|w| w.idx) }
    /// the screen a window's on
    pub fn output_of(&self, id: u64) -> Option<String> { let ws = self.windows.get(&id)?.1?; self.workspaces.iter().find(|w| w.id == ws).and_then(|w| w.output.clone()) }
    pub fn focused_id(&self) -> Option<u64> { self.focused }
    pub fn window_count(&self) -> usize { self.windows.len() }
    pub fn has_window(&self, id: u64) -> bool { self.windows.contains_key(&id) }

    pub fn focused_title(&self) -> String {
        self.focused.and_then(|id| self.windows.get(&id)).map(|(t, _, _)| t.clone()).unwrap_or_default()
    }

    /// the open windows' app ids (each once), and the focused window's
    pub fn apps(&self) -> (Vec<String>, Option<String>) {
        let mut ids: Vec<(u64, String)> = self.windows.iter().map(|(id, w)| (*id, w.2.clone())).filter(|(_, a)| !a.is_empty()).collect();
        ids.sort();
        let mut out: Vec<String> = Vec::new();
        for (_, a) in ids { if !out.contains(&a) { out.push(a); } }
        (out, self.focused.and_then(|id| self.windows.get(&id)).map(|w| w.2.clone()))
    }

    /// the apps with a window asking for you (each once)
    pub fn asking_apps(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in &self.asking { if let Some(w) = self.windows.get(id) { if !w.2.is_empty() && !out.contains(&w.2) { out.push(w.2.clone()); } } }
        out
    }

    /// what the windows there are now call themselves (their app ids)
    pub fn app_ids(&self) -> Vec<String> { self.windows.values().map(|w| w.2.clone()).filter(|a| !a.is_empty()).collect() }

    /// every window of an app (the dock's name for it, or a window's own app id)
    pub fn windows_of(&self, app: &str) -> Vec<u64> {
        let mut ids: Vec<u64> = self.windows.iter().filter(|(_, w)| crate::appmatch::same(&w.2, app)).map(|(id, _)| *id).collect();
        ids.sort();
        ids
    }
    /// a window of this app (to go to it)
    pub fn window_of(&self, app: &str) -> Option<u64> {
        let ids = self.windows_of(app);
        // (the focused one's next, else the first)
        match self.focused.and_then(|f| ids.iter().position(|i| *i == f)) { Some(p) => ids.get(p + 1).or(ids.first()).copied(), None => ids.first().copied() }
    }
}

fn connect() -> Option<UnixStream> {
    UnixStream::connect(std::env::var_os("NIRI_SOCKET")?).ok()
}

/// niri's events into `tx`, for good (connected again if niri goes away and comes back)
pub fn listen(tx: Sender<Event>) {
    std::thread::spawn(move || loop {
        if let Some(mut s) = connect() {
            if s.write_all(b"\"EventStream\"\n").is_ok() {
                for line in BufReader::new(s).lines() {
                    let Ok(line) = line else { break };
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        if v.get("Ok").is_some() { continue; }
                        if tx.send(v).is_err() { return; }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    });
}

/// a window sent to the workspace of this number on its screen, the desktop with it or not
pub fn to_workspace(window: u64, n: u32, follow: bool) {
    if let Some(mut s) = connect() {
        let _ = s.write_all(format!("{}\n", serde_json::json!({ "Action": { "MoveWindowToWorkspace": { "window_id": window, "reference": { "Index": n }, "focus": follow } } })).as_bytes());
    }
}

pub fn focus_workspace(id: u64) {
    if let Some(mut s) = connect() {
        let _ = s.write_all(format!("{{\"Action\":{{\"FocusWorkspace\":{{\"reference\":{{\"Id\":{id}}}}}}}}}\n").as_bytes());
    }
}

/// a helper's window that's never one of yours: KDE's xwaylandvideobridge (screen sharing for X11
/// apps). Plasma hides it; niri (through xwayland-satellite), mango and Hyprland show it as a black
/// window. Left out of the taskbar, the dock, Alt+Tab and search
pub fn helper_window(app_id: &str) -> bool {
    app_id.to_ascii_lowercase().contains("xwaylandvideobridge")
}

/// xwaylandvideobridge on niri, mango or Hyprland: autostarted at every login (its XDG autostart entry), it
/// shows only a black window there that can't be closed, and screen sharing works without it. Kept
/// out of these sessions: NotShowIn= on a copy in ~/.config/autostart (Plasma and other desktops
/// still start it; deleting the copy undoes it), and stopped now, for a while after login (it can
/// start after the shell). Hyprland too since 7.1.10: it was left for window rules to hide, but
/// Monolith sets none, and on Fedora (KDE spins, Nobara, Bazzite ship it) it stayed a black
/// window nothing could close
pub fn keep_out_video_bridge() {
    if !crate::hypr::here() && std::env::var_os("NIRI_SOCKET").is_none() && !crate::mango::here() && !crate::drift::here() && !crate::sway::here() && !crate::umbriel::here() { return; }
    std::thread::spawn(|| {
        let home = std::env::var("HOME").unwrap_or_default();
        let cfg = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.is_empty()).unwrap_or(format!("{home}/.config"));
        let mut names: Vec<String> = Vec::new();
        // (the system's entries: every folder of XDG_CONFIG_DIRS. Only /etc/xdg was looked in, and
        // NixOS keeps none there: /run/current-system/sw/etc/xdg)
        let mut sys: Vec<String> = std::env::var("XDG_CONFIG_DIRS").unwrap_or_default().split(':').filter(|d| !d.is_empty()).map(|d| format!("{}/autostart", d.trim_end_matches('/'))).collect();
        if !sys.iter().any(|d| d == "/etc/xdg/autostart") { sys.push("/etc/xdg/autostart".into()); }
        let mut from: std::collections::HashMap<String, String> = Default::default();
        for dir in std::iter::once(format!("{cfg}/autostart")).chain(sys.iter().cloned()) {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.to_ascii_lowercase().contains("xwaylandvideobridge") && n.ends_with(".desktop") && !names.contains(&n) { from.insert(n.clone(), format!("{dir}/{n}")); names.push(n); }
            }
        }
        for n in &names {
            let mine = format!("{cfg}/autostart/{n}");
            let copied = !std::path::Path::new(&mine).exists();
            let text = std::fs::read_to_string(&mine).or_else(|_| std::fs::read_to_string(from.get(n).cloned().unwrap_or_default())).unwrap_or_default();
            if text.is_empty() { continue; }
            if let Some(t) = not_show_in(&text, &["niri", "Niri", "mango", "Hyprland"]) {
                let _ = std::fs::create_dir_all(format!("{cfg}/autostart"));
                if std::fs::write(&mine, &t).is_err() { continue; }
                // (the names added, noted where the installer notes other shells' (migrate.sh): a
                // desktop you kept it out of yourself stays when `monolith remove` undoes this)
                let had = not_shown(&text);
                let new: String = not_shown(&t).into_iter().filter(|x| !had.contains(x)).map(|x| x + ";").collect();
                let state = std::env::var("XDG_STATE_HOME").ok().filter(|s| !s.is_empty()).unwrap_or(format!("{home}/.local/state")) + "/monolith";
                let _ = std::fs::create_dir_all(&state);
                if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(format!("{state}/quieted")) {
                    let _ = writeln!(f, "autostart\t{mine}\t{new}\t{}", if copied { "copied" } else { "edited" });
                }
            }
        }
        // (running now: stopped; looked for again for a minute, autostart can come later. After
        // that, whenever its window or its tray icon turns up: stop_video_bridge)
        for _ in 0..12 {
            stop_bridge_now();
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

/// the bridge's window or tray icon turned up, whenever in the session (started late, by an app,
/// by hand, after the first minute's watch): stopped, in these sessions only. At most once every
/// few seconds, off the shell's thread
pub fn stop_video_bridge() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    if !crate::hypr::here() && std::env::var_os("NIRI_SOCKET").is_none() && !crate::mango::here() && !crate::drift::here() && !crate::sway::here() && !crate::umbriel::here() { return; }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now.saturating_sub(LAST.swap(now, Ordering::Relaxed)) < 3 { return; }
    std::thread::spawn(|| { stop_bridge_now(); std::thread::sleep(Duration::from_secs(2)); stop_bridge_now(); });
}

/// whether a process is the bridge, by what it was started as or the file it runs. Not by the
/// exact name alone: on NixOS the program is wrapped and runs as ".xwaylandvideobridge-wrapped",
/// which the exact name never matched (the black window stayed)
fn bridge_name(argv0: &str, exe: &str) -> bool {
    let base = |p: &str| p.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    let is = |n: String| n == "xwaylandvideobridge" || n == ".xwaylandvideobridge-wrapped" || n == "xwaylandvideobridge-wrapped";
    is(base(argv0)) || is(base(exe.trim_end_matches(" (deleted)")))
}

/// every xwaylandvideobridge of yours asked to end
fn stop_bridge_now() {
    let uid = unsafe { libc::getuid() };
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
        let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) else { continue };
        let argv0 = String::from_utf8_lossy(cmd.split(|b| *b == 0).next().unwrap_or_default()).to_string();
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        if !bridge_name(&argv0, &exe) { continue; }
        let owner = std::fs::metadata(format!("/proc/{pid}")).map(|m| std::os::unix::fs::MetadataExt::uid(&m)).ok();
        if owner == Some(uid) { unsafe { libc::kill(pid, libc::SIGTERM); } }
    }
}

/// the desktops in a .desktop file's NotShowIn= (in [Desktop Entry])
fn not_shown(text: &str) -> Vec<String> {
    text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.trim_start().starts_with('['))
        .find_map(|l| l.trim().strip_prefix("NotShowIn=")).map(|v| v.split(';').filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default()
}

/// a .desktop file's text with these desktops added to its NotShowIn= (in [Desktop Entry]), or
/// None when they're all there already
fn not_show_in(text: &str, desktops: &[&str]) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let start = lines.iter().position(|l| l.trim() == "[Desktop Entry]")?;
    let end = lines.iter().skip(start + 1).position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |k| start + 1 + k);
    let at = (start + 1..end).find(|&k| lines[k].trim_start().starts_with("NotShowIn="));
    let have = not_shown(text);
    let miss: Vec<&str> = desktops.iter().copied().filter(|d| !have.iter().any(|h| h == d)).collect();
    if miss.is_empty() { return None; }
    let line = format!("NotShowIn={};", have.iter().map(String::as_str).chain(miss).collect::<Vec<_>>().join(";"));
    match at { Some(k) => lines[k] = line, None => lines.insert(start + 1, line) }
    Some(lines.join("\n") + "\n")
}

#[cfg(test)]
mod bridge_tests {
    use super::*;
    #[test]
    fn not_show_in_adds() {
        let a = "[Desktop Entry]\nName=X\nExec=xwaylandvideobridge\n\n[Desktop Action a]\nName=A\n";
        let b = not_show_in(a, &["niri", "Niri", "mango"]).unwrap();
        assert_eq!(b, "[Desktop Entry]\nNotShowIn=niri;Niri;mango;\nName=X\nExec=xwaylandvideobridge\n\n[Desktop Action a]\nName=A\n");
        assert!(not_show_in(&b, &["niri", "Niri", "mango"]).is_none());
        let c = not_show_in("[Desktop Entry]\nNotShowIn=GNOME\nName=X\n", &["niri"]).unwrap();
        assert_eq!(c, "[Desktop Entry]\nNotShowIn=GNOME;niri;\nName=X\n");
        assert_eq!(not_shown(&c), ["GNOME", "niri"]);
        assert!(not_shown("[Desktop Entry]\nName=X\n[Desktop Action a]\nNotShowIn=KDE;\n").is_empty());
        assert!(bridge_name("xwaylandvideobridge", "") && bridge_name("/usr/bin/xwaylandvideobridge", "/usr/bin/xwaylandvideobridge"));
        assert!(bridge_name("/nix/store/abc-xwaylandvideobridge-0.4/bin/.xwaylandvideobridge-wrapped", "") && bridge_name("x", "/nix/store/abc/bin/.xwaylandvideobridge-wrapped"));
        assert!(!bridge_name("firefox", "/usr/lib/firefox/firefox") && !bridge_name("vim", "/usr/bin/vim"));
        assert!(helper_window("org.kde.xwaylandvideobridge") && helper_window("XwaylandVideoBridge") && !helper_window("firefox"));
    }
}
