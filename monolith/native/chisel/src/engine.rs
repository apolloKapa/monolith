//! Chisel's engine: a thread that presses a mouse button where the pointer is, as often as asked,
//! until it's told to stop, has clicked as many times as asked, or can't any more. The clicks go out
//! through the desktop's virtual pointer (zwlr_virtual_pointer_v1: Hyprland, sway, niri, Bedrock…) or,
//! where the desktop has none (GNOME, KDE, X11), through the kernel (/dev/uinput). It moves the
//! pointer only when it's asked to click at a set place, and never reads anything.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::sync::mpsc::Sender;
use serde_json::Value;

/// the gap between two clicks, in ms: the shortest and the longest it can be set to
pub const FASTEST: f64 = 1.0;
pub const SLOWEST: f64 = 359_999_999.0;
/// the most clicks it can be set to stop after
pub const MOST: u64 = 999_999;
/// "start after" choices, in seconds
pub const DELAYS: [u32; 4] = [0, 3, 5, 10];
/// started from its own window: at least this long to get the pointer where the clicks should go
pub const WINDOW_DELAY: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Single, Double, Hold }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conf {
    /// ms between two clicks
    pub every: f64,
    /// a little uneven, as a hand is
    pub uneven: bool,
    /// the button's code (BTN_LEFT 0x110, BTN_RIGHT 0x111, BTN_MIDDLE 0x112)
    pub button: u32,
    pub kind: Kind,
    /// stop after this many clicks (0: never)
    pub after: u64,
    /// the number kept for "stop after" while it goes on until it's stopped
    pub times: u64,
    /// seconds before the first click
    pub delay: u32,
    /// at a picked place (`at`, on its screen), not where the pointer is
    pub fixed: bool,
    pub at: (i32, i32),
}

/// a picked place: on which screen, how big that is, and where on it (logical)
#[derive(Clone, Debug, PartialEq)]
pub struct Spot { pub screen: String, pub size: (i32, i32), pub at: (i32, i32) }

impl Default for Conf {
    fn default() -> Self { Conf { every: 100.0, uneven: false, button: 0x110, kind: Kind::Single, after: 0, times: 100, delay: 0, fixed: false, at: (0, 0) } }
}

impl Conf {
    /// as the settings have it; anything odd in them is what it comes with
    pub fn of(v: &Value) -> Conf {
        let c = v;
        let d = Conf::default();
        Conf {
            every: c["every"].as_f64().filter(|e| e.is_finite()).map_or(d.every, |e| e.clamp(FASTEST, SLOWEST)),
            uneven: c["uneven"].as_bool() == Some(true),
            button: match c["button"].as_str() { Some("right") => 0x111, Some("middle") => 0x112, _ => 0x110 },
            kind: match c["kind"].as_str() { Some("double") => Kind::Double, Some("hold") => Kind::Hold, _ => Kind::Single },
            after: c["after"].as_u64().map_or(0, |n| n.min(MOST)),
            times: c["times"].as_u64().or(c["after"].as_u64()).filter(|n| *n > 0).map_or(d.times, |n| n.min(MOST)),
            delay: c["delay"].as_u64().map_or(0, |n| n.min(60) as u32),
            fixed: c["place"]["on"].as_bool() == Some(true),
            at: (coord(&c["place"]["x"]), coord(&c["place"]["y"])),
        }
    }
    /// the gap as hours, minutes, seconds and milliseconds
    pub fn parts(&self) -> [u64; 4] { let ms = self.every.round().max(1.0) as u64; [ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000] }
}
impl Conf {
    /// as the settings keep it
    pub fn to(self) -> Value {
        serde_json::json!({
            "every": self.every, "uneven": self.uneven,
            "button": match self.button { 0x111 => "right", 0x112 => "middle", _ => "left" },
            "kind": match self.kind { Kind::Double => "double", Kind::Hold => "hold", Kind::Single => "single" },
            "after": self.after, "times": self.times, "delay": self.delay,
            "place": { "on": self.fixed, "x": self.at.0, "y": self.at.1 },
        })
    }
}
/// hours, minutes, seconds and milliseconds as one gap (more than 59 of one goes into the next)
pub fn gap_of(p: [u64; 4]) -> f64 { ((p[0] * 3_600_000 + p[1] * 60_000 + p[2] * 1000 + p[3]) as f64).clamp(FASTEST, SLOWEST) }
fn coord(v: &Value) -> i32 { v.as_f64().filter(|n| n.is_finite()).map_or(0, |n| n.clamp(0.0, 99_999.0) as i32) }

