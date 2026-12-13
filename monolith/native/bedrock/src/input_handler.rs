use std::{convert::TryInto, process::Command, sync::atomic::Ordering};

use crate::{focus::PointerFocusTarget, shell::FullscreenSurface, AnvilState};

#[cfg(feature = "udev")]
use crate::udev::UdevData;
#[cfg(feature = "udev")]
use smithay::backend::renderer::DebugFlags;

use smithay::{
    backend::input::{
        self, Axis, AxisSource, Event, InputBackend, InputEvent, KeyState, KeyboardKeyEvent,
        PointerAxisEvent, PointerButtonEvent,
    },
    desktop::{layer_map_for_output, WindowSurfaceType},
    input::{
        keyboard::{keysyms as xkb, FilterResult, Keysym, ModifiersState},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    output::Scale,
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1,
        wayland_server::protocol::wl_pointer,
    },
    utils::{Logical, Point, Rectangle, Serial, Transform, SERIAL_COUNTER as SCOUNTER},
    wayland::{
        compositor::with_states,
        input_method::InputMethodSeat,
        keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat,
        shell::wlr_layer::{KeyboardInteractivity, Layer as WlrLayer, LayerSurfaceCachedState},
    },
};

#[cfg(any(feature = "winit", feature = "x11", feature = "udev"))]
use smithay::backend::input::AbsolutePositionEvent;

#[cfg(any(feature = "winit", feature = "x11"))]
use smithay::output::Output;
use tracing::{debug, error, info};

use crate::state::Backend;
#[cfg(feature = "udev")]
use smithay::{
    backend::{
        input::{
            Device, DeviceCapability, GestureBeginEvent, GestureEndEvent, GesturePinchUpdateEvent as _,
            GestureSwipeUpdateEvent as _, PointerMotionEvent, ProximityState, TabletToolButtonEvent,
            TabletToolEvent, TabletToolProximityEvent, TabletToolTipEvent, TabletToolTipState, TouchEvent,
        },
        session::Session,
    },
    input::{
        pointer::{
            GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
            GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent, GestureSwipeUpdateEvent,
            RelativeMotionEvent,
        },
        touch::{DownEvent, UpEvent},
    },
    reexports::wayland_server::DisplayHandle,
    wayland::{
        pointer_constraints::{with_pointer_constraint, PointerConstraint},
        seat::WaylandFocus,
        tablet_manager::{TabletDescriptor, TabletSeatTrait},
    },
};

impl<BackendData: Backend> AnvilState<BackendData> {
    fn process_common_key_action(&mut self, action: KeyAction) {
        match action {
            KeyAction::None => (),

            KeyAction::Wm(a) => {
                if let Err(e) = self.wm_action(&a) {
                    tracing::warn!("{a}: {e}");
                }
            }

            KeyAction::Quit => {
                info!("Quitting.");
                self.running.store(false, Ordering::SeqCst);
            }

            KeyAction::Run(cmd) => {
                info!(cmd, "Starting program");

                if let Err(e) = Command::new(&cmd)
                    .envs(
                        self.socket_name
                            .clone()
                            .map(|v| ("WAYLAND_DISPLAY", v))
                            .into_iter()
                            .chain(
                                #[cfg(feature = "xwayland")]
                                self.xdisplay.map(|v| ("DISPLAY", format!(":{}", v))),
                                #[cfg(not(feature = "xwayland"))]
                                None,
                            ),
                    )
                    .spawn()
                {
                    error!(cmd, err = %e, "Failed to start program");
                }
            }

            KeyAction::TogglePreview => {
                self.show_window_preview = !self.show_window_preview;
            }

            KeyAction::ToggleDecorations => {
                for element in self.space.elements() {
                    #[allow(irrefutable_let_patterns)]
                    if let Some(toplevel) = element.0.toplevel() {
                        let mode_changed = toplevel.with_pending_state(|state| {
                            if let Some(current_mode) = state.decoration_mode {
                                let new_mode =
                                    if current_mode == zxdg_toplevel_decoration_v1::Mode::ClientSide {
                                        zxdg_toplevel_decoration_v1::Mode::ServerSide
                                    } else {
                                        zxdg_toplevel_decoration_v1::Mode::ClientSide
                                    };
                                state.decoration_mode = Some(new_mode);
                                true
                            } else {
                                false
                            }
                        });

                        if mode_changed && toplevel.is_initial_configure_sent() {
                            toplevel.send_pending_configure();
                        }
                    }
                }
            }

            _ => unreachable!(
                "Common key action handler encountered backend specific action {:?}",
                action
            ),
        }
    }

