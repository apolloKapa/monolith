//! Files (or text) dragged from a Wayland app onto an X11 one: the file manager onto Vessel, the
//! browser onto a game's launcher. X11 apps can't see a Wayland drag, and smithay doesn't carry
//! one over, so a drop on one did nothing at all.
//!
//! This is an X11 client of its own, beside the window manager's connection: it speaks XDND (the
//! X11 apps' drag protocol) to the window under the pointer for as long as the drag is over it, and
//! gets what is dragged from the Wayland app when the X11 one asks for it. It runs on a thread of
//! its own, so an app (or Xwayland) that doesn't answer holds up nothing.

use std::collections::HashMap;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use smithay::reexports::calloop::channel::Sender as LoopSender;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property,
    SelectionNotifyEvent, SelectionRequestEvent, WindowClass, SELECTION_NOTIFY_EVENT,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// the window that owns a drag's data while this bridge carries it (crate::xout leaves those alone)
pub static WINDOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// how long a window may take to say whether it wants the files, once they are let go over it
const ANSWER: Duration = Duration::from_secs(2);
/// how long it may take to fetch them after that
const FETCH: Duration = Duration::from_secs(15);
/// how long the Wayland app may go without handing over any more of what it drags (however long it
/// all takes), and an X11 one without taking the next piece
const GIVE: Duration = Duration::from_secs(5);
/// what is too big for one request goes over in pieces of this size
const PIECE: usize = 256 * 1024;

/// every drag over a window has a number of its own, through every bridge: an answer belongs to
/// the drag it is for, never to the one that is on now (#780)
static DRAGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

enum Ask {
    /// over this X11 window, with these kinds of data (and the drag's number)
    Enter(u64, u32, Vec<String>),
    /// where on the X11 screen, and when
    Move(i32, i32, u32),
    Leave,
    Drop(u32),
}

/// what the bridge tells Bedrock, with the number of the drag it is about
pub enum Tell {
    /// the window under the pointer takes it, or not
    Takes(u64, bool),
    /// the X11 app wants the data, of this kind, written here
    Give(u64, String, OwnedFd),
    /// let go of, and it has it (or wouldn't take it)
    Done(u64, bool),
    /// the bridge with this number ended (Xwayland did): nothing it had will be finished
    Gone(u64),
}

/// Bedrock's end
#[derive(Debug)]
pub struct XDrag {
    asks: Sender<Ask>,
    wake: PipeWriter,
    /// the window it is over, and that drag's number
    over: Option<(u32, u64)>,
    /// that window said it takes it
    pub takes: bool,
    /// this bridge's own number
    pub id: u64,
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

impl XDrag {
    /// connected to this X11 display, on a thread of its own
    pub fn start(display: u32, tell: LoopSender<Tell>) -> Option<XDrag> {
        let (asks, rx) = std::sync::mpsc::channel();
        let (woken, wake) = std::io::pipe().ok()?;
        never_waits(&wake);
        let id = DRAGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::thread::Builder::new()
            .name("x11-drag".into())
            .spawn(move || {
                if let Err(e) = Bridge::run(display, rx, woken, &tell) {
                    tracing::warn!("x11 drag: {e}");
                }
                let _ = tell.send(Tell::Gone(id));
            })
            .ok()?;
        Some(XDrag { asks, wake, over: None, takes: false, id })
    }

    fn ask(&mut self, a: Ask) -> bool {
        self.asks.send(a).is_ok() && wake(&mut self.wake)
    }

    /// the pointer is over this X11 window (its place on the X11 screen given). False: the bridge
    /// is gone (Xwayland ended)
    pub fn over(&mut self, win: u32, kinds: impl FnOnce() -> Vec<String>, x: i32, y: i32, time: u32) -> bool {
        if self.over.map(|o| o.0) != Some(win) {
            let n = DRAGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.over = Some((win, n));
            if !self.ask(Ask::Enter(n, win, kinds())) {
                return false;
            }
        }
        self.ask(Ask::Move(x, y, time))
    }

