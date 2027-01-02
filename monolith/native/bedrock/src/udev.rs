use std::{
    collections::hash_map::HashMap,
    io,
    ops::Not,
    path::Path,
    sync::{atomic::Ordering, Mutex, Once},
    time::{Duration, Instant},
};

use crate::{
    drawing::*,
    render::*,
    shell::WindowElement,
    state::{take_presentation_feedback, update_primary_scanout_output, AnvilState, Backend},
};
use crate::{
    shell::WindowRenderElement,
    state::{DndIcon, SurfaceDmabufFeedback},
};
#[cfg(feature = "renderer_sync")]
use smithay::backend::drm::compositor::PrimaryPlaneElement;
#[cfg(feature = "egl")]
use smithay::backend::renderer::ImportEgl;
#[cfg(feature = "debug")]
use smithay::backend::renderer::{multigpu::MultiTexture, ImportMem};
use smithay::{
    backend::{
        allocator::{
            dmabuf::Dmabuf,
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc, Modifier,
        },
        drm::{
            compositor::{DrmCompositor, FrameFlags},
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
            CreateDrmNodeError, DrmAccessError, DrmDevice, DrmDeviceFd, DrmError, DrmEvent, DrmEventMetadata,
            DrmEventTime, DrmNode, DrmSurface, GbmBufferedSurface, NodeType,
        },
        egl::{self, context::ContextPriority, EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            damage::Error as OutputDamageTrackerError,
            element::{memory::MemoryRenderBuffer, AsRenderElements, RenderElementStates},
            gles::GlesRenderer,
            multigpu::{gbm::GbmGlesBackend, GpuManager, MultiRenderer},
            DebugFlags, ImportDma, ImportMemWl,
        },
        session::{
            libseat::{self, LibSeatSession},
            Event as SessionEvent, Session,
        },
        udev::{all_gpus, primary_gpu, UdevBackend, UdevEvent},
        SwapBuffersError,
    },
    delegate_dmabuf, delegate_drm_lease,
    desktop::{
        space::{Space, SurfaceTree},
        utils::OutputPresentationFeedback,
    },
    input::{
        keyboard::LedState,
        pointer::{CursorImageAttributes, CursorImageStatus},
    },
    output::{Mode as WlMode, Output, PhysicalProperties},
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            EventLoop, RegistrationToken,
        },
        drm::{
            control::{connector, crtc, Device, ModeTypeFlags},
            Device as _,
        },
        input::{DeviceCapability, Libinput},
        rustix::fs::OFlags,
        wayland_protocols::wp::{
            linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1,
            presentation_time::server::wp_presentation_feedback,
        },
        wayland_server::{backend::GlobalId, protocol::wl_surface, Display, DisplayHandle},
    },
    utils::{DeviceFd, IsAlive, Logical, Monotonic, Point, Scale, Time, Transform},
    wayland::{
        compositor,
        dmabuf::{DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        drm_lease::{
            DrmLease, DrmLeaseBuilder, DrmLeaseHandler, DrmLeaseRequest, DrmLeaseState, LeaseRejected,
        },
        drm_syncobj::{supports_syncobj_eventfd, DrmSyncobjHandler, DrmSyncobjState},
        presentation::Refresh,
    },
};
use smithay_drm_extras::{
    display_info,
    drm_scanner::{DrmScanEvent, DrmScanner},
};
use tracing::{debug, error, info, trace, warn};

// we cannot simply pick the first supported format of the intersection of *all* formats, because:
// - we do not want something like Abgr4444, which looses color information, if something better is available
// - some formats might perform terribly
// - we might need some work-arounds, if one supports modifiers, but the other does not
//
// So lets just pick `ARGB2101010` (10-bit) or `ARGB8888` (8-bit) for now, they are widely supported.
const SUPPORTED_FORMATS: &[Fourcc] = &[
    Fourcc::Abgr2101010,
    Fourcc::Argb2101010,
    Fourcc::Abgr8888,
    Fourcc::Argb8888,
];
const SUPPORTED_FORMATS_8BIT_ONLY: &[Fourcc] = &[Fourcc::Abgr8888, Fourcc::Argb8888];

type UdevRenderer<'a> = MultiRenderer<
    'a,
    'a,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
>;

#[derive(Debug, PartialEq, Clone, Copy)]
struct UdevOutputId {
    device_id: DrmNode,
    crtc: crtc::Handle,
}

pub struct UdevData {
    /// when this session started, or was last come back to (look_at_screens)
    fresh: Instant,
    /// the timer of the look at the screens now and then (look_now_and_then)
    look_timer: Option<RegistrationToken>,
    pub session: LibSeatSession,
    dh: DisplayHandle,
    dmabuf_state: Option<(DmabufState, DmabufGlobal)>,
    syncobj_state: Option<DrmSyncobjState>,
    primary_gpu: DrmNode,
    gpus: GpuManager<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>,
    backends: HashMap<DrmNode, BackendData>,
    /// (the pointer's pictures made ready to draw, by their place in the theme's list)
    pointer_images: Vec<(&'static str, usize, i32, MemoryRenderBuffer)>,
    pointer_element: PointerElement,
    #[cfg(feature = "debug")]
    fps_texture: Option<MultiTexture>,
    pointer_image: crate::cursor::Cursor,
    debug_flags: DebugFlags,
    keyboards: Vec<smithay::reexports::input::Device>,
    /// mice and touchpads: Settings' changes applied to them as they come (input.toml)
    pointers: Vec<smithay::reexports::input::Device>,
    /// the screens showing another's picture (OutputConf::mirror) and the name of the one each
    /// shows: not in the layout (no windows, no panels, the pointer never goes there)
    mirrors: Vec<(Output, String)>,
    /// screens set to show another that isn't there, with no other screen on: a desktop of their own
    /// till it's back
    alone: std::collections::HashSet<String>,
    /// a laptop's own screen that's off in the settings, on all the same while no other is there
    /// (own_screen_alone)
    lit: std::collections::HashSet<String>,
    /// a graphics card that lost what's drawn with
    lost: crate::lostcard::Lost,
    /// a frame got onto a screen since Bedrock started (see `frame_refused`)
    shown_once: bool,
}

impl UdevData {
    pub fn set_debug_flags(&mut self, flags: DebugFlags) {
        if self.debug_flags != flags {
            self.debug_flags = flags;

            for (_, backend) in self.backends.iter_mut() {
                for (_, surface) in backend.surfaces.iter_mut() {
                    surface.drm_output.set_debug_flags(flags);
                }
            }
        }
    }

    pub fn debug_flags(&self) -> DebugFlags {
        self.debug_flags
    }

    fn card_lost(&mut self) -> bool {
        #[cfg(feature = "cardtest")]
        if crate::lostcard::pretend(false) {
            return true;
        }
        self.gpus.lost()
    }

    fn card_renew(&mut self) -> Result<(), String> {
        #[cfg(feature = "cardtest")]
        if crate::lostcard::pretend(true) {
            return Err("(a test)".into());
        }
        self.gpus.renew().map_err(|e| e.to_string())
    }
}

impl DmabufHandler for AnvilState<UdevData> {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.backend_data.dmabuf_state.as_mut().unwrap().0
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        // (the card being set up anew: it can't be tried now, and "no" would end the app)
        let ok = self.card_ok();
        if !ok
            || self
                .backend_data
                .gpus
                .single_renderer(&self.backend_data.primary_gpu)
                .and_then(|mut renderer| renderer.import_dmabuf(&dmabuf, None))
                .is_ok()
        {
            dmabuf.set_node(self.backend_data.primary_gpu);
            let _ = notifier.successful::<AnvilState<UdevData>>();
        } else {
            notifier.failed();
        }
    }
}
delegate_dmabuf!(AnvilState<UdevData>);

impl Backend for UdevData {
    const MIRRORS: bool = true;
    const HAS_RELATIVE_MOTION: bool = true;
    const HAS_GESTURES: bool = true;
    const OWN_SESSION: bool = true;

    fn screens_power(state: &mut AnvilState<UdevData>, on: bool) {
        if on {
            // (each drawn again whole: a frame queued turns its display controller on, and a
            // pass with nothing changed would queue none)
            for d in state.backend_data.backends.values_mut() {
                for s in d.surfaces.values_mut() {
                    s.drm_output.reset_buffers();
                }
            }
            let nodes: Vec<DrmNode> = state.backend_data.backends.keys().copied().collect();
            let now = state.clock.now();
            for node in nodes {
                state.render(node, None, now);
            }
            return;
        }
        for d in state.backend_data.backends.values_mut() {
            for (crtc, s) in d.surfaces.iter_mut() {
                if let Some(t) = s.idle_timer.take() {
                    state.handle.remove(t);
                }
                if let Some(t) = s.vblank_throttle_timer.take() {
                    state.handle.remove(t);
                }
                if let Some(t) = s.est_timer.take() {
                    state.handle.remove(t);
                }
                (s.flip, s.again, s.owed) = (None, false, None);
                if let Err(e) = s.drm_output.with_compositor(|c| c.clear()) {
                    warn!("screen {crtc:?} not turned off: {e}");
                }
            }
        }
    }

    fn screens_again(state: &mut AnvilState<UdevData>) {
        state.set_up_again();
    }

    fn capture(
        state: &mut AnvilState<UdevData>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        upright: bool,
        into: &mut dyn FnMut(&[u8], smithay::utils::Size<i32, smithay::utils::Buffer>) -> Result<(), String>,
    ) -> Result<(), String> {
        if !state.card_ok() {
            return Err("the graphics card is being set up anew".into());
        }
        let primary = state.backend_data.primary_gpu;
        let mut r = state.backend_data.gpus.single_renderer(&primary).map_err(|e| e.to_string())?;
        crate::screencopy::capture_gles(r.as_mut(), &state.space, output, pointer, upright, into)
    }

    fn old_buffer(state: &mut AnvilState<UdevData>, dmabuf: &Dmabuf) -> bool {
        // (as a linux-dmabuf picture is tried: on the main card, and marked as its)
        if !state.card_ok() {
            return false;
        }
        let primary = state.backend_data.primary_gpu;
        let ok = state.backend_data.gpus.single_renderer(&primary).and_then(|mut r| r.import_dmabuf(dmabuf, None)).is_ok();
        if ok {
            dmabuf.set_node(primary);
        }
        ok
    }

    fn hdr_states(state: &AnvilState<UdevData>) -> Vec<(String, Option<crate::hdr::Caps>, bool)> {
        let mut l = Vec::new();
        for o in state.space.outputs() {
            let Some(id) = o.user_data().get::<UdevOutputId>() else { continue };
            let Some(s) = state.backend_data.backends.get(&id.device_id).and_then(|d| d.surfaces.get(&id.crtc)) else { continue };
            l.push((o.name(), s.hdr_caps.filter(|c| c.can()), s.hdr));
        }
        l
    }

    fn vrr_states(state: &AnvilState<UdevData>) -> Vec<(String, bool, bool)> {
        use smithay::backend::drm::VrrSupport;
        let mut l = Vec::new();
        for o in state.space.outputs() {
            let Some(id) = o.user_data().get::<UdevOutputId>() else { continue };
            let Some(s) = state.backend_data.backends.get(&id.device_id).and_then(|d| d.surfaces.get(&id.crtc)) else { continue };
            let conn = s.connector;
            let (can, on) = s.drm_output.with_compositor(|c| (!matches!(c.vrr_supported(conn), Ok(VrrSupport::NotSupported) | Err(_)), c.vrr_enabled()));
            l.push((o.name(), can, on));
        }
        l
    }

    fn capture_card(
        state: &mut AnvilState<UdevData>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        onto: &mut smithay::backend::allocator::dmabuf::Dmabuf,
    ) -> Result<crate::screencopy::Mark, String> {
        if !state.card_ok() {
            return Err("the graphics card is being set up anew".into());
        }
        let primary = state.backend_data.primary_gpu;
        let mut r = state.backend_data.gpus.single_renderer(&primary).map_err(|e| e.to_string())?;
        crate::screencopy::capture_card_gles(r.as_mut(), &state.space, output, pointer, onto)
    }

    fn capture_changed(
        state: &mut AnvilState<UdevData>,
        output: &Output,
        pointer: Option<crate::screencopy::PointerShot>,
        tracker: &mut smithay::backend::renderer::damage::OutputDamageTracker,
    ) -> Result<Vec<smithay::utils::Rectangle<i32, smithay::utils::Physical>>, String> {
        if !state.card_ok() {
            return Err("the graphics card is being set up anew".into());
        }
        let primary = state.backend_data.primary_gpu;
        let mut r = state.backend_data.gpus.single_renderer(&primary).map_err(|e| e.to_string())?;
        crate::screencopy::changed_gles(r.as_mut(), &state.space, output, pointer, tracker)
    }

    fn gles(state: &mut AnvilState<UdevData>, f: &mut dyn FnMut(&mut GlesRenderer) -> Result<(), String>) -> Result<(), String> {
        if !state.card_ok() {
            return Err("the graphics card is being set up anew".into());
        }
        let primary = state.backend_data.primary_gpu;
        let mut r = state.backend_data.gpus.single_renderer(&primary).map_err(|e| e.to_string())?;
        f(r.as_mut())
    }

    fn capture_window(
        state: &mut AnvilState<UdevData>,
        w: &crate::shell::WindowElement,
        max: (i32, i32),
    ) -> Result<(Vec<u8>, smithay::utils::Size<i32, smithay::utils::Buffer>), String> {
        if !state.card_ok() {
            return Err("the graphics card is being set up anew".into());
        }
        let primary = state.backend_data.primary_gpu;
        let mut r = state.backend_data.gpus.single_renderer(&primary).map_err(|e| e.to_string())?;
        crate::screencopy::capture_window_gles(r.as_mut(), w, max)
    }

