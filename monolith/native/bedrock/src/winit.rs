use std::{
    sync::{atomic::Ordering, Mutex},
    time::Duration,
};

#[cfg(feature = "egl")]
use smithay::backend::renderer::ImportEgl;
#[cfg(feature = "debug")]
use smithay::{
    backend::{allocator::Fourcc, renderer::ImportMem},
    reexports::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle},
};

use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        egl::EGLDevice,
        renderer::{
            damage::{Error as OutputDamageTrackerError, OutputDamageTracker},
            element::AsRenderElements,
            gles::GlesRenderer,
            ImportDma, ImportMemWl,
        },
        winit::{self, WinitEvent, WinitGraphicsBackend},
        SwapBuffersError,
    },
    delegate_dmabuf,
    input::{
        keyboard::LedState,
        pointer::{CursorImageAttributes, CursorImageStatus},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::EventLoop,
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
        wayland_server::{protocol::wl_surface, Display},
        winit::platform::pump_events::PumpStatus,
    },
    utils::{IsAlive, Scale, Transform},
    wayland::{
        compositor,
        dmabuf::{
            DmabufFeedback, DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
        },
        presentation::Refresh,
    },
};
use tracing::{error, info, warn};

use crate::state::{take_presentation_feedback, update_primary_scanout_output, AnvilState, Backend};
use crate::{drawing::*, render::*};

pub const OUTPUT_NAME: &str = "winit";

/// tests only (BEDROCK_TEST_SECOND_SCREEN): the second screen unplugged (1) or plugged in again
/// (2), as a monitor switched off and on (`msg test-unplug` / `msg test-plug`)
static PASSES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub static TEST_PLUG: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub struct WinitData {
    backend: WinitGraphicsBackend<GlesRenderer>,
    damage_tracker: OutputDamageTracker,
    dmabuf_state: (DmabufState, DmabufGlobal, Option<DmabufFeedback>),
    full_redraw: u8,
    #[cfg(feature = "debug")]
    pub fps: fps_ticker::Fps,
}

impl DmabufHandler for AnvilState<WinitData> {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.backend_data.dmabuf_state.0
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        if self
            .backend_data
            .backend
            .renderer()
            .import_dmabuf(&dmabuf, None)
            .is_ok()
        {
            let _ = notifier.successful::<AnvilState<WinitData>>();
        } else {
            notifier.failed();
        }
    }
}
delegate_dmabuf!(AnvilState<WinitData>);

/// what the test screen says it can in HDR (BEDROCK_TEST_HDR)
const TEST_CAPS: crate::hdr::Caps = crate::hdr::Caps { pq: true, bt2020: true, max: 603.666, avg: 276.782, min: 0.0001 };

impl Backend for WinitData {
    // (worked out from the host's pointer places, on_pointer_move_absolute_windowed)
    const HAS_RELATIVE_MOTION: bool = true;
    fn capture(
        state: &mut AnvilState<WinitData>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        upright: bool,
        into: &mut dyn FnMut(&[u8], smithay::utils::Size<i32, smithay::utils::Buffer>) -> Result<(), String>,
    ) -> Result<(), String> {
        crate::screencopy::capture_gles(state.backend_data.backend.renderer(), &state.space, output, pointer, upright, into)
    }
    /// (the nested window has no HDR. BEDROCK_TEST_HDR=1 says its screen can (the owner's main
    /// screen's numbers), and draws it through the last step when it's set to: what then shows in
    /// the window is what a real screen would be sent, to be measured)
    fn old_buffer(state: &mut AnvilState<WinitData>, dmabuf: &Dmabuf) -> bool {
        state.backend_data.backend.renderer().import_dmabuf(dmabuf, None).is_ok()
    }

    /// (the nested window has no HDR; see below)
    fn hdr_states(state: &AnvilState<WinitData>) -> Vec<(String, Option<crate::hdr::Caps>, bool)> {
        if std::env::var_os("BEDROCK_TEST_HDR").is_none() {
            return Vec::new();
        }
        state.space.outputs().map(|o| (o.name(), Some(TEST_CAPS), crate::hdr::on(&o.name()))).collect()
    }

