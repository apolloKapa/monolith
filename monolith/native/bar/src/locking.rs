//! The lock screen's life (the Quickshell shell's core/LockState.qml and lock/LockScreen.qml): each
//! screen is pictured first, then the session is locked at once, and the lock starts as your
//! desktop and turns into itself by its transition (locktrans.rs); the island drops in, the widgets
//! rise one after another, the password box comes up last. Unlocking: only once the password (or
//! finger) is right, the session is unlocked and the lock screen's picture dissolves into the
//! desktop on overlay surfaces that take no input (`Unveil`). Every piece is a layer of its
//! own: once all are in, only what changes is drawn again (a clock's hand, the dots you type), and
//! only that part of the screen is sent to the compositor.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::{
    compositor::FrameCallbackData,
    reexports::client::protocol::{wl_output, wl_shm},
    seat::{keyboard::{KeyEvent, Keysym}, pointer::{PointerEvent, PointerEventKind}},
    session_lock::{SessionLock, SessionLockSurface},
    shm::slot::SlotPool,
};
use tiny_skia::Pixmap;

use crate::{draw, faces, goodbye, lock, prof, settings, sounds, stats, wall, widgets, App};

type Rect = (i32, i32, i32, i32);

/// a piece of the lock screen: its picture and where it rests (px)
pub struct Layer {
    pix: Pixmap, x: i32, y: i32, key: String, painted: Instant,
    /// a design's piece: which; what it's about (something else: it fades to it)
    id: u8, turn: Option<String>,
    /// something in it moves (a button lighting up): drawn again with the next frame
    stirs: bool,
    /// on its way from another picture (none: from nothing) to `whole`, since when
    from: Option<(Option<Pixmap>, Instant)>, whole: Option<Pixmap>,
}
/// how long a picture takes to become the next one (ms)
const TURN: f32 = 240.0;
impl Layer {
    fn new(pix: Pixmap, x: i32, y: i32, key: String) -> Layer { Layer { pix, x, y, key, painted: Instant::now(), id: 0, turn: None, stirs: false, from: None, whole: None } }
    fn rect(&self) -> Rect { (self.x, self.y, self.pix.width() as i32, self.pix.height() as i32) }
    /// about `turn` now, on its way there `from` another picture (of its size)
    fn coming(mut self, from: Option<(Option<Pixmap>, Instant)>, turn: Option<String>) -> Layer {
        self.turn = turn;
        self.from = from.filter(|(f, _)| f.as_ref().is_some_and(|f| f.width() == self.pix.width() && f.height() == self.pix.height()));
        if self.from.is_some() { self.whole = Some(self.pix.clone()); self.step(); }
        self
    }
    /// its picture this far on its way; false: it's there
    fn step(&mut self) -> bool {
        let Some((from, at)) = &self.from else { return false };
        let ms = draw::ms(TURN);
        let t = if ms > 0.0 { at.elapsed().as_secs_f32() / ms } else { 1.0 };
        let Some(whole) = &self.whole else { self.from = None; return false };
        if t >= 1.0 || whole.data().len() != self.pix.data().len() { if let Some(w) = self.whole.take() { self.pix = w; } self.from = None; return false; }
        mix(self.pix.data_mut(), from.as_ref().map(|f| f.data()), Some(whole.data()), draw::curve(draw::OUT_CUBIC, t));
        true
    }
    /// going: less of it with every frame; false: gone
    fn leave(&mut self) -> bool {
        let Some((Some(from), at)) = &self.from else { return false };
        let ms = draw::ms(TURN * 0.7);
        let t = if ms > 0.0 { at.elapsed().as_secs_f32() / ms } else { 1.0 };
        if t >= 1.0 { return false; }
        mix(self.pix.data_mut(), Some(from.data()), None, draw::curve(draw::OUT_CUBIC, t));
        true
    }
}
/// `to` as far as `t`, the rest still `from` (none: nothing there). What's the same in both stays as
/// it is all the way: a see-through panel doesn't dim while what's on it changes
fn mix(out: &mut [u8], from: Option<&[u8]>, to: Option<&[u8]>, t: f32) {
    let a = (t.clamp(0.0, 1.0) * 256.0) as u32;
    for (i, o) in out.iter_mut().enumerate() {
        let (f, n) = (from.and_then(|f| f.get(i)).copied().unwrap_or(0) as u32, to.and_then(|f| f.get(i)).copied().unwrap_or(0) as u32);
        *o = ((n * a + f * (256 - a)) >> 8) as u8;
    }
}

fn meet(a: Rect, b: Rect) -> bool { a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3 }

/// boxes that meet become one: none is drawn over twice
fn joined(dirty: Vec<Rect>) -> Vec<Rect> {
    let mut boxes: Vec<Rect> = Vec::with_capacity(dirty.len());
    for mut d in dirty {
        if d.2 <= 0 || d.3 <= 0 { continue; }
        while let Some(k) = boxes.iter().position(|b| meet(*b, d)) {
            let b = boxes.swap_remove(k);
            let (x0, y0) = (b.0.min(d.0), b.1.min(d.1));
            d = (x0, y0, (b.0 + b.2).max(d.0 + d.2) - x0, (b.1 + b.3).max(d.1 + d.3) - y0);
        }
        boxes.push(d);
    }
    boxes
}

pub struct LockSurf {
    pub output: wl_output::WlOutput,
    pub surface: SessionLockSurface,
    pub size: (u32, u32),
    pub scale: i32,
    pub pool: Option<SlotPool>,
    back: Option<Pixmap>,
    /// the backdrop still being made when it locked, since when it's waited for, and whether the
    /// desktop's picture stands there meanwhile
    coming: Option<(Coming, Instant, bool)>,
    /// the screen as it was when locked: sharp and blurred
    shot: Option<goodbye::Shot>,
    /// everything in its place, as last sent (kept while nothing moves in or out)
    frame: Vec<u8>,
    composed: bool,
    isl: Option<Layer>,
    faces: Vec<Layer>,
    faces_stamp: String,
    /// a design's pieces, and which design they and the backdrop are of (None: your own)
    parts: Vec<Layer>,
    /// a design's pieces that aren't there any more, on their way out
    gone: Vec<Layer>,
    /// something in its pictures is still moving
    stirs: bool,
    design: Option<crate::lockdesign::Design>,
    /// when a design's next piece is due by itself (a timer is set for it)
    wake_at: Option<Instant>,
    who: Option<Layer>,
    /// the password column's buttons (logical, on the screen)
    hits: Vec<(f32, f32, f32, f32, u8)>,
    frame_asked: bool,
    drawn_at: Instant,
    wait: bool,
    /// where the pieces were in the frame before, when nothing but them has changed since
    last: Option<Vec<Rect>>,
    /// The buffers frames are sent in, each with the number of the frame it holds (0: none of
    /// the kept ones). One the screen is done with gets only what changed since its frame, not
    /// the whole screen again: a clock's hand or a row of bars moved, and all of the screen (15 MB
    /// on a 1440p one) was copied for it, 60 times a second, 240 while a button filled
    slots: Vec<(smithay_client_toolkit::shm::slot::Slot, u64)>,
    /// the kept frame's number, and what changed in each of the last few
    frame_no: u64,
    changes: Vec<(u64, Vec<Rect>)>,
    /// the Slab on the graphics card (slabhost.rs): which of its screens this is
    gpu: Option<usize>,
}
impl LockSurf {
    pub fn new(output: wl_output::WlOutput, surface: SessionLockSurface, scale: i32, shot: Option<goodbye::Shot>, back: Option<Coming>) -> LockSurf {
        let coming = back.map(|b| (b, Instant::now(), false));
        LockSurf { output, surface, size: (0, 0), scale, pool: None, back: None, coming, shot, frame: Vec::new(), composed: false, isl: None, faces: Vec::new(), faces_stamp: String::new(), gone: Vec::new(), stirs: false, parts: Vec::new(), design: None, wake_at: None, who: None, slots: Vec::new(), frame_no: 0, changes: Vec::new(), hits: Vec::new(), frame_asked: false, drawn_at: Instant::now(), wait: false, last: None, gpu: None }
    }
    /// its size changed: everything made again
    pub fn resized(&mut self, size: (u32, u32)) {
        if self.size == size { return; }
        self.size = size;
        self.pool = None; self.slots.clear(); self.changes.clear(); self.composed = false; self.isl = None; self.faces.clear(); self.faces_stamp.clear(); self.parts.clear(); self.who = None;
    }
    /// the slab's screen it was, its size now another
    pub fn slab_resized(&mut self, size: (u32, u32)) -> Option<usize> { if self.size == size { None } else { self.gpu.take() } }
}

/// the lock screen dissolving into the desktop once unlocked (or a preview of a transition):
/// overlay surfaces over each screen, no input
pub struct Unveil { surfs: Vec<UnveilSurf>, trans: crate::locktrans::Trans, began: Option<Instant>, pub unlocked: bool, preview: bool, ms_in: f32, ms_out: f32, light: [f32; 3], intensity: f32, ticking: bool }
struct UnveilSurf { layer: smithay_client_toolkit::shell::wlr_layer::LayerSurface, pool: Option<SlotPool>, scale: i32, size: (u32, u32), configured: bool, shown: bool, from: Vec<u8>, soft: Vec<u8>, back: Vec<u8> }

/// a power button of the lock screen held: since when, how full it was then
struct Hold { id: u8, pressed: bool, base: f32, at: Instant, done: bool }
impl Hold {
    fn level(&self) -> f32 {
        let dt = self.at.elapsed().as_secs_f32();
        if self.done { 1.0 } else if self.pressed { (self.base + dt).min(1.0) } else { let d = draw::ms(320.0) * self.base + 0.001; (self.base * (1.0 - (dt / d).min(1.0))).max(0.0) }
    }
    fn open(&self) -> f32 {
        let d = draw::ms(160.0);
        let grown = if d <= 0.0 { 1.0 } else { (self.at.elapsed().as_secs_f32() / d).min(1.0) };
        if self.pressed || self.done { grown.max((self.base * 6.0).min(1.0)) } else { (self.level() * 6.0).min(1.0) }
    }
}

