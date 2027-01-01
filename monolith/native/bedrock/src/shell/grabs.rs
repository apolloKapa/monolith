use std::cell::RefCell;

use smithay::{
    desktop::{space::SpaceElement, WindowSurface},
    input::{
        pointer::{
            AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
            GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
            GestureSwipeUpdateEvent, GrabStartData as PointerGrabStartData, MotionEvent, PointerGrab,
            PointerInnerHandle, RelativeMotionEvent,
        },
        touch::{GrabStartData as TouchGrabStartData, TouchGrab},
    },
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{IsAlive, Logical, Point, Serial, Size},
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};
#[cfg(feature = "xwayland")]
use smithay::{utils::Rectangle, xwayland::xwm::ResizeEdge as X11ResizeEdge};

use super::{SurfaceData, WindowElement};
use crate::{
    focus::PointerFocusTarget,
    state::{AnvilState, Backend},
};

pub struct PointerMoveSurfaceGrab<BackendData: Backend + 'static> {
    pub start_data: PointerGrabStartData<AnvilState<BackendData>>,
    pub window: WindowElement,
    pub initial_window_location: Point<i32, Logical>,
}

impl<BackendData: Backend> PointerGrab<AnvilState<BackendData>> for PointerMoveSurfaceGrab<BackendData> {
    fn motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(PointerFocusTarget, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // While the grab is active, no client has pointer focus
        handle.motion(data, None, event);

        let delta = event.location - self.start_data.location;
        let new_location = self.initial_window_location.to_f64() + delta;
        // (moved further than a click's give: the press isn't half of a double click any more. The
        // bar travels with the pointer, and a quick press after the drop maximised it (#619))
        if delta.x.abs() + delta.y.abs() >= 4.0 {
            let mut st = self.window.decoration_state();
            if st.header_bar.last_press.is_some() {
                st.header_bar.last_press = None;
            }
        }

        // (closed or hidden by its app while held: it was put back, an empty window with a title bar;
        // or put away with Show Desktop: it came back with the next move, minimised all the same)
        if data.wm_put_away(&self.window) && data.space.element_location(&self.window).is_none() {
            return;
        }
        self.window.set_held(true);
        data.space
            .map_element(self.window.clone(), new_location.to_i32_round(), true);
        data.wm_dragged(&self.window, new_location.to_i32_round(), event.location);
    }

    fn relative_motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        focus: Option<(PointerFocusTarget, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }

    fn button(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        // (the button it began with let go ends it, another one still held or not: a second
        // button kept the window following the pointer after the drag was let go (#698))
        if handle.current_pressed().is_empty() || (event.state == smithay::backend::input::ButtonState::Released && event.button == self.start_data.button) {
            // No more buttons are pressed, release the grab.
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        details: AxisFrame,
    ) {
        handle.axis(data, details)
    }

    fn frame(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
    ) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(data, event);
    }

    fn gesture_swipe_update(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(data, event);
    }

    fn gesture_swipe_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(data, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(data, event);
    }

    fn gesture_pinch_update(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(data, event);
    }

    fn gesture_pinch_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(data, event);
    }

    fn gesture_hold_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(data, event);
    }

    fn gesture_hold_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(data, event);
    }

    fn start_data(&self) -> &PointerGrabStartData<AnvilState<BackendData>> {
        &self.start_data
    }

    fn unset(&mut self, data: &mut AnvilState<BackendData>) {
        self.window.set_held(false);
        data.wm_let_go(&self.window);
        // (Desktop mode: let go at a screen's edge, it takes the half, quarter or whole shown)
        data.desk_drag_end(&self.window);
    }
}


/// Super held with a mouse button on a tiled window: dragged onto another to swap places (left
/// button), or its width/share following the pointer (right button). A floating or drifting
/// window is moved and resized by the usual grabs instead.
pub enum SuperKind {
    Swap,
    Grow { last_x: f64, width: f64 },
    /// a fullscreen window held: a few pixels on, it comes out of fullscreen and is dragged
    /// (a plain Super+click leaves it as it is)
    Pull { window: WindowElement, from: Point<f64, Logical>, done: bool },
    /// the Canvas held on empty space: it follows the pointer
    Pan { last: Point<f64, Logical> },
}

