//! Settings as an app (Appearance → Settings window → "Opens as"): the same window as the menu's,
//! drawn the same way, but a window of the desktop's: it's in Alt+Tab and on the dock, is tiled,
//! moved, sent to another workspace and closed like any other, and stays when a menu opens or you
//! click past it. In this shell's own program: another one would hold its fonts and icons twice.

use super::*;
use smithay_client_toolkit::reexports::protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;
use smithay_client_toolkit::shell::xdg::window::{Window, WindowConfigure, WindowDecorations};

/// its name: the launcher's entry has it too, so its icon and title are found
pub const ID: &str = "monolith-settings";

/// it fills its screen: its sides aren't for sizing it, and a double click takes it back
pub static MAX: AtomicBool = AtomicBool::new(false);

static DUE: AtomicBool = AtomicBool::new(false);

/// how you want it (menus.settingsAs)
pub fn wanted() -> bool { settings::current()["menus"]["settingsAs"].as_str() == Some("app") }

/// the size it's drawn at in a window of `given`, and how much smaller it's shown: a narrow tile
/// shows the whole page smaller, not a part of it
pub fn fit(given: (u32, u32), least: (u32, u32)) -> ((u32, u32), f32) {
    let k = (given.0 as f32 / least.0 as f32).min(given.1 as f32 / least.1 as f32).clamp(0.25, 1.0);
    (((given.0 as f32 / k).round() as u32, (given.1 as f32 / k).round() as u32), k)
}

/// its corners filled with what's next to them, at most `r` px of each: the desktop rounds a window
/// (or doesn't) and draws the edge round it, and the menu's own round corners left holes there.
/// From where the window's own edge ends: as far in as it still gets more solid
pub fn square(px: &mut [u8], w: usize, h: usize, r: usize) {
    let r = r.min(w / 2).min(h / 2);
    for y in (0..r).chain(h - r..h) {
        let row = &mut px[y * w * 4..(y + 1) * w * 4];
        for right in [false, true] {
            let at = |x: usize| if right { w - 1 - x } else { x } * 4;
            let Some(e) = (0..r.saturating_sub(2)).find(|x| row[at(*x) + 3] > 0 && row[at(*x) + 3] as u16 + 3 >= row[at(x + 1) + 3].max(row[at(x + 2) + 3]) as u16) else { continue };
            let c: [u8; 4] = row[at(e)..at(e) + 4].try_into().unwrap();
            for x in 0..e { row[at(x)..at(x) + 4].copy_from_slice(&c); }
        }
    }
}

