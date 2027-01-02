use std::{
    collections::HashMap,
    os::unix::io::OwnedFd,
    sync::{atomic::AtomicBool, Arc},
    time::Duration,
};

use tracing::{info, warn};

use smithay::{
    backend::{
        input::TabletToolDescriptor,
        renderer::element::{
            default_primary_scanout_output_compare, utils::select_dmabuf_feedback, RenderElementStates,
        },
    },
    delegate_compositor, delegate_data_control, delegate_data_device, delegate_fractional_scale,
    delegate_input_method_manager, delegate_keyboard_shortcuts_inhibit, delegate_layer_shell,
    delegate_output, delegate_pointer_constraints, delegate_pointer_gestures, delegate_presentation,
    delegate_primary_selection, delegate_relative_pointer, delegate_seat, delegate_security_context,
    delegate_shm, delegate_tablet_manager, delegate_text_input_manager, delegate_viewporter,
    delegate_virtual_keyboard_manager, delegate_xdg_activation, delegate_xdg_decoration, delegate_xdg_shell,
    desktop::{
        space::SpaceElement,
        utils::{
            surface_presentation_feedback_flags_from_states, surface_primary_scanout_output,
            update_surface_primary_scanout_output, with_surfaces_surface_tree, OutputPresentationFeedback,
        },
        PopupKind, PopupManager, Space,
    },
    input::{
        keyboard::{Keysym, LedState, XkbConfig},
        pointer::{CursorImageStatus, CursorImageSurfaceData, PointerHandle},
        Seat, SeatHandler, SeatState,
    },
    output::Output,
    reexports::{
        calloop::{generic::Generic, Interest, LoopHandle, Mode, PostAction},
        wayland_protocols::xdg::decoration::{
            self as xdg_decoration, zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
        },
        wayland_server::{
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_data_source::WlDataSource, wl_surface::WlSurface},
            Client, Display, DisplayHandle, Resource,
        },
    },
    utils::{Clock, Logical, Monotonic, Point, Rectangle, Time},
    wayland::{
        commit_timing::{CommitTimerBarrierStateUserData, CommitTimingManagerState},
        compositor::{get_parent, with_states, CompositorClientState, CompositorHandler, CompositorState},
        dmabuf::DmabufFeedback,
        fifo::{FifoBarrierCachedState, FifoManagerState},
        fractional_scale::{with_fractional_scale, FractionalScaleHandler, FractionalScaleManagerState},
        input_method::{InputMethodHandler, InputMethodManagerState, PopupSurface},
        keyboard_shortcuts_inhibit::{
            KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState, KeyboardShortcutsInhibitor,
        },
        output::{OutputHandler, OutputManagerState},
        pointer_constraints::{with_pointer_constraint, PointerConstraintsHandler, PointerConstraintsState},
        pointer_gestures::PointerGesturesState,
        presentation::PresentationState,
        relative_pointer::RelativePointerManagerState,
        seat::WaylandFocus,
        security_context::{
            SecurityContext, SecurityContextHandler, SecurityContextListenerSource, SecurityContextState,
        },
        selection::{
            data_device::{
                set_data_device_focus, ClientDndGrabHandler, DataDeviceHandler, DataDeviceState,
                ServerDndGrabHandler,
            },
            primary_selection::{set_primary_focus, PrimarySelectionHandler, PrimarySelectionState},
            wlr_data_control::{DataControlHandler, DataControlState},
            SelectionHandler,
        },
        shell::{
            wlr_layer::WlrLayerShellState,
            xdg::{
                decoration::{XdgDecorationHandler, XdgDecorationState},
                ToplevelSurface, XdgShellState,
            },
        },
        shm::{ShmHandler, ShmState},
        single_pixel_buffer::SinglePixelBufferState,
        socket::ListeningSocketSource,
        tablet_manager::{TabletManagerState, TabletSeatHandler},
        text_input::TextInputManagerState,
        viewporter::ViewporterState,
        virtual_keyboard::VirtualKeyboardManagerState,
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
        xdg_foreign::{XdgForeignHandler, XdgForeignState},
    },
};

#[cfg(feature = "xwayland")]
use crate::cursor::Cursor;
use crate::{
    focus::{KeyboardFocusTarget, PointerFocusTarget},
    shell::WindowElement,
};
#[cfg(feature = "xwayland")]
use smithay::{
    delegate_xwayland_keyboard_grab, delegate_xwayland_shell,
    utils::Size,
    wayland::selection::{SelectionSource, SelectionTarget},
    wayland::xwayland_keyboard_grab::{XWaylandKeyboardGrabHandler, XWaylandKeyboardGrabState},
    wayland::xwayland_shell,
    xwayland::{X11Wm, XWayland, XWaylandEvent},
};

#[derive(Debug, Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    pub security_context: Option<SecurityContext>,
}
impl ClientData for ClientState {
    /// Notification that a client was initialized
    fn initialized(&self, _client_id: ClientId) {}
    /// Notification that a client is disconnected
    fn disconnected(&self, client_id: ClientId, _reason: DisconnectReason) {
        crate::screencopy::client_gone(&client_id);
    }
}

#[derive(Debug)]
pub struct AnvilState<BackendData: Backend + 'static> {
    pub backend_data: BackendData,
    pub socket_name: Option<String>,
    pub display_handle: DisplayHandle,
    pub running: Arc<AtomicBool>,
    pub handle: LoopHandle<'static, AnvilState<BackendData>>,

    // desktop
    pub space: Space<WindowElement>,
    pub popups: PopupManager,

    // smithay state
    pub compositor_state: CompositorState,
    pub data_device_state: DataDeviceState,
    pub layer_shell_state: WlrLayerShellState,
    pub output_manager_state: OutputManagerState,
    pub primary_selection_state: PrimarySelectionState,
    pub data_control_state: DataControlState,
    pub ext_data_control_state: smithay::wayland::selection::ext_data_control::DataControlState,
    pub seat_state: SeatState<AnvilState<BackendData>>,
    pub keyboard_shortcuts_inhibit_state: KeyboardShortcutsInhibitState,
    pub shm_state: ShmState,
    pub viewporter_state: ViewporterState,
    pub xdg_activation_state: XdgActivationState,
    pub xdg_decoration_state: XdgDecorationState,
    pub xdg_shell_state: XdgShellState,
    pub presentation_state: PresentationState,
    pub fractional_scale_manager_state: FractionalScaleManagerState,
    pub xdg_foreign_state: XdgForeignState,
    #[cfg(feature = "xwayland")]
    pub xwayland_shell_state: xwayland_shell::XWaylandShellState,
    pub single_pixel_buffer_state: SinglePixelBufferState,
    pub fifo_manager_state: FifoManagerState,
    pub commit_timing_manager_state: CommitTimingManagerState,
    /// the lock screen, idle times, what keeps the screen awake (lock.rs)
    pub extras: crate::lock::Extras<BackendData>,
    pub shares: crate::share::Shares,
    pub shortcuts: crate::shortcuts::Shortcuts,
    /// night light: who sets which screen's colours (gamma.rs)
    pub gamma: crate::gamma::GammaState,

    pub dnd_icon: Option<DndIcon>,
    /// what is dragged from a Wayland app right now
    pub dnd_source: Option<WlDataSource>,
    /// carries it on to X11 windows (started by the first drag over one)
    #[cfg(feature = "xwayland")]
    pub xdrag: Option<crate::xdrag::XDrag>,
    /// let go of over an X11 window, which is fetching it (the bridge, the drag: their numbers)
    #[cfg(feature = "xwayland")]
    pub xdrag_given: Vec<(u64, u64, WlDataSource)>,

    /// tells of X11 apps' own drags, and carries them to Wayland ones
    #[cfg(feature = "xwayland")]
    pub xout: Option<crate::xout::XOut>,
    /// an X11 app drags something right now
    #[cfg(feature = "xwayland")]
    pub xout_on: Option<XOutDrag>,

    // input-related fields
    /// keys whose press was a shortcut: their release held back from the app too (by key code)
    pub suppressed_keys: Vec<smithay::input::keyboard::Keycode>,
    /// an X11 app's hold on the keyboard, while it's the one in force: whether the app still has it,
    /// the hold's serial, and who gets the keys (see `x_keys_let_go`)
    pub x_grab: Option<(Alive, smithay::utils::Serial, Option<KeyboardFocusTarget>)>,
    /// Super pressed alone, when: let go with nothing else between, it's a tap (Wm::super_tap)
    /// With it, the key that began it
    pub super_tap: Option<(std::time::Instant, u32)>,
    /// the keys that are a Super (by their codes), as they're pressed
    pub super_codes: Vec<u32>,
    /// a tap just ended: its action is run after the key is handed on
    pub super_tap_fire: bool,
    pub cursor_status: CursorImageStatus,
    pub seat_name: String,
    pub seat: Seat<AnvilState<BackendData>>,
    pub clock: Clock<Monotonic>,
    pub pointer: PointerHandle<AnvilState<BackendData>>,

    #[cfg(feature = "xwayland")]
    pub xwm: Option<X11Wm>,
    #[cfg(feature = "xwayland")]
    pub xdisplay: Option<u32>,
    /// Xwayland as a client, and the scale its apps are counted at now (xscale.rs)
    #[cfg(feature = "xwayland")]
    pub xclient: Option<Client>,
    pub x11_scale: f64,
    /// when Xwayland last started
    pub x_began: Option<std::time::Instant>,
    /// how many times in a row it ended right after, and its place in the event loop
    pub x_tries: u32,
    pub x_token: Option<smithay::reexports::calloop::RegistrationToken>,

    #[cfg(feature = "debug")]
    pub renderdoc: Option<renderdoc::RenderDoc<renderdoc::V141>>,

    pub show_window_preview: bool,

    /// Bedrock: the layout, its modes, the keys and the IPC
    pub wm: crate::wm::Wm,
}

/// an X11 app's drag, as Wayland apps see it
#[derive(Debug, Default)]
pub struct XOutDrag {
    /// what it drags (known once it was over a Wayland window)
    pub kinds: Vec<String>,
    /// offered to the Wayland apps under the pointer
    pub offered: bool,
    /// the surface it's over
    pub on: Option<WlSurface>,
    /// the app there takes one of the kinds; how
    pub kind: bool,
    pub how: bool,
    /// set when it was given up
    pub off: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Debug)]
