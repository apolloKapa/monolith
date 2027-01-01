//! The lock screen (ext-session-lock), idle times (ext-idle-notify) and what keeps the screen
//! awake (idle-inhibit: a video playing).
//!
//! Locked, the screens show the lock surfaces alone (black until they come), the keys and the
//! pointer go to them alone, and the keys' actions don't run (a VT switch does: a way out if the
//! lock screen is stuck). A lock screen that dies leaves the screens locked and black; a new lock
//! screen may then take over (Monolith starts one again), as niri does.

use std::{collections::HashMap, time::Instant};

use smithay::{
    delegate_idle_inhibit, delegate_idle_notify, delegate_session_lock,
    output::Output,
    reexports::{
        calloop::LoopHandle,
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{protocol::wl_output::WlOutput, protocol::wl_surface::WlSurface, DisplayHandle, Resource},
    },
    utils::SERIAL_COUNTER,
    wayland::{
        idle_inhibit::{IdleInhibitHandler, IdleInhibitManagerState},
        idle_notify::{IdleNotifierHandler, IdleNotifierState},
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
    },
};

use crate::{
    focus::KeyboardFocusTarget,
    state::{AnvilState, Backend},
};

pub enum LockState {
    Open,
    /// asked for: the screens go black, then the lock is confirmed
    Pending(SessionLocker, Instant),
    Locked,
}

/// what a screen shows while locked (kept with the output for render.rs)
#[derive(Debug, Default)]
pub struct LockView(pub std::cell::RefCell<Option<Option<WlSurface>>>);

/// the screens show the lock (or black) alone now
static SHUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// what this screen shows while locked. One plugged in meanwhile is black from its first picture,
/// before it's been told anything of its own (it could have shown the desktop for that one)
pub fn view_of(o: &Output) -> Option<Option<WlSurface>> {
    let own = o.user_data().get::<LockView>().and_then(|v| v.get());
    own.or_else(|| SHUT.load(std::sync::atomic::Ordering::Relaxed).then_some(None))
}

impl LockView {
    /// None: not locked; Some(None): locked, black; Some(Some(s)): the lock surface
    pub fn get(&self) -> Option<Option<WlSurface>> {
        self.0.borrow().clone()
    }
}

pub struct Extras<B: Backend + 'static> {
    pub session_lock: SessionLockManagerState,
    pub lock: LockState,
    /// the lock's object (alive: its client is still there)
    pub lock_obj: Option<ExtSessionLockV1>,
    /// each screen's lock surface, by the screen's name
    pub lock_surfaces: HashMap<String, LockSurface>,
    pub idle: IdleNotifierState<AnvilState<B>>,
    pub idle_inhibit: IdleInhibitManagerState,
    pub inhibitors: Vec<WlSurface>,
    /// whether one of them counts now (awake_tick)
    pub awake: bool,
    /// the pen is down on this app: its stroke stays that app's, over its edge and back
    pub pen_down: Option<(crate::focus::PointerFocusTarget, smithay::utils::Point<f64, smithay::utils::Logical>)>,
    /// the pen pressed where nothing listens to pens (a title bar, the bar and menus, an app that knows
    /// only mice): it's the left button, held
    pub pen_clicks: bool,
    /// the pointer moved by hand since Bedrock started: screens coming on no longer put it on the
    /// main one
    pub pointer_moved: bool,
    /// where a device that says places (a tablet, a virtual machine's mouse) was last
    pub absolute: Option<smithay::utils::Point<f64, smithay::utils::Logical>>,
    /// two fingers scroll in an app, sideways and down: it's waiting to hear that they were lifted
    pub finger_scrolls: [bool; 2],
    /// the pointer pushed at the edge of a game that hides it (nudge.rs)
    pub edge: crate::nudge::Edge,
    /// when the pointer was last used, whether it's hidden for having stood still (look.toml's
    /// cursor_hide_ms), and whether a timer is waiting to do that
    pub pointer_used: std::time::Instant,
    pub pointer_away: bool,
    pub pointer_timer: bool,
    /// the mouse buttons held, by device: the same button held on two mice is one press for
    /// the apps and grabs, let go when the last lets go of it (#731)
    pub buttons_held: std::collections::HashSet<(String, u32)>,
    /// buttons down that ran a shortcut: their release isn't the app's
    pub buttons_taken: std::collections::HashSet<u32>,
    /// the keys each keyboard holds (by device and key code), as buttons_held (#713)
    pub keys_held: std::collections::HashSet<(String, u32)>,
    /// touchscreens' and pens' own screens (by device), from udev (#80)
    pub device_screens: std::collections::HashMap<String, String>,
    /// the pointer picture the mouse's app asked for, and whether a pen's is shown in its place
    /// (#428)
    pub mouse_image: Option<smithay::input::pointer::CursorImageStatus>,
    pub pen_image: bool,
    /// the touchscreens there now (by device) (#711)
    pub touch_devices: std::collections::HashSet<String>,
    /// where each pen was last (#427)
    pub pen_at: std::collections::HashMap<smithay::backend::input::TabletToolDescriptor, smithay::utils::Point<f64, smithay::utils::Logical>>,
}

