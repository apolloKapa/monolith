//! Screens and single windows shared (ext-image-copy-capture-v1 with ext-image-capture-source-v1
//! and ext-foreign-toplevel-list-v1): what the screen-sharing portal (xdg-desktop-portal-wlr) needs
//! to offer windows beside screens, and what newer grim takes its pictures with (#66).
//!
//! A window is drawn alone, off the screen: nothing lying over it, no border or title bar of
//! Bedrock's, and it goes on when the window is covered or on another workspace. Which one is
//! shared is picked in Monolith's picker (`monolith share-pick`); these protocols are not for
//! sandboxed apps, which only have the portal.
//!
//! A frame is given when something changed since the one before (a second at most, so an app that
//! joins late has a picture), never while the screen is locked.
//!
//! Where a frame is drawn: onto the app's own picture on the graphics card when it brings one (a
//! dmabuf, as Hyprland's and niri's shares are given: nothing leaves the card), else off the screen
//! and read back into its plain memory. `bedrock msg share-card off` (BEDROCK_SHARE_CARD=0) offers
//! plain memory only, as it was.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{
        damage::OutputDamageTracker,
        element::{surface::WaylandSurfaceRenderElement, AsRenderElements},
        gles::GlesRenderer,
    },
    desktop::{space::SpaceElement, utils::surface_primary_scanout_output},
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_protocols::ext::{
            image_capture_source::v1::server::{
                ext_foreign_toplevel_image_capture_source_manager_v1::{self as top_src, ExtForeignToplevelImageCaptureSourceManagerV1},
                ext_image_capture_source_v1::{self, ExtImageCaptureSourceV1},
                ext_output_image_capture_source_manager_v1::{self as out_src, ExtOutputImageCaptureSourceManagerV1},
            },
            image_copy_capture::v1::server::{
                ext_image_copy_capture_cursor_session_v1::{self as cursor_v1, ExtImageCopyCaptureCursorSessionV1},
                ext_image_copy_capture_frame_v1::{self as frame_v1, ExtImageCopyCaptureFrameV1, FailureReason},
                ext_image_copy_capture_manager_v1::{self as manager_v1, ExtImageCopyCaptureManagerV1},
                ext_image_copy_capture_session_v1::{self as session_v1, ExtImageCopyCaptureSessionV1},
            },
        },
        wayland_server::{
            backend::{ClientId, ObjectId},
            protocol::{wl_buffer::WlBuffer, wl_shm},
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
        },
    },
    utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
    wayland::{
        commit_timing::CommitTimerBarrierStateUserData,
        compositor::CompositorHandler,
        fifo::FifoBarrierCachedState,
        foreign_toplevel_list::{ForeignToplevelHandle, ForeignToplevelListHandler, ForeignToplevelListState},
    },
};

use crate::{
    render::CustomRenderElements,
    screencopy::{draw_on, fetch, fill, later, Coming, Mark, FETCH, pointer_elements, pointer_shot, read_back, seen_size, served, PointerShot},
    shell::WindowElement,
    state::{AnvilState, Backend, ClientState},
};

/// how often a frame that waits for a change looks for one
const LOOK: Duration = Duration::from_millis(8);
/// the longest a frame waits: the same picture again then
const LONGEST: Duration = Duration::from_secs(1);
/// a window's new size is told once it held this long: each step of a resize would have the app
/// receiving the share set its video up anew
const SETTLED: Duration = Duration::from_millis(150);

/// frames drawn on the graphics card when the app brings a picture there (`bedrock msg share-card`)
pub static ON_CARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// BEDROCK_SHARE_CARD=0: plain memory only, from the start
pub fn card_from_env() {
    if std::env::var("BEDROCK_SHARE_CARD").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "no" | "false")) {
        ON_CARD.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// the graphics card captures are drawn with, and the kinds of picture it can draw on: what an
/// app is told so it can bring one of them
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    dev: u64,
    kinds: Vec<(u32, Vec<u64>)>,
}

/// which of the card's kinds are offered: the two the plain ones are (opaque first), each with
/// the layouts the card draws on
fn card_kinds(all: impl Iterator<Item = (u32, u64)>) -> Vec<(u32, Vec<u64>)> {
    use smithay::backend::allocator::Fourcc;
    let mut kinds: Vec<(u32, Vec<u64>)> = vec![(Fourcc::Xrgb8888 as u32, Vec::new()), (Fourcc::Argb8888 as u32, Vec::new())];
    for (code, layout) in all {
        if let Some(k) = kinds.iter_mut().find(|k| k.0 == code) {
            if !k.1.contains(&layout) {
                k.1.push(layout);
            }
        }
    }
    kinds.retain(|k| !k.1.is_empty());
    kinds
}

fn card_of(renderer: &mut GlesRenderer) -> Option<Card> {
    use smithay::backend::egl::EGLDevice;
    let dev = EGLDevice::device_for_display(renderer.egl_context().display()).ok()?.try_get_render_node().ok()??.dev_id();
    let kinds = card_kinds(renderer.egl_context().dmabuf_render_formats().iter().map(|f| (f.code as u32, u64::from(f.modifier))));
    (!kinds.is_empty()).then_some(Card { dev: dev as u64, kinds })
}

