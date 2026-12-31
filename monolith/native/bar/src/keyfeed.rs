//! Keys and mouse buttons pressed in whatever app is in use, for the keys on screen (gamehud.rs), and
//! how often its window draws. No program is told these on Wayland, so: Bedrock tells the keys asked
//! for and no others (and none while locked), and the frame rate; elsewhere the keyboard is read
//! itself (/dev/input), which only a user in the `input` group may, and the kernel is asked to hand
//! over nothing but those keys. Nothing is read, kept or counted besides them.

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use calloop::channel::Sender;

use crate::gamehud::Fps;

#[derive(Debug)]
pub enum Msg {
    Key(u32, bool),
    /// the reader stopped or started again: no key is known to be held
    LetGo,
    /// where the mouse is, on the whole desktop (`pointer`), or how far it moved
    At(f64, f64),
    By(f64, f64),
    /// the window in use's frames (None: they can't be told here)
    Fps(Option<Fps>),
}

/// where the keys come from now: 0 nowhere yet, 1 Bedrock, 2 the keyboard itself, 3 not allowed to read it
pub static SOURCE: AtomicU8 = AtomicU8::new(0);

/// a Bedrock from before it told frames: it's been asked
pub static NO_FRAMES: AtomicBool = AtomicBool::new(false);

/// a thread that goes on until this is dropped
pub struct Feed(Arc<AtomicBool>);
impl Drop for Feed { fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); } }

fn socket() -> Option<UnixStream> {
    if !crate::umbriel::bedrock() { return None; }
    let (rt, wd) = (std::env::var("XDG_RUNTIME_DIR").ok()?, std::env::var("WAYLAND_DISPLAY").ok()?);
    let s = UnixStream::connect(format!("{rt}/bedrock-{}.sock", wd.rsplit('/').next().unwrap_or(&wd))).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(250))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    Some(s)
}

/// a line of its answer; None: nothing in time. Err: it's gone
fn line(r: &mut BufReader<UnixStream>, buf: &mut String) -> Result<Option<serde_json::Value>, ()> {
    match r.read_line(buf) {
        Ok(0) => Err(()),
        Ok(_) => { let v = serde_json::from_str(buf).ok(); buf.clear(); Ok(v) }
        // (what came of the line so far stays in `buf`)
        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => Ok(None),
        Err(_) => Err(()),
    }
}

/// an answer waited for, two seconds at most
fn answer(r: &mut BufReader<UnixStream>, buf: &mut String) -> Option<serde_json::Value> { for _ in 0..8 { if let Some(v) = line(r, buf).ok()? { return Some(v); } } None }

/// these keys told as they go down and up
pub fn keys(codes: Vec<u32>, tx: Sender<Msg>) -> Feed {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || while !s.load(Ordering::Relaxed) {
        // (a Bedrock from before 8.3.0 tells of 32 keys at most: the first ones)
        if !from_bedrock(&codes, false, &tx, &s, None) && !(codes.len() > 32 && from_bedrock(&codes[..32], false, &tx, &s, None)) { from_devices(&codes, &tx, &s); }
        if tx.send(Msg::LetGo).is_err() { return; }
        // (it went away: a moment, then again)
        for _ in 0..8 { if s.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(250)); }
    });
    Feed(stop)
}

/// that a key was pressed, for keyboard sounds (keysounds.rs). Bedrock says only that: a letter, or
/// the space bar, Enter, Backspace, never which (told here as 57, 28, 14 and 200 to 204). Elsewhere
/// the keyboard itself, all of its keys but the volume's and the power's
pub fn typing(tx: Sender<Msg>) -> Feed {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || while !s.load(Ordering::Relaxed) {
        if !typing_bedrock(&tx, &s) { from_devices(&(1..=127).filter(|c| !(112..=116).contains(c)).collect::<Vec<u32>>(), &tx, &s); }
        if tx.send(Msg::LetGo).is_err() { return; }
        for _ in 0..8 { if s.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(250)); }
    });
    Feed(stop)
}
/// false: not Bedrock, or one from before it told of typing
fn typing_bedrock(tx: &Sender<Msg>, stop: &AtomicBool) -> bool {
    let Some(mut s) = socket() else { return false };
    let Ok(c) = s.try_clone() else { return false };
    let mut r = BufReader::new(c);
    let mut buf = String::new();
    if s.write_all(b"{\"cmd\":\"watch-typing\"}\n").is_err() || !answer(&mut r, &mut buf).is_some_and(|v| v["ok"] == "typing") { return false; }
    SOURCE.store(1, Ordering::Relaxed);
    let mut n = 0;
    while !stop.load(Ordering::Relaxed) {
        match line(&mut r, &mut buf) {
            Ok(Some(v)) if v["event"] == "typing" => {
                let down = v["down"] == true;
                n += down as u32;
                let code = match v["key"].as_str() { Some("space") => 57, Some("enter") => 28, Some("back") => 14, _ => 200 + n * 3 % 5 };
                if tx.send(Msg::Key(code, down)).is_err() { return true; }
            }
            Ok(_) => {}
            Err(()) => return true,
        }
    }
    true
}