pub struct DndIcon {
    pub surface: WlSurface,
    pub offset: Point<i32, Logical>,
}

delegate_compositor!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> DataDeviceHandler for AnvilState<BackendData> {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl<BackendData: Backend> ClientDndGrabHandler for AnvilState<BackendData> {
    fn started(&mut self, source: Option<WlDataSource>, icon: Option<WlSurface>, _seat: Seat<Self>) {
        let offset = if let CursorImageStatus::Surface(ref surface) = self.cursor_status {
            with_states(surface, |states| {
                let hotspot = states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .unwrap()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .hotspot;
                Point::from((-hotspot.x, -hotspot.y))
            })
        } else {
            (0, 0).into()
        };
        self.dnd_icon = icon.map(|surface| DndIcon { surface, offset });
        self.dnd_source = source;
    }
    #[cfg(feature = "xwayland")]
    fn takes_over(&mut self, source: &WlDataSource) -> bool {
        let time = self.clock.now().as_millis();
        let Some(x) = self.xdrag.as_mut() else { return false };
        if !source.is_alive() {
            x.leave();
            return false;
        }
        x.takes = false;
        let taken = x.dropped(time);
        if let Some(n) = taken {
            self.xdrag_given.push((x.id, n, source.clone()));
        }
        taken.is_some()
    }
    fn dropped(&mut self, _target: Option<WlSurface>, _validated: bool, _seat: Seat<Self>) {
        self.dnd_icon = None;
        self.dnd_source = None;
        #[cfg(feature = "xwayland")]
        if let Some(x) = self.xdrag.as_mut() {
            x.leave();
        }
    }
}
impl<BackendData: Backend> ServerDndGrabHandler for AnvilState<BackendData> {
    // (the only drags Bedrock itself offers are X11 apps' (crate::xout))
    #[cfg(feature = "xwayland")]
    fn accept(&mut self, mime_type: Option<String>, _seat: Seat<Self>) {
        if let Some(d) = self.xout_on.as_mut() {
            d.kind = mime_type.is_some();
        }
        self.x11_out_takes();
    }
    #[cfg(feature = "xwayland")]
    fn action(&mut self, action: smithay::reexports::wayland_server::protocol::wl_data_device_manager::DndAction, _seat: Seat<Self>) {
        if let Some(d) = self.xout_on.as_mut() {
            d.how = !action.is_empty();
        }
        self.x11_out_takes();
    }
    #[cfg(feature = "xwayland")]
    fn dropped(&mut self, _seat: Seat<Self>) {
        self.xout_on = None;
        if let Some(x) = self.xout.as_mut() {
            x.let_go();
        }
    }
    #[cfg(feature = "xwayland")]
    fn cancelled(&mut self, _seat: Seat<Self>) {
        if let Some(x) = self.xout.as_mut() {
            x.done(false);
        }
    }
    #[cfg(feature = "xwayland")]
    fn finished(&mut self, _seat: Seat<Self>) {
        if let Some(x) = self.xout.as_mut() {
            x.done(true);
        }
    }
    #[cfg(feature = "xwayland")]
    fn send(&mut self, mime_type: String, fd: OwnedFd, _seat: Seat<Self>) {
        if let Some(x) = self.xout.as_mut() {
            x.give(mime_type, fd);
        }
    }
}
delegate_data_device!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> OutputHandler for AnvilState<BackendData> {}
delegate_output!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> SelectionHandler for AnvilState<BackendData> {
    type SelectionUserData = ();

    #[cfg(feature = "xwayland")]
    fn new_selection(&mut self, ty: SelectionTarget, source: Option<SelectionSource>, _seat: Seat<Self>) {
        if let Some(xwm) = self.xwm.as_mut() {
            if let Err(err) = xwm.new_selection(ty, source.map(|source| source.mime_types())) {
                warn!(?err, ?ty, "Failed to set Xwayland selection");
            }
        }
    }

    #[cfg(feature = "xwayland")]
    fn send_selection(
        &mut self,
        ty: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _seat: Seat<Self>,
        _user_data: &(),
    ) {
        if let Some(xwm) = self.xwm.as_mut() {
            if let Err(err) = xwm.send_selection(ty, mime_type, fd, self.handle.clone()) {
                warn!(?err, "Failed to send primary (X11 -> Wayland)");
            }
        }
    }
}

impl<BackendData: Backend> PrimarySelectionHandler for AnvilState<BackendData> {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}
delegate_primary_selection!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> DataControlHandler for AnvilState<BackendData> {
    fn data_control_state(&self) -> &DataControlState {
        &self.data_control_state
    }
}

delegate_data_control!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

// (ext-data-control: the clipboard for clipboard managers under its new, standard name; newer tools
// ask for this one first. The same apps only as the wlr one)
impl<BackendData: Backend> smithay::wayland::selection::ext_data_control::DataControlHandler for AnvilState<BackendData> {
    fn data_control_state(&self) -> &smithay::wayland::selection::ext_data_control::DataControlState {
        &self.ext_data_control_state
    }
}
smithay::delegate_ext_data_control!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

// (content-type: a surface says it's a game, a video or a photo. Read by vrr.rs: a game alone on a
// screen may have the screen follow its frames)
smithay::delegate_content_type!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

// (alpha-modifier: an app fades a surface of its own without drawing it anew; the renderer reads it)
smithay::delegate_alpha_modifier!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

// (xdg-dialog: a dialog says it's modal. Kept with the window; GTK 4 and Qt 6 ask for it)
impl<BackendData: Backend> smithay::wayland::shell::xdg::dialog::XdgDialogHandler for AnvilState<BackendData> {}
smithay::delegate_xdg_dialog!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> ShmHandler for AnvilState<BackendData> {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}
delegate_shm!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> SeatHandler for AnvilState<BackendData> {
    type KeyboardFocus = KeyboardFocusTarget;
    type PointerFocus = PointerFocusTarget;
    type TouchFocus = PointerFocusTarget;

    fn seat_state(&mut self) -> &mut SeatState<AnvilState<BackendData>> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, target: Option<&KeyboardFocusTarget>) {
        let dh = &self.display_handle;

        let wl_surface = target.and_then(WaylandFocus::wl_surface);

        let focus = wl_surface.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, focus.clone());
        set_primary_focus(dh, seat, focus);
        // (a window given the keys by a click: the layout's focus follows)
        if let Some(KeyboardFocusTarget::Window(w)) = target {
            let e = self.space.elements().find(|e| &e.0 == w).cloned();
            if let Some(e) = e {
                // (later, not here: this runs inside the keyboard's set_focus, with the keyboard
                // locked; the layout's focus sets it again, and waited on that lock for ever: a
                // click on another window froze the whole desktop)
                // (only if it still has the keys then: two focus changes in one go (a press, then
                // the mouse onto another window) each queued this, and the two took the focus
                // from each other for ever, 15,000 times a second)
                self.handle.insert_idle(move |state| {
                    let still = state.seat.get_keyboard().and_then(|k| k.current_focus()).is_some_and(|f| matches!(&f, KeyboardFocusTarget::Window(w) if *w == e.0));
                    if still {
                        state.wm_focused_by_click(&e);
                    }
                });
            }
        }
    }
    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        // (always what the pointer's on wants: the plain arrow as it comes onto something (smithay
        // says so at each change), then what that app asks for. Never ask the pointer anything
        // here: smithay calls this with the pointer locked, and asking hung Bedrock)
        self.extras.mouse_image = Some(image.clone());
        self.extras.pen_image = false;
        // (on a window's resize edge its arrows stay: an app under the edge asked as the pointer
        // came onto it, and the arrows went until the next move. Its own comes back off the edge)
        if self.wm.desk.edge_cursor {
            return;
        }
        self.cursor_status = image;
    }

    fn led_state_changed(&mut self, _seat: &Seat<Self>, led_state: LedState) {
        self.backend_data.update_led_state(led_state)
    }
}
delegate_seat!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> TabletSeatHandler for AnvilState<BackendData> {
    fn tablet_tool_image(&mut self, _tool: &TabletToolDescriptor, image: CursorImageStatus) {
        // (shown while the pen is used; the mouse's own back when it moves (#428))
        self.extras.pen_image = true;
        self.cursor_status = image;
    }
}
delegate_tablet_manager!(@<BackendData: Backend + 'static> AnvilState<BackendData>);
// (apps ask for a cursor by name (GTK 4, Qt, Chromium, Firefox) and Bedrock draws it from your
// theme at your size; without it they drew their own, a Flatpak with its own theme and size)
smithay::delegate_cursor_shape!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

delegate_text_input_manager!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> InputMethodHandler for AnvilState<BackendData> {
    fn new_popup(&mut self, surface: PopupSurface) {
        if let Err(err) = self.popups.track_popup(PopupKind::from(surface)) {
            warn!("Failed to track popup: {}", err);
        }
    }

    fn popup_repositioned(&mut self, _: PopupSurface) {}

    fn dismiss_popup(&mut self, surface: PopupSurface) {
        if let Some(parent) = surface.get_parent().map(|parent| parent.surface.clone()) {
            let _ = PopupManager::dismiss_popup(&parent, &PopupKind::from(surface));
        }
    }

    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, smithay::utils::Logical> {
        self.space
            .elements()
            .find_map(|window| (window.wl_surface().as_deref() == Some(parent)).then(|| window.geometry()))
            .unwrap_or_default()
    }
}

delegate_input_method_manager!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> KeyboardShortcutsInhibitHandler for AnvilState<BackendData> {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.keyboard_shortcuts_inhibit_state
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        // Just grant the wish for everyone
        inhibitor.activate();
    }
}

delegate_keyboard_shortcuts_inhibit!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

delegate_virtual_keyboard_manager!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

delegate_pointer_gestures!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