/// what is shared
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Screen(Output),
    Window(u64),
    /// one that was gone already when it was asked for
    Gone,
}

/// a capture going on
struct Session {
    res: ExtImageCopyCaptureSessionV1,
    src: Source,
    cursor: bool,
    /// the size its frames must have, as it was told (0×0: not told yet)
    told: Size<i32, BufferCoords>,
    /// another size, and since when
    turning: Option<(Size<i32, BufferCoords>, Instant)>,
    /// what its last frame showed (with the scale it was made for)
    tracker: Option<(OutputDamageTracker, f64)>,
    /// a frame was given (it goes on after a locked screen; one that never began fails)
    given: bool,
    stopped: bool,
    /// the app let go of it (a frame asked for before is still given)
    ended: bool,
    frame: Option<ExtImageCopyCaptureFrameV1>,
    pending: Option<Pending>,
    /// its picture, asked for and not there yet, and what changed in it
    coming: Option<(Coming, Vec<Rectangle<i32, BufferCoords>>)>,
    /// its picture, being drawn onto its own buffer on the card, and what changed in it
    drawing: Option<(Mark, Vec<Rectangle<i32, BufferCoords>>)>,
    /// drawing on the card failed for it: plain memory from then on
    plain: bool,
    /// frames given on the card (ipc `shares`)
    on_card: bool,
    /// what redraw::changes said at the last look, and when that was
    looked: (u64, Instant),
    /// a hidden window told to draw on
    nudged: Instant,
}

struct Pending {
    frame: ExtImageCopyCaptureFrameV1,
    buffer: WlBuffer,
    since: Instant,
}

/// all of it: the list of windows apps are told of, and the captures
pub struct Shares {
    list: ForeignToplevelListState,
    tops: HashMap<u64, ForeignToplevelHandle>,
    sessions: Vec<Session>,
    ticking: bool,
    /// the card and its kinds, asked once (None inside: none to offer)
    card: Option<Option<Card>>,
}

impl std::fmt::Debug for Shares {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shares").field("windows", &self.tops.len()).field("sessions", &self.sessions.len()).finish()
    }
}

/// a window's number, kept with its handle
struct WindowId(u64);

fn not_sandboxed(client: &Client) -> bool {
    client.get_data::<ClientState>().is_none_or(|c| c.security_context.is_none())
}

pub fn init<B: Backend + 'static>(dh: &DisplayHandle) -> Shares {
    dh.create_global::<AnvilState<B>, ExtOutputImageCaptureSourceManagerV1, _>(1, ());
    dh.create_global::<AnvilState<B>, ExtForeignToplevelImageCaptureSourceManagerV1, _>(1, ());
    dh.create_global::<AnvilState<B>, ExtImageCopyCaptureManagerV1, _>(1, ());
    Shares {
        list: ForeignToplevelListState::new_with_filter::<AnvilState<B>>(dh, not_sandboxed),
        tops: HashMap::new(),
        sessions: Vec::new(),
        ticking: false,
        card: None,
    }
}

/// a window's title as others are told it: one line, no characters that turn the text round, not
/// endless (the portal hands the choices on as lines: a title with a line of its own in it
/// could pass for another choice)
pub fn one_line(t: &str) -> String {
    let turned = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}');
    let s: String = t.chars().filter(|c| !turned(*c)).map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    s.trim().to_string()
}