    fn keyboard_key_to_action<B: InputBackend>(&mut self, evt: B::KeyboardKeyEvent) -> KeyAction {
        let keycode = evt.key_code();
        let state = evt.state();
        debug!(?keycode, ?state, "key");
        let serial = SCOUNTER.next_serial();
        let time = Event::time_msec(&evt);
        let mut suppressed_keys = self.suppressed_keys.clone();
        let keyboard = self.seat.get_keyboard().unwrap();
        self.extras.idle.notify_activity(&self.seat);
        // (a menu that had the keys and is gone (the launcher closed by a click outside it): the
        // keys back to the window now, not at the next frame. Over a still fullscreen window no
        // frame came, and what was typed next went to the closed menu, lost)
        self.layer_keys_back();

        // (locked: the keys to the lock screen alone, no actions; a VT switch still works)
        if self.is_locked() {
            self.focus_lock();
            return keyboard
                .input(self, keycode, state, serial, time, |_, modifiers, handle| {
                    if let KeyState::Pressed = state {
                        if let Some(KeyAction::VtSwitch(vt)) = process_keyboard_shortcut(*modifiers, handle.modified_sym()) {
                            return FilterResult::Intercept(KeyAction::VtSwitch(vt));
                        }
                    }
                    FilterResult::Forward
                })
                .unwrap_or(KeyAction::None);
        }

        for layer in self.layer_shell_state.layer_surfaces().rev() {
            let data = with_states(layer.wl_surface(), |states| {
                *states.cached_state.get::<LayerSurfaceCachedState>().current()
            });
            if data.keyboard_interactivity == KeyboardInteractivity::Exclusive
                && (data.layer == WlrLayer::Top || data.layer == WlrLayer::Overlay)
            {
                let surface = self.space.outputs().find_map(|o| {
                    let map = layer_map_for_output(o);
                    let cloned = map.layers().find(|l| l.layer_surface() == &layer).cloned();
                    cloned
                });
                // (a menu that takes the keyboard (the launcher, a prompt): it gets the keys, but
                // Bedrock's own shortcuts are still looked at first below, as on niri and Hyprland.
                // Handing it every key, as Anvil did, left no shortcut working while one was open)
                // (one with no picture is hidden: it doesn't take the keys)
                let shown = smithay::backend::renderer::utils::with_renderer_surface_state(layer.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false);
                if let Some(surface) = surface.filter(|_| shown) {
                    let want: crate::focus::KeyboardFocusTarget = surface.into();
                    if keyboard.current_focus().as_ref() != Some(&want) {
                        keyboard.set_focus(self, Some(want), serial);
                    }
                    break;
                };
            }
        }

        // (an app may ask for every key, Bedrock's shortcuts too: a game or a VM. Only the focused
        // window's ask counts, and only while it's fullscreen: Anvil took the window under the
        // pointer's, granted to anything, and an Electron app (Discord) asking left most Super
        // keys dead on the desktop)
        let inhibited = self
            .wm
            .focused
            .and_then(|id| self.wm.windows.get(&id).cloned())
            .filter(|w| self.wm.win(crate::wm::win_id(w)).is_some_and(|x| x.fullscreen))
            .and_then(|window| {
                let surface = window.wl_surface()?;
                self.seat.keyboard_shortcuts_inhibitor_for_surface(&surface)
            })
            .map(|inhibitor| inhibitor.is_active())
            .unwrap_or(false);

        let action = keyboard
            .input(self, keycode, state, serial, time, |data, modifiers, handle| {
                let keysym = handle.modified_sym();

                debug!(
                    ?state,
                    mods = ?modifiers,
                    keysym = ::xkbcommon::xkb::keysym_get_name(keysym),
                    "keysym"
                );

                // If the key is pressed and triggered a action
                // we will not forward the key to the client.
                // Additionally add the key to the suppressed keys
                // so that we can decide on a release if the key
                // should be forwarded to the client or not.
                // (Super pressed and let go alone: a tap. Anything else in between (a key, a
                // click, the wheel), or held long, isn't one)
                let is_super = matches!(::xkbcommon::xkb::keysym_get_name(keysym).as_str(), "Super_L" | "Super_R");
                if let KeyState::Pressed = state {
                    data.super_tap = (is_super && !modifiers.shift && !modifiers.ctrl && !modifiers.alt && !inhibited).then(std::time::Instant::now);
                } else if is_super {
                    if data.super_tap.take().is_some_and(|t| t.elapsed().as_millis() < 700) && !inhibited {
                        data.super_tap_fire = true;
                    }
                }
                if let KeyState::Pressed = state {
                    if KEY_TRACE.load(std::sync::atomic::Ordering::Relaxed) {
                        let raw = handle.raw_latin_sym_or_raw_current_sym().unwrap_or(keysym);
                        tracing::info!(
                            "key: {} (latin {}) super {} shift {} ctrl {} alt {} | shortcuts inhibited {} | bind {:?} | keys with {:?}",
                            ::xkbcommon::xkb::keysym_get_name(keysym),
                            ::xkbcommon::xkb::keysym_get_name(raw),
                            modifiers.logo, modifiers.shift, modifiers.ctrl, modifiers.alt, inhibited,
                            data.bind_for(modifiers, raw),
                            data.seat.get_keyboard().and_then(|k| k.current_focus()).map(|f| match f {
                                crate::focus::KeyboardFocusTarget::Window(_) => "window",
                                crate::focus::KeyboardFocusTarget::LayerSurface(_) => "layer (bar/menu)",
                                crate::focus::KeyboardFocusTarget::Popup(_) => "popup",
                                crate::focus::KeyboardFocusTarget::Lock(_) => "lock",
                            }),
                        );
                    }
                    // (a screenshot's keys work over it all the same, as on KDE and GNOME: games (SDL,
                    // Wine) ask for every key in fullscreen, and Print did nothing there)
                    let raw = handle.raw_latin_sym_or_raw_current_sym().unwrap_or(keysym);
                    let shot = inhibited.then(|| data.bind_for(modifiers, raw)).flatten().filter(|a| crate::wm::always_bound(a));
                    if let Some(a) = shot {
                        suppressed_keys.push(keysym);
                        FilterResult::Intercept(KeyAction::Wm(a))
                    } else if !inhibited {
                        let action = process_keyboard_shortcut(*modifiers, keysym)
                            .or_else(|| data.bind_for(modifiers, raw).map(KeyAction::Wm));

                        if action.is_some() {
                            suppressed_keys.push(keysym);
                        }

                        action
                            .map(FilterResult::Intercept)
                            .unwrap_or(FilterResult::Forward)
                    } else {
                        FilterResult::Forward
                    }
                } else {
                    let suppressed = suppressed_keys.contains(&keysym);
                    if suppressed {
                        suppressed_keys.retain(|k| *k != keysym);
                        FilterResult::Intercept(KeyAction::None)
                    } else {
                        FilterResult::Forward
                    }
                }
            })
            .unwrap_or(KeyAction::None);
        // (Alt+Tab ends when Alt (and Super, for a Super+Tab bound to it) is let go)
        if self.wm.cycle.is_some() {
            let m = keyboard.modifier_state();
            if !m.alt && !m.logo {
                self.cycle_end();
            }
        }

        self.suppressed_keys = suppressed_keys;
        // (a tap of Super: its action, the key itself handed on as it was)
        // (only in Desktop mode, as the start menu: on the tiling layouts Super is held for keys,
        // and a tap opening the launcher got in the way)
        if std::mem::take(&mut self.super_tap_fire) && matches!(action, KeyAction::None) && self.wm.desk.on {
            if let Some(a) = self.wm.super_tap.clone() {
                return KeyAction::Wm(a);
            }
        }
        action
    }

    /// Super held down now: the modifier on AND a Super key among the keys held. The modifier
    /// alone stayed on after a lost key release or a latched/locked Mod4, and every left drag
    /// then moved the window under the pointer, wherever it was held
    fn super_held(&self) -> bool {
        self.seat.get_keyboard().is_some_and(|k| {
            k.modifier_state().logo
                && k.with_pressed_keysyms(|keys| {
                    keys.iter().any(|h| {
                        h.raw_syms().iter().chain(std::iter::once(&h.modified_sym())).any(|s| {
                            matches!(::xkbcommon::xkb::keysym_get_name(*s).as_str(), "Super_L" | "Super_R" | "Meta_L" | "Meta_R" | "Hyper_L" | "Hyper_R")
                        })
                    })
                })
        })
    }

