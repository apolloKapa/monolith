//! Screen capture (wlr-screencopy, as grim, Monolith's screenshot tool and its Alt+Tab previews
//! use): a screen, or part of it, drawn off the screen as it's shown and copied into the client's
//! shm buffer. Not for sandboxed clients; nothing while the screen is locked.

use std::sync::atomic::{AtomicBool, Ordering};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{damage::OutputDamageTracker, gles::{GlesRenderer, GlesTexture}, Bind, ExportMem, Offscreen},
    },
    desktop::Space,
    output::Output,
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
            zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
        },
        wayland_server::{
            protocol::{wl_buffer::WlBuffer, wl_shm},
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        },
    },
    utils::{Buffer as BufferCoords, Logical, Physical, Rectangle, Size},
    wayland::shm::{with_buffer_contents_mut, BufferAccessError},
};

use std::sync::Mutex;

use smithay::{
    backend::renderer::element::{memory::MemoryRenderBuffer, AsRenderElements},
    input::pointer::{CursorImageAttributes, CursorImageStatus},
    utils::{IsAlive, Point, Scale, Transform},
    wayland::compositor::with_states,
};

use crate::{
    drawing::PointerElement,
    render::CustomRenderElements,
    shell::WindowElement,
    state::{AnvilState, Backend, ClientState},
};

/// what a frame asked for: which screen, which part of it (in the buffer's pixels)
pub struct FrameData {
    output: Option<Output>,
    /// the pointer drawn in (the client's overlay_cursor: screen sharing asks for it)
    cursor: bool,
    rect: Rectangle<i32, BufferCoords>,
    used: AtomicBool,
}

pub fn init<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, ZwlrScreencopyManagerV1, _>(3, ());
}

/// Whether a manager is xdg-desktop-portal-wlr's. Its 0.7 (Debian 13's) ends a screen share as it
/// begins when no graphics card's format is said beside the plain one. Pictures are given in plain
/// memory here, so it's told of one no card has: it finds no way to make such a buffer, and takes
/// the plain one. (Newer ones ask in another way: share.rs)
pub struct Manager {
    portal: bool,
}

/// no card's format
const NO_CARDS: u32 = u32::from_le_bytes(*b"none");

/// whether a program's file or command is xdg-desktop-portal-wlr (or NixOS's wrapped one)
fn is_wlr_portal(name: &str) -> bool {
    name.rsplit('/').next().is_some_and(|n| n.trim_start_matches('.').starts_with("xdg-desktop-portal-wlr"))
}

fn from_wlr_portal(client: &Client, dh: &DisplayHandle) -> bool {
    let Some(pid) = client.get_credentials(dh).ok().and_then(|c| u32::try_from(c.pid).ok()) else { return false };
    crate::procinfo::exe(pid).is_some_and(|p| is_wlr_portal(&p.to_string_lossy()))
        || crate::procinfo::cmdline(pid).is_some_and(|l| is_wlr_portal(&String::from_utf8_lossy(l.split(|b| *b == 0).next().unwrap_or_default())))
}

impl<B: Backend + 'static> GlobalDispatch<ZwlrScreencopyManagerV1, ()> for AnvilState<B> {
    fn bind(
        _state: &mut Self,
        dh: &DisplayHandle,
        client: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, Manager { portal: from_wlr_portal(client, dh) });
    }

    fn can_view(client: Client, _data: &()) -> bool {
        client.get_data::<ClientState>().is_none_or(|c| c.security_context.is_none())
    }
}

/// the screen's buffer size and where a part of it (logical, from the screen's corner) lies in it
fn buffer_rect(output: &Output, region: Option<Rectangle<i32, Logical>>) -> Option<(Size<i32, BufferCoords>, Rectangle<i32, BufferCoords>)> {
    let mode = output.current_mode()?;
    let transform = output.current_transform();
    let scale = output.current_scale().fractional_scale();
    let full: Size<i32, BufferCoords> = (mode.size.w, mode.size.h).into();
    // (the screen's size as it's seen: turned for 90° and 270°)
    let seen: Size<i32, Physical> = transform.transform_size(mode.size);
    let rect = match region {
        None => return Some((full, Rectangle::from_size(full))),
        Some(r) => r.to_physical_precise_round(scale).intersection(Rectangle::from_size(seen))?,
    };
    Some((full, in_buffer(transform, seen, rect)))
}

/// a box of the screen as it's seen (`seen` its size), where it lies in the screen's buffer
fn in_buffer(transform: Transform, seen: Size<i32, Physical>, rect: Rectangle<i32, Physical>) -> Rectangle<i32, BufferCoords> {
    let r = transform.invert().transform_rect_in(rect, &seen);
    Rectangle::new((r.loc.x, r.loc.y).into(), (r.size.w, r.size.h).into())
}

/// what changed, as it's seen, in the pixels of the part asked for: a turned screen's were said as
/// they're seen, and the app took the wrong ones for new (#815)
pub(crate) fn changed_in(output: &Output, part: Rectangle<i32, BufferCoords>, changed: Vec<Rectangle<i32, Physical>>) -> Vec<Rectangle<i32, BufferCoords>> {
    let Some(mode) = output.current_mode() else { return Vec::new() };
    let transform = output.current_transform();
    let seen = transform.transform_size(mode.size);
    changed
        .into_iter()
        .filter_map(|c| in_buffer(transform, seen, c).intersection(part))
        .filter(|c| !c.is_empty())
        .map(|c| Rectangle::new(c.loc - part.loc, c.size))
        .collect()
}

