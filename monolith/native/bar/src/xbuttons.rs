//! An X11 app's own maximise and minimise buttons on niri (Discord, Steam: apps that draw their
//! own title bar). X11 apps run there through xwayland-satellite, which passes on only full
//! screen: the buttons did nothing (unless satellite is built with Monolith's patch, niri extras).
//! The shell listens for the requests itself, as any X11 client may: an app asks by a message to
//! the root window (`_NET_WM_STATE` with the maximised atoms, ICCCM's `WM_CHANGE_STATE` to Iconic),
//! which goes to whoever watches the root's windows. What was asked, and the window's class and
//! title, go to deskwin.rs as an event ("XButton"), which finds niri's window and does it.
//!
//! The X11 protocol by hand (a handful of requests: no library for it). Nothing is connected
//! until satellite runs: niri starts it at the first connection, and the shell must not be that.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use calloop::channel::Sender;
use serde_json::json;

const WM_NAME: u32 = 39;
const WM_CLASS: u32 = 67;

struct X { s: UnixStream, seq: u16, root: u32, events: Vec<[u8; 32]> }

fn u16le(b: &[u8]) -> u16 { u16::from_le_bytes([b[0], b[1]]) }
fn u32le(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
fn pad(n: usize) -> usize { (4 - n % 4) % 4 }

impl X {
    fn connect(display: &str) -> Option<X> {
        let n: u32 = display.trim_start_matches(':').split('.').next()?.parse().ok()?;
        let mut s = UnixStream::connect(format!("/tmp/.X11-unix/X{n}")).ok()?;
        // (little-endian, protocol 11.0, no authorisation: satellite's server asks for none)
        s.write_all(&[0x6c, 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0]).ok()?;
        let mut head = [0u8; 8];
        s.read_exact(&mut head).ok()?;
        let mut rest = vec![0u8; u16le(&head[6..8]) as usize * 4];
        s.read_exact(&mut rest).ok()?;
        if head[0] != 1 || rest.len() < 32 { return None; }
        let vendor = u16le(&rest[16..18]) as usize;
        let formats = rest[21] as usize;
        let screen = 32 + vendor + pad(vendor) + formats * 8;
        if rest[20] == 0 || rest.len() < screen + 4 { return None; }
        Some(X { root: u32le(&rest[screen..screen + 4]), s, seq: 0, events: Vec::new() })
    }

    fn send(&mut self, req: &[u8]) -> Option<u16> {
        self.s.write_all(req).ok()?;
        self.seq = self.seq.wrapping_add(1);
        Some(self.seq)
    }

    /// the answer to request `seq` (None: an error); what arrives meanwhile is kept for later
    fn reply(&mut self, seq: u16) -> Option<Vec<u8>> {
        loop {
            let mut p = [0u8; 32];
            self.s.read_exact(&mut p).ok()?;
            match p[0] & 0x7f {
                0 => { if u16le(&p[2..4]) == seq { return None; } }
                1 => {
                    let mut all = p.to_vec();
                    let more = u32le(&p[4..8]) as usize * 4;
                    if more > 1 << 20 { return None; }
                    all.resize(32 + more, 0);
                    self.s.read_exact(&mut all[32..]).ok()?;
                    if u16le(&p[2..4]) == seq { return Some(all); }
                }
                _ => self.events.push(p),
            }
        }
    }

    fn atom(&mut self, name: &str) -> Option<u32> {
        let n = name.len();
        let mut r = vec![16u8, 0];
        r.extend(((8 + n + pad(n)) as u16 / 4).to_le_bytes());
        r.extend((n as u16).to_le_bytes());
        r.extend([0, 0]);
        r.extend(name.as_bytes());
        r.resize(8 + n + pad(n), 0);
        let seq = self.send(&r)?;
        let a = u32le(&self.reply(seq)?[8..12]);
        (a != 0).then_some(a)
    }

    /// a window's property, as bytes (up to 4 KiB of it)
    fn property(&mut self, window: u32, prop: u32) -> Option<Vec<u8>> {
        let mut r = vec![20u8, 0, 6, 0];
        for v in [window, prop, 0, 0, 1024] { r.extend(v.to_le_bytes()); }
        let seq = self.send(&r)?;
        let a = self.reply(seq)?;
        if a[1] != 8 { return None; }
        let n = (u32le(&a[16..20]) as usize).min(a.len() - 32);
        Some(a[32..32 + n].to_vec())
    }

    /// the next event (one kept while an answer was awaited first)
    fn event(&mut self) -> Option<[u8; 32]> {
        if !self.events.is_empty() { return Some(self.events.remove(0)); }
        loop {
            let mut p = [0u8; 32];
            self.s.read_exact(&mut p).ok()?;
            match p[0] & 0x7f {
                0 => {}
                // (an answer nobody waits for: read past)
                1 => { let mut skip = vec![0u8; (u32le(&p[4..8]) as usize * 4).min(1 << 20)]; self.s.read_exact(&mut skip).ok()?; }
                _ => return Some(p),
            }
        }
    }
}

/// whether xwayland-satellite runs for this display (its arguments name it)
fn satellite_runs(display: &str) -> Option<std::path::PathBuf> {
    for e in std::fs::read_dir("/proc").ok()?.flatten() {
        let p = e.path();
        if !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) { continue; }
        let Ok(comm) = std::fs::read_to_string(p.join("comm")) else { continue };
        if !comm.starts_with("xwayland-satell") { continue; }
        let Ok(cmd) = std::fs::read(p.join("cmdline")) else { continue };
        if cmd.split(|b| *b == 0).any(|a| a == display.as_bytes()) { return Some(p.join("exe")); }
    }
    None
}