    fn on_pointer_button<B: InputBackend>(&mut self, evt: B::PointerButtonEvent) {
        let serial = SCOUNTER.next_serial();
        let button = evt.button_code();

        let state = wl_pointer::ButtonState::from(evt.state());

        // (Super with the left or right button: the window moved or resized, not clicked)
        self.extras.idle.notify_activity(&self.seat);
        // (a click: a Super tap is no tap any more)
        self.super_tap = None;
        // (Desktop mode: a window's edge held, it's resized from there)
        if wl_pointer::ButtonState::Pressed == state
            && !self.is_locked()
            && !self.super_held()
            && self.desk_edge_press(button, serial)
        {
            return;
        }
        if wl_pointer::ButtonState::Pressed == state
            && !self.is_locked()
            && self.super_held()
            && !self.shell_layer_under(self.pointer.current_location())
            && self.super_button(button, serial)
        {
            let pointer = self.pointer.clone();
            pointer.button(self, &ButtonEvent { button, state: state.try_into().unwrap(), serial, time: evt.time_msec() });
            pointer.frame(self);
            return;
        }
        if wl_pointer::ButtonState::Pressed == state {
            self.update_keyboard_focus(self.pointer.current_location(), serial);
        };
        let pointer = self.pointer.clone();
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state: state.try_into().unwrap(),
                serial,
                time: evt.time_msec(),
            },
        );
        pointer.frame(self);
    }

    fn update_keyboard_focus(&mut self, location: Point<f64, Logical>, serial: Serial) {
        if self.is_locked() {
            // (a click on another screen's lock surface: the keys go there)
            if let Some((s, _)) = self.lock_surface_at(location) {
                let keyboard = self.seat.get_keyboard().unwrap();
                keyboard.set_focus(self, Some(crate::focus::KeyboardFocusTarget::Lock(s)), serial);
            }
            return;
        }
        let keyboard = self.seat.get_keyboard().unwrap();
        let touch = self.seat.get_touch();
        let input_method = self.seat.input_method();
        // change the keyboard focus unless the pointer or keyboard is grabbed
        // We test for any matching surface type here but always use the root
        // (in case of a window the toplevel) surface for the focus.
        // So for example if a user clicks on a subsurface or popup the toplevel
        // will receive the keyboard focus. Directly assigning the focus to the
        // matching surface leads to issues with clients dismissing popups and
        // subsurface menus (for example firefox-wayland).
        // see here for a discussion about that issue:
        // https://gitlab.freedesktop.org/wayland/wayland/-/issues/294
        if !self.pointer.is_grabbed()
            && (!keyboard.is_grabbed() || input_method.keyboard_grabbed())
            && !touch.map(|touch| touch.is_grabbed()).unwrap_or(false)
        {
            let output = self.space.output_under(location).next().cloned();
            if let Some(output) = output.as_ref() {
                let output_geo = self.space.output_geometry(output).unwrap();
                // (over a fullscreen window, a panel above it that takes keys (the share picker, the
                // launcher) gets them when clicked, as it gets the click (surface_under). The
                // fullscreen window was given them first, and typing went to the game)
                let full = output.user_data().get::<FullscreenSurface>().and_then(|f| f.get());
                if full.is_some() {
                    let layers = layer_map_for_output(output);
                    if let Some((layer, _, _)) = layer_hit(&layers, location - output_geo.loc.to_f64(), &[WlrLayer::Overlay])
                        .filter(|(l, _, _)| l.cached_state().keyboard_interactivity != KeyboardInteractivity::None)
                    {
                        let layer = layer.clone();
                        drop(layers);
                        keyboard.set_focus(self, Some(layer.into()), serial);
                        return;
                    }
                }
                if let Some(window) = full
                {
                    if let Some((_, _)) =
                        window.surface_under(location - output_geo.loc.to_f64(), WindowSurfaceType::ALL)
                    {
                        #[cfg(feature = "xwayland")]
                        if let Some(surface) = window.0.x11_surface() {
                            self.xwm.as_mut().unwrap().raise_window(surface).unwrap();
                        }
                        keyboard.set_focus(self, Some(window.into()), serial);
                        return;
                    }
                }

                let layers = layer_map_for_output(output);
                if let Some((layer, _, _)) = layer_hit(&layers, location - output_geo.loc.to_f64(), &[WlrLayer::Overlay, WlrLayer::Top]) {
                    // (a panel clicked: it gets the keys if it takes them; either way the click
                    // is the panel's, not the window behind it's)
                    if layer.can_receive_keyboard_focus() {
                        keyboard.set_focus(self, Some(layer.into()), serial);
                    }
                    return;
                }
            }

            if let Some((window, _)) = self.window_under(location) {
                self.space.raise_element(&window, true);
                #[cfg(feature = "xwayland")]
                if let Some(surface) = window.0.x11_surface() {
                    self.xwm.as_mut().unwrap().raise_window(surface).unwrap();
                }
                keyboard.set_focus(self, Some(window.into()), serial);
                return;
            }

            if let Some(output) = output.as_ref() {
                let output_geo = self.space.output_geometry(output).unwrap();
                let layers = layer_map_for_output(output);
                if let Some((layer, _, _)) = layer_hit(&layers, location - output_geo.loc.to_f64(), &[WlrLayer::Bottom, WlrLayer::Background]) {
                    if layer.can_receive_keyboard_focus() {
                        keyboard.set_focus(self, Some(layer.into()), serial);
                    }
                }
            };
        }
    }

    /// a panel of the shell above the windows under the pointer (a menu, the bar): Super + a click
    /// there is the shell's (it moves its menus with Super + drag). Taken as the window's under
    /// it, Super + drag moved that window, or panned the canvas, and no menu could be moved
    pub fn shell_layer_under_pub(&self, pos: Point<f64, Logical>) -> bool {
        self.shell_layer_under(pos)
    }

    fn shell_layer_under(&self, pos: Point<f64, Logical>) -> bool {
        let Some(output) = self.space.outputs().find(|o| self.space.output_geometry(o).is_some_and(|g| g.to_f64().contains(pos))) else { return false };
        let g = self.space.output_geometry(output).unwrap_or_default();
        layer_hit(&layer_map_for_output(output), pos - g.loc.to_f64(), &[WlrLayer::Overlay, WlrLayer::Top]).is_some()
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(PointerFocusTarget, Point<f64, Logical>)> {
        let output = self.space.outputs().find(|o| {
            let geometry = self.space.output_geometry(o).unwrap();
            // (not rounded: the pointer is kept at 2559.999 on a 2560-wide screen, which rounded
            // to the next screen's first pixel and found nothing under it: the strips along the
            // screen's right and bottom edges (Quick access, the dock's) never got the pointer)
            geometry.to_f64().contains(pos)
        })?;
        let output_geo = self.space.output_geometry(output).unwrap();
        if self.is_locked() {
            // (locked: the lock surface alone)
            let (s, at) = self.lock_surface_at(pos)?;
            return Some((PointerFocusTarget::from(s), at));
        }
        let layers = layer_map_for_output(output);

        let mut under = None;
        let full = output.user_data().get::<FullscreenSurface>().and_then(|f| f.get());
        // (over a fullscreen window: the Overlay panels that take the keyboard (the screen-share
        // picker, the launcher, a menu, a prompt) take the pointer too. They're drawn over it, but
        // the window got every click and none could be picked. Panels that don't take the keys
        // (Quick access's edge strip, notifications) leave a game its clicks, as before)
        // (a menu holding all the keys open there (the launcher, the wallpaper picker): every
        // Overlay surface under the pointer, its click-catching cover too. Else a click outside
        // the launcher went to the game, the launcher never closed, and the next keys typed
        // went into its search)
        let modal = full.is_some() && modal_open(&layers);
        let asking = full.as_ref().and_then(|_| {
            layer_hit(&layers, pos - output_geo.loc.to_f64(), &[WlrLayer::Overlay])
                .filter(|(l, _, _)| modal || l.cached_state().keyboard_interactivity != KeyboardInteractivity::None)
        });
        if let Some((_, surface, loc)) = asking {
            under = Some((PointerFocusTarget::from(surface), loc + output_geo.loc));
        } else if let Some((surface, loc)) = full
            .and_then(|w| w.surface_under(pos - output_geo.loc.to_f64(), WindowSurfaceType::ALL))
        {
            under = Some((surface, loc + output_geo.loc));
        } else if let Some(focus) = layer_hit(&layers, pos - output_geo.loc.to_f64(), &[WlrLayer::Overlay, WlrLayer::Top])
            .map(|(_, surface, loc)| (PointerFocusTarget::from(surface), loc + output_geo.loc))
        {
            under = Some(focus)
        } else if let Some((window, loc)) = self.window_under(pos) {
            // (a zoomed canvas: the point inside the window as it is unzoomed; the place handed
            // with it makes the window see that point, worked out again at every move)
            let z = self.canvas_zoom_at(pos).unwrap_or(1.0);
            let geo = smithay::desktop::space::SpaceElement::geometry(&window);
            let local = if z != 1.0 { (pos - (loc + geo.loc).to_f64()).downscale(z) + geo.loc.to_f64() } else { pos - loc.to_f64() };
            if let Some((surface, surf_loc)) = window.surface_under(local, WindowSurfaceType::ALL) {
                return Some((surface, pos - local + surf_loc.to_f64()));
            }
        } else if let Some(focus) = layer_hit(&layers, pos - output_geo.loc.to_f64(), &[WlrLayer::Bottom, WlrLayer::Background])
            .map(|(_, surface, loc)| (PointerFocusTarget::from(surface), loc + output_geo.loc))
        {
            under = Some(focus)
        };
        under.map(|(s, l)| (s, l.to_f64()))
    }

    fn on_pointer_axis<B: InputBackend>(&mut self, evt: B::PointerAxisEvent) {
        self.extras.idle.notify_activity(&self.seat);
        self.super_tap = None;
        let horizontal_amount = evt
            .amount(input::Axis::Horizontal)
            .unwrap_or_else(|| evt.amount_v120(input::Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.);
        let vertical_amount = evt
            .amount(input::Axis::Vertical)
            .unwrap_or_else(|| evt.amount_v120(input::Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.);
        let horizontal_amount_discrete = evt.amount_v120(input::Axis::Horizontal);
        let vertical_amount_discrete = evt.amount_v120(input::Axis::Vertical);

        // (Canvas, as DriftWM: Super and the wheel anywhere, or the wheel on empty canvas, zoom
        // about the pointer; two fingers on a touchpad over empty canvas (or with Super) pan it,
        // coasting when lifted. Super+Shift and the wheel still pan)
        let mods = self.seat.get_keyboard().map(|k| k.modifier_state()).unwrap_or_default();
        if self.wm.mode == crate::layout::Mode::Drift && !self.is_locked() && !(mods.logo && mods.shift) {
            let p = self.pointer.current_location();
            let empty = self.window_under(p).is_none()
                && self.space.output_under(p).next().is_some_and(|o| {
                    let g = self.space.output_geometry(o).unwrap_or_default();
                    layer_hit(&layer_map_for_output(o), p - g.loc.to_f64(), &[WlrLayer::Overlay, WlrLayer::Top, WlrLayer::Bottom]).is_none()
                });
            if mods.logo || empty {
                if evt.source() == AxisSource::Finger {
                    let lifted = evt.amount(Axis::Horizontal) == Some(0.0) && evt.amount(Axis::Vertical).is_none_or(|v| v == 0.0)
                        || evt.amount(Axis::Vertical) == Some(0.0) && evt.amount(Axis::Horizontal).is_none_or(|v| v == 0.0);
                    if self.wm_finger_pan(horizontal_amount, vertical_amount, lifted) {
                        return;
                    }
                } else if self.wm_scroll_zoom(vertical_amount) {
                    return;
                }
            }
        }
        if mods.logo && !self.is_locked() {
            let (dx, dy) = if mods.shift { (vertical_amount * 4.0, 0.0) } else { (horizontal_amount * 4.0, vertical_amount * 4.0) };
            if self.wm_scroll_pan(dx, dy) {
                return;
            }
            let (wx, wy) = if mods.shift { (vertical_amount, 0.0) } else { (horizontal_amount, vertical_amount) };
            if self.wm_wheel(wx, wy) {
                return;
            }
        }

        {
            let mut frame = AxisFrame::new(evt.time_msec()).source(evt.source());
            if horizontal_amount != 0.0 {
                frame = frame.relative_direction(Axis::Horizontal, evt.relative_direction(Axis::Horizontal));
                frame = frame.value(Axis::Horizontal, horizontal_amount);
                if let Some(discrete) = horizontal_amount_discrete {
                    frame = frame.v120(Axis::Horizontal, discrete as i32);
                }
            }
            if vertical_amount != 0.0 {
                frame = frame.relative_direction(Axis::Vertical, evt.relative_direction(Axis::Vertical));
                frame = frame.value(Axis::Vertical, vertical_amount);
                if let Some(discrete) = vertical_amount_discrete {
                    frame = frame.v120(Axis::Vertical, discrete as i32);
                }
            }
            if evt.source() == AxisSource::Finger {
                if evt.amount(Axis::Horizontal) == Some(0.0) {
                    frame = frame.stop(Axis::Horizontal);
                }
                if evt.amount(Axis::Vertical) == Some(0.0) {
                    frame = frame.stop(Axis::Vertical);
                }
            }
            let pointer = self.pointer.clone();
            pointer.axis(self, frame);
            pointer.frame(self);
        }
    }
}

#[cfg(any(feature = "winit", feature = "x11"))]
impl<BackendData: Backend> AnvilState<BackendData> {
    pub fn process_input_event_windowed<B: InputBackend>(&mut self, event: InputEvent<B>, output_name: &str) {
        match event {
            InputEvent::Keyboard { event } => match self.keyboard_key_to_action::<B>(event) {
                KeyAction::ScaleUp => {
                    let output = self
                        .space
                        .outputs()
                        .find(|o| o.name() == output_name)
                        .unwrap()
                        .clone();

                    let current_scale = output.current_scale().fractional_scale();
                    let new_scale = current_scale + 0.25;
                    output.change_current_state(None, None, Some(Scale::Fractional(new_scale)), None);

                    self.fixup_screens();
                    self.backend_data.reset_buffers(&output);
                }

                KeyAction::ScaleDown => {
                    let output = self
                        .space
                        .outputs()
                        .find(|o| o.name() == output_name)
                        .unwrap()
                        .clone();

                    let current_scale = output.current_scale().fractional_scale();
                    let new_scale = f64::max(1.0, current_scale - 0.25);
                    output.change_current_state(None, None, Some(Scale::Fractional(new_scale)), None);

                    self.fixup_screens();
                    self.backend_data.reset_buffers(&output);
                }

                KeyAction::RotateOutput => {
                    let output = self
                        .space
                        .outputs()
                        .find(|o| o.name() == output_name)
                        .unwrap()
                        .clone();

                    let current_transform = output.current_transform();
                    let new_transform = match current_transform {
                        Transform::Normal => Transform::_90,
                        Transform::_90 => Transform::_180,
                        Transform::_180 => Transform::_270,
                        Transform::_270 => Transform::Flipped,
                        Transform::Flipped => Transform::Flipped90,
                        Transform::Flipped90 => Transform::Flipped180,
                        Transform::Flipped180 => Transform::Flipped270,
                        Transform::Flipped270 => Transform::Normal,
                    };
                    tracing::info!(?current_transform, ?new_transform, output = ?output.name(), "changing output transform");
                    output.change_current_state(None, Some(new_transform), None, None);
                    self.fixup_screens();
                    self.backend_data.reset_buffers(&output);
                }

                action => match action {
                    KeyAction::None
                    | KeyAction::Quit
                    | KeyAction::Run(_)
                    | KeyAction::Wm(_)
                    | KeyAction::TogglePreview
                    | KeyAction::ToggleDecorations => self.process_common_key_action(action),

                    _ => tracing::warn!(
                        ?action,
                        output_name,
                        "Key action unsupported on on output backend.",
                    ),
                },
            },

            InputEvent::PointerMotionAbsolute { event } => {
                let output = self
                    .space
                    .outputs()
                    .find(|o| o.name() == output_name)
                    .unwrap()
                    .clone();
                self.on_pointer_move_absolute_windowed::<B>(event, &output)
            }
            InputEvent::PointerButton { event } => self.on_pointer_button::<B>(event),
            InputEvent::PointerAxis { event } => self.on_pointer_axis::<B>(event),
            _ => (), // other events are not handled in anvil (yet)
        }
    }

    fn on_pointer_move_absolute_windowed<B: InputBackend>(
        &mut self,
        evt: B::PointerMotionAbsoluteEvent,
        output: &Output,
    ) {
        self.extras.idle.notify_activity(&self.seat);
        let output_geo = self.space.output_geometry(output).unwrap();

        let pos = evt.position_transformed(output_geo.size) + output_geo.loc.to_f64();
        let serial = SCOUNTER.next_serial();

        let pointer = self.pointer.clone();
        let under = self.surface_under(pos);
        // (nested in a window, the host gives places only: the movement between them is handed on
        // too, as on a real mouse. Without it nothing that follows the pointer's own movement
        // moved here (a held Monolith menu, a game's camera))
        let d = pos - pointer.current_location();
        if d.x != 0.0 || d.y != 0.0 {
            let utime = evt.time_msec() as u64 * 1000;
            pointer.relative_motion(self, under.clone(), &RelativeMotionEvent { delta: d, delta_unaccel: d, utime });
        }
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial,
                time: evt.time_msec(),
            },
        );
        pointer.frame(self);
        self.wm_hover();
    }

    pub fn release_all_keys(&mut self) {
        let keyboard = self.seat.get_keyboard().unwrap();
        for keycode in keyboard.pressed_keys() {
            keyboard.input(
                self,
                keycode,
                KeyState::Released,
                SCOUNTER.next_serial(),
                0,
                |_, _, _| FilterResult::Forward::<bool>,
            );
        }
    }
}

