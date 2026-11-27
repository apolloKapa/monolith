//! monolith-bar: a native prototype of Monolith's bar and hub, to see what a shell without
//! Quickshell (Qt, QML) costs. One bar per monitor, drawn on the CPU straight into shared memory
//! (no GPU context: that alone is tens of MB per process), redrawn only when something on it
//! changes. The clock pill opens the hub (hub.rs) under it.

mod draw;
mod hub;
mod niri;
mod stats;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use calloop::{channel, timer::{TimeoutAction, Timer}, EventLoop};
use calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState, SimpleGlobal},
    registry_handlers,
    reexports::client::{
        delegate_noop,
        globals::{registry_queue_init, GlobalList},
        protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
        Connection, Dispatch, Proxy, QueueHandle, WEnum,
    },
    seat::{
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};

pub const HEIGHT: u32 = 34;
const MARGIN: i32 = 8;

/// what the bars show (the same on every bar but the workspaces, which are each monitor's own)
#[derive(Default, Clone, PartialEq)]
pub struct Model {
    pub workspaces: Vec<niri::Workspace>,
    pub title: String,
    pub cpu: u32,
    pub mem: u32,
    pub clock: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BarHit { Workspace(u64), Hub }

struct Bar {
    output: wl_output::WlOutput,
    name: String,
    layer: LayerSurface,
    width: u32,
    scale: i32,
    configured: bool,
    drawn: Option<Model>,
    hits: Vec<(f64, f64, BarHit)>,
}

/// the open hub: its panel, the see-through cover that takes a click outside it, and its own
/// buffers (let go with it)
struct HubWin {
    output: wl_output::WlOutput,
    panel: LayerSurface,
    cover: LayerSurface,
    viewport: Option<WpViewport>,
    blur: Option<ExtBackgroundEffectSurfaceV1>,
    pool: SlotPool,
    scale: i32,
    configured: bool,
    opened: Instant,
    closing: Option<Instant>,
    hits: Vec<(f32, f32, f32, f32, hub::Hit)>,
    hover: Option<hub::Hit>,
    drag: Option<f32>,
    last_set: Instant,
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    viewporter: SimpleGlobal<WpViewporter, 1>,
    blur: Option<ExtBackgroundEffectManagerV1>,
    bars: Vec<Bar>,
    model: Model,
    niri: niri::State,
    stats: stats::Stats,
    painter: draw::Painter,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    hub: Option<HubWin>,
    hub_data: hub::Data,
    hub_feed: Arc<AtomicBool>,
    hub_tx: channel::Sender<hub::Data>,
    dnd: bool,
    qh: QueueHandle<App>,
}

fn main() {
    let conn = Connection::connect_to_env().expect("no Wayland display");
    let (globals, queue): (GlobalList, _) = registry_queue_init::<App>(&conn).expect("registry");
    let qh = queue.handle();
    let mut ev: EventLoop<App> = EventLoop::try_new().expect("event loop");

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("layer shell");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let pool = SlotPool::new(1920 * HEIGHT as usize * 4 * 2, &shm).expect("shm pool");
    let (hub_tx, hub_rx) = channel::channel::<hub::Data>();

    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        viewporter: SimpleGlobal::<WpViewporter, 1>::bind(&globals, &qh).expect("wp_viewporter"),
        blur: globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ()).ok(),
        compositor,
        layer_shell,
        shm,
        pool,
        bars: Vec::new(),
        model: Model::default(),
        niri: niri::State::default(),
        stats: stats::Stats::default(),
        painter: draw::Painter::new(),
        pointer: None,
        keyboard: None,
        hub: None,
        hub_data: hub::Data::default(),
        hub_feed: Arc::new(AtomicBool::new(false)),
        hub_tx,
        dnd: false,
        qh: qh.clone(),
    };

    WaylandSource::new(conn, queue).insert(ev.handle()).expect("wayland source");

    let (tx, rx) = channel::channel::<niri::Event>();
    niri::listen(tx);
    ev.handle().insert_source(rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(e) = e { app.niri.apply(e); app.refresh(); }
    }).expect("niri source");

    ev.handle().insert_source(hub_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(d) = e {
            if d != app.hub_data { app.hub_data = d; app.draw_hub(); }
        }
    }).expect("hub source");

    ev.handle().insert_source(Timer::immediate(), |_, _, app: &mut App| {
        app.stats.sample();
        app.refresh();
        TimeoutAction::ToDuration(Duration::from_secs(1))
    }).expect("timer");

    loop { ev.dispatch(None, &mut app).expect("dispatch"); }
}

fn ease_out(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }

impl App {
    fn refresh(&mut self) {
        self.model.workspaces = self.niri.workspaces.clone();
        self.model.title = self.niri.focused_title();
        self.model.cpu = self.stats.cpu;
        self.model.mem = self.stats.mem;
        let clock = stats::clock();
        let minute = clock != self.model.clock;
        self.model.clock = clock;
        for i in 0..self.bars.len() { self.draw(i); }
        if minute { self.draw_hub(); }
    }

    fn draw(&mut self, i: usize) {
        let bar = &mut self.bars[i];
        if !bar.configured || bar.width == 0 { return; }
        let mut m = self.model.clone();
        m.workspaces.retain(|w| w.output.as_deref() == Some(bar.name.as_str()));
        if bar.drawn.as_ref() == Some(&m) { return; }
        let (w, h) = (bar.width as i32 * bar.scale, HEIGHT as i32 * bar.scale);
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        bar.hits = self.painter.paint(canvas, w as u32, h as u32, bar.scale as f32, &m);
        let s = bar.layer.wl_surface();
        s.set_buffer_scale(bar.scale);
        s.damage_buffer(0, 0, w, h);
        if buffer.attach_to(s).is_ok() { bar.layer.commit(); }
        bar.drawn = Some(m);
    }

    fn add_bar(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let info = self.outputs.info(&output);
        let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default();
        let scale = info.as_ref().map(|i| i.scale_factor).unwrap_or(1).max(1);
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(qh, surface, Layer::Top, Some("monolith-native-bar"), Some(&output));
        layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, HEIGHT);
        layer.set_exclusive_zone(HEIGHT as i32 + MARGIN);
        layer.set_margin(MARGIN, MARGIN, 0, MARGIN);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        self.bars.push(Bar { output, name, layer, width: 0, scale, configured: false, drawn: None, hits: Vec::new() });
    }

    // ── the hub ──

    fn toggle_hub(&mut self, qh: &QueueHandle<Self>, output: &wl_output::WlOutput) {
        match &self.hub {
            Some(h) if h.closing.is_none() => { let same = &h.output == output; self.close_hub(); if same { return; } }
            Some(_) => { self.hub = None; }
            None => {}
        }
        self.open_hub(qh, output.clone());
    }

    fn open_hub(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let scale = self.outputs.info(&output).map(|i| i.scale_factor).unwrap_or(1).max(1);
        // the cover first, so the panel sits over it
        let cs = self.compositor.create_surface(qh);
        let cover = self.layer_shell.create_layer_surface(qh, cs, Layer::Top, Some("monolith-native-cover"), Some(&output));
        cover.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        cover.set_exclusive_zone(-1);
        cover.set_keyboard_interactivity(KeyboardInteractivity::None);
        cover.commit();
        let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(cover.wl_surface(), qh, ()));

        let ps = self.compositor.create_surface(qh);
        let panel = self.layer_shell.create_layer_surface(qh, ps, Layer::Top, Some("monolith-native-hub"), Some(&output));
        panel.set_anchor(Anchor::TOP | Anchor::RIGHT);
        panel.set_size(hub::W, hub::H);
        panel.set_margin(6, MARGIN, 0, 0);
        panel.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        let blur = self.blur.as_ref().map(|m| m.get_background_effect(panel.wl_surface(), qh, ()));
        panel.commit();

        let pool = SlotPool::new((hub::W * hub::H * 4) as usize * (scale * scale) as usize + 64, &self.shm).expect("hub pool");
        self.hub = Some(HubWin {
            output, panel, cover, viewport, blur, pool, scale, configured: false,
            opened: Instant::now(), closing: None, hits: Vec::new(), hover: None, drag: None,
            last_set: Instant::now() - Duration::from_secs(1),
        });
        // its data, only while it's open
        self.hub_feed.store(false, Ordering::Relaxed);
        self.hub_feed = Arc::new(AtomicBool::new(true));
        hub::watch(self.hub_tx.clone(), self.hub_feed.clone());
    }

    fn close_hub(&mut self) {
        if let Some(h) = &mut self.hub {
            if h.closing.is_none() {
                h.closing = Some(Instant::now());
                h.hover = None;
                self.hub_feed.store(false, Ordering::Relaxed);
                self.draw_hub();
            }
        }
    }

    /// the hub's next picture; while it's opening or closing, it asks for the next frame
    fn draw_hub(&mut self) {
        let Some(h) = &mut self.hub else { return };
        if !h.configured { return; }
        let progress = match h.closing {
            Some(t) => 1.0 - ease_out(t.elapsed().as_secs_f32() * 1000.0 / hub::CLOSE_MS),
            None => ease_out(h.opened.elapsed().as_secs_f32() * 1000.0 / hub::OPEN_MS),
        };
        if h.closing.is_some() && progress <= 0.0 {
            // gone: its surfaces and buffers with it
            if let Some(v) = h.viewport.take() { v.destroy(); }
            if let Some(b) = h.blur.take() { b.destroy(); }
            self.hub = None;
            return;
        }
        let (w, hh) = (hub::W as i32 * h.scale, hub::H as i32 * h.scale);
        let Ok((buffer, canvas)) = h.pool.create_buffer(w, hh, w * 4, wl_shm::Format::Argb8888) else { return };
        let date = stats::date();
        let view = hub::View { data: &self.hub_data, clock: &self.model.clock, date: &date, dnd: self.dnd, hover: h.hover, drag: h.drag };
        let hits = hub::paint(&mut self.painter, canvas, w as u32, hh as u32, h.scale as f32, progress, &view);
        h.hits = hits.into_iter().map(|(x, y, ww, hh2, k)| (x / h.scale as f32, y / h.scale as f32, ww / h.scale as f32, hh2 / h.scale as f32, k)).collect();
        let s = h.panel.wl_surface();
        s.set_buffer_scale(h.scale);
        s.damage_buffer(0, 0, w, hh);
        let animating = h.closing.is_some() || progress < 1.0;
        if animating { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(s).is_ok() { h.panel.commit(); }
    }

    fn hub_hit(&self, x: f64, y: f64) -> Option<hub::Hit> {
        let h = self.hub.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        h.hits.iter().find(|(hx, hy, hw, hh, _)| x >= *hx && x <= hx + hw && y >= *hy && y <= hy + hh).map(|t| t.4)
    }

    /// where along the volume bar the pointer is (0..1)
    fn volume_at(&self, x: f64) -> Option<f32> {
        let h = self.hub.as_ref()?;
        let (hx, _, hw, _, _) = *h.hits.iter().find(|t| t.4 == hub::Hit::Volume)?;
        Some((((x as f32) - (hx + 8.0)) / (hw - 16.0)).clamp(0.0, 1.0))
    }

    fn set_volume(&mut self, v: f32, now: bool) {
        let Some(h) = &mut self.hub else { return };
        h.drag = Some(v);
        if now || h.last_set.elapsed() >= Duration::from_millis(40) {
            h.last_set = Instant::now();
            hub::act("wpctl", vec!["set-volume".into(), "@DEFAULT_AUDIO_SINK@".into(), format!("{v:.2}")]);
        }
        self.draw_hub();
    }

    fn press_hub(&mut self, hit: hub::Hit, x: f64) {
        use hub::Hit::*;
        match hit {
            Volume => { if let Some(v) = self.volume_at(x) { self.set_volume(v, true); } }
            Mute => { hub::act("wpctl", vec!["set-mute".into(), "@DEFAULT_AUDIO_SINK@".into(), "toggle".into()]); self.hub_data.muted = !self.hub_data.muted; }
            Prev => hub::act("playerctl", vec!["previous".into()]),
            Play => { hub::act("playerctl", vec!["play-pause".into()]); if let Some(m) = &mut self.hub_data.media { m.0 = !m.0; } }
            Next => hub::act("playerctl", vec!["next".into()]),
            Toggle(0) => if let Some(on) = self.hub_data.wifi { hub::act("nmcli", vec!["radio".into(), "wifi".into(), (if on { "off" } else { "on" }).into()]); self.hub_data.wifi = Some(!on); },
            Toggle(1) => if let Some(on) = self.hub_data.bluetooth { hub::act("bluetoothctl", vec!["power".into(), (if on { "off" } else { "on" }).into()]); self.hub_data.bluetooth = Some(!on); },
            Toggle(_) => self.dnd = !self.dnd,
        }
        self.draw_hub();
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, factor: i32) {
        if let Some(i) = self.bars.iter().position(|b| b.layer.wl_surface() == surface) {
            self.bars[i].scale = factor.max(1);
            self.bars[i].drawn = None;
            self.draw(i);
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if self.hub.as_ref().is_some_and(|h| h.panel.wl_surface() == surface) { self.draw_hub(); }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState { &mut self.outputs }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_bar(qh, output);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let name = self.outputs.info(&output).and_then(|i| i.name).unwrap_or_default();
        if let Some(b) = self.bars.iter_mut().find(|b| b.output == output) { b.name = name; b.drawn = None; }
        self.refresh();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.bars.retain(|b| b.output != output);
        if self.hub.as_ref().is_some_and(|h| h.output == output) { self.hub = None; }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.bars.retain(|b| &b.layer != layer);
        if self.hub.as_ref().is_some_and(|h| &h.panel == layer || &h.cover == layer) { self.hub = None; }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        if let Some(i) = self.bars.iter().position(|b| &b.layer == layer) {
            let b = &mut self.bars[i];
            if c.new_size.0 > 0 { b.width = c.new_size.0; }
            b.configured = true;
            b.drawn = None;
            self.draw(i);
            return;
        }
        let compositor = &self.compositor;
        let Some(h) = &mut self.hub else { return };
        if &h.cover == layer {
            // one see-through pixel, stretched over the screen: it only takes clicks
            if let Ok((buffer, canvas)) = h.pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888) {
                canvas.fill(0);
                if let Some(v) = &h.viewport { v.set_destination(c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32); }
                let _ = buffer.attach_to(h.cover.wl_surface());
                h.cover.wl_surface().damage_buffer(0, 0, 1, 1);
                h.cover.commit();
            }
        } else if &h.panel == layer {
            h.configured = true;
            if let (Some(b), Ok(region)) = (&h.blur, Region::new(compositor)) {
                for (x, y, w, hh) in hub::blur_rects(hub::W as i32, hub::H as i32, 24) { region.add(x, y, w, hh); }
                b.set_blur_region(Some(region.wl_region()));
            }
            self.draw_hub();
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState { &mut self.seats }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer && self.pointer.is_none() { self.pointer = self.seats.get_pointer(qh, &seat).ok(); }
        // (the keyboard as raw keys: Escape is all the hub needs, no keymap library for that)
        if cap == Capability::Keyboard && self.keyboard.is_none() { self.keyboard = Some(seat.get_keyboard(qh, ())); }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer { if let Some(p) = self.pointer.take() { p.release(); } }
        if cap == Capability::Keyboard { if let Some(k) = self.keyboard.take() { k.release(); } }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, e: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // Escape (evdev 1) closes the hub
        if let wl_keyboard::Event::Key { key: 1, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = e { app.close_hub(); }
    }
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for e in events {
            let on_panel = self.hub.as_ref().is_some_and(|h| h.panel.wl_surface().id() == e.surface.id());
            let on_cover = self.hub.as_ref().is_some_and(|h| h.cover.wl_surface().id() == e.surface.id());
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("pointer {:?} panel={on_panel} cover={on_cover} at {:?}", e.kind, e.position); }
            match e.kind {
                PointerEventKind::Press { button: 0x110, .. } => {
                    if on_cover { self.close_hub(); continue; }
                    if on_panel {
                        if let Some(hit) = self.hub_hit(e.position.0, e.position.1) { self.press_hub(hit, e.position.0); }
                        continue;
                    }
                    let found = self.bars.iter().find(|b| b.layer.wl_surface().id() == e.surface.id())
                        .and_then(|b| b.hits.iter().find(|(a, z, _)| e.position.0 >= *a && e.position.0 <= *z).map(|t| (t.2, b.output.clone())));
                    match found {
                        Some((BarHit::Workspace(id), _)) => niri::focus_workspace(id),
                        Some((BarHit::Hub, out)) => self.toggle_hub(qh, &out),
                        None => {}
                    }
                }
                PointerEventKind::Release { button: 0x110, .. } => {
                    if let Some(v) = self.hub.as_ref().and_then(|h| h.drag) {
                        self.set_volume(v, true);
                        self.hub_data.volume = v;
                        if let Some(h) = &mut self.hub { h.drag = None; }
                        self.draw_hub();
                    }
                }
                PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } if on_panel => {
                    if self.hub.as_ref().is_some_and(|h| h.drag.is_some()) {
                        if let Some(v) = self.volume_at(e.position.0) { self.set_volume(v, false); }
                        continue;
                    }
                    let hit = self.hub_hit(e.position.0, e.position.1);
                    if let Some(h) = &mut self.hub { if h.hover != hit { h.hover = hit; self.draw_hub(); } }
                }
                PointerEventKind::Leave { .. } if on_panel => {
                    if let Some(h) = &mut self.hub { if h.hover.is_some() && h.drag.is_none() { h.hover = None; self.draw_hub(); } }
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm { &mut self.shm }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState { &mut self.registry }
    registry_handlers![OutputState, SeatState];
}

impl AsMut<SimpleGlobal<WpViewporter, 1>> for App {
    fn as_mut(&mut self) -> &mut SimpleGlobal<WpViewporter, 1> { &mut self.viewporter }
}

delegate_noop!(App: WpViewporter);
delegate_noop!(App: WpViewport);
delegate_noop!(App: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(App: ExtBackgroundEffectSurfaceV1);
delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
