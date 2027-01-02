use std::{borrow::Cow, time::Duration};

use smithay::{
    backend::renderer::{
        element::{
            solid::SolidColorRenderElement,
            surface::{WaylandSurfaceRenderElement, WaylandSurfaceTexture},
            AsRenderElements, Kind,
        },
        ImportAll, ImportMem, Renderer, Texture,
    },
    desktop::{
        space::SpaceElement, utils::OutputPresentationFeedback, Window, WindowSurface, WindowSurfaceType,
    },
    input::{
        pointer::{
            AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
            GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
            GestureSwipeUpdateEvent, MotionEvent, PointerTarget, RelativeMotionEvent,
        },
        touch::TouchTarget,
        Seat,
    },
    output::Output,
    reexports::{
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    render_elements,
    utils::{user_data::UserDataMap, IsAlive, Logical, Physical, Point, Rectangle, Scale, Serial, Size},
    wayland::{compositor::SurfaceData as WlSurfaceData, dmabuf::DmabufFeedback, seat::WaylandFocus},
};

use super::ssd::HEADER_BAR_HEIGHT;
use crate::{
    focus::PointerFocusTarget,
    round::{RoundBorder, RoundRenderer, Rounded},
    state::Backend,
    AnvilState,
};

#[derive(Debug, Clone, PartialEq)]
pub struct WindowElement(pub Window);

impl WindowElement {
    /// on Bedrock's title bar, a point as the window's own: the bar's own strip, as wide as the
    /// window. (Before, anything higher than the bar's bottom edge was the bar, however far off
    /// to the side or above: a click on the desktop or another window above that line picked
    /// this window up and moved it, 12-12)
    pub fn on_bar(&self, p: Point<f64, Logical>) -> bool {
        let geo = SpaceElement::geometry(&self.0);
        let (x0, y0) = (geo.loc.x as f64, geo.loc.y as f64);
        p.y >= y0 && p.y < y0 + HEADER_BAR_HEIGHT as f64 && p.x >= x0 && p.x < x0 + geo.size.w as f64
    }

    pub fn surface_under(
        &self,
        location: Point<f64, Logical>,
        window_type: WindowSurfaceType,
    ) -> Option<(PointerFocusTarget, Point<i32, Logical>)> {
        let state = self.decoration_state();
        // (a menu of its own drawn over the bar (one opening upwards): the menu's, as it's seen
        // in front. The bar took its clicks (#459))
        if state.is_ssd && window_type.contains(WindowSurfaceType::POPUP) {
            if let WindowSurface::Wayland(_) = self.0.underlying_surface() {
                let offset = Point::<i32, Logical>::from((0, HEADER_BAR_HEIGHT));
                if let Some((surface, loc)) = self.0.surface_under(location - offset.to_f64(), WindowSurfaceType::POPUP) {
                    return Some((PointerFocusTarget::WlSurface(surface), loc + offset));
                }
            }
        }
        if state.is_ssd && self.on_bar(location) {
            // (the bar's own corner, where it's drawn: a window with an inset (its own geometry
            // not at 0,0) had its buttons answer off where they're seen (#742))
            return Some((PointerFocusTarget::SSD(SSD(self.clone())), SpaceElement::geometry(&self.0).loc));
        }
        // (above or beside the bar: not this window's)
        if state.is_ssd && location.y < HEADER_BAR_HEIGHT as f64 {
            return None;
        }
        let offset = if state.is_ssd {
            Point::from((0, HEADER_BAR_HEIGHT))
        } else {
            Point::default()
        };

        let surface_under = self.0.surface_under(location - offset.to_f64(), window_type);
        let (under, loc) = match self.0.underlying_surface() {
            WindowSurface::Wayland(_) => {
                surface_under.map(|(surface, loc)| (PointerFocusTarget::WlSurface(surface), loc))
            }
            #[cfg(feature = "xwayland")]
            WindowSurface::X11(s) => {
                surface_under.map(|(_, loc)| (PointerFocusTarget::X11Surface(s.clone()), loc))
            }
        }?;
        Some((under, loc + offset))
    }

    pub fn with_surfaces<F>(&self, processor: F)
    where
        F: FnMut(&WlSurface, &WlSurfaceData),
    {
        self.0.with_surfaces(processor);
    }

    pub fn send_frame<T, F>(
        &self,
        output: &Output,
        time: T,
        throttle: Option<Duration>,
        primary_scan_out_output: F,
    ) where
        T: Into<Duration>,
        F: FnMut(&WlSurface, &WlSurfaceData) -> Option<Output> + Copy,
    {
        self.0.send_frame(output, time, throttle, primary_scan_out_output)
    }

    pub fn send_dmabuf_feedback<'a, P, F>(
        &self,
        output: &Output,
        primary_scan_out_output: P,
        select_dmabuf_feedback: F,
    ) where
        P: FnMut(&WlSurface, &WlSurfaceData) -> Option<Output> + Copy,
        F: Fn(&WlSurface, &WlSurfaceData) -> &'a DmabufFeedback + Copy,
    {
        self.0
            .send_dmabuf_feedback(output, primary_scan_out_output, select_dmabuf_feedback)
    }

    pub fn take_presentation_feedback<F1, F2>(
        &self,
        output_feedback: &mut OutputPresentationFeedback,
        primary_scan_out_output: F1,
        presentation_feedback_flags: F2,
    ) where
        F1: FnMut(&WlSurface, &WlSurfaceData) -> Option<Output> + Copy,
        F2: FnMut(&WlSurface, &WlSurfaceData) -> wp_presentation_feedback::Kind + Copy,
    {
        self.0.take_presentation_feedback(
            output_feedback,
            primary_scan_out_output,
            presentation_feedback_flags,
        )
    }

    #[cfg(feature = "xwayland")]
    #[inline]
    pub fn is_x11(&self) -> bool {
        self.0.is_x11()
    }

    #[inline]
    pub fn is_wayland(&self) -> bool {
        self.0.is_wayland()
    }

    #[inline]
    pub fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        self.0.wl_surface()
    }

    #[inline]
    pub fn user_data(&self) -> &UserDataMap {
        self.0.user_data()
    }
}