    fn screens(state: &AnvilState<UdevData>) -> Vec<crate::outman::ScreenInfo> {
        use crate::outman::{ModeInfo, ScreenInfo};
        let mut out = Vec::new();
        for (node, device) in state.backend_data.backends.iter() {
            let drm = device.drm_output_manager.device();
            for (info, _crtc) in device.drm_scanner.crtcs() {
                if device.non_desktop_connectors.iter().any(|(h, _)| *h == info.handle()) {
                    continue;
                }
                let name = port_name(&state.backend_data.backends, *node, &info);
                let di = display_info::for_connector(drm, info.handle());
                let make = di.as_ref().and_then(|i| i.make()).unwrap_or_else(|| "Unknown".into());
                let model = di.as_ref().and_then(|i| i.model()).unwrap_or_else(|| "Unknown".into());
                let mut modes: Vec<ModeInfo> = Vec::new();
                for m in info.modes() {
                    let wl = WlMode::from(*m);
                    let mi = ModeInfo { w: wl.size.w, h: wl.size.h, refresh: wl.refresh, preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED) };
                    if let Some(x) = modes.iter_mut().find(|x| x.w == mi.w && x.h == mi.h && x.refresh == mi.refresh) {
                        x.preferred |= mi.preferred;
                    } else {
                        modes.push(mi);
                    }
                }
                let (pw, ph) = info.size().unwrap_or((0, 0));
                let mirror_of = state.backend_data.mirrors.iter().find(|(o, _)| o.name() == name).map(|(_, m)| m.clone());
                let output = state.space.outputs().find(|o| o.name() == name).or_else(|| state.backend_data.mirrors.iter().map(|(o, _)| o).find(|o| o.name() == name));
                // (one showing another: where that one is)
                let shown = mirror_of.as_deref().and_then(|m| state.space.outputs().find(|o| o.name() == m)).or(output);
                let current = output.and_then(|o| o.current_mode()).and_then(|c| modes.iter().position(|m| m.w == c.size.w && m.h == c.size.h && m.refresh == c.refresh));
                out.push(ScreenInfo {
                    name,
                    make,
                    model,
                    phys: (pw as i32, ph as i32),
                    modes,
                    enabled: output.is_some(),
                    current,
                    pos: shown.and_then(|o| state.space.output_geometry(o)).map(|g| g.loc).unwrap_or_default(),
                    scale: output.map_or(1.0, |o| o.current_scale().fractional_scale()),
                    transform: output.map_or(smithay::utils::Transform::Normal, |o| o.current_transform()),
                    mirror_of,
                });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn reconfigure(state: &mut AnvilState<UdevData>, name: &str, old: &crate::config::OutputConf, new: &crate::config::OutputConf) -> Result<(), String> {
        /// its mode, place, scale, turn, what it shows, when it follows its frames
        fn screen(state: &mut AnvilState<UdevData>, name: &str, old: &crate::config::OutputConf, new: &crate::config::OutputConf) -> Result<(), String> {
            let on_now = state.space.outputs().any(|o| o.name() == name) || state.backend_data.mirrors.iter().any(|(o, _)| o.name() == name);
            let want_on = new.enabled != Some(false);
            let backends = &state.backend_data.backends;
            let found = backends.iter().find_map(|(node, d)| {
                d.drm_scanner
                    .crtcs()
                    .find(|(info, _)| port_name(backends, *node, info) == name)
                    .map(|(info, crtc)| (*node, info.clone(), crtc))
            });
            // (the mode asked for as setting the screen up picks it: a size alone is its fastest rate.
            // A slower one in use was taken as it, and the fastest came only at the next plug-in (#502))
            let want = new.mode_wanted().map(|(w, h, r)| {
                let fastest = found.as_ref().and_then(|(_, info, _)| info.modes().iter().map(|m| WlMode::from(*m)).filter(|m| m.size.w == w && m.size.h == h).map(|m| m.refresh).max());
                (w, h, r.or(fastest))
            });
            let fits = |c: WlMode, (w, h, r): (i32, i32, Option<i32>)| c.size.w == w && c.size.h == h && r.is_none_or(|r| (c.refresh - r).abs() <= 5);
            let live = state.space.outputs().find(|o| o.name() == name).or_else(|| state.backend_data.mirrors.iter().map(|(o, _)| o).find(|o| o.name() == name)).and_then(|o| o.current_mode());
            // (by the mode in use, not by the settings before: a reload had them say the new one
            // already, and the screen was only moved, never switched to it (#504))
            let mode_changed = match (want, live) {
                (Some(want), Some(c)) => !fits(c, want),
                (Some(_), None) => true,
                (None, _) => old.mode_wanted().is_some(),
            };
            // (showing another screen, or back to a screen of its own: set up again as that)
            let mode_changed = mode_changed || old.mirror_of() != new.mirror_of();
            // (when it follows its frames: for the screen as it is, from its next picture)
            if let Some((node, _, crtc)) = &found {
                if let Some(s) = state.backend_data.backends.get_mut(node).and_then(|d| d.surfaces.get_mut(crtc)) {
                    if s.vrr != new.vrr_mode() {
                        s.vrr = new.vrr_mode();
                        s.vrr_can = None;
                        crate::redraw::dirty();
                    }
                }
            }
            if on_now && want_on && !mode_changed {
                // (one showing another has no place of its own to move to)
                // (but for one whose other screen is unplugged: it's a desktop of its own for now)
                if state.backend_data.mirrors.iter().any(|(o, _)| o.name() == name) {
                    return Ok(());
                }
                return crate::outman::place_live(state, name, new);
            }
            // (switched on or off, or a new mode: the screen set up again, as when it's plugged in)
            let Some((node, info, crtc)) = found else { return Err(format!("{name}: not connected")) };
            if on_now {
                state.connector_disconnected(node, info.clone(), crtc);
            }
            if want_on {
                state.connector_connected(node, info, crtc);
                let Some(now) = state.space.outputs().find(|o| o.name() == name).or_else(|| state.backend_data.mirrors.iter().map(|(o, _)| o).find(|o| o.name() == name)).cloned() else {
                    return Err(format!("{name}: couldn't be set up"));
                };
                // (on, but at another mode than the one asked for (the screen's own, as it hasn't
                // that one): said, not saved as done (#501))
                if let (Some(want), Some(c)) = (want, now.current_mode()) {
                    if !fits(c, want) {
                        return Err(format!("{name}: {}x{} isn't available ({}x{}@{:.3} in use)", want.0, want.1, c.size.w, c.size.h, c.refresh as f64 / 1000.0));
                    }
                }
            }
            Ok(())
        }
        screen(state, name, old, new)?;
        // (HDR as the new settings have it, for the screen as it is now. That it can't be is only
        // a failure of this change when this change asked for it: a screen whose HDR went away
        // (switched off in its own menu) must still take a new scale or place)
        match state.hdr_sync(name, new, false) {
            Err(e) if new.hdr == Some(true) && old.hdr != Some(true) => Err(e),
            Err(e) => {
                warn!("{e}");
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    fn underscan(state: &mut AnvilState<UdevData>) -> serde_json::Value {
        let mut out = serde_json::Map::new();
        for (node, gpu) in &state.backend_data.backends {
            for (info, crtc) in gpu.drm_scanner.crtcs() {
                // (the ones that are on)
                if !gpu.surfaces.contains_key(&crtc) { continue; }
                let name = port_name(&state.backend_data.backends, *node, info);
                let mut v = match crate::underscan::apply(gpu.drm_output_manager.device(), info.handle(), &name) {
                    Ok(Some(b)) => serde_json::json!({ "can": true, "h": b.h, "v": b.v, "max_h": b.max_h, "max_v": b.max_v }),
                    Ok(None) => serde_json::json!({ "can": false }),
                    Err(e) => {
                        warn!("{name}: HDMI scaling couldn't be set: {e}");
                        // (what it has now with it: Settings shows that, not what was asked for (#1235))
                        match crate::underscan::now(gpu.drm_output_manager.device(), info.handle()) {
                            Some(b) => serde_json::json!({ "can": true, "err": e, "h": b.h, "v": b.v, "max_h": b.max_h, "max_v": b.max_v }),
                            None => serde_json::json!({ "can": true, "err": e }),
                        }
                    }
                };
                // (its size in pixels, which the borders are a part of)
                let mode = state.space.outputs().chain(state.backend_data.mirrors.iter().map(|(o, _)| o)).find(|o| o.name() == name).and_then(|o| o.current_mode());
                if let Some(m) = mode {
                    v["width"] = m.size.w.into();
                    v["height"] = m.size.h.into();
                }
                out.insert(name, v);
            }
        }
        serde_json::Value::Object(out)
    }

    fn gamma_size(state: &mut AnvilState<UdevData>, output: &Output) -> Option<u32> {
        use smithay::reexports::drm::control::Device as _;
        let id = output.user_data().get::<UdevOutputId>()?;
        let gpu = state.backend_data.backends.get(&id.device_id)?;
        let info = gpu.drm_output_manager.device().device_fd().get_crtc(id.crtc).ok()?;
        let n = info.gamma_length();
        (n > 1).then_some(n)
    }

    fn away(state: &AnvilState<UdevData>) -> bool {
        !state.backend_data.session.is_active()
    }

    fn set_gamma(state: &mut AnvilState<UdevData>, output: &Output, ramp: Option<&[u16]>) -> Result<(), String> {
        use smithay::reexports::drm::control::Device as _;
        let n = Self::gamma_size(state, output).ok_or("no colour ramps on this screen")? as usize;
        let id = output.user_data().get::<UdevOutputId>().ok_or("not a screen")?;
        let gpu = state.backend_data.backends.get(&id.device_id).ok_or("its GPU is gone")?;
        let straight;
        let ramp = match ramp {
            Some(r) if r.len() == n * 3 => r,
            Some(r) => return Err(format!("{} values, wanted {}", r.len(), n * 3)),
            None => {
                let l = crate::gamma::linear(n);
                straight = [l.clone(), l.clone(), l].concat();
                &straight[..]
            }
        };
        let (r, rest) = ramp.split_at(n);
        let (g, b) = rest.split_at(n);
        gpu.drm_output_manager.device().device_fd().set_gamma(id.crtc, r, g, b).map_err(|e| e.to_string())
    }

    fn seat_name(&self) -> String {
        self.session.seat()
    }

    fn reset_buffers(&mut self, output: &Output) {
        if let Some(id) = output.user_data().get::<UdevOutputId>() {
            if let Some(gpu) = self.backends.get_mut(&id.device_id) {
                if let Some(surface) = gpu.surfaces.get_mut(&id.crtc) {
                    surface.drm_output.reset_buffers();
                }
            }
        }
    }

    fn early_import(&mut self, surface: &wl_surface::WlSurface) {
        let _slow = crate::slow::span("a window's picture taken in");
        if let Err(err) = self.gpus.early_import(self.primary_gpu, surface) {
            warn!("Early buffer import failed: {}", err);
        }
    }

    fn update_led_state(&mut self, led_state: LedState) {
        for keyboard in self.keyboards.iter_mut() {
            keyboard.led_update(led_state.into());
        }
    }

    fn pointer_settings(&mut self, input: &crate::config::InputConf) {
        for d in self.pointers.iter_mut() {
            pointer_settings(d, input);
        }
    }
}

pub fn run_udev() {
    crate::redraw::delay_from_env();
    crate::share::card_from_env();
    let mut event_loop = EventLoop::try_new().unwrap();
    let mut display = Display::new().unwrap();
    // (libwayland keeps 4 KB for an app that's busy and drops it when that fills: the shell
    // starting up, slow for a moment while a fast mouse moved over it, was cut off. 1 MB each)
    display.backend().handle().set_default_max_buffer_size(1 << 20);
    let mut display_handle = display.handle();

    /*
     * Initialize session
     */
    let (session, notifier) = match LibSeatSession::new() {
        Ok(ret) => ret,
        Err(err) => {
            error!("Could not initialize a session: {}", err);
            return;
        }
    };

    /*
     * Initialize the compositor
     */
    let primary_gpu = if let Ok(var) = std::env::var("ANVIL_DRM_DEVICE") {
        DrmNode::from_path(var).expect("Invalid drm device path")
    } else {
        primary_gpu(session.seat())
            .unwrap()
            .and_then(|x| DrmNode::from_path(x).ok()?.node_with_type(NodeType::Render)?.ok())
            .or_else(|| {
                all_gpus(session.seat())
                    .unwrap()
                    .into_iter()
                    .find_map(|x| DrmNode::from_path(x).ok())
            })
            .unwrap_or_else(|| {
                // (no /dev/dri card: the kernel's graphics driver isn't loaded. Said in words, not a panic)
                let hint = if cfg!(target_os = "freebsd") {
                    "FreeBSD: install drm-kmod, add the driver to kld_list (sudo sysrc kld_list+=amdgpu, \
                     or i915kms for Intel) and reboot"
                } else {
                    "is the graphics driver loaded? (ls /dev/dri)"
                };
                error!("No graphics card found (/dev/dri is empty). {hint}");
                eprintln!("bedrock: no graphics card found (/dev/dri is empty). {hint}");
                std::process::exit(1);
            })
    };
    info!("Using {} as primary gpu.", primary_gpu);

    let gpus = GpuManager::new(GbmGlesBackend::with_context_priority(ContextPriority::High)).unwrap();

    let data = UdevData {
        fresh: Instant::now(),
        look_timer: None,
        dh: display_handle.clone(),
        dmabuf_state: None,
        syncobj_state: None,
        session,
        primary_gpu,
        gpus,
        backends: HashMap::new(),
        pointer_image: crate::cursor::Cursor::load(),
        pointer_images: Vec::new(),
        pointer_element: PointerElement::default(),
        #[cfg(feature = "debug")]
        fps_texture: None,
        debug_flags: DebugFlags::empty(),
        keyboards: Vec::new(),
        pointers: Vec::new(),
        mirrors: Vec::new(),
        alone: Default::default(),
        lit: Default::default(),
        lost: Default::default(),
        shown_once: false,
    };
    let mut state = AnvilState::init(display, event_loop.handle(), data, true);

    /*
     * Initialize the udev backend
     */
    let udev_backend = match UdevBackend::new(&state.seat_name) {
        Ok(ret) => ret,
        Err(err) => {
            error!(error = ?err, "Failed to initialize udev backend");
            return;
        }
    };

    /*
     * Initialize libinput backend
     */
    let mut libinput_context = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(
        state.backend_data.session.clone().into(),
    );
    libinput_context.udev_assign_seat(&state.seat_name).unwrap();
    let libinput_backend = LibinputInputBackend::new(libinput_context.clone());

    /*
     * Bind all our objects that get driven by the event loop
     */
    event_loop
        .handle()
        .insert_source(libinput_backend, move |mut event, _, data| {
            let dh = data.backend_data.dh.clone();
            if let InputEvent::DeviceAdded { device } = &mut event {
                // (a mouse or touchpad: your settings for it, [input.mouse] / [input.touchpad])
                if device.has_capability(DeviceCapability::Pointer) {
                    pointer_settings(device, &data.wm.config.input);
                    data.backend_data.pointers.push(device.clone());
                }
                if device.has_capability(DeviceCapability::Keyboard) {
                    if let Some(led_state) = data.seat.get_keyboard().map(|keyboard| keyboard.led_state()) {
                        device.led_update(led_state.into());
                    }
                    data.backend_data.keyboards.push(device.clone());
                }
            } else if let InputEvent::DeviceRemoved { ref device } = event {
                if device.has_capability(DeviceCapability::Keyboard) {
                    data.backend_data.keyboards.retain(|item| item != device);
                }
                data.backend_data.pointers.retain(|item| item != device);
            }

            crate::redraw::dirty();
            data.process_input_event(&dh, event)
        })
        .unwrap();

    event_loop
        .handle()
        .insert_source(notifier, move |event, &mut (), data| match event {
            SessionEvent::PauseSession => {
                libinput_context.suspend();
                info!("pausing session");

                for backend in data.backend_data.backends.values_mut() {
                    backend.drm_output_manager.pause();
                    backend.active_leases.clear();
                    if let Some(lease_global) = backend.leasing_global.as_mut() {
                        lease_global.suspend();
                    }
                }
                data.hidden_tick();
            }
            SessionEvent::ActivateSession => {
                info!("resuming session");
                data.backend_data.fresh = Instant::now();

                if let Err(err) = libinput_context.resume() {
                    error!("Failed to resume libinput context: {:?}", err);
                }
                for (node, backend) in data
                    .backend_data
                    .backends
                    .iter_mut()
                    .map(|(handle, backend)| (*handle, backend))
                {
                    // if we do not care about flicking (caused by modesetting) we could just
                    // pass true for disable connectors here. this would make sure our drm
                    // device is in a known state (all connectors and planes disabled).
                    // but for demonstration we choose a more optimistic path by leaving the
                    // state as is and assume it will just work. If this assumption fails
                    // we will try to reset the state when trying to queue a frame.
                    if let Err(e) = backend.drm_output_manager.activate(false) {
                        error!("{node:?}: not back yet after another session: {e}");
                    }
                    if let Some(lease_global) = backend.leasing_global.as_mut() {
                        lease_global.resume::<AnvilState<UdevData>>();
                    }
                    data.handle
                        .insert_idle(move |data| data.render(node, None, data.clock.now()));
                    // (a screen plugged in, or switched on, while another session was in front couldn't be set
                    // up then: now. It stayed dark till it was unplugged again)
                    data.handle.insert_idle(move |data| data.device_changed(node));
                }
                // (you're back: the screens on, if they went off for idleness meanwhile. They stayed dark
                // till a key was pressed)
                data.handle.insert_idle(|data| {
                    data.screens_power(true);
                    data.extras.idle.notify_activity(&data.seat);
                });
                // (the night light's colours: another desktop may have set its own)
                data.handle.insert_idle(|data| data.gamma_again());
                // (and HDR: told again, whatever was done to the screens meanwhile)
                data.handle.insert_idle(|data| data.hdr_again());
            }
        })
        .unwrap();

    // We try to initialize the primary node before others to make sure
    // any display only node can fall back to the primary node for rendering
    let primary_node = primary_gpu
        .node_with_type(NodeType::Primary)
        .and_then(|node| node.ok());
    let primary_device = udev_backend.device_list().find(|(device_id, _)| {
        primary_node
            .map(|primary_node| *device_id == primary_node.dev_id())
            .unwrap_or(false)
            || *device_id == primary_gpu.dev_id()
    });

    if let Some((device_id, path)) = primary_device {
        let node = DrmNode::from_dev_id(device_id).expect("failed to get primary node");
        // (said in words, not a panic: this is what's left in the log when the login screen comes back)
        if let Err(err) = state.device_added(node, path) {
            error!("The graphics card couldn't be started: {err}. Is its driver installed (Mesa), and its firmware?");
            eprintln!("bedrock: the graphics card couldn't be started: {err}. Is its driver installed (Mesa), and its firmware?");
            std::process::exit(1);
        }
    }

    let primary_device_id = primary_device.map(|(device_id, _)| device_id);
    for (device_id, path) in udev_backend.device_list() {
        if Some(device_id) == primary_device_id {
            continue;
        }

        if let Err(err) = DrmNode::from_dev_id(device_id)
            .map_err(DeviceAddError::DrmNode)
            .and_then(|node| state.device_added(node, path))
        {
            error!("Skipping device {device_id}: {err}");
        }
    }
    // (drawn by the processor (safe mode, or a card whose driver doesn't draw): the card's renderer
    // is kept under the card's own node, not its render node, and Bedrock stopped right here: safe
    // mode never started on a card that has a render node, which is nearly every one. The node it
    // is kept under is the main card from here on)
    if state.backend_data.gpus.single_renderer(&primary_gpu).is_err() {
        let own = primary_device_id
            .and_then(|id| DrmNode::from_dev_id(id).ok())
            .and_then(|n| state.backend_data.backends.get(&n))
            .and_then(|d| d.render_node)
            .or_else(|| state.backend_data.backends.values().find_map(|d| d.render_node));
        if let Some(n) = own {
            info!("the main card draws as {n} (not {primary_gpu})");
            state.backend_data.primary_gpu = n;
        }
    }
    let primary_gpu = state.backend_data.primary_gpu;
    // (still nothing to draw with: said in words, not a panic)
    let formats = match state.backend_data.gpus.single_renderer(&primary_gpu) {
        Ok(r) => r.shm_formats(),
        Err(e) => {
            error!("No graphics card can be drawn with: {e}. Is its driver installed (Mesa), and its firmware?");
            eprintln!("bedrock: no graphics card can be drawn with: {e}. Is its driver installed (Mesa), and its firmware?");
            std::process::exit(1);
        }
    };
    state.shm_state.update_formats(formats);

    #[cfg_attr(not(feature = "egl"), allow(unused_mut))]
    let Ok(mut renderer) = state.backend_data.gpus.single_renderer(&primary_gpu) else {
        error!("The graphics card can't be drawn with any more");
        std::process::exit(1);
    };

    #[cfg(feature = "debug")]
    {
        #[allow(deprecated)]
        let fps_image =
            image::io::Reader::with_format(std::io::Cursor::new(FPS_NUMBERS_PNG), image::ImageFormat::Png)
                .decode()
                .unwrap();
        let fps_texture = renderer
            .import_memory(
                &fps_image.to_rgba8(),
                Fourcc::Abgr8888,
                (fps_image.width() as i32, fps_image.height() as i32).into(),
                false,
            )
            .expect("Unable to upload FPS texture");

        for backend in state.backend_data.backends.values_mut() {
            for surface in backend.surfaces.values_mut() {
                surface.fps_element = Some(FpsElement::new(fps_texture.clone()));
            }
        }
        state.backend_data.fps_texture = Some(fps_texture);
    }

    #[cfg(feature = "egl")]
    {
        info!(?primary_gpu, "Trying to initialize EGL Hardware Acceleration",);
        match renderer.bind_wl_display(&display_handle) {
            Ok(_) => info!("EGL hardware-acceleration enabled"),
            Err(err) => info!(?err, "Failed to initialize EGL hardware-acceleration"),
        }
    }

    // init dmabuf support with format list from our primary gpu
    let dmabuf_formats = renderer.dmabuf_formats();
    let old_formats = crate::olddrm::formats(dmabuf_formats.iter().copied());
    let default_feedback = DmabufFeedbackBuilder::new(primary_gpu.dev_id(), dmabuf_formats)
        .build()
        .unwrap();
    let mut dmabuf_state = DmabufState::new();
    let global = dmabuf_state
        .create_global_with_default_feedback::<AnvilState<UdevData>>(&display_handle, &default_feedback);
    state.backend_data.dmabuf_state = Some((dmabuf_state, global));
    // (wl_drm for apps older than that, on the same card: the graphics library offers none now)
    if let Some(path) = primary_gpu
        .node_with_type(NodeType::Render)
        .and_then(|n| n.ok())
        .and_then(|n| n.dev_path())
        .or_else(|| primary_gpu.dev_path())
    {
        crate::olddrm::init::<UdevData>(&display_handle, path.to_string_lossy().into_owned(), old_formats);
    }

    let gpus = &mut state.backend_data.gpus;
    state
        .backend_data
        .backends
        .iter_mut()
        .for_each(|(node, backend_data)| {
            // Update the per drm surface dmabuf feedback
            backend_data.surfaces.values_mut().for_each(|surface_data| {
                surface_data.dmabuf_feedback = surface_data.dmabuf_feedback.take().or_else(|| {
                    surface_data.drm_output.with_compositor(|compositor| {
                        get_surface_dmabuf_feedback(
                            primary_gpu,
                            surface_data.render_node,
                            *node,
                            gpus,
                            compositor.surface(),
                        )
                    })
                });
            });
        });

    // Expose syncobj protocol if supported by primary GPU
    if let Some(primary_node) = state
        .backend_data
        .primary_gpu
        .node_with_type(NodeType::Primary)
        .and_then(|x| x.ok())
    {
        if let Some(backend) = state.backend_data.backends.get(&primary_node) {
            let import_device = backend.drm_output_manager.device().device_fd().clone();
            if supports_syncobj_eventfd(&import_device) {
                let syncobj_state =
                    DrmSyncobjState::new::<AnvilState<UdevData>>(&display_handle, import_device);
                state.backend_data.syncobj_state = Some(syncobj_state);
            }
        }
    }

    event_loop
        .handle()
        .insert_source(udev_backend, move |event, _, data| match event {
            UdevEvent::Added { device_id, path } => {
                if let Err(err) = DrmNode::from_dev_id(device_id)
                    .map_err(DeviceAddError::DrmNode)
                    .and_then(|node| data.device_added(node, &path))
                {
                    error!("Skipping device {device_id}: {err}");
                }
            }
            UdevEvent::Changed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    data.device_changed(node)
                }
            }
            UdevEvent::Removed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    data.device_removed(node)
                }
            }
        })
        .unwrap();

    /*
     * Start XWayland if supported
     */
    #[cfg(feature = "xwayland")]
    state.start_xwayland();

    // (looked at every second at first, when the login screen is still going away, and after coming
    // back from another desktop; then now and then)
    state.backend_data.fresh = Instant::now();
    state.look_now_and_then();

    /*
     * And run our loop
     */

    let mut scene = 0u64;
    while state.running.load(Ordering::SeqCst) {
        // (each frame while something moves; else the loop sleeps longer: what wakes it is a
        // client, input, IPC or a screen's own timer, crate::redraw)
        let wait = if state.wm.animating() { 16 } else { 100 };
        // (a panic in a turn is caught: contain.rs)
        let turned = crate::contain::turn(|| {
        let result = event_loop.dispatch(Some(Duration::from_millis(wait)), &mut state);
        if let Err(e) = result {
            tracing::error!("the main loop can't go on: {e}");
            state.running.store(false, Ordering::SeqCst);
        } else {
            crate::watchdog::beat();
            #[cfg(feature = "cardtest")]
            crate::watchdog::pretend();
            #[cfg(feature = "cardtest")]
            state.pretend_udev();
            let own = Instant::now();
            let turn = crate::slow::span("the windows' own turn");
            let part = crate::part::span(7);
            let moving = state.wm_tick();
            drop(part);
            let part = crate::part::span(8);
            state.space.refresh();
            state.popups.cleanup();
            drop(part);
            let part = crate::part::span(9);
            // (resting screens drawn again when something said it changed, something moves, or
            // the windows, panels, focus or pointer aren't where they were: a change made some
            // way that said nothing (an X11 window mapped, a timer in the WM))
            let now = state.scene_sig();
            drop(part);
            crate::redraw::loop_stats(own.elapsed());
            let said = crate::redraw::take();
            let busy = said || moving || now != scene;
            if busy {
                scene = now;
                state.wake_resting();
            }
            drop(turn);
            let _slow = crate::slow::span("the apps written to");
            // (an app that can't be written to is the library's to close: never a reason to stop)
            let part = crate::part::span(10);
            if let Err(e) = display_handle.flush_clients() {
                tracing::warn!("the apps couldn't all be written to: {e}");
            }
            drop(part);
            crate::redraw::trace_loop(own.elapsed());
            let _part = crate::part::span(11);
            // (memory kept small: mem.rs)
            crate::mem::tick(busy);
            // (what captures were drawn on, let go once no one captures)
            crate::screencopy::sheets_rest();
        }
        });
        if turned.is_none() {
            crate::watchdog::beat();
            crate::redraw::dirty();
            // (a frame half done: each screen's state read again, and drawn)
            let _ = crate::contain::turn(|| {
                state.after_panic();
                state.set_up_again()
            });
        }
    }
    // (what follows is leaving: not a stuck loop)
    crate::watchdog::done();
    // (the screens in HDR told they're plain again: the login screen after this draws as one)
    state.hdr_leave();
}

impl AnvilState<UdevData> {
    /// HDR as a screen's settings have it: the screen told (or told it's plain again), and drawn
    /// that way from its next picture. `force`: told even when nothing changed here (set up anew,
    /// back from another session). Err: it was wanted and can't be
    fn hdr_sync(&mut self, name: &str, conf: &crate::config::OutputConf, force: bool) -> Result<(), String> {
        let Some(id) = self.space.outputs().find(|o| o.name() == name).and_then(|o| o.user_data().get::<UdevOutputId>().cloned()) else {
            // (off, or showing another screen's picture: no HDR of its own)
            if crate::hdr::on(name) {
                crate::hdr::set(name, None);
                crate::colorman::changed();
            }
            return Ok(());
        };
        let primary = self.backend_data.primary_gpu;
        let Some(d) = self.backend_data.backends.get_mut(&id.device_id) else { return Ok(()) };
        let Some(s) = d.surfaces.get_mut(&id.crtc) else { return Ok(()) };
        let dev = d.drm_output_manager.device().device_fd();
        let caps = s.hdr_caps.filter(|c| c.can());
        let asked = conf.hdr == Some(true);
        // (drawn by the card that shows it: the picture of its own is that card's)
        let own_card = s.render_node.is_none_or(|n| n == primary);
        let want = asked && caps.is_some() && own_card;
        let was = crate::hdr::shown(name);
        let told = if want == s.hdr && !force {
            Ok(())
        } else if !want && !s.hdr && !crate::hdr::sent(dev, s.connector) {
            Ok(())
        } else {
            crate::hdr::send(dev, s.connector, caps.as_ref().filter(|_| want))
        };
        let r = match told {
            Ok(()) => {
                if s.hdr != want {
                    info!("{name}: HDR {}", if want { "on" } else { "off" });
                }
                s.hdr = want;
                Ok(())
            }
            Err(e) => {
                s.hdr = false;
                Err(format!("{name}: HDR couldn't be switched: {e}"))
            }
        };
        let now = caps.filter(|_| s.hdr).map(|c| (c, crate::hdr::white(conf.hdr_brightness, &c)));
        if now != was {
            crate::hdr::set(name, now);
            crate::colorman::changed();
            crate::redraw::dirty();
        }
        r?;
        if asked && caps.is_none() {
            return Err(format!("{name}: this screen doesn't take HDR (or HDR is off in the screen's own menu)"));
        }
        if asked && !own_card {
            return Err(format!("{name}: no HDR on a screen that another graphics card draws for"));
        }
        Ok(())
    }