    /// (the nested window has no variable refresh rate. BEDROCK_TEST_VRR=1 says its screens can,
    /// so the setting and Settings' row can be tried without real screens)
    fn vrr_states(state: &AnvilState<WinitData>) -> Vec<(String, bool, bool)> {
        if std::env::var_os("BEDROCK_TEST_VRR").is_none() {
            return Vec::new();
        }
        state.space.outputs().map(|o| (o.name(), true, false)).collect()
    }

    fn capture_card(
        state: &mut AnvilState<WinitData>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        onto: &mut smithay::backend::allocator::dmabuf::Dmabuf,
    ) -> Result<crate::screencopy::Mark, String> {
        crate::screencopy::capture_card_gles(state.backend_data.backend.renderer(), &state.space, output, pointer, onto)
    }
    fn capture_changed(
        state: &mut AnvilState<WinitData>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        tracker: &mut smithay::backend::renderer::damage::OutputDamageTracker,
    ) -> Result<Vec<smithay::utils::Rectangle<i32, smithay::utils::Physical>>, String> {
        crate::screencopy::changed_gles(state.backend_data.backend.renderer(), &state.space, output, pointer, tracker)
    }

    fn gles(state: &mut AnvilState<WinitData>, f: &mut dyn FnMut(&mut GlesRenderer) -> Result<(), String>) -> Result<(), String> {
        f(state.backend_data.backend.renderer())
    }

    fn capture_window(
        state: &mut AnvilState<WinitData>,
        w: &crate::shell::WindowElement,
        max: (i32, i32),
    ) -> Result<(Vec<u8>, smithay::utils::Size<i32, smithay::utils::Buffer>), String> {
        crate::screencopy::capture_window_gles(state.backend_data.backend.renderer(), w, max)
    }
    fn reconfigure(state: &mut AnvilState<WinitData>, name: &str, _old: &crate::config::OutputConf, new: &crate::config::OutputConf) -> Result<(), String> {
        // (test: a screen that can't be set to half its scale, after others were changed)
        if new.scale == Some(0.5) && std::env::var("BEDROCK_TEST_REFUSES").is_ok_and(|n| n == name) {
            return Err(format!("{name}: refused (test)"));
        }
        crate::outman::place_live(state, name, new)?;
        if std::env::var_os("BEDROCK_TEST_HDR").is_some() {
            let now = (new.hdr == Some(true)).then(|| (TEST_CAPS, crate::hdr::white(new.hdr_brightness, &TEST_CAPS)));
            if now != crate::hdr::shown(name) {
                crate::hdr::set(name, now);
                crate::colorman::changed();
                crate::redraw::dirty();
            }
        } else if new.hdr == Some(true) && _old.hdr != Some(true) {
            return Err(format!("{name}: this screen doesn't take HDR (or HDR is off in the screen's own menu)"));
        }
        Ok(())
    }
    fn seat_name(&self) -> String {
        String::from("winit")
    }
    fn reset_buffers(&mut self, _output: &Output) {
        self.full_redraw = 4;
    }
    fn early_import(&mut self, _surface: &wl_surface::WlSurface) {}
    fn update_led_state(&mut self, _led_state: LedState) {}
}