/// a gap in words' numbers: clicks a second, or the seconds, minutes or hours between two
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace { ASecond(f64), Secs(f64), Mins(f64), Hours(f64) }
pub fn pace(every: f64) -> Pace {
    let r = |n: f64| (n * 10.0).round() / 10.0;
    if every <= 500.0 { Pace::ASecond(r(1000.0 / every)) } else if every < 59_950.0 { Pace::Secs(r(every / 1000.0)) } else if every < 3_597_000.0 { Pace::Mins(r(every / 60_000.0)) } else { Pace::Hours(r(every / 3_600_000.0)) }
}

/// what it's doing: 0 nothing, 1 counting down, 2 clicking
pub static STATE: AtomicU8 = AtomicU8::new(0);
/// clicks made since it was started
pub static COUNT: AtomicU64 = AtomicU64::new(0);
/// seconds left of the countdown
pub static LEFT: AtomicU32 = AtomicU32::new(0);
/// how the clicks go out: 0 not known yet, 1 the desktop's virtual pointer, 2 the kernel
pub static WAY: AtomicU8 = AtomicU8::new(0);

#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    /// counting down, clicking, another click made: look again
    Changed,
    /// it stopped by itself: it clicked as often as asked (None) or couldn't go on (why)
    Ended(Option<Why>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// no virtual pointer here and the kernel's not open to us
    NoWay,
    /// the clicks stopped going out (the desktop went away)
    Lost,
    /// the pointer can't be put at a picked place here
    NoAim,
}

/// one going: dropped, it stops (and lets go of a held button)
pub struct Run { stop: Arc<AtomicBool>, th: Option<std::thread::JoinHandle<()>> }
impl Drop for Run {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.th.take() { t.thread().unpark(); let _ = t.join(); }
        STATE.store(0, Ordering::Relaxed);
    }
}

/// something a button can be pressed through
trait Out {
    fn button(&mut self, code: u32, down: bool) -> bool;
    /// the pointer put at the picked place, if there's one
    fn aim(&mut self) -> bool { true }
}

// ── the desktop's virtual pointer ──

mod vp {
    use wayland_client::{globals::{registry_queue_init, GlobalListContents}, protocol::{wl_output, wl_pointer::ButtonState, wl_registry, wl_seat}, Connection, Dispatch, EventQueue, QueueHandle};
    use wayland_protocols_wlr::virtual_pointer::v1::client::{zwlr_virtual_pointer_manager_v1 as mgr, zwlr_virtual_pointer_v1 as ptr};

    /// the screens' names, as the desktop says them
    #[derive(Default)]
    pub struct S { names: Vec<(u32, String)> }
    impl Dispatch<wl_output::WlOutput, u32> for S {
        fn event(s: &mut S, _: &wl_output::WlOutput, e: wl_output::Event, id: &u32, _: &Connection, _: &QueueHandle<S>) { if let wl_output::Event::Name { name } = e { s.names.push((*id, name)); } }
    }
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for S { fn event(_: &mut S, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<S>) {} }
    impl Dispatch<wl_seat::WlSeat, ()> for S { fn event(_: &mut S, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<S>) {} }
    impl Dispatch<mgr::ZwlrVirtualPointerManagerV1, ()> for S { fn event(_: &mut S, _: &mgr::ZwlrVirtualPointerManagerV1, _: mgr::Event, _: &(), _: &Connection, _: &QueueHandle<S>) {} }
    impl Dispatch<ptr::ZwlrVirtualPointerV1, ()> for S { fn event(_: &mut S, _: &ptr::ZwlrVirtualPointerV1, _: ptr::Event, _: &(), _: &Connection, _: &QueueHandle<S>) {} }

