use std::{cell::RefCell, os::unix::io::OwnedFd};

use smithay::{
    desktop::{space::SpaceElement, Window},
    input::pointer::Focus,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER},
    wayland::{
        compositor::with_states,
        selection::{
            data_device::{
                clear_data_device_selection, current_data_device_selection_userdata,
                request_data_device_client_selection, set_data_device_selection,
            },
            primary_selection::{
                clear_primary_selection, current_primary_selection_userdata,
                request_primary_client_selection, set_primary_selection,
            },
            SelectionTarget,
        },
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{
        xwm::{Reorder, ResizeEdge as X11ResizeEdge, XwmId},
        X11Surface, X11Wm, XwmHandler,
    },
};
use tracing::{error, trace};

use crate::{focus::{KeyboardFocusTarget, PointerFocusTarget}, state::Backend, AnvilState};

use super::{
    place_new_window, FullscreenSurface, PointerMoveSurfaceGrab, PointerResizeSurfaceGrab, ResizeData,
    ResizeState, SurfaceData, TouchMoveSurfaceGrab, WindowElement,
};

#[derive(Debug, Default)]
struct OldGeometry(RefCell<Option<Rectangle<i32, Logical>>>);
impl OldGeometry {
    pub fn save(&self, geo: Rectangle<i32, Logical>) {
        *self.0.borrow_mut() = Some(geo);
    }

    pub fn restore(&self) -> Option<Rectangle<i32, Logical>> {
        self.0.borrow_mut().take()
    }
}

impl<BackendData: Backend> XWaylandShellHandler for AnvilState<BackendData> {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland_shell_state
    }
}

