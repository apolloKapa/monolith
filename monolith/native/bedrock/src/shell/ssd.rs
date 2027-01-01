use smithay::{
    backend::{allocator::Fourcc, renderer::element::{memory::MemoryRenderBuffer, solid::SolidColorBuffer}},
    input::Seat,
    utils::{Logical, Point, Rectangle, Serial, Size, Transform},
};

use std::cell::{RefCell, RefMut};

use crate::{state::Backend, AnvilState};

use super::WindowElement;

/// a window drawn grown or shrunk and faded (opening, resizing): wm.rs sets it each frame
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fx {
    pub sx: f64,
    pub sy: f64,
    pub alpha: f32,
    /// the point it grows from, from its box's corner (logical)
    pub anchor: Point<f64, Logical>,
    /// how far from its place it's drawn (sliding in or out; logical)
    pub by: (f64, f64),
    /// the part of it shown, from its box's corner (logical, before `sx`/`sy`): what's in the
    /// window stays at its own size, its frame is drawn round this. It may be larger than the
    /// window is by now: the rest shows `before`. None: all of it
    pub cut: Option<Rectangle<f64, Logical>>,
    /// how much of its new picture shows over `before` (1: all of it)
    pub mix: f32,
}

/// a window's picture from before it changed size, shown where the new one doesn't reach while
/// its frame is still on its way
pub struct Before {
    /// a ghost::Picture
    pub pic: Box<dyn std::any::Any>,
    pub size: Size<i32, Logical>,
    pub ids: Vec<smithay::backend::renderer::element::Id>,
    pub commit: smithay::backend::renderer::utils::CommitCounter,
}

pub struct WindowState {
    pub is_ssd: bool,
    pub header_bar: HeaderBar,
    /// Bedrock's border round it: how wide and its colour (0: none), and its four sides
    pub border: (i32, [f32; 4]),
    /// its colour on its way there: from which, since when, how long and how (moves.rs)
    pub border_was: Option<([f32; 4], std::time::Instant, u64, crate::wm::Ease)>,
    pub edges: [SolidColorBuffer; 4],
    /// its rounded corners (logical px; 0: square)
    pub radius: f64,
    /// how solid it is (Settings → Windows → Window opacity; 1: solid)
    pub opacity: f32,
    /// the screen it belongs to (drawn there only: sliding or half off, it doesn't show on the next one)
    pub home: Option<String>,
    /// being dragged: drawn on every screen it's over, not its home's alone (else a window
    /// dragged to the next screen showed there only once dropped)
    pub held: bool,
    /// a dialog of the fullscreen window on its screen: drawn over it (wm.rs relayout)
    pub over_full: bool,
    /// every screen the window's box is over, as the space says (its own part of each): the
    /// window is told of its home screen's alone (see WindowElement::output_enter)
    pub over: Vec<(smithay::output::Output, smithay::utils::Rectangle<i32, smithay::utils::Logical>)>,
    /// how it's drawn this frame while it opens or changes size (None: as it is)
    pub fx: Option<Fx>,
    /// its picture as last drawn (a ghost::Picture): it fades from it when it goes
    pub last: Option<Box<dyn std::any::Any>>,
    pub before: Option<Before>,
    /// the blur behind the window, when it asks for it (blur.rs): each of its pieces
    pub behind: Vec<Under>,
    /// and what's really behind it (behind.rs): its title bar's piece first, then each of those
    pub lens: Vec<crate::behind::Mine>,
    /// the rounded border's element: who it is, and what it was last drawn as
    pub ring: (smithay::backend::renderer::element::Id, smithay::backend::renderer::utils::CommitCounter, Option<(smithay::utils::Rectangle<i32, smithay::utils::Physical>, u32, u32, [u32; 4])>),
}

/// a finger held on a title bar: which one, where it went down and is now (on the bar), the
/// button under it, its press, and whether it waits to move far enough to drag (a maximised or
/// snapped window's)
#[derive(Debug, Clone, Copy)]
pub struct TouchPress {
    pub slot: smithay::backend::input::TouchSlot,
    pub from: Point<f64, Logical>,
    pub now: Point<f64, Logical>,
    pub btn: Option<crate::titlebar::Btn>,
    pub serial: Serial,
    pub waiting: bool,
}

