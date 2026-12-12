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

use crate::{
    shell::WindowElement,
    state::{AnvilState, Backend, ClientState},
};

/// what a frame asked for: which screen, which part of it (in the buffer's pixels)
pub struct FrameData {
    output: Option<Output>,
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
        let (frame, output, region) = match request {
            zwlr_screencopy_manager_v1::Request::CaptureOutput { frame, output, .. } => (frame, output, None),
            zwlr_screencopy_manager_v1::Request::CaptureOutputRegion { frame, output, x, y, width, height, .. } => {
                (frame, output, Some(Rectangle::<i32, Logical>::new((x, y).into(), (width, height).into())))
            }
            zwlr_screencopy_manager_v1::Request::Destroy => return,
            _ => return,
        };
        let out = Output::from_resource(&output);
        let rect = out.as_ref().and_then(|o| buffer_rect(o, region));
        match (out, rect) {
            (Some(output), Some((_, rect))) if !state.is_locked() && !rect.is_empty() => {
                let frame = data_init.init(frame, FrameData { output: Some(output), rect, used: AtomicBool::new(false) });
                frame.buffer(wl_shm::Format::Xrgb8888, rect.size.w as u32, rect.size.h as u32, rect.size.w as u32 * 4);
                if frame.version() >= 3 {
                    frame.buffer_done();
                }
            }
            _ => {
                let frame = data_init.init(
                    frame,
                    FrameData { output: None, rect: Rectangle::default(), used: AtomicBool::new(true) },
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
        match B::capture(state, output) {
            Ok((pixels, size)) => match fill(&buffer, &pixels, size, data.rect) {
                Ok(()) => {
                    frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
                    if damage {
                        frame.damage(0, 0, data.rect.size.w as u32, data.rect.size.h as u32);
                    }
                    let t = std::time::Duration::from(state.clock.now());
                    let secs = t.as_secs();
                    frame.ready((secs >> 32) as u32, secs as u32, t.subsec_nanos());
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

/// the part asked for, from the drawn screen (RGBA rows) into the client's buffer (XRGB)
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
            let o = &mut dst[y * d.stride as usize..][..rect.size.w as usize * 4];
            for (a, b) in s.chunks_exact(4).zip(o.chunks_exact_mut(4)) {
                // (RGBA → BGRA in memory: XRGB8888)
                b[0] = a[2];
                b[1] = a[1];
                b[2] = a[0];
                b[3] = 0xff;
            }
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
pub fn capture_gles(renderer: &mut GlesRenderer, space: &Space<WindowElement>, output: &Output) -> Result<(Vec<u8>, Size<i32, BufferCoords>), String> {
    let mode = output.current_mode().ok_or("no mode")?;
    let size: Size<i32, BufferCoords> = (mode.size.w, mode.size.h).into();
    let (elements, clear) = crate::render::output_elements::<GlesRenderer>(output, space, std::iter::empty(), renderer, false);
    let mut tex: GlesTexture = Offscreen::<GlesTexture>::create_buffer(renderer, Fourcc::Abgr8888, size).map_err(|e| e.to_string())?;
    let mut fb = renderer.bind(&mut tex).map_err(|e| e.to_string())?;
    let mut tracker = OutputDamageTracker::from_output(output);
    tracker.render_output(renderer, &mut fb, 0, &elements, clear).map_err(|e| format!("{e:?}"))?;
    let map = renderer.copy_framebuffer(&fb, Rectangle::from_size(size), Fourcc::Abgr8888).map_err(|e| e.to_string())?;
    let bytes = renderer.map_texture(&map).map_err(|e| e.to_string())?.to_vec();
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