impl<B: Backend + 'static> Dispatch<ZwlrScreencopyManagerV1, Manager> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        _manager: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        manager: &Manager,
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let (frame, output, region, cursor) = match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput { frame, output, overlay_cursor } => (frame, output, None, overlay_cursor != 0),
            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion { frame, output, x, y, width, height, overlay_cursor } => {
                (frame, output, Some(Rectangle::<i32, Logical>::new((x, y).into(), (width.max(0), height.max(0)).into())), overlay_cursor != 0)
            }
            zwlr_screencopy_manager_v1::Request::Destroy => return,
            _ => return,
        };
        let out = Output::from_resource(&output);
        let rect = out.as_ref().and_then(|o| buffer_rect(o, region));
        match (out, rect) {
            (Some(output), Some((_, rect))) if !state.is_locked() && !rect.is_empty() => {
                let frame = data_init.init(frame, FrameData { output: Some(output), cursor, rect, used: AtomicBool::new(false) });
                frame.buffer(wl_shm::Format::Xrgb8888, rect.size.w as u32, rect.size.h as u32, rect.size.w as u32 * 4);
                if frame.version() >= 3 {
                    if manager.portal { frame.linux_dmabuf(NO_CARDS, rect.size.w as u32, rect.size.h as u32); }
                    frame.buffer_done();
                }
            }
            _ => {
                let frame = data_init.init(
                    frame,
                    FrameData { output: None, cursor: false, rect: Rectangle::default(), used: AtomicBool::new(true) },
                );
                frame.failed();
            }
        }
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrScreencopyFrameV1, FrameData> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        frame: &ZwlrScreencopyFrameV1,
        request: zwlr_screencopy_frame_v1::Request,
        data: &FrameData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        let (buffer, damage) = match request {
            zwlr_screencopy_frame_v1::Request::Copy { buffer } => (buffer, false),
            zwlr_screencopy_frame_v1::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        if data.used.swap(true, Ordering::SeqCst) {
            frame.post_error(zwlr_screencopy_frame_v1::Error::AlreadyUsed, "the frame was copied already");
            return;
        }
        // (one asking for changes only: after its first, it waits till something on the screen
        // changes (looked at each 16 ms without drawing; a second at most), and is told what
        // changed. Each ask drew and read back the whole screen at once, idle or not (#187))
        if damage {
            if let Some(output) = data.output.as_ref() {
                let key = Key {
                    client: frame.client().map(|c| format!("{:?}", c.id())).unwrap_or_default(),
                    output: output.name(),
                    part: (data.rect.loc.x, data.rect.loc.y, data.rect.size.w, data.rect.size.h),
                    cursor: data.cursor,
                };
                let first = TRACKERS.with(|t| t.borrow().get(&key).is_none_or(|s| s.output != *output));
                if first {
                    let mut tr = OutputDamageTracker::from_output(output);
                    let p = if data.cursor { pointer_shot(state, output) } else { None };
                    let _ = B::capture_changed(state, output, p, &mut tr);
                    keep(key, output, tr);
                    serve(state, frame, &buffer, data, Some(Vec::new()));
                    return;
                }
                let (frame, buffer, start, out) = (frame.clone(), buffer.clone(), std::time::Instant::now(), output.clone());
                let mut look = move |state: &mut AnvilState<B>| -> bool {
                    if !frame.is_alive() { return true; }
                    let Some(data) = frame.data::<FrameData>() else { return true };
                    let p = if data.cursor { pointer_shot(state, &out) } else { None };
                    let mut tr = TRACKERS.with(|t| t.borrow_mut().remove(&key)).map(|s| s.tracker).unwrap_or_else(|| OutputDamageTracker::from_output(&out));
                    // (only what's in the part it asked for)
                    let changed = changed_in(&out, data.rect, B::capture_changed(state, &out, p, &mut tr).unwrap_or_default());
                    keep(key.clone(), &out, tr);
                    if changed.is_empty() && start.elapsed() < std::time::Duration::from_secs(1) { return false; }
                    serve(state, &frame, &buffer, data, Some(changed));
                    true
                };
                if look(state) { return; }
                let _ = state.handle.insert_source(smithay::reexports::calloop::timer::Timer::from_duration(std::time::Duration::from_millis(16)), move |_, _, state| {
                    if look(state) { smithay::reexports::calloop::timer::TimeoutAction::Drop } else { smithay::reexports::calloop::timer::TimeoutAction::ToDuration(std::time::Duration::from_millis(16)) }
                });
                return;
            }
        }
        serve(state, frame, &buffer, data, if damage { Some(Vec::new()) } else { None });
    }
}

thread_local! {
    /// each change-only capture's own view of its screen: what it saw last
    static TRACKERS: std::cell::RefCell<std::collections::HashMap<Key, Seen>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// whose view it is. Each part of a screen has its own: two parts of one screen shared one, and
/// what changed in the second was used up by the first's (#816)
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    client: String,
    output: String,
    part: (i32, i32, i32, i32),
    cursor: bool,
}

struct Seen {
    tracker: OutputDamageTracker,
    output: Output,
    used: std::time::Instant,
}

/// the views one app may have at once (one that asks for ever new parts keeps only the newest)
const VIEWS: usize = 16;