/// who pressed the bar: a mouse's click and a finger's tap are never one double press (#985)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Mouse,
    Finger,
}

/// a press on the bar away from the buttons: when, where on the bar, by what
pub type Press = (std::time::Instant, Point<f64, Logical>, By);

/// a press on the bar away from the buttons: true when it's the second of a quick pair (the
/// pair is over then), else it's kept as a first one. Only a press by the same thing, soon
/// enough and near enough, makes a pair (a finger lands less exactly than a mouse: a little
/// more room for its second tap)
pub fn second_press(last: &mut Option<Press>, now: std::time::Instant, at: Point<f64, Logical>, by: By, ms: u128) -> bool {
    let room = if by == By::Finger { 12.0 } else { 4.0 };
    let double = last.is_some_and(|(t, p, b)| b == by && now.duration_since(t).as_millis() < ms && (p.x - at.x).abs() < room && (p.y - at.y).abs() < room);
    *last = if double { None } else { Some((now, at, by)) };
    double
}

/// a held finger went `delta` from where it came down: far enough, and its press isn't half of
/// a double tap any more (the bar went with the finger, and a tap after the drop maximised the
/// window, #984)
pub fn finger_went(last: &mut Option<Press>, delta: Point<f64, Logical>) {
    if delta.x.abs() + delta.y.abs() >= 8.0 {
        *last = None;
    }
}

/// Desktop mode's title bar on a window (titlebar.rs draws it)
#[derive(Debug, Clone)]
pub struct HeaderBar {
    pub pointer_loc: Option<Point<f64, Logical>>,
    pub width: u32,
    /// the button pressed on the bar (it acts when let go over the same one)
    pub pressed: Option<crate::titlebar::Btn>,
    /// the last press on the bar away from the buttons: a second one soon after maximises
    pub last_press: Option<Press>,
    /// a maximised window's bar held: it comes loose only once the pointer moves (where, which press)
    pub drag_from: Option<(Point<f64, Logical>, Serial)>,
    /// a finger on the bar, kept apart from the mouse's place and press (#743, #744)
    pub touch: Option<TouchPress>,
    /// its picture, and what it was drawn from
    pub buffer: Option<MemoryRenderBuffer>,
    pub key: Option<crate::titlebar::Key>,
    /// set by wm.rs each layout: the window's name, whether it's focused and maximised, its corners
    pub title: String,
    pub active: bool,
    pub maxed: bool,
    /// snapped to a half or a quarter: a press waits for a real drag, as a maximised one's
    pub snapped: bool,
    /// the window's colour along its top, when the bar takes it (straight RGBA)
    pub tint: Option<[u8; 4]>,
    /// its top read back from the GPU: the read on its way, the window's picture it was read from,
    /// and when (one read in a while, only after the window drew something new)
    pub tint_job: Job,
    pub tint_from: Option<smithay::backend::renderer::utils::CommitCounter>,
    pub tint_at: Option<std::time::Instant>,
    /// the blur under the bar (its own piece to draw: its id and its changes)
    pub glass: Under,
}

/// a blurred piece of the wallpaper: its id, its changes, and what it was last drawn from
pub type Under = (smithay::backend::renderer::element::Id, smithay::backend::renderer::utils::CommitCounter, Option<(usize, [u32; 4], u32)>);

/// a read from the GPU on its way (not copied with the bar: a copy starts with none)
#[derive(Default)]
pub struct Job(pub Option<Box<dyn std::any::Any>>);
impl Clone for Job {
    fn clone(&self) -> Self {
        Job(None)
    }
}
impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Job(on its way)" } else { "Job(none)" })
    }
}

pub const HEADER_BAR_HEIGHT: i32 = crate::titlebar::HEIGHT;

impl HeaderBar {
    pub fn pointer_enter(&mut self, loc: Point<f64, Logical>) {
        self.pointer_loc = Some(loc);
    }

    pub fn pointer_leave(&mut self) {
        self.pointer_loc = None;
        self.pressed = None;
    }

    /// the pointer moved on the bar: a held maximised window comes loose and follows it
    pub fn moved<BackendData: Backend>(&mut self, seat: &Seat<AnvilState<BackendData>>, state: &mut AnvilState<BackendData>, window: &WindowElement) {
        let (Some((from, serial)), Some(now)) = (self.drag_from, self.pointer_loc) else { return };
        if (now.x - from.x).abs() + (now.y - from.y).abs() < 8.0 {
            return;
        }
        self.drag_from = None;
        self.last_press = None;
        let seat = seat.clone();
        let w = window.clone();
        state.handle.insert_idle(move |data| data.wm_title_drag(&w, &seat, serial, from));
    }