impl<B: Backend + 'static> std::fmt::Debug for Extras<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extras").field("locked", &self.locked()).field("inhibitors", &self.inhibitors.len()).finish()
    }
}

impl<B: Backend + 'static> Extras<B> {
    pub fn new(dh: &DisplayHandle, handle: LoopHandle<'static, AnvilState<B>>) -> Self {
        Extras {
            // (sandboxed clients (security-context) can't lock the screen)
            session_lock: SessionLockManagerState::new::<AnvilState<B>, _>(dh, |client| {
                client
                    .get_data::<crate::state::ClientState>()
                    .is_none_or(|c| c.security_context.is_none())
            }),
            lock: LockState::Open,
            lock_obj: None,
            lock_surfaces: HashMap::new(),
            idle: IdleNotifierState::new(dh, handle),
            idle_inhibit: IdleInhibitManagerState::new::<AnvilState<B>>(dh),
            inhibitors: Vec::new(),
            awake: false,
            pen_down: None,
            pen_clicks: false,
            pointer_moved: false,
            absolute: None,
            finger_scrolls: [false; 2],
            edge: Default::default(),
            pointer_used: std::time::Instant::now(),
            pointer_away: false,
            pointer_timer: false,
            buttons_held: Default::default(),
            buttons_taken: Default::default(),
            keys_held: Default::default(),
            device_screens: Default::default(),
            pen_at: Default::default(),
            mouse_image: None,
            pen_image: false,
            touch_devices: Default::default(),
        }
    }

    pub fn locked(&self) -> bool {
        !matches!(self.lock, LockState::Open)
    }
}

