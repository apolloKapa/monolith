//! Chisel, an autoclicker for Linux. This file: the command line, the settings' file, and the
//! socket one Chisel is spoken to by (`chisel toggle` on a shortcut of your desktop's).

mod engine;
mod keys;
mod window;

use engine::{COUNT, Conf, LEFT, Msg, STATE, Spot, WINDOW_DELAY, Why};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

const HELP: &str = "Chisel, an autoclicker

  chisel            open the window
  chisel toggle     start clicking, or stop (put this on a keyboard shortcut)
  chisel start      start clicking, as set in the window
  chisel stop       stop
  chisel status     what it's doing
  chisel --version  which version this is";

/// what one Chisel is told by another
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order { Toggle, Start, Stop, Show }

fn settings_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("chisel/settings.json")
}
fn kept() -> Value { std::fs::read_to_string(settings_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default() }
/// what was set, and the screen its place is on
pub fn read() -> (Conf, String) {
    let v = kept();
    (Conf::of(&v), v["place"]["screen"].as_str().unwrap_or("").to_string())
}
/// the key that starts and stops it
pub fn read_key() -> Option<keys::Key> { keys::Key::read(kept()["key"].as_str()?) }
pub fn keep(c: Conf, screen: &str, key: Option<&keys::Key>) {
    let mut v = c.to();
    if let Some(k) = key { v["key"] = k.name().into(); }
    v["place"]["screen"] = screen.into();
    let p = settings_path();
    let Some(dir) = p.parent() else { return };
    // (whole or not at all)
    let tmp = p.with_extension("new");
    if std::fs::create_dir_all(dir).is_ok() && std::fs::write(&tmp, format!("{v:#}\n")).is_ok() { let _ = std::fs::rename(&tmp, &p); }
}
/// the place to click at, on its screen; Err: that screen isn't here
pub fn spot(c: &Conf, screen: &str) -> Result<Option<Spot>, Why> {
    if !c.fixed { return Ok(None); }
    let all = engine::screens();
    let s = all.iter().find(|s| s.0 == screen).or(if screen.is_empty() { all.first() } else { None }).ok_or(Why::NoAim)?;
    Ok(Some(Spot { screen: s.0.clone(), size: s.1, at: c.at }))
}
pub fn why(w: Why) -> &'static str {
    match w {
        Why::NoWay => "No way to click here: see \"Clicks don't go out\" in the read-me",
        Why::Lost => "The clicks stopped going out",
        Why::NoAim => "It can't click at a set place here",
    }
}

fn socket_path() -> Option<PathBuf> { std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("chisel.sock")) }
/// the Chisel that's running told `word`; what it answered (None: none is)
fn say(word: &str) -> Option<String> {
    let mut s = UnixStream::connect(socket_path()?).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    s.write_all(word.as_bytes()).ok()?;
    s.shutdown(std::net::Shutdown::Write).ok()?;
    let mut t = String::new();
    s.read_to_string(&mut t).ok()?;
    Some(t)
}
fn status() -> String {
    match STATE.load(Ordering::Relaxed) {
        1 => format!("starts in {} s", LEFT.load(Ordering::Relaxed)),
        2 => format!("clicking: {} so far", COUNT.load(Ordering::Relaxed)),
        _ => "stopped".into(),
    }
}
/// orders from other Chisels (`wake`: called after each)
pub fn listen(tx: Sender<Order>, wake: impl Fn() + Send + 'static) {
    let Some(p) = socket_path() else { return };
    // (one left behind by a Chisel that's gone: nobody answered at it)
    let _ = std::fs::remove_file(&p);
    let Ok(l) = UnixListener::bind(&p) else { return };
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut word = String::new();
            let _ = (&mut s).take(32).read_to_string(&mut word);
            let order = match word.trim() { "toggle" => Some(Order::Toggle), "start" => Some(Order::Start), "stop" => Some(Order::Stop), "show" => Some(Order::Show), _ => None };
            if let Some(o) = order { let _ = tx.send(o); wake(); }
            let _ = s.write_all(status().as_bytes());
        }
    });
}
fn hush() { if let Some(p) = socket_path() { let _ = std::fs::remove_file(p); } }

/// clicking without a window: until it's told to stop, or is done
fn bare() -> i32 {
    let (c, screen) = read();
    let place = match spot(&c, &screen) { Ok(s) => s, Err(w) => { eprintln!("chisel: {}", why(w)); return 1; } };
    let (otx, orders): (Sender<Order>, Receiver<Order>) = channel();
    listen(otx, || {});
    let (tx, rx) = channel();
    let run = engine::start(c, place, tx);
    let code = loop {
        if let Ok(Order::Toggle | Order::Stop) = orders.try_recv() { break 0; }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(Msg::Ended(None)) => break 0,
            Ok(Msg::Ended(Some(w))) => { eprintln!("chisel: {}", why(w)); break 1; }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break 0,
            _ => {}
        }
    };
    drop(run);
    hush();
    code
}
/// the same in a program of its own, so the shortcut that started it is done at once
fn bare_apart() -> i32 {
    use std::os::unix::process::CommandExt;
    let Ok(me) = std::env::current_exe() else { return 1 };
    let mut c = std::process::Command::new(me);
    c.arg("--clicks").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).process_group(0);
    c.spawn().map_or(1, |_| 0)
}

fn main() {
    let first = std::env::args().nth(1).unwrap_or_default();
    std::process::exit(match first.as_str() {
        "" | "show" => if say("show").is_some_and(|_| true) { 0 } else { let (c, screen) = read(); let r = window::open(c, screen); hush(); r },
        "toggle" | "start" => if say(&first).is_some() { 0 } else { bare_apart() },
        "stop" => { say("stop"); 0 }
        "status" => { println!("{}", say("status").unwrap_or_else(|| "stopped".into())); 0 }
        "--clicks" => bare(),
        "-v" | "--version" => { println!("Chisel {}", env!("CARGO_PKG_VERSION")); 0 }
        "-h" | "--help" => { println!("{HELP}"); 0 }
        _ => { eprintln!("{HELP}"); 2 }
    });
}

/// from the window: time to get the pointer where the clicks should go
pub fn from_window(mut c: Conf) -> Conf { if !c.fixed { c.delay = c.delay.max(WINDOW_DELAY); } c }