pub fn run_winit() {
    let mut event_loop = EventLoop::try_new().unwrap();
    let mut display = Display::new().unwrap();
    // (libwayland keeps 4 KB for an app that's busy and drops it when that fills: the shell
    // starting up, slow for a moment while a fast mouse moved over it, was cut off. 1 MB each)
    display.backend().handle().set_default_max_buffer_size(1 << 20);
    let mut display_handle = display.handle();

    #[cfg_attr(not(feature = "egl"), allow(unused_mut))]
    let (mut backend, mut winit) = match winit::init::<GlesRenderer>() {
        Ok(ret) => ret,
        Err(err) => {
            error!("Failed to initialize Winit backend: {}", err);
            return;
        }
    };
    let size = backend.window_size();

    let mode = Mode {
        size,
        refresh: 60_000,
    };
    let output = Output::new(
        OUTPUT_NAME.to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Smithay".into(),
            model: "Winit".into(),
        },
    );
    let _global = output.create_global::<AnvilState<WinitData>>(&display.handle());
    // (tests only: a second, unshown screen to the right, for moving windows between screens)
    let second = std::env::var("BEDROCK_TEST_SECOND_SCREEN").is_ok().then(|| {
        let o2 = Output::new("test-2".into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: "Test".into(), model: "Second".into() });
        let g = o2.create_global::<AnvilState<WinitData>>(&display.handle());
        { let (t2, at) = test_second_place(size.w); o2.change_current_state(Some(mode), Some(t2), None, Some(at.into())); }
        o2.set_preferred(mode);
        (o2, g)
    });
    let first_at: (i32, i32) = if second.is_some() && std::env::var("BEDROCK_TEST_SECOND_ABOVE").is_ok() { (0, size.h) } else { (0, 0) };
    output.change_current_state(Some(mode), Some(Transform::Flipped180), None, Some(first_at.into()));
    output.set_preferred(mode);

    #[cfg(feature = "debug")]
    #[allow(deprecated)]
    let fps_image =
        image::io::Reader::with_format(std::io::Cursor::new(FPS_NUMBERS_PNG), image::ImageFormat::Png)
            .decode()
            .unwrap();
    #[cfg(feature = "debug")]
    let fps_texture = backend
        .renderer()
        .import_memory(
            &fps_image.to_rgba8(),
            Fourcc::Abgr8888,
            (fps_image.width() as i32, fps_image.height() as i32).into(),
            false,
        )
        .expect("Unable to upload FPS texture");
    #[cfg(feature = "debug")]
    let mut fps_element = FpsElement::new(fps_texture);

    let render_node = EGLDevice::device_for_display(backend.renderer().egl_context().display())
        .and_then(|device| device.try_get_render_node());

    // (wl_drm for old apps: olddrm.rs)
    let old_card = match &render_node {
        Ok(Some(node)) => node.dev_path().map(|p| (p.to_string_lossy().into_owned(), crate::olddrm::formats(backend.renderer().dmabuf_formats().iter().copied()))),
        _ => None,
    };
    let dmabuf_default_feedback = match render_node {
        Ok(Some(node)) => {
            let dmabuf_formats = backend.renderer().dmabuf_formats();
            let dmabuf_default_feedback = DmabufFeedbackBuilder::new(node.dev_id(), dmabuf_formats)
                .build()
                .unwrap();
            Some(dmabuf_default_feedback)
        }
        Ok(None) => {
            warn!("failed to query render node, dmabuf will use v3");
            None
        }
        Err(err) => {
            warn!(?err, "failed to egl device for display, dmabuf will use v3");
            None
        }
    };

    // if we failed to build dmabuf feedback we fall back to dmabuf v3
    // Note: egl on Mesa requires either v4 or wl_drm (initialized with bind_wl_display)
    let dmabuf_state = if let Some(default_feedback) = dmabuf_default_feedback {
        let mut dmabuf_state = DmabufState::new();
        let dmabuf_global = dmabuf_state.create_global_with_default_feedback::<AnvilState<WinitData>>(
            &display.handle(),
            &default_feedback,
        );
        (dmabuf_state, dmabuf_global, Some(default_feedback))
    } else {
        let dmabuf_formats = backend.renderer().dmabuf_formats();
        let mut dmabuf_state = DmabufState::new();
        let dmabuf_global =
            dmabuf_state.create_global::<AnvilState<WinitData>>(&display.handle(), dmabuf_formats);
        (dmabuf_state, dmabuf_global, None)
    };

    #[cfg(feature = "egl")]
    if backend.renderer().bind_wl_display(&display.handle()).is_ok() {
        info!("EGL hardware-acceleration enabled");
    };

    let data = {
        let damage_tracker = OutputDamageTracker::from_output(&output);

        WinitData {
            backend,
            damage_tracker,
            dmabuf_state,
            full_redraw: 0,
            #[cfg(feature = "debug")]
            fps: fps_ticker::Fps::default(),
        }
    };
    let mut state = AnvilState::init(display, event_loop.handle(), data, true);
    if let Some((path, formats)) = old_card {
        crate::olddrm::init::<WinitData>(&state.display_handle, path, formats);
    }
    state
        .shm_state
        .update_formats(state.backend_data.backend.renderer().shm_formats());
    state.space.map_output(&output, first_at);
    if let Some((o2, _)) = &second {
        state.space.map_output(o2, test_second_place(size.w).1);
    }
    state.fixup_screens();
    state.place_pointer_on_main(false);

    #[cfg(feature = "xwayland")]
    state.start_xwayland();

    info!("Initialization completed, starting the main loop.");

    let mut pointer_element = PointerElement::default();

    let mut second = second;
    let mut second_at = std::time::Instant::now();
    // (resting as the real screens do, crate::redraw: drawn when something says it changed,
    // something moves, the scene isn't as it was, or every IDLE_POLL. The harness tests the wakes)
    let mut resting = false;
    let mut rest_at = std::time::Instant::now();
    let mut last_icon: Option<smithay::input::pointer::CursorIcon> = None;
    let mut scene = 0u64;
    let mut pass_log = std::time::Instant::now();
    while state.running.load(Ordering::SeqCst) {
        match TEST_PLUG.swap(0, Ordering::SeqCst) {
            1 => {
                if let Some((o2, g)) = second.take() {
                    crate::udev::close_layers(&o2);
                    state.space.unmap_output(&o2);
                    crate::state::retire_global(&state.display_handle, &state.handle, g);
                    info!("test: second screen unplugged");
                }
            }
            2 if second.is_none() => {
                let o2 = Output::new("test-2".into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: "Test".into(), model: "Second".into() });
                let g = o2.create_global::<AnvilState<WinitData>>(&state.display_handle);
                { let (t2, at) = test_second_place(size.w); o2.change_current_state(Some(mode), Some(t2), None, Some(at.into())); }
                o2.set_preferred(mode);
                state.space.map_output(&o2, test_second_place(size.w).1);
                second = Some((o2, g));
                state.fixup_screens();
                info!("test: second screen plugged in");
            }
            _ => {}
        }
        let status = winit.dispatch_new_events(|event| match event {
            WinitEvent::Resized { size, .. } => {
                // We only have one output
                let output = state.space.outputs().next().unwrap().clone();
                let above = state.space.outputs().nth(1).is_some() && std::env::var("BEDROCK_TEST_SECOND_ABOVE").is_ok();
                state.space.map_output(&output, (0, if above { size.h } else { 0 }));
                let mode = Mode {
                    size,
                    refresh: 60_000,
                };
                output.change_current_state(Some(mode), None, None, None);
                output.set_preferred(mode);
                // (its size is the host window's: the sizes it had before aren't ones it can be
                // set to, and were offered as if they were (#801))
                for m in output.modes() {
                    if m != mode {
                        output.delete_mode(m);
                    }
                }
                state.fixup_screens();
                // (display tools are told the new size (#800))
                state.outman_changed();
            }
            WinitEvent::Input(event) => {
                crate::redraw::dirty();
                state.process_input_event_windowed(event, OUTPUT_NAME)
            }
            // (the host window's Close: Bedrock quits, as its own quit does (#680))
            WinitEvent::CloseRequested => state.running.store(false, Ordering::SeqCst),
            // (the keys gone to another app: the ones held here let go (#681))
            WinitEvent::Focus(false) => {
                state.keys_let_go();
                crate::redraw::dirty();
            }
            _ => crate::redraw::dirty(),
        });

        if let PumpStatus::Exit(_) = status {
            state.running.store(false, Ordering::SeqCst);
            break;
        }

        // drawing logic
        // (tests only, BEDROCK_TEST_DARK: nothing drawn while the screens are off, as on real ones)
        let dark = state.wm.screens_off && std::env::var_os("BEDROCK_TEST_DARK").is_some();
        if !dark && (!resting || rest_at.elapsed() >= crate::redraw::IDLE_POLL) {
            let looked = resting;
            let moving = state.wm.animating() || state.commits_held(&output);
            let pass_start = std::time::Instant::now();
            let now = state.clock.now();
            let frame_target = now
                + output
                    .current_mode()
                    .map(|mode| Duration::from_secs_f64(1_000f64 / mode.refresh as f64))
                    .unwrap_or_default();
            state.pre_repaint(&output, frame_target);

            let backend = &mut state.backend_data.backend;

            // draw the cursor as relevant
            // reset the cursor if the surface is no longer alive
            let mut reset = false;
            if let CursorImageStatus::Surface(ref surface) = state.cursor_status {
                reset = !surface.alive();
            }
            if reset {
                state.cursor_status = CursorImageStatus::default_named();
            }
            // (the host's arrow for a named shape alone: an app's own cursor is drawn here, and one
            // hidden (a video, a game) hides the host's too: it stayed over it (#425))
            let away = state.extras.pointer_away;
            let cursor_visible = !away && matches!(state.cursor_status, CursorImageStatus::Named(_));

            pointer_element.set_status(if away { CursorImageStatus::Hidden } else { state.cursor_status.clone() });

            #[cfg(feature = "debug")]
            let fps = state.backend_data.fps.avg().round() as u32;
            #[cfg(feature = "debug")]
            fps_element.update_fps(fps);

            let full_redraw = &mut state.backend_data.full_redraw;
            *full_redraw = full_redraw.saturating_sub(1);
            let space = &mut state.space;
            let damage_tracker = &mut state.backend_data.damage_tracker;
            let show_window_preview = state.show_window_preview;

            let dnd_icon = state.dnd_icon.as_ref();

            let scale = Scale::from(output.current_scale().fractional_scale());
            let cursor_hotspot = if let CursorImageStatus::Surface(ref surface) = state.cursor_status {
                compositor::with_states(surface, |states| {
                    states
                        .data_map
                        .get::<Mutex<CursorImageAttributes>>()
                        .unwrap()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .hotspot
                })
            } else {
                (0, 0).into()
            };
            let cursor_pos = state.pointer.current_location();
            let zoomed = crate::zoom::view(&output, Some(cursor_pos));

            #[cfg(feature = "debug")]
            let mut renderdoc = state.renderdoc.as_mut();

            let age = if *full_redraw > 0 {
                0
            } else {
                backend.buffer_age().unwrap_or(0)
            };
            #[cfg(feature = "debug")]
            let window_handle = backend
                .window()
                .window_handle()
                .map(|handle| {
                    if let RawWindowHandle::Wayland(handle) = handle.as_raw() {
                        handle.surface.as_ptr()
                    } else {
                        std::ptr::null_mut()
                    }
                })
                .unwrap_or_else(|_| std::ptr::null_mut());
            // (the drawing alone timed: bind and submit wait for the host's vsync)
            let mut drew_for = std::time::Duration::ZERO;
            // (its card lost what's drawn with it: this one in a window ends then, as it always did,
            // instead of showing a still picture for good)
            if backend.renderer().context_lost() {
                error!("the graphics card lost what's drawn with it: this Bedrock in a window ends");
                state.running.store(false, Ordering::SeqCst);
                break;
            }
            let render_res = backend.bind().and_then(|(renderer, mut fb)| {
                let drew_from = std::time::Instant::now();
                #[cfg(feature = "debug")]
                if let Some(renderdoc) = renderdoc.as_mut() {
                    renderdoc.start_frame_capture(renderer.egl_context().get_context_handle(), window_handle);
                }

                let mut elements = Vec::<CustomRenderElements<GlesRenderer>>::new();

                elements.extend(
                    pointer_element.render_elements(
                        renderer,
                        (cursor_pos - cursor_hotspot.to_f64())
                            .to_physical(scale)
                            .to_i32_round(),
                        scale,
                        1.0,
                    ),
                );

                // draw the dnd icon if any
                if let Some(icon) = dnd_icon {
                    let dnd_icon_pos = (cursor_pos + icon.offset.to_f64())
                        .to_physical(scale)
                        .to_i32_round();
                    if icon.surface.alive() {
                        elements.extend(AsRenderElements::<GlesRenderer>::render_elements(
                            &smithay::desktop::space::SurfaceTree::from_surface(&icon.surface),
                            renderer,
                            dnd_icon_pos,
                            scale,
                            1.0,
                        ));
                    }
                }

                #[cfg(feature = "debug")]
                elements.push(CustomRenderElements::Fps(fps_element.clone()));

                let res = render_output(
                    &output,
                    space,
                    elements,
                    renderer,
                    &mut fb,
                    damage_tracker,
                    age,
                    show_window_preview,
                    zoomed,
                )
                .map_err(|err| match err {
                    OutputDamageTrackerError::Rendering(err) => err.into(),
                    _ => unreachable!(),
                });
                drew_for = drew_from.elapsed();

                res
            });

            match render_res {
                Ok(render_output_result) => {
                    let has_rendered = render_output_result.damage.is_some();
                    if looked && has_rendered {
                        crate::redraw::missed();
                        if std::env::var_os("BEDROCK_REDRAW_LOG").is_some() {
                            info!("redraw: missed damage (the picture drawn on is {age} old) {:?}", render_output_result.damage.as_ref().map(|d| d.iter().take(4).map(|r| (r.loc.x, r.loc.y, r.size.w, r.size.h)).collect::<Vec<_>>()));
                        }
                    }
                    resting = crate::redraw::rest(has_rendered, moving);
                    rest_at = std::time::Instant::now();
                    if std::env::var_os("BEDROCK_REDRAW_LOG").is_some() {
                        PASSES.fetch_add(1, Ordering::Relaxed);
                    }
                    // (a frame that didn't reach the host isn't said to be shown, and the next is
                    // drawn whole (#683))
                    let mut shown = has_rendered;
                    let part = crate::part::span(5);
                    if let Some(damage) = render_output_result.damage {
                        if let Err(err) = backend.submit(Some(damage)) {
                            warn!("Failed to submit buffer: {}", err);
                            shown = false;
                            state.backend_data.full_redraw = state.backend_data.full_redraw.max(2);
                            resting = false;
                        }
                    }

                    #[cfg(feature = "debug")]
                    if let Some(renderdoc) = renderdoc.as_mut() {
                        renderdoc.end_frame_capture(
                            backend.renderer().egl_context().get_context_handle(),
                            backend
                                .window()
                                .window_handle()
                                .map(|handle| {
                                    if let RawWindowHandle::Wayland(handle) = handle.as_raw() {
                                        handle.surface.as_ptr()
                                    } else {
                                        std::ptr::null_mut()
                                    }
                                })
                                .unwrap_or_else(|_| std::ptr::null_mut()),
                        );
                    }

                    backend.window().set_cursor_visible(cursor_visible);
                    // (the host's arrow as the shape asked for: a text beam, resize arrows. It
                    // stayed the arrow (#426))
                    if let CursorImageStatus::Named(icon) = &state.cursor_status {
                        if last_icon != Some(*icon) {
                            backend.window().set_cursor(*icon);
                            last_icon = Some(*icon);
                        }
                    }

                    drop(part);
                    let states = render_output_result.states;
                    // (which screen each surface is shown on: without it every client was sent its
                    // next frame only once a second, the throttle's, and drew at 1 fps here)
                    let part = crate::part::span(12);
                    update_primary_scanout_output(&state.space, &output, &state.dnd_icon, &state.cursor_status, &states);
                    drop(part);
                    let _part = crate::part::span(5);
                    if shown {
                        let mut output_presentation_feedback =
                            take_presentation_feedback(&output, &state.space, &states);
                        output_presentation_feedback.presented(
                            frame_target,
                            output
                                .current_mode()
                                .map(|mode| {
                                    Refresh::fixed(Duration::from_secs_f64(1_000f64 / mode.refresh as f64))
                                })
                                .unwrap_or(Refresh::Unknown),
                            0,
                            wp_presentation_feedback::Kind::Vsync,
                        )
                    }

                    // Send frame events so that client start drawing their next frame
                    state.post_repaint(&output, frame_target, None, &states);
                }
                Err(SwapBuffersError::ContextLost(err)) => {
                    #[cfg(feature = "debug")]
                    if let Some(renderdoc) = renderdoc.as_mut() {
                        renderdoc.discard_frame_capture(
                            backend.renderer().egl_context().get_context_handle(),
                            backend
                                .window()
                                .window_handle()
                                .map(|handle| {
                                    if let RawWindowHandle::Wayland(handle) = handle.as_raw() {
                                        handle.surface.as_ptr()
                                    } else {
                                        std::ptr::null_mut()
                                    }
                                })
                                .unwrap_or_else(|_| std::ptr::null_mut()),
                        );
                    }

                    error!("Critical Rendering Error: {}", err);
                    state.running.store(false, Ordering::SeqCst);
                }
                Err(err) => warn!("Rendering error: {}", err),
            }
            let _ = pass_start;
            crate::redraw::trace_frame(&output.name(), drew_for, moving);
        }

        // (tests: the second screen draws nothing, but its apps are told to go on, as on a real one.
        // They waited for good for their last picture to be shown)
        if let Some((o2, _)) = second.as_ref().filter(|_| second_at.elapsed() > Duration::from_millis(16)) {
            second_at = std::time::Instant::now();
            let now = state.clock.now();
            for w in state.space.elements().filter(|w| state.space.outputs_for_element(w).contains(o2)) {
                w.send_frame(o2, now, Some(Duration::ZERO), |_, _| Some(o2.clone()));
            }
            for l in smithay::desktop::layer_map_for_output(o2).layers() {
                l.send_frame(o2, now, Some(Duration::ZERO), |_, _| Some(o2.clone()));
            }
        }
        let result = event_loop.dispatch(Some(Duration::from_millis(1)), &mut state);
        if let Err(e) = result {
            tracing::error!("the main loop can't go on: {e}");
            state.running.store(false, Ordering::SeqCst);
        } else {
            crate::watchdog::beat();
            #[cfg(feature = "cardtest")]
            crate::watchdog::pretend();
            let own = std::time::Instant::now();
            let part = crate::part::span(7);
            let moving = state.wm_tick();
            drop(part);
            let part = crate::part::span(8);
            state.space.refresh();
            state.popups.cleanup();
            drop(part);
            let part = crate::part::span(9);
            let now = state.scene_sig();
            drop(part);
            crate::redraw::loop_stats(own.elapsed());
            let busy = crate::redraw::take() || moving || now != scene;
            if busy {
                scene = now;
                resting = false;
            }
            let part = crate::part::span(10);
            display_handle.flush_clients().unwrap();
            drop(part);
            let _part = crate::part::span(11);
            crate::mem::tick(busy);
            // (what captures were drawn on, let go once no one captures)
            crate::screencopy::sheets_rest();
        }
        // (BEDROCK_REDRAW_LOG: passes per 5 s in the log, to measure resting)
        if std::env::var_os("BEDROCK_REDRAW_LOG").is_some() && pass_log.elapsed() >= Duration::from_secs(5) {
            info!("redraw: {} passes in 5 s", PASSES.swap(0, Ordering::Relaxed));
            pass_log = std::time::Instant::now();
        }

        #[cfg(feature = "debug")]
        state.backend_data.fps.tick();
    }
}

/// tests only: where the second screen goes. Right of the first; with BEDROCK_TEST_SECOND_ABOVE,
/// above it and turned round (a PC with its second screen over the main one, upside down)
fn test_second_place(w: i32) -> (Transform, (i32, i32)) {
    if std::env::var("BEDROCK_TEST_SECOND_ABOVE").is_ok() { (Transform::_180, (0, 0)) } else { (Transform::Normal, (w, 0)) }
}