impl<B: Backend + 'static> ForeignToplevelListHandler for AnvilState<B> {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.shares.list
    }
}
smithay::delegate_foreign_toplevel_list!(@<B: Backend + 'static> AnvilState<B>);

smithay::backend::renderer::element::render_elements! {
    ShareElement<=GlesRenderer>;
    Window=WaylandSurfaceRenderElement<GlesRenderer>,
    Pointer=CustomRenderElements<GlesRenderer>,
}

/// what changed on a shared screen, in the pixels of its frames: given as it's seen, they are the
/// same, kept to the frame
fn changed_upright(size: Size<i32, BufferCoords>, changed: Vec<Rectangle<i32, Physical>>) -> Vec<Rectangle<i32, BufferCoords>> {
    changed
        .into_iter()
        .filter_map(|c| Rectangle::<i32, BufferCoords>::new((c.loc.x, c.loc.y).into(), (c.size.w, c.size.h).into()).intersection(Rectangle::from_size(size)))
        .filter(|c| !c.is_empty())
        .collect()
}

/// a window's size as it's captured: its own box at its screen's scale (None: not drawn yet)
fn window_size(geo: Size<i32, Logical>, scale: f64) -> Option<Size<i32, BufferCoords>> {
    (geo.w > 0 && geo.h > 0).then(|| (((geo.w as f64 * scale).round() as i32).max(1), ((geo.h as f64 * scale).round() as i32).max(1)).into())
}

fn window_parts(renderer: &mut GlesRenderer, w: &WindowElement, scale: f64, screen: Option<&Output>, pointer: Option<PointerShot>) -> Vec<ShareElement> {
    let mut l: Vec<ShareElement> = match (screen, pointer) {
        (Some(o), Some(p)) => pointer_elements(renderer, o, p).into_iter().map(ShareElement::Pointer).collect(),
        _ => Vec::new(),
    };
    // (the window's own box at the corner: what's round it (a GTK shadow) left out)
    let geo = SpaceElement::geometry(&w.0);
    let s = Scale::from(scale);
    let at: Point<i32, Physical> = Point::<i32, Logical>::from((-geo.loc.x, -geo.loc.y)).to_physical_precise_round(s);
    l.extend(AsRenderElements::<GlesRenderer>::render_elements::<WaylandSurfaceRenderElement<GlesRenderer>>(&w.0, renderer, at, s, 1.0).into_iter().map(ShareElement::Window));
    l
}

impl Session {
    fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        // (the frame first: whoever hears "stopped" may let go of everything at once)
        if let Some(p) = self.pending.take() {
            p.frame.failed(FailureReason::Stopped);
        }
        self.res.stopped();
    }

    /// the size (and kinds of buffer) its frames must have. `card`: pictures on the graphics card
    /// are taken too
    fn tell(&mut self, size: Size<i32, BufferCoords>, card: Option<&Card>) {
        self.told = size;
        self.turning = None;
        self.tracker = None;
        self.coming = None;
        self.drawing = None;
        self.res.buffer_size(size.w as u32, size.h as u32);
        // (the first: no see-through parts, as most who receive a share want it)
        self.res.shm_format(wl_shm::Format::Xrgb8888);
        self.res.shm_format(wl_shm::Format::Argb8888);
        if let Some(c) = card.filter(|_| !self.plain) {
            self.res.dmabuf_device(c.dev.to_ne_bytes().to_vec());
            for (kind, layouts) in &c.kinds {
                self.res.dmabuf_format(*kind, layouts.iter().flat_map(|l| l.to_ne_bytes()).collect());
            }
        }
        self.res.done();
    }

    /// whether it needs looking after without being asked
    fn waits(&self) -> bool {
        !self.stopped && (self.pending.is_some() || self.turning.is_some() || self.told.w == 0)
    }

    fn over(&self) -> bool {
        let owed = self.pending.as_ref().is_some_and(|p| p.frame.is_alive());
        !owed && (self.ended || !self.res.is_alive())
    }
}