delegate_relative_pointer!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> PointerConstraintsHandler for AnvilState<BackendData> {
    fn new_constraint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>) {
        // XXX region
        let Some(current_focus) = pointer.current_focus() else {
            return;
        };
        if current_focus.wl_surface().as_deref() == Some(surface) {
            with_pointer_constraint(surface, pointer, |constraint| {
                constraint.unwrap().activate();
            });
        }
    }

    fn cursor_position_hint(
        &mut self,
        surface: &WlSurface,
        pointer: &PointerHandle<Self>,
        location: Point<f64, Logical>,
    ) {
        if with_pointer_constraint(surface, pointer, |constraint| {
            constraint.is_some_and(|c| c.is_active())
        }) {
            // (the hint is a place on the game's own surface: the surface's corner is where the window
            // is in the layout, less its own inner offset. Anvil took the inner offset alone (about
            // 0,0), so a game letting go of a locked pointer (Roblox after a right-drag) threw the
            // cursor to the layout's top-left corner: the other screen)
            let mut root = surface.clone();
            while let Some(parent) = smithay::wayland::compositor::get_parent(&root) {
                root = parent;
            }
            // (under Bedrock's own title bar, and as it's drawn on a zoomed Canvas. Without the bar
            // the pointer came back that much too high each time a game let go of it)
            let Some(place) = self.space.elements().find_map(|window| {
                (window.wl_surface().as_deref() == Some(&root)).then(|| {
                    let corner = self.space.element_location(window).unwrap_or_default().to_f64();
                    let bar = Point::<f64, Logical>::from((0.0, crate::desk::bar_h(window) as f64));
                    let p = corner - window.geometry().loc.to_f64() + bar + location;
                    match window.fx() {
                        Some(f) => {
                            let c = corner + f.anchor;
                            c + Point::from(((p.x - c.x) * f.sx, (p.y - c.y) * f.sy))
                        }
                        None => p,
                    }
                })
            }) else {
                return;
            };
            let rects: Vec<_> = self.space.outputs().filter_map(|o| self.space.output_geometry(o)).collect();
            let at = crate::input_handler::clamp_to_screens(&rects, place);
            pointer.set_location(at);
        }
    }
}
delegate_pointer_constraints!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

delegate_viewporter!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> XdgActivationHandler for AnvilState<BackendData> {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.xdg_activation_state
    }

    /// A token is good when the app that asks has the keys (a click or key in it), or when another
    /// copy of it was started a moment ago (crate::started: an app that runs only once, given
    /// another file to open)
    fn token_created(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        // (old ones let go: every token ever given stayed for the whole session, each with its
        // app's name and a hold on a window's record, long after that window had closed)
        self.xdg_activation_state.retain_tokens(|_, d| d.timestamp.elapsed() < Duration::from_secs(300));
        let yours = data.serial.as_ref().is_some_and(|(serial, seat)| {
            let keyboard = self.seat.get_keyboard().unwrap();
            Seat::from_resource(seat) == Some(self.seat.clone())
                && keyboard
                    .last_enter()
                    .map(|last_enter| serial.is_no_older_than(&last_enter))
                    .unwrap_or(false)
        });
        let who = data.client_id.and_then(|c| self.display_handle.backend_handle().get_client_credentials(c).ok());
        let good = yours || who.as_ref().is_some_and(|w| self.wm.started.again(w.pid));
        if !good {
            tracing::debug!("{} (pid {}) asked to come forward by itself: not let", data.app_id.as_deref().unwrap_or("an app"), who.map_or(0, |w| w.pid));
        }
        good
    }

    /// An app asks for a window of its to be brought forward, with a token it was given for it: a
    /// file opened in an editor that runs already, a link in the browser. It's gone to, wherever it
    /// is: it was only raised where it stood, so one on another workspace (or scrolled off the
    /// screen) opened the file out of sight
    fn request_activation(
        &mut self,
        _token: XdgActivationToken,
        token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        if token_data.timestamp.elapsed().as_secs() < 10 {
            let w = self
                .wm
                .windows
                .iter()
                .find(|(_, window)| window.wl_surface().map(|s| *s == surface).unwrap_or(false))
                .map(|(id, _)| *id);
            if let Some(id) = w {
                if self.wm.focused != Some(id) {
                    self.window_forward(id);
                }
            } else if self.wm.desk.on {
                // (not shown yet: remembered for when it is)
                use smithay::reexports::wayland_server::Resource;
                self.wm.activated.push((surface.id(), std::time::Instant::now()));
                if self.wm.activated.len() > 32 {
                    self.wm.activated.remove(0);
                }
            }
        }
    }
}
delegate_xdg_activation!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> XdgDecorationHandler for AnvilState<BackendData> {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        // (Bedrock draws the borders: no title bars of the windows' own; in Desktop mode Bedrock's
        // title bar on it, as it takes Bedrock's decorations)
        smithay::wayland::compositor::with_states(toplevel.wl_surface(), |st| {
            st.data_map.insert_if_missing(|| TakesDecoration);
        });
        decoration_answer(&toplevel, self.wm.desk.on);
        if self.wm.desk.on {
            self.relayout();
        }
    }
    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: DecorationMode) {
        // (asked for its own title bar: in the tiling layouts still Bedrock's borders and no title
        // bars, as Hyprland and niri do; in Desktop mode its own, and no Bedrock title bar over it.
        // Discord, Chrome and VS Code draw theirs whatever they're told: they had two)
        let own = mode == DecorationMode::ClientSide;
        smithay::wayland::compositor::with_states(toplevel.wl_surface(), |st| {
            if own { st.data_map.insert_if_missing(|| AsksOwnBar(std::cell::Cell::new(true))); }
            if let Some(a) = st.data_map.get::<AsksOwnBar>() { a.0.set(own); }
        });
        decoration_answer(&toplevel, self.wm.desk.on);
        if self.wm.desk.on {
            self.relayout();
        }
    }
    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        smithay::wayland::compositor::with_states(toplevel.wl_surface(), |st| {
            if let Some(a) = st.data_map.get::<AsksOwnBar>() { a.0.set(false); }
        });
        decoration_answer(&toplevel, self.wm.desk.on);
        if self.wm.desk.on {
            self.relayout();
        }
    }
}

/// a window that asked to draw its own title bar (client-side decorations), and still does
pub struct AsksOwnBar(pub std::cell::Cell<bool>);

/// the window asked to draw its own title bar
pub fn asks_own_bar(toplevel: &ToplevelSurface) -> bool {
    smithay::wayland::compositor::with_states(toplevel.wl_surface(), |st| st.data_map.get::<AsksOwnBar>().is_some_and(|a| a.0.get()))
}

/// the decorations a window is told it has: its own in Desktop mode when it asked for them, else
/// Bedrock's (see server_side)
pub fn decoration_answer(toplevel: &ToplevelSurface, desk: bool) {
    if desk && asks_own_bar(toplevel) {
        use xdg_decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode;
        toplevel.with_pending_state(|state| { state.decoration_mode = Some(Mode::ClientSide); });
        if toplevel.is_initial_configure_sent() { toplevel.send_configure(); }
    } else {
        server_side(toplevel);
    }
}

/// a window that took Bedrock's decorations (it gets Desktop mode's title bar)
pub struct TakesDecoration;

/// a window told that Bedrock decorates it. The answer has to go out every time: the layout
/// sends a new window its size before it asks about decorations, so "only what changed" sends
/// nothing (the mode is already in that first configure, but the decoration object didn't exist
/// yet), and a window never told draws its own title bar (winit, Qt)
fn server_side(toplevel: &ToplevelSurface) {
    use xdg_decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode;
    toplevel.with_pending_state(|state| {
        state.decoration_mode = Some(Mode::ServerSide);
    });
    if toplevel.is_initial_configure_sent() {
        toplevel.send_configure();
    }
}
delegate_xdg_decoration!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

delegate_xdg_shell!(@<BackendData: Backend + 'static> AnvilState<BackendData>);
delegate_layer_shell!(@<BackendData: Backend + 'static> AnvilState<BackendData>);
delegate_presentation!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> FractionalScaleHandler for AnvilState<BackendData> {
    fn new_fractional_scale(
        &mut self,
        surface: smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    ) {
        // Here we can set the initial fractional scale
        //
        // First we look if the surface already has a primary scan-out output, if not
        // we test if the surface is a subsurface and try to use the primary scan-out output
        // of the root surface. If the root also has no primary scan-out output we just try
        // to use the first output of the toplevel.
        // If the surface is the root we also try to use the first output of the toplevel.
        //
        // If all the above tests do not lead to a output we just use the first output
        // of the space (which in case of anvil will also be the output a toplevel will
        // initially be placed on)
        #[allow(clippy::redundant_clone)]
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }

        with_states(&surface, |states| {
            let primary_scanout_output = surface_primary_scanout_output(&surface, states)
                .or_else(|| {
                    if root != surface {
                        with_states(&root, |states| {
                            surface_primary_scanout_output(&root, states).or_else(|| {
                                self.window_for_surface(&root).and_then(|window| {
                                    self.space.outputs_for_element(&window).first().cloned()
                                })
                            })
                        })
                    } else {
                        self.window_for_surface(&root)
                            .and_then(|window| self.space.outputs_for_element(&window).first().cloned())
                    }
                })
                .or_else(|| self.space.outputs().next().cloned());
            if let Some(output) = primary_scanout_output {
                with_fractional_scale(states, |fractional_scale| {
                    fractional_scale.set_preferred_scale(output.current_scale().fractional_scale());
                });
            }
        });
    }
}
delegate_fractional_scale!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend + 'static> SecurityContextHandler for AnvilState<BackendData> {
    fn context_created(&mut self, source: SecurityContextListenerSource, security_context: SecurityContext) {
        // (an app may hand over a file that can't be listened on: that ended the session)
        let added = self
            .handle
            .insert_source(source, move |client_stream, _, data| {
                let client_state = ClientState {
                    security_context: Some(security_context.clone()),
                    ..ClientState::default()
                };
                if let Err(err) = data
                    .display_handle
                    .insert_client(client_stream, Arc::new(client_state))
                {
                    warn!("Error adding wayland client: {}", err);
                };
            });
        if let Err(err) = added {
            warn!("an app's own socket can't be listened on: {}", err.error);
        }
    }
}
delegate_security_context!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

/// whether something is still there (an X11 app's hold on the keyboard)
pub struct Alive(pub Box<dyn Fn() -> bool>);
impl std::fmt::Debug for Alive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Alive({})", (self.0)())
    }
}

