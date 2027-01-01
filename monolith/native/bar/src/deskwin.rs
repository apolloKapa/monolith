//! Desktop mode's windows on niri, as the Quickshell shell's core/Desk.qml does them:
//! - windows open floating (niri's rule, niriconf.rs), and those already open float when it starts
//!   (back into their tiles when it goes off), at their app's size, centred
//! - each app's window size remembered (desktop.sizes) and given to its next window
//! - maximised like Hyprland: floating, the working area less a gap; again: back where it was
//!   (Meta+T, `monolith desk maximize`, and an app's own maximise button)
//! - minimised (patched niri's own button) onto the empty workspace at the end of its screen;
//!   focused some other way, it comes back to the workspace you were on
//! - dragged to an edge (patched niri tells the zone): an outline of where it goes, and it goes
//!   there when let go over it; a tiled one dragged away gets its size back
//! - the apps' own title bars: GTK's minimise and maximise buttons, a quicker double click, kitty's
//!   bar, niri's prefer-no-csd off; your own values noted and put back when it's off

use std::collections::{HashMap, HashSet};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

type Geo = Option<([f64; 2], [f64; 2])>;

struct Drag { id: u64, output: String, zone: String, area: [f64; 4], shown: bool }

#[derive(Default)]
pub struct DeskWin {
    /// the floated and the minimised ones as last written down, for a shell started again
    noted: (Vec<u64>, Vec<u64>),
    wins: HashMap<u64, Value>,
    workspaces: Vec<Value>,
    focused: Option<u64>,
    pub on: bool,
    floating: bool,
    titlebars: bool,
    /// the apps' title bars as last switched (on only in Desktop mode with Title bars on)
    bars_on: bool,
    started: bool,
    float_pending: bool,
    min_ids: HashSet<u64>,
    last_ws: Option<Value>,
    /// the windows the desktop was shown by minimising (each with the workspace it was on), and the one focused then
    shown: Vec<(u64, String)>,
    shown_focus: Option<u64>,
    seen: Option<HashSet<u64>>,
    was_floating: HashMap<u64, bool>,
    last_float: HashMap<u64, ([f64; 2], [f64; 2])>,
    max_floated: HashMap<u64, [f64; 4]>,
    max_busy: HashMap<u64, Instant>,
    max_pending: HashMap<u64, (Geo, bool)>,
    max_at: Option<Instant>,
    /// an X11 app's own maximise button (xbuttons.rs): the window, its size when asked, when to do it
    x_max: Vec<(u64, Option<[f64; 2]>, Instant)>,
    fs_now: HashSet<u64>,
    fs_end: HashMap<u64, Instant>,
    work_areas: HashMap<String, [f64; 2]>,
    floated: Vec<u64>,
    drag: Option<Drag>,
    dwell_at: Option<Instant>,
    tiled: HashMap<u64, [f64; 2]>,
    to_center: Vec<u64>,
    center_at: Option<Instant>,
    size_at: Option<Instant>,
    sizes: serde_json::Map<String, Value>,
    /// each screen's logical size, by name
    screens: HashMap<String, [f64; 2]>,
    /// each screen's working area as the shell works it out (the screen less the bar's room)
    areas: HashMap<String, [f64; 2]>,
    /// the taskbar's strip (until niri says the working area)
    strip: f64,
    /// the outline of where a dragged window goes: its screen, and the box on it
    pub preview: Option<(String, [f64; 4])>,
    pub preview_changed: bool,
}

fn note_file() -> std::path::PathBuf { crate::secure::runtime_dir().join("monolith-desktop-niri.json") }
fn niri_session() -> String { std::env::var("NIRI_SOCKET").unwrap_or_default() }

fn niri(args: &[&str]) { crate::reap::bg(Command::new("niri").args(["msg", "action"]).args(args).stdout(Stdio::null()).stderr(Stdio::null()).spawn()); }

/// size (and place) in order, one niri at a time
fn niri_size(id: u64, w: f64, h: f64, at: Option<(f64, f64)>, float_first: bool) {
    let mut cmd = String::new();
    if float_first { cmd += "niri msg action toggle-window-floating --id \"$1\"; "; }
    cmd += "niri msg action set-window-width --id \"$1\" \"$2\"; niri msg action set-window-height --id \"$1\" \"$3\"";
    if at.is_some() { cmd += "; niri msg action move-floating-window --id \"$1\" -x \"$4\" -y \"$5\""; }
    let (x, y) = at.unwrap_or((0.0, 0.0));
    crate::reap::bg(Command::new("sh").args(["-c", &cmd, "_", &id.to_string(), &(w.round() as i64).to_string(), &(h.round() as i64).to_string(), &(x.round() as i64).to_string(), &(y.round() as i64).to_string()])
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn());
}

fn pair(v: &Value) -> Option<[f64; 2]> { Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?]) }
fn size_of(w: &Value) -> Option<[f64; 2]> { pair(&w["layout"]["window_size"]) }
fn pos_of(w: &Value) -> Option<[f64; 2]> { pair(&w["layout"]["tile_pos_in_workspace_view"]) }
fn floating(w: &Value) -> bool { w["is_floating"].as_bool() == Some(true) }
fn app(w: &Value) -> String { w["app_id"].as_str().unwrap_or("").to_lowercase() }

