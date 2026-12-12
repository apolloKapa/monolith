use smithay::{
    backend::{allocator::Fourcc, renderer::element::{memory::MemoryRenderBuffer, solid::SolidColorBuffer}},
    input::Seat,
    utils::{Logical, Point, Serial, Transform},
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
}

pub struct WindowState {
    pub is_ssd: bool,
    pub header_bar: HeaderBar,
    /// Bedrock's border round it: how wide and its colour (0: none), and its four sides
    pub border: (i32, [f32; 4]),
    pub edges: [SolidColorBuffer; 4],
    /// its rounded corners (logical px; 0: square)
    pub radius: f64,
    /// the screen it belongs to (drawn there only: sliding or half off, it doesn't show on the next one)
    pub home: Option<String>,
    /// every screen the window's box is over, as the space says (its own part of each): the
    /// window is told of its home screen's alone (see WindowElement::output_enter)
    pub over: Vec<(smithay::output::Output, smithay::utils::Rectangle<i32, smithay::utils::Logical>)>,
    /// how it's drawn this frame while it opens or changes size (None: as it is)
    pub fx: Option<Fx>,
    /// its picture as last drawn (a ghost::Picture): it fades from it when it goes
    pub last: Option<Box<dyn std::any::Any>>,
    /// the rounded border's element: who it is, and what it was last drawn as
    pub ring: (smithay::backend::renderer::element::Id, smithay::backend::renderer::utils::CommitCounter, Option<(smithay::utils::Rectangle<i32, smithay::utils::Physical>, u32, u32, [u32; 4])>),
}

/// Desktop mode's title bar on a window (titlebar.rs draws it)
#[derive(Debug, Clone)]
pub struct HeaderBar {
    pub pointer_loc: Option<Point<f64, Logical>>,
    pub width: u32,
    /// the button pressed on the bar (it acts when let go over the same one)
    pub pressed: Option<crate::titlebar::Btn>,
    /// the last press on the bar away from the buttons: a second one soon after maximises
    pub last_press: Option<(std::time::Instant, Point<f64, Logical>)>,
    /// a maximised window's bar held: it comes loose only once the pointer moves (where, which press)
    pub drag_from: Option<(Point<f64, Logical>, Serial)>,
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
    pub glass: (smithay::backend::renderer::element::Id, smithay::backend::renderer::utils::CommitCounter, Option<(usize, [u32; 4], u32)>),
}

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
            let double = self.last_press.is_some_and(|(t, p)| now.duration_since(t).as_millis() < ms && (p.x - at.x).abs() < 4.0 && (p.y - at.y).abs() < 4.0);
            if double {
                self.last_press = None;
                state.handle.insert_idle(move |data| data.wm_toggle_max(id));
                return;
            }
            self.last_press = Some((now, at));
            if self.maxed || self.snapped {
                self.drag_from = Some((at, serial));
                return;
            }
            let seat = seat.clone();
            let w = window.clone();
            state.handle.insert_idle(move |data| data.wm_title_drag(&w, &seat, serial, at));
            return;
        }
        self.drag_from = None;
        let was = self.pressed.take();
        if button != LEFT || was.is_none() || was != over {
            return;
        }
        match was {
            Some(crate::titlebar::Btn::Close) => crate::wm::close(window),
            Some(crate::titlebar::Btn::Max) => {
                state.handle.insert_idle(move |data| data.wm_toggle_max(id));
            }
            Some(crate::titlebar::Btn::Min) => {
                let _ = state.handle.insert_idle(move |data| {
                    let _ = data.wm_action(&format!("window-minimize {id}"));
                });
            }
            None => {}
        }
    }

    pub fn touch_down<BackendData: Backend>(
        &mut self,
        seat: &Seat<AnvilState<BackendData>>,
        state: &mut AnvilState<BackendData>,
        window: &WindowElement,
        serial: Serial,
    ) {
        self.clicked(seat, state, window, serial, 0x110, true);
    }

    pub fn touch_up<BackendData: Backend>(
        &mut self,
        seat: &Seat<AnvilState<BackendData>>,
        state: &mut AnvilState<BackendData>,
        window: &WindowElement,
        serial: Serial,
    ) {
        self.clicked(seat, state, window, serial, 0x110, false);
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

impl WindowElement {
    pub fn decoration_state(&self) -> RefMut<'_, WindowState> {
        self.user_data().insert_if_missing(|| {
            RefCell::new(WindowState {
                is_ssd: false,
                border: (0, [0.0; 4]),
                edges: Default::default(),
                radius: 0.0,
                home: None,
                over: Vec::new(),
                fx: None,
                last: None,
                ring: (smithay::backend::renderer::element::Id::new(), Default::default(), None),
                header_bar: HeaderBar {
                    pointer_loc: None,
                    width: 0,
                    pressed: None,
                    last_press: None,
                    drag_from: None,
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
    pub fn set_border(&self, width: i32, color: [f32; 4]) {
        self.decoration_state().border = (width.max(0), color);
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

    pub fn home(&self) -> Option<String> {
        self.decoration_state().home.clone()
    }

    pub fn set_fx(&self, fx: Option<Fx>) {
        self.decoration_state().fx = fx;
    }

    pub fn fx(&self) -> Option<Fx> {
        self.decoration_state().fx
    }

    /// its rounded corners (wm.rs: `[look] corner_radius`; 0 when fullscreen)
    pub fn set_radius(&self, radius: f64) {
        self.decoration_state().radius = radius.max(0.0);
    }
}