impl<B: Backend + 'static> AnvilState<B> {
    /// the list of windows other programs are told of as it is now: new ones, new titles, and
    /// those gone, whose captures end
    pub fn shares_sync(&mut self) {
        let gone: Vec<u64> = self.shares.tops.keys().filter(|id| !self.wm.windows.contains_key(id)).copied().collect();
        let screens: Vec<Output> = self.space.outputs().cloned().collect();
        for s in &mut self.shares.sessions {
            let lost = match &s.src {
                Source::Window(id) => gone.contains(id) || !self.wm.windows.contains_key(id),
                Source::Screen(o) => !screens.contains(o),
                Source::Gone => true,
            };
            if lost {
                s.stop();
            }
        }
        self.shares.sessions.retain(|s| !s.over());
        for id in gone {
            if let Some(h) = self.shares.tops.remove(&id) {
                self.shares.list.remove_toplevel(&h);
            }
        }
        let now: Vec<(u64, String, String)> = self
            .wm
            .windows
            .iter()
            .map(|(id, w)| {
                let (t, a) = crate::wm::window_names(w);
                (*id, one_line(&t), one_line(&a))
            })
            .collect();
        for (id, title, app) in now {
            match self.shares.tops.get(&id) {
                Some(h) => {
                    let (t, a) = (h.title() != title, h.app_id() != app);
                    if t {
                        h.send_title(&title);
                    }
                    if a {
                        h.send_app_id(&app);
                    }
                    if t || a {
                        h.send_done();
                    }
                }
                None => {
                    let h = self.shares.list.new_toplevel::<Self>(title, app);
                    h.user_data().insert_if_missing_threadsafe(|| WindowId(id));
                    self.shares.tops.insert(id, h);
                }
            }
        }
    }

    /// what a window is called in that list (the picker's lines have it: it tells the windows apart)
    pub fn share_name(&self, id: u64) -> Option<String> {
        self.shares.tops.get(&id).map(|h| h.identifier())
    }

    /// the screen a window is on, and its scale
    fn share_screen(&self, w: &WindowElement) -> (Option<Output>, f64) {
        let home = w.home();
        let o = self.space.outputs().find(|o| Some(o.name()) == home).or_else(|| self.space.outputs().next()).cloned();
        let k = o.as_ref().map_or(1.0, |o| o.current_scale().fractional_scale());
        (o, k)
    }

    /// how big a source's frames are now: Err when it's gone, None when it has no picture yet
    fn share_size(&self, src: &Source) -> Result<Option<Size<i32, BufferCoords>>, ()> {
        match src {
            Source::Screen(o) => {
                if !self.space.outputs().any(|x| x == o) {
                    return Err(());
                }
                // (as it's seen: a turned screen's frames are given upright. They went out as the
                // panel has them, "turned" said beside: Discord doesn't read that, and a screen
                // turned round was shared upside down)
                Ok(seen_size(o).map(|s| (s.w, s.h).into()))
            }
            Source::Window(id) => {
                let w = self.wm.windows.get(id).ok_or(())?;
                Ok(window_size(SpaceElement::geometry(&w.0).size, self.share_screen(w).1))
            }
            Source::Gone => Err(()),
        }
    }

    /// a window on no screen may put up its next picture (state.rs post_repaint does it for the shown ones).
    /// false: it wasn't waiting for that, nor will it
    pub fn let_go_on(&mut self, w: &WindowElement) -> bool {
        let until = self.clock.now();
        #[allow(clippy::mutable_key_type)]
        let mut clients: HashMap<ClientId, Client> = HashMap::new();
        let mut waits = false;
        w.0.with_surfaces(|surface, states| {
            let mut any = false;
            if let Some(t) = states.data_map.get::<CommitTimerBarrierStateUserData>() {
                if let Ok(mut t) = t.lock() {
                    t.signal_until(until);
                    any = true;
                }
            }
            if let Some(b) = states.cached_state.get::<FifoBarrierCachedState>().current().barrier.take() {
                b.signal();
                any = true;
            }
            waits |= any;
            if any {
                if let Some(c) = surface.client() {
                    clients.insert(c.id(), c);
                }
            }
        });
        let dh = self.display_handle.clone();
        for c in clients.into_values() {
            self.client_compositor_state(&c).blocker_cleared(self, &dh);
        }
        waits
    }

    /// a window nobody sees (on another workspace, or covered) isn't told to draw, or once a second
    /// at most: shared, it goes on, or the ones watching have a still picture
    fn share_nudge(&mut self, w: &WindowElement, screen: &Output) {
        let shown = self.space.outputs_for_element(w).contains(screen);
        let mut drawn = false;
        w.0.with_surfaces(|s, st| drawn |= surface_primary_scanout_output(s, st).is_some());
        if shown && drawn {
            return;
        }
        if !shown {
            self.let_go_on(w);
        }
        w.0.send_frame(screen, self.clock.now(), Some(Duration::ZERO), |_, _| Some(screen.clone()));
    }

    /// the pointer in a shared window's picture, when it's on that window
    fn share_pointer(&self, id: u64, w: &WindowElement, screen: &Output) -> Option<PointerShot> {
        let p = pointer_shot(self, screen)?;
        let pos = self.pointer.current_location();
        if !self.window_under(pos).is_some_and(|(x, _)| crate::wm::win_id(&x) == id) {
            return None;
        }
        let at = self.space.element_location(w)?;
        Some(p.moved((pos - at.to_f64()).downscale(self.window_zoom(w))))
    }

    /// one capture looked after: its size told, its frame given when there's something new
    fn share_look(&mut self, s: &mut Session) {
        if s.stopped {
            return;
        }
        if s.pending.as_ref().is_some_and(|p| !p.frame.is_alive()) {
            s.pending = None;
        }
        let card = self.share_card();
        let card = card.as_ref();
        let size = match self.share_size(&s.src) {
            Err(()) => return s.stop(),
            // (no picture of its own yet, or minimised by an app that draws nothing then: it waits)
            Ok(None) => return,
            Ok(Some(x)) => x,
        };
        if size == s.told {
            s.turning = None;
        } else if s.told.w == 0 {
            s.tell(size, card);
        } else if matches!(s.src, Source::Screen(_)) {
            // (a screen turned, or at another mode: told at once, nothing drawn at the old size)
            s.turning = None;
            s.tell(size, card);
            if let Some(p) = s.pending.take() {
                p.frame.failed(FailureReason::BufferConstraints);
            }
        } else {
            match s.turning {
                Some((to, since)) if to == size => {
                    if since.elapsed() >= SETTLED {
                        s.tell(size, card);
                        // (its buffer has the size from before: a new one is asked for)
                        if let Some(p) = s.pending.take() {
                            p.frame.failed(FailureReason::BufferConstraints);
                        }
                    }
                }
                _ => s.turning = Some((size, Instant::now())),
            }
        }
        let Some(since) = s.pending.as_ref().map(|p| p.since) else {
            s.coming = None;
            s.drawing = None;
            return;
        };
        if self.is_locked() {
            s.coming = None;
            s.drawing = None;
            // (nothing of the desktop is given while it's locked. A share that was going on waits
            // and goes on after; a picture asked for now is refused, as before (screencopy.rs))
            if !s.given {
                if let Some(p) = s.pending.take() {
                    p.frame.failed(FailureReason::Unknown);
                }
            }
            return;
        }
        // (asked for at a look before: there now?)
        if let Some((c, boxes)) = s.coming.take() {
            let Some(b) = s.pending.as_ref().map(|p| p.buffer.clone()) else { return };
            let whole = Rectangle::from_size(s.told);
            let mut filled = Ok(());
            match fetch(self, &c, &mut |px, size| { filled = fill(&b, px, size, whole); Ok(()) }) {
                None => s.coming = Some((c, boxes)),
                Some(r) => self.share_given(s, boxes, r.and(filled)),
            }
            return;
        }
        // (being drawn on the card: done by now?)
        if let Some((mark, boxes)) = s.drawing.take() {
            let mut there = false;
            let r = B::gles(self, &mut |renderer| {
                there = mark.there(renderer);
                Ok(())
            });
            match r {
                Ok(()) if !there => s.drawing = Some((mark, boxes)),
                r => self.share_given(s, boxes, r),
            }
            return;
        }
        // (the app's own picture on the card, when that's what it brought: drawn on straight away)
        let mut onto = s.pending.as_ref().and_then(|p| smithay::wayland::dmabuf::get_dmabuf(&p.buffer).ok().cloned());
        if let Some(d) = &onto {
            use smithay::backend::allocator::Buffer;
            let fits = d.size().w == s.told.w && d.size().h == s.told.h;
            // (one on the card where none is taken (any more: switched off meanwhile): refused, and
            // the kinds told anew without the card's, or the app would bring the same again for ever)
            if s.plain || card.is_none() {
                if let Some(p) = s.pending.take() {
                    p.frame.failed(FailureReason::BufferConstraints);
                }
                s.plain = true;
                s.on_card = false;
                let told = s.told;
                s.tell(told, None);
                return;
            }
            if !fits {
                if let Some(p) = s.pending.take() {
                    p.frame.failed(FailureReason::BufferConstraints);
                }
                return;
            }
        }
        let window = match &s.src {
            Source::Window(id) => self.wm.windows.get(id).cloned().map(|w| (*id, w)),
            _ => None,
        };
        let screen = match (&s.src, &window) {
            (Source::Screen(o), _) => Some(o.clone()),
            (_, Some((_, w))) => self.share_screen(w).0,
            _ => None,
        };
        if let (Some((_, w)), Some(o)) = (&window, &screen) {
            if s.nudged.elapsed() >= Duration::from_millis(15) {
                s.nudged = Instant::now();
                self.share_nudge(w, o);
            }
        }
        // (nothing was said to have changed since the last look: the picture isn't put together to
        // be compared. Looked at anyway 5 times a second, as a resting screen is (redraw.rs))
        let late = since.elapsed() >= LONGEST;
        let changes = crate::redraw::changes();
        if s.tracker.is_some() && !late && changes == s.looked.0 && !self.wm.animating() && s.looked.1.elapsed() < crate::redraw::IDLE_POLL {
            return;
        }
        s.looked = (changes, Instant::now());

        let told = s.told;
        let whole = Rectangle::from_size(told);
        let mut filled: Option<Result<(), String>> = None;
        let buffer = s.pending.as_ref().map(|p| p.buffer.clone());
        let mut into = |px: &[u8], size: Size<i32, BufferCoords>| {
            if let Some(b) = &buffer {
                filled = Some(fill(b, px, size, whole));
            }
            Ok(())
        };
        // what changed, in the buffer's pixels (empty: nothing), and then the picture
        let mut mark: Option<Mark> = None;
        let (drawn, coming) = later(|| -> Option<Result<Vec<Rectangle<i32, BufferCoords>>, String>> { Some(match (&window, &screen) {
            (Some((id, w)), screen) => {
                let k = screen.as_ref().map_or(1.0, |o| o.current_scale().fractional_scale());
                let psize: Size<i32, Physical> = (told.w, told.h).into();
                if s.tracker.as_ref().is_none_or(|t| t.1 != k) {
                    s.tracker = Some((OutputDamageTracker::new(psize, k, Transform::Normal), k));
                }
                let mut pointer = if s.cursor { screen.as_ref().and_then(|o| self.share_pointer(*id, w, o)) } else { None };
                let tracker = &mut s.tracker.as_mut().expect("made above").0;
                let mut boxes = Vec::new();
                let r = B::gles(self, &mut |renderer| {
                    let parts = window_parts(renderer, w, k, screen.as_ref(), pointer.take());
                    let (d, _) = tracker.damage_output(1, &parts).map_err(|e| format!("{e:?}"))?;
                    boxes = d.into_iter().flatten().map(|b| Rectangle::new((b.loc.x, b.loc.y).into(), (b.size.w, b.size.h).into())).collect();
                    if boxes.is_empty() && !late {
                        return Ok(());
                    }
                    let mut fresh = OutputDamageTracker::new(psize, k, Transform::Normal);
                    match onto.as_mut() {
                        Some(d) => draw_on(renderer, d, &parts, [0.0; 4].into(), &mut fresh).map(|m| mark = Some(m)),
                        None => read_back(renderer, told, &parts, [0.0; 4].into(), &mut fresh, &mut into),
                    }
                });
                r.map(|()| boxes)
            }
            (None, Some(o)) => {
                let k = o.current_scale().fractional_scale();
                let mut tracker = s.tracker.take().filter(|t| t.1 == k).map(|t| t.0).unwrap_or_else(|| OutputDamageTracker::from_output(o));
                let p = if s.cursor { pointer_shot(self, o) } else { None };
                let changed = B::capture_changed(self, o, p, &mut tracker).map(|c| changed_upright(told, c));
                s.tracker = Some((tracker, k));
                match changed {
                    Ok(c) if c.is_empty() && !late => Ok(c),
                    Ok(c) => {
                        let p = if s.cursor { pointer_shot(self, o) } else { None };
                        match onto.as_mut() {
                            Some(d) => B::capture_card(self, o, p, d).map(|m| {
                                mark = Some(m);
                                c
                            }),
                            None => B::capture(self, o, p, true, &mut into).map(|()| c),
                        }
                    }
                    Err(e) => Err(e),
                }
            }
            (None, None) => return None,
        }) });
        let Some(drawn) = drawn else { return s.stop() };
        let boxes = match drawn {
            Ok(b) => b,
            // (on the card it couldn't be: plain memory for this one from now on, told anew. The
            // frame fails as one whose buffer is of the wrong kind, and the app brings another)
            Err(e) if onto.is_some() => {
                tracing::warn!("share: couldn't draw {} on the card ({e}): plain memory from now on", self.share_label(&s.src));
                s.plain = true;
                s.on_card = false;
                if let Some(p) = s.pending.take() {
                    p.frame.failed(FailureReason::BufferConstraints);
                }
                let told = s.told;
                s.tell(told, None);
                return;
            }
            Err(e) => {
                tracing::warn!("share: couldn't draw {}: {e}", self.share_label(&s.src));
                s.tracker = None;
                if let Some(p) = s.pending.take() {
                    p.frame.failed(FailureReason::Unknown);
                }
                return;
            }
        };
        if let Some(m) = mark {
            s.on_card = true;
            s.drawing = Some((m, boxes));
            return;
        }
        if onto.is_some() {
            return; // (nothing new: it goes on waiting)
        }
        if let Some(c) = coming {
            s.coming = Some((c, boxes));
            return;
        }
        let Some(filled) = filled else { return }; // (nothing new: it goes on waiting)
        self.share_given(s, boxes, filled);
    }

    /// the picture is in its buffer (or isn't, and why): the app told
    fn share_given(&mut self, s: &mut Session, boxes: Vec<Rectangle<i32, BufferCoords>>, filled: Result<(), String>) {
        let told = s.told;
        let Some(p) = s.pending.take() else { return };
        match filled {
            Ok(()) => {
                p.frame.transform(Transform::Normal.into());
                // (its first frame, or the same picture again after a second: all of it)
                if !s.given || boxes.is_empty() {
                    p.frame.damage(0, 0, told.w, told.h);
                } else {
                    for b in &boxes {
                        p.frame.damage(b.loc.x, b.loc.y, b.size.w, b.size.h);
                    }
                }
                let t = Duration::from(self.clock.now());
                p.frame.presentation_time((t.as_secs() >> 32) as u32, t.as_secs() as u32, t.subsec_nanos());
                p.frame.ready();
                s.given = true;
                served(&self.share_label(&s.src));
            }
            Err(e) => {
                tracing::warn!("share: {}: {e}", self.share_label(&s.src));
                s.tracker = None;
                p.frame.failed(FailureReason::BufferConstraints);
            }
        }
    }

    /// what it's called in the log (no title: those are nobody's business there)
    fn share_label(&self, src: &Source) -> String {
        match src {
            Source::Screen(o) => o.name(),
            Source::Window(id) => format!("window {id}"),
            Source::Gone => "nothing".into(),
        }
    }

    /// every capture looked after; whether any still waits
    fn shares_look(&mut self) -> bool {
        let mut l = std::mem::take(&mut self.shares.sessions);
        for s in &mut l {
            self.share_look(s);
        }
        l.retain(|s| !s.over());
        let waits = l.iter().any(|s| s.waits());
        l.append(&mut self.shares.sessions);
        self.shares.sessions = l;
        waits
    }

    /// how often: soon again while a picture is on its way
    fn shares_every(&self) -> Duration {
        if self.shares.sessions.iter().any(|s| s.coming.is_some() || s.drawing.is_some()) { FETCH } else { LOOK }
    }

    /// looked at now, and again and again while one waits (no timer goes while none does)
    fn shares_go(&mut self) {
        if !self.shares_look() || self.shares.ticking {
            return;
        }
        self.shares.ticking = true;
        let on = self.handle.insert_source(Timer::from_duration(self.shares_every()), |_, _, state| {
            if state.shares_look() {
                // (nothing is given while it's locked: only looked at now and then)
                TimeoutAction::ToDuration(if state.is_locked() { Duration::from_millis(250) } else { state.shares_every() })
            } else {
                state.shares.ticking = false;
                TimeoutAction::Drop
            }
        });
        if on.is_err() {
            self.shares.ticking = false;
        }
    }

    /// the captures going on (ipc `shares`)
    pub fn ipc_shares(&self) -> serde_json::Value {
        serde_json::Value::Array(self.shares.sessions.iter().filter(|s| !s.stopped).map(|s| serde_json::json!({ "of": self.share_label(&s.src), "w": s.told.w, "h": s.told.h, "pointer": s.cursor, "on_card": s.on_card })).collect())
    }

    /// the card frames can be drawn on, when that's on and there is one (asked once)
    fn share_card(&mut self) -> Option<Card> {
        if !ON_CARD.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        if self.shares.card.is_none() {
            let mut c = None;
            let _ = B::gles(self, &mut |renderer| {
                c = card_of(renderer);
                Ok(())
            });
            match &c {
                Some(c) => tracing::info!("share: frames can be drawn on the graphics card ({} kinds)", c.kinds.len()),
                None => tracing::info!("share: frames in plain memory only (the card gives no kind to draw on)"),
            }
            self.shares.card = Some(c);
        }
        self.shares.card.clone().flatten()
    }

    /// `bedrock msg share-card on|off`. Off: one going on moves to plain memory at its next frame;
    /// on: new shares only (one told plain memory stays there)
    pub fn share_card_set(&mut self, on: bool) {
        ON_CARD.store(on, std::sync::atomic::Ordering::Relaxed);
    }
}