impl<BackendData: Backend + 'static> AnvilState<BackendData> {
    /// an X11 app's hold on the keyboard let go: one the app has ended itself, or (`any`) whichever.
    /// An ended one stayed in force until the next key: a click on another window after an X11
    /// menu had closed didn't give that window the keys (a second click did), and the first key
    /// typed went back to the old app. `any`: you chose another window (Alt+Tab, a workspace), and
    /// what you type goes there, not on to the X11 window that held the keys
    pub(crate) fn x_keys_let_go(&mut self, any: bool) {
        let Some((alive, serial, _)) = self.x_grab.as_ref() else { return };
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        // (something else has the keys since, a menu say: that one isn't ours to end)
        if !keyboard.has_grab(*serial) {
            self.x_grab = None;
            return;
        }
        if any || !(alive.0)() {
            self.x_grab = None;
            keyboard.unset_grab(self);
        }
    }
}

#[cfg(feature = "xwayland")]
impl<BackendData: Backend + 'static> XWaylandKeyboardGrabHandler for AnvilState<BackendData> {
    fn grab(&mut self, _surface: WlSurface, seat: Seat<Self>, grab: smithay::wayland::xwayland_keyboard_grab::XWaylandKeyboardGrab<Self>) {
        use smithay::input::keyboard::KeyboardGrab as _;
        // (locked: the keys are the lock screen's. An X11 app that took them then got what was typed,
        // the password too, and the screen couldn't be unlocked while it held them)
        if self.is_locked() {
            return;
        }
        if let Some(keyboard) = seat.get_keyboard() {
            let serial = smithay::utils::SERIAL_COUNTER.next_serial();
            let (object, to) = (grab.grab().clone(), grab.start_data().focus.clone());
            self.x_grab = Some((Alive(Box::new(move || object.is_alive())), serial, to));
            keyboard.set_grab(self, grab, serial);
        }
    }

    fn keyboard_focus_for_xsurface(&self, surface: &WlSurface) -> Option<KeyboardFocusTarget> {
        let elem = self
            .space
            .elements()
            .find(|elem| elem.wl_surface().as_deref() == Some(surface))?;
        Some(KeyboardFocusTarget::Window(elem.0.clone()))
    }
}
#[cfg(feature = "xwayland")]
delegate_xwayland_keyboard_grab!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

#[cfg(feature = "xwayland")]
delegate_xwayland_shell!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

impl<BackendData: Backend> XdgForeignHandler for AnvilState<BackendData> {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.xdg_foreign_state
    }
}
smithay::delegate_xdg_foreign!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

smithay::delegate_single_pixel_buffer!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

smithay::delegate_fifo!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

smithay::delegate_commit_timing!(@<BackendData: Backend + 'static> AnvilState<BackendData>);

/// A screen's place in the list of globals, taken away: the apps told now, and the object itself ten
/// seconds later. An app that was busy asks for it a moment after it's gone, and that was answered by
/// ending the app (a monitor that drops out and comes back is enough)
pub fn retire_global<B: Backend + 'static>(
    dh: &DisplayHandle,
    lh: &LoopHandle<'static, AnvilState<B>>,
    id: smithay::reexports::wayland_server::backend::GlobalId,
) {
    dh.disable_global::<AnvilState<B>>(id.clone());
    let later = smithay::reexports::calloop::timer::Timer::from_duration(Duration::from_secs(10));
    let gone = id.clone();
    if lh
        .insert_source(later, move |_, _, d| {
            d.display_handle.remove_global::<AnvilState<B>>(gone.clone());
            smithay::reexports::calloop::timer::TimeoutAction::Drop
        })
        .is_err()
    {
        dh.remove_global::<AnvilState<B>>(id);
    }
}