#[cfg(feature = "udev")]
impl AnvilState<UdevData> {
    pub fn process_input_event<B: InputBackend>(&mut self, dh: &DisplayHandle, event: InputEvent<B>) {
        match event {
            InputEvent::Keyboard { event, .. } => match self.keyboard_key_to_action::<B>(event) {
                #[cfg(feature = "udev")]
                KeyAction::VtSwitch(vt) => {
                    info!(to = vt, "Trying to switch vt");
                    if let Err(err) = self.backend_data.session.change_vt(vt) {
                        error!(vt, "Error switching vt: {}", err);
                    }
                }
                KeyAction::Screen(num) => {
                    let geometry = self
                        .space
                        .outputs()
                        .nth(num)
                        .map(|o| self.space.output_geometry(o).unwrap());

                    if let Some(geometry) = geometry {
                        let x = geometry.loc.x as f64 + geometry.size.w as f64 / 2.0;
                        let y = geometry.size.h as f64 / 2.0;
                        let location = (x, y).into();
                        let pointer = self.pointer.clone();
                        let under = self.surface_under(location);
                        pointer.motion(
                            self,
                            under,
                            &MotionEvent {
                                location,
                                serial: SCOUNTER.next_serial(),
                                time: self.clock.now().as_millis(),
                            },
                        );
                        pointer.frame(self);
                    }
                }
                KeyAction::ScaleUp => {
                    let pos = self.pointer.current_location().to_i32_floor();
                    let output = self
                        .space
                        .outputs()
                        .find(|o| self.space.output_geometry(o).unwrap().contains(pos))
                        .cloned();

                    if let Some(output) = output {
                        let (output_location, scale) = (
                            self.space.output_geometry(&output).unwrap().loc,
                            output.current_scale().fractional_scale(),
                        );
                        let new_scale = scale + 0.25;
                        output.change_current_state(None, None, Some(Scale::Fractional(new_scale)), None);

                        let rescale = scale / new_scale;
                        let output_location = output_location.to_f64();
                        let mut pointer_output_location = self.pointer.current_location() - output_location;
                        pointer_output_location.x *= rescale;
                        pointer_output_location.y *= rescale;
                        let pointer_location = output_location + pointer_output_location;

                        self.fixup_screens();
                        let pointer = self.pointer.clone();
                        let under = self.surface_under(pointer_location);
                        pointer.motion(
                            self,
                            under,
                            &MotionEvent {
                                location: pointer_location,
                                serial: SCOUNTER.next_serial(),
                                time: self.clock.now().as_millis(),
                            },
                        );
                        pointer.frame(self);
                        self.backend_data.reset_buffers(&output);
                    }
                }
                KeyAction::ScaleDown => {
                    let pos = self.pointer.current_location().to_i32_floor();
                    let output = self
                        .space
                        .outputs()
                        .find(|o| self.space.output_geometry(o).unwrap().contains(pos))
                        .cloned();

                    if let Some(output) = output {
                        let (output_location, scale) = (
                            self.space.output_geometry(&output).unwrap().loc,
                            output.current_scale().fractional_scale(),
                        );
                        let new_scale = f64::max(1.0, scale - 0.25);
                        output.change_current_state(None, None, Some(Scale::Fractional(new_scale)), None);

                        let rescale = scale / new_scale;
                        let output_location = output_location.to_f64();
                        let mut pointer_output_location = self.pointer.current_location() - output_location;
                        pointer_output_location.x *= rescale;
                        pointer_output_location.y *= rescale;
                        let pointer_location = output_location + pointer_output_location;

                        self.fixup_screens();
                        let pointer = self.pointer.clone();
                        let under = self.surface_under(pointer_location);
                        pointer.motion(
                            self,
                            under,
                            &MotionEvent {
                                location: pointer_location,
                                serial: SCOUNTER.next_serial(),
                                time: self.clock.now().as_millis(),
                            },
                        );
                        pointer.frame(self);
                        self.backend_data.reset_buffers(&output);
                    }
                }
                KeyAction::RotateOutput => {
                    let pos = self.pointer.current_location().to_i32_floor();
                    let output = self
                        .space
                        .outputs()
                        .find(|o| self.space.output_geometry(o).unwrap().contains(pos))
                        .cloned();

                    if let Some(output) = output {
                        let current_transform = output.current_transform();
                        let new_transform = match current_transform {
                            Transform::Normal => Transform::_90,
                            Transform::_90 => Transform::_180,
                            Transform::_180 => Transform::_270,
                            Transform::_270 => Transform::Flipped,
                            Transform::Flipped => Transform::Flipped90,
                            Transform::Flipped90 => Transform::Flipped180,
                            Transform::Flipped180 => Transform::Flipped270,
                            Transform::Flipped270 => Transform::Normal,
                        };
                        output.change_current_state(None, Some(new_transform), None, None);
                        self.fixup_screens();
                        self.backend_data.reset_buffers(&output);
                    }
                }
                KeyAction::ToggleTint => {
                    let mut debug_flags = self.backend_data.debug_flags();
                    debug_flags.toggle(DebugFlags::TINT);
                    self.backend_data.set_debug_flags(debug_flags);
                }

                action => match action {
                    KeyAction::None
                    | KeyAction::Quit
                    | KeyAction::Run(_)
                    | KeyAction::Wm(_)
                    | KeyAction::TogglePreview
                    | KeyAction::ToggleDecorations => self.process_common_key_action(action),

                    _ => unreachable!(),
                },
            },
            InputEvent::PointerMotion { event, .. } => self.on_pointer_move::<B>(dh, event),
            InputEvent::PointerMotionAbsolute { event, .. } => self.on_pointer_move_absolute::<B>(dh, event),
            InputEvent::PointerButton { event, .. } => self.on_pointer_button::<B>(event),
            InputEvent::PointerAxis { event, .. } => self.on_pointer_axis::<B>(event),
            InputEvent::TabletToolAxis { event, .. } => self.on_tablet_tool_axis::<B>(event),
            InputEvent::TabletToolProximity { event, .. } => self.on_tablet_tool_proximity::<B>(dh, event),
            InputEvent::TabletToolTip { event, .. } => self.on_tablet_tool_tip::<B>(event),
            InputEvent::TabletToolButton { event, .. } => self.on_tablet_button::<B>(event),
            InputEvent::GestureSwipeBegin { event, .. } => self.on_gesture_swipe_begin::<B>(event),
            InputEvent::GestureSwipeUpdate { event, .. } => self.on_gesture_swipe_update::<B>(event),
            InputEvent::GestureSwipeEnd { event, .. } => self.on_gesture_swipe_end::<B>(event),
            InputEvent::GesturePinchBegin { event, .. } => self.on_gesture_pinch_begin::<B>(event),
            InputEvent::GesturePinchUpdate { event, .. } => self.on_gesture_pinch_update::<B>(event),
            InputEvent::GesturePinchEnd { event, .. } => self.on_gesture_pinch_end::<B>(event),
            InputEvent::GestureHoldBegin { event, .. } => self.on_gesture_hold_begin::<B>(event),
            InputEvent::GestureHoldEnd { event, .. } => self.on_gesture_hold_end::<B>(event),

            InputEvent::TouchDown { event } => self.on_touch_down::<B>(event),
            InputEvent::TouchUp { event } => self.on_touch_up::<B>(event),
            InputEvent::TouchMotion { event } => self.on_touch_motion::<B>(event),
            InputEvent::TouchFrame { event } => self.on_touch_frame::<B>(event),
            InputEvent::TouchCancel { event } => self.on_touch_cancel::<B>(event),

            InputEvent::DeviceAdded { device } => {
                if device.has_capability(DeviceCapability::TabletTool) {
                    self.seat
                        .tablet_seat()
                        .add_tablet::<Self>(dh, &TabletDescriptor::from(&device));
                }
                if device.has_capability(DeviceCapability::Touch) && self.seat.get_touch().is_none() {
                    self.seat.add_touch();
                }
            }
            InputEvent::DeviceRemoved { device } => {
                if device.has_capability(DeviceCapability::TabletTool) {
                    let tablet_seat = self.seat.tablet_seat();

                    tablet_seat.remove_tablet(&TabletDescriptor::from(&device));

                    // If there are no tablets in seat we can remove all tools
                    if tablet_seat.count_tablets() == 0 {
                        tablet_seat.clear_tools();
                    }
                }
            }
            _ => {
                // other events are not handled in anvil (yet)
            }
        }
    }