fn keep(key: Key, output: &Output, tracker: OutputDamageTracker) {
    TRACKERS.with(|t| {
        let mut t = t.borrow_mut();
        let client = key.client.clone();
        t.insert(key, Seen { tracker, output: output.clone(), used: std::time::Instant::now() });
        while t.keys().filter(|k| k.client == client).count() > VIEWS {
            let Some(old) = t.iter().filter(|(k, _)| k.client == client).min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break };
            t.remove(&old);
        }
    });
}

/// an app is gone, and its views with it: they stayed till Bedrock ended (#817)
pub fn client_gone(client: &smithay::reexports::wayland_server::backend::ClientId) {
    let client = format!("{client:?}");
    let _ = TRACKERS.try_with(|t| t.try_borrow_mut().map(|mut t| t.retain(|k, _| k.client != client)));
}

/// the screens there are now: the views of any other go
pub fn screens_now(outputs: &[Output]) {
    TRACKERS.with(|t| t.borrow_mut().retain(|_, s| outputs.contains(&s.output)));
}

/// what changed on `output` since `tracker` last looked (physical, whole-screen boxes): the screen
/// as it would be drawn, compared, not drawn
pub fn changed_gles(renderer: &mut GlesRenderer, space: &Space<WindowElement>, output: &Output, pointer: Option<PointerShot>, tracker: &mut OutputDamageTracker) -> Result<Vec<Rectangle<i32, Physical>>, String> {
    let over = pointer.map(|p| pointer_elements(renderer, output, p)).unwrap_or_default();
    let (elements, _) = crate::render::output_elements::<GlesRenderer>(output, space, over, renderer, false);
    let (d, _) = tracker.damage_output(1, &elements).map_err(|e| format!("{e:?}"))?;
    Ok(d.cloned().unwrap_or_default())
}

/// the frame drawn and copied into its buffer, and said ready (or failed)
fn serve<B: Backend + 'static>(state: &mut AnvilState<B>, frame: &ZwlrScreencopyFrameV1, buffer: &WlBuffer, data: &FrameData, damage: Option<Vec<Rectangle<i32, BufferCoords>>>) {
    {
        let Some(output) = data.output.as_ref() else {
            frame.failed();
            return;
        };
        if state.is_locked() {
            frame.failed();
            return;
        }
        let pointer = if data.cursor { pointer_shot(state, output) } else { None };
        // (the pixels go from where the graphics card's copy lies straight into the app's buffer)
        let mut filled: Option<Result<(), String>> = None;
        let rect = data.rect;
        let (drawn, coming) = later(|| {
            B::capture(state, output, pointer, false, &mut |pixels, size| {
                filled = Some(fill(buffer, pixels, size, rect));
                Ok(())
            })
        });
        if let (Ok(()), Some(c)) = (&drawn, coming) {
            let (frame, buffer) = (frame.clone(), buffer.clone());
            let on = state.handle.insert_source(smithay::reexports::calloop::timer::Timer::from_duration(FETCH), move |_, _, state| {
                use smithay::reexports::calloop::timer::TimeoutAction;
                if !frame.is_alive() { return TimeoutAction::Drop; }
                let Some(data) = frame.data::<FrameData>() else { return TimeoutAction::Drop };
                if state.is_locked() {
                    frame.failed();
                    return TimeoutAction::Drop;
                }
                let mut filled = Ok(());
                match fetch(state, &c, &mut |pixels, size| { filled = fill(&buffer, pixels, size, data.rect); Ok(()) }) {
                    None => TimeoutAction::ToDuration(FETCH),
                    Some(r) => {
                        given(state, &frame, data, damage.as_deref(), r.and(filled));
                        TimeoutAction::Drop
                    }
                }
            });
            if let Err(e) = on {
                tracing::warn!("screencopy: {e}");
            }
            return;
        }
        given(state, frame, data, damage.as_deref(), drawn.and_then(|()| filled.unwrap_or_else(|| Err("nothing drawn".into()))));
    }
}

/// the picture is in its buffer (or isn't, and why): the app told
fn given<B: Backend + 'static>(state: &mut AnvilState<B>, frame: &ZwlrScreencopyFrameV1, data: &FrameData, damage: Option<&[Rectangle<i32, BufferCoords>]>, done: Result<(), String>) {
    let Some(output) = data.output.as_ref() else { return };
    {
        match done {
            Ok(()) => {
                frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
                // (what changed, in the part asked for (its own pixels); unknown: all of it)
                if let Some(d) = damage {
                    for c in d {
                        frame.damage(c.loc.x as u32, c.loc.y as u32, c.size.w as u32, c.size.h as u32);
                    }
                    if d.is_empty() { frame.damage(0, 0, data.rect.size.w as u32, data.rect.size.h as u32); }
                }
                let t = std::time::Duration::from(state.clock.now());
                let secs = t.as_secs();
                frame.ready((secs >> 32) as u32, secs as u32, t.subsec_nanos());
                served(&output.name());
            }
            Err(e) => {
                tracing::warn!("screencopy: {}: {e}", output.name());
                frame.failed();
            }
        }
    }
}

/// the pointer as a capture draws it: its look and where it is on the screen (logical, from the
/// screen's corner)
pub struct PointerShot {
    status: CursorImageStatus,
    at: Point<f64, Logical>,
    /// the clock's time: an animated shape's frame as the screen shows it, not its first (#186)
    time: std::time::Duration,
}

impl PointerShot {
    /// the same pointer at another place (in a window shared on its own: from its corner)
    pub(crate) fn moved(mut self, at: Point<f64, Logical>) -> PointerShot {
        self.at = at;
        self
    }
}