impl<BackendData: Backend + 'static> AnvilState<BackendData> {
    pub fn init(
        display: Display<AnvilState<BackendData>>,
        handle: LoopHandle<'static, AnvilState<BackendData>>,
        backend_data: BackendData,
        listen_on_socket: bool,
    ) -> AnvilState<BackendData> {
        let dh = display.handle();

        let clock = Clock::new();

        // init wayland clients
        let socket_name = if listen_on_socket {
            let source = ListeningSocketSource::new_auto().unwrap();
            let socket_name = source.socket_name().to_string_lossy().into_owned();
            handle
                .insert_source(source, |client_stream, _, data| {
                    match data
                        .display_handle
                        .insert_client(client_stream, Arc::new(ClientState::default()))
                    {
                        Ok(c) => {
                            if let Ok(who) = c.get_credentials(&data.display_handle) {
                                data.wm.started.note(who.pid);
                            }
                        }
                        Err(err) => warn!("Error adding wayland client: {}", err),
                    };
                })
                .expect("Failed to init wayland socket source");
            info!(name = socket_name, "Listening on wayland socket");
            Some(socket_name)
        } else {
            None
        };
        handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, data| {
                    profiling::scope!("dispatch_clients");
                    // (a client asked something: it may look different now, crate::redraw)
                    crate::redraw::dirty();
                    // Safety: we don't drop the display
                    unsafe {
                        display.get_mut().dispatch_clients(data).unwrap();
                    }
                    Ok(PostAction::Continue)
                },
            )
            .expect("Failed to init wayland server source");

        // init globals
        let compositor_state = CompositorState::new::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let layer_shell_state = WlrLayerShellState::new_with_filter::<Self, _>(&dh, crate::outman::trusted);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);
        let data_control_state =
            DataControlState::new::<Self, _>(&dh, Some(&primary_selection_state), crate::outman::trusted);
        let ext_data_control_state =
            smithay::wayland::selection::ext_data_control::DataControlState::new::<Self, _>(&dh, Some(&primary_selection_state), crate::outman::trusted);
        smithay::wayland::content_type::ContentTypeState::new::<Self>(&dh);
        smithay::wayland::alpha_modifier::AlphaModifierState::new::<Self>(&dh);
        smithay::wayland::shell::xdg::dialog::XdgDialogState::new::<Self>(&dh);
        let mut seat_state = SeatState::new();
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let xdg_activation_state = XdgActivationState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let presentation_state = PresentationState::new::<Self>(&dh, clock.id() as u32);
        let fractional_scale_manager_state = FractionalScaleManagerState::new::<Self>(&dh);
        let xdg_foreign_state = XdgForeignState::new::<Self>(&dh);
        let single_pixel_buffer_state = SinglePixelBufferState::new::<Self>(&dh);
        let fifo_manager_state = FifoManagerState::new::<Self>(&dh);
        let commit_timing_manager_state = CommitTimingManagerState::new::<Self>(&dh);
        let extras = crate::lock::Extras::new(&dh, handle.clone());
        crate::screencopy::init::<BackendData>(&dh);
        crate::colorman::init::<BackendData>(&dh);
        crate::vpointer::init::<BackendData>(&dh);
        let shares = crate::share::init::<BackendData>(&dh);
        crate::outman::init::<BackendData>(&dh);
        crate::gamma::init::<BackendData>(&dh);
        TextInputManagerState::new::<Self>(&dh);
        InputMethodManagerState::new::<Self, _>(&dh, crate::outman::trusted);
        VirtualKeyboardManagerState::new::<Self, _>(&dh, crate::outman::trusted);
        // Expose global only if backend supports relative motion events
        if BackendData::HAS_RELATIVE_MOTION {
            RelativePointerManagerState::new::<Self>(&dh);
        }
        PointerConstraintsState::new::<Self>(&dh);
        if BackendData::HAS_GESTURES {
            PointerGesturesState::new::<Self>(&dh);
        }
        TabletManagerState::new::<Self>(&dh);
        smithay::wayland::cursor_shape::CursorShapeManagerState::new::<Self>(&dh);
        crate::blur::offer::<BackendData>(&dh);
        crate::glass::offer::<BackendData>(&dh);
        SecurityContextState::new::<Self, _>(&dh, |client| {
            client
                .get_data::<ClientState>()
                .map_or(true, |client_state| client_state.security_context.is_none())
        });

        // init input
        let seat_name = backend_data.seat_name();
        let mut seat = seat_state.new_wl_seat(&dh, seat_name.clone());

        let pointer = seat.add_pointer();
        let mut wm = crate::wm::Wm::new();
        let (layout, variant, options) = (
            wm.config.input.layout.clone().unwrap_or_default(),
            wm.config.input.variant.clone().unwrap_or_default(),
            wm.config.input.options.clone(),
        );
        let xkb = XkbConfig { layout: &layout, variant: &variant, options, ..XkbConfig::default() };
        if seat.add_keyboard(xkb, 600, 25).is_err() {
            tracing::warn!("keyboard layout {layout:?} not usable: the default one");
            seat.add_keyboard(XkbConfig::default(), 600, 25).expect("Failed to initialize the keyboard");
            // (the refused one isn't written down as in use: a reload tries it again (#1005))
            wm.config.input.keep_keyboard(&Default::default());
        }

        let keyboard_shortcuts_inhibit_state = KeyboardShortcutsInhibitState::new::<Self>(&dh);

        #[cfg(feature = "xwayland")]
        let xwayland_shell_state = xwayland_shell::XWaylandShellState::new::<Self>(&dh.clone());

        #[cfg(feature = "xwayland")]
        XWaylandKeyboardGrabState::new::<Self>(&dh.clone());

        let mut wm = wm;
        if let Some(name) = socket_name.as_deref() {
            wm.ipc.path = crate::ipc::start(&handle, name);
        }
        AnvilState {
            backend_data,
            display_handle: dh,
            socket_name,
            running: Arc::new(AtomicBool::new(true)),
            handle,
            space: Space::default(),
            popups: PopupManager::default(),
            compositor_state,
            data_device_state,
            layer_shell_state,
            output_manager_state,
            primary_selection_state,
            data_control_state,
            ext_data_control_state,
            seat_state,
            keyboard_shortcuts_inhibit_state,
            shm_state,
            viewporter_state,
            xdg_activation_state,
            xdg_decoration_state,
            xdg_shell_state,
            presentation_state,
            fractional_scale_manager_state,
            xdg_foreign_state,
            single_pixel_buffer_state,
            fifo_manager_state,
            commit_timing_manager_state,
            extras,
            shares,
            shortcuts: Default::default(),
            gamma: Default::default(),
            dnd_icon: None,
            dnd_source: None,
            #[cfg(feature = "xwayland")]
            xdrag: None,
            #[cfg(feature = "xwayland")]
            xout: None,
            #[cfg(feature = "xwayland")]
            xout_on: None,
            #[cfg(feature = "xwayland")]
            xdrag_given: Default::default(),
            suppressed_keys: Vec::new(),
            x_grab: None,
            super_tap: None,
            super_codes: Vec::new(),
            super_tap_fire: false,
            cursor_status: CursorImageStatus::default_named(),
            seat_name,
            seat,
            pointer,
            clock,

            #[cfg(feature = "xwayland")]
            xwayland_shell_state,
            #[cfg(feature = "xwayland")]
            xwm: None,
            #[cfg(feature = "xwayland")]
            xdisplay: None,
            #[cfg(feature = "xwayland")]
            xclient: None,
            x11_scale: 1.0,
            x_began: None,
            x_tries: 0,
            x_token: None,
            #[cfg(feature = "debug")]
            renderdoc: renderdoc::RenderDoc::new().ok(),
            show_window_preview: false,
            wm,
        }
    }

    #[cfg(feature = "xwayland")]
    pub fn start_xwayland(&mut self) {
        use std::process::Stdio;

        use smithay::wayland::compositor::CompositorHandler;

        // (no Xwayland, or it can't start: Bedrock without X11 apps, not no Bedrock at all. It
        // stopped with "failed to start XWayland")
        // (where its sockets go: systemd or an X server makes that folder, and with neither (Alpine, Void, the
        // BSDs) no X11 app opened)
        self.x_began = Some(std::time::Instant::now());
        x11_folder(std::path::Path::new("/tmp/.X11-unix"));
        let started = XWayland::spawn(
            &self.display_handle,
            None,
            std::iter::empty::<(String, String)>(),
            true,
            Stdio::null(),
            Stdio::null(),
            |_| (),
        );
        let (xwayland, client) = match started {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("Xwayland couldn't start, so X11 apps can't open: {e}");
                return;
            }
        };

        let ret = self
            .handle
            .insert_source(xwayland, move |event, _, data| match event {
                XWaylandEvent::Ready {
                    x11_socket,
                    display_number,
                } => {
                    // (a new Xwayland counts at 1 until it's told)
                    data.xclient = Some(client.clone());
                    data.x11_scale = 1.0;
                    let wm = match X11Wm::start_wm(data.handle.clone(), x11_socket, client.clone()) {
                        Ok(wm) => wm,
                        Err(e) => {
                            tracing::error!("X11 apps can't open: {e}");
                            data.x_again();
                            return;
                        }
                    };

                    data.xwm = Some(wm);
                    // (what's on the clipboard now: a new Xwayland was told only of the next copy)
                    #[cfg(feature = "xwayland")]
                    if let Some(x) = data.xwm.as_mut() {
                        use smithay::wayland::selection::{data_device::current_data_device_selection_types, primary_selection::current_primary_selection_types};
                        for (what, types) in [(SelectionTarget::Clipboard, current_data_device_selection_types(&data.seat)), (SelectionTarget::Primary, current_primary_selection_types(&data.seat))] {
                            if types.is_some() {
                                let _ = x.new_selection(what, types);
                            }
                        }
                    }
                    data.x11_pointer();
                    data.xdisplay = Some(display_number);
                    data.x11_scale_apply();
                    data.x11_out_start(display_number);
                    data.maybe_autostart();
                }
                XWaylandEvent::Error => {
                    tracing::error!("Xwayland ended before it was ready");
                    data.x_again();
                }
            });
        match ret {
            Ok(t) => self.x_token = Some(t),
            Err(e) => tracing::error!("Failed to insert the XWaylandSource into the event loop: {}", e),
        }
    }

    /// X11 apps counted at the scale wanted now (the switch in Settings → Display, the screens'
    /// scales): Xwayland's screens are told anew, the apps the scale, the pointer made to match.
    /// Nothing when it is that already
    pub fn x11_scale_apply(&mut self) {
        use smithay::wayland::compositor::CompositorHandler;
        let Some(client) = self.xclient.clone() else { return };
        // (BEDROCK_X11_SCALE: a scale by hand, for a test)
        let by_hand = std::env::var("BEDROCK_X11_SCALE").ok().and_then(|s| s.parse::<f64>().ok()).filter(|k| (0.5..=8.0).contains(k));
        let k = by_hand.unwrap_or_else(|| crate::xscale::wanted(self.wm.config.look.x11_real, self.space.outputs().map(|o| o.current_scale().fractional_scale())));
        if (k - self.x11_scale).abs() < 1e-6 { return; }
        tracing::info!("X11 apps are counted at {k} now (it was {})", self.x11_scale);
        self.client_compositor_state(&client).set_client_scale(k);
        self.x11_scale = k;
        // (each screen said again: its size in Xwayland's own count)
        for o in self.space.outputs().cloned().collect::<Vec<_>>() {
            o.change_current_state(None, None, None, None);
        }
        if let Some(d) = self.xdisplay {
            let pointer = self.wm.config.look.cursor_size.or_else(|| std::env::var("XCURSOR_SIZE").ok().and_then(|s| s.parse().ok())).filter(|n| (8..=256).contains(n)).unwrap_or(24);
            crate::xscale::tell(d, k, pointer);
        }
        self.x11_pointer();
        self.relayout();
    }

    /// Xwayland gone: started again for the next X11 app. At once, or a while later when it had only just
    /// begun; one that can't start at all is let be after a few tries
    pub fn x_again(&mut self) {
        let soon = self.x_began.is_none_or(|t| t.elapsed().as_secs() < 10);
        self.x_tries = if soon { self.x_tries + 1 } else { 0 };
        if self.x_tries > 6 {
            tracing::error!("Xwayland keeps ending: X11 apps can't open until the next login");
            return;
        }
        let wait = smithay::reexports::calloop::timer::Timer::from_duration(std::time::Duration::from_millis(if soon { 1000 * self.x_tries as u64 } else { 100 }));
        let _ = self.handle.insert_source(wait, |_, _, data| {
            if data.xwm.is_none() {
                // (the old one's display number free first, so the new one gets it: what the shell
                // starts still looks for that number)
                if let Some(t) = data.x_token.take() {
                    data.handle.remove(t);
                }
                data.start_xwayland();
            }
            smithay::reexports::calloop::timer::TimeoutAction::Drop
        });
    }
}

/// the folder for X11's sockets, open to every user as X makes it (each may take only their own away); one
/// that's there is left as it is
#[cfg(feature = "xwayland")]
fn x11_folder(p: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::create_dir(p).is_ok() {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o1777));
    }
}

#[cfg(all(test, feature = "xwayland"))]
#[test]
fn the_x11_folder_is_made_once() {
    use std::os::unix::fs::PermissionsExt;
    let p = std::env::temp_dir().join(format!("bedrock-x11-{}", std::process::id()));
    x11_folder(&p);
    let mode = || std::fs::metadata(&p).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(), 0o1777);
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    x11_folder(&p);
    assert_eq!(mode(), 0o755);
    std::fs::remove_dir(&p).unwrap();
}