    fn on_pointer_move<B: InputBackend>(&mut self, _dh: &DisplayHandle, evt: B::PointerMotionEvent) {
        self.extras.idle.notify_activity(&self.seat);
        self.extras.pointer_moved = true;
        let mut pointer_location = self.pointer.current_location();
        let serial = SCOUNTER.next_serial();

        let pointer = self.pointer.clone();
        let under = self.surface_under(pointer_location);

        let mut pointer_locked = false;
        let mut pointer_confined = false;
        let mut confine_region = None;
        if let Some((surface, surface_loc)) = under
            .as_ref()
            .and_then(|(target, l)| Some((target.wl_surface()?, l)))
        {
            with_pointer_constraint(&surface, &pointer, |constraint| match constraint {
                Some(constraint) if constraint.is_active() => {
                    // Constraint does not apply if not within region
                    if !constraint.region().map_or(true, |x| {
                        x.contains((pointer_location - *surface_loc).to_i32_floor())
                    }) {
                        return;
                    }
                    match &*constraint {
                        PointerConstraint::Locked(_locked) => {
                            pointer_locked = true;
                        }
                        PointerConstraint::Confined(confine) => {
                            pointer_confined = true;
                            confine_region = confine.region().cloned();
                        }
                    }
                }
                _ => {}
            });
        }

        pointer.relative_motion(
            self,
            under.clone(),
            &RelativeMotionEvent {
                delta: evt.delta(),
                delta_unaccel: evt.delta_unaccel(),
                utime: evt.time(),
            },
        );

        // If pointer is locked, only emit relative motion
        if pointer_locked {
            pointer.frame(self);
            return;
        }

        pointer_location += evt.delta();

        // clamp to screen limits
        // this event is never generated by winit
        pointer_location = self.clamp_coords(pointer_location);

        let new_under = self.surface_under(pointer_location);

        // Confined (a game holding the pointer in its window): kept inside its surface (and its
        // region), sliding along the edge rather than stopping. Anvil stopped it dead wherever
        // anything else was under the next point, a panel's strip over the game included: the
        // game's cursor stuck there, short of its window's bottom
        if pointer_confined {
            if let Some((surface, surface_loc)) = &under {
                let inside = |at: Point<f64, Logical>| -> bool {
                    let local = at - *surface_loc;
                    match (&confine_region, surface.wl_surface()) {
                        (Some(r), _) => r.contains(local.to_i32_floor()),
                        (None, Some(ws)) => smithay::desktop::utils::bbox_from_surface_tree(&ws, (0, 0)).to_f64().contains(local),
                        (None, None) => true,
                    }
                };
                let was = self.pointer.current_location();
                let tries = [pointer_location, Point::from((pointer_location.x, was.y)), Point::from((was.x, pointer_location.y))];
                match tries.into_iter().find(|p| inside(*p)) {
                    Some(p) => pointer_location = p,
                    None => {
                        pointer.frame(self);
                        return;
                    }
                }
            }
        }

        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pointer_location,
                serial,
                time: evt.time_msec(),
            },
        );
        pointer.frame(self);

        // If pointer is now in a constraint region, activate it
        // TODO Anywhere else pointer is moved needs to do this
        if let Some((under, surface_location)) =
            new_under.and_then(|(target, loc)| Some((target.wl_surface()?.into_owned(), loc)))
        {
            with_pointer_constraint(&under, &pointer, |constraint| match constraint {
                Some(constraint) if !constraint.is_active() => {
                    let point = (pointer_location - surface_location).to_i32_round();
                    if constraint.region().map_or(true, |region| region.contains(point)) {
                        constraint.activate();
                    }
                }
                _ => {}
            });
        }
        self.wm_hover();
    }

    fn on_pointer_move_absolute<B: InputBackend>(
        &mut self,
        _dh: &DisplayHandle,
        evt: B::PointerMotionAbsoluteEvent,
    ) {
        self.extras.idle.notify_activity(&self.seat);
        self.extras.pointer_moved = true;
        let serial = SCOUNTER.next_serial();

        // (an absolute device spans every screen: the box round them all, wherever they are)
        let all = self.space.outputs().filter_map(|o| self.space.output_geometry(o)).reduce(|a, b| a.merge(b)).unwrap_or_default();
        let mut pointer_location: Point<f64, Logical> = (all.loc.x as f64 + evt.x_transformed(all.size.w), all.loc.y as f64 + evt.y_transformed(all.size.h)).into();

        // clamp to screen limits
        pointer_location = self.clamp_coords(pointer_location);

        let pointer = self.pointer.clone();
        let under = self.surface_under(pointer_location);

        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pointer_location,
                serial,
                time: evt.time_msec(),
            },
        );
        pointer.frame(self);
        self.wm_hover();
    }

    fn on_tablet_tool_axis<B: InputBackend>(&mut self, evt: B::TabletToolAxisEvent) {
        let tablet_seat = self.seat.tablet_seat();

        if let Some(pointer_location) = self.touch_location_transformed(&evt) {
            let pointer = self.pointer.clone();
            let under = self.surface_under(pointer_location);
            let tablet = tablet_seat.get_tablet(&TabletDescriptor::from(&evt.device()));
            let tool = tablet_seat.get_tool(&evt.tool());

            pointer.motion(
                self,
                under.clone(),
                &MotionEvent {
                    location: pointer_location,
                    serial: SCOUNTER.next_serial(),
                    time: self.clock.now().as_millis(),
                },
            );

            if let (Some(tablet), Some(tool)) = (tablet, tool) {
                if evt.pressure_has_changed() {
                    tool.pressure(evt.pressure());
                }
                if evt.distance_has_changed() {
                    tool.distance(evt.distance());
                }
                if evt.tilt_has_changed() {
                    tool.tilt(evt.tilt());
                }
                if evt.slider_has_changed() {
                    tool.slider_position(evt.slider_position());
                }
                if evt.rotation_has_changed() {
                    tool.rotation(evt.rotation());
                }
                if evt.wheel_has_changed() {
                    tool.wheel(evt.wheel_delta(), evt.wheel_delta_discrete());
                }

                tool.motion(
                    pointer_location,
                    under.and_then(|(f, loc)| f.wl_surface().map(|s| (s.into_owned(), loc))),
                    &tablet,
                    SCOUNTER.next_serial(),
                    evt.time_msec(),
                );
            }

            pointer.frame(self);
        }
    }

    fn on_tablet_tool_proximity<B: InputBackend>(
        &mut self,
        dh: &DisplayHandle,
        evt: B::TabletToolProximityEvent,
    ) {
        let tablet_seat = self.seat.tablet_seat();

        if let Some(pointer_location) = self.touch_location_transformed(&evt) {
            let tool = evt.tool();
            tablet_seat.add_tool::<Self>(self, dh, &tool);

            let pointer = self.pointer.clone();
            let under = self.surface_under(pointer_location);
            let tablet = tablet_seat.get_tablet(&TabletDescriptor::from(&evt.device()));
            let tool = tablet_seat.get_tool(&tool);

            pointer.motion(
                self,
                under.clone(),
                &MotionEvent {
                    location: pointer_location,
                    serial: SCOUNTER.next_serial(),
                    time: evt.time_msec(),
                },
            );
            pointer.frame(self);

            if let (Some(under), Some(tablet), Some(tool)) = (
                under.and_then(|(f, loc)| f.wl_surface().map(|s| (s.into_owned(), loc))),
                tablet,
                tool,
            ) {
                match evt.state() {
                    ProximityState::In => tool.proximity_in(
                        pointer_location,
                        under,
                        &tablet,
                        SCOUNTER.next_serial(),
                        evt.time_msec(),
                    ),
                    ProximityState::Out => tool.proximity_out(evt.time_msec()),
                }
            }
        }
    }

    fn on_tablet_tool_tip<B: InputBackend>(&mut self, evt: B::TabletToolTipEvent) {
        let tool = self.seat.tablet_seat().get_tool(&evt.tool());

        if let Some(tool) = tool {
            match evt.tip_state() {
                TabletToolTipState::Down => {
                    let serial = SCOUNTER.next_serial();
                    tool.tip_down(serial, evt.time_msec());

                    // change the keyboard focus
                    self.update_keyboard_focus(self.pointer.current_location(), serial);
                }
                TabletToolTipState::Up => {
                    tool.tip_up(evt.time_msec());
                }
            }
        }
    }

    fn on_tablet_button<B: InputBackend>(&mut self, evt: B::TabletToolButtonEvent) {
        let tool = self.seat.tablet_seat().get_tool(&evt.tool());

        if let Some(tool) = tool {
            tool.button(
                evt.button(),
                evt.button_state(),
                SCOUNTER.next_serial(),
                evt.time_msec(),
            );
        }
    }

    fn on_gesture_swipe_begin<B: InputBackend>(&mut self, evt: B::GestureSwipeBeginEvent) {
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        pointer.gesture_swipe_begin(
            self,
            &GestureSwipeBeginEvent {
                serial,
                time: evt.time_msec(),
                fingers: evt.fingers(),
            },
        );
    }

    fn on_gesture_swipe_update<B: InputBackend>(&mut self, evt: B::GestureSwipeUpdateEvent) {
        let pointer = self.pointer.clone();
        pointer.gesture_swipe_update(
            self,
            &GestureSwipeUpdateEvent {
                time: evt.time_msec(),
                delta: evt.delta(),
            },
        );
    }

    fn on_gesture_swipe_end<B: InputBackend>(&mut self, evt: B::GestureSwipeEndEvent) {
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        pointer.gesture_swipe_end(
            self,
            &GestureSwipeEndEvent {
                serial,
                time: evt.time_msec(),
                cancelled: evt.cancelled(),
            },
        );
    }

    fn on_gesture_pinch_begin<B: InputBackend>(&mut self, evt: B::GesturePinchBeginEvent) {
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        pointer.gesture_pinch_begin(
            self,
            &GesturePinchBeginEvent {
                serial,
                time: evt.time_msec(),
                fingers: evt.fingers(),
            },
        );
    }

    fn on_gesture_pinch_update<B: InputBackend>(&mut self, evt: B::GesturePinchUpdateEvent) {
        let pointer = self.pointer.clone();
        pointer.gesture_pinch_update(
            self,
            &GesturePinchUpdateEvent {
                time: evt.time_msec(),
                delta: evt.delta(),
                scale: evt.scale(),
                rotation: evt.rotation(),
            },
        );
    }

    fn on_gesture_pinch_end<B: InputBackend>(&mut self, evt: B::GesturePinchEndEvent) {
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        pointer.gesture_pinch_end(
            self,
            &GesturePinchEndEvent {
                serial,
                time: evt.time_msec(),
                cancelled: evt.cancelled(),
            },
        );
    }

    fn on_gesture_hold_begin<B: InputBackend>(&mut self, evt: B::GestureHoldBeginEvent) {
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        pointer.gesture_hold_begin(
            self,
            &GestureHoldBeginEvent {
                serial,
                time: evt.time_msec(),
                fingers: evt.fingers(),
            },
        );
    }

    fn on_gesture_hold_end<B: InputBackend>(&mut self, evt: B::GestureHoldEndEvent) {
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        pointer.gesture_hold_end(
            self,
            &GestureHoldEndEvent {
                serial,
                time: evt.time_msec(),
                cancelled: evt.cancelled(),
            },
        );
    }

    fn touch_location_transformed<B: InputBackend, E: AbsolutePositionEvent<B>>(
        &self,
        evt: &E,
    ) -> Option<Point<f64, Logical>> {
        let output = self
            .space
            .outputs()
            .find(|output| output.name().starts_with("eDP"))
            .or_else(|| self.space.outputs().next());

        let output = output?;
        let output_geometry = self.space.output_geometry(output)?;

        let transform = output.current_transform();
        let size = transform.invert().transform_size(output_geometry.size);
        Some(
            transform.transform_point_in(evt.position_transformed(size), &size.to_f64())
                + output_geometry.loc.to_f64(),
        )
    }

    fn on_touch_down<B: InputBackend>(&mut self, evt: B::TouchDownEvent) {
        let Some(handle) = self.seat.get_touch() else {
            return;
        };

        let Some(touch_location) = self.touch_location_transformed(&evt) else {
            return;
        };

        let serial = SCOUNTER.next_serial();
        self.update_keyboard_focus(touch_location, serial);

        let under = self.surface_under(touch_location);
        handle.down(
            self,
            under,
            &DownEvent {
                slot: evt.slot(),
                location: touch_location,
                serial,
                time: evt.time_msec(),
            },
        );
    }
    fn on_touch_up<B: InputBackend>(&mut self, evt: B::TouchUpEvent) {
        let Some(handle) = self.seat.get_touch() else {
            return;
        };
        let serial = SCOUNTER.next_serial();
        handle.up(
            self,
            &UpEvent {
                slot: evt.slot(),
                serial,
                time: evt.time_msec(),
            },
        )
    }
    fn on_touch_motion<B: InputBackend>(&mut self, evt: B::TouchMotionEvent) {
        let Some(handle) = self.seat.get_touch() else {
            return;
        };
        let Some(touch_location) = self.touch_location_transformed(&evt) else {
            return;
        };

        let under = self.surface_under(touch_location);
        handle.motion(
            self,
            under,
            &smithay::input::touch::MotionEvent {
                slot: evt.slot(),
                location: touch_location,
                time: evt.time_msec(),
            },
        );
    }
    fn on_touch_frame<B: InputBackend>(&mut self, _evt: B::TouchFrameEvent) {
        let Some(handle) = self.seat.get_touch() else {
            return;
        };
        handle.frame(self);
    }
    fn on_touch_cancel<B: InputBackend>(&mut self, _evt: B::TouchCancelEvent) {
        let Some(handle) = self.seat.get_touch() else {
            return;
        };
        handle.cancel(self);
    }

    fn clamp_coords(&self, pos: Point<f64, Logical>) -> Point<f64, Logical> {
        // (the screens wherever they are, side by side, stacked or staggered: on one, the pointer
        // goes where it was moved; past them all, to the nearest point of the nearest screen)
        let rects: Vec<Rectangle<i32, Logical>> = self.space.outputs().filter_map(|o| self.space.output_geometry(o)).collect();
        clamp_to_screens(&rects, pos)
    }
}