    /// back from another session: the screens in HDR told again
    fn hdr_again(&mut self) {
        let names: Vec<String> = self.space.outputs().map(|o| o.name()).filter(|n| crate::hdr::on(n)).collect();
        for n in names {
            let conf = self.wm.config.output.get(&n).cloned().unwrap_or_default();
            if let Err(e) = self.hdr_sync(&n, &conf, true) {
                warn!("{e}");
            }
        }
    }

    /// leaving: every screen in HDR told it's plain again
    fn hdr_leave(&mut self) {
        for d in self.backend_data.backends.values_mut() {
            let dev = d.drm_output_manager.device().device_fd();
            for s in d.surfaces.values_mut().filter(|s| s.hdr) {
                if let Err(e) = crate::hdr::send(dev, s.connector, None) {
                    warn!("hdr: a screen couldn't be told it's plain again: {e}");
                }
                s.hdr = false;
            }
        }
    }
}

impl DrmLeaseHandler for AnvilState<UdevData> {
    fn drm_lease_state(&mut self, node: DrmNode) -> &mut DrmLeaseState {
        self.backend_data
            .backends
            .get_mut(&node)
            .unwrap()
            .leasing_global
            .as_mut()
            .unwrap()
    }

    // (a card unplugged: what its apps still have of it ends without it)
    fn drm_lease_there(&self, node: DrmNode) -> bool {
        self.backend_data.backends.get(&node).is_some_and(|b| b.leasing_global.is_some())
    }

    fn lease_request(
        &mut self,
        node: DrmNode,
        request: DrmLeaseRequest,
    ) -> Result<DrmLeaseBuilder, LeaseRejected> {
        let backend = self
            .backend_data
            .backends
            .get(&node)
            .ok_or(LeaseRejected::default())?;

        let drm_device = backend.drm_output_manager.device();
        let mut builder = DrmLeaseBuilder::new(drm_device);
        for conn in request.connectors {
            if let Some((_, crtc)) = backend
                .non_desktop_connectors
                .iter()
                .find(|(handle, _)| *handle == conn)
            {
                builder.add_connector(conn);
                builder.add_crtc(*crtc);
                let planes = drm_device.planes(crtc).map_err(LeaseRejected::with_cause)?;
                let (primary_plane, primary_plane_claim) = planes
                    .primary
                    .iter()
                    .find_map(|plane| {
                        drm_device
                            .claim_plane(plane.handle, *crtc)
                            .map(|claim| (plane, claim))
                    })
                    .ok_or_else(LeaseRejected::default)?;
                builder.add_plane(primary_plane.handle, primary_plane_claim);
                if let Some((cursor, claim)) = planes.cursor.iter().find_map(|plane| {
                    drm_device
                        .claim_plane(plane.handle, *crtc)
                        .map(|claim| (plane, claim))
                }) {
                    builder.add_plane(cursor.handle, claim);
                }
            } else {
                tracing::warn!(?conn, "Lease requested for desktop connector, denying request");
                return Err(LeaseRejected::default());
            }
        }

        Ok(builder)
    }

    fn new_active_lease(&mut self, node: DrmNode, lease: DrmLease) {
        if let Some(backend) = self.backend_data.backends.get_mut(&node) {
            backend.active_leases.push(lease);
        }
    }

    fn lease_destroyed(&mut self, node: DrmNode, lease: u32) {
        let Some(backend) = self.backend_data.backends.get_mut(&node) else { return };
        backend.active_leases.retain(|l| l.id() != lease);
    }
}

delegate_drm_lease!(AnvilState<UdevData>);

impl DrmSyncobjHandler for AnvilState<UdevData> {
    fn drm_syncobj_state(&mut self) -> Option<&mut DrmSyncobjState> {
        self.backend_data.syncobj_state.as_mut()
    }
}
smithay::delegate_drm_syncobj!(AnvilState<UdevData>);

pub type RenderSurface = GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, Option<OutputPresentationFeedback>>;

pub type GbmDrmCompositor = DrmCompositor<
    GbmAllocator<DrmDeviceFd>,
    GbmDevice<DrmDeviceFd>,
    Option<OutputPresentationFeedback>,
    DrmDeviceFd,
>;

struct SurfaceData {
    dh: DisplayHandle,
    lh: smithay::reexports::calloop::LoopHandle<'static, AnvilState<UdevData>>,
    device_id: DrmNode,
    render_node: Option<DrmNode>,
    global: Option<GlobalId>,
    drm_output: DrmOutput<
        GbmAllocator<DrmDeviceFd>,
        GbmFramebufferExporter<DrmDeviceFd>,
        Option<OutputPresentationFeedback>,
        DrmDeviceFd,
    >,
    disable_direct_scanout: bool,
    #[cfg(feature = "debug")]
    fps: fps_ticker::Fps,
    #[cfg(feature = "debug")]
    fps_element: Option<FpsElement<MultiTexture>>,
    dmabuf_feedback: Option<SurfaceDmabufFeedback>,
    last_presentation_time: Option<Time<Monotonic>>,
    vblank_throttle_timer: Option<RegistrationToken>,
    /// resting (crate::redraw): the timer of its next look. Any pass takes it away first, so a
    /// screen never has two chains of passes
    idle_timer: Option<RegistrationToken>,
    /// this pass is the resting screen's own look (one that draws = a missed wake, redraw::missed)
    looking: bool,
    /// a picture was handed to the screen and its refresh hasn't come: nothing is drawn till it
    /// has (since when: one that never comes is given up after a while)
    flip: Option<Instant>,
    /// since when a picture handed over has been waiting to hear of its refresh at all (kept when
    /// `flip` is given up): see `refresh_never_came`
    owed: Option<Instant>,
    /// a pass drew nothing: the screen waits for when its next refresh would be before it looks
    /// again, so it's looked at once a refresh at most whatever happens meanwhile
    est_timer: Option<RegistrationToken>,
    /// something changed while it waited for the reckoned refresh: looked at when that comes
    again: bool,
    /// passes for an app's late picture since the last refresh that drew nothing (redraw::early)
    early: u8,
    /// this pass is one of those
    early_now: bool,
    /// a pass waits for the loop's turn to end
    queued: bool,
    /// the last real refresh: when it was heard of, and the screen's own count
    last_vblank: Option<(Instant, u64)>,
    /// frames turned down one after the other (frame_refused)
    refused: u32,
    /// the screen's plug, and when the screen follows its frames (variable refresh rate)
    connector: connector::Handle,
    vrr: crate::config::Vrr,
    /// whether screen and card can at all, asked once (None: not asked yet)
    vrr_can: Option<bool>,
    /// what the screen says it can in HDR (None: nothing), and that it's been put in it
    hdr_caps: Option<crate::hdr::Caps>,
    hdr: bool,
}

impl SurfaceData {
    /// Variable refresh rate as the settings have it for what's on the screen now: on while a
    /// fullscreen window is there ("fullscreen"), always ("on"), or never. Takes effect with the
    /// next picture. A screen or card that can't is asked once and left alone after
    fn vrr_sync(&mut self, output: &Output) {
        use crate::config::Vrr;
        use smithay::backend::drm::VrrSupport;
        let want = match self.vrr {
            Vrr::Off => false,
            Vrr::On => true,
            Vrr::Fullscreen => output.user_data().get::<crate::shell::FullscreenSurface>().and_then(|f| f.get()).is_some(),
        };
        let now = self.drm_output.with_compositor(|c| c.vrr_enabled());
        if want == now || (want && self.vrr_can == Some(false)) {
            return;
        }
        let conn = self.connector;
        let always = self.vrr == Vrr::On;
        let r = self.drm_output.with_compositor(|c| {
            if !want {
                return c.use_vrr(false).map(|()| true).map_err(|e| e.to_string());
            }
            match c.vrr_supported(conn) {
                Ok(VrrSupport::Supported) => c.use_vrr(true).map(|()| true).map_err(|e| e.to_string()),
                // (HDMI: switching it blanks the screen for a moment. Done for "on", once; not each
                // time a game goes fullscreen)
                Ok(VrrSupport::RequiresModeset) if always => c.use_vrr(true).map(|()| true).map_err(|e| e.to_string()),
                Ok(_) => Ok(false),
                Err(e) => Err(e.to_string()),
            }
        });
        match r {
            Ok(true) => {
                self.vrr_can = Some(true);
                info!("{}: variable refresh rate {}", output.name(), if want { "on" } else { "off" });
            }
            Ok(false) => {
                self.vrr_can = Some(false);
                info!("{}: no variable refresh rate here (the screen or its cable can't, or it's off in the screen's own menu)", output.name());
            }
            Err(e) => {
                self.vrr_can = Some(false);
                warn!("{}: variable refresh rate couldn't be switched: {e}", output.name());
            }
        }
    }

