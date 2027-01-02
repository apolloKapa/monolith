//! Bedrock's IPC socket: $XDG_RUNTIME_DIR/bedrock-$WAYLAND_DISPLAY.sock (and BEDROCK_SOCKET in
//! what Bedrock starts). One JSON request per line, answered `{"ok": …}` or `{"err": "…"}`; the
//! same requests and answers as Umbriel's, so a shell that speaks Umbriel's speaks Bedrock's:
//!
//! - `{"cmd": "outputs" | "workspaces" | "windows" | "keyboard_layout" | "focused-window" | "mode"}`
//! - `{"cmd": "mirrors"}`; `{"cmd": "mirror", "output": "DP-2", "of": "DP-1"}` (`"of": ""`: its own again)
//! - `{"cmd": "action", "action": "workspace-switch", "workspace": 2, "output": "DP-1"}`, and any
//!   of the keys' actions: `{"cmd": "action", "action": "mode-next"}`, `"spawn kitty"`…
//! - `{"cmd": "underscan"}`: HDMI scaling's file read and set again (underscan.rs); each screen's borders
//! - `{"cmd": "shares"}`: the screens and windows being captured; `{"cmd": "app-shortcuts"}`: the keys
//!   apps were given (shortcuts.rs; the window that asks about them answers with `app-shortcuts-…`)
//! - `{"cmd": "fps"}`: how often the window in use draws: `fps`, `ms` and the last frames' times (counted
//!   only while something asks)
//! - `{"cmd": "watch-keys", "codes": [30, 272]}`: those keys and mouse buttons alone (the kernel's
//!   numbers) told as they're pressed and let go, for keys shown on the screen: `{"event": "key",
//!   "code": 30, "down": true}`. Never while locked; no codes: no more of it. `"take": true` with
//!   Escape (1) among them: that key is for the asker alone while it's connected (a menu that's open
//!   without the keyboard: Escape closes it), not for the window
//! - `{"cmd": "watch-typing"}`: that a key went down or up, for keyboard sounds, and never which one:
//!   `{"event": "typing", "key": "key", "down": true}`, or "space", "enter", "back". Never while locked
//! - `{"cmd": "subscribe", "events": ["windows", "workspaces", "outputs", "keyboard_layout", "mode"]}`:
//!   each family as it is now, then again whenever it changes: `{"event": "windows", "data": […]}`
//!
//! `bedrock msg ACTION…` and `bedrock ipc CMD` send one from the command line.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithay::reexports::calloop::{generic::Generic, Interest, LoopHandle, Mode as CMode, PostAction};

use crate::state::{AnvilState, Backend};

#[derive(Debug, Default)]
pub struct Ipc {
    pub path: Option<String>,
    pub subscribers: Vec<Sub>,
    pub sent: crate::wm::Sent,
    /// who's told that a key was pressed, not which (watch-typing)
    pub typing: Vec<Sub>,
    /// who's told of which keys (watch-keys)
    pub keys: Vec<(Sub, Vec<u32>)>,
    /// the connections of those that keep Escape for themselves (`take`)
    pub takes: Vec<u64>,
    pub frames: Frames,
}

/// the most keys one may ask to be told of: the ones shown on the screen. (32 till 8.3.0: a whole
/// keyboard is shown too now, the bongo cat's, which is off until it's switched on)
const MAX_KEYS: usize = 96;

/// the pictures the window in use drew lately: which of its surfaces, when
#[derive(Debug, Default)]
pub struct Frames {
    asked: Option<Instant>,
    /// the window they're of
    win: Option<u64>,
    seen: std::collections::VecDeque<(u32, Instant)>,
}