impl IsAlive for WindowElement {
    #[inline]
    fn alive(&self) -> bool {
        self.0.alive()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SSD(WindowElement);

impl IsAlive for SSD {
    #[inline]
    fn alive(&self) -> bool {
        self.0.alive()
    }
}

impl WaylandFocus for SSD {
    #[inline]
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        self.0.wl_surface()
    }
}

impl<BackendData: Backend> PointerTarget<AnvilState<BackendData>> for SSD {
    fn enter(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        data: &mut AnvilState<BackendData>,
        event: &MotionEvent,
    ) {
        // (on the title bar: the plain arrow, not the app's last cursor)
        data.cursor_status = smithay::input::pointer::CursorImageStatus::default_named();
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.pointer_enter(event.location);
        }
    }
    fn motion(
        &self,
        seat: &Seat<AnvilState<BackendData>>,
        data: &mut AnvilState<BackendData>,
        event: &MotionEvent,
    ) {
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.pointer_enter(event.location);
            state.header_bar.moved(seat, data, &self.0);
        }
    }
    fn relative_motion(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &RelativeMotionEvent,
    ) {
    }
    fn button(
        &self,
        seat: &Seat<AnvilState<BackendData>>,
        data: &mut AnvilState<BackendData>,
        event: &ButtonEvent,
    ) {
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.clicked(seat, data, &self.0, event.serial, event.button, event.state == smithay::backend::input::ButtonState::Pressed);
        }
    }
    fn axis(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _frame: AxisFrame,
    ) {
    }
    fn frame(&self, _seat: &Seat<AnvilState<BackendData>>, _data: &mut AnvilState<BackendData>) {}
    fn leave(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _serial: Serial,
        _time: u32,
    ) {
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.pointer_leave();
        }
    }
    fn gesture_swipe_begin(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GestureSwipeBeginEvent,
    ) {
    }
    fn gesture_swipe_update(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GestureSwipeUpdateEvent,
    ) {
    }
    fn gesture_swipe_end(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GestureSwipeEndEvent,
    ) {
    }
    fn gesture_pinch_begin(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GesturePinchBeginEvent,
    ) {
    }
    fn gesture_pinch_update(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GesturePinchUpdateEvent,
    ) {
    }
    fn gesture_pinch_end(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GesturePinchEndEvent,
    ) {
    }
    fn gesture_hold_begin(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GestureHoldBeginEvent,
    ) {
    }
    fn gesture_hold_end(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &GestureHoldEndEvent,
    ) {
    }
}