/// Possible results of a keyboard action
#[allow(dead_code)] // some of these are only read if udev is enabled
#[derive(Debug)]
enum KeyAction {
    /// Quit the compositor
    Quit,
    /// Trigger a vt-switch
    VtSwitch(i32),
    /// run a command
    Run(String),
    /// Switch the current screen
    Screen(usize),
    ScaleUp,
    ScaleDown,
    TogglePreview,
    RotateOutput,
    ToggleTint,
    ToggleDecorations,
    /// one of Bedrock's actions (wm.rs)
    Wm(String),
    /// Do nothing more
    None,
}

/// `bedrock msg debug-keys`: each key pressed said in the log (with Super and the rest held, and
/// what it did), to see why a shortcut didn't work. Again: off
pub static KEY_TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn process_keyboard_shortcut(modifiers: ModifiersState, keysym: Keysym) -> Option<KeyAction> {
    // (the rest are Bedrock's keys, from its settings: wm.rs, config.rs)
    if modifiers.ctrl && modifiers.alt && keysym == Keysym::BackSpace {
        Some(KeyAction::Quit)
    } else if (xkb::KEY_XF86Switch_VT_1..=xkb::KEY_XF86Switch_VT_12).contains(&keysym.raw()) {
        Some(KeyAction::VtSwitch(
            (keysym.raw() - xkb::KEY_XF86Switch_VT_1 + 1) as i32,
        ))
    } else {
        None
    }
}

