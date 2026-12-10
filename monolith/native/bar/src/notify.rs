//! Notifications: the org.freedesktop.Notifications server (D-Bus, zbus) and the popups' picture.
//! Taken only when no one else has the name (a running notification daemon, Monolith's shell, is
//! left alone).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use calloop::channel::Sender;
use tiny_skia::PixmapMut;
use zbus::zvariant::OwnedValue;

use crate::draw::Painter;

pub const W: u32 = 390;
/// a card's margin: 12, more as Roundness makes its corners cut in (its picture and its words
/// stay clear of the curve)
fn pad() -> f32 { crate::draw::pad_in(16.0, 390.0, 2000.0, 12.0) }
const GAP: f32 = 8.0;
pub const IN_MS: f32 = 420.0;
/// how long a dismissed card takes to slide off (Notifs.leaveMs)
pub const LEAVE_MS: f32 = 240.0;
/// room over the cards for one dropping in from above (the surface starts that far up)
pub const HEAD: f32 = 40.0;
/// how far the cards stand in from the screen's side they're at
pub const EDGE: u32 = 12;

thread_local! {
    /// the side of the screen the popups are at: 1 the right, -1 the left, 0 the middle. A card
    /// dismissed slides off that way; it always went right, so anywhere but at the right it slid
    /// into the edge of the popups' own surface and was cut off there in the middle of the screen
    static SIDE: std::cell::Cell<i8> = const { std::cell::Cell::new(1) };
}
pub fn set_side(s: i8) { SIDE.with(|c| c.set(s.signum())); }
pub fn side() -> i8 { SIDE.with(|c| c.get()) }