macro_rules! manager_global {
    ($t:ty) => {
        impl<B: Backend + 'static> GlobalDispatch<$t, ()> for AnvilState<B> {
            fn bind(_state: &mut Self, _dh: &DisplayHandle, _client: &Client, resource: New<$t>, _data: &(), data_init: &mut DataInit<'_, Self>) {
                data_init.init(resource, ());
            }
            fn can_view(client: Client, _data: &()) -> bool {
                not_sandboxed(&client)
            }
        }
    };
}
manager_global!(ExtOutputImageCaptureSourceManagerV1);
manager_global!(ExtForeignToplevelImageCaptureSourceManagerV1);
manager_global!(ExtImageCopyCaptureManagerV1);

impl<B: Backend + 'static> Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _res: &ExtOutputImageCaptureSourceManagerV1, request: out_src::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        if let out_src::Request::CreateSource { source, output } = request {
            data_init.init(source, Output::from_resource(&output).map_or(Source::Gone, Source::Screen));
        }
    }
}

impl<B: Backend + 'static> Dispatch<ExtForeignToplevelImageCaptureSourceManagerV1, ()> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _res: &ExtForeignToplevelImageCaptureSourceManagerV1, request: top_src::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        if let top_src::Request::CreateSource { source, toplevel_handle } = request {
            let id = ForeignToplevelHandle::from_resource(&toplevel_handle).and_then(|h| h.user_data().get::<WindowId>().map(|w| w.0));
            data_init.init(source, id.map_or(Source::Gone, Source::Window));
        }
    }
}

