//! Files (or text) dragged from an X11 app onto a Wayland one: the other way round from
//! crate::xdrag. An X11 app looks for X11 windows under the pointer and finds none over a Wayland
//! app, so nothing could be dropped there.
//!
//! While an X11 app drags something and the pointer is over a Wayland window (or the desktop), a
//! window of ours that can't be seen lies on top of the whole X11 screen. The app finds it, says
//! what it drags, and Bedrock offers that to the Wayland app under the pointer. An X11 client on a
//! thread of its own, as the other bridge: an app that doesn't answer holds up nothing.

use std::collections::VecDeque;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use smithay::reexports::calloop::channel::Sender as LoopSender;
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property,
    StackMode, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// how long the X11 app may take to hand over what it drags
const GIVE: Duration = Duration::from_secs(5);
/// how long the Wayland app may take to say it has it, and the X11 one to say it let go
const END: Duration = Duration::from_secs(15);
const DROP: Duration = Duration::from_secs(2);

/// our window on the X11 screen: never one of Bedrock's own (shell/x11.rs leaves it out)
pub static WINDOW: AtomicU32 = AtomicU32::new(0);

enum Ask {
    /// over a Wayland window (or the desktop), or over an X11 one again
    Over(bool),
    /// the Wayland app under the pointer takes it, or not
    Takes(bool),
    /// it wants the data, of this kind, written here
    Give(String, OwnedFd),
    /// the button was let go
    LetGo,
    /// the Wayland app has it (or wouldn't take it)
    Done(bool),
}

/// what the bridge tells Bedrock
pub enum Tell {
    /// an X11 app drags something
    Began,
    /// it found our window: what it drags, as Wayland names it
    Kinds(Vec<String>),
    /// it gave up (Escape), or ended
    Ended,
}

/// Bedrock's end
#[derive(Debug)]
pub struct XOut {
    asks: Sender<Ask>,
    wake: PipeWriter,
    over: bool,
    takes: bool,
}

/// the bridge's thread woken. Its pipe never waits: full (65536 wakes nobody read, the X11 server
/// stuck) it's woken already, and waiting there held up the whole desktop. False: the bridge is gone
fn wake(w: &mut PipeWriter) -> bool {
    match w.write(&[1]) {
        Ok(_) => true,
        Err(e) => e.kind() == std::io::ErrorKind::WouldBlock,
    }
}
/// (see `wake`)
fn never_waits(w: &PipeWriter) {
    unsafe {
        let fl = libc::fcntl(w.as_raw_fd(), libc::F_GETFL);
        if fl >= 0 {
            libc::fcntl(w.as_raw_fd(), libc::F_SETFL, fl | libc::O_NONBLOCK);
        }
    }
}

impl XOut {
    pub fn start(display: u32, tell: LoopSender<Tell>) -> Option<XOut> {
        let (asks, rx) = std::sync::mpsc::channel();
        let (woken, wake) = std::io::pipe().ok()?;
        never_waits(&wake);
        std::thread::Builder::new()
            .name("x11-out".into())
            .spawn(move || {
                if let Err(e) = Bridge::run(display, rx, woken, &tell) {
                    tracing::warn!("x11 drag out: {e}");
                }
                WINDOW.store(0, Ordering::Relaxed);
            })
            .ok()?;
        Some(XOut { asks, wake, over: false, takes: false })
    }

    fn ask(&mut self, a: Ask) {
        if self.asks.send(a).is_ok() {
            wake(&mut self.wake);
        }
    }

    pub fn over(&mut self, wayland: bool) {
        if self.over != wayland {
            self.over = wayland;
            self.ask(Ask::Over(wayland));
        }
    }

    pub fn takes(&mut self, yes: bool) {
        if self.takes != yes {
            self.takes = yes;
            self.ask(Ask::Takes(yes));
        }
    }

    pub fn give(&mut self, kind: String, to: OwnedFd) {
        self.ask(Ask::Give(kind, to));
    }

    pub fn let_go(&mut self) {
        self.over = false;
        self.takes = false;
        self.ask(Ask::LetGo);
    }

    pub fn done(&mut self, taken: bool) {
        self.ask(Ask::Done(taken));
    }
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndSelection, XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop,
        XdndFinished, XdndTypeList, XdndActionCopy, INCR, BEDROCK_DRAG,
    }
}

/// data being fetched from the X11 app for a Wayland one
struct Fetch {
    /// the window it was asked for with, its own: a late answer to an earlier one can't be taken
    /// for this one's (#779). None: not asked yet
    win: Option<u32>,
    target: u32,
    to: OwnedFd,
    since: Instant,
    /// it comes in pieces: what came so far
    pieces: Option<Vec<u8>>,
}

