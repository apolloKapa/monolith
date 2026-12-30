use std::cell::RefCell;

use smithay::{
    desktop::{
        find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output, space::SpaceElement,
        PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, Space, Window,
        WindowSurfaceType,
    },
    input::{pointer::Focus, Seat},
    output::Output,
    reexports::{
        wayland_protocols::xdg::{decoration as xdg_decoration, shell::server::xdg_toplevel},
        wayland_server::{
            protocol::{wl_output, wl_seat, wl_surface::WlSurface},
            Resource,
        },
    },
    utils::{Logical, Point, Serial},
    wayland::{
        compositor::{self, with_states},
        seat::WaylandFocus,
        shell::xdg::{
            Configure, PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
    },
};
use tracing::{trace, warn};

use crate::{
    focus::KeyboardFocusTarget,
    shell::{TouchMoveSurfaceGrab, TouchResizeSurfaceGrab},
    state::{AnvilState, Backend},
};

use super::{
    fullscreen_output_geometry, place_new_window, FullscreenSurface, PointerMoveSurfaceGrab,
    PointerResizeSurfaceGrab, ResizeData, ResizeEdge, ResizeState, SurfaceData, WindowElement,
};

impl<BackendData: Backend> XdgShellHandler for AnvilState<BackendData> {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let _slow = crate::slow::span("a window opened");
        // (the test build only: the file named by BEDROCK_PANIC_TEST makes the next new window a
        // panic, to see that only its app is closed)
        #[cfg(feature = "cardtest")]
        if let Some(f) = std::env::var_os("BEDROCK_PANIC_TEST") {
            if std::fs::remove_file(&f).is_ok() {
                panic!("test: a panic while an app's new window is handled");
            }
        }
        // Do not send a configure here, the initial configure
        // of a xdg_surface has to be sent during the commit if
        // the surface is not already configured
        let window = WindowElement(Window::new_wayland_window(surface.clone()));
        self.wm_add(window);

        compositor::add_post_commit_hook(surface.wl_surface(), |state: &mut Self, _, surface| {
            // (resized by its top or left edge, the window moved: the layout keeps it there, or
            // Hypr's next layout put it back and the wrong edge seemed to move)
            let z = state.wm.windows.values().find(|w| w.wl_surface().as_deref() == Some(surface)).cloned().map_or(1.0, |w| state.window_zoom(&w));
            if let Some((w, at)) = handle_toplevel_commit(&mut state.space, surface, z) {
                state.wm_resize_moved(&w, at);
            }
            // (Canvas: the size it drew at is its size there; the first one it says places it
            // again, clear of the others)
            state.wm_size_seen(surface);
            // (its title changed (a browser tab, a document) with nothing else: the bar and
            // Alt+Tab told (#45))
            state.wm_title_seen(surface);
        });
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        self.wm_parent_said(&surface);
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        // Do not send a configure here, the initial configure
        // of a xdg_surface has to be sent during the commit if
        // the surface is not already configured

        self.unconstrain_popup(&surface);

        if let Err(err) = self.popups.track_popup(PopupKind::from(surface)) {
            warn!("Failed to track popup: {}", err);
        }
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|state| {
            let geometry = positioner.get_geometry();
            state.geometry = geometry;
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let seat: Seat<AnvilState<BackendData>> = Seat::from_resource(&seat).unwrap();
        // (a tile's title bar dragged: it's picked up and dropped back into the layout, never
        // dragged loose (Super+R floats it))
        if let Some(w) = self.wm.windows.values().find(|w| w.0.toplevel() == Some(&surface)).cloned().filter(|w| self.wm_is_tile(w)) {
            let pointer = seat.get_pointer().unwrap();
            if pointer.has_grab(serial) {
                if let Some(sd) = pointer.grab_start_data() {
                    if sd.focus.as_ref().is_some_and(|f| f.0.same_client_as(&surface.wl_surface().id())) {
                        self.wm_tile_drag(&w, sd.button, sd.location, serial);
                    }
                }
            }
            return;
        }
        self.move_request_xdg(&surface, &seat, serial)
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if self.window_for_surface(surface.wl_surface()).is_some_and(|w| !self.wm_can_size(&w)) { return; }
        let seat: Seat<AnvilState<BackendData>> = Seat::from_resource(&seat).unwrap();

        if let Some(touch) = seat.get_touch() {
            if touch.has_grab(serial) {
                let start_data = touch.grab_start_data().unwrap();
                tracing::info!(?start_data);

                // If the client disconnects after requesting a move
                // we can just ignore the request
                let Some(window) = self.window_for_surface(surface.wl_surface()) else {
                    tracing::info!("no window");
                    return;
                };

                // If the focus was for a different surface, ignore the request.
                if start_data.focus.is_none()
                    || !start_data
                        .focus
                        .as_ref()
                        .unwrap()
                        .0
                        .same_client_as(&surface.wl_surface().id())
                {
                    tracing::info!("different surface");
                    return;
                }
                let geometry = window.geometry();
                let Some(loc) = self.space.element_location(&window) else { return };
                let (initial_window_location, initial_window_size) = (loc, geometry.size);

                with_states(surface.wl_surface(), move |states| {
                    states
                        .data_map
                        // (a window asked to be resized before its first picture: it has none yet)
                        .get_or_insert(|| RefCell::new(SurfaceData::default()))
                        .borrow_mut()
                        .resize_state = ResizeState::Resizing(ResizeData {
                        edges: edges.into(),
                        initial_window_location,
                        initial_window_size,
                    });
                });

                let grab = TouchResizeSurfaceGrab {
                    start_data,
                    window,
                    edges: edges.into(),
                    initial_window_location,
                    initial_window_size,
                    last_window_size: initial_window_size,
                };

                touch.set_grab(self, grab, serial);
                return;
            }
        }

        let pointer = seat.get_pointer().unwrap();

        // Check that this surface has a click grab.
        if !pointer.has_grab(serial) {
            return;
        }

        let start_data = pointer.grab_start_data().unwrap();

        // (put away in the same moment: nothing to resize)
        let Some(window) = self.window_for_surface(surface.wl_surface()) else { return };

        // If the focus was for a different surface, ignore the request.
        if start_data.focus.is_none()
            || !start_data
                .focus
                .as_ref()
                .unwrap()
                .0
                .same_client_as(&surface.wl_surface().id())
        {
            return;
        }

        let geometry = window.geometry();
        let Some(loc) = self.space.element_location(&window) else { return };
        let (initial_window_location, initial_window_size) = (loc, geometry.size);

        with_states(surface.wl_surface(), move |states| {
            states
                .data_map
                .get_or_insert(|| RefCell::new(SurfaceData::default()))
                .borrow_mut()
                .resize_state = ResizeState::Resizing(ResizeData {
                edges: edges.into(),
                initial_window_location,
                initial_window_size,
            });
        });

        let grab = PointerResizeSurfaceGrab {
            start_data,
            window,
            edges: edges.into(),
            initial_window_location,
            initial_window_size,
            last_window_size: initial_window_size,
        };

        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    fn ack_configure(&mut self, surface: WlSurface, configure: Configure) {
        if let Configure::Toplevel(configure) = configure {
            if let Some(serial) = with_states(&surface, |states| {
                if let Some(data) = states.data_map.get::<RefCell<SurfaceData>>() {
                    if let ResizeState::WaitingForFinalAck(_, serial) = data.borrow().resize_state {
                        return Some(serial);
                    }
                }

                None
            }) {
                // (told that the resize is over: its answer to that, or to anything said later, ends the wait.
                // Not only if it had drawn while resizing: a quick one was over before it did)
                if configure.serial >= serial {
                    with_states(&surface, |states| {
                        let mut data = states
                            .data_map
                            .get::<RefCell<SurfaceData>>()
                            .unwrap()
                            .borrow_mut();
                        if let ResizeState::WaitingForFinalAck(resize_data, _) = data.resize_state {
                            data.resize_state = ResizeState::WaitingForCommit(resize_data);
                        } else {
                            unreachable!()
                        }
                    });
                }
            }

            let window = self
                .space
                .elements()
                .find(|element| element.wl_surface().as_deref() == Some(&surface));
            if let Some(window) = window {
                use xdg_decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode;
                let is_ssd = configure
                    .state
                    .decoration_mode
                    .map(|mode| mode == Mode::ServerSide)
                    .unwrap_or(false);
                // (whether it gets Bedrock's title bar is the layout's: Desktop mode's, desk.rs)
                let _ = (is_ssd, window);
            }
        }
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, wl_output: Option<wl_output::WlOutput>) {
        // (the layout's: the whole screen, over everything, until asked back)
        let window = self.wm.windows.values().find(|w| w.0.toplevel() == Some(&surface)).cloned();
        match window {
            Some(w) => {
                // (on the screen it asks for (a presentation on the projector), when that's one
                // of them; it went fullscreen where it was (#457))
                let want = wl_output.as_ref().and_then(Output::from_resource).map(|o| o.name());
                let id = crate::wm::win_id(&w);
                let t = want.and_then(|n| self.wm.screens.iter().position(|x| x.name == n));
                if let (Some(t), Some((s, _, _))) = (t, self.wm.find(id)) {
                    if t != s {
                        self.move_to_screen(id, t, None);
                    }
                }
                self.wm_set_fullscreen(&w, true)
            }
            None => {
                surface.with_pending_state(|state| {
                    state.states.set(xdg_toplevel::State::Fullscreen);
                });
            }
        }
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        let window = self.wm.windows.values().find(|w| w.0.toplevel() == Some(&surface)).cloned();
        match window {
            Some(w) => self.wm_set_fullscreen(&w, false),
            None => {
                surface.with_pending_state(|state| {
                    state.states.unset(xdg_toplevel::State::Fullscreen);
                });
            }
        }
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        // (the layout decides sizes: asked, the window is told what it is. On the desktop its
        // own maximise button works, as everywhere)
        if self.desk_max_request(&surface, true) {
            return;
        }
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if self.desk_max_request(&surface, false) {
            return;
        }
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        // (its own minimise button: on the desktop it goes to the taskbar)
        if !self.wm.desk.on {
            return;
        }
        if let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.toplevel() == Some(&surface)).map(|(i, _)| *i) {
            let _ = self.wm_action(&format!("window-minimize {id}"));
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let window = self.wm.windows.values().find(|w| w.0.toplevel() == Some(&surface)).cloned();
        if let Some(w) = window {
            self.wm_remove(&w);
        }
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        // (locked: no menu gets the keys)
        if self.is_locked() {
            surface.send_popup_done();
            return;
        }
        let seat: Seat<AnvilState<BackendData>> = Seat::from_resource(&seat).unwrap();
        let kind = PopupKind::Xdg(surface);
        if let Some(root) = find_popup_root_surface(&kind).ok().and_then(|root| {
            self.space
                .elements()
                .find(|w| w.wl_surface().map(|s| *s == root).unwrap_or(false))
                .cloned()
                .map(KeyboardFocusTarget::from)
                .or_else(|| {
                    self.space
                        .outputs()
                        .find_map(|o| {
                            let map = layer_map_for_output(o);
                            map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL).cloned()
                        })
                        .map(KeyboardFocusTarget::LayerSurface)
                })
        }) {
            let ret = self.popups.grab_popup(root, kind, &seat, serial);

            if let Ok(mut grab) = ret {
                // (an input method (fcitx5) has the keyboard while you're in a text field: it isn't in a
                // menu's way, and lets go by itself. Every menu closed the moment it opened)
                let ime = smithay::wayland::input_method::InputMethodSeat::input_method(&seat).keyboard_grabbed();
                if let Some(keyboard) = seat.get_keyboard() {
                    if keyboard.is_grabbed() && !ime
                        && !(keyboard.has_grab(serial)
                            || keyboard.has_grab(grab.previous_serial().unwrap_or(serial)))
                    {
                        grab.ungrab(PopupUngrabStrategy::All);
                        return;
                    }
                    keyboard.set_focus(self, grab.current_grab(), serial);
                    if !ime {
                        keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
                    }
                }
                if let Some(pointer) = seat.get_pointer() {
                    if pointer.is_grabbed()
                        && !(pointer.has_grab(serial)
                            || pointer.has_grab(grab.previous_serial().unwrap_or_else(|| grab.serial())))
                    {
                        grab.ungrab(PopupUngrabStrategy::All);
                        return;
                    }
                    pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
                }
            }
        }
    }
}

impl<BackendData: Backend> AnvilState<BackendData> {
    pub fn move_request_xdg(&mut self, surface: &ToplevelSurface, seat: &Seat<Self>, serial: Serial) {
        if let Some(touch) = seat.get_touch() {
            if touch.has_grab(serial) {
                let start_data = touch.grab_start_data().unwrap();

                // If the client disconnects after requesting a move
                // we can just ignore the request
                let Some(window) = self.window_for_surface(surface.wl_surface()) else {
                    return;
                };

                // If the focus was for a different surface, ignore the request.
                if start_data.focus.is_none()
                    || !start_data
                        .focus
                        .as_ref()
                        .unwrap()
                        .0
                        .same_client_as(&surface.wl_surface().id())
                {
                    return;
                }

                let Some(mut initial_window_location) = self.space.element_location(&window) else { return };

                // If surface is maximized then unmaximize it
                let current_state = surface.current_state();
                if current_state.states.contains(xdg_toplevel::State::Maximized) {
                    surface.with_pending_state(|state| {
                        state.states.unset(xdg_toplevel::State::Maximized);
                        state.size = None;
                    });

                    surface.send_configure();

                    // NOTE: In real compositor mouse location should be mapped to a new window size
                    // For example, you could:
                    // 1) transform mouse pointer position from compositor space to window space (location relative)
                    // 2) divide the x coordinate by width of the window to get the percentage
                    //   - 0.0 would be on the far left of the window
                    //   - 0.5 would be in middle of the window
                    //   - 1.0 would be on the far right of the window
                    // 3) multiply the percentage by new window width
                    // 4) by doing that, drag will look a lot more natural
                    //
                    // but for anvil needs setting location to pointer location is fine
                    initial_window_location = start_data.location.to_i32_round();
                }

                let grab = TouchMoveSurfaceGrab {
                    start_data,
                    window,
                    initial_window_location,
                };

                touch.set_grab(self, grab, serial);
                return;
            }
        }

        let pointer = seat.get_pointer().unwrap();

        // Check that this surface has a click grab.
        if !pointer.has_grab(serial) {
            return;
        }

        let start_data = pointer.grab_start_data().unwrap();

        // If the client disconnects after requesting a move
        // we can just ignore the request
        let Some(window) = self.window_for_surface(surface.wl_surface()) else {
            return;
        };

        // If the focus was for a different surface, ignore the request.
        if start_data.focus.is_none()
            || !start_data
                .focus
                .as_ref()
                .unwrap()
                .0
                .same_client_as(&surface.wl_surface().id())
        {
            return;
        }

        // (Desktop mode: an app's own title bar dragged (Discord, Chrome, VS Code) goes the way
        // Bedrock's own do: maximised or snapped, back to its size under the pointer where it was
        // held. The stock way put the window's corner at the pointer: it jumped to its top-left)
        // (and a window Bedrock maximised, anywhere: it comes back to its size as it's dragged,
        // or the next layout maximised it again (#696))
        if self.wm.desk.on || self.wm.win(crate::wm::win_id(&window)).is_some_and(|x| x.maxed.is_some()) {
            let loc = self.space.element_location(&window).unwrap_or_default().to_f64();
            let at = start_data.location - loc;
            self.wm_title_drag(&window, seat, serial, at);
            return;
        }

        let Some(mut initial_window_location) = self.space.element_location(&window) else { return };

        // If surface is maximized then unmaximize it
        let current_state = surface.current_state();
        if current_state.states.contains(xdg_toplevel::State::Maximized) {
            surface.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Maximized);
                state.size = None;
            });

            surface.send_configure();

            // NOTE: In real compositor mouse location should be mapped to a new window size
            // For example, you could:
            // 1) transform mouse pointer position from compositor space to window space (location relative)
            // 2) divide the x coordinate by width of the window to get the percentage
            //   - 0.0 would be on the far left of the window
            //   - 0.5 would be in middle of the window
            //   - 1.0 would be on the far right of the window
            // 3) multiply the percentage by new window width
            // 4) by doing that, drag will look a lot more natural
            //
            // but for anvil needs setting location to pointer location is fine
            let pos = pointer.current_location();
            initial_window_location = (pos.x as i32, pos.y as i32).into();
        }

        let grab = PointerMoveSurfaceGrab {
            start_data,
            window,
            initial_window_location,
        };

        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    pub(crate) fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };
        let Some(window) = self.window_for_surface(&root) else {
            // (a panel's menu: kept on the panel's screen too. Only a window's were, and a menu
            // near a screen's edge was cut off (#462))
            for o in self.space.outputs() {
                let map = layer_map_for_output(o);
                let Some(layer) = map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL) else { continue };
                let (Some(lg), Some(og)) = (map.layer_geometry(layer), self.space.output_geometry(o)) else { return };
                let mut target = smithay::utils::Rectangle::new((0, 0).into(), og.size);
                target.loc -= lg.loc;
                target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
                popup.with_pending_state(|state| {
                    state.geometry = state.positioner.get_unconstrained_geometry(target);
                });
                return;
            }
            return;
        };

        // (kept on the window's own screen: a window is drawn on its home screen alone. The union of
        // every screen it touched (anvil's way) reached past that screen's edge where the screens
        // differ in size (a smaller one above), and a menu opened there was cut off at the edge)
        let home = window.home();
        let outs: Vec<_> = self.space.outputs().cloned().collect();
        let Some(window_geo) = self.space.element_geometry(&window) else { return };
        let geo_of = |o: &smithay::output::Output| self.space.output_geometry(o);
        let screen = outs.iter().find(|o| home.as_deref() == Some(o.name().as_str())).and_then(geo_of)
            .or_else(|| {
                // (no home yet: the screen it's most on, else the first)
                outs.iter().filter_map(geo_of).filter_map(|g| g.intersection(window_geo).map(|i| (i.size.w as i64 * i.size.h as i64, g))).max_by_key(|(a, _)| *a).map(|(_, g)| g)
            })
            .or_else(|| outs.first().and_then(geo_of));
        let Some(outputs_geo) = screen else { return };

        // The target geometry for the positioner should be relative to its parent's geometry, so
        // we will compute that here.
        // (a window drawn smaller on a zoomed-out canvas, its menus with it: the room the screen
        // has in the window's own terms is that much bigger. A menu that fitted turned or
        // shrank (#461))
        let z = self.window_zoom(&window).max(0.01);
        let mut target = smithay::utils::Rectangle::new(
            (outputs_geo.loc - window_geo.loc).to_f64().downscale(z).to_i32_round(),
            outputs_geo.size.to_f64().downscale(z).to_i32_round(),
        );
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        // (from the window's own corner, under Bedrock's title bar: a menu that just fitted went
        // past the screen's bottom by the bar's height (#460))
        target.loc.y -= crate::desk::bar_h(&window);

        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}