    /// A picture was handed to the screen and its refresh was never told of (a driver that lost
    /// it, a card that was reset): the library goes on taking that picture for "on its way", every
    /// later one waits behind it, and nothing says so: the screen stood still on its last picture
    /// while everything else went on, until it was switched off and on. After a few seconds it's
    /// taken for shown and the screen's state is read again. (One that was only late: the next
    /// picture is turned down as "busy" and tried again, frame_refused.)
    fn refresh_never_came(&mut self) {
        if !self.owed.is_some_and(|t| t.elapsed() > FLIP_GONE) {
            return;
        }
        self.owed = None;
        warn!("a screen's refresh was never told of: its picture is taken for shown, and it's drawn again");
        self.taken_for_shown();
        if let Err(e) = self.drm_output.with_compositor(|c| c.reset_state()) {
            warn!("that screen's state couldn't be read: {e}");
        }
    }

    /// whatever picture is on its way counts as shown: the next one isn't kept waiting behind it
    fn taken_for_shown(&mut self) {
        self.drm_output.with_compositor(|c| {
            let _ = c.frame_submitted();
        });
    }
}

impl Drop for SurfaceData {
    fn drop(&mut self) {
        if let Some(global) = self.global.take() {
            crate::state::retire_global(&self.dh, &self.lh, global);
        }
    }
}

struct BackendData {
    surfaces: HashMap<crtc::Handle, SurfaceData>,
    non_desktop_connectors: Vec<(connector::Handle, crtc::Handle)>,
    leasing_global: Option<DrmLeaseState>,
    active_leases: Vec<DrmLease>,
    drm_output_manager: DrmOutputManager<
        GbmAllocator<DrmDeviceFd>,
        GbmFramebufferExporter<DrmDeviceFd>,
        Option<OutputPresentationFeedback>,
        DrmDeviceFd,
    >,
    drm_scanner: DrmScanner,
    render_node: Option<DrmNode>,
    registration_token: RegistrationToken,
}

/// drawn by the processor: no graphics driver that draws (said once in the log, and to the shell)
pub static SOFTWARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Debug, thiserror::Error)]
enum DeviceAddError {
    #[error("Failed to open device using libseat: {0}")]
    DeviceOpen(libseat::Error),
    #[error("Failed to initialize drm device: {0}")]
    DrmDevice(DrmError),
    #[error("Failed to initialize gbm device: {0}")]
    GbmDevice(std::io::Error),
    #[error("Failed to access drm node: {0}")]
    DrmNode(CreateDrmNodeError),
    #[error("Failed to add device to GpuManager: {0}")]
    AddNode(egl::Error),
    #[error("The device has no render node")]
    NoRenderNode,
    #[error("Primary GPU is missing")]
    PrimaryGpuMissing,
}

fn get_surface_dmabuf_feedback(
    primary_gpu: DrmNode,
    render_node: Option<DrmNode>,
    scanout_node: DrmNode,
    gpus: &mut GpuManager<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>,
    surface: &DrmSurface,
) -> Option<SurfaceDmabufFeedback> {
    let primary_formats = gpus.single_renderer(&primary_gpu).ok()?.dmabuf_formats();
    let render_formats = if let Some(render_node) = render_node {
        gpus.single_renderer(&render_node).ok()?.dmabuf_formats()
    } else {
        FormatSet::default()
    };

    let all_render_formats = primary_formats
        .iter()
        .chain(render_formats.iter())
        .copied()
        .collect::<FormatSet>();

    let planes = surface.planes().clone();

    // We limit the scan-out tranche to formats we can also render from
    // so that there is always a fallback render path available in case
    // the supplied buffer can not be scanned out directly
    let planes_formats = surface
        .plane_info()
        .formats
        .iter()
        .copied()
        .chain(planes.overlay.into_iter().flat_map(|p| p.formats))
        .collect::<FormatSet>()
        .intersection(&all_render_formats)
        .copied()
        .collect::<FormatSet>();

    let builder = DmabufFeedbackBuilder::new(primary_gpu.dev_id(), primary_formats);
    let render_feedback = if let Some(render_node) = render_node {
        builder
            .clone()
            .add_preference_tranche(render_node.dev_id(), None, render_formats.clone())
            .build()
            .unwrap()
    } else {
        builder.clone().build().unwrap()
    };

    let scanout_feedback = builder
        .add_preference_tranche(
            surface.device_fd().dev_id().unwrap(),
            Some(zwp_linux_dmabuf_feedback_v1::TrancheFlags::Scanout),
            planes_formats,
        )
        .add_preference_tranche(scanout_node.dev_id(), None, render_formats)
        .build()
        .unwrap();

    Some(SurfaceDmabufFeedback {
        render_feedback,
        scanout_feedback,
    })
}

impl AnvilState<UdevData> {
    /// whether something on `output` moves by itself, so a pass that drew nothing still looks
    /// again next refresh: the WM's animations, an animated pointer, a commit held for a time
    /// (commit-timing: let through only by a pass at or after it)
    fn keeps_moving(&self, output: &Output) -> bool {
        if self.wm.animating() {
            return true;
        }
        // (an animated pointer: only the screen it's on; every other one was looked at each
        // frame for it (#421). Asked of the pictures for this screen's scale, the ones the pass
        // draws: asked of the 100 % ones, a pointer that only moves in its bigger sizes stood
        // still on a 200 % screen once that rested (#946))
        let cscale = output.current_scale().integer_scale().max(1) as u32;
        if !self.extras.pointer_away
            && matches!(&self.cursor_status, CursorImageStatus::Named(icon) if self.backend_data.pointer_image.animated(icon.name(), cscale))
            && self.space.output_geometry(output).is_some_and(|g| g.to_f64().contains(self.pointer.current_location()))
        {
            return true;
        }
        self.commits_held(output)
    }

    /// Something may look different (crate::redraw): a resting screen is drawn when this turn of
    /// the loop ends; one that waits for its refresh (a real one, or a reckoned one after a pass
    /// that drew nothing) is looked at when that comes. Each event drew every resting screen at
    /// once and they rested again: 2000 passes a second on a 240 Hz screen while the mouse moved
    /// on the other, and each of them told its apps to draw
    pub fn wake_resting(&mut self) {
        let mut todo = Vec::new();
        let fresh: Vec<UdevOutputId> = self.space.outputs().filter(|o| crate::redraw::fresh_take(o)).filter_map(|o| o.user_data().get::<UdevOutputId>().copied()).collect();
        for (node, dev) in self.backend_data.backends.iter_mut() {
            for (crtc, s) in dev.surfaces.iter_mut() {
                if let Some(t) = s.idle_timer.take() {
                    self.handle.remove(t);
                    todo.push((*node, *crtc));
                } else if s.est_timer.is_some() {
                    s.again = true;
                    if crate::redraw::early(fresh.contains(&UdevOutputId { device_id: *node, crtc: *crtc }), s.early) {
                        s.early_now = true;
                        todo.push((*node, *crtc));
                    }
                } else if s.flip.is_some_and(|t| t.elapsed() > FLIP_LOST) {
                    // (a refresh that never came: the screen was taken away meanwhile)
                    s.flip = None;
                    todo.push((*node, *crtc));
                }
            }
        }
        // (now, in this turn of the loop, whose end this is: everything that came in is seen to, and
        // the apps are written to next. Queued for when the loop is idle, it waited for whatever
        // event came next, a tenth of a second on a still desktop: #141)
        for (node, crtc) in todo {
            self.pass(node, crtc);
        }
    }