/// sleep, restart or power off from the lock screen: the goodbye over it, then the action
struct Bye { action: &'static str, began: Instant, closing: Option<Instant>, acted: Option<Instant> }

pub struct LockWin {
    pub session: Option<SessionLock>,
    pub surfaces: Vec<LockSurf>,
    password: String,
    checking: bool,
    wrong: bool,
    message: String,
    began: Instant,
    /// its first picture is out (the way in counts from then: making it takes a moment)
    started: bool,
    /// unlocking: since when, and how far in it was then
    leaving: Option<(Instant, f32)>,
    /// no way in to watch (before sleep, animations off)
    quick: bool,
    shake: Option<Instant>,
    /// wrong passwords so far
    wrongs: u32,
    hover: Option<(usize, u8)>,
    hold: Option<Hold>,
    bye: Option<Bye>,
    fp_st: u8,
    fp_since: Instant,
    fp_there: bool,
    fp_stop: Arc<AtomicBool>,
    fp_child: Arc<Mutex<Option<std::process::Child>>>,
    fp_token: Option<calloop::RegistrationToken>,
    ticking: bool,
    /// a design's part open (the Rail's), and since when it's locked
    tab: u8,
    since: Instant,
}
impl LockWin {
    /// 0 → 1 as it locks, back to 0 as it unlocks (linear: each piece eases its own stretch of it)
    fn enter(&self) -> f32 {
        match self.leaving {
            // (unlocking: held as it is; the overlay over it plays the way out)
            Some((_, from)) => from,
            None => { let d = crate::locktrans::length(false) / 1000.0; if self.quick || d <= 0.0 { 1.0 } else { (self.began.elapsed().as_secs_f32() / d).min(1.0) } }
        }
    }
    fn moving(&self) -> bool { self.leaving.is_some() || self.bye.is_some() || self.enter() < 1.0 }
    /// drawn by the shell again, all of it
    pub fn slab_lost(&mut self) { for ls in &mut self.surfaces { if ls.gpu.take().is_some() { (ls.composed, ls.last, ls.shot, ls.frame_asked) = (false, None, None, false); ls.parts.clear(); ls.gone.clear(); } } }
    /// the surface that's the slab's screen `id`, if something on it moves by itself just now
    pub fn slab_moves(&self, id: usize) -> Option<usize> {
        let n = self.surfaces.iter().position(|s| s.gpu == Some(id))?;
        (self.surfaces[n].stirs || self.hold.is_some() || self.bye.is_some()).then_some(n)
    }
    /// the slab's screens of an output
    pub fn slab_on(&self, o: &wl_output::WlOutput) -> Vec<usize> { self.surfaces.iter().filter(|s| &s.output == o).filter_map(|s| s.gpu).collect() }
    pub fn typing(&self) -> bool { self.leaving.is_none() && self.bye.is_none() }
}

/// a piece's own 0 … 1 over its stretch [a, b] of the way in, eased
fn piece(e: f32, a: f32, b: f32) -> f32 { let t = ((e - a) / (b - a)).clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(3) }

/// the screens being pictured before the lock goes up
pub struct Pending { began: Instant, shots: Arc<Mutex<(usize, Vec<Shot>)>>, want: usize }
/// a screen's name, its picture, and the lock's backdrop for it (made meanwhile: reading the
/// wallpaper takes a moment, and the screen would sit blank for it once locked)
type Shot = (String, Option<goodbye::Shot>, Option<Coming>);
/// a backdrop being made on a thread of its own
type Coming = std::sync::mpsc::Receiver<Option<Pixmap>>;

impl App {
    /// lock, the way in animated (each screen pictured first: a few hundredths of a second)
    pub(crate) fn lock_now(&mut self) { self.lock_start(false); }
    /// lock at once: before the computer sleeps, or coming back from a crash while locked
    pub(crate) fn lock_quick(&mut self) { self.lock_start(true); }