impl<B: Backend + 'static> AnvilState<B> {
    pub fn is_locked(&self) -> bool {
        self.extras.locked()
    }

    /// the lock surface on the screen at this point, else the first one
    pub fn lock_surface_at(&self, pos: smithay::utils::Point<f64, smithay::utils::Logical>) -> Option<(WlSurface, smithay::utils::Point<f64, smithay::utils::Logical>)> {
        let o = self.space.output_under(pos).next()?;
        let geo = self.space.output_geometry(o)?;
        let s = self.extras.lock_surfaces.get(&o.name())?;
        Some((s.wl_surface().clone(), geo.loc.to_f64()))
    }

    /// apps' menus closed, and whatever holds the pointer, the fingers or the keys (a drag, a resize) let go
    fn let_go_of_menus(&mut self) {
        use smithay::{desktop::{layer_map_for_output, PopupManager}, wayland::seat::WaylandFocus};
        let time = self.clock.now().as_millis() as u32;
        let pointer = self.pointer.clone();
        if pointer.is_grabbed() {
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        }
        // (told it's over, not only let go: a finger held down on an app went on being that app's, behind
        // the lock screen)
        if let Some(t) = self.seat.get_touch() {
            t.cancel(self);
        }
        self.extras.pen_down = None;
        if let Some(k) = self.seat.get_keyboard().filter(|k| k.is_grabbed()) {
            k.unset_grab(self);
        }
        let mut roots: Vec<WlSurface> = self.wm.windows.values().chain(self.space.elements()).filter_map(|w| w.wl_surface().map(|s| s.into_owned())).collect();
        for o in self.space.outputs() {
            roots.extend(layer_map_for_output(o).layers().map(|l| l.wl_surface().clone()));
        }
        for r in roots {
            let open: Vec<_> = PopupManager::popups_for_surface(&r).map(|(p, _)| p).collect();
            for p in open {
                let _ = PopupManager::dismiss_popup(&r, &p);
            }
        }
    }

    /// the keys to a lock surface: the pointer's screen's, else any
    pub fn focus_lock(&mut self) {
        let at = self.pointer.current_location();
        let s = self
            .lock_surface_at(at)
            .map(|x| x.0)
            .or_else(|| self.extras.lock_surfaces.values().next().map(|s| s.wl_surface().clone()));
        let keyboard = self.seat.get_keyboard().unwrap();
        let now = keyboard.current_focus();
        let want = s.map(KeyboardFocusTarget::Lock);
        if now != want {
            keyboard.set_focus(self, want, SERIAL_COUNTER.next_serial());
        }
    }

    /// each frame: the screens told what to show; a lock asked for confirmed once they're black
    pub fn lock_tick(&mut self) {
        // (asked for: the desktop stays on the screens (nothing gets the keys or the pointer) till
        // every screen's lock surface has drawn, then they show at once and the client hears it's
        // locked, as niri does: no dark screens while the lock screen makes its first picture. A
        // lock screen that takes too long: black meanwhile, as before)
        let outputs = self.space.outputs().cloned().collect::<Vec<Output>>();
        if let LockState::Pending(_, since) = &self.extras.lock {
            let drawn = |s: &LockSurface| {
                smithay::backend::renderer::utils::with_renderer_surface_state(s.wl_surface(), |st| st.buffer().is_some()).unwrap_or(false)
            };
            let ready = !outputs.is_empty() && outputs.iter().all(|o| self.extras.lock_surfaces.get(&o.name()).is_some_and(drawn));
            if ready || since.elapsed().as_millis() >= 2000 {
                if let LockState::Pending(locker, _) = std::mem::replace(&mut self.extras.lock, LockState::Locked) {
                    locker.lock();
                }
            }
        }
        let shown = matches!(self.extras.lock, LockState::Locked);
        SHUT.store(shown, std::sync::atomic::Ordering::Relaxed);
        for o in outputs {
            o.user_data().insert_if_missing(LockView::default);
            let want = shown.then(|| self.extras.lock_surfaces.get(&o.name()).map(|s| s.wl_surface().clone()));
            let view = o.user_data().get::<LockView>().unwrap();
            if view.get() != want {
                *view.0.borrow_mut() = want;
            }
        }
        let locked = self.is_locked();
        // (dead lock surfaces dropped; the keys kept on a living one)
        self.extras.lock_surfaces.retain(|_, s| s.alive());
        if locked {
            // (a screen turned or scaled meanwhile: its lock screen told the new size. It was told once,
            // when it was made: off the middle, or part of the screen black)
            for o in self.space.outputs() {
                let (Some(g), Some(s)) = (self.space.output_geometry(o), self.extras.lock_surfaces.get(&o.name())) else { continue };
                let size = Some((g.size.w.max(1) as u32, g.size.h.max(1) as u32).into());
                if s.with_pending_state(|p| std::mem::replace(&mut p.size, size) != size) {
                    s.send_configure();
                }
            }
            self.focus_lock();
        }
        self.awake_tick();
    }

    /// what keeps the screens on: apps that ask for it (a video) and can be seen. One minimised, on
    /// another workspace or behind the lock screen kept them on for good. What isn't a window (the
    /// shell's Stay awake) counts all the time
    fn awake_tick(&mut self) {
        self.extras.inhibitors.retain(|s| s.is_alive());
        let locked = self.is_locked();
        let on = self.extras.inhibitors.iter().any(|s| {
            let mut root = s.clone();
            while let Some(p) = smithay::wayland::compositor::get_parent(&root) {
                root = p;
            }
            let of = |w: &crate::shell::WindowElement| w.wl_surface().is_some_and(|x| *x == root);
            match self.wm.windows.values().any(of) {
                true => !locked && self.space.elements().any(|w| of(w) && !self.space.outputs_for_element(w).is_empty()),
                false => true,
            }
        });
        if on != self.extras.awake {
            self.extras.awake = on;
            self.extras.idle.set_is_inhibited(on);
        }
    }
}