impl<B: Backend + 'static> Dispatch<ExtImageCaptureSourceV1, Source> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _res: &ExtImageCaptureSourceV1, _request: ext_image_capture_source_v1::Request, _data: &Source, _dh: &DisplayHandle, _data_init: &mut DataInit<'_, Self>) {}
}

impl<B: Backend + 'static> Dispatch<ExtImageCopyCaptureManagerV1, ()> for AnvilState<B> {
    fn request(state: &mut Self, _client: &Client, manager: &ExtImageCopyCaptureManagerV1, request: manager_v1::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        match request {
            manager_v1::Request::CreateSession { session, source, options } => {
                let res = data_init.init(session, ());
                let WEnum::Value(options) = options else {
                    manager.post_error(manager_v1::Error::InvalidOption, "unknown options");
                    return;
                };
                let now = Instant::now();
                state.shares.sessions.push(Session {
                    res,
                    src: source.data::<Source>().cloned().unwrap_or(Source::Gone),
                    cursor: options.contains(manager_v1::Options::PaintCursors),
                    told: Size::default(),
                    turning: None,
                    tracker: None,
                    given: false,
                    stopped: false,
                    ended: false,
                    frame: None,
                    pending: None,
                    coming: None,
                    drawing: None,
                    plain: false,
                    on_card: false,
                    looked: (0, now),
                    nudged: now,
                });
                state.shares_go();
            }
            // (the pointer's picture on its own: not given. Whoever asks is told so by a session
            // that's over at once, and has the pointer drawn into the frames instead)
            manager_v1::Request::CreatePointerCursorSession { session, .. } => {
                data_init.init(session, Mutex::new(false));
            }
            _ => {}
        }
    }
}