/// the pointer for a capture of `output`: none when it's on another screen, hidden (a game's), or
/// the screen is locked
pub(crate) fn pointer_shot<B: Backend + 'static>(state: &AnvilState<B>, output: &Output) -> Option<PointerShot> {
    let geo = state.space.output_geometry(output)?;
    let at = state.pointer.current_location();
    if !geo.to_f64().contains(at) || matches!(state.cursor_status, CursorImageStatus::Hidden) || state.extras.pointer_away {
        return None;
    }
    Some(PointerShot { status: state.cursor_status.clone(), at: at - geo.loc.to_f64(), time: state.clock.now().into() })
}

thread_local! {
    /// the cursor theme, for captures (the backends keep their own for the screens)
    static THEME: std::cell::RefCell<Option<crate::cursor::Cursor>> = const { std::cell::RefCell::new(None) };
}

/// the pointer's picture as the screen shows it: the theme's shape (an app's cursor-shape, or
/// the arrow), or the app's own cursor surface; its tip at the pointer
thread_local! {
    static BUFS: std::cell::RefCell<Vec<(String, usize, i32, MemoryRenderBuffer)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn pointer_elements(renderer: &mut GlesRenderer, output: &Output, p: PointerShot) -> Vec<CustomRenderElements<GlesRenderer>> {
    let scale = Scale::from(output.current_scale().fractional_scale());
    let mut el = PointerElement::default();
    // (the tip's place as a fraction, rounded with the pointer's place as the screen's own pass
    // does: the picture taken has the pointer where the screen shows it (#947))
    let hotspot: Point<f64, Logical> = match &p.status {
        CursorImageStatus::Surface(surface) => {
            if !surface.alive() {
                return Vec::new();
            }
            with_states(surface, |s| s.data_map.get::<Mutex<CursorImageAttributes>>().and_then(|a| a.lock().ok().map(|a| a.hotspot))).unwrap_or_default().to_f64()
        }
        CursorImageStatus::Named(icon) => {
            // (the picture for the screen's scale (#422), made once per shape and frame: a new one
            // each capture was a change each time, and change-only captures never waited (#187))
            let cs = output.current_scale().integer_scale().max(1);
            let (buf, hot) = THEME.with(|t| {
                let mut t = t.borrow_mut();
                // (another pointer picked: its pictures, not the ones kept)
                if t.as_ref().is_some_and(|c| c.stale()) {
                    *t = None;
                    BUFS.with(|b| b.borrow_mut().clear());
                }
                let theme = t.get_or_insert_with(crate::cursor::Cursor::load);
                theme.want(*icon);
                // (as big as the screen draws it, when the theme hasn't the size for this scale (#948))
                let grow = theme.grow(icon.name(), cs as u32);
                let (i, img) = theme.frame_at(icon.name(), cs as u32, p.time);
                let hot = crate::cursor::hotspot(img, cs, grow);
                let name = icon.name().to_string();
                let buf = BUFS.with(|b| {
                    let mut b = b.borrow_mut();
                    if let Some(x) = b.iter().find(|x| x.0 == name && x.1 == i && x.2 == cs) { return x.3.clone(); }
                    let (pixels, width, height) = crate::cursor::sized(img, grow);
                    let m = MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, (width, height), cs, Transform::Normal, None);
                    b.push((name, i, cs, m.clone()));
                    m
                });
                (buf, hot)
            });
            el.set_buffer(buf);
            hot.into()
        }
        CursorImageStatus::Hidden => return Vec::new(),
    };
    el.set_status(p.status.clone());
    let at = (p.at - hotspot).to_physical(scale).to_i32_round();
    el.render_elements(renderer, at, scale, 1.0)
}

/// frames given, said in the log every 10 s while a capture goes on (a screen share that
/// showed one picture: whether Bedrock went on sending them, or what's after it stopped)
pub(crate) fn served(what: &str) {
    use std::sync::Mutex;
    use std::time::Instant;
    // (counted for each screen: two captures at once were said as one, of the last screen (#188))
    static SEEN: Mutex<Option<std::collections::HashMap<String, (Instant, u64)>>> = Mutex::new(None);
    let Ok(mut all) = SEEN.lock() else { return };
    let map = all.get_or_insert_with(Default::default);
    let fresh = !map.contains_key(what);
    let seen = map.entry(what.to_string()).or_insert((Instant::now(), 0));
    let now = Instant::now();
    match seen {
        // (a capture after a quiet minute and more: a new one, said as it starts)
        (since, n) if !fresh && now.duration_since(*since).as_secs() < 60 => {
            *n += 1;
            let secs = now.duration_since(*since).as_secs_f64();
            if secs >= 10.0 {
                let (all, most) = COST.with(|c| c.take());
                let each = all.map(|x| x / (*n).max(1) as f64);
                tracing::info!(
                    "screencopy: {} frames of {} in {:.0} s ({:.1} ms each: memory {:.1}, drawing {:.1}, asking {:.1}, waiting {:.1}, copying {:.1}; the longest part {:.1})",
                    *n, what, secs, each.iter().sum::<f64>(), each[0], each[1], each[2], each[3], each[4], most
                );
                *seen = (now, 0);
            }
        }
        _ => {
            tracing::info!("screencopy: capture of {} started", what);
            *seen = (now, 1);
        }
    }
}

/// a picture the graphics card was asked for and hasn't given yet. Waited for on the spot, Bedrock
/// stood still for as long as the card was busy, and with a game that is long: every click and
/// every frame of everything else waited with it, at each picture of a screen share
pub(crate) struct Coming {
    map: smithay::backend::renderer::gles::GlesMapping,
    size: Size<i32, BufferCoords>,
    mark: Mark,
}

