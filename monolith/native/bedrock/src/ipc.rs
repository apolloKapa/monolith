//! Bedrock's IPC socket: $XDG_RUNTIME_DIR/bedrock-$WAYLAND_DISPLAY.sock (and BEDROCK_SOCKET in
//! what Bedrock starts). One JSON request per line, answered `{"ok": …}` or `{"err": "…"}`; the
//! same requests and answers as Umbriel's, so a shell that speaks Umbriel's speaks Bedrock's:
//!
//! - `{"cmd": "outputs" | "workspaces" | "windows" | "keyboard_layout" | "focused-window" | "mode"}`
//! - `{"cmd": "action", "action": "workspace-switch", "workspace": 2, "output": "DP-1"}`, and any
//!   of the keys' actions: `{"cmd": "action", "action": "mode-next"}`, `"spawn kitty"`…
//! - `{"cmd": "subscribe", "events": ["windows", "workspaces", "outputs", "keyboard_layout", "mode"]}`:
//!   each family as it is now, then again whenever it changes: `{"event": "windows", "data": […]}`
//!
//! `bedrock msg ACTION…` and `bedrock ipc CMD` send one from the command line.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::Duration;

use serde_json::{json, Value};
use smithay::reexports::calloop::{generic::Generic, Interest, LoopHandle, Mode as CMode, PostAction};

use crate::state::{AnvilState, Backend};

#[derive(Debug, Default)]
pub struct Ipc {
    pub path: Option<String>,
    pub subscribers: Vec<Sub>,
    pub sent: crate::wm::Sent,
}

impl Ipc {
    /// one event to every subscriber that asked for its family (one that's gone: dropped)
    pub fn send_event(&mut self, name: &str, data: Value) {
        let line = format!("{}\n", json!({ "event": name, "data": data }));
        self.subscribers.retain_mut(|sub| {
            if !sub.fams.is_empty() && !sub.fams.iter().any(|f| f == name) {
                return sub.flush();
            }
            sub.send(line.as_bytes())
        });
    }
}

/// how far a subscriber may fall behind before it's dropped (one that stopped reading)
const MAX_BEHIND: usize = 4 << 20;

/// a subscriber: its socket (never blocking: the compositor must never wait on a client),
/// the event families it asked for, and what it hasn't read yet
#[derive(Debug)]
pub struct Sub {
    pub s: UnixStream,
    pub fams: Vec<String>,
    pending: Vec<u8>,
}

impl Sub {
    pub fn new(s: UnixStream, fams: Vec<String>) -> Sub {
        Sub { s, fams, pending: Vec::new() }
    }

    /// queued, then as much written as the socket takes now; false: gone or too far behind
    pub fn send(&mut self, bytes: &[u8]) -> bool {
        self.pending.extend_from_slice(bytes);
        self.flush()
    }

    pub fn flush(&mut self) -> bool {
        while !self.pending.is_empty() {
            match self.s.write(&self.pending) {
                Ok(0) => return false,
                Ok(n) => {
                    self.pending.drain(..n);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return false,
            }
        }
        self.pending.len() <= MAX_BEHIND
    }
}

pub fn socket_path(display: &str) -> Option<String> {
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    Some(format!("{rt}/bedrock-{display}.sock"))
}

/// the longest a request may be
const MAX_REQUEST: usize = 1 << 20;

/// whether the program at the other end runs as you (or as root): asked of the kernel
/// (SO_PEERCRED), so it holds even where the socket's folder isn't private
fn mine(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut len) };
    r == 0 && (cred.uid == unsafe { libc::getuid() } || cred.uid == 0)
}