impl<BackendData: Backend> TouchTarget<AnvilState<BackendData>> for SSD {
    fn down(
        &self,
        seat: &Seat<AnvilState<BackendData>>,
        data: &mut AnvilState<BackendData>,
        event: &smithay::input::touch::DownEvent,
        _seq: Serial,
    ) {
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.touch_down(seat, data, &self.0, event.serial, event.slot, event.location);
        }
    }

    fn up(
        &self,
        seat: &Seat<AnvilState<BackendData>>,
        data: &mut AnvilState<BackendData>,
        event: &smithay::input::touch::UpEvent,
        _seq: Serial,
    ) {
        let _ = seat;
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.touch_up(data, &self.0, event.slot);
        }
    }

    fn motion(
        &self,
        seat: &Seat<AnvilState<BackendData>>,
        data: &mut AnvilState<BackendData>,
        event: &smithay::input::touch::MotionEvent,
        _seq: Serial,
    ) {
        let mut state = self.0.decoration_state();
        if state.is_ssd {
            state.header_bar.touch_moved(seat, data, &self.0, event.slot, event.location);
        }
    }

    fn frame(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _seq: Serial,
    ) {
    }

    fn cancel(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _seq: Serial,
    ) {
        self.0.decoration_state().header_bar.touch_cancelled();
    }

    fn shape(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &smithay::input::touch::ShapeEvent,
        _seq: Serial,
    ) {
    }

    fn orientation(
        &self,
        _seat: &Seat<AnvilState<BackendData>>,
        _data: &mut AnvilState<BackendData>,
        _event: &smithay::input::touch::OrientationEvent,
        _seq: Serial,
    ) {
    }
}

impl SpaceElement for WindowElement {
    fn geometry(&self) -> Rectangle<i32, Logical> {
        let mut geo = SpaceElement::geometry(&self.0);
        if self.decoration_state().is_ssd {
            geo.size.h += HEADER_BAR_HEIGHT;
        }
        geo
    }
    fn bbox(&self) -> Rectangle<i32, Logical> {
        let mut bbox = SpaceElement::bbox(&self.0);
        let b = self.decoration_state().border.0;
        if b > 0 {
            bbox.loc -= Point::from((b, b));
            bbox.size += Size::from((2 * b, 2 * b));
        }
        if self.decoration_state().is_ssd {
            bbox.size.h += HEADER_BAR_HEIGHT;
        }
        bbox
    }
    fn is_in_input_region(&self, point: &Point<f64, Logical>) -> bool {
        if self.decoration_state().is_ssd {
            self.on_bar(*point)
                || SpaceElement::is_in_input_region(
                    &self.0,
                    &(*point - Point::from((0.0, HEADER_BAR_HEIGHT as f64))),
                )
        } else {
            SpaceElement::is_in_input_region(&self.0, point)
        }
    }
    fn z_index(&self) -> u8 {
        SpaceElement::z_index(&self.0)
    }

    fn set_activate(&self, activated: bool) {
        SpaceElement::set_activate(&self.0, activated);
    }
    // (a window is told only of its home screen, the one it's drawn on. Sliding in from a
    // workspace above, a fullscreen game on the lower screen was over the upper one for a moment
    // and told it was there too: it went by that screen (1080p, turned) and drew half its
    // picture, the rest black, until a click had it draw again)
    fn output_enter(&self, output: &Output, overlap: Rectangle<i32, Logical>) {
        let home = {
            let mut st = self.decoration_state();
            st.over.retain(|(o, _)| o != output);
            st.over.push((output.clone(), overlap));
            st.home.clone()
        };
        if home.as_deref().is_none_or(|h| h == output.name()) {
            SpaceElement::output_enter(&self.0, output, overlap);
        } else {
            SpaceElement::output_leave(&self.0, output);
        }
    }
    fn output_leave(&self, output: &Output) {
        self.decoration_state().over.retain(|(o, _)| o != output);
        SpaceElement::output_leave(&self.0, output);
    }
    #[profiling::function]
    fn refresh(&self) {
        SpaceElement::refresh(&self.0);
    }
}