fn settings() -> Value {
    (*crate::settings::current()).clone()
}

/// a zone's box in a working area ([x, y, w, h] of it), within the area
fn zone_rect(z: &str, area: [f64; 4]) -> Option<[f64; 4]> {
    let g = 6.0;
    let (x, y, w, h) = (g, g, area[2] - 2.0 * g, area[3] - 2.0 * g);
    let (hw, hh) = (((w - g) / 2.0).floor(), ((h - g) / 2.0).floor());
    Some(match z {
        "top" => [x, y, w, h], "left" => [x, y, hw, h], "right" => [x + w - hw, y, hw, h],
        "top-left" => [x, y, hw, hh], "top-right" => [x + w - hw, y, hw, hh],
        "bottom-left" => [x, y + h - hh, hw, hh], "bottom-right" => [x + w - hw, y + h - hh, hw, hh],
        _ => return None,
    })
}

impl DeskWin {
    pub fn new() -> DeskWin { DeskWin::default() }

    pub fn set_screens(&mut self, s: HashMap<String, [f64; 2]>) { self.screens = s; }
    pub fn set_areas(&mut self, a: HashMap<String, [f64; 2]>) { self.areas = a; }

    /// the settings read again: Desktop mode on or off (switched as it changes), its options
    pub fn settings(&mut self, v: &Value) {
        let experimental = v["experimental"]["enabled"].as_bool().unwrap_or(v["desktop"]["enabled"].as_bool() == Some(true));
        let want = experimental && v["desktop"]["enabled"].as_bool() == Some(true);
        self.floating = v["desktop"]["floating"].as_bool() != Some(false);
        self.titlebars = v["desktop"]["titlebars"].as_bool() != Some(false);
        self.sizes = v["desktop"]["sizes"].as_object().cloned().unwrap_or_default();
        self.strip = v["desktop"]["height"].as_f64().unwrap_or(48.0).clamp(40.0, 72.0) + 12.0;
        if !self.started {
            self.started = true;
            self.on = want;
            self.bars_on = want && self.titlebars;
            if want { self.known_again(); self.windows_for(true); self.float_pending = self.wins.is_empty(); }
            else if let Some(dir) = crate::makepal::shell_dir() {
                // (Desktop mode off: title bars only ever come with it)
                let niri_dir = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
                std::thread::spawn(move || no_csd(&dir.join("scripts/niri_conf.py"), &niri_dir));
            }
            return;
        }
        if want != self.on { self.on = want; self.windows_for(want); }
        else if want && self.titlebars != self.bars_on { bars(self.titlebars); }
        self.bars_on = want && self.titlebars;
    }

    fn output_of(&self, w: &Value) -> String {
        let ws = w["workspace_id"].as_u64();
        self.workspaces.iter().find(|x| x["id"].as_u64() == ws).and_then(|x| x["output"].as_str()).unwrap_or("").to_string()
    }

    fn is_min(&self, w: &Value) -> bool {
        let Some(id) = w["id"].as_u64() else { return false };
        if !self.min_ids.contains(&id) { return false; }
        let ws = w["workspace_id"].as_u64();
        self.workspaces.iter().find(|x| x["id"].as_u64() == ws).is_none_or(|x| x["is_active"].as_bool() != Some(true))
    }

    fn work_area(&self, out: &str) -> Option<[f64; 2]> {
        if let Some(a) = self.work_areas.get(out) { return Some(*a); }
        if let Some(a) = self.areas.get(out) { return Some(*a); }
        let s = self.screens.get(out)?;
        Some([s[0], s[1] - self.strip])
    }

    fn note_work_area(&mut self, out: &str, wh: [f64; 2]) {
        if out.is_empty() || wh[0] < 200.0 || wh[1] < 200.0 { return; }
        self.work_areas.insert(out.into(), [wh[0].round(), wh[1].round()]);
    }

    fn center_later(&mut self, id: u64) { self.to_center.push(id); self.center_at = Some(Instant::now() + Duration::from_millis(250)); }

    // ── niri's events ──

