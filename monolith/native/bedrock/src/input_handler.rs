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
        // (a key another keyboard holds already: its press and release are that one's. Super let
        // go on one of two ended it while the other still held it (#713))
        {
            let dev = evt.device().id();
            let held = &mut self.extras.keys_held;
            let others = held.iter().any(|(d, k)| *k == keycode.raw() && *d != dev);
            if state == KeyState::Pressed {
                held.insert((dev, keycode.raw()));
            } else {
                held.remove(&(dev, keycode.raw()));
            }
            if others {
                return KeyAction::None;
            }
        }
        // (keys shown on the screen: the ones asked for, never what's typed at the lock screen)
        if !self.is_locked() {
            self.wm.ipc.key(keycode.raw().saturating_sub(8), state == KeyState::Pressed);
        }
        // (Enter, on the keypad too: a link or a file opened with it)
        if state == KeyState::Pressed && matches!(keycode.raw(), 36 | 104) && !self.is_locked() {
            self.wm.last_press = Some(std::time::Instant::now());
        }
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
                .input(self, keycode, state, serial, time, |data, modifiers, handle| {
                    if let KeyState::Pressed = state {
                        if let Some(KeyAction::VtSwitch(vt)) = process_keyboard_shortcut(*modifiers, handle.modified_sym()) {
                            return FilterResult::Intercept(KeyAction::VtSwitch(vt));
                        }
                    } else if let Some(i) = data.suppressed_keys.iter().position(|k| *k == handle.raw_code()) {
                        // (the L of the Super+L that locked: let go here. Remembered as held, the first l
                        // typed after unlocking never ended)
                        data.suppressed_keys.remove(i);
                        return FilterResult::Intercept(KeyAction::None);
                    }
                    FilterResult::Forward
                })
                .unwrap_or(KeyAction::None);
        }

        self.menu_keys(serial);

        let inhibited = self.keys_held_back();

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
                // (a key typed into the shell (the launcher, a menu): what opens next is yours)
                if let KeyState::Pressed = state {
                    if matches!(data.seat.get_keyboard().and_then(|k| k.current_focus()), Some(crate::focus::KeyboardFocusTarget::LayerSurface(_))) {
                        data.wm.user_launch = Some(std::time::Instant::now());
                    }
                }
                if let KeyState::Pressed = state {
                    // (with the other Super held already it's no tap, and the key that began it ends it:
                    // both held, letting go of either opened the menu (#898))
                    let code = handle.raw_code().raw();
                    if is_super && !data.super_codes.contains(&code) {
                        data.super_codes.push(code);
                    }
                    let other = data.extras.keys_held.iter().any(|(_, k)| *k != code && data.super_codes.contains(k));
                    data.super_tap = (is_super && !other && !modifiers.shift && !modifiers.ctrl && !modifiers.alt && !inhibited).then(|| (std::time::Instant::now(), code));
                } else if is_super {
                    let code = handle.raw_code().raw();
                    if data.super_tap.take().is_some_and(|(t, k)| k == code && t.elapsed().as_millis() < 700) && !inhibited {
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
                    let code = handle.raw_code();
                    // (one of the shell's small menus is open and left the keyboard where it was: Escape
                    // closes it, and doesn't go to the window as well)
                    if keysym == Keysym::Escape
                        && !data.is_locked()
                        && !(modifiers.logo || modifiers.ctrl || modifiers.alt || modifiers.shift)
                        && !matches!(data.seat.get_keyboard().and_then(|k| k.current_focus()), Some(crate::focus::KeyboardFocusTarget::LayerSurface(_)))
                        && data.wm.ipc.escape_taken()
                    {
                        suppressed_keys.push(code);
                        return FilterResult::Intercept(KeyAction::None);
                    }
                    // (new keys for an app's shortcut waited for in Monolith's window: these)
                    if data.shortcuts.recording() {
                        let own = data.wm.binds.clone();
                        if data.shortcuts.record(modifiers, raw, &own) {
                            suppressed_keys.push(code);
                            return FilterResult::Intercept(KeyAction::None);
                        }
                        return FilterResult::Forward;
                    }
                    // (another console (Ctrl+Alt+F3) is the way out when that game hangs: it works over
                    // a game that asked for every key too, as it does over the lock screen. Without it
                    // a hung fullscreen game left nothing that still answered: "the PC froze")
                    if inhibited {
                        if let Some(KeyAction::VtSwitch(vt)) = process_keyboard_shortcut(*modifiers, keysym) {
                            suppressed_keys.push(code);
                            return FilterResult::Intercept(KeyAction::VtSwitch(vt));
                        }
                    }
                    let shot = inhibited.then(|| data.bind_for(modifiers, raw)).flatten().filter(|a| crate::wm::always_bound(a));
                    if let Some(a) = shot {
                        suppressed_keys.push(handle.raw_code());
                        FilterResult::Intercept(KeyAction::Wm(a))
                    } else if !inhibited {
                        // (your own keys first: one set on Ctrl+Alt+BackSpace, or "none" there, wins
                        // over the built-in quit (#728))
                        let action = process_keyboard_shortcut(*modifiers, keysym)
                            .filter(|a| !(matches!(a, KeyAction::Quit) && data.wm.quit_key_taken))
                            .or_else(|| data.bind_for(modifiers, raw).map(KeyAction::Wm));

                        // (an app's global shortcut, one you allowed: told to that app alone)
                        if action.is_none() && data.shortcuts.pressed(modifiers, raw, code.raw(), time as u64) {
                            suppressed_keys.push(code);
                            return FilterResult::Intercept(KeyAction::None);
                        }

                        // (the key itself (its code), not the symbol it made: Super+Shift+1 made "!",
                        // and with Shift let go first its release made "1"; "!" stayed held back and
                        // a later Shift+1 reached the app without its release (#351))
                        if action.is_some() {
                            suppressed_keys.push(handle.raw_code());
                        }

                        action
                            .map(FilterResult::Intercept)
                            .unwrap_or(FilterResult::Forward)
                    } else if data.shortcuts.pressed(modifiers, raw, code.raw(), time as u64) {
                        // (over a game that asked for every key too: muting yourself there is what
                        // these are for, and you allowed the key)
                        suppressed_keys.push(code);
                        FilterResult::Intercept(KeyAction::None)
                    } else {
                        FilterResult::Forward
                    }
                } else {
                    let code = handle.raw_code();
                    data.shortcuts.released(code.raw(), time as u64);
                    let suppressed = suppressed_keys.contains(&code);
                    if suppressed {
                        suppressed_keys.retain(|k| *k != code);
                        FilterResult::Intercept(KeyAction::None)
                    } else {
                        FilterResult::Forward
                    }
                }
            })
            .unwrap_or(KeyAction::None);
        // (Alt+Tab ends when the modifiers it began with are let go: Alt, Super for a Super+Tab
        // bound to it, Ctrl for a Ctrl+Tab. Begun with none of them: when Alt and Super are up)
        if self.wm.cycle.is_some() {
            let m = keyboard.modifier_state();
            let (c, a, l) = self.wm.cycle_mods;
            let held = if c || a || l { (c && m.ctrl) || (a && m.alt) || (l && m.logo) } else { m.alt || m.logo };
            if !held {
                self.cycle_end();
            }
        }

        self.suppressed_keys = suppressed_keys;
        // (the language changed by the keys themselves (xkb's own Alt+Shift option): the bar told,
        // as when it's changed by a command (#11: it kept showing the old one))
        let layout = keyboard.with_xkb_state(self, |ctx| ctx.xkb().lock().unwrap_or_else(|e| e.into_inner()).active_layout().0);
        if layout != self.wm.kb_layout {
            self.wm.kb_layout = layout;
            self.wm.ipc_dirty = true;
        }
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
    pub(crate) fn super_held(&self) -> bool {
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
        self.button_from(evt.device().id(), evt.button_code(), wl_pointer::ButtonState::from(evt.state()), evt.time_msec());
    }

    /// a mouse's button pressed or let go: `dev` is which mouse (a real one, or a virtual pointer:
    /// vpointer.rs)
    pub(crate) fn button_from(&mut self, dev: String, button: u32, state: wl_pointer::ButtonState, time: u32) {
        let serial = SCOUNTER.next_serial();
        // (a button another mouse holds already: its press and release are that one's; the first
        // let go of two ended a window drag with the other still held (#731))
        {
            let held = &mut self.extras.buttons_held;
            let others = held.iter().any(|(d, b)| *b == button && *d != dev);
            if wl_pointer::ButtonState::Pressed == state {
                held.insert((dev, button));
            } else {
                held.remove(&(dev, button));
            }
            if others {
                return;
            }
        }
        if !self.is_locked() {
            self.wm.ipc.key(button, wl_pointer::ButtonState::Pressed == state);
        }

        // (Super with the left or right button: the window moved or resized, not clicked)
        self.extras.idle.notify_activity(&self.seat);
        self.pointer_used();
        // (a click: a Super tap is no tap any more)
        self.super_tap = None;
        // (debug-keys: what a press finds, so "Super+drag does nothing" can be told apart)
        if wl_pointer::ButtonState::Pressed == state && KEY_TRACE.load(Ordering::Relaxed) {
            let at = self.pointer.current_location();
            let mods = self.seat.get_keyboard().map(|k| k.modifier_state().logo);
            info!(
                "button {button:#x} at {at:?}: super mod {mods:?}, super key held {}, shell panel under {}, grabbed {}, window under {:?}, locked {}",
                self.super_held(),
                self.shell_layer_under(at),
                self.pointer.is_grabbed(),
                self.window_under(at).map(|(w, _)| crate::wm::win_id(&w)),
                self.is_locked()
            );
        }
        // (a press goes to what's under the pointer now: what was there when it last moved may be gone.
        // It moved with a button held and rested, or a window opened, closed or let clicks through
        // under it since, and the click went to the old one)
        if wl_pointer::ButtonState::Pressed == state && !self.pointer.is_grabbed() {
            let at = self.pointer.current_location();
            let under = self.surface_under(at);
            if under.as_ref().map(|u| &u.0) != self.pointer.current_focus().as_ref() {
                let pointer = self.pointer.clone();
                pointer.motion(self, under, &MotionEvent { location: at, serial, time });
                pointer.frame(self);
            }
        }
        // (a shortcut on one of the mouse's other buttons: its press and its release aren't the app's.
        // Not with one held already (a drag), nor while the keys are held back, as for the wheel)
        if wl_pointer::ButtonState::Pressed == state {
            let mods = self.seat.get_keyboard().map(|k| k.modifier_state()).unwrap_or_default();
            if !self.is_locked() && !self.pointer.is_grabbed() && !self.keys_held_back() && self.wm_button_key(&mods, button) {
                self.extras.buttons_taken.insert(button);
                return;
            }
        } else if self.extras.buttons_taken.remove(&button) {
            return;
        }
        // (a click on the shell or on the desktop itself, not in a window: what opens next is
        // something you started (wm.rs new_window_takes_keys))
        if wl_pointer::ButtonState::Pressed == state {
            self.pressed_at(self.pointer.current_location());
        }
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
            pointer.button(self, &ButtonEvent { button, state: state.try_into().unwrap(), serial, time });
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
                time,
            },
        );
        pointer.frame(self);
    }

    /// a menu that takes all the keys (the launcher, a prompt) and is shown has them. Asked at each key
    /// and each frame: a virtual keyboard's keys go straight to what has the focus, and with this asked
    /// at a real key alone they went to the window behind the menu
    pub(crate) fn menu_keys(&mut self, serial: Serial) {
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        for layer in self.layer_shell_state.layer_surfaces().rev() {
            let data = with_states(layer.wl_surface(), |states| {
                *states.cached_state.get::<LayerSurfaceCachedState>().current()
            });
            if data.keyboard_interactivity != KeyboardInteractivity::Exclusive || !matches!(data.layer, WlrLayer::Top | WlrLayer::Overlay) {
                continue;
            }
            // (Bedrock's own shortcuts are still looked at first while it's open, as on niri and
            // Hyprland. Handing it every key, as Anvil did, left no shortcut working)
            // (one with no picture is hidden: it doesn't take the keys)
            let shown = smithay::backend::renderer::utils::with_renderer_surface_state(layer.wl_surface(), |s| s.buffer().is_some()).unwrap_or(false);
            let surface = self.space.outputs().find_map(|o| {
                let map = layer_map_for_output(o);
                let cloned = map.layers().find(|l| l.layer_surface() == &layer).cloned();
                cloned
            });
            if let Some(surface) = surface.filter(|_| shown) {
                let want: crate::focus::KeyboardFocusTarget = surface.into();
                if keyboard.current_focus().as_ref() != Some(&want) {
                    self.menus_let_go(Some(layer.wl_surface()));
                    keyboard.set_focus(self, Some(want), serial);
                }
                break;
            }
        }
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
        self.x_keys_let_go(false);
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
                        .filter(|(l, _, _)| l.cached_state().keyboard_interactivity != KeyboardInteractivity::None || !pass_through(l.namespace()))
                    {
                        // (one that takes keys gets them; a card that doesn't (the screenshot
                        // preview) has the click, and the keys stay where they were)
                        let layer = layer.clone();
                        drop(layers);
                        if layer.cached_state().keyboard_interactivity != KeyboardInteractivity::None {
                            keyboard.set_focus(self, Some(layer.into()), serial);
                        }
                        return;
                    }
                }
                // (a dialog of its own over it: that one, below)
                let full = full.filter(|_| !self.window_under(location).is_some_and(|(w, _)| w.over_full()));
                if let Some(window) = full
                {
                    if let Some((_, _)) =
                        window.surface_under(location - output_geo.loc.to_f64(), WindowSurfaceType::ALL)
                    {
                        #[cfg(feature = "xwayland")]
                        if let Some(surface) = window.0.x11_surface() {
                            if let Some(x) = self.xwm.as_mut() { let _ = x.raise_window(surface); }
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
                // (an X11 app's menu clicked: the click is enough, the keys and "active" stay with the
                // app's window, as every X11 desktop has it)
                #[cfg(feature = "xwayland")]
                if window.0.x11_surface().is_some_and(|x| x.is_override_redirect())
                    && matches!(keyboard.current_focus(), Some(crate::focus::KeyboardFocusTarget::Window(w)) if w.x11_surface().is_some())
                {
                    return;
                }
                // (a game's own bar or pop-up over its window: the same)
                #[cfg(feature = "xwayland")]
                if self.is_sat(&window) {
                    return;
                }
                self.space.raise_element(&window, true);
                // (in front in the layout's order too: one already focused by hovering kept its
                // old place there, and the next restack put it behind its neighbour again (#650))
                let id = crate::wm::win_id(&window);
                if self.wm.windows.contains_key(&id) {
                    self.wm.stack.retain(|x| *x != id);
                    self.wm.stack.push(id);
                }
                #[cfg(feature = "xwayland")]
                if let Some(surface) = window.0.x11_surface() {
                    if let Some(x) = self.xwm.as_mut() { let _ = x.raise_window(surface); }
                }
                // (the layout's order again: a menu or a tooltip of its own open over it went behind)
                self.restack();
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
        // (a window fullscreen there: the bar and the dock are under it, not under the pointer)
        let full = output.user_data().get::<FullscreenSurface>().and_then(|f| f.get()).is_some_and(|w| w.fx().is_none());
        let over: &[WlrLayer] = if full { &[WlrLayer::Overlay] } else { &[WlrLayer::Overlay, WlrLayer::Top] };
        layer_hit(&layer_map_for_output(output), pos - g.loc.to_f64(), over).is_some()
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
        // (one still growing to the screen is drawn as any window, where it is on its way: found
        // the same way, below. Taken as at the screen's corner already, a click landed off what
        // was under the pointer (#458))
        let full = output.user_data().get::<FullscreenSurface>().and_then(|f| f.get()).filter(|w| w.fx().is_none());
        // (over a fullscreen window: the Overlay panels that take the keyboard (the screen-share
        // picker, the launcher, a menu, a prompt) take the pointer too. They're drawn over it, but
        // the window got every click and none could be picked. Panels that don't take the keys
        // (Quick access's edge strip, notifications) leave a game its clicks, as before)
        // (a menu holding all the keys open there (the launcher, the wallpaper picker): every
        // Overlay surface under the pointer, its click-catching cover too. Else a click outside
        // the launcher went to the game, the launcher never closed, and the next keys typed
        // went into its search)
        // (and every other panel drawn over it (the screenshot preview card, a notification): what
        // can be seen can be clicked. Only Quick access's invisible edge strip leaves the game
        // its clicks at the screen's edge. A game holding the pointer still (a locked pointer)
        // never lands on one: the pointer doesn't move)
        // (its own dialogs, drawn over it: theirs first)
        let dialog = full.as_ref().and_then(|_| self.window_under(pos)).filter(|(w, _)| w.over_full());
        let full = full.filter(|_| dialog.is_none());
        let over_dialog = dialog.is_some();
        let modal = full.is_some() && modal_open(&layers);
        let asking = full.as_ref().and_then(|_| {
            layer_hit(&layers, pos - output_geo.loc.to_f64(), &[WlrLayer::Overlay])
                .filter(|(l, _, _)| modal || l.cached_state().keyboard_interactivity != KeyboardInteractivity::None || !pass_through(l.namespace()))
        });
        if let Some((_, surface, loc)) = asking {
            under = Some((PointerFocusTarget::from(surface), loc + output_geo.loc));
        } else if let Some((surface, loc)) = full
            .and_then(|w| w.surface_under(pos - output_geo.loc.to_f64(), WindowSurfaceType::ALL))
        {
            under = Some((surface, loc + output_geo.loc));
        } else if let Some(focus) = layer_hit(&layers, pos - output_geo.loc.to_f64(), if over_dialog { &[WlrLayer::Overlay] } else { &[WlrLayer::Overlay, WlrLayer::Top] })
            .map(|(_, surface, loc)| (PointerFocusTarget::from(surface), loc + output_geo.loc))
        {
            under = Some(focus)
        } else if let Some((window, loc)) = self.window_under(pos) {
            // (a zoomed canvas: the point inside the window as it is unzoomed; the place handed
            // with it makes the window see that point, worked out again at every move)
            // (and as drawn: its effect's scale undone too (render.rs), the canvas zoom being one)
            let geo = smithay::desktop::space::SpaceElement::geometry(&window);
            let local = match window.fx().filter(|f| (f.sx - 1.0).abs() > 1e-6 || (f.sy - 1.0).abs() > 1e-6) {
                Some(f) => {
                    let origin = (loc + geo.loc).to_f64() + f.anchor;
                    let d = pos - origin;
                    origin + Point::from((d.x / f.sx.max(0.01), d.y / f.sy.max(0.01))) - loc.to_f64()
                }
                None => pos - loc.to_f64(),
            };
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

    /// Whether whoever has the keyboard asked for every key, so no shortcut runs
    fn keys_held_back(&self) -> bool {
        // (an app may ask for every key, Bedrock's shortcuts too: a game or a VM. Only the focused
        // window's ask counts, and only while it's fullscreen: Anvil took the window under the
        // pointer's, granted to anything, and an Electron app (Discord) asking left most Super
        // keys dead on the desktop)
        self
            .wm
            .focused
            .and_then(|id| self.wm.windows.get(&id).cloned())
            .filter(|w| self.wm.win(crate::wm::win_id(w)).is_some_and(|x| x.fullscreen))
            .and_then(|window| {
                let surface = window.wl_surface()?;
                self.seat.keyboard_shortcuts_inhibitor_for_surface(&surface)
            })
            .map(|inhibitor| inhibitor.is_active())
            .unwrap_or(false)
            // (Monolith's own menus too: Settings asks while it records a shortcut's keys, and
            // Bedrock ran the shortcut instead, so no key that had one could be picked)
            || match self.seat.get_keyboard().and_then(|k| k.current_focus()) {
                Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) => self
                    .seat
                    .keyboard_shortcuts_inhibitor_for_surface(l.wl_surface())
                    .is_some_and(|i| i.is_active()),
                _ => false,
            }
    }

    /// an app's scrolling taken over (Super held in the middle of it, a shortcut on the wheel): told
    /// it ended, once. It never heard that the fingers were lifted, and some waited for it to scroll on
    fn end_finger_scroll(&mut self, time: u32) {
        let on = std::mem::take(&mut self.extras.finger_scrolls);
        if on == [false; 2] {
            return;
        }
        let mut frame = AxisFrame::new(time).source(AxisSource::Finger);
        for (a, on) in [(Axis::Horizontal, on[0]), (Axis::Vertical, on[1])] {
            if on {
                frame = frame.stop(a);
            }
        }
        let pointer = self.pointer.clone();
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    fn on_pointer_axis<B: InputBackend>(&mut self, evt: B::PointerAxisEvent) {
        self.extras.idle.notify_activity(&self.seat);
        self.pointer_used();
        self.super_tap = None;
        let horizontal_amount = evt
            .amount(input::Axis::Horizontal)
            .unwrap_or_else(|| evt.amount_v120(input::Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.);
        let vertical_amount = evt
            .amount(input::Axis::Vertical)
            .unwrap_or_else(|| evt.amount_v120(input::Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.);
        let horizontal_amount_discrete = evt.amount_v120(input::Axis::Horizontal);
        let vertical_amount_discrete = evt.amount_v120(input::Axis::Vertical);

        // (a shortcut on the wheel first: yours, or one of Monolith's that Bedrock doesn't do itself)
        let mods = self.seat.get_keyboard().map(|k| k.modifier_state()).unwrap_or_default();
        // (keys held back: Settings recording a shortcut, which is to see the wheel too, or a game that
        // took the keys. Super and the wheel changed workspace instead of being recorded)
        let held = (mods.logo || mods.ctrl || mods.alt) && self.keys_held_back();
        let mut own = !held;
        if !held && (mods.logo || mods.ctrl || mods.alt) && !self.is_locked() {
            match self.wm_wheel_key(&mods, horizontal_amount, vertical_amount) {
                Some(true) => return self.end_finger_scroll(evt.time_msec()),
                // (taken away: the app's own scrolling)
                Some(false) => own = false,
                None => {}
            }
        }

        // (Canvas, as DriftWM: Super and the wheel anywhere, or the wheel on empty canvas, zoom
        // about the pointer; two fingers on a touchpad over empty canvas (or with Super) pan it,
        // coasting when lifted. Super+Shift and the wheel still pan)
        if own && self.wm.mode_on(self.screen_under_pointer()) == crate::layout::Mode::Drift && !self.is_locked() && !(mods.logo && mods.shift) {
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
                        self.end_finger_scroll(evt.time_msec());
                        return;
                    }
                } else if self.wm_scroll_zoom(vertical_amount) {
                    return;
                }
            }
        }
        if own && mods.logo && !self.is_locked() {
            // (Shift: sideways, by the wheel's own sideways part when it has one (#880))
            let side = if horizontal_amount != 0.0 { horizontal_amount } else { vertical_amount };
            let (dx, dy) = if mods.shift { (side * 4.0, 0.0) } else { (horizontal_amount * 4.0, vertical_amount * 4.0) };
            if self.wm_scroll_pan(dx, dy) {
                self.end_finger_scroll(evt.time_msec());
                return;
            }
            let (wx, wy) = if mods.shift { (side, 0.0) } else { (horizontal_amount, vertical_amount) };
            if self.wm_wheel(wx, wy) {
                self.end_finger_scroll(evt.time_msec());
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
                let on = &mut self.extras.finger_scrolls;
                on[0] |= horizontal_amount != 0.0;
                on[1] |= vertical_amount != 0.0;
                if evt.amount(Axis::Horizontal) == Some(0.0) {
                    frame = frame.stop(Axis::Horizontal);
                    on[0] = false;
                }
                if evt.amount(Axis::Vertical) == Some(0.0) {
                    frame = frame.stop(Axis::Vertical);
                    on[1] = false;
                }
            }
            let pointer = self.pointer.clone();
            pointer.axis(self, frame);
            pointer.frame(self);
        }
    }
    fn touch_location_transformed<B: InputBackend, E: AbsolutePositionEvent<B>>(
        &self,
        evt: &E,
    ) -> Option<Point<f64, Logical>> {
        // (the device's own screen when udev says which (WL_OUTPUT): an outside touchscreen's
        // taps went to the laptop's (#80). Else the built-in one, else the first)
        let own = self.extras.device_screens.get(&evt.device().id());
        let output = own
            .and_then(|n| self.space.outputs().find(|o| o.name() == *n))
            .or_else(|| self.space.outputs().find(|output| output.name().starts_with("eDP")))
            .or_else(|| self.space.outputs().next());

        let output = output?;
        let output_geometry = self.space.output_geometry(output)?;

        let transform = output.current_transform();
        let size = transform.invert().transform_size(output_geometry.size);
        // (magnified: what's under the finger, not what would be there)
        Some(crate::zoom::under(output, transform.transform_point_in(evt.position_transformed(size), &size.to_f64())) + output_geometry.loc.to_f64())
    }

    /// pressed there by a button, a finger or a pen (only the mouse's counted: an app opened by a
    /// tap opened behind the others, in Desktop mode)
    fn pressed_at(&mut self, at: Point<f64, Logical>) {
        if self.is_locked() { return; }
        self.wm.last_press = Some(std::time::Instant::now());
        if self.shell_layer_under(at) || self.window_under(at).is_none() {
            self.wm.user_launch = Some(std::time::Instant::now());
        }
    }

    /// an app's open menu closed by a tap or the pen outside it
    fn close_menu_outside(&mut self, under: Option<&(PointerFocusTarget, Point<f64, Logical>)>, serial: smithay::utils::Serial, time: u32) {
        let menu = self.pointer.with_grab(|_, g| g.downcast_ref::<smithay::desktop::PopupPointerGrab<Self>>().map(|g| g.popup_grab.clone())).flatten();
        if let Some(mut menu) = menu {
            let its = under.and_then(|(f, _)| f.wl_surface().map(|s| menu.is_of(&s))).unwrap_or(false);
            if menu.has_ended() || !its {
                let _ = menu.ungrab(smithay::desktop::PopupUngrabStrategy::All);
                self.pointer.clone().unset_grab(self, serial, time);
            }
        }
    }

    fn on_touch_down<B: InputBackend>(&mut self, evt: B::TouchDownEvent) {
        let Some(handle) = self.seat.get_touch() else {
            return;
        };

        let Some(touch_location) = self.touch_location_transformed(&evt) else {
            return;
        };

        // (a finger or a pen is someone there too: they never counted, and a touch-only session
        // went idle (#79))
        self.extras.idle.notify_activity(&self.seat);
        // (Super held while a window is touched: not a tap of Super, as with a click (#730))
        self.super_tap = None;
        let serial = SCOUNTER.next_serial();
        let under = self.surface_under(touch_location);
        // (a tap outside an open menu closes it, as a click does; and one closed by a tap in it lets go of
        // the pointer, which held the keys where they were till the mouse moved)
        self.close_menu_outside(under.as_ref(), serial, evt.time_msec());
        self.pressed_at(touch_location);
        self.update_keyboard_focus(touch_location, serial);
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
        self.extras.idle.notify_activity(&self.seat);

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

}

#[cfg(any(feature = "winit", feature = "x11"))]
impl<BackendData: Backend> AnvilState<BackendData> {
    /// the mouse moved after a pen: its own pointer picture again, not the pen's brush (#428)
    pub fn mouse_image_back(&mut self) {
        if std::mem::take(&mut self.extras.pen_image) {
            if let Some(i) = self.extras.mouse_image.clone() {
                self.cursor_status = i;
            }
        }
    }

    /// every key held let go (the window Bedrock runs in lost the keys: their releases go to
    /// the app that has them now, and Shift stayed held here (#681)). Ones a shortcut took
    /// weren't the app's: let go without telling it
    pub fn keys_let_go(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let suppressed = std::mem::take(&mut self.suppressed_keys);
        let time = self.clock.now().as_millis();
        for code in keyboard.pressed_keys() {
            let serial = SCOUNTER.next_serial();
            let mine = suppressed.contains(&code);
            keyboard.input::<(), _>(self, code, KeyState::Released, serial, time, |_, _, _| if mine { FilterResult::Intercept(()) } else { FilterResult::Forward });
        }
        self.extras.keys_held.clear();
        self.super_tap = None;
    }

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
            // (a touchscreen on the host: fingers to the apps as on a real session; they were
            // dropped here (#682). The seat gets touch at the first one)
            InputEvent::TouchDown { event } => {
                if self.seat.get_touch().is_none() {
                    self.seat.add_touch();
                }
                self.on_touch_down::<B>(event)
            }
            InputEvent::TouchUp { event } => self.on_touch_up::<B>(event),
            InputEvent::TouchMotion { event } => self.on_touch_motion::<B>(event),
            InputEvent::TouchFrame { event } => self.on_touch_frame::<B>(event),
            InputEvent::TouchCancel { event } => self.on_touch_cancel::<B>(event),
            _ => (), // other events are not handled in anvil (yet)
        }
    }

    fn on_pointer_move_absolute_windowed<B: InputBackend>(
        &mut self,
        evt: B::PointerMotionAbsoluteEvent,
        output: &Output,
    ) {
        self.extras.idle.notify_activity(&self.seat);
        self.pointer_used();
        let output_geo = self.space.output_geometry(output).unwrap();

        let mut pos = evt.position_transformed(output_geo.size) + output_geo.loc.to_f64();
        // (tests only: BEDROCK_TEST_SECOND_SCREEN=span, the window's width is both screens', so
        // the pointer can cross onto the one that isn't shown)
        if std::env::var("BEDROCK_TEST_SECOND_SCREEN").is_ok_and(|v| v == "span") {
            pos.x *= 2.0;
        }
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
        #[cfg(feature = "xwayland")]
        self.x11_drag_moved();
        #[cfg(feature = "xwayland")]
        self.x11_out_moved();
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
        let _slow = crate::slow::span("a key or the pointer");
        // (the screens turned off (Super+Shift+P, or idle): a key pressed or the mouse, touchpad,
        // pen or a finger used turns them on again (a key let go doesn't: the one that turned
        // them off is let go after)
        if self.wm.screens_off {
            let woke = match &event {
                InputEvent::Keyboard { event, .. } => event.state() == KeyState::Pressed,
                InputEvent::PointerMotion { .. } | InputEvent::PointerMotionAbsolute { .. } | InputEvent::PointerButton { .. }
                | InputEvent::PointerAxis { .. } | InputEvent::TouchDown { .. } | InputEvent::TabletToolProximity { .. }
                | InputEvent::TabletToolTip { .. } | InputEvent::GestureSwipeBegin { .. } | InputEvent::GesturePinchBegin { .. } => true,
                _ => false,
            };
            if woke {
                self.screens_power(true);
            }
        }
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
                if device.has_capability(DeviceCapability::Touch) {
                    self.extras.touch_devices.insert(device.id());
                    if self.seat.get_touch().is_none() {
                        self.seat.add_touch();
                    }
                }
                // (a touchscreen's or pen display's own screen, as udev names it (WL_OUTPUT))
                #[cfg(feature = "udev")]
                if device.has_capability(DeviceCapability::Touch) || device.has_capability(DeviceCapability::TabletTool) {
                    let screen = device.syspath().and_then(|p| smithay::reexports::udev::Device::from_syspath(&p).ok()).and_then(|d| {
                        d.property_value("WL_OUTPUT").map(|v| v.to_string_lossy().into_owned())
                    });
                    if let Some(screen) = screen {
                        tracing::info!("{}: on screen {screen}", device.name());
                        self.extras.device_screens.insert(device.id(), screen);
                    }
                }
            }
            InputEvent::DeviceRemoved { device } => {
                // (its buttons held are let go with it)
                let id = device.id();
                self.extras.buttons_held.retain(|(d, _)| *d != id);
                self.extras.keys_held.retain(|(d, _)| *d != id);
                self.extras.device_screens.remove(&id);
                // (the last touchscreen gone: apps no longer offered touch (#711))
                if self.extras.touch_devices.remove(&id) && self.extras.touch_devices.is_empty() && self.seat.get_touch().is_some() {
                    self.seat.remove_touch();
                }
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
        self.pointer_used();
        self.extras.pointer_moved = true;
        self.mouse_image_back();
        self.pointer_by(evt.delta(), evt.delta_unaccel(), evt.time(), evt.time_msec());
    }

    /// the pointer moved by this much, as far as an app that holds it lets it
    fn pointer_by(&mut self, delta: Point<f64, Logical>, delta_unaccel: Point<f64, Logical>, utime: u64, msec: u32) {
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
                delta,
                delta_unaccel,
                utime,
            },
        );

        // If pointer is locked, only emit relative motion
        if pointer_locked {
            pointer.frame(self);
            return;
        }

        pointer_location += delta;
        if !pointer_confined {
            pointer_location = self.kept_with_game(self.pointer.current_location(), pointer_location, msec);
        }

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

        // (what's under the pointer where it ends up: the one under where it was, handed in with
        // the new place, left hover and the wheel on the window it had just left (#181). Confined,
        // it's the game's own surface still)
        let target = if pointer_confined { under } else { new_under.clone() };
        pointer.motion(
            self,
            target,
            &MotionEvent {
                location: pointer_location,
                serial,
                time: msec,
            },
        );
        pointer.frame(self);
        #[cfg(feature = "xwayland")]
        self.x11_drag_moved();
        #[cfg(feature = "xwayland")]
        self.x11_out_moved();

        // If pointer is now in a constraint region, activate it
        // TODO Anywhere else pointer is moved needs to do this
        if let Some((under, surface_location)) =
            new_under.and_then(|(target, loc)| Some((target.wl_surface()?.into_owned(), loc)))
                // (only for the one that has the pointer: a window being dragged is under it but
                // hasn't, and a game's hold taken up again there froze the drag)
                .filter(|(s, _)| self.pointer.current_focus().and_then(|f| f.wl_surface().map(|x| x.into_owned())).as_ref() == Some(s))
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
        self.pointer_used();
        self.extras.pointer_moved = true;
        self.mouse_image_back();
        // (an absolute device spans every screen: the box round them all, wherever they are)
        let all = self.space.outputs().filter_map(|o| self.space.output_geometry(o)).reduce(|a, b| a.merge(b)).unwrap_or_default();
        let mut pointer_location: Point<f64, Logical> = (all.loc.x as f64 + evt.x_transformed(all.size.w), all.loc.y as f64 + evt.y_transformed(all.size.h)).into();

        // clamp to screen limits
        pointer_location = self.clamp_coords(pointer_location);

        // (handed on as movement too, as a mouse's is: a game that holds the pointer, in a virtual
        // machine say, had a camera that didn't turn and a pointer that wandered off. Held, it stays
        // where it is: then it's how far the device itself went)
        let from = self.extras.absolute.replace(pointer_location).filter(|_| self.pointer_locked()).unwrap_or(self.pointer.current_location());
        let d = pointer_location - from;
        self.pointer_by(d, d, evt.time(), evt.time_msec());
    }

    /// the app under the pointer holds it where it is (a game's camera)
    fn pointer_locked(&self) -> bool {
        let at = self.pointer.current_location();
        let Some((surface, loc)) = self.surface_under(at).and_then(|(t, l)| Some((t.wl_surface()?.into_owned(), l))) else { return false };
        with_pointer_constraint(&surface, &self.pointer, |c| c.is_some_and(|c| c.is_active() && matches!(&*c, PointerConstraint::Locked(_)) && c.region().is_none_or(|r| r.contains((at - loc).to_i32_floor()))))
    }

    fn on_tablet_tool_axis<B: InputBackend>(&mut self, evt: B::TabletToolAxisEvent) {
        self.extras.idle.notify_activity(&self.seat);
        let tablet_seat = self.seat.tablet_seat();

        if let Some(pointer_location) = self.touch_location_transformed(&evt) {
            self.extras.pen_at.insert(evt.tool(), pointer_location);
            let pointer = self.pointer.clone();
            // (a stroke goes on over the app's edge: it ended there, and coming back it didn't go on)
            let under = self.extras.pen_down.clone().filter(|(f, _)| smithay::utils::IsAlive::alive(f)).or_else(|| self.surface_under(pointer_location));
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
        self.extras.idle.notify_activity(&self.seat);
        let tablet_seat = self.seat.tablet_seat();

        if let Some(pointer_location) = self.touch_location_transformed(&evt) {
            let tool = evt.tool();
            self.extras.pen_at.insert(tool.clone(), pointer_location);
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
        self.extras.idle.notify_activity(&self.seat);
        let tool = self.seat.tablet_seat().get_tool(&evt.tool());

        if let Some(tool) = tool {
            match evt.tip_state() {
                TabletToolTipState::Down => {
                    let serial = SCOUNTER.next_serial();
                    // change the keyboard focus: where the pen is, not the mouse moved off since (#427)
                    let at = self.extras.pen_at.get(&evt.tool()).copied().unwrap_or_else(|| self.pointer.current_location());
                    let under = self.surface_under(at);
                    // (nothing there listens to pens: a title bar, the shell's bar and menus, an app that
                    // knows only mice. The left button then; nothing happened there at all)
                    if !under.as_ref().is_some_and(|(f, _)| f.wl_surface().is_some_and(|s| tool.speaks_to(&s))) {
                        self.extras.pen_clicks = true;
                        self.button_from("pen".into(), 0x110, wl_pointer::ButtonState::Pressed, evt.time_msec());
                        return;
                    }
                    // (outside an app's open menu: it closes, as for a click or a tap)
                    self.close_menu_outside(under.as_ref(), serial, evt.time_msec());
                    self.extras.pen_down = under;
                    tool.tip_down(serial, evt.time_msec());

                    self.pressed_at(at);
                    self.update_keyboard_focus(at, serial);
                }
                TabletToolTipState::Up => {
                    self.extras.pen_down = None;
                    if std::mem::take(&mut self.extras.pen_clicks) {
                        self.button_from("pen".into(), 0x110, wl_pointer::ButtonState::Released, evt.time_msec());
                        return;
                    }
                    tool.tip_up(evt.time_msec());
                }
            }
        }
    }

    fn on_tablet_button<B: InputBackend>(&mut self, evt: B::TabletToolButtonEvent) {
        let tool = self.seat.tablet_seat().get_tool(&evt.tool());

        if let Some(tool) = tool {
            // (its buttons where nothing listens to pens: the right and the middle one)
            let at = self.extras.pen_at.get(&evt.tool()).copied().unwrap_or_else(|| self.pointer.current_location());
            let as_mouse = match evt.button() { 0x14b => Some(0x111), 0x14c => Some(0x112), _ => None };
            if let Some(b) = as_mouse.filter(|b| self.extras.buttons_held.contains(&("pen".into(), *b)) || !self.surface_under(at).is_some_and(|(f, _)| f.wl_surface().is_some_and(|s| tool.speaks_to(&s)))) {
                self.button_from("pen".into(), b, wl_pointer::ButtonState::from(evt.button_state()), evt.time_msec());
                return;
            }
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
    // (these two alone: with Super or Shift as well it's another shortcut, yours to set. It ended
    // the session (#896))
    if modifiers.ctrl && modifiers.alt && !modifiers.logo && !modifiers.shift && keysym == Keysym::BackSpace {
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
/// a panel over a fullscreen window that leaves it its clicks: Quick access's strip along the
/// screen's edge (unseen; there to open it by pushing the pointer at the edge)
pub fn pass_through(namespace: &str) -> bool {
    namespace == "monolith-quick-edge"
}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Ctrl+Alt+BackSpace ends the session; with Super or Shift as well it's somebody's own shortcut
    #[test]
    fn the_quit_keys_are_those_three_alone() {
        let m = |logo, shift| ModifiersState { ctrl: true, alt: true, logo, shift, ..Default::default() };
        let quits = |m| matches!(process_keyboard_shortcut(m, Keysym::BackSpace), Some(KeyAction::Quit));
        assert!(quits(m(false, false)));
        assert!(!quits(m(true, false)) && !quits(m(false, true)) && !quits(m(true, true)));
    }
}