/// the panel surface at a point on a screen (screen-relative), the front one first through the
/// given layers in turn, as they're drawn: one that doesn't take the pointer there (a menu's
/// shadow, a bar's see-through edge) lets it through to the next one under it (Smithay's
/// layer_under stops at the first box, and a click on a menu's shadow went to the window behind)
pub fn layer_hit(
    layers: &smithay::desktop::LayerMap,
    pos: Point<f64, Logical>,
    which: &[WlrLayer],
) -> Option<(smithay::desktop::LayerSurface, smithay::reexports::wayland_server::protocol::wl_surface::WlSurface, Point<i32, Logical>)> {
    for want in which {
        for layer in layers.layers().rev().filter(|l| l.layer() == *want) {
            let origin = crate::render::layer_origin(layers, layer);
            if let Some((surface, loc)) = layer.surface_under(pos - origin.to_f64(), WindowSurfaceType::ALL) {
                return Some((layer.clone(), surface, loc + origin));
            }
        }
    }
    None
}

/// a menu that holds all the keys (Exclusive, the launcher) shown on this screen's Overlay layer
pub fn modal_open(layers: &smithay::desktop::LayerMap) -> bool {
    layers.layers().any(|l| {
        l.layer() == WlrLayer::Overlay
            && l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
            && smithay::backend::renderer::utils::with_renderer_surface_state(l.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false)
    })
}