#[cfg(feature = "xwayland")]
impl<BackendData: Backend + 'static> AnvilState<BackendData> {
    /// the pointer moved while something is dragged from a Wayland app: an X11 window under it is
    /// told (crate::xdrag), as it can't see the drag itself
    pub fn x11_drag_moved(&mut self) {
        let Some(source) = self.dnd_source.clone() else { return };
        let pos = self.pointer.current_location();
        let under = if source.is_alive() { self.surface_under(pos) } else { None };
        let win = under.and_then(|(f, loc)| {
            let s = f.wl_surface()?.into_owned();
            let x = self.space.elements().find_map(|w| w.0.x11_surface().filter(|x| x.wl_surface().as_ref() == Some(&s)).cloned())?;
            Some((x, loc))
        });
        let was = self.xdrag.as_ref().and_then(|d| d.number());
        let Some((x, loc)) = win else {
            if let Some(d) = self.xdrag.as_mut() {
                d.leave();
            }
            self.x11_drag_untaken(was);
            return;
        };
        if self.xdrag.is_none() {
            let Some(display) = self.xdisplay else { return };
            let (tx, rx) = smithay::reexports::calloop::channel::channel();
            let got = self.handle.insert_source(rx, |e, _, data| {
                if let smithay::reexports::calloop::channel::Event::Msg(t) = e {
                    data.x11_drag_told(t);
                }
            });
            if got.is_err() {
                return;
            }
            self.xdrag = crate::xdrag::XDrag::start(display, tx);
        }
        // (its place on the X11 screen: where the window is there, and where in it the pointer is)
        let scale = x.wl_surface().and_then(|s| s.client()).map_or(1.0, |c| self.client_compositor_state(&c).client_scale());
        let at = (x.geometry().loc.to_f64() + (pos - loc)).to_physical(scale);
        let time = self.clock.now().as_millis();
        let kinds = || smithay::wayland::selection::data_device::with_source_metadata(&source, |m| m.mime_types.clone()).unwrap_or_default();
        if let Some(d) = self.xdrag.as_mut() {
            if !d.over(x.window_id(), kinds, at.x as i32, at.y as i32, time) {
                // (Xwayland ended and started again: a new one, with the next move)
                self.xdrag = None;
            }
        }
        self.x11_drag_untaken(was);
    }

    /// off the window that said it takes what is dragged: the pointer says "copy" no longer, till
    /// the next one has answered (#781)
    fn x11_drag_untaken(&mut self, was: Option<u64>) {
        let Some(d) = self.xdrag.as_mut().filter(|d| d.takes && d.number() != was) else { return };
        d.takes = false;
        self.x11_drag_shows(false);
    }

    fn x11_drag_shows(&mut self, yes: bool) {
        use smithay::reexports::wayland_server::protocol::wl_data_device_manager::DndAction;
        // (the app it comes from shows the pointer for it: it'll be copied, or can't go here)
        let Some(s) = self.dnd_source.as_ref().filter(|s| s.is_alive()) else { return };
        let kind = smithay::wayland::selection::data_device::with_source_metadata(s, |m| m.mime_types.first().cloned()).ok().flatten();
        s.target(if yes { kind } else { None });
        if s.version() >= 3 {
            s.action(if yes { DndAction::Copy } else { DndAction::empty() });
        }
    }

    /// X11 apps' own drags listened for
    fn x11_out_start(&mut self, display: u32) {
        let (tx, rx) = smithay::reexports::calloop::channel::channel();
        let got = self.handle.insert_source(rx, |e, _, data| {
            if let smithay::reexports::calloop::channel::Event::Msg(t) = e {
                data.x11_out_told(t);
            }
        });
        if got.is_ok() {
            self.xout = crate::xout::XOut::start(display, tx);
        }
    }

    /// whether the window this grab began on is an X11 app's
    fn x11_grab(&self) -> Option<smithay::input::pointer::GrabStartData<Self>> {
        let start = self.pointer.grab_start_data()?;
        let s = start.focus.as_ref()?.0.wl_surface()?.into_owned();
        let x11 = s.client().is_some_and(|c| c.get_data::<smithay::xwayland::XWaylandClientData>().is_some());
        x11.then_some(start)
    }

    fn x11_out_told(&mut self, t: crate::xout::Tell) {
        use crate::xout::Tell;
        match t {
            Tell::Began => {
                // (an app may claim it without dragging: only with a button held on its window)
                self.xout_on = self.x11_grab().map(|_| XOutDrag::default());
                self.x11_out_moved();
            }
            Tell::Kinds(k) => {
                if let Some(d) = self.xout_on.as_mut() {
                    d.kinds = k;
                }
                self.x11_out_moved();
            }
            Tell::Ended => {
                let Some(d) = self.xout_on.take() else {
                    // (never left lying over the X11 windows, whatever came before)
                    if let Some(x) = self.xout.as_mut() {
                        x.over(false);
                    }
                    return;
                };
                if d.offered {
                    d.off.store(true, std::sync::atomic::Ordering::Relaxed);
                    let pointer = self.pointer.clone();
                    let time = self.clock.now().as_millis();
                    pointer.unset_grab(self, smithay::utils::SERIAL_COUNTER.next_serial(), time);
                }
                if let Some(x) = self.xout.as_mut() {
                    x.over(false);
                }
            }
        }
    }

    /// the app dragging shown whether it can be dropped where it is
    fn x11_out_takes(&mut self) {
        let yes = self.xout_on.as_ref().is_some_and(|d| d.on.is_some() && d.kind && d.how);
        if let Some(x) = self.xout.as_mut() {
            x.takes(yes);
        }
    }

    /// the pointer moved while an X11 app drags something: over a Wayland window our own X11 one
    /// is put under it, and what is dragged offered there
    pub fn x11_out_moved(&mut self) {
        if self.xout_on.is_none() {
            return;
        }
        let offered = self.xout_on.as_ref().is_some_and(|d| d.offered);
        let Some(start) = self.x11_grab().or_else(|| if offered { self.pointer.grab_start_data() } else { None }) else {
            // (let go of before it got anywhere: over)
            self.xout_on = None;
            if let Some(x) = self.xout.as_mut() {
                x.over(false);
            }
            return;
        };
        let pos = self.pointer.current_location();
        let under = self.surface_under(pos);
        let on = under.as_ref().and_then(|(f, _)| f.wl_surface().map(|s| s.into_owned()));
        let x11 = on.as_ref().and_then(|s| s.client()).is_some_and(|c| c.get_data::<smithay::xwayland::XWaylandClientData>().is_some());
        if let Some(x) = self.xout.as_mut() {
            x.over(!x11);
        }
        let wl = on.filter(|_| !x11);
        let Some(d) = self.xout_on.as_mut() else { return };
        if !d.offered && !d.kinds.is_empty() && !x11 {
            d.offered = true;
            let meta = smithay::wayland::selection::data_device::SourceMetadata {
                mime_types: d.kinds.clone(),
                // (a copy always: a move would have the app it came from delete its own)
                dnd_action: smithay::reexports::wayland_server::protocol::wl_data_device_manager::DndAction::Copy,
            };
            let (dh, seat, off) = (self.display_handle.clone(), self.seat.clone(), d.off.clone());
            let serial = smithay::utils::SERIAL_COUNTER.next_serial();
            smithay::wayland::selection::data_device::start_dnd_keeping(&dh, &seat, self, serial, start, meta, off);
            // (the app under the pointer hears of it now, not with the next move)
            let time = self.clock.now().as_millis();
            let pointer = self.pointer.clone();
            pointer.motion(self, under, &smithay::input::pointer::MotionEvent { location: pos, serial, time });
            pointer.frame(self);
        }
        let Some(d) = self.xout_on.as_mut() else { return };
        if d.on != wl {
            // (another window: it hasn't said yet)
            d.on = wl;
            d.kind = false;
            d.how = false;
            self.x11_out_takes();
        }
    }

    fn x11_drag_told(&mut self, t: crate::xdrag::Tell) {
        use crate::xdrag::Tell;
        use std::os::fd::AsFd;
        let now = self.xdrag.as_ref().and_then(|d| d.number());
        match t {
            Tell::Takes(n, yes) => {
                // (an answer from a window it has left by now says nothing)
                let Some(d) = self.xdrag.as_mut().filter(|_| now == Some(n)) else { return };
                d.takes = yes;
                self.x11_drag_shows(yes);
            }
            Tell::Give(n, kind, fd) => {
                let s = self.xdrag_given.iter().find(|g| g.1 == n).map(|g| &g.2).or(self.dnd_source.as_ref().filter(|_| now == Some(n)));
                if let Some(s) = s.filter(|s| s.is_alive()) {
                    s.send(kind, fd.as_fd());
                }
            }
            Tell::Done(n, taken) => {
                let Some(i) = self.xdrag_given.iter().position(|g| g.1 == n) else { return };
                let (_, _, s) = self.xdrag_given.remove(i);
                if !s.is_alive() {
                } else if !taken {
                    s.cancelled();
                } else if s.version() >= 3 {
                    s.dnd_finished();
                }
            }
            // (the bridge is gone: what was dropped through it never gets there, and the app it
            // came from is told. It stayed first in line, and later drops got its answers (#780))
            Tell::Gone(id) => {
                for (_, _, s) in self.xdrag_given.extract_if(.., |g| g.0 == id) {
                    if s.is_alive() {
                        s.cancelled();
                    }
                }
                if self.xdrag.as_ref().is_some_and(|d| d.id == id) {
                    self.xdrag = None;
                    self.x11_drag_shows(false);
                }
            }
        }
    }
}