    /// the number of the drag over a window now
    pub fn number(&self) -> Option<u64> {
        self.over.map(|o| o.1)
    }

    /// off it again
    pub fn leave(&mut self) {
        if self.over.take().is_some() {
            self.ask(Ask::Leave);
        }
    }

    /// let go. Its number when it was over an X11 window, which is asked to take it (Tell::Done
    /// says if it did)
    pub fn dropped(&mut self, time: u32) -> Option<u64> {
        let (_, n) = self.over.take()?;
        self.ask(Ask::Drop(time)).then_some(n)
    }
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndSelection, XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop,
        XdndFinished, XdndTypeList, XdndActionCopy, TARGETS, INCR,
    }
}

/// a drag over one X11 window
struct Over {
    n: u64,
    win: u32,
    version: u32,
    /// the last place told, not answered yet (one at a time, as XDND asks)
    asked: Option<Instant>,
    /// where it went since
    next: Option<(i32, i32, u32)>,
    takes: bool,
    /// Bedrock was told whether it does (the first answer is always told: after a window that
    /// took it, one that doesn't kept the copy pointer (#781))
    said: bool,
    /// let go of: when, and the time of it
    let_go: Option<(Instant, u32)>,
    /// told so (it fetches the data now)
    fetching: bool,
}

/// what is dragged, being read from the Wayland app a piece at a time, and who waits for it
struct Getting {
    kind: String,
    from: PipeReader,
    got: Vec<u8>,
    since: Instant,
    wanted: Vec<SelectionRequestEvent>,
}

/// something too big for one request, on its way to an X11 app in pieces (X11's INCR): the next
/// one once it has taken the last
struct Sending {
    win: u32,
    prop: u32,
    target: u32,
    data: Rc<Vec<u8>>,
    at: usize,
    since: Instant,
}

struct Bridge<'a> {
    conn: RustConnection,
    atoms: Atoms,
    me: u32,
    kinds: Vec<(String, u32)>,
    over: Option<Over>,
    had: HashMap<String, Rc<Vec<u8>>>,
    getting: Vec<Getting>,
    sending: Vec<Sending>,
    /// the newest drag, and when anything of it last moved
    n: u64,
    busy: Instant,
    tell: &'a LoopSender<Tell>,
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// the kinds worth offering, the files first: what X11 apps ask for
fn sorted(mut kinds: Vec<String>) -> Vec<String> {
    let rank = |k: &str| match k {
        "text/uri-list" => 0,
        "text/x-moz-url" => 1,
        "text/plain;charset=utf-8" | "UTF8_STRING" => 2,
        k if k.starts_with("text/") => 3,
        _ => 4,
    };
    let mut seen = std::collections::HashSet::new();
    kinds.retain(|k| !k.is_empty() && k.len() < 256 && seen.insert(k.clone()));
    kinds.sort_by_key(|k| rank(k));
    kinds.truncate(64);
    kinds
}