impl<B: Backend + 'static> Dispatch<ExtImageCopyCaptureCursorSessionV1, Mutex<bool>> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, res: &ExtImageCopyCaptureCursorSessionV1, request: cursor_v1::Request, had: &Mutex<bool>, _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        if let cursor_v1::Request::GetCaptureSession { session } = request {
            let s = data_init.init(session, ());
            if std::mem::replace(&mut *had.lock().unwrap_or_else(|e| e.into_inner()), true) {
                res.post_error(cursor_v1::Error::DuplicateSession, "asked for twice");
                return;
            }
            s.stopped();
        }
    }
}

/// a frame, from its making to its asking
pub struct FrameData {
    session: ObjectId,
    asked: Mutex<(Option<WlBuffer>, bool)>,
}

impl<B: Backend + 'static> Dispatch<ExtImageCopyCaptureSessionV1, ()> for AnvilState<B> {
    fn request(state: &mut Self, _client: &Client, res: &ExtImageCopyCaptureSessionV1, request: session_v1::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        match request {
            session_v1::Request::CreateFrame { frame } => {
                let f = data_init.init(frame, FrameData { session: res.id(), asked: Mutex::new((None, false)) });
                if let Some(s) = state.shares.sessions.iter_mut().find(|s| s.res == *res) {
                    if s.frame.as_ref().is_some_and(|f| f.is_alive()) {
                        res.post_error(session_v1::Error::DuplicateFrame, "the frame before is still there");
                        return;
                    }
                    s.frame = Some(f);
                }
            }
            session_v1::Request::Destroy => {
                if let Some(s) = state.shares.sessions.iter_mut().find(|s| s.res == *res) {
                    s.ended = true;
                }
                state.shares.sessions.retain(|s| !s.over());
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, _res: &ExtImageCopyCaptureSessionV1, _data: &()) {
        state.shares.sessions.retain(|s| !s.over());
    }
}

impl<B: Backend + 'static> Dispatch<ExtImageCopyCaptureFrameV1, FrameData> for AnvilState<B> {
    fn request(state: &mut Self, _client: &Client, frame: &ExtImageCopyCaptureFrameV1, request: frame_v1::Request, data: &FrameData, _dh: &DisplayHandle, _data_init: &mut DataInit<'_, Self>) {
        let mut asked = data.asked.lock().unwrap_or_else(|e| e.into_inner());
        let late = |f: &ExtImageCopyCaptureFrameV1| f.post_error(frame_v1::Error::AlreadyCaptured, "asked for already");
        match request {
            frame_v1::Request::AttachBuffer { buffer } => {
                if asked.1 {
                    return late(frame);
                }
                asked.0 = Some(buffer);
            }
            // (every frame is written whole, whatever the buffer had before)
            frame_v1::Request::DamageBuffer { x, y, width, height } => {
                if asked.1 {
                    return late(frame);
                }
                if x < 0 || y < 0 || width <= 0 || height <= 0 {
                    frame.post_error(frame_v1::Error::InvalidBufferDamage, "a box outside the buffer");
                }
            }
            frame_v1::Request::Capture => {
                if asked.1 {
                    return late(frame);
                }
                asked.1 = true;
                let Some(buffer) = asked.0.take() else {
                    frame.post_error(frame_v1::Error::NoBuffer, "no buffer");
                    return;
                };
                drop(asked);
                match state.shares.sessions.iter_mut().find(|s| s.res.id() == data.session && !s.stopped) {
                    Some(s) => {
                        s.pending = Some(Pending { frame: frame.clone(), buffer, since: Instant::now() });
                        state.shares_go();
                    }
                    None => frame.failed(FailureReason::Stopped),
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the card's kinds as an app is told them: the two the plain ones are, opaque first, each
    /// layout once; one the card has no layout for isn't offered, nor any other kind
    #[test]
    fn the_cards_kinds_are_the_plain_ones() {
        use smithay::backend::allocator::Fourcc;
        let (x, a, other) = (Fourcc::Xrgb8888 as u32, Fourcc::Argb8888 as u32, Fourcc::Nv12 as u32);
        let k = card_kinds([(a, 7), (x, 1), (other, 1), (x, 2), (x, 1)].into_iter());
        assert_eq!(k, vec![(x, vec![1, 2]), (a, vec![7])]);
        assert_eq!(card_kinds([(a, 7), (other, 1)].into_iter()), vec![(a, vec![7])]);
        assert!(card_kinds([(other, 1)].into_iter()).is_empty());
    }

    #[test]
    fn titles_are_one_line() {
        assert_eq!(one_line("a\nMonitor: DP-1 x"), "a Monitor: DP-1 x");
        assert_eq!(one_line("\u{202e}gnp.exe\u{2066}"), "gnp.exe");
        assert_eq!(one_line("  Übung – 日本 \t"), "Übung – 日本");
        assert_eq!(one_line(&"x".repeat(5000)).chars().count(), 200);
    }

    // (a turned screen is shared upright: its frames have the size it's seen in)
    #[test]
    fn a_turned_screen_is_shared_as_seen() {
        use smithay::output::{Mode, PhysicalProperties, Subpixel};
        let o = Output::new("T-1".into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: "t".into(), model: "t".into() });
        assert_eq!(seen_size(&o), None);
        for (t, want) in [(Transform::Normal, (2560, 1440)), (Transform::_180, (2560, 1440)), (Transform::_90, (1440, 2560)), (Transform::_270, (1440, 2560))] {
            o.change_current_state(Some(Mode { size: (2560, 1440).into(), refresh: 60000 }), Some(t), None, None);
            assert_eq!(seen_size(&o), Some(want.into()), "{t:?}");
        }
        let b = |x, y, w, h| Rectangle::<i32, Physical>::new((x, y).into(), (w, h).into());
        let got = changed_upright((1440, 2560).into(), vec![b(1400, 2500, 100, 100), b(1500, 0, 10, 10), b(5, 6, 7, 8)]);
        assert_eq!(got, vec![Rectangle::new((1400, 2500).into(), (40, 60).into()), Rectangle::new((5, 6).into(), (7, 8).into())]);
    }

    #[test]
    fn window_sizes_follow_the_scale() {
        assert_eq!(window_size((0, 40).into(), 1.0), None);
        assert_eq!(window_size((801, 601).into(), 1.0), Some((801, 601).into()));
        assert_eq!(window_size((801, 601).into(), 1.25), Some((1001, 751).into()));
        assert_eq!(window_size((1, 1).into(), 0.25), Some((1, 1).into()));
    }
}