impl<B: Backend + 'static> SessionLockHandler for AnvilState<B> {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.extras.session_lock
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        if self.extras.locked() {
            let alive = self.extras.lock_obj.as_ref().is_some_and(|l| l.is_alive());
            if alive {
                // (locked by a living lock screen: a second one is refused)
                tracing::warn!("lock: already locked, a second lock screen refused");
                drop(confirmation);
                return;
            }
            // (its lock screen died: the new one takes over; the screens are black already)
            tracing::info!("lock: a new lock screen takes over");
            self.extras.lock_obj = Some(confirmation.ext_session_lock().clone());
            self.extras.lock_surfaces.clear();
            confirmation.lock();
            self.extras.lock = LockState::Locked;
            return;
        }
        tracing::info!("lock: locking");
        self.extras.lock_obj = Some(confirmation.ext_session_lock().clone());
        self.extras.lock = LockState::Pending(confirmation, Instant::now());
        // (nothing gets the keys or the pointer until the lock surfaces come. An app's open menu is closed
        // first: it holds the keys whatever the focus is, and the password was typed into it)
        self.let_go_of_menus();
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        let pointer = self.pointer.clone();
        let at = pointer.current_location();
        pointer.motion(
            self,
            None,
            &smithay::input::pointer::MotionEvent { location: at, serial: SERIAL_COUNTER.next_serial(), time: 0 },
        );
        pointer.frame(self);
        self.lock_tick();
    }

    fn holds_lock(&mut self, lock: &ExtSessionLockV1) -> bool {
        self.extras.lock_obj.as_ref() == Some(lock)
    }

    fn unlock(&mut self) {
        tracing::info!("lock: unlocked");
        self.extras.lock = LockState::Open;
        self.extras.lock_obj = None;
        self.extras.lock_surfaces.clear();
        self.lock_tick();
        // (the keys back to the window that had them)
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        let f = self.wm.focused.take();
        self.wm_focus(f);
        // (and the pointer to what's under it: it was on the lock screen that's gone till it moved, the
        // wheel did nothing)
        let pointer = self.pointer.clone();
        let at = pointer.current_location();
        let under = self.surface_under(at);
        let time = self.clock.now().as_millis() as u32;
        pointer.motion(self, under, &smithay::input::pointer::MotionEvent { location: at, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let Some(o) = Output::from_resource(&output) else { return };
        if let Some(g) = self.space.output_geometry(&o) {
            surface.with_pending_state(|s| s.size = Some((g.size.w.max(1) as u32, g.size.h.max(1) as u32).into()));
        }
        self.extras.lock_surfaces.insert(o.name(), surface);
        self.lock_tick();
    }
}
delegate_session_lock!(@<B: Backend + 'static> AnvilState<B>);

impl<B: Backend + 'static> IdleNotifierHandler for AnvilState<B> {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        &mut self.extras.idle
    }
}
delegate_idle_notify!(@<B: Backend + 'static> AnvilState<B>);

impl<B: Backend + 'static> IdleInhibitHandler for AnvilState<B> {
    fn inhibit(&mut self, surface: WlSurface) {
        // (each one kept, two on one surface too: the first taken away ended both)
        self.extras.inhibitors.push(surface);
        self.awake_tick();
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        if let Some(i) = self.extras.inhibitors.iter().position(|s| *s == surface) {
            self.extras.inhibitors.remove(i);
        }
        self.awake_tick();
    }
}
delegate_idle_inhibit!(@<B: Backend + 'static> AnvilState<B>);

#[cfg(test)]
mod tests {
    use super::*;

    /// a screen plugged in while locked shows black, never the desktop
    #[test]
    fn a_new_screen_is_black_while_locked() {
        let o = Output::new(
            "new".into(),
            smithay::output::PhysicalProperties { size: (0, 0).into(), subpixel: smithay::output::Subpixel::Unknown, make: "t".into(), model: "t".into() },
        );
        assert!(view_of(&o).is_none());
        SHUT.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(matches!(view_of(&o), Some(None)));
        SHUT.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(view_of(&o).is_none());
    }
}