    /// the screens: their names and how big they are, in pixels as they stand (turned ones too)
    pub fn screens() -> Vec<(String, (i32, i32))> {
        #[derive(Default)]
        struct L { v: Vec<(u32, String, (i32, i32), bool)> }
        impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for L { fn event(_: &mut L, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<L>) {} }
        impl Dispatch<wl_output::WlOutput, u32> for L {
            fn event(s: &mut L, _: &wl_output::WlOutput, e: wl_output::Event, id: &u32, _: &Connection, _: &QueueHandle<L>) {
                let Some(o) = s.v.iter_mut().find(|o| o.0 == *id) else { return };
                match e {
                    wl_output::Event::Name { name } => o.1 = name,
                    wl_output::Event::Mode { flags, width, height, .. } if flags.into_result().is_ok_and(|f| f.contains(wl_output::Mode::Current)) => o.2 = (width, height),
                    wl_output::Event::Geometry { transform, .. } => { use wl_output::Transform::*; o.3 = matches!(transform.into_result(), Ok(_90 | _270 | Flipped90 | Flipped270)); }
                    _ => {}
                }
            }
        }
        let list = || -> Option<Vec<(String, (i32, i32))>> {
            let conn = Connection::connect_to_env().ok()?;
            let (globals, mut q) = registry_queue_init::<L>(&conn).ok()?;
            let qh = q.handle();
            let mut st = L::default();
            for g in globals.contents().clone_list().into_iter().filter(|g| g.interface == "wl_output" && g.version >= 4) {
                st.v.push((g.name, String::new(), (0, 0), false));
                globals.registry().bind::<wl_output::WlOutput, u32, L>(g.name, 4, &qh, g.name);
            }
            q.roundtrip(&mut st).ok()?;
            Some(st.v.into_iter().filter(|o| !o.1.is_empty() && o.2.0 > 0).map(|o| (o.1, if o.3 { (o.2.1, o.2.0) } else { o.2 })).collect())
        };
        list().unwrap_or_default()
    }

    pub struct Vp { conn: Connection, q: EventQueue<S>, p: ptr::ZwlrVirtualPointerV1, t0: std::time::Instant, spot: Option<super::Spot> }
    impl Vp {
        /// `spot`: a pointer for that place's screen (none, when that screen isn't there)
        pub fn new(spot: Option<&super::Spot>) -> Option<Vp> {
            let conn = Connection::connect_to_env().ok()?;
            let (globals, mut q) = registry_queue_init::<S>(&conn).ok()?;
            let qh = q.handle();
            let m: mgr::ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ()).ok()?;
            let seat: Option<wl_seat::WlSeat> = globals.bind(&qh, 1..=7, ()).ok();
            let mut st = S::default();
            let p = match spot {
                None => m.create_virtual_pointer(seat.as_ref(), &qh, ()),
                Some(spot) => {
                    let outs: Vec<(u32, wl_output::WlOutput)> = globals.contents().clone_list().into_iter().filter(|g| g.interface == "wl_output" && g.version >= 4)
                        .map(|g| (g.name, globals.registry().bind::<wl_output::WlOutput, u32, S>(g.name, 4, &qh, g.name))).collect();
                    q.roundtrip(&mut st).ok()?;
                    let id = st.names.iter().find(|n| n.1 == spot.screen)?.0;
                    let out = &outs.iter().find(|o| o.0 == id)?.1;
                    if wayland_client::Proxy::version(&m) < 2 { return None; }
                    m.create_virtual_pointer_with_output(seat.as_ref(), Some(out), &qh, ())
                }
            };
            q.roundtrip(&mut st).ok()?;
            Some(Vp { conn, q, p, t0: std::time::Instant::now(), spot: spot.cloned() })
        }
        /// sent; what the desktop says to us is read away, or its side of the socket fills up
        fn send(&mut self) -> bool {
            self.p.frame();
            let mut st = S::default();
            let _ = self.q.dispatch_pending(&mut st);
            if let Some(g) = self.conn.prepare_read() { let _ = g.read(); let _ = self.q.dispatch_pending(&mut st); }
            // (busy for a moment: it goes out with the next one)
            match self.conn.flush() { Ok(()) => true, Err(wayland_client::backend::WaylandError::Io(e)) => e.kind() == std::io::ErrorKind::WouldBlock, Err(_) => false }
        }
    }
    impl super::Out for Vp {
        fn button(&mut self, code: u32, down: bool) -> bool {
            self.p.button(self.t0.elapsed().as_millis() as u32, code, if down { ButtonState::Pressed } else { ButtonState::Released });
            self.send()
        }
        fn aim(&mut self) -> bool {
            let Some(s) = &self.spot else { return true };
            let (w, h) = (s.size.0.max(1) as u32, s.size.1.max(1) as u32);
            self.p.motion_absolute(self.t0.elapsed().as_millis() as u32, (s.at.0.max(0) as u32).min(w - 1), (s.at.1.max(0) as u32).min(h - 1), w, h);
            self.send()
        }
    }
    impl Drop for Vp { fn drop(&mut self) { self.p.destroy(); let _ = self.conn.flush(); } }
}

