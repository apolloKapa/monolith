use std::cell::RefCell;

#[cfg(feature = "xwayland")]
use smithay::xwayland::XWaylandClientData;

#[cfg(feature = "udev")]
use smithay::wayland::drm_syncobj::DrmSyncobjCachedState;

use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::{
        layer_map_for_output, space::SpaceElement, LayerSurface, PopupKind, PopupManager, Space,
        WindowSurfaceType,
    },
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    output::Output,
    reexports::{
        calloop::Interest,
        wayland_server::{
            protocol::{wl_buffer::WlBuffer, wl_output, wl_surface::WlSurface},
            Client, Resource,
        },
    },
    utils::{IsAlive, Logical, Point, Rectangle, Size},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            add_blocker, add_pre_commit_hook, get_parent, is_sync_subsurface, with_states,
            with_surface_tree_upward, BufferAssignment, CompositorClientState, CompositorHandler,
            CompositorState, SurfaceAttributes, TraversalAction,
        },
        dmabuf::get_dmabuf,
        shell::{
            wlr_layer::{
                Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData, WlrLayerShellHandler,
                WlrLayerShellState,
            },
            xdg::XdgToplevelSurfaceData,
        },
    },
};

use crate::{
    state::{AnvilState, Backend},
    ClientState,
};

mod element;
mod grabs;
pub(crate) mod ssd;
#[cfg(feature = "xwayland")]
mod x11;
mod xdg;

pub use self::element::*;
pub use self::grabs::*;

fn fullscreen_output_geometry(
    wl_surface: &WlSurface,
    wl_output: Option<&wl_output::WlOutput>,
    space: &mut Space<WindowElement>,
) -> Option<Rectangle<i32, Logical>> {
    // First test if a specific output has been requested
    // if the requested output is not found ignore the request
    wl_output
        .and_then(Output::from_resource)
        .or_else(|| {
            let w = space
                .elements()
                .find(|window| window.wl_surface().map(|s| &*s == wl_surface).unwrap_or(false));
            w.and_then(|w| space.outputs_for_element(w).first().cloned())
        })
        .as_ref()
        .and_then(|o| space.output_geometry(o))
}

#[derive(Default)]
pub struct FullscreenSurface(RefCell<Option<WindowElement>>);

impl FullscreenSurface {
    pub fn set(&self, window: WindowElement) {
        *self.0.borrow_mut() = Some(window);
    }

    pub fn get(&self) -> Option<WindowElement> {
        let mut window = self.0.borrow_mut();
        if window.as_ref().map(|w| !w.alive()).unwrap_or(false) {
            *window = None;
        }
        window.clone()
    }

    pub fn clear(&self) -> Option<WindowElement> {
        self.0.borrow_mut().take()
    }
}