pub struct SuperGrab<BackendData: Backend + 'static> {
    pub start_data: PointerGrabStartData<AnvilState<BackendData>>,
    pub window: Option<WindowElement>,
    pub kind: SuperKind,
}
impl<BackendData: Backend> PointerGrab<AnvilState<BackendData>> for SuperGrab<BackendData> {
    fn motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(PointerFocusTarget, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // While the grab is active, no client has pointer focus
        handle.motion(data, None, event);
        // (Swap: the tile follows the pointer until let go)
        if let (SuperKind::Swap, Some(w)) = (&self.kind, self.window.clone()) {
            let at = event.location;
            w.set_held(true);
            data.handle.insert_idle(move |data| data.wm_drag_follow(&w, at));
        }
        if let SuperKind::Pull { window, from, done } = &mut self.kind {
            let d = event.location - *from;
            if !*done && d.x.abs() + d.y.abs() >= 8.0 {
                *done = true;
                let (w, button) = (window.clone(), self.start_data.button);
                data.handle.insert_idle(move |data| data.wm_pull_full(&w, button));
            }
        }
        if let SuperKind::Pan { last } = &mut self.kind {
            let d = event.location - *last;
            *last = event.location;
            data.handle.insert_idle(move |data| data.wm_drag_pan(d.x, d.y));
        }
        // (Grow: the column or tile follows the pointer sideways, a share of the screen per pixel)
        if let SuperKind::Grow { last_x, width } = &mut self.kind {
            let dx = event.location.x - *last_x;
            if dx.abs() >= 2.0 && *width > 0.0 {
                // (after the grab's turn: the layout moves the pointer's focus, and the pointer
                // is locked while its grab runs: called from here it waited on itself for ever)
                if let Some(w) = self.window.clone() {
                    let d = dx / *width;
                    data.handle.insert_idle(move |data| data.wm_grow(&w, d));
                }
                *last_x = event.location.x;
            }
        }
    }

    fn relative_motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        focus: Option<(PointerFocusTarget, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }

    fn button(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        // (the button it began with let go ends it, another one still held or not: a second
        // button kept the window following the pointer after the drag was let go (#698))
        if handle.current_pressed().is_empty() || (event.state == smithay::backend::input::ButtonState::Released && event.button == self.start_data.button) {
            // (Swap: let go over another tile, the two change places)
            if let (SuperKind::Swap, Some(w)) = (&self.kind, self.window.clone()) {
                let at = handle.current_location();
                data.handle.insert_idle(move |data| data.wm_swap_at(&w, at));
            }
            if matches!(self.kind, SuperKind::Grow { .. }) {
                data.handle.insert_idle(|data| data.wm.growing = false);
            }
            if matches!(self.kind, SuperKind::Pan { .. }) {
                data.handle.insert_idle(|data| data.wm_pan_release());
            }
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        details: AxisFrame,
    ) {
        handle.axis(data, details)
    }

    fn frame(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
    ) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(data, event);
    }

    fn gesture_swipe_update(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(data, event);
    }

    fn gesture_swipe_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(data, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(data, event);
    }

    fn gesture_pinch_update(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(data, event);
    }

    fn gesture_pinch_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(data, event);
    }

    fn gesture_hold_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(data, event);
    }

    fn gesture_hold_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(data, event);
    }

    fn start_data(&self) -> &PointerGrabStartData<AnvilState<BackendData>> {
        &self.start_data
    }

    fn unset(&mut self, data: &mut AnvilState<BackendData>) {
        if let Some(w) = &self.window {
            w.set_held(false);
        }
        // (a by-hand resize over, however it ended: animations again)
        if matches!(self.kind, SuperKind::Grow { .. }) {
            data.wm.growing = false;
        }
        // (a tile drag ended some other way than its button let go (the grab taken by another):
        // back into its place, not left following nothing and see-through (#393). After the
        // drop's own turn, which clears it first when it was let go)
        if let (SuperKind::Swap, Some(w)) = (&self.kind, self.window.clone()) {
            data.handle.insert_idle(move |data| {
                let id = crate::wm::win_id(&w);
                if data.wm.dragging.is_some_and(|(d, _)| d == id) {
                    data.wm.dragging = None;
                    data.relayout();
                }
            });
        }
        if matches!(self.kind, SuperKind::Pan { .. }) {
            data.handle.insert_idle(|data| data.wm.pan_ws = None);
        }
    }
}