/// where the mouse is, for the cat that follows it (catreal.rs): asked for while it's shown, 30 times
/// a second while the mouse moves and 8 when it doesn't. Bedrock and Hyprland say where it is;
/// elsewhere the mouse itself how far it moved, if it may be read
pub fn pointer(tx: Sender<Msg>) -> Feed {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || while !s.load(Ordering::Relaxed) {
        let mut sock = socket().and_then(|w| { let c = w.try_clone().ok()?; Some((w, BufReader::new(c))) });
        let (mut buf, mut last, mut moved) = (String::new(), None, std::time::Instant::now());
        while !s.load(Ordering::Relaxed) {
            let at = match &mut sock {
                Some((w, r)) => (|| { w.write_all(b"{\"cmd\":\"pointer\"}\n").ok()?; let v = answer(r, &mut buf)?; Some((v["ok"]["x"].as_f64()?, v["ok"]["y"].as_f64()?)) })(),
                None if crate::hypr::here() => crate::hypr::cursor_pos(),
                None => None,
            };
            let Some(at) = at else { break };
            if last != Some(at) { last = Some(at); moved = std::time::Instant::now(); if tx.send(Msg::At(at.0, at.1)).is_err() { return; } }
            std::thread::sleep(Duration::from_millis(if moved.elapsed() < Duration::from_secs(1) { 33 } else { 125 }));
        }
        if sock.is_none() && !crate::hypr::here() { from_mice(&tx, &s); }
        for _ in 0..8 { if s.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(250)); }
    });
    Feed(stop)
}
/// how far the mice moved, from the mice themselves (nothing where they may not be read)
fn from_mice(tx: &Sender<Msg>, stop: &AtomicBool) {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let there = names();
    let mut mice: Vec<std::fs::File> = Vec::new();
    for n in &there {
        let n = n.to_string_lossy();
        // (what moves by itself, both ways)
        if !n.starts_with("event") || std::fs::read_to_string(format!("/sys/class/input/{n}/device/capabilities/rel")).ok().and_then(|r| u64::from_str_radix(r.split_whitespace().last()?, 16).ok()).is_none_or(|b| b & 3 != 3) { continue; }
        if let Ok(f) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(format!("/dev/input/{n}")) { still_keys(f.as_raw_fd()); mice.push(f); }
    }
    let (mut looked, mut sent) = (std::time::Instant::now(), std::time::Instant::now());
    let (mut x, mut y) = (0i32, 0i32);
    let mut buf = [0u8; EVENT * 64];
    while !stop.load(Ordering::Relaxed) {
        if looked.elapsed() > Duration::from_secs(3) { looked = std::time::Instant::now(); if names() != there { return; } }
        let mut fds: Vec<libc::pollfd> = mice.iter().map(|d| libc::pollfd { fd: d.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, if (x, y) == (0, 0) { 250 } else { 20 }) } < 0 { continue; }
        for (i, f) in fds.iter().enumerate() {
            if f.revents == 0 { continue; }
            match mice[i].read(&mut buf) {
                Ok(0) => return,
                Ok(n) => for e in buf[..n].chunks_exact(EVENT) { match event(e) { (2, 0, v) => x = x.saturating_add(v), (2, 1, v) => y = y.saturating_add(v), _ => {} } },
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
                Err(_) => return,
            }
        }
        if (x, y) != (0, 0) && sent.elapsed() > Duration::from_millis(16) {
            if tx.send(Msg::By(x as f64, y as f64)).is_err() { return; }
            (x, y, sent) = (0, 0, std::time::Instant::now());
        }
    }
}