impl<BackendData: Backend> BufferHandler for AnvilState<BackendData> {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl<BackendData: Backend> CompositorHandler for AnvilState<BackendData> {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        #[cfg(feature = "xwayland")]
        if let Some(state) = client.get_data::<XWaylandClientData>() {
            return &state.compositor_state;
        }
        if let Some(state) = client.get_data::<ClientState>() {
            return &state.compositor_state;
        }
        panic!("Unknown client data type")
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        add_pre_commit_hook::<Self, _>(surface, move |state, _dh, surface| {
            #[cfg(feature = "udev")]
            let mut acquire_point = None;
            let maybe_dmabuf = with_states(surface, |surface_data| {
                #[cfg(feature = "udev")]
                acquire_point.clone_from(
                    &surface_data
                        .cached_state
                        .get::<DrmSyncobjCachedState>()
                        .pending()
                        .acquire_point,
                );
                surface_data
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .pending()
                    .buffer
                    .as_ref()
                    .and_then(|assignment| match assignment {
                        BufferAssignment::NewBuffer(buffer) => get_dmabuf(buffer).cloned().ok(),
                        _ => None,
                    })
            });
            if let Some(dmabuf) = maybe_dmabuf {
                #[cfg(feature = "udev")]
                if let Some(acquire_point) = acquire_point {
                    if let Ok((blocker, source)) = acquire_point.generate_blocker() {
                        // (none: its app has just gone)
                        let Some(client) = surface.client() else { return };
                        let res = state.handle.insert_source(source, move |_, _, data| {
                            let dh = data.display_handle.clone();
                            data.client_compositor_state(&client).blocker_cleared(data, &dh);
                            Ok(())
                        });
                        if res.is_ok() {
                            add_blocker(surface, blocker);
                            return;
                        }
                    }
                }
                if let Ok((blocker, source)) = dmabuf.generate_blocker(Interest::READ) {
                    if let Some(client) = surface.client() {
                        let res = state.handle.insert_source(source, move |_, _, data| {
                            let dh = data.display_handle.clone();
                            data.client_compositor_state(&client).blocker_cleared(data, &dh);
                            Ok(())
                        });
                        if res.is_ok() {
                            add_blocker(surface, blocker);
                        }
                    }
                }
            }
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        let _slow = crate::slow::span("an app's new picture");
        // (a commit taking effect: when the client sent it, or later, once the GPU finished its
        // picture (a dmabuf's fence, a syncobj point) or its time came (commit-timing). Those
        // later ones come from no client request, so they say so here (crate::redraw))
        crate::redraw::dirty();
        // (and the screen that shows it may draw it at once: crate::redraw::early)
        if let Some(o) = with_states(surface, |states| smithay::desktop::utils::surface_primary_scanout_output(surface, states)) {
            crate::redraw::fresh(&o);
        }
        // (a new picture in it: read before the handler takes it. Only while the frame rate is asked for)
        let drew = self.wm.ipc.frames.on()
            && with_states(surface, |states| {
                matches!(states.cached_state.get::<SurfaceAttributes>().current().buffer, Some(BufferAssignment::NewBuffer(_)))
            });
        on_commit_buffer_handler::<Self>(surface);
        self.backend_data.early_import(surface);

        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(window) = self.window_for_surface(&root) {
                window.0.on_commit();
                if let Some(id) = self.wm.focused.filter(|id| drew && crate::wm::win_id(&window) == *id) {
                    self.wm.ipc.frames.drew(id, surface.id().protocol_id(), std::time::Instant::now());
                }
                // (Desktop mode: a new window placed once its first picture says its size; the
                // post-commit hook runs before the picture is taken in, so it's here as well)
                // (and on the Canvas: a window that drew once and rested kept its guessed place, and the
                // second one opened out of sight, with the keys)
                if self.wm.desk.on {
                    self.desk_size_seen(&window);
                } else {
                    self.wm_size_seen(&root);
                }
                self.wm_newcomer_shown(&window);

                if &root == surface {
                    let buffer_offset = with_states(surface, |states| {
                        states
                            .cached_state
                            .get::<SurfaceAttributes>()
                            .current()
                            .buffer_delta
                            .take()
                    });

                    // (a GTK 3 app says (0, 0) with every picture: nothing moved. Mapped again, the
                    // window was raised over the others each time it drew: on the desktop a new
                    // window opened behind pavucontrol)
                    if let Some(buffer_offset) = buffer_offset.filter(|o| o.x != 0 || o.y != 0) {
                        if let Some(current_loc) = self.space.element_location(&window) {
                            self.space.map_element(window, current_loc + buffer_offset, false);
                            self.restack();
                        }
                    }
                }
            }
        }
        self.popups.commit(surface);
        // (one that's hidden and drew: its next picture may wait for this one)
        self.hidden_tick();

        if matches!(&self.cursor_status, CursorImageStatus::Surface(cursor_surface) if cursor_surface == surface)
        {
            with_states(surface, |states| {
                let cursor_image_attributes = states.data_map.get::<CursorImageSurfaceData>();

                if let Some(mut cursor_image_attributes) =
                    cursor_image_attributes.map(|attrs| attrs.lock().unwrap_or_else(|e| e.into_inner()))
                {
                    let buffer_delta = states
                        .cached_state
                        .get::<SurfaceAttributes>()
                        .current()
                        .buffer_delta
                        .take();
                    if let Some(buffer_delta) = buffer_delta {
                        tracing::trace!(hotspot = ?cursor_image_attributes.hotspot, ?buffer_delta, "decrementing cursor hotspot");
                        cursor_image_attributes.hotspot -= buffer_delta;
                    }
                }
            });
        }

        if matches!(&self.dnd_icon, Some(icon) if &icon.surface == surface) {
            let dnd_icon = self.dnd_icon.as_mut().unwrap();
            with_states(&dnd_icon.surface, |states| {
                let buffer_delta = states
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .buffer_delta
                    .take()
                    .unwrap_or_default();
                tracing::trace!(offset = ?dnd_icon.offset, ?buffer_delta, "moving dnd offset");
                dnd_icon.offset += buffer_delta;
            });
        }

        self.wm_app_rule_first(surface);
        ensure_initial_configure(surface, &self.space, &mut self.popups);
        self.layer_keys_on_show(surface);
    }
}

/// whether a panel's surface had a picture at its last commit (layer_keys_on_show)
struct LayerShown(std::sync::atomic::AtomicBool);

impl<BackendData: Backend> AnvilState<BackendData> {
    /// A menu that takes the keys when asked (on-demand) and has just come up: it gets them, as
    /// niri and Hyprland give them. Bedrock gave them only once it was clicked, so Escape closed
    /// nothing the shell had just opened (the sound menu, the hub, a right-click menu): the key
    /// went to the window underneath. The keys go back when it's gone (layer_keys_back), or to a
    /// window that's clicked. Not Quick access: it comes out when the pointer rests at an edge,
    /// and takes the keys once it's clicked
    fn layer_keys_on_show(&mut self, surface: &WlSurface) {
        use smithay::wayland::shell::wlr_layer::KeyboardInteractivity;
        if smithay::wayland::compositor::get_role(surface) != Some(smithay::wayland::shell::wlr_layer::LAYER_SURFACE_ROLE) {
            return;
        }
        let has = smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| s.buffer().is_some()).unwrap_or(false);
        let was = with_states(surface, |states| {
            states.data_map.insert_if_missing_threadsafe(|| LayerShown(std::sync::atomic::AtomicBool::new(false)));
            states.data_map.get::<LayerShown>().map(|f| f.0.swap(has, std::sync::atomic::Ordering::Relaxed)).unwrap_or(true)
        });
        // (come or gone: its animation, moves.rs)
        if has != was {
            let found = self.space.outputs().find_map(|o| layer_map_for_output(o).layer_for_surface(surface, WindowSurfaceType::TOPLEVEL).cloned().map(|l| (o.clone(), l)));
            match found {
                Some((_, l)) if has => crate::moves::came(&l),
                Some((o, l)) => crate::moves::gone(&o, &l),
                None => {}
            }
        }
        if !has || was || self.is_locked() {
            return;
        }
        let Some(layer) = self.space.outputs().find_map(|o| layer_map_for_output(o).layer_for_surface(surface, WindowSurfaceType::TOPLEVEL).cloned()) else { return };
        let st = layer.cached_state();
        if st.keyboard_interactivity != KeyboardInteractivity::OnDemand || !matches!(st.layer, Layer::Top | Layer::Overlay) || layer.namespace() == "monolith-quick" {
            return;
        }
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        // (a menu that holds every key (the launcher, a password prompt) keeps them)
        if let Some(crate::focus::KeyboardFocusTarget::LayerSurface(l)) = keyboard.current_focus() {
            if l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive {
                return;
            }
        }
        keyboard.set_focus(self, Some(layer.into()), smithay::utils::SERIAL_COUNTER.next_serial());
    }
}

