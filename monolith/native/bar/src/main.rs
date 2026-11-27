//! monolith-bar: a native prototype of Monolith's bar, to see what a shell without Quickshell
//! (Qt, QML) costs. One bar per monitor, drawn on the CPU straight into shared memory (no GPU
//! context: that alone is tens of MB per process), redrawn only when something on it changes.
//! Shows niri's workspaces, the focused window, CPU and memory use and the clock.

mod draw;
mod niri;
mod stats;

use std::time::Duration;

use calloop::{channel, timer::{TimeoutAction, Timer}, EventLoop};
use calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    reexports::client::{
        globals::registry_queue_init,
        protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
        Connection, Proxy, QueueHandle,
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

struct Bar {
    output: wl_output::WlOutput,
    name: String,
    layer: LayerSurface,
    width: u32,
    scale: i32,
    configured: bool,
    /// what it last drew (nothing new: no redraw)
    drawn: Option<Model>,
    /// where its workspaces' dots are, for clicks: (x from, x to, workspace id)
    hits: Vec<(f64, f64, u64)>,
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    bars: Vec<Bar>,
    model: Model,
    niri: niri::State,
    stats: stats::Stats,
    painter: draw::Painter,
    pointer: Option<wl_pointer::WlPointer>,
}

fn main() {
    let conn = Connection::connect_to_env().expect("no Wayland display");
    let (globals, queue) = registry_queue_init::<App>(&conn).expect("registry");
    let qh = queue.handle();
    let mut ev: EventLoop<App> = EventLoop::try_new().expect("event loop");

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("layer shell");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let pool = SlotPool::new(1920 * HEIGHT as usize * 4 * 2, &shm).expect("shm pool");

    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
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
    };

    WaylandSource::new(conn, queue).insert(ev.handle()).expect("wayland source");

    // niri's events, read on a thread of their own
    let (tx, rx) = channel::channel::<niri::Event>();
    niri::listen(tx);
    ev.handle().insert_source(rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(e) = e {
            app.niri.apply(e);
            app.refresh();
        }
    }).expect("niri source");

    // the clock and the numbers, every second
    ev.handle().insert_source(Timer::immediate(), |_, _, app: &mut App| {
        app.stats.sample();
        app.refresh();
        TimeoutAction::ToDuration(Duration::from_secs(1))
    }).expect("timer");

    loop {
        ev.dispatch(None, &mut app).expect("dispatch");
    }
}

impl App {
    fn refresh(&mut self) {
        self.model.workspaces = self.niri.workspaces.clone();
        self.model.title = self.niri.focused_title();
        self.model.cpu = self.stats.cpu;
        self.model.mem = self.stats.mem;
        self.model.clock = stats::clock();
        for i in 0..self.bars.len() { self.draw(i); }
    }

    fn draw(&mut self, i: usize) {
        let bar = &mut self.bars[i];
        if !bar.configured || bar.width == 0 { return; }
        // (each bar its own monitor's workspaces)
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
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState { &mut self.outputs }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) { self.add_bar(qh, output); }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let name = self.outputs.info(&output).and_then(|i| i.name).unwrap_or_default();
        if let Some(b) = self.bars.iter_mut().find(|b| b.output == output) { b.name = name; b.drawn = None; }
        self.refresh();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.bars.retain(|b| b.output != output);
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.bars.retain(|b| &b.layer != layer);
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        if let Some(i) = self.bars.iter().position(|b| &b.layer == layer) {
            let b = &mut self.bars[i];
            if c.new_size.0 > 0 { b.width = c.new_size.0; }
            b.configured = true;
            b.drawn = None;
            self.draw(i);
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState { &mut self.seats }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer { if let Some(p) = self.pointer.take() { p.release(); } }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for e in events {
            if let PointerEventKind::Press { button: 0x110, .. } = e.kind {
                // a workspace's dot: go there
                if let Some(b) = self.bars.iter().find(|b| b.layer.wl_surface().id() == e.surface.id()) {
                    if let Some(&(_, _, id)) = b.hits.iter().find(|(a, z, _)| e.position.0 >= *a && e.position.0 <= *z) {
                        niri::focus_workspace(id);
                    }
                }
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

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

// (FrameCallbackData is part of the compositor's dispatch: named so it's linked)
#[allow(dead_code)]
type _Frame = FrameCallbackData;