/// Should be called on `WlSurface::commit` of xdg toplevel
/// (the window and where it went, when a resize by its top or left edge moved it)
/// (`z`: the canvas zoom it's drawn at: what it grew by is that much less on the screen)
fn handle_toplevel_commit(space: &mut Space<WindowElement>, surface: &WlSurface, z: f64) -> Option<(WindowElement, Point<i32, Logical>)> {
    let window = space
        .elements()
        .find(|w| w.wl_surface().as_deref() == Some(surface))
        .cloned()?;

    let mut window_loc = space.element_location(&window)?;
    let geometry = window.geometry();

    let new_loc: Point<Option<i32>, Logical> = with_states(window.wl_surface().as_deref()?, |states| {
        let data = states.data_map.get::<RefCell<SurfaceData>>()?.borrow_mut();

        // (also after the button is let go: a client may send its last size only then)
        if let ResizeState::Resizing(resize_data) | ResizeState::WaitingForFinalAck(resize_data, _) | ResizeState::WaitingForCommit(resize_data) = data.resize_state {
            let edges = resize_data.edges;
            let loc = resize_data.initial_window_location;
            let size = resize_data.initial_window_size;

            // If the window is being resized by top or left, its location must be adjusted
            // accordingly.
            edges.intersects(ResizeEdge::TOP_LEFT).then(|| {
                let new_x = edges
                    .intersects(ResizeEdge::LEFT)
                    .then_some(loc.x + ((size.w - geometry.size.w) as f64 * z).round() as i32);

                let new_y = edges
                    .intersects(ResizeEdge::TOP)
                    .then_some(loc.y + ((size.h - geometry.size.h) as f64 * z).round() as i32);

                (new_x, new_y).into()
            })
        } else {
            None
        }
    })?;

    if let Some(new_x) = new_loc.x {
        window_loc.x = new_x;
    }
    if let Some(new_y) = new_loc.y {
        window_loc.y = new_y;
    }

    if new_loc.x.is_some() || new_loc.y.is_some() {
        // If TOP or LEFT side of the window got resized, we have to move it
        space.map_element(window.clone(), window_loc, false);
        return Some((window, window_loc));
    }

    None
}