/// a pointer position kept on the screens (`rects`: their places in the layout)
#[cfg(test)]
mod edge_tests {
    use super::*;
    #[test]
    fn the_last_pixel_is_on_its_screen() {
        let screen: Rectangle<i32, Logical> = Rectangle::new((0, 1080).into(), (2560, 1440).into());
        let kept = clamp_to_screens(&[screen], (3000.0, 1500.0).into());
        assert!(screen.to_f64().contains(kept), "kept at {kept:?}");
        assert!(!screen.contains(kept.to_i32_round()), "(why rounding missed it)");
    }
}

pub fn clamp_to_screens(rects: &[Rectangle<i32, Logical>], pos: Point<f64, Logical>) -> Point<f64, Logical> {
    if rects.is_empty() || rects.iter().any(|r| r.to_f64().contains(pos)) {
        return pos;
    }
    let mut best = pos;
    let mut dist = f64::MAX;
    for r in rects {
        let r = r.to_f64();
        // (just inside the right and bottom edges: they belong to the next screen)
        let x = pos.x.clamp(r.loc.x, r.loc.x + r.size.w - 0.001);
        let y = pos.y.clamp(r.loc.y, r.loc.y + r.size.h - 0.001);
        let d = (x - pos.x).powi(2) + (y - pos.y).powi(2);
        if d < dist {
            dist = d;
            best = (x, y).into();
        }
    }
    best
}

#[cfg(test)]
mod clamp_tests {
    use super::*;

    #[test]
    fn stacked_screens_cross() {
        // (this PC: 1920x1080 at 320,0 over 2560x1440 at 0,1080)
        let top = Rectangle::<i32, Logical>::new((320, 0).into(), (1920, 1080).into());
        let bottom = Rectangle::<i32, Logical>::new((0, 1080).into(), (2560, 1440).into());
        let s = [top, bottom];
        let p = clamp_to_screens(&s, (1000.0, 1200.0).into());
        assert_eq!((p.x, p.y), (1000.0, 1200.0), "down onto the bottom one");
        let p = clamp_to_screens(&s, (100.0, 1070.0).into());
        assert_eq!(p.x, 100.0);
        assert!((p.y - 1080.0).abs() < 1e-9, "beside the top one, over nothing: back onto the bottom one");
        let p = clamp_to_screens(&s, (2300.0, 500.0).into());
        assert!(p.x < 2240.0 && p.y == 500.0, "past the right edge: the top one's edge");
        let p = clamp_to_screens(&s, (-50.0, 3000.0).into());
        assert!(p.x == 0.0 && p.y < 2520.0);
    }
}
