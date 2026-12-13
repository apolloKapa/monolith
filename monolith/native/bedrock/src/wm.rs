//! Bedrock's window management on top of the layout's arithmetic (layout.rs): windows added and
//! taken away, placed on the screen (gliding there), focus, workspaces, the keys' actions, and the
//! picture of it all the IPC socket gives out (ipc.rs).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithay::{
    desktop::{layer_map_for_output, space::SpaceElement},
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{IsAlive, Logical, Point, Rectangle, Size, SERIAL_COUNTER},
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

use crate::{
    config::{self, Combo, Config},
    layout::{self, Dir, Look, Mode, Place, Screen, Win},
    shell::{ssd::Fx, FullscreenSurface, WindowElement},
    state::{AnvilState, Backend},
};

/// a window's number, kept in its own data
#[derive(Debug, Clone, Copy)]
struct WinId(u64);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// a bind that works even while a fullscreen app holds every key (keyboard-shortcuts-inhibit):
/// taking a screenshot, nothing else
pub fn always_bound(action: &str) -> bool {
    action.trim().strip_prefix("spawn").is_some_and(|c| {
        let w: Vec<&str> = c.split_whitespace().collect();
        w.windows(2).any(|p| p[0].rsplit('/').next() == Some("monolith") && p[1] == "screenshot")
            || w.first().is_some_and(|x| matches!(x.rsplit('/').next(), Some("grim" | "flameshot" | "spectacle")))
    })
}

#[cfg(test)]
mod always_bound_tests {
    #[test]
    fn only_screenshots_get_through() {
        assert!(super::always_bound("spawn monolith screenshot"));
        assert!(super::always_bound("spawn /home/x/.local/bin/monolith screenshot --full --edit"));
        assert!(super::always_bound("spawn grim -o DP-1 shot.png"));
        assert!(!super::always_bound("spawn monolith launcher"));
        assert!(!super::always_bound("close"));
        assert!(!super::always_bound("spawn kitty"));
    }
}