pub struct TouchMoveSurfaceGrab<BackendData: Backend + 'static> {
    pub start_data: TouchGrabStartData<AnvilState<BackendData>>,
    pub window: WindowElement,
    pub initial_window_location: Point<i32, Logical>,
}

/// a touch drag's Desktop snap: taken when the finger lifts, dropped when the touch is cancelled
/// (the finger only let the window go, the place shown stayed and nothing snapped (#326))
fn touch_move_over<BackendData: Backend>(data: &mut AnvilState<BackendData>, w: &WindowElement, cancelled: bool) {
    w.set_held(false);
    w.decoration_state().header_bar.touch = None;
    if cancelled {
        // (and its press isn't the first half of a double tap, #984)
        w.decoration_state().header_bar.touch_cancelled();
        data.desk_drag_cancel();
    } else {
        data.desk_drag_end(w);
    }
}

impl<BackendData: Backend> TouchGrab<AnvilState<BackendData>> for TouchMoveSurfaceGrab<BackendData> {
    fn down(
        &mut self,
        _data: &mut AnvilState<BackendData>,
        _handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(
            <AnvilState<BackendData> as smithay::input::SeatHandler>::TouchFocus,
            Point<f64, Logical>,
        )>,
        _event: &smithay::input::touch::DownEvent,
        _seq: Serial,
    ) {
    }

    fn up(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        event: &smithay::input::touch::UpEvent,
        seq: Serial,
    ) {
        handle.up(data, event, seq);
        if event.slot != self.start_data.slot {
            return;
        }

        touch_move_over(data, &self.window, false);
        handle.unset_grab(self, data);
    }

    fn motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        _handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(
            <AnvilState<BackendData> as smithay::input::SeatHandler>::TouchFocus,
            Point<f64, Logical>,
        )>,
        event: &smithay::input::touch::MotionEvent,
        _seq: Serial,
    ) {
        if event.slot != self.start_data.slot {
            return;
        }

        let delta = event.location - self.start_data.location;
        let new_location = self.initial_window_location.to_f64() + delta;
        // (as the mouse's drag: the bar went with the finger, a tap on it after isn't a second
        // tap, #984)
        super::ssd::finger_went(&mut self.window.decoration_state().header_bar.last_press, delta);
        // (closed or hidden by its app while held: it was put back, an empty window with a title bar;
        // or put away with Show Desktop: it came back with the next move, minimised all the same)
        if data.wm_put_away(&self.window) && data.space.element_location(&self.window).is_none() {
            return;
        }
        self.window.set_held(true);
        data.space
            .map_element(self.window.clone(), new_location.to_i32_round(), true);
        data.wm_dragged(&self.window, new_location.to_i32_round(), event.location);
    }

    fn frame(
        &mut self,
        _data: &mut AnvilState<BackendData>,
        _handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        _seq: Serial,
    ) {
    }

    fn cancel(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        seq: Serial,
    ) {
        handle.cancel(data, seq);
        touch_move_over(data, &self.window, true);
        handle.unset_grab(self, data);
    }

    fn shape(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        event: &smithay::input::touch::ShapeEvent,
        seq: Serial,
    ) {
        handle.shape(data, event, seq);
    }

    fn orientation(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        event: &smithay::input::touch::OrientationEvent,
        seq: Serial,
    ) {
        handle.orientation(data, event, seq);
    }

    fn start_data(&self) -> &smithay::input::touch::GrabStartData<AnvilState<BackendData>> {
        &self.start_data
    }

    fn unset(&mut self, data: &mut AnvilState<BackendData>) {
        self.window.set_held(false);
        data.wm_let_go(&self.window);
        self.window.decoration_state().header_bar.touch = None;
        // (ended some other way: no place left shown)
        data.desk_drag_cancel();
    }
}

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct ResizeEdge: u32 {
        const NONE = 0;
        const TOP = 1;
        const BOTTOM = 2;
        const LEFT = 4;
        const TOP_LEFT = 5;
        const BOTTOM_LEFT = 6;
        const RIGHT = 8;
        const TOP_RIGHT = 9;
        const BOTTOM_RIGHT = 10;
    }
}

