//! Virtual pointers (wlr-virtual-pointer, as Monolith's autoclicker, wlrctl and remote-desktop
//! servers use): a client presses the mouse's buttons, moves it and turns its wheel, as a mouse
//! would. Its buttons take the way a real mouse's do (input_handler.rs). Not for sandboxed
//! clients; a button one still holds when it goes is let go.

use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex,
};

use smithay::{
    backend::input::{Axis, AxisSource},
    input::pointer::{AxisFrame, MotionEvent, RelativeMotionEvent},
    output::Output,
    reexports::{
        wayland_protocols_wlr::virtual_pointer::v1::server::{
            zwlr_virtual_pointer_manager_v1::{self, ZwlrVirtualPointerManagerV1},
            zwlr_virtual_pointer_v1::{self, ZwlrVirtualPointerV1},
        },
        wayland_server::{
            backend::ClientId,
            protocol::wl_pointer,
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
        },
    },
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER as SCOUNTER},
    wayland::{
        pointer_constraints::{with_pointer_constraint, PointerConstraint},
        seat::WaylandFocus,
    },
};

use crate::state::{AnvilState, Backend, ClientState};

/// the wheel's turns since the last frame
#[derive(Default)]
struct Wheel {
    time: u32,
    source: Option<AxisSource>,
    /// across, down: how far, in wheel clicks (120 a click), stopped
    value: [f64; 2],
    v120: [i32; 2],
    stop: [bool; 2],
    any: bool,
}

/// one virtual pointer
pub struct Ptr {
    /// its name among the mice (whose button is whose: input_handler.rs buttons_held)
    name: String,
    /// the screen its absolute places are on (none: all of them)
    output: Option<Output>,
    held: Mutex<Vec<u32>>,
    wheel: Mutex<Wheel>,
}

static NEXT: AtomicU32 = AtomicU32::new(1);

pub fn init<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, ZwlrVirtualPointerManagerV1, _>(2, ());
}