impl Frames {
    /// something asked in the last seconds: worth counting
    pub fn on(&self) -> bool {
        self.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(4))
    }

    pub fn drew(&mut self, win: u64, surface: u32, at: Instant) {
        if self.win != Some(win) {
            self.win = Some(win);
            self.seen.clear();
        }
        self.seen.push_back((surface, at));
        while self.seen.len() > 6000 || self.seen.front().is_some_and(|f| at.duration_since(f.1) > Duration::from_secs(2)) {
            self.seen.pop_front();
        }
    }

    /// asked for: the last second's, of the surface that draws most (a game's own; a window can
    /// have others round it)
    pub fn say(&mut self, focused: Option<u64>, now: Instant) -> Value {
        self.asked = Some(now);
        if focused != self.win {
            self.win = focused;
            self.seen.clear();
        }
        let mut by: std::collections::HashMap<u32, Vec<Instant>> = Default::default();
        for (s, t) in &self.seen {
            if now.duration_since(*t) <= Duration::from_secs(1) {
                by.entry(*s).or_default().push(*t);
            }
        }
        let Some(v) = by.into_values().max_by_key(|v| v.len()).filter(|v| v.len() > 1) else {
            return json!({ "fps": 0.0, "ms": 0.0, "times": [] });
        };
        let span = v[v.len() - 1].duration_since(v[0]).as_secs_f64();
        let fps = if span > 0.0 { (v.len() - 1) as f64 / span } else { 0.0 };
        let times: Vec<f64> = v.windows(2).map(|w| (w[1].duration_since(w[0]).as_secs_f64() * 1e5).round() / 100.0).collect();
        let last = &times[times.len().saturating_sub(120)..];
        json!({ "fps": (fps * 10.0).round() / 10.0, "ms": if fps > 0.0 { (1e5 / fps).round() / 100.0 } else { 0.0 }, "times": last })
    }
}

impl Ipc {
    /// one event to every subscriber that asked for its family and hasn't had it as it is now
    /// (one that's gone: dropped). Each one's own last: one that joined in between missed a
    /// change back to what all were sent before (#555), and a mode said at once went out again
    /// with the next round (#554)
    pub fn send_event(&mut self, name: &str, data: Value) {
        let t = data.to_string();
        let line = format!("{}\n", json!({ "event": name, "data": data }));
        self.subscribers.retain_mut(|sub| {
            if !sub.fams.is_empty() && !sub.fams.iter().any(|f| f == name) || sub.last.get(name) == Some(&t) {
                return sub.flush();
            }
            sub.last.insert(name.to_string(), t.clone());
            sub.send(line.as_bytes())
        });
    }
}

impl Ipc {
    /// Escape goes to a menu that asked for it, not to the window
    pub fn escape_taken(&mut self) -> bool {
        let keys = &self.keys;
        self.takes.retain(|c| keys.iter().any(|k| k.0.conn == *c));
        !self.takes.is_empty()
    }

    /// a key or a mouse button went down or up: told to those who asked for that one
    pub fn key(&mut self, code: u32, down: bool) {
        // (the keyboard's keys, not the mouse's buttons, volume or power)
        if !self.typing.is_empty() && (1..128).contains(&code) && !(112..=116).contains(&code) {
            let key = match code { 57 => "space", 28 | 96 => "enter", 14 | 111 => "back", _ => "key" };
            let line = format!("{}\n", json!({ "event": "typing", "key": key, "down": down }));
            self.typing.retain_mut(|sub| sub.send(line.as_bytes()));
        }
        if self.keys.is_empty() {
            return;
        }
        let line = format!("{}\n", json!({ "event": "key", "code": code, "down": down }));
        self.keys.retain_mut(|(sub, codes)| if codes.contains(&code) { sub.send(line.as_bytes()) } else { true });
    }

    /// the rest of what subscribers' sockets couldn't take before (one that's gone: dropped)
    pub fn flush_waiting(&mut self) {
        if self.subscribers.iter().any(|s| !s.pending.is_empty()) {
            self.subscribers.retain_mut(|s| s.flush());
        }
        if self.typing.iter().any(|s| !s.pending.is_empty()) {
            self.typing.retain_mut(|s| s.flush());
        }
        if self.keys.iter().any(|k| !k.0.pending.is_empty()) {
            self.keys.retain_mut(|k| k.0.flush());
        }
    }
}

/// a reply written whole on a socket that never blocks: what it can't take now waited for a
/// moment at a time, a second at most (a client reading it stays a client; one that never reads
/// doesn't hold the compositor long). It wrote what fitted and lost the rest (#55)
/// False: the client isn't there, or doesn't read (let go of: ten more of its questions, a second each, and
/// the watchdog ended the session)
fn reply(s: &UnixStream, bytes: &[u8]) -> bool {
    let mut w = s;
    let mut left = bytes;
    let until = std::time::Instant::now() + Duration::from_secs(1);
    while !left.is_empty() {
        match w.write(left) {
            Ok(0) => return false,
            Ok(n) => left = &left[n..],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= until {
                    tracing::warn!("IPC reply: the client stopped reading, {} bytes not sent", left.len());
                    return false;
                }
                let mut p = libc::pollfd { fd: std::os::fd::AsRawFd::as_raw_fd(s), events: libc::POLLOUT, revents: 0 };
                unsafe { libc::poll(&mut p, 1, 50) };
            }
            Err(_) => return false,
        }
    }
    true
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
    /// what it was last sent of each family
    last: std::collections::HashMap<String, String>,
    /// the connection it came on (its own number)
    pub conn: u64,
}

