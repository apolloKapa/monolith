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

impl<B: Backend + 'static> GlobalDispatch<ZwlrScreencopyManagerV1, ()> for AnvilState<B> {
    fn bind(
        _state: &mut Self,
        _dh: &DisplayHandle,
        _client: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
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
    let r = transform.invert().transform_rect_in(rect, &seen);
    Some((full, Rectangle::new((r.loc.x, r.loc.y).into(), (r.size.w, r.size.h).into())))
}

impl<B: Backend + 'static> Dispatch<ZwlrScreencopyManagerV1, ()> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        _manager: &ZwlrScreencopyManagerV1,
        request: zwlr_screencopy_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let (frame, output, region, cursor) = match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput { frame, output, overlay_cursor } => (frame, output, None, overlay_cursor != 0),
            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion { frame, output, x, y, width, height, overlay_cursor } => {
                (frame, output, Some(Rectangle::<i32, Logical>::new((x, y).into(), (width, height).into())), overlay_cursor != 0)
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
        let Some(output) = data.output.as_ref() else {
            frame.failed();
            return;
        };
        if state.is_locked() {
            frame.failed();
            return;
        }
        let pointer = if data.cursor { pointer_shot(state, output) } else { None };
        match B::capture(state, output, pointer) {
            Ok((pixels, size)) => match fill(&buffer, &pixels, size, data.rect) {
                Ok(()) => {
                    frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
                    if damage {
                        frame.damage(0, 0, data.rect.size.w as u32, data.rect.size.h as u32);
                    }
                    let t = std::time::Duration::from(state.clock.now());
                    let secs = t.as_secs();
                    frame.ready((secs >> 32) as u32, secs as u32, t.subsec_nanos());
                    served(output);
                }
                Err(e) => {
                    tracing::warn!("screencopy: {e}");
                    frame.failed();
                }
            },
            Err(e) => {
                tracing::warn!("screencopy: couldn't draw {}: {e}", output.name());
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
}

/// the pointer for a capture of `output`: none when it's on another screen, hidden (a game's), or
/// the screen is locked
fn pointer_shot<B: Backend + 'static>(state: &AnvilState<B>, output: &Output) -> Option<PointerShot> {
    let geo = state.space.output_geometry(output)?;
    let at = state.pointer.current_location();
    if !geo.to_f64().contains(at) || matches!(state.cursor_status, CursorImageStatus::Hidden) {
        return None;
    }
    Some(PointerShot { status: state.cursor_status.clone(), at: at - geo.loc.to_f64() })
}

thread_local! {
    /// the cursor theme, for captures (the backends keep their own for the screens)
    static THEME: std::cell::RefCell<Option<crate::cursor::Cursor>> = const { std::cell::RefCell::new(None) };
}

/// the pointer's picture as the screen shows it: the theme's shape (an app's cursor-shape, or
/// the arrow), or the app's own cursor surface; its tip at the pointer
fn pointer_elements(renderer: &mut GlesRenderer, output: &Output, p: PointerShot) -> Vec<CustomRenderElements<GlesRenderer>> {
    let scale = Scale::from(output.current_scale().fractional_scale());
    let mut el = PointerElement::default();
    let hotspot: Point<i32, Logical> = match &p.status {
        CursorImageStatus::Surface(surface) => {
            if !surface.alive() {
                return Vec::new();
            }
            with_states(surface, |s| s.data_map.get::<Mutex<CursorImageAttributes>>().and_then(|a| a.lock().ok().map(|a| a.hotspot))).unwrap_or_default()
        }
        CursorImageStatus::Named(icon) => {
            let Some((pixels, w, h, hot)) = THEME.with(|t| {
                let mut t = t.borrow_mut();
                let theme = t.get_or_insert_with(crate::cursor::Cursor::load);
                theme.want(*icon);
                let (_, img) = theme.frame_at(icon.name(), 1, std::time::Duration::ZERO);
                Some((img.pixels_rgba.clone(), img.width as i32, img.height as i32, (img.xhot as i32, img.yhot as i32)))
            }) else {
                return Vec::new();
            };
            el.set_buffer(MemoryRenderBuffer::from_slice(&pixels, Fourcc::Argb8888, (w, h), 1, Transform::Normal, None));
            hot.into()
        }
        CursorImageStatus::Hidden => return Vec::new(),
    };
    el.set_status(p.status.clone());
    let at = (p.at - hotspot.to_f64()).to_physical(scale).to_i32_round();
    el.render_elements(renderer, at, scale, 1.0)
}

/// frames given, said in the log every 10 s while a capture goes on (a screen share that
/// showed one picture: whether Bedrock went on sending them, or what's after it stopped)
fn served(output: &Output) {
    use std::sync::Mutex;
    use std::time::Instant;
    static SEEN: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let Ok(mut seen) = SEEN.lock() else { return };
    let now = Instant::now();
    match seen.as_mut() {
        // (a capture after a quiet minute and more: a new one, said as it starts)
        Some((since, n)) if now.duration_since(*since).as_secs() < 60 => {
            *n += 1;
            let secs = now.duration_since(*since).as_secs_f64();
            if secs >= 10.0 {
                tracing::info!("screencopy: {} frames of {} in {:.0} s", *n, output.name(), secs);
                *seen = Some((now, 0));
            }
        }
        _ => {
            tracing::info!("screencopy: capture of {} started", output.name());
            *seen = Some((now, 1));
        }
    }
}

/// the part asked for, from the drawn screen (BGRA rows, as XRGB8888 is in memory) into the
/// client's buffer
fn fill(buffer: &WlBuffer, pixels: &[u8], size: Size<i32, BufferCoords>, rect: Rectangle<i32, BufferCoords>) -> Result<(), String> {
    let r = with_buffer_contents_mut(buffer, |ptr, len, d| {
        if d.width != rect.size.w || d.height != rect.size.h || d.stride < rect.size.w * 4 {
            return Err(format!("buffer {}x{} (stride {}), wanted {}x{}", d.width, d.height, d.stride, rect.size.w, rect.size.h));
        }
        if !matches!(d.format, wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888) {
            return Err(format!("buffer format {:?}", d.format));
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

/// a screen drawn as it's shown (without the pointer), its RGBA pixels and size
pub fn capture_gles(renderer: &mut GlesRenderer, space: &Space<WindowElement>, output: &Output, pointer: Option<PointerShot>) -> Result<(Vec<u8>, Size<i32, BufferCoords>), String> {
    let mode = output.current_mode().ok_or("no mode")?;
    let size: Size<i32, BufferCoords> = (mode.size.w, mode.size.h).into();
    let over = pointer.map(|p| pointer_elements(renderer, output, p)).unwrap_or_default();
    let (elements, clear) = crate::render::output_elements::<GlesRenderer>(output, space, over, renderer, false);
    let mut tex: GlesTexture = Offscreen::<GlesTexture>::create_buffer(renderer, Fourcc::Abgr8888, size).map_err(|e| e.to_string())?;
    let mut fb = renderer.bind(&mut tex).map_err(|e| e.to_string())?;
    let mut tracker = OutputDamageTracker::from_output(output);
    tracker.render_output(renderer, &mut fb, 0, &elements, clear).map_err(|e| format!("{e:?}"))?;
    // (read back as the client's buffer has it (B, G, R, X in memory): its rows copied as they
    // are. The pixels were turned round one by one before, a quarter of a core and more for a
    // 1440p screen share at 60 frames a second. A driver that can't read that order: as before)
    if let Ok(map) = renderer.copy_framebuffer(&fb, Rectangle::from_size(size), Fourcc::Argb8888) {
        if let Ok(b) = renderer.map_texture(&map) {
            return Ok((b.to_vec(), size));
        }
    }
    let map = renderer.copy_framebuffer(&fb, Rectangle::from_size(size), Fourcc::Abgr8888).map_err(|e| e.to_string())?;
    let mut bytes = renderer.map_texture(&map).map_err(|e| e.to_string())?.to_vec();
    for p in bytes.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Ok((bytes, size))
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
    let k = (max.0 as f64 / geo.size.w as f64).min(max.1 as f64 / geo.size.h as f64).clamp(0.05, 1.0);
    let scale = Scale::from(k);
    let size: Size<i32, Physical> = (((geo.size.w as f64 * k).round() as i32).max(1), ((geo.size.h as f64 * k).round() as i32).max(1)).into();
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