impl<BackendData: Backend> XwmHandler for AnvilState<BackendData> {
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        self.xwm.as_mut().unwrap()
    }

    // (what an Xwayland that ended left behind still comes in: a paste half way, a last commit)
    fn xwm_there(&self, xwm: XwmId) -> bool {
        self.xwm.as_ref().is_some_and(|x| x.id() == xwm)
    }

    // (Xwayland ended, a crash of its own: its windows never say they're gone. They stayed in the layout,
    // see-through, nothing could close them, and no X11 app opened again till the next login)
    fn disconnected(&mut self, xwm: XwmId) {
        self.handle.insert_idle(move |data| {
            if data.xwm.as_ref().is_none_or(|x| x.id() != xwm) {
                return;
            }
            tracing::error!("Xwayland ended: its windows are closed");
            // (what an X11 app had copied went with it: still offered, it pasted nothing)
            data.cleared_selection(xwm, SelectionTarget::Clipboard);
            data.cleared_selection(xwm, SelectionTarget::Primary);
            data.xwm = None;
            data.xdisplay = None;
            data.xclient = None;
            data.x11_scale = 1.0;
            data.xout = None;
            let gone: Vec<WindowElement> = data.wm.windows.values().chain(data.space.elements()).filter(|w| w.0.x11_surface().is_some()).cloned().collect();
            data.wm.sats.clear();
            for w in &gone {
                if data.wm.windows.contains_key(&crate::wm::win_id(w)) {
                    data.wm_remove(w);
                } else {
                    data.space.unmap_elem(w);
                }
            }
            data.focus_heal();
            crate::redraw::dirty();
            data.x_again();
        });
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}
    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, window: X11Surface) {
        let _slow = crate::slow::span("an X11 window opened");
        let _ = window.set_mapped(true);
        // (asked for fullscreen before it showed (_NET_WM_STATE set before the map, as most games
        // and Wine do): fullscreen as it comes. It came up as a small floating window. What it
        // set on itself is read here: only a request sent as a message was known, so a Wine
        // game's fullscreen was missed and it came up as a tile, drawn for the whole screen)
        let _ = window.read_initial_net_state();
        let wants_full = window.is_fullscreen();
        let window = WindowElement(Window::new_x11_window(window));
        window.set_ssd(false);
        // (a game's bar or pop-up that places itself: not the layout's)
        if self.sat_add(&window) {
            return;
        }
        self.wm_add(window.clone());
        self.wm_app_rule(&window);
        if wants_full {
            self.wm_set_fullscreen(&window, true);
        }
    }

    fn property_notify(&mut self, _xwm: XwmId, window: X11Surface, property: smithay::xwayland::xwm::WmWindowProperty) {
        use smithay::xwayland::xwm::WmWindowProperty as P;
        if matches!(property, P::NormalHints | P::WindowType | P::TransientFor) {
            self.wm_x11_hints(&window);
        }
        // (it says only now that it never wants the keys)
        if matches!(property, P::UserTime | P::MotifHints) && window.refuses_keys() && window.is_above() {
            self.sat_turned(&window);
        }
        // (it flashes, the older way of asking for you: GTK, SDL and Wine)
        if matches!(property, P::Hints) {
            if let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(&window)).map(|(i, _)| *i) {
                let on = window.hints().is_some_and(|h| h.urgent);
                if on || self.wm.attention.contains(&id) {
                    self.wm_attention(id, on);
                }
            }
        }
        // (a new title: the bar and Alt+Tab told (#45); a new class, the app's name, too (#930))
        if matches!(property, P::Title | P::Class) {
            self.wm.ipc_dirty = true;
            if let Some(e) = self.wm.windows.values().find(|e| e.0.x11_surface() == Some(&window)).cloned() {
                self.wm_title_changed(&e);
            }
        }
    }

    fn above_changed(&mut self, _xwm: XwmId, window: X11Surface) {
        self.sat_turned(&window);
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, window: X11Surface) {
        // (the one X11 apps find when they drag over a Wayland window (crate::xout): nothing to see)
        if window.window_id() == crate::xout::WINDOW.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let location = window.geometry().loc;
        let window = WindowElement(Window::new_x11_window(window));
        // (shown, not made the active one: a menu or a tooltip of a game took "active" from the game
        // itself, and nothing gave it back when it went. Wine games go by it: osu! took itself for
        // in the background, 30 frames a second, until it was clicked)
        self.space.map_element(window, location, false);
        self.menus_over_full();
        self.restack();
    }

    fn unmapped_window(&mut self, _xwm: XwmId, window: X11Surface) {
        let maybe = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window))
            .cloned();
        let managed = self.wm.windows.values().find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window)).cloned();
        if self.sat_remove(&window) {
            // (not the layout's: nothing to close up)
        } else if let Some(elem) = managed {
            self.wm_remove(&elem);
        } else if let Some(elem) = maybe {
            self.space.unmap_elem(&elem)
        }
        if !window.is_override_redirect() {
            let _ = window.set_mapped(false);
        }
        // (a menu that had the keys, or took X's own focus, is hidden, not destroyed: they go back
        // to the app's window now, not at the next click)
        self.focus_heal();
        if let Some(KeyboardFocusTarget::Window(w)) = self.seat.get_keyboard().and_then(|k| k.current_focus()) {
            if let Some(x) = w.x11_surface().filter(|x| **x != window) {
                x.take_input_focus();
            }
        }
    }

    /// X's own focus went to a window that isn't the one with the keys: put back there. An app
    /// told it has the keys takes them itself, a moment later, and by then you may have gone on to
    /// another one: that one was the active window, and what you typed went to the first. An app
    /// moving it between its own windows is left to it (Steam, Wine)
    fn focus_moved(&mut self, _xwm: XwmId, window: X11Surface) {
        let Some(KeyboardFocusTarget::Window(w)) = self.seat.get_keyboard().and_then(|k| k.current_focus()) else { return };
        let Some(x) = w.x11_surface().filter(|x| **x != window && x.alive()) else { return };
        // (the same class alone doesn't make it the same app: two terminals)
        if self.x_grab.is_some() || crate::sats::kin(x, &window).is_some_and(|k| k != 2) || crate::sats::kin(&window, x).is_some_and(|k| k != 2) {
            return;
        }
        if !self.wm.windows.values().any(|e| e.0.x11_surface() == Some(&window)) {
            return;
        }
        // (one that takes it back every time: a few tries, not a fight for ever)
        let now = std::time::Instant::now();
        let tries = self.wm.x_back.filter(|(t, _)| now.duration_since(*t).as_secs() < 2).unwrap_or((now, 0));
        if tries.1 >= 8 {
            return;
        }
        self.wm.x_back = Some((tries.0, tries.1 + 1));
        x.take_input_focus();
    }

    fn destroyed_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    // (its own minimise button: on the desktop to the taskbar, as a Wayland app's (#525))
    fn minimize_request(&mut self, _xwm: XwmId, window: X11Surface) {
        let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(&window)).map(|(i, _)| *i) else { return };
        if self.wm.desk.on {
            let _ = self.wm_action(&format!("window-minimize {id}"));
        } else {
            // (nothing is minimised among tiles, and it's told so: it stood there taking itself for minimised,
            // drawing nothing. A game does it when you go elsewhere: its wish then, till you're back on it)
            let _ = window.set_minimized(self.wm.focused != Some(id));
        }
    }

    fn unminimize_request(&mut self, _xwm: XwmId, window: X11Surface) {
        if let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(&window)).map(|(i, _)| *i) {
            if self.wm.win(id).is_some_and(|x| x.minimized) {
                self.wm_focus(Some(id));
            } else {
                let _ = window.set_minimized(false);
            }
        }
    }

    // (a click on its notification or its tray icon, a link opened in one that runs already: gone to, as
    // a Wayland app with a token is. Not from under what you're typing in or playing: then it asks)
    fn activate_request(&mut self, _xwm: XwmId, window: X11Surface, by_user: bool) {
        let Some((id, w)) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(&window)).map(|(i, w)| (*i, w.clone())) else { return };
        if self.wm.focused == Some(id) {
            return;
        }
        if by_user || self.wm_may_come_forward(&w) {
            self.window_forward(id);
        } else {
            self.wm_attention(id, true);
        }
    }

    fn fullscreen_place(&mut self, _xwm: XwmId, window: X11Surface, at: Point<i32, Logical>) {
        self.wm_x11_full_on(&window, at);
    }

    fn attention_request(&mut self, _xwm: XwmId, window: X11Surface, on: bool) {
        if let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.x11_surface() == Some(&window)).map(|(i, _)| *i) {
            self.wm_attention(id, on);
        }
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        ax: Option<i32>,
        ay: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        // (a game's own bar or pop-up, moved along with its window)
        if self.sat_moves(&window, (ax, ay), (w, h)) {
            return;
        }
        if self.wm_x11_own_place(&window, ax, ay, w, h) {
            return;
        }
        // (a window the layout sizes (a tile, fullscreen, maximised): it stays as the layout has
        // it, and is told so again. It was given whatever size it asked for, so a game that
        // asked for its resolution's size sat that big in a corner of its tile or of the screen,
        // while Bedrock still took it for the tile's size)
        // A floating one may have the size it asks for, and the layout keeps it: it was given it
        // and the next layout (a click on another window) took it back, so a game that changed
        // its resolution was drawn for the new size in a window of the old one
        if self.wm_x11_own_size(&window, w, h) {
            return;
        }
        // we just set the new size, but don't let windows move themselves around freely
        let mut geo = window.geometry();
        if let Some(w) = w {
            geo.size.w = w as i32;
        }
        if let Some(h) = h {
            geo.size.h = h as i32;
        }
        let _ = window.configure(geo);
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _above: Option<u32>,
    ) {
        let Some(elem) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window))
            .cloned()
        else {
            return;
        };
        // (held by the pointer, or one that places itself: where it is now is known already, and this
        // may be word of a place it has left since)
        if elem.decoration_state().held || self.is_sat(&elem) {
            return;
        }
        // (a window with Bedrock's title bar: its own part is told to sit under the bar, and the
        // whole is mapped from the bar's top; it went down by a bar each time (#529))
        let bar = if self.wm.windows.contains_key(&crate::wm::win_id(&elem)) { crate::desk::bar_h(&elem) } else { 0 };
        self.space.map_element(elem, geometry.loc - smithay::utils::Point::from((0, bar)), false);
        // (mapping it again raised it: an X11 window resizing itself came up over floating
        // windows and dialogs. The layout's order again)
        self.restack();
        // TODO: We don't properly handle the order of override-redirect windows here,
        //       they are always mapped top and then never reordered.
    }

    fn maximize_request(&mut self, _xwm: XwmId, window: X11Surface) {
        // (a window of the layout's: maximised as Bedrock's own are (Desktop mode), else told it
        // isn't. It was made the whole screen's size behind the layout's back, under the panels,
        // and the next layout took it back while the app still said maximised (#26, #527))
        if self.wm_x11_max_request(&window, true) {
            return;
        }
        self.maximize_request_x11(&window);
    }

    fn unmaximize_request(&mut self, _xwm: XwmId, window: X11Surface) {
        // (back to the size it had, its own part: the frame's box was handed to it (#528))
        if self.wm_x11_max_request(&window, false) {
            return;
        }
        let Some(elem) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window))
            .cloned()
        else {
            return;
        };

        let _ = window.set_maximized(false);
        if let Some(old_geo) = window
            .user_data()
            .get::<OldGeometry>()
            .and_then(|data| data.restore())
        {
            let _ = window.configure(old_geo);
            self.space.map_element(elem, old_geo.loc, false);
            self.restack();
        }
    }

    fn fullscreen_request(&mut self, _xwm: XwmId, window: X11Surface) {
        // (the layout's, as a Wayland window's: Anvil's own way marked the screen alone, and the
        // next layout cleared it, so the bar, the frame and the dock took the pointer over a
        // fullscreen game again: its cursor stuck at their edge, #game-cursor)
        if let Some(elem) = self.wm.windows.values().find(|e| e.0.x11_surface() == Some(&window)).cloned() {
            let _ = window.set_fullscreen(true);
            self.wm_x11_full_go(crate::wm::win_id(&elem));
            self.wm_set_fullscreen(&elem, true);
            return;
        }
        if let Some(elem) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window))
        {
            let outputs_for_window = self.space.outputs_for_element(elem);
            // (not on a screen yet: the first one. None plugged in right now: nothing to fill)
            let Some(output) = outputs_for_window.first().or_else(|| self.space.outputs().next()) else { return };
            let Some(geometry) = self.space.output_geometry(output) else { return };

            let _ = window.set_fullscreen(true);
            elem.set_ssd(false);
            let _ = window.configure(geometry);
            output.user_data().insert_if_missing(FullscreenSurface::default);
            output
                .user_data()
                .get::<FullscreenSurface>()
                .unwrap()
                .set(elem.clone());
            trace!("Fullscreening: {:?}", elem);
        }
    }

    fn unfullscreen_request(&mut self, _xwm: XwmId, window: X11Surface) {
        if let Some(elem) = self.wm.windows.values().find(|e| e.0.x11_surface() == Some(&window)).cloned() {
            let _ = window.set_fullscreen(false);
            self.wm_set_fullscreen(&elem, false);
            return;
        }
        if let Some(elem) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window))
        {
            let _ = window.set_fullscreen(false);
            elem.set_ssd(!window.is_decorated());
            if let Some(output) = self.space.outputs().find(|o| {
                o.user_data()
                    .get::<FullscreenSurface>()
                    .and_then(|f| f.get())
                    .map(|w| &w == elem)
                    .unwrap_or(false)
            }) {
                trace!("Unfullscreening: {:?}", elem);
                output.user_data().get::<FullscreenSurface>().unwrap().clear();
                let _ = window.configure(self.space.element_bbox(elem));
                self.backend_data.reset_buffers(output);
            }
        }
    }

    fn resize_request(&mut self, _xwm: XwmId, window: X11Surface, _button: u32, edges: X11ResizeEdge) {
        // luckily anvil only supports one seat anyway...
        // (a request come late, the button already let go: no drag to resize with, so nothing.
        // It unwrapped here, and a quick press on a window's edge could end the session (#531))
        let Some(start_data) = self.pointer.grab_start_data() else { return };

        let Some(element) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == &window))
        else {
            return;
        };

        if !self.wm_can_size(element) { return; }
        let geometry = element.geometry();
        let Some(loc) = self.space.element_location(element) else { return };
        let (initial_window_location, initial_window_size) = (loc, geometry.size);

        // (hidden in the same moment: no surface to resize)
        let Some(surface) = element.wl_surface() else { return };
        with_states(&surface, move |states| {
            states.data_map.insert_if_missing(|| RefCell::new(SurfaceData::default()));
            states
                .data_map
                .get::<RefCell<SurfaceData>>()
                .unwrap()
                .borrow_mut()
                .resize_state = ResizeState::Resizing(ResizeData {
                edges: edges.into(),
                initial_window_location,
                initial_window_size,
            });
        });

        let grab = PointerResizeSurfaceGrab {
            start_data,
            window: element.clone(),
            edges: edges.into(),
            initial_window_location,
            initial_window_size,
            last_window_size: initial_window_size,
        };

        let pointer = self.pointer.clone();
        pointer.set_grab(self, grab, SERIAL_COUNTER.next_serial(), Focus::Clear);
    }

    fn move_request(&mut self, _xwm: XwmId, window: X11Surface, _button: u32) {
        // (a tile: picked up and dropped back into the layout, as a Wayland one's)
        if let Some(w) = self.wm.windows.values().find(|e| e.0.x11_surface() == Some(&window)).cloned().filter(|w| self.wm_is_tile(w)) {
            if let Some(sd) = self.pointer.grab_start_data() {
                self.wm_tile_drag(&w, sd.button, sd.location, SERIAL_COUNTER.next_serial());
            }
            return;
        }
        self.move_request_x11(&window)
    }

    fn allow_selection_access(&mut self, xwm: XwmId, _selection: SelectionTarget) -> bool {
        if let Some(keyboard) = self.seat.get_keyboard() {
            // check that an X11 window is focused
            if let Some(KeyboardFocusTarget::Window(w)) = keyboard.current_focus() {
                if let Some(surface) = w.x11_surface() {
                    if surface.xwm_id() == Some(xwm) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn send_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_type: String, fd: OwnedFd) {
        match selection {
            SelectionTarget::Clipboard => {
                if let Err(err) = request_data_device_client_selection(&self.seat, mime_type, fd) {
                    error!(?err, "Failed to request current wayland clipboard for Xwayland",);
                }
            }
            SelectionTarget::Primary => {
                if let Err(err) = request_primary_client_selection(&self.seat, mime_type, fd) {
                    error!(
                        ?err,
                        "Failed to request current wayland primary selection for Xwayland",
                    );
                }
            }
        }
    }

    fn new_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_types: Vec<String>) {
        trace!(?selection, ?mime_types, "Got Selection from X11",);
        // TODO check, that focused windows is X11 window before doing this
        match selection {
            SelectionTarget::Clipboard => {
                set_data_device_selection(&self.display_handle, &self.seat, mime_types, ())
            }
            SelectionTarget::Primary => {
                set_primary_selection(&self.display_handle, &self.seat, mime_types, ())
            }
        }
    }

    fn cleared_selection(&mut self, _xwm: XwmId, selection: SelectionTarget) {
        match selection {
            SelectionTarget::Clipboard => {
                if current_data_device_selection_userdata(&self.seat).is_some() {
                    clear_data_device_selection(&self.display_handle, &self.seat)
                }
            }
            SelectionTarget::Primary => {
                if current_primary_selection_userdata(&self.seat).is_some() {
                    clear_primary_selection(&self.display_handle, &self.seat)
                }
            }
        }
    }
}

impl<BackendData: Backend> AnvilState<BackendData> {
    pub fn maximize_request_x11(&mut self, window: &X11Surface) {
        let Some(elem) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == window))
            .cloned()
        else {
            return;
        };

        let Some(old_geo) = self.space.element_bbox(&elem) else { return };
        let outputs_for_window = self.space.outputs_for_element(&elem);
        let Some(output) = outputs_for_window.first().or_else(|| self.space.outputs().next()) else { return };
        let Some(geometry) = self.space.output_geometry(output) else { return };

        let _ = window.set_maximized(true);
        let _ = window.configure(geometry);
        window.user_data().insert_if_missing(OldGeometry::default);
        window.user_data().get::<OldGeometry>().unwrap().save(old_geo);
        self.space.map_element(elem, geometry.loc, false);
        self.restack();
    }

    pub fn move_request_x11(&mut self, window: &X11Surface) {
        // (the press it began with: the mouse's when a button is held on this window. A finger
        // down anywhere else took the drag over (#533)); a touch only when it's on this window
        let on_it = |f: &Option<(PointerFocusTarget, Point<f64, Logical>)>| match f.as_ref().map(|f| &f.0) {
            Some(PointerFocusTarget::X11Surface(x)) => x == window,
            Some(PointerFocusTarget::WlSurface(s)) => window.wl_surface().is_some_and(|ws| ws == *s),
            _ => false,
        };
        let mouse = self.pointer.grab_start_data().is_some_and(|d| on_it(&d.focus));
        if let Some(touch) = self.seat.get_touch().filter(|_| !mouse) {
            if let Some(start_data) = touch.grab_start_data().filter(|d| on_it(&d.focus)) {
                let element = self
                    .space
                    .elements()
                    .find(|e| matches!(e.0.x11_surface(), Some(w) if w == window));

                if let Some(element) = element {
                    let Some(mut initial_window_location) = self.space.element_location(element) else { return };

                    // If surface is maximized then unmaximize it
                    if window.is_maximized() {
                        let _ = window.set_maximized(false);
                        let pos = start_data.location;
                        initial_window_location = (pos.x as i32, pos.y as i32).into();
                        if let Some(old_geo) = window
                            .user_data()
                            .get::<OldGeometry>()
                            .and_then(|data| data.restore())
                        {
                            let _ = window.configure(Rectangle::new(initial_window_location, old_geo.size));
                        }
                    }

                    let grab = TouchMoveSurfaceGrab {
                        start_data,
                        window: element.clone(),
                        initial_window_location,
                    };

                    touch.set_grab(self, grab, SERIAL_COUNTER.next_serial());
                    return;
                }
            }
        }

        // luckily anvil only supports one seat anyway...
        let Some(start_data) = self.pointer.grab_start_data() else {
            return;
        };

        // (one of the layout's: dragged as a Wayland one's title bar is. Maximised or snapped,
        // back to its size under the pointer as far across as it was held; it put its top left
        // corner at the pointer, mostly off the screen when held near its right (#534))
        if let Some(w) = self.wm.windows.values().find(|e| e.0.x11_surface() == Some(window)).cloned() {
            let pointer = self.pointer.clone();
            if let Some(serial) = pointer.with_grab(|s, _| s) {
                let at = start_data.location - self.space.element_location(&w).unwrap_or_default().to_f64();
                let seat = self.seat.clone();
                self.wm_title_drag(&w, &seat, serial, at);
            }
            return;
        }

        let Some(element) = self
            .space
            .elements()
            .find(|e| matches!(e.0.x11_surface(), Some(w) if w == window))
        else {
            return;
        };

        let Some(mut initial_window_location) = self.space.element_location(element) else { return };

        // If surface is maximized then unmaximize it
        if window.is_maximized() {
            let _ = window.set_maximized(false);
            let pos = self.pointer.current_location();
            initial_window_location = (pos.x as i32, pos.y as i32).into();
            if let Some(old_geo) = window
                .user_data()
                .get::<OldGeometry>()
                .and_then(|data| data.restore())
            {
                let _ = window.configure(Rectangle::new(initial_window_location, old_geo.size));
            }
        }

        let grab = PointerMoveSurfaceGrab {
            start_data,
            window: element.clone(),
            initial_window_location,
        };

        let pointer = self.pointer.clone();
        pointer.set_grab(self, grab, SERIAL_COUNTER.next_serial(), Focus::Clear);
    }
}