    pub fn hover(&self) -> Option<crate::titlebar::Btn> {
        let l = self.pointer_loc?;
        if l.y < 0.0 || l.y >= HEADER_BAR_HEIGHT as f64 {
            return None;
        }
        crate::titlebar::button_at(self.width as i32, l.x)
    }

    /// a button of the pointer on the bar: a title-bar button acts when let go over it; a press
    /// elsewhere moves the window, twice quickly maximises it (or back)
    pub fn clicked<BackendData: Backend>(
        &mut self,
        seat: &Seat<AnvilState<BackendData>>,
        state: &mut AnvilState<BackendData>,
        window: &WindowElement,
        serial: Serial,
        button: u32,
        pressed: bool,
    ) {
        const LEFT: u32 = 0x110;
        const MIDDLE: u32 = 0x112;
        let id = crate::wm::win_id(window);
        let over = self.hover();
        if pressed {
            // (any press focuses and raises it)
            state.handle.insert_idle(move |data| data.wm_focus(Some(id)));
            if button == MIDDLE {
                // (middle click on the bar: sent to the back, as KDE does)
                state.handle.insert_idle(move |data| data.wm_lower(id));
                return;
            }
            if button != LEFT {
                return;
            }
            if over.is_some() {
                self.pressed = over;
                return;
            }
            let now = std::time::Instant::now();
            let at = self.pointer_loc.unwrap_or_default();
            // (quick, as Monolith's Double-click speed says: two slower clicks are two clicks)
            let ms = if state.wm.desk.double_ms == 0 { 300 } else { state.wm.desk.double_ms } as u128;
            // (a click after a finger's tap is a first click, #985)
            if second_press(&mut self.last_press, now, at, By::Mouse, ms) {
                state.handle.insert_idle(move |data| data.wm_toggle_max(id));
                return;
            }
            if self.maxed || self.snapped {
                self.drag_from = Some((at, serial));
                return;
            }
            let seat = seat.clone();
            let w = window.clone();
            state.handle.insert_idle(move |data| data.wm_title_drag(&w, &seat, serial, at));
            return;
        }
        // (another button let go: the left one's press stays as it was. It was taken, and the
        // left one let go over the button did nothing (#183))
        if button != LEFT {
            return;
        }
        self.drag_from = None;
        let was = self.pressed.take();
        if was.is_none() || was != over {
            return;
        }
        if let Some(b) = was {
            press_button(b, state, window);
        }
    }

    /// a finger down on the bar (`at`: on the bar). Its own press, not the mouse's: a tap moved
    /// where the mouse was taken to be, and a second finger's lift pressed the first's button
    /// (#743, #744). Away from the buttons it moves the window, as a touch drag (#184)
    pub fn touch_down<BackendData: Backend>(
        &mut self,
        seat: &Seat<AnvilState<BackendData>>,
        state: &mut AnvilState<BackendData>,
        window: &WindowElement,
        serial: Serial,
        slot: smithay::backend::input::TouchSlot,
        at: Point<f64, Logical>,
    ) {
        if self.touch.is_some() {
            return;
        }
        let id = crate::wm::win_id(window);
        state.handle.insert_idle(move |data| data.wm_focus(Some(id)));
        let btn = if at.y >= 0.0 && at.y < HEADER_BAR_HEIGHT as f64 { crate::titlebar::button_at(self.width as i32, at.x) } else { None };
        let mut t = TouchPress { slot, from: at, now: at, btn, serial, waiting: false };
        if btn.is_none() {
            let now = std::time::Instant::now();
            let ms = if state.wm.desk.double_ms == 0 { 300 } else { state.wm.desk.double_ms } as u128;
            // (a tap after a mouse's click is a first tap, #985)
            if second_press(&mut self.last_press, now, at, By::Finger, ms) {
                state.handle.insert_idle(move |data| data.wm_toggle_max(id));
                return;
            }
            if self.maxed || self.snapped {
                t.waiting = true;
            } else {
                let seat = seat.clone();
                let w = window.clone();
                state.handle.insert_idle(move |data| data.wm_title_touch_drag(&w, &seat, serial, at, None));
            }
        }
        self.touch = Some(t);
    }