    /// a pass for this screen when the loop's turn ends: after everything that's come in by then
    /// (an app's frame that arrived with the refresh is in the picture), and once however often
    /// it's asked for
    fn queue_pass(&mut self, node: DrmNode, crtc: crtc::Handle) {
        let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) else { return };
        if std::mem::replace(&mut s.queued, true) {
            return;
        }
        self.handle.insert_idle(move |data| {
            if let Some(s) = data.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                s.queued = false;
            }
            data.pass(node, crtc);
        });
    }

    /// A pass in step with the screen: not while a picture waits for its refresh (the pass that
    /// follows the refresh has what's changed since), and for the refresh that comes next
    fn pass(&mut self, node: DrmNode, crtc: crtc::Handle) {
        let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) else { return };
        if s.flip.is_some_and(|t| t.elapsed() <= FLIP_LOST) {
            return;
        }
        s.flip = None;
        s.refresh_never_came();
        let last = s.last_presentation_time;
        let target = self.next_refresh(node, crtc, last);
        self.render_surface(node, crtc, target);
    }

    /// when this screen's next refresh is due, reckoned from its last one
    fn next_refresh(&self, node: DrmNode, crtc: crtc::Handle, last: Option<Time<Monotonic>>) -> Time<Monotonic> {
        let now = self.clock.now();
        let frame = self.space.outputs().chain(self.backend_data.mirrors.iter().map(|(o, _)| o))
            .find(|o| o.user_data().get::<UdevOutputId>() == Some(&UdevOutputId { device_id: node, crtc }))
            .and_then(|o| o.current_mode())
            .map(|m| Duration::from_secs_f64(1_000f64 / m.refresh.max(1) as f64))
            .unwrap_or(Duration::from_millis(16));
        now + until_refresh(last.map(|l| Time::elapsed(&l, now)), frame)
    }

    fn device_added(&mut self, node: DrmNode, path: &Path) -> Result<(), DeviceAddError> {
        // Try to open the device
        let fd = self
            .backend_data
            .session
            .open(
                path,
                OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
            )
            .map_err(DeviceAddError::DeviceOpen)?;

        let fd = DrmDeviceFd::new(DeviceFd::from(fd));

        let (drm, notifier) = DrmDevice::new(fd.clone(), true).map_err(DeviceAddError::DrmDevice)?;
        let gbm = GbmDevice::new(fd).map_err(DeviceAddError::GbmDevice)?;

        let registration_token = self
            .handle
            .insert_source(
                notifier,
                move |event, metadata, data: &mut AnvilState<_>| match event {
                    DrmEvent::VBlank(crtc) => {
                        profiling::scope!("vblank", &format!("{crtc:?}"));
                        data.frame_finish(node, crtc, metadata);
                    }
                    DrmEvent::Error(error) => {
                        error!("{:?}", error);
                    }
                },
            )
            .unwrap();

        let mut try_initialize_gpu = || {
            let display = unsafe { EGLDisplay::new(gbm.clone()).map_err(DeviceAddError::AddNode)? };
            let egl_device = EGLDevice::device_for_display(&display).map_err(DeviceAddError::AddNode)?;

            // (no graphics driver that draws: a virtual machine without 3D, a card whose driver or
            // firmware isn't there. Drawn by the processor then (Mesa's llvmpipe), on the card's own
            // node: slower, but a desktop. Refused, the login screen just came back, nothing said)
            if egl_device.is_software() {
                // (a second card with nothing but outputs, a USB dock's say: the main card draws for it. Taken
                // as the machine's own, glass and blur went off on every screen)
                // (only where the main card can make pictures any card can read; else this one's drawn by
                // the processor)
                let main = self.backend_data.primary_gpu;
                let shares = !self.backend_data.backends.is_empty()
                    && self.backend_data.gpus.single_renderer(&main).is_ok_and(|mut r| r.as_mut().egl_context().dmabuf_render_formats().iter().any(|f| f.modifier == Modifier::Linear));
                if shares {
                    return Err(DeviceAddError::NoRenderNode);
                }
                if !SOFTWARE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    warn!("This graphics card has no driver that draws (a virtual machine without 3D, or a missing driver or firmware): Bedrock draws on the processor, which is slower");
                }
            }

            let render_node = egl_device.try_get_render_node().ok().flatten().unwrap_or(node);
            self.backend_data
                .gpus
                .as_mut()
                .add_node(render_node, gbm.clone())
                .map_err(DeviceAddError::AddNode)?;
            // (a card whose GL can't start: only its renderer says so, and that ended the session)
            if let Err(e) = self.backend_data.gpus.single_renderer(&render_node) {
                warn!("{node:?}: it can't draw: {e}");
                self.backend_data.gpus.as_mut().remove_node(&render_node);
                return Err(DeviceAddError::NoRenderNode);
            }

            std::result::Result::<DrmNode, DeviceAddError>::Ok(render_node)
        };

        let render_node = try_initialize_gpu()
            .inspect_err(|err| {
                warn!(?err, "failed to initialize gpu");
            })
            .ok();

        let allocator = render_node
            .is_some()
            .then(|| GbmAllocator::new(gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT))
            .or_else(|| {
                self.backend_data
                    .backends
                    .get(&self.backend_data.primary_gpu)
                    .or_else(|| {
                        self.backend_data
                            .backends
                            .values()
                            .find(|backend| backend.render_node == Some(self.backend_data.primary_gpu))
                    })
                    .map(|backend| backend.drm_output_manager.allocator().clone())
            })
            .ok_or(DeviceAddError::PrimaryGpuMissing)?;

        let framebuffer_exporter = GbmFramebufferExporter::new(gbm.clone(), render_node);

        let color_formats = if std::env::var("ANVIL_DISABLE_10BIT").is_ok() {
            SUPPORTED_FORMATS_8BIT_ONLY
        } else {
            SUPPORTED_FORMATS
        };
        let mut renderer = self
            .backend_data
            .gpus
            .single_renderer(&render_node.unwrap_or(self.backend_data.primary_gpu))
            .map_err(|_| DeviceAddError::PrimaryGpuMissing)?;
        let render_formats = renderer
            .as_mut()
            .egl_context()
            .dmabuf_render_formats()
            .iter()
            .filter(|format| render_node.is_some() || format.modifier == Modifier::Linear)
            .copied()
            .collect::<FormatSet>();

        let drm_output_manager = DrmOutputManager::new(
            drm,
            allocator,
            framebuffer_exporter,
            Some(gbm),
            color_formats.iter().copied(),
            render_formats,
        );

        self.backend_data.backends.insert(
            node,
            BackendData {
                registration_token,
                drm_output_manager,
                drm_scanner: DrmScanner::new(),
                non_desktop_connectors: Vec::new(),
                render_node,
                surfaces: HashMap::new(),
                leasing_global: DrmLeaseState::new::<AnvilState<UdevData>>(&self.display_handle, &node)
                    .inspect_err(|err| {
                        warn!(?err, "Failed to initialize drm lease global for: {}", node);
                    })
                    .ok(),
                active_leases: Vec::new(),
            },
        );

        self.device_changed(node);

        Ok(())
    }

    fn connector_connected(&mut self, node: DrmNode, connector: connector::Info, crtc: crtc::Handle) {
        let _slow = crate::slow::span("a screen set up");
        let output_name = port_name(&self.backend_data.backends, node, &connector);
        let device = if let Some(device) = self.backend_data.backends.get_mut(&node) {
            device
        } else {
            return;
        };

        let render_node = device.render_node.unwrap_or(self.backend_data.primary_gpu);
        // (the card that draws is gone, or can't be drawn with just now: this screen isn't set up
        // (it's tried again when the screens next change); it used to end the session)
        let mut renderer = match self.backend_data.gpus.single_renderer(&render_node) {
            Ok(r) => r,
            Err(e) => {
                warn!("{output_name} can't be set up, the card that draws isn't there: {e}");
                return;
            }
        };

        info!(?crtc, "Trying to setup connector {}", output_name,);

        let drm_device = device.drm_output_manager.device();

        let non_desktop = drm_device
            .get_properties(connector.handle())
            .ok()
            .and_then(|props| {
                let (info, value) = props
                    .into_iter()
                    .filter_map(|(handle, value)| {
                        let info = drm_device.get_property(handle).ok()?;

                        Some((info, value))
                    })
                    .find(|(info, _)| info.name().to_str() == Ok("non-desktop"))?;

                info.value_type().convert_value(value).as_boolean()
            })
            .unwrap_or(false);

        let display_info = display_info::for_connector(drm_device, connector.handle());

        let make = display_info
            .as_ref()
            .and_then(|info| info.make())
            .unwrap_or_else(|| "Unknown".into());

        let model = display_info
            .as_ref()
            .and_then(|info| info.model())
            .unwrap_or_else(|| "Unknown".into());

        if non_desktop {
            info!("Connector {} is non-desktop, setting up for leasing", output_name);
            device.non_desktop_connectors.push((connector.handle(), crtc));
            if let Some(lease_state) = device.leasing_global.as_mut() {
                lease_state.add_connector::<AnvilState<UdevData>>(
                    connector.handle(),
                    output_name,
                    format!("{} {}", make, model),
                );
            }
        } else {
            // (your settings for this screen: [output.NAME] in config.toml)
            let conf = self.wm.config.output.get(&output_name).cloned().unwrap_or_default();
            if conf.enabled == Some(false) && !self.backend_data.lit.contains(&output_name) {
                info!("Connector {} is turned off in the settings", output_name);
                return;
            }
            // (no modes yet: set up at the next scan that brings some. modes()[0] of none ended
            // the session (#495))
            if connector.modes().is_empty() {
                warn!("{}: no modes yet, left till it has some", output_name);
                return;
            }
            let preferred = connector
                .modes()
                .iter()
                .position(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
                .unwrap_or(0);
            // (the mode asked for: that size, at the rate nearest the one given, else its fastest)
            let mode_id = conf
                .mode_wanted()
                .and_then(|(w, h, rate)| {
                    connector
                        .modes()
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| m.size() == (w as u16, h as u16))
                        .min_by_key(|(_, m)| {
                            let r = WlMode::from(**m).refresh;
                            match rate {
                                Some(want) => (r - want).abs(),
                                None => -r,
                            }
                        })
                        .map(|(i, _)| i)
                })
                .unwrap_or(preferred);

            // (HDMI scaling: before the mode is set, so the picture comes up at its size)
            match crate::underscan::apply(drm_device, connector.handle(), &output_name) {
                Ok(Some(b)) if b.h > 0 || b.v > 0 => info!("{}: HDMI scaling, borders of {} x {}", output_name, b.h, b.v),
                Ok(_) => {}
                Err(e) => warn!("{}: HDMI scaling couldn't be set: {}", output_name, e),
            }

            let drm_mode = connector.modes()[mode_id];
            let wl_mode = WlMode::from(drm_mode);
            // (set to show another screen: no screen of its own in the layout, nothing told about it)
            let mirror = conf.mirror_of().filter(|m| *m != output_name && !self.backend_data.alone.contains(&output_name)).map(String::from);
            info!("{}: {}x{}@{:.3}", output_name, wl_mode.size.w, wl_mode.size.h, wl_mode.refresh as f64 / 1000.0);

            let (phys_w, phys_h) = connector.size().unwrap_or((0, 0));
            let output = Output::new(
                output_name,
                PhysicalProperties {
                    size: (phys_w as i32, phys_h as i32).into(),
                    subpixel: connector.subpixel().into(),
                    make,
                    model,
                },
            );
            let global = mirror.is_none().then(|| output.create_global::<AnvilState<UdevData>>(&self.display_handle));

            // (where it is: as set, else right of the others)
            let x = self
                .space
                .outputs()
                .filter_map(|o| self.space.output_geometry(o))
                .map(|g| g.loc.x + g.size.w)
                .max()
                .unwrap_or(0);
            let position = conf.position.map(|[x, y]| crate::places::sane(x, y)).unwrap_or((x, 0)).into();
            let transform = conf.transform();
            let scale = conf.scale_wanted().map(|s| {
                if s.fract() == 0.0 { smithay::output::Scale::Integer(s as i32) } else { smithay::output::Scale::Fractional(s) }
            });

            // (the screen's own preferred mode, as Displays' list says: the one picked in
            // settings was called preferred here alone (#503))
            output.set_preferred(WlMode::from(connector.modes()[preferred]));
            output.change_current_state(Some(wl_mode), Some(transform), scale, Some(position));
            match &mirror {
                None => self.space.map_output(&output, position),
                Some(m) => {
                    info!("{}: shows {}", output.name(), m);
                    self.backend_data.mirrors.push((output.clone(), m.clone()));
                }
            }

            output.user_data().insert_if_missing(|| UdevOutputId {
                crtc,
                device_id: node,
            });

            #[cfg(feature = "debug")]
            let fps_element = self.backend_data.fps_texture.clone().map(FpsElement::new);

            let driver = match drm_device.get_driver() {
                Ok(driver) => driver,
                Err(err) => {
                    warn!("Failed to query drm driver: {}", err);
                    // (taken off again: mapped but never drawn, a phantom screen windows and the
                    // pointer could go to (#6))
                    self.space.unmap_output(&output);
                    self.backend_data.mirrors.retain(|(o, _)| o != &output);
                    if let Some(g) = global {
                        crate::state::retire_global(&self.display_handle, &self.handle, g);
                    }
                    return;
                }
            };

            let mut planes = match drm_device.planes(&crtc) {
                Ok(planes) => planes,
                Err(err) => {
                    warn!("Failed to query crtc planes: {}", err);
                    // (taken off again: mapped but never drawn, a phantom screen windows and the
                    // pointer could go to (#6))
                    self.space.unmap_output(&output);
                    self.backend_data.mirrors.retain(|(o, _)| o != &output);
                    if let Some(g) = global {
                        crate::state::retire_global(&self.display_handle, &self.handle, g);
                    }
                    return;
                }
            };

            // Using an overlay plane on a nvidia card breaks
            if driver.name().to_string_lossy().to_lowercase().contains("nvidia")
                || driver
                    .description()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains("nvidia")
            {
                planes.overlay = vec![];
            }

            // (the login screen's pointer taken off: a virtual machine's card keeps it out of the
            // list of layers, so it stayed in the middle of the desktop)
            #[allow(deprecated)]
            let _ = drm_device.set_cursor(crtc, None::<&smithay::reexports::drm::control::dumbbuffer::DumbBuffer>);
            let asked = Instant::now();
            let drm_output = match device
                .drm_output_manager
                .initialize_output::<_, OutputRenderElements<UdevRenderer<'_>, WindowRenderElement<UdevRenderer<'_>>>>(
                    crtc,
                    drm_mode,
                    &[connector.handle()],
                    &output,
                    Some(planes),
                    &mut renderer,
                    &DrmOutputRenderElements::default(),
                ) {
                Ok(drm_output) => drm_output,
                Err(err) => {
                    warn!("Failed to initialize drm output: {}", err);
                    // (taken off again: mapped but never drawn, a phantom screen windows and the
                    // pointer could go to (#6))
                    self.space.unmap_output(&output);
                    self.backend_data.mirrors.retain(|(o, _)| o != &output);
                    if let Some(g) = global {
                        crate::state::retire_global(&self.display_handle, &self.handle, g);
                    }
                    return;
                }
            };

            // (a login screen on Wayland stays some seconds beside the desktop it started, and the
            // kernel let nobody else at the screen until it was gone: set up again after that, or
            // it could stay dark)
            let waited = asked.elapsed();
            // (only then: a TV slow to wake, or a mode that takes its time, later on had every screen
            // of the card go dark and be set up again, a running game's too)
            if waited > Duration::from_secs(1) && self.backend_data.fresh.elapsed() < Duration::from_secs(32) {
                warn!("{}: the screen was held by something else for {:.1} s (the login screen?): set up again in a moment", output.name(), waited.as_secs_f32());
                self.handle
                    .insert_source(Timer::from_duration(Duration::from_millis(700)), |_, _, data| {
                        data.set_up_again();
                        TimeoutAction::Drop
                    })
                    .ok();
            }

            let disable_direct_scanout = std::env::var("ANVIL_DISABLE_DIRECT_SCANOUT").is_ok();

            let dmabuf_feedback = drm_output.with_compositor(|compositor| {
                compositor.set_debug_flags(self.backend_data.debug_flags);

                get_surface_dmabuf_feedback(
                    self.backend_data.primary_gpu,
                    device.render_node,
                    node,
                    &mut self.backend_data.gpus,
                    compositor.surface(),
                )
            });

            let surface = SurfaceData {
                dh: self.display_handle.clone(),
                lh: self.handle.clone(),
                device_id: node,
                render_node: device.render_node,
                global,
                drm_output,
                disable_direct_scanout,
                #[cfg(feature = "debug")]
                fps: fps_ticker::Fps::default(),
                #[cfg(feature = "debug")]
                fps_element,
                dmabuf_feedback,
                last_presentation_time: None,
                vblank_throttle_timer: None,
                idle_timer: None,
                looking: false,
                flip: None,
                owed: None,
                est_timer: None,
                again: false,
                early: 0,
                early_now: false,
                queued: false,
                last_vblank: None,
                refused: 0,
                connector: connector.handle(),
                vrr: self.wm.config.output.get(&output.name()).map(|c| c.vrr_mode()).unwrap_or_default(),
                vrr_can: None,
                hdr_caps: crate::hdr::caps_of(device.drm_output_manager.device().device_fd(), connector.handle()),
                hdr: false,
            };

            device.surfaces.insert(crtc, surface);
            // (HDR as its settings have it; and a screen left in HDR by a session before this
            // one, with none set here, told it's plain again)
            let name = output.name();
            self.handle.insert_idle(move |state| {
                let conf = state.wm.config.output.get(&name).cloned().unwrap_or_default();
                if let Err(e) = state.hdr_sync(&name, &conf, false) {
                    warn!("{e}");
                }
            });
            // kick-off rendering
            self.handle.insert_idle(move |state| {
                state.render_surface(node, crtc, state.clock.now());
            });
        }
    }

    fn connector_disconnected(&mut self, node: DrmNode, connector: connector::Info, crtc: crtc::Handle) {
        let _slow = crate::slow::span("a screen let go");
        let device = if let Some(device) = self.backend_data.backends.get_mut(&node) {
            device
        } else {
            return;
        };

        if let Some(pos) = device
            .non_desktop_connectors
            .iter()
            .position(|(handle, _)| *handle == connector.handle())
        {
            let _ = device.non_desktop_connectors.remove(pos);
            if let Some(leasing_state) = device.leasing_global.as_mut() {
                leasing_state.withdraw_connector(connector.handle());
            }
        } else {
            device.surfaces.remove(&crtc);
            let output = self
                .space
                .outputs()
                .find(|o| {
                    o.user_data()
                        .get::<UdevOutputId>()
                        .map(|id| id.device_id == node && id.crtc == crtc)
                        .unwrap_or(false)
                })
                .cloned()
                .or_else(|| {
                    self.backend_data.mirrors.iter().map(|(o, _)| o).find(|o| {
                        o.user_data().get::<UdevOutputId>().map(|id| id.device_id == node && id.crtc == crtc).unwrap_or(false)
                    }).cloned()
                });
            // (one showing another: no longer)
            if let Some(o) = &output {
                self.backend_data.mirrors.retain(|(m, _)| m != o);
            }

            if let Some(output) = output {
                // (its panels told they're closed, as the protocol has it: the shell's and the
                // video wallpaper's surfaces on it were left waiting on a screen that's gone)
                close_layers(&output);
                // (its night light let go, the client told: kept, the same screen plugged in again
                // refused a new one while the old lived on (#244))
                self.gamma.ramps.remove(&output.name());
                if let Some(c) = self.gamma.active.remove(&output.name()) {
                    c.failed();
                }
                // (and its HDR picture: apps are told what's left to draw for)
                if crate::hdr::on(&output.name()) {
                    crate::hdr::set(&output.name(), None);
                    crate::colorman::changed();
                }
                self.space.unmap_output(&output);
            }
        }

        let render_node = device.render_node.unwrap_or(self.backend_data.primary_gpu);
        // (no card to draw with: nothing to put right, and no reason to end the session)
        if let Ok(mut renderer) = self.backend_data.gpus.single_renderer(&render_node) {
            let _ = device.drm_output_manager.try_to_restore_modifiers::<_, OutputRenderElements<
                UdevRenderer<'_>,
                WindowRenderElement<UdevRenderer<'_>>,
            >>(
                &mut renderer,
                // FIXME: For a flicker free operation we should return the actual elements for this output..
                // Instead we just use black to "simulate" a modeset :)
                &DrmOutputRenderElements::default(),
            );
        }
        // (the screens left have their ten seconds from now: one that was being refused beside this one
        // ended the session the moment this one went)
        for s in self.backend_data.backends.values_mut().flat_map(|d| d.surfaces.values_mut()) {
            s.refused = 0;
        }
    }

    fn device_changed(&mut self, node: DrmNode) {
        let _slow = crate::slow::span("the screens looked at");
        let device = if let Some(device) = self.backend_data.backends.get_mut(&node) {
            device
        } else {
            return;
        };

        let scan_result = match device
            .drm_scanner
            .scan_connectors(device.drm_output_manager.device())
        {
            Ok(scan_result) => scan_result,
            Err(err) => {
                tracing::warn!(?err, "Failed to scan connectors");
                return;
            }
        };

        for event in scan_result {
            match event {
                DrmScanEvent::Connected {
                    connector,
                    crtc: Some(crtc),
                } => {
                    self.connector_connected(node, connector, crtc);
                }
                DrmScanEvent::Disconnected {
                    connector,
                    crtc: Some(crtc),
                } => {
                    self.connector_disconnected(node, connector, crtc);
                }
                _ => {}
            }
        }

        // (the scan says only what came and went. A screen given a controller only now (one
        // freed by another unplugged: it stayed dark, #497), or one whose mode is no longer among
        // those it offers (#496): set up now)
        let pairs: Vec<(connector::Info, crtc::Handle)> = self
            .backend_data
            .backends
            .get(&node)
            .map(|d| d.drm_scanner.crtcs().filter(|(i, _)| !d.non_desktop_connectors.iter().any(|(h, _)| *h == i.handle())).map(|(i, c)| (i.clone(), c)).collect())
            .unwrap_or_default();
        for (info, crtc) in pairs {
            if info.state() != connector::State::Connected || info.modes().is_empty() {
                continue;
            }
            let name = port_name(&self.backend_data.backends, node, &info);
            let set_up = self.backend_data.backends.get(&node).is_some_and(|d| d.surfaces.contains_key(&crtc));
            let out = self.space.outputs().find(|o| o.name() == name).cloned();
            match out {
                None if !set_up => self.connector_connected(node, info, crtc),
                Some(o) if o.current_mode().is_some_and(|c| !info.modes().iter().any(|m| WlMode::from(*m) == c)) => {
                    info!("{name}: its mode is no longer offered: set up again");
                    self.connector_disconnected(node, info.clone(), crtc);
                    self.connector_connected(node, info, crtc);
                }
                _ => {}
            }
        }

        self.mirrors_alone();
        self.own_screen_alone();
        // fixup window coordinates
        self.fixup_screens();
        // (the screens are off, and one only came back from its own sleep: off again, all of them. Setting one
        // up draws the others too, and they were lit, showing black, till a key was pressed)
        if self.wm.screens_off {
            UdevData::screens_power(self, false);
        }
        // (the screens laid out: the pointer on the main one, until the mouse is moved)
        self.place_pointer_on_main(false);
        self.outman_changed();
    }

    /// A screen set to show another (a laptop's own, beside a TV) while that one isn't there and no other
    /// is on: a desktop of its own, or there's nothing to see at all. Back to showing it once it's there
    fn mirrors_alone(&mut self) {
        let again: Vec<String> = if self.space.outputs().next().is_none() {
            let Some(n) = self.backend_data.mirrors.first().map(|(o, _)| o.name()) else { return };
            info!("{n}: the screen it shows isn't there: a desktop of its own till it is");
            self.backend_data.alone.insert(n.clone());
            vec![n]
        } else {
            let there: Vec<String> = self.space.outputs().map(|o| o.name()).collect();
            let conf = &self.wm.config.output;
            let back: Vec<String> = self.backend_data.alone.iter().filter(|n| conf.get(*n).and_then(|c| c.mirror_of()).is_none_or(|m| there.iter().any(|t| t == m))).cloned().collect();
            self.backend_data.alone.retain(|n| !back.contains(n));
            back
        };
        for name in again {
            let found = self.backend_data.backends.iter().find_map(|(node, d)| d.drm_scanner.crtcs().find(|(i, _)| port_name(&self.backend_data.backends, *node, i) == name).map(|(i, c)| (*node, i.clone(), c)));
            if let Some((node, info, crtc)) = found {
                self.connector_disconnected(node, info.clone(), crtc);
                self.connector_connected(node, info, crtc);
            }
        }
    }

    /// A laptop's own screen switched off in the settings (it stands beside a monitor) while no
    /// screen is on at all: the monitor was unplugged, or the laptop was started away from its
    /// dock. There was nothing to see and no way to switch it back on. It's on till another screen
    /// is there; the setting isn't changed. (Only a laptop's own: a TV that's off in the settings
    /// isn't woken because the monitor beside it was switched off.)
    fn own_screen_alone(&mut self) {
        use smithay::reexports::drm::control::connector::Interface;
        // (the test build: any screen counts as a laptop's own with BEDROCK_OWN_TEST set)
        let any = cfg!(feature = "cardtest") && std::env::var_os("BEDROCK_OWN_TEST").is_some();
        let own = |i: &connector::Info| any || matches!(i.interface(), Interface::EmbeddedDisplayPort | Interface::LVDS | Interface::DSI);
        let find = |me: &Self, name: Option<&str>| {
            me.backend_data.backends.iter().find_map(|(node, d)| {
                d.drm_scanner.crtcs().find(|(i, _)| {
                    let n = port_name(&me.backend_data.backends, *node, i);
                    match name {
                        Some(name) => n == name,
                        None => own(i) && !i.modes().is_empty() && me.wm.config.output.get(&n).is_some_and(|c| c.enabled == Some(false)),
                    }
                }).map(|(i, c)| (*node, i.clone(), c))
            })
        };
        if self.space.outputs().next().is_none() && self.backend_data.mirrors.is_empty() {
            if !self.backend_data.lit.is_empty() {
                return;
            }
            let Some((node, info, crtc)) = find(self, None) else { return };
            let name = port_name(&self.backend_data.backends, node, &info);
            info!("{name} is off in the settings, but no other screen is there: it's on till one is");
            self.backend_data.lit.insert(name);
            self.connector_connected(node, info, crtc);
            return;
        }
        let lit: Vec<String> = self.backend_data.lit.iter().cloned().collect();
        let others = self.space.outputs().any(|o| !lit.contains(&o.name()));
        if lit.is_empty() || !others {
            return;
        }
        self.backend_data.lit.clear();
        for name in lit {
            // (switched on in the settings meanwhile: it stays)
            if self.wm.config.output.get(&name).is_none_or(|c| c.enabled != Some(false)) {
                continue;
            }
            if let Some((node, info, crtc)) = find(self, Some(&name)) {
                info!("{name}: another screen is there, off again as in the settings");
                self.connector_disconnected(node, info, crtc);
            }
        }
    }

    fn device_removed(&mut self, node: DrmNode) {
        let device = if let Some(device) = self.backend_data.backends.get_mut(&node) {
            device
        } else {
            return;
        };

        let crtcs: Vec<_> = device
            .drm_scanner
            .crtcs()
            .map(|(info, crtc)| (info.clone(), crtc))
            .collect();

        for (connector, crtc) in crtcs {
            self.connector_disconnected(node, connector, crtc);
        }

        debug!("Surfaces dropped");

        // drop the backends on this side
        if let Some(mut backend_data) = self.backend_data.backends.remove(&node) {
            if let Some(mut leasing_global) = backend_data.leasing_global.take() {
                leasing_global.disable_global::<AnvilState<UdevData>>();
            }

            if let Some(render_node) = backend_data.render_node {
                self.backend_data.gpus.as_mut().remove_node(&render_node);
            }

            self.handle.remove(backend_data.registration_token);

            debug!("Dropping device");
        }

        self.mirrors_alone();
        self.own_screen_alone();
        self.fixup_screens();
        // (Displays told the screens are gone, as for an unplugged one (#499))
        self.outman_changed();
    }

    fn frame_finish(&mut self, dev_id: DrmNode, crtc: crtc::Handle, metadata: &mut Option<DrmEventMetadata>) {
        let _slow = crate::slow::span("a picture shown");
        profiling::scope!("frame_finish", &format!("{crtc:?}"));

        let device_backend = match self.backend_data.backends.get_mut(&dev_id) {
            Some(backend) => backend,
            None => {
                error!("Trying to finish frame on non-existent backend {}", dev_id);
                return;
            }
        };

        let surface = match device_backend.surfaces.get_mut(&crtc) {
            Some(surface) => surface,
            None => {
                error!("Trying to finish frame on non-existent crtc {:?}", crtc);
                return;
            }
        };

        if let Some(timer_token) = surface.vblank_throttle_timer.take() {
            self.handle.remove(timer_token);
        }
        // (the test build only: one refresh that's never told of, as a driver that lost it)
        #[cfg(feature = "cardtest")]
        if DROP_FLIP.swap(false, Ordering::Relaxed) {
            warn!("test: this refresh is dropped");
            return;
        }

        let output = if let Some(output) = self.space.outputs().chain(self.backend_data.mirrors.iter().map(|(o, _)| o)).find(|o| {
            o.user_data().get::<UdevOutputId>()
                == Some(&UdevOutputId {
                    device_id: surface.device_id,
                    crtc,
                })
        }) {
            output.clone()
        } else {
            // somehow we got called with an invalid output
            return;
        };

        let Some(frame_duration) = output
            .current_mode()
            .map(|mode| Duration::from_secs_f64(1_000f64 / mode.refresh.max(1) as f64))
        else {
            return;
        };

        let tp = metadata.as_ref().and_then(|metadata| match metadata.time {
            smithay::backend::drm::DrmEventTime::Monotonic(tp) => tp.is_zero().not().then_some(tp),
            smithay::backend::drm::DrmEventTime::Realtime(_) => None,
        });

        let seq = metadata.as_ref().map(|metadata| metadata.sequence).unwrap_or(0);

        let (clock, flags) = if let Some(tp) = tp {
            (
                tp.into(),
                wp_presentation_feedback::Kind::Vsync
                    | wp_presentation_feedback::Kind::HwClock
                    | wp_presentation_feedback::Kind::HwCompletion,
            )
        } else {
            (self.clock.now(), wp_presentation_feedback::Kind::Vsync)
        };

        let vblank_remaining_time = surface.last_presentation_time.map(|last_presentation_time| {
            frame_duration.saturating_sub(Time::elapsed(&last_presentation_time, clock))
        });

        if let Some(vblank_remaining_time) = vblank_remaining_time {
            if vblank_remaining_time > frame_duration / 2 {
                static WARN_ONCE: Once = Once::new();
                WARN_ONCE.call_once(|| {
                    warn!("display running faster than expected, throttling vblanks and disabling HwClock")
                });
                let throttled_time = tp
                    .map(|tp| tp.saturating_add(vblank_remaining_time))
                    .unwrap_or(Duration::ZERO);
                let throttled_metadata = DrmEventMetadata {
                    sequence: seq,
                    time: DrmEventTime::Monotonic(throttled_time),
                };
                let timer_token = self
                    .handle
                    .insert_source(Timer::from_duration(vblank_remaining_time), move |_, _, data| {
                        data.frame_finish(dev_id, crtc, &mut Some(throttled_metadata));
                        TimeoutAction::Drop
                    })
                    .expect("failed to register vblank throttle timer");
                surface.vblank_throttle_timer = Some(timer_token);
                return;
            }
        }
        surface.last_presentation_time = Some(clock);
        // (the refresh of the picture handed over: the next may be drawn; and whether refreshes
        // went by between this picture and the one before though it was handed over in time)
        let handed = surface.flip.take();
        surface.owed = None;
        surface.early = 0;
        let skipped = match (surface.last_vblank, handed) {
            (Some((t, q)), Some(h)) if seq as u64 > q + 1 && h.saturating_duration_since(t) < frame_duration => (seq as u64 - q - 1) as u32,
            _ => 0,
        };
        surface.last_vblank = Some((Instant::now(), seq as u64));
        crate::redraw::next_cycle(&output);
        crate::redraw::shown(&output.name(), skipped);

        let submit_result = surface
            .drm_output
            .frame_submitted()
            .map_err(Into::<SwapBuffersError>::into);

        let mut refused = None;
        let schedule_render = match submit_result {
            Ok(user_data) => {
                if let Some(mut feedback) = user_data.flatten() {
                    // (a screen following its frames: its fastest beat, said as that)
                    let beat = if surface.drm_output.with_compositor(|c| c.vrr_enabled()) { Refresh::Variable(frame_duration) } else { Refresh::fixed(frame_duration) };
                    feedback.presented(clock, beat, seq as u64, flags);
                }

                true
            }
            Err(err) => {
                warn!("Error during rendering: {:?}", err);
                match err {
                    SwapBuffersError::AlreadySwapped => true,
                    // If the device has been deactivated do not reschedule, this will be done
                    // by session resume
                    SwapBuffersError::TemporaryFailure(err)
                        if matches!(err.downcast_ref::<DrmError>(), Some(&DrmError::DeviceInactive)) =>
                    {
                        false
                    }
                    SwapBuffersError::TemporaryFailure(err) => {
                        let denied = matches!(
                            err.downcast_ref::<DrmError>(),
                            Some(DrmError::Access(DrmAccessError {
                                source,
                                ..
                            })) if source.kind() == io::ErrorKind::PermissionDenied
                        );
                        if !denied {
                            refused = Some((false, err.to_string()));
                        }
                        denied
                    }
                    SwapBuffersError::ContextLost(err) => {
                        refused = Some((true, err.to_string()));
                        false
                    }
                }
            }
        };
        if let Some((anew, why)) = refused {
            self.frame_refused(dev_id, crtc, anew, &why);
            return;
        }

        if schedule_render {
            let next_frame_target = clock + frame_duration;

            // (Drawn at once, when this turn of the loop ends: the picture has the whole time
            // to the next refresh. Anvil waited 60 % of it first, so an app's frame showed a
            // little sooner; at 240 Hz that left 1.7 ms, and one refresh in ten was missed
            // (crate::redraw::DELAY, which can still ask for a wait))
            let delay = crate::redraw::DELAY.load(Ordering::Relaxed);
            let own_card = surface.render_node.map(|render_node| render_node == self.backend_data.primary_gpu).unwrap_or(false);
            if delay == 0 || !own_card {
                self.queue_pass(dev_id, crtc);
            } else {
                let wait = Duration::from_secs_f64(frame_duration.as_secs_f64() * delay.min(900) as f64 / 1000.0);
                self.handle
                    .insert_source(Timer::from_duration(wait), move |_, _, data| {
                        data.pass(dev_id, crtc);
                        TimeoutAction::Drop
                    })
                    .expect("failed to schedule frame timer");
            }
            let _ = next_frame_target;
        }
    }

    /// The kernel turned a frame down. Drawn again shortly; `anew`: what Bedrock believes about the
    /// screen is asked from the kernel first, so the next frame sets its mode again if it's off. For
    /// a busy screen that comes after a second of trying. After 200 refusals it's tried every five
    /// seconds, for as long as it takes: the card's memory full, a screen that won't take its mode,
    /// a driver in trouble after sleep all pass, and until 8.2.7 ten seconds of them on every
    /// screen ended the session with every open app (Ctrl+Alt+Backspace still ends it by hand).
    /// Only when no frame was ever shown since Bedrock started does it stop, after five seconds:
    /// the graphics driver doesn't work here, and start-bedrock tries again, drawn by the processor
    fn frame_refused(&mut self, node: DrmNode, crtc: crtc::Handle, anew: bool, why: &str) {
        let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) else { return };
        s.refused += 1;
        let n = s.refused;
        let slow = n > 200;
        if n > 100 && !self.backend_data.shown_once && !self.backend_data.backends.iter().any(|(nd, d)| d.surfaces.iter().any(|(c, x)| (*nd, *c) != (node, crtc) && x.refused < 100)) {
            error!("no frame could be shown on any screen since Bedrock started ({why}): Bedrock stops");
            eprintln!("bedrock: no screen takes a frame: {why}");
            std::process::exit(1);
        }
        if n == 201 {
            error!("a screen has refused every frame for a while ({why}): tried every five seconds from now on (Ctrl+Alt+Backspace ends the session)");
        }
        let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) else { return };
        if anew || n % 20 == 0 {
            if n == 1 || n % 20 == 0 {
                warn!("a frame was refused ({why}): the screen is set up again (time {n})");
            }
            if let Err(e) = s.drm_output.with_compositor(|c| c.reset_state()) {
                warn!("its state couldn't be read: {e}");
            }
        }
        if let Some(t) = s.idle_timer.take() {
            self.handle.remove(t);
        }
        self.handle
            .insert_source(Timer::from_duration(if slow { Duration::from_secs(5) } else { Duration::from_millis(50) }), move |_, _, data| {
                let now = data.clock.now();
                data.render(node, Some(crtc), now);
                TimeoutAction::Drop
            })
            .ok();
    }

    /// Can it be drawn with? A card that lost everything (its memory full, a reset) is set up anew
    /// here, at once the first time and after a while when it's lost again soon (lostcard.rs)
    fn card_ok(&mut self) -> bool {
        if self.backend_data.lost.waiting {
            return false;
        }
        // (asked now and then, not at every picture: the driver waits for what's being drawn to be
        // handed over before it answers)
        let now = Instant::now();
        if !self.backend_data.lost.due(now) || !self.backend_data.card_lost() {
            return true;
        }
        let wait = self.backend_data.lost.wait(now);
        if self.backend_data.lost.worth_a_line() {
            warn!("the graphics card lost what's drawn with it (its memory full, or it was reset): set up anew{}", if wait.is_zero() { String::new() } else { format!(" in {} ms", wait.as_millis()) });
        }
        if wait.is_zero() && self.card_anew() {
            return true;
        }
        let wait = wait.max(Duration::from_millis(50));
        self.backend_data.lost.waiting = self
            .handle
            .insert_source(Timer::from_duration(wait), |_, _, data| {
                data.backend_data.lost.waiting = false;
                // (it failed: `card_ok` waits for the next try, a longer one)
                if data.card_anew() || data.card_ok() {
                    let nodes: Vec<DrmNode> = data.backend_data.backends.keys().copied().collect();
                    for node in nodes {
                        data.draw_now(node);
                    }
                }
                TimeoutAction::Drop
            })
            .is_ok();
        false
    }

    /// New renderers for every card, and every screen drawn whole. The apps' pictures load again by
    /// themselves; what Bedrock itself had drawn is let go
    fn card_anew(&mut self) -> bool {
        crate::behind::forget();
        crate::zoom::forget();
        crate::hdr::forget_pictures();
        crate::screencopy::forget();
        #[cfg(feature = "egl")]
        let main = self.backend_data.primary_gpu;
        #[cfg(feature = "egl")]
        let bound = self.backend_data.gpus.single_renderer(&main).is_ok_and(|r| r.egl_reader().is_some());
        if let Err(e) = self.backend_data.card_renew() {
            if self.backend_data.lost.worth_a_line() {
                warn!("the graphics card couldn't be set up anew yet: {e}");
            }
            return false;
        }
        info!("the graphics card is set up anew");
        // (apps that hand their pictures over the old way)
        #[cfg(feature = "egl")]
        if bound {
            let dh = self.backend_data.dh.clone();
            if let Ok(mut r) = self.backend_data.gpus.single_renderer(&main) {
                if let Err(e) = r.bind_wl_display(&dh) {
                    warn!("some apps' pictures can't be read any more: {e}");
                }
            }
        }
        let mut all = Vec::new();
        for (node, d) in self.backend_data.backends.iter_mut() {
            let on = d.drm_output_manager.device().is_active();
            for (crtc, s) in d.surfaces.iter_mut() {
                s.drm_output.with_compositor(|c| c.reset_buffer_ages());
                if on {
                    if let Err(e) = s.drm_output.with_compositor(|c| c.reset_state()) {
                        warn!("a screen's state couldn't be read: {e}");
                    }
                }
                all.push((*node, *crtc));
            }
        }
        for (node, crtc) in all {
            self.queue_pass(node, crtc);
        }
        true
    }

    /// (the test build only: the file named by BEDROCK_UDEV_TEST says what goes wrong once:
    /// "poison": a panic while the panels' lock is held; "flip": the next refresh is never told of)
    #[cfg(feature = "cardtest")]
    fn pretend_udev(&mut self) {
        let Some(f) = std::env::var_os("BEDROCK_UDEV_TEST") else { return };
        let Ok(t) = std::fs::read_to_string(&f) else { return };
        let _ = std::fs::remove_file(&f);
        warn!("test: {}", t.trim());
        match t.trim() {
            "poison" => {
                let Some(o) = self.space.outputs().next().cloned() else { return };
                let _held = smithay::desktop::layer_map_for_output(&o);
                panic!("test: a panic with the panels' lock held");
            }
            "flip" => DROP_FLIP.store(true, Ordering::Relaxed),
            _ => {}
        }
    }

    /// the screens looked at every second at first (the login screen still going away, back from
    /// another desktop), then now and then. Its timer is kept: after_panic sets it anew
    fn look_now_and_then(&mut self) {
        if let Some(t) = self.backend_data.look_timer.take() {
            self.handle.remove(t);
        }
        self.backend_data.look_timer = self
            .handle
            .insert_source(Timer::from_duration(Duration::from_secs(1)), move |_, _, data| {
                data.look_at_screens();
                TimeoutAction::ToDuration(Duration::from_secs(if data.backend_data.fresh.elapsed().as_secs() < 30 { 1 } else { 5 }))
            })
            .ok();
    }

    /// What a caught panic leaves behind, put right before the screens are set up again. The turn
    /// of the loop it came in was cut short: whatever else was due in that turn never ran. A timer
    /// that had rung is gone though its screen still waits for it; a pass that was queued never
    /// came though its screen is still marked as queued; a refresh read from the card together
    /// with another's was never handled. Each of those left a screen standing still for good (and
    /// the every-few-seconds look at the screens could end the same way)
    fn after_panic(&mut self) {
        let handle = self.handle.clone();
        for d in self.backend_data.backends.values_mut() {
            for s in d.surfaces.values_mut() {
                for t in [s.idle_timer.take(), s.est_timer.take(), s.vblank_throttle_timer.take()].into_iter().flatten() {
                    handle.remove(t);
                }
                (s.queued, s.again, s.flip, s.owed) = (false, false, None, None);
                s.taken_for_shown();
            }
        }
        self.look_now_and_then();
    }

    /// Every screen off and set up from nothing (`bedrock msg screens-again`; after a login screen
    /// that held them)
    pub fn set_up_again(&mut self) {
        if self.wm.screens_off {
            return;
        }
        info!("the screens are set up again");
        let nodes: Vec<DrmNode> = self.backend_data.backends.keys().copied().collect();
        for node in nodes {
            let Some(d) = self.backend_data.backends.get_mut(&node) else { continue };
            if !d.drm_output_manager.device().is_active() {
                continue;
            }
            if let Err(e) = d.drm_output_manager.device_mut().reset_state() {
                warn!("the screens couldn't be turned off first: {e}");
            }
            for s in d.surfaces.values_mut() {
                if let Err(e) = s.drm_output.with_compositor(|c| c.reset_state()) {
                    warn!("a screen's state couldn't be read: {e}");
                }
            }
            self.draw_now(node);
        }
        self.gamma_again();
    }

    /// a pass for each screen of this card, whatever it was waiting for
    fn draw_now(&mut self, node: DrmNode) {
        if let Some(d) = self.backend_data.backends.get_mut(&node) {
            for s in d.surfaces.values_mut() {
                if let Some(t) = s.idle_timer.take() {
                    self.handle.remove(t);
                }
            }
        }
        let now = self.clock.now();
        self.render(node, None, now);
    }

    /// Is a screen that should be on really on, and is what's on it Bedrock's? One turned off behind Bedrock's back while nothing
    /// moved on it stayed dark, nothing being drawn that could have been refused
    fn look_at_screens(&mut self) {
        use smithay::reexports::drm::control::Device as _;
        if self.wm.screens_off {
            return;
        }
        let fresh = self.backend_data.fresh.elapsed().as_secs() < 32;
        let mut off = Vec::new();
        for (node, d) in self.backend_data.backends.iter() {
            if !d.drm_output_manager.device().is_active() {
                continue;
            }
            for (crtc, s) in d.surfaces.iter() {
                // (one that's being put right, or was never drawn yet: left to that)
                if s.refused == 0 && d.drm_output_manager.device().device_fd().get_crtc(*crtc).is_ok_and(|c| c.mode().is_none()) {
                    off.push((*node, *crtc));
                } else if fresh {
                    // (something that drew once more after Bedrock took over, a login screen still
                    // going away: a layer of its would lie over the desktop for good)
                    match s.drm_output.with_compositor(|c| c.clear_foreign_planes()) {
                        Ok(0) => {}
                        Ok(n) => info!("{n} layer(s) of another desktop or the login screen taken off the screen"),
                        Err(e) => warn!("another desktop's layers couldn't be taken off the screen: {e}"),
                    }
                }
            }
        }
        for (node, crtc) in off {
            self.frame_refused(node, crtc, true, "it was turned off by something else");
        }
    }

    // If crtc is `Some()`, render it, else render all crtcs
    fn render(&mut self, node: DrmNode, crtc: Option<crtc::Handle>, frame_target: Time<Monotonic>) {
        let device_backend = match self.backend_data.backends.get_mut(&node) {
            Some(backend) => backend,
            None => {
                error!("Trying to render on non-existent backend {}", node);
                return;
            }
        };

        // (asked for outright: a screen turned on, set up again, come back to, a refused frame
        // tried again. Whatever the screen waited for is forgotten)
        let crtcs: Vec<_> = match crtc {
            Some(crtc) => vec![crtc],
            None => device_backend.surfaces.keys().copied().collect(),
        };
        for crtc in crtcs {
            if let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                s.flip = None;
                s.refresh_never_came();
            }
            self.render_surface(node, crtc, frame_target);
        }
    }

    fn render_surface(&mut self, node: DrmNode, crtc: crtc::Handle, frame_target: Time<Monotonic>) {
        let _slow = crate::slow::span("a picture drawn");
        profiling::scope!("render_surface", &format!("{crtc:?}"));

        let output = if let Some(output) = self.space.outputs().chain(self.backend_data.mirrors.iter().map(|(o, _)| o)).find(|o| {
            o.user_data().get::<UdevOutputId>()
                == Some(&UdevOutputId {
                    device_id: node,
                    crtc,
                })
        }) {
            output.clone()
        } else {
            // somehow we got called with an invalid output
            return;
        };
        // (a screen showing another: that one's picture is drawn, scaled to it. The one it shows
        // gone or off: nothing till it's back)
        let view = match self.backend_data.mirrors.iter().find(|(o, _)| *o == output).map(|(_, m)| m.clone()) {
            None => output.clone(),
            Some(m) => match self.space.outputs().find(|o| o.name() == m) {
                Some(src) => src.clone(),
                None => {
                    // (looked at again in a while, as a resting screen is: drawn once it's back)
                    let token = self
                        .handle
                        .insert_source(Timer::from_duration(crate::redraw::IDLE_POLL), move |_, _, data| {
                            if let Some(s) = data.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                                s.idle_timer = None;
                            }
                            let now = data.clock.now();
                            data.render(node, Some(crtc), now);
                            TimeoutAction::Drop
                        })
                        .ok();
                    if let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                        if let Some(t) = s.idle_timer.take() {
                            self.handle.remove(t);
                        }
                        s.idle_timer = token;
                    }
                    return;
                }
            },
        };
        let mirroring = view != output;
        // (its picture's parts measured at the scale they're made for: the one shown's)
        if mirroring && output.current_scale().fractional_scale() != view.current_scale().fractional_scale() {
            output.change_current_state(None, None, Some(view.current_scale()), None);
        }

        // (the screens turned off: nothing drawn (a frame would turn them on), till a key or the
        // mouse turns them on (screens_power))
        if self.wm.screens_off {
            return;
        }
        // (another desktop or a text console in front: drawn when this one is come back to. It was
        // tried at every frame, each failure written to the log)
        if self.backend_data.backends.get(&node).is_some_and(|d| !d.drm_output_manager.device().is_active()) {
            return;
        }
        // (what's drawn would go nowhere: every screen is drawn again once the card is set up)
        if !self.card_ok() {
            return;
        }
        // (a pass now: the resting screen's own look isn't wanted any more)
        let mut looked = false;
        let mut early = false;
        if let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
            looked = std::mem::take(&mut s.looking);
            if let Some(t) = s.idle_timer.take() {
                self.handle.remove(t);
            }
            if let Some(t) = s.est_timer.take() {
                self.handle.remove(t);
            }
            s.again = false;
            early = std::mem::take(&mut s.early_now);
        }
        // (asked before the pass: whether something moves by itself, so a still pass may rest)
        let moving = self.keeps_moving(&view);

        // (what's on it is the other screen's: that one's pass does this)
        if !mirroring {
            self.pre_repaint(&output, frame_target);
        }

        let device = if let Some(device) = self.backend_data.backends.get_mut(&node) {
            device
        } else {
            return;
        };

        let surface = if let Some(surface) = device.surfaces.get_mut(&crtc) {
            surface
        } else {
            return;
        };

        let start = Instant::now();

        // (another pointer picked in the settings: its pictures from here on)
        if self.backend_data.pointer_image.stale() {
            self.backend_data.pointer_image = crate::cursor::Cursor::load();
            self.backend_data.pointer_images.clear();
        }

        // TODO get scale from the rendersurface when supporting HiDPI
        // (the shape asked for: an app's through cursor-shape, or Bedrock's own resize arrows)
        let shape = match &self.cursor_status {
            CursorImageStatus::Named(icon) => {
                self.backend_data.pointer_image.want(*icon);
                icon.name()
            }
            _ => "default",
        };
        // (the theme's picture for the screen's scale, a 48 px one at 200 %, drawn at that buffer
        // scale; the hotspot in the same units. The 24 px one was always taken and enlarged (#422))
        let cscale = view.current_scale().integer_scale().max(1);
        // (a theme without the size for this scale: its nearest one made as big as it should
        // be here, so the pointer isn't smaller on this screen than on a 100 % one (#948))
        let grow = self.backend_data.pointer_image.grow(shape, cscale as u32);
        let (frame_i, frame) = self
            .backend_data
            .pointer_image
            .frame_at(shape, cscale as u32, self.clock.now().into());
        // (the tip's place as a fraction: rounded with the pointer's place, not before (#947))
        let hotspot = crate::cursor::hotspot(frame, cscale, grow);

        let primary_gpu = self.backend_data.primary_gpu;
        let render_node = surface.render_node.unwrap_or(primary_gpu);
        let renderer = if primary_gpu == render_node {
            self.backend_data.gpus.single_renderer(&render_node)
        } else {
            let format = surface.drm_output.format();
            self.backend_data
                .gpus
                .renderer(&primary_gpu, &render_node, format)
        };
        // (the card that draws is gone (taken out, its driver loaded anew) or can't be drawn with
        // just now: tried again shortly, as a refused frame is. It used to end the session)
        let mut renderer = match renderer {
            Ok(r) => r,
            Err(e) => {
                let why = format!("no card to draw with: {e}");
                self.frame_refused(node, crtc, false, &why);
                return;
            }
        };

        let pointer_images = &mut self.backend_data.pointer_images;
        let pointer_image = pointer_images
            .iter()
            .find_map(|(n, i, sc, texture)| (*n == shape && *i == frame_i && *sc == cscale).then(|| texture.clone()))
            .unwrap_or_else(|| {
                let (pixels, width, height) = crate::cursor::sized(frame, grow);
                let buffer = MemoryRenderBuffer::from_slice(
                    &pixels,
                    Fourcc::Argb8888,
                    (width, height),
                    cscale,
                    Transform::Normal,
                    None,
                );
                pointer_images.push((shape, frame_i, cscale, buffer.clone()));
                buffer
            });

        // (still for as long as the settings say: not drawn till it moves)
        let mut away = CursorImageStatus::Hidden;
        let result = render_surface(
            surface,
            &mut renderer,
            &self.space,
            &view,
            mirroring.then_some(&output),
            self.pointer.current_location(),
            &pointer_image,
            hotspot.into(),
            &mut self.backend_data.pointer_element,
            &self.dnd_icon,
            if self.extras.pointer_away { &mut away } else { &mut self.cursor_status },
            self.show_window_preview,
        );
        let mut rest = false;
        let mut refused = None;
        let mut shown = false;
        let reschedule = match result {
            Ok((has_rendered, states)) => {
                if has_rendered {
                    surface.refused = 0;
                    surface.flip = Some(Instant::now());
                    surface.owed.get_or_insert_with(Instant::now);
                    shown = true;
                }
                let dmabuf_feedback = surface.dmabuf_feedback.clone();
                if !mirroring {
                    self.post_repaint(&output, frame_target, dmabuf_feedback, &states);
                }
                rest = crate::redraw::rest(has_rendered, moving);
                if looked && has_rendered {
                    crate::redraw::missed();
                }
                !has_rendered
            }
            Err(err) => {
                warn!("Error during rendering: {:#?}", err);
                self.backend_data.lost.suspect = true;
                match err {
                    SwapBuffersError::AlreadySwapped => false,
                    SwapBuffersError::TemporaryFailure(err) => match err.downcast_ref::<DrmError>() {
                        Some(DrmError::DeviceInactive) => true,
                        Some(DrmError::Access(DrmAccessError { source, .. }))
                            if source.kind() == io::ErrorKind::PermissionDenied =>
                        {
                            true
                        }
                        // (busy, most of all: drawn again. Left alone, the screen was never drawn
                        // again)
                        _ => {
                            refused = Some((false, err.to_string()));
                            false
                        }
                    },
                    SwapBuffersError::ContextLost(err) => match err.downcast_ref::<DrmError>() {
                        Some(DrmError::TestFailed(_)) => {
                            // reset the complete state, disabling all connectors and planes in case we hit a test failed
                            // most likely we hit this after a tty switch when a foreign master changed CRTC <-> connector bindings
                            // and we run in a mismatch
                            // (not each time: the card's other screens go dark for a moment with it)
                            let n = surface.refused;
                            if let Some(Err(e)) = (n < 3 || n % 20 == 19).then(|| device.drm_output_manager.device_mut().reset_state()) {
                                warn!("the screens couldn't be reset: {e}");
                            }
                            refused = Some((true, err.to_string()));
                            false
                        }
                        // (the screen was turned off by something else: the end of the login
                        // screen, whose picture was on it. This ended Bedrock)
                        _ => {
                            refused = Some((true, err.to_string()));
                            false
                        }
                    },
                }
            }
        };
        if shown {
            self.backend_data.shown_once = true;
        }
        if let Some((anew, why)) = refused {
            self.frame_refused(node, crtc, anew, &why);
            return;
        }

        if reschedule {
            // (Nothing drawn: the screen waits for when its next refresh would be. Then: drawn
            // again when something changed meanwhile or moves by itself; else it rests, drawn at
            // once when something says so (wake_resting) and looked at every IDLE_POLL. It
            // rested at once, and each event while it did brought a new pass)
            let _ = rest;
            // (an app's late picture that turned out to hold nothing new: what it asked for, to be
            // told when to go on most of all, is still to be seen to at the next refresh)
            if early {
                if let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                    s.early = s.early.saturating_add(1);
                    s.again = true;
                }
            }
            let last = self.backend_data.backends.get(&node).and_then(|d| d.surfaces.get(&crtc)).and_then(|s| s.last_presentation_time);
            let frame = output.current_mode().map(|m| Duration::from_secs_f64(1_000f64 / m.refresh.max(1) as f64)).unwrap_or(Duration::from_millis(16));
            let wait = until_refresh(last.map(|l| Time::elapsed(&l, self.clock.now())), frame);
            let out = output.clone();
            let token = self
                .handle
                .insert_source(Timer::from_duration(wait), move |_, _, data| {
                    crate::redraw::next_cycle(&out);
                    let again = match data.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                        Some(s) => {
                            s.est_timer = None;
                            s.early = 0;
                            std::mem::take(&mut s.again)
                        }
                        None => return TimeoutAction::Drop,
                    };
                    let view = data.backend_data.mirrors.iter().find(|(o, _)| *o == out).and_then(|(_, m)| data.space.outputs().find(|o| o.name() == *m).cloned()).unwrap_or_else(|| out.clone());
                    if again || !crate::redraw::rest(false, data.keeps_moving(&view)) {
                        data.pass(node, crtc);
                        return TimeoutAction::Drop;
                    }
                    let token = data
                        .handle
                        .insert_source(Timer::from_duration(crate::redraw::IDLE_POLL), move |_, _, data| {
                            if let Some(s) = data.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                                s.idle_timer = None;
                                s.looking = true;
                            }
                            data.pass(node, crtc);
                            TimeoutAction::Drop
                        })
                        .ok();
                    if let Some(s) = data.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                        s.idle_timer = token;
                    }
                    TimeoutAction::Drop
                })
                .ok();
            if let Some(s) = self.backend_data.backends.get_mut(&node).and_then(|d| d.surfaces.get_mut(&crtc)) {
                s.est_timer = token;
            }
        } else {
            let elapsed = start.elapsed();
            tracing::trace!(?elapsed, "rendered surface");
        }
        crate::redraw::trace_frame(&output.name(), start.elapsed(), moving);

        profiling::finish_frame!();
    }
}