pub fn win_id(w: &WindowElement) -> u64 {
    w.user_data().insert_if_missing(|| WinId(NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    w.user_data().get::<WinId>().unwrap().0
}

/// a window gliding to its new place
#[derive(Debug, Clone, Copy)]
pub struct Anim {
    from: Point<f64, Logical>,
    to: Point<i32, Logical>,
    start: Instant,
    /// the speed it set off with (a glide sent somewhere else on its way keeps going: no jerk),
    /// in parts of the whole way a second
    v0: f64,
    /// how long it takes (ms): a glide's, or a workspace switch's
    ms: f64,
}

/// a critically damped spring (as niri's): from 0 to 1, setting off at speed v0 (parts a second),
/// slowing all the way to rest, never past it. Settled (1.0) after `ms`
fn spring(t: f64, ms: f64, v0: f64) -> (f64, f64) {
    let w = 10.0 / (ms / 1000.0).max(0.001);
    if t * w >= 10.0 {
        return (1.0, 0.0);
    }
    let e = (-w * t).exp();
    let x = 1.0 - (1.0 + w * t) * e + v0 * t * e;
    let v = w * w * t * e + v0 * e * (1.0 - w * t);
    (x, v)
}

/// a window's size changing: drawn from the old size to the new one (its new picture stretched)
#[derive(Debug, Clone, Copy)]
pub struct SizeAnim {
    from: Size<f64, Logical>,
    to: Size<i32, Logical>,
    start: Instant,
    /// started before the window had its new size (fullscreen, maximise): its old picture
    /// stretched on the way meanwhile, so the key shows at once, not when the app gets there
    ahead: bool,
}

/// what each family of the IPC's picture was when it was last sent
#[derive(Debug, Default)]
pub struct Sent {
    pub families: HashMap<&'static str, String>,
}

#[derive(Debug)]
pub struct Wm {
    pub mode: Mode,
    pub screens: Vec<Screen>,
    pub windows: HashMap<u64, WindowElement>,
    /// the order windows were raised in (last: in front), for Drift and floating ones
    pub stack: Vec<u64>,
    pub anims: HashMap<u64, Anim>,
    /// windows opening: since when (None: not drawn yet, it starts with its first picture)
    pub opening: HashMap<u64, Option<Instant>>,
    /// X11 windows just mapped, and when: one whose hints say "dialog" only after it showed
    /// (GTK sets its fixed size then) still floats if they come within a moment
    pub x11_new: HashMap<u64, Instant>,
    /// windows changing size: from what to what
    pub sizing: HashMap<u64, SizeAnim>,
    /// each window's size when last seen (a change starts `sizing`)
    pub sizes: HashMap<u64, Size<i32, Logical>>,
    /// windows of the workspace left, sliding away: unmapped when they're there
    pub leaving: std::collections::HashSet<u64>,
    /// a tile dragged with Super and the left button (Tiling): it follows the pointer, at this
    /// offset from it, until let go over another
    pub dragging: Option<(u64, Point<f64, Logical>)>,
    /// a tile being made wider or narrower by hand (Super+right drag): everything follows the
    /// pointer at once, no glides or stretching, till it's let go
    pub growing: bool,
    /// the Canvas view's last step (cam_tick)
    pub cam_at: Instant,
    /// windows sent to another workspace (Super+Shift+number), sliding off its way and fading
    pub sending: std::collections::HashSet<u64>,
    /// the window the pointer was last over: hover focus follows only into another one
    pub hovered: Option<u64>,
    /// the screen the pointer was last seen on: going over to another one makes that the screen
    /// the keys act on
    pub pointer_on: Option<String>,
    /// Alt+Tab going on (Alt still held): the windows most recent first, the one on now, and the
    /// raise order from before it started
    pub cycle: Option<(Vec<u64>, usize, Vec<u64>)>,
    /// windows just switched to: a soft breath in and out, since when
    pub pulse: HashMap<u64, Instant>,
    /// the apps told of the screens (outman.rs)
    pub outman: crate::outman::OutMan,
    /// a Canvas pan's last moments: when and how far
    pub pan_track: std::collections::VecDeque<(Instant, Point<f64, Logical>)>,
    /// closed by a key (Super+Q): fading out first, then asked to close (and when it was asked)
    pub closing: HashMap<u64, (Instant, Option<Instant>)>,
    /// windows gone still fading (ghost.rs) till then
    pub ghosts_until: Option<Instant>,
    /// Super and the wheel: how far it's turned since the last step, and when
    pub wheel: (f64, f64, Option<Instant>),
    pub places: HashMap<String, Vec<Place>>,
    pub focused: Option<u64>,
    /// the screen the keys work on (the focused window's, else the pointer's)
    pub screen: usize,
    pub config: Config,
    pub binds: Vec<(Combo, String)>,
    pub look: Look,
    pub active_color: [f32; 4],
    pub inactive_color: [f32; 4],
    pub anim_ms: u64,
    /// each kind's own time (ms; 0: that one off): a window opening, closing (its picture
    /// fading), and the windows sliding at a workspace switch. Gliding and resizing: anim_ms
    pub open_ms: u64,
    pub close_ms: u64,
    pub ws_ms: u64,
    pub ipc: crate::ipc::Ipc,
    pub ipc_dirty: bool,
    pub ipc_at: Instant,
    /// the last mode said on screen, and when (a notification each switch)
    pub autostarted: bool,
    /// the session's names told to the bus and systemd (and, on systemd, the portals left from
    /// before stopped): set by share_env's thread. What starts with Bedrock waits for it
    pub env_told: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// when Bedrock started (what starts with it waits for XWayland, at most a few seconds)
    pub born: Instant,
    /// the screens as they were last placed for (names, sizes, usable parts)
    pub screens_sig: u64,
    /// windows' corners now (px): the config's, or Monolith's Roundness (looked at each second)
    pub corner: f64,
    pub corner_at: Instant,
    /// Monolith's Desktop mode (desk.rs)
    pub desk: crate::desk::Desk,
    /// what a tap of Super does (Monolith's: its launcher), as Umbriel and KDE
    pub super_tap: Option<String>,
}

impl Wm {
    pub fn new() -> Wm {
        let config = config::load();
        let mut wm = Wm {
            mode: Mode::Tiling,
            screens: Vec::new(),
            windows: HashMap::new(),
            stack: Vec::new(),
            anims: HashMap::new(),
            opening: HashMap::new(),
            x11_new: HashMap::new(),
            sizing: HashMap::new(),
            sizes: HashMap::new(),
            leaving: Default::default(),
            dragging: None,
            growing: false,
            cam_at: Instant::now(),
            sending: Default::default(),
            hovered: None,
            pointer_on: None,
            cycle: None,
            pulse: HashMap::new(),
            outman: Default::default(),
            pan_track: Default::default(),
            closing: HashMap::new(),
            ghosts_until: None,
            wheel: (0.0, 0.0, None),
            places: HashMap::new(),
            focused: None,
            screen: 0,
            config: Config::default(),
            binds: Vec::new(),
            look: Look { gap_in: 6, gap_out: 10, border: 2 },
            active_color: [0.54, 0.71, 0.98, 1.0],
            inactive_color: [0.27, 0.28, 0.35, 1.0],
            anim_ms: 400,
            open_ms: 400,
            close_ms: 240,
            ws_ms: 400,
            ipc: crate::ipc::Ipc::default(),
            ipc_dirty: true,
            ipc_at: Instant::now(),
            autostarted: false,
            env_told: None,
            born: Instant::now(),
            screens_sig: 0,
            corner: 10.0,
            corner_at: Instant::now(),
            desk: Default::default(),
            super_tap: None,
        };
        wm.apply_config(config);
        if let Some(m) = std::env::var("BEDROCK_MODE").ok().and_then(|m| Mode::parse(&m)) {
            wm.mode = m;
        }
        wm
    }

    pub fn apply_config(&mut self, c: Config) {
        // (the mode last picked (Super+Alt+P, `bedrock msg mode`), kept for the next login; the
        // config's mode when it was changed in the file since)
        let conf = c.general.mode.as_deref().and_then(Mode::parse);
        match (conf, saved_mode()) {
            (Some(m), Some((sm, sc))) if sc == m.name() => self.mode = sm,
            (None, Some((sm, sc))) if sc == "-" => self.mode = sm,
            (Some(m), _) => self.mode = m,
            _ => {}
        }
        self.look = Look { gap_in: c.look.gap_in.max(0), gap_out: c.look.gap_out.max(0), border: c.look.border.clamp(0, 20) };
        self.active_color = config::color(&c.look.border_active, [0.54, 0.71, 0.98, 1.0]);
        self.inactive_color = config::color(&c.look.border_inactive, [0.27, 0.28, 0.35, 1.0]);
        // (Settings → Animations: animations.toml, over [look] animation_ms; each kind its own)
        let a = &c.animations;
        let base = c.look.animation_ms.min(2000);
        let pick = |x: Option<u64>, d: u64| if a.off { 0 } else { x.unwrap_or(d).min(3000) };
        self.anim_ms = pick(a.move_ms, base);
        self.open_ms = pick(a.open_ms, base);
        self.close_ms = pick(a.close_ms, base * 6 / 10);
        self.ws_ms = pick(a.workspace_ms, base);
        self.corner = c.look.corner_radius.fixed().or_else(config::monolith_corners).unwrap_or(10.0);
        self.binds = config::binds(&c);
        self.super_tap = config::super_tap(&c);
        self.config = c;
    }

    /// which screen and workspace a window is on, and its place in the list there
    pub fn find(&self, id: u64) -> Option<(usize, usize, usize)> {
        for (s, sc) in self.screens.iter().enumerate() {
            for (k, ws) in sc.wss.iter().enumerate() {
                if let Some(i) = ws.wins.iter().position(|w| w.id == id) {
                    return Some((s, k, i));
                }
            }
        }
        None
    }

    pub fn win(&self, id: u64) -> Option<&Win> {
        let (s, k, i) = self.find(id)?;
        Some(&self.screens[s].wss[k].wins[i])
    }

    pub fn win_mut(&mut self, id: u64) -> Option<&mut Win> {
        let (s, k, i) = self.find(id)?;
        Some(&mut self.screens[s].wss[k].wins[i])
    }

    /// the window's screen position right now (gliding: where it is on its way)
    fn shown_at(&self, id: u64, now: Point<i32, Logical>) -> Point<f64, Logical> {
        match self.anims.get(&id) {
            Some(a) => {
                let t = self.progress(a);
                a.from + (a.to.to_f64() - a.from).upscale(t)
            }
            None => now.to_f64(),
        }
    }

    fn progress(&self, a: &Anim) -> f64 {
        if a.ms <= 0.0 {
            return 1.0;
        }
        spring(a.start.elapsed().as_secs_f64(), a.ms, a.v0).0
    }

    /// how fast a glide moves now (logical px a second)
    fn velocity(&self, a: &Anim) -> Point<f64, Logical> {
        if a.ms <= 0.0 {
            return (0.0, 0.0).into();
        }
        let v = spring(a.start.elapsed().as_secs_f64(), a.ms, a.v0).1;
        (a.to.to_f64() - a.from).upscale(v)
    }

    pub fn animating(&self) -> bool {
        !self.anims.is_empty() || !self.opening.is_empty() || !self.sizing.is_empty() || self.dragging.is_some() || !self.closing.is_empty() || !self.pulse.is_empty() || self.ghosts_until.is_some_and(|t| Instant::now() < t)
            || self.screens.iter().any(|s| s.wss.iter().any(|w| w.view.is_some() || w.zoom_view.is_some() || w.fling.is_some()))
    }

    /// 0 → 1 over the animation time, eased out (quick, then settling)
    fn eased(&self, start: Instant) -> f64 {
        Self::eased_ms(start, self.anim_ms)
    }

    /// the same over `ms` (a window opening: its own time)
    fn eased_ms(start: Instant, ms: u64) -> f64 {
        if ms == 0 {
            return 1.0;
        }
        spring(start.elapsed().as_secs_f64(), ms as f64, 0.0).0
    }

    /// a size change's size right now
    fn size_now(&self, a: &SizeAnim) -> Size<f64, Logical> {
        let t = self.eased(a.start);
        let to = a.to.to_f64();
        (a.from.w + (to.w - a.from.w) * t, a.from.h + (to.h - a.from.h) * t).into()
    }
}

impl Default for Wm {
    fn default() -> Self {
        Wm::new()
    }
}

/// the usable part of a screen (without the bar's and dock's room) and the whole of it, on the
/// global layout
pub fn areas(space: &smithay::desktop::Space<WindowElement>, o: &Output) -> Option<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)> {
    let geo = space.output_geometry(o)?;
    let zone = layer_map_for_output(o).non_exclusive_zone();
    let area = if zone.size.w > 0 && zone.size.h > 0 { Rectangle::new(geo.loc + zone.loc, zone.size) } else { geo };
    Some((area, geo))
}

impl<BackendData: Backend> AnvilState<BackendData> {
    /// the screens laid out: each where it was set to be, the rest to the right
    pub fn fixup_screens(&mut self) {
        let set: std::collections::BTreeMap<String, (i32, i32)> = self.wm.config.output.iter().filter_map(|(n, c)| c.position.map(|[x, y]| (n.clone(), (x, y)))).collect();
        crate::shell::fixup_positions_with(&mut self.space, &set);
    }

    pub(crate) fn outputs(&self) -> Vec<Output> {
        self.space.outputs().cloned().collect()
    }

    /// a screen of the layout's for every output there is (and the windows of one that went, to
    /// the first)
    fn sync_screens(&mut self) {
        let outs = self.outputs();
        for o in &outs {
            if !self.wm.screens.iter().any(|s| s.name == o.name()) {
                self.wm.screens.push(Screen::new(&o.name()));
            }
        }
        if outs.is_empty() {
            return;
        }
        let gone: Vec<usize> = (0..self.wm.screens.len()).filter(|i| !outs.iter().any(|o| o.name() == self.wm.screens[*i].name)).collect();
        for i in gone.into_iter().rev() {
            let sc = self.wm.screens.remove(i);
            let first = outs[0].name();
            if let Some(t) = self.wm.screens.iter_mut().find(|s| s.name == first) {
                for (k, ws) in sc.wss.into_iter().enumerate() {
                    t.wss[k].wins.extend(ws.wins);
                }
            }
        }
        self.wm.screen = self.wm.screen.min(self.wm.screens.len().saturating_sub(1));
    }

    /// the pointer put in the middle of the main screen (Settings → Displays → Main monitor; none
    /// picked: the biggest). At the start, as each screen comes on, until the mouse is moved: the
    /// screens come on in no set order, and the pointer started at the layout's 0,0 (on no screen
    /// here) went to whichever was nearest when it first moved
    pub fn place_pointer_on_main(&mut self, force: bool) {
        if (!force && self.extras.pointer_moved) || self.is_locked() {
            return;
        }
        let want = crate::config::main_screen(&self.wm.config);
        let outs: Vec<(String, smithay::utils::Rectangle<i32, smithay::utils::Logical>)> = self.space.outputs().filter_map(|o| Some((o.name(), self.space.output_geometry(o)?))).collect();
        let pick = outs.iter().find(|(n, _)| want.as_deref() == Some(n.as_str())).or_else(|| {
            outs.iter().max_by(|a, b| (a.1.size.w as i64 * a.1.size.h as i64).cmp(&(b.1.size.w as i64 * b.1.size.h as i64)).then_with(|| b.0.cmp(&a.0)))
        });
        let Some((name, g)) = pick.cloned() else { return };
        tracing::info!("pointer on the main screen {name}{}", if want.as_deref() == Some(name.as_str()) { "" } else { " (the biggest: none picked, or the picked one isn't on)" });
        let at: smithay::utils::Point<f64, smithay::utils::Logical> = (g.loc.x as f64 + g.size.w as f64 / 2.0, g.loc.y as f64 + g.size.h as f64 / 2.0).into();
        let pointer = self.pointer.clone();
        let under = self.surface_under(at);
        pointer.motion(self, under, &smithay::input::pointer::MotionEvent { location: at, serial: smithay::utils::SERIAL_COUNTER.next_serial(), time: self.clock.now().as_millis() });
        pointer.frame(self);
        self.sync_screens();
        if let Some(i) = self.wm.screens.iter().position(|s| s.name == name) {
            self.wm.screen = i;
        }
        self.wm_hover();
    }

    fn screen_under_pointer(&self) -> usize {
        let at = self.pointer.current_location();
        self.space
            .output_under(at)
            .next()
            .and_then(|o| self.wm.screens.iter().position(|s| s.name == o.name()))
            .unwrap_or(self.wm.screen)
    }

    /// a new window: on the screen the pointer is on, beside the focused one, focused
    pub fn wm_add(&mut self, w: WindowElement) {
        self.sync_screens();
        let id = win_id(&w);
        if self.wm.windows.contains_key(&id) {
            return;
        }
        self.wm.windows.insert(id, w.clone());
        if self.wm.screens.is_empty() {
            self.wm.screens.push(Screen::new("pending"));
        }
        let s = self.screen_under_pointer().min(self.wm.screens.len() - 1);
        self.wm.screen = s;
        // (Tiling, Hyprland's way: it splits the tile under the pointer, on the pointer's side of
        // it; no tile there: the focused one)
        let p = self.pointer.current_location();
        let under = self
            .space
            .element_under(p)
            .map(|(e, _)| (win_id(e), self.space.element_bbox(e)))
            .and_then(|(i, b)| b.map(|b| (i, b)))
            .filter(|(i, _)| self.wm.screens[s].ws().get(*i).is_some_and(|x| !x.floating && !x.minimized));
        let split_at = under.map(|(i, b)| {
            let c = b.loc.to_f64() + b.size.to_f64().downscale(2.0).to_point();
            (i, if b.size.w > b.size.h { p.x < c.x } else { p.y < c.y })
        });
        let prev_focus = self.wm.screens[s].ws().focus;
        let ws = self.wm.screens[s].ws_mut();
        ws.split_at = split_at.or(prev_focus.map(|f| (f, false)));
        let at = ws.focus.and_then(|f| ws.wins.iter().position(|x| x.id == f)).map_or(ws.wins.len(), |i| i + 1);
        let mut win = Win::new(id);
        // (Hyprland's own default: dialogs and fixed-size windows float)
        win.floating = is_dialog(&w);
        // (an X11 window says its size before it shows: a floating one keeps it)
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() {
            self.wm.x11_new.retain(|_, t| t.elapsed() < Duration::from_secs(3));
            self.wm.x11_new.insert(id, Instant::now());
            let g = x.geometry().size;
            if g.w > 1 && g.h > 1 {
                win.natural = g;
            }
        }
        if self.wm.desk.on {
            crate::desk::desk_new(&mut win);
        }
        // (an X11 window that asked for fullscreen before it showed (games do): fullscreen here too)
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() { if x.is_fullscreen() { win.fullscreen = true; } }
        ws.wins.insert(at, win);
        ws.focus = Some(id);
        self.wm.stack.push(id);
        if self.wm.open_ms > 0 {
            self.wm.opening.insert(id, None);
        }
        // (the size it will get, before its first picture: the right size from the start)
        if let Some(t) = w.0.toplevel() {
            t.with_pending_state(|st| {
                st.decoration_mode = Some(smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode::ServerSide);
            });
        }
        self.relayout();
        self.wm_focus(Some(id));
    }

    /// an X11 window's hints changed: one that turns out to be a dialog (a fixed size, a dialog's
    /// type, a parent) within a moment of showing floats at its own size, as if it had said so
    /// before it showed. GTK says its fixed size only then, so its dialogs were tiled
    #[cfg(feature = "xwayland")]
    pub fn wm_x11_hints(&mut self, x: &smithay::xwayland::X11Surface) {
        let Some(w) = self.wm.windows.values().find(|w| w.0.x11_surface() == Some(x)).cloned() else { return };
        let id = win_id(&w);
        if !self.wm.x11_new.get(&id).is_some_and(|t| t.elapsed() < Duration::from_secs(2)) || !is_dialog(&w) {
            return;
        }
        let g = x.geometry().size;
        let size = x.min_size().filter(|m| m.w > 1 && m.h > 1).unwrap_or(g);
        let Some(win) = self.wm.win_mut(id) else { return };
        if win.floating {
            return;
        }
        win.floating = true;
        win.float_rect = None;
        if size.w > 1 && size.h > 1 {
            win.natural = size;
        }
        tracing::info!("x11: {} floats (a dialog by its hints), {}x{}", x.class(), size.w, size.h);
        self.relayout();
    }

    /// a window gone (closed, or an X11 one unmapped)
    pub fn wm_remove(&mut self, w: &WindowElement) {
        let id = win_id(w);
        // (its last picture fades where it was, at the zoom it was shown at: ghost.rs)
        let zoom = self.window_zoom(w);
        if self.wm.close_ms > 0 {
            let pic = w.decoration_state().last.take();
            if let (Some(at), Some(pic)) = (self.space.element_location(w), pic) {
                let home = w.home();
                let output = self.space.outputs().find(|o| home.as_deref() == Some(o.name().as_str())).cloned();
                if let Some(o) = output {
                    let ms = self.wm.close_ms as f64;
                    crate::ghost::on(&o).0.borrow_mut().push(crate::ghost::Ghost {
                        at,
                        size: SpaceElement::geometry(w).size,
                        start: Instant::now(),
                        ms,
                        zoom,
                        pic,
                        ids: Vec::new(),
                        commit: Default::default(),
                    });
                    self.wm.ghosts_until = Some(Instant::now() + Duration::from_millis(ms as u64 + 50));
                }
            }
        }
        w.decoration_state().last = None;
        self.wm.windows.remove(&id);
        self.wm.anims.remove(&id);
        self.wm.opening.remove(&id);
        self.wm.x11_new.remove(&id);
        self.wm.sizing.remove(&id);
        self.wm.sizes.remove(&id);
        self.wm.leaving.remove(&id);
        self.wm.closing.remove(&id);
        self.wm.stack.retain(|x| *x != id);
        let mut next = None;
        if let Some((s, k, i)) = self.wm.find(id) {
            let here = s == self.wm.screen && k == self.wm.screens[s].active;
            let ws = &mut self.wm.screens[s].wss[k];
            ws.wins.remove(i);
            if ws.focus == Some(id) {
                // (the one beside it, as Umbriel and Hyprland do: the left one, else the right)
                let shown: Vec<u64> = ws.wins.iter().filter(|w| !w.minimized).map(|w| w.id).collect();
                ws.focus = (i > 0).then(|| ws.wins.get(i - 1).map(|w| w.id)).flatten().or_else(|| shown.first().copied());
                if here {
                    next = ws.focus;
                }
            }
        }
        self.space.unmap_elem(w);
        self.relayout();
        if self.wm.focused == Some(id) || self.wm.focused.is_none() {
            self.wm.focused = None;
            self.wm_focus(next);
        }
    }

    /// windows closed without saying (a client gone): out of the layout
    fn prune(&mut self) {
        let dead: Vec<WindowElement> = self.wm.windows.values().filter(|w| !w.alive()).cloned().collect();
        for w in dead {
            self.wm_remove(&w);
        }
    }

    /// everything placed where the mode has it, now
    pub fn relayout(&mut self) {
        self.sync_screens();
        let mode = self.wm.mode;
        let desk = self.wm.desk.on;
        // (Desktop mode: maximised fills the free part of the screen, no gaps)
        let look = if desk { Look { gap_out: 0, ..self.wm.look } } else { self.wm.look };
        let mut shown: Vec<u64> = Vec::new();
        for o in self.outputs() {
            let Some((area, full)) = areas(&self.space, &o) else { continue };
            let Some(s) = self.wm.screens.iter().position(|x| x.name == o.name()) else { continue };
            let mut places = layout::arrange(self.wm.screens[s].ws_mut(), mode, area, full, look);
            // (in front last: tiles, then by when they were raised, then floating and fullscreen ones)
            let stack = self.wm.stack.clone();
            places.sort_by_key(|p| (p.above, stack.iter().position(|x| *x == p.id).unwrap_or(0)));
            let mut full_win = None;
            for p in &places {
                let Some(w) = self.wm.windows.get(&p.id).cloned() else { continue };
                // (a column wholly off the screen: not mapped, it would show on the next screen)
                if mode == Mode::Tiling && !p.above && !p.rect.overlaps(full) {
                    continue;
                }
                let fullscreen = self.wm.win(p.id).is_some_and(|x| x.fullscreen);
                if fullscreen {
                    full_win = Some(w.clone());
                }
                let maxed = self.wm.win(p.id).is_some_and(|x| x.maxed.is_some());
                // (Desktop mode's title bar: on a floating window that takes Bedrock's decorations)
                let bar = desk && self.wm.desk.titlebars && !fullscreen && !p.tiled && crate::desk::wants_bar(&w);
                {
                    let mut st = w.decoration_state();
                    st.is_ssd = bar;
                    if bar {
                        st.header_bar.title = window_names(&w).0;
                        st.header_bar.active = self.wm.focused == Some(p.id);
                        st.header_bar.maxed = maxed;
                        st.header_bar.snapped = self.wm.win(p.id).is_some_and(|x| x.desk_snapped.is_some());
                    }
                }
                self.configure_window(&w, p, fullscreen);
                let color = if self.wm.focused == Some(p.id) { self.wm.active_color } else { self.wm.inactive_color };
                let flat = fullscreen || (desk && maxed);
                w.set_border(if flat { 0 } else { self.wm.look.border }, color);
                w.set_radius(if flat { 0.0 } else { self.wm.corner });
                w.set_home(&o.name());
                self.wm.leaving.remove(&p.id);
                // (the window's own corner there: the space's places are of windows' own boxes, the
                // shadow's margin round them is the space's to draw. Taken off here as well, it
                // put GTK windows (20 px of shadow) that far up and left once they'd drawn)
                let target = p.rect.loc;
                self.place(&w, p.id, target);
                shown.push(p.id);
            }
            // (a fullscreen window is drawn alone: the output knows which)
            o.user_data().insert_if_missing(FullscreenSurface::default);
            let fs = o.user_data().get::<FullscreenSurface>().unwrap();
            match full_win {
                Some(w) => fs.set(w),
                None => {
                    fs.clear();
                }
            }
            self.wm.places.insert(o.name(), places);
        }
        for w in self.space.elements().cloned().collect::<Vec<_>>() {
            let id = win_id(&w);
            // (X11's menus and tooltips aren't the layout's: left where they are)
            // (a window of the workspace left still sliding away: left to its slide)
            if !shown.contains(&id) && self.wm.windows.contains_key(&id) && !self.wm.leaving.contains(&id) {
                self.space.unmap_elem(&w);
                self.wm.anims.remove(&id);
            }
        }
        self.wm.ipc_dirty = true;
    }

    /// the size and states the layout gives a window, told to it (only when they changed)
    fn configure_window(&mut self, w: &WindowElement, p: &Place, fullscreen: bool) {
        use xdg_toplevel::State;
        // (the place is the whole box, its title bar too: the window's own part is under it)
        let bar = crate::desk::bar_h(w);
        let maxed = self.wm.win(win_id(w)).is_some_and(|x| x.maxed.is_some());
        let p = &Place { rect: Rectangle::new((p.rect.loc.x, p.rect.loc.y + bar).into(), (p.rect.size.w, (p.rect.size.h - bar).max(1)).into()), ..p.clone() };
        if let Some(t) = w.0.toplevel() {
            let changed = t.with_pending_state(|st| {
                let before = (st.size, st.states.contains(State::TiledLeft), st.states.contains(State::Fullscreen), st.states.contains(State::Maximized));
                // (maximised on the desktop: told so (its own maximise button shows "back"))
                if maxed && !p.tiled {
                    st.states.set(State::Maximized);
                } else {
                    st.states.unset(State::Maximized);
                }
                if p.sized {
                    st.size = Some(p.rect.size);
                }
                for s in [State::TiledLeft, State::TiledRight, State::TiledTop, State::TiledBottom] {
                    if p.tiled {
                        st.states.set(s);
                    } else {
                        st.states.unset(s);
                    }
                }
                if fullscreen {
                    st.states.set(State::Fullscreen);
                } else {
                    st.states.unset(State::Fullscreen);
                }
                before != (st.size, st.states.contains(State::TiledLeft), st.states.contains(State::Fullscreen), st.states.contains(State::Maximized))
            });
            if changed && t.is_initial_configure_sent() {
                t.send_pending_configure();
            }
        }
        #[cfg(feature = "xwayland")]
        if let Some(x) = w.0.x11_surface() {
            let size = if p.sized { p.rect.size } else { x.geometry().size };
            let want = Rectangle::new(p.rect.loc, size);
            let flip = x.is_fullscreen() != fullscreen;
            if flip { let _ = x.set_fullscreen(fullscreen); }
            // (told only when its box changes: it was told again at every relayout (a focus change,
            // the bar's room as the pointer went over it), and X11 games and Wine take each for a
            // resize, so a fullscreen game "resized randomly" as the pointer moved over the bar)
            if flip || x.geometry() != want { let _ = x.configure(want); }
        }
    }

    /// a window to its place: gliding there from where it is, if it was already on the screen
    fn place(&mut self, w: &WindowElement, id: u64, target: Point<i32, Logical>) {
        // (the one dragged by hand stays under the pointer)
        if self.wm.dragging.is_some_and(|(d, _)| d == id) {
            return;
        }
        // (resized by hand: straight there, following the pointer)
        if self.wm.growing {
            self.wm.anims.remove(&id);
            self.wm.sizing.remove(&id);
            self.space.map_element(w.clone(), target, false);
            return;
        }
        match self.space.element_location(w) {
            // (already sliding there by another animation (a workspace switch, its own speed):
            // left to it. With window moving off, it was put straight in place at the next
            // relayout, and the new workspace was there at once while the old one slid away)
            Some(now) if self.wm.anim_ms == 0 && self.wm.anims.get(&id).is_some_and(|a| a.to == target) => {
                let at = self.wm.shown_at(id, now);
                self.space.map_element(w.clone(), at.to_i32_round(), false);
            }
            Some(now) if self.wm.anim_ms > 0 && (now != target || self.wm.anims.get(&id).is_some_and(|a| a.to != target)) => {
                let from = self.wm.shown_at(id, now);
                if self.wm.anims.get(&id).is_none_or(|a| a.to != target) {
                    // (sent somewhere else on its way: its speed kept, along the new way)
                    let v0 = match self.wm.anims.get(&id) {
                        Some(a) => {
                            let v = self.wm.velocity(a);
                            let d = target.to_f64() - from;
                            let dd = d.x * d.x + d.y * d.y;
                            // (not faster than the spring's own pace: else it would overshoot its place)
                            let most = 0.9 * 10.0 / (self.wm.anim_ms as f64 / 1000.0).max(0.001);
                            if dd > 1.0 { ((v.x * d.x + v.y * d.y) / dd).clamp(0.0, most) } else { 0.0 }
                        }
                        None => 0.0,
                    };
                    self.wm.anims.insert(id, Anim { from, to: target, start: Instant::now(), v0, ms: self.wm.anim_ms as f64 });
                }
                self.space.map_element(w.clone(), from.to_i32_round(), false);
            }
            _ => {
                self.wm.anims.remove(&id);
                self.space.map_element(w.clone(), target, false);
            }
        }
    }

    /// each frame: the gliding windows a step further; and the IPC's picture sent when it
    /// changed. Whether something still moves (another frame wanted)
    pub fn wm_tick(&mut self) -> bool {
        // (the screens or their usable parts changed (one added, a bar's room): all placed anew)
        // (a hash of each screen's name, place and usable part: it was a string formatted anew on
        // every pass of the loop, a thousand and more a second with video playing)
        let sig: u64 = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for o in self.space.outputs() {
                o.name().hash(&mut h);
                self.space.output_geometry(o).map(|g| (g.loc.x, g.loc.y, g.size.w, g.size.h)).hash(&mut h);
                let z = layer_map_for_output(o).non_exclusive_zone();
                (z.loc.x, z.loc.y, z.size.w, z.size.h).hash(&mut h);
            }
            h.finish()
        };
        if sig != self.wm.screens_sig {
            self.wm.screens_sig = sig;
            self.relayout();
        }
        // (corners as Monolith's Roundness: a change in its Settings shows within a second)
        if self.wm.corner_at.elapsed().as_millis() >= 1000 {
            self.wm.corner_at = Instant::now();
            if self.wm.config.look.corner_radius.fixed().is_none() {
                let now = config::monolith_corners().unwrap_or(10.0);
                if (now - self.wm.corner).abs() > 0.01 {
                    self.wm.corner = now;
                    self.relayout();
                }
            }
        }
        self.desk_poll();
        self.maybe_autostart();
        self.prune();
        self.layer_keys_back();
        if !self.wm.anims.is_empty() {
            let ids: Vec<u64> = self.wm.anims.keys().copied().collect();
            for id in ids {
                let Some(a) = self.wm.anims.get(&id).copied() else { continue };
                let Some(w) = self.wm.windows.get(&id).cloned() else {
                    self.wm.anims.remove(&id);
                    continue;
                };
                let done = self.wm.progress(&a) >= 1.0;
                if done && self.wm.leaving.remove(&id) {
                    // (slid off with its workspace: gone from the screen now)
                    self.wm.anims.remove(&id);
                    self.space.unmap_elem(&w);
                    continue;
                }
                let at = if done { a.to } else { self.wm.shown_at(id, a.to).to_i32_round() };
                self.space.map_element(w, at, false);
                if done {
                    self.wm.anims.remove(&id);
                }
            }
            // (the stacking order as it was: mapping raised each)
            self.restack();
        }
        self.cam_tick();
        self.window_fx();
        self.lock_tick();
        self.focus_heal();
        if self.wm.ipc_dirty && self.wm.ipc_at.elapsed() >= Duration::from_millis(30) {
            self.wm.ipc_dirty = false;
            self.wm.ipc_at = Instant::now();
            self.ipc_broadcast();
        }
        self.wm.animating()
    }

    /// the windows raised in the order they should stand in (tiles under floating ones, the
    /// focused one in front in Drift)
    pub(crate) fn restack(&mut self) {
        let mut order: Vec<(bool, usize, WindowElement)> = Vec::new();
        for w in self.space.elements() {
            let id = win_id(w);
            let above = self.wm.win(id).is_some_and(|x| x.fullscreen || (self.wm.mode != Mode::Drift && x.floating));
            let dragged = self.wm.dragging.is_some_and(|(d, _)| d == id);
            let pos = if dragged { usize::MAX } else { self.wm.stack.iter().position(|x| *x == id).unwrap_or(0) };
            order.push((above || dragged, pos, w.clone()));
        }
        order.sort_by_key(|o| (o.0, o.1));
        for (_, _, w) in order {
            self.space.raise_element(&w, false);
        }
    }

    /// the keys to this window (None: to nothing), raised, its workspace's focused one
    pub fn wm_focus(&mut self, id: Option<u64>) {
        let keyboard = self.seat.get_keyboard().unwrap();
        let serial = SERIAL_COUNTER.next_serial();
        match id.and_then(|i| self.wm.windows.get(&i).cloned()) {
            Some(w) => {
                let id = win_id(&w);
                if let Some(x) = self.wm.win_mut(id) {
                    // (focused: a minimised one comes back, as from a taskbar)
                    x.minimized = false;
                }
                if let Some((s, k, _)) = self.wm.find(id) {
                    self.wm.screen = s;
                    let sc = &mut self.wm.screens[s];
                    sc.wss[k].focus = Some(id);
                    if sc.active != k {
                        sc.active = k;
                    }
                }
                self.wm.stack.retain(|x| *x != id);
                self.wm.stack.push(id);
                self.wm.focused = Some(id);
                #[cfg(feature = "xwayland")]
                if let Some(x) = w.0.x11_surface() {
                    if let Some(xwm) = self.xwm.as_mut() {
                        let _ = xwm.raise_window(x);
                    }
                }
                // (locked: the keys stay with the lock screen; the window gets them at unlock)
                if !self.is_locked() {
                    keyboard.set_focus(self, Some(w.clone().into()), serial);
                }
                for e in self.space.elements().cloned().collect::<Vec<_>>() {
                    e.set_activate(win_id(&e) == id);
                    if let Some(t) = e.0.toplevel() {
                        t.send_pending_configure();
                    }
                }
                self.relayout();
                self.restack();
            }
            None => {
                self.wm.focused = None;
                if !self.is_locked() {
                    keyboard.set_focus(self, None, serial);
                }
                self.wm.ipc_dirty = true;
            }
        }
    }

    /// the pointer moved (focus follows the mouse, when set): the window under it gets the keys,
    /// not raised. Not while a button is held or a grab runs, not through a bar or a menu over
    /// it, not while a panel or a menu has the keys; in Tiling only a window wholly on the screen
    /// (one half off would scroll the view under the pointer)
    pub fn wm_hover(&mut self) {
        self.desk_hover();
        if self.is_locked() || self.pointer.is_grabbed() {
            return;
        }
        let at = self.pointer.current_location();
        let Some(o) = self.space.output_under(at).next().cloned() else { return };
        // (a panel or a menu has the keys: they stay with it while the pointer is on its screen;
        // gone over to another screen, the keys go there too, unless a menu holds them all
        // (the launcher open). Before, any panel clicked kept the keys on its screen until a
        // window was clicked: the keys moved the top screen's window with the pointer below)
        let layer_keys = match self.seat.get_keyboard().and_then(|k| k.current_focus()) {
            Some(crate::focus::KeyboardFocusTarget::Window(_)) | None => None,
            Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) => Some(l.cached_state().keyboard_interactivity == smithay::wayland::shell::wlr_layer::KeyboardInteractivity::Exclusive),
            Some(_) => Some(true),
        };
        match layer_keys {
            Some(true) => return,
            Some(false) => {
                self.pointer_crossed(&o);
                return;
            }
            None => self.pointer_crossed(&o),
        }
        // (Desktop mode: a window is picked by clicking it, as on a desktop, never by the pointer
        // passing over it)
        if !self.wm.config.input.focus_follows_mouse || self.wm.desk.on {
            return;
        }
        let Some(og) = self.space.output_geometry(&o) else { return };
        {
            let layers = layer_map_for_output(&o);
            let rel = at - og.loc.to_f64();
            use smithay::wayland::shell::wlr_layer::Layer;
            if crate::input_handler::layer_hit(&layers, rel, &[Layer::Overlay, Layer::Top]).is_some() {
                return;
            }
        }
        let Some((w, _)) = self.window_under(at) else {
            self.wm.hovered = None;
            return;
        };
        let id = win_id(&w);
        // (only on going into another window, as sway and Hyprland: the mouse nudged inside the
        // one it's on doesn't take the focus back from one picked by the keys (Alt+Tab))
        let entered = self.wm.hovered != Some(id);
        self.wm.hovered = Some(id);
        if !entered || self.wm.focused == Some(id) || !self.wm.windows.contains_key(&id) || self.wm.leaving.contains(&id) {
            return;
        }
        if self.wm.mode == Mode::Tiling {
            let Some(g) = self.space.element_geometry(&w) else { return };
            if g.intersection(og) != Some(g) {
                return;
            }
        }
        let stack = self.wm.stack.clone();
        self.wm_focus(Some(id));
        self.wm.stack = stack;
        self.restack();
    }

    /// the pointer went over onto another screen: that one is where the keys act from now on
    /// (workspace keys, moving, closing…), as on sway and niri, and its focused window gets them
    /// (none there: nothing has them). Only on going over: a window focused on another screen by
    /// key (Alt+Tab) keeps the keys when the mouse is nudged where it is
    /// a panel or menu that had the keys and is gone, hidden or no longer takes them: the keys
    /// back to the window (and to the screen the pointer is on)
    pub fn layer_keys_back(&mut self) {
        if self.is_locked() {
            return;
        }
        let Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) = self.seat.get_keyboard().and_then(|k| k.current_focus()) else { return };
        use smithay::utils::IsAlive;
        let mapped = l.alive() && self.space.outputs().any(|o| layer_map_for_output(o).layers().any(|x| x == &l));
        let shown = mapped && smithay::backend::renderer::utils::with_renderer_surface_state(l.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false);
        let takes = mapped && l.cached_state().keyboard_interactivity != smithay::wayland::shell::wlr_layer::KeyboardInteractivity::None;
        if shown && takes {
            return;
        }
        tracing::debug!("a panel that had the keys let them go: back to the window");
        let f = self.wm.focused.filter(|id| self.wm.windows.contains_key(id) && !self.wm.leaving.contains(id));
        let stack = self.wm.stack.clone();
        self.wm_focus(f);
        self.wm.stack = stack;
        self.wm.pointer_on = None;
        let at = self.pointer.current_location();
        let under = self.space.output_under(at).next().cloned();
        if let Some(o) = under {
            self.pointer_crossed(&o);
        }
    }

    fn pointer_crossed(&mut self, o: &Output) {
        let name = o.name();
        if self.wm.pointer_on.as_deref() == Some(name.as_str()) {
            return;
        }
        self.wm.pointer_on = Some(name.clone());
        let Some(s) = self.wm.screens.iter().position(|x| x.name == name) else { return };
        if s == self.wm.screen {
            return;
        }
        tracing::debug!("pointer over to screen {name}: the keys act there now");
        self.wm.screen = s;
        let f = {
            let sc = &self.wm.screens[s];
            sc.wss[sc.active].focus
        }
        .filter(|id| self.wm.windows.contains_key(id) && !self.wm.leaving.contains(id));
        let stack = self.wm.stack.clone();
        self.wm_focus(f);
        self.wm.stack = stack;
        self.wm.screen = s;
        self.restack();
        self.wm.ipc_dirty = true;
    }

    /// each frame: the keys aren't left with something that's gone. A menu that had them closed
    /// (or hid, or no longer wants them), or they're with nothing at all: back to the focused window
    fn focus_heal(&mut self) {
        if self.is_locked() {
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        if keyboard.is_grabbed() {
            return;
        }
        let lost = match keyboard.current_focus() {
            Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) => {
                let shown = smithay::backend::renderer::utils::with_renderer_surface_state(l.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false);
                !l.alive() || !l.can_receive_keyboard_focus() || !shown
            }
            Some(t) => !t.alive(),
            None => self.wm.focused.is_some(),
        };
        if !lost {
            return;
        }
        let f = self.wm.focused.take().filter(|id| self.wm.windows.contains_key(id));
        match f {
            Some(id) => self.wm_focus(Some(id)),
            None => {
                if keyboard.current_focus().is_some() {
                    keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
                }
            }
        }
    }

    /// the keyboard went to this window by itself (clicked): the layout told
    pub fn wm_focused_by_click(&mut self, w: &WindowElement) {
        let id = win_id(w);
        if self.wm.focused != Some(id) && self.wm.windows.contains_key(&id) {
            self.wm_focus(Some(id));
        }
    }

    fn focused_screen_ws(&self) -> (usize, usize) {
        let s = self.wm.screen.min(self.wm.screens.len().saturating_sub(1));
        (s, self.wm.screens.get(s).map_or(0, |x| x.active))
    }

    fn spawn(&self, cmd: &str) {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(cmd);
        if let Some(s) = &self.socket_name {
            c.env("WAYLAND_DISPLAY", s);
        }
        #[cfg(feature = "xwayland")]
        if let Some(d) = self.xdisplay {
            c.env("DISPLAY", format!(":{d}"));
        }
        c.env("XDG_CURRENT_DESKTOP", "Bedrock").env("XDG_SESSION_DESKTOP", "Bedrock");
        if let Some(p) = self.wm.ipc.path.as_ref() {
            c.env("BEDROCK_SOCKET", p);
        }
        c.stdin(std::process::Stdio::null());
        // (on its own: a program started here isn't a child left to wait for)
        unsafe {
            use std::os::unix::process::CommandExt;
            c.pre_exec(|| {
                libc_setsid();
                Ok(())
            });
        }
        match c.spawn() {
            // (waited for on a thread: a program that ends isn't left a zombie of the compositor)
            Ok(mut ch) => {
                std::thread::spawn(move || ch.wait());
            }
            Err(e) => tracing::warn!("couldn't start {cmd:?}: {e}"),
        }
    }

    /// what starts with it, once XWayland is up (called each frame, when XWayland is ready and by
    /// a timer): started before, Monolith and everything it starts (Steam, the portals) had no
    /// DISPLAY ("Unable to open a connection to X"). XWayland not up in 4 s: started without it
    pub fn maybe_autostart(&mut self) {
        #[cfg(feature = "xwayland")]
        let x_ready = self.xdisplay.is_some();
        #[cfg(not(feature = "xwayland"))]
        let x_ready = true;
        if !self.wm.autostarted && self.socket_name.is_some() && (x_ready || self.wm.born.elapsed() > Duration::from_secs(4)) {
            // (the names told first, and waited for (at most 5 s): Monolith and the apps started
            // before then could start a portal that knew the last session, or none)
            let told = match &self.wm.env_told {
                Some(t) => t.clone(),
                None => {
                    let t = self.share_env();
                    self.wm.env_told = Some(t.clone());
                    t
                }
            };
            if told.load(std::sync::atomic::Ordering::SeqCst) || self.wm.born.elapsed() > Duration::from_secs(9) {
                self.wm.autostarted = true;
                self.autostart();
            }
        }
    }

    /// the session's display names in Bedrock's own environment and the session bus's, so
    /// programs it didn't start (D-Bus services: portals, notifications, the secret service) find it
    fn share_env(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        let mut names: Vec<String> = Vec::new();
        if let Some(s) = &self.socket_name {
            std::env::set_var("WAYLAND_DISPLAY", s);
            names.push(format!("WAYLAND_DISPLAY={s}"));
        }
        #[cfg(feature = "xwayland")]
        if let Some(d) = self.xdisplay {
            std::env::set_var("DISPLAY", format!(":{d}"));
            names.push(format!("DISPLAY=:{d}"));
        }
        if let Some(p) = self.wm.ipc.path.as_ref() {
            names.push(format!("BEDROCK_SOCKET={p}"));
        }
        for v in ["XDG_CURRENT_DESKTOP=Bedrock", "XDG_SESSION_DESKTOP=Bedrock", "XDG_SESSION_TYPE=wayland"] {
            names.push(v.to_string());
        }
        for v in ["XCURSOR_THEME", "XCURSOR_SIZE", "ELECTRON_OZONE_PLATFORM_HINT"] {
            if let Ok(x) = std::env::var(v) {
                names.push(format!("{v}={x}"));
            }
        }
        let systemd = BackendData::OWN_SESSION && std::path::Path::new("/run/systemd/system").exists();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = done.clone();
        // (on a thread: the compositor never waits on the bus or systemd)
        std::thread::spawn(move || {
            let mut c = std::process::Command::new("dbus-update-activation-environment");
            // (systemd: its user manager told too. The portals are its services there, started
            // with its environment, not the bus's: without this they knew no Wayland display and
            // no Bedrock, and screen sharing found no screens (seen on Arch))
            if systemd {
                c.arg("--systemd");
            }
            c.args(&names).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
            let told = match c.spawn() {
                Ok(ch) => wait_for(ch, Duration::from_secs(3)),
                Err(e) => { tracing::warn!("dbus-update-activation-environment: {e}"); false }
            };
            // (systemd: the portals are services of the user manager, which lives on from before
            // this login (an earlier session's, KDE's, or started at boot before Bedrock told it
            // anything). Stopped now, before Monolith or any app has started: each is started
            // again, fresh and with this session's names, the first time it's asked for. They
            // were restarted a second into the session before, and a screen share started then
            // (by an app starting with the session, or the first one after boot) kept its first
            // picture: the portal sending it had been stopped under it)
            if systemd {
                let mut c = std::process::Command::new("systemctl");
                c.args(["--user", "stop", "xdg-desktop-portal.service", "xdg-desktop-portal-*.service"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let fresh = match c.spawn() {
                    Ok(ch) => wait_for(ch, Duration::from_secs(4)),
                    Err(e) => { tracing::warn!("systemctl: {e}"); false }
                };
                // (both done: what Bedrock starts is told so (autostart). Not done, or not in
                // time: `monolith start --login` hands the names over and restarts the portals
                // itself, as before. The flag was set up front, and with the helper missing or
                // failing nothing told the portals the session's display)
                if told && fresh {
                    PORTALS_FRESH.store(true, std::sync::atomic::Ordering::SeqCst);
                    tracing::info!("session names given to systemd; screen-sharing portals made fresh");
                } else {
                    tracing::warn!("session names or portals not done in time: Monolith does them itself");
                }
            }
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        done
    }

    fn autostart(&mut self) {
        if PORTALS_FRESH.load(std::sync::atomic::Ordering::SeqCst) {
            std::env::set_var("BEDROCK_PORTALS_FRESH", "1");
        }
        let list = self.wm.config.general.autostart.clone().unwrap_or_else(|| {
            // (nothing set: Monolith's shell, when it's there, and its keys made for Bedrock first)
            let on_path = std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).any(|d| d.join("monolith").is_file()))
                .unwrap_or(false);
            if on_path { vec!["monolith start --login".into()] } else { Vec::new() }
        });
        for cmd in list {
            self.spawn(&cmd);
        }
    }

    /// a message on screen (the shell's notifications: Monolith shows them)
    fn say(&self, title: &str, body: &str) {
        self.spawn(&format!("notify-send -a Bedrock -t 1500 -h string:x-canonical-private-synchronous:bedrock-mode {} {}", sh_quote(title), sh_quote(body)));
    }

    pub fn set_mode(&mut self, m: Mode) {
        if self.wm.desk.on {
            // (Desktop mode places the windows: the mode comes back when it's off)
            self.wm.desk.was_mode = Some(m);
            self.say("Desktop mode is on", &format!("{} comes when Desktop mode is off (Settings → Desktop)", m.title()));
            return;
        }
        // (maximised ones let go: each mode places its windows its own way)
        for sc in &mut self.wm.screens { for ws in &mut sc.wss { for w in &mut ws.wins { if w.maxed.take().is_some() { w.want_size = true; } } } }
        if self.wm.mode == m {
            return;
        }
        // (into Drift: every window stays on the canvas where it is on the screen now)
        if m == Mode::Drift {
            for o in self.outputs() {
                let Some((area, _)) = areas(&self.space, &o) else { continue };
                let Some(s) = self.wm.screens.iter().position(|x| x.name == o.name()) else { continue };
                let places = self.wm.places.get(&o.name()).cloned().unwrap_or_default();
                let ws = self.wm.screens[s].ws_mut();
                let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
                for p in places {
                    if let Some(w) = ws.get_mut(p.id) {
                        if !w.fullscreen {
                            w.canvas = Some(Rectangle::new(
                                (((p.rect.loc.x - area.loc.x) as f64 / z + cam.x) as i32, ((p.rect.loc.y - area.loc.y) as f64 / z + cam.y) as i32).into(),
                                p.rect.size,
                            ));
                        }
                    }
                }
                // (and the other workspaces: their windows where the tiles would have them)
                for k in 0..self.wm.screens[s].wss.len() {
                    if k == self.wm.screens[s].active {
                        continue;
                    }
                    let ws = &mut self.wm.screens[s].wss[k];
                    let ps = layout::arrange(ws, self.wm.mode, area, area, self.wm.look);
                    let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
                    for p in ps {
                        if let Some(w) = ws.get_mut(p.id) {
                            w.canvas = Some(Rectangle::new((((p.rect.loc.x - area.loc.x) as f64 / z + cam.x) as i32, ((p.rect.loc.y - area.loc.y) as f64 / z + cam.y) as i32).into(), p.rect.size));
                        }
                    }
                }
            }
        }
        // (out of Drift: the size each had there is the one it floats at in Hyprland mode)
        if self.wm.mode == Mode::Drift {
            for sc in &mut self.wm.screens {
                for ws in &mut sc.wss {
                    for w in &mut ws.wins {
                        if let Some(c) = w.canvas {
                            w.natural = c.size;
                        }
                    }
                }
            }
        }
        // (a zoomed canvas back to its own size: the other modes draw windows as they are)
        for sc in &mut self.wm.screens {
            for ws in &mut sc.wss {
                ws.zoom = 1.0;
                ws.zoom_view = None;
                ws.zoom_anchor = None;
                ws.fling = None;
            }
        }
        self.wm.mode = m;
        tracing::info!("mode: {}", m.name());
        save_mode(m, self.wm.config.general.mode.as_deref().and_then(Mode::parse));
        self.say(&format!("{} mode", m.title()), match m {
            Mode::Tiling => "The first window fills the screen; the next ones open beside it",
            Mode::Hypr => "Each new window splits the one under the pointer; Super+V floats a window",
            Mode::Drift => "Windows stay where you put them; Super+Ctrl+arrows move the view",
        });
        self.relayout();
        self.wm.ipc.send_event("mode", json!({ "mode": m.name() }));
    }

    /// one of Bedrock's actions, as a key or the IPC's "action" names it. Whether it was known
    pub fn wm_action(&mut self, action: &str) -> Result<(), String> {
        let action = action.trim();
        let (name, arg) = action.split_once(char::is_whitespace).map_or((action, ""), |(a, b)| (a, b.trim()));
        let (s, k) = self.focused_screen_ws();
        let focused = self.wm.focused.filter(|f| self.wm.find(*f).is_some_and(|(a, b, _)| a == s && b == k));
        match name {
            "spawn" | "exec" => self.spawn(arg),
            "quit" | "exit" => self.running.store(false, Ordering::SeqCst),
            // (the watchdog's test: the main loop held for 15 s; only with BEDROCK_WATCHDOG_TEST=1)
            "watchdog-test" if std::env::var("BEDROCK_WATCHDOG_TEST").is_ok_and(|v| v == "1") => {
                std::thread::sleep(Duration::from_secs(15));
            }
            // (tests only: the nested second screen switched off and on)
            "test-unplug" | "test-plug" if std::env::var("BEDROCK_TEST_SECOND_SCREEN").is_ok() => {
                #[cfg(feature = "winit")]
                crate::winit::TEST_PLUG.store(if action == "test-unplug" { 1 } else { 2 }, std::sync::atomic::Ordering::SeqCst);
            }
            "close" | "window-close" => {
                if let Some(w) = focused.and_then(|f| self.wm.windows.get(&f).cloned()) {
                    // (closed at once: once it's gone its last picture fades (ghost.rs), as any
                    // window closing does. One that asks "are you sure?" stays as it is)
                    close(&w);
                }
            }
            "mode-next" | "mode" if arg.is_empty() => self.set_mode(self.wm.mode.next()),
            "mode" | "mode-set" => self.set_mode(Mode::parse(arg).ok_or_else(|| format!("no mode {arg:?}"))?),
            "focus" => {
                let dir = Dir::parse(arg).ok_or("focus: left, right, up or down")?;
                let Some(f) = focused else { return Ok(()) };
                let places = self.places_here();
                let order = self.wm.screens[s].wss[k].tiled_ids(self.wm.mode);
                match layout::neighbour(&places, f, dir, self.wm.mode, &order) {
                    Some(n) => self.wm_focus(Some(n)),
                    // (none that way in the strip: the next screen's, as Umbriel does)
                    None => self.focus_screen_toward(dir),
                }
            }
            "move" => {
                let dir = Dir::parse(arg).ok_or("move: left, right, up or down")?;
                let Some(f) = focused else { return Ok(()) };
                let places = self.places_here();
                let mode = self.wm.mode;
                layout::move_window(&mut self.wm.screens[s].wss[k], mode, &places, f, dir);
                self.relayout();
            }
            "workspace" | "workspace-switch" => {
                let n: usize = arg.parse().map_err(|_| "workspace: a number 1-10")?;
                let t = std::time::Instant::now();
                self.switch_workspace(s, n.clamp(1, layout::WORKSPACES) - 1);
                crate::redraw::trace_note(&format!("workspace {n} (the switch itself {:.2} ms)", t.elapsed().as_secs_f64() * 1000.0));
            }
            "move-to-workspace" => {
                let n: usize = arg.parse().map_err(|_| "move-to-workspace: a number 1-10")?;
                let Some(f) = focused else { return Ok(()) };
                let to = n.clamp(1, layout::WORKSPACES) - 1;
                if to == k {
                    return Ok(());
                }
                // (where it is now: it slides off from here toward its new workspace, down to a later
                // one, up to an earlier one (the workspaces are a column), fading as it goes)
                let was = self.wm.windows.get(&f).cloned().and_then(|w| self.space.element_location(&w).map(|at| (w, at)));
                let sc = &mut self.wm.screens[s];
                if let Some(i) = sc.wss[k].wins.iter().position(|w| w.id == f) {
                    let mut w = sc.wss[k].wins.remove(i);
                    w.canvas = None;
                    sc.wss[k].focus = sc.wss[k].wins.iter().find(|w| !w.minimized).map(|w| w.id);
                    sc.wss[to].focus = Some(w.id);
                    sc.wss[to].wins.push(w);
                }
                let next = self.wm.screens[s].wss[k].focus;
                if let Some((w, at)) = was.filter(|_| self.wm.ws_ms > 0) {
                    let name = self.wm.screens[s].name.clone();
                    let h = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| self.space.output_geometry(&o)).map_or(1080, |g| g.size.h);
                    let d = if to > k { 1 } else { -1 };
                    self.wm.leaving.insert(f);
                    self.wm.sending.insert(f);
                    self.wm.anims.insert(f, Anim { from: at.to_f64(), to: at + Point::from((0, d * h * 2 / 3)), start: Instant::now(), v0: 0.0, ms: self.wm.ws_ms as f64 });
                    self.space.map_element(w, at, true);
                }
                self.relayout();
                self.wm_focus(next);
            }
            "float" | "toggle-float" => {
                let Some(f) = focused else { return Ok(()) };
                if let Some(w) = self.wm.win_mut(f) {
                    w.floating = !w.floating;
                }
                if self.wm.mode == Mode::Drift {
                    self.say("Floating", "In Canvas every window floats already");
                }
                self.relayout();
            }
            "fullscreen" => {
                let Some(f) = focused else { return Ok(()) };
                if let Some(w) = self.wm.win_mut(f) {
                    w.fullscreen = !w.fullscreen;
                }
                self.relayout();
                self.size_ahead(f);
            }
            // (Super+T: maximised in any mode, inside the outer gaps with its borders; again: back
            // to its size and place. Zoomed out on the canvas, the view comes back to 1:1 first)
            "maximize" | "maximise" | "toggle-maximize" => {
                let Some(f) = focused else { return Ok(()) };
                let geo = self.wm.windows.get(&f).map(|w| SpaceElement::geometry(w).size);
                let zoomed = self.wm.mode == Mode::Drift && self.wm.screens[s].wss[k].target_zoom() != 1.0;
                if let Some(w) = self.wm.win_mut(f) {
                    w.fullscreen = false;
                    match w.maxed.take() {
                        Some(was) => {
                            if let Some(c) = &mut w.canvas { c.size = was; }
                            if let Some(c) = &mut w.float_rect { c.size = was; }
                            w.want_size = true;
                        }
                        // (a floating one goes back to its floating size: the size it has now may be
                        // one it asked for before it was placed (kitty starting maximised))
                        None => w.maxed = Some(w.float_rect.filter(|_| w.floating).map(|r| r.size).or(w.canvas.map(|c| c.size)).or(geo).unwrap_or(w.natural)),
                    }
                }
                if zoomed { self.zoom_key("reset")?; }
                self.relayout();
                self.size_ahead(f);
            }
            "width-next" => {
                let Some(f) = focused else { return Ok(()) };
                if self.wm.mode == Mode::Tiling {
                    if let Some(w) = self.wm.win_mut(f) {
                        w.width = layout::next_width(w.width);
                        w.by_hand = true;
                    }
                    self.relayout();
                }
            }
            "grow" => {
                let d: f64 = arg.parse().map_err(|_| "grow: a share like 0.05 or -0.05")?;
                let Some(f) = focused else { return Ok(()) };
                let mode = self.wm.mode;
                layout::resize(&mut self.wm.screens[s].wss[k], mode, f, d);
                self.relayout();
            }
            // (another screen, as niri's focus-monitor-left and move-column-to-monitor-left: by
            // where the screens are, "left", "right", "up", "down", or "next")
            "focus-screen" | "focus-monitor" => {
                let t = self.screen_toward(s, arg).ok_or("focus-screen: left, right, up, down or next")?;
                if t != s {
                    self.wm.screen = t;
                    let f = self.wm.screens[t].ws().focus;
                    self.wm_focus(f);
                    self.wm.screen = t;
                    self.pointer_to_screen(t);
                }
            }
            "move-to-screen" | "move-to-monitor" => {
                let t = self.screen_toward(s, arg).ok_or("move-to-screen: left, right, up, down or next")?;
                if let Some(f) = focused.filter(|_| t != s) {
                    self.move_to_screen(f, t, None);
                    self.pointer_to_screen(t);
                }
            }
            // (Alt+Tab, Bedrock's own: no card, straight to the window before; again with Alt
            // still held, further back. "prev": the other way)
            "cycle-windows" | "alt-tab" => self.cycle_step(if matches!(arg, "prev" | "back" | "previous") { -1 } else { 1 }),
            "zoom-in" => self.zoom_key("in")?,
            "zoom-out" => self.zoom_key("out")?,
            "zoom-reset" => self.zoom_key("reset")?,
            "pan" => {
                let ws = &mut self.wm.screens[s].wss[k];
                // (the view glides there: cam_tick)
                ws.view = Some(ws.shown_cam());
                if arg == "home" {
                    ws.cam = Point::from((0.0, 0.0));
                } else {
                    let dir = Dir::parse(arg).ok_or("pan: left, right, up, down or home")?;
                    let (dx, dy) = layout::dir_step(dir, 400);
                    ws.cam += Point::from((dx as f64, dy as f64));
                }
            }
            "window-focus" => {
                let id = parse_win(arg)?;
                self.wm_focus(Some(id));
            }
            "window-minimize" => {
                let id = if arg.is_empty() { focused.ok_or("no window")? } else { parse_win(arg)? };
                if let Some(w) = self.wm.win_mut(id) {
                    w.minimized = true;
                }
                if self.wm.focused == Some(id) {
                    let next = self.wm.screens[s].wss[k].wins.iter().find(|w| !w.minimized).map(|w| w.id);
                    self.relayout();
                    self.wm_focus(next);
                } else {
                    self.relayout();
                }
            }
            "workspace-toggle-show-desktop" | "show-desktop" => {
                let ws = &mut self.wm.screens[s].wss[k];
                if ws.hidden_by_desktop.is_empty() {
                    let ids: Vec<u64> = ws.wins.iter().filter(|w| !w.minimized).map(|w| w.id).collect();
                    for w in ws.wins.iter_mut() {
                        w.minimized = true;
                    }
                    ws.hidden_by_desktop = ids;
                    self.relayout();
                    self.wm_focus(None);
                } else {
                    let ids = std::mem::take(&mut ws.hidden_by_desktop);
                    for w in ws.wins.iter_mut().filter(|w| ids.contains(&w.id)) {
                        w.minimized = false;
                    }
                    let f = ws.focus;
                    self.relayout();
                    self.wm_focus(f);
                }
            }
            "reload-config" => {
                let c = config::load();
                let before = self.wm.mode;
                // (mice and touchpads: Settings' speed and acceleration now, not at the next plug-in)
                self.backend_data.pointer_settings(&c.input);
                self.wm.apply_config(c);
                // (the mode as it is now: the file's is only where Bedrock starts)
                self.wm.mode = before;
                self.relayout();
            }
            "keyboard-layout-next" => self.next_keyboard_layout(),
            // (Settings → Displays → Main monitor: "main-screen DP-1" kept, the pointer put there
            // now; "main-screen none" forgets it (the biggest screen then))
            "main-screen" => {
                let p = crate::config::main_screen_path();
                match arg {
                    "" => {}
                    "none" => {
                        let _ = std::fs::remove_file(&p);
                    }
                    n => {
                        if !self.space.outputs().any(|o| o.name() == n) && !self.wm.config.output.contains_key(n) {
                            return Err(format!("no screen called {n}"));
                        }
                        if let Some(d) = p.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        std::fs::write(&p, format!("{n}\n")).map_err(|e| format!("{}: {e}", p.display()))?;
                    }
                }
                self.place_pointer_on_main(true);
            }
            "planes" => {
                let v = match arg {
                    "all" => 2,
                    "normal" | "" => 1,
                    "none" => 0,
                    _ => return Err("planes: all, normal or none".into()),
                };
                crate::redraw::PLANES.store(v, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("planes {}", ["none: everything drawn into each screen's picture", "normal: a fullscreen window and the pointer straight on screen", "all: overlay planes too"][v as usize]);
                // (every screen drawn whole again, so what sat on a plane is in the picture at once)
                self.wm.ipc_dirty = true;
                for o in self.outputs() { self.backend_data.reset_buffers(&o); }
            }
            "debug-frames" => {
                let t = &crate::redraw::FRAME_TRACE;
                let on = !t.load(std::sync::atomic::Ordering::Relaxed);
                t.store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("debug-frames {}", if on { "on: each screen's frames while something moves, and any slow one, are said here" } else { "off" });
            }
            "debug-keys" => {
                let t = &crate::input_handler::KEY_TRACE;
                let on = !t.load(std::sync::atomic::Ordering::Relaxed);
                t.store(on, std::sync::atomic::Ordering::Relaxed);
                tracing::info!("debug-keys {}", if on { "on: each key pressed is said here" } else { "off" });
            }
            // (screens off when idle, Monolith asks: not done yet, so not refused either)
            "dpms-off" | "dpms-on" | "power-off-monitors" | "power-on-monitors" => {
                tracing::info!("{name}: Bedrock can't turn screens off yet");
            }
            _ => return Err(format!("unknown action {name:?}")),
        }
        Ok(())
    }

    fn places_here(&self) -> Vec<Place> {
        let (s, _) = self.focused_screen_ws();
        self.wm.screens.get(s).and_then(|sc| self.wm.places.get(&sc.name)).cloned().unwrap_or_default()
    }

    fn focus_screen_toward(&mut self, dir: Dir) {
        let outs = self.outputs();
        let (s, _) = self.focused_screen_ws();
        let Some(me) = self.wm.screens.get(s).and_then(|sc| outs.iter().find(|o| o.name() == sc.name)) else { return };
        let Some(g) = self.space.output_geometry(me) else { return };
        let mid = |r: Rectangle<i32, Logical>| (r.loc.x + r.size.w / 2, r.loc.y + r.size.h / 2);
        let (mx, my) = mid(g);
        let best = outs
            .iter()
            .filter(|o| o.name() != me.name())
            .filter_map(|o| {
                let (x, y) = mid(self.space.output_geometry(o)?);
                let ok = match dir {
                    Dir::Left => x < mx,
                    Dir::Right => x > mx,
                    Dir::Up => y < my,
                    Dir::Down => y > my,
                };
                ok.then_some((o.name(), (x - mx).abs() + (y - my).abs()))
            })
            .min_by_key(|x| x.1);
        if let Some((name, _)) = best {
            if let Some(t) = self.wm.screens.iter().position(|sc| sc.name == name) {
                self.wm.screen = t;
                let f = self.wm.screens[t].ws().focus;
                self.wm_focus(f);
            }
        }
    }

    /// each frame: opening windows grow in and fade in; a window whose size changed is drawn
    /// going from the old size to the new one
    fn window_fx(&mut self) {
        let ids: Vec<u64> = self.wm.windows.keys().copied().collect();
        for id in ids {
            let Some(w) = self.wm.windows.get(&id).cloned() else { continue };
            let geo = SpaceElement::geometry(&w);
            let mapped = self.space.element_location(&w).is_some();
            let size = geo.size;
            // (a size change: not while it's being dragged bigger (it follows the pointer), nor
            // when it first gets a size. Going fullscreen and back too, as on niri: it grows to
            // the screen from where it was)
            let before = self.wm.sizes.insert(id, size);
            if let Some(b) = before {
                if b != size && !b.is_empty() && !size.is_empty() && mapped && self.wm.anim_ms > 0 && !resizing_by_hand(&w) && !self.wm.growing && !self.wm.opening.contains_key(&id) {
                    let from = match self.wm.sizing.get(&id) {
                        Some(a) => {
                            // (scaled by its old picture: what's shown now, in the new size's terms)
                            let now = self.wm.size_now(a);
                            now
                        }
                        None => b.to_f64(),
                    };
                    // (its new size arrived for a change already on its way: carried on, not begun again)
                    match self.wm.sizing.get_mut(&id) {
                        Some(a) if a.ahead && a.to == size => a.ahead = false,
                        _ => { self.wm.sizing.insert(id, SizeAnim { from, to: size, start: Instant::now(), ahead: false }); }
                    }
                }
            }
            let mut fx = None;
            if let Some(start) = self.wm.opening.get(&id).copied() {
                match start {
                    None if mapped && !size.is_empty() => {
                        self.wm.opening.insert(id, Some(Instant::now()));
                        fx = Some(Fx { sx: 0.88, sy: 0.88, alpha: 0.0, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                    }
                    None => {}
                    Some(t0) => {
                        let t = Wm::eased_ms(t0, self.wm.open_ms);
                        if t >= 1.0 {
                            self.wm.opening.remove(&id);
                        } else {
                            let k = 0.88 + 0.12 * t;
                            fx = Some(Fx { sx: k, sy: k, alpha: t as f32, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                        }
                    }
                }
            } else if let Some(a) = self.wm.sizing.get(&id).copied().filter(|a| a.ahead && a.to != size) {
                // (still waiting for the app's new size: its picture stretched towards it, held
                // there once it's arrived until the app catches up (not past a second and a half))
                if a.start.elapsed() > Duration::from_millis(1500) {
                    self.wm.sizing.remove(&id);
                } else {
                    let now = self.wm.size_now(&a);
                    fx = Some(Fx { sx: now.w / size.w.max(1) as f64, sy: now.h / size.h.max(1) as f64, alpha: 1.0, anchor: (0.0, 0.0).into() });
                }
            } else if let Some(a) = self.wm.sizing.get(&id).copied() {
                if self.wm.eased(a.start) >= 1.0 || a.to != size {
                    self.wm.sizing.remove(&id);
                } else {
                    let now = self.wm.size_now(&a);
                    fx = Some(Fx { sx: now.w / size.w.max(1) as f64, sy: now.h / size.h.max(1) as f64, alpha: 1.0, anchor: (0.0, 0.0).into() });
                }
            }
            // (closing by a key: shrinking a little and fading; asked to close once faded. Still
            // there a while later (it asked "are you sure?"): shown again)
            if let Some((t0, asked)) = self.wm.closing.get(&id).copied() {
                let t = (t0.elapsed().as_secs_f64() * 1000.0 / (self.wm.anim_ms as f64 * 0.6).max(1.0)).min(1.0);
                let e = 1.0 - (1.0 - t).powi(3);
                match asked {
                    None if t >= 1.0 => {
                        close(&w);
                        self.wm.closing.insert(id, (t0, Some(Instant::now())));
                    }
                    Some(a) if a.elapsed() > Duration::from_millis(700) => {
                        self.wm.closing.remove(&id);
                        self.wm.opening.insert(id, None);
                    }
                    _ => {}
                }
                if self.wm.closing.contains_key(&id) {
                    let k = 1.0 - 0.08 * e;
                    fx = Some(Fx { sx: k, sy: k, alpha: (1.0 - e) as f32, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                }
            }
            // (fullscreen and still gliding to its place: drawn as any window till it's there (the
            // screen's fullscreen picture is the window alone, at its place, with no effects))
            if fx.is_none() && self.wm.anims.contains_key(&id) && self.wm.win(id).is_some_and(|x| x.fullscreen) {
                fx = Some(Fx { sx: 1.0, sy: 1.0, alpha: 1.0, anchor: (0.0, 0.0).into() });
            }
            // (sent to another workspace: fading and a little smaller as it slides off)
            if self.wm.sending.contains(&id) {
                match self.wm.anims.get(&id).copied().filter(|_| self.wm.leaving.contains(&id)) {
                    Some(a) => {
                        let t = self.wm.progress(&a).clamp(0.0, 1.0);
                        if fx.is_none() {
                            let k = 1.0 - 0.1 * t;
                            fx = Some(Fx { sx: k, sy: k, alpha: (1.0 - t) as f32, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                        }
                    }
                    None => {
                        self.wm.sending.remove(&id);
                    }
                }
            }
            // (switched to by Alt+Tab: it breathes, a little smaller and softer and back, easing
            // in and out both ways)
            if let Some(t0) = self.wm.pulse.get(&id).copied() {
                let t = t0.elapsed().as_secs_f64() * 1000.0 / (self.wm.anim_ms as f64 * 0.9).max(1.0);
                if t >= 1.0 || self.wm.anim_ms == 0 {
                    self.wm.pulse.remove(&id);
                } else if fx.is_none() && !self.wm.win(id).is_some_and(|x| x.fullscreen) {
                    let b = 0.5 - 0.5 * (std::f64::consts::TAU * t).cos();
                    let k = 1.0 - 0.03 * b;
                    fx = Some(Fx { sx: k, sy: k, alpha: (1.0 - 0.15 * b) as f32, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
                }
            }
            // (held by the pointer: a little smaller and see-through, lifted off the strip)
            if self.wm.dragging.is_some_and(|(d, _)| d == id) {
                fx = Some(Fx { sx: 0.96, sy: 0.96, alpha: 0.85, anchor: (size.w as f64 / 2.0, size.h as f64 / 2.0).into() });
            }
            // (Canvas zoomed: drawn smaller about its box's corner, on top of any other effect)
            if self.wm.mode == Mode::Drift {
                let z = self.wm.find(id).map_or(1.0, |(s, k, _)| self.wm.screens[s].wss[k].shown_zoom());
                if (z - 1.0).abs() > 1e-4 && !self.wm.win(id).is_some_and(|x| x.fullscreen) {
                    fx = Some(match fx {
                        None => Fx { sx: z, sy: z, alpha: 1.0, anchor: (0.0, 0.0).into() },
                        Some(f) => {
                            let (kx, ky) = (z * f.sx, z * f.sy);
                            let ax = if (1.0 - kx).abs() > 1e-6 { z * f.anchor.x * (1.0 - f.sx) / (1.0 - kx) } else { 0.0 };
                            let ay = if (1.0 - ky).abs() > 1e-6 { z * f.anchor.y * (1.0 - f.sy) / (1.0 - ky) } else { 0.0 };
                            Fx { sx: kx, sy: ky, alpha: f.alpha, anchor: (ax, ay).into() }
                        }
                    });
                }
            }
            if w.fx() != fx {
                w.set_fx(fx);
            }
        }
    }

    pub fn switch_workspace(&mut self, s: usize, to: usize) {
        if s >= self.wm.screens.len() || to >= layout::WORKSPACES {
            return;
        }
        self.wm.screen = s;
        let from_ws = self.wm.screens[s].active;
        // (the windows shown now, to slide away)
        let leaving: Vec<(u64, WindowElement, Point<i32, Logical>)> = if from_ws != to && self.wm.ws_ms > 0 {
            self.wm.screens[s].wss[from_ws]
                .wins
                .iter()
                .filter_map(|x| {
                    let w = self.wm.windows.get(&x.id)?;
                    let at = self.space.element_location(w)?;
                    Some((x.id, w.clone(), at))
                })
                .collect()
        } else {
            Vec::new()
        };
        self.wm.screens[s].active = to;
        let f = self.wm.screens[s].ws().focus.filter(|f| self.wm.screens[s].ws().get(*f).is_some_and(|w| !w.minimized));
        self.relayout();
        // (no glide in from where the windows were on the other workspace; one still sliding off
        // to here (just sent) is simply here)
        for id in self.wm.screens[s].ws().wins.iter().map(|w| w.id).collect::<Vec<_>>() {
            self.wm.leaving.remove(&id);
            self.wm.sending.remove(&id);
            if let Some(a) = self.wm.anims.remove(&id) {
                if let Some(w) = self.wm.windows.get(&id).cloned() {
                    self.space.map_element(w, a.to, false);
                }
            }
        }
        // (the workspaces as a column, as on niri: going to a later one, the old slides up and
        // the new comes from below; to an earlier one, the other way)
        if from_ws != to && self.wm.ws_ms > 0 {
            let name = self.wm.screens[s].name.clone();
            let h = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| self.space.output_geometry(&o)).map_or(1080, |g| g.size.h);
            let d = if to > from_ws { 1 } else { -1 };
            let start = Instant::now();
            for id in self.wm.screens[s].ws().wins.iter().map(|w| w.id).collect::<Vec<_>>() {
                let Some(w) = self.wm.windows.get(&id).cloned() else { continue };
                // (a fullscreen one slides in too: drawn as any window till it's in place)
                let Some(at) = self.space.element_location(&w) else { continue };
                let from = at + Point::from((0, d * h));
                self.wm.anims.insert(id, Anim { from: from.to_f64(), to: at, start, v0: 0.0, ms: self.wm.ws_ms as f64 });
                self.space.map_element(w, from, false);
            }
            for (id, w, at) in leaving {
                self.wm.leaving.insert(id);
                self.wm.anims.insert(id, Anim { from: at.to_f64(), to: at - Point::from((0, d * h)), start, v0: 0.0, ms: self.wm.ws_ms as f64 });
                self.space.map_element(w, at, false);
            }
        }
        self.wm_focus(f);
        if f.is_none() {
            self.wm_focus(None);
        }
    }

    fn next_keyboard_layout(&mut self) {
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.with_xkb_state(self, |mut ctx| {
            let n = ctx.xkb().lock().unwrap().layouts().count() as u32;
            if n > 1 {
                let cur = ctx.xkb().lock().unwrap().active_layout().0;
                ctx.set_layout(smithay::input::keyboard::Layout((cur + 1) % n));
            }
        });
        self.wm.ipc_dirty = true;
    }

    /// a key pressed with modifiers: Bedrock's action for it, if it has one
    pub fn bind_for(&self, m: &smithay::input::keyboard::ModifiersState, sym: smithay::input::keyboard::Keysym) -> Option<String> {
        self.wm.binds.iter().find(|(c, _)| c.matches(m, sym)).map(|(_, a)| a.clone())
    }

    /// a window moved by hand (dragged): where the layout keeps it, so it stays there
    pub fn wm_moved(&mut self, w: &WindowElement, loc: Point<i32, Logical>) {
        self.wm_moved_on(w, loc, None);
    }

    /// a window dragged by the pointer, now at `pointer`: over another screen it goes to it.
    /// (The pointer's place handed in: asked of the pointer here, inside its own grab, it waited
    /// on itself for ever: Bedrock froze and the watchdog ended the session, 12-11)
    pub fn wm_dragged(&mut self, w: &WindowElement, loc: Point<i32, Logical>, pointer: Point<f64, Logical>) {
        self.wm_moved_on(w, loc, Some(pointer));
        self.desk_drag_snap(w, pointer);
    }

    /// (`pointer`: where a drag's pointer is; None for a resize, whose edge may go to another
    /// screen without the window going there)
    fn wm_moved_on(&mut self, w: &WindowElement, loc: Point<i32, Logical>, pointer: Option<Point<f64, Logical>>) {
        let id = win_id(w);
        self.wm.anims.remove(&id);
        let Some((s, k, _)) = self.wm.find(id) else { return };
        // (let go over another screen: the window goes over to it, where it was dropped)
        let under = pointer.and_then(|p| self.space.output_under(p).next().map(|o| o.name()));
        if let Some(t) = under.and_then(|n| self.wm.screens.iter().position(|x| x.name == n)) {
            if t != s {
                self.move_to_screen(id, t, Some(loc));
                return;
            }
        }
        let name = self.wm.screens[s].name.clone();
        let Some(o) = self.outputs().into_iter().find(|o| o.name() == name) else { return };
        let Some((area, _)) = areas(&self.space, &o) else { return };
        let geo = SpaceElement::geometry(w);
        // (`loc` is the window's own corner, as the space has it: the shadow isn't in it)
        let at = loc;
        let mode = self.wm.mode;
        let ws = &mut self.wm.screens[s].wss[k];
        let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
        if let Some(x) = ws.get_mut(id) {
            match mode {
                Mode::Drift => x.canvas = Some(Rectangle::new((((at.x - area.loc.x) as f64 / z + cam.x) as i32, ((at.y - area.loc.y) as f64 / z + cam.y) as i32).into(), geo.size)),
                // (a floating one keeps where it's put; a tile stays a tile: the layout has it)
                Mode::Hypr | Mode::Tiling if x.floating => x.float_rect = Some(Rectangle::new(at - area.loc, geo.size)),
                Mode::Hypr | Mode::Tiling => {}
            }
        }
    }

    /// resized by its top or left edge, the window moved: a floating or drifting one's spot follows
    /// (a tile keeps its place: the layout has it)
    pub fn wm_resize_moved(&mut self, w: &WindowElement, loc: Point<i32, Logical>) {
        let id = win_id(w);
        let mode = self.wm.mode;
        let floats = self.wm.win(id).is_some_and(|x| match mode {
            Mode::Drift => true,
            Mode::Hypr | Mode::Tiling => x.floating,
        });
        if floats {
            self.wm_moved_on(w, loc, None);
        }
    }

    /// Super with the left or right mouse button on a window (as on niri and Hyprland): left drags
    /// it (a floating or drifting one moves; a tile is dropped on another to swap with it), right
    /// resizes it (from the nearest corner; a tile's share follows the pointer). true: taken
    pub fn super_button(&mut self, button: u32, serial: smithay::utils::Serial) -> bool {
        use crate::shell::{PointerMoveSurfaceGrab, PointerResizeSurfaceGrab, ResizeData, ResizeEdge, ResizeState, SuperGrab, SuperKind, SurfaceData};
        use smithay::input::pointer::{Focus, GrabStartData};
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        if button != LEFT && button != RIGHT {
            return false;
        }
        let pointer = self.pointer.clone();
        if pointer.is_grabbed() {
            return false;
        }
        let at = pointer.current_location();
        let Some((window, loc)) = self.window_under(at) else {
            // (Canvas, nothing under it: the canvas itself is held and moved)
            if self.wm.mode == Mode::Drift && button == LEFT && !self.is_locked() {
                let (s, k) = self.focused_screen_ws();
                if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
                    ws.fling = None;
                }
                self.wm.pan_track.clear();
                let start_data = GrabStartData { focus: None, button, location: at };
                let grab = SuperGrab { start_data, window: None, kind: SuperKind::Pan { last: at } };
                pointer.set_grab(self, grab, serial, Focus::Clear);
                return true;
            }
            return false;
        };
        let id = win_id(&window);
        let Some((s, k, _)) = self.wm.find(id) else { return false };
        if self.wm.screens[s].wss[k].get(id).is_some_and(|w| w.fullscreen) {
            return false;
        }
        let mode = self.wm.mode;
        let floating = self.wm.screens[s].wss[k].get(id).is_some_and(|w| w.floating);
        let free = mode == Mode::Drift || floating;
        self.wm_focus(Some(id));
        let start_data = GrabStartData { focus: None, button, location: at };
        if button == LEFT {
            if free {
                // (from its own corner, as the space has it: `loc` is its drawn one, shadow and all,
                // and the window jumped by its shadow as the drag began)
                let initial_window_location = self.space.element_location(&window).unwrap_or(loc);
                let grab = PointerMoveSurfaceGrab { start_data, window, initial_window_location };
                pointer.set_grab(self, grab, serial, Focus::Clear);
            } else {
                // (a tile, in Scrolling and Tiling alike: it comes up, follows the pointer and drops
                // back into the layout, as on niri and Hyprland. Only floating ones (Super+R) move
                // freely)
                self.wm_tile_drag(&window, button, at, serial);
            }
            return true;
        }
        if !free {
            let width = self.space.output_under(at).next().and_then(|o| self.space.output_geometry(o)).map_or(1920.0, |g| g.size.w as f64);
            self.wm.growing = true;
            let grab = SuperGrab { start_data, window: Some(window), kind: SuperKind::Grow { last_x: at.x, width } };
            pointer.set_grab(self, grab, serial, Focus::Clear);
            return true;
        }
        // (a floating or drifting window: from the corner nearest the pointer)
        let Some(toplevel) = window.0.toplevel().cloned() else { return false };
        let geo = window.geometry();
        // (its box on the screen; zoomed out, drawn that much smaller)
        let corner = self.space.element_location(&window).unwrap_or(loc + geo.loc);
        let rel = (at - corner.to_f64()).downscale(self.window_zoom(&window));
        let mut edges = ResizeEdge::empty();
        edges |= if rel.x < geo.size.w as f64 / 2.0 { ResizeEdge::LEFT } else { ResizeEdge::RIGHT };
        edges |= if rel.y < geo.size.h as f64 / 2.0 { ResizeEdge::TOP } else { ResizeEdge::BOTTOM };
        let (initial_window_location, initial_window_size) = (corner, geo.size);
        with_states(toplevel.wl_surface(), |states| {
            if let Some(d) = states.data_map.get::<std::cell::RefCell<SurfaceData>>() {
                d.borrow_mut().resize_state = ResizeState::Resizing(ResizeData { edges, initial_window_location, initial_window_size });
            }
        });
        let grab = PointerResizeSurfaceGrab { start_data, window, edges, initial_window_location, initial_window_size, last_window_size: initial_window_size };
        pointer.set_grab(self, grab, serial, Focus::Clear);
        true
    }

    /// a window resized by the pointer from these edges (Desktop mode: held by its edge)
    pub fn start_resize(&mut self, window: WindowElement, edges: crate::shell::ResizeEdge, button: u32, serial: smithay::utils::Serial, at: Point<f64, Logical>) -> bool {
        use crate::shell::{PointerResizeSurfaceGrab, ResizeData, ResizeState, SurfaceData};
        use smithay::input::pointer::{Focus, GrabStartData};
        let pointer = self.pointer.clone();
        if pointer.is_grabbed() {
            return false;
        }
        let geo = window.geometry();
        let Some(initial_window_location) = self.space.element_location(&window) else { return false };
        let initial_window_size = geo.size;
        // (an X11 one too: the grab's end looks for it on its surface)
        let Some(surface) = window.wl_surface().map(|s| s.into_owned()) else { return false };
        with_states(&surface, |states| {
            let d = states.data_map.get_or_insert(|| std::cell::RefCell::new(SurfaceData::default()));
            d.borrow_mut().resize_state = ResizeState::Resizing(ResizeData { edges, initial_window_location, initial_window_size });
        });
        let start_data = GrabStartData { focus: None, button, location: at };
        let grab = PointerResizeSurfaceGrab { start_data, window, edges, initial_window_location, initial_window_size, last_window_size: initial_window_size };
        pointer.set_grab(self, grab, serial, Focus::Clear);
        true
    }

    /// a tile's share grown (or shrunk) by d, by hand
    pub fn wm_grow(&mut self, w: &WindowElement, d: f64) {
        let id = win_id(w);
        let Some((s, k, _)) = self.wm.find(id) else { return };
        let mode = self.wm.mode;
        layout::resize(&mut self.wm.screens[s].wss[k], mode, id, d);
        self.relayout();
    }

    /// a tile dropped on another of its workspace: the two change places
    /// the tile dragged in Tiling: it follows the pointer, in front of the rest
    pub fn wm_drag_follow(&mut self, w: &WindowElement, at: Point<f64, Logical>) {
        let id = win_id(w);
        let Some((_, off)) = self.wm.dragging.filter(|(d, _)| *d == id) else { return };
        self.wm.anims.remove(&id);
        self.space.map_element(w.clone(), (at + off).to_i32_round(), true);
    }

    /// whether a window is a tile: in the layout, not floating (Super+R), fullscreen or on the Canvas
    pub fn wm_is_tile(&self, w: &WindowElement) -> bool {
        self.wm.mode != Mode::Drift && self.wm.win(win_id(w)).is_some_and(|x| !x.floating && !x.fullscreen)
    }

    /// a tile picked up (Super+drag, or its title bar dragged): it follows the pointer in front of
    /// the rest and, let go, drops back into the layout: in the place of the tile it's over, else
    /// its own. It never comes loose: floating is Super+R's
    pub fn wm_tile_drag(&mut self, window: &WindowElement, button: u32, at: Point<f64, Logical>, serial: smithay::utils::Serial) {
        use crate::shell::{SuperGrab, SuperKind};
        use smithay::input::pointer::{Focus, GrabStartData};
        let id = win_id(window);
        let now = self.space.element_location(window).unwrap_or_default().to_f64();
        self.wm.dragging = Some((id, now - at));
        self.restack();
        let start_data = GrabStartData { focus: None, button, location: at };
        let grab = SuperGrab { start_data, window: Some(window.clone()), kind: SuperKind::Swap };
        let pointer = self.pointer.clone();
        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    pub fn wm_swap_at(&mut self, w: &WindowElement, at: Point<f64, Logical>) {
        let id = win_id(w);
        // (let go: back into the strip, gliding from where it was dropped (to the other's place,
        // when over another tile)
        self.wm.dragging = None;
        // (the tile under the pointer: not the dragged one, which is in front there)
        let other = self
            .space
            .elements()
            .rev()
            .filter(|e| win_id(e) != id)
            .find(|e| self.space.element_bbox(e).is_some_and(|b| b.to_f64().contains(at)))
            .map(win_id);
        let Some(other) = other else {
            // (let go over another screen: the window goes to that screen's workspace, as on niri)
            let to = self.space.output_under(at).next().map(|o| o.name());
            if let (Some(to), Some((s, k, i))) = (to, self.wm.find(id)) {
                if let Some(t) = self.wm.screens.iter().position(|x| x.name == to).filter(|t| *t != s) {
                    let mut win = self.wm.screens[s].wss[k].wins.remove(i);
                    win.canvas = None;
                    win.float_rect = None;
                    let rest = self.wm.screens[s].wss[k].wins.iter().find(|w| !w.minimized).map(|w| w.id);
                    self.wm.screens[s].wss[k].focus = rest;
                    let ta = self.wm.screens[t].active;
                    self.wm.screens[t].wss[ta].focus = Some(id);
                    self.wm.screens[t].wss[ta].wins.push(win);
                    self.relayout();
                    self.wm_focus(Some(id));
                    return;
                }
            }
            self.relayout();
            return;
        };
        let (Some((s, k, _)), Some((s2, k2, _))) = (self.wm.find(id), self.wm.find(other)) else {
            self.relayout();
            return;
        };
        if (s, k) != (s2, k2) {
            self.relayout();
            return;
        }
        // (dropped on a floating one: back to its own place)
        let ws = &mut self.wm.screens[s].wss[k];
        if ws.get(other).is_some_and(|x| !x.floating && !x.minimized) {
            ws.swap_tiles(id, other);
        }
        self.relayout();
    }

    /// whether a window may be dragged by hand now (Tiling's are in the strip; Hyprland's tiled
    /// ones come loose and float)
    pub fn wm_can_move(&self, _w: &WindowElement) -> bool {
        self.wm.mode != Mode::Tiling
    }

    /// a window resized by hand: its new size kept
    pub fn wm_resized(&mut self, w: &WindowElement, size: Size<i32, Logical>) {
        let id = win_id(w);
        // (resized by hand: its size is the one it has now)
        if let Some(x) = self.wm.win_mut(id) {
            x.desk_snapped = None;
        }
        if self.wm.win(id).is_some_and(|x| x.floating && x.maxed.is_none()) {
            self.desk_resized(w, size);
        }
        let mode = self.wm.mode;
        // (Canvas: placed before its size was known, and now on top of another: moved to a
        // free place beside, as a new one would be)
        if mode == Mode::Drift && !size.is_empty() {
            if let Some((s, k, _)) = self.wm.find(id) {
                let ws = &mut self.wm.screens[s].wss[k];
                let others: Vec<Rectangle<i32, Logical>> = ws.wins.iter().filter(|x| x.id != id && !x.minimized).filter_map(|x| x.canvas).collect();
                let z = ws.target_zoom();
                let cam = ws.cam;
                let name = self.wm.screens[s].name.clone();
                let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
                let ws = &mut self.wm.screens[s].wss[k];
                if let (Some(x), Some(area)) = (ws.wins.iter_mut().find(|x| x.id == id), area) {
                    if x.guessed {
                        x.guessed = false;
                        if let Some(c) = x.canvas {
                            // (its middle kept where it was put)
                            let mid = c.loc + Point::from((c.size.w / 2, c.size.h / 2));
                            let want = Rectangle::new(mid - Point::from((size.w / 2, size.h / 2)), size);
                            let view = Rectangle::<f64, Logical>::new(want.to_f64().loc + Point::from((want.size.w as f64 / 2.0, want.size.h as f64 / 2.0)) - Point::from((area.size.w as f64 / (2.0 * z), area.size.h as f64 / (2.0 * z))), (area.size.w as f64 / z, area.size.h as f64 / z).into());
                            let r = layout::free_spot(&others, size, view, None);
                            x.canvas = Some(r);
                            // (the view after it, when that took it out of sight)
                            let v = Rectangle::<f64, Logical>::new(cam, (area.size.w as f64 / z, area.size.h as f64 / z).into());
                            let rf = r.to_f64();
                            let inside = rf.loc.x >= v.loc.x && rf.loc.y >= v.loc.y && rf.loc.x + rf.size.w <= v.loc.x + v.size.w && rf.loc.y + rf.size.h <= v.loc.y + v.size.h;
                            if !inside {
                                ws.view = Some(ws.shown_cam());
                                ws.cam = Point::from((rf.loc.x + rf.size.w / 2.0 - v.size.w / 2.0, rf.loc.y + rf.size.h / 2.0 - v.size.h / 2.0));
                            }
                            self.relayout();
                        }
                    }
                }
            }
        }
        if let Some(x) = self.wm.win_mut(id) {
            x.natural = size;
            match mode {
                Mode::Drift => {
                    if let Some(c) = &mut x.canvas {
                        c.size = size;
                    }
                }
                Mode::Hypr | Mode::Tiling => {
                    if let Some(c) = &mut x.float_rect {
                        c.size = size;
                    }
                }
            }
        }
    }

    /// Super and the wheel in Tiling and Hypr, as on niri: up and down go to the workspace above
    /// or below (on the pointer's screen), sideways (or with Shift) to the window beside. A notch a
    /// step; a touchpad's smooth turning gathered into steps. true: taken
    pub fn wm_wheel(&mut self, dx: f64, dy: f64) -> bool {
        if self.wm.mode == Mode::Drift {
            return false;
        }
        // (a pause starts the count again: half a turn long ago isn't half a step)
        if self.wm.wheel.2.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            self.wm.wheel.0 = 0.0;
            self.wm.wheel.1 = 0.0;
        }
        self.wm.wheel.2 = Some(Instant::now());
        self.wm.wheel.0 += dx;
        self.wm.wheel.1 += dy;
        const STEP: f64 = 15.0;
        if self.wm.wheel.1.abs() >= STEP {
            let down = self.wm.wheel.1 > 0.0;
            self.wm.wheel.1 = 0.0;
            self.wm.wheel.0 = 0.0;
            let s = self.screen_under_pointer();
            if let Some(sc) = self.wm.screens.get(s) {
                let now = sc.active;
                let to = if down { (now + 1).min(layout::WORKSPACES - 1) } else { now.saturating_sub(1) };
                if to != now {
                    self.switch_workspace(s, to);
                }
            }
        } else if self.wm.wheel.0.abs() >= STEP {
            let right = self.wm.wheel.0 > 0.0;
            self.wm.wheel.0 = 0.0;
            let _ = self.wm_action(if right { "focus right" } else { "focus left" });
        }
        true
    }

    /// Super and the wheel in Drift: the view moves over the canvas
    pub fn wm_scroll_pan(&mut self, dx: f64, dy: f64) -> bool {
        if self.wm.mode != Mode::Drift {
            return false;
        }
        let (s, k) = self.focused_screen_ws();
        if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
            // (the view glides after the wheel: cam_tick; turned on, it keeps its speed)
            ws.view = Some(ws.shown_cam());
            ws.cam += Point::from((dx, dy));
        }
        true
    }

    /// Super and the left button on empty canvas: the canvas follows the pointer, as if held
    pub fn wm_drag_pan(&mut self, dx: f64, dy: f64) {
        if self.wm.mode != Mode::Drift {
            return;
        }
        let (s, k) = self.focused_screen_ws();
        if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
            let z = ws.shown_zoom();
            ws.cam -= Point::from((dx / z, dy / z));
            ws.view = None;
            ws.view_v = Point::from((0.0, 0.0));
            ws.fling = None;
            ws.zoom_view = None;
            ws.zoom_anchor = None;
        }
        // (the last moments of it kept: how fast it was going when let go)
        let now = Instant::now();
        self.wm.pan_track.push_back((now, Point::from((dx, dy))));
        while self.wm.pan_track.front().is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_millis(80)) {
            self.wm.pan_track.pop_front();
        }
        self.cam_relayout();
    }

    /// a pan let go: the canvas coasts on at the speed it had (none when it was held still)
    pub fn wm_pan_release(&mut self) {
        let now = Instant::now();
        let track: Vec<(Instant, Point<f64, Logical>)> = self.wm.pan_track.drain(..).collect();
        let fresh: Vec<_> = track.iter().filter(|(t, _)| now.duration_since(*t) <= Duration::from_millis(80)).collect();
        if self.wm.mode != Mode::Drift || self.wm.anim_ms == 0 || fresh.len() < 2 {
            return;
        }
        let span = now.duration_since(fresh[0].0).as_secs_f64().max(0.008);
        let total = fresh.iter().skip(1).fold(Point::<f64, Logical>::from((0.0, 0.0)), |a, (_, d)| a + *d);
        let v = total.downscale(span);
        let (s, k) = self.focused_screen_ws();
        if let Some(ws) = self.wm.screens.get_mut(s).map(|sc| &mut sc.wss[k]) {
            let z = ws.shown_zoom();
            // (the canvas went the other way to the pointer)
            ws.fling = Some(Point::from((-v.x / z, -v.y / z)));
        }
    }

    /// a two-finger pan on a touchpad (Canvas): the canvas follows the fingers, coasting when
    /// they're lifted
    pub fn wm_finger_pan(&mut self, dx: f64, dy: f64, lifted: bool) -> bool {
        if self.wm.mode != Mode::Drift {
            return false;
        }
        if lifted {
            self.wm_pan_release();
        } else if dx != 0.0 || dy != 0.0 {
            self.wm_drag_pan(-dx, -dy);
        }
        true
    }

    /// the mouse wheel zooms the canvas about the pointer (Canvas, as DriftWM's: Super and the
    /// wheel anywhere, or the wheel on empty canvas); 10 % a notch, out to a tenth, in to 1
    pub fn wm_scroll_zoom(&mut self, v: f64) -> bool {
        let p = self.pointer.current_location();
        self.wm_zoom_at(p, v)
    }

    /// the canvas zoomed a step (v: as the wheel gives it, 15 a notch, down = out) about a point
    pub fn wm_zoom_at(&mut self, p: Point<f64, Logical>, v: f64) -> bool {
        if self.wm.mode != Mode::Drift || v == 0.0 {
            return false;
        }
        let Some(o) = self.space.output_under(p).next().cloned() else { return true };
        let Some((area, _)) = areas(&self.space, &o) else { return true };
        let Some(s) = self.wm.screens.iter().position(|x| x.name == o.name()) else { return true };
        let ws = self.wm.screens[s].ws_mut();
        let z_now = ws.shown_zoom();
        let cam_now = ws.shown_cam();
        let target = (ws.target_zoom() * 1.1f64.powf(-v / 15.0)).clamp(0.1, 1.0);
        if (target - ws.target_zoom()).abs() < 1e-6 {
            return true;
        }
        let sp = p - area.loc.to_f64();
        let cp = match ws.zoom_anchor {
            // (still zooming about the same place: the same canvas point)
            Some((osp, ocp)) if (osp.x - sp.x).abs() < 2.0 && (osp.y - sp.y).abs() < 2.0 => ocp,
            _ => cam_now + sp.downscale(z_now),
        };
        ws.fling = None;
        ws.zoom_anchor = Some((sp, cp));
        ws.zoom_view = Some(z_now);
        ws.zoom = target;
        ws.cam = cp - sp.downscale(target);
        if self.wm.anim_ms == 0 {
            ws.zoom_view = None;
            ws.zoom_anchor = None;
            ws.view = None;
            self.cam_relayout();
        }
        true
    }

    /// zoom steps by a key (Canvas): about the middle of the screen; "reset" back to 1
    fn zoom_key(&mut self, arg: &str) -> Result<(), String> {
        if self.wm.mode != Mode::Drift {
            return Ok(());
        }
        let (s, _) = self.focused_screen_ws();
        let name = self.wm.screens.get(s).map(|x| x.name.clone()).unwrap_or_default();
        let Some(o) = self.outputs().into_iter().find(|o| o.name() == name) else { return Ok(()) };
        let Some((area, _)) = areas(&self.space, &o) else { return Ok(()) };
        let mid = area.loc.to_f64() + area.size.to_f64().downscale(2.0).to_point();
        let v = match arg {
            "in" => -15.0,
            "out" => 15.0,
            _ => {
                let z = self.wm.screens[s].ws().target_zoom();
                15.0 * z.ln() / 1.1f64.ln()
            }
        };
        self.wm_zoom_at(mid, v);
        Ok(())
    }

    /// which window is under a point: Smithay's answer, or on a zoomed canvas the one drawn there
    /// (its box shrunk about its corner). Its location as Smithay's element_under gives it
    pub fn window_under(&self, pos: Point<f64, Logical>) -> Option<(WindowElement, Point<i32, Logical>)> {
        // (only the windows of the screen the pointer is on: one of the next screen's sticking
        // out past its edge isn't drawn here, and must not take the pointer or the focus (a
        // fullscreen game lost its keys as the pointer neared the edge, 12-11))
        let here = self.space.output_under(pos).next().map(|o| o.name());
        let mine = |e: &WindowElement| here.is_none() || e.home().is_none_or(|h| Some(h) == here);
        if let Some(z) = self.canvas_zoom_at(pos) {
            for e in self.space.elements().filter(|e| mine(e)).collect::<Vec<_>>().into_iter().rev() {
                let Some(at) = self.space.element_location(e) else { continue };
                let geo = SpaceElement::geometry(e);
                let local = (pos - at.to_f64()).downscale(z) + geo.loc.to_f64();
                if e.is_in_input_region(&local) {
                    return Some((e.clone(), at - geo.loc));
                }
            }
            return None;
        }
        // (as Smithay's element_under, front to back, the other screens' left out)
        for e in self.space.elements().filter(|e| mine(e)).collect::<Vec<_>>().into_iter().rev() {
            let Some(at) = self.space.element_location(e) else { continue };
            let geo = SpaceElement::geometry(e);
            let render_at = at - geo.loc;
            if e.is_in_input_region(&(pos - render_at.to_f64())) {
                return Some((e.clone(), render_at));
            }
        }
        None
    }

    /// a window's commit on the Canvas: the size it has now kept as its canvas size (placed again
    /// if it was placed at a guessed one)
    pub fn wm_size_seen(&mut self, surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface) {
        if self.wm.desk.on {
            if let Some(w) = self.wm.windows.values().find(|w| w.wl_surface().as_deref() == Some(surface)).cloned() {
                self.desk_size_seen(&w);
            }
            return;
        }
        if self.wm.mode != Mode::Drift {
            return;
        }
        let Some(w) = self.wm.windows.values().find(|w| w.wl_surface().as_deref() == Some(surface)).cloned() else { return };
        let size = w.geometry().size;
        if size.is_empty() {
            return;
        }
        let id = win_id(&w);
        let stale = self.wm.win(id).is_some_and(|x| !x.fullscreen && !x.minimized && (x.guessed || x.canvas.is_some_and(|c| c.size != size)));
        if stale {
            self.wm_resized(&w, size);
        }
    }

    /// the screen beside screen s that way (by where they are), or the next one round
    fn screen_toward(&self, s: usize, dir: &str) -> Option<usize> {
        let geo = |i: usize| {
            let n = &self.wm.screens.get(i)?.name;
            let o = self.space.outputs().find(|o| o.name() == *n)?;
            self.space.output_geometry(o)
        };
        let n = self.wm.screens.len();
        if n == 0 {
            return None;
        }
        if dir == "next" || dir == "prev" || dir == "previous" {
            let k = if dir == "next" { 1 } else { n - 1 };
            return Some((s + k) % n);
        }
        let (dx, dy) = match dir {
            "left" => (-1.0, 0.0),
            "right" => (1.0, 0.0),
            "up" => (0.0, -1.0),
            "down" => (0.0, 1.0),
            _ => return None,
        };
        let Some(me) = geo(s) else { return Some(s) };
        let mid = |g: Rectangle<i32, Logical>| (g.loc.x as f64 + g.size.w as f64 / 2.0, g.loc.y as f64 + g.size.h as f64 / 2.0);
        let (mx, my) = mid(me);
        let best = (0..n)
            .filter(|i| *i != s)
            .filter_map(|i| geo(i).map(|g| (i, mid(g))))
            .filter(|(_, (x, y))| (x - mx) * dx + (y - my) * dy > 0.0)
            .min_by(|a, b| {
                let d = |(x, y): (f64, f64)| (x - mx).powi(2) + (y - my).powi(2);
                d(a.1).total_cmp(&d(b.1))
            })
            .map(|x| x.0);
        Some(best.unwrap_or(s))
    }

    /// the pointer to the middle of a screen (focus or a window moved there by key)
    fn pointer_to_screen(&mut self, t: usize) {
        let Some(name) = self.wm.screens.get(t).map(|x| x.name.clone()) else { return };
        let Some(g) = self.space.outputs().find(|o| o.name() == name).and_then(|o| self.space.output_geometry(o)) else { return };
        let pos = g.loc.to_f64() + g.size.to_f64().downscale(2.0).to_point();
        let under = self.surface_under(pos);
        let pointer = self.pointer.clone();
        let serial = SERIAL_COUNTER.next_serial();
        let time = self.clock.now().as_millis();
        pointer.motion(self, under, &smithay::input::pointer::MotionEvent { location: pos, serial, time });
        pointer.frame(self);
        self.wm.pointer_on = Some(name);
    }

    /// a window over to screen t's workspace in view: dropped there (`at`: its box's corner on
    /// the desktop, kept), or by key (placed as a new one would be there)
    pub fn move_to_screen(&mut self, id: u64, t: usize, at: Option<Point<i32, Logical>>) {
        let Some((s, k, i)) = self.wm.find(id) else { return };
        if t >= self.wm.screens.len() || t == s {
            self.relayout();
            return;
        }
        let mut win = self.wm.screens[s].wss[k].wins.remove(i);
        let rest = self.wm.screens[s].wss[k].wins.iter().rev().find(|w| !w.minimized).map(|w| w.id);
        if self.wm.screens[s].wss[k].focus == Some(id) {
            self.wm.screens[s].wss[k].focus = rest;
        }
        let name = self.wm.screens[t].name.clone();
        let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
        let ta = self.wm.screens[t].active;
        let ws = &mut self.wm.screens[t].wss[ta];
        let size = self.wm.windows.get(&id).map(|w| w.geometry().size).unwrap_or_default();
        win.canvas = None;
        win.guessed = false;
        match (at, area) {
            (Some(at), Some(area)) => {
                let (cam, z) = (ws.shown_cam(), ws.shown_zoom());
                win.canvas = Some(Rectangle::new(
                    (((at.x - area.loc.x) as f64 / z + cam.x) as i32, ((at.y - area.loc.y) as f64 / z + cam.y) as i32).into(),
                    if size.is_empty() { win.natural } else { size },
                ));
                // (dragged in Tiling mode, a tile comes loose and floats, as on its own screen)
                if win.floating || self.wm.mode == Mode::Hypr {
                    win.floating = true;
                    win.float_rect = Some(Rectangle::new(at - area.loc, if size.is_empty() { win.natural } else { size }));
                }
            }
            _ => {
                // (by key: Canvas puts it in the view's middle or beside; floating: in the middle)
                if win.floating {
                    win.float_rect = None;
                }
            }
        }
        if !size.is_empty() {
            win.natural = size;
        }
        ws.focus = Some(id);
        ws.split_at = None;
        ws.wins.push(win);
        self.wm.screen = t;
        self.relayout();
        self.wm_focus(Some(id));
    }

    /// one Alt+Tab step: the next window (most recent first) focused at once, brought into view
    fn cycle_step(&mut self, d: i32) {
        if self.wm.cycle.is_none() {
            let mut list: Vec<u64> = Vec::new();
            if let Some(f) = self.wm.focused.filter(|f| self.wm.find(*f).is_some()) {
                list.push(f);
            }
            for id in self.wm.stack.iter().rev() {
                if !list.contains(id) && self.wm.win(*id).is_some_and(|x| !x.minimized) {
                    list.push(*id);
                }
            }
            let mut rest: Vec<u64> = self.wm.windows.keys().copied().filter(|id| !list.contains(id) && self.wm.win(*id).is_some_and(|x| !x.minimized)).collect();
            rest.sort();
            list.extend(rest);
            if list.len() < 2 {
                return;
            }
            self.wm.cycle = Some((list, 0, self.wm.stack.clone()));
        }
        let Some((list, idx, _)) = &mut self.wm.cycle else { return };
        let n = list.len() as i32;
        *idx = ((*idx as i32 + d).rem_euclid(n)) as usize;
        let id = list[*idx];
        tracing::debug!("alt-tab: {:?} at {} → {}", list, *idx, id);
        self.focus_reveal(id);
        if self.wm.anim_ms > 0 {
            self.wm.pulse.insert(id, Instant::now());
        }
    }

    /// Alt let go: the window picked is now the most recent, the rest as they were
    pub fn cycle_end(&mut self) {
        let Some((list, idx, mut stack)) = self.wm.cycle.take() else { return };
        tracing::debug!("alt-tab done: {:?}", list.get(idx));
        if let Some(id) = list.get(idx).copied() {
            stack.retain(|x| *x != id && self.wm.windows.contains_key(x));
            stack.push(id);
            self.wm.stack = stack;
        }
    }

    /// a window focused and shown: its workspace slid to, the Canvas view gliding over to it
    fn focus_reveal(&mut self, id: u64) {
        let Some((s, k, _)) = self.wm.find(id) else { return };
        if self.wm.screens[s].active != k {
            self.switch_workspace(s, k);
        }
        self.wm_focus(Some(id));
        if self.wm.mode == Mode::Drift && !self.wm.win(id).is_some_and(|x| x.fullscreen) {
            let name = self.wm.screens[s].name.clone();
            let area = self.outputs().into_iter().find(|o| o.name() == name).and_then(|o| areas(&self.space, &o)).map(|a| a.0);
            let ws = &mut self.wm.screens[s].wss[k];
            if let (Some(area), Some(r)) = (area, ws.get(id).and_then(|x| x.canvas)) {
                let z = ws.target_zoom();
                let v = Rectangle::<f64, Logical>::new(ws.cam, (area.size.w as f64 / z, area.size.h as f64 / z).into());
                let rf = r.to_f64();
                let inside = rf.loc.x >= v.loc.x && rf.loc.y >= v.loc.y && rf.loc.x + rf.size.w <= v.loc.x + v.size.w && rf.loc.y + rf.size.h <= v.loc.y + v.size.h;
                if !inside {
                    ws.fling = None;
                    ws.view = Some(ws.shown_cam());
                    ws.cam = Point::from((rf.loc.x + rf.size.w / 2.0 - v.size.w / 2.0, rf.loc.y + rf.size.h / 2.0 - v.size.h / 2.0));
                }
            }
        }
        self.relayout();
    }

    /// the zoom a window is drawn at (1: not on a zoomed canvas)
    pub fn window_zoom(&self, w: &WindowElement) -> f64 {
        if self.wm.mode != Mode::Drift {
            return 1.0;
        }
        let id = win_id(w);
        if self.wm.win(id).is_some_and(|x| x.fullscreen) {
            return 1.0;
        }
        self.wm.find(id).map_or(1.0, |(s, k, _)| self.wm.screens[s].wss[k].shown_zoom())
    }

    /// the zoom of the canvas under a point (None: not Canvas, or not zoomed)
    pub fn canvas_zoom_at(&self, pos: Point<f64, Logical>) -> Option<f64> {
        if self.wm.mode != Mode::Drift {
            return None;
        }
        let o = self.space.output_under(pos).next()?;
        let s = self.wm.screens.iter().position(|x| x.name == o.name())?;
        let z = self.wm.screens[s].ws().shown_zoom();
        ((z - 1.0).abs() > 1e-4).then_some(z)
    }

    /// each frame: Canvas views on their way glide on (a spring, as the windows' glides: quick,
    /// then slowing to rest)
    fn cam_tick(&mut self) {
        let dt = self.wm.cam_at.elapsed().as_secs_f64().min(0.05);
        self.wm.cam_at = Instant::now();
        let mut moved = false;
        let w = 10.0 / (self.wm.anim_ms.max(1) as f64 / 1000.0);
        let off = self.wm.anim_ms == 0 || self.wm.mode != Mode::Drift;
        for sc in &mut self.wm.screens {
            for ws in &mut sc.wss {
                // (coasting after a pan: slowing as DriftWM's does, gentle ones sooner)
                if let Some(v) = ws.fling {
                    let speed = (v.x * v.x + v.y * v.y).sqrt();
                    if speed < 15.0 / ws.shown_zoom() || self.wm.mode != Mode::Drift {
                        ws.fling = None;
                    } else {
                        ws.cam += v.upscale(dt);
                        let keep = coast_keep(speed * ws.shown_zoom()).powf(dt * 60.0);
                        ws.fling = Some(v.upscale(keep));
                        ws.view = None;
                        moved = true;
                    }
                }
                // (zooming: the zoom glides, the point under the pointer stays under it)
                if let Some(mut z) = ws.zoom_view {
                    if off {
                        ws.zoom_view = None;
                        ws.zoom_anchor = None;
                    } else {
                        let a = (ws.target_zoom() - z) * w * w - ws.zoom_v * 2.0 * w;
                        ws.zoom_v += a * dt;
                        z += ws.zoom_v * dt;
                        if (ws.target_zoom() - z).abs() < 0.0005 && ws.zoom_v.abs() < 0.01 {
                            ws.zoom_view = None;
                            ws.zoom_v = 0.0;
                            z = ws.target_zoom();
                        } else {
                            ws.zoom_view = Some(z.max(0.01));
                        }
                        if let Some((sp, cp)) = ws.zoom_anchor {
                            let c = cp - sp.downscale(z.max(0.01));
                            if ws.zoom_view.is_some() {
                                ws.view = Some(c);
                                ws.view_v = Point::from((0.0, 0.0));
                            } else {
                                ws.view = None;
                                ws.zoom_anchor = None;
                            }
                        }
                        moved = true;
                        continue;
                    }
                }
                let Some(mut x) = ws.view else { continue };
                if off {
                    ws.view = None;
                    continue;
                }
                let d = ws.cam - x;
                let a = d.upscale(w * w) - ws.view_v.upscale(2.0 * w);
                ws.view_v += a.upscale(dt);
                x += ws.view_v.upscale(dt);
                let left = ws.cam - x;
                if left.x.abs() < 0.3 && left.y.abs() < 0.3 && ws.view_v.x.abs() < 5.0 && ws.view_v.y.abs() < 5.0 {
                    ws.view = None;
                    ws.view_v = Point::from((0.0, 0.0));
                } else {
                    ws.view = Some(x);
                }
                moved = true;
            }
        }
        if moved {
            self.cam_relayout();
        }
    }

    /// the windows put where the view has them now, straight there (the view itself glides)
    fn cam_relayout(&mut self) {
        let anim = self.wm.anim_ms;
        self.wm.anim_ms = 0;
        self.relayout();
        self.wm.anim_ms = anim;
    }

    /// a window's fullscreen asked for by the window itself (a game, F11)
    pub fn wm_set_fullscreen(&mut self, w: &WindowElement, on: bool) {
        let id = win_id(w);
        if let Some(x) = self.wm.win_mut(id) {
            x.fullscreen = on;
        }
        self.relayout();
        self.size_ahead(id);
    }

    /// a window just given a new size by a key (fullscreen, maximise): its change shown from now,
    /// its old picture stretched until the app draws the new size (SizeAnim::ahead)
    fn size_ahead(&mut self, id: u64) {
        if self.wm.anim_ms == 0 || self.wm.growing { return; }
        let Some(w) = self.wm.windows.get(&id).cloned() else { return };
        if self.space.element_location(&w).is_none() || resizing_by_hand(&w) { return; }
        let size = SpaceElement::geometry(&w).size;
        let Some(to) = self.wm.places.values().flatten().find(|p| p.id == id && p.sized).map(|p| p.rect.size) else { return };
        if to == size || size.is_empty() || to.is_empty() { return; }
        let from = match self.wm.sizing.get(&id) { Some(a) => self.wm.size_now(a), None => size.to_f64() };
        self.wm.sizing.insert(id, SizeAnim { from, to, start: Instant::now(), ahead: true });
    }

    /// the cursor's look as a client set it: nothing for the layout (kept for symmetry)
    pub fn wm_cursor(&mut self, _c: &CursorImageStatus) {}

    // ── the IPC's picture ──

    /// the panels and backgrounds on each screen (wlr-layer-shell): their names, layers, places
    pub fn ipc_layers(&self) -> Value {
        let mut v = Vec::new();
        for o in self.outputs() {
            let map = layer_map_for_output(&o);
            for l in map.layers() {
                let g = map.layer_geometry(l).unwrap_or_default();
                v.push(json!({
                    "output": o.name(),
                    "namespace": l.namespace(),
                    "layer": format!("{:?}", l.layer()),
                    "x": g.loc.x, "y": g.loc.y, "w": g.size.w, "h": g.size.h,
                }));
            }
        }
        Value::Array(v)
    }

    pub fn ipc_outputs(&self) -> Value {
        let mut l = Vec::new();
        for o in self.outputs() {
            let geo = self.space.output_geometry(&o).unwrap_or_default();
            let (area, _) = areas(&self.space, &o).unwrap_or((geo, geo));
            let ws = self.wm.screens.iter().find(|s| s.name == o.name()).map(|s| format!("ws-{}-{}", s.name, s.active + 1));
            l.push(json!({
                "name": o.name(), "enabled": true, "focused": self.wm.screens.get(self.wm.screen).is_some_and(|s| s.name == o.name()),
                "position": { "x": geo.loc.x, "y": geo.loc.y },
                "logical_size": { "width": geo.size.w, "height": geo.size.h },
                "usable_area": { "x": area.loc.x, "y": area.loc.y, "width": area.size.w, "height": area.size.h },
                "scale": o.current_scale().fractional_scale(), "transform": format!("{:?}", o.current_transform()).to_lowercase(),
                "active_workspace": ws, "description": o.description(),
            }));
        }
        json!(l)
    }

    pub fn ipc_workspaces(&self) -> Value {
        let mut l = Vec::new();
        for (s, sc) in self.wm.screens.iter().enumerate() {
            for (k, ws) in sc.wss.iter().enumerate() {
                l.push(json!({
                    "id": format!("ws-{}-{}", sc.name, k + 1), "index": k + 1, "name": (k + 1).to_string(), "named": false,
                    "output": sc.name, "active": sc.active == k, "focused": s == self.wm.screen && sc.active == k, "urgent": false,
                    "focused_window": ws.focus.map(|f| format!("win-{f}")).unwrap_or_default(), "windows": ws.wins.len(),
                    "layout": self.wm.mode.name(),
                }));
            }
        }
        json!(l)
    }

    pub fn ipc_windows(&self) -> Value {
        let mut l = Vec::new();
        for (s, sc) in self.wm.screens.iter().enumerate() {
            for (k, ws) in sc.wss.iter().enumerate() {
                for w in &ws.wins {
                    let Some(e) = self.wm.windows.get(&w.id) else { continue };
                    let (title, app_id) = window_names(e);
                    let geo = self.space.element_geometry(e);
                    let visible = geo.is_some();
                    let r = geo
                        .map(|g| self.wm.anims.get(&w.id).map_or(g, |a| Rectangle::new(a.to + SpaceElement::geometry(e).loc, g.size)))
                        .or_else(|| self.wm.places.get(&sc.name).and_then(|p| p.iter().find(|p| p.id == w.id)).map(|p| p.rect))
                        .unwrap_or_default();
                    l.push(json!({
                        "id": format!("win-{}", w.id), "title": title, "app_id": app_id, "pid": window_pid(e, &self.display_handle),
                        "workspace": format!("ws-{}-{}", sc.name, k + 1), "output": sc.name,
                        "active": self.wm.focused == Some(w.id), "focused": ws.focus == Some(w.id) && s == self.wm.screen,
                        "floating": self.wm.mode == Mode::Drift || w.floating,
                        "fullscreen": w.fullscreen, "minimized": w.minimized, "urgent": false, "visible": visible,
                        "x": r.loc.x, "y": r.loc.y, "w": r.size.w, "h": r.size.h,
                        "xwayland": e.is_x11(),
                    }));
                }
            }
        }
        json!(l)
    }

    pub fn ipc_keyboard(&mut self) -> Value {
        let keyboard = self.seat.get_keyboard().unwrap();
        let (names, cur) = keyboard.with_xkb_state(self, |ctx| {
            let xkb = ctx.xkb().lock().unwrap();
            let names: Vec<String> = xkb.layouts().map(|l| xkb.layout_name(l).to_string()).collect();
            (names, xkb.active_layout().0)
        });
        json!({ "names": names, "current_index": cur })
    }

    /// what the IPC's subscribers are sent: each family that changed since it was last sent
    pub fn ipc_broadcast(&mut self) {
        if self.wm.ipc.subscribers.is_empty() {
            return;
        }
        let fams: [(&'static str, Value); 5] = [
            ("outputs", self.ipc_outputs()),
            ("workspaces", self.ipc_workspaces()),
            ("windows", self.ipc_windows()),
            ("keyboard_layout", self.ipc_keyboard()),
            ("mode", json!({ "mode": self.wm.mode.name() })),
        ];
        for (name, v) in fams {
            let t = v.to_string();
            if self.wm.ipc.sent.families.get(name) == Some(&t) {
                continue;
            }
            self.wm.ipc.sent.families.insert(name, t);
            self.wm.ipc.send_event(name, v);
        }
    }
}

/// a helper waited for, at most `limit` (then left to finish on its own, and waited for later
/// so it's never a zombie)
/// waited for, `limit` at most: true when it ended in time and well (else left to end by itself)
fn wait_for(mut ch: std::process::Child, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if let Ok(Some(st)) = ch.try_wait() {
            return st.success();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::spawn(move || ch.wait());
    false
}

/// the session's names reached systemd and the portals were made fresh (share_env): only then is
/// `monolith start --login` told it needn't do either itself
static PORTALS_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn libc_setsid() {
    extern "C" {
        fn setsid() -> i32;
    }
    unsafe {
        setsid();
    }
}

fn parse_win(s: &str) -> Result<u64, String> {
    s.trim().trim_start_matches("win-").parse().map_err(|_| format!("no window {s:?}"))
}

/// a window asked to close (an X11 one too)
pub fn close(w: &WindowElement) {
    if let Some(t) = w.0.toplevel() {
        t.send_close();
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        let _ = x.close();
    }
}

/// a dialog or a window of fixed size: floats in Hyprland mode, as Hyprland does by default
pub fn is_dialog_pub(w: &WindowElement) -> bool {
    is_dialog(w)
}

fn is_dialog(w: &WindowElement) -> bool {
    if let Some(t) = w.0.toplevel() {
        if t.parent().is_some() {
            return true;
        }
        let (min, max) = with_states(t.wl_surface(), |st| {
            let c = *st.cached_state.get::<smithay::wayland::shell::xdg::SurfaceCachedState>().current();
            (c.min_size, c.max_size)
        });
        return max.w > 0 && max.h > 0 && min == max;
    }
    // (an X11 window: a dialog, a splash or a tool window by its type, one with a parent, or one
    // that can't be resized (Steam's "Starting game" box). They were never dialogs here, so in
    // the tiling layouts they were stretched to a whole tile)
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        use smithay::xwayland::xwm::WmWindowType as T;
        if x.is_transient_for().is_some() || x.is_popup() {
            return true;
        }
        if matches!(x.window_type(), Some(T::Dialog | T::Utility | T::Splash | T::Toolbar)) {
            return true;
        }
        if let (Some(a), Some(b)) = (x.min_size(), x.max_size()) {
            return a.w > 0 && a.h > 0 && a == b;
        }
    }
    false
}

pub fn window_names(w: &WindowElement) -> (String, String) {
    if let Some(t) = w.0.toplevel() {
        return with_states(t.wl_surface(), |st| {
            st.data_map
                .get::<XdgToplevelSurfaceData>()
                .map(|d| {
                    let g = d.lock().unwrap();
                    (g.title.clone().unwrap_or_default(), g.app_id.clone().unwrap_or_default())
                })
                .unwrap_or_default()
        });
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        return (x.title(), x.class());
    }
    (String::new(), String::new())
}

fn window_pid(w: &WindowElement, dh: &smithay::reexports::wayland_server::DisplayHandle) -> Option<i32> {
    if let Some(t) = w.0.toplevel() {
        use smithay::reexports::wayland_server::Resource;
        let c = t.wl_surface().client()?;
        return c.get_credentials(dh).ok().map(|c| c.pid);
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        return x.pid().map(|p| p as i32);
    }
    None
}

/// a window being resized by hand right now (a drag at its edge): its size follows the pointer
fn resizing_by_hand(w: &WindowElement) -> bool {
    let Some(surface) = w.wl_surface() else { return false };
    smithay::wayland::compositor::with_states(&surface, |states| {
        states
            .data_map
            .get::<std::cell::RefCell<crate::shell::SurfaceData>>()
            .is_some_and(|d| !matches!(d.borrow().resize_state, crate::shell::ResizeState::NotResizing))
    })
}

/// where the last picked mode is kept: ~/.local/state/bedrock/mode ("<mode> <the config's mode
/// then>", "-" when the config had none)
fn mode_file() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("bedrock/mode")
}

fn saved_mode() -> Option<(Mode, String)> {
    let t = std::fs::read_to_string(mode_file()).ok()?;
    let mut it = t.split_whitespace();
    let m = Mode::parse(it.next()?)?;
    Some((m, it.next().unwrap_or("-").to_string()))
}

fn save_mode(m: Mode, conf: Option<Mode>) {
    let f = mode_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&f, format!("{} {}\n", m.name(), conf.map_or("-", |c| c.name())));
}

/// how much of a coasting canvas's speed is kept each 60th of a second (DriftWM's curve at its
/// default drift, 0.5: gentle pans stop soon, hard flings coast on)
fn coast_keep(speed: f64) -> f64 {
    let fling = 0.05 * (2.3f64 / 0.05).powf(0.5);
    let t = (speed / 2500.0).min(1.0);
    let half = fling * 0.28f64.powf(1.0 - t);
    0.5f64.powf(1.0 / (60.0 * half)).min(0.995)
}