/// A mark set in what the graphics card was told to do: passed once all before it is done. Looked
/// for from afar, never waited for on the spot
pub(crate) struct Mark {
    /// passed once the picture is there
    fence: usize,
    /// whose fence it is (`LIFE`)
    life: u32,
    since: std::time::Instant,
}

/// the longest it's looked for; waited for on the spot then
const COMING: std::time::Duration = std::time::Duration::from_millis(100);
/// how often it's looked for
pub(crate) const FETCH: std::time::Duration = std::time::Duration::from_millis(1);

thread_local! {
    static LATER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static KEPT: std::cell::RefCell<Option<Coming>> = const { std::cell::RefCell::new(None) };
    /// fences of pictures given or given up, to be let go of with the renderer at hand
    static DONE: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    /// which renderer it is by now: one more each time it was made anew (`forget`)
    static LIFE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// what captures kept is let go: it was made with a renderer that's gone (lostcard.rs). A picture
/// still on its way never comes
pub(crate) fn forget() {
    LIFE.with(|l| l.set(l.get().wrapping_add(1)));
    KEPT.with(|k| k.borrow_mut().take());
    DONE.with(|d| d.borrow_mut().clear());
    SHEETS.with(|s| s.borrow_mut().clear());
}

impl Coming {
    fn new(renderer: &mut GlesRenderer, map: smithay::backend::renderer::gles::GlesMapping, size: Size<i32, BufferCoords>) -> Option<Coming> {
        Some(Coming { map, size, mark: Mark::new(renderer)? })
    }

    /// there now (or given up waiting for from afar)?
    fn there(&self, renderer: &mut GlesRenderer) -> bool {
        self.mark.there(renderer)
    }
}

impl Mark {
    pub(crate) fn new(renderer: &mut GlesRenderer) -> Option<Mark> {
        use smithay::backend::renderer::gles::ffi;
        let old = DONE.with(|d| std::mem::take(&mut *d.borrow_mut()));
        let fence = renderer
            .with_context(|gl| unsafe {
                for f in old {
                    gl.DeleteSync(f as *const _);
                }
                let f = gl.FenceSync(ffi::SYNC_GPU_COMMANDS_COMPLETE, 0);
                gl.Flush();
                f as usize
            })
            .ok()
            .filter(|f| *f != 0)?;
        Some(Mark { fence, life: LIFE.with(|l| l.get()), since: std::time::Instant::now() })
    }

    /// passed by now (or given up waiting for from afar)? One of a renderer that's gone never is: said passed
    pub(crate) fn there(&self, renderer: &mut GlesRenderer) -> bool {
        if self.life != LIFE.with(|l| l.get()) {
            return true;
        }
        use smithay::backend::renderer::gles::ffi;
        self.since.elapsed() >= COMING
            || renderer.with_context(|gl| unsafe { gl.ClientWaitSync(self.fence as *const _, 0, 0) } != ffi::TIMEOUT_EXPIRED).unwrap_or(true)
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        // (an earlier renderer's went with it)
        if LIFE.try_with(|l| l.get()) == Ok(self.life) {
            let _ = DONE.try_with(|d| d.borrow_mut().push(self.fence));
        }
    }
}

/// `draw` run with its picture only asked for: what's coming, if it is
pub(crate) fn later<T>(draw: impl FnOnce() -> T) -> (T, Option<Coming>) {
    // (put back when `draw` panics too: that's caught further up, and with this left on every later
    // picture of the screen taken another way came back empty)
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            LATER.with(|l| l.set(false));
        }
    }
    LATER.with(|l| l.set(true));
    let back = Back;
    let r = draw();
    drop(back);
    (r, KEPT.with(|k| k.borrow_mut().take()))
}

/// what was coming handed to `into`, if it's there; None: not yet, look again
pub(crate) fn fetch<B: Backend + 'static>(state: &mut AnvilState<B>, c: &Coming, into: &mut dyn FnMut(&[u8], Size<i32, BufferCoords>) -> Result<(), String>) -> Option<Result<(), String>> {
    if c.mark.life != LIFE.with(|l| l.get()) {
        return Some(Err("the graphics card was set up anew meanwhile".into()));
    }
    let mut there = false;
    let r = B::gles(state, &mut |renderer| {
        there = c.there(renderer);
        if !there {
            return Ok(());
        }
        let mut cost = Cost::start();
        let b = renderer.map_texture(&c.map).map_err(|e| e.to_string())?;
        cost.part(3);
        let r = into(b, c.size);
        cost.part(4);
        r
    });
    (there || r.is_err()).then_some(r)
}

/// how long a picture's parts take, in ms: its memory, drawing it, asking for it back, waiting for
/// it, copying it to the app. Said in the log with the frames given: all of it is time Bedrock does
/// nothing else in
struct Cost(std::time::Instant);

thread_local! {
    static COST: std::cell::Cell<([f64; 5], f64)> = const { std::cell::Cell::new(([0.0; 5], 0.0)) };
}

impl Cost {
    fn start() -> Cost {
        Cost(std::time::Instant::now())
    }

    fn part(&mut self, i: usize) {
        let ms = self.0.elapsed().as_secs_f64() * 1000.0;
        self.0 = std::time::Instant::now();
        COST.with(|c| {
            let (mut all, mut most) = c.get();
            all[i] += ms;
            most = f64::max(most, ms);
            c.set((all, most));
        });
    }
}