impl App {
    /// Settings is open, as a menu (`true`) or as an app
    pub(super) fn settings_open(&self, menu: bool) -> bool {
        self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none() && w.p.layer.win().is_none() == menu)
    }
    /// it's the app with the keyboard
    pub(super) fn settings_app_typed(&self) -> bool { self.settings_open(false) && self.settings_win.as_ref().is_some_and(|w| self.kb_on.as_ref() == Some(w.p.layer.wl_surface())) }
    fn settings_app_is(&self, w: &Window) -> bool { self.settings_win.as_ref().is_some_and(|s| s.p.layer.win() == Some(w)) }

    /// its window made, on the way (it's drawn once the desktop has given it a size)
    pub(super) fn settings_app_panel(&mut self, output: &wl_output::WlOutput) -> Option<(Panel, (u32, u32))> {
        let (mut p, screen) = self.settings_panel(output);
        let xdg = self.xdg.as_ref()?;
        let win = xdg.create_window(self.compositor.create_surface(&self.qh), WindowDecorations::RequestServer, &self.qh);
        win.set_title(i18n::tr("Settings"));
        win.set_app_id(ID);
        win.set_min_size(Some((480, 360)));
        win.commit();
        let surface = win.wl_surface();
        // (nothing of a menu's: its place, its cover, its shadow, its way in and out)
        p.gone();
        self.zooms.retain(|z| z.0 != *p.layer.wl_surface());
        self.glass_at.remove(&p.layer.wl_surface().id());
        p.blur = self.blur.as_ref().filter(|_| self.bar_blur).map(|m| m.get_background_effect(surface, &self.qh, ()));
        p.viewport = self.viewporter.get().ok().map(|v| v.get_viewport(surface, &self.qh, ()));
        (p.zoom, p.timing, p.join, p.jd, p.framed) = (1.0, (0.0, 0.0), None, None, false);
        // (the layers a menu needs: made, never shown. Shown, the cover took the clicks past the window)
        // (a size all the same: Hyprland throws out a program that shows one without)
        let bare = |a: &App| {
            let l = a.layer_shell.create_layer_surface(&a.qh, a.compositor.create_surface(&a.qh), Layer::Overlay, Some("monolith-native-cover"), Some(output));
            l.set_size(1, 1);
            l
        };
        p.cover = bare(self);
        p.layer = shadow::Placed::window(bare(self), win);
        Some((p, screen))
    }

    /// one of the layers made and never shown: Hyprland gives those a size too. Answered with a
    /// picture, it ended the whole shell (#121)
    pub(super) fn settings_app_unused(&self, layer: &LayerSurface) -> bool {
        self.settings_win.as_ref().is_some_and(|w| w.p.layer.win().is_some() && (&w.p.cover == layer || &w.p.layer == layer))
    }

    /// the desktop gave it a size (none: its own)
    pub(super) fn settings_app_sized(&mut self, win: &Window, c: &WindowConfigure) -> bool {
        if !self.settings_app_is(win) { return false; }
        MAX.store(c.is_maximized() || c.is_fullscreen(), Ordering::Relaxed);
        let least = (prefs::least(&mut self.painter), 560);
        let Some(w) = self.settings_win.as_mut() else { return true };
        let shown = ((w.p.size.0 as f32 * w.p.zoom).round() as u32, (w.p.size.1 as f32 * w.p.zoom).round() as u32);
        let given = (c.new_size.0.map_or(shown.0, |v| v.get()).max(200), c.new_size.1.map_or(shown.1, |v| v.get()).max(150));
        let (size, k) = fit(given, least);
        // (held by a side: drawn the light way until it's let go, as the menu is (resize.rs))
        let held = c.is_resizing();
        let let_go = resize::HELD.swap(held, Ordering::Relaxed) && !held;
        let first = !w.p.configured;
        w.p.configured = true;
        // (nothing new to draw: said all the same, the desktop waits for it before the next size)
        if !first && !let_go && (size, k) == (w.p.size, w.p.zoom) { if !DUE.load(Ordering::Relaxed) { w.p.layer.commit(); } return true; }
        (w.p.size, w.p.zoom, w.p.still) = (size, k, None);
        w.p.scan.clear();
        w.p.fade.reset();
        (w.base, w.page_from, w.st.chrome) = (Vec::new(), None, None);
        let s = w.p.layer.wl_surface().clone();
        if let Some(v) = &w.p.viewport { v.set_destination(given.0 as i32, given.1 as i32); }
        self.zooms.retain(|z| z.0.is_alive() && z.0 != s);
        if k < 1.0 { self.zooms.push((s, k as f64)); }
        set_blur(&mut w.p, &self.compositor, 0);
        // (a drag brings dozens of sizes at once: only the last is drawn, with the screen's next frame)
        if first { self.in_frame = true; self.draw_settings(); self.in_frame = false; }
        else if !DUE.swap(true, Ordering::Relaxed) { self.handle.insert_idle(|app: &mut App| { DUE.store(false, Ordering::Relaxed); app.draw_settings(); }); }
        true
    }

    /// on another screen, or the same at another scale
    pub(super) fn settings_app_on(&mut self, surface: &wl_surface::WlSurface, output: Option<&wl_output::WlOutput>, scale: Option<i32>) {
        let Some(w) = self.settings_win.as_mut().filter(|w| w.p.layer.win().is_some() && w.p.layer.wl_surface() == surface) else { return };
        if let Some(o) = output { w.p.output = o.clone(); }
        let sc = scale.or_else(|| output.and_then(|o| self.outputs.info(o)).map(|i| i.scale_factor)).unwrap_or(w.p.scale).max(1);
        if sc != w.p.scale { w.p.scale = sc; w.st.chrome = None; self.draw_settings(); }
    }

    /// the other way picked while it's open: it closes and comes back that way, where it was
    pub(super) fn settings_as_picked(&mut self) {
        if self.settings_win.is_none() || self.settings_open(false) == wanted() { return; }
        self.quit_settings();
        self.handle.insert_idle(|app: &mut App| {
            let Some(o) = app.settings_win.as_ref().map(|w| w.p.output.clone()).or_else(|| app.focused_output()) else { return };
            app.show_settings(&o, "");
        });
    }

    /// asked to go by the desktop
    pub(super) fn settings_app_close(&mut self, win: &Window) { if self.settings_app_is(win) { resize::HELD.store(false, Ordering::Relaxed); self.quit_settings(); } }

    /// in front, with the keyboard
    pub(super) fn settings_app_front(&self) {
        if let Some(w) = self.niri.windows_of(ID).first() { focus_any(*w); }
    }

    /// a press on it where nothing is: a side or a corner sizes it, the rest of its top moves it, as
    /// a title bar does (twice: as big as the screen, and back). True: it was that
    pub(super) fn settings_app_held(&mut self, e: &PointerEvent) -> bool {
        let PointerEventKind::Press { button: 0x110, serial, .. } = e.kind else { return false };
        if self.settings_win.as_ref().is_none_or(|w| w.p.closing.is_some() || w.p.layer.wl_surface() != &e.surface) || !self.settings_open(false) { return false; }
        let (x, y) = e.position;
        let edge = self.size_edge(&e.surface.id(), x, y);
        let free = matches!(self.settings_hit(x, y), None | Some(prefs::Hit::Over(_)));
        let Some((win, seat)) = self.settings_win.as_ref().and_then(|w| w.p.layer.win()).zip(self.seat.as_ref()) else { return false };
        if edge != 0 {
            let to = match (edge & resize::LEFT != 0, edge & resize::RIGHT != 0, edge & resize::TOP != 0, edge & resize::BOTTOM != 0) {
                (true, _, true, _) => ResizeEdge::TopLeft, (_, true, true, _) => ResizeEdge::TopRight, (true, _, _, true) => ResizeEdge::BottomLeft, (_, true, _, true) => ResizeEdge::BottomRight,
                (true, ..) => ResizeEdge::Left, (_, true, ..) => ResizeEdge::Right, (_, _, true, _) => ResizeEdge::Top, _ => ResizeEdge::Bottom,
            };
            win.resize(seat, serial, to);
            return true;
        }
        if !free || y > 54.0 { return false; }
        static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        let twice = LAST.lock().is_ok_and(|mut l| l.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(400)));
        if twice { if MAX.load(Ordering::Relaxed) { win.unset_maximized(); } else { win.set_maximized(); } } else { win.move_(seat, serial); }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_narrow_tile_shows_the_whole_page_smaller() {
        assert_eq!(super::fit((1180, 760), (900, 560)), ((1180, 760), 1.0));
        let ((w, h), k) = super::fit((450, 800), (900, 560));
        assert_eq!((w, h, k), (900, 1600, 0.5));
    }
    #[test]
    fn its_corners_are_filled_from_beside_them() {
        let (w, h, r) = (24usize, 20usize, 8usize);
        // (a window of 7s with round corners and a soft edge, something of its own (9) near a corner)
        let mut px = vec![7u8; w * h * 4];
        for p in px.chunks_exact_mut(4) { p[3] = 200; }
        px[(2 * w + 7) * 4] = 9;
        for y in 0..5 { for x in 0..5 - y { for at in [y * w + x, y * w + w - 1 - x] { px[at * 4..at * 4 + 4].fill(if x == 4 - y { 3 } else { 0 }); } } }
        super::square(&mut px, w, h, r);
        assert!(px.chunks_exact(4).enumerate().all(|(i, p)| p[3] == 200 && (p[0] == 7 || i == 2 * w + 7 && p[0] == 9)));
    }
}