// ── the kernel (uinput) ──

#[cfg(target_os = "linux")]
mod kernel {
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;

    const EV_SYN: u16 = 0; const EV_KEY: u16 = 1; const EV_REL: u16 = 2;
    // (_IOW('U', 100..102, int), _IOW('U', 3, struct uinput_setup), _IO('U', 1), _IO('U', 2))
    const UI_SET_EVBIT: u64 = 0x4004_5564; const UI_SET_KEYBIT: u64 = 0x4004_5565; const UI_SET_RELBIT: u64 = 0x4004_5566;
    const UI_DEV_SETUP: u64 = 0x405c_5503; const UI_DEV_CREATE: u64 = 0x5501; const UI_DEV_DESTROY: u64 = 0x5502;

    #[repr(C)]
    struct Setup { bustype: u16, vendor: u16, product: u16, version: u16, name: [u8; 80], ff: u32 }
    #[repr(C)]
    struct Event { time: libc::timeval, kind: u16, code: u16, value: i32 }

    pub struct Mouse { fd: OwnedFd }
    impl Mouse {
        /// a mouse with three buttons that never moves; None: the kernel isn't open to us
        pub fn new() -> Option<Mouse> {
            let f = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open("/dev/uinput").ok()?;
            let fd: OwnedFd = f.into();
            let raw = fd.as_raw_fd();
            let set = |req: u64, v: libc::c_int| unsafe { libc::ioctl(raw, req as _, v) } >= 0;
            if !set(UI_SET_EVBIT, EV_KEY as _) || !set(UI_SET_EVBIT, EV_REL as _) { return None; }
            for b in [0x110, 0x111, 0x112] { if !set(UI_SET_KEYBIT, b) { return None; } }
            // (it says it could move: that's what makes it a mouse to the desktop. It never does)
            for a in [0, 1] { if !set(UI_SET_RELBIT, a) { return None; } }
            let mut s = Setup { bustype: 0x06, vendor: 0x4d4f, product: 0x4e4f, version: 1, name: [0; 80], ff: 0 };
            let name = b"Chisel";
            s.name[..name.len()].copy_from_slice(name);
            if unsafe { libc::ioctl(raw, UI_DEV_SETUP as _, &s as *const Setup) } < 0 { return None; }
            if unsafe { libc::ioctl(raw, UI_DEV_CREATE as _) } < 0 { return None; }
            Some(Mouse { fd })
        }
        fn put(&self, kind: u16, code: u16, value: i32) -> bool {
            let e = Event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, kind, code, value };
            let n = std::mem::size_of::<Event>();
            unsafe { libc::write(self.fd.as_raw_fd(), &e as *const Event as *const libc::c_void, n) == n as isize }
        }
    }
    impl super::Out for Mouse {
        fn button(&mut self, code: u32, down: bool) -> bool { self.put(EV_KEY, code as u16, down as i32) && self.put(EV_SYN, 0, 0) }
    }
    impl Drop for Mouse { fn drop(&mut self) { unsafe { libc::ioctl(self.fd.as_raw_fd(), UI_DEV_DESTROY as _); } } }
}

pub use vp::screens;