impl<BackendData: Backend> WlrLayerShellHandler for AnvilState<BackendData> {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        wl_output: Option<wl_output::WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        // (no screen at all, the only one switched off: closed, and asked for again when there is one)
        let Some(output) = wl_output.as_ref().and_then(Output::from_resource).or_else(|| self.space.outputs().next().cloned()) else {
            surface.send_close();
            return;
        };
        let mut map = layer_map_for_output(&output);
        map.map_layer(&LayerSurface::new(surface, namespace)).unwrap();
    }

    // (a panel's menu given its panel: kept on the screen now it has one (#462))
    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: smithay::wayland::shell::xdg::PopupSurface) {
        self.unconstrain_popup(&popup);
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        // (what's left of it goes its way: moves.rs)
        let on = self.space.outputs().find(|o| layer_map_for_output(o).layers().any(|l| l.layer_surface() == &surface)).cloned();
        if let Some((mut map, layer)) = self.space.outputs().find_map(|o| {
            let map = layer_map_for_output(o);
            let layer = map
                .layers()
                .find(|&layer| layer.layer_surface() == &surface)
                .cloned();
            layer.map(|layer| (map, layer))
        }) {
            map.unmap_layer(&layer);
            drop(map);
            if let Some(o) = on { crate::moves::gone(&o, &layer); }
        }
    }
}