impl Sub {
    pub fn new(s: UnixStream, fams: Vec<String>, conn: u64) -> Sub {
        Sub { s, fams, pending: Vec::new(), last: Default::default(), conn }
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
/// (SO_PEERCRED; the BSDs: getpeereid), so it holds even where the socket's folder isn't private
fn mine(s: &UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    #[cfg(target_os = "linux")]
    let uid = {
        let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut len) };
        if r != 0 {
            return false;
        }
        cred.uid
    };
    #[cfg(not(target_os = "linux"))]
    let uid = {
        let (mut uid, mut gid) = (libc::uid_t::MAX, libc::gid_t::MAX);
        if unsafe { libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return false;
        }
        uid
    };
    uid == unsafe { libc::getuid() } || uid == 0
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
                        static CONNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                        let conn = CONNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let _ = h.insert_source(Generic::new(stream, Interest::READ, CMode::Level), move |_, s, state: &mut AnvilState<B>| {
                            let mut chunk = [0u8; 4096];
                            // (the connection closed: its subscription goes with it, not left
                            // holding the socket till an event it wants comes (#557))
                            let gone = |state: &mut AnvilState<B>| {
                                state.wm.ipc.subscribers.retain(|x| x.conn != conn);
                                state.wm.ipc.keys.retain(|x| x.0.conn != conn);
                                state.wm.ipc.typing.retain(|x| x.conn != conn);
                            };
                            // (its sending side closed after a whole request: that one still
                            // answered, then the connection let go. It was dropped unread (#56))
                            let mut ended = false;
                            let mut subscribed = false;
                            loop {
                                match unsafe { s.get_mut() }.read(&mut chunk) {
                                    Ok(0) => {
                                        ended = true;
                                        break;
                                    }
                                    Ok(n) => {
                                        buf.extend_from_slice(&chunk[..n]);
                                        // (a request is a line: megabytes with no end of line is no request)
                                        if buf.len() > MAX_REQUEST {
                                            gone(state);
                                            return Ok(PostAction::Remove);
                                        }
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                    Err(_) => {
                                        gone(state);
                                        return Ok(PostAction::Remove);
                                    }
                                }
                            }
                            // (the whole lines taken out in one go: taken one by one, each moved all the
                            // rest of the buffer up, and a megabyte of very short lines held the desktop
                            // up for minutes)
                            let whole = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
                            let lines: Vec<u8> = buf.drain(..whole).collect();
                            for line in lines.split_inclusive(|b| *b == b'\n') {
                                let text = String::from_utf8_lossy(line).trim().to_string();
                                if text.is_empty() {
                                    continue;
                                }
                                let req: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "cmd": "action", "action": text }));
                                // (where the pointer is: asked many times a second by a wallpaper that
                                // follows it, and nothing on the screens changes by it)
                                if req["cmd"] != "pointer" {
                                    crate::redraw::dirty();
                                }
                                let stream: &UnixStream = s;
                                if req["cmd"] == "subscribe" {
                                    subscribed = true;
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
                                            ("mode", json!({ "mode": state.wm.mode_here().name() })),
                                        ];
                                        let mut sub = Sub::new(c, fams, conn);
                                        let mut ok = true;
                                        for (name, v) in now {
                                            if sub.fams.is_empty() || sub.fams.iter().any(|f| f == name) {
                                                sub.last.insert(name.to_string(), v.to_string());
                                                ok &= sub.send(format!("{}\n", json!({ "event": name, "data": v })).as_bytes());
                                            }
                                        }
                                        // (subscribed again on the same connection: the new list in
                                        // place of the old, not both sending each event (#556))
                                        state.wm.ipc.subscribers.retain(|x| x.conn != conn);
                                        if ok {
                                            state.wm.ipc.subscribers.push(sub);
                                        }
                                    }
                                    continue;
                                }
                                // (the keys to tell of, in place of the ones before)
                                if req["cmd"] == "watch-typing" {
                                    state.wm.ipc.typing.retain(|x| x.conn != conn);
                                    // (one that doesn't read what it's told held everything up, a second a line)
                                    if !reply(stream, b"{\"ok\":\"typing\"}\n") {
                                        gone(state);
                                        return Ok(PostAction::Remove);
                                    }
                                    if let Ok(c) = stream.try_clone() {
                                        subscribed = true;
                                        state.wm.ipc.typing.push(Sub::new(c, Vec::new(), conn));
                                    }
                                    continue;
                                }
                                if req["cmd"] == "watch-keys" {
                                    let mut codes: Vec<u32> = req["codes"].as_array().into_iter().flatten().filter_map(|v| v.as_u64()).map(|v| v as u32).collect();
                                    codes.sort_unstable();
                                    codes.dedup();
                                    state.wm.ipc.keys.retain(|x| x.0.conn != conn);
                                    state.wm.ipc.takes.retain(|c| *c != conn);
                                    if req["take"] == true && codes.contains(&1) {
                                        state.wm.ipc.takes.push(conn);
                                    }
                                    if codes.len() > MAX_KEYS {
                                        if !reply(stream, format!("{}\n", json!({ "err": format!("{MAX_KEYS} keys at most") })).as_bytes()) {
                                            gone(state);
                                            return Ok(PostAction::Remove);
                                        }
                                        continue;
                                    }
                                    if !reply(stream, format!("{}\n", json!({ "ok": codes })).as_bytes()) {
                                        gone(state);
                                        return Ok(PostAction::Remove);
                                    }
                                    if let (false, Ok(c)) = (codes.is_empty(), stream.try_clone()) {
                                        subscribed = true;
                                        state.wm.ipc.keys.push((Sub::new(c, Vec::new(), conn), codes));
                                    }
                                    continue;
                                }
                                let answer = match answer(state, &req) {
                                    Ok(v) => json!({ "ok": v }),
                                    Err(e) => json!({ "err": e }),
                                };
                                if !reply(stream, format!("{answer}\n").as_bytes()) {
                                    gone(state);
                                    return Ok(PostAction::Remove);
                                }
                            }
                            if ended {
                                // (a subscription asked for just before is kept: its events are
                                // what the client waits for; a closed reader drops it at a send)
                                if !subscribed {
                                    gone(state);
                                }
                                return Ok(PostAction::Remove);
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
    let _slow = crate::slow::span("a request over IPC");
    match req["cmd"].as_str().unwrap_or("") {
        "outputs" => Ok(state.ipc_outputs()),
        // (the screens showing another's picture: {"DP-2": "DP-1"})
        "mirrors" => Ok(Value::Object(B::screens(state).into_iter().filter_map(|s| s.mirror_of.map(|m| (s.name, Value::String(m)))).collect())),
        // (a screen set to show another's picture, `of` "" back to a screen of its own; kept in
        // outputs.toml as Displays' other changes are)
        "mirror" => {
            let name = req["output"].as_str().ok_or("mirror: which screen (\"output\")?")?.to_string();
            let of = req["of"].as_str().unwrap_or("").to_string();
            let c = crate::config::OutputConf { mirror: Some(of), ..Default::default() };
            state.apply_screens(vec![(name, c)])?;
            Ok(Value::Bool(true))
        }
        // (variable refresh rate: {"DP-1": {"mode": "fullscreen", "can": true, "on": false}}; and a
        // screen's way set, kept in outputs.toml: "off", "fullscreen", "on")
        "vrrs" => Ok(Value::Object(
            B::vrr_states(state)
                .into_iter()
                .map(|(name, can, on)| {
                    let mode = state.wm.config.output.get(&name).map(|c| c.vrr_mode()).unwrap_or_default().name();
                    (name, serde_json::json!({ "mode": mode, "can": can, "on": on }))
                })
                .collect(),
        )),
        "vrr" => {
            let name = req["output"].as_str().ok_or("vrr: which screen (\"output\")?")?.to_string();
            let mode = req["mode"].as_str().and_then(crate::config::Vrr::from_name).ok_or("vrr: \"mode\" is off, fullscreen or on")?;
            let c = crate::config::OutputConf { vrr: Some(mode.name().to_string()), ..Default::default() };
            state.apply_screens(vec![(name, c)])?;
            Ok(Value::Bool(true))
        }
        // (HDR: {"DP-1": {"on": true, "can": true, "live": true, "max": 604, "brightness": 203, "most": 277}}.
        // "on": as set; "live": the screen is in HDR right now; "most": the brightest the desktop's
        // white can be set. And a screen's set: "on", "brightness" (cd/m²), kept in outputs.toml.
        // With "try": on now but kept only once "hdr-keep" comes; not within "seconds" (15), it goes
        // off again by itself, so a screen that went black with it comes back)
        "hdrs" => Ok(Value::Object(
            B::hdr_states(state)
                .into_iter()
                .map(|(name, caps, live)| {
                    let c = state.wm.config.output.get(&name).cloned().unwrap_or_default();
                    let v = match caps {
                        Some(k) => serde_json::json!({ "on": c.hdr == Some(true), "can": true, "live": live, "max": k.max.round(), "brightness": crate::hdr::white(c.hdr_brightness, &k).round(), "most": crate::hdr::white(Some(1e9), &k).round() }),
                        None => serde_json::json!({ "on": false, "can": false, "live": false }),
                    };
                    (name, v)
                })
                .collect(),
        )),
        "hdr" => {
            let name = req["output"].as_str().ok_or("hdr: which screen (\"output\")?")?.to_string();
            let (on, bright) = (req["on"].as_bool(), req["brightness"].as_f64());
            if on.is_none() && bright.is_none() {
                return Err("hdr: \"on\" (true or false) or \"brightness\" (cd/m²)".into());
            }
            crate::hdr::trial_end();
            if on == Some(true) && req["try"].as_bool() == Some(true) {
                // (for now only, nothing written: a PC restarted on a black screen logs in plain)
                let old = state.wm.config.output.get(&name).cloned().unwrap_or_default();
                let mut new = old.clone();
                new.hdr = Some(true);
                if let Some(b) = bright {
                    new.hdr_brightness = Some(b.clamp(80.0, 500.0));
                }
                state.wm.config.output.insert(name.clone(), new.clone());
                if let Err(e) = B::reconfigure(state, &name, &old, &new) {
                    state.wm.config.output.insert(name.clone(), old.clone());
                    let _ = B::reconfigure(state, &name, &new, &old);
                    return Err(e);
                }
                let n = crate::hdr::trial_start(&name);
                let secs = req["seconds"].as_u64().unwrap_or(15).clamp(2, 120);
                let _ = state.handle.insert_source(smithay::reexports::calloop::timer::Timer::from_duration(std::time::Duration::from_secs(secs)), move |_, _, state| {
                    if let Some(name) = crate::hdr::trial_over(n) {
                        tracing::info!("{name}: HDR wasn't kept: off again");
                        let now = state.wm.config.output.get(&name).cloned().unwrap_or_default();
                        let mut back = now.clone();
                        back.hdr = None;
                        state.wm.config.output.insert(name.clone(), back.clone());
                        if let Err(e) = B::reconfigure(state, &name, &now, &back) {
                            tracing::warn!("{e}");
                        }
                    }
                    smithay::reexports::calloop::timer::TimeoutAction::Drop
                });
                return Ok(Value::Bool(true));
            }
            let c = crate::config::OutputConf { hdr: on, hdr_brightness: bright, ..Default::default() };
            state.apply_screens(vec![(name, c)])?;
            Ok(Value::Bool(true))
        }
        // (the HDR that was switched on to be tried stays: written to outputs.toml now)
        "hdr-keep" => {
            let Some(name) = crate::hdr::trial_end().then(|| req["output"].as_str().map(String::from)).flatten() else {
                return Ok(Value::Bool(false));
            };
            let bright = state.wm.config.output.get(&name).and_then(|c| c.hdr_brightness);
            let c = crate::config::OutputConf { hdr: Some(true), hdr_brightness: bright, ..Default::default() };
            state.apply_screens(vec![(name, c)])?;
            Ok(Value::Bool(true))
        }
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
            // (ones of Bedrock's never picked up (the caller gave up waiting) gone after a minute;
            // one not written whole removed at once (#561))
            if let Ok(rd) = std::fs::read_dir(&dir) {
                let mine = format!("bedrock-shot-{}-", std::process::id());
                for e in rd.flatten() {
                    let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(60));
                    if old && e.file_name().to_string_lossy().starts_with(&mine) {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
            if let Err(e) = f.write_all(&out) {
                let _ = std::fs::remove_file(&path);
                return Err(e.to_string());
            }
            Ok(json!({ "path": path, "w": size.w, "h": size.h }))
        }
        "keyboard_layout" | "keyboard-layout" => Ok(state.ipc_keyboard()),
        // (the keys in force: the shortcut sheet lists these, not a keymap Bedrock may not have (#29))
        // (with a tap of Super, which works in Desktop mode: it was in no list (#897))
        "binds" => {
            let tap = state.wm.super_tap.iter().filter(|_| state.wm.desk.on).map(|a| json!({ "key": "Super", "action": a, "tap": true }));
            Ok(Value::Array(crate::config::binds_text(&state.wm.config).into_iter().map(|(k, a)| json!({ "key": k, "action": a })).chain(tap).collect()))
        }
        "mode" => Ok(json!({ "mode": state.wm.mode_here().name() })),
        // (HDMI scaling: Settings wrote its file, or asks what the screens can do)
        "underscan" => Ok(B::underscan(state)),
        // (apps' global shortcuts: which have which, and what Monolith's window says that asks you
        // about them (shortcuts.rs))
        what if what.starts_with("app-shortcuts") => {
            let what = what.to_string();
            state.ipc_shortcuts(&what, req)
        }
        // (the captures of screens and windows going on (share.rs))
        "shares" => Ok(state.ipc_shares()),
        // (its memory, in kB: mem.rs says what each number is)
        "mem" => Ok(crate::mem::report()),
        // (free memory handed back now, as when the desktop goes quiet: the kB)
        #[cfg(feature = "memprof")]
        "mem-prof" => Ok(Value::String(crate::memprof::dump("bedrock"))),
        "mem-rest" => Ok(json!({ "given_back": crate::mem::rest() })),
        // (code read once let go of now, as at a quiet turn: on its own thread; `mem` says how much)
        "code-rest" => {
            crate::mem::code_rest_aside();
            Ok(json!({ "started": true }))
        }
        // (the pointer's picture now: a shape's name, "surface" for an app's own, "hidden")
        "cursor" => Ok(json!({ "cursor": match &state.cursor_status {
            smithay::input::pointer::CursorImageStatus::Named(i) => i.name(),
            smithay::input::pointer::CursorImageStatus::Surface(_) => "surface",
            smithay::input::pointer::CursorImageStatus::Hidden => "hidden",
        }, "theme": crate::cursor::in_use().0, "size": crate::cursor::in_use().1, "away": state.extras.pointer_away })),
        // (where the pointer is and what it's on: for a report that its picture is wrong)
        "pointer" => Ok(state.ipc_pointer()),
        // (each magnified screen: how far in it is now, and where that's going)
        "zoom" => Ok(json!({ "zoom": crate::zoom::levels().into_iter().map(|(n, now, want)| json!({ "screen": n, "now": now, "want": want })).collect::<Vec<_>>() })),
        "fps" => {
            let win = state.wm.focused;
            Ok(state.wm.ipc.frames.say(win, Instant::now()))
        }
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
                    // (a number out of range, or a screen that isn't there (unplugged since it was
                    // picked): refused, nothing changed. Another screen's workspace was switched,
                    // and the answer said it worked (#57, #151))
                    if n < 1 || n as usize > crate::layout::WORKSPACES {
                        return Err(format!("workspace-switch: a number 1-{}", crate::layout::WORKSPACES));
                    }
                    let s = match req["output"].as_str() {
                        Some(o) => state.wm.screens.iter().position(|x| x.name == o).ok_or_else(|| format!("workspace-switch: no screen {o:?}"))?,
                        None => state.wm.screen,
                    };
                    state.switch_workspace(s, n as usize - 1);
                    Ok(Value::Null)
                }
                // (a window given as a number: taken as that window. Any other "window" that isn't
                // one is refused: it fell through to the plain action, which closed or minimized
                // the focused window instead (#150))
                "window-focus" | "window-minimize" | "window-close" if !req["window"].is_null() && !req["window"].is_string() && req["window"].as_u64().is_none() => Err(format!("{action}: \"window\" isn't a window")),
                "window-focus" | "window-minimize" | "window-close" if req["window"].is_string() || req["window"].as_u64().is_some() => {
                    let num = req["window"].as_u64().map(|n| format!("win-{n}"));
                    let w = num.as_deref().or_else(|| req["window"].as_str()).unwrap_or_default();
                    if action == "window-close" {
                        let id: u64 = w.trim_start_matches("win-").parse().map_err(|_| "no such window")?;
                        let e = state.wm.windows.get(&id).cloned().ok_or("no such window")?;
                        crate::wm::close(&e);
                        return Ok(Value::Null);
                    }
                    state.wm_action(&format!("{action} {w}")).map(|_| Value::Null)
                }
                // (none named: refused; "mode " was the next mode (#553))
                "mode-set" if req["mode"].as_str().is_some_and(|m| m.trim().is_empty()) => Err("mode-set: which mode?".into()),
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
    let sub = req["cmd"] == "subscribe";
    // (a subscription waits as long as it takes: three quiet seconds ended it, as if done (#12))
    let _ = s.set_read_timeout(if sub { None } else { Some(Duration::from_secs(3)) });
    if s.write_all(format!("{req}\n").as_bytes()).is_err() {
        return 1;
    }
    let mut r = BufReader::new(s);
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            return if sub { 0 } else { 1 };
        }
        // (a reply cut short or not JSON: an error, not a quiet success (#558))
        let v: Value = match serde_json::from_str(line.trim()) {
            Ok(v) if line.ends_with('\n') => v,
            _ if sub => continue,
            _ => {
                eprintln!("bedrock: the reply was cut short or not understood");
                return 1;
            }
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_of_the_window_in_use_and_its_busiest_surface() {
        let mut f = Frames::default();
        let t0 = Instant::now();
        assert!(!f.on());
        assert_eq!(f.say(Some(1), t0)["fps"], 0.0);
        assert!(f.on());
        for i in 0..=144u64 {
            f.drew(1, 7, t0 + Duration::from_micros(i * 6944));
            if i % 10 == 0 {
                f.drew(1, 8, t0 + Duration::from_micros(i * 6944));
            }
        }
        let v = f.say(Some(1), t0 + Duration::from_secs(1));
        assert!((v["fps"].as_f64().unwrap() - 144.0).abs() < 0.5, "{v}");
        assert!((v["ms"].as_f64().unwrap() - 6.94).abs() < 0.05, "{v}");
        assert_eq!(v["times"].as_array().unwrap().len(), 120);
        // (another window in use: none of the last one's)
        assert_eq!(f.say(Some(2), t0 + Duration::from_secs(1))["fps"], 0.0);
        // (nothing drawn for a while: not the old number)
        f.drew(2, 7, t0);
        assert_eq!(f.say(Some(2), t0 + Duration::from_secs(3))["fps"], 0.0);
    }

    #[test]
    fn typing_never_says_which_key() {
        let (a, mut b) = UnixStream::pair().unwrap();
        b.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let mut ipc = Ipc::default();
        ipc.typing.push(Sub::new(a, Vec::new(), 1));
        for (c, d) in [(30, true), (30, false), (57, true), (28, true), (272, true), (115, true), (44, true)] { ipc.key(c, d); }
        let mut buf = [0u8; 4096];
        let n = b.read(&mut buf).unwrap();
        let l: Vec<Value> = String::from_utf8_lossy(&buf[..n]).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(l.iter().map(|v| v["key"].as_str().unwrap()).collect::<Vec<_>>(), ["key", "key", "space", "enter", "key"]);
        assert!(l.iter().all(|v| v.as_object().unwrap().len() == 3 && v["code"].is_null()));
        drop(b);
        for _ in 0..3 { ipc.key(30, true); }
        assert!(ipc.typing.is_empty());
    }

    #[test]
    fn only_the_keys_asked_for_are_told() {
        let (a, mut b) = UnixStream::pair().unwrap();
        a.set_nonblocking(true).unwrap();
        b.set_nonblocking(true).unwrap();
        let mut ipc = Ipc::default();
        ipc.keys.push((Sub::new(a, Vec::new(), 1), vec![30, 272]));
        ipc.key(31, true);
        ipc.key(30, true);
        ipc.key(272, false);
        let mut buf = [0u8; 512];
        let n = b.read(&mut buf).unwrap();
        let said = String::from_utf8_lossy(&buf[..n]).to_string();
        assert_eq!(said.lines().count(), 2, "{said}");
        assert!(said.contains("30") && said.contains("272") && !said.contains("31"));
        // (gone: forgotten)
        drop(b);
        ipc.key(30, true);
        ipc.key(30, false);
        assert!(ipc.keys.is_empty());
    }
}