/// the wallpaper under a title bar `bar` (physical, on the screen being drawn), blurred `blur`
/// physical px: its part of the wallpaper's picture (None: no wallpaper there, or not drawn yet)
pub(crate) fn glass_under<R>(renderer: &mut R, bar: Rectangle<i32, Physical>, (radius, low): (f32, f32), blur: f32, alpha: f32, mine: &mut super::ssd::Under) -> Option<crate::round::Glass<R::TextureId>>
where
    R: Renderer + RoundRenderer,
    R::TextureId: Clone + Texture + 'static,
{
    let wall = crate::render::WALL.with(|w| w.borrow().clone())?;
    let ctx = renderer.context_id();
    let (tex, commit, size) = smithay::backend::renderer::utils::with_renderer_surface_state(&wall.surface, |s| (s.texture::<R::TextureId>(ctx).cloned(), s.current_commit(), s.surface_size()))?;
    let tex = tex?;
    let ts = tex.size();
    // (the wallpaper's own surface: its size, not the box round it and its pieces)
    let scale = wall.rect.size.w as f64 / size.map_or(wall.rect.size.w, |s| s.w).max(1) as f64;
    let wr = Rectangle::<i32, Physical>::new(wall.rect.loc, size.map_or(wall.rect.size, |s| Size::from(((s.w as f64 * scale).round() as i32, (s.h as f64 * scale).round() as i32))));
    if wr.size.w <= 0 || wr.size.h <= 0 || ts.w <= 0 || ts.h <= 0 {
        return None;
    }
    let (fx, fy) = (ts.w as f64 / wr.size.w as f64, ts.h as f64 / wr.size.h as f64);
    let src = Rectangle::<f64, smithay::utils::Buffer>::new(
        ((bar.loc.x - wr.loc.x) as f64 * fx, (bar.loc.y - wr.loc.y) as f64 * fy).into(),
        (bar.size.w as f64 * fx, bar.size.h as f64 * fy).into(),
    );
    // (drawn again when the wallpaper changed (a live one: each of its frames), or the part under
    // the bar did)
    let key = (
        commit.distance(Some(smithay::backend::renderer::utils::CommitCounter::from(0))).unwrap_or(0),
        [src.loc.x as f32, src.loc.y as f32, src.size.w as f32, src.size.h as f32].map(f32::to_bits),
        blur.to_bits(),
    );
    if mine.2 != Some(key) {
        mine.1.increment();
        mine.2 = Some(key);
    }
    Some(crate::round::Glass { id: mine.0.clone(), commit: mine.1, tex, tex_size: ts, src, geo: bar, radius, low, blur: blur * fx as f32, alpha })
}

/// the colour most of a row of a window's picture is (RGBA bytes as read, premultiplied):
/// straight RGBA, its alpha 255 when the picture has none
fn row_colour(bytes: &[u8], has_alpha: bool) -> Option<[u8; 4]> {
    let mut groups: std::collections::HashMap<u32, (u32, [u64; 4])> = std::collections::HashMap::new();
    for p in bytes.chunks_exact(4) {
        let a = if has_alpha { p[3] } else { 255 };
        let k = ((p[0] as u32 >> 4) << 12) | ((p[1] as u32 >> 4) << 8) | ((p[2] as u32 >> 4) << 4) | (a as u32 >> 4);
        let g = groups.entry(k).or_insert((0, [0; 4]));
        g.0 += 1;
        for (i, c) in [p[0], p[1], p[2], a].into_iter().enumerate() {
            g.1[i] += c as u64;
        }
    }
    let (n, sum) = groups.into_values().max_by_key(|g| g.0)?;
    let avg = sum.map(|c| (c / n as u64) as u32);
    let a = avg[3];
    if a == 0 {
        return Some([0, 0, 0, 0]);
    }
    // (back from premultiplied)
    let un = |c: u32| ((c * 255 + a / 2) / a).min(255) as u8;
    Some([un(avg[0]), un(avg[1]), un(avg[2]), a as u8])
}