/// a picture handed over whose refresh hasn't come after this long is given up (the screen was
/// taken away): drawing goes on
#[cfg(feature = "cardtest")]
static DROP_FLIP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const FLIP_LOST: Duration = Duration::from_millis(250);
/// a picture handed over whose refresh hasn't been told of for this long never will be
const FLIP_GONE: Duration = Duration::from_secs(3);

/// How long till a screen's next refresh, `since` its last one having passed (none known: one
/// whole `frame`). Never less than a fifth of a frame: a pass just before the refresh would have
/// its next look right behind it
fn until_refresh(since: Option<Duration>, frame: Duration) -> Duration {
    let f = frame.as_nanos().max(1);
    let Some(since) = since else { return frame };
    let left = f - since.as_nanos() % f;
    let left = if left < f / 5 { left + f } else { left };
    Duration::from_nanos(left as u64)
}

#[allow(clippy::too_many_arguments)]
#[profiling::function]
fn render_surface<'a>(
    surface: &'a mut SurfaceData,
    renderer: &mut UdevRenderer<'a>,
    space: &Space<WindowElement>,
    output: &Output,
    // (drawn on this screen instead, `output`'s picture scaled to fit it: it shows that one)
    mirror: Option<&Output>,
    pointer_location: Point<f64, Logical>,
    pointer_image: &MemoryRenderBuffer,
    // (where the tip is in the theme's picture: the picture is drawn this far up and left of the
    // pointer, so what you point at is under the tip, not under the picture's corner)
    named_hotspot: Point<f64, Logical>,
    pointer_element: &mut PointerElement,
    dnd_icon: &Option<DndIcon>,
    cursor_status: &mut CursorImageStatus,
    show_window_preview: bool,
) -> Result<(bool, RenderElementStates), SwapBuffersError> {
    let output_geometry = space.output_geometry(output).unwrap();
    let scale = Scale::from(output.current_scale().fractional_scale());

    let mut custom_elements: Vec<CustomRenderElements<_>> = Vec::new();

    if output_geometry.to_f64().contains(pointer_location) {
        let cursor_hotspot = if let CursorImageStatus::Surface(ref surface) = cursor_status {
            compositor::with_states(surface, |states| {
                states
                    .data_map
                    .get::<Mutex<CursorImageAttributes>>()
                    .unwrap()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .hotspot
                    .to_f64()
            })
        } else {
            named_hotspot
        };
        let cursor_pos = pointer_location - output_geometry.loc.to_f64();

        // set cursor
        pointer_element.set_buffer(pointer_image.clone());

        // draw the cursor as relevant
        {
            // reset the cursor if the surface is no longer alive
            let mut reset = false;
            if let CursorImageStatus::Surface(ref surface) = *cursor_status {
                reset = !surface.alive();
            }
            if reset {
                *cursor_status = CursorImageStatus::default_named();
            }

            pointer_element.set_status(cursor_status.clone());
        }

        custom_elements.extend(
            pointer_element.render_elements(
                renderer,
                (cursor_pos - cursor_hotspot)
                    .to_physical(scale)
                    .to_i32_round(),
                scale,
                1.0,
            ),
        );

        // draw the dnd icon if applicable
        {
            if let Some(icon) = dnd_icon.as_ref() {
                let dnd_icon_pos = (cursor_pos + icon.offset.to_f64())
                    .to_physical(scale)
                    .to_i32_round();
                if icon.surface.alive() {
                    custom_elements.extend(AsRenderElements::<UdevRenderer<'a>>::render_elements(
                        &SurfaceTree::from_surface(&icon.surface),
                        renderer,
                        dnd_icon_pos,
                        scale,
                        1.0,
                    ));
                }
            }
        }
    }

    #[cfg(feature = "debug")]
    if let Some(element) = surface.fps_element.as_mut() {
        element.update_fps(surface.fps.avg().round() as u32);
        surface.fps.tick();
        custom_elements.push(CustomRenderElements::Fps(element.clone()));
    }

    // (magnified: its picture drawn apart, a part of it shown under the pointer (zoom.rs). Shown by
    // another graphics card than draws it, its parts are scaled one by one)
    let part = match mirror {
        None => crate::zoom::view(output, output_geometry.to_f64().contains(pointer_location).then(|| pointer_location - output_geometry.loc.to_f64())),
        Some(_) => None,
    };
    let mut scene_states = None;
    let (elements, clear_color) = match part {
        Some(p) if renderer.is_single() => {
            let (scene, clear) = output_elements(output, space, [], renderer, show_window_preview);
            match crate::zoom::picture(renderer, output, &scene, clear, p) {
                Some((el, states)) => {
                    scene_states = Some(states);
                    let mut all: Vec<_> = custom_elements.into_iter().map(OutputRenderElements::from).collect();
                    all.push(OutputRenderElements::Zoom(el));
                    (all, clear)
                }
                None => output_elements(output, space, custom_elements, renderer, show_window_preview),
            }
        }
        _ => output_elements(output, space, custom_elements, renderer, show_window_preview),
    };

    // (a screen in HDR: all of it, the pointer too, drawn into a picture of its own and shown
    // through the last step (hdr.rs). Nothing on the display's planes: what they'd show isn't in
    // the screen's terms)
    let mut in_hdr = false;
    let (elements, clear_color) = if mirror.is_none() && renderer.is_single() && crate::hdr::on(&output.name()) {
        match crate::hdr::picture(renderer, output, &elements, clear_color) {
            Some((el, states)) => {
                in_hdr = true;
                match scene_states.as_mut() {
                    Some(s) => s.states.extend(states.states),
                    None => scene_states = Some(states),
                }
                (vec![OutputRenderElements::Hdr(el)], clear_color)
            }
            None => (elements, clear_color),
        }
    } else {
        (elements, clear_color)
    };
    let frame_mode = if surface.disable_direct_scanout || in_hdr {
        FrameFlags::empty()
    } else {
        match crate::redraw::PLANES.load(Ordering::Relaxed) {
            0 => FrameFlags::empty(),
            // (a fullscreen window's picture goes straight on screen whatever its pixel format:
            // the screen's own picture is 10-bit, nearly every game's is 8-bit, and held to
            // "the same format only" no game ever got there (#147). The kernel is asked first
            // each time; a no means it is drawn as before)
            1 => FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT | FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT_ANY | FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT,
            // (as it was up to 8.3.2, to compare with or to go back to: `bedrock msg planes same`)
            3 => FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT | FrameFlags::ALLOW_CURSOR_PLANE_SCANOUT,
            _ => FrameFlags::DEFAULT | FrameFlags::ALLOW_PRIMARY_PLANE_SCANOUT_ANY,
        }
    };
    if let Some(m) = mirror {
        return render_mirror(surface, renderer, output, m, elements, clear_color);
    }
    if let Some(p) = part.filter(|_| !renderer.is_single()) {
        return render_scaled(surface, renderer, elements, clear_color, output, dnd_icon, cursor_status, space, p);
    }
    surface.vrr_sync(output);
    let _part = crate::part::span(4);
    let (rendered, mut states) = surface
        .drm_output
        .render_frame(renderer, &elements, clear_color, frame_mode)
        .map(|render_frame_result| {
            #[cfg(feature = "renderer_sync")]
            if let PrimaryPlaneElement::Swapchain(element) = render_frame_result.primary_element {
                element.sync.wait();
            }
            if matches!(render_frame_result.primary_element, smithay::backend::drm::compositor::PrimaryPlaneElement::Element(_)) {
                crate::redraw::SCANOUT.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            (!render_frame_result.is_empty, render_frame_result.states)
        })
        .map_err(|err| match err {
            smithay::backend::drm::compositor::RenderFrameError::PrepareFrame(err) => {
                SwapBuffersError::from(err)
            }
            smithay::backend::drm::compositor::RenderFrameError::RenderFrame(
                OutputDamageTrackerError::Rendering(err),
            ) => SwapBuffersError::from(err),
            _ => unreachable!(),
        })?;
    drop(_part);
    if let Some(s) = scene_states {
        states.states.extend(s.states);
    }

    let _part = crate::part::span(12);
    update_primary_scanout_output(space, output, dnd_icon, cursor_status, &states);
    drop(_part);

    let _part = crate::part::span(5);
    if rendered {
        let output_presentation_feedback = take_presentation_feedback(output, space, &states);
        surface
            .drm_output
            .queue_frame(Some(output_presentation_feedback))
            .map_err(Into::<SwapBuffersError>::into)?;
    }

    Ok((rendered, states))
}