    fn lock_start(&mut self, quick: bool) {
        if self.lock.is_some() { return; }
        // (nothing clicks on behind a locked screen)
        crate::chisel::stop();
        if self.lock_pending.is_none() { self.slab_afresh(); }
        // (no way in to play: locked at once, no picture of the desktop taken at all)
        if quick || crate::locktrans::pick(false).is_none() || self.bars.is_empty() { self.lock_pending = None; self.lock_begin(Vec::new(), quick); return; }
        if self.lock_pending.is_some() { return; }
        // (the Slab: the process that draws it gets ready meanwhile)
        self.slab_begin();
        let card = self.slab.is_some();
        // (an open menu closes first, so it isn't in the picture)
        let open = self.hub.is_some() || self.launcher.is_some();
        self.dim_screens(false);
        self.close_hub();
        self.close_launcher();
        let names: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect();
        let shots = Arc::new(Mutex::new((0usize, Vec::new())));
        let wait = if open { Duration::from_millis(280) } else { Duration::ZERO };
        let frame = self.painter.colors.frame;
        let (design, tones) = (crate::lockdesign::shown(), crate::lockdesign::Tones::of(&self.painter));
        for n in &names {
            let (n, shots, wp) = (n.clone(), shots.clone(), wall::path_for(n));
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                let px = goodbye::grab(&n);
                let size = px.as_ref().map(|p| (p.width(), p.height()));
                // (the two at once: the blurred desktop and the lock's own backdrop; locked as soon
                // as the desktop's picture is in: the backdrop, if it's not ready, is made after)
                // (…and never made twice: one that wasn't ready was thrown away and made again from
                // nothing, waiting for the first reading of the wallpaper to end before its own
                // began. The screen was black for all of it: seconds on a 4K one)
                let (bs, back) = std::sync::mpsc::channel();
                if !card { std::thread::spawn(move || { let b = size.and_then(|(w, h)| match design { Some(d) => crate::lockdesign::backdrop(d, wp.as_ref(), w, h, tones), None => lock::backdrop(wp.as_ref(), w, h, frame) }); let _ = bs.send(b); }); }
                let shot = px.as_ref().and_then(|px| goodbye::shot(px, px.width(), px.height()));
                if let Ok(mut g) = shots.lock() { g.0 += 1; g.1.push((n, shot, (!card).then_some(back))); }
            });
        }
        self.lock_pending = Some(Pending { began: Instant::now(), shots, want: names.len() });
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(6)), |_, _, app: &mut App| {
            let Some(p) = &app.lock_pending else { return TimeoutAction::Drop };
            let ready = p.shots.lock().map(|g| g.0 >= p.want).unwrap_or(true);
            // (never long for the pictures: locked without them then)
            // (the lock waits for nothing decorative: at most a third of a second for the pictures)
            if !ready && p.began.elapsed() < Duration::from_millis(350) { return TimeoutAction::ToDuration(Duration::from_millis(6)); }
            if prof::on() { eprintln!("lock: locking after {:.0} ms of pictures ({})", p.began.elapsed().as_secs_f32() * 1000.0, if ready { "all in" } else { "gave up on them" }); }
            let got = p.shots.lock().map(|mut g| std::mem::take(&mut g.1)).unwrap_or_default();
            app.lock_pending = None;
            app.lock_begin(got, false);
            TimeoutAction::Drop
        });
    }

    fn lock_begin(&mut self, mut shots: Vec<Shot>, quick: bool) {
        if self.lock.is_some() { return; }
        // (Hyprland already locked: the lock screen went away under it, the shell restarted. It
        // takes a new one only with its option for that; asked for without it, Hyprland refuses
        // and drops the shell's connection, and the shell was started over and over)
        if crate::hypr::here() && crate::hypr::locked() == Some(true) && !crate::hypr::lock_restore() {
            eprintln!("lock: Hyprland is locked and takes no new lock screen (misc:allow_session_lock_restore couldn't be set)");
            self.slab_drop();
            return;
        }
        self.dim_screens(false);
        sounds::play("lock");
        self.close_hub();
        self.close_launcher();
        self.hub = None;
        self.launcher = None;
        let session = match self.lock_state.lock(&self.qh) {
            Ok(s) => s,
            Err(_) => {
                // (said, not only logged: an idle lock or one before sleep would leave you unlocked)
                eprintln!("lock: the compositor has no ext-session-lock");
                self.slab_drop();
                crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "The screen couldn't be locked", "This compositor doesn't let Monolith lock the screen"]).spawn());
                return;
            }
        };
        self.slab_begin();
        let design = crate::lockdesign::shown();
        let mut surfaces = Vec::new();
        for b in &self.bars {
            let s = self.compositor.create_surface(&self.qh);
            let ls = session.create_lock_surface(s, &b.output, &self.qh);
            let (shot, back) = shots.iter().position(|x| x.0 == b.name).map(|i| shots.swap_remove(i)).map_or((None, None), |x| (x.1, x.2));
            surfaces.push(LockSurf { design, ..LockSurf::new(b.output.clone(), ls, b.scale, shot, back) });
        }
        let (fp_stop, fp_child) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        // (the reader listens whenever a finger is enrolled, with a Fingerprint widget to show it
        // or without: the lock's own reader is the only way a finger unlocks. It was PAM's too
        // once (pam_fprintd in the lock's service), and a typed password then waited for a
        // finger first: half a minute of "Checking…", or for ever (#145). Off in Settings →
        // Lock screen → Unlock with your fingerprint)
        let mut fp_token = None;
        if crate::settings::get("lock.finger").as_bool() != Some(false) {
            let (tx, rx) = calloop::channel::channel::<lock::FpEvent>();
            fp_token = self.handle.insert_source(rx, |e, _, app: &mut App| { if let calloop::channel::Event::Msg(ev) = e { app.fp_event(ev); } }).ok();
            let (stop, child) = (fp_stop.clone(), fp_child.clone());
            std::thread::spawn(move || lock::fp_listen(tx, stop, child));
        }
        self.lock = Some(LockWin { session: Some(session), surfaces, password: String::new(), checking: false, wrong: false, message: String::new(), began: Instant::now(), started: false, leaving: None,
            quick: quick || crate::locktrans::pick(false).is_none(), shake: None, wrongs: 0, hover: None, hold: None, bye: None, fp_st: 0, fp_since: Instant::now(), fp_there: false, fp_stop, fp_child, fp_token, ticking: false, tab: 0, since: Instant::now() });
        // (a design counts the seconds and the minutes itself: drawn again as each begins)
        if design.is_some() {
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(1000)), |_, _, app: &mut App| {
                if app.lock.is_none() { return TimeoutAction::Drop; }
                app.slab_look();
                app.redraw_lock();
                let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis() as u64);
                TimeoutAction::ToDuration(Duration::from_millis(1010 - ms.min(1000)))
            });
        }
        self.clips_locked();
    }

    /// the reader said something
    fn fp_event(&mut self, ev: lock::FpEvent) {
        let Some(l) = &mut self.lock else { return };
        if l.leaving.is_some() { return; }
        match ev {
            lock::FpEvent::There(b) => l.fp_there = b,
            lock::FpEvent::Ready => { l.fp_st = 1; l.fp_since = Instant::now(); }
            lock::FpEvent::Miss => { l.fp_st = 2; l.fp_since = Instant::now(); l.wrongs += 1; sounds::play("error"); }
            lock::FpEvent::GaveUp => { l.fp_st = 0; l.fp_since = Instant::now(); l.message = "Too many tries: use your password".into(); }
            lock::FpEvent::Match => {
                l.fp_st = 3; l.fp_since = Instant::now();
                sounds::play("unlock");
                // (the widget has a moment to turn into its tick, then the way out)
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(650)), |_, _, app: &mut App| { app.lock_leave(); TimeoutAction::Drop });
            }
        }
        self.lock_dirty();
    }

    /// everything composed anew next time, and drawn now
    fn lock_dirty(&mut self) { self.redraw_lock(); }

    /// new colours: every part is a picture kept, made again in them
    pub fn lock_recolour(&mut self) {
        self.slab_recolour();
        let Some(l) = &mut self.lock else { return };
        for ls in &mut l.surfaces { (ls.back, ls.isl, ls.who, ls.last, ls.composed) = (None, None, None, None, false); ls.faces_stamp.clear(); ls.parts.clear(); }
        self.redraw_lock();
    }

    pub(crate) fn redraw_lock(&mut self) { for i in 0..self.lock.as_ref().map_or(0, |l| l.surfaces.len()) { self.draw_lock(i); } }

    /// The Slab: surface `i` handed to the process that draws it on the graphics card, as soon as there's
    /// something on it to come out of: the desktop as it was, put up here at once (the screen counts as
    /// locked with its first picture, and nothing decorative is waited for), or the lock screen as drawn here
    fn slab_take(&mut self, i: usize) {
        for n in std::mem::take(&mut self.slab_gone) { self.slab_forget(n); }
        if self.slab.is_none() || !crate::lockdesign::picked().is_some_and(crate::lockdesign::on_card) { return; }
        let Some(l) = &mut self.lock else { return };
        if !l.typing() { return; }
        let Some(ls) = l.surfaces.get_mut(i) else { return };
        if ls.gpu.is_some() || ls.size.0 == 0 { return; }
        let sc = ls.scale;
        let (w, h) = (ls.size.0 * sc as u32, ls.size.1 * sc as u32);
        let bytes = (w * h * 4) as usize;
        let sf = ls.surface.wl_surface().clone();
        let desk = match ls.shot.take_if(|x| x.sharp.width() == w && x.sharp.height() == h && !ls.composed) {
            Some(sh) => {
                let Ok(mut pool) = SlotPool::new(bytes, &self.shm) else { return };
                let Ok((buffer, canvas)) = pool.create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888) else { return };
                canvas[..bytes].copy_from_slice(sh.sharp.data());
                sf.set_buffer_scale(sc);
                sf.damage_buffer(0, 0, w as i32, h as i32);
                if buffer.attach_to(&sf).is_ok() { sf.commit(); }
                if !l.started { l.started = true; l.began = Instant::now(); crate::stir::forget(); }
                (sh.sharp.take(), true)
            }
            // (no picture of the desktop: once it's all drawn here)
            None if ls.composed && ls.frame.len() == bytes => (ls.frame.clone(), false),
            None => return,
        };
        let Some(n) = self.slab_lock(sf, (w, h), sc, &desk.0, desk.1) else { return };
        if let Some(ls) = self.lock.as_mut().and_then(|l| l.surfaces.get_mut(i)) {
            (ls.gpu, ls.composed, ls.frame_asked, ls.last, ls.coming, ls.back, ls.shot, ls.pool) = (Some(n), false, false, None, None, None, None, None);
            ls.frame = Vec::new(); ls.parts.clear(); ls.gone.clear(); ls.slots.clear(); ls.changes.clear();
        }
    }

    /// a frame of the lock screen on its surface `i`
    pub(crate) fn draw_lock(&mut self, i: usize) {
        let _prof = prof::Span::new("draw_lock");
        self.slab_take(i);
        // (One frame at a time. A music widget on the lock screen is drawn again with every line of
        // the song's levels, and each of those drew the whole lock screen at once, on every screen:
        // frames were made faster than the screens took them, each in a buffer of its own (the
        // shell's memory grew by gigabytes in seconds), a processor core was kept busy with it and
        // the keys typed waited behind it all: the lock screen froze while a song played. Now a
        // frame waits until the one before it is on the screen; what changed meanwhile is in it)
        let paced = self.lock.as_ref().is_some_and(|l| l.started && !l.moving() && l.hold.is_none() && l.shake.is_none() && !crate::typed::moving()
            && l.surfaces.get(i).is_some_and(|s| s.composed && !s.stirs && s.size.0 > 0 && s.gpu.is_none()));
        let pace_id = if paced {
            let Some(sfc) = self.lock.as_ref().and_then(|l| l.surfaces.get(i)).map(|s| s.surface.wl_surface().clone()) else { return };
            if self.hold(&sfc) { return; }
            Some(wayland_client::Proxy::id(&sfc))
        } else { None };
        // (the song as it is by now, its lyric line: for the media widgets, as on the desktop)
        let line = self.lyric_now();
        let media_now = widgets::Media { pos: self.song_shown(), ..self.media.clone() };
        let vol = self.status.volume.map(|(v, m)| if m { 0.0 } else { v }).unwrap_or(0.0);
        let anim = draw::animations_on();
        let trans_in = crate::locktrans::pick(false);
        let intensity = draw::intensity();
        // (a design picked: its backdrop and pieces, in place of the island and the password column)
        let design = crate::lockdesign::shown();
        let tones = crate::lockdesign::Tones::of(&self.painter);
        let light = { let a = self.painter.colors.accent; [crate::draw::lerp_f(a.blue(), 1.0, 0.6), crate::draw::lerp_f(a.green(), 1.0, 0.6), crate::draw::lerp_f(a.red(), 1.0, 0.6)] };
        let Some(l) = &mut self.lock else { return };
        let first = !l.started;
        if first { l.began = Instant::now(); crate::stir::forget(); }
        let e = l.enter();
        let moving = l.moving();
        let (typed, checking, wrong, message) = (l.password.chars().count(), l.checking, l.wrong, l.message.clone());
        // (a wrong password: the box shakes, dying away)
        let shake_dx = match l.shake {
            Some(t) => { let d = draw::ms(480.0); let x = if d > 0.0 { t.elapsed().as_secs_f32() / d } else { 1.0 }; if x >= 1.0 { l.shake = None; 0.0 } else { let k = 1.0 - (1.0 - x).powi(3); (k * std::f32::consts::PI * 6.0).sin() * 14.0 * (1.0 - k) } }
            None => 0.0,
        };
        let hold = l.hold.as_ref().map(|h| (h.id, h.open(), h.level()));
        let hover = l.hover.filter(|h| h.0 == i).map(|h| h.1);
        let fp = widgets::Fp { st: l.fp_st, t: l.fp_since.elapsed().as_secs_f32(), there: l.fp_there };
        let bye = l.bye.as_ref().map(|b| (b.action, b.began.elapsed().as_secs_f32() * 1000.0, b.closing.map(|c| c.elapsed().as_secs_f32() * 1000.0)));
        let (tab, since, wrongs) = (l.tab, l.since, l.wrongs);
        let Some(ls) = l.surfaces.get_mut(i) else { return };
        if ls.size.0 == 0 { return; }
        // (the slab twists by itself, its frames are its own)
        let shake_dx = if ls.gpu.is_some() { 0.0 } else { shake_dx };
        // (dots gliding in, a button filling, the box shaking: with every frame the screen has)
        let brisk = crate::typed::moving() || l.hold.is_some() || shake_dx != 0.0 || ls.stirs;
        // (its own frames are already coming: what changed shows with the next one)
        if ls.frame_asked && !self.in_frame && (moving || brisk) { return; }
        // (with only a clock's hand sweeping or the music moving a widget, 60 frames a second,
        // whatever the screen's rate and however often the levels come)
        if !moving && !brisk && ls.composed && ls.drawn_at.elapsed() < Duration::from_micros(15_500) {
            // (no frame of this one's to wait for)
            if let Some(e) = pace_id.as_ref().and_then(|id| self.pace.get_mut(id)) { e.0 = None; }
            if !ls.wait {
                ls.wait = true;
                let left = crate::LIVE_STEP.saturating_sub(ls.drawn_at.elapsed());
                let _ = self.handle.insert_source(Timer::from_duration(left), move |_, _, app: &mut App| {
                    if let Some(ls) = app.lock.as_mut().and_then(|l| l.surfaces.get_mut(i)) { ls.wait = false; }
                    app.draw_lock(i);
                    TimeoutAction::Drop
                });
            }
            return;
        }
        let sc = ls.scale;
        let s = sc as f32;
        let (w, h) = (ls.size.0 * sc as u32, ls.size.1 * sc as u32);
        let (lw, lh) = (ls.size.0 as f32, ls.size.1 as f32);
        let name = self.bars.iter().find(|b| b.output == ls.output).map(|b| b.name.clone()).unwrap_or_default();
        // (another design than it was made for: all of it anew)
        if ls.design != design { ls.design = design; ls.back = None; ls.parts.clear(); ls.isl = None; ls.who = None; ls.faces.clear(); ls.faces_stamp.clear(); ls.hits.clear(); ls.composed = false; if let Some(n) = ls.gpu.take() { self.slab_gone.push(n); } }
        // (its backdrop is on the way: the desktop as it was stands there till it's in, and the way
        // in begins from that)
        if let Some((rx, since, stands)) = ls.coming.take_if(|_| ls.back.is_none() && ls.gpu.is_none()) {
            match rx.try_recv() {
                Ok(b) => ls.back = b,
                Err(std::sync::mpsc::TryRecvError::Empty) if since.elapsed() < Duration::from_millis(2500) => {
                    let mut stands = stands;
                    if let (false, Some(sh)) = (stands, ls.shot.as_ref().filter(|x| x.sharp.width() == w && x.sharp.height() == h)) {
                        let bytes = (w * h * 4) as usize;
                        if ls.pool.is_none() { ls.pool = SlotPool::new(bytes * 2, &self.shm).ok(); }
                        if let Some(pool) = &mut ls.pool {
                            if let Some((slot, buffer)) = pool.new_slot(bytes).ok().and_then(|sl| { let b = pool.create_buffer_in(&sl, w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888).ok()?; Some((sl, b)) }) {
                                if let Some(c) = slot.canvas(pool).and_then(|c| c.get_mut(..bytes)) { c.copy_from_slice(sh.sharp.data()); }
                                let sf = ls.surface.wl_surface();
                                sf.set_buffer_scale(sc);
                                sf.damage_buffer(0, 0, w as i32, h as i32);
                                if buffer.attach_to(sf).is_ok() { sf.commit(); }
                                ls.slots.push((slot, 0));
                            }
                        }
                        stands = true;
                    }
                    ls.coming = Some((rx, since, stands));
                    let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(6)), move |_, _, app: &mut App| { app.draw_lock(i); TimeoutAction::Drop });
                    return;
                }
                // (never long for a picture: a plain dark one, as with no wallpaper)
                Err(std::sync::mpsc::TryRecvError::Empty) => ls.back = match design { Some(d) => crate::lockdesign::backdrop(d, None, w, h, tones), None => lock::backdrop(None, w, h, self.painter.colors.frame) },
                Err(_) => {}
            }
        }
        if ls.gpu.is_none() && ls.back.as_ref().is_none_or(|b| b.width() != w || b.height() != h) {
            ls.back = match design { Some(d) => crate::lockdesign::backdrop(d, wall::path_for(&name).as_ref(), w, h, tones), None => lock::backdrop(wall::path_for(&name).as_ref(), w, h, self.painter.colors.frame) };
            ls.composed = false;
            // (another backdrop: all of the screen is new, not only where its pieces are)
            ls.last = None;
        }
        prof::mark("back");
        if ls.back.is_none() && ls.gpu.is_none() { return; }
        let (items, at, pass_screen) = widgets::load_lock(design);
        // (each screen its own lock screen: its widgets, its place for the password box)
        let lv = settings::get("lock");
        let (items, at) = if lv["perScreen"].as_bool() == Some(true) {
            let first = self.bars.first().map(|b| b.name.clone()).unwrap_or_default();
            let mine: Vec<widgets::Spec> = items.into_iter().filter(|i| if i.screen.is_empty() { name == first } else { i.screen == name }).collect();
            let own = &lv["passwordAt"][name.replace('.', "_").as_str()];
            (mine, own["x"].as_f64().zip(own["y"].as_f64()).or(at))
        } else { (items, at) };
        // (the password box on the screen picked for it, or on all when that screen isn't here)
        let here = pass_screen.is_empty() || name == pass_screen || !self.bars.iter().any(|b| b.name == pass_screen);
        let password = here.then(|| at.unwrap_or((0.5, 0.86)));
        let user = std::env::var("USER").unwrap_or_else(|_| lock::user());
        let weather = self.status.weather.as_ref();
        let hms = stats::clock_parts().0;
        let mut dirty: Vec<Rect> = Vec::new();
        let mut live = false;
        // (all in and staying: from here on what changes does it over a moment)
        let turning = anim && !moving && ls.composed && bye.is_none();
        let mut stirs = false;
        crate::stir::on_screen(i + 1);
        // (how long till a design's piece wants drawing again by itself)
        let mut due: Option<Duration> = None;

        // ── the island ──
        if design.is_none() {
        let (iw, ih) = lock::island_size(&mut self.painter, s, weather);
        let ikey = format!("{}|{:?}|{iw}", stats::long_date(), weather.map(|w| (w.temp.round() as i32, w.code, w.day)));
        if ls.isl.as_ref().is_none_or(|l| l.key != ikey) {
            if let Some(mut pix) = Pixmap::new(((iw * s).ceil() as u32).max(1), ((ih * s).ceil() as u32).max(1)) {
                lock::island(&mut self.painter, &mut pix.as_mut(), iw, s, weather);
                if let Some(old) = &ls.isl { dirty.push(old.rect()); }
                let layer = Layer::new(pix, (((lw - iw) / 2.0) * s).round() as i32, 0, ikey);
                dirty.push(layer.rect());
                ls.isl = Some(layer);
            }
        }
        }

        // ── a design's pieces: each drawn again only when what it shows changed ──
        let mut design_hits = None;
        if let Some(d) = design {
            // (what came since it was locked, an app at a time: whose, how many, when; never what)
            let mut came: Vec<crate::lockdesign::Came> = Vec::new();
            for n in self.history.iter().filter(|n| n.born >= since) {
                match came.iter_mut().find(|c| c.app == n.app) {
                    Some(c) => c.n += 1,
                    None => {
                        let secs = n.at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                        let (_, sec) = crate::ics::here(secs);
                        came.push(crate::lockdesign::Came { app: if n.app.is_empty() { crate::i18n::tr("Notification").to_string() } else { n.app.clone() }, n: 1, when: crate::clockfmt::hm_as(crate::clockfmt::h12(), sec / 3600, sec / 60 % 60) });
                    }
                }
            }
            let v = crate::lockdesign::View { lw, lh, s, quiet: password.is_none(), typed, message: &message, checking, wrong, caps: self.caps, user: &user, avatar: self.avatar.as_ref(), hover, hold, fp, hms, weather,
                media: &media_now, art: self.media_art.as_ref().map(|a| &a.1), lyrics: &self.lyrics.lines, line, came: &came, mins: since.elapsed().as_secs() / 60, tab, net: &self.status.net, still: false,
                parts: crate::lockdesign::parts(), fit: tones.fit, places: crate::lockdesign::places(d) };
            prof::mark("read");
            let (pieces, hits) = crate::lockdesign::layout(d, &mut self.painter, &v);
            prof::mark("laid out");
            let busy = crate::typed::moving() || hold.is_some();
            let mut was = std::mem::take(&mut ls.parts);
            if let Some(scr) = ls.gpu.and_then(|n| self.slab.as_mut()?.scr.get_mut(&n)) { let p = &mut self.painter; scr.carve(crate::lockdesign::face_key(&v), crate::lockdesign::face_rest(&v), |to, keep| crate::lockdesign::face_for_card(d, p, to, &v, keep)); }
            for pc in &pieces {
                // (the slab itself: the graphics card's)
                if ls.gpu.is_some() && crate::lockdesign::cards(pc.id) { continue; }
                live |= pc.moves;
                let key = format!("{}|{}", pc.id, pc.key);
                let (x, y) = (((pc.at[0] + if pc.shakes { shake_dx } else { 0.0 }) * s).round() as i32, (pc.at[1] * s).round() as i32);
                let (pw, ph) = (((pc.at[2] * s).ceil() as u32).max(1), ((pc.at[3] * s).ceil() as u32).max(1));
                let old = was.iter().position(|f| f.id == pc.id).map(|n| was.remove(n));
                let same = old.as_ref().is_some_and(|f| f.pix.width() == pw && f.pix.height() == ph);
                let fresh = same && old.as_ref().is_some_and(|f| f.key == key && !f.stirs && !(pc.typing && busy) && pc.live.is_none_or(|ms| f.painted.elapsed() < Duration::from_millis(ms)));
                // (a piece that turns or runs by itself is waited for, not looked at with every refresh of the
                // screen: at 240 Hz that was the whole design laid out 240 times a second for 30 pictures)
                if let Some(ms) = pc.live {
                    let left = match &old { Some(f) if fresh => Duration::from_millis(ms).saturating_sub(f.painted.elapsed()), _ => Duration::from_millis(ms) };
                    due = Some(due.map_or(left, |d| d.min(left)));
                }
                let mut f = match old {
                    Some(mut f) if fresh => {
                        let on = f.from.is_some();
                        if on || (f.x, f.y) != (x, y) { dirty.push(f.rect()); f.x = x; f.y = y; if on { f.step(); } dirty.push(f.rect()); }
                        stirs |= f.from.is_some();
                        ls.parts.push(f);
                        continue;
                    }
                    Some(f) => f,
                    None => {
                        let mut f = Layer::new(match Pixmap::new(pw, ph) { Some(p) => p, None => continue }, x, y, String::new());
                        f.id = pc.id;
                        if turning { f.from = Some((None, Instant::now())); }
                        f
                    }
                };
                dirty.push(f.rect());
                // (about something else now: from what shows to what it'll be; where that's of
                // another size or at another place, the old one goes on its own)
                if turning && !f.key.is_empty() && pc.turn.is_some() && pc.turn != f.turn {
                    if same && (f.x, f.y) == (x, y) { f.from = Some((Some(f.pix.clone()), Instant::now())); }
                    else {
                        let mut g = Layer::new(f.pix.clone(), f.x, f.y, String::new());
                        g.from = Some((Some(f.pix.clone()), Instant::now()));
                        ls.gone.push(g);
                        f.from = Some((None, Instant::now()));
                    }
                }
                if !same { match Pixmap::new(pw, ph) { Some(p) => f.pix = p, None => continue } f.whole = None; if f.from.as_ref().is_some_and(|(o, _)| o.as_ref().is_some_and(|o| o.width() != pw || o.height() != ph)) { f.from = None; } }
                let mut pix = if f.from.is_some() { match f.whole.take().or_else(|| Pixmap::new(pw, ph)) { Some(p) => p, None => continue } } else { match Pixmap::new(1, 1) { Some(p) => std::mem::replace(&mut f.pix, p), None => continue } };
                pix.fill(tiny_skia::Color::TRANSPARENT);
                crate::stir::begin();
                crate::lockdesign::paint(d, pc.id, pc.k, &mut self.painter, &mut pix.as_mut(), &v);
                f.stirs = crate::stir::stirring();
                (f.x, f.y, f.key, f.painted, f.turn) = (x, y, key, Instant::now(), pc.turn.clone());
                if f.from.is_some() { f.whole = Some(pix); f.step(); } else { f.pix = pix; }
                stirs |= f.stirs || f.from.is_some();
                dirty.push(f.rect());
                ls.parts.push(f);
            }
            // (what the design doesn't show any more fades out where it was)
            for mut f in was {
                dirty.push(f.rect());
                if turning { let now = f.pix.clone(); f.from = Some((Some(now), Instant::now())); f.whole = None; ls.gone.push(f); }
            }
            ls.gone.retain_mut(|f| { dirty.push(f.rect()); let on = turning && f.leave(); stirs |= on; on });
            design_hits = Some(hits);
        }
        prof::mark("design");

        // ── the widgets, where the widget editor put them ──
        let stamp = format!("{items:?}|{w}x{h}|{}|{:?}", settings::get("widgets.shadow"), crate::shadow::look_in(&self.painter.colors));
        if ls.faces_stamp != stamp {
            for f in &ls.faces { dirty.push(f.rect()); }
            ls.faces.clear();
            ls.faces_stamp = stamp;
            ls.composed = false;
        }
        let media = media_now;
        let sys = crate::sys_of(&self.stats);
        for (j, spec) in items.iter().enumerate() {
            // (sized on a taller screen: shown smaller in proportion)
            let k = if spec.dh > 0.0 && (lh as f64) < spec.dh { lh as f64 / spec.dh } else { 1.0 };
            let mut fit = spec.clone();
            fit.w = ((spec.w as f64 * k).round() as u32).max(1);
            fit.h = ((spec.h as f64 * k).round() as u32).max(1);
            let pose = crate::wshape::Pose::of(&spec.opts);
            let (bw, bh) = { let l = pose.lay(fit.w as f32, fit.h as f32); let (a, b) = (l.bw, l.bh); (a.ceil().max(1.0), b.ceil().max(1.0)) };
            let x = ((spec.x * lw as f64) as f32).clamp(0.0, (lw - bw).max(0.0));
            let y = ((spec.y * lh as f64) as f32).clamp(0.0, (lh - bh).max(0.0));
            let sweeps = anim && spec.kind == "clock" && spec.face == "lumen";
            // (a clock whose digits are changing: drawn again each frame while they fade)
            let fades = anim && spec.kind == "clock" && crate::digitfade::moving();
            live |= fades;
            let scans = anim && spec.kind == "fingerprint" && (fp.st == 1 || fp.t < 0.7);
            // (a song's line: a running wave, 30 times a second here)
            let waves = anim && spec.kind == "media" && !matches!(spec.face.as_str(), "round" | "lyrics" | "simpleLyrics" | "karaoke" | "cover" | "dot" | "cyber") && !media.title.is_empty() && crate::songline::moves(crate::songline::Of::Shell);
            // (paused: the record runs down, the sound's own rounds over by then)
            let spins = anim && !crate::draw::still() && spec.kind == "media" && spec.face == "round" && !media.playing && (crate::songline::speed(crate::songline::Of::Shell) > 0.0 || crate::songline::winding(crate::songline::Of::Shell));
            if spins { faces::SPIN.store((crate::songline::spun(crate::songline::Of::Shell) * 15.0).to_bits(), Ordering::Relaxed); }
            let waves = waves || spins;
            live |= sweeps || scans || waves;
            // (what it shows, to the second or the minute: nothing new, no drawing)
            let key = match spec.kind.as_str() {
                "clock" | "usage" | "cpu" | "ram" | "temp" | "disk" | "battery" => format!("{hms:?}"),
                "fingerprint" => format!("{}|{}", fp.st, fp.there),
                // (the sound's levels only where they show, the record and the full card: the others were drawn again with every one of them)
                "media" => format!("{:?}|{:?}|{:?}|{}", media.title, media.playing, self.media_art.as_ref().map(|a| &a.0), if media.playing { (media.pos * 2.0) as i64 } else { 0 }) + &format!("|{line:?}|{vol}|{}|", self.lyrics_came) + &(if matches!(spec.face.as_str(), "round" | "full") { format!("{:?}", self.levels) } else { String::new() }),
                "visualizer" => format!("{:?}", self.levels),
                "notifications" | "greeting" => format!("{}|{:?}|{}:{}", self.history.len(), self.history.first().map(|n| n.id), hms.0, hms.1),
                "notes" => format!("{:?}", crate::wfaces::notes_stamp()),
                "calendar" => format!("{}|{}", crate::stats::long_date(), crate::holidays::stamp()),
                "github" => format!("gh|{}|{}", crate::github::GEN.load(Ordering::Relaxed), settings::get("widgets.github.user")),
                "user" => format!("user|{}", self.avatar.is_some()),
                _ => format!("{}:{}|{:?}|{}", hms.0, hms.1, weather.map(|w| (w.temp.round() as i32, w.code)), crate::clockfmt::h12()),
            };
            let key = if spec.face == "cyber" { format!("{key}|{:?}", crate::wcyber::scheme()) } else { key };
            // (a hand that sweeps is drawn again 60 times a second, however often the screen is)
            let step = if sweeps && !scans { widgets::sweep_step((fit.w.min(fit.h) as i32 * sc) as f32) } else { Duration::from_millis(if waves && !scans { 30 } else { 15 }) };
            if ls.faces.get(j).is_some_and(|f| f.key == key && (!(sweeps || scans || fades || waves) || f.painted.elapsed() < step)) {
                let f = &mut ls.faces[j];
                if f.from.is_some() { f.step(); dirty.push(f.rect()); stirs |= f.from.is_some(); }
                continue;
            }
            // (what it's about: another song, one more notification; it fades to it. A clock turns
            // its digits by itself, and what follows a number all the time has no moment to do it in)
            let turn = match spec.kind.as_str() {
                "clock" | "usage" | "cpu" | "ram" | "temp" | "disk" | "battery" | "visualizer" | "fingerprint" => None,
                "media" => Some(format!("{}|{}|{:?}", media.title, media.playing, self.media_art.as_ref().map(|a| &a.0))),
                _ => Some(key.clone()),
            };
            let from = ls.faces.get_mut(j).and_then(|f| if turning && turn.is_some() && f.turn.is_some() && f.turn != turn { Some((Some(f.pix.clone()), Instant::now())) } else { f.from.take() });
            let (pw, ph) = ((fit.w as i32 * sc) as u32, (fit.h as i32 * sc) as u32);
            let (lpw, lph) = ((bw as i32 * sc) as u32, (bh as i32 * sc) as u32);
            let old = if j < ls.faces.len() { Some(std::mem::replace(&mut ls.faces[j].pix, Pixmap::new(1, 1).unwrap())) } else { None };
            let Some(mut pix) = old.filter(|p| p.width() == lpw && p.height() == lph).or_else(|| Pixmap::new(lpw.max(1), lph.max(1))) else { continue };
            faces::SWEEP.store(sweeps, Ordering::Relaxed);
            // (the same looks as on the desktop; nothing plays or is pressed here, and nothing behind them is frosted)
            let _rest = crate::lyrmask::still();
            let ctx = widgets::Ctx { fp, sys, weather, feed: &self.history, editing: false, frost: false, media: &media, art: self.media_art.as_ref().map(|a| &a.1), hover: None, notes: self.history.len(), volume: vol, avatar: self.avatar.as_ref(), lyrics: Some((&self.lyrics, line)), levels: &self.levels, hold: None };
            if !pose.flat() {
                if let Some(mut face) = Pixmap::new(pw.max(1), ph.max(1)) {
                    crate::digitfade::scoped((spec.kind == "clock").then(|| crate::digitfade::lock(&name, j)), || widgets::paint(&mut self.painter, face.data_mut(), pw.max(1), ph.max(1), s, &fit, &ctx));
                    pix.fill(tiny_skia::Color::TRANSPARENT);
                    crate::wshape::put(&mut pix.as_mut(), &face, &pose, fit.w as f32, fit.h as f32, s);
                }
                // (turned: the shape it makes casts it, whatever it is)
                let (pix, room) = match widgets::with_shadow(&self.painter, &pix, &fit, s) { Some(b) => b, None => (pix, 0) };
                let layer = Layer::new(pix, (x * s).round() as i32 - room, (y * s).round() as i32 - room, key).coming(from, turn);
                stirs |= layer.from.is_some();
                dirty.push(layer.rect());
                if j < ls.faces.len() { ls.faces[j] = layer; } else { ls.faces.push(layer); }
                continue;
            }
            // (its shadow or glow, as on the desktop: drawn in its picture, with room round it)
            // (the picture it had, when it's still the size: no new one made for every frame)
            let Some(mut face) = (if (lpw.max(1), lph.max(1)) == (pw.max(1), ph.max(1)) { Some(pix) } else { Pixmap::new(pw.max(1), ph.max(1)) }) else { continue };
            crate::digitfade::scoped((spec.kind == "clock").then(|| crate::digitfade::lock(&name, j)), || widgets::paint(&mut self.painter, face.data_mut(), pw.max(1), ph.max(1), s, &fit, &ctx));
            let (pix, room) = match widgets::with_shadow(&self.painter, &face, &fit, s) { Some(b) => b, None => (face, 0) };
            let layer = Layer::new(pix, (x * s).round() as i32 - room, (y * s).round() as i32 - room, key).coming(from, turn);
            stirs |= layer.from.is_some();
            dirty.push(layer.rect());
            if j < ls.faces.len() { ls.faces[j] = layer; } else { ls.faces.push(layer); }
        }
        faces::SWEEP.store(false, Ordering::Relaxed);
        prof::mark("widgets");

        // ── the password column (or, on a screen without it, what's typed) ──
        let typing = crate::typed::moving();
        let holding = hold.is_some();
        // (a design has the password in it: no column of its own, the buttons are the design's)
        if let (Some(hits), true) = (design_hits, password.is_some()) {
            if let Some(old) = ls.who.take() { dirty.push(old.rect()); }
            ls.hits = hits;
        } else {
        let (wkey, wsize, wat) = match password {
            Some((px, py)) => {
                let col_h = 64.0 + 14.0 + 44.0;
                let cx = (px as f32 * lw).clamp(210.0, (lw - 210.0).max(210.0));
                let top = (py as f32 * lh - col_h / 2.0).clamp(0.0, (lh - col_h).max(0.0));
                (format!("box|{typed}|{checking}|{wrong}|{message}|{hover:?}|{}", self.avatar.is_some()), lock::WHO, (cx - 210.0 - lock::WHO_PAD, top - lock::WHO_PAD))
            }
            None => (format!("note|{typed}|{message}"), lock::NOTE, ((lw - lock::NOTE.0) / 2.0, lh * 0.94 - lock::NOTE.1)),
        };
        let (wx, wy) = (((wat.0 + shake_dx) * s).round() as i32, (wat.1 * s).round() as i32);
        let stale = ls.who.as_ref().is_none_or(|l| l.key != wkey || l.stirs) || (password.is_some() && (typing || holding));
        if stale {
            if let Some(mut pix) = Pixmap::new((wsize.0 * s).ceil() as u32, (wsize.1 * s).ceil() as u32) {
                ls.hits.clear();
                crate::stir::begin();
                if password.is_some() {
                    let v = lock::Who { typed, message: &message, checking, wrong, avatar: self.avatar.as_ref(), user: &user, hover, hold };
                    ls.hits = lock::who(&mut self.painter, &mut pix.as_mut(), s, &v).into_iter().map(|(x, y, w, h, id)| (x + wat.0, y + wat.1, w, h, id)).collect();
                } else { lock::note(&mut self.painter, &mut pix.as_mut(), s, typed, &message); }
                if let Some(old) = &ls.who { dirty.push(old.rect()); }
                let mut layer = Layer::new(pix, wx, wy, wkey);
                layer.stirs = crate::stir::stirring();
                stirs |= layer.stirs;
                dirty.push(layer.rect());
                ls.who = Some(layer);
            }
        } else if let Some(wl) = &mut ls.who {
            if (wl.x, wl.y) != (wx, wy) { dirty.push(wl.rect()); wl.x = wx; wl.y = wy; dirty.push(wl.rect()); }
        }
        }
        let typing = typing || crate::typed::moving();
        crate::stir::on_screen(0);
        ls.stirs = stirs;
        live |= stirs;
        prof::mark("box");

        // ── over the slab: the graphics card's other half has the rest ──
        if let Some(n) = ls.gpu {
            let Some(scr) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&n)) else { ls.gpu = None; ls.composed = false; return };
            if bye.is_some() || !ls.composed { scr.stale = vec![(0, 0, w as i32, h as i32)]; } else { scr.stale.extend(dirty.into_iter().filter(|r| r.2 > 0 && r.3 > 0)); }
            let dark = bye.as_ref().map_or(0.0, |(_, ms_in, closing)| { let at = goodbye::At::new(*ms_in, *closing, draw::anim_speed()); (0.72 * at.bg).max(at.close).max(at.black).clamp(0.0, 1.0) });
            // (only how many are typed is said, never what)
            (scr.now.typed, scr.now.wrong, scr.now.busy, scr.now.dark) = (typed as u32, wrongs, checking, dark);
            // (the goodbye is over the whole of it: put together anew once it's gone)
            ls.composed = bye.is_none();
            ls.drawn_at = Instant::now();
            let soon = if live || typing || holding || stirs { Some(Duration::from_millis(16)) } else { due };
            if let (Some(d), true) = (soon, ls.wake_at.is_none_or(|t| t <= Instant::now())) {
                let d = d.max(Duration::from_millis(4));
                ls.wake_at = Some(Instant::now() + d);
                let _ = self.handle.insert_source(Timer::from_duration(d), move |_, _, app: &mut App| {
                    if let Some(ls) = app.lock.as_mut().and_then(|l| l.surfaces.get_mut(i)) { ls.wake_at = None; }
                    app.draw_lock(i);
                    TimeoutAction::Drop
                });
            }
            self.slab_nudge(n);
            return;
        }
        let Some(back) = &ls.back else { return };

        // ── put together ──
        let full = moving || !ls.composed;
        if full { ls.gone.clear(); }
        if !full && dirty.is_empty() {
            // (nothing new to show: no frame of this one's to wait for)
            if let Some(e) = pace_id.as_ref().and_then(|id| self.pace.get_mut(id)) { e.0 = None; }
            // (only the next frame asked for, if something's about to move)
            if (live || typing || holding || shake_dx != 0.0) && !ls.frame_asked { ls.frame_asked = true; let sf = ls.surface.wl_surface(); sf.frame(&self.qh, FrameCallbackData(sf.clone())); sf.commit(); }
            else if let (Some(d), false) = (due, ls.frame_asked) { let (now, d) = (Instant::now(), d.max(Duration::from_millis(4)));
                if !ls.wake_at.is_some_and(|t| t > now && t <= now + d + Duration::from_millis(2)) {
                    ls.wake_at = Some(now + d);
                    let _ = self.handle.insert_source(Timer::from_duration(d), move |_, _, app: &mut App| {
                        if let Some(ls) = app.lock.as_mut().and_then(|l| l.surfaces.get_mut(i)) { ls.wake_at = None; }
                        app.draw_lock(i);
                        TimeoutAction::Drop
                    });
                } }
            return;
        }
        if ls.pool.is_none() { ls.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); ls.slots.clear(); ls.changes.clear(); }
        let Some(pool) = &mut ls.pool else { return };
        // (a buffer the screen is done with, the one holding the newest frame: the least to bring
        // up to date. None free: another; they don't pile up, a frame waits for the one before it)
        let bytes = (w * h * 4) as usize;
        let si = match ls.slots.iter().enumerate().filter(|(_, sl)| !sl.0.has_active_buffers()).max_by_key(|(_, sl)| sl.1).map(|(n, _)| n) {
            Some(n) => n,
            None => {
                // (four sent and none given back: the screen is off or takes none. No picture
                // now, and no memory taken for one after another; the next is made whole)
                if ls.slots.len() >= 4 { ls.composed = false; if let Some(e) = pace_id.as_ref().and_then(|id| self.pace.get_mut(id)) { e.0 = None; } return; }
                let Ok(slot) = pool.new_slot(bytes) else { return };
                ls.slots.push((slot, 0));
                ls.slots.len() - 1
            }
        };
        let slot = ls.slots[si].0.clone();
        let Ok(buffer) = pool.create_buffer_in(&slot, w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888) else { return };
        let Some(canvas) = slot.canvas(pool).and_then(|c| c.get_mut(..bytes)) else { return };
        let sf = ls.surface.wl_surface();
        let (wu, hu) = (w as usize, h as usize);
        if full {
            // (the desktop as it was, blurring and turning into the lock's own backdrop)
            // (by the transition picked: Settings → Lock screen → Animation, else the style's own)
            let bg_k = (e / 0.6).clamp(0.0, 1.0);
            let ground = match (&ls.shot, trans_in) {
                (Some(sh), Some(tr)) if bg_k < 1.0 && sh.sharp.width() == w && sh.sharp.height() == h => lock::Ground::Trans(sh.sharp.data(), sh.soft.data(), back.data(), bg_k, tr, light, intensity),
                _ => lock::Ground::Flat(back.data()),
            };
            // (each piece over its own stretch of the way in: the island drops, the widgets rise
            // one after another, the password box comes up last)
            fn rise<'a>(l: &'a Layer, e: f32, k: f32, dy: f32) -> lock::Placed<'a> {
                if e >= 1.0 || k >= 0.9995 { return lock::Placed { pix: &l.pix, x: l.x as f32, y: l.y as f32, z: 1.0, opacity: 1.0 }; }
                let z = 0.94 + 0.06 * k;
                let (cx, cy) = (l.x as f32 + l.pix.width() as f32 / 2.0, l.y as f32 + l.pix.height() as f32 / 2.0);
                lock::Placed { pix: &l.pix, x: z * l.x as f32 + cx * (1.0 - z), y: z * (l.y as f32 + (1.0 - k) * dy) + cy * (1.0 - z), z, opacity: k }
            }
            let mut pieces: Vec<lock::Placed> = Vec::with_capacity(ls.faces.len() + 2);
            if let Some(il) = &ls.isl {
                let k = if e >= 1.0 { 1.0 } else { piece(e, 0.12, 0.62) };
                let up = if k >= 0.9995 { 0.0 } else { (51.0 + 12.0) * (1.0 - k) * s };
                pieces.push(lock::Placed { pix: &il.pix, x: il.x as f32, y: il.y as f32 - up, z: 1.0, opacity: 1.0 });
            }
            for (j, f) in ls.parts.iter().enumerate() { let n = j.min(5) as f32; pieces.push(rise(f, e, piece(e, 0.14 + n * 0.05, 0.72 + n * 0.05), 26.0 * s)); }
            for (j, f) in ls.faces.iter().enumerate() { let n = j.min(4) as f32; pieces.push(rise(f, e, piece(e, 0.22 + n * 0.06, 0.78 + n * 0.04), 26.0 * s)); }
            if let Some(wl) = &ls.who { pieces.push(rise(wl, e, piece(e, 0.42, 1.0), 30.0 * s)); }
            let dim = bye.as_ref().map(|(_, ms_in, closing)| 256 - (0.72 * goodbye::At::new(*ms_in, *closing, draw::anim_speed()).bg.clamp(0.0, 1.0) * 256.0) as u32);
            lock::compose(canvas, wu, hu, &ground, &pieces, dim);
            // (only the pieces have moved since the frame before: only where they were and are is new)
            let rects: Vec<Rect> = pieces.iter().map(|p| p.rect()).collect();
            let still_ground = matches!(ground, lock::Ground::Flat(_)) && bye.is_none();
            drop(pieces);
            // (all in and staying: kept, so only what changes is drawn from here on)
            if !moving { ls.frame.clear(); ls.frame.extend_from_slice(canvas); ls.composed = true; } else { ls.composed = false; }
            // (a whole new frame: this buffer holds it when it's the kept one; the others hold
            // frames from before it, nothing of theirs is known to be the same)
            ls.changes.clear();
            ls.frame_no += 1;
            for (n, sl) in ls.slots.iter_mut().enumerate() { sl.1 = if n == si && !moving { ls.frame_no } else { 0 }; }
            if let Some((action, ms_in, closing)) = bye {
                let at = goodbye::At::new(ms_in, closing, draw::anim_speed());
                let square = { let lk = draw::look(); lk.square || lk.chamfer };
                goodbye::paint(&mut self.painter, canvas, w, h, s, action, &at, square, goodbye::Style::now(), true);
            }
            match ls.last.take().filter(|_| still_ground) {
                Some(was) => for r in was.iter().chain(rects.iter()) { sf.damage_buffer(r.0, r.1, r.2, r.3); },
                None => sf.damage_buffer(0, 0, w as i32, h as i32),
            }
            ls.last = still_ground.then_some(rects);
            // (in: the desktop's picture let go of at once; nothing of it is kept while locked)
            if e >= 1.0 && ls.shot.is_some() { ls.shot = None; }
        } else {
            // (what changed: back to the backdrop there, and every piece that reaches in drawn again, there
            // only. A piece touching a change used to be drawn whole, and what touched it in turn: a small
            // label turning on a record had the record and its cover drawn whole thirty times a second)
            dirty = joined(dirty);
            for r in &dirty { lock::restore(&mut ls.frame, back.data(), wu, hu, *r); }
            for l in ls.isl.iter().chain(ls.parts.iter()).chain(ls.gone.iter()).chain(ls.faces.iter()).chain(ls.who.iter()) {
                let lr = l.rect();
                for r in dirty.iter().filter(|r| meet(**r, lr)) { lock::blit_in(&mut ls.frame, wu, hu, &l.pix, l.x, l.y, *r); }
            }
            prof::mark("laid");
            // (into the buffer: only what changed since the frame it holds, when every frame
            // since is still known; else all of it)
            ls.frame_no += 1;
            let (now, held) = (ls.frame_no, ls.slots[si].1);
            let known = held != 0 && canvas.len() == ls.frame.len() && (held + 1 == now || ls.changes.first().is_some_and(|c| c.0 <= held + 1));
            if known {
                for r in ls.changes.iter().filter(|c| c.0 > held).flat_map(|c| c.1.iter()).chain(dirty.iter()) { lock::restore(canvas, &ls.frame, wu, hu, *r); }
            } else { canvas.copy_from_slice(&ls.frame); prof::mark("all"); }
            prof::mark("copied");
            ls.slots[si].1 = now;
            ls.changes.push((now, dirty.clone()));
            if ls.changes.len() > 8 { ls.changes.remove(0); }
            ls.last = None;
            for r in &dirty { sf.damage_buffer(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2); }
        }
        sf.set_buffer_scale(sc);
        ls.drawn_at = Instant::now();
        if (moving || live || typing || holding || shake_dx != 0.0) && !ls.frame_asked { ls.frame_asked = true; sf.frame(&self.qh, FrameCallbackData(sf.clone())); }
        else if let (Some(d), false) = (due, ls.frame_asked) { let (now, d) = (Instant::now(), d.max(Duration::from_millis(4)));
                if !ls.wake_at.is_some_and(|t| t > now && t <= now + d + Duration::from_millis(2)) {
                    ls.wake_at = Some(now + d);
                    let _ = self.handle.insert_source(Timer::from_duration(d), move |_, _, app: &mut App| {
                        if let Some(ls) = app.lock.as_mut().and_then(|l| l.surfaces.get_mut(i)) { ls.wake_at = None; }
                        app.draw_lock(i);
                        TimeoutAction::Drop
                    });
                } }
        if buffer.attach_to(sf).is_ok() { sf.commit(); }
        if first { if let Some(l) = &mut self.lock { l.started = true; l.began = Instant::now(); } }
    }

    /// What stands over the slab, where it's new, into the memory the other side reads: just before it's
    /// asked for a picture, never while it makes one (it read half-drawn ones: pieces came and went)
    pub(crate) fn slab_lay(&mut self, n: usize) {
        let Some(l) = &self.lock else { return };
        let Some(ls) = l.surfaces.iter().find(|s| s.gpu == Some(n)) else { return };
        let Some(scr) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&n)) else { return };
        if scr.stale.is_empty() { return; }
        let (w, h) = scr.size;
        let (wu, hu) = (w as usize, h as usize);
        let to = scr.over.data_mut();
        for r in joined(std::mem::take(&mut scr.stale)) {
            let (x0, y0, x1, y1) = (r.0.clamp(0, w as i32), r.1.clamp(0, h as i32), (r.0 + r.2).clamp(0, w as i32), (r.1 + r.3).clamp(0, h as i32));
            if x0 >= x1 || y0 >= y1 { continue; }
            let r = (x0, y0, x1 - x0, y1 - y0);
            for y in y0 as usize..y1 as usize { to[(y * wu + x0 as usize) * 4..(y * wu + x1 as usize) * 4].fill(0); }
            for l in ls.parts.iter().chain(ls.gone.iter()).chain(ls.faces.iter()).chain(ls.who.iter()) { if meet(r, l.rect()) { lock::blit_in(to, wu, hu, &l.pix, l.x, l.y, r); } }
            scr.rects.push([r.0, r.1, r.2, r.3]);
        }
        if let Some(b) = &l.bye {
            let at = goodbye::At::new(b.began.elapsed().as_secs_f32() * 1000.0, b.closing.map(|c| c.elapsed().as_secs_f32() * 1000.0), draw::anim_speed());
            let square = { let lk = draw::look(); lk.square || lk.chamfer };
            goodbye::paint(&mut self.painter, scr.over.data_mut(), w, h, scr.scale as f32, b.action, &at, square, goodbye::Style::now(), true);
        }
    }

    /// the lock surface's own frame came
    pub(crate) fn lock_frame(&mut self, surface: &smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface) -> bool {
        let Some(i) = self.lock.as_ref().and_then(|l| l.surfaces.iter().position(|s| s.surface.wl_surface() == surface)) else { return false };
        if let Some(ls) = self.lock.as_mut().and_then(|l| l.surfaces.get_mut(i)) { ls.frame_asked = false; }
        self.draw_lock(i);
        true
    }

    /// Enter, or the arrow: what's typed goes to PAM, on a thread of its own
    fn lock_submit(&mut self) {
        let Some(l) = &mut self.lock else { return };
        if l.checking || l.password.is_empty() || !l.typing() { return; }
        l.checking = true;
        l.wrong = false;
        l.message.clear();
        let (pw, tx, user) = (crate::secure::Secret(std::mem::take(&mut l.password)), self.auth_tx.clone(), lock::user());
        let n = pw.0.chars().count();
        l.password = "\u{0}".repeat(n); // (the dots stay while it's checked)
        // (the password wiped from memory once PAM has it: Secret's drop)
        std::thread::spawn(move || { let ok = lock::check(&user, &pw.0); drop(pw); let _ = tx.send(ok); });
    }

    pub(crate) fn lock_key(&mut self, e: &KeyEvent) {
        // (Ctrl with a letter: no letter comes with it)
        let ctrl = self.ctrl;
        let Some(l) = &mut self.lock else { return };
        if l.checking || !l.typing() { return; }
        // (typing goes to the password: the Rail shows it again)
        if !matches!(e.keysym, Keysym::Return | Keysym::KP_Enter) { l.tab = 0; }
        match e.keysym {
            Keysym::Return | Keysym::KP_Enter => { self.lock_submit(); }
            Keysym::Escape => { crate::secure::wipe(&mut l.password); l.wrong = false; l.message.clear(); }
            // (all of it selected, or taken out at once: Ctrl+A, Ctrl+Backspace. A part of it can't be,
            // nor can it be copied: it's a password)
            Keysym::BackSpace | Keysym::Delete if e.keysym == Keysym::BackSpace && ctrl || crate::typed::selection(&"●".repeat(l.password.chars().count())).is_some() => { crate::secure::wipe(&mut l.password); crate::typed::unselect(); }
            Keysym::BackSpace => { l.password.pop(); }
            k if ctrl && matches!(crate::typed::latin(k), Keysym::a | Keysym::A) && e.utf8.as_deref().is_none_or(|t| t.chars().all(char::is_control)) => crate::typed::select_all(&"●".repeat(l.password.chars().count())),
            _ => {
                if let Some(t) = e.utf8.as_ref().filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())) {
                    if crate::typed::selection(&"●".repeat(l.password.chars().count())).is_some() { crate::secure::wipe(&mut l.password); }
                    crate::typed::unselect();
                    if l.password.len() < 256 { l.password.push_str(t); }
                    l.wrong = false;
                    l.message.clear();
                }
            }
        }
        self.redraw_lock();
    }

    /// PAM's answer
    pub(crate) fn checked(&mut self, ok: bool) {
        let Some(l) = &mut self.lock else { return };
        sounds::play(if ok { "unlock" } else { "error" });
        l.checking = false;
        if ok { self.lock_leave(); return; }
        l.wrong = true;
        crate::secure::wipe(&mut l.password);
        l.message = "That's not the password".into();
        l.shake = Some(Instant::now());
        l.wrongs += 1;
        self.redraw_lock();
    }

    /// the right password or finger (never anything else: only `checked(true)` and a fingerprint
    /// match come here): the session is unlocked, and the lock screen dissolves into the desktop
    /// over it. The overlay is made and its first frame (the lock screen as it is) is on it before
    /// the session is unlocked, so nothing flashes between; if it isn't up within a moment the
    /// session is unlocked anyway
    fn lock_leave(&mut self) {
        let Some(l) = &mut self.lock else { return };
        if l.leaving.is_some() { return; }
        l.leaving = Some((Instant::now(), l.enter()));
        l.hold = None;
        // (the Slab opens on your desktop)
        let screens: Vec<(usize, wl_output::WlOutput, i32)> = l.surfaces.iter().filter_map(|s| Some((s.gpu?, s.output.clone(), s.scale))).collect();
        if crate::locktrans::pick(true).is_some() && screens.len() == l.surfaces.len() && self.slab_leave(screens) {
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(400)), |_, _, app: &mut App| {
                if app.lock.as_ref().is_some_and(|l| l.leaving.is_some()) { app.lock_end(); app.slab_hurry(); }
                TimeoutAction::Drop
            });
            return;
        }
        let Some(l) = &mut self.lock else { return };
        let tr = crate::locktrans::pick(true);
        let pics: Vec<(wl_output::WlOutput, Vec<u8>, (u32, u32), i32)> = l.surfaces.iter()
            .filter(|s| s.composed && s.size.0 > 0 && s.frame.len() == (s.size.0 * s.scale as u32 * s.size.1 * s.scale as u32 * 4) as usize)
            .map(|s| (s.output.clone(), s.frame.clone(), (s.size.0 * s.scale as u32, s.size.1 * s.scale as u32), s.scale)).collect();
        let all = pics.len() == l.surfaces.len();
        let Some(tr) = tr.filter(|_| all && !l.quick) else { if prof::on() { eprintln!("unveil: none (trans {tr:?}, all {all})"); } self.lock_end(); return; };
        if prof::on() { eprintln!("unveil: unlock start ({} screens)", pics.len()); }
        self.unveil_start(pics, Vec::new(), tr, false);
        // (never kept locked by the overlay: it was the right password)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(400)), |_, _, app: &mut App| {
            if app.lock.as_ref().is_some_and(|l| l.leaving.is_some()) { app.lock_end(); if let Some(u) = &mut app.unveil { u.unlocked = true; u.began = Some(Instant::now()); } }
            TimeoutAction::Drop
        });
        self.redraw_lock();
    }

    /// overlay surfaces over each screen in `pics` (output, its picture, size px, scale), dissolving
    /// by `tr`: on unlock the lock screen into the desktop; as a preview (`preview`: each screen's
    /// desktop picture, sharp and blurred, and the lock's backdrop in `backs`) the desktop into the
    /// lock's backdrop and back out, nothing locked
    fn unveil_start(&mut self, pics: Vec<(wl_output::WlOutput, Vec<u8>, (u32, u32), i32)>, backs: Vec<(Vec<u8>, Vec<u8>)>, tr: crate::locktrans::Trans, preview: bool) {
        use smithay_client_toolkit::shell::{wlr_layer::{Anchor, KeyboardInteractivity, Layer as WLayer}, WaylandSurface};
        self.unveil = None;
        let a = self.painter.colors.accent;
        let light = [draw::lerp_f(a.blue(), 1.0, 0.6), draw::lerp_f(a.green(), 1.0, 0.6), draw::lerp_f(a.red(), 1.0, 0.6)];
        let mut surfs = Vec::new();
        for (n, (output, mut pic, size, scale)) in pics.into_iter().enumerate() {
            for p in pic.chunks_exact_mut(4) { p[3] = 255; }
            let (soft, back) = backs.get(n).cloned().unwrap_or_default();
            let s = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(&self.qh, s, WLayer::Overlay, Some("monolith-native-unlock"), Some(&output));
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            if let Ok(r) = smithay_client_toolkit::compositor::Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
            layer.commit();
            surfs.push(UnveilSurf { layer, pool: None, scale, size, configured: false, shown: false, from: pic, soft, back });
        }
        self.unveil = Some(Unveil { surfs, trans: tr, began: None, unlocked: preview, preview, ms_in: crate::locktrans::length(false), ms_out: crate::locktrans::length(true), light, intensity: draw::intensity(), ticking: false });
        if preview { if let Some(u) = &mut self.unveil { u.began = Some(Instant::now()); } }
    }

    /// an overlay surface said its size
    pub(crate) fn unveil_configure(&mut self, layer: &smithay_client_toolkit::shell::wlr_layer::LayerSurface) -> bool {
        let Some(u) = &mut self.unveil else { return false };
        let Some(s) = u.surfs.iter_mut().find(|s| &s.layer == layer) else { return false };
        s.configured = true;
        if prof::on() { eprintln!("unveil: configured (unlocked {}, preview {}, from {} back {} size {:?})", u.unlocked, u.preview, s.from.len(), s.back.len(), s.size); }
        self.unveil_draw();
        true
    }

    /// a frame of the overlay on each screen; unlocks once every screen shows the lock screen's
    /// picture on it; gone once it's over
    fn unveil_draw(&mut self) {
        use smithay_client_toolkit::shell::WaylandSurface;
        let Some(u) = &mut self.unveil else { return };
        let t = u.began.map_or(0.0, |b| b.elapsed().as_secs_f32() * 1000.0);
        // (preview: in, held a moment, out; unlock: out)
        let hold = 700.0;
        let (phase_out, k) = if u.preview {
            if t < u.ms_in { (false, t / u.ms_in.max(1.0)) } else if t < u.ms_in + hold { (false, 1.0) } else { (true, (t - u.ms_in - hold) / u.ms_out.max(1.0)) }
        } else { (true, t / u.ms_out.max(1.0)) };
        let done = phase_out && k >= 1.0;
        if done { self.unveil = None; return; }
        let (tr, light, inten) = (u.trans, u.light, u.intensity);
        for s in &mut u.surfs {
            if !s.configured { continue; }
            let (w, h) = s.size;
            let bytes = (w * h * 4) as usize;
            if s.pool.is_none() { s.pool = SlotPool::new(bytes * 2, &self.shm).ok(); }
            let Some(pool) = &mut s.pool else { continue };
            let Ok((buffer, canvas)) = pool.create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888) else { continue };
            let canvas = &mut canvas[..bytes];
            if u.preview && !phase_out {
                // (the desktop's picture into the backdrop)
                crate::locktrans::frame(canvas, w as usize, h as usize, &s.from, if s.soft.len() == bytes { &s.soft } else { &s.from }, if s.back.len() == bytes { &s.back } else { &[] }, k, tr, light, inten);
            } else {
                let from = if u.preview && s.back.len() == bytes { &s.back } else { &s.from };
                crate::locktrans::frame(canvas, w as usize, h as usize, from, from, &[], k, tr, light, inten);
            }
            let sf = s.layer.wl_surface();
            sf.set_buffer_scale(s.scale);
            sf.damage_buffer(0, 0, w as i32, h as i32);
            if buffer.attach_to(sf).is_ok() { s.layer.commit(); s.shown = true; }
        }
        // (every screen covered by the lock screen's picture: now the session is unlocked)
        if !u.unlocked && u.surfs.iter().all(|s| s.shown) {
            u.unlocked = true;
            u.began = Some(Instant::now());
            self.lock_end();
        }
        let Some(u) = &mut self.unveil else { return };
        if !u.ticking {
            u.ticking = true;
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(8)), |_, _, app: &mut App| {
                if app.unveil.is_none() { return TimeoutAction::Drop; }
                app.unveil_draw();
                if app.unveil.is_none() { TimeoutAction::Drop } else { TimeoutAction::ToDuration(Duration::from_millis(8)) }
            });
        }
    }

    /// Settings → Lock screen → Try it (or `msg lockfx preview [name]`): the way in and out played
    /// over the desktop on overlays, nothing locked (and nothing done while locked)
    pub(crate) fn lock_preview(&mut self, name: Option<&str>) {
        if self.lock.is_some() || self.lock_pending.is_some() || self.unveil.is_some() { return; }
        if name.is_none() && crate::lockdesign::picked().is_some_and(crate::lockdesign::on_card) && self.slab_preview() { return; }
        let tr = match name.and_then(crate::locktrans::from_name).or_else(|| crate::locktrans::pick(false)) { Some(t) if t != crate::locktrans::Trans::Instant => t, _ => crate::locktrans::Trans::Fade };
        let frame = self.painter.colors.frame;
        let list: Vec<(String, wl_output::WlOutput, i32)> = self.bars.iter().map(|b| (b.name.clone(), b.output.clone(), b.scale)).collect();
        let (tx, rx) = calloop::channel::channel::<Vec<(usize, Vec<u8>, Vec<u8>, Vec<u8>, (u32, u32))>>();
        let jobs: Vec<(usize, String, Option<std::path::PathBuf>)> = list.iter().enumerate().map(|(i, (n, _, _))| (i, n.clone(), wall::path_for(n))).collect();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            for (i, n, wp) in jobs {
                let Some(px) = goodbye::grab(&n) else { continue };
                let (w, h) = (px.width(), px.height());
                let Some(sh) = goodbye::shot(&px, w, h) else { continue };
                let back = lock::backdrop(wp.as_ref(), w, h, frame).map(|b| b.data().to_vec()).unwrap_or_default();
                out.push((i, sh.sharp.data().to_vec(), sh.soft.data().to_vec(), back, (w, h)));
            }
            let _ = tx.send(out);
        });
        let _ = self.handle.insert_source(rx, move |e, _, app: &mut App| {
            if let calloop::channel::Event::Msg(got) = e {
                if app.lock.is_some() || got.is_empty() { return; }
                let mut pics = Vec::new(); let mut backs = Vec::new();
                for (i, sharp, soft, back, size) in got {
                    let Some((_, out, sc)) = list.get(i) else { continue };
                    pics.push((out.clone(), sharp, size, *sc)); backs.push((soft, back));
                }
                app.unveil_start(pics, backs, tr, true);
            }
        });
    }

    /// the compositor ended the lock itself (another locker has the screen): nothing to unlock
    pub(crate) fn lock_gone(&mut self) {
        if let Some(l) = &mut self.lock {
            l.fp_stop.store(true, Ordering::Relaxed);
            if let Ok(mut c) = l.fp_child.lock() { if let Some(mut c) = c.take() { let _ = c.kill(); let _ = c.wait(); } }
            if let Some(t) = l.fp_token.take() { self.handle.remove(t); }
        }
        self.lock = None; crate::digitfade::forget(crate::digitfade::lock("", 0));
        self.slab_out = None;
        self.slab_drop();
        widgets::forget_shadows();
    }

    /// unlocked: the lock, its surfaces and buffers go
    pub(crate) fn lock_end(&mut self) {
        let Some(l) = &mut self.lock else { return };
        if let Some(s) = l.session.take() { s.unlock(); }
        crate::secure::wipe(&mut l.password);
        l.fp_stop.store(true, Ordering::Relaxed);
        if let Ok(mut c) = l.fp_child.lock() { if let Some(mut c) = c.take() { let _ = c.kill(); let _ = c.wait(); } }
        if let Some(t) = l.fp_token.take() { self.handle.remove(t); }
        let _ = std::fs::remove_file(crate::lock_marker());
        self.lock = None; crate::digitfade::forget(crate::digitfade::lock("", 0));
        if self.slab_out.is_none() { self.slab_drop(); }
        widgets::forget_shadows();
        // (the desktop's widgets weren't drawn behind it: as they are now)
        for i in 0..self.widgets.len() { self.draw_widget(i); }
        self.icons_draw_all();
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }

    /// The lock screen is all in and staying: nothing of the desktop shows behind it. (Its
    /// widgets and mini bars were still drawn with every one of the sound's levels, on the same
    /// thread the lock screen's own pictures wait for)
    pub(crate) fn lock_covers(&self) -> bool { self.lock.as_ref().is_some_and(|l| l.started && l.leaving.is_none() && l.enter() >= 1.0) }

    /// the pointer on a lock surface: the arrow sends the password, the power buttons are held
    pub(crate) fn lock_pointer(&mut self, e: &PointerEvent) {
        let Some(l) = &mut self.lock else { return };
        let Some(i) = l.surfaces.iter().position(|s| s.surface.wl_surface() == &e.surface) else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        let at = l.surfaces[i].hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4);
        let busy = !l.typing();
        // (the slab turns a little after the pointer; a click that's on nothing makes waves)
        if let Some(n) = l.surfaces[i].gpu && let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&n)) {
            let (lw, lh) = (l.surfaces[i].size.0.max(1) as f32, l.surfaces[i].size.1.max(1) as f32);
            match e.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => s.now.at = ((x / lw * 2.0 - 1.0).clamp(-1.0, 1.0), (1.0 - y / lh * 2.0).clamp(-1.0, 1.0)),
                PointerEventKind::Press { button: 0x110, .. } if at.is_none() && !busy => { s.now.clicks += 1; s.now.click = (x / lw).clamp(0.0, 1.0); }
                _ => {}
            }
            self.slab_nudge(n);
        }
        let Some(l) = &mut self.lock else { return };
        // (pressed: what's under the pointer is drawn as it gives)
        if let (PointerEventKind::Press { button: 0x110, .. }, false, true) = (&e.kind, busy, at.is_some()) {
            crate::stir::pressed();
            let s = l.surfaces[i].scale as f32;
            let (px, py) = ((x * s) as i32, (y * s) as i32);
            let ls = &mut l.surfaces[i];
            for f in ls.parts.iter_mut().chain(ls.who.iter_mut()) { let r = f.rect(); if px >= r.0 && px < r.0 + r.2 && py >= r.1 && py < r.1 + r.3 { f.stirs = true; } }
        }
        let was = l.hover;
        match e.kind {
            PointerEventKind::Leave { .. } => { l.hover = None; self.lock_release(); }
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                l.hover = at.map(|id| (i, id));
                // (off the button it holds: let go)
                if l.hold.as_ref().is_some_and(|h| h.pressed && Some(h.id) != at) { self.lock_release(); }
            }
            PointerEventKind::Press { button: 0x110, .. } if !busy => match at {
                Some(lock::GO) => { self.lock_submit(); self.redraw_lock(); return; }
                // (a design's own: the song's buttons, the Rail's parts)
                Some(id @ crate::lockdesign::PREV..=crate::lockdesign::NEXT) => {
                    crate::hub::act("playerctl", vec![["previous", "play-pause", "next"][(id - crate::lockdesign::PREV) as usize].into()]);
                    if id == crate::lockdesign::PLAY { self.media_flip(); }
                    self.redraw_lock();
                    return;
                }
                Some(id) if (crate::lockdesign::TAB..crate::lockdesign::TAB + 5).contains(&id) => { l.tab = id - crate::lockdesign::TAB; self.redraw_lock(); return; }
                Some(id @ (lock::SLEEP | lock::REBOOT | lock::OFF)) => {
                    // (Settings → General → Power buttons, one press: full at once)
                    let base = if crate::power::press() { 1.0 } else { l.hold.as_ref().filter(|h| h.id == id && !h.done).map_or(0.0, |h| h.level()) };
                    if l.hold.as_ref().is_some_and(|h| h.done) { return; }
                    l.hold = Some(Hold { id, pressed: true, base, at: Instant::now(), done: false });
                    self.lock_tick();
                }
                _ => {}
            },
            PointerEventKind::Release { button: 0x110, .. } => self.lock_release(),
            _ => {}
        }
        if self.lock.as_ref().is_some_and(|l| l.hover != was) { self.redraw_lock(); }
    }

    fn lock_release(&mut self) {
        let Some(h) = self.lock.as_mut().and_then(|l| l.hold.as_mut()) else { return };
        if !h.pressed || h.done { return; }
        let lvl = h.level();
        h.pressed = false; h.base = lvl; h.at = Instant::now();
        self.redraw_lock();
    }

    /// while a button is held, drains, or the goodbye plays: what's due is done, the lock drawn
    fn lock_tick(&mut self) {
        let Some(l) = &mut self.lock else { return };
        if l.ticking { return; }
        l.ticking = true;
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(16)), |_, _, app: &mut App| {
            let speed = draw::anim_speed();
            let Some(l) = &mut app.lock else { return TimeoutAction::Drop };
            // (full and still held: it happens, the goodbye first)
            if let Some(h) = &mut l.hold {
                if h.pressed && !h.done && h.level() >= 1.0 {
                    h.done = true;
                    let action = match h.id { lock::SLEEP => "suspend", lock::REBOOT => "reboot", _ => "poweroff" };
                    l.bye = Some(Bye { action, began: Instant::now(), closing: None, acted: None });
                } else if !h.pressed && !h.done && h.level() <= 0.0 { l.hold = None; }
            }
            if let Some(b) = &mut l.bye {
                let (fire, act_after) = if speed > 0.0 { (1700, 450) } else { (350, 0) };
                if b.closing.is_none() && b.began.elapsed() >= Duration::from_millis(fire) { b.closing = Some(Instant::now()); }
                if b.acted.is_none() && b.closing.is_some_and(|c| c.elapsed() >= Duration::from_millis(act_after)) {
                    b.acted = Some(Instant::now());
                    // (MONOLITH_POWER=off: test sessions say what they'd do instead of doing it)
                    if std::env::var("MONOLITH_POWER").as_deref() == Ok("off") { eprintln!("lock: would {} now", b.action); } else { crate::power::act(b.action); }
                }
                // (nothing happened, or back from sleep: the lock screen again)
                let back_in = if b.action == "suspend" { 2500 } else { 12000 };
                if b.acted.is_some_and(|t| t.elapsed() >= Duration::from_millis(back_in)) { l.bye = None; l.hold = None; for s in &mut l.surfaces { s.composed = false; } }
            }
            let on = l.hold.is_some() || l.bye.is_some();
            if !on { l.ticking = false; }
            app.redraw_lock();
            if on { TimeoutAction::ToDuration(Duration::from_millis(16)) } else { TimeoutAction::Drop }
        });
    }
}