impl<BackendData: Backend + 'static> AnvilState<BackendData> {
    /// a fingerprint of what's where: the screens, the windows (place, size), the panels, the
    /// keyboard's focus, the pointer and its picture, a drag's icon. A change in it wakes the
    /// resting screens (crate::redraw), whatever made it. Not contents: a client's new picture
    /// comes with its request, which says so itself
    /// a commit on `output` held for a time it named (commit-timing): let through only by a pass
    /// at or after that time, so the screen keeps looking until then (crate::redraw)
    pub fn commits_held(&self, output: &Output) -> bool {
        let mut held = false;
        let mut look = |states: &smithay::wayland::compositor::SurfaceData| {
            if let Some(c) = states.data_map.get::<CommitTimerBarrierStateUserData>() {
                held |= c.lock().unwrap_or_else(|e| e.into_inner()).next_deadline().is_some();
            }
        };
        for w in self.space.elements() {
            w.with_surfaces(|_, st| look(st));
        }
        for l in smithay::desktop::layer_map_for_output(output).layers() {
            l.with_surfaces(|_, st| look(st));
        }
        if let Some(l) = self.extras.lock_surfaces.get(&output.name()) {
            with_surfaces_surface_tree(l.wl_surface(), |_, st| look(st));
        }
        if let CursorImageStatus::Surface(ref s) = self.cursor_status {
            with_surfaces_surface_tree(s, |_, st| look(st));
        }
        held
    }

    pub fn scene_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        use smithay::wayland::seat::WaylandFocus;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // (smithay's rectangles and points aren't Hash: their numbers are)
        let r = |r: Option<smithay::utils::Rectangle<i32, smithay::utils::Logical>>| r.map(|r| (r.loc.x, r.loc.y, r.size.w, r.size.h));
        for o in self.space.outputs() {
            r(self.space.output_geometry(o)).hash(&mut h);
            let map = smithay::desktop::layer_map_for_output(o);
            for l in map.layers() {
                l.wl_surface().id().hash(&mut h);
                r(map.layer_geometry(l)).hash(&mut h);
            }
        }
        for e in self.space.elements() {
            e.wl_surface().map(|s| s.id()).hash(&mut h);
            self.space.element_location(e).map(|p| (p.x, p.y)).hash(&mut h);
            r(Some(smithay::desktop::space::SpaceElement::geometry(e))).hash(&mut h);
        }
        self.seat.get_keyboard().and_then(|k| k.current_focus()).and_then(|f| f.wl_surface().map(|s| s.id())).hash(&mut h);
        let p = self.pointer.current_location();
        ((p.x * 4.0) as i64, (p.y * 4.0) as i64).hash(&mut h);
        match &self.cursor_status {
            CursorImageStatus::Hidden => 0u8.hash(&mut h),
            CursorImageStatus::Named(n) => { 1u8.hash(&mut h); n.name().hash(&mut h); }
            CursorImageStatus::Surface(s) => { 2u8.hash(&mut h); s.id().hash(&mut h); }
        }
        self.dnd_icon.as_ref().map(|d| d.surface.id()).hash(&mut h);
        self.wm.corner.to_bits().hash(&mut h);
        h.finish()
    }

    pub fn pre_repaint(&mut self, output: &Output, frame_target: impl Into<Time<Monotonic>>) {
        let frame_target = frame_target.into();

        #[allow(clippy::mutable_key_type)]
        let mut clients: HashMap<ClientId, Client> = HashMap::new();
        self.space.elements().for_each(|window| {
            window.with_surfaces(|surface, states| {
                if let Some(mut commit_timer_state) = states
                    .data_map
                    .get::<CommitTimerBarrierStateUserData>()
                    .map(|commit_timer| commit_timer.lock().unwrap_or_else(|e| e.into_inner()))
                {
                    commit_timer_state.signal_until(frame_target);
                    // (none when its app has just gone: its window is still in the list till the
                    // next turn. Unwrapped, an app ending at that moment took the session with it)
                    if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                }
            });
        });

        let map = smithay::desktop::layer_map_for_output(output);
        for layer_surface in map.layers() {
            layer_surface.with_surfaces(|surface, states| {
                if let Some(mut commit_timer_state) = states
                    .data_map
                    .get::<CommitTimerBarrierStateUserData>()
                    .map(|commit_timer| commit_timer.lock().unwrap_or_else(|e| e.into_inner()))
                {
                    commit_timer_state.signal_until(frame_target);
                    // (none when its app has just gone: its window is still in the list till the
                    // next turn. Unwrapped, an app ending at that moment took the session with it)
                    if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                }
            });
        }
        // Drop the lock to the layer map before calling blocker_cleared, which might end up
        // calling the commit handler which in turn again could access the layer map.
        std::mem::drop(map);

        // (a lock screen that says when its pictures are due stood still at the first)
        if let Some(lock) = self.extras.lock_surfaces.get(&output.name()) {
            with_surfaces_surface_tree(lock.wl_surface(), |surface, states| {
                if let Some(c) = states.data_map.get::<CommitTimerBarrierStateUserData>() {
                    c.lock().unwrap_or_else(|e| e.into_inner()).signal_until(frame_target);
                    if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                }
            });
        }

        if let CursorImageStatus::Surface(ref surface) = self.cursor_status {
            with_surfaces_surface_tree(surface, |surface, states| {
                if let Some(mut commit_timer_state) = states
                    .data_map
                    .get::<CommitTimerBarrierStateUserData>()
                    .map(|commit_timer| commit_timer.lock().unwrap_or_else(|e| e.into_inner()))
                {
                    commit_timer_state.signal_until(frame_target);
                    // (none when its app has just gone: its window is still in the list till the
                    // next turn. Unwrapped, an app ending at that moment took the session with it)
                    if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                }
            });
        }

        if let Some(surface) = self.dnd_icon.as_ref().map(|icon| &icon.surface) {
            with_surfaces_surface_tree(surface, |surface, states| {
                if let Some(mut commit_timer_state) = states
                    .data_map
                    .get::<CommitTimerBarrierStateUserData>()
                    .map(|commit_timer| commit_timer.lock().unwrap_or_else(|e| e.into_inner()))
                {
                    commit_timer_state.signal_until(frame_target);
                    // (none when its app has just gone: its window is still in the list till the
                    // next turn. Unwrapped, an app ending at that moment took the session with it)
                    if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                }
            });
        }

        let dh = self.display_handle.clone();
        for client in clients.into_values() {
            self.client_compositor_state(&client).blocker_cleared(self, &dh);
        }
    }

    #[allow(clippy::type_complexity)]
    pub fn post_repaint(
        &mut self,
        output: &Output,
        time: impl Into<Duration>,
        dmabuf_feedback: Option<SurfaceDmabufFeedback>,
        render_element_states: &RenderElementStates,
    ) {
        let _part = crate::part::span(6);
        let time = time.into();
        let throttle = Some(Duration::from_secs(1));
        // (A surface is told to draw its next frame once in each refresh of its screen, not at
        // each pass: a pass can come several times within one (a resting screen woken, a pass
        // that drew nothing), and an app that draws whenever it's told then ran far ahead of the
        // screen, its frames thrown away and the rest unevenly spaced. As niri does it)
        let cycle = crate::redraw::cycle(output);
        let due = |surface: &WlSurface, states: &smithay::wayland::compositor::SurfaceData| -> Option<Output> {
            let primary = surface_primary_scanout_output(surface, states)?;
            let Some(c) = cycle else { return Some(primary) };
            if primary != *output {
                return Some(primary);
            }
            // (nothing to tell: its turn isn't used up. An app that asks a little later within this
            // refresh, its picture drawn at once (redraw::early), is told then, not one later)
            if states.cached_state.get::<smithay::wayland::compositor::SurfaceAttributes>().current().frame_callbacks.is_empty() {
                return None;
            }
            states.data_map.insert_if_missing_threadsafe(|| FrameTold(std::sync::Mutex::new(None)));
            let told = states.data_map.get::<FrameTold>()?;
            let mut told = told.0.lock().unwrap_or_else(|e| e.into_inner());
            let now = (output.downgrade(), c);
            if told.as_ref() == Some(&now) {
                return None;
            }
            *told = Some(now);
            Some(primary)
        };

        #[allow(clippy::mutable_key_type)]
        let mut clients: HashMap<ClientId, Client> = HashMap::new();

        self.space.elements().for_each(|window| {
            window.with_surfaces(|surface, states| {
                let primary_scanout_output = surface_primary_scanout_output(surface, states);

                if let Some(output) = primary_scanout_output.as_ref() {
                    with_fractional_scale(states, |fraction_scale| {
                        fraction_scale.set_preferred_scale(output.current_scale().fractional_scale());
                    });
                }

                if primary_scanout_output
                    .as_ref()
                    .map(|o| o == output)
                    .unwrap_or(true)
                {
                    let fifo_barrier = states
                        .cached_state
                        .get::<FifoBarrierCachedState>()
                        .current()
                        .barrier
                        .take();

                    if let Some(fifo_barrier) = fifo_barrier {
                        fifo_barrier.signal();
                        // (none when its app has just gone: its window is still in the list till the
                        // next turn. Unwrapped, an app ending at that moment took the session with it)
                        if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                    }
                }
            });

            let on = self.space.outputs_for_element(window);
            // (just past the screen's edge: told it may draw once a second. Its new size waited for
            // that, and it stayed as it was in the strip till it was scrolled to)
            if on.is_empty() && window.home().as_deref() == Some(output.name().as_str()) {
                window.send_frame(output, time, throttle, |_, _| None);
            }
            if on.contains(output) {
                window.send_frame(output, time, throttle, due);
                if let Some(dmabuf_feedback) = dmabuf_feedback.as_ref() {
                    window.send_dmabuf_feedback(output, surface_primary_scanout_output, |surface, _| {
                        select_dmabuf_feedback(
                            surface,
                            render_element_states,
                            &dmabuf_feedback.render_feedback,
                            &dmabuf_feedback.scanout_feedback,
                        )
                    });
                }
            }
        });
        let map = smithay::desktop::layer_map_for_output(output);
        for layer_surface in map.layers() {
            layer_surface.with_surfaces(|surface, states| {
                let primary_scanout_output = surface_primary_scanout_output(surface, states);

                if let Some(output) = primary_scanout_output.as_ref() {
                    with_fractional_scale(states, |fraction_scale| {
                        fraction_scale.set_preferred_scale(output.current_scale().fractional_scale());
                    });
                }

                if primary_scanout_output
                    .as_ref()
                    .map(|o| o == output)
                    .unwrap_or(true)
                {
                    let fifo_barrier = states
                        .cached_state
                        .get::<FifoBarrierCachedState>()
                        .current()
                        .barrier
                        .take();

                    if let Some(fifo_barrier) = fifo_barrier {
                        fifo_barrier.signal();
                        // (none when its app has just gone: its window is still in the list till the
                        // next turn. Unwrapped, an app ending at that moment took the session with it)
                        if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                    }
                }
            });

            layer_surface.send_frame(output, time, throttle, due);
            if let Some(dmabuf_feedback) = dmabuf_feedback.as_ref() {
                layer_surface.send_dmabuf_feedback(output, surface_primary_scanout_output, |surface, _| {
                    select_dmabuf_feedback(
                        surface,
                        render_element_states,
                        &dmabuf_feedback.render_feedback,
                        &dmabuf_feedback.scanout_feedback,
                    )
                });
            }
        }
        // Drop the lock to the layer map before calling blocker_cleared, which might end up
        // calling the commit handler which in turn again could access the layer map.
        std::mem::drop(map);

        // (the lock screen on this screen told when to draw its next frame, as windows and panels
        // are: without it the lock drew only when its own timers woke it, choppy and late)
        if let Some(lock) = self.extras.lock_surfaces.get(&output.name()) {
            let surface = lock.wl_surface().clone();
            let k = output.current_scale().fractional_scale();
            with_surfaces_surface_tree(&surface, |surface, states| {
                // (this screen's scale: a lock on the second one was told the first one's)
                with_fractional_scale(states, |f| f.set_preferred_scale(k));
                let fifo_barrier = states.cached_state.get::<FifoBarrierCachedState>().current().barrier.take();
                if let Some(fifo_barrier) = fifo_barrier {
                    fifo_barrier.signal();
                    if let Some(client) = surface.client() {
                        clients.insert(client.id(), client);
                    }
                }
            });
            let o = output.clone();
            smithay::desktop::utils::send_frames_surface_tree(&surface, output, time, throttle, move |_, _| Some(o.clone()));
        }

        // (an app's own mouse picture and the one it drags along move on when they're told they were
        // shown, by the screen the mouse is on: they were never told, and stood still)
        let mouse_here = self.space.output_geometry(output).is_some_and(|g| g.to_f64().contains(self.pointer.current_location()));

        if let CursorImageStatus::Surface(ref surface) = self.cursor_status {
            with_surfaces_surface_tree(surface, |surface, states| {
                let primary_scanout_output = surface_primary_scanout_output(surface, states);

                if let Some(output) = primary_scanout_output.as_ref() {
                    with_fractional_scale(states, |fraction_scale| {
                        fraction_scale.set_preferred_scale(output.current_scale().fractional_scale());
                    });
                }

                if primary_scanout_output
                    .as_ref()
                    .map(|o| o == output)
                    .unwrap_or(true)
                {
                    let fifo_barrier = states
                        .cached_state
                        .get::<FifoBarrierCachedState>()
                        .current()
                        .barrier
                        .take();

                    if let Some(fifo_barrier) = fifo_barrier {
                        fifo_barrier.signal();
                        // (none when its app has just gone: its window is still in the list till the
                        // next turn. Unwrapped, an app ending at that moment took the session with it)
                        if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                    }
                }
            });
            if mouse_here {
                let o = output.clone();
                smithay::desktop::utils::send_frames_surface_tree(surface, output, time, throttle, move |_, _| Some(o.clone()));
            }
        }

        if let Some(surface) = self.dnd_icon.as_ref().map(|icon| &icon.surface) {
            with_surfaces_surface_tree(surface, |surface, states| {
                let primary_scanout_output = surface_primary_scanout_output(surface, states);

                if let Some(output) = primary_scanout_output.as_ref() {
                    with_fractional_scale(states, |fraction_scale| {
                        fraction_scale.set_preferred_scale(output.current_scale().fractional_scale());
                    });
                }

                if primary_scanout_output
                    .as_ref()
                    .map(|o| o == output)
                    .unwrap_or(true)
                {
                    let fifo_barrier = states
                        .cached_state
                        .get::<FifoBarrierCachedState>()
                        .current()
                        .barrier
                        .take();

                    if let Some(fifo_barrier) = fifo_barrier {
                        fifo_barrier.signal();
                        // (none when its app has just gone: its window is still in the list till the
                        // next turn. Unwrapped, an app ending at that moment took the session with it)
                        if let Some(client) = surface.client() { clients.insert(client.id(), client); }
                    }
                }
            });
            if mouse_here {
                let o = output.clone();
                smithay::desktop::utils::send_frames_surface_tree(surface, output, time, throttle, move |_, _| Some(o.clone()));
            }
        }

        let dh = self.display_handle.clone();
        for client in clients.into_values() {
            self.client_compositor_state(&client).blocker_cleared(self, &dh);
        }
    }
}