/// a screen magnified (zoom.rs) by scaling each of its parts, the pointer with them: for one shown
/// by another graphics card than draws it, where its picture can't be drawn apart first
#[allow(clippy::too_many_arguments)]
fn render_scaled<'a>(
    surface: &'a mut SurfaceData,
    renderer: &mut UdevRenderer<'a>,
    elements: Vec<OutputRenderElements<UdevRenderer<'a>, WindowRenderElement<UdevRenderer<'a>>>>,
    clear_color: smithay::backend::renderer::Color32F,
    output: &Output,
    dnd_icon: &Option<DndIcon>,
    cursor_status: &mut CursorImageStatus,
    space: &Space<WindowElement>,
    part: smithay::utils::Rectangle<f64, smithay::utils::Physical>,
) -> Result<(bool, RenderElementStates), SwapBuffersError> {
    use smithay::backend::renderer::element::utils::{Relocate, RelocateRenderElement, RescaleRenderElement};
    use smithay::utils::Physical;
    let w = output.current_mode().map(|m| output.current_transform().transform_size(m.size).w).unwrap_or(1) as f64;
    let k = w / part.size.w.max(1.0);
    let off = Point::<f64, Physical>::from((-part.loc.x * k, -part.loc.y * k)).to_i32_round::<i32>();
    let scaled: Vec<_> = elements
        .into_iter()
        .map(|e| RelocateRenderElement::from_element(RescaleRenderElement::from_element(e, Point::<i32, Physical>::from((0, 0)), k), off, Relocate::Relative))
        .collect();
    let (rendered, states) = surface
        .drm_output
        .render_frame(renderer, &scaled, clear_color, FrameFlags::empty())
        .map(|r| (!r.is_empty, r.states))
        .map_err(|err| match err {
            smithay::backend::drm::compositor::RenderFrameError::PrepareFrame(err) => SwapBuffersError::from(err),
            smithay::backend::drm::compositor::RenderFrameError::RenderFrame(OutputDamageTrackerError::Rendering(err)) => SwapBuffersError::from(err),
            _ => unreachable!(),
        })?;
    update_primary_scanout_output(space, output, dnd_icon, cursor_status, &states);
    if rendered {
        let feedback = take_presentation_feedback(output, space, &states);
        surface.drm_output.queue_frame(Some(feedback)).map_err(Into::<SwapBuffersError>::into)?;
    }
    Ok((rendered, states))
}