impl WindowElement {
    /// the colour along the window's top read again, now and then: once it drew something new,
    /// at most every 400 ms. The GPU read is started one frame and taken the next (no wait), the
    /// first one taken straight away (its bar comes up in its colour)
    fn sample_top<R>(&self, renderer: &mut R)
    where
        R: Renderer + RoundRenderer,
        R::TextureId: Clone + Texture + 'static,
    {
        let Some(surface) = self.0.wl_surface() else { return };
        let job = self.decoration_state().header_bar.tint_job.0.take();
        if let Some(job) = job {
            if let Some(c) = renderer.sample_read(job.as_ref()).and_then(|(b, a)| row_colour(&b, a)) {
                self.decoration_state().header_bar.tint = Some(c);
            }
        }
        let (from, at, had) = {
            let st = self.decoration_state();
            (st.header_bar.tint_from, st.header_bar.tint_at, st.header_bar.tint.is_some())
        };
        let now = std::time::Instant::now();
        if had && at.is_some_and(|t| now.duration_since(t) < Duration::from_millis(400)) {
            return;
        }
        let ctx = renderer.context_id();
        let Some((commit, Some(tex), Some(size))) = smithay::backend::renderer::utils::with_renderer_surface_state(&surface, |s| (s.current_commit(), s.texture::<R::TextureId>(ctx).cloned(), s.surface_size())) else {
            return;
        };
        if had && from == Some(commit) {
            return;
        }
        // (a row just inside the window's top, across its own box: shadows round it left out)
        let geo = self.0.geometry();
        let ts = tex.size();
        let (fx, fy) = (ts.w as f64 / size.w.max(1) as f64, ts.h as f64 / size.h.max(1) as f64);
        let y = (((geo.loc.y as f64) + 1.0) * fy).round().clamp(0.0, (ts.h - 1).max(0) as f64) as i32;
        let x0 = ((geo.loc.x as f64) * fx).round().clamp(0.0, ts.w as f64) as i32;
        let x1 = (((geo.loc.x + geo.size.w) as f64) * fx).round().clamp(0.0, ts.w as f64) as i32;
        if x1 - x0 < 1 {
            return;
        }
        let region = Rectangle::<i32, smithay::utils::Buffer>::new((x0, y).into(), (x1 - x0, 1).into());
        let Some(job) = renderer.sample_start(&tex, region) else { return };
        let mut st = self.decoration_state();
        st.header_bar.tint_from = Some(commit);
        st.header_bar.tint_at = Some(now);
        if had {
            st.header_bar.tint_job.0 = Some(job);
        } else {
            drop(st);
            let c = renderer.sample_read(job.as_ref()).and_then(|(b, a)| row_colour(&b, a));
            self.decoration_state().header_bar.tint = c;
        }
    }
}

render_elements!(
    pub WindowRenderElement<R> where R: ImportAll + ImportMem + RoundRenderer;
    Window=Rounded<WaylandSurfaceRenderElement<R>>,
    Decoration=SolidColorRenderElement,
    Ring=RoundBorder,
    Ghost=crate::round::Rounded<crate::ghost::GhostElement<R>>,
    Title=smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement<R>,
    Glass=crate::round::Glass<<R as smithay::backend::renderer::RendererSuper>::TextureId>,
    Lens=crate::behind::Lens,
);

impl<R: Renderer> std::fmt::Debug for WindowRenderElement<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Window(arg0) => f.debug_tuple("Window").field(arg0).finish(),
            Self::Decoration(arg0) => f.debug_tuple("Decoration").field(arg0).finish(),
            Self::Ring(arg0) => f.debug_tuple("Ring").field(arg0).finish(),
            Self::Ghost(_) => f.write_str("Ghost"),
            Self::Title(_) => f.write_str("Title"),
            Self::Glass(_) => f.write_str("Glass"),
            Self::Lens(_) => f.write_str("Lens"),
            Self::_GenericCatcher(arg0) => f.debug_tuple("_GenericCatcher").field(arg0).finish(),
        }
    }
}