impl<BackendData: Backend> AnvilState<BackendData> {
    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<WindowElement> {
        self.space
            .elements()
            .find(|window| window.wl_surface().map(|s| &*s == surface).unwrap_or(false))
            .cloned()
    }
}

#[derive(Default)]
pub struct SurfaceData {
    pub geometry: Option<Rectangle<i32, Logical>>,
    pub resize_state: ResizeState,
}

fn ensure_initial_configure(surface: &WlSurface, space: &Space<WindowElement>, popups: &mut PopupManager) {
    with_surface_tree_upward(
        surface,
        (),
        |_, _, _| TraversalAction::DoChildren(()),
        |_, states, _| {
            states
                .data_map
                .insert_if_missing(|| RefCell::new(SurfaceData::default()));
        },
        |_, _, _| true,
    );

    if let Some(window) = space
        .elements()
        .find(|window| window.wl_surface().map(|s| &*s == surface).unwrap_or(false))
        .cloned()
    {
        // send the initial configure if relevant
        #[cfg_attr(not(feature = "xwayland"), allow(irrefutable_let_patterns))]
        if let Some(toplevel) = window.0.toplevel() {
            let initial_configure_sent = with_states(surface, |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .unwrap()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .initial_configure_sent
            });
            if !initial_configure_sent {
                toplevel.send_configure();
            }
        }

        with_states(surface, |states| {
            let mut data = states
                .data_map
                .get::<RefCell<SurfaceData>>()
                .unwrap()
                .borrow_mut();

            // Finish resizing.
            if let ResizeState::WaitingForCommit(_) = data.resize_state {
                data.resize_state = ResizeState::NotResizing;
            }
        });

        return;
    }

    if let Some(popup) = popups.find_popup(surface) {
        let popup = match popup {
            PopupKind::Xdg(ref popup) => popup,
            // Doesn't require configure
            PopupKind::InputMethod(ref _input_popup) => {
                return;
            }
        };

        if !popup.is_initial_configure_sent() {
            // NOTE: This should never fail as the initial configure is always
            // allowed.
            popup.send_configure().expect("initial configure failed");
        }

        return;
    };

    if let Some(output) = space.outputs().find(|o| {
        let map = layer_map_for_output(o);
        map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            .is_some()
    }) {
        let initial_configure_sent = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .unwrap()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .initial_configure_sent
        });

        let mut map = layer_map_for_output(output);

        // arrange the layers before sending the initial configure
        // to respect any size the client may have sent
        map.arrange();
        // send the initial configure if relevant
        if !initial_configure_sent {
            let layer = map
                .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                .unwrap();

            layer.layer_surface().send_configure();
        }
    };
}