/// satellite built with Monolith's patch does the buttons itself (the installer tells it apart
/// the same way)
fn does_buttons(exe: &std::path::Path) -> bool {
    let Ok(bin) = std::fs::read(exe) else { return false };
    let word = b"WM_CHANGE_STATE";
    bin.windows(word.len()).any(|w| w == word)
}

fn watch(display: &str, tx: &Sender<crate::niri::Event>) -> Option<()> {
    let mut x = X::connect(display)?;
    let state = x.atom("_NET_WM_STATE")?;
    let (vert, horz) = (x.atom("_NET_WM_STATE_MAXIMIZED_VERT")?, x.atom("_NET_WM_STATE_MAXIMIZED_HORZ")?);
    let change = x.atom("WM_CHANGE_STATE")?;
    let net_name = x.atom("_NET_WM_NAME");
    // the root's windows watched (SubstructureNotify): the apps' messages to the window manager come here too
    let mut r = vec![2u8, 0, 4, 0];
    for v in [x.root, 0x800, 0x8_0000] { r.extend(v.to_le_bytes()); }
    x.send(&r)?;
    loop {
        let e = x.event()?;
        if e[0] & 0x7f != 33 || e[1] != 32 { continue; }
        let (window, kind) = (u32le(&e[4..8]), u32le(&e[8..12]));
        let l = |i: usize| u32le(&e[12 + i * 4..16 + i * 4]);
        let what = if kind == state && [l(1), l(2)].iter().any(|a| *a == vert || *a == horz) { "max" }
            else if kind == change && l(0) == 3 { "min" } else { continue };
        let class = x.property(window, WM_CLASS).unwrap_or_default();
        let mut names = class.split(|b| *b == 0).map(|s| String::from_utf8_lossy(s).to_string());
        let (instance, class) = (names.next().unwrap_or_default(), names.next().unwrap_or_default());
        let title = net_name.and_then(|a| x.property(window, a)).filter(|t| !t.is_empty()).or_else(|| x.property(window, WM_NAME)).unwrap_or_default();
        let _ = tx.send(json!({ "XButton": { "kind": what, "instance": instance, "class": class, "title": String::from_utf8_lossy(&title) } }));
    }
}

/// niri only: the X11 apps' buttons listened for, from when satellite runs (and again if it's
/// started anew)
pub fn listen(tx: Sender<crate::niri::Event>) {
    let Ok(display) = std::env::var("DISPLAY") else { return };
    if !display.starts_with(':') { return; }
    let _ = std::thread::Builder::new().name("xbuttons".into()).spawn(move || loop {
        if let Some(exe) = satellite_runs(&display) {
            if does_buttons(&exe) { return; }
            watch(&display, &tx);
        }
        std::thread::sleep(Duration::from_secs(4));
    });
}