/// what's on `view` drawn on the screen `m` shows it on: scaled to fit it, in its middle, black
/// round it. No scan-out straight from an app's buffer (its own screen may be using it), and the
/// apps' frame timing is left to `view`'s own passes
fn render_mirror<'a>(
    surface: &'a mut SurfaceData,
    renderer: &mut UdevRenderer<'a>,
    view: &Output,
    m: &Output,
    elements: Vec<OutputRenderElements<UdevRenderer<'a>, WindowRenderElement<UdevRenderer<'a>>>>,
    clear_color: smithay::backend::renderer::Color32F,
) -> Result<(bool, RenderElementStates), SwapBuffersError> {
    use smithay::backend::renderer::element::utils::{Relocate, RelocateRenderElement, RescaleRenderElement};
    // (both in their own pixels, turned as each is: what the pictures' parts are placed in)
    let size_of = |o: &Output| o.current_mode().map(|md| o.current_transform().transform_size(md.size)).unwrap_or_default();
    let (from, to) = (size_of(view), size_of(m));
    if from.w <= 0 || from.h <= 0 || to.w <= 0 || to.h <= 0 {
        return Ok((false, RenderElementStates::default()));
    }
    let k = (to.w as f64 / from.w as f64).min(to.h as f64 / from.h as f64);
    use smithay::utils::Physical;
    let off: Point<i32, Physical> = (((to.w as f64 - from.w as f64 * k) / 2.0).round() as i32, ((to.h as f64 - from.h as f64 * k) / 2.0).round() as i32).into();
    let scaled: Vec<_> = elements
        .into_iter()
        .map(|e| RelocateRenderElement::from_element(RescaleRenderElement::from_element(e, Point::<i32, Physical>::from((0, 0)), k), off, Relocate::Relative))
        .collect();
    let (rendered, states) = surface
        .drm_output
        .render_frame(renderer, &scaled, clear_color, FrameFlags::empty())
        .map(|r| (!r.is_empty, r.states))
        .map_err(|err| match err {
            smithay::backend::drm::compositor::RenderFrameError::PrepareFrame(err) => SwapBuffersError::from(err),
            smithay::backend::drm::compositor::RenderFrameError::RenderFrame(OutputDamageTrackerError::Rendering(err)) => SwapBuffersError::from(err),
            _ => unreachable!(),
        })?;
    if rendered {
        surface.drm_output.queue_frame(None).map_err(Into::<SwapBuffersError>::into)?;
    }
    Ok((rendered, states))
}

/// a mouse's or touchpad's settings applied (what isn't set stays libinput's)
fn pointer_settings(device: &mut smithay::reexports::input::Device, input: &crate::config::InputConf) {
    use smithay::reexports::input::AccelProfile;
    let touchpad = device.config_tap_finger_count() > 0;
    let c = if touchpad { &input.touchpad } else { &input.mouse };
    // (a mouse: no acceleration unless you set it, as games and most people want it; a touchpad
    // keeps libinput's own. Applied again when Settings changes it: what's no longer set goes
    // back to that)
    let profile = c.accel_profile.as_deref().or(if touchpad { None } else { Some("flat") });
    match profile {
        Some(p) if p.eq_ignore_ascii_case("flat") => { let _ = device.config_accel_set_profile(AccelProfile::Flat); }
        Some(_) => { let _ = device.config_accel_set_profile(AccelProfile::Adaptive); }
        None => { if let Some(p) = device.config_accel_default_profile() { let _ = device.config_accel_set_profile(p); } }
    }
    let _ = device.config_accel_set_speed(c.speed.unwrap_or(0.0).clamp(-1.0, 1.0));
    // (one no longer set: the device's own default again. It kept the old one till it was
    // plugged in again (#279))
    let _ = device.config_scroll_set_natural_scroll_enabled(c.natural_scroll.unwrap_or_else(|| device.config_scroll_default_natural_scroll_enabled()));
    let _ = device.config_left_handed_set(c.left_handed.unwrap_or_else(|| device.config_left_handed_default()));
    if touchpad {
        // (a tap clicks unless you'd rather not, as on other desktops: libinput's own is off, and
        // a laptop's touchpad did nothing when it was tapped)
        let _ = device.config_tap_set_enabled(c.tap.unwrap_or(true));
        let _ = device.config_dwt_set_enabled(c.disable_while_typing.unwrap_or_else(|| device.config_dwt_default_enabled()));
    }
    tracing::info!("{}: {} settings applied", device.name(), if touchpad { "touchpad" } else { "mouse" });
}

/// every panel on a screen that's going away told so (zwlr_layer_surface_v1.closed)
pub fn close_layers(output: &Output) {
    let map = smithay::desktop::layer_map_for_output(output);
    for l in map.layers() {
        l.layer_surface().send_close();
    }
}

/// a screen's name: DP-1, HDMI-A-1… A second graphics card with a port of the same name gets its
/// card's number after it (DP-1-card1; the card found first keeps the plain names), so the two
/// screens don't share one set of settings and workspaces, or a change meant for one reach the
/// other (#500)
fn port_name(backends: &HashMap<DrmNode, BackendData>, node: DrmNode, info: &connector::Info) -> String {
    let base = format!("{}-{}", info.interface().as_str(), info.interface_id());
    let clash = backends.iter().any(|(n, d)| {
        n.dev_id() < node.dev_id() && d.drm_scanner.connectors().values().any(|i| i.interface() == info.interface() && i.interface_id() == info.interface_id())
    });
    if clash {
        format!("{base}-card{}", node.minor())
    } else {
        base
    }
}

#[cfg(test)]
mod tests {
    use super::until_refresh;
    use std::time::Duration;

    /// the wait to a screen's next refresh: what's left of the time between two, a whole one when
    /// none is known, and one more when the refresh is nearly there
    #[test]
    fn the_next_refresh_is_reckoned_from_the_last() {
        let us = Duration::from_micros;
        let frame = us(4000);
        assert_eq!(until_refresh(None, frame), frame);
        assert_eq!(until_refresh(Some(us(1000)), frame), us(3000));
        assert_eq!(until_refresh(Some(us(9000)), frame), us(3000));
        assert_eq!(until_refresh(Some(us(3500)), frame), us(4500));
        assert_eq!(until_refresh(Some(us(0)), frame), frame);
        // (never nothing: a pass would follow itself at once)
        for since in (0..20000).step_by(37) {
            let w = until_refresh(Some(us(since)), frame);
            assert!(w >= frame / 5 && w <= frame + frame / 5, "{since}: {w:?}");
        }
    }
}