    /// that finger moved (on the bar): a held maximised or snapped window comes loose and follows
    pub fn touch_moved<BackendData: Backend>(
        &mut self,
        seat: &Seat<AnvilState<BackendData>>,
        state: &mut AnvilState<BackendData>,
        window: &WindowElement,
        slot: smithay::backend::input::TouchSlot,
        at: Point<f64, Logical>,
    ) {
        let Some(t) = self.touch.as_mut().filter(|t| t.slot == slot) else { return };
        t.now = at;
        // (a finger that went far on a bar that doesn't move: no half of a double tap either, #984)
        finger_went(&mut self.last_press, at - t.from);
        if !t.waiting || (at.x - t.from.x).abs() + (at.y - t.from.y).abs() < 8.0 {
            return;
        }
        t.waiting = false;
        self.last_press = None;
        let (from, serial) = (t.from, t.serial);
        let seat = seat.clone();
        let w = window.clone();
        state.handle.insert_idle(move |data| {
            // (the finger's place on the desktop: the bar's corner is the window's)
            let p = data.space.element_location(&w).map(|l| l.to_f64() + at);
            data.wm_title_touch_drag(&w, &seat, serial, from, p);
        });
    }

    /// that finger lifted: a button under it still acts
    pub fn touch_up<BackendData: Backend>(&mut self, state: &mut AnvilState<BackendData>, window: &WindowElement, slot: smithay::backend::input::TouchSlot) {
        let Some(t) = self.touch.filter(|t| t.slot == slot) else { return };
        self.touch = None;
        let Some(b) = t.btn else { return };
        let still = t.now.y >= 0.0 && t.now.y < HEADER_BAR_HEIGHT as f64 && crate::titlebar::button_at(self.width as i32, t.now.x) == Some(b);
        if still {
            press_button(b, state, window);
        }
    }

    /// the touch was given up (a palm, a gesture taken by the system): no finger on the bar, and
    /// what it began isn't the first half of a double tap (#984)
    pub fn touch_cancelled(&mut self) {
        self.touch = None;
        if self.last_press.is_some_and(|p| p.2 == By::Finger) {
            self.last_press = None;
        }
    }

    /// its picture made again if what it shows changed (true: a new one)
    pub fn redraw(&mut self, width: u32, scale: f64, radius: f64) -> bool {
        self.width = width;
        if width == 0 {
            return false;
        }
        let Some(look) = crate::titlebar::look() else { return false };
        let key = crate::titlebar::Key {
            width: width as i32,
            scale,
            title: self.title.clone(),
            active: self.active,
            maxed: self.maxed,
            hover: self.hover(),
            pressed: self.pressed,
            radius,
            tint: if look.window_colour { self.tint } else { None },
            generation: look.generation,
        };
        if self.key.as_ref() == Some(&key) && self.buffer.is_some() {
            return false;
        }
        let (px, w, h) = crate::titlebar::draw(&key, &look);
        self.buffer = Some(MemoryRenderBuffer::from_slice(&px, Fourcc::Abgr8888, (w, h), 1, Transform::Normal, None));
        self.key = Some(key);
        true
    }
}

/// a title-bar button let go over: it acts
fn press_button<BackendData: Backend>(b: crate::titlebar::Btn, state: &mut AnvilState<BackendData>, window: &WindowElement) {
    let id = crate::wm::win_id(window);
    match b {
        crate::titlebar::Btn::Close => crate::wm::close(window),
        crate::titlebar::Btn::Max => {
            state.handle.insert_idle(move |data| data.wm_toggle_max(id));
        }
        crate::titlebar::Btn::Min => {
            let _ = state.handle.insert_idle(move |data| {
                let _ = data.wm_action(&format!("window-minimize {id}"));
            });
        }
    }
}