/// the part asked for, from the drawn screen (BGRA rows, as XRGB8888 is in memory) into the
/// client's buffer
pub(crate) fn fill(buffer: &WlBuffer, pixels: &[u8], size: Size<i32, BufferCoords>, rect: Rectangle<i32, BufferCoords>) -> Result<(), String> {
    let r = with_buffer_contents_mut(buffer, |ptr, len, d| {
        if d.width != rect.size.w || d.height != rect.size.h || d.stride < rect.size.w * 4 {
            return Err(format!("buffer {}x{} (stride {}), wanted {}x{}", d.width, d.height, d.stride, rect.size.w, rect.size.h));
        }
        if !matches!(d.format, wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888) {
            return Err(format!("buffer format {:?}", d.format));
        }
        // (the screen turned or its mode changed since this buffer was asked for: the part wanted isn't
        // all in the picture. Copied anyway, it ended the session)
        let inside = Rectangle::from_size(size).contains_rect(rect) && pixels.len() >= size.w as usize * size.h as usize * 4;
        if !inside {
            return Err(format!("{}x{} at {},{} isn't in a picture of {}x{}", rect.size.w, rect.size.h, rect.loc.x, rect.loc.y, size.w, size.h));
        }
        let need = d.offset as usize + d.stride as usize * (d.height as usize - 1) + d.width as usize * 4;
        if need > len {
            return Err("buffer smaller than it says".into());
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(ptr.add(d.offset as usize), len - d.offset as usize) };
        let src_stride = size.w as usize * 4;
        for y in 0..rect.size.h as usize {
            let sy = rect.loc.y as usize + y;
            let s = &pixels[sy * src_stride + rect.loc.x as usize * 4..][..rect.size.w as usize * 4];
            dst[y * d.stride as usize..][..rect.size.w as usize * 4].copy_from_slice(s);
        }
        Ok(())
    });
    match r {
        Ok(x) => x,
        Err(BufferAccessError::NotManaged) => Err("not an shm buffer".into()),
        Err(e) => Err(format!("{e:?}")),
    }
}

/// a screen drawn as it's shown, its pixels (B, G, R, X in memory) and size handed to `into`.
/// `upright`: a turned screen as it's seen; else as its panel has it (turned)
pub fn capture_gles(
    renderer: &mut GlesRenderer,
    space: &Space<WindowElement>,
    output: &Output,
    pointer: Option<PointerShot>,
    upright: bool,
    into: &mut dyn FnMut(&[u8], Size<i32, BufferCoords>) -> Result<(), String>,
) -> Result<(), String> {
    let mode = output.current_mode().ok_or("no mode")?;
    let seen = seen_size(output).ok_or("no mode")?;
    let size: Size<i32, BufferCoords> = if upright { (seen.w, seen.h).into() } else { (mode.size.w, mode.size.h).into() };
    let over = pointer.map(|p| pointer_elements(renderer, output, p)).unwrap_or_default();
    let (elements, clear) = crate::render::output_elements::<GlesRenderer>(output, space, over, renderer, false);
    let mut tracker = if upright { OutputDamageTracker::new(seen, output.current_scale().fractional_scale(), Transform::Normal) } else { OutputDamageTracker::from_output(output) };
    read_back(renderer, size, &elements, clear, &mut tracker, into)
}

/// a screen's size in pixels as it's seen: across and down changed round for 90° and 270°
pub(crate) fn seen_size(output: &Output) -> Option<Size<i32, Physical>> {
    output.current_mode().map(|m| output.current_transform().transform_size(m.size))
}