    pub fn event(&mut self, v: &Value) {
        let Some((kind, body)) = v.as_object().and_then(|o| o.iter().next()) else { return };
        match kind.as_str() {
            "WorkspacesChanged" => { self.workspaces = body["workspaces"].as_array().cloned().unwrap_or_default(); self.note_ws(); }
            "WorkspaceActivated" => {
                let id = body["id"].as_u64();
                let focused = body["focused"].as_bool() == Some(true);
                let out = self.workspaces.iter().find(|w| w["id"].as_u64() == id).map(|w| w["output"].clone());
                for w in &mut self.workspaces {
                    if Some(&w["output"]) == out.as_ref() { w["is_active"] = (w["id"].as_u64() == id).into(); }
                    if focused { w["is_focused"] = (w["id"].as_u64() == id).into(); }
                }
                self.note_ws();
            }
            "WindowsChanged" => {
                self.wins = body["windows"].as_array().into_iter().flatten().filter(|w| !crate::niri::helper_window(w["app_id"].as_str().unwrap_or(""))).filter_map(|w| Some((w["id"].as_u64()?, w.clone()))).collect();
                self.focused = self.wins.values().find(|w| w["is_focused"].as_bool() == Some(true)).and_then(|w| w["id"].as_u64());
                self.windows_changed();
            }
            "WindowOpenedOrChanged" => {
                let w = &body["window"];
                if let Some(id) = w["id"].as_u64().filter(|_| !crate::niri::helper_window(w["app_id"].as_str().unwrap_or(""))) {
                    if w["is_focused"].as_bool() == Some(true) { self.focus_changed(Some(id)); }
                    self.wins.insert(id, w.clone());
                }
                self.windows_changed();
            }
            "WindowClosed" => { if let Some(id) = body["id"].as_u64() { self.wins.remove(&id); self.min_ids.remove(&id); } self.windows_changed(); }
            "WindowLayoutsChanged" => {
                for c in body["changes"].as_array().into_iter().flatten() {
                    let (Some(id), Some(l)) = (c.get(0).and_then(|v| v.as_u64()), c.get(1)) else { continue };
                    if let Some(w) = self.wins.get_mut(&id) { w["layout"] = l.clone(); }
                }
                self.windows_changed();
            }
            "WindowFocusChanged" => self.focus_changed(body["id"].as_u64()),
            "WindowMinimizeRequested" => { if let Some(id) = body["id"].as_u64() { self.minimize(id); } }
            "XButton" => self.x_button(body),
            "WindowDragEdge" => {
                let area = body["working_area"].as_array().map(|a| { let g = |i: usize| a.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0); [g(0), g(1), g(2), g(3)] }).unwrap_or([0.0; 4]);
                self.drag_edge(body["id"].as_u64().unwrap_or(0), body["output"].as_str().unwrap_or(""), body["zone"].as_str().unwrap_or(""), area, body["ended"].as_bool() == Some(true));
            }
            _ => {}
        }
    }

    /// the workspace you were on last (not one where minimised windows wait)
    fn note_ws(&mut self) {
        let Some(f) = self.workspaces.iter().find(|x| x["is_focused"].as_bool() == Some(true)).cloned() else { return };
        if self.min_ids.iter().any(|id| self.wins.get(id).is_some_and(|w| w["workspace_id"] == f["id"])) { return; }
        self.last_ws = Some(f);
    }

    /// a minimised window focused some other way (Alt+Tab, a notification): back with you
    fn focus_changed(&mut self, id: Option<u64>) {
        self.focused = id;
        let Some(id) = id else { return };
        if !self.min_ids.remove(&id) { return; }
        let Some(back) = self.last_ws.clone() else { return };
        if !self.workspaces.iter().any(|x| x["id"] == back["id"]) { return; }
        let at = self.wins.get(&id).map(|w| self.output_of(w)).unwrap_or_default();
        let out = back["output"].as_str().unwrap_or("");
        if !at.is_empty() && at != out { niri(&["move-window-to-monitor", out]); }
        let target = back["name"].as_str().map(String::from).unwrap_or_else(|| back["idx"].as_u64().unwrap_or(1).to_string());
        niri(&["move-window-to-workspace", "--window-id", &id.to_string(), "--focus", "true", &target]);
        niri(&["focus-window", "--id", &id.to_string()]);
    }

    fn windows_changed(&mut self) {
        if self.float_pending && !self.wins.is_empty() {
            self.float_pending = false;
            if self.on && self.floating { self.windows_for(true); }
        }
        if self.on && self.floating { self.size_at = Some(Instant::now() + Duration::from_millis(900)); }
        self.opened();
        if !self.on { return; }
        let now = Instant::now();
        let ids: Vec<u64> = self.wins.keys().copied().collect();
        let mut fs_now = HashSet::new();
        let mut was_now = HashMap::new();
        for id in ids {
            let Some(w) = self.wins.get(&id).cloned() else { continue };
            let out = self.output_of(&w);
            let scr = self.screens.get(&out).copied();
            let size = size_of(&w);
            let is_fs = !floating(&w) && matches!((scr, size), (Some(s), Some(z)) if z[0] >= s[0] - 2.0 && z[1] >= s[1] - 2.0);
            if is_fs { fs_now.insert(id); } else if self.fs_now.contains(&id) { self.fs_end.insert(id, now); }
            was_now.insert(id, floating(&w));
            // a window that opened full screen had no floating place: out of it, niri floats it at its
            // own size in the top left corner. Its app's size, and the middle of the screen
            if self.floating && floating(&w) && self.was_floating.get(&id) == Some(&false) && !self.is_min(&w) {
                if let Some(p) = pos_of(&w) {
                    if p[0] <= 1.0 && p[1] <= 1.0 {
                        if let Some(s) = self.sizes.get(&app(&w)).and_then(pair) { niri(&["set-window-width", "--id", &id.to_string(), &(s[0].round() as i64).to_string()]); niri(&["set-window-height", "--id", &id.to_string(), &(s[1].round() as i64).to_string()]); }
                        self.center_later(id);
                    }
                }
            }
            if floating(&w) { if let (Some(z), Some(p)) = (size, pos_of(&w)) { self.last_float.insert(id, (z, p)); } continue; }
            // an app's own maximise button: niri tiles it as big as the working area. Floated again
            // and maximised our way (not full screen: a video, a game)
            let before: Geo = self.last_float.get(&id).copied();
            if before.is_some() && !self.is_min(&w) && !is_fs && scr.is_some() && self.looks_maximised(&w)
                && self.max_busy.get(&id).is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
                let keep = self.fs_end.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
                self.max_pending.insert(id, (before, keep));
                self.max_at = Some(now + Duration::from_millis(250));
            }
        }
        self.fs_now = fs_now;
        self.was_floating = was_now;
    }

    fn looks_maximised(&self, w: &Value) -> bool {
        let Some(z) = size_of(w) else { return false };
        let out = self.output_of(w);
        if let Some(a) = self.work_areas.get(&out) { return (z[0] - a[0]).abs() <= 2.0 && (z[1] - a[1]).abs() <= 2.0; }
        let Some(s) = self.screens.get(&out) else { return false };
        z[0] >= s[0] - 2.0 && z[1] < s[1] - 2.0 && z[1] >= s[1] * 0.8
    }

    /// niri: a window opening, the first of its app, gets the size its app had
    fn opened(&mut self) {
        let now: HashSet<u64> = self.wins.keys().copied().collect();
        let fresh: Vec<u64> = match &self.seen { Some(s) => now.iter().filter(|k| !s.contains(k)).copied().collect(), None => Vec::new() };
        self.seen = Some(now);
        if !self.on || !self.floating { return; }
        for id in fresh {
            let Some(w) = self.wins.get(&id).cloned() else { continue };
            let a = app(&w);
            if !floating(&w) { continue; }
            // (not one an open window of the same process opened: a dialog, a picker)
            if self.wins.iter().any(|(j, o)| *j != id && app(o) == a && o["pid"] == w["pid"]) { continue; }
            // (floating by Desktop mode's rule: back into the tiles with the rest as it goes off.
            // Not a little one, that'd float anyway)
            if size_of(&w).is_some_and(|z| z[0] >= 300.0 && z[1] >= 200.0) && !self.floated.contains(&id) { self.floated.push(id); }
            let Some(s) = self.sizes.get(&a).and_then(pair) else { continue };
            niri(&["set-window-width", "--id", &id.to_string(), &(s[0].round() as i64).to_string()]);
            niri(&["set-window-height", "--id", &id.to_string(), &(s[1].round() as i64).to_string()]);
            self.center_later(id);
        }
    }

    /// the size of the window you're in, for its app (not a dialog, not maximised)
    fn note_sizes(&mut self) {
        let mut cur = self.sizes.clone();
        let mut changed = false;
        for w in self.wins.values().filter(|w| w["is_focused"].as_bool() == Some(true)) {
            if !floating(w) || w["is_fullscreen"].as_bool() == Some(true) || self.is_min(w) { continue; }
            let (Some(z), a) = (size_of(w), app(w)) else { continue };
            if a.is_empty() || z[0] < 480.0 || z[1] < 360.0 { continue; }
            if let Some(s) = self.screens.get(&self.output_of(w)) { if z[0] >= s[0] * 0.95 || z[1] >= s[1] * 0.88 { continue; } }
            let v = serde_json::json!([z[0].round() as i64, z[1].round() as i64]);
            if cur.get(&a) != Some(&v) { cur.insert(a, v); changed = true; }
        }
        if changed { self.sizes = cur.clone(); crate::settings::write("desktop.sizes", Value::Object(cur)); }
    }

    // ── what it does ──

    /// a taskbar app clicked (as TaskStrip.activate): none open, false (start it); a minimised one
    /// back; the one you're in down (only one) or on to its next window; else to its window
    pub fn activate(&mut self, app_id: &str) -> bool {
        let mut wins: Vec<u64> = self.wins.iter().filter(|(_, w)| crate::appmatch::same(w["app_id"].as_str().unwrap_or(""), app_id)).map(|(id, _)| *id).collect();
        if wins.is_empty() { return false; }
        wins.sort();
        match self.focused.and_then(|f| wins.iter().position(|w| *w == f)) {
            Some(i) if wins.len() == 1 => { let _ = i; self.minimize(wins[0]); }
            Some(i) => { let n = wins[(i + 1) % wins.len()]; if self.min_ids.contains(&n) { self.restore(n); } else { niri(&["focus-window", "--id", &n.to_string()]); } }
            None => { let w = wins[0]; if self.min_ids.contains(&w) { self.restore(w); } else { niri(&["focus-window", "--id", &w.to_string()]); } }
        }
        true
    }

    pub fn minimize(&mut self, id: u64) {
        let Some(w) = self.wins.get(&id).cloned() else { return };
        let out = self.output_of(&w);
        let last = self.workspaces.iter().filter(|x| x["output"].as_str() == Some(out.as_str())).filter_map(|x| x["idx"].as_u64()).max().unwrap_or(0);
        if last == 0 { return; }
        self.min_ids.insert(id);
        niri(&["move-window-to-workspace", "--window-id", &id.to_string(), "--focus", "false", &last.to_string()]);
    }

    /// The desktop shown: every window of the workspaces in view minimised. Again: those of them
    /// still minimised back where they were, the one you were in focused
    pub fn show_desktop(&mut self) {
        if !self.on { return; }
        let back: Vec<(u64, String)> = std::mem::take(&mut self.shown).into_iter().filter(|(id, _)| self.min_ids.contains(id) && self.wins.contains_key(id)).collect();
        if !back.is_empty() {
            for (id, ws) in &back {
                self.min_ids.remove(id);
                niri(&["move-window-to-workspace", "--window-id", &id.to_string(), "--focus", "false", ws]);
            }
            let f = self.shown_focus.take().filter(|f| back.iter().any(|b| b.0 == *f)).unwrap_or(back[back.len() - 1].0);
            niri(&["focus-window", "--id", &f.to_string()]);
            return;
        }
        let mut ids = Vec::new();
        for (id, w) in &self.wins {
            if self.min_ids.contains(id) { continue; }
            let Some(ws) = self.workspaces.iter().find(|x| x["id"].as_u64() == w["workspace_id"].as_u64()) else { continue };
            if ws["is_active"].as_bool() != Some(true) { continue; }
            ids.push((*id, ws["name"].as_str().map(String::from).unwrap_or_else(|| ws["idx"].as_u64().unwrap_or(1).to_string())));
        }
        ids.sort();
        self.shown_focus = self.focused;
        for (id, _) in &ids { self.minimize(*id); }
        self.shown = ids;
    }

    /// An X11 app's own maximise or minimise button (xbuttons.rs: niri's xwayland-satellite passes
    /// on neither). Its window by its class (the one you're in when its app has several, else
    /// the one with that title); maximised a moment later, unless something else already did it
    fn x_button(&mut self, b: &Value) {
        let word = |k: &str| b[k].as_str().unwrap_or("").to_lowercase();
        let (inst, class, title) = (word("instance"), word("class"), b["title"].as_str().unwrap_or(""));
        let mut ids: Vec<u64> = self.wins.iter().filter(|(_, w)| { let a = app(w); !a.is_empty() && (a == inst || a == class) }).map(|(k, _)| *k).collect();
        if ids.is_empty() && !title.is_empty() { ids = self.wins.iter().filter(|(_, w)| w["title"].as_str() == Some(title)).map(|(k, _)| *k).collect(); }
        ids.sort_unstable();
        let titled: Vec<u64> = ids.iter().copied().filter(|k| !title.is_empty() && self.wins[k]["title"].as_str() == Some(title)).collect();
        let id = match (self.focused.filter(|f| ids.contains(f)), titled.as_slice(), ids.as_slice()) {
            (_, [one], _) => *one,
            (Some(f), _, _) => f,
            (None, [first, ..], _) | (None, [], [first, ..]) => *first,
            _ => return,
        };
        match b["kind"].as_str() {
            Some("min") => { if self.on && !self.min_ids.contains(&id) { self.minimize(id); } }
            Some("max") => {
                if self.x_max.iter().any(|x| x.0 == id) || self.max_busy.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(400)) { return; }
                self.x_max.push((id, self.wins.get(&id).and_then(size_of), Instant::now() + Duration::from_millis(120)));
            }
            _ => {}
        }
    }

    /// Meta+T: maximised (Desktop mode: floating, our way), or back
    pub fn toggle_max(&mut self) {
        let Some(id) = self.focused else { return };
        let Some(w) = self.wins.get(&id).cloned() else { return };
        if self.on { self.float_max(&w, None, false); return; }
        let s = id.to_string();
        let cmd = if floating(&w) { format!("niri msg action focus-window --id {s}; niri msg action toggle-window-floating --id {s}; niri msg action maximize-column") } else { format!("niri msg action focus-window --id {s}; niri msg action maximize-column") };
        crate::reap::bg(Command::new("sh").args(["-c", &cmd]).spawn());
    }

    fn float_max(&mut self, w: &Value, from: Geo, keep: bool) {
        let Some(id) = w["id"].as_u64() else { return };
        self.max_busy.insert(id, Instant::now());
        let out = self.output_of(w);
        let g = 6.0;
        if let Some(saved) = self.max_floated.get(&id).copied() {
            if keep { if let Some(a) = self.work_area(&out) { niri_size(id, a[0] - 12.0, a[1] - 12.0, Some((g, g)), !floating(w)); } return; }
            self.max_floated.remove(&id);
            niri_size(id, saved[0], saved[1], Some((saved[2], saved[3])), !floating(w));
            return;
        }
        let Some(a) = self.work_area(&out) else { return };
        let cur = from.or_else(|| Some((size_of(w)?, pos_of(w)?)));
        // (maximised already, by us before a restart: back to a usual size in the middle)
        if let Some((z, p)) = cur {
            if (z[0] - (a[0] - 12.0)).abs() <= 3.0 && (z[1] - (a[1] - 12.0)).abs() <= 3.0 && (p[0] - 6.0).abs() <= 3.0 && (p[1] - 6.0).abs() <= 3.0 {
                let (uw, uh) = ((a[0] * 0.6).round(), (a[1] * 0.65).round());
                niri_size(id, uw, uh, Some(((a[0] - uw) / 2.0, (a[1] - uh) / 2.0)), !floating(w));
                return;
            }
        }
        let saved = match cur { Some((z, p)) => [z[0], z[1], p[0], p[1]], None => [(a[0] * 0.6).round(), (a[1] * 0.65).round(), (a[0] * 0.2).round(), (a[1] * 0.17).round()] };
        self.max_floated.insert(id, saved);
        niri_size(id, a[0] - 2.0 * g, a[1] - 2.0 * g, Some((g, g)), !floating(w));
    }

    fn drag_edge(&mut self, id: u64, output: &str, zone: &str, area: [f64; 4], ended: bool) {
        if !self.on { return; }
        self.note_work_area(output, [area[2], area[3]]);
        if self.drag.as_ref().is_none_or(|d| d.id != id) {
            self.drag = Some(Drag { id, output: output.into(), zone: String::new(), area, shown: false });
            // a tiled one taken away: the size it had
            if !ended { if let Some(t) = self.tiled.remove(&id) { niri_size(id, t[0], t[1], None, false); } }
        }
        if ended {
            let d = self.drag.take().unwrap();
            let go = !zone.is_empty() && zone == d.zone && d.shown;
            self.dwell_at = None;
            self.hide_preview();
            if go { self.tile(id, zone, area); }
            return;
        }
        let d = self.drag.as_mut().unwrap();
        if zone != d.zone || output != d.output {
            d.zone = zone.into(); d.output = output.into(); d.area = area; d.shown = false;
            self.hide_preview();
            self.dwell_at = if zone.is_empty() { None } else { Some(Instant::now() + Duration::from_millis(75)) };
        }
    }

    fn hide_preview(&mut self) { if self.preview.take().is_some() { self.preview_changed = true; } }

    fn tile(&mut self, id: u64, zone: &str, area: [f64; 4]) {
        let Some(w) = self.wins.get(&id).cloned() else { return };
        if zone == "top" { self.float_max(&w, None, false); return; }
        let Some(r) = zone_rect(zone, area) else { return };
        if let Some(z) = size_of(&w) { self.tiled.entry(id).or_insert(z); }
        niri_size(id, r[2], r[3], Some((r[0], r[1])), false);
    }

    /// on: windows float (at their app's size, centred) and the apps' title bars come on; off:
    /// minimised ones back, floated ones back into their tiles, the title bars as you had them
    fn windows_for(&mut self, want: bool) {
        if want {
            if self.floating {
                let ids: Vec<u64> = self.wins.keys().copied().collect();
                for id in ids {
                    let Some(w) = self.wins.get(&id).cloned() else { continue };
                    if floating(&w) || self.is_min(&w) { continue; }
                    let out = self.output_of(&w);
                    // (one full screen stays it; one maximised floats maximised, our way)
                    if let (Some(s), Some(z)) = (self.screens.get(&out), size_of(&w)) {
                        if z[0] >= s[0] - 2.0 && z[1] >= s[1] - 2.0 { continue; }
                    }
                    self.floated.push(id);
                    if self.looks_maximised(&w) { self.float_max(&w, None, false); continue; }
                    let s = self.sizes.get(&app(&w)).and_then(pair);
                    let ids = id.to_string();
                    niri(&["move-window-to-floating", "--id", &ids]);
                    niri(&["set-window-width", "--id", &ids, &s.map_or("66%".into(), |s| (s[0].round() as i64).to_string())]);
                    niri(&["set-window-height", "--id", &ids, &s.map_or("70%".into(), |s| (s[1].round() as i64).to_string())]);
                    self.center_later(id);
                }
            }
            if self.titlebars { bars(true); }
        } else {
            let mins: Vec<u64> = self.min_ids.iter().copied().collect();
            for id in mins { self.restore(id); }
            for id in std::mem::take(&mut self.floated) {
                if self.wins.get(&id).is_some_and(floating) { niri(&["move-window-to-tiling", "--id", &id.to_string()]); }
            }
            bars(false);
            self.min_ids.clear();
        }
        self.note();
    }

    /// which windows Desktop mode floated and minimised, kept for as long as this niri runs: the shell
    /// started again (an update, `monolith restart`) knew none of them, and Desktop mode turned off
    /// after that left them all floating and the minimised ones away
    fn note(&mut self) {
        let mut mins: Vec<u64> = self.min_ids.iter().copied().collect();
        mins.sort_unstable();
        let now = (self.floated.clone(), mins);
        if now == self.noted { return; }
        self.noted = now;
        let f = note_file();
        if self.noted.0.is_empty() && self.noted.1.is_empty() { let _ = std::fs::remove_file(f); return; }
        let _ = std::fs::write(f, serde_json::json!({ "session": niri_session(), "floated": self.noted.0, "min": self.noted.1 }).to_string());
    }
    fn known_again(&mut self) {
        let v: Value = std::fs::read_to_string(note_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if niri_session().is_empty() || v["session"].as_str() != Some(niri_session().as_str()) { return; }
        let ids = |k: &str| v[k].as_array().into_iter().flatten().filter_map(Value::as_u64).collect::<Vec<u64>>();
        self.floated = ids("floated");
        self.min_ids = ids("min").into_iter().collect();
    }

    fn restore(&mut self, id: u64) {
        self.min_ids.remove(&id);
        let ws = self.workspaces.iter().find(|x| x["is_focused"].as_bool() == Some(true)).or_else(|| self.workspaces.iter().find(|x| x["is_active"].as_bool() == Some(true))).cloned();
        if let Some(ws) = ws {
            let t = ws["name"].as_str().map(String::from).unwrap_or_else(|| ws["idx"].as_u64().unwrap_or(1).to_string());
            niri(&["move-window-to-workspace", "--window-id", &id.to_string(), "--focus", "true", &t]);
        }
        niri(&["focus-window", "--id", &id.to_string()]);
    }

    /// the timers: centring, a maximise looked at again, the outline, sizes noted. The next one due
    pub fn tick(&mut self) -> Option<Duration> {
        if self.on { self.note(); }
        let now = Instant::now();
        if self.center_at.is_some_and(|t| now >= t) {
            self.center_at = None;
            for id in std::mem::take(&mut self.to_center) { niri(&["center-window", "--id", &id.to_string()]); }
        }
        if self.max_at.is_some_and(|t| now >= t) {
            self.max_at = None;
            for (id, (before, keep)) in std::mem::take(&mut self.max_pending) {
                let Some(w) = self.wins.get(&id).cloned() else { continue };
                if floating(&w) || self.fs_now.contains(&id) || self.max_busy.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) { continue; }
                if !self.looks_maximised(&w) { continue; }
                if let Some(z) = size_of(&w) { let o = self.output_of(&w); self.note_work_area(&o, z); }
                self.last_float.remove(&id);
                self.float_max(&w, before, keep);
            }
        }
        // an X11 app's maximise button: done here unless the compositor did (a satellite that
        // passes it on: the window's size changed, or it's on its way to being floated by us)
        if self.x_max.iter().any(|x| now >= x.2) {
            let due: Vec<(u64, Option<[f64; 2]>, Instant)> = self.x_max.iter().filter(|x| now >= x.2).cloned().collect();
            self.x_max.retain(|x| now < x.2);
            for (id, was, _) in due {
                let Some(w) = self.wins.get(&id).cloned() else { continue };
                let moved = matches!((was, size_of(&w)), (Some(a), Some(z)) if (a[0] - z[0]).abs() > 2.0 || (a[1] - z[1]).abs() > 2.0);
                if moved || self.max_pending.contains_key(&id) || self.fs_now.contains(&id) || self.is_min(&w) || self.max_busy.get(&id).is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) { continue; }
                if self.on && (self.floating || floating(&w)) { self.float_max(&w, None, false); }
                else {
                    let s = id.to_string();
                    let cmd = if floating(&w) { format!("niri msg action focus-window --id {s}; niri msg action toggle-window-floating --id {s}; niri msg action maximize-column") } else { format!("niri msg action focus-window --id {s}; niri msg action maximize-column") };
                    crate::reap::bg(Command::new("sh").args(["-c", &cmd]).stdout(Stdio::null()).stderr(Stdio::null()).spawn());
                }
            }
        }
        if self.dwell_at.is_some_and(|t| now >= t) {
            self.dwell_at = None;
            if let Some(d) = &mut self.drag {
                if let Some(r) = zone_rect(&d.zone, d.area) {
                    d.shown = true;
                    self.preview = Some((d.output.clone(), [d.area[0] + r[0], d.area[1] + r[1], r[2], r[3]]));
                    self.preview_changed = true;
                }
            }
        }
        if self.size_at.is_some_and(|t| now >= t) { self.size_at = None; self.note_sizes(); }
        [self.center_at, self.max_at, self.dwell_at, self.size_at, self.x_max.iter().map(|x| x.2).min()].into_iter().flatten().min().map(|t| t.saturating_duration_since(now))
    }
}