impl WindowElement {
    pub fn decoration_state(&self) -> RefMut<'_, WindowState> {
        self.user_data().insert_if_missing(|| {
            RefCell::new(WindowState {
                is_ssd: false,
                border: (0, [0.0; 4]),
                border_was: None,
                edges: Default::default(),
                radius: 0.0,
                opacity: 1.0,
                home: None,
                held: false,
                over_full: false,
                over: Vec::new(),
                fx: None,
                last: None,
                before: None,
                behind: Vec::new(),
                lens: Vec::new(),
                ring: (smithay::backend::renderer::element::Id::new(), Default::default(), None),
                header_bar: HeaderBar {
                    pointer_loc: None,
                    width: 0,
                    pressed: None,
                    last_press: None,
                    drag_from: None,
                    touch: None,
                    buffer: None,
                    key: None,
                    title: String::new(),
                    active: false,
                    maxed: false,
                    snapped: false,
                    tint: None,
                    tint_job: Job(None),
                    tint_from: None,
                    tint_at: None,
                    glass: (smithay::backend::renderer::element::Id::new(), Default::default(), None),
                },
            })
        });

        self.user_data()
            .get::<RefCell<WindowState>>()
            .unwrap()
            .borrow_mut()
    }

    pub fn set_ssd(&self, ssd: bool) {
        self.decoration_state().is_ssd = ssd;
    }

    /// Bedrock's border (wm.rs): drawn round the window under it, the focused one's in the accent
    /// (`ms` 0: the colour changes at once)
    pub fn set_border(&self, width: i32, color: [f32; 4], ms: u64, ease: crate::wm::Ease) {
        let now = self.border_colour();
        let mut st = self.decoration_state();
        if st.border.1 != color {
            // (its first colour isn't a change)
            st.border_was = (ms > 0 && st.border.0 > 0 && width > 0).then(|| (now, std::time::Instant::now(), ms, ease));
            if st.border_was.is_some() {
                crate::moves::busy(ease.settle_ms(ms));
            }
        }
        st.border = (width.max(0), color);
    }

    /// its colour now
    pub fn border_colour(&self) -> [f32; 4] {
        let st = self.decoration_state();
        match st.border_was {
            Some((from, t0, ms, ease)) if (t0.elapsed().as_secs_f64() * 1000.0) < ease.settle_ms(ms) => crate::moves::mix(from, st.border.1, crate::wm::reached(t0, ms, ease) as f32),
            _ => st.border.1,
        }
    }

    pub fn set_home(&self, name: &str) {
        let mut st = self.decoration_state();
        if st.home.as_deref() != Some(name) {
            st.home = Some(name.to_string());
            // (gone over to another screen: told it's there now, and not on the old one)
            let over = st.over.clone();
            drop(st);
            for (o, overlap) in over {
                if o.name() == name {
                    smithay::desktop::space::SpaceElement::output_enter(&self.0, &o, overlap);
                } else {
                    smithay::desktop::space::SpaceElement::output_leave(&self.0, &o);
                }
            }
        }
    }

    pub fn set_over_full(&self, on: bool) {
        self.decoration_state().over_full = on;
    }

    pub fn over_full(&self) -> bool {
        self.decoration_state().over_full
    }

    pub fn set_held(&self, held: bool) {
        self.decoration_state().held = held;
    }

    pub fn held(&self) -> bool {
        self.decoration_state().held
    }

    pub fn home(&self) -> Option<String> {
        self.decoration_state().home.clone()
    }

    pub fn set_fx(&self, fx: Option<Fx>) {
        self.decoration_state().fx = fx;
    }

    pub fn fx(&self) -> Option<Fx> {
        self.decoration_state().fx
    }

    /// how solid it's drawn (wm.rs: opacity.toml; 1 when fullscreen) (#97)
    pub fn set_opacity(&self, opacity: f32) {
        self.decoration_state().opacity = opacity;
    }

    pub fn opacity(&self) -> f32 {
        self.decoration_state().opacity
    }

    /// its rounded corners (wm.rs: `[look] corner_radius`; 0 when fullscreen)
    pub fn set_radius(&self, radius: f64) {
        self.decoration_state().radius = radius.max(0.0);
    }
}