impl From<xdg_toplevel::ResizeEdge> for ResizeEdge {
    #[inline]
    fn from(x: xdg_toplevel::ResizeEdge) -> Self {
        Self::from_bits(x as u32).unwrap()
    }
}

impl From<ResizeEdge> for xdg_toplevel::ResizeEdge {
    #[inline]
    fn from(x: ResizeEdge) -> Self {
        Self::try_from(x.bits()).unwrap()
    }
}

#[cfg(feature = "xwayland")]
impl From<X11ResizeEdge> for ResizeEdge {
    #[inline]
    fn from(edge: X11ResizeEdge) -> Self {
        match edge {
            X11ResizeEdge::Bottom => ResizeEdge::BOTTOM,
            X11ResizeEdge::BottomLeft => ResizeEdge::BOTTOM_LEFT,
            X11ResizeEdge::BottomRight => ResizeEdge::BOTTOM_RIGHT,
            X11ResizeEdge::Left => ResizeEdge::LEFT,
            X11ResizeEdge::Right => ResizeEdge::RIGHT,
            X11ResizeEdge::Top => ResizeEdge::TOP,
            X11ResizeEdge::TopLeft => ResizeEdge::TOP_LEFT,
            X11ResizeEdge::TopRight => ResizeEdge::TOP_RIGHT,
        }
    }
}

/// Information about the resize operation.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct ResizeData {
    /// The edges the surface is being resized with.
    pub edges: ResizeEdge,
    /// The initial window location.
    pub initial_window_location: Point<i32, Logical>,
    /// The initial window size (geometry width and height).
    pub initial_window_size: Size<i32, Logical>,
}

/// State of the resize operation.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Default)]
pub enum ResizeState {
    /// The surface is not being resized.
    #[default]
    NotResizing,
    /// The surface is currently being resized.
    Resizing(ResizeData),
    /// The resize has finished, and the surface needs to ack the final configure.
    WaitingForFinalAck(ResizeData, Serial),
    /// The resize has finished, and the surface needs to commit its final state.
    WaitingForCommit(ResizeData),
}

pub struct PointerResizeSurfaceGrab<BackendData: Backend + 'static> {
    pub start_data: PointerGrabStartData<AnvilState<BackendData>>,
    pub window: WindowElement,
    pub edges: ResizeEdge,
    pub initial_window_location: Point<i32, Logical>,
    pub initial_window_size: Size<i32, Logical>,
    pub last_window_size: Size<i32, Logical>,
}

impl<BackendData: Backend> PointerGrab<AnvilState<BackendData>> for PointerResizeSurfaceGrab<BackendData> {
    fn motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(PointerFocusTarget, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // While the grab is active, no client has pointer focus
        handle.motion(data, None, event);

        // It is impossible to get `min_size` and `max_size` of dead toplevel, so we return early.
        if !self.window.alive() {
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        }

        let delta = event.location - self.start_data.location;
        self.last_window_size = resize_to(data, &self.window, self.edges, self.initial_window_location, self.initial_window_size, delta);
    }

    fn relative_motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        focus: Option<(PointerFocusTarget, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }

    fn button(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        // (the button it began with let go ends it, another one still held or not: a second
        // button kept the window following the pointer after the drag was let go (#698))
        if handle.current_pressed().is_empty() || (event.state == smithay::backend::input::ButtonState::Released && event.button == self.start_data.button) {
            // No more buttons are pressed, release the grab.
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        details: AxisFrame,
    ) {
        handle.axis(data, details)
    }

    fn frame(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
    ) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(data, event);
    }

    fn gesture_swipe_update(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(data, event);
    }

    fn gesture_swipe_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(data, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(data, event);
    }

    fn gesture_pinch_update(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(data, event);
    }

