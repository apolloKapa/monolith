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
    pub workspaces: Vec<Workspace>,
    /// window id -> (title, its workspace)
    windows: HashMap<u64, (String, Option<u64>)>,
    focused: Option<u64>,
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
                self.windows.clear();
                for w in body["windows"].as_array().into_iter().flatten() { self.window(w); }
            }
            "WindowOpenedOrChanged" => self.window(&body["window"]),
            "WindowClosed" => { if let Some(id) = body["id"].as_u64() { self.windows.remove(&id); } }
            "WindowFocusChanged" => self.focused = body["id"].as_u64(),
            _ => return,
        }
        // (a workspace with a window on it shows brighter)
        for w in &mut self.workspaces { w.has_windows = self.windows.values().any(|(_, ws)| *ws == Some(w.id)); }
    }

    fn window(&mut self, w: &Value) {
        let Some(id) = w["id"].as_u64() else { return };
        self.windows.insert(id, (w["title"].as_str().unwrap_or("").to_string(), w["workspace_id"].as_u64()));
        if w["is_focused"].as_bool() == Some(true) { self.focused = Some(id); }
    }

    pub fn focused_title(&self) -> String {
        self.focused.and_then(|id| self.windows.get(&id)).map(|(t, _)| t.clone()).unwrap_or_default()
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

pub fn focus_workspace(id: u64) {
    if let Some(mut s) = connect() {
        let _ = s.write_all(format!("{{\"Action\":{{\"FocusWorkspace\":{{\"reference\":{{\"Id\":{id}}}}}}}}}\n").as_bytes());
    }
}