/// CHISEL_KERNEL: 1 only through the kernel, 0 never through it (a desktop inside a
/// window: the kernel's clicks would land on the real one, outside it). Not set: when there's no
/// virtual pointer
fn kernel_wish() -> Option<bool> { match std::env::var("CHISEL_KERNEL").ok()?.as_str() { "1" => Some(true), "0" => Some(false), _ => None } }


#[cfg(target_os = "linux")]
fn kernel_out() -> Option<Box<dyn Out>> { kernel::Mouse::new().map(|m| Box::new(m) as Box<dyn Out>) }
#[cfg(not(target_os = "linux"))]
fn kernel_out() -> Option<Box<dyn Out>> { None }

fn out(spot: Option<&Spot>) -> Option<(Box<dyn Out>, u8)> {
    if kernel_wish() != Some(true) { if let Some(v) = vp::Vp::new(spot) { return Some((Box::new(v), 1)); } }
    // (the kernel's mouse has no places, only movement)
    if kernel_wish() == Some(false) || spot.is_some() { return None; }
    let k = kernel_out()?;
    // (a new device: the desktop takes a moment to see it, and clicks before that are lost)
    std::thread::sleep(Duration::from_millis(350));
    Some((k, 2))
}

/// a number in 0..1 that's different every time (xorshift; evenness doesn't matter here)
fn chance(seed: &mut u64) -> f64 { *seed ^= *seed << 13; *seed ^= *seed >> 7; *seed ^= *seed << 17; (*seed >> 11) as f64 / (1u64 << 53) as f64 }

/// how long the button stays down in a click: a real press, but never most of the gap
pub fn press_ms(every: f64) -> f64 { (every * 0.4).clamp(0.4, 22.0) }

/// asleep until then, or until it's told to stop (true)
fn wait(until: Instant, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) { return true; }
        let now = Instant::now();
        if now >= until { return false; }
        // (short naps: a stop is heard within 20 ms, and the last one lands on time)
        std::thread::park_timeout((until - now).min(Duration::from_millis(20)));
    }
}

/// start clicking; whoever asked hears of what changes through `tell`
pub fn start(c: Conf, spot: Option<Spot>, tell: Sender<Msg>) -> Run {
    let stop = Arc::new(AtomicBool::new(false));
    COUNT.store(0, Ordering::Relaxed);
    LEFT.store(c.delay, Ordering::Relaxed);
    STATE.store(if c.delay > 0 { 1 } else { 2 }, Ordering::Relaxed);
    let st = stop.clone();
    let th = std::thread::Builder::new().name("clicks".into()).spawn(move || {
        let ended = run(c, spot, &st, &tell);
        STATE.store(0, Ordering::Relaxed);
        // (told to stop: whoever told it knows)
        if !st.load(Ordering::Relaxed) || ended.is_some() { let _ = tell.send(Msg::Ended(ended)); }
    }).ok();
    Run { stop, th }
}

fn run(c: Conf, spot: Option<Spot>, stop: &AtomicBool, tell: &Sender<Msg>) -> Option<Why> {
    // the countdown, a second at a time
    let t0 = Instant::now();
    for left in (1..=c.delay).rev() {
        LEFT.store(left, Ordering::Relaxed);
        let _ = tell.send(Msg::Changed);
        if wait(t0 + Duration::from_secs((c.delay - left + 1) as u64), stop) { return None; }
    }
    let Some((mut o, how)) = out(spot.as_ref()) else { return Some(if spot.is_some() { Why::NoAim } else { Why::NoWay }) };
    WAY.store(how, Ordering::Relaxed);
    if stop.load(Ordering::Relaxed) { return None; }
    clicks(&c, stop, tell, o.as_mut())
}