    fn gesture_pinch_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(data, event);
    }

    fn gesture_hold_begin(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(data, event);
    }

    fn gesture_hold_end(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut PointerInnerHandle<'_, AnvilState<BackendData>>,
        event: &GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(data, event);
    }

    fn start_data(&self) -> &PointerGrabStartData<AnvilState<BackendData>> {
        &self.start_data
    }

    /// however it ends: let go, given up, or cut short (the screen locking). Only a button let go
    /// ended it, and a window held as the screen locked stayed "resizing": each picture it drew
    /// put it back by its old edge
    fn unset(&mut self, data: &mut AnvilState<BackendData>) {
        resize_over(data, &self.window, self.edges, self.initial_window_location, self.initial_window_size, self.last_window_size, smithay::utils::SERIAL_COUNTER.next_serial());
    }
}

pub struct TouchResizeSurfaceGrab<BackendData: Backend + 'static> {
    pub start_data: TouchGrabStartData<AnvilState<BackendData>>,
    pub window: WindowElement,
    pub edges: ResizeEdge,
    pub initial_window_location: Point<i32, Logical>,
    pub initial_window_size: Size<i32, Logical>,
    pub last_window_size: Size<i32, Logical>,
}

impl<BackendData: Backend> TouchGrab<AnvilState<BackendData>> for TouchResizeSurfaceGrab<BackendData> {
    fn down(
        &mut self,
        _data: &mut AnvilState<BackendData>,
        _handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(
            <AnvilState<BackendData> as smithay::input::SeatHandler>::TouchFocus,
            Point<f64, Logical>,
        )>,
        _event: &smithay::input::touch::DownEvent,
        _seq: Serial,
    ) {
    }

    fn up(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        event: &smithay::input::touch::UpEvent,
        seq: Serial,
    ) {
        // (the app hears each finger lift: it had heard them come down, and one stayed down for it)
        handle.up(data, event, seq);
        if event.slot != self.start_data.slot {
            return;
        }
        handle.unset_grab(self, data);
    }

    fn motion(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        _focus: Option<(
            <AnvilState<BackendData> as smithay::input::SeatHandler>::TouchFocus,
            Point<f64, Logical>,
        )>,
        event: &smithay::input::touch::MotionEvent,
        _seq: Serial,
    ) {
        if event.slot != self.start_data.slot {
            return;
        }

        // It is impossible to get `min_size` and `max_size` of dead toplevel, so we return early.
        if !self.window.alive() {
            handle.unset_grab(self, data);
            return;
        }

        // (as the pointer's: the zoom, the title bar and an X11 app's own limits counted (#327, #331))
        let delta = event.location - self.start_data.location;
        self.last_window_size = resize_to(data, &self.window, self.edges, self.initial_window_location, self.initial_window_size, delta);
    }

    fn frame(
        &mut self,
        _data: &mut AnvilState<BackendData>,
        _handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        _seq: Serial,
    ) {
    }

    fn cancel(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        seq: Serial,
    ) {
        handle.cancel(data, seq);
        handle.unset_grab(self, data);
    }

    fn shape(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        event: &smithay::input::touch::ShapeEvent,
        seq: Serial,
    ) {
        handle.shape(data, event, seq);
    }

    fn orientation(
        &mut self,
        data: &mut AnvilState<BackendData>,
        handle: &mut smithay::input::touch::TouchInnerHandle<'_, AnvilState<BackendData>>,
        event: &smithay::input::touch::OrientationEvent,
        seq: Serial,
    ) {
        handle.orientation(data, event, seq);
    }

    fn start_data(&self) -> &smithay::input::touch::GrabStartData<AnvilState<BackendData>> {
        &self.start_data
    }

    /// (as the pointer's; given up by the touch itself too (#329))
    fn unset(&mut self, data: &mut AnvilState<BackendData>) {
        resize_over(data, &self.window, self.edges, self.initial_window_location, self.initial_window_size, self.last_window_size, smithay::utils::SERIAL_COUNTER.next_serial());
    }
}