#[cfg(test)]
mod press_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn at(x: f64, y: f64) -> Point<f64, Logical> {
        (x, y).into()
    }
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    fn bar() -> HeaderBar {
        HeaderBar {
            pointer_loc: None,
            width: 300,
            pressed: None,
            last_press: None,
            drag_from: None,
            touch: None,
            buffer: None,
            key: None,
            title: String::new(),
            active: false,
            maxed: false,
            snapped: false,
            tint: None,
            tint_job: Job(None),
            tint_from: None,
            tint_at: None,
            glass: (smithay::backend::renderer::element::Id::new(), Default::default(), None),
        }
    }

    #[test]
    fn two_quick_presses_by_the_same_thing_are_a_double_press() {
        let t = Instant::now();
        for by in [By::Mouse, By::Finger] {
            let mut last = None;
            assert!(!second_press(&mut last, t, at(50.0, 10.0), by, 300));
            assert!(second_press(&mut last, t + ms(120), at(51.0, 11.0), by, 300));
            // (the pair is over: a third press is a first one again)
            assert!(last.is_none());
            assert!(!second_press(&mut last, t + ms(200), at(51.0, 11.0), by, 300));
            // (too slow, then too far away)
            assert!(!second_press(&mut last, t + ms(600), at(51.0, 11.0), by, 300));
            assert!(!second_press(&mut last, t + ms(700), at(151.0, 11.0), by, 300));
        }
        // (a finger lands less exactly: 10 px off is a double tap, not a double click)
        let (mut m, mut f) = (None, None);
        second_press(&mut m, t, at(50.0, 10.0), By::Mouse, 300);
        second_press(&mut f, t, at(50.0, 10.0), By::Finger, 300);
        assert!(!second_press(&mut m, t + ms(100), at(60.0, 10.0), By::Mouse, 300));
        assert!(second_press(&mut f, t + ms(100), at(60.0, 10.0), By::Finger, 300));
    }

    // (#985)
    #[test]
    fn a_click_and_a_tap_are_never_a_double_press() {
        let t = Instant::now();
        let mut last = None;
        assert!(!second_press(&mut last, t, at(50.0, 10.0), By::Mouse, 300));
        assert!(!second_press(&mut last, t + ms(100), at(50.0, 10.0), By::Finger, 300));
        // (the tap began a pair of its own: a second tap ends it)
        assert!(second_press(&mut last, t + ms(200), at(50.0, 10.0), By::Finger, 300));
        // (and the other way round)
        assert!(!second_press(&mut last, t + ms(300), at(50.0, 10.0), By::Finger, 300));
        assert!(!second_press(&mut last, t + ms(400), at(50.0, 10.0), By::Mouse, 300));
        assert!(second_press(&mut last, t + ms(500), at(50.0, 10.0), By::Mouse, 300));
    }

    // (#984: the bar goes with the finger, so the tap after lands on the same spot of it)
    #[test]
    fn a_tap_after_a_touch_drag_is_a_first_tap() {
        let t = Instant::now();
        let mut last = None;
        assert!(!second_press(&mut last, t, at(50.0, 10.0), By::Finger, 300));
        finger_went(&mut last, at(3.0, 1.0));
        finger_went(&mut last, at(40.0, -6.0));
        assert!(last.is_none());
        assert!(!second_press(&mut last, t + ms(150), at(50.0, 10.0), By::Finger, 300));
        // (a real double tap: a finger that only shook on the bar is still its first half)
        let mut last = None;
        assert!(!second_press(&mut last, t, at(50.0, 10.0), By::Finger, 300));
        finger_went(&mut last, at(3.0, -2.0));
        assert!(second_press(&mut last, t + ms(150), at(53.0, 8.0), By::Finger, 300));
    }

    // (#984: a touch given up leaves no first tap behind; a mouse's click is not its business)
    #[test]
    fn a_cancelled_touch_is_no_first_tap() {
        let t = Instant::now();
        let mut b = bar();
        b.touch = Some(TouchPress { slot: Some(1).into(), from: at(50.0, 10.0), now: at(50.0, 10.0), btn: None, serial: smithay::utils::SERIAL_COUNTER.next_serial(), waiting: false });
        assert!(!second_press(&mut b.last_press, t, at(50.0, 10.0), By::Finger, 300));
        b.touch_cancelled();
        assert!(b.touch.is_none() && b.last_press.is_none());
        assert!(!second_press(&mut b.last_press, t + ms(100), at(50.0, 10.0), By::Finger, 300));
        let mut b = bar();
        assert!(!second_press(&mut b.last_press, t, at(50.0, 10.0), By::Mouse, 300));
        b.touch_cancelled();
        assert!(second_press(&mut b.last_press, t + ms(100), at(50.0, 10.0), By::Mouse, 300));
    }
}