pub fn update_primary_scanout_output(
    space: &Space<WindowElement>,
    output: &Output,
    dnd_icon: &Option<DndIcon>,
    cursor_status: &CursorImageStatus,
    render_element_states: &RenderElementStates,
) {
    space.elements().for_each(|window| {
        window.with_surfaces(|surface, states| {
            update_surface_primary_scanout_output(
                surface,
                output,
                states,
                render_element_states,
                default_primary_scanout_output_compare,
            );
        });
    });
    let map = smithay::desktop::layer_map_for_output(output);
    for layer_surface in map.layers() {
        layer_surface.with_surfaces(|surface, states| {
            update_surface_primary_scanout_output(
                surface,
                output,
                states,
                render_element_states,
                default_primary_scanout_output_compare,
            );
        });
    }

    if let CursorImageStatus::Surface(ref surface) = cursor_status {
        with_surfaces_surface_tree(surface, |surface, states| {
            update_surface_primary_scanout_output(
                surface,
                output,
                states,
                render_element_states,
                default_primary_scanout_output_compare,
            );
        });
    }

    if let Some(surface) = dnd_icon.as_ref().map(|icon| &icon.surface) {
        with_surfaces_surface_tree(surface, |surface, states| {
            update_surface_primary_scanout_output(
                surface,
                output,
                states,
                render_element_states,
                default_primary_scanout_output_compare,
            );
        });
    }
}

#[derive(Debug, Clone)]
pub struct SurfaceDmabufFeedback {
    pub render_feedback: DmabufFeedback,
    pub scanout_feedback: DmabufFeedback,
}

#[profiling::function]
pub fn take_presentation_feedback(
    output: &Output,
    space: &Space<WindowElement>,
    render_element_states: &RenderElementStates,
) -> OutputPresentationFeedback {
    let mut output_presentation_feedback = OutputPresentationFeedback::new(output);

    space.elements().for_each(|window| {
        if space.outputs_for_element(window).contains(output) {
            window.take_presentation_feedback(
                &mut output_presentation_feedback,
                surface_primary_scanout_output,
                |surface, _| surface_presentation_feedback_flags_from_states(surface, render_element_states),
            );
        }
    });
    let map = smithay::desktop::layer_map_for_output(output);
    for layer_surface in map.layers() {
        layer_surface.take_presentation_feedback(
            &mut output_presentation_feedback,
            surface_primary_scanout_output,
            |surface, _| surface_presentation_feedback_flags_from_states(surface, render_element_states),
        );
    }

    output_presentation_feedback
}

pub trait Backend {
    const HAS_RELATIVE_MOTION: bool = false;
    const HAS_GESTURES: bool = false;
    /// a session of its own (from the login screen), not a window in another desktop: only then
    /// are the user manager's names and the screen-sharing portals Bedrock's to change
    const OWN_SESSION: bool = false;
    /// a screen can show another's picture (OutputConf::mirror): only with real screens
    const MIRRORS: bool = false;
    fn seat_name(&self) -> String;
    fn reset_buffers(&mut self, output: &Output);
    fn early_import(&mut self, surface: &WlSurface);
    fn update_led_state(&mut self, led_state: LedState);
    /// the mice and touchpads connected: their settings applied again (Settings changed them)
    fn pointer_settings(&mut self, _input: &crate::config::InputConf) {}
    /// the screens powered off (blank, their display controllers off) or on again: only a
    /// session of Bedrock's own has screens to turn off (in a window it's the host's)
    fn screens_power(_state: &mut AnvilState<Self>, _on: bool)
    where
        Self: Sized,
    {
    }
    /// every screen set up from nothing, for one that stays dark (`bedrock msg screens-again`)
    fn screens_again(_state: &mut AnvilState<Self>)
    where
        Self: Sized,
    {
    }
    /// a screen drawn off the screen for a screen capture: its pixels (B, G, R, X in memory) and
    /// size handed to `into` where the graphics card's copy of them lies (no copy of the whole
    /// screen made in between: one per frame of a screen share was 15 MB for a 1440p screen)
    fn capture(
        state: &mut AnvilState<Self>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        upright: bool,
        into: &mut dyn FnMut(&[u8], smithay::utils::Size<i32, smithay::utils::Buffer>) -> Result<(), String>,
    ) -> Result<(), String>
    where
        Self: Sized;
    /// variable refresh rate on each screen: its name, whether the screen and card can, whether it
    /// follows its frames right now
    fn vrr_states(_state: &AnvilState<Self>) -> Vec<(String, bool, bool)>
    where
        Self: Sized,
    {
        Vec::new()
    }
    /// a picture an old app handed over through wl_drm (olddrm.rs): whether the card takes it
    fn old_buffer(_state: &mut AnvilState<Self>, _dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf) -> bool
    where
        Self: Sized,
    {
        false
    }
    /// HDR on each screen: its name, what it can (None: no HDR there), whether it's in HDR now
    fn hdr_states(_state: &AnvilState<Self>) -> Vec<(String, Option<crate::hdr::Caps>, bool)>
    where
        Self: Sized,
    {
        Vec::new()
    }
    /// a screen drawn as it's seen straight onto an app's picture on the graphics card (share.rs);
    /// the mark is passed once it's there
    fn capture_card(
        _state: &mut AnvilState<Self>,
        _output: &Output,
        _pointer: Option<crate::screencopy::PointerShot>,
        _onto: &mut smithay::backend::allocator::dmabuf::Dmabuf,
    ) -> Result<crate::screencopy::Mark, String>
    where
        Self: Sized,
    {
        Err("not here".into())
    }
    /// what changed on a screen since `tracker` last looked (physical boxes; empty: nothing),
    /// found without drawing it: change-only screen captures wait on it
    fn capture_changed(
        state: &mut AnvilState<Self>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        tracker: &mut smithay::backend::renderer::damage::OutputDamageTracker,
    ) -> Result<Vec<smithay::utils::Rectangle<i32, smithay::utils::Physical>>, String>
    where
        Self: Sized;
    /// something done with the renderer apps' surfaces are drawn with (share.rs: a shared window)
    fn gles(
        state: &mut AnvilState<Self>,
        f: &mut dyn FnMut(&mut smithay::backend::renderer::gles::GlesRenderer) -> Result<(), String>,
    ) -> Result<(), String>
    where
        Self: Sized;
    /// one window drawn alone, at most `max` across and down: its RGBA pixels and size
    fn capture_window(
        _state: &mut AnvilState<Self>,
        _w: &crate::shell::WindowElement,
        _max: (i32, i32),
    ) -> Result<(Vec<u8>, smithay::utils::Size<i32, smithay::utils::Buffer>), String>
    where
        Self: Sized,
    {
        Err("not here".into())
    }
    /// every screen connected, on or off, with what it can show (wlr-output-management)
    fn screens(state: &AnvilState<Self>) -> Vec<crate::outman::ScreenInfo>
    where
        Self: Sized,
    {
        crate::outman::screens_of_space(state)
    }
    /// a screen's settings changed (old to new): applied now
    fn reconfigure(state: &mut AnvilState<Self>, name: &str, _old: &crate::config::OutputConf, new: &crate::config::OutputConf) -> Result<(), String>
    where
        Self: Sized,
    {
        crate::outman::place_live(state, name, new)
    }
    /// how many steps a screen's colour ramps have (None: can't be set here)
    fn gamma_size(_state: &mut AnvilState<Self>, _output: &Output) -> Option<u32>
    where
        Self: Sized,
    {
        None
    }
    /// another session is in front: the screens aren't Bedrock's now
    fn away(_state: &AnvilState<Self>) -> bool
    where
        Self: Sized,
    {
        false
    }
    /// a screen's colour ramps (red, green, blue one after the other; None: normal)
    fn set_gamma(_state: &mut AnvilState<Self>, _output: &Output, _ramp: Option<&[u16]>) -> Result<(), String>
    where
        Self: Sized,
    {
        Err("not on this backend".into())
    }
    /// HDMI scaling (underscan.rs): each screen's borders read from its file again and set; what
    /// each has and can take, by name (`can` false: its graphics driver has no such setting)
    fn underscan(_state: &mut AnvilState<Self>) -> serde_json::Value
    where
        Self: Sized,
    {
        serde_json::json!({})
    }
}


/// which refresh of which screen a surface was last told to draw its next frame in (post_repaint)
struct FrameTold(std::sync::Mutex<Option<(smithay::output::WeakOutput, u32)>>);