struct Bridge<'a> {
    conn: RustConnection,
    atoms: Atoms,
    me: u32,
    root: u32,
    shown: bool,
    /// the window the drag comes from, once it found ours
    source: Option<u32>,
    /// what it drags: as Wayland names it, and the X11 name to ask for
    kinds: Vec<(String, u32)>,
    takes: bool,
    /// let go of: when; the X11 app said so too; how it went
    let_go: Option<Instant>,
    dropped: bool,
    done: Option<bool>,
    fetches: VecDeque<Fetch>,
    tell: &'a LoopSender<Tell>,
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// the kinds a Wayland app knows: those named as it names them, and plain text under X11's own name
fn as_wayland(names: &[(String, u32)]) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = Vec::new();
    for (n, a) in names {
        if n.contains('/') && n.len() < 256 && !out.iter().any(|o| &o.0 == n) {
            out.push((n.clone(), *a));
        }
    }
    if let Some((_, a)) = names.iter().find(|n| n.0 == "UTF8_STRING") {
        for n in ["text/plain;charset=utf-8", "text/plain"] {
            if !out.iter().any(|o| o.0 == n) {
                out.push((n.into(), *a));
            }
        }
    }
    out.truncate(64);
    out
}

impl Bridge<'_> {
    fn run(display: u32, asks: Receiver<Ask>, mut woken: PipeReader, tell: &LoopSender<Tell>) -> Res<()> {
        let (conn, screen) = RustConnection::connect(Some(&format!(":{display}")))?;
        let atoms = Atoms::new(&conn)?.reply()?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        let me = conn.generate_id()?;
        let root = conn.setup().roots[screen].root;
        WINDOW.store(me, Ordering::Relaxed);
        // (input only: there is nothing of it to draw, and Wayland never hears of it)
        conn.create_window(0, me, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().override_redirect(1).event_mask(EventMask::PROPERTY_CHANGE))?;
        conn.change_property32(PropMode::REPLACE, me, atoms.XdndAware, AtomEnum::ATOM, &[5])?;
        let what = SelectionEventMask::SET_SELECTION_OWNER | SelectionEventMask::SELECTION_WINDOW_DESTROY | SelectionEventMask::SELECTION_CLIENT_CLOSE;
        conn.xfixes_select_selection_input(me, atoms.XdndSelection, what)?;
        conn.flush()?;
        let mut b = Bridge {
            conn, atoms, me, root, shown: false, source: None, kinds: Vec::new(), takes: false, let_go: None, dropped: false, done: None,
            fetches: VecDeque::new(), tell,
        };
        loop {
            while let Some(e) = b.conn.poll_for_event()? {
                b.event(e)?;
            }
            b.fetch()?;
            b.late()?;
            b.conn.flush()?;
            let on = |fd: i32| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let mut fds = [on(b.conn.stream().as_raw_fd()), on(woken.as_raw_fd())];
            let wait = if b.let_go.is_some() || !b.fetches.is_empty() { 100 } else { -1 };
            // Safety: two pollfds, ours
            let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, wait) };
            if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return Err(std::io::Error::last_os_error().into());
            }
            if n > 0 && fds[1].revents != 0 {
                let mut buf = [0u8; 256];
                if woken.read(&mut buf)? == 0 {
                    // (Bedrock let go of it)
                    return Ok(());
                }
                while let Ok(a) = asks.try_recv() {
                    b.asked(a)?;
                }
            }
        }
    }

    fn say(&self, win: u32, kind: u32, data: [u32; 5]) -> Res<()> {
        self.conn.send_event(false, win, EventMask::NO_EVENT, ClientMessageEvent::new(32, win, kind, data))?;
        Ok(())
    }

    /// whether it can be dropped here (said again whenever that changes: the pointer may rest)
    fn status(&self) -> Res<()> {
        let Some(s) = self.source else { return Ok(()) };
        let act = if self.takes { self.atoms.XdndActionCopy } else { 0 };
        // (2: every move told, not only those out of a rectangle)
        self.say(s, self.atoms.XdndStatus, [self.me, self.takes as u32 | 2, 0, 0, act])
    }

    fn show(&mut self, on: bool) -> Res<()> {
        if on {
            // (the whole X11 screen as it is now, above every window there)
            let g = self.conn.get_geometry(self.root)?.reply()?;
            let aux = ConfigureWindowAux::new().x(0).y(0).width(g.width as u32).height(g.height as u32).stack_mode(StackMode::ABOVE);
            self.conn.configure_window(self.me, &aux)?;
            if !self.shown {
                self.conn.map_window(self.me)?;
            }
        } else if self.shown {
            self.conn.unmap_window(self.me)?;
        }
        self.shown = on;
        Ok(())
    }

    /// the drag is over: everything of it forgotten
    fn clear(&mut self) -> Res<()> {
        self.show(false)?;
        self.source = None;
        self.kinds.clear();
        self.takes = false;
        self.let_go = None;
        self.dropped = false;
        self.done = None;
        // (what was still asked for never comes: its reader sees the end)
        while self.next_fetch()?.is_some() {}
        Ok(())
    }

    fn asked(&mut self, a: Ask) -> Res<()> {
        match a {
            Ask::Over(on) => self.show(on)?,
            Ask::Takes(yes) => {
                self.takes = yes;
                self.status()?;
            }
            Ask::Give(kind, to) => {
                if let Some(target) = self.kinds.iter().find(|k| k.0 == kind).map(|k| k.1) {
                    self.fetches.push_back(Fetch { win: None, target, to, since: Instant::now(), pieces: None });
                }
            }
            Ask::LetGo => self.let_go = Some(Instant::now()),
            Ask::Done(ok) => self.done = Some(ok),
        }
        Ok(())
    }

    /// let go of: the X11 app told how it went once the Wayland one is through, or after a while
    fn late(&mut self) -> Res<()> {
        let Some(since) = self.let_go else { return Ok(()) };
        let waited = since.elapsed();
        if self.dropped {
            if self.done.is_none() && waited < END || !self.fetches.is_empty() {
                return Ok(());
            }
            if let Some(s) = self.source {
                let ok = self.done == Some(true);
                self.say(s, self.atoms.XdndFinished, [self.me, ok as u32, if ok { self.atoms.XdndActionCopy } else { 0 }, 0, 0])?;
            }
            return self.clear();
        }
        // (it never said it let go here: it took the last answer for a no)
        if waited > DROP && self.fetches.is_empty() {
            self.clear()?;
        }
        Ok(())
    }

    fn event(&mut self, e: Event) -> Res<()> {
        match e {
            Event::XfixesSelectionNotify(n) if n.selection == self.atoms.XdndSelection => {
                if n.owner == x11rb::NONE {
                    // (let go of already: it only tidies up)
                    if self.let_go.is_none() {
                        self.clear()?;
                        let _ = self.tell.send(Tell::Ended);
                    }
                } else if n.owner != crate::xdrag::WINDOW.load(Ordering::Relaxed) {
                    self.clear()?;
                    let _ = self.tell.send(Tell::Began);
                }
            }
            Event::ClientMessage(m) if m.format == 32 && m.window == self.me => {
                let d = m.data.as_data32();
                if m.type_ == self.atoms.XdndEnter {
                    self.source = Some(d[0]);
                    let list: Vec<u32> = if d[1] & 1 != 0 {
                        let p = self.conn.get_property(false, d[0], self.atoms.XdndTypeList, AtomEnum::ATOM, 0, 256)?.reply();
                        p.ok().and_then(|p| p.value32().map(|v| v.collect())).unwrap_or_default()
                    } else {
                        d[2..5].iter().copied().filter(|a| *a != 0).collect()
                    };
                    let mut names = Vec::new();
                    for a in list {
                        if let Ok(n) = self.conn.get_atom_name(a)?.reply() {
                            names.push((String::from_utf8_lossy(&n.name).into_owned(), a));
                        }
                    }
                    self.kinds = as_wayland(&names);
                    let _ = self.tell.send(Tell::Kinds(self.kinds.iter().map(|k| k.0.clone()).collect()));
                } else if self.source != Some(d[0]) {
                    return Ok(());
                } else if m.type_ == self.atoms.XdndPosition {
                    self.status()?;
                } else if m.type_ == self.atoms.XdndDrop {
                    self.dropped = true;
                    self.let_go.get_or_insert_with(Instant::now);
                    // (out of the way at once: it lay over every X11 window, taking their clicks, until
                    // the Wayland app said it was through: a quarter of a minute when it never did.
                    // What's still to be read and said needs no window that shows)
                    self.show(false)?;
                }
                // (XdndLeave: over an X11 window again, or given up. What it drags is the same
                // when it comes back)
            }
            Event::SelectionNotify(n) if n.selection == self.atoms.XdndSelection => {
                if self.fetches.front().and_then(|f| f.win) != Some(n.requestor) {
                    // (an answer to one given up on already)
                } else if n.property == x11rb::NONE {
                    // (it won't give that kind: the reader sees the end, with nothing in it)
                    self.next_fetch()?;
                } else {
                    self.read()?;
                }
            }
            Event::PropertyNotify(p) if p.atom == self.atoms.BEDROCK_DRAG && p.state == Property::NEW_VALUE => {
                if self.fetches.front().is_some_and(|f| f.win == Some(p.window) && f.pieces.is_some()) {
                    self.read()?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// the first of them is through, or given up on: it and its window are gone
    fn next_fetch(&mut self) -> Res<Option<Fetch>> {
        let f = self.fetches.pop_front();
        if let Some(w) = f.as_ref().and_then(|f| f.win) {
            self.conn.destroy_window(w)?;
        }
        Ok(f)
    }

    /// the next of what the Wayland app wants, asked for; given up on when it doesn't come
    fn fetch(&mut self) -> Res<()> {
        while self.fetches.front().is_some_and(|f| f.win.is_some() && f.since.elapsed() > GIVE) {
            self.next_fetch()?;
        }
        if let Some(f) = self.fetches.front_mut().filter(|f| f.win.is_none()) {
            // (never shown, and inside ours: no window manager hears of it)
            let w = self.conn.generate_id()?;
            self.conn.create_window(0, w, self.me, -1, -1, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
            f.win = Some(w);
            f.since = Instant::now();
            self.conn.convert_selection(w, self.atoms.XdndSelection, f.target, self.atoms.BEDROCK_DRAG, x11rb::CURRENT_TIME)?;
        }
        Ok(())
    }

    /// what came for the first of them
    fn read(&mut self) -> Res<()> {
        let Some(w) = self.fetches.front().and_then(|f| f.win) else { return Ok(()) };
        let p = self.conn.get_property(true, w, self.atoms.BEDROCK_DRAG, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
        let Some(f) = self.fetches.front_mut() else { return Ok(()) };
        f.since = Instant::now();
        if p.type_ == self.atoms.INCR {
            f.pieces = Some(Vec::new());
            return Ok(());
        }
        if let Some(v) = f.pieces.as_mut() {
            if !p.value.is_empty() {
                v.extend_from_slice(&p.value);
                return Ok(());
            }
        }
        let Some(f) = self.next_fetch()? else { return Ok(()) };
        let data = f.pieces.unwrap_or(p.value);
        // (on a thread of its own: an app that reads slowly, or not at all, holds up only itself)
        std::thread::Builder::new().name("x11-give".into()).spawn(move || give(f.to, &data))?;
        Ok(())
    }
}

/// what was dropped, written to the app that took it as fast as it reads. One that reads nothing
/// for a minute is given up on: its thread, and what it held, stayed for as long as the session
/// (one more with every drop)
fn give(to: OwnedFd, data: &[u8]) {
    let mut file = std::fs::File::from(to);
    let fd = file.as_raw_fd();
    unsafe {
        let fl = libc::fcntl(fd, libc::F_GETFL);
        if fl >= 0 {
            libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
        }
    }
    let mut at = 0;
    while at < data.len() {
        let mut p = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
        match unsafe { libc::poll(&mut p, 1, 60_000) } {
            0 => return,
            r if r < 0 => {
                if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                    return;
                }
                continue;
            }
            _ => {}
        }
        match file.write(&data[at..]) {
            Ok(0) => return,
            Ok(n) => at += n,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_is_written_whole_and_an_app_that_never_reads_is_not_waited_for_for_ever() {
        use std::io::Read;
        let (mut r, w) = std::io::pipe().unwrap();
        // (more than a pipe holds at once: it's written as the other end reads)
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let sent = data.clone();
        let t = std::thread::spawn(move || give(OwnedFd::from(w), &sent));
        let mut got = Vec::new();
        r.read_to_end(&mut got).unwrap();
        t.join().unwrap();
        assert_eq!(got, data);
        // (the reader gone: it ends at once, no panic)
        let (r, w) = std::io::pipe().unwrap();
        drop(r);
        give(OwnedFd::from(w), &data);
    }

    #[test]
    fn kinds_are_named_as_wayland_names_them() {
        let n = |v: &[&str]| v.iter().enumerate().map(|(i, s)| (s.to_string(), i as u32 + 1)).collect::<Vec<_>>();
        assert_eq!(
            as_wayland(&n(&["_NETSCAPE_URL", "text/uri-list", "STRING", "UTF8_STRING"])),
            [("text/uri-list".to_string(), 2), ("text/plain;charset=utf-8".into(), 4), ("text/plain".into(), 4)]
        );
        // (its own text/plain is kept, and nothing twice)
        assert_eq!(as_wayland(&n(&["text/plain", "UTF8_STRING", "text/plain"])), [("text/plain".to_string(), 1), ("text/plain;charset=utf-8".into(), 2)]);
        assert!(as_wayland(&n(&["STRING", "TEXT"])).is_empty());
    }
}