impl<B: Backend + 'static> GlobalDispatch<ZwlrVirtualPointerManagerV1, ()> for AnvilState<B> {
    fn bind(_state: &mut Self, _dh: &DisplayHandle, _client: &Client, resource: New<ZwlrVirtualPointerManagerV1>, _data: &(), data_init: &mut DataInit<'_, Self>) {
        data_init.init(resource, ());
    }

    fn can_view(client: Client, _data: &()) -> bool {
        client.get_data::<ClientState>().is_none_or(|c| c.security_context.is_none())
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrVirtualPointerManagerV1, ()> for AnvilState<B> {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _manager: &ZwlrVirtualPointerManagerV1,
        request: zwlr_virtual_pointer_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let (id, output) = match request {
            zwlr_virtual_pointer_manager_v1::Request::CreateVirtualPointer { id, .. } => (id, None),
            zwlr_virtual_pointer_manager_v1::Request::CreateVirtualPointerWithOutput { output, id, .. } => (id, output.as_ref().and_then(Output::from_resource)),
            _ => return,
        };
        let name = format!("virtual-pointer-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        data_init.init(id, Ptr { name, output, held: Mutex::new(Vec::new()), wheel: Mutex::new(Wheel::default()) });
    }
}

fn axis_of(a: WEnum<wl_pointer::Axis>) -> Option<usize> {
    match a {
        WEnum::Value(wl_pointer::Axis::HorizontalScroll) => Some(0),
        WEnum::Value(wl_pointer::Axis::VerticalScroll) => Some(1),
        _ => None,
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrVirtualPointerV1, Ptr> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        pointer: &ZwlrVirtualPointerV1,
        request: zwlr_virtual_pointer_v1::Request,
        data: &Ptr,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_virtual_pointer_v1::Request;
        match request {
            Request::Button { time, button, state: pressed } => {
                let pressed = match pressed {
                    WEnum::Value(s) => s,
                    WEnum::Unknown(_) => return,
                };
                {
                    let mut held = data.held.lock().unwrap_or_else(|e| e.into_inner());
                    held.retain(|b| *b != button);
                    if pressed == wl_pointer::ButtonState::Pressed {
                        held.push(button);
                    }
                }
                crate::redraw::dirty();
                state.button_from(data.name.clone(), button, pressed, time);
            }
            Request::Motion { time, dx, dy } => {
                crate::redraw::dirty();
                let to = state.pointer.current_location() + Point::from((dx, dy));
                state.virtual_move(to, Some((dx, dy)), time);
            }
            Request::MotionAbsolute { time, x, y, x_extent, y_extent } => {
                if x_extent == 0 || y_extent == 0 {
                    return;
                }
                // (its own screen if it named one, or the box round them all)
                let all: Rectangle<i32, Logical> = match data.output.as_ref().and_then(|o| state.space.output_geometry(o)) {
                    Some(g) => g,
                    None => state.space.outputs().filter_map(|o| state.space.output_geometry(o)).reduce(|a, b| a.merge(b)).unwrap_or_default(),
                };
                let to: Point<f64, Logical> = (
                    all.loc.x as f64 + x as f64 / x_extent as f64 * all.size.w as f64,
                    all.loc.y as f64 + y as f64 / y_extent as f64 * all.size.h as f64,
                )
                    .into();
                crate::redraw::dirty();
                state.virtual_move(to, None, time);
            }
            Request::Axis { time, axis, value } => {
                let Some(a) = axis_of(axis) else {
                    pointer.post_error(zwlr_virtual_pointer_v1::Error::InvalidAxis, "no such axis");
                    return;
                };
                let mut w = data.wheel.lock().unwrap_or_else(|e| e.into_inner());
                w.time = time;
                w.value[a] += value;
                w.any = true;
            }
            Request::AxisDiscrete { time, axis, value, discrete } => {
                let Some(a) = axis_of(axis) else {
                    pointer.post_error(zwlr_virtual_pointer_v1::Error::InvalidAxis, "no such axis");
                    return;
                };
                let mut w = data.wheel.lock().unwrap_or_else(|e| e.into_inner());
                w.time = time;
                w.value[a] += value;
                w.v120[a] = w.v120[a].saturating_add(discrete.saturating_mul(120));
                w.any = true;
            }
            Request::AxisStop { time, axis } => {
                let Some(a) = axis_of(axis) else {
                    pointer.post_error(zwlr_virtual_pointer_v1::Error::InvalidAxis, "no such axis");
                    return;
                };
                let mut w = data.wheel.lock().unwrap_or_else(|e| e.into_inner());
                w.time = time;
                w.stop[a] = true;
                w.any = true;
            }
            Request::AxisSource { axis_source } => {
                data.wheel.lock().unwrap_or_else(|e| e.into_inner()).source = match axis_source {
                    WEnum::Value(wl_pointer::AxisSource::Wheel) => Some(AxisSource::Wheel),
                    WEnum::Value(wl_pointer::AxisSource::Finger) => Some(AxisSource::Finger),
                    WEnum::Value(wl_pointer::AxisSource::Continuous) => Some(AxisSource::Continuous),
                    WEnum::Value(wl_pointer::AxisSource::WheelTilt) => Some(AxisSource::WheelTilt),
                    _ => None,
                };
            }
            Request::Frame => {
                // (buttons and movement went out as they came; the wheel's turns go out together)
                let w = std::mem::take(&mut *data.wheel.lock().unwrap_or_else(|e| e.into_inner()));
                if !w.any {
                    return;
                }
                let mut frame = AxisFrame::new(w.time).source(w.source.unwrap_or(AxisSource::Wheel));
                for (i, axis) in [Axis::Horizontal, Axis::Vertical].into_iter().enumerate() {
                    if w.value[i] != 0.0 {
                        frame = frame.value(axis, w.value[i]);
                    }
                    if w.v120[i] != 0 {
                        frame = frame.v120(axis, w.v120[i]);
                    }
                    if w.stop[i] {
                        frame = frame.stop(axis);
                    }
                }
                crate::redraw::dirty();
                state.virtual_wheel(frame);
            }
            Request::Destroy => {}
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, _pointer: &ZwlrVirtualPointerV1, data: &Ptr) {
        // (gone with a button down, its program closed or crashed: let go, or it stays held for good)
        let held = std::mem::take(&mut *data.held.lock().unwrap_or_else(|e| e.into_inner()));
        for button in held {
            crate::redraw::dirty();
            state.button_from(data.name.clone(), button, wl_pointer::ButtonState::Released, state.clock_ms());
        }
    }
}

impl<B: Backend + 'static> AnvilState<B> {
    fn clock_ms(&self) -> u32 {
        std::time::Duration::from(self.clock.now()).as_millis() as u32
    }

    /// a virtual pointer moved to `to` (by `delta`, if it said how far and not where)
    fn virtual_move(&mut self, to: Point<f64, Logical>, delta: Option<(f64, f64)>, time: u32) {
        self.extras.idle.notify_activity(&self.seat);
        self.pointer_used();
        self.extras.pointer_moved = true;
        self.mouse_image_back();
        let serial = SCOUNTER.next_serial();
        let pointer = self.pointer.clone();
        let at = pointer.current_location();
        let under = self.surface_under(at);
        // (a game that holds the pointer still: it hears how far, and the pointer stays)
        let mut locked = false;
        if let Some((surface, loc)) = under.as_ref().and_then(|(t, l)| Some((t.wl_surface()?, l))) {
            with_pointer_constraint(&surface, &pointer, |c| {
                if let Some(c) = c {
                    if c.is_active() && c.region().map_or(true, |r| r.contains((at - *loc).to_i32_floor())) {
                        locked = matches!(&*c, PointerConstraint::Locked(_));
                    }
                }
            });
        }
        if let Some(d) = delta {
            pointer.relative_motion(self, under, &RelativeMotionEvent { delta: d.into(), delta_unaccel: d.into(), utime: time as u64 * 1000 });
        }
        if locked {
            pointer.frame(self);
            return;
        }
        let rects: Vec<Rectangle<i32, Logical>> = self.space.outputs().filter_map(|o| self.space.output_geometry(o)).collect();
        // (one moved by how far, as a real mouse; one put at a place goes there)
        let to = if delta.is_some() { self.kept_with_game(at, to, time) } else { to };
        let to = crate::input_handler::clamp_to_screens(&rects, to);
        let under = self.surface_under(to);
        pointer.motion(self, under, &MotionEvent { location: to, serial, time });
        pointer.frame(self);
        #[cfg(feature = "xwayland")]
        self.x11_drag_moved();
        #[cfg(feature = "xwayland")]
        self.x11_out_moved();
        self.wm_hover();
    }

    /// a virtual pointer's wheel turned
    fn virtual_wheel(&mut self, frame: AxisFrame) {
        self.extras.idle.notify_activity(&self.seat);
        self.pointer_used();
        let pointer = self.pointer.clone();
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}
