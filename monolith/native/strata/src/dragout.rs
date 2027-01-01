//! Files dragged out of the window into other apps (Wayland). winit can't start a drag, so this
//! does it on the same connection with an event queue of its own: its own wl_pointer (on the same
//! seat) hears the button presses, whose serial the compositor wants; a wl_data_source offers the
//! files (text/uri-list, and their paths as text); start_drag hands the drag to the compositor
//! from Strata's surface while the button is still held. The queue is gone through on the main
//! thread each frame, and frames keep coming while a drag is out, so the files are handed over.
//!
//! Files dragged IN (from another Strata window, another file manager, any app offering
//! text/uri-list): winit has no drag and drop on Wayland, so the same data device takes the offer,
//! reads the list as soon as it comes over the window, and the app treats it as a drag of its own
//! (the folder under the pointer lights up; let go, they're moved or copied there). A thread
//! reads the socket beside winit (listen), so a drag arriving over an idle window is answered at once.
//!
//! And the token an app is started with (xdg-activation): what tells the compositor that your click
//! here opened it. Without one an app that runs already, given a file, couldn't come forward.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::WlDataOffer;
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::activation::v1::client::xdg_activation_token_v1::{self, XdgActivationTokenV1};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};

const KINDS: [&str; 4] = ["text/uri-list", "text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

/// a drag coming in over the window
#[derive(Default)]
struct Incoming {
    offer: Option<WlDataOffer>,
    /// it has files (text/uri-list), taken
    ok: bool,
    /// where over the window (its own logical pixels)
    at: Option<(f64, f64)>,
    /// the files, once read
    files: Option<Vec<PathBuf>>,
    /// what the compositor settled on: a move, else a copy
    moving: bool,
    dropped: bool,
    /// when it was let go (a list that never comes is given up on (#692))
    dropped_at: Option<std::time::Instant>,
    left: bool,
}

/// how long a list let go of may take to come
const LIST_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// what the app makes of a drag coming in, this frame
pub enum In {
    None,
    /// over the window, its files not read yet
    Waiting,
    Hover(Vec<PathBuf>, (f64, f64)),
    /// let go here: (files, where, moved rather than copied, the answer the other app waits for)
    Drop(Vec<PathBuf>, (f64, f64), bool, Answer),
    /// gone off the window (or let go of with nothing to take)
    Left,
}

/// a drop's answer to the app it came from: that it was taken (only once a folder took it), or,
/// let go anywhere else (or dropped unanswered), that it wasn't. It was told "done" as soon as
/// the list came, wherever the files were let go (#119)
pub struct Answer(Option<(WlDataOffer, Connection)>);

impl Answer {
    pub fn give(mut self, taken: bool) {
        if let Some((o, conn)) = self.0.take() {
            if taken {
                // (told it's done: the other app may now let go of (or delete, after a move) its side)
                o.finish();
            }
            o.destroy();
            let _ = conn.flush();
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some((o, conn)) = self.0.take() {
            o.destroy();
            let _ = conn.flush();
        }
    }
}

/// the kinds an offer said it has
#[derive(Default)]
struct OfferKinds(Mutex<Vec<String>>);

#[derive(Clone, Default)]
struct Shared {
    /// the last button press's serial (0: none yet)
    serial: Arc<AtomicU32>,
    files: Arc<Mutex<Vec<PathBuf>>>,
    /// a drag out is going on
    active: Arc<AtomicBool>,
    inc: Arc<Mutex<Incoming>>,
    /// a drop let go of, still waiting for its list, when another drag came in: kept apart, so the
    /// new one doesn't wipe it out (#691)
    held: Arc<Mutex<Option<Incoming>>>,
    /// the seat's pointer, while it has one
    pointer: Arc<Mutex<Option<WlPointer>>>,
    /// its keyboard
    keyboard: Arc<Mutex<Option<WlKeyboard>>>,
    /// the serial of the last click, key or focus here: what a token is asked for with (0: none yet)
    last: Arc<AtomicU32>,
    /// woken when a drag comes in, moves or is let go
    ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl Shared {
    fn wake(&self) {
        if let Some(c) = self.ctx.lock().unwrap().as_ref() {
            c.request_repaint();
        }
    }
}

pub struct DragOut {
    conn: Connection,
    qh: QueueHandle<Shared>,
    surface: WlSurface,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    seat: WlSeat,
    /// gives out the tokens (None: a compositor without them)
    activation: Option<XdgActivationV1>,
    queue: Arc<Mutex<EventQueue<Shared>>>,
    sh: Shared,
    /// what offers the files of the drag that's out
    source: Mutex<Option<WlDataSource>>,
    /// let go of: the listening thread ends (and says so by its end of `ended` going)
    stop: Option<std::io::PipeWriter>,
    ended: std::sync::mpsc::Receiver<()>,
}

impl Drop for DragOut {
    /// the listening thread off the connection before winit closes it
    fn drop(&mut self) {
        self.stop = None;
        let _ = self.ended.recv_timeout(std::time::Duration::from_millis(500));
    }
}

/// this queue's events handled the moment they come, until `stopped`'s other end is let go of
fn listen(q: &Mutex<EventQueue<Shared>>, st: &mut Shared, conn: &Connection, stopped: &std::io::PipeReader) {
    use std::os::fd::AsRawFd;
    loop {
        if q.lock().unwrap().dispatch_pending(st).is_err() {
            return;
        }
        let _ = conn.flush();
        // (None: some came in between, handled first)
        let Some(guard) = conn.prepare_read() else { continue };
        let on = |fd: i32| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut fds = [on(guard.connection_fd().as_raw_fd()), on(stopped.as_raw_fd())];
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if fds[1].revents != 0 {
            return;
        }
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        match guard.read() {
            Ok(_) => {}
            // (winit read them first)
            Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => return,
        }
    }
}

impl DragOut {
    /// set up on Strata's own Wayland connection (`display`: its wl_display, `surface`: the
    /// window's wl_surface). None: not on Wayland, or the compositor can't drag
    pub fn new(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> Option<DragOut> {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<Shared>(&conn).ok()?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=7, ()).ok()?;
        let manager: WlDataDeviceManager = globals.bind(&qh, 3..=3, ()).ok()?;
        // (a pointer asked for only when the seat has one: asked of a seat without (a headless or
        // touch-only one), the compositor cut Strata off and it never opened. One plugged in later
        // is taken then)
        let device = manager.get_data_device(&seat, &qh, ());
        let activation = globals.bind(&qh, 1..=1, ()).ok();
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, id).ok()?;
        let sh = Shared::default();
        let mut queue = queue;
        let _ = queue.roundtrip(&mut sh.clone());
        let queue = Arc::new(Mutex::new(queue));
        // (a thread of its own waits for this queue's events, beside winit, as libwayland has
        // several readers do: each says it's about to read, waits for the socket, and reads; the
        // last one in reads for all. It used to ask for what winit had read and sleep till told
        // of more, but nothing tells it on a connection that isn't its own: a drag coming in over
        // an idle window was only seen at the next look, up to 2 s later)
        let (q, st, c) = (queue.clone(), sh.clone(), conn.clone());
        let (stopped, stop) = std::io::pipe().ok()?;
        let (over, ended) = std::sync::mpsc::channel::<()>();
        let _ = std::thread::Builder::new().name("strata-dnd".into()).spawn(move || {
            let _over = over;
            let mut st = st;
            listen(&q, &mut st, &c, &stopped);
        });
        Some(DragOut { conn, qh, surface, manager, device, seat, activation, queue, sh, source: Mutex::new(None), stop: Some(stop), ended })
    }

    /// the app woken when a drag comes in
    pub fn set_ctx(&self, ctx: &egui::Context) {
        *self.sh.ctx.lock().unwrap() = Some(ctx.clone());
    }

    /// a drag coming in: where it is, or that it was let go or went away
    pub fn incoming(&self) -> In {
        // (a drop kept apart while another drag came: taken once its list is there)
        {
            let mut held = self.sh.held.lock().unwrap();
            let ready = held.as_ref().map(|h| (h.files.is_some(), h.dropped_at.is_some_and(|t| t.elapsed() > LIST_WAIT)));
            match ready {
                Some((true, _)) => {
                    let mut h = held.take().unwrap_or_default();
                    let files = h.files.take().unwrap_or_default();
                    let answer = Answer(h.offer.take().map(|o| (o, self.conn.clone())));
                    if !files.is_empty() {
                        return In::Drop(files, h.at.unwrap_or_default(), h.moving, answer);
                    }
                    drop(answer);
                }
                Some((false, true)) => {
                    if let Some(o) = held.take().and_then(|mut h| h.offer.take()) {
                        o.destroy();
                    }
                    let _ = self.conn.flush();
                }
                _ => {}
            }
        }
        let mut inc = self.sh.inc.lock().unwrap();
        if inc.left {
            inc.left = false;
            return In::Left;
        }
        if inc.dropped {
            if !inc.ok || inc.files.as_ref().is_some_and(|f| f.is_empty()) {
                if let Some(o) = inc.offer.take() {
                    o.destroy();
                }
                *inc = Incoming::default();
                let _ = self.conn.flush();
                return In::Left;
            }
            let Some(files) = inc.files.take() else {
                // (a list that doesn't come: given up on, not waited for with a frame every 16 ms
                // for good (#692))
                if inc.dropped_at.is_some_and(|t| t.elapsed() > LIST_WAIT) {
                    if let Some(o) = inc.offer.take() {
                        o.destroy();
                    }
                    *inc = Incoming::default();
                    let _ = self.conn.flush();
                    return In::Left;
                }
                return In::Waiting;
            };
            let (at, moving) = (inc.at.unwrap_or_default(), inc.moving);
            let answer = Answer(inc.offer.take().map(|o| (o, self.conn.clone())));
            *inc = Incoming::default();
            return In::Drop(files, at, moving, answer);
        }
        match (&inc.files, inc.at) {
            (Some(f), Some(at)) if !f.is_empty() => In::Hover(f.clone(), at),
            (None, Some(_)) if inc.ok => In::Waiting,
            _ => In::None,
        }
    }

    /// what came for it since: each frame (the socket itself is read by winit)
    pub fn pump(&self) {
        let mut st = self.sh.clone();
        if let Ok(mut q) = self.queue.lock() {
            let _ = q.dispatch_pending(&mut st);
            let _ = self.conn.flush();
        }
    }

    /// these files dragged on into the other apps (the button still held). False: no press to
    /// start from
    pub fn start(&self, files: Vec<PathBuf>) -> bool {
        self.pump();
        let serial = self.sh.serial.load(Ordering::Relaxed);
        if serial == 0 || files.is_empty() {
            return false;
        }
        *self.sh.files.lock().unwrap() = files;
        let source = self.manager.create_data_source(&self.qh, ());
        for k in KINDS {
            source.offer(k.into());
        }
        source.set_actions(DndAction::Copy | DndAction::Move);
        self.device.start_drag(Some(&source), &self.surface, None, serial);
        self.sh.active.store(true, Ordering::Relaxed);
        // (a press is good for one drag: the next waits for the next press)
        self.sh.serial.store(0, Ordering::Relaxed);
        *self.source.lock().unwrap() = Some(source);
        let _ = self.conn.flush();
        true
    }

    /// a token for the app about to be started, for your last click or key here. None: nothing
    /// gives them out, or it didn't answer at once (the app is started all the same)
    pub fn token(&self) -> Option<String> {
        let serial = self.sh.last.load(Ordering::Relaxed);
        let a = self.activation.as_ref().filter(|_| serial != 0)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let t = a.get_activation_token(&self.qh, Mutex::new(tx));
        t.set_serial(serial, &self.seat);
        t.set_surface(&self.surface);
        t.set_app_id("strata".into());
        t.commit();
        self.conn.flush().ok()?;
        // (the listening thread hears the answer)
        let got = rx.recv_timeout(std::time::Duration::from_millis(250)).ok();
        t.destroy();
        let _ = self.conn.flush();
        got.filter(|s| !s.is_empty())
    }

    /// the drag that's out, called off (Escape): the compositor ends it as its files are withdrawn
    pub fn cancel(&self) {
        if let Some(s) = self.source.lock().unwrap().take() {
            if s.is_alive() {
                s.destroy();
            }
        }
        self.sh.active.store(false, Ordering::Relaxed);
        let _ = self.conn.flush();
    }

    /// let go over the window, its list still on the way
    pub fn let_go(&self) -> bool {
        self.sh.inc.lock().unwrap().dropped || self.sh.held.lock().unwrap().is_some()
    }

    pub fn active(&self) -> bool {
        self.sh.active.load(Ordering::Relaxed)
    }
}

/// what is given for a kind asked for: file:// addresses for text/uri-list, else the paths
pub fn payload(kind: &str, files: &[PathBuf]) -> String {
    if kind == "text/uri-list" {
        files.iter().map(|p| format!("{}\r\n", crate::util::uri_of(p))).collect()
    } else {
        files.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n")
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Shared {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSeat, ()> for Shared {
    fn event(st: &mut Self, seat: &WlSeat, ev: <WlSeat as Proxy>::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        use wayland_client::protocol::wl_seat::{Capability, Event};
        if let Event::Capabilities { capabilities: WEnum::Value(c) } = ev {
            let mut p = st.pointer.lock().unwrap();
            match (c.contains(Capability::Pointer), p.is_some()) {
                (true, false) => *p = Some(seat.get_pointer(qh, ())),
                (false, true) => {
                    if let Some(old) = p.take() {
                        if old.version() >= 3 {
                            old.release();
                        }
                    }
                }
                _ => {}
            }
            let mut k = st.keyboard.lock().unwrap();
            match (c.contains(Capability::Keyboard), k.is_some()) {
                (true, false) => *k = Some(seat.get_keyboard(qh, ())),
                (false, true) => {
                    if let Some(old) = k.take() {
                        if old.version() >= 3 {
                            old.release();
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlDataDeviceManager, ()> for Shared {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlPointer, ()> for Shared {
    fn event(st: &mut Self, _: &WlPointer, ev: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_pointer::Event::Button { serial, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } = ev {
            st.serial.store(serial, Ordering::Relaxed);
            st.last.store(serial, Ordering::Relaxed);
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Shared {
    fn event(st: &mut Self, _: &WlKeyboard, ev: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_keyboard::Event::Enter { serial, .. } | wl_keyboard::Event::Key { serial, .. } = ev {
            st.last.store(serial, Ordering::Relaxed);
        }
    }
}

impl Dispatch<XdgActivationV1, ()> for Shared {
    fn event(_: &mut Self, _: &XdgActivationV1, _: <XdgActivationV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<XdgActivationTokenV1, Mutex<std::sync::mpsc::Sender<String>>> for Shared {
    fn event(_: &mut Self, _: &XdgActivationTokenV1, ev: xdg_activation_token_v1::Event, tx: &Mutex<std::sync::mpsc::Sender<String>>, _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_activation_token_v1::Event::Done { token } = ev {
            let _ = tx.lock().unwrap().send(token);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Shared {
    fn event(st: &mut Self, _: &WlDataDevice, ev: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            // (the clipboard is smithay-clipboard's: this copy let go at once)
            wl_data_device::Event::Selection { id: Some(o) } => o.destroy(),
            wl_data_device::Event::Enter { serial, x, y, id, .. } => {
                let mut inc = st.inc.lock().unwrap();
                if inc.dropped && inc.ok && inc.files.is_none() {
                    // (let go of, its list still coming: kept apart (#691))
                    let was = std::mem::take(&mut *inc);
                    if let Some(older) = st.held.lock().unwrap().replace(was).and_then(|mut h| h.offer.take()) {
                        older.destroy();
                    }
                } else if let Some(old) = inc.offer.take() {
                    old.destroy();
                }
                *inc = Incoming::default();
                if let Some(o) = id {
                    let kinds = o.data::<OfferKinds>().map(|k| k.0.lock().unwrap().clone()).unwrap_or_default();
                    if kinds.iter().any(|k| k == "text/uri-list") {
                        o.accept(serial, Some("text/uri-list".into()));
                        o.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
                        // (the list read now, while it's over the window: the folders light up for it.
                        // No pipe: not taken, rather than waited for with nothing reading (#692))
                        if let Ok((r, w)) = std::io::pipe() {
                            o.receive("text/uri-list".into(), w.as_fd());
                            drop(w);
                            let (inc2, held, me, want) = (st.inc.clone(), st.held.clone(), st.clone(), o.id());
                            std::thread::spawn(move || {
                                let text = read_within(r, LIST_WAIT);
                                let files = uris(&text);
                                let mut i = inc2.lock().unwrap();
                                if i.offer.as_ref().is_some_and(|x| x.id() == want) {
                                    i.files = Some(files);
                                } else if let Some(h) = held.lock().unwrap().as_mut().filter(|h| h.offer.as_ref().is_some_and(|x| x.id() == want)) {
                                    h.files = Some(files);
                                }
                                drop(i);
                                me.wake();
                            });
                            inc.ok = true;
                        } else {
                            o.accept(serial, None);
                        }
                    } else {
                        o.accept(serial, None);
                    }
                    inc.offer = Some(o);
                    inc.at = Some((x, y));
                }
                drop(inc);
                st.wake();
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                let mut inc = st.inc.lock().unwrap();
                if inc.offer.is_some() {
                    inc.at = Some((x, y));
                }
                drop(inc);
                st.wake();
            }
            wl_data_device::Event::Leave => {
                let mut inc = st.inc.lock().unwrap();
                if !inc.dropped {
                    if let Some(o) = inc.offer.take() {
                        o.destroy();
                    }
                    *inc = Incoming { left: true, ..Default::default() };
                }
                drop(inc);
                st.wake();
            }
            wl_data_device::Event::Drop => {
                let mut inc = st.inc.lock().unwrap();
                if inc.offer.is_some() {
                    inc.dropped = true;
                    inc.dropped_at = Some(std::time::Instant::now());
                }
                drop(inc);
                st.wake();
            }
            _ => {}
        }
    }

    event_created_child!(Shared, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, OfferKinds::default()),
    ]);
}

impl Dispatch<WlDataOffer, OfferKinds> for Shared {
    fn event(st: &mut Self, offer: &WlDataOffer, ev: <WlDataOffer as Proxy>::Event, kinds: &OfferKinds, _: &Connection, _: &QueueHandle<Self>) {
        use wayland_client::protocol::wl_data_offer::Event;
        match ev {
            Event::Offer { mime_type } => kinds.0.lock().unwrap().push(mime_type),
            Event::Action { dnd_action: WEnum::Value(a) } => {
                let mut inc = st.inc.lock().unwrap();
                if inc.offer.as_ref().is_some_and(|o| o == offer) {
                    inc.moving = a.contains(DndAction::Move);
                }
            }
            _ => {}
        }
    }
}

/// what comes down a pipe, given `most` to come whole: a sender that keeps it open is given up on
/// (what came by then is dropped)
fn read_within(r: std::io::PipeReader, most: std::time::Duration) -> String {
    use std::os::fd::AsRawFd;
    let end = std::time::Instant::now() + most;
    let mut r = r;
    let (mut out, mut buf) = (Vec::new(), [0u8; 8192]);
    loop {
        let left = end.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return String::new();
        }
        let mut pfd = libc::pollfd { fd: r.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let n = unsafe { libc::poll(&mut pfd, 1, left.as_millis().min(1000) as i32) };
        if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return String::new();
        }
        if n <= 0 {
            continue;
        }
        match r.read(&mut buf) {
            Ok(0) => return String::from_utf8_lossy(&out).into_owned(),
            Ok(k) => out.extend_from_slice(&buf[..k]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return String::new(),
        }
    }
}

/// the files in a text/uri-list (this computer's file:// ones; # lines are notes)
fn uris(text: &str) -> Vec<PathBuf> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(crate::util::path_of_uri).collect()
}

impl Dispatch<WlDataSource, ()> for Shared {
    fn event(st: &mut Self, source: &WlDataSource, ev: wl_data_source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match ev {
            wl_data_source::Event::Send { mime_type, fd } => {
                // (written on a thread of its own: a slow reader filled the pipe and the window
                // waited on it, the queue it locks each frame held meanwhile (#690))
                let text = payload(&mime_type, &st.files.lock().unwrap());
                let mut f = std::fs::File::from(fd);
                std::thread::spawn(move || {
                    let _ = f.write_all(text.as_bytes());
                });
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                source.destroy();
                st.active.store(false, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_handed_over() {
        let f = vec![PathBuf::from("/home/me/a b.txt"), PathBuf::from("/tmp/c")];
        assert_eq!(payload("text/uri-list", &f), "file:///home/me/a%20b.txt\r\nfile:///tmp/c\r\n");
        assert_eq!(payload("text/plain", &f), "/home/me/a b.txt\n/tmp/c");
    }

    /// a list read whole; one whose sender never ends it given up on (#692)
    #[test]
    fn lists_come_or_are_given_up_on() {
        let (r, mut w) = std::io::pipe().unwrap();
        w.write_all(b"file:///tmp/a\r\n").unwrap();
        drop(w);
        assert_eq!(read_within(r, std::time::Duration::from_secs(5)), "file:///tmp/a\r\n");
        let (r, mut w) = std::io::pipe().unwrap();
        w.write_all(b"file:///tmp/a").unwrap();
        let t = std::time::Instant::now();
        assert_eq!(read_within(r, std::time::Duration::from_millis(300)), "");
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
        drop(w);
    }

    #[test]
    fn what_comes_in() {
        assert_eq!(uris("# from a file manager\r\nfile:///home/me/a%20b.txt\r\nhttps://example.org/x\r\nfile:///tmp/c\r\n"), vec![PathBuf::from("/home/me/a b.txt"), PathBuf::from("/tmp/c")]);
    }
}