/// what's told while one of the bar's small menus is open: Escape, and the mouse's buttons
pub const ESCAPE: u32 = 1;
pub const BUTTONS: [u32; 3] = [0x110, 0x111, 0x112];
/// told until this is dropped, and at once no more then: its line to Bedrock is shut
pub struct Outside(Arc<AtomicBool>, Arc<std::sync::Mutex<Option<UnixStream>>>);
impl Drop for Outside {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.1.lock() { if let Some(s) = s.take() { let _ = s.shutdown(std::net::Shutdown::Both); } }
    }
}
/// Escape and the mouse's buttons told, wherever they go (Bedrock only): a menu open without the
/// keyboard, clicks going past it, closes on them. Escape doesn't reach the window meanwhile.
/// `LetGo`: Bedrock doesn't tell
pub fn outside(tx: Sender<Msg>) -> Outside {
    let (stop, sock) = (Arc::new(AtomicBool::new(false)), Arc::new(std::sync::Mutex::new(None)));
    let (s, k) = (stop.clone(), sock.clone());
    std::thread::spawn(move || {
        let codes = [ESCAPE, BUTTONS[0], BUTTONS[1], BUTTONS[2]];
        if !from_bedrock(&codes, true, &tx, &s, Some(&k)) && !s.load(Ordering::Relaxed) { let _ = tx.send(Msg::LetGo); }
    });
    Outside(stop, sock)
}

/// false: not Bedrock, or one from before it told keys
fn from_bedrock(codes: &[u32], take: bool, tx: &Sender<Msg>, stop: &AtomicBool, keep: Option<&std::sync::Mutex<Option<UnixStream>>>) -> bool {
    let Some(mut s) = socket() else { return false };
    let Ok(c) = s.try_clone() else { return false };
    if let Some(k) = keep {
        let Ok(mut k) = k.lock() else { return false };
        if stop.load(Ordering::Relaxed) { return true; }
        *k = s.try_clone().ok();
    }
    let mut r = BufReader::new(c);
    let mut buf = String::new();
    if s.write_all(format!("{}\n", serde_json::json!({ "cmd": "watch-keys", "codes": codes, "take": take })).as_bytes()).is_err() { return false; }
    if !answer(&mut r, &mut buf).is_some_and(|v| v["ok"].is_array()) { return false; }
    SOURCE.store(1, Ordering::Relaxed);
    while !stop.load(Ordering::Relaxed) {
        match line(&mut r, &mut buf) {
            Ok(Some(v)) if v["event"] == "key" => if let (Some(c), Some(d)) = (v["code"].as_u64(), v["down"].as_bool()) { if tx.send(Msg::Key(c as u32, d)).is_err() { return true; } },
            Ok(_) => {}
            Err(()) => return true,
        }
    }
    true
}