/// the apps' own title bars: on, or back to how you had them
fn bars(want: bool) {
    let v = settings();
    let was = |k: &str| v["desktop"]["was"][k].as_str().unwrap_or("").to_string();
    let Some(dir) = crate::makepal::shell_dir() else { return };
    let niri_dir = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
    let conf = dir.join("scripts/niri_conf.py");
    let on = if want { "on" } else { "off" }.to_string();
    let (buttons, dbl, qtdbl) = (was("buttons").trim_matches('\'').to_string(), was("dblclick"), was("qtdblclick"));
    let noted_csd = v["desktop"]["was"]["noCsd"].as_bool() == Some(true);
    std::thread::spawn(move || {
        // GTK's buttons (minimise, maximise, close); your own noted first
        let o = Command::new("sh").args(["-c", "k=org.gnome.desktop.wm.preferences; command -v gsettings >/dev/null || exit 0; \
            if [ \"$1\" = on ]; then cur=$(gsettings get $k button-layout 2>/dev/null); echo \"was:$cur\"; gsettings set $k button-layout \"appmenu:minimize,maximize,close\"; \
            elif [ -n \"$2\" ]; then gsettings set $k button-layout \"$2\"; else gsettings reset $k button-layout; fi", "_", &on, &buttons]).output();
        if let Ok(o) = o {
            for l in String::from_utf8_lossy(&o.stdout).lines() {
                if let Some(cur) = l.strip_prefix("was:") { if !cur.is_empty() && !cur.contains("minimize,maximize,close") && settings()["desktop"]["was"]["buttons"].as_str().unwrap_or("").is_empty() { crate::settings::write("desktop.was.buttons", cur.into()); } }
            }
        }
        if on == "off" { crate::settings::unset("desktop.was.buttons"); }
        // a quick double click on the title bars (GTK's and Qt's), yours back after
        let o = Command::new("sh").args(["-c", "k=org.gnome.desktop.peripherals.mouse; q=\"${XDG_CONFIG_HOME:-$HOME/.config}/qt6ct/qt6ct.conf\"; \
            if command -v gsettings >/dev/null; then if [ \"$1\" = on ]; then echo \"gtk:$(gsettings get $k double-click 2>/dev/null)\"; gsettings set $k double-click 220; \
            elif [ -n \"$2\" ]; then gsettings set $k double-click \"$2\"; else gsettings reset $k double-click; fi; fi; \
            if [ -f \"$q\" ]; then if [ \"$1\" = on ]; then echo \"qt:$(sed -n 's/^double_click_interval=//p' \"$q\" | head -1)\"; v=220; \
            elif [ -n \"$3\" ]; then v=\"$3\"; else sed -i '/^double_click_interval=/d' \"$q\"; exit 0; fi; \
            if grep -q '^double_click_interval=' \"$q\"; then sed -i \"s/^double_click_interval=.*/double_click_interval=$v/\" \"$q\"; \
            elif grep -q '^\\[Interface\\]' \"$q\"; then sed -i \"/^\\[Interface\\]/a double_click_interval=$v\" \"$q\"; \
            else printf '\\n[Interface]\\ndouble_click_interval=%s\\n' \"$v\" >> \"$q\"; fi; fi", "_", &on, &dbl, &qtdbl]).output();
        if let Ok(o) = o {
            for l in String::from_utf8_lossy(&o.stdout).lines() {
                let (k, val) = match l.split_once(':') { Some(("gtk", x)) => ("desktop.was.dblclick", x), Some(("qt", x)) => ("desktop.was.qtdblclick", x), _ => continue };
                let n: String = val.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
                if !n.is_empty() && n != "220" && settings()["desktop"]["was"][k.rsplit('.').next().unwrap()].as_str().unwrap_or("").is_empty() { crate::settings::write(k, n.into()); }
            }
        }
        if on == "off" { crate::settings::unset("desktop.was.dblclick"); crate::settings::unset("desktop.was.qtdblclick"); }
        // kitty's own title bar (niri draws none)
        let _ = Command::new("sh").args(["-c", "d=\"${XDG_CONFIG_HOME:-$HOME/.config}/kitty\"; [ -f \"$d/kitty.conf\" ] || exit 0; \
            printf '%s\\n' \"# Written by Monolith: Desktop mode on niri turns kitty's own title bar on here (niri draws none). Changes here are replaced.\" > \"$d/monolith-desktop.conf\"; \
            [ \"$1\" = on ] && printf 'hide_window_decorations no\\nclick_interval 0.22\\n' >> \"$d/monolith-desktop.conf\"; \
            grep -q 'include monolith-desktop.conf' \"$d/kitty.conf\" || printf \"\\n# Monolith Desktop mode (niri): kitty's title bar\\ninclude monolith-desktop.conf\\n\" >> \"$d/kitty.conf\"", "_", &on]).status();
        // niri: prefer-no-csd off while it's on (apps draw their own bars), back after
        if on == "on" {
            let r = Command::new("python3").arg(&conf).args(["json", &niri_dir, "-|prefer-no-csd"]).output();
            let had = r.ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).is_some_and(|j| !j["-|prefer-no-csd"].is_null());
            if had {
                crate::settings::write("desktop.was.noCsd", true.into());
                let _ = Command::new("python3").arg(&conf).args(["flag", &niri_dir, "-", "prefer-no-csd", "off"]).status();
            }
        } else {
            // (off: no app draws a title bar of its own, whether or not prefer-no-csd was there before)
            let _ = noted_csd;
            no_csd(&conf, &niri_dir);
            crate::settings::unset("desktop.was.noCsd");
        }
    });
}

/// niri's prefer-no-csd on (apps leave out their own title bars), written only when it isn't there
fn no_csd(conf: &std::path::Path, niri_dir: &str) {
    // (only on niri: on Bedrock and the others too, niri's config was changed at each start)
    if std::env::var_os("NIRI_SOCKET").is_none() { return; }
    let r = Command::new("python3").arg(conf).args(["json", niri_dir, "-|prefer-no-csd"]).output();
    let has = r.ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).is_some_and(|j| !j["-|prefer-no-csd"].is_null());
    if !has { let _ = Command::new("python3").arg(conf).args(["flag", niri_dir, "-", "prefer-no-csd", "on"]).status(); }
}