/// a resize drag `delta` from where it began: the box's new size (the zoom, Desktop mode's
/// title bar and the app's own limits counted), told to the app as its own part
fn resize_to<BackendData: Backend>(
    data: &mut AnvilState<BackendData>,
    window: &WindowElement,
    edges: ResizeEdge,
    initial_loc: Point<i32, Logical>,
    initial: Size<i32, Logical>,
    delta: Point<f64, Logical>,
) -> Size<i32, Logical> {
    // (the layout's since it was held (the layout changed by its key, or it went fullscreen): its
    // size is the layout's)
    if !data.wm_can_size(window) { return initial; }
    let (mut dx, mut dy) = delta.into();
    // (a zoomed-out canvas draws the window smaller: the pointer's way across it is more of
    // the window's own pixels)
    let z = data.window_zoom(window);
    dx /= z;
    dy /= z;

    let mut new_window_width = initial.w;
    let mut new_window_height = initial.h;

    let left_right = ResizeEdge::LEFT | ResizeEdge::RIGHT;
    let top_bottom = ResizeEdge::TOP | ResizeEdge::BOTTOM;

    if edges.intersects(left_right) {
        if edges.intersects(ResizeEdge::LEFT) {
            dx = -dx;
        }
        new_window_width = (initial.w as f64 + dx) as i32;
    }
    if edges.intersects(top_bottom) {
        if edges.intersects(ResizeEdge::TOP) {
            dy = -dy;
        }
        new_window_height = (initial.h as f64 + dy) as i32;
    }

    let (min_size, max_size) = match window.0.underlying_surface() {
        // (an X11 one: its own size hints; the Wayland state read for it had none, and an app
        // was dragged smaller or bigger than it can be (#532))
        #[cfg(feature = "xwayland")]
        WindowSurface::X11(x) => (x.min_size().unwrap_or_default(), x.max_size().unwrap_or_default()),
        _ => match window.wl_surface() {
            Some(surface) => with_states(&surface, |states| {
                let mut guard = states.cached_state.get::<SurfaceCachedState>();
                let data = guard.current();
                (data.min_size, data.max_size)
            }),
            None => ((0, 0).into(), (0, 0).into()),
        },
    };

    // (sizes here are the whole box, Desktop mode's title bar too: the window's own part is
    // that much shorter)
    let bar = crate::desk::bar_h(window);
    // (one that names no smallest size: never to a sliver nobody can take hold of again)
    let min_width = min_size.w.max(80.min(initial.w)).max(1);
    let min_height = min_size.h.max(40.min(initial.h - bar)).max(1) + bar;
    let max_width = if max_size.w == 0 { i32::MAX } else { max_size.w };
    // (one that names the biggest number there is: with the bar on it, it went round to less than
    // nothing, and the window shrank to nothing under the pointer)
    let max_height = if max_size.h == 0 { i32::MAX } else { max_size.h.saturating_add(bar) };

    new_window_width = new_window_width.max(min_width).min(max_width);
    new_window_height = new_window_height.max(min_height).min(max_height);

    let size: Size<i32, Logical> = (new_window_width, new_window_height).into();
    let own: Size<i32, Logical> = (new_window_width, (new_window_height - bar).max(1)).into();

    match &window.0.underlying_surface() {
        WindowSurface::Wayland(xdg) => {
            xdg.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Resizing);
                state.size = Some(own);
            });
            xdg.send_pending_configure();
        }
        #[cfg(feature = "xwayland")]
        WindowSurface::X11(x11) => {
            if let Some(mut location) = data.space.element_location(window) {
                // (by its left or top edge: that edge follows the pointer, the other stands still.
                // It grew the other way and jumped when let go)
                if edges.intersects(ResizeEdge::LEFT) { location.x = initial_loc.x + ((initial.w - size.w) as f64 * z).round() as i32; }
                if edges.intersects(ResizeEdge::TOP) { location.y = initial_loc.y + ((initial.h - size.h) as f64 * z).round() as i32; }
                if edges.intersects(ResizeEdge::TOP_LEFT) {
                    data.space.map_element(window.clone(), location, true);
                    data.wm_resize_moved(window, location);
                }
                let _ = x11.configure(Rectangle::new(location + Point::from((0, bar)), own));
            }
        }
    }
    size
}