/// the frames of the window in use, twice a second. Not Bedrock: said once that it can't be told
pub fn frames(tx: Sender<Msg>) -> Feed {
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || while !s.load(Ordering::Relaxed) {
        let mut told = false;
        if let Some((mut w, c)) = socket().and_then(|w| { let c = w.try_clone().ok()?; Some((w, c)) }) {
            let mut r = BufReader::new(c);
            let mut buf = String::new();
            while !s.load(Ordering::Relaxed) {
                if w.write_all(b"{\"cmd\":\"fps\"}\n").is_err() { break; }
                let Some(v) = answer(&mut r, &mut buf) else { break };
                let Some(f) = v["ok"].as_object() else { break };
                told = true;
                NO_FRAMES.store(false, Ordering::Relaxed);
                let n = |k: &str| f.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                let times = f.get("times").and_then(|t| t.as_array()).into_iter().flatten().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
                if tx.send(Msg::Fps(Some(Fps { fps: n("fps"), ms: n("ms"), times }))).is_err() { return; }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        if s.load(Ordering::Relaxed) { return; }
        if tx.send(Msg::Fps(None)).is_err() { return; }
        // (a Bedrock from before this, or another desktop: that won't change before the next login)
        if !told { NO_FRAMES.store(true, Ordering::Relaxed); return; }

        std::thread::sleep(Duration::from_secs(1));
    });
    Feed(stop)
}

// ── the keyboard itself ──

/// what the kernel says of a key: the time, the kind, which, and 1 down, 0 up, 2 held
const EVENT: usize = std::mem::size_of::<libc::timeval>() + 8;
fn event(b: &[u8]) -> (u16, u16, i32) {
    let t = std::mem::size_of::<libc::timeval>();
    (u16::from_ne_bytes([b[t], b[t + 1]]), u16::from_ne_bytes([b[t + 2], b[t + 3]]), i32::from_ne_bytes([b[t + 4], b[t + 5], b[t + 6], b[t + 7]]))
}

/// a request to the device, that reads `len` bytes from it
fn ask(nr: u32, len: usize) -> u64 {
    #[cfg(target_os = "linux")] let read = 2u64 << 30;
    #[cfg(not(target_os = "linux"))] let read = 0x4000_0000u64;
    read | (len as u64) << 16 | (b'E' as u64) << 8 | nr as u64
}

/// whether it has any of these keys at all
fn has_any(fd: i32, codes: &[u32]) -> bool {
    let mut bits = [0u8; 96];
    if unsafe { libc::ioctl(fd, ask(0x21, bits.len()) as _, bits.as_mut_ptr()) } < 0 { return false; }
    codes.iter().any(|c| bits.get(*c as usize / 8).is_some_and(|b| b & 1 << (c % 8) != 0))
}

/// what the kernel hands over of one kind of event: only these (as bits)
#[cfg(target_os = "linux")]
fn mask(fd: i32, kind: u32, bits: &[u8]) {
    #[repr(C)]
    struct Mask { kind: u32, size: u32, codes: u64 }
    let m = Mask { kind, size: bits.len() as u32, codes: bits.as_ptr() as u64 };
    let nr = 1u64 << 30 | (std::mem::size_of::<Mask>() as u64) << 16 | (b'E' as u64) << 8 | 0x93;
    unsafe { libc::ioctl(fd, nr as _, &m) };
}
/// a mouse's movement alone: no button, and no key where it's part of a keyboard
#[cfg(target_os = "linux")]
fn still_keys(fd: i32) { mask(fd, 1, &[0u8; 96]); for kind in [3, 4, 17] { mask(fd, kind, &[0u8; 8]); } }
#[cfg(not(target_os = "linux"))]
fn still_keys(_: i32) {}
/// only these keys handed over by the kernel: no other key pressed, no mouse movement
#[cfg(target_os = "linux")]
fn only(fd: i32, codes: &[u32]) {
    let set = |kind: u32, bits: &[u8]| mask(fd, kind, bits);
    let mut keys = [0u8; 96];
    for c in codes { if let Some(b) = keys.get_mut(*c as usize / 8) { *b |= 1 << (c % 8); } }
    set(1, &keys);
    // (movement, positions, scan codes, lights)
    for kind in [2, 3, 4, 17] { set(kind, &[0u8; 8]); }
}
#[cfg(not(target_os = "linux"))]
fn only(_: i32, _: &[u32]) {}

/// what the system says of a device's keys: groups of bits in hex, the highest first. So the ones
/// without any of these aren't opened at all (each takes a while to open and close)
fn listed(s: &str, codes: &[u32]) -> bool {
    let w: Vec<u64> = s.split_whitespace().rev().map(|x| u64::from_str_radix(x, 16).unwrap_or(0)).collect();
    let n = usize::BITS;
    codes.iter().any(|c| w.get((c / n) as usize).is_some_and(|b| b & 1 << (c % n) != 0))
}

/// the devices with any of these keys, and whether some couldn't be opened for want of permission
fn devices(codes: &[u32]) -> (Vec<(std::path::PathBuf, std::fs::File)>, bool) {
    use std::os::unix::fs::OpenOptionsExt;
    let (mut out, mut barred) = (Vec::new(), false);
    for e in std::fs::read_dir("/dev/input").into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("event") { continue; }
        if std::fs::read_to_string(format!("/sys/class/input/{name}/device/capabilities/key")).is_ok_and(|s| !listed(&s, codes)) { continue; }
        match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(e.path()) {
            Ok(f) => if has_any(f.as_raw_fd(), codes) { only(f.as_raw_fd(), codes); out.push((e.path(), f)); },
            Err(e) => barred |= e.kind() == std::io::ErrorKind::PermissionDenied,
        }
    }
    (out, barred)
}

fn names() -> Vec<std::ffi::OsString> { let mut l: Vec<_> = std::fs::read_dir("/dev/input").into_iter().flatten().flatten().map(|e| e.file_name()).collect(); l.sort(); l }