/// the socket opened and listened on
pub fn start<B: Backend + 'static>(handle: &LoopHandle<'static, AnvilState<B>>, display: &str) -> Option<String> {
    let path = socket_path(display)?;
    let _ = std::fs::remove_file(&path);
    // (yours alone from the moment it's there: a request can start any command, so the socket is
    // made owner-only (not made, then closed), and each caller is asked who it is: `mine`)
    let before = unsafe { libc::umask(0o177) };
    let bound = UnixListener::bind(&path);
    unsafe { libc::umask(before) };
    let listener = match bound {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("IPC socket {path}: {e}");
            return None;
        }
    };
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    listener.set_nonblocking(true).ok()?;
    let h = handle.clone();
    handle
        .insert_source(Generic::new(listener, Interest::READ, CMode::Level), move |_, l, _state| {
            loop {
                match l.accept() {
                    Ok((stream, _)) => {
                        if !mine(&stream) {
                            continue;
                        }
                        let _ = stream.set_nonblocking(true);
                        let mut buf: Vec<u8> = Vec::new();
                        let _ = h.insert_source(Generic::new(stream, Interest::READ, CMode::Level), move |_, s, state: &mut AnvilState<B>| {
                            crate::redraw::dirty();
                            let mut chunk = [0u8; 4096];
                            loop {
                                match unsafe { s.get_mut() }.read(&mut chunk) {
                                    Ok(0) => return Ok(PostAction::Remove),
                                    Ok(n) => {
                                        buf.extend_from_slice(&chunk[..n]);
                                        // (a request is a line: megabytes with no end of line is no request)
                                        if buf.len() > MAX_REQUEST {
                                            return Ok(PostAction::Remove);
                                        }
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                    Err(_) => return Ok(PostAction::Remove),
                                }
                            }
                            while let Some(nl) = buf.iter().position(|b| *b == b'\n') {
                                let line: Vec<u8> = buf.drain(..=nl).collect();
                                let text = String::from_utf8_lossy(&line).trim().to_string();
                                if text.is_empty() {
                                    continue;
                                }
                                let req: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "cmd": "action", "action": text }));
                                let stream: &UnixStream = s;
                                if req["cmd"] == "subscribe" {
                                    // (the clone shares the socket: it stays non-blocking, as the reader
                                    // above needs; a blocking one hung the whole compositor)
                                    if let Ok(c) = stream.try_clone() {
                                        let fams: Vec<String> = req["events"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
                                        // (each family as it is now, first)
                                        let now = [
                                            ("outputs", state.ipc_outputs()),
                                            ("workspaces", state.ipc_workspaces()),
                                            ("windows", state.ipc_windows()),
                                            ("keyboard_layout", state.ipc_keyboard()),
                                            ("mode", json!({ "mode": state.wm.mode.name() })),
                                        ];
                                        let mut sub = Sub::new(c, fams);
                                        let mut ok = true;
                                        for (name, v) in now {
                                            if sub.fams.is_empty() || sub.fams.iter().any(|f| f == name) {
                                                ok &= sub.send(format!("{}\n", json!({ "event": name, "data": v })).as_bytes());
                                            }
                                        }
                                        if ok {
                                            state.wm.ipc.subscribers.push(sub);
                                        }
                                    }
                                    continue;
                                }
                                let answer = match answer(state, &req) {
                                    Ok(v) => json!({ "ok": v }),
                                    Err(e) => json!({ "err": e }),
                                };
                                let mut w = stream;
                                let _ = w.write_all(format!("{answer}\n").as_bytes());
                            }
                            Ok(PostAction::Continue)
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
            Ok(PostAction::Continue)
        })
        .ok()?;
    std::env::set_var("BEDROCK_SOCKET", &path);
    tracing::info!("IPC socket {path}");
    Some(path)
}

fn answer<B: Backend>(state: &mut AnvilState<B>, req: &Value) -> Result<Value, String> {
    match req["cmd"].as_str().unwrap_or("") {
        "outputs" => Ok(state.ipc_outputs()),
        "layers" => Ok(state.ipc_layers()),
        "workspaces" => Ok(state.ipc_workspaces()),
        "windows" => Ok(state.ipc_windows()),
        // (one window's picture, for Monolith's Alt+Tab card: drawn off the screen at most w × h,
        // written as a PPM in the runtime folder (yours alone) and its path answered; the caller
        // deletes it. Nothing while the screen is locked)
        "window-shot" => {
            if state.is_locked() {
                return Err("locked".into());
            }
            let id = req["id"].as_str().and_then(|s| s.strip_prefix("win-")).and_then(|n| n.parse::<u64>().ok()).ok_or("window-shot: which window (id \"win-N\")?")?;
            let max = (req["w"].as_i64().unwrap_or(480).clamp(16, 4096) as i32, req["h"].as_i64().unwrap_or(270).clamp(16, 4096) as i32);
            let w = state.wm.windows.get(&id).cloned().ok_or("no such window")?;
            let (px, size) = B::capture_window(state, &w, max)?;
            let mut out = format!("P6\n{} {}\n255\n", size.w, size.h).into_bytes();
            out.reserve(px.len() / 4 * 3);
            for p in px.chunks_exact(4) {
                // (see-through parts over black, as grim gives them)
                let a = p[3] as u32;
                out.extend([(p[0] as u32 * a / 255) as u8, (p[1] as u32 * a / 255) as u8, (p[2] as u32 * a / 255) as u8]);
            }
            let dir = std::env::var("XDG_RUNTIME_DIR").map_err(|_| "no runtime folder")?;
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = format!("{dir}/bedrock-shot-{}-{}.ppm", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
            f.write_all(&out).map_err(|e| e.to_string())?;
            Ok(json!({ "path": path, "w": size.w, "h": size.h }))
        }
        "keyboard_layout" | "keyboard-layout" => Ok(state.ipc_keyboard()),
        "mode" => Ok(json!({ "mode": state.wm.mode.name() })),
        "version" => Ok(json!({ "name": "bedrock", "version": env!("CARGO_PKG_VERSION") })),
        "focused-window" => {
            let w = state.ipc_windows();
            Ok(w.as_array().into_iter().flatten().find(|w| w["active"] == true).cloned().unwrap_or(Value::Null))
        }
        "action" => {
            let action = req["action"].as_str().ok_or("action: which?")?;
            match action {
                // (Umbriel's fields)
                "workspace-switch" => {
                    let n = req["workspace"].as_u64().or_else(|| req["workspace"].as_str().and_then(|s| s.parse().ok())).ok_or("workspace-switch: which workspace?")?;
                    let s = req["output"].as_str().and_then(|o| state.wm.screens.iter().position(|x| x.name == o)).unwrap_or(state.wm.screen);
                    state.switch_workspace(s, (n as usize).saturating_sub(1));
                    Ok(Value::Null)
                }
                "window-focus" | "window-minimize" | "window-close" if req["window"].is_string() => {
                    let w = req["window"].as_str().unwrap();
                    if action == "window-close" {
                        let id: u64 = w.trim_start_matches("win-").parse().map_err(|_| "no such window")?;
                        let e = state.wm.windows.get(&id).cloned().ok_or("no such window")?;
                        crate::wm::close(&e);
                        return Ok(Value::Null);
                    }
                    state.wm_action(&format!("{action} {w}")).map(|_| Value::Null)
                }
                "mode-set" if req["mode"].is_string() => state.wm_action(&format!("mode {}", req["mode"].as_str().unwrap())).map(|_| Value::Null),
                a => state.wm_action(a).map(|_| Value::Null),
            }
        }
        other => Err(format!("unknown request {other:?}")),
    }
}

/// `bedrock msg ACTION…` / `bedrock ipc CMD`: one request sent, its answer printed. Exit 1 on an error
pub fn client(args: &[String]) -> i32 {
    let path = std::env::var("BEDROCK_SOCKET").ok().filter(|s| !s.is_empty()).or_else(|| {
        let wd = std::env::var("WAYLAND_DISPLAY").ok()?;
        socket_path(wd.rsplit('/').next().unwrap_or(&wd))
    });
    let Some(path) = path else {
        eprintln!("bedrock: no BEDROCK_SOCKET or WAYLAND_DISPLAY: is Bedrock running?");
        return 1;
    };
    let (kind, rest) = (args.first().map(String::as_str).unwrap_or(""), args.get(1..).unwrap_or(&[]).join(" "));
    let req = match kind {
        "msg" | "action" => json!({ "cmd": "action", "action": rest }),
        "ipc" if rest.trim_start().starts_with('{') => serde_json::from_str(&rest).unwrap_or(Value::Null),
        "ipc" => json!({ "cmd": rest }),
        _ => return 2,
    };
    let Ok(mut s) = UnixStream::connect(&path) else {
        eprintln!("bedrock: can't reach {path}");
        return 1;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    if s.write_all(format!("{req}\n").as_bytes()).is_err() {
        return 1;
    }
    let sub = req["cmd"] == "subscribe";
    let mut r = BufReader::new(s);
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            return if sub { 0 } else { 1 };
        }
        let v: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
        if let Some(e) = v.get("err") {
            eprintln!("bedrock: {}", e.as_str().unwrap_or(&e.to_string()));
            return 1;
        }
        let out = v.get("ok").cloned().unwrap_or(v);
        if !out.is_null() {
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        }
        if !sub {
            return 0;
        }
    }
}