impl Bridge<'_> {
    fn run(display: u32, asks: Receiver<Ask>, mut woken: PipeReader, tell: &LoopSender<Tell>) -> Res<()> {
        let fd = |f: i32| libc::pollfd { fd: f, events: libc::POLLIN, revents: 0 };
        let (conn, screen) = RustConnection::connect(Some(&format!(":{display}")))?;
        let atoms = Atoms::new(&conn)?.reply()?;
        let me = conn.generate_id()?;
        let root = conn.setup().roots[screen].root;
        WINDOW.store(me, std::sync::atomic::Ordering::Relaxed);
        // (never shown: what the X11 apps answer to, and what owns the drag's data)
        conn.create_window(0, me, root, -1, -1, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().override_redirect(1))?;
        conn.flush()?;
        let mut b = Bridge { conn, atoms, me, kinds: Vec::new(), over: None, had: HashMap::new(), getting: Vec::new(), sending: Vec::new(), n: 0, busy: Instant::now(), tell };
        loop {
            while let Some(e) = b.conn.poll_for_event()? {
                b.event(e)?;
            }
            b.late()?;
            b.conn.flush()?;
            let mut fds = vec![fd(b.conn.stream().as_raw_fd()), fd(woken.as_raw_fd())];
            fds.extend(b.getting.iter().map(|g| fd(g.from.as_raw_fd())));
            let wait = if b.over.as_ref().is_some_and(|o| o.let_go.is_some()) || !b.getting.is_empty() || !b.sending.is_empty() { 100 } else { -1 };
            // Safety: as many pollfds as there are, ours
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait) };
            if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return Err(std::io::Error::last_os_error().into());
            }
            // (what the Wayland app wrote, beside everything else: a slow one held up the whole
            // bridge, and lost it all five seconds in (#765))
            let ready: Vec<bool> = fds[2..].iter().map(|f| n > 0 && f.revents != 0).collect();
            b.read(&ready)?;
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

    /// a message of XDND's to the window
    fn say(&self, win: u32, kind: u32, data: [u32; 5]) -> Res<()> {
        self.conn.send_event(false, win, EventMask::NO_EVENT, ClientMessageEvent::new(32, win, kind, data))?;
        Ok(())
    }

    fn asked(&mut self, a: Ask) -> Res<()> {
        match a {
            Ask::Enter(n, win, kinds) => {
                self.leave()?;
                self.n = n;
                self.had.clear();
                self.kinds.clear();
                for k in sorted(kinds) {
                    let a = self.conn.intern_atom(false, k.as_bytes())?.reply()?.atom;
                    self.kinds.push((k, a));
                }
                // (the window may be gone by now: no answer is as good as a no)
                let aware = self.conn.get_property(false, win, self.atoms.XdndAware, AtomEnum::ANY, 0, 1)?.reply();
                let Some(version) = aware.ok().and_then(|p| p.value32().and_then(|mut v| v.next())) else {
                    return Ok(());
                };
                if version < 3 || self.kinds.is_empty() {
                    return Ok(());
                }
                let version = version.min(5);
                self.conn.set_selection_owner(self.me, self.atoms.XdndSelection, x11rb::CURRENT_TIME)?;
                let atoms: Vec<u32> = self.kinds.iter().map(|k| k.1).collect();
                self.conn.change_property32(PropMode::REPLACE, self.me, self.atoms.XdndTypeList, AtomEnum::ATOM, &atoms)?;
                let at = |i: usize| atoms.get(i).copied().unwrap_or(0);
                self.say(win, self.atoms.XdndEnter, [self.me, version << 24 | (atoms.len() > 3) as u32, at(0), at(1), at(2)])?;
                self.over = Some(Over { n, win, version, asked: None, next: None, takes: false, said: false, let_go: None, fetching: false });
            }
            Ask::Move(x, y, time) => {
                if let Some(o) = self.over.as_mut() {
                    o.next = Some((x, y, time));
                }
                self.place()?;
            }
            Ask::Leave => self.leave()?,
            Ask::Drop(time) => match self.over.as_mut() {
                Some(o) => {
                    o.let_go = Some((Instant::now(), time));
                    self.busy = Instant::now();
                }
                None => {
                    let _ = self.tell.send(Tell::Done(self.n, false));
                }
            },
        }
        Ok(())
    }

    /// the newest place told, once the last one was answered
    fn place(&mut self) -> Res<()> {
        let Some(o) = self.over.as_mut().filter(|o| o.asked.is_none_or(|t| t.elapsed() > ANSWER)) else { return Ok(()) };
        let Some((x, y, time)) = o.next.take() else { return Ok(()) };
        o.asked = Some(Instant::now());
        let win = o.win;
        self.say(win, self.atoms.XdndPosition, [self.me, 0, at(x, y), time, self.atoms.XdndActionCopy])
    }

    fn leave(&mut self) -> Res<()> {
        let Some(o) = self.over.take() else { return Ok(()) };
        if o.let_go.is_some() {
            // (another drag began before the last one was fetched: that one is over)
            let _ = self.tell.send(Tell::Done(o.n, false));
        }
        self.refuse_all()?;
        self.say(o.win, self.atoms.XdndLeave, [self.me, 0, 0, 0, 0])
    }

    /// let go of: told to the window once it has answered for the last place, and given up on when
    /// it never does
    fn late(&mut self) -> Res<()> {
        let Some(o) = self.over.as_mut() else { return Ok(()) };
        let Some((since, time)) = o.let_go else { return Ok(()) };
        if o.fetching {
            // (a big or slow one is not late while more of it keeps coming)
            if since.elapsed() > FETCH && self.busy.elapsed() > FETCH {
                let n = o.n;
                self.over = None;
                self.refuse_all()?;
                let _ = self.tell.send(Tell::Done(n, false));
            }
            return Ok(());
        }
        if (o.asked.is_some() || o.next.is_some()) && since.elapsed() < ANSWER {
            return self.place();
        }
        if !o.takes || o.asked.is_some() {
            return self.leave();
        }
        o.fetching = true;
        let win = o.win;
        self.say(win, self.atoms.XdndDrop, [self.me, 0, time, 0, 0])
    }

    fn event(&mut self, e: Event) -> Res<()> {
        match e {
            Event::ClientMessage(m) if m.format == 32 => {
                let d = m.data.as_data32();
                let Some(o) = self.over.as_mut().filter(|o| o.win == d[0]) else { return Ok(()) };
                if m.type_ == self.atoms.XdndStatus {
                    let takes = d[1] & 1 != 0;
                    o.asked = None;
                    if takes != o.takes || !o.said {
                        o.takes = takes;
                        o.said = true;
                        let _ = self.tell.send(Tell::Takes(o.n, takes));
                    }
                    self.place()?;
                } else if m.type_ == self.atoms.XdndFinished && o.fetching {
                    // (before version 5 it doesn't say whether it went well)
                    let ok = o.version < 5 || d[1] & 1 != 0;
                    let n = o.n;
                    self.over = None;
                    let _ = self.tell.send(Tell::Done(n, ok));
                }
            }
            Event::SelectionRequest(r) if r.selection == self.atoms.XdndSelection => self.give(r)?,
            Event::PropertyNotify(p) if p.state == Property::DELETE => self.piece(p.window, p.atom)?,
            // (the app went with its window)
            Event::DestroyNotify(d) => self.sending.retain(|s| s.win != d.window),
            _ => {}
        }
        Ok(())
    }

    /// what is dragged, for an app that asks
    fn give(&mut self, r: SelectionRequestEvent) -> Res<()> {
        self.busy = Instant::now();
        if r.target == self.atoms.TARGETS {
            let prop = if r.property == x11rb::NONE { r.target } else { r.property };
            let mut v: Vec<u32> = self.kinds.iter().map(|k| k.1).collect();
            v.push(self.atoms.TARGETS);
            self.conn.change_property32(PropMode::REPLACE, r.requestor, prop, AtomEnum::ATOM, &v)?;
            return self.answer(&r, prop);
        }
        let Some(kind) = self.kinds.iter().find(|k| k.1 == r.target).map(|k| k.0.clone()) else { return self.answer(&r, x11rb::NONE) };
        if let Some(data) = self.had.get(&kind).cloned() {
            return self.hand(r, data);
        }
        // (asked for already: this one waits for it too)
        if let Some(g) = self.getting.iter_mut().find(|g| g.kind == kind) {
            g.wanted.push(r);
            return Ok(());
        }
        let (from, to) = std::io::pipe()?;
        if self.tell.send(Tell::Give(self.n, kind.clone(), to.into())).is_err() {
            return self.answer(&r, x11rb::NONE);
        }
        self.getting.push(Getting { kind, from, got: Vec::new(), since: Instant::now(), wanted: vec![r] });
        Ok(())
    }

    /// it is in `prop` now (none: it can't have it)
    fn answer(&self, r: &SelectionRequestEvent, prop: u32) -> Res<()> {
        let n = SelectionNotifyEvent { response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: r.time, requestor: r.requestor, selection: r.selection, target: r.target, property: prop };
        self.conn.send_event(false, r.requestor, EventMask::NO_EVENT, n)?;
        Ok(())
    }

    /// handed over: at once, or in pieces when it is more than one request holds (it was refused,
    /// after the app had said it takes it (#764))
    fn hand(&mut self, r: SelectionRequestEvent, data: Rc<Vec<u8>>) -> Res<()> {
        let prop = if r.property == x11rb::NONE { r.target } else { r.property };
        if data.len() + 64 < self.conn.maximum_request_bytes() {
            self.conn.change_property8(PropMode::REPLACE, r.requestor, prop, r.target, &data)?;
        } else {
            // (told when a piece has been taken: its property goes; and when its window does)
            self.conn.change_window_attributes(r.requestor, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY))?;
            self.conn.change_property32(PropMode::REPLACE, r.requestor, prop, self.atoms.INCR, &[data.len().min(u32::MAX as usize) as u32])?;
            self.sending.retain(|s| (s.win, s.prop) != (r.requestor, prop));
            self.sending.push(Sending { win: r.requestor, prop, target: r.target, data, at: 0, since: Instant::now() });
        }
        self.answer(&r, prop)
    }

    /// the last piece was taken: the next (an empty one says that was all)
    fn piece(&mut self, win: u32, prop: u32) -> Res<()> {
        let Some(i) = self.sending.iter().position(|s| (s.win, s.prop) == (win, prop)) else { return Ok(()) };
        let most = PIECE.min(self.conn.maximum_request_bytes() / 2);
        self.busy = Instant::now();
        let s = &mut self.sending[i];
        let part = &s.data[s.at..(s.at + most).min(s.data.len())];
        self.conn.change_property8(PropMode::REPLACE, win, prop, s.target, part)?;
        s.at += part.len();
        s.since = Instant::now();
        if part.is_empty() {
            self.sending.remove(i);
        }
        Ok(())
    }

    /// more of what the Wayland app hands over (`ready`: which of them have some)
    fn read(&mut self, ready: &[bool]) -> Res<()> {
        self.sending.retain(|s| s.since.elapsed() <= GIVE);
        let mut buf = [0u8; 65536];
        for i in (0..self.getting.len()).rev() {
            let g = &mut self.getting[i];
            // (None: not yet. Some(true): that was all)
            let end = if ready.get(i) == Some(&true) {
                match g.from.read(&mut buf) {
                    Ok(0) => Some(true),
                    Ok(n) => {
                        g.got.extend_from_slice(&buf[..n]);
                        g.since = Instant::now();
                        self.busy = g.since;
                        None
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => None,
                    Err(_) => Some(false),
                }
            } else {
                (g.since.elapsed() > GIVE).then_some(false)
            };
            let Some(all) = end else { continue };
            let g = self.getting.remove(i);
            let data = Rc::new(g.got);
            if all {
                self.had.insert(g.kind, data.clone());
            }
            for r in g.wanted {
                if all { self.hand(r, data.clone())? } else { self.answer(&r, x11rb::NONE)? }
            }
        }
        Ok(())
    }

    /// what is still being read is given up, whoever waits for it told
    fn refuse_all(&mut self) -> Res<()> {
        for g in std::mem::take(&mut self.getting) {
            for r in &g.wanted {
                self.answer(r, x11rb::NONE)?;
            }
        }
        Ok(())
    }
}