fn place_new_window(
    space: &mut Space<WindowElement>,
    pointer_location: Point<f64, Logical>,
    window: &WindowElement,
    activate: bool,
) {
    // place the window at a random location on same output as pointer
    // or if there is not output in a [0;800]x[0;800] square
    use rand::distributions::{Distribution, Uniform};

    let output = space
        .output_under(pointer_location)
        .next()
        .or_else(|| space.outputs().next())
        .cloned();
    let output_geometry = output
        .and_then(|o| {
            let geo = space.output_geometry(&o)?;
            let map = layer_map_for_output(&o);
            let zone = map.non_exclusive_zone();
            Some(Rectangle::new(geo.loc + zone.loc, zone.size))
        })
        .unwrap_or_else(|| Rectangle::from_size((800, 800).into()));

    // set the initial toplevel bounds
    #[allow(irrefutable_let_patterns)]
    if let Some(toplevel) = window.0.toplevel() {
        toplevel.with_pending_state(|state| {
            state.bounds = Some(output_geometry.size);
        });
    }

    let max_x = output_geometry.loc.x + (((output_geometry.size.w as f32) / 3.0) * 2.0) as i32;
    let max_y = output_geometry.loc.y + (((output_geometry.size.h as f32) / 3.0) * 2.0) as i32;
    let x_range = Uniform::new(output_geometry.loc.x, max_x);
    let y_range = Uniform::new(output_geometry.loc.y, max_y);
    let mut rng = rand::thread_rng();
    let x = x_range.sample(&mut rng);
    let y = y_range.sample(&mut rng);

    space.map_element(window.clone(), (x, y), activate);
}

pub fn fixup_positions(space: &mut Space<WindowElement>, pointer_location: Point<f64, Logical>) {
    fixup_positions_with(space, &std::collections::BTreeMap::new(), &[]);
    let _ = pointer_location;
}

/// the screens where they were set to be (Settings → Displays, outputs.toml, config.toml); one
/// with no place set goes to the right of the others. (Anvil's own lined every screen up from
/// the left each time one came or went, or a layout was applied: a screen set above another
/// ended up beside it, and the pointer crossed into it at the wrong edge)
pub fn fixup_positions_with(space: &mut Space<WindowElement>, set: &std::collections::BTreeMap<String, (i32, i32)>, order: &[String]) {
    let mut outputs: Vec<_> = space.outputs().cloned().collect();
    outputs.sort_by_key(|o| order.iter().position(|n| *n == o.name()).unwrap_or(usize::MAX));
    let size_of = |space: &Space<WindowElement>, o: &smithay::output::Output| space.output_geometry(o).map(|g| g.size).unwrap_or_else(|| Size::from((0, 0)));
    let sizes: Vec<_> = outputs.iter().map(|o| size_of(space, o)).collect();
    let mut right = 0;
    // (the apps told too, X11's as well: they went on with the place from before, and a menu or a picture
    // of a part of the screen came from the wrong one)
    let put = |space: &mut Space<WindowElement>, o: &smithay::output::Output, at: (i32, i32)| {
        space.map_output(o, at);
        if o.current_location() != at.into() {
            o.change_current_state(None, None, None, Some(at.into()));
        }
    };
    // (never one over another, whatever they're set to: crate::places)
    let there: Vec<_> = outputs.iter().zip(&sizes).filter_map(|(o, s)| set.get(&o.name()).map(|&(x, y)| (o, (x, y, s.w, s.h)))).collect();
    let mut spots: Vec<_> = there.iter().map(|t| t.1).collect();
    crate::places::apart(&mut spots);
    for ((o, _), at) in there.iter().zip(&spots) {
        put(space, o, (at.0, at.1));
        right = right.max(at.0 + at.2);
    }
    for (o, size) in outputs.iter().zip(&sizes) {
        if !set.contains_key(&o.name()) {
            put(space, o, (right, 0));
            right += size.w;
        }
    }
    for o in &outputs {
        layer_map_for_output(o).arrange();
    }
}