thread_local! {
    /// what captures are drawn on, kept from one frame to the next: which renderer's, its size, when last drawn on
    static SHEETS: std::cell::RefCell<Vec<(smithay::backend::renderer::ContextId<GlesTexture>, Size<i32, BufferCoords>, GlesTexture, std::time::Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// how long a sheet nobody draws on is kept
const SHEET_KEPT: std::time::Duration = std::time::Duration::from_secs(2);

/// The picture a capture is drawn on. One was made on the card for every frame and let go after
/// it: 15 MB for a 1440p screen, fifty times a second while a screen is shared. A driver that
/// keeps what's let go in a pool of its own (NVIDIA's) grew with every frame until the card had
/// no memory left: "Lost track of cursor device: Cannot allocate memory", and the session ended
/// (a user's log, 29 December 2026). The same one is drawn on again now (all of it, every time:
/// `render_output` at age 0), and let go two seconds after the last frame (`sheets_rest`)
fn sheet(renderer: &mut GlesRenderer, size: Size<i32, BufferCoords>) -> Result<GlesTexture, String> {
    use smithay::backend::renderer::Renderer;
    let ctx = renderer.context_id();
    let now = std::time::Instant::now();
    if let Some(t) = SHEETS.with(|s| s.borrow_mut().iter_mut().find(|e| e.0 == ctx && e.1 == size).map(|e| { e.3 = now; e.2.clone() })) { return Ok(t); }
    let tex: GlesTexture = Offscreen::<GlesTexture>::create_buffer(renderer, Fourcc::Abgr8888, size).map_err(|e| e.to_string())?;
    SHEETS.with(|s| {
        let mut s = s.borrow_mut();
        // (a few at most: a screen or two shared, a window's picture)
        if s.len() >= 4 { s.remove(0); }
        s.push((ctx, size, tex.clone(), now));
    });
    Ok(tex)
}

/// the sheets no capture drew on for two seconds are let go (the card's memory: 15 MB each for a
/// 1440p screen). From the loop's rest; how many went
pub fn sheets_rest() -> usize { sheets_rest_at(std::time::Instant::now()) }
fn sheets_rest_at(now: std::time::Instant) -> usize {
    SHEETS.with(|s| { let mut s = s.borrow_mut(); let n = s.len(); s.retain(|e| now.saturating_duration_since(e.3) < SHEET_KEPT); n - s.len() })
}

/// `elements` drawn off the screen, `size` big, and the pixels (B, G, R, X in memory) handed to `into`
pub(crate) fn read_back<E: smithay::backend::renderer::element::RenderElement<GlesRenderer>>(
    renderer: &mut GlesRenderer,
    size: Size<i32, BufferCoords>,
    elements: &[E],
    clear: smithay::backend::renderer::Color32F,
    tracker: &mut OutputDamageTracker,
    into: &mut dyn FnMut(&[u8], Size<i32, BufferCoords>) -> Result<(), String>,
) -> Result<(), String> {
    let mut cost = Cost::start();
    let mut tex: GlesTexture = sheet(renderer, size)?;
    let mut fb = renderer.bind(&mut tex).map_err(|e| e.to_string())?;
    cost.part(0);
    tracker.render_output(renderer, &mut fb, 0, elements, clear).map_err(|e| format!("{e:?}"))?;
    cost.part(1);
    // (read back as the client's buffer has it (B, G, R, X in memory): its rows copied as they
    // are. The pixels were turned round one by one before, a quarter of a core and more for a
    // 1440p screen share at 60 frames a second. A driver that can't read that order: as before)
    // (and handed on where they lie: a copy of the whole screen was made here first, 15 MB for each
    // frame of a 1440p screen share)
    if let Ok(map) = renderer.copy_framebuffer(&fb, Rectangle::from_size(size), Fourcc::Argb8888) {
        cost.part(2);
        if LATER.with(|l| l.get()) {
            // (fetched when it's there: `fetch`. Not waited for even a millisecond here: asked to wait
            // for one, the driver stood still for up to nine with the card busy)
            let Some(c) = Coming::new(renderer, map, size) else { return Err("couldn't mark when the picture is there".into()) };
            KEPT.with(|k| *k.borrow_mut() = Some(c));
            return Ok(());
        }
        if let Ok(b) = renderer.map_texture(&map) {
            cost.part(3);
            let r = into(b, size);
            cost.part(4);
            return r;
        }
    }
    let map = renderer.copy_framebuffer(&fb, Rectangle::from_size(size), Fourcc::Abgr8888).map_err(|e| e.to_string())?;
    let mut bytes = renderer.map_texture(&map).map_err(|e| e.to_string())?.to_vec();
    for p in bytes.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    into(&bytes, size)
}

/// `elements` drawn straight onto an app's own picture on the graphics card (a dmabuf), `size` big:
/// nothing is read back and nothing copied, as it is for plain memory, where each frame of a shared
/// screen goes from the card into main memory and then into the app's. The mark is passed once the
/// card has drawn it: the app is told only then, or it would read half a picture
pub(crate) fn draw_on<E: smithay::backend::renderer::element::RenderElement<GlesRenderer>>(
    renderer: &mut GlesRenderer,
    onto: &mut smithay::backend::allocator::dmabuf::Dmabuf,
    elements: &[E],
    clear: smithay::backend::renderer::Color32F,
    tracker: &mut OutputDamageTracker,
) -> Result<Mark, String> {
    let mut cost = Cost::start();
    {
        let mut fb = renderer.bind(onto).map_err(|e| e.to_string())?;
        cost.part(0);
        tracker.render_output(renderer, &mut fb, 0, elements, clear).map_err(|e| format!("{e:?}"))?;
    }
    let mark = Mark::new(renderer).ok_or("couldn't mark when the picture is there")?;
    cost.part(1);
    Ok(mark)
}

/// a screen drawn as it's seen (upright) straight onto an app's picture on the graphics card
pub fn capture_card_gles(
    renderer: &mut GlesRenderer,
    space: &Space<WindowElement>,
    output: &Output,
    pointer: Option<PointerShot>,
    onto: &mut smithay::backend::allocator::dmabuf::Dmabuf,
) -> Result<Mark, String> {
    let seen = seen_size(output).ok_or("no mode")?;
    let over = pointer.map(|p| pointer_elements(renderer, output, p)).unwrap_or_default();
    let (elements, clear) = crate::render::output_elements::<GlesRenderer>(output, space, over, renderer, false);
    let mut tracker = OutputDamageTracker::new(seen, output.current_scale().fractional_scale(), Transform::Normal);
    draw_on(renderer, onto, &elements, clear, &mut tracker)
}

/// one window drawn alone, off the screen, at most `max` pixels across and down (Monolith's
/// Alt+Tab previews: `bedrock` IPC window-shot). Its own picture, without Bedrock's border, title
/// bar or rounding; its RGBA pixels and size
pub fn capture_window_gles(renderer: &mut GlesRenderer, w: &WindowElement, max: (i32, i32)) -> Result<(Vec<u8>, Size<i32, BufferCoords>), String> {
    use smithay::backend::renderer::element::{surface::WaylandSurfaceRenderElement, AsRenderElements};
    use smithay::desktop::space::SpaceElement;
    use smithay::utils::{Point, Scale, Transform};
    let geo = SpaceElement::geometry(&w.0);
    if geo.size.w <= 0 || geo.size.h <= 0 {
        return Err("window not drawn yet".into());
    }
    // (made to fit, never bigger than the window itself)
    // (within the limit asked for, however small: a floor of 5 % made a 64×64 one 96×54 (#560))
    let k = (max.0 as f64 / geo.size.w as f64).min(max.1 as f64 / geo.size.h as f64).clamp(1e-4, 1.0);
    let scale = Scale::from(k);
    let size: Size<i32, Physical> = (
        ((geo.size.w as f64 * k).round() as i32).clamp(1, max.0.max(1)),
        ((geo.size.h as f64 * k).round() as i32).clamp(1, max.1.max(1)),
    )
        .into();
    // (the window's own box at the corner: what's round it (a GTK shadow) left out)
    let at: Point<i32, Physical> = Point::<i32, Logical>::from((-geo.loc.x, -geo.loc.y)).to_physical_precise_round(scale);
    let elements: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = AsRenderElements::<GlesRenderer>::render_elements(&w.0, renderer, at, scale, 1.0);
    let bsize: Size<i32, BufferCoords> = (size.w, size.h).into();
    let mut tex: GlesTexture = Offscreen::<GlesTexture>::create_buffer(renderer, Fourcc::Abgr8888, bsize).map_err(|e| e.to_string())?;
    let mut fb = renderer.bind(&mut tex).map_err(|e| e.to_string())?;
    // (the elements take their size from the scale they're drawn at: the picture's, not 1)
    let mut tracker = OutputDamageTracker::new(size, k, Transform::Normal);
    tracker.render_output(renderer, &mut fb, 0, &elements, [0.0, 0.0, 0.0, 0.0]).map_err(|e| format!("{e:?}"))?;
    let map = renderer.copy_framebuffer(&fb, Rectangle::from_size(bsize), Fourcc::Abgr8888).map_err(|e| e.to_string())?;
    let bytes = renderer.map_texture(&map).map_err(|e| e.to_string())?.to_vec();
    Ok((bytes, bsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// what changed is told in the buffer's own pixels, whichever way the screen is turned (#815)
    #[test]
    fn changes_on_a_turned_screen() {
        use smithay::output::{Mode, PhysicalProperties, Subpixel};
        let o = Output::new("T".into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: "t".into(), model: "t".into() });
        for t in [Transform::Normal, Transform::_90, Transform::_180, Transform::_270, Transform::Flipped, Transform::Flipped90, Transform::Flipped180, Transform::Flipped270] {
            o.change_current_state(Some(Mode { size: (200, 100).into(), refresh: 60_000 }), Some(t), None, None);
            let seen = t.transform_size(Size::<i32, Physical>::from((200, 100)));
            // (a part asked for and the same box changed: all of the part, from its own corner)
            let r = Rectangle::<i32, Logical>::new((10, 20).into(), (30, 40).into());
            let (_, part) = buffer_rect(&o, Some(r)).unwrap();
            let c = Rectangle::<i32, Physical>::new((10, 20).into(), (30, 40).into());
            assert_eq!(changed_in(&o, part, vec![c]), [Rectangle::from_size(part.size)], "{t:?}");
            // (beside it: nothing. All of the screen: all of it)
            assert!(changed_in(&o, part, vec![Rectangle::new((40, 20).into(), (10, 40).into())]).is_empty(), "{t:?}");
            let (full, all) = buffer_rect(&o, None).unwrap();
            assert_eq!(changed_in(&o, all, vec![Rectangle::from_size(seen)]), [Rectangle::from_size(full)], "{t:?}");
        }
    }

    /// the portal that's told of a card's format too, by its file or command; the format is one no
    /// card has
    #[test]
    fn the_portal_is_known() {
        for n in ["/usr/libexec/xdg-desktop-portal-wlr", "xdg-desktop-portal-wlr", "/nix/store/x/libexec/.xdg-desktop-portal-wlr-wrapped"] {
            assert!(is_wlr_portal(n), "{n}");
        }
        for n in ["/usr/libexec/xdg-desktop-portal", "/usr/bin/wf-recorder", "/home/me/xdg-desktop-portal-wlr/grim", ""] {
            assert!(!is_wlr_portal(n), "{n}");
        }
        assert!(NO_CARDS != 0 && Fourcc::try_from(NO_CARDS).is_err());
    }

    /// each part its own view; they go with the app, with the screen, and the oldest when there
    /// are too many (#816, #817)
    #[test]
    fn views_come_and_go() {
        use smithay::output::{PhysicalProperties, Subpixel};
        let screen = |n: &str| Output::new(n.into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: "t".into(), model: "t".into() });
        let (a, b) = (screen("A"), screen("B"));
        let add = |c: &str, o: &Output, x: i32| keep(Key { client: c.into(), output: o.name(), part: (x, 0, 5, 5), cursor: false }, o, OutputDamageTracker::from_output(o));
        let count = |c: &str| TRACKERS.with(|t| t.borrow().keys().filter(|k| k.client == c).count());
        for x in 0..40 {
            add("one", &a, x);
        }
        add("two", &a, 0);
        add("two", &b, 0);
        assert_eq!((count("one"), count("two")), (VIEWS, 2));
        assert!(TRACKERS.with(|t| t.borrow().keys().any(|k| k.part.0 == 39)));
        // (the same name plugged in again is another screen)
        screens_now(&[b.clone(), screen("A")]);
        assert_eq!((count("one"), count("two")), (0, 1));
    }
}