/// a place on the X11 screen as XDND packs it
fn at(x: i32, y: i32) -> u32 {
    let c = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16 as u32;
    c(x) << 16 | c(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_packed() {
        assert_eq!(at(1, 2), 0x0001_0002);
        assert_eq!(at(-1, 5), 0xffff_0005);
        assert_eq!(at(100_000, 0), 0x7fff_0000);
    }

    #[test]
    fn files_are_offered_first() {
        let k = ["text/plain", "application/x-own", "text/uri-list", "text/plain", "UTF8_STRING", ""].map(String::from).to_vec();
        assert_eq!(sorted(k), ["text/uri-list", "UTF8_STRING", "text/plain", "application/x-own"]);
    }

    /// against a real X server: BEDROCK_X_TEST=<display number> (one of its own, never the one in
    /// use). An X11 window drops what a Wayland app drags: small, bigger than a request, slow in
    /// coming; then two windows, the second not wanting it; then the server goes
    #[test]
    #[ignore]
    fn with_a_real_x_server() {
        use smithay::reexports::calloop::channel::{channel, Event as Ev};
        let Some(display) = std::env::var("BEDROCK_X_TEST").ok().and_then(|d| d.parse::<u32>().ok()) else { panic!("BEDROCK_X_TEST is not set") };
        let (conn, screen) = RustConnection::connect(Some(&format!(":{display}"))).unwrap();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let root = conn.setup().roots[screen].root;
        let window = || {
            let w = conn.generate_id().unwrap();
            conn.create_window(0, w, root, 0, 0, 100, 100, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE)).unwrap();
            conn.change_property32(PropMode::REPLACE, w, atoms.XdndAware, AtomEnum::ATOM, &[5]).unwrap();
            conn.flush().unwrap();
            w
        };
        let (yes, no) = (window(), window());
        let kind = conn.intern_atom(false, b"image/x-big").unwrap().reply().unwrap().atom;
        let prop = conn.intern_atom(false, b"HERE").unwrap().reply().unwrap().atom;
        let (tx, rx) = channel();
        let mut lp = smithay::reexports::calloop::EventLoop::<Vec<Tell>>::try_new().unwrap();
        lp.handle().insert_source(rx, |e, _, v: &mut Vec<Tell>| if let Ev::Msg(t) = e { v.push(t) }).unwrap();
        let mut told: Vec<Tell> = Vec::new();
        let mut d = XDrag::start(display, tx).unwrap();
        let big: Vec<u8> = (0..conn.maximum_request_bytes() + 70_000).map(|i| (i * 7 % 251) as u8).collect();
        // (the last number: how long it is in coming, in all)
        for (what, slow) in [(b"small".to_vec(), 0u64), (big, 0), (b"abcdefg".repeat(9), 6300)] {
            assert!(d.over(yes, || vec!["image/x-big".into()], 5, 5, 1));
            let (mut got, mut pieces, mut asked, mut takes, mut done) = (Vec::new(), false, false, None, None);
            let n = d.number().unwrap();
            let begun = Instant::now();
            while done.is_none() {
                assert!(begun.elapsed() < Duration::from_secs(25), "stuck at {} of {}", got.len(), what.len());
                lp.dispatch(Some(Duration::from_millis(2)), &mut told).unwrap();
                for t in told.drain(..) {
                    match t {
                        Tell::Takes(m, y) => {
                            assert_eq!(m, n);
                            takes = Some(y);
                            assert_eq!(d.dropped(2), Some(n));
                        }
                        Tell::Give(m, k, fd) => {
                            assert_eq!((m, k.as_str()), (n, "image/x-big"));
                            let w = what.clone();
                            std::thread::spawn(move || {
                                let mut f = std::fs::File::from(fd);
                                for c in w.chunks(if slow > 0 { 9 } else { w.len() }) {
                                    f.write_all(c).unwrap();
                                    std::thread::sleep(Duration::from_millis(slow / 7));
                                }
                            });
                        }
                        Tell::Done(m, ok) => {
                            assert_eq!(m, n);
                            done = Some(ok);
                        }
                        Tell::Gone(_) => panic!("gone"),
                    }
                }
                while let Some(e) = conn.poll_for_event().unwrap() {
                    let fin = |me: u32| {
                        conn.send_event(false, me, EventMask::NO_EVENT, ClientMessageEvent::new(32, me, atoms.XdndFinished, [yes, 1, atoms.XdndActionCopy, 0, 0])).unwrap();
                    };
                    let me = WINDOW.load(std::sync::atomic::Ordering::Relaxed);
                    match e {
                        Event::ClientMessage(m) if m.type_ == atoms.XdndPosition => {
                            conn.send_event(false, me, EventMask::NO_EVENT, ClientMessageEvent::new(32, me, atoms.XdndStatus, [yes, 1, 0, 0, atoms.XdndActionCopy])).unwrap();
                        }
                        Event::ClientMessage(m) if m.type_ == atoms.XdndDrop && !asked => {
                            asked = true;
                            conn.convert_selection(yes, atoms.XdndSelection, kind, prop, x11rb::CURRENT_TIME).unwrap();
                        }
                        Event::SelectionNotify(s) => {
                            assert_ne!(s.property, x11rb::NONE, "refused");
                            let p = conn.get_property(true, yes, prop, AtomEnum::ANY, 0, u32::MAX / 4).unwrap().reply().unwrap();
                            pieces = p.type_ == atoms.INCR;
                            if !pieces {
                                got = p.value;
                                fin(me);
                            }
                        }
                        Event::PropertyNotify(p) if pieces && p.atom == prop && p.state == Property::NEW_VALUE => {
                            let p = conn.get_property(true, yes, prop, AtomEnum::ANY, 0, u32::MAX / 4).unwrap().reply().unwrap();
                            if p.type_ == atoms.INCR {
                                continue;
                            }
                            if p.value.is_empty() {
                                fin(me);
                            }
                            got.extend(p.value);
                        }
                        _ => {}
                    }
                }
                conn.flush().unwrap();
            }
            assert_eq!((takes, done), (Some(true), Some(true)));
            assert!(got == what, "{} of {}", got.len(), what.len());
            assert_eq!(pieces, what.len() > 1_000_000);
        }
        // (from one that takes it straight to one that doesn't: that is said too (#781))
        let mut said = Vec::new();
        for (w, y) in [(yes, 1), (no, 0)] {
            assert!(d.over(w, || vec!["image/x-big".into()], 5, 5, 1));
            let begun = Instant::now();
            while said.len() < (2 - y as usize) {
                assert!(begun.elapsed() < Duration::from_secs(5), "nothing said of the second");
                lp.dispatch(Some(Duration::from_millis(2)), &mut told).unwrap();
                said.extend(told.drain(..).filter_map(|t| if let Tell::Takes(n, y) = t { Some((Some(n) == d.number(), y)) } else { None }));
                while let Some(e) = conn.poll_for_event().unwrap() {
                    if let Event::ClientMessage(m) = e {
                        if m.type_ == atoms.XdndPosition {
                            let me = WINDOW.load(std::sync::atomic::Ordering::Relaxed);
                            conn.send_event(false, me, EventMask::NO_EVENT, ClientMessageEvent::new(32, me, atoms.XdndStatus, [w, y, 0, 0, 0])).unwrap();
                        }
                    }
                }
                conn.flush().unwrap();
            }
        }
        assert_eq!(said, [(true, true), (true, false)]);
        // (let go over it, and the connection is cut: said, so the drop isn't left waiting (#780))
        assert!(d.dropped(3).is_some());
        conn.kill_client(WINDOW.load(std::sync::atomic::Ordering::Relaxed)).unwrap();
        conn.flush().unwrap();
        let begun = Instant::now();
        while !told.iter().any(|t| matches!(t, Tell::Gone(id) if *id == d.id)) {
            assert!(begun.elapsed() < Duration::from_secs(5), "nobody was told");
            lp.dispatch(Some(Duration::from_millis(5)), &mut told).unwrap();
        }
    }
}