impl<R> AsRenderElements<R> for WindowElement
where
    R: Renderer + ImportAll + ImportMem + RoundRenderer,
    R::TextureId: Clone + Texture + Send + 'static,
{
    type RenderElement = WindowRenderElement<R>;

    fn render_elements<C: From<Self::RenderElement>>(
        &self,
        renderer: &mut R,
        mut location: Point<i32, Physical>,
        scale: Scale<f64>,
        alpha: f32,
    ) -> Vec<C> {
        let geo = SpaceElement::geometry(&self.0);
        let radius = self.decoration_state().radius;
        // (Desktop mode's title bar: over the window's own box, which starts under it)
        let top = if self.decoration_state().is_ssd && !geo.is_empty() { HEADER_BAR_HEIGHT } else { 0 };
        let mut location = location;
        let bar_at = location + Point::<i32, Logical>::from((geo.loc.x, geo.loc.y)).to_physical_precise_round(scale);
        location.y += (scale.y * top as f64).round() as i32;
        // (the window's own box on the screen, its title bar too: its corners are rounded; the
        // window's top ones are under its bar, the bar rounds its own)
        let clip = Rectangle::<i32, Logical>::new(geo.loc, geo.size).to_physical_precise_round(scale);
        let mut clip = Rectangle::new(clip.loc + location, clip.size);
        let top_px = (scale.y * top as f64).round() as i32;
        clip.loc.y -= top_px;
        clip.size.h += top_px;
        // (on its way to another size, or uncovered bit by bit: only so much of it shown, and its
        // frame round that. What's in it stays where it is, at its own size)
        let cut = self.fx().and_then(|f| f.cut).filter(|_| !geo.is_empty());
        if let Some(c) = cut {
            let px = |v: f64, k: f64| (v * k).round() as i32;
            let (x0, y0, x1, y1) = (px(c.loc.x, scale.x), px(c.loc.y, scale.y), px(c.loc.x + c.size.w, scale.x), px(c.loc.y + c.size.h, scale.y));
            clip = Rectangle::new((clip.loc.x + x0, clip.loc.y + y0).into(), ((x1 - x0).max(0), (y1 - y0).max(0)).into());
        }
        // (the shown part's top, from the window's own, and how tall it is; how wide its bar is)
        let (cut_y, cut_h) = cut.map_or((0.0, (geo.size.h + top) as f32), |c| (c.loc.y as f32, c.size.h as f32));
        let bar_w = cut.map_or(geo.size.w, |c| c.size.w.round() as i32).max(0);
        let rad = (radius * scale.x) as f32;
        let rad = if cut.is_some() { rad.min(clip.size.w as f32 / 2.0).min(clip.size.h as f32 / 2.0) } else { rad };
        if rad > 0.0 {
            renderer.round_prepare();
        }
        // (its new picture coming up over the one before (render.rs): less of it, and as much less as
        // what is over it lets through, so a see-through window stays as see-through)
        let mix = self.fx().map_or(1.0, |f| f.mix);
        let own = if mix >= 1.0 { alpha } else {
            let solid = self.0.wl_surface().is_some_and(|s| smithay::backend::renderer::utils::with_renderer_surface_state(&s, |s| s.opaque_regions().is_some_and(|r| !r.is_empty())).unwrap_or(false));
            let a = if solid { 1.0 } else { 0.85 };
            alpha * (mix / (1.0 - a * (1.0 - mix)).max(0.001)).clamp(0.0, 1.0)
        };
        // (the window's popups apart: its menus, lists and tooltips go past its edges, and cut by
        // the window's rounded box they were clipped there with a seam down the edge. Drawn in
        // front, as smithay draws them)
        let (popups, surfaces): (Vec<WaylandSurfaceRenderElement<R>>, Vec<WaylandSurfaceRenderElement<R>>) = match self.0.underlying_surface() {
            WindowSurface::Wayland(t) => {
                let surface = t.wl_surface();
                let wgeo = self.0.geometry();
                let mut popups = Vec::new();
                for (popup, off) in smithay::desktop::PopupManager::popups_for_surface(surface) {
                    let at = (wgeo.loc + off - popup.geometry().loc).to_physical_precise_round(scale);
                    popups.extend(smithay::backend::renderer::element::surface::render_elements_from_surface_tree(
                        renderer,
                        popup.wl_surface(),
                        location + at,
                        scale,
                        alpha,
                        Kind::Unspecified,
                    ));
                }
                let own = smithay::backend::renderer::element::surface::render_elements_from_surface_tree(renderer, surface, location, scale, own, Kind::Unspecified);
                (popups, own)
            }
            #[allow(unreachable_patterns)]
            _ => (Vec::new(), AsRenderElements::render_elements(&self.0, renderer, location, scale, own)),
        };
        let wrap = |e: WaylandSurfaceRenderElement<R>, clip: Rectangle<i32, Physical>, rad: f32| {
            let (tex, solid) = match e.texture() {
                WaylandSurfaceTexture::Texture(t) => (Some(t.size()), None),
                WaylandSurfaceTexture::SolidColor(c) => (None, Some(c.components())),
            };
            C::from(WindowRenderElement::Window(Rounded { inner: e, clip, radius: rad, tex, solid, scale }))
        };
        let mut v: Vec<C> = popups.into_iter().map(|e| wrap(e, crate::round::uncut(), 0.0)).collect();
        v.extend(surfaces.into_iter().map(|e| wrap(e, clip, rad)));
        // (a window that's glass, Strata in Liquid glass: drawn further down)
        let glass = match &self.0.underlying_surface() {
            WindowSurface::Wayland(t) if crate::behind::can() => crate::glass::of(t.wl_surface()),
            _ => None,
        };
        if top > 0 {
            let look = crate::titlebar::look();
            let (window_colour, blur) = look.as_ref().map_or((false, 0.0), |l| (l.window_colour, l.blur));
            // (glass: the bar is a part of the same pane, under a film of its colour. Its top row
            // is the lit rim, which made a dark window's bar light)
            let film = glass.as_ref().map(|g| {
                let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                [c(g.look.tint[0]), c(g.look.tint[1]), c(g.look.tint[2]), if g.look.dark { 36 } else { 92 }]
            });
            let blur = if film.is_some() { 0.0 } else { blur };
            if film.is_some() {
                let mut st = self.decoration_state();
                st.header_bar.tint = film;
                (st.header_bar.tint_from, st.header_bar.tint_at, st.header_bar.tint_job.0) = (None, None, None);
            } else if window_colour {
                self.sample_top(renderer);
            }
            let mut st = self.decoration_state();
            st.header_bar.redraw(bar_w as u32, scale.x, radius);
            if let Some(buf) = st.header_bar.buffer.clone() {
                if let Ok(e) = smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement::from_buffer(renderer, bar_at.to_f64(), &buf, Some(alpha), None, Some(Size::from((bar_w, top))), Kind::Unspecified) {
                    v.push(C::from(WindowRenderElement::Title(e)));
                }
            }
            // (seen through: the wallpaper under it, blurred, behind it)
            if blur > 0.0 {
                let bar = Rectangle::new(bar_at, Size::<i32, Logical>::from((bar_w, top)).to_physical_precise_round(scale)).intersection(clip).unwrap_or_default();
                let corner = if st.header_bar.maxed { 0.0 } else { rad };
                // (what's really behind it, the windows and the widgets under it: behind.rs. The
                // wallpaper's own picture where that can't be had)
                if st.lens.is_empty() {
                    st.lens.push(Default::default());
                }
                let whole = Rectangle::<f64, Physical>::new(clip.loc.to_f64(), clip.size.to_f64());
                let real = crate::behind::window_lens(renderer, &mut st.lens[0], whole, None, Some((-cut_y, top as f32 - cut_y)), corner / scale.x as f32, blur, scale.x, alpha);
                if let Some(l) = real {
                    v.push(C::from(WindowRenderElement::Lens(l)));
                } else if let Some(g) = glass_under::<R>(renderer, bar, (corner, 0.0), blur * scale.x as f32, alpha, &mut st.header_bar.glass) {
                    v.push(C::from(WindowRenderElement::Glass(g)));
                }
            }
        }
        // (a see-through window that asks for it: the wallpaper under it, blurred. Not where the
        // processor does the drawing: too much for it)
        if let WindowSurface::Wayland(t) = self.0.underlying_surface() {
            let parts = if glass.is_some() || crate::udev::SOFTWARE.load(std::sync::atomic::Ordering::Relaxed) { Vec::new() } else { crate::blur::parts(t.wl_surface(), geo, false) };
            let mut st = self.decoration_state();
            if let Some(asked) = glass {
                let st = &mut *st;
                st.lens.resize_with(asked.panes.len() + 1, Default::default);
                let whole = Rectangle::<f64, Physical>::new(clip.loc.to_f64(), clip.size.to_f64());
                let rows = (0.0, cut_h + 1.0);
                for (pane, mine) in asked.panes.iter().zip(st.lens.iter_mut().skip(1)) {
                    if let Some(l) = crate::behind::window_glass(renderer, mine, whole, rows, rad / scale.x as f32, location.to_f64(), pane, &asked.look, scale.x, alpha) {
                        v.push(C::from(WindowRenderElement::Lens(l)));
                    } else if pane.all && pane.k > 0.6 {
                        // (no picture of what's behind to be had: the wallpaper there, blurred)
                        if st.behind.is_empty() {
                            st.behind.push((smithay::backend::renderer::element::Id::new(), Default::default(), None));
                        }
                        let at = clip;
                        let far = (asked.look.frost * 2.0).max(12.0) * scale.x as f32;
                        if let Some(g) = glass_under::<R>(renderer, at, (rad, rad), far, alpha, &mut st.behind[0]) {
                            v.push(C::from(WindowRenderElement::Glass(g)));
                        }
                    }
                }
                drop(asked);
            } else {
            st.behind.resize_with(parts.len(), || (smithay::backend::renderer::element::Id::new(), Default::default(), None));
            let far = crate::titlebar::look().as_ref().map_or(24.0, |l| l.behind) * scale.x as f32;
            st.lens.resize_with(parts.len() + 1, Default::default);
            let st = &mut *st;
            for (i, (part, mine)) in parts.iter().zip(st.behind.iter_mut()).enumerate() {
                let (part, round) = (&part.at, part.r);
                let at = part.to_physical_precise_round(scale);
                let mut at = Rectangle::<i32, Physical>::new(at.loc + location, at.size);
                if cut.is_some() {
                    // (all of it: as far as its frame is now; a part of it: what's shown of that)
                    if *part == geo {
                        let under = (location.y - clip.loc.y).max(0);
                        at = Rectangle::new((clip.loc.x, clip.loc.y + under).into(), (clip.size.w, (clip.size.h - under).max(0)).into());
                    } else {
                        at = at.intersection(clip).unwrap_or_default();
                    }
                    if at.is_empty() {
                        continue;
                    }
                }
                // (all of the window: its corners too, the top ones only without a title bar over them)
                let of = round * scale.x as f32;
                let corners = if *part == geo { (if top > 0 { 0.0 } else { rad.max(of) }, rad.max(of)) } else { (of, of) };
                // (what's really behind it: all of the window one rounded pane, shown under its
                // title bar; a part of it square)
                let whole = Rectangle::<f64, Physical>::new(clip.loc.to_f64(), clip.size.to_f64());
                let real = if *part == geo {
                    crate::behind::window_lens(renderer, &mut st.lens[i + 1], whole, None, Some((top as f32 - cut_y, cut_h + 1.0)), rad.max(of) / scale.x as f32, far / scale.x as f32, scale.x, alpha)
                } else {
                    crate::behind::window_lens(renderer, &mut st.lens[i + 1], whole, Some((Rectangle::new(at.loc.to_f64(), at.size.to_f64()), round)), None, 0.0, far / scale.x as f32, scale.x, alpha)
                };
                if let Some(l) = real {
                    v.push(C::from(WindowRenderElement::Lens(l)));
                } else if let Some(g) = glass_under::<R>(renderer, at, corners, far, alpha, mine) {
                    v.push(C::from(WindowRenderElement::Glass(g)));
                }
            }
            }
        }
        {
            let geo = Rectangle::<i32, Logical>::new((geo.loc.x, geo.loc.y).into(), (geo.size.w, geo.size.h + top).into());
            let geo = cut.map_or(geo, |c| Rectangle::new(geo.loc + c.loc.to_i32_round(), c.size.to_i32_round()));
            let location = location - Point::from((0, top_px));
            let b = self.decoration_state().border.0;
            let color = self.border_colour();
            if b > 0 && !geo.is_empty() && rad > 0.0 {
                // (rounded: one ring round the window's box, its corners following the window's)
                let bw = (b as f64 * scale.x).round() as i32;
                let outer = Rectangle::new(clip.loc - Point::from((bw, bw)), clip.size + Size::from((2 * bw, 2 * bw)));
                let key = (outer, (rad + bw as f32).to_bits(), (bw as f32).to_bits(), color.map(f32::to_bits));
                let mut st = self.decoration_state();
                if st.ring.2.as_ref().map(|k| (k.0.size, k.1, k.2, k.3)) != Some((key.0.size, key.1, key.2, key.3)) {
                    st.ring.1.increment();
                }
                st.ring.2 = Some(key);
                v.push(C::from(WindowRenderElement::Ring(RoundBorder {
                    id: st.ring.0.clone(),
                    commit: st.ring.1,
                    geo: outer,
                    radius: rad + bw as f32,
                    width: bw as f32,
                    color,
                    alpha,
                })));
            } else if b > 0 && !geo.is_empty() {
                // (Bedrock's border: four bars round the window's own box, under it)
                let (x, y, w, h) = (geo.loc.x, geo.loc.y, geo.size.w, geo.size.h);
                let sides: [(i32, i32, i32, i32); 4] = [
                    (x - b, y - b, w + 2 * b, b),
                    (x - b, y + h, w + 2 * b, b),
                    (x - b, y, b, h),
                    (x + w, y, b, h),
                ];
                let mut st = self.decoration_state();
                for (k, (sx, sy, sw, sh)) in sides.into_iter().enumerate() {
                    // (a see-through colour is drawn with its colour times how solid it is, as the round
                    // one does itself: it glowed)
                    let [r, g, b, a] = color;
                    st.edges[k].update((sw, sh), [r * a, g * a, b * a, a]);
                    let at = location + Point::<i32, Logical>::from((sx, sy)).to_physical_precise_round(scale);
                    v.push(C::from(WindowRenderElement::Decoration(SolidColorRenderElement::from_buffer(
                        &st.edges[k],
                        at,
                        scale,
                        alpha,
                        Kind::Unspecified,
                    ))));
                }
            }
        }
        v
    }
}