/// the clicking itself, through whatever presses the button
fn clicks(c: &Conf, stop: &AtomicBool, tell: &Sender<Msg>, o: &mut dyn Out) -> Option<Why> {
    LEFT.store(0, Ordering::Relaxed);
    STATE.store(2, Ordering::Relaxed);
    let _ = tell.send(Msg::Changed);
    let mut seed = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1) ^ 0x9E37_79B9_7F4A_7C15;
    let mut told = Instant::now();
    if c.kind == Kind::Hold {
        // held down until it's stopped
        if !o.aim() || !o.button(c.button, true) { return Some(Why::Lost); }
        COUNT.store(1, Ordering::Relaxed);
        while !wait(Instant::now() + Duration::from_secs(3600), stop) {}
        o.button(c.button, false);
        return None;
    }
    let down = press_ms(c.every);
    let mut next = Instant::now();
    let mut n = 0u64;
    loop {
        let presses = if c.kind == Kind::Double { 2 } else { 1 };
        for i in 0..presses {
            if !o.aim() || !o.button(c.button, true) { return Some(Why::Lost); }
            let stopped = wait(Instant::now() + Duration::from_secs_f64(down / 1000.0 / presses as f64), stop);
            // (never left held)
            if !o.button(c.button, false) { return Some(Why::Lost); }
            if stopped { return None; }
            if i + 1 < presses && wait(Instant::now() + Duration::from_secs_f64((down * 1.5).min(40.0) / 1000.0), stop) { return None; }
        }
        // (counted here and shown from COUNT)
        n += 1;
        COUNT.store(n, Ordering::Relaxed);
        if c.after > 0 && n >= c.after { return None; }
        // (the count on screen: a few times a second is enough)
        if told.elapsed() >= Duration::from_millis(120) { told = Instant::now(); let _ = tell.send(Msg::Changed); }
        // (uneven: each gap up to a fifth shorter or longer; on average as asked)
        let gap = if c.uneven { c.every * (0.8 + 0.4 * chance(&mut seed)) } else { c.every };
        next += Duration::from_secs_f64(gap / 1000.0);
        let now = Instant::now();
        // (fallen behind, a busy computer: on from here, not a burst to catch up)
        if next < now { next = now; }
        if wait(next, stop) { return None; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn settings_are_read_and_kept_in_bounds() {
        let c = Conf::of(&serde_json::json!({}));
        assert_eq!(c, Conf::default());
        let c = Conf::of(&serde_json::json!({ "every": 0.001, "uneven": true, "button": "right", "kind": "double", "after": 25, "delay": 900 }));
        assert_eq!((c.every, c.uneven, c.button, c.kind, c.after, c.delay), (FASTEST, true, 0x111, Kind::Double, 25, 60));
        let c = Conf::of(&serde_json::json!({ "every": "fast", "button": 7, "kind": "wild", "after": -3 }));
        assert_eq!(c, Conf::default());
        assert_eq!(c.times, Conf::default().times);
        assert_eq!(Conf::of(&serde_json::json!({ "every": 1e12 })).every, SLOWEST);
        let c = Conf::of(&serde_json::json!({ "after": 0, "times": 40, "place": { "on": true, "x": -4, "y": 812.6 } }));
        assert_eq!((c.after, c.times, c.fixed, c.at), (0, 40, true, (0, 812)));
    }

    #[test]
    fn what_is_kept_is_what_is_read() {
        let c = Conf { every: 1234.0, uneven: true, button: 0x112, kind: Kind::Hold, after: 7, times: 7, delay: 5, fixed: true, at: (10, 20) };
        assert_eq!(Conf::of(&c.to()), c);
    }

    #[test]
    fn a_gap_is_hours_minutes_seconds_and_milliseconds() {
        for (ms, p) in [(1.0, [0, 0, 0, 1]), (100.0, [0, 0, 0, 100]), (1500.0, [0, 0, 1, 500]), (61_002.0, [0, 1, 1, 2]), (7_323_004.0, [2, 2, 3, 4]), (SLOWEST, [99, 59, 59, 999])] {
            assert_eq!(Conf { every: ms, ..Conf::default() }.parts(), p);
            assert_eq!(gap_of(p), ms);
        }
        // (none at all is the shortest; 90 minutes are an hour and a half)
        assert_eq!(gap_of([0; 4]), FASTEST);
        assert_eq!(Conf { every: gap_of([0, 90, 0, 0]), ..Conf::default() }.parts(), [1, 30, 0, 0]);
        assert_eq!(Conf { every: 1000.0 / 60.0, ..Conf::default() }.parts(), [0, 0, 0, 17]);
        assert_eq!((pace(100.0), pace(2000.0), pace(1000.0 / 3.0)), (Pace::ASecond(10.0), Pace::Secs(2.0), Pace::ASecond(3.0)));
        assert_eq!((pace(60_000.0), pace(5_400_000.0), pace(150_000.0)), (Pace::Mins(1.0), Pace::Hours(1.5), Pace::Mins(2.5)));
    }

    #[test]
    fn a_press_is_short_and_never_most_of_the_gap() {
        for s in [1.0, 2.0, 5.0, 10.0, 50.0, 100.0, 1000.0, SLOWEST] { let d = press_ms(s); assert!(d >= 0.4 && d <= 22.0 && d < s * 0.5, "{s} {d}"); }
    }

    /// what a pretend button saw: (down, at)
    struct Seen(Arc<std::sync::Mutex<Vec<(bool, Instant)>>>);
    impl Out for Seen { fn button(&mut self, _: u32, down: bool) -> bool { self.0.lock().unwrap().push((down, Instant::now())); true } }

    #[test]
    fn uneven_gaps_stay_within_a_fifth_and_average_out() {
        let mut seed = 12345u64 | 1;
        let v: Vec<f64> = (0..4000).map(|_| 0.8 + 0.4 * chance(&mut seed)).collect();
        assert!(v.iter().all(|x| (0.8..=1.2).contains(x)));
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        assert!((mean - 1.0).abs() < 0.02, "{mean}");
    }

    #[test]
    fn it_clicks_as_often_as_asked_then_stops_with_the_button_up() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (tx, _rx) = channel::<Msg>();
        let stop = AtomicBool::new(false);
        for (kind, per) in [(Kind::Single, 1usize), (Kind::Double, 2)] {
            seen.lock().unwrap().clear();
            let c = Conf { every: 20.0, after: 8, kind, ..Conf::default() };
            let t = Instant::now();
            assert_eq!(clicks(&c, &stop, &tx, &mut Seen(seen.clone())), None);
            let v = seen.lock().unwrap().clone();
            assert_eq!(v.len(), 8 * per * 2, "{kind:?}");
            for (i, e) in v.iter().enumerate() { assert_eq!(e.0, i % 2 == 0, "down, up, down, up… ({kind:?})"); }
            // (eight clicks 20 ms apart: seven gaps, give or take a busy computer)
            let took = t.elapsed().as_secs_f64() * 1000.0;
            assert!((130.0..700.0).contains(&took), "{took} ms");
        }
        // held: down once, up when it's stopped
        seen.lock().unwrap().clear();
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sn) = (stop.clone(), seen.clone());
        let th = std::thread::spawn(move || clicks(&Conf { kind: Kind::Hold, ..Conf::default() }, &st, &tx, &mut Seen(sn)));
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(seen.lock().unwrap().iter().map(|e| e.0).collect::<Vec<_>>(), vec![true]);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(th.join().unwrap(), None);
        assert_eq!(seen.lock().unwrap().iter().map(|e| e.0).collect::<Vec<_>>(), vec![true, false]);
    }

    #[test]
    fn stopped_in_the_middle_of_a_press_the_button_still_comes_up() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (tx, _rx) = channel::<Msg>();
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sn) = (stop.clone(), seen.clone());
        let th = std::thread::spawn(move || clicks(&Conf { every: 5.0, ..Conf::default() }, &st, &tx, &mut Seen(sn)));
        std::thread::sleep(Duration::from_millis(60));
        stop.store(true, Ordering::Relaxed);
        assert_eq!(th.join().unwrap(), None);
        let v = seen.lock().unwrap();
        assert!(v.len() >= 4 && v.len() % 2 == 0 && !v.last().unwrap().0, "{}", v.len());
    }

    #[test]
    fn waiting_ends_early_when_told_to_stop() {
        let stop = AtomicBool::new(true);
        let t = Instant::now();
        assert!(wait(t + Duration::from_secs(5), &stop));
        assert!(t.elapsed() < Duration::from_millis(200));
        let stop = AtomicBool::new(false);
        assert!(!wait(Instant::now() + Duration::from_millis(30), &stop));
    }
}