fn from_devices(codes: &[u32], tx: &Sender<Msg>, stop: &AtomicBool) {
    use std::io::Read;
    let there = names();
    let (mut devs, barred) = devices(codes);
    SOURCE.store(if devs.is_empty() && barred { 3 } else { 2 }, Ordering::Relaxed);
    let mut looked = std::time::Instant::now();
    let mut buf = [0u8; EVENT * 64];
    // (the same key on two keyboards: down as long as one holds it)
    let mut held: Vec<(usize, u16)> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        // (one plugged in or taken out: all of them opened again)
        if looked.elapsed() > Duration::from_secs(3) { looked = std::time::Instant::now(); if names() != there { return; } }
        let mut fds: Vec<libc::pollfd> = devs.iter().map(|d| libc::pollfd { fd: d.1.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, 250) };
        if n <= 0 { continue; }
        for (i, f) in fds.iter().enumerate() {
            if f.revents == 0 { continue; }
            match devs[i].1.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => for e in buf[..n].chunks_exact(EVENT) {
                    let (kind, code, v) = event(e);
                    if kind != 1 || v == 2 || !codes.contains(&(code as u32)) { continue; }
                    let others = held.iter().any(|h| h.1 == code && h.0 != i);
                    held.retain(|h| *h != (i, code));
                    if v == 1 { held.push((i, code)); }
                    if !others && tx.send(Msg::Key(code as u32, v == 1)).is_err() { return; }
                },
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
                // (unplugged)
                Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// the keyboard's own reader, on a made-up joystick no desktop listens to (needs /dev/uinput):
    /// told the button asked for, and not its other one
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "makes a device for a moment"]
    fn only_the_asked_keys_are_read() {
        use std::os::unix::fs::OpenOptionsExt;
        let mut u = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open("/dev/uinput").expect("no /dev/uinput");
        let (fd, io) = (u.as_raw_fd(), |nr: u64| 0x5500 | nr);
        let int = |nr: u64| 1u64 << 30 | 4 << 16 | 0x5500 | nr;
        unsafe {
            libc::ioctl(fd, int(100) as _, 1);
            for c in [0x2c0, 0x2c1] { libc::ioctl(fd, int(101) as _, c); }
        }
        let mut d = vec![0u8; 80 + 8 + 4 + 64 * 4 * 4];
        d[..17].copy_from_slice(b"monolith-key-test");
        u.write_all(&d).unwrap();
        assert_eq!(unsafe { libc::ioctl(fd, io(1) as _) }, 0);
        std::thread::sleep(Duration::from_millis(700));
        let (tx, rx) = calloop::channel::channel::<Msg>();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let t = std::thread::spawn(move || from_devices(&[0x2c0], &tx, &s));
        for _ in 0..40 { if SOURCE.load(Ordering::Relaxed) == 2 { break; } std::thread::sleep(Duration::from_millis(50)); }
        let mut put = |code: u16, v: i32| for (k, c, v) in [(1u16, code, v), (0, 0, 0)] {
            let mut b = vec![0u8; EVENT];
            let t = EVENT - 8;
            b[t..t + 2].copy_from_slice(&k.to_ne_bytes()); b[t + 2..t + 4].copy_from_slice(&c.to_ne_bytes()); b[t + 4..].copy_from_slice(&v.to_ne_bytes());
            u.write_all(&b).unwrap();
        };
        for (c, v) in [(0x2c1, 1), (0x2c0, 1), (0x2c1, 0), (0x2c0, 0)] { put(c, v); }
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
        let mut got = Vec::new();
        while let Ok(Msg::Key(c, d)) = rx.try_recv() { got.push((c, d)); }
        assert_eq!(got, [(0x2c0, true), (0x2c0, false)]);
        assert_eq!(SOURCE.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_kernel_event_is_read_right() {
        let mut b = vec![0u8; EVENT];
        let t = EVENT - 8;
        b[t..t + 2].copy_from_slice(&1u16.to_ne_bytes());
        b[t + 2..t + 4].copy_from_slice(&272u16.to_ne_bytes());
        b[t + 4..].copy_from_slice(&1i32.to_ne_bytes());
        assert_eq!(event(&b), (1, 272, 1));
        assert!(listed("3 0 0 0 0 0 0 0 0 0 0 0", &[0x2c0]) && !listed("3 0 0 0 0 0 0 0 0 0 0 0", &[32, 0x2c2]));
        assert!(listed("1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe", &[32]));
        #[cfg(target_os = "linux")]
        assert_eq!(ask(0x21, 96), 0x8060_4521);
    }
}