/// a resize drag over (let go, or given up): the app told, its size kept for the next of it
/// (touch too: a finger's was forgotten, #330), and a window resized by its top or left edge
/// kept where that edge is, by the zoom it's drawn at as its commits are (#328)
fn resize_over<BackendData: Backend>(
    data: &mut AnvilState<BackendData>,
    window: &WindowElement,
    edges: ResizeEdge,
    initial_loc: Point<i32, Logical>,
    initial: Size<i32, Logical>,
    last: Size<i32, Logical>,
    serial: Serial,
) {
    // If toplevel is dead, we can't resize it, so we return early.
    if !window.alive() {
        return;
    }
    // (the layout's meanwhile: put as it says, or it stayed over the tiles at the size it was held at)
    if !data.wm_can_size(window) {
        if let Some(t) = window.0.toplevel() {
            t.with_pending_state(|state| { state.states.unset(xdg_toplevel::State::Resizing); });
            t.send_pending_configure();
        }
        if let Some(surface) = window.wl_surface() {
            with_states(&surface, |states| {
                states.data_map.get_or_insert(|| RefCell::new(SurfaceData::default())).borrow_mut().resize_state = ResizeState::NotResizing;
            });
        }
        data.wm_let_go(window);
        return;
    }
    // (only when its size changed: a press on a snapped window's edge let go where it was
    // forgot the size it had before the snap, and kept the snapped one as its app's (#216))
    if last != initial {
        data.wm_resized(window, last);
    }
    let bar = crate::desk::bar_h(window);
    let own: Size<i32, Logical> = (last.w, (last.h - bar).max(1)).into();
    let z = data.window_zoom(window);
    let moved = |data: &mut AnvilState<BackendData>| {
        let mut location = data.space.element_location(window)?;
        if edges.intersects(ResizeEdge::TOP_LEFT) {
            let geometry = window.geometry();
            if edges.intersects(ResizeEdge::LEFT) {
                location.x = initial_loc.x + ((initial.w - geometry.size.w) as f64 * z).round() as i32;
            }
            if edges.intersects(ResizeEdge::TOP) {
                location.y = initial_loc.y + ((initial.h - geometry.size.h) as f64 * z).round() as i32;
            }
            data.space.map_element(window.clone(), location, true);
        }
        Some(location)
    };
    match &window.0.underlying_surface() {
        WindowSurface::Wayland(xdg) => {
            xdg.with_pending_state(|state| {
                state.states.unset(xdg_toplevel::State::Resizing);
                state.size = Some(own);
            });
            // (its answer to this one ends the resize; nothing new to say (an edge pressed and let go, not
            // moved), nothing to wait for: it waited for ever, and at its next picture the window jumped
            // back to where it had been at that press)
            let told = xdg.send_pending_configure();
            moved(data);
            let Some(surface) = window.wl_surface() else { return };
            with_states(&surface, |states| {
                let mut data = states.data_map.get_or_insert(|| RefCell::new(SurfaceData::default())).borrow_mut();
                if let ResizeState::Resizing(resize_data) = data.resize_state {
                    data.resize_state = told.map_or(ResizeState::NotResizing, |serial| ResizeState::WaitingForFinalAck(resize_data, serial));
                } else {
                    tracing::warn!("resize ended in state {:?}", data.resize_state);
                }
            });
        }
        #[cfg(feature = "xwayland")]
        WindowSurface::X11(x11) => {
            let Some(location) = moved(data) else {
                // (put away while it was held: the resize is over all the same)
                if let Some(surface) = window.wl_surface() {
                    with_states(&surface, |states| states.data_map.get_or_insert(|| RefCell::new(SurfaceData::default())).borrow_mut().resize_state = ResizeState::NotResizing);
                }
                return;
            };
            let _ = x11.configure(Rectangle::new(location + Point::from((0, bar)), own));
            let Some(surface) = window.wl_surface() else {
                // X11 Window got unmapped, abort
                return;
            };
            with_states(&surface, |states| {
                let mut data = states.data_map.get_or_insert(|| RefCell::new(SurfaceData::default())).borrow_mut();
                if let ResizeState::Resizing(resize_data) = data.resize_state {
                    data.resize_state = ResizeState::WaitingForCommit(resize_data);
                } else {
                    tracing::warn!("resize ended in state {:?}", data.resize_state);
                }
            });
        }
    }
}