thread_local! {
    /// Island under a bar along the top: the newest card is part of the bar, its colour and its
    /// ears' size (the curves joining it to the bar's underside). The surface's top is then
    /// HEAD over the bar's bottom edge, and nothing is drawn over that edge: a card comes down out
    /// of the bar and goes back up into it
    static JOIN: std::cell::Cell<Option<(tiny_skia::Color, f32)>> = const { std::cell::Cell::new(None) };
    /// a card drawn without its own background (the joined one has the bar's shape under it)
    static BARE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn set_join(j: Option<(tiny_skia::Color, f32)>) { JOIN.with(|c| c.set(j)); }
pub fn joined() -> Option<(tiny_skia::Color, f32)> { JOIN.with(|c| c.get()) }
fn ear_room() -> f32 { joined().map_or(0.0, |j| j.1.ceil()) }
/// the popups' surface: the cards and, at a side, the strip between them and the screen's edge
/// (a card sliding off goes out over it, off the screen itself); joined to the bar, room for the ears
pub fn width() -> u32 { W + if side() != 0 { EDGE + BLEED } else { 2 * BLEED } + 2 * ear_room() as u32 }
/// room round the cards inside their surface, at the sides that aren't the screen's edge and under
/// the last card: a style's way in or out may reach past a card's own place (Aero swells before it
/// pops), and was cut off at the surface's edges, on every side
pub const BLEED: u32 = 30;
pub const BLEED_B: u32 = 12;
/// where the cards start in that surface
pub fn x0() -> f32 { if side() < 0 { EDGE as f32 } else { BLEED as f32 + ear_room() } }

/// a card as the joined one is drawn: the bar's shape and colour under it (thrown.rs's copy)
pub fn draw_joined(p: &mut Painter, pm: &mut PixmapMut, n: &Note, w: f32, ch: f32, s: f32, col: tiny_skia::Color) {
    let r = 16.0 * s;
    joined_body(pm, 0.0, 0.0, w * s, ch * s, r, col);
    BARE.with(|b| b.set(true));
    draw_card(p, pm, n, 0.0, 0.0, w, ch, s, true, false);
    BARE.with(|b| b.set(false));
}
/// the joined card's shape: square along the bar, its other corners the system's (Roundness,
/// square or cut, as every card's): a card reaching up past the picture's top, its top corners cut off
fn joined_body(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: tiny_skia::Color) {
    let up = h.max(r * 2.0) + 2.0;
    crate::draw::Painter::pill_plain(pm, x, y - up, w, h + up, r, col);
}

// ── the popups' motion, as the shell's Popups.qml: a card drops in from above with a little
// overshoot and fades in, a dismissed one slides off towards the screen's edge and fades, and the
// others glide to their new places ──
struct Motion { born: Instant, y: f32, gone: Option<Instant>, held: bool }
thread_local! {
    static MOTION: std::cell::RefCell<(HashMap<u32, Motion>, Option<Instant>)> = std::cell::RefCell::new((HashMap::new(), None));
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// a card dismissed: it slides off first (the note's kept until then). False when it was never
/// drawn (nothing to slide: the note goes at once)
pub fn leave(id: u32) -> bool {
    MOTION.with(|m| match m.borrow_mut().0.get_mut(&id) {
        Some(x) => { if x.gone.is_none() { x.gone = Some(Instant::now()); } true }
        None => false,
    })
}
/// a note let go of, or a new one under an id used before (apps reuse theirs): nothing kept of the
/// old card's motion, or the new one took over "already slid off" and never showed
pub fn forget(id: u32) { MOTION.with(|m| { m.borrow_mut().0.remove(&id); }); }
/// a card replaced by its app while it was sliding off: it stays after all
pub fn revive(id: u32) { MOTION.with(|m| { if let Some(x) = m.borrow_mut().0.get_mut(&id) { x.gone = None; } }); }
/// where a card is now in the stack (logical, from the first card's top), once it's been drawn
pub fn card_y(id: u32) -> Option<f32> { MOTION.with(|m| m.borrow().0.get(&id).map(|x| x.y)) }
/// a card being swiped: its copy is held under the pointer (thrown.rs), so it isn't drawn here
/// (its place is kept); back when it springs home
pub fn hold(id: u32, on: bool) { MOTION.with(|m| { if let Some(x) = m.borrow_mut().0.get_mut(&id) { x.held = on; } }); }
/// no popups left: nothing kept
pub fn reset() { MOTION.with(|m| { let mut m = m.borrow_mut(); m.0.clear(); m.1 = None; }); MOVING.with(|c| c.set(false)); }
/// where each card ends up (logical: x, y, w, h), the ones sliding off left out: what takes the pointer
/// (`pressed`: the card under a held button keeps the pointer while it's carried; given up as
/// soon as its copy took over, the pointer went to whatever was under the popups mid-swipe)
pub fn rests(notes: &[Note], hs: &[f32], pressed: Option<u32>) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    let mut y = 0.0;
    for (n, ch) in notes.iter().zip(hs) {
        if !leaving(n.id) && (pressed == Some(n.id) || !MOTION.with(|m| m.borrow().0.get(&n.id).is_some_and(|x| x.held))) { out.push((x0() as i32, (HEAD + y).floor() as i32, W as i32, ch.ceil() as i32)); }
        y += ch + GAP;
    }
    out
}
pub fn leaving(id: u32) -> bool { MOTION.with(|m| m.borrow().0.get(&id).is_some_and(|x| x.gone.is_some())) }
/// the dismissed cards that have slid off by now (to let go of); a card never drawn goes at once
pub fn gone(notes: &[Note]) -> Vec<u32> {
    MOTION.with(|m| { let m = m.borrow(); notes.iter().filter(|n| m.0.get(&n.id).is_some_and(|x| x.gone.is_some_and(|g| g.elapsed().as_secs_f32() * 1000.0 >= LEAVE_MS * crate::draw::anim_scale()))).map(|n| n.id).collect() })
}
fn out_back(t: f32) -> f32 { crate::draw::out_back(t, 1.2) }

/// A notification's way in and out in a style's own manner (its look's fx): where its card (drawn
/// at 0,0 on its own layer) is laid, and how faint. `t` is how far in it is (0..1), `away` how far
/// gone (0..1), the card's place `x`,`y` and size `w`,`h` in points, `s` the scale. None: the
/// shell's usual drop (Material). Every one stays within the card's own place give or take a little
/// travel, so nothing is cut off at the screen's edge; overshoots and sways follow the intensity
fn style_motion(fx: &str, t: f32, away: f32, x: f32, y: f32, w: f32, h: f32, s: f32, side: f32) -> Option<(tiny_skia::Transform, f32)> {
    use std::f32::consts::{PI, TAU};
    use tiny_skia::Transform as T;
    let amp = crate::draw::intensity().min(1.5);
    let ease = |u: f32| 1.0 - (1.0 - u).powi(3);
    let smooth = |u: f32| u * u * (3.0 - 2.0 * u);
    // (scaled, turned or stretched about a point of the card: (px, py) as fractions of it)
    let about = |px: f32, py: f32, sx: f32, sy: f32, deg: f32, dx: f32, dy: f32| {
        let (cx, cy) = ((x + w * px) * s, (y + h * py) * s);
        T::from_translate((x + dx) * s, (y + dy) * s).post_translate(-cx, -cy).post_scale(sx, sy).post_rotate(deg).post_translate(cx, cy)
    };
    let out = away * away;
    let m = match fx {
        // Frutiger Aero: floats up into place like a bubble, swelling a touch past its size and
        // settling, a little sway; going, it swells and pops away
        "aero" => {
            let z = (0.82 + 0.18 * crate::draw::out_back(t, 1.6)) * (1.0 + 0.1 * away);
            // (going, it swells about a point nearer the screen's side it's at: no further that
            // way than the strip it stands in from the edge, the rest into the room on its other side)
            let px = if away > 0.0 { 0.5 + 0.2 * side } else { 0.5 };
            let up = (1.0 - ease(t)) * crate::draw::travel(h * 0.08).min(h * 0.08);
            let sway = (t * TAU).sin() * 4.0 * (1.0 - t) * amp.min(1.0);
            (about(px, 0.5, z, z, 0.0, sway, up), (t * 2.2).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Liquid glass: a drop landing, wobbling like jelly as it settles; drawn back in going
        "liquid" => {
            let z = 0.92 + 0.08 * ease(t) - 0.06 * away;
            let j = 0.05 * amp * (t * 2.5 * PI).sin() * (1.0 - t);
            (about(0.5, 0.5, z * (1.0 + j), z * (1.0 - j), 0.0, 0.0, 0.0), (t * 2.5).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Terminal: printed a line at a time from the top; going, the picture of an old screen
        // switching off (squeezed to a line, then to a dot)
        "terminal" => {
            let sy_in = ((t * 6.0).ceil() / 6.0).max(1.0 / 6.0);
            let (sy, sx) = if away > 0.0 { ((1.0 - away / 0.6).max(0.02), if away > 0.6 { (1.0 - (away - 0.6) / 0.4).max(0.0) } else { 1.0 }) } else { (sy_in, 1.0) };
            (about(0.5, if away > 0.0 { 0.5 } else { 0.0 }, sx, sy, 0.0, 0.0, 0.0), if away >= 1.0 { 0.0 } else { 1.0 })
        }
        // Paper: dropped onto the desk, turning flat as it lands; going, it slides off askew
        "paper" => {
            let u = ease(t);
            let deg = -5.0 * amp * (1.0 - u) + 7.0 * out;
            (about(0.0, 0.0, 1.0, 1.0, deg, 0.0, -(1.0 - u) * crate::draw::travel(18.0) + out * 30.0), (t * 2.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Fjord: frosts over, settling from a breath larger; going, it thaws away
        "fjord" => {
            let z = 1.0 + 0.04 * (1.0 - ease(t)) - 0.02 * away;
            (about(0.5, 0.5, z, z, 0.0, 0.0, 0.0), smooth(t) * (1.0 - away))
        }
        // Doodle: wobbles in like a sticker slapped on; going, it's flicked away
        "doodle" => {
            let deg = 5.0 * amp * (t * 3.0 * PI).sin() * (1.0 - t) - 8.0 * out;
            let z = (0.9 + 0.1 * crate::draw::out_back(t, 1.4)) * (1.0 - 0.15 * out);
            (about(0.5, 0.5, z, z, deg, 0.0, 0.0), (t * 3.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Cyberpunk: glitches into place, jumping sideways and flickering; the same going
        "cyber" => {
            let k = if away > 0.0 { away } else { (1.0 - t / 0.5).max(0.0) };
            let n = ((t + away) * 37.0).floor();
            let jit = ((n * 12.9898).sin() * 43758.547).fract() - 0.5;
            let flick = if k > 0.0 && (n as i32) % 3 == 0 { 0.35 } else { 1.0 };
            (about(0.5, 0.5, 1.0, 1.0 - 0.6 * out, 0.0, jit * 16.0 * k * amp.max(0.3), 0.0), (t * 4.0).clamp(0.0, 1.0) * flick * (1.0 - out))
        }
        // Concrete: comes down hard and lands with a small bounce; going, it drops
        "concrete" => {
            let fall = |u: f32| { let u = u.min(1.0); if u < 0.7 { (u / 0.7).powi(2) } else { let b = (u - 0.7) / 0.3; 1.0 - 0.06 * amp * (b * PI).sin() } };
            (about(0.5, 0.5, 1.0, 1.0, 0.0, 0.0, -(1.0 - fall(t)) * crate::draw::travel(h * 0.5 + 16.0) + out * 24.0), (t * 5.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Industrial: slides in on a rail from its side and stops dead; going, back the same way
        "industrial" => {
            let dir = if side == 0.0 { 0.0 } else { side };
            let off = (1.0 - smooth(t)) + smooth(away);
            let (dx, dy) = if dir == 0.0 { (0.0, -off * crate::draw::travel(h * 0.6)) } else { (dir * off * crate::draw::travel(w * 0.35), 0.0) };
            (about(0.5, 0.5, 1.0, 1.0, 0.0, dx, dy), (t * 3.0).clamp(0.0, 1.0) * (1.0 - away))
        }
        // Fluid: poured in, stretching down from its top and settling; drains up going
        "fluid" => {
            let sp = crate::draw::spring(t * 0.6, 2.2, 0.45);
            let sy = (0.35 + 0.65 * sp) * (1.0 - 0.7 * out);
            (about(0.5, 0.0, 1.0 + 0.04 * (1.0 - sp.min(1.0)), sy.max(0.05), 0.0, 0.0, 0.0), (t * 3.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Christmas: hung like an ornament, swinging from its top and coming to rest; it falls going
        "christmas" => {
            let deg = 7.0 * amp * (t * 3.0 * PI).cos() * (1.0 - t).powf(1.5) + 10.0 * out;
            (about(0.5, 0.0, 1.0, 1.0, deg, 0.0, -(1.0 - ease(t)) * crate::draw::travel(14.0) + out * 30.0), (t * 2.5).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Luxe: a slow, even rise into place, no overshoot; going, it rises on and fades
        "luxe" => {
            let u = 1.0 - (1.0 - t).powi(5);
            (about(0.5, 0.5, 1.0, 1.0, 0.0, 0.0, (1.0 - u) * crate::draw::travel(12.0) - away * 10.0), smooth(t) * (1.0 - away))
        }
        _ => return None,
    };
    Some(m)
}

#[derive(Clone, Debug)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub summary: String,
    pub body: String,
    /// (key, label); "default" is a click on the card
    pub actions: Vec<(String, String)>,
    pub critical: bool,
    /// the app asked for no sound (the suppress-sound hint)
    pub quiet: bool,
    /// its icon (the app's, a theme name or a file)
    pub icon: String,
    /// when it goes by itself (None: stays until closed)
    pub expires: Option<Instant>,
    pub born: Instant,
}

pub enum Msg { New(Note), Close(u32) }

struct Server { tx: Sender<Msg>, next: Arc<AtomicU32> }

/// markup out of a body ("<b>x</b>" → "x"), the common entities back
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for ch in s.chars() {
        match ch { '<' => tag = true, '>' => tag = false, _ if !tag => out.push(ch), _ => {} }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "actions".into(), "persistence".into()] }

    #[zbus(out_args("name", "vendor", "version", "spec_version"))]
    fn get_server_information(&self) -> (String, String, String, String) {
        ("Monolith".into(), "Monolith".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: String, replaces_id: u32, app_icon: String, summary: String, body: String,
              actions: Vec<String>, hints: HashMap<String, OwnedValue>, expire_timeout: i32) -> u32 {
        let id = if replaces_id != 0 { replaces_id } else { self.next.fetch_add(1, Ordering::Relaxed) };
        let critical = hints.get("urgency").and_then(|v| u8::try_from(v).ok()) == Some(2);
        let quiet = hints.get("suppress-sound").and_then(|v| bool::try_from(v).ok()) == Some(true);
        // (an app that leaves it to the server: Notifications → How long they stay)
        let stay = crate::settings::get("notifications.timeout").as_f64().unwrap_or(6.0).clamp(1.0, 300.0);
        let ms = match expire_timeout { t if t < 0 => (stay * 1000.0) as u64, 0 => 0, t => t as u64 };
        let expires = (!critical && ms > 0).then(|| Instant::now() + Duration::from_millis(ms));
        // (sizes kept sensible: an app sending megabytes, or hundreds of buttons, can't swell the shell)
        let actions = actions.chunks(2).filter(|p| p.len() == 2).take(8).map(|p| (crate::secure::cap(p[0].clone(), 64), crate::secure::cap(p[1].clone(), 64))).collect();
        let (app_name, summary, body) = (crate::secure::cap(app_name, 80), crate::secure::cap(summary, 400), crate::secure::cap(body, 3000));
        // (its picture: the image hint, else the app's icon, else its desktop entry's)
        let hint = |k: &str| hints.get(k).and_then(|v| String::try_from(v.try_clone().ok()?).ok()).filter(|x| !x.is_empty());
        let icon = hint("image-path").or(hint("image_path")).or(Some(app_icon).filter(|x| !x.is_empty())).or(hint("desktop-entry")).unwrap_or_default();
        let icon = icon.strip_prefix("file://").map(String::from).unwrap_or(icon);
        // (a picture by path only if it's an ordinary file of a sane size: /dev/zero never ends)
        let icon = if icon.starts_with('/') && !crate::secure::safe_image(&icon) { String::new() } else { crate::secure::cap(icon, 512) };
        let _ = self.tx.send(Msg::New(Note { id, app: app_name, summary: plain(&summary), body: plain(&body), actions, critical, quiet, icon, expires, born: Instant::now() }));
        id
    }

    fn close_notification(&self, id: u32) { let _ = self.tx.send(Msg::Close(id)); }
}

pub const PATH: &str = "/org/freedesktop/Notifications";
pub const IFACE: &str = "org.freedesktop.Notifications";

/// the server, on the session bus. Its name is asked for in the queue, not given up on when
/// taken: a notification daemon that D-Bus started by itself in a moment no shell had it (mako
/// ships an activation file: an app notifying between a restart's stop and start, or before the
/// shell is up at login) is stopped and the name comes to the shell at once (see `guard`). One
/// started on purpose keeps it; the shell takes over whenever it leaves
pub fn serve(tx: Sender<Msg>) -> Option<zbus::blocking::Connection> {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let server = Server { tx, next: Arc::new(AtomicU32::new(1)) };
    let conn = zbus::blocking::connection::Builder::session().ok()?
        .serve_at(PATH, server).ok()?
        .build().map_err(|e| eprintln!("notifications: no session bus ({e})")).ok()?;
    match conn.request_name_with_flags(IFACE, RequestNameFlags::ReplaceExisting.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        Ok(_) => eprintln!("notifications: {} has them; waiting for them", owner_name(&conn).unwrap_or_else(|| "something else".into())),
        Err(e) => { eprintln!("notifications: not taken ({e})"); return None; }
    }
    let c = conn.clone();
    let _ = std::thread::Builder::new().name("notify-guard".into()).spawn(move || guard(&c));
    Some(conn)
}

/// the name's owner while it isn't the shell: its pid, and whether D-Bus started it (activated
/// services are given DBUS_STARTER_BUS_TYPE; one started on purpose isn't)
fn other_owner(conn: &zbus::blocking::Connection) -> Option<(u32, bool)> {
    let dbus = zbus::blocking::fdo::DBusProxy::new(conn).ok()?;
    let owner = dbus.get_name_owner(IFACE.try_into().ok()?).ok()?;
    if conn.unique_name().is_some_and(|me| me.as_str() == owner.as_str()) { return None; }
    let pid = dbus.get_connection_unix_process_id(zbus::names::BusName::Unique(owner.into_inner())).ok()?;
    #[cfg(target_os = "linux")]
    let env = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    // (no /proc: ps -e shows a process's environment after its command line)
    #[cfg(not(target_os = "linux"))]
    let env: Vec<u8> = std::process::Command::new("ps").args(["-eww", "-o", "command=", "-p", &pid.to_string()]).output().map(|o| o.stdout.iter().map(|b| if *b == b' ' { 0 } else { *b }).collect()).unwrap_or_default();
    Some((pid, env.split(|b| *b == 0).any(|kv| kv.starts_with(b"DBUS_STARTER_BUS_TYPE="))))
}
/// a process's program name (/proc, else ps)
fn comm(pid: u32) -> Option<String> {
    if let Ok(c) = std::fs::read_to_string(format!("/proc/{pid}/comm")) { return Some(c.trim().to_string()); }
    let o = std::process::Command::new("ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|c| !c.is_empty())
}
fn owner_name(conn: &zbus::blocking::Connection) -> Option<String> {
    let (pid, _) = other_owner(conn)?;
    Some(comm(pid)?)
}

/// every few seconds: the name someone else's, by D-Bus's own doing, is taken back (the daemon
/// stopped; the shell, first in the queue, has it at once)
fn guard(conn: &zbus::blocking::Connection) {
    loop {
        if let Some((pid, true)) = other_owner(conn) {
            let name = comm(pid).unwrap_or_default();
            eprintln!("notifications: {} (pid {pid}) was started by D-Bus while the shell was away; stopped, the shell takes them", name.trim());
            unsafe { libc::kill(pid as i32, libc::SIGTERM); }
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

/// a closed notification said on the bus (reason: 1 expired, 2 dismissed, 3 closed by the app)
pub fn closed(conn: &zbus::blocking::Connection, id: u32, reason: u32) {
    let _ = conn.emit_signal(None::<&str>, PATH, IFACE, "NotificationClosed", &(id, reason));
}
pub fn invoked(conn: &zbus::blocking::Connection, id: u32, key: &str) {
    let _ = conn.emit_signal(None::<&str>, PATH, IFACE, "ActionInvoked", &(id, key));
}


const SUM_LINE: f32 = 17.0;
const BODY_LINE: f32 = 16.0;
/// the text column's width in a card `w` wide
fn col_w(w: f32) -> f32 { w - 2.0 * pad() - 52.0 }

/// up to `max` lines of `text` in `room`
fn wrap_n(p: &mut Painter, text: &str, px: f32, room: f32, max: usize, k: u8) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    // (a word wider than the line, a link or an app's id, broken where it fills the line: it ran
    // out past the card's edge)
    let mut words: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        let mut rest = w.to_string();
        while p.width_k(&rest, px, k) > room && rest.chars().count() > 1 {
            let mut head = String::new();
            for ch in rest.chars() { if !head.is_empty() && p.width_k(&format!("{head}{ch}"), px, k) > room { break; } head.push(ch); }
            rest = rest[head.len()..].to_string();
            words.push(head);
        }
        if !rest.is_empty() { words.push(rest); }
    }
    let mut i = 0;
    while i < words.len() {
        let next = if cur.is_empty() { words[i].clone() } else { format!("{cur} {}", words[i]) };
        if p.width_k(&next, px, k) <= room || cur.is_empty() { cur = next; i += 1; } else { lines.push(std::mem::take(&mut cur)); if lines.len() == max { break; } }
    }
    if !cur.is_empty() && lines.len() < max { lines.push(cur); }
    else if lines.len() == max && i < words.len() {
        let l = &mut lines[max - 1];
        while p.width_k(&format!("{l}…"), px, k) > room && l.chars().count() > 1 { l.pop(); }
        l.push('…');
    }
    lines
}

/// a card's height (logical px) `w` wide: its text column (or its icon) and the padding; a popup's
/// body is cut at 3 lines, the list's at 6
pub fn card_height(p: &mut Painter, n: &Note, w: f32, popup: bool) -> f32 {
    let sum = wrap_n(p, &n.summary, 13.0, col_w(w), 2, 5).len().max(1) as f32;
    let body = if n.body.is_empty() { 0.0 } else { 3.0 + wrap_n(p, &n.body, 12.0, col_w(w), if popup { 3 } else { 6 }, 0).len() as f32 * BODY_LINE };
    let acts = if n.actions.iter().any(|a| a.0 != "default") { 4.0 + 3.0 + 30.0 } else { 0.0 };
    (24.0 + 3.0 + sum * SUM_LINE + body + acts).max(40.0) + 2.0 * pad()
}

/// how tall each popup is
pub fn heights(p: &mut Painter, notes: &[Note]) -> Vec<f32> { notes.iter().map(|n| card_height(p, n, W as f32, true)).collect() }

pub fn total(h: &[f32]) -> u32 { (h.iter().sum::<f32>() + GAP * h.len().saturating_sub(1) as f32).ceil().max(1.0) as u32 }

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// one card (the shell's NotificationCard) at (x, y), `w` x `ch` (logical): a popup is the
/// see-through card with a hairline, the list's sits on containerHigh; returns its boxes (logical:
/// x, y, w, h, id, action; "close" is its ×)
#[allow(clippy::too_many_arguments)]
pub fn draw_card(p: &mut Painter, pm: &mut PixmapMut, n: &Note, x: f32, y: f32, w: f32, ch: f32, s: f32, popup: bool, hover_close: bool)
    -> Vec<(f32, f32, f32, f32, u32, Option<String>)> {
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let mut boxes = Vec::new();
    if popup && BARE.with(|b| b.get()) {
        // (its shape is drawn already: the bar's, joined to it)
    } else if popup {
        // (the hairline edge, its inside cleared, then the card: one layer of see-through)
        let hair = p.colors.hair;
        // (Liquid glass: the card is a pane of it, the wallpaper behind it bent and kept dark (or
        // light) enough for its words, its colour a tint; else see-through with a hairline)
        let card = p.colors.card();
        let tint = tiny_skia::Color::from_rgba(card.red(), card.green(), card.blue(), 0.3).unwrap_or(card);
        let glass = crate::draw::look().liquid && crate::finish::glass_live() && crate::finish::glass_card(pm, x * s, y * s, w * s, ch * s, 16.0 * s, 1.0, Some(tint)).is_some();
        if !glass { Painter::outlined(pm, x * s, y * s, w * s, ch * s, 16.0 * s, card, s, crate::draw::rim(hair, card)); }
    } else {
        Painter::pill(pm, x * s, y * s, w * s, ch * s, 16.0 * s, p.colors.m("surface_container_high", (26, 26, 26), 1.0));
    }
    let (bx, by) = (x + pad(), y + pad());
    // its picture: an image, the app's icon on a tile, or a bell
    Painter::pill(pm, bx * s, by * s, 40.0 * s, 40.0 * s, 14.0 * s, if n.critical { alpha(danger, 0.3) } else { control });
    let pic = (!n.icon.is_empty()).then(|| {
        let image = n.icon.starts_with('/');
        let px = ((if image { 40.0 } else { 24.0 }) * s).round() as u32;
        let got = if image { crate::wall::render(&std::path::PathBuf::from(&n.icon), px, px).and_then(|v| tiny_skia::Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(px, px)?)) }
                  else { ICONS.with(|c| { let mut c = c.borrow_mut(); if c.is_none() { *c = Some(crate::icons::Icons::new("#ffffff")); } c.as_mut()?.get(&n.icon, px).cloned() }) };
        got.map(|g| (g, image))
    }).flatten();
    match pic {
        Some((g, image)) => {
            let off = if image { 0.0 } else { 8.0 };
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if image { if let Some(m) = &mut mask { crate::draw::pill_mask(m, bx * s, by * s, 40.0 * s, 40.0 * s, 14.0 * s); } }
            pm.draw_pixmap(((bx + off) * s).round() as i32, ((by + off) * s).round() as i32, g.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), if image { mask.as_ref() } else { None });
        }
        None => {
            let g = crate::glyphs::icon(if n.critical { "priority_high" } else { "notifications" }).to_string();
            let gw = p.width_k(&g, 20.0 * s, 1);
            p.text_k(pm, &g, (bx + 20.0) * s - gw / 2.0, (by + 20.0) * s, 20.0 * s, text, 1);
        }
    }
    // the app's name and the ×
    let cx = x + pad() + 52.0;
    let cw = col_w(w);
    let app = if n.app.is_empty() { "Notification" } else { &n.app };
    // (up to the ×, cut with "…": a long one ran under it)
    let app = wrap_n(p, app, 11.0 * s, (cw - 32.0).max(20.0) * s, 1, 0).into_iter().next().unwrap_or_default();
    p.text_k(pm, &app, cx * s, (by + 12.0) * s, 11.0 * s, sub, 0);
    let (xx, xy) = (cx + cw - 24.0, by);
    if hover_close { Painter::pill(pm, xx * s, xy * s, 24.0 * s, 24.0 * s, 8.0 * s, alpha(text, 0.08)); }
    let g = crate::glyphs::icon("close").to_string();
    let gw = p.width_k(&g, 16.0 * s, 1);
    p.text_k(pm, &g, (xx + 12.0) * s - gw / 2.0, (xy + 12.0) * s, 16.0 * s, sub, 1);
    // the summary, the body
    let mut ty = by + 24.0 + 3.0;
    for line in wrap_n(p, &n.summary, 13.0 * s, cw * s, 2, 5) {
        p.text_k(pm, &line, cx * s, (ty + SUM_LINE / 2.0) * s, 13.0 * s, text, 5);
        ty += SUM_LINE;
    }
    if !n.body.is_empty() {
        ty += 3.0;
        for line in wrap_n(p, &n.body, 12.0 * s, cw * s, if popup { 3 } else { 6 }, 0) {
            p.text_k(pm, &line, cx * s, (ty + BODY_LINE / 2.0) * s, 12.0 * s, sub, 0);
            ty += BODY_LINE;
        }
    }
    boxes.push((xx, xy, 24.0, 24.0, n.id, Some("close".into())));
    // its buttons
    let mut ax = cx;
    let ay = ty + 3.0 + 4.0;
    // (kept in the card: too wide together, the widest share what's left and are cut with "…";
    // the last one ran out past the card's edge)
    let acts: Vec<&(String, String)> = n.actions.iter().filter(|a| a.0 != "default").take(3).collect();
    let mut widths: Vec<f32> = acts.iter().map(|a| p.width_k(&a.1, 11.0 * s, 0) / s + 24.0).collect();
    let room = (x + w - pad() - cx - 6.0 * (widths.len().max(1) - 1) as f32).max(0.0);
    if widths.iter().sum::<f32>() > room {
        let mut sorted = widths.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let (mut left, mut many, mut cap) = (room, sorted.len() as f32, room);
        for v in &sorted { let fair = left / many; if *v <= fair { left -= v; many -= 1.0; } else { cap = fair; break; } }
        for v in &mut widths { *v = v.min(cap).max(24.0); }
    }
    for ((key, label), bw) in acts.into_iter().map(|a| (&a.0, &a.1)).zip(widths) {
        let mut label = label.clone();
        if p.width_k(&label, 11.0 * s, 0) / s > bw - 24.0 {
            while label.chars().count() > 1 && p.width_k(&format!("{label}…"), 11.0 * s, 0) / s > bw - 24.0 { label.pop(); }
            label = format!("{}…", label.trim_end());
        }
        Painter::pill(pm, ax * s, ay * s, bw * s, 30.0 * s, 10.0 * s, selected);
        p.text_k(pm, &label, (ax + 12.0) * s, (ay + 15.0) * s, 11.0 * s, text, 0);
        boxes.push((ax, ay, bw, 30.0, n.id, Some(key.clone())));
        ax += bw + 6.0;
    }
    boxes.push((x, y, w, ch, n.id, None));
    boxes
}

/// the popups, newest first; returns each card's boxes (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, notes: &[Note], hs: &[f32], hover: Option<u32>)
    -> Vec<(f32, f32, f32, f32, u32, Option<String>)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let mut boxes = Vec::new();
    let scale = crate::draw::anim_scale();
    let (in_ms, out_ms) = (IN_MS * scale, LEAVE_MS * scale);
    MOTION.with(|m| {
        let mut m = m.borrow_mut();
        let (mo, last) = &mut *m;
        mo.retain(|id, _| notes.iter().any(|n| n.id == *id));
        // (the glide: each card eased towards its place, frame by frame)
        let dt = last.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.05);
        *last = Some(Instant::now());
        let k_glide = if scale > 0.0 { 1.0 - (-dt / (0.075 * scale)).exp() } else { 1.0 };
        let mut y = 0.0;
        let mut moving = false;
        let join = joined();
        // (the joined card's bottom edge now: how far it's out of the bar, for the ears)
        let mut lead_out: Option<(f32, f32)> = None;
        for (i, (n, ch)) in notes.iter().zip(hs).enumerate() {
            let lead = join.is_some() && i == 0;
            let e = mo.entry(n.id).or_insert(Motion { born: Instant::now(), y, gone: None, held: false });
            e.y += (y - e.y) * k_glide;
            if (y - e.y).abs() < 0.3 { e.y = y; } else { moving = true; }
            if e.gone.is_some() || e.born.elapsed().as_secs_f32() * 1000.0 < in_ms { moving = true; }
            // arriving: down from above, a little past and back, fading in
            let t = if in_ms > 0.0 { (e.born.elapsed().as_secs_f32() * 1000.0 / in_ms).clamp(0.0, 1.0) } else { 1.0 };
            let drop = out_back(t);
            let dy = -(1.0 - drop) * crate::draw::travel(ch * 0.6 + 24.0);
            // leaving: off towards the screen's edge (the right), fading
            let away = e.gone.map_or(0.0, |g| if out_ms > 0.0 { (g.elapsed().as_secs_f32() * 1000.0 / out_ms).clamp(0.0, 1.0) } else { 1.0 });
            let away = away * away * away;
            // (off the side they're at; in the middle of the screen: up a little, and gone)
            let side = side() as f32;
            let dx = x0() + away * W as f32 * 0.5 * side;
            let a = (drop * 1.6).clamp(0.0, 1.0) * (1.0 - away);
            let (mut cy, cw, chh) = (HEAD + e.y + dy - if side == 0.0 { away * 22.0 } else { 0.0 }, W as f32, *ch);
            let (mut dx, mut a) = (dx, a);
            if lead {
                // (joined to the bar: straight down out of it, slowing to a stop, and back up into
                // it when it goes; solid all the way, the bar's edge hides what's still inside)
                let t = if in_ms > 0.0 { (e.born.elapsed().as_secs_f32() * 1000.0 / in_ms).clamp(0.0, 1.0) } else { 1.0 };
                let out = 1.0 - (1.0 - t).powi(3);
                let back = e.gone.map_or(0.0, |g| if out_ms > 0.0 { (g.elapsed().as_secs_f32() * 1000.0 / out_ms).clamp(0.0, 1.0) } else { 1.0 });
                let back = back * back;
                cy = HEAD + e.y - (1.0 - out) * (chh + 2.0) - back * (chh + 2.0);
                dx = x0();
                a = 1.0;
                if !e.held { lead_out = Some((cy, cy + chh)); }
            }
            if std::env::var_os("MONOLITH_NOTE_DEBUG").is_some() { eprintln!("note {} y {:.1} (to {:.1}) dy {:.1} dx {:.1} a {:.2} drop {:.2} away {:.2}", n.id, e.y, y, dy, dx, a, drop, away); }
            // (drawn on its own, then laid on at its place, as faint as it is)
            let (lw, lh) = ((cw * s).ceil() as u32, (chh * s).ceil() as u32 + 2);
            if e.held { y += ch + GAP; continue; }
            if let Some(mut layer) = tiny_skia::Pixmap::new(lw.max(1), lh.max(1)) {
                if let (true, Some((col, _))) = (lead, join) {
                    let r = 16.0 * s;
                    joined_body(&mut layer.as_mut(), 0.0, 0.0, cw * s, chh * s, r, col);
                    BARE.with(|b| b.set(true));
                }
                let mut b = { let _g = crate::finish::glass_sub(dx, cy, (lw.max(1), lh.max(1))); draw_card(p, &mut layer.as_mut(), n, 0.0, 0.0, cw, chh, s, true, hover == Some(n.id)) };
                BARE.with(|b| b.set(false));
                // (each style's own way in and out, Material's the drop above; see style_motion)
                let styled = if lead || crate::draw::reduced_motion() { None } else {
                    let t_in = if in_ms > 0.0 { (e.born.elapsed().as_secs_f32() * 1000.0 / in_ms).clamp(0.0, 1.0) } else { 1.0 };
                    let away = e.gone.map_or(0.0, |g| if out_ms > 0.0 { (g.elapsed().as_secs_f32() * 1000.0 / out_ms).clamp(0.0, 1.0) } else { 1.0 });
                    style_motion(crate::draw::look().fx, t_in, away, x0(), HEAD + e.y, cw, chh, s, side)
                };
                let aero = styled.is_some();
                let (tf, a) = styled.unwrap_or((tiny_skia::Transform::from_translate((dx * s).round(), (cy * s).round()), a));
                let paint = tiny_skia::PixmapPaint { opacity: a, quality: if aero { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest }, ..Default::default() };
                pm.draw_pixmap(0, 0, layer.as_ref(), &paint, tf, None);
                if e.gone.is_none() { for bx in &mut b { bx.0 += dx; bx.1 += cy; } boxes.extend(b); }
            }
            y += ch + GAP;
        }
        if let Some((col, ear)) = join {
            // (over the bar's edge: nothing; the bar is there, a card still inside it hidden)
            let cut = ((HEAD * s).round() as usize).min(h as usize) * w as usize * 4;
            pm.data_mut()[..cut].fill(0);
            // (and the ears, as far as the card is out)
            if let Some((top_y, bottom)) = lead_out {
                // (a card gliding up into the joined place grows them as it reaches the bar)
                let e = ear.min(bottom - HEAD).min(ear - (top_y - HEAD)).max(0.0) * s;
                let (xl, xr, top) = (x0() * s, (x0() + W as f32) * s, (HEAD * s).round());
                crate::island::ear_px(&mut pm, xl - e, top, e, false, true, col);
                crate::island::ear_px(&mut pm, xr, top, e, true, true, col);
            }
        }
        MOVING.with(|c| c.set(moving));
    });
    boxes
}

/// any card still moving (arriving, leaving or gliding): the next frame wanted
pub fn arriving(notes: &[Note]) -> bool {
    MOVING.with(|c| c.get()) || MOTION.with(|m| { let m = m.borrow(); notes.iter().any(|n| !m.0.contains_key(&n.id)) })
}

/// the cards' frosted area: each card's rounded shape
pub fn blur_rects(hs: &[f32]) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    let mut y = 0.0f32;
    for h in hs {
        for (x, ry, w, rh) in crate::hub::blur_rects(W as i32, *h as i32, 16) { out.push((x + x0() as i32, ry + y as i32, w, rh)); }
        y += h + GAP;
    }
    out
}

/// a rounded box cleared to nothing (an edge's inside, before the fill over it)
pub fn clear_inside(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    crate::draw::Painter::clear_box(pm, x, y, w, h, r);
}
