//! monolith-bar: a native prototype of Monolith's shell, to see what one without Quickshell (Qt,
//! QML) costs. A bar per monitor, the hub (quick settings) under it, notification popups and the
//! app launcher. Everything is drawn on the CPU straight into shared memory (no GPU context: that
//! alone is tens of MB), redrawn only when something on it changes; the frosted glass is the
//! compositor's. Panels exist only while open, their buffers with them.
//!   monolith-bar                  the shell
//!   monolith-bar msg launcher|hub  open or close one (for a keybind)

mod balance;
mod fall;
mod menutabs;
mod shadow;
mod appimages;
mod bright;
mod capture;
mod pin;
mod barclock;
mod barpage;
mod editor;
mod shotprev;
mod fx;
mod fx2;
mod toolspage;
mod welcome;
mod widedit;
mod locking;
mod power;
mod wcyber;
mod wclocks;
mod wdot;
mod wfaces;
mod widpaint;
mod wspec;
mod wsfx;
mod check;
mod helper;
mod makepal;
mod niriconf;
mod deskwin;
mod xbuttons;
mod wengine;
mod livegpu;
mod nightlight;
mod playlist;
mod polkit;
mod prefs;
mod profiles;
mod prefs_data;
mod prefs_order;
mod pages;
mod cpick;
mod updates;
mod wellbeing;
mod wellpage;
mod cava;
mod cc;
mod desk;
mod dock;
mod island;
mod faces;
mod glyphs;
mod startmenu;
mod status;
mod draw;
mod hub;
mod hypr;
mod hyprgs;
mod hyprmap;
mod dynmenu;
mod morph;
mod typed;
mod mango;
mod mangoout;
mod hyprmouse;
mod hyprdesk;
mod winmenu;
mod deskicons;
mod iconwin;
mod sidepanel;
mod alttab;
mod icons;
mod launcher;
mod lyrics;
mod lock;
mod menu;
mod niri;
mod notelist;
mod netpage;
mod mediapage;
mod notify;
mod thrown;
mod quick;
mod quicktools;
mod quickdraw;
mod finish;
mod sound;
mod peek;
mod github;
mod sounds;
mod prof;
mod sysdrop;
mod osd;
mod palette;
mod secure;
mod settings;
mod stats;
mod tray;
mod goodbye;
mod dockpick;
mod wall;
mod wallpick;
mod widgets;

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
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
        protocol::{wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
        Connection, Dispatch, Proxy, QueueHandle,
    },
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
    session_lock::{SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure},
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use wayland_protocols::wp::cursor_shape::v1::client::{wp_cursor_shape_manager_v1::WpCursorShapeManagerV1, wp_cursor_shape_device_v1::{WpCursorShapeDeviceV1, Shape as CursorShape}};
use wayland_client::protocol::{wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface};
use locking::{LockSurf, LockWin};

pub const HEIGHT: u32 = 34;
const MARGIN: i32 = 8;

#[derive(Default, Clone, PartialEq)]
pub struct Model {
    pub second: u32,
    pub workspaces: Vec<niri::Workspace>,
    pub title: String,
    pub cpu: u32,
    pub mem: u32,
    pub clock: String,
    /// (the tray changed: drawn again)
    pub tray_rev: u64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BarHit { Workspace(u64), Hub, Launcher, Tray(usize) }

/// a monitor's bars (Desktop mode, as your Monolith is): the taskbar along the bottom (`layer`,
/// as wide as what's in it) and the mini bars at the top (the workspaces, the clock)
#[derive(Default)]
struct BarBlur {
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    spans: Vec<(i32, i32, i32)>,
}

impl BarBlur {
    fn new(manager: Option<&ExtBackgroundEffectManagerV1>, layer: &LayerSurface, qh: &QueueHandle<App>) -> Self {
        Self { effect: manager.map(|m| m.get_background_effect(layer.wl_surface(), qh, ())), spans: Vec::new() }
    }

    fn clear(&mut self) {
        if !self.spans.is_empty() {
            if let Some(effect) = &self.effect { effect.set_blur_region(None); }
            self.spans.clear();
        }
    }

    // Use the painted shape in surface coordinates. This follows modular bars, rounded
    // corners and the dock's slide without blurring the transparent space around them.
    fn update(&mut self, compositor: &CompositorState, enabled: bool, pixels: &[u8], width: i32, scale: i32) {
        if !enabled { self.clear(); return; }
        let Some(effect) = &self.effect else { return };
        let mut spans = Vec::new();
        for (y, row) in pixels.chunks_exact(width as usize * 4).step_by(scale as usize).enumerate() {
            let mut start = None;
            for (x, alpha) in row[3..].iter().step_by(4 * scale as usize).copied().chain(std::iter::once(0)).enumerate() {
                if alpha > 8 {
                    start.get_or_insert(x);
                } else if let Some(left) = start.take() {
                    spans.push((left as i32, y as i32, (x - left) as i32));
                }
            }
        }
        if spans == self.spans { return; }
        let Ok(region) = Region::new(compositor) else { return };
        for &(x, y, w) in &spans { region.add(x, y, w, 1); }
        effect.set_blur_region(Some(region.wl_region()));
        self.spans = spans;
    }
}

impl Drop for BarBlur {
    fn drop(&mut self) { if let Some(effect) = self.effect.take() { effect.destroy(); } }
}

#[derive(Default)]
struct ClickPulse(Option<(f64, f64, Instant)>);

impl ClickPulse {
    fn paint(&mut self, pixels: &mut [u8], w: i32, h: i32, scale: i32) -> bool {
        let Some((x, y, start)) = self.0 else { return false };
        let t = start.elapsed().as_secs_f32() / 0.28;
        if t >= 1.0 { self.0 = None; return false; }
        let scale = scale as f32;
        let r = (8.0 + 13.0 * t) * scale;
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(pixels, w as u32, h as u32) {
            let tint = tiny_skia::Color::from_rgba8(255, 255, 255, (90.0 * (1.0 - t)) as u8);
            draw::Painter::pill(&mut pm, x as f32 * scale - r, y as f32 * scale - r, 2.0*r, 2.0*r, r, tint);
        }
        true
    }
}

struct Bar {
    /// its shadow (Settings → Effects → Shadows; the shell's IslandBar CardShadow: centred under it)
    shadow: Option<shadow::Shadow>,
    /// changing style: the style it was, its width then, and when it started (a moment's morph)
    morph: Option<(island::Spec, u32, Instant)>,
    /// the size last asked of the compositor (bar width, height, at the bottom, hidden)
    size_set: Option<(u32, u32, bool, bool)>,
    click: ClickPulse,
    blur: BarBlur,
    output: wl_output::WlOutput,
    name: String,
    layer: shadow::Placed,
    width: u32,
    scale: i32,
    configured: bool,
    drawn: String,
    /// a frame asked for (arranging: the icons wiggle, slide and settle), and when it was last drawn
    /// where the pointer is along the bar (None: not on it): its module lights up
    hover_x: Option<f32>,
    frame_asked: bool,
    drawn_at: Instant,
    /// a change on it (the focused app, a number, the app under the pointer) fades in
    fade: draw::Fade,
    hits: Vec<(f64, f64, desk::Hit)>,
    /// no taskbar here (bar.hiddenScreens)
    hidden: bool,
    /// tucked away below the screen's edge (auto-hide: bar.show "edge" or "dodge"), the pointer on it,
    /// and the show mode last put on its surface
    tucked: bool,
    hovered: bool,
    applied: String,
    /// sliding away and back (1 there, 0 away past the edge), and its surface moved off the screen
    /// (a 2 px strip left to touch) once it's fully away
    slide: draw::Tween,
    away_set: bool,
    /// rows under the bar that are its surface's too (auto-hide), logical
    extra: u32,
    /// auto-hide: a thin strip along the bottom edge to touch (the bar hides fully below the
    /// screen); the pointer on it
    edge: Option<LayerSurface>,
    edge_hovered: bool,
    /// when the pointer last left the bar or its strip (a moment's grace before it goes: from the
    /// strip onto the bar is a leave and an enter)
    left_at: Option<Instant>,
    minis: Vec<Mini>,
    /// the strips that keep windows clear of the mini bars: the edge, how thick, the strip, set up
    mini_zones: Vec<(&'static str, i32, LayerSurface, bool)>,
    /// the room the mini bars on the bar's own edge want kept (from the screen's edge): the bar
    /// keeps it itself. (A strip of their own there pushed the bar away from its edge: the
    /// compositor places it after the strip)
    zone_min: i32,
    /// the room the bar keeps from windows: its edge and how much (None: none)
    kept: Option<(&'static str, i32)>,
    wall: Wall,
    /// Desktop mode off: the dock (your apps) on a surface of its own
    dock: Option<DockSurf>,
}

/// the dock's surface (island.rs's bar has the rest)
struct DockSurf { shadow: Option<shadow::Shadow>, click: ClickPulse, blur: BarBlur, layer: shadow::Placed, pool: Option<SlotPool>, size: (u32, u32), configured: bool, hidden: bool, hits: Vec<(f64, f64, desk::Hit)>, drawn: String,
    /// a frame asked for (an icon growing or settling)
    frame_asked: bool,
    /// the strip along the screen's edge that brings it back while it's away; the pointer on the
    /// dock or on that strip, and when it last left (it stays a moment: dock.hideDelay)
    edge: Option<LayerSurface>, hovering: bool, edge_hover: bool, left_at: Option<Instant>,
    /// how long it stays after the pointer last left (ms): Hides after, or longer off the edge strip
    grace: u64,
    /// how far in it is (0 away past the edge … 1 in its place), sliding
    show: draw::Tween,
    /// its capsule's size (the surface is that and the room to the edge)
    cap: (u32, u32),
    /// along a side (pointer positions on it are read with x and y swapped, as it's laid out), and
    /// how far its capsule is from the surface's start across (the room to the edge, on the left)
    vert: bool, cross0: f64, anchor: Anchor }

/// a mini bar (0: the workspaces, top left; 1: the clock, top right)
/// a mini bar's setting (bar.minis): where, which modules, when it shows
#[derive(Clone, PartialEq, Debug)]
struct MiniSpec { place: String, modules: Vec<String>, show: String,
    /// its size (Mini bars → Size: 0.6 to 1.6 of its own)
    scale: f32,
    /// windows keep clear of it (unless it goes away by itself)
    clear: bool }
const MINI_PLACES: [&str; 8] = ["top-left", "top", "top-right", "left", "right", "bottom-left", "bottom", "bottom-right"];

/// the mini bars as set ("bar" follows the bar's own show: dodging when it dodges)
fn mini_specs() -> Vec<MiniSpec> {
    let v = prefs::load();
    let bar_show = v["bar"]["show"].as_str().unwrap_or("always").to_string();
    let desk_on = prefs::desk_on(&v);
    v["bar"]["minis"].as_array().into_iter().flatten().filter_map(|m| {
        let place = m["place"].as_str().filter(|p| MINI_PLACES.contains(p)).unwrap_or("top-right").to_string();
        // (the start button and the apps: in the taskbar while Desktop mode is on, like the dock;
        // in the mini bar where you put them otherwise. They were left out always: a mini bar
        // with only them never showed)
        let modules: Vec<String> = m["modules"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).filter(|x| !desk_on || (x != "start" && x != "taskbar")).collect();
        let show = match m["show"].as_str().unwrap_or("bar") { "bar" => if bar_show == "dodge" || bar_show == "edge" { bar_show.clone() } else { "always".to_string() }, x => x.to_string() };
        Some(MiniSpec { place, modules, show, scale: m["scale"].as_f64().filter(|k| *k > 0.0).map_or(1.0, |k| k.clamp(0.6, 1.6)) as f32, clear: m["clear"].as_bool() != Some(false) })
    }).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum MiniKind { Workspaces, Clock, Media, Any }

/// the usual three have their own drawing (measured off the shell); any other set, the bar's modules
fn mini_kind(mods: &[String], sp: &island::Spec) -> MiniKind {
    let m: Vec<&str> = mods.iter().map(|s| s.as_str()).collect();
    // (their own drawing is for the looks it was made for: lines for the workspaces, the pill clock
    // with its seconds and its date under it, the weather with its unit and what it's like, the
    // cover and the title. Set another way, the bar's own modules draw them, with every option)
    let ws_plain = sp.ws_style() == "lines" && !sp.on("ws.hideEmpty", false) && sp.num("ws.gap", -1.0) < 0.0;
    let clock_plain = sp.word("clock.theme", "digital") == "pill" && sp.on("clock.seconds", false) && sp.on("clock.date", true) && sp.word("clock.dateLayout", "stacked") == "stacked"
        && sp.on("clock.weekday", true) && !sp.on("clock.hour12", false) && !sp.on("clock.stackTime", false);
    let weather_plain = sp.on("weather.icon", true) && !sp.on("weather.feels", false) && sp.on("weather.unit", false) && sp.on("weather.desc", false) && sp.unit == "°C";
    let media_plain = sp.on("media.art", true) && sp.on("media.round", true) && sp.word("media.text", "title") == "title";
    match m.as_slice() {
        ["workspaces"] if ws_plain => MiniKind::Workspaces,
        ["clock"] if clock_plain => MiniKind::Clock,
        ["weather", "clock"] if clock_plain && weather_plain => MiniKind::Clock,
        ["media"] | ["media", "visualizer"] if media_plain => MiniKind::Media,
        _ => MiniKind::Any,
    }
}

struct Mini { click: ClickPulse, blur: BarBlur, spec: MiniSpec,
    /// its shadow (the shell's MiniBars: centred under it, as the bar's)
    shadow: Option<shadow::Shadow>, layer: shadow::Placed, width: u32, configured: bool, drawn: String,
    /// sliding away and back (1 there, 0 away past its edge); its surface moved to the strip once away
    slide: draw::Tween, away_set: bool,
    /// a frame asked for (the workspaces' marks gliding)
    frame_asked: bool, hits: Vec<(f64, f64, desk::Hit)>, pool: Option<SlotPool>,
    /// "dodge": out of the way while a window is over it (a 2 px strip left to touch), back while touched
    dodge: bool, tucked: bool, hovered: bool,
    /// its distance from its edge (top or bottom) as last set
    top: i32,
    /// mapped (the media one only while a player has a song)
    shown: bool,
    /// taken out of bar.minis: sliding away, then gone
    leaving: bool,
    /// its surface's size (logical, at its own size), where it is on the screen and where it's
    /// meant to be; on its way there from `glide.1` since `glide.0`
    size: (u32, u32), at: (i32, i32), home: (i32, i32), glide: Option<(Instant, (i32, i32))>, placed: bool,
    /// level with the bar (beside it on its edge): the bar's own room is its room
    level: bool,
    /// how far down each thing on it reaches (one down a side; else empty: all of its height)
    ys: Vec<(f64, f64)>,
    /// its picture as last drawn (carried under the pointer while the mini bars are moved)
    pic: Option<(Vec<u8>, u32, u32)>,
    /// where the pointer is on it (its own: it lit what the pointer was over on the bar), which
    /// of its things that is, and the light coming and going on one that's a single thing
    hover_at: Option<(f64, f64)>, hover_hit: Option<usize>, hover_k: draw::Tween,
    /// when the pointer left it (one that goes away untouched stays MINI_STAY first), when its
    /// surface became the strip at its edge
    left_at: Option<Instant>, strip_at: Option<Instant>,
    /// the pointer is on the dock's edge strip before it (mini_edge_touch)
    strip_held: bool,
    /// the pointer on its strip while it's away: since when, and where (it comes out once it's rested there)
    strip_rest: Option<(Instant, (f64, f64))> }

/// how long the pointer rests on an away mini bar's strip before it comes out (ms): out at the
/// first touch, it came out whenever the pointer went along the screen's edge on its way elsewhere
const MINI_REST: u64 = 250;

/// how long a mini bar that goes away when it isn't touched stays once the pointer's off it (ms)
const MINI_STAY: u64 = 500;

impl Mini {
    /// its place's numbers only (to work out where it sits), the surface shared
    fn vert(&self) -> bool { self.spec.place == "left" || self.spec.place == "right" }
    /// the edge of the screen it's at
    fn edge(&self) -> &'static str { match self.spec.place.as_str() { "left" => "left", "right" => "right", p if p.starts_with("bottom") => "bottom", _ => "top" } }
    /// what's under the pointer on it
    fn hit(&self, x: f64, y: f64) -> Option<desk::Hit> {
        self.hits.iter().enumerate().find(|(k, (a, z, _))| x >= *a && x <= *z && self.ys.get(*k).is_none_or(|(t, b)| y >= *t && y <= *b)).map(|(_, t)| t.2)
    }
    /// where one of its modules is on the screen (logical): for a menu that opens from it
    fn module_at(&self, want: desk::Hit) -> Option<(f64, f64)> {
        let k = self.hits.iter().position(|t| t.2 == want)?;
        let (a, z, _) = self.hits[k];
        let cy = self.ys.get(k).map_or(self.size.1 as f64 / 2.0, |(t, b)| (t + b) / 2.0);
        Some((self.at.0 as f64 + (a + z) / 2.0, self.at.1 as f64 + cy))
    }
}

/// the mini bars being moved: a layer over the whole screen (dimmed; the spots they can go to
/// lit, the one a carried mini bar would land on more), one mini bar carried under the pointer
struct MiniEdit {
    bar: usize, layer: LayerSurface, pool: Option<SlotPool>, size: (u32, u32), configured: bool,
    /// the one carried: which, where it was grabbed (in it), where the pointer is
    drag: Option<(usize, (f64, f64), (f64, f64))>,
    hover_done: bool,
    /// coming in since it opened, going since Done (it fades, then it's gone); a spot lighting up
    /// under what's carried, the Done button under the pointer; the one picked up lifting; a frame asked for
    opened: Instant, closing: Option<Instant>, motion: draw::Motion, lift: draw::Tween, frame_asked: bool,
}

/// a monitor's wallpaper surface (the background layer) and the picture it shows
struct Wall {
    layer: LayerSurface,
    size: (u32, u32),
    /// what it shows, or is being decoded
    path: Option<std::path::PathBuf>,
    pool: Option<SlotPool>,
    /// the picture on screen (the one a change starts from)
    shown: Option<std::path::PathBuf>,
    /// one wallpaper giving way to the next (Settings → Wallpaper → Transition), while it does
    fx: Option<WallFx>,
    turn: u32,
    /// a video wallpaper playing (wall::Live), and its pictures' buffers
    live: Option<wall::Live>,
    live_pool: Option<SlotPool>,
    /// scales a live wallpaper's smaller pictures (a lower quality) up to the screen
    live_view: Option<WpViewport>,
    /// the video players a new wallpaper is taking over from: kept playing under it until it's
    /// all in (or, replaced by a still, until they've played their transition out)
    live_old: Vec<wall::Live>,
    /// a video's still, decoded before its player is all in: put under it then (shown sooner, it
    /// showed for a moment between the old wallpaper and the new video)
    still_wait: Option<(std::path::PathBuf, u32, u32, Vec<u8>)>,
}

/// a wallpaper change under way: both pictures at the screen's size, which transition, how long,
/// since when; its own buffers. All of it let go at the end
struct WallFx { old: Vec<u8>, new: Vec<u8>, w: u32, h: u32, kind: &'static str, ms: f32, start: Instant, pool: SlotPool,
    /// frames drawn and the time they took (said at the end with MONOLITH_BAR_DEBUG)
    frames: u32, spent: Duration }

/// a panel over the screen (the hub, the launcher): its surface, a see-through cover under it that
/// takes a click outside, the compositor's blur, its own buffers. Gone when it closes
struct Panel {
    output: wl_output::WlOutput,
    /// shown this much smaller than it's drawn (fit_of: a big menu on a small screen), else 1
    zoom: f32,
    layer: shadow::Placed,
    cover: LayerSurface,
    viewport: Option<WpViewport>,
    blur: Option<ExtBackgroundEffectSurfaceV1>,
    pool: SlotPool,
    scale: i32,
    size: (u32, u32),
    configured: bool,
    opened: Instant,
    /// its way in hasn't started yet. 1: nothing of it drawn so far; 2: its first picture is being
    /// made, and its way in starts when that's ready (first_draw); 0: started
    fresh: u8,
    closing: Option<Instant>,
    /// one menu turning into another (morph.rs). 1: this one's going into the other, and stays
    /// as it is until the journey's own surface is over it; 2: this one's coming out of the
    /// other, clear until the journey has arrived
    morph: u8,
    /// the menu drawn finished, for its animation's frames (draw::Still); how it opens
    still: Option<Vec<u8>>,
    anim: draw::Anim,
    /// how long it takes to open and close (ms; 0: at once), from the settings when it opened
    timing: (f32, f32),
    /// its corners' radius for the blur behind it, and whether that blur is at the animation's
    /// shape now (put back to the whole menu once it's open)
    blur_r: i32,
    /// what the blur is now: 0 none (the menu still faint), 1 the animation's shape, 2 the whole menu
    blur_state: u8,
    /// a change on it while open fades in (draw::Fade); another frame wanted for that
    fade: draw::Fade,
    more: bool,
    /// Cyberpunk's moving lines on it (finish::ScanKeep: the menu kept, the lines laid on it with
    /// each frame of the screen, scan_frame). Which of those frames is awaited (an older one's
    /// answer isn't acted on); the next whole draw is to keep the menu; when it was last drawn
    /// for something on it; when it was last drawn at all, whole or the lines alone
    scan: finish::ScanKeep,
    scan_turn: u32,
    scan_build: bool,
    touched: Instant,
    scan_seen: Instant,
    /// how it takes the keyboard (given up while a screenshot's being taken over it, then taken back)
    keys: KeyboardInteractivity,
    /// its shadow under it (Settings → Effects → Shadows): None with shadows off
    shadow: Option<shadow::Shadow>,
    /// the menus' tab row over it (Menus share one window with tabs: menutabs.rs)
    tabs: Option<TabRow>,
}

/// the tab row over a menu: its subsurface, the tabs' places (logical: x, w, page), the one
/// pointed at, where it sits and what it was drawn for
struct TabRow { sub: WlSubsurface, surface: wl_surface::WlSurface, pool: SlotPool, hits: Vec<(f32, f32, &'static str)>, hover: Option<usize>, at: (i32, i32), drawn: String }

impl Panel {
    /// the keyboard let go (a screenshot over it) or taken back
    fn hold_keys(&self, on: bool) {
        // (taken back for good: a menu that takes the keyboard when it's clicked isn't given it back
        // by the compositor once the capture's gone, and Escape did nothing)
        let back = if self.keys == KeyboardInteractivity::None { KeyboardInteractivity::None } else { KeyboardInteractivity::Exclusive };
        self.layer.set_keyboard_interactivity(if on { back } else { KeyboardInteractivity::None });
        self.layer.commit();
    }
    /// how far through its opening (or closing: true) it is, by the clock (0..1)
    /// A menu's way in starts with its first picture, not when the menu was asked for. Between
    /// the two the compositor has to answer and the whole page is drawn for the first time (the
    /// slowest draw it ever has: Settings reads the screens, the packages…). With fast animations
    /// that took longer than the way in itself, and the menu was simply there: no zoom, no fade.
    /// Called before its first draw works out how far along it is; the clock is set once more when
    /// that picture is made (where `fresh` is 2), so the drawing's own time doesn't count either
    /// A whole draw of it starts: what was kept for the moving lines holds only if this draw
    /// turns out the same picture (ScanKeep::still_same), and a frame of theirs asked for before
    /// isn't acted on. `by_lines`: drawn for the lines alone (nothing on it changed). Whether
    /// this draw is to keep the menu for them
    fn scan_begin(&mut self, by_lines: bool) -> bool {
        self.scan.doubt();
        self.scan_turn = self.scan_turn.wrapping_add(1);
        self.scan_seen = Instant::now();
        if !by_lines { self.touched = Instant::now(); }
        std::mem::take(&mut self.scan_build)
    }

    fn first_draw(&mut self) {
        if self.fresh != 1 || !self.configured { return; }
        // (asked to be there at once, opened "long ago": left alone)
        if self.closing.is_some() || self.opened.elapsed() > Duration::from_secs(60) { self.fresh = 0; return; }
        self.opened = Instant::now();
        self.fresh = 2;
    }
    fn lin(&self) -> (f32, bool) {
        // (turning into another menu: held where it is, whole; coming out of one: not there yet)
        if self.morph == 1 { return (0.0, true); }
        if self.morph == 2 && self.closing.is_none() { return (0.0, false); }
        let (i, o) = self.timing;
        match self.closing {
            Some(t) => (if o <= 0.0 { 1.0 } else { (t.elapsed().as_secs_f32() * 1000.0 / o).min(1.0) }, true),
            None => (if i <= 0.0 { 1.0 } else { (self.opened.elapsed().as_secs_f32() * 1000.0 / i).min(1.0) }, false),
        }
    }
    /// where it is on its way in (0 gone … 1 there), on the shell's curves: in fast with a long
    /// settle, out gathering then going. Exactly 1 only once it's open, 0 only once it's gone
    fn progress(&self, _open_ms: f32, _close_ms: f32) -> f32 {
        let (t, closing) = self.lin();
        if closing { if t >= 1.0 { 0.0 } else { (1.0 - draw::curve(draw::EXIT, t)).clamp(0.0005, 0.9985) } }
        else if t >= 1.0 { 1.0 } else { draw::curve(draw::ENTER, t).clamp(0.0, 0.9985) }
    }
    /// how solid it is on its way: in on a cubic out, out on a quad in (the fade holds back so its
    /// way out is seen), as the shell's cardFade
    fn alpha(&self) -> f32 {
        let (t, closing) = self.lin();
        // (the style's own effect, fx.rs: how far along it is by the clock, under 0 when going)
        if let draw::Anim::Fx(_) = self.anim { return if closing { -(t.max(0.0001)) } else { t }; }
        if closing { 1.0 - t * t } else { 1.0 - (1.0 - t).powi(3) }
    }
    /// How solid what goes with the menu is (its shadow under it, its row of tabs over it: surfaces
    /// of their own, which the menu's picture doesn't carry). With the usual ways in and out, as
    /// solid as the menu. With a style's own effect (`alpha` is then how far along it is, under 0
    /// when going) they come in once the menu is there enough and are gone before it is: the
    /// effect takes the menu apart inside its box, and a shadow left at full strength stood round
    /// nothing (it even came back as the menu went: how far along was read as how solid).
    fn beside_alpha(&self) -> f32 {
        let draw::Anim::Fx(kind) = self.anim else { return self.alpha().clamp(0.0, 1.0) };
        let (t, closing) = self.lin();
        beside_fx(fx::blur_moments(kind), t, closing)
    }
    fn gone(&mut self) {
        if let Some(v) = self.viewport.take() { v.destroy(); }
        if let Some(b) = self.blur.take() { b.destroy(); }
        if let Some(sh) = self.shadow.take() { sh.destroy(); }
        if let Some(t) = self.tabs.take() { t.sub.destroy(); t.surface.destroy(); }
    }

    /// the tab row for this frame (sent with the menu's commit): over the box (x, y, w, logical), the
    /// `current` page's tab lit, as solid as `alpha`
    fn tabs_frame(&mut self, painter: &mut draw::Painter, (x, y, w): (f32, f32, f32), current: &str, alpha: f32) {
        let sc = self.scale;
        let Some(t) = &mut self.tabs else { return };
        let at = (x.round() as i32, (y - menutabs::H - menutabs::GAP).round() as i32);
        if at != t.at { t.sub.set_position(at.0, at.1); t.at = at; }
        let a = (alpha.clamp(0.0, 1.0) * 20.0).round() / 20.0;
        let key = format!("{w:.0} {current} {:?} {a} {:?}", t.hover, painter.colors.text);
        if key == t.drawn { return; }
        let (pw, ph) = ((w * sc as f32).round().max(1.0) as i32, (menutabs::H * sc as f32).round() as i32);
        if t.pool.len() < (pw * ph * 4) as usize { let _ = t.pool.resize((pw * ph * 4) as usize * 2); }
        let Ok((buffer, canvas)) = t.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let need = (pw * ph * 4) as usize;
        t.hits = menutabs::paint(painter, &mut canvas[..need], pw as u32, ph as u32, sc as f32, current, t.hover);
        if a < 0.999 { let k = (a * 256.0) as u16; for b in canvas[..need].iter_mut() { *b = ((*b as u16 * k) >> 8) as u8; } }
        t.surface.set_buffer_scale(sc);
        let _ = buffer.attach_to(&t.surface);
        t.surface.damage_buffer(0, 0, pw, ph);
        t.surface.commit();
        t.drawn = key;
    }

    /// its shadow for this frame (sent with the menu's own commit, as a subsurface's is): under the
    /// box it's drawn as (`rect`, logical, in the surface; None: all of it), as solid as `alpha`.
    /// Drawn again only when the box, its look or how solid it is changed
    fn shadow_frame(&mut self, rect: Option<(f32, f32, f32, f32)>, alpha: f32, colors: &palette::Colors) {
        // (on its way in or out the menu is drawn smaller or moved, about the middle of its
        // surface: its shadow with it. It stood at the full size before, round a smaller menu)
        let (sx, sy, dy) = draw::anim_box(self.anim, self.progress(0.0, 0.0), 1.0);
        let (x, y, w, h) = rect.unwrap_or((0.0, 0.0, self.size.0 as f32, self.size.1 as f32));
        // (the side panel coming in from the right: its shadow with it)
        let x = x + draw::anim_dx(self.anim, self.progress(0.0, 0.0), self.size.0 as f32).round();
        // (a menu shown smaller than it's drawn: its shadow round what's shown)
        let z = self.zoom;
        let (x, y, w, h, dy) = (x * z, y * z, w * z, h * z, dy * z);
        let mv = ((sx, sy, dy) != (1.0, 1.0, 0.0)).then(|| shadow::clipped(shadow::Move { sx, sy, dy, cx: self.size.0 as f32 * z / 2.0, cy: self.size.1 as f32 * z / 2.0 }, (y, h), self.size.1 as f32 * z));
        let Some(sh) = &mut self.shadow else { return };
        let r = draw::corner_now(self.blur_r as f32, w / z, h / z) * z;
        shadow::frame_moved(sh, (x, y, w, h), r, alpha, shadow::look_in(colors), mv);
    }
}

/// a shadow or a tab row beside a menu a style's effect draws (`moments`: when the blur behind it
/// comes on as it arrives, and until when it stays as it goes): in with the blur and whole at
/// the end; going, fading from the start and gone when the blur is
fn beside_fx((come, go): (f32, f32), t: f32, closing: bool) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if closing { 1.0 - fx::smooth(0.0, (1.0 - go).max(0.05), t) } else { fx::smooth(come.min(0.95), 1.0, t) }
}

#[cfg(test)]
mod beside_test {
    use super::*;
    /// with a style's effect the shadow is whole only while the menu is: none when it starts
    /// coming, none left when it's gone (it used to be at full strength then)
    #[test]
    fn a_shadow_goes_with_its_menu() {
        for k in [fx::Kind::Cyber, fx::Kind::Fjord, fx::Kind::Industrial, fx::Kind::Doodle, fx::Kind::Liquid, fx::Kind::Paper, fx::Kind::Terminal, fx::Kind::Concrete, fx::Kind::Luxe] {
            let m = fx::blur_moments(k);
            assert!(beside_fx(m, 0.0, false) < 0.01 && beside_fx(m, 1.0, false) > 0.99, "{:?} coming", m);
            assert!(beside_fx(m, 0.0, true) > 0.99 && beside_fx(m, 1.0, true) < 0.01, "{:?} going", m);
            // (gone by the time the blur behind it is, never coming back)
            assert!(beside_fx(m, 1.0 - m.1, true) < 0.01);
            let mut last = 1.0;
            for i in 0..=20 { let a = beside_fx(m, i as f32 / 20.0, true); assert!(a <= last + 1e-6); last = a; }
        }
    }
}

/// the control center's box gliding from one page's to another's (another width or place): both as
/// (x, y, w, h) in its surface (logical), which covers both meanwhile; its clock starts once the
/// surface is that big (its first frame then)
struct BoxGlide { from: [f32; 4], to: [f32; 4], t0: Option<Instant>, dur: f32 }

impl BoxGlide {
    /// the box now, and whether it's still on its way (STANDARD, as the height's glide)
    fn now(&mut self) -> ([f32; 4], bool) {
        let t0 = *self.t0.get_or_insert_with(Instant::now);
        let k = if self.dur <= 0.0 { 1.0 } else { (t0.elapsed().as_secs_f32() / self.dur).min(1.0) };
        let e = draw::curve(draw::STANDARD, k);
        (std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * e), k < 1.0)
    }
}

struct HubWin {
    /// Dynamic (How menus open): wanted for this opening or closing; the bar's module it came out
    /// of (it goes back into it); the journey's own surface while it lasts (dynmenu.rs)
    dyn_want: bool, dyn_from: Option<[f32; 4]>, dynm: Option<dynmenu::Dyn>,
    /// what moves by itself on it (draw::Motion), what's held under the pointer
    motion: std::cell::RefCell<draw::Motion>, pressed: Option<cc::Hit>,
    /// made taller or shorter while it was still opening (the Network and Media pages fit what's on
    /// them): its opening starts once it's that size, not part-way through
    reopen: bool,
    /// its height as drawn (logical), gliding to a new page's: the surface meanwhile as tall as the
    /// taller of the two, the panel drawn in its middle at this height
    ht: draw::Tween,
    /// the surface made taller for a glide: where the glide set off from (it starts once it's that tall)
    ht_wait: Option<f32>,
    /// where a new size puts it (top, left), sent with the first picture of that size: sent at once,
    /// the old picture showed at the new place for a frame or two and the menu jumped
    place_next: Option<(i32, i32)>,
    /// where its surface's top left is on the screen (logical: left, top), as last sent
    at: (i32, i32),
    /// gliding to another page that's another width or in another place (Gaming): the box it's
    /// drawn as going from one to the other inside a surface over both (hub_resize)
    bx: Option<BoxGlide>,
    p: Panel, hits: Vec<(f32, f32, f32, f32, cc::Hit)>, hover: Option<cc::Hit>, drag: Option<(usize, f32)>, last_set: Instant, uptime: String,
    /// its tab, and what the others show (read when they open; the pings every 3 s while Monitor shows)
    tab: usize, clips: Vec<String>, info: Vec<(String, String)>, disks: Vec<(String, u64, u64)>, pings: Vec<f32>, ping_feed: Arc<AtomicBool>,
    /// a power button being held (which, since), one let go too soon (which, when)
    hold: Option<(usize, Instant)>, hint: Option<(usize, Instant)>,
    /// the Calendar page's month (0: this one)
    month: i32,
    /// the Network page: its data (read every 5 s while it shows), state, controls, the one hovered
    net: netpage::State, net_data: netpage::Data, net_feed: Arc<AtomicBool>, net_hits: std::cell::RefCell<Vec<(f32, f32, f32, f32, netpage::Hit)>>, net_hover: Option<netpage::Hit>,
    /// the Media page: its tab, the player's extras, the audio, the equaliser, the output list open,
    /// its controls and the one hovered, the cover's colour
    mp_tab: usize, mp_player: mediapage::Player, mp_sound: sound::Data, mp_eq: mediapage::Eq, mp_out_open: bool, mp_feed: Arc<AtomicBool>,
    mp_hits: std::cell::RefCell<Vec<(f32, f32, f32, f32, mediapage::Hit)>>, mp_hover: Option<mediapage::Hit>, mp_tone: Option<(String, tiny_skia::Color)>,
    /// a slider of the Media page held (which, its box): it follows the pointer until it's let go
    mp_drag: Option<(mediapage::Hit, (f32, f32, f32, f32))>,
    /// a preset just picked: when, and the bands as they were (its wave goes through them from there)
    mp_wave: Option<(Instant, [f32; 10])>,
    wb_back: i64, wb_data: serde_json::Value, wb_hits: std::cell::RefCell<Vec<(f32, f32, f32, f32, wellpage::Hit)>>, wb_hover: Option<wellpage::Hit>,
    /// Tools: the page's state, its notes, what's under the pointer, its controls
    tl: toolspage::Tools, tl_notes: Vec<toolspage::Note>, tl_hover: Option<toolspage::Hit>, tl_hits: std::cell::RefCell<Vec<(f32, f32, f32, f32, toolspage::Hit)>> }

/// the settings, open
/// the capture menu: what's frozen and picked, a full-screen surface on every monitor
struct CapWin { cap: capture::Cap, surfs: Vec<CapSurf> }
struct CapSurf { name: String, layer: LayerSurface, pool: Option<SlotPool>, size: (u32, u32), scale: i32, configured: bool, hits: Vec<(f32, f32, f32, f32, capture::Hit)>,
    /// the frozen picture at the buffer's size, plain and dimmed (made once), and what was drawn last
    base: Option<capture::Base>, drawn: String }

/// arranging the widgets: a full-screen surface on every monitor
/// (last: the screen the pointer was last on, drawn again with the one it's on now: a widget
/// dragged across leaves the one and arrives on the other)
struct WEditWin { e: widedit::Edit, surfs: Vec<WSurf>, last: String,
    /// what each widget (by its id) showed when it was last drawn: the time, the song… (live_key)
    live: std::collections::HashMap<String, String>,
    /// a file dialog is open for it: the editor is under the windows meanwhile (the dialog opened beneath it)
    picking: bool,
    /// closed: fading away (nothing on it answers any more), gone once it has. It waits for the
    /// desktop's widgets to be back under it first (`fading`: they are, it's on its way out):
    /// drawing them in the middle of the fade held it up for a few frames
    closing: bool, shut_at: Option<Instant>, fading: bool }
/// (dirty: something on it changed; drawn once its screen shows a frame, one draw a frame. anim:
/// something on it is on its way somewhere, the next frame moves it on.) Its picture is kept
/// (widpaint::Stage) and its buffers too, each with the boxes it hasn't been given yet (None: all
/// of it): a frame draws and damages only what changed
struct WSurf { name: String, layer: LayerSurface, pool: Option<SlotPool>, bufs: Vec<(smithay_client_toolkit::shm::slot::Buffer, Option<Vec<[i32; 4]>>)>, stage: widpaint::Stage, size: (u32, u32), scale: i32, configured: bool, hits: Vec<widedit::Zone>, dirty: bool, anim: bool }

/// a workspace switch's effect playing on a screen (wsfx.rs)
/// shutting down, restarting, logging out, going to sleep: the goodbye that plays first (goodbye.rs)
/// (`style`: which one plays; `preview`: Settings' Preview, nothing done at its end)
struct ByeWin { action: String, began: Instant, shown: Option<Instant>, closing: Option<Instant>, acted: Option<Instant>,
    shots: Arc<std::sync::Mutex<(usize, Vec<(String, goodbye::Shot)>)>>, want: usize, surfs: Vec<ByeSurf>, style: goodbye::Style, preview: bool }
/// a screen's goodbye. Its buffers are kept, each with whether it holds the settled background
/// (then only the card's box is drawn again); `fade`: a black pixel on a subsurface stretched
/// over the screen, its opacity the last fade (the whole screen darkened by hand was 15 ms a frame)
struct ByeSurf { name: String, layer: LayerSurface, pool: Option<SlotPool>, bufs: Vec<(smithay_client_toolkit::shm::slot::Buffer, bool)>, size: (u32, u32), scale: i32, configured: bool, shot: Option<goodbye::Shot>, back: Option<Vec<u8>>,
    fade: Option<(wl_surface::WlSurface, WlSubsurface, WpViewport, SlotPool)> }

impl Drop for ByeSurf {
    fn drop(&mut self) {
        if let Some((s, sub, vp, _)) = self.fade.take() { vp.destroy(); sub.destroy(); s.destroy(); }
    }
}
struct WsAnim { name: String, layer: LayerSurface, pool: Option<SlotPool>, size: (u32, u32), scale: i32, configured: bool, start: Instant, ms: u64, kind: wsfx::Kind, dir: f32, seed: f32,
    /// drawn smaller and scaled up by the compositor (wsfx::shrink); None: no viewporter, drawn full size
    viewport: Option<WpViewport> }

/// a pinned screenshot (pin.rs)
struct PinWin { img: tiny_skia::Pixmap,
    /// the picture as it's shown (the buffers' order: blue first; `img` is as its file has it)
    shown: tiny_skia::Pixmap,
    output: wl_output::WlOutput, x: i32, y: i32, w: u32, h: u32, see: f32, hover: bool, hit: Option<pin::Hit>,
    /// held: how far the pointer has gone since (its own movements), whether it has moved yet; the
    /// last click (double-click)
    grab: Option<(f64, f64, bool)>, last: Option<Instant>,
    layer: LayerSurface, pool: Option<SlotPool>, configured: bool, scale: i32, hits: Vec<(f32, f32, f32, f32, pin::Hit)> }

/// the screenshot editor's window (editor.rs): a window like any app's, to move and resize
struct EditWin { win: smithay_client_toolkit::shell::xdg::window::Window, pool: Option<SlotPool>, size: (u32, u32), scale: i32, configured: bool, ed: editor::Editor,
    hits: Vec<(f32, f32, f32, f32, editor::Hit)>, at: (f32, f32) }

/// the card after a screenshot (shotprev.rs): its file and whether that was saved, its picture small,
/// since when its time runs (the pointer on it holds it), when it began to show and to go
struct ShotWin { file: String, saved: bool, img: Option<tiny_skia::Pixmap>, output: wl_output::WlOutput, layer: LayerSurface, pool: Option<SlotPool>, scale: i32, configured: bool,
    hits: Vec<(f32, f32, f32, f32, shotprev::Hit)>, hover: Option<shotprev::Hit>, over: bool, since: Instant, stay: f32, shown: Instant, closing: Option<Instant> }

/// the welcome tour (welcome.rs), full screen on the focused monitor
struct WelcomeWin { /// when it was last drawn (never more than ~660 times a second, whatever asks)
    drawn: Instant, tour: welcome::Tour, output: wl_output::WlOutput, layer: LayerSurface, pool: Option<SlotPool>, size: (u32, u32), scale: i32, configured: bool, hits: Vec<(f32, f32, f32, f32, welcome::Hit)>, hover: Option<welcome::Hit> }

/// Alt+Tab's card on Hyprland (alttab.rs)
struct AltWin { layer: LayerSurface, pool: Option<SlotPool>, size: (u32, u32), scale: i32, configured: bool, geo: alttab::Geo, hits: Vec<(f32, f32, f32, f32, usize)>,
    /// coming in since its first picture, going since Alt was let go (it fades and is gone)
    opened: Option<Instant>, closing: Option<Instant>,
    /// the chosen window's outline, gliding to it; the row it was laid out from
    ring: Option<(draw::Tween, draw::Tween)>, first_row: usize,
    /// the card as last drawn whole (what fades out), a frame asked for
    pic: Option<tiny_skia::Pixmap>, frame_asked: bool }

/// a global shortcut's name (its events), and the manager's (none)
struct GsShortcut(String);
struct GsManager;
impl smithay_client_toolkit::dispatch2::Dispatch2<hyprgs::client::hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1, App> for GsManager {
    fn event(&self, _: &mut App, _: &hyprgs::client::hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1, _: hyprgs::client::hyprland_global_shortcuts_manager_v1::Event, _: &Connection, _: &QueueHandle<App>) {}
}
impl smithay_client_toolkit::dispatch2::Dispatch2<hyprgs::client::hyprland_global_shortcut_v1::HyprlandGlobalShortcutV1, App> for GsShortcut {
    fn event(&self, app: &mut App, _: &hyprgs::client::hyprland_global_shortcut_v1::HyprlandGlobalShortcutV1, e: hyprgs::client::hyprland_global_shortcut_v1::Event, _: &Connection, _: &QueueHandle<App>) {
        use hyprgs::client::hyprland_global_shortcut_v1::Event;
        let pressed = matches!(e, Event::Pressed { .. });
        app.global_key(&self.0, pressed);
    }
}

/// a window's menu (Desktop mode on Hyprland, winmenu.rs)
struct WinMenuWin { m: winmenu::Menu, p: Panel, hits: Vec<(f32, f32, f32, f32, &'static str, i64)>, hover: Option<usize> }

/// adding apps to the dock: the picker over it (dockpick.rs)
/// the user card's power button held (a second: it happens): the widget, which, held since (and
/// how full it was then), letting go (how full, when), done (when: a flash, then it drains)
struct WHold { wi: usize, id: u8, since: Option<(Instant, f32)>, drain: Option<(f32, Instant)>, done: Option<Instant> }
impl WHold {
    /// how full (0..1) and the flash (1 → 0); None once it's all over
    fn now(&self) -> Option<(f32, f32)> {
        let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
        let k = |x: f32| x.clamp(0.0, 1.0);
        // (half a second at the animation speed; the second it's held is a real second)
        let half = (draw::ms(500.0) * 1000.0).max(1.0);
        if let Some(d) = self.done {
            let t = ms(d);
            // full: a white flash fading out fast; after a moment and a half it drains
            if t < 1500.0 { return Some((1.0, (1.0 - k(t / half)).powi(4))); }
            let x = k((t - 1500.0) / half);
            return if x >= 1.0 { None } else { Some(((1.0 - x).powi(3), 0.0)) };
        }
        if let Some((at, from)) = self.since { return Some((k(from + at.elapsed().as_secs_f32()), 0.0)); }
        if let Some((lvl, at)) = self.drain {
            let x = k(ms(at) / half);
            return if x >= 1.0 { None } else { Some((lvl * (1.0 - x).powi(3), 0.0)) };
        }
        None
    }
}
struct DockPickWin { p: Panel, st: dockpick::State, hits: Vec<(f32, f32, f32, f32, dockpick::Hit)> }
/// a menu about to turn into another (morph.rs): which (App::menu_panel), its finished picture,
/// where it is on its screen, the blur behind it (its corner), when it was noted
struct MorphFrom { kind: u8, pic: morph::Pic, rect: [f32; 4], output: wl_output::WlOutput, scale: i32, blur: Option<i32>, at: Instant }

struct AppImgWin { p: Panel, st: appimages::State, hits: Vec<(f32, f32, f32, f32, appimages::Hit)> }

struct SetWin { p: Panel, st: prefs::Prefs, hits: Vec<(f32, f32, f32, f32, prefs::Hit)>, h: u32,
    /// the page shown (a new one fades in over the old: what the old looked like, since when)
    page_tab: &'static str,
    page_from: Option<(Vec<u8>, Instant)> }

/// a desktop widget's surface
impl WidgetWin {
    /// a point on its surface as its own picture has it (turned back about the middle when it's turned)
    fn own(&self, x: f64, y: f64) -> (f64, f64) {
        if self.rot == 0.0 { return (x, y); }
        let (cx, cy) = (self.boxed.0 as f32 / 2.0, self.boxed.1 as f32 / 2.0);
        let (ux, uy) = widedit::unturn(x as f32, y as f32, cx, cy, self.rot);
        ((ux - (self.boxed.0 as f32 - self.spec.w as f32) / 2.0) as f64, (uy - (self.boxed.1 as f32 - self.spec.h as f32) / 2.0) as f64)
    }
}

struct WidgetWin {
    /// turned by so many degrees (its Angle), in a box this big (its own size when upright)
    rot: f32,
    boxed: (u32, u32),
    spec: widgets::Spec,
    output: wl_output::WlOutput,
    layer: shadow::Placed,
    blur: Option<ExtBackgroundEffectSurfaceV1>,
    pool: Option<SlotPool>,
    scale: i32,
    configured: bool,
    buttons: Vec<(f32, f32, f32, f32, u8)>,
    hover: Option<u8>,
    drawn: String,
    /// a frame asked for (the record, animating): one at a time; when it was last drawn
    frame_asked: bool,
    drawn_at: Instant,
    /// a timer's set for its next picture (one that moves all the time, kept to 60 a second)
    sweep_wait: bool,
    /// its shadow (Desktop → Widget shadows, or its own), under its card
    shadow: Option<shadow::Shadow>,
}

/// the wallpaper picker, open (its thumbnails made on a thread while it is)
struct PickWin {
    p: Panel,
    st: wallpick::State,
    asked: Vec<usize>,
    asks: std::sync::mpsc::Sender<Vec<wallpick::ThumbRequest>>,
    hits: Vec<(f32, f32, f32, f32, wallpick::Hit)>,
    /// the full-screen dim behind it can be drawn (its surface configured)
    cover_ok: bool,
    /// an arrow held in the coverflow: which way, since when, which hold (a newer one stops the old timer)
    hold: Option<(i64, Instant, u64)>,
    hold_gen: u64,
    /// a frame asked for and not come yet: changes wait for it (one buffer a frame; drawn on
    /// every thumbnail, faster than the compositor gave buffers back, the pool grew to 500 MB)
    frame_pending: bool,
    dirty: bool,
}

/// a tray app's menu, open
struct MenuWin { p: Panel, key: String, entries: Vec<tray::Entry>, rows: Vec<(f32, f32, f32, f32, usize)>, hover: Option<usize> }
/// the app whose menu is open (a right click on it in the dock or the taskbar): the dock's name
/// for it, its desktop file's, its actions' commands, its windows
struct AppMenu { id: String, desktop: Option<String>, name: String, icon: String, actions: Vec<String>, wins: Vec<u64> }

struct LauncherWin { p: Panel, kind: launcher::Kind, icons: icons::Icons, apps: Vec<launcher::Entry>, results: Vec<usize>, query: String, sel: usize, top: usize, hover: Option<usize>, rows: Vec<(f32, f32, f32, f32, usize)>,
    /// the first row as drawn, in rows: gliding to where the wheel (or the arrows) took it; where
    /// the pointer last was on it (what's under it changes as the list glides under it)
    glide: draw::Glide, ptr: Option<(f64, f64)>,
    /// Desktop mode's start menu (the app search in its place)
    start: Option<startmenu::Start>,
    /// the app launcher laid out as the shell's search page (favourites, the grid); how many of
    /// `apps` are apps (after them: a command, emojis, files or a sum's answer while typed), the
    /// emojis once `:` was typed, and whether the arrows moved the grid's selection
    lay: Option<launcher::Lay>, base: usize, emojis: Option<Vec<launcher::Entry>>, keyed: bool }

/// what game mode changed (put back when it ends; also kept in the settings as gaming.session)
#[derive(Clone)]
struct GameBefore { dnd: bool, awake: bool, profile: String }

/// polkit's password dialog, open
struct PolkitWin { p: Panel, hits: Vec<(f32, f32, f32, f32, polkit::Hit)>, hover: Option<polkit::Hit> }

/// "Not in the native shell yet": a command it doesn't have, and no Quickshell to help
fn notify_missing(what: &str) {
    let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Not something Monolith has", &format!("\"{what}\"")]).spawn();
}

/// the bell's list, open (over the bell; scrolled `scroll`)
struct NoteListWin { p: Panel, hits: Vec<(f32, f32, f32, f32, notelist::Hit)>, hover: Option<notelist::Hit>, scroll: f32, glide: draw::Glide,
    /// where it sits on its screen: its left, how far from its edge, and whether that's the top
    /// (its cards are thrown from there); the card's height as drawn in its surface, and from where
    left: i32, gap: i32, top: bool, shown: (f32, f32),
    /// the side panel (Mod+V, sidepanel.rs) rather than the bell's list: the same notifications,
    /// in a tall card at the screen's right edge with the time, the weather, the month and the song
    /// over them; its top part as last made (what it showed, the picture, its buttons)
    side: bool, side_top: Option<(String, Vec<u8>, Vec<(f32, f32, f32, f32, notelist::Hit)>)> }

/// the speaker's drop-down, open (its data read while it is)
/// the Now playing peek, open (peek.rs): its card, its controls, which is pointed at
struct PeekWin { p: Panel, hits: Vec<(f32, f32, f32, f32, peek::Hit)>, hover: Option<peek::Hit> }

struct SoundWin { p: Panel, hits: Vec<(f32, f32, f32, f32, sound::Hit)>, hover: Option<sound::Hit>, drag: Option<(sound::Level, f32)>, expanded: bool, last_set: Instant, feed: Arc<AtomicBool>, data: sound::Data }

/// the stats' drop-down, open
struct SysWin { p: Panel, hits: Vec<(f32, f32, f32, f32, sysdrop::Hit)>, hover: Option<sysdrop::Hit> }

/// the notification popups' surface (only while there are some)
/// the layer swiped popups are held and thrown on: the whole screen, taking no clicks, there only
/// while something's on it
struct ThrowWin { output: wl_output::WlOutput, layer: LayerSurface, pool: SlotPool, scale: i32, size: (u32, u32), configured: bool,
    cards: Vec<thrown::Card>, last: Instant, frame_asked: bool, prev: Option<(i32, i32, i32, i32)> }
/// a press on a popup: a click if let go in place, a swipe once it's moved sideways (its speed kept,
/// px/ms, for the flick)
struct PopPress { id: u32, act: Option<String>, x0: f64, last_x: f64, last_t: Instant, speed: f64, dragging: bool,
    /// on a card in the notifications' list (what a click there does), not a popup
    list: Option<notelist::Hit> }

/// a screen's Quick access: a thin strip along each of its edges that's on (resting the pointer
/// there brings the bar out), the edge and place the pointer rests at and its wait, and the bar
struct QuickScreen { output: wl_output::WlOutput, name: String, strips: Vec<(String, LayerSurface)>, resting: Option<(String, f64)>, wait: u64, bar: Option<QuickBar> }
/// the bar while it's out: one surface along its whole edge (so opening never resizes it), the bar
/// drawn where it is; how far out (0..1), how far open (0..1), and what's pressed or pointed at
struct QuickBar { layer: LayerSurface, pool: SlotPool, scale: i32, size: (u32, u32), configured: bool, edge: String, pos: f32,
    shown: draw::Tween, open: draw::Tween, expanded: bool, pinned: bool, tool: usize, hover: Option<quick::Hit>, hits: Vec<(f32, f32, f32, f32, quick::Hit)>,
    on_it: bool, by_edge: bool, pull: f32, drag: Option<f64>, frame_asked: bool, turn: u64,
    /// the open tool's buttons and the one pointed at
    tool_hits: Vec<(f32, f32, f32, f32, quicktools::Hit)>, tool_hover: Option<quicktools::Hit>,
    /// switching tools: the one being left and when, and the highlight's place on the rail (gliding)
    shown_tool: usize, leaving: Option<(usize, Instant)>, sel: draw::Tween,
    /// the drawing pad held: the pad's (or the size slider's) box in the surface
    draw_drag: Option<(f32, f32, f32, f32, bool)>,
    /// the screen it's on (logical), and the open tool's size gliding to what's picked (normal, Bigger, Fullscreen)
    screen: (f32, f32), cw: draw::Tween, ch: draw::Tween,
    /// while its size glides: the bigger size's tool drawn once (tool, w, h), shown through the box
    snap: Option<(String, u32, u32, tiny_skia::Pixmap)>,
    /// the part drawn last time (buffer pixels), for what changed
    dmg: Option<(i32, i32, i32, i32)>,
    /// a still tool (calculator, converter, notes) as drawn last, kept while nothing about it changes:
    /// what it was drawn for, the picture, its buttons
    kept: Option<(String, tiny_skia::Pixmap, Vec<(f32, f32, f32, f32, quicktools::Hit)>)>,
    /// the blur behind it (Blur behind panels), the box it was last set to (none: off)
    blur: Option<ExtBackgroundEffectSurfaceV1>, blur_at: Option<(i32, i32, i32, i32, i32)> }

impl Drop for QuickBar {
    fn drop(&mut self) { if let Some(b) = self.blur.take() { b.destroy(); } }
}

struct Popups {
    output: wl_output::WlOutput,
    /// where its surface is held on the screen, and how far from the top and the bottom
    anchor: Anchor, room: (i32, i32),
    layer: LayerSurface,
    blur: Option<ExtBackgroundEffectSurfaceV1>,
    pool: SlotPool,
    scale: i32,
    height: u32,
    configured: bool,
    boxes: Vec<(f32, f32, f32, f32, u32, Option<String>)>,
    hover: Option<u32>,
}

enum Ipc { Goodbye(Option<String>), List(launcher::Kind), Hub, Cc(usize), Page(String), WallNext, DeskMax, DeskShow, DeskIconUp, DeskBars, AutoHide, AppImages, Capture(bool, bool, bool), WidEdit(bool), PinFile(String), EditFile(String), Record, Timer(u32), Welcome, DockEdit, DeskPreview(Option<(i32, i32, i32, i32)>), DeskMenu(String, i32, i32, bool, bool, String), Lock, Brightness(bright::Ask), Wallpapers, Settings }

/// a side of a screen that opens a menu when the pointer rests on it (App::edge_sync)
struct EdgeSensor { name: String, edge: String, page: String, layer: LayerSurface, viewport: Option<WpViewport>, pool: SlotPool }

impl Drop for EdgeSensor {
    fn drop(&mut self) { if let Some(v) = self.viewport.take() { v.destroy(); } }
}

/// the screens dimmed a little before the lock (Settings → Lock & idle → Dim first; the shell's
/// status/Dim.qml): a black pixel stretched over each screen, its opacity gliding
/// a strip of the Frame style's border round a screen (Bar → Style → Frame): down the left or right
/// side (with the inside corners there) or along the bottom, keeping windows clear of it
struct FramePart { screen: String, side: u8, layer: LayerSurface, pool: Option<SlotPool>, size: (u32, u32), configured: bool, drawn: String }

struct DimSurf { layer: LayerSurface, viewport: Option<WpViewport>, pool: SlotPool, size: (u32, u32), configured: bool }

/// what being idle does (Settings → Power: idle.*)
#[derive(Clone, Debug)]
enum IdleWhat { Lock, ScreenOff, Suspend, Quiet, Dim,
    /// your own (idle.actions): its command when you're away, the other when you're back
    Action(String, String) }

/// the volume pop-up (only while it shows)
/// (icon: the bubble's in place of the volume's or the layout's (Caps Lock, …); size and upright: as
/// Settings → OSD → Direction said when it came up)
struct Osd { output: wl_output::WlOutput, layer: LayerSurface, pool: SlotPool, scale: i32, configured: bool, level: osd::Level, shown: Instant, until: Instant, layout: Option<String>, blur: Option<ExtBackgroundEffectSurfaceV1>, icon: Option<&'static str>, size: (u32, u32), upright: bool,
    /// the level as drawn, on its way to `level`'s, and when it was last moved on (None: not drawn yet)
    glide: osd::Glide, glided: Option<Instant> }

/// game mode's performance overlay: CPU and GPU in a corner, over everything, clicks going through
struct PerfWin { output: wl_output::WlOutput, layer: LayerSurface, pool: SlotPool, scale: i32, configured: bool }
const PERF_SIZE: (u32, u32) = (236, 62);

impl Drop for Osd {
    fn drop(&mut self) { if let Some(b) = self.blur.take() { b.destroy(); } }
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
    /// the cursor's shape (wp_cursor_shape): the manager, the pointer's device, the serial of the
    /// pointer's last entering a surface (a shape is set with it), and the shape set now
    cursor_mgr: Option<WpCursorShapeManagerV1>, cursor_dev: Option<WpCursorShapeDeviceV1>, cursor_serial: u32, cursor_now: Option<CursorShape>,
    /// subsurfaces: the menus' shadows (shadow.rs)
    subcomp: Option<WlSubcompositor>,
    /// the shadows that are layer surfaces of their own (Hyprland), to know one's configure by
    shadow_links: std::cell::RefCell<Vec<std::rc::Weak<std::cell::RefCell<shadow::Link>>>>,
    bars: Vec<Bar>,
    model: Model,
    niri: niri::State,
    stats: stats::Stats,
    painter: draw::Painter,
    pointer: Option<wl_pointer::WlPointer>,
    /// the pointer's own movements (a pin dragged: the surface moves under it, its positions don't say how far)
    rel: smithay_client_toolkit::seat::relative_pointer::RelativePointerState,
    rel_ptr: Option<smithay_client_toolkit::reexports::protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    hub: Option<HubWin>,
    /// one menu turning into another (morph.rs): the journey under way; the menu it starts from,
    /// noted when the other's key came, until that other is made; a list of the launcher's kept
    /// on screen while another list takes its place
    morph: Option<morph::Morph>,
    /// Desktop mode switched on: the bar on its way down to the taskbar's place
    /// the menus shown smaller than drawn (a small screen), and by how much: the pointer on them is told as drawn
    zooms: Vec<(wl_surface::WlSurface, f64)>,
    /// a click on a mini bar just now: when, its box on the screen, its edge, how far down the click was
    drop_from: Option<(Instant, [i32; 4], &'static str, f64)>,
    /// where the last drop-down was put: from the top (else the bottom), how far from it, from the left
    drop_last: (bool, i32, i32),
    /// the mini bars being moved (held a moment, or Settings → Mini bars → Move them)
    mini_edit: Option<MiniEdit>,
    /// a press held on a mini bar: its surface, since when (let go or moved off: nothing)
    mini_hold: Option<(wayland_client::backend::ObjectId, Instant)>,
    /// when a held slider of the Media page last acted
    mp_drag_at: Instant,
    fall: Option<fall::Fall>,
    fall_serial: u64,
    morph_from: Option<MorphFrom>,
    morph_blur: Option<ExtBackgroundEffectSurfaceV1>,
    launcher_old: Option<LauncherWin>,
    morph_serial: u64,
    hub_data: hub::Data,
    hub_feed: Arc<AtomicBool>,
    hub_tx: channel::Sender<hub::Data>,
    launcher: Option<LauncherWin>,
    /// where menus sit on their screen (logical top left), for Liquid glass to bend the wallpaper there
    glass_at: std::collections::HashMap<wayland_client::backend::ObjectId, (i32, i32)>,
    /// the glass's wallpapers as last drawn with (finish::glass_gen)
    glass_seen: u64,
    notes: Vec<notify::Note>,
    /// every notification that came, newest first (the hub lists them)
    history: Vec<notify::Note>,
    popups: Option<Popups>,
    /// Quick access (quick.rs): its settings, and each screen's strips along its edges and its bar
    quick_spec: quick::Spec,
    quick: Vec<QuickScreen>,
    /// its tools' own state (what's typed and picked: kept while the shell runs) and the notes
    quick_tools: quicktools::State,
    quick_notes: Vec<toolspage::Note>,
    /// counts the quick tools' changes (typed, pressed, notes read again): a kept drawing of one is stale after
    quick_gen: u64,
    /// popups being swiped away (thrown.rs): their full-screen layer, and the press that may become
    /// a swipe
    thrown: Option<ThrowWin>,
    pop_press: Option<PopPress>,
    bus: Option<zbus::blocking::Connection>,
    dnd: bool,
    /// the charger: in or not (None: no charger), read at mains_at
    mains: Option<bool>,
    mains_at: Instant,
    palette_stamp: Option<std::time::SystemTime>,
    wall_stamp: Option<std::time::SystemTime>,
    wall_tx: channel::Sender<(String, std::path::PathBuf, u32, u32, Vec<u8>, Option<Vec<u8>>)>,
    live_tx: channel::Sender<wall::LiveFrame>,
    live_turn: u32,
    /// the desktop's icons (Desktop mode, iconwin.rs)
    icons: iconwin::DeskIcons,
    osd: Option<Osd>,
    /// the level before the change the pop-up is about to show (it slides from there)
    osd_was: Option<f32>,
    perf: Option<PerfWin>,
    /// the lock screen is up with a widget that shows the sound (visualiser, media): cava runs for it
    lock_sound: bool,
    lock_state: SessionLockState,
    lock: Option<LockWin>,
    /// the screens being pictured before the lock goes up
    lock_pending: Option<locking::Pending>,
    auth_tx: channel::Sender<bool>,
    idle_mgr: Option<ExtIdleNotifierV1>,
    /// while Settings waits for a new shortcut's keys: the compositor's own shortcuts paused on it
    /// (keyboard-shortcuts-inhibit), so the keys pressed reach Settings instead of doing what they
    /// do now (on Hyprland a niri column key said "Unknown dwindle layoutmsg"). It ends with the
    /// recording, with Settings, or with the shell
    keys_inhibit_mgr: Option<ZwpKeyboardShortcutsInhibitManagerV1>,
    keys_inhibit: Option<(wl_surface::WlSurface, ZwpKeyboardShortcutsInhibitorV1)>,
    /// a slider being dragged on Hyprland: the value it's at, written when it's let go
    slide_pending: Option<(&'static str, serde_json::Value)>,
    idle: Vec<ExtIdleNotificationV1>,
    seat: Option<wl_seat::WlSeat>,
    /// told when the lock is up (the sleep delay taken from logind can go then)
    locked_tx: Option<std::sync::mpsc::Sender<()>>,
    bright: std::sync::mpsc::Sender<bright::Ask>,
    tray: Vec<tray::Item>,
    tray_ev: Option<std::sync::mpsc::Sender<tray::Ev>>,
    menu: Option<MenuWin>,
    app_menu: Option<AppMenu>,
    /// where the last tray icon clicked is (its monitor, its middle along the bar)
    menu_at: Option<(wl_output::WlOutput, f64)>,
    picker: Option<PickWin>,
    thumb_tx: channel::Sender<wallpick::ThumbResult>,
    widgets: Vec<WidgetWin>,
    widget_specs: String,
    settings_win: Option<SetWin>,
    appimg_win: Option<AppImgWin>,
    dock_pick: Option<DockPickWin>,
    whold: Option<WHold>,
    /// the media controls' line held: the widget, the line's start and length on it, how far along
    wseek: Option<(usize, f32, f32, f32)>,
    /// what the Network page showed last (its next opening's height)
    net_last: netpage::Data,
    /// General → Location: what's typed in its box, and what was last looked up
    city_typed: String, city_searched: String,
    /// drag and drop (an AppImage dropped on its window): the seat's data device, the drop being
    /// read, and the setting-up jobs' answers coming back
    ddm: Option<smithay_client_toolkit::data_device_manager::DataDeviceManagerState>,
    data_dev: Option<smithay_client_toolkit::data_device_manager::data_device::DataDevice>,
    appimg_tx: Option<calloop::channel::Sender<(String, serde_json::Value)>>,
    drop_tx: Option<calloop::channel::Sender<(DropTo, String)>>,
    capture: Option<CapWin>,
    /// Tools' timer
    timer: toolspage::Timer,
    welcome: Option<WelcomeWin>,
    /// Hyprland's global shortcuts (Alt+Tab), and the switcher
    #[allow(dead_code)] // (kept for as long as the shell runs: they're the shortcuts' objects)
    gs: Vec<hyprgs::client::hyprland_global_shortcut_v1::HyprlandGlobalShortcutV1>,
    alt: alttab::Switch,
    alt_win: Option<AltWin>,
    /// each surface's frame pacing: when its last frame was asked to be told about (until the
    /// compositor shows it), whether another draw was asked for meanwhile, the surface
    pace: std::collections::HashMap<wayland_client::backend::ObjectId, (Option<Instant>, bool, wl_surface::WlSurface, u32)>,
    /// drawing for an animation's frame (never held)
    in_frame: bool,
    /// a menu is being drawn for its moving lines alone (scan_frame), nothing on it changed
    scan_call: bool,
    /// this second's refresh waiting for the lumen clock's next frame (refresh)
    refresh_wait: bool,
    /// the dimming (Dim first): its surfaces, and where it's going (dimmed or not), since when, from
    /// how dark; whether music was playing when idle was last set up (Not while playing)
    frame_parts: Vec<FramePart>,
    dim: Vec<DimSurf>, dim_to: Option<(bool, Instant, f32)>, idle_playing: bool,
    /// a media widget or mini bar shows what's playing (media_feed_sync)
    media_shown: bool,
    /// Open by hovering the edge: the sensors, the surface the pointer is on, and the menu it opened
    /// (closed a moment after the pointer leaves it)
    edge_sensors: Vec<EdgeSensor>, ptr_on: Option<wayland_client::backend::ObjectId>, hover_menu: Option<&'static str>,
    /// Smooth sailing (Settings → Animations; the shell's core/Intro.qml): when it set off (the first
    /// start after logging in) and how long it takes; None: everything as it is
    sail: Option<(Instant, f32)>,
    /// Settings → System monitor → Warn me: how many seconds in a row each has been over its limit
    /// (fine: below 0), and whether it was said (until it's been fine for a minute)
    warn_over: std::collections::HashMap<&'static str, i32>, warn_told: std::collections::HashSet<&'static str>,
    /// notifications held back while a fullscreen app covered their screen (While an app is
    /// fullscreen): each with its screen's name; the screen the next popups go on
    held: Vec<(notify::Note, String)>, popup_on: Option<wl_output::WlOutput>,
    /// each surface's last frame drawn for (the compositor's time): its other callbacks for that
    /// same frame skipped. A draw between frames asks for one more; each was drawn, so they piled up
    /// (the Network page went to 370 draws a second, over one a frame)
    frame_seen: std::collections::HashMap<wayland_client::backend::ObjectId, u32>,
    /// a menu being moved with Super held: (which: 0 hub, 1 Settings, 2 launcher; its name; where
    /// it was pressed on it; its top and left; moved yet), and the last Super-press (page, when)
    /// a menu held with Super: (which, its page, how far the pointer has gone since the press,
    /// where it was then, where it is now, moved yet). The pointer's own movements are added up
    /// (relative_pointer_motion): the surface's coordinates move with it, so measuring against them
    /// added each step again and again and threw the menu across the screen
    moving: Option<(u8, String, (f64, f64), (i32, i32), (i32, i32), bool)>,
    /// a held menu or pin: where it was last told to be, and when. Told at most once a frame of
    /// its screen (`move_gap`): on Hyprland each move re-lays the whole screen out, and told at the
    /// mouse's own rate (1000 a second) a dragged menu lagged and stuttered. Waiting for each
    /// frame's answer instead halved the rate on niri. A move held back is sent by a timer
    move_sent: (i32, i32),
    move_wait: Option<Instant>,
    /// a carried menu had something to draw meanwhile (carried): drawn when it's let go
    carry_stale: bool,
    move_gap: Duration,
    move_timer: bool,
    move_last: Option<(String, Instant)>,
    /// this press is the second of a double click, if it's let go without carrying the menu anywhere
    move_twice: bool,
    /// the apps' icons loaded once after starting
    icons_warm: bool,
    /// Hyprland: the toplevel list and its mapping to windows; window address → its identifier
    /// (`grim -T`); toplevel object → identifier; Alt+Tab's window pictures, by address
    #[allow(dead_code)] // (kept: the list lives as long as the shell)
    tl_list: Option<wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1>,
    tl_map: Option<hyprmap::client::hyprland_toplevel_mapping_manager_v1::HyprlandToplevelMappingManagerV1>,
    tl_addr: std::collections::HashMap<u64, String>,
    tl_ids: std::collections::HashMap<u32, String>,
    alt_thumbs: std::collections::HashMap<u64, tiny_skia::Pixmap>,
    shot_tx: channel::Sender<(u64, tiny_skia::Pixmap)>,
    /// Hyprland: the window mouse bindings, off while a menu is open
    hypr_mouse: hyprmouse::HyprMouse,
    /// Desktop mode on Hyprland: what's sent to it, the window menu
    hyprdesk: hyprdesk::HyprDesk,
    winmenu: Option<WinMenuWin>,
    /// the tour went to the wallpaper picker: back to it (its look page) when that closes
    welcome_resume: bool,
    welcome_checked: bool,
    pins: Vec<PinWin>,
    shot_prev: Option<ShotWin>,
    /// windows of the shell's own (the screenshot editor): the desktop's window manager, the editor
    /// while it's open, and the surface the keyboard is on
    xdg: Option<smithay_client_toolkit::shell::xdg::XdgShell>,
    editor: Option<EditWin>,
    kb_on: Option<wl_surface::WlSurface>,
    /// a menu's being opened by a key (the shell's IPC), not by a click on the bar
    by_key: bool,
    /// the wheel over the bar, gathered until it's a notch's worth
    bar_wheel: f64,
    widedit: Option<WEditWin>,
    /// a widget's menu's list of looks, dropped out of its Style box (a panel of its own by it)
    menu_list: Option<MenuWin>,
    /// when a look was last picked in it (a press on the menu right after isn't taken)
    menu_guard: Instant,
    /// workspace switching: each screen's workspace, the wallpapers kept for it, what's playing
    ws_seen: wsfx::Seen,
    ws_covers: wsfx::Covers,
    ws_anims: Vec<WsAnim>,
    /// the dock's easing values: each app's place, held one's size, arranging's badges popping in
    dock_mo: draw::Motion,
    bye: Option<ByeWin>,
    ws_ticking: bool,
    ws_stamp: Option<std::time::SystemTime>,
    /// Ctrl held (the capture menu's Ctrl+C)
    ctrl: bool,
    /// Super, Ctrl, Alt, Shift held (a shortcut being recorded)
    mods4: [bool; 4],
    /// HDMI scaling changes asked for (only the last one, once they stop, is put in)
    underscan_gen: u64,
    media: widgets::Media,
    media_art: Option<(String, tiny_skia::Pixmap)>,
    media_feed: Arc<AtomicBool>,
    media_tx: channel::Sender<widgets::Media>,
    status: status::Status,
    /// the Quickshell shell as helper (Settings, the colours), and for the services the native
    /// shell has no part of yet (`services`: kept running, started again if it stops, not too often)
    palette_key: String,
    /// the colours made here (makepal.rs), Desktop mode's windows (deskwin.rs) and its outline
    makepal: makepal::MakePal,
    deskwin: deskwin::DeskWin,
    preview_win: Option<Panel>,
    desk_timer: Option<calloop::RegistrationToken>,
    handle: calloop::LoopHandle<'static, App>,
    /// the taskbar being arranged; an app pressed (held a second: arranging), dragged; an app
    /// being picked in the launcher to pin
    task_edit: bool,
    /// how the taskbar shows (bar.show: always, edge, dodge)
    bar_blur: bool,
    bar_show: String,
    task_press: Option<(usize, Instant)>,
    /// where the pointer last really was on the surface it's over (Hyprland enters again at -1,-1)
    ptr_last: std::collections::HashMap<wayland_client::backend::ObjectId, (f64, f64)>,
    task_held: bool,
    task_drag: Option<(usize, f64, f32)>,
    /// the app pressed or carried is on the dock (not on the bar's own apps): the dock's slots count
    task_dock: bool,
    /// arranging, animated: how far each pinned app is from its slot now (px), when that was last
    /// stepped; the workspaces' marks: each one's (height, its speed, how lit), and when stepped
    task_offs: Vec<f32>,
    task_anim_at: Instant,
    /// the taskbar's app under the pointer; the last scroll or key (changes then show at once, no fade)
    task_hover: Option<usize>,
    /// the pointer on the dock's start button (Dock → Start button)
    start_hover: bool,
    snap_at: Instant,
    /// typed letters arriving: the window with the keyboard is drawn again each frame (typing_kick)
    typing_on: bool, typing_key: Instant, typing_drawn: Instant, typing_asked: Option<(wl_surface::WlSurface, Instant)>,
    /// each taskbar/dock app's icon size now (1: its own; it grows under the pointer, gives when
    /// pressed, gliding), when that was last stepped, and whether "magnify" is on (1.3, else 1.08)
    task_zoom: Vec<f32>,
    zoom_at: Instant,
    /// the look's shapes as last drawn with (draw::look): changed, everything's drawn again
    look_seen: (f32, bool, bool, bool, &'static str, i32, bool, bool),
    zoom_big: bool,
    ws_look: std::collections::HashMap<u64, (draw::Tween, draw::Tween)>,
    pin_pick: bool,
    wellbeing: wellbeing::Wellbeing,
    /// idle 2 minutes (screen time stops counting)
    wb_idle: bool,
    wb_idle_n: Option<ExtIdleNotificationV1>,
    updates: updates::Updates,
    nightlight: nightlight::NightLight,
    playlist: playlist::Playlist,
    ticks: u64,
    /// app ids → names (the desktop entries), for what screen time says
    app_names: Vec<(String, String)>,
    polkit: polkit::Queue,
    polkit_win: Option<PolkitWin>,
    polkit_tx: channel::Sender<polkit::Ev>,
    /// a screen recording under way (wf-recorder), since
    recording: Option<(std::process::Child, Instant)>,
    /// a media mini bar is set up (bar.minis, "top": media)
    media_mini: bool,
    /// the sound's bars (cava, while something showing needs them)
    cava: Option<cava::Cava>,
    levels: Vec<f32>,
    /// the levels cava sent last (`levels` glides to them, by the time gone: advance_levels), and
    /// when they last moved; the record's turn (degrees)
    levels_target: Vec<f32>,
    /// the bar's visualiser's own levels, eased as Bar → Visualiser → Movement says
    bar_levels: Vec<f32>,
    levels_at: Instant,
    /// new levels have come and aren't drawn yet; when the last round of their pictures ended
    /// and how long it took (draw_levels)
    levels_due: bool,
    levels_drawn: Instant,
    levels_took: Duration,
    spin: f64,
    levels_tx: channel::Sender<Vec<f32>>,
    started: Instant,
    lyrics: lyrics::Lyrics,
    lyrics_tx: channel::Sender<lyrics::Lyrics>,
    /// when the media's position was read (it moves on from there while playing)
    media_at: Instant,
    /// where the player last said it was, and whether the shell counts the time itself (the player
    /// says it's playing but its place doesn't move: a browser tab that tells no position)
    media_said: f64,
    media_own: bool,
    lyric_line: Option<usize>,
    /// each lyrics widget's line and words in, as drawn last (lyric_ticks)
    lyric_ticks_seen: Vec<(Option<usize>, usize)>,
    notelist: Option<NoteListWin>,
    /// stay awake (no idle lock, screens off or sleep), game mode (what it changed, to put back)
    awake: bool,
    game: Option<GameBefore>,
    kill_armed: Option<Instant>,
    sysdrop: Option<SysWin>,
    sound: Option<SoundWin>,
    /// the Now playing peek, and when the pointer came onto the media module (it opens after a moment)
    peek: Option<PeekWin>, peek_wait: Option<(usize, f64, Instant)>,
    sound_tx: channel::Sender<sound::Data>,
    ping_tx: channel::Sender<f32>,
    net_tx: channel::Sender<netpage::Data>,
    mp_tx: channel::Sender<(mediapage::Player, sound::Data)>,
    net_done_tx: channel::Sender<(String, bool, bool, i32, String)>,
    /// the screens' brightness as last set (0..1)
    brightness: Option<f32>,
    /// your picture (Settings → General), for your card
    avatar: Option<tiny_skia::Pixmap>,
    /// the picture's setting it was read from (changed: read again)
    avatar_src: String,
    /// your pinned apps (dock.pinned: id, icon)
    pinned: Vec<(String, String)>,
    hidden_screens: Vec<String>,
    /// Desktop mode off: the bar's and the dock's settings (None: the taskbar)
    island: Option<island::Spec>,
    dock_spec: dock::Spec,
    /// the stats the bar shows (bar.stats)
    stat_keys: Vec<String>,
    /// the mini bars' settings as last made
    mini_specs: Vec<MiniSpec>,
    qh: QueueHandle<App>,
}

/// how a mini bar shows (bar.minis: "dodge", "always", …) at its place

/// a mini bar at this place holds this module (bar.minis)
/// the bar shows what's playing (its Now playing or visualiser module): the player is watched for it
fn bar_has_media() -> bool {
    let v = settings::current();
    v["bar"]["modules"].as_object().is_some_and(|m| m.values().filter_map(|z| z.as_array()).flatten().any(|x| matches!(x.as_str(), Some("media" | "visualizer"))))
}

fn mini_has(place: &str, module: &str) -> bool {
    let v: serde_json::Value = (*crate::settings::current()).clone();
    // (at any place: the media mini bar only showed along the top)
    let _ = place;
    v["bar"]["minis"].as_array().into_iter().flatten().any(|m| m["modules"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(module))))
}

/// Your picture's file: the one picked in the settings, else the one the Quickshell shell had,
/// else ~/.face (or ~/.face.icon). One answer for everything that shows it: the shell, the lock
/// screen and the login screen (which went by the first and the third only, and so had none
/// when the picture came from the older settings).
pub(crate) fn avatar_path() -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let read = |f: &str| std::fs::read_to_string(format!("{home}/.config/monolith/{f}")).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).unwrap_or_default();
    [read("next.json")["general"]["avatar"].as_str().map(String::from), read("settings.json")["general"]["avatarPath"].as_str().map(String::from), Some(format!("{home}/.face")), Some(format!("{home}/.face.icon"))]
        .into_iter().flatten()
        .map(|p| { let p = p.trim_start_matches("file://"); match p.strip_prefix("~/") { Some(rest) => format!("{home}/{rest}"), None => p.to_string() } })
        .find(|p| !p.is_empty() && std::path::Path::new(p).is_file())
}

/// your picture: the one picked in the settings, else ~/.face
fn avatar() -> Option<tiny_skia::Pixmap> {
    let path = avatar_path()?;
    let px = wall::render(&std::path::PathBuf::from(path), 168, 168)?;
    tiny_skia::Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(168, 168)?)
}

/// your pinned apps and the screens without a taskbar, from the settings
/// dock.pinned changed by `f` (the full entries: id, name, icon)
fn pinned_edit(f: impl FnOnce(&mut Vec<serde_json::Value>)) {
    let mut l = settings::get("dock.pinned").as_array().cloned().unwrap_or_else(default_pinned);
    f(&mut l);
    settings::write("dock.pinned", serde_json::Value::Array(l));
}

fn bar_settings() -> (Vec<(String, String)>, Vec<String>) {
    let v: serde_json::Value = (*crate::settings::current()).clone();
    let list = v["dock"]["pinned"].as_array().cloned().unwrap_or_else(default_pinned);
    let pinned = list.iter().filter_map(|p| Some((p["id"].as_str()?.to_string(), p["icon"].as_str().unwrap_or("").to_string()))).collect();
    let hidden = v["bar"]["hiddenScreens"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    (pinned, hidden)
}

/// the dock's apps when none are pinned yet (a fresh install): the ones the installer picked, in
/// settings.json's dock.apps, as the shell's dock took them
fn default_pinned() -> Vec<serde_json::Value> {
    let v: serde_json::Value = std::fs::read_to_string(format!("{}/.config/monolith/settings.json", std::env::var("HOME").unwrap_or_default())).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    v["dock"]["apps"].as_array().into_iter().flatten().filter_map(|a| {
        let id = a["desktop_id"].as_str().filter(|x| !x.is_empty())?;
        Some(serde_json::json!({ "id": id, "name": a["name"].as_str().unwrap_or(id), "icon": a["icon"].as_str().unwrap_or("") }))
    }).collect()
}

fn socket_path() -> String {
    crate::secure::runtime_dir().join("monolith-native.sock").to_string_lossy().to_string()
}

/// the lock was up when the shell last ran (a crash while locked): locked again at the start
fn lock_marker() -> std::path::PathBuf { crate::secure::runtime_dir().join("monolith-native.locked") }

/// whether the program at the other end of the socket runs as you (only you can tell the shell
/// what to do: lock, open things, change the brightness)
fn peer_is_me(s: &UnixStream) -> bool {
    use std::os::unix::io::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut len) };
    r == 0 && cred.uid == unsafe { libc::getuid() }
}

fn main() {
    // (big buffers (a wallpaper decoded, a menu's picture kept) from the system and back to it when
    // done, whatever was freed before: glibc raises the size it keeps in its heap to the biggest
    // block freed (a 15 MB wallpaper), and from then on every buffer under that stayed in the heap,
    // which is given back only from its top)
    unsafe {
        if std::env::var_os("MONOLITH_BAR_PLAIN_MALLOC").is_none() {
            libc::mallopt(libc::M_MMAP_THRESHOLD, 96 * 1024);
            libc::mallopt(libc::M_TRIM_THRESHOLD, 256 * 1024);
            libc::mallopt(libc::M_ARENA_MAX, 2);
        }
    }
    if std::env::var_os("MONOLITH_BAR_MEM").is_some() {
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let m = unsafe { libc::mallinfo2() };
            eprintln!("mem: heap {:.1} MB, in use {:.1}, free kept {:.1}, mapped apart {:.1} ({} blocks)", m.arena as f64 / 1048576.0, m.uordblks as f64 / 1048576.0, m.fordblks as f64 / 1048576.0, m.hblkhd as f64 / 1048576.0, m.hblks);
        });
    }
    // `monolith-bar msg launcher`: tell the running one
    let args: Vec<String> = std::env::args().collect();
    // `monolith-bar check`: whether your settings are ones this shell draws
    // `monolith-bar set <setting> <json>` / `get <setting>`: the settings file, as `monolith set` does
    if args.get(1).map(String::as_str) == Some("get") { println!("{}", settings::get(args.get(2).map_or("", |s| s.as_str()))); return; }
    if args.get(1).map(String::as_str) == Some("set") {
        let (Some(k), Some(raw)) = (args.get(2), args.get(3)) else { eprintln!("monolith-bar set <setting> <json>"); std::process::exit(2) };
        let val: serde_json::Value = serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.clone()));
        // (what the Settings window changes along with it, changed here too: Light with a dark colour
        // theme is the theme flipped, a style picked starts with its own colours…)
        let before = prefs::load();
        let also = prefs::also(k, &val, &before);
        let ok = settings::write(k, val);
        for (ak, av) in also { match av { Some(x) => { settings::write(ak, x); } None => { settings::unset(ak); } } }
        std::process::exit(if ok { 0 } else { 1 });
    }
    // `monolith-bar palette --print`: the shell's palette as it would be written (nothing written)
    // `monolith-bar profile [list | save <name> | apply <name> | remove <name>]`
    if args.get(1).map(String::as_str) == Some("profile") { std::process::exit(profiles::cli(&args[2..])); }
    if args.get(1).map(String::as_str) == Some("palette") {
        let v: serde_json::Value = (*crate::settings::current()).clone();
        let Some(dir) = makepal::shell_dir() else { eprintln!("no shell folder"); std::process::exit(1) };
        let m = makepal::compute(&v, &dir);
        println!("{}", serde_json::to_string_pretty(&m.palette).unwrap_or_default());
        eprintln!("apps: {} login: {:?}", m.apps_mode, m.login);
        return;
    }
    // (every Settings page's rows as it lays them out: to hold against the old shell's pages)
    if args.get(1).map(String::as_str) == Some("rows") { prefs::dump_rows(); return; }
    if args.get(1).map(String::as_str) == Some("livewall") { std::process::exit(livegpu::main(&args[2..])); }
    if args.get(1).map(String::as_str) == Some("check") { std::process::exit(check::run(args.iter().any(|a| a == "--json"))); }
    // (the screens as Settings → Displays reads them, as JSON: for a look from a terminal)
    // (on mango, with NAME WHAT VALUE: a screen changed as Settings does it; WHAT: off (VALUE on / off), mode, scale, transform, position)
    if args.get(1).map(String::as_str) == Some("outputs") {
        // (mango, `outputs settle`: the screens its rules switch off that it still shows, switched off)
        if mango::here() && args.get(2).map(String::as_str) == Some("settle") { println!("{:?}", prefs::mango_stuck_off()); return; }
        if let (true, Some(n), Some(what), Some(v)) = (mango::here(), args.get(2), args.get(3), args.get(4)) {
            let val = match what.as_str() { "off" => serde_json::Value::Bool(v == "on"), "scale" => serde_json::json!(v.parse::<f64>().unwrap_or(1.0)), _ => serde_json::Value::String(v.clone()) };
            std::process::exit(if prefs::mango_screens(&[(n.clone(), what.clone(), val)]) { 0 } else { 1 });
        }
        println!("{}", prefs::outputs());
        return;
    }
    if args.get(1).map(String::as_str) == Some("msg") {
        let what = args.get(2..).map(|a| a.join(" ")).unwrap_or_default();
        match UnixStream::connect(socket_path()) {
            Ok(mut s) => { let _ = s.write_all(what.as_bytes()); }
            Err(_) => { eprintln!("monolith-bar isn't running"); std::process::exit(1); }
        }
        return;
    }

    // (started outside a session, from a console or over ssh: said plainly; a panic there was a
    // crash report on distros that collect them)
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => { eprintln!("Monolith's shell runs inside a Wayland session (niri or Hyprland); none found here: {e}"); std::process::exit(1); }
    };
    // (Windows → Borders: whether Monolith's windows have their outer line)
    std::thread::spawn(draw::edges_load);
    // (started under a fullscreen app: the bar and the dock stay under it)
    hypr::start_under_fullscreen();
    wsfx::hypr_catch_up();
    let (globals, queue): (GlobalList, _) = registry_queue_init::<App>(&conn).expect("registry");
    let qh = queue.handle();
    let mut ev: EventLoop<'static, App> = EventLoop::try_new().expect("event loop");

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("layer shell");
    let rel = smithay_client_toolkit::seat::relative_pointer::RelativePointerState::bind(&globals, &qh);
    // (Hyprland: the shell's global shortcuts, Alt+Tab; registered under the shell's app id so
    // Monolith's Hyprland keys reach this shell)
    hypr::menu_rules();
    hypr::lock_restore();
    let gs_mgr: Option<hyprgs::client::hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1> = if hypr::here() { globals.bind(&qh, 1..=1, GsManager).ok() } else { None };
    // (Hyprland: each window's identifier for a capture, by its address: Alt+Tab's previews)
    let tl_map: Option<hyprmap::client::hyprland_toplevel_mapping_manager_v1::HyprlandToplevelMappingManagerV1> = if hypr::here() { globals.bind(&qh, 1..=1, TlMapMgr).ok() } else { None };
    let tl_list: Option<wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1> = if tl_map.is_some() { globals.bind(&qh, 1..=1, TlList).ok() } else { None };
    let (shot_tx, shot_rx) = channel::channel::<(u64, tiny_skia::Pixmap)>();
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let pool = SlotPool::new(1920 * HEIGHT as usize * 4 * 2, &shm).expect("shm pool");
    let (hub_tx, hub_rx) = channel::channel::<hub::Data>();
    let (note_tx, note_rx) = channel::channel::<notify::Msg>();
    let (wall_tx, wall_rx) = channel::channel::<(String, std::path::PathBuf, u32, u32, Vec<u8>, Option<Vec<u8>>)>();
    let (live_tx, live_rx) = channel::channel::<wall::LiveFrame>();
    let (auth_tx, auth_rx) = channel::channel::<bool>();
    let (thumb_tx, thumb_rx) = channel::channel::<wallpick::ThumbResult>();
    let (media_tx, media_rx) = channel::channel::<widgets::Media>();
    let (lyrics_tx, lyrics_rx) = channel::channel::<lyrics::Lyrics>();
    // (another font for letters the shell's hasn't, read on a thread: draw::find_spares)
    let (spare_tx, spare_rx) = channel::channel::<(Vec<(char, Option<String>)>, Vec<(String, fontdue::Font)>)>();
    let (levels_tx, levels_rx) = channel::channel::<Vec<f32>>();
    let (sound_tx, sound_rx) = channel::channel::<sound::Data>();
    let (polkit_tx, polkit_rx) = channel::channel::<polkit::Ev>();
    let (ping_tx, ping_rx) = channel::channel::<f32>();
    let (net_tx, net_rx) = channel::channel::<netpage::Data>();
    let (mp_tx, mp_rx) = channel::channel::<(mediapage::Player, sound::Data)>();
    let (net_done_tx, net_done_rx) = channel::channel::<(String, bool, bool, i32, String)>();
    let (bright_tx, bright_asks) = std::sync::mpsc::channel::<bright::Ask>();
    let (bright_lvl_tx, bright_lvl_rx) = channel::channel::<f32>();
    bright::run(bright_asks, bright_lvl_tx);

    mem_mark("before App");
    // (a new install has no wallpaper picked: the first picture in the folder, before anything
    // reads which one it is)
    wallpick::pick_first();
    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        viewporter: SimpleGlobal::<WpViewporter, 1>::bind(&globals, &qh).expect("wp_viewporter"),
        blur: globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ()).ok(),
        cursor_mgr: globals.bind::<WpCursorShapeManagerV1, _, _>(&qh, 1..=1, ()).ok(), cursor_dev: None, cursor_serial: 0, cursor_now: None,
        subcomp: globals.bind::<WlSubcompositor, _, _>(&qh, 1..=1, ()).ok(),
        shadow_links: Default::default(),
        compositor, layer_shell, shm, pool,
        bars: Vec::new(),
        model: Model::default(),
        niri: niri::State::default(),
        stats: stats::Stats::default(),
        painter: draw::Painter::new(),
        pointer: None,
        rel,
        rel_ptr: None,
        keyboard: None,
        hub: None,
        zooms: Vec::new(),
        drop_from: None, drop_last: (true, 0, 0), mini_edit: None, mini_hold: None,
        mp_drag_at: Instant::now(),
        fall: None, fall_serial: 0,
        morph: None, morph_from: None, morph_blur: None, launcher_old: None, morph_serial: 0,
        hub_data: hub::Data::default(),
        hub_feed: Arc::new(AtomicBool::new(false)),
        hub_tx,
        launcher: None,
        glass_at: Default::default(),
        glass_seen: 0,
        notes: Vec::new(),
        history: Vec::new(),
        popups: None,
        quick_spec: quick::Spec::load(),
        quick: Vec::new(),
        quick_tools: quicktools::State::default(),
        quick_notes: Vec::new(),
        quick_gen: 0,
        thrown: None,
        pop_press: None,
        bus: notify::serve(note_tx),
        dnd: settings::read().dnd,
        mains: { sounds::start(); sounds::on_mains() },
        mains_at: Instant::now(),
        palette_stamp: palette::stamp(),
        wall_stamp: wall::stamp(),
        wall_tx,
        live_tx,
        live_turn: 0,
        icons: iconwin::DeskIcons::default(),
        osd: None,
        osd_was: None,
        perf: None,
        lock_sound: false,
        lock_state: SessionLockState::new(&globals, &qh),
        lock: None,
        auth_tx,
        lock_pending: None,
        idle_mgr: globals.bind::<ExtIdleNotifierV1, _, _>(&qh, 1..=1, ()).ok(),
        keys_inhibit_mgr: globals.bind::<ZwpKeyboardShortcutsInhibitManagerV1, _, _>(&qh, 1..=1, ()).ok(),
        keys_inhibit: None,
        slide_pending: None,
        idle: Vec::new(),
        seat: None,
        locked_tx: None,
        bright: bright_tx,
        tray: Vec::new(),
        tray_ev: None,
        menu: None,
        app_menu: None,
        menu_at: None,
        picker: None,
        thumb_tx,
        widgets: Vec::new(),
        widget_specs: String::new(),
        settings_win: None,
        appimg_win: None,
        dock_pick: None,
        whold: None,
        wseek: None,
        net_last: netpage::Data::default(),
        city_typed: String::new(), city_searched: String::new(),
        ddm: smithay_client_toolkit::data_device_manager::DataDeviceManagerState::bind(&globals, &qh).ok(),
        data_dev: None,
        appimg_tx: None,
        drop_tx: None,
        capture: None,
        timer: Default::default(),
        welcome: None,
        gs: gs_mgr.as_ref().map(|m| ["monolith-alttab", "monolith-alttab-back", "monolith-alttab-done"].iter().map(|id| m.register_shortcut(id.to_string(), "quickshell".into(), format!("Monolith: {id}"), String::new(), &qh, GsShortcut(id.to_string()))).collect()).unwrap_or_default(),
        alt: Default::default(),
        alt_win: None,
        pace: Default::default(),
        in_frame: false,
        scan_call: false,
        refresh_wait: false,
        frame_parts: Vec::new(),
        dim: Vec::new(), dim_to: None, idle_playing: false, media_shown: false, warn_over: Default::default(), warn_told: Default::default(), sail: None, edge_sensors: Vec::new(), ptr_on: None, hover_menu: None,
        held: Vec::new(), popup_on: None,
        frame_seen: Default::default(),
        moving: None,
        move_last: None, move_twice: false,
        icons_warm: false,
        tl_list,
        tl_map,
        tl_addr: Default::default(),
        tl_ids: Default::default(),
        alt_thumbs: Default::default(),
        shot_tx,
        hypr_mouse: Default::default(),
        hyprdesk: Default::default(),
        winmenu: None,
        welcome_resume: false,
        welcome_checked: false,
        pins: Vec::new(),
        shot_prev: None,
        xdg: smithay_client_toolkit::shell::xdg::XdgShell::bind(&globals, &qh).ok(),
        editor: None,
        kb_on: None,
        by_key: false,
        bar_wheel: 0.0,
        widedit: None,
        menu_list: None,
        move_sent: (0, 0),
        move_wait: None,
        carry_stale: false,
        move_gap: Duration::from_millis(4),
        move_timer: false,
        menu_guard: Instant::now(),
        ws_seen: Default::default(),
        ws_covers: Default::default(),
        ws_anims: Vec::new(),
        dock_mo: draw::Motion::default(),
        bye: None,
        ws_ticking: false,
        ws_stamp: None,
        ctrl: false,
        mods4: [false; 4],
        underscan_gen: 0,
        media: widgets::Media::default(),
        media_art: None,
        media_feed: Arc::new(AtomicBool::new(false)),
        media_tx,
        status: status::Status::default(),
        palette_key: String::new(),
        makepal: makepal::MakePal::new(),
        deskwin: deskwin::DeskWin::new(),
        preview_win: None,
        desk_timer: None,
        handle: ev.handle(),
        task_edit: false,
        bar_blur: blur_wanted(),
        bar_show: settings::get("bar.show").as_str().unwrap_or("always").to_string(),
        task_press: None,
        ptr_last: std::collections::HashMap::new(),
        task_held: false,
        task_drag: None, task_dock: false,
        task_offs: Vec::new(),
        task_anim_at: Instant::now(),
        task_hover: None,
        start_hover: false,
        snap_at: Instant::now(),
        typing_on: false, typing_key: Instant::now(), typing_drawn: Instant::now(), typing_asked: None,
        task_zoom: Vec::new(),
        zoom_at: Instant::now(),
        look_seen: (0.0, false, false, false, "", 100, false, false),
        zoom_big: false,
        ws_look: Default::default(),
        pin_pick: false,
        wellbeing: wellbeing::Wellbeing::load(),
        wb_idle: false,
        wb_idle_n: None,
        updates: updates::Updates::new(),
        nightlight: nightlight::NightLight::default(),
        playlist: playlist::Playlist::new(),
        ticks: 0,
        app_names: launcher::apps().into_iter().map(|e| (e.id, e.name)).collect(),
        polkit: polkit::Queue::default(),
        polkit_win: None,
        polkit_tx: polkit_tx.clone(),
        recording: None,
        media_mini: mini_has("top", "media"),
        cava: None,
        levels: Vec::new(),
        levels_target: Vec::new(),
        bar_levels: Vec::new(),
        levels_at: Instant::now(),
        levels_due: false,
        levels_drawn: Instant::now(),
        levels_took: Duration::ZERO,
        spin: 0.0,
        levels_tx,
        started: Instant::now(),
        lyrics: lyrics::Lyrics::default(),
        lyrics_tx,
        media_at: Instant::now(),
        media_said: 0.0,
        media_own: false,
        lyric_line: None,
        lyric_ticks_seen: Vec::new(),
        notelist: None,
        awake: false,
        game: None,
        kill_armed: None,
        sysdrop: None,
        peek: None, peek_wait: None,
        sound: None,
        sound_tx,
        ping_tx,
        net_tx,
        mp_tx,
        net_done_tx,
        brightness: None,
        avatar: avatar(),
        avatar_src: settings::get("general.avatar").as_str().unwrap_or("").to_string(),
        pinned: bar_settings().0,
        hidden_screens: bar_settings().1,
        island: { let i = Some(island::Spec::load()); desk::set_minis(i.as_ref().map(|s| s.height)); i },
        dock_spec: dock::Spec::load(),
        stat_keys: prefs::multi_on(&prefs::load(), "bar.stats"),
        mini_specs: mini_specs(),
        qh: qh.clone(),
    };
    // the Media page's player and audio
    ev.handle().insert_source(mp_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((pl, sd)) = e { if let Some(h) = &mut app.hub { if h.tab == 6 { h.mp_player = pl; h.mp_sound = sd; app.draw_hub(); } } }
    }).expect("media page source");
    // the Network page's data, and a connection's end
    ev.handle().insert_source(net_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(d) = e {
            // (kept: the next opening is the right height from the start)
            app.net_last = d.clone();
            if let Some(h) = &mut app.hub { if h.tab == 5 && h.net_data != d { h.net_data = d; app.draw_hub(); } }
        }
    }).expect("net source");
    ev.handle().insert_source(net_done_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((ssid, had_pw, was_saved, code, said)) = e { app.net_connected(ssid, had_pw, was_saved, code, said); }
    }).expect("net done source");
    // the control center's pings (Monitor)
    // (Wallhaven's results, thumbnails and downloads arriving: the picker drawn again; a downloaded
    // picture in the list)
    let (wh_tx, wh_rx) = channel::channel::<()>();
    let _ = wallpick::REDRAW.set(wh_tx);
    ev.handle().insert_source(wh_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(()) = e {
            if let Some(pk) = &mut app.picker {
                if pk.st.online { let l = wallpick::list(); if l.len() != pk.st.list.len() { pk.st.relist(l); } }
                // (Wallpaper Engine's list changed in Steam: read again, the new ones' stills made)
                if wallpick::LISTED.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    // (one opened in Steam from the Workshop view downloaded: put on)
                    wengine::arrived();
                    let l = wallpick::list();
                    if l != pk.st.list { pk.st.relist(l.clone()); pk.asked.clear(); wallpick::make_stills(l); }
                }
                // (a video's still was made: its empty card asked for again)
                if wallpick::STILLS.swap(false, std::sync::atomic::Ordering::SeqCst) { pk.st.thumbs.retain(|_, v| v.is_some()); pk.asked.retain(|k| pk.st.thumbs.contains_key(k)); }
            }
            app.draw_picker();
        }
    }).expect("wallhaven source");
    // (something a Settings page shows arrived from a thread: read again and drawn)
    let (page_tx, page_rx) = channel::channel::<()>();
    let _ = pages::REDRAW.set(page_tx);
    ev.handle().insert_source(page_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(()) = e {
            // (your picture changed: the lock screen's and the user card's too)
            let src = settings::get("general.avatar").as_str().unwrap_or("").to_string();
            if src != app.avatar_src { app.avatar_src = src; app.avatar = avatar(); for w in &mut app.widgets { w.drawn.clear(); } app.draw_widgets(); }
            if let Some(w) = &mut app.settings_win { w.st.refresh(); }
            app.draw_settings();
            app.widedit_picked();
            // (and once more a moment later: a frame asked for while one was on its way, or while the
            // window was still opening, wasn't always drawn)
            let _ = app.handle.insert_source(Timer::from_duration(Duration::from_millis(180)), |_, _, app: &mut App| { app.draw_settings(); TimeoutAction::Drop });
        }
    }).expect("page source");
    ev.handle().insert_source(ping_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(v) = e { if let Some(h) = &mut app.hub { h.pings.push(v); if h.pings.len() > 24 { h.pings.remove(0); } app.draw_hub(); } }
    }).expect("ping source");
    // the speaker's drop-down's data
    ev.handle().insert_source(sound_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(d) = e { if let Some(w) = &mut app.sound { if w.data != d { w.data = d; app.draw_sound(); } } }
    }).expect("sound source");
    // the left/right balance, kept on the output it's set for (only when one is set)
    balance::watch();
    // AppImages put in their folder: set up like installed apps
    appimages::watch();
    // polkit's password requests (this shell is the session's agent)
    polkit::serve(polkit_tx);
    ev.handle().insert_source(polkit_rx, |e, _, app: &mut App| { if let channel::Event::Msg(m) = e { app.polkit_event(m); } }).expect("polkit source");
    // the network, the volume and the weather
    let (status_tx, status_rx) = channel::channel::<status::Status>();
    status::watch(status_tx);
    ev.handle().insert_source(status_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(st) = e { app.status = st; app.refresh(); }
    }).expect("status source");
    // the media playing (for a media widget)
    ev.handle().insert_source(media_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(m) = e {
            if m.art.as_deref() != app.media_art.as_ref().map(|a| a.0.as_str()) {
                app.media_art = m.art.as_ref().and_then(|a| widgets::art(a, 240).map(|px| (a.clone(), px)));
                island::set_art(app.media_art.as_ref().map(|a| &a.1));
            }
            // (a new song, and a lyrics widget showing: its lyrics looked for)
            let key = format!("{}\u{1}{}", m.artist, m.title);
            let wants = app.widgets.iter().any(|w| w.spec.kind == "media" && ["lyrics", "simpleLyrics", "karaoke"].contains(&w.spec.face.as_str()));
            if wants && key != app.lyrics.key {
                app.lyrics = lyrics::Lyrics { key: key.clone(), state: if m.title.is_empty() { lyrics::State::None } else { lyrics::State::Loading }, ..Default::default() };
                if !m.title.is_empty() { let (mm, tx) = (m.clone(), app.lyrics_tx.clone()); std::thread::spawn(move || { let _ = tx.send(lyrics::fetch(&mm)); }); }
            }
            // (a player that says "playing" while its place stands still, Firefox with a video that
            // tells no position: the time is counted here from then on, through pauses, until the
            // song changes or the player says a place again. The widget sat at 0:00 before)
            let mut m = m;
            let said = m.pos;
            let ours = app.media.pos + if app.media.playing { app.media_at.elapsed().as_secs_f64() } else { 0.0 };
            (app.media_own, m.pos) = media_place(app.media_own, (&app.media, app.media_said, app.media_at.elapsed().as_secs_f64(), ours), &m);
            app.media_said = said;
            app.media = m;
            app.media_at = Instant::now();
            // (Not while playing: music started or stopped, idle set up again from now)
            if app.media.playing != app.idle_playing { app.setup_idle(); }
            app.draw_widgets();
        }
    }).expect("media source");
    // the sound's bars: the media mini bar and the record drawn again with them
    ev.handle().insert_source(levels_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(v) = e {
            if app.cava.is_none() { return; }
            // (only kept here: drawn once the loop has come round, draw_levels. Everything was
            // drawn right here, with every one of the 60 lines a second. A channel hands over
            // all it holds before the loop goes on to anything else: when one round of pictures
            // took longer than the 16 ms to the next line (a big visualiser with a shadow, a slow
            // computer), there was always another line waiting, and the loop never got back to
            // the screen's own messages. No buffer was ever given back, so every picture took a
            // new one: half a gigabyte a second with two visualisers across a 1080p screen,
            // until the computer had no memory left and the shell was stopped. That is what a
            // song starting did: the bars only move with sound)
            app.levels_target = v;
            app.levels_due = true;
        }
    }).expect("levels source");
    // a song's lyrics found (or not)
    ev.handle().insert_source(spare_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((found, fonts)) = e {
            app.painter.spares_found(found, fonts);
            // (drawn again with those letters: the widgets (lyrics, the song's name), the bar's
            // song and window titles, the picker's names)
            for w in &mut app.widgets { w.drawn.clear(); }
            app.draw_widgets();
            app.refresh();
            if app.picker.is_some() { app.draw_picker(); }
        }
    }).expect("spare fonts source");
    ev.handle().insert_source(lyrics_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(l) = e { if l.key == app.lyrics.key {
            // (the fonts for all its words asked for now, on their thread: a line in another
            // script has them by the time it comes)
            let all: String = l.lines.iter().map(|x| x.1.as_str()).chain(std::iter::once(l.plain.as_str())).collect();
            app.painter.want_for(&all);
            app.lyrics = l; app.draw_widgets();
        } }
    }).expect("lyrics source");
    // a wallpaper's thumbnail made
    ev.handle().insert_source(thumb_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((i, path, thumb)) = e {
            let Some(pk) = &mut app.picker else { return };
            if !pk.asked.contains(&i) || pk.st.list.get(i & !wallpick::BIG_KEY) != Some(&path) { return; }
            pk.st.thumbs.insert(i, thumb);
            app.draw_picker();
        }
    }).expect("thumbnail source");

    // the tray (when no one else has it)
    let (tray_tx, tray_rx) = channel::channel::<tray::Out>();
    let (tray_ev_tx, tray_ev_rx) = std::sync::mpsc::channel::<tray::Ev>();
    if tray::run(tray_tx, tray_ev_tx.clone(), tray_ev_rx, app.painter.colors.text_hex.clone()) { app.tray_ev = Some(tray_ev_tx); }
    ev.handle().insert_source(tray_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(m) = e {
            match m {
                tray::Out::Items(items) => { app.tray = items; app.model.tray_rev += 1; app.refresh(); }
                tray::Out::Menu { key, entries } => app.open_menu(key, entries),
            }
        }
    }).expect("tray source");

    WaylandSource::new(conn.clone(), queue).insert(ev.handle()).expect("wayland source");

    // the compositor's workspaces and windows: Hyprland's when it's Hyprland, else niri's
    let (tx, rx) = channel::channel::<niri::Event>();
    // (niri and mango: KDE's xwaylandvideobridge kept out, only a black window there)
    niri::keep_out_video_bridge();
    // (niri: an X11 app's own maximise and minimise buttons, heard by the shell: xbuttons.rs)
    if hypr::here() { hypr::listen(tx); } else if mango::here() { mango::listen(tx); } else { xbuttons::listen(tx.clone()); niri::listen(tx); }
    // (mango keeps its tag slide in its own config: told at start which way and how long, so it
    // goes the way the shell's effect and the workspace keys do)
    if mango::here() { wsfx::apply(); }
    ev.handle().insert_source(rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(e) = e {
            let before = (app.niri.layout_idx, app.niri.layouts.len());
            // (Desktop mode's windows, niri: deskwin.rs)
            if niri_here() {
                app.deskwin.event(&e);
                app.desk_due();
            }
            let reloaded = e.get("HyprConfigReloaded").is_some();
            let wins = app.niri.window_count();
            let focus_was = app.niri.focused;
            app.niri.apply(e);
            // (a window taking the focus: the desktop's icons let go of their selection, as a click
            // anywhere else on the desktop does)
            if app.niri.focused.is_some() && app.niri.focused != focus_was { app.icons_deselect(); }
            // (its sound; a whole list changing at once is the compositor reconnecting, not windows)
            match app.niri.window_count() as i64 - wins as i64 { 1 | 2 => sounds::ambient("window-open"), -2 | -1 => sounds::ambient("window-close"), _ => {} }
            app.ws_switched();
            if reloaded {
                let v = prefs::load();
                app.hyprdesk.sync(&v, &app.painter.colors, true);
                // (the window bindings switched off for an open menu came back with the config)
                let want = app.menus_open();
                app.hypr_mouse.reloaded(want);
                hypr::menu_rules();
                // (and its own answer to a lock screen that comes back: allowed again)
                std::thread::spawn(|| { hypr::lock_restore(); });
                // (the config read again put Hyprland's effects back: off again while game mode has them off)
                if settings::lean() { hypr::lean(true); }
            }
            if hypr::here() { let f = app.niri.focused_id(); app.alt.touch(f); }
            // (the keyboard's layout switched: its name flashed, as the shell does)
            if before.1 > 0 && before != (app.niri.layout_idx, app.niri.layouts.len()) {
                let name = app.niri.layout();
                app.flash_osd(osd::Level { volume: 0.0, muted: false, brightness: false }, Some(name));
            }
            app.refresh();
        }
    }).expect("niri source");

    ev.handle().insert_source(hub_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(d) = e { if d != app.hub_data { app.hub_data = d; app.draw_hub(); } }
    }).expect("hub source");

    ev.handle().insert_source(note_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(m) = e { app.note(m); }
    }).expect("notification source");

    // the password checked
    ev.handle().insert_source(auth_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(ok) = e { app.checked(ok); }
    }).expect("auth source");

    // logind (or elogind): about to sleep, so lock first (a delay is held until the lock is up)
    let (sleep_tx, sleep_rx) = channel::channel::<()>();
    let (locked_tx, locked_rx) = std::sync::mpsc::channel::<()>();
    app.locked_tx = Some(locked_tx);
    std::thread::spawn(move || sleep_watch(sleep_tx, locked_rx));
    ev.handle().insert_source(sleep_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(()) = e { app.lock_quick(); }
    }).expect("sleep source");

    // a wallpaper decoded
    ev.handle().insert_source(shot_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((id, px)) = e { app.alt_thumbs.insert(id, px); if app.alt_win.as_ref().is_some_and(|a| a.closing.is_none()) { app.draw_alt(); } }
    }).expect("alt+tab picture source");

    // a screenshot done: its card in the corner
    let (prev_tx, prev_rx) = channel::channel::<capture::Done>();
    let _ = capture::DONE.set(std::sync::Mutex::new(prev_tx));
    ev.handle().insert_source(prev_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(d) = e { app.show_shot(d); }
    }).expect("screenshot preview source");

    // a picture to edit (from the capture menu, the card after a shot, a pin)
    let (edit_tx, edit_rx) = channel::channel::<(String, String)>();
    let _ = capture::EDIT.set(std::sync::Mutex::new(edit_tx));
    ev.handle().insert_source(edit_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((file, out)) = e { app.open_editor(&file, &out); }
    }).expect("editor source");

    ev.handle().insert_source(wall_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((name, path, w, h, px, old)) = e { app.show_wall(&name, path, w, h, px, old); }
    }).expect("wallpaper source");

    ev.handle().insert_source(live_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg((name, turn, px)) = e { app.live_frame(&name, turn, px); }
    }).expect("live wallpaper source");

    // the brightness changed (the keys, through `monolith brightness`)
    ev.handle().insert_source(bright_lvl_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(v) = e {
            app.osd_was = app.brightness;
            app.brightness = Some(v);
            // (dragged in the control center: no pop-up over it)
            if app.hub.is_none() { app.show_osd(osd::Level { volume: v, muted: false, brightness: true }); }
            app.draw_hub();
        }
    }).expect("brightness source");

    // the desktop's icons: their folder changed, a picture file's small picture read
    let (icon_tx, icon_rx) = channel::channel::<deskicons::Msg>();
    let _ = deskicons::FEED.set(std::sync::Mutex::new(icon_tx));
    ev.handle().insert_source(icon_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(m) = e { app.icon_msg(m); }
    }).expect("icons source");

    // the volume changed
    let (osd_tx, osd_rx) = channel::channel::<osd::Level>();
    osd::watch(osd_tx);
    ev.handle().insert_source(osd_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(l) = e { app.osd_was = app.status.volume.map(|v| v.0); app.status.volume = Some((l.volume, l.muted)); app.show_osd(l); app.refresh(); }
    }).expect("osd source");
    // Caps Lock, Num Lock, airplane mode changed (Settings → OSD → what it shows)
    let (light_tx, light_rx) = channel::channel::<osd::Light>();
    osd::watch_lights(light_tx);
    ev.handle().insert_source(light_rx, |e, _, app: &mut App| {
        if let channel::Event::Msg(l) = e {
            let (kind, icon, text) = match l {
                osd::Light::Caps(on) => ("caps", "keyboard_capslock", format!("Caps Lock {}", if on { "on" } else { "off" })),
                osd::Light::Num(on) => ("num", "pin", format!("Num Lock {}", if on { "on" } else { "off" })),
                osd::Light::Air(on) => ("airplane", if on { "airplanemode_active" } else { "airplanemode_inactive" }, format!("Airplane mode {}", if on { "on" } else { "off" })),
            };
            app.flash_osd_as(kind, osd::Level { volume: 1.0, muted: false, brightness: false }, Some(text), Some(icon));
        }
    }).expect("lights source");

    // commands from `monolith-bar msg …`
    let (ipc_tx, ipc_rx) = channel::channel::<Ipc>();
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    if let Ok(listener) = UnixListener::bind(&path) {
        { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)); }
        std::thread::spawn(move || for s in listener.incoming().flatten() {
            let mut s = s;
            if !peer_is_me(&s) { continue; }
            // (a short message, read with a time limit: one that never ends can't hold it up)
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = String::new();
            let _ = (&mut s).take(4096).read_to_string(&mut buf);
            let m = match buf.trim() {
                "launcher" => Ipc::List(launcher::Kind::Apps), "clipboard" => Ipc::List(launcher::Kind::Clipboard),
                "emoji" => Ipc::List(launcher::Kind::Emoji), "power" => Ipc::List(launcher::Kind::Power), "keys" => Ipc::List(launcher::Kind::Keys), "windows" => Ipc::List(launcher::Kind::Windows),
                "hub" => Ipc::Hub, "cc controls" => Ipc::Cc(0), "cc overview" => Ipc::Cc(1), "cc monitor" => Ipc::Cc(2), "cc gaming" => Ipc::Cc(3), "calendar" => Ipc::Cc(4), "network" => Ipc::Cc(5), "media" => Ipc::Cc(6), "wellbeing" => Ipc::Cc(7), "page wellbeing" => Ipc::Cc(7), "tools" | "page tools" | "notes" | "page notes" => Ipc::Cc(8), "lock" => Ipc::Lock, "wallpaper" | "wallpapers" => Ipc::Wallpapers, "settings" => Ipc::Settings,
                "brightness up" => Ipc::Brightness(bright::Ask::Up), "brightness down" => Ipc::Brightness(bright::Ask::Down),
                // (`msg page <name>`, `msg settings <section>`: the Quickshell helper)
                "wallpaper next" => Ipc::WallNext,
                "desk maximize" => Ipc::DeskMax,
                "desk show" => Ipc::DeskShow,
                "desk iconUp" | "desk \"iconUp\"" => Ipc::DeskIconUp,
                "desk bars" => Ipc::DeskBars,
                "autohide" => Ipc::AutoHide,
                "appimages" => Ipc::AppImages,
                "widgets" | "widgets desktop" => Ipc::WidEdit(false),
                "widgets lock" => Ipc::WidEdit(true),
                "record" => Ipc::Record,
                "welcome" => Ipc::Welcome,
                "dock edit" | "taskbar edit" => Ipc::DockEdit,
                // (scripts/desk-windows.lua, Desktop mode on Hyprland: the outline of where a
                // window lands, and a title bar's right click)
                "desk previewOff" => Ipc::DeskPreview(None),
                b if b.starts_with("desk preview ") => { let n: Vec<i32> = b[13..].split_whitespace().filter_map(|x| x.trim_matches('"').parse().ok()).collect(); if n.len() == 4 { Ipc::DeskPreview(Some((n[0], n[1], n[2], n[3]))) } else { Ipc::DeskPreview(None) } }
                b if b.starts_with("desk windowMenu ") => {
                    let w: Vec<&str> = b[16..].splitn(6, ' ').collect();
                    let g = |i: usize| w.get(i).map(|x| x.trim_matches('"')).unwrap_or("");
                    Ipc::DeskMenu(g(0).to_string(), g(1).parse().unwrap_or(0), g(2).parse().unwrap_or(0), g(3) == "true", g(4) == "true", g(5).to_string())
                }
                // (`msg goodbye preview [glow|quiet|tv]`: the goodbye played, nothing done at its end)
                b if b.starts_with("goodbye preview") => Ipc::Goodbye(b[15..].split_whitespace().next().map(str::to_string)),
                b if b.starts_with("timer ") => Ipc::Timer(b[6..].trim().parse().unwrap_or(0)),
                b if b.starts_with("pin ") => Ipc::PinFile(b[4..].to_string()),
                b if b.starts_with("edit ") => Ipc::EditFile(b[5..].to_string()),
                // (`msg capture photo|video region|screen [edit]`)
                b if b.starts_with("capture") => { let w: Vec<&str> = b.split_whitespace().collect(); Ipc::Capture(w.contains(&"video"), w.contains(&"screen"), w.contains(&"edit")) }
                b if b.starts_with("page ") => Ipc::Page(b[5..].trim().to_string()),
                b if b.starts_with("settings ") => Ipc::Page(format!("settings {}", b[9..].trim())),
                b if b.starts_with("brightness ") => match b[11..].trim().parse() { Ok(n) => Ipc::Brightness(bright::Ask::Set(n)), Err(_) => continue },
                _ => continue,
            };
            if ipc_tx.send(m).is_err() { return; }
        });
    }
    ev.handle().insert_source(ipc_rx, |e, _, app: &mut App| {
        // (Hyprland: once this is handled, a menu it opened or closed: the window bindings off or back)
        if hypr::here() { app.handle.insert_idle(|app: &mut App| { let want = app.menus_open(); app.hypr_mouse.tick(want); }); }
        if let channel::Event::Msg(m) = e {
            if let Ipc::Lock = m { app.lock_now(); return; }
            if let Ipc::PinFile(f) = &m { app.pin_file(f); return; }
            if let Ipc::EditFile(f) = &m { if std::path::Path::new(f).is_file() { capture::edit_file(f.clone(), None); } return; }
            if let Ipc::Record = m { app.toggle_recording(); return; }
            if let Ipc::Goodbye(st) = &m { if app.lock.is_none() { app.goodbye_preview(st.as_deref().map(goodbye::Style::from)); } return; }
            if let Ipc::Timer(min) = m { app.start_timer(min); return; }
            if let Ipc::DeskPreview(r) = m { app.hypr_preview(r); return; }
            if let Ipc::DeskMenu(a, x, y, max, pin, title) = m { app.open_winmenu(a, x, y, max, pin, title); return; }
            if let Ipc::DockEdit = m { app.task_edit = !app.task_edit; app.task_drag = None; app.redraw_bars(); return; }
            if let Ipc::Welcome = m { if app.lock.is_none() { app.start_welcome(0); } return; }
            if let Ipc::WidEdit(lock) = m { if app.lock.is_none() { app.start_widedit(lock); } return; }
            if let Ipc::Capture(video, screen, edit) = m { if app.lock.is_none() { app.start_capture(video, screen, edit); } return; }
            // (Mod+A: away until touched, or there again; as the shell's status toggle)
            if let Ipc::AutoHide = m {
                // (the bar in use: the top bar's own setting, or the taskbar's in Desktop mode)
                let cur = match &app.island { Some(sp) => sp.show.clone(), None => app.bar_show.clone() };
                let away = cur != "always" && !cur.is_empty();
                let next = if away { "always" } else { "edge" };
                app.bar_show = next.into();
                settings::write("bar.show", next.into());
                settings::write("status.autohide", (!away).into());
                if let Some(sp) = &mut app.island { sp.show = next.into(); }
                // (mini bars that follow the bar go with it, as the shell's side pieces did)
                let specs = mini_specs();
                for b in &mut app.bars { for (m, sp) in b.minis.iter_mut().zip(specs.iter()) { m.spec.show = sp.show.clone(); m.drawn.clear(); } }
                app.mini_specs = specs;
                for i in 0..app.bars.len() {
                    // (straight away: the pointer is likely on the bar from the keyboard's side)
                    app.bars[i].hovered = false; app.bars[i].edge_hovered = false; app.bars[i].left_at = None;
                    app.draw_minis(i); app.draw_island(i);
                }
                return;
            }
            if let Ipc::DeskMax = m { if hypr::here() { hyprdesk::toggle_max_focused(); } else { app.deskwin.toggle_max(); app.desk_due(); } return; }
            if let Ipc::DeskShow = m { app.show_desktop(); return; }
            if let Ipc::DeskIconUp = m { app.icon_up(); return; }
            // (the title bars have just been built: loaded now)
            if let Ipc::DeskBars = m { if hypr::here() { let v = prefs::load(); app.hyprdesk.sync(&v, &app.painter.colors, true); } return; }
            if let Ipc::WallNext = m { let sc: Vec<String> = app.bars.iter().map(|b| b.name.clone()).collect(); app.playlist.next_now(&sc); return; }
            if let Ipc::Brightness(a) = m { let _ = app.bright.send(a); return; }
            // (no menu over the capture: it took the keyboard from it)
            if app.lock.is_some() || app.capture.is_some() { return; }
            if let Some(out) = app.focused_output() {
                // (opened by a key: the usual way, not out of a module of the bar, as the shell did)
                app.by_key = true;
                match m { Ipc::List(k) => app.toggle_launcher(&out, k),
                    // (the control center's key with one of its other pages open (the network, the
                    // media, the calendar…): to the control center, as any other menu's key goes to
                    // its menu; before, it only closed the page that was open)
                    Ipc::Hub => { if app.hub.as_ref().is_some_and(|h| h.p.closing.is_none() && h.p.output == out && h.tab >= 3) { app.hub_tab(0); } else { app.toggle_hub(&out); } }
                    Ipc::Cc(t) => app.toggle_hub_tab(&out, t),
                    Ipc::AppImages => app.toggle_appimages(&out),
                    Ipc::Wallpapers => app.toggle_picker(&out), Ipc::Settings => { if app.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { app.close_settings(); } else { app.open_settings(&out, ""); } }
                    Ipc::Page(p) => app.open_page(&out, &p),
                    _ => {} }
                app.by_key = false;
            }
        }
    }).expect("ipc source");

    // the clock and the numbers every second; notifications that run out
    ev.handle().insert_source(Timer::immediate(), |_, _, app: &mut App| {
        app.stats.sample();
        app.sysmon_warn();
        // (game mode's bar tucked away and its overlay, as its switches say; the overlay's numbers)
        { let v = settings::raw(); app.game_extras(&v); }
        app.timer_tick();
        // (the first start: the welcome tour, a moment after everything is up, as the shell does)
        // (the apps' icons found and drawn once, a few seconds in: the launcher's first opening
        // otherwise spent 200 ms on them and its animation was over before it showed)
        if !app.icons_warm && app.started.elapsed() > Duration::from_secs(4) {
            app.icons_warm = true;
            if app.launcher.is_none() {
                let mut ic = icons::Icons::new(&app.painter.colors.text_hex);
                // (the launcher's rows and the start menu's list at 34, the start menu's grid at 40)
                let sc = app.bars.iter().map(|b| b.scale.max(1) as u32).max().unwrap_or(1);
                for e in launcher::load(launcher::Kind::Apps) { if !e.icon.is_empty() { for px in [34, 40] { let _ = ic.get(&e.icon, px * sc); } } }
                for px in [34, 40] { let _ = ic.get("application-x-executable", px * sc); }
            }
        }
        // (still no wallpaper: the folder was empty at the start. Looked at again now and then, so
        // the first pictures put in it show; the screens follow the settings by themselves)
        if app.started.elapsed().as_secs() % 3 == 0 && settings::get("wallpaper.path").as_str().is_none_or(|p| p.is_empty()) && wallpick::pick_first() { app.makepal.request(); }
        if !app.welcome_checked && app.started.elapsed() > Duration::from_millis(1800) {
            app.welcome_checked = true;
            if settings::get("welcome.done").as_bool() != Some(true) && app.lock.is_none() { app.start_welcome(0); }
        }
        app.palette_check();
        // the look's shapes changed (Roundness, the style's corners, wavy lines): everything again too
        let lk = draw::look();
        // (and the finishes: Material, its strength, Film grain, Edge light)
        let lk = (lk.round, lk.square, lk.chamfer, lk.wavy, lk.material, (lk.mat_strength * 100.0) as i32, lk.grain, lk.edge_light);
        if lk != app.look_seen {
            app.look_seen = lk;
            for b in &mut app.bars { b.drawn.clear(); if let Some(d) = &mut b.dock { d.drawn.clear(); } for m in &mut b.minis { m.drawn.clear(); } }
            for w in &mut app.widgets { w.drawn.clear(); }
            app.refresh();
            app.draw_widgets(); app.draw_hub(); app.draw_launcher(); app.draw_popups(); app.draw_settings();
        }
        // the wallpaper setting changed: the monitors whose picture is another one
        let ws = wall::stamp();
        if ws != app.wall_stamp {
            app.wall_stamp = ws;
            for i in 0..app.bars.len() { app.load_wall(i); }
            app.setup_idle();
            app.place_widgets();
            (app.pinned, app.hidden_screens) = bar_settings();
            app.bar_show = settings::get("bar.show").as_str().unwrap_or("always").to_string();
            // (Do not disturb changed in the file, not by the shell: a keybind, `monolith set`)
            let dnd = settings::get("notifications.dnd").as_bool() == Some(true);
            if dnd != app.dnd { app.set_dnd(dnd); }
            let blur = blur_wanted();
            if blur != app.bar_blur {
                app.bar_blur = blur;
                for bar in &mut app.bars {
                    bar.drawn.clear();
                    if let Some(dock) = &mut bar.dock { dock.drawn.clear(); }
                    for mini in &mut bar.minis { mini.drawn.clear(); }
                }
            }
            app.island_settings();
            if hypr::here() { let v = prefs::load(); app.hyprdesk.sync(&v, &app.painter.colors, false); }
            // (what the colours depend on changed: made again by the helper; the night light as set)
            let v: serde_json::Value = (*crate::settings::current()).clone();
            let key = helper::palette_key(&v);
            app.palette_key = key;
            app.makepal.request();
            app.screens_for_desk();
            app.deskwin.settings(&v);
            app.desk_due();
            app.nightlight.tick(app.status.weather.as_ref());
        }
        app.services_tick();
        app.refresh();
        TimeoutAction::ToDuration(Duration::from_secs(1))
    }).expect("timer");
    // (an AppImage set up: its job's answer; a drop read: its files)
    {
        let (tx, rx) = calloop::channel::channel::<(String, serde_json::Value)>();
        app.appimg_tx = Some(tx);
        let _ = ev.handle().insert_source(rx, |e, _, app: &mut App| if let calloop::channel::Event::Msg((file, v)) = e { app.appimg_done(file, v); });
        let (tx, rx) = calloop::channel::channel::<(DropTo, String)>();
        app.drop_tx = Some(tx);
        let _ = ev.handle().insert_source(rx, |e, _, app: &mut App| if let calloop::channel::Event::Msg((to, uris)) = e {
            match to {
                DropTo::AppImages => { let files = appimages::dropped(&uris); app.add_appimages(files); }
                to => { std::thread::spawn(move || drop_files(to, &uris)); }
            }
        });
    }
    // (new colours written by the palette maker: taken at once)
    if let Ok((ping, src)) = calloop::ping::make_ping() {
        app.makepal.set_wake(ping);
        let _ = ev.handle().insert_source(src, |_, _, app: &mut App| app.palette_check());
    }
    ev.handle().insert_source(Timer::from_duration(Duration::from_millis(250)), |_, _, app: &mut App| {
        let now = Instant::now();
        app.pace_flush();
        // (the charger going in or out: its sound, laptops)
        if app.mains_at.elapsed() >= Duration::from_secs(1) {
            app.mains_at = now;
            let m = sounds::on_mains();
            if let (Some(was), Some(is)) = (app.mains, m) { if was != is { sounds::play(if is { "plug" } else { "unplug" }); } }
            app.mains = m;
        }
        // (the pointer gone from the taskbar a moment ago: away now, if its setting says so)
        for i in 0..app.bars.len() { if app.bars[i].left_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(500)) { app.bars[i].left_at = None; app.draw_island(i); } }
        app.task_hold_check();
        let held = app.popups.as_ref().and_then(|p| p.hover);
        let swiped = app.pop_press.as_ref().map(|p| p.id);
        let gone: Vec<u32> = app.notes.iter().filter(|n| n.expires.is_some_and(|t| t <= now) && held != Some(n.id) && swiped != Some(n.id)
            && !app.thrown.as_ref().is_some_and(|t| t.cards.iter().any(|c| c.id == n.id && c.hanging()))).map(|n| n.id).collect();
        for id in gone { app.drop_note(id, 1); }
        if app.osd.as_ref().is_some_and(|o| o.until <= now) { app.osd = None; }
        // (a power button's "Hold…" gone again)
        if app.hub.as_ref().is_some_and(|h| h.hint.is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(1600))) { app.draw_hub(); }
        // (the next lyric line: drawn on time, not at the next second)
        // (the next lyric line, or word: drawn on time; the timer set for just then, not a
        // quarter of a second's look, which had lines up to 250 ms late)
        let line = app.lyric_now();
        let (ticks, next) = app.lyric_ticks();
        if line != app.lyric_line || ticks != app.lyric_ticks_seen { app.lyric_line = line; app.lyric_ticks_seen = ticks; app.draw_widgets(); }
        let wait = next.map_or(250, |d| ((d * 1000.0).ceil() as u64 + 2).clamp(4, 250));
        TimeoutAction::ToDuration(Duration::from_millis(wait))
    }).expect("expiry timer");

    app.fx_colors();
    // (game mode was on when the shell last stopped: still on, as it was left)
    {
        let g = settings::raw()["gaming"]["session"].clone();
        if g.is_object() {
            app.game = Some(GameBefore { dnd: g["dnd"].as_bool().unwrap_or(false), awake: g["awake"].as_bool().unwrap_or(false), profile: g["profile"].as_str().unwrap_or("").to_string() });
            app.awake = true;
            app.setup_idle();
            app.game_lean(settings::raw()["gaming"]["lean"].as_bool() != Some(false));
        }
    }
    mem_mark("App made");
    // (the Fluid style's lights drift: the menus that have them drawn again 20 times a second while
    // one is open; nothing at all otherwise)
    ev.handle().insert_source(Timer::from_duration(Duration::from_millis(50)), |_, _, app: &mut App| {
        // (the wallpaper copies kept while something bends it: the style, or the dock's own glass)
        let dock_glass = settings::get("dock.glass").as_str() == Some("liquid");
        if !draw::look().liquid && !dock_glass { finish::glass_free(); }
        else if draw::look().liquid && !finish::glass_ready() {
            // (Liquid glass just picked: each screen's wallpaper copy started now, not when a menu
            // next asks for it; till it's ready panes are frosted in the frame's colour)
            finish::loading_shade(app.painter.colors.frame());
            for b in &app.bars { drop(finish::glass_ctx(&b.name, wall::path_for(&b.name), b.wall.size, (0, 0), b.scale as f32)); }
        }
        let g = finish::glass_gen();
        if g != app.glass_seen {
            app.glass_seen = g;
            for i in 0..app.bars.len() { app.draw_dock(i); }
            app.redraw_bars();
            app.draw_widgets();
            if app.hub.is_some() { app.draw_hub(); }
            if app.launcher.is_some() { app.draw_launcher(); }
            if app.settings_win.is_some() { app.draw_settings(); }
        }
        let moving = draw::blobs_on();
        // (Christmas: the snow falls through the smaller menus too, the bell's list, the sound and
        // system cards, the wallpapers, the AppImages. They were drawn once and their snow stood still)
        let snow = moving && finish::snow_on();
        let (notes, sys, sound, picker, appimg) = (
            snow && app.notelist.as_ref().is_some_and(|n| n.p.closing.is_none() && n.p.configured),
            snow && app.sysdrop.as_ref().is_some_and(|n| n.p.closing.is_none() && n.p.configured),
            snow && app.sound.as_ref().is_some_and(|n| n.p.closing.is_none() && n.p.configured),
            snow && app.picker.as_ref().is_some_and(|p| p.p.closing.is_none() && p.p.configured),
            snow && app.appimg_win.as_ref().is_some_and(|w| w.p.closing.is_none() && w.p.configured));
        let menu_open = app.hub.is_some() || app.launcher.is_some() || app.settings_win.is_some() || notes || sys || sound || picker || appimg;
        // (not while a menu or a pin is carried: each of these draws held the shell for as long as
        // it took, 16 times a second, and what's carried stood still meanwhile: it came along in
        // jerks. Nor on a menu that's moving anyway, opening or something on it on its way: it's
        // drawn with every frame of the screen already, and one more draw in between only made it
        // late for the next)
        // (nothing is carried without a button held: a carry whose letting go never came (Hyprland
        // can keep a release to itself) no longer stops the moving lines until the next one)
        let idle = |p: &Panel| p.closing.is_none() && p.configured && !p.more && p.fresh == 0 && p.lin().0 >= 1.0;
        // (Cyberpunk's lines go with the screen's own frames (scan_frame), each asking for the
        // next: not drawn from here, 50 times a second at best and out of step with the screen,
        // which is what made the bar go down in jerks. Here it's only seen to that they still
        // come: a menu not drawn in a while (a frame's answer lost) is drawn, which asks anew.
        // Whatever the pointer's buttons are said to be doing: Hyprland can keep a release to
        // itself, and the lines stood still from then until the pointer was over something)
        let lines_only = finish::scan_live() && !draw::look().blobs && !finish::snow_on() && !finish::lava_on();
        if lines_only {
            let lost = |p: &Panel| idle(p) && p.scan_seen.elapsed() > Duration::from_millis(400);
            if app.hub.as_ref().is_some_and(|h| lost(&h.p)) { app.draw_hub(); }
            if app.launcher.as_ref().is_some_and(|l| lost(&l.p)) { app.draw_launcher(); }
            if app.settings_win.as_ref().is_some_and(|w| lost(&w.p)) { app.draw_settings(); }
        } else if moving && !draw::PTR_DOWN.load(Ordering::Relaxed) {
            if app.hub.as_ref().is_some_and(|h| idle(&h.p)) { app.draw_hub(); }
            if app.launcher.as_ref().is_some_and(|l| idle(&l.p)) { app.draw_launcher(); }
            if app.settings_win.as_ref().is_some_and(|w| idle(&w.p)) { app.draw_settings(); }
            if notes { app.draw_notes(); }
            if sys { app.draw_sys(); }
            if sound { app.draw_sound(); }
            if picker { app.draw_picker(); }
            if appimg { app.draw_appimages(); }
        }
        // (20 times a second only while a menu's bubbles or lava move; else a look now and then:
        // it woke the shell 20 times a second all day for nothing)
        TimeoutAction::ToDuration(Duration::from_millis(if moving && menu_open && !lines_only { 60 } else if moving || draw::look().liquid { 250 } else { 1000 }))
    }).expect("lights timer");
    // (Smooth sailing decided before anything is drawn: else the bar showed, went, and glided in)
    app.sail_start();
    loop {
        ev.dispatch(None, &mut app).expect("dispatch");
        // (letters the shell's font hasn't, wanted in this round's drawing: their fonts found and
        // read on a thread, the drawing goes on without them meanwhile)
        if let Some((chars, own, have)) = app.painter.spare_wants() {
            let tx = spare_tx.clone();
            std::thread::spawn(move || { let _ = tx.send(draw::find_spares(&chars, &own, &have)); });
        }
        // (the sound's bars, with the newest levels: once a round, after the screen's messages)
        if app.levels_due { app.draw_levels(); }
        // (a menu's key came with another menu open: the new one is made now, the journey starts)
        if app.morph_from.is_some() { app.morph_resolve(); }
        // (text changed by something other than a key, a field cleared by its ×, a password taken
        // off the lock screen: its letters leaving are drawn too)
        if !app.typing_on && typed::moving() { app.typing_kick(); }
        if let Some(error) = conn.backend().last_error() {
            eprintln!("Monolith lost its Wayland connection: {error}");
            std::process::exit(1);
        }
    }
}

// Keep the layer role configured while hidden. A null buffer unmaps it and resets its
// anchors and size, so a later window-driven margin commit can disconnect the whole shell.
fn hide_layer(layer: &LayerSurface, compositor: &CompositorState, pool: &mut SlotPool) -> bool {
    let Ok(region) = Region::new(compositor) else { return false };
    let Ok((buffer, pixels)) = pool.buffer_exact(1, 1, 4, wl_shm::Format::Argb8888) else { return false };
    pixels.fill(0);
    let surface = layer.wl_surface();
    surface.set_buffer_scale(1);
    surface.set_input_region(Some(region.wl_region()));
    surface.damage_buffer(0, 0, 1, 1);
    buffer.attach_to(surface).is_ok()
}

/// a picture moved `by` rows towards its edge (up, or down for one on the bottom) and faded to `k`
fn slide_rows(px: &mut [u8], w: usize, h: usize, by: usize, down: bool, k: f32) {
    let row = w * 4;
    let by = by.min(h);
    if down { px.copy_within(0..(h - by) * row, by * row); px[..by * row].fill(0); }
    else { px.copy_within(by * row..h * row, 0); px[(h - by) * row..h * row].fill(0); }
    if k < 0.999 { let kk = (k.clamp(0.0, 1.0) * 256.0) as u32; for b in px.iter_mut() { *b = (*b as u32 * kk >> 8) as u8; } }
}

fn ease_out(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }

impl App {
    /// Hyprland: a menu of the shell's open (its window bindings off meanwhile)
    fn menus_open(&self) -> bool {
        self.hub.as_ref().is_some_and(|h| h.p.closing.is_none()) || self.launcher.as_ref().is_some_and(|l| l.p.closing.is_none())
            || self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) || self.picker.as_ref().is_some_and(|p| p.p.closing.is_none())
            || self.appimg_win.as_ref().is_some_and(|w| w.p.closing.is_none()) || self.dock_pick.as_ref().is_some_and(|w| w.p.closing.is_none()) || self.menu.is_some() || self.notelist.is_some() || self.sysdrop.is_some() || self.sound.is_some()
            || self.welcome.is_some() || self.widedit.is_some()
    }

    /// Smooth sailing's part `a`..`b` (of the whole, 0..1) now, eased: 1 when it isn't playing
    fn sail_k(&self, a: f32, b: f32) -> f32 {
        let Some((t0, dur)) = self.sail else { return 1.0 };
        let now = Instant::now();
        if now < t0 { return 0.0; }
        let k = ((now - t0).as_secs_f32() / dur).min(1.0);
        let t = ((k - a) / (b - a)).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// Smooth sailing starts, the first time the shell starts after logging in (a mark in the
    /// runtime folder, which logging out clears; a restart doesn't play it again)
    fn sail_start(&mut self) {
        let mark = crate::secure::runtime_dir().join("monolith-native-sailed");
        let first = !mark.exists();
        let _ = std::fs::write(&mark, b"");
        if !first || settings::get("theme.smoothSailing").as_bool() != Some(true) || !draw::animations_on() { return; }
        // (a moment after starting: the wallpaper up first; as long as the shell's, scaled by the speed)
        let dur = (draw::ms(1800.0)).max(0.6);
        self.sail = Some((Instant::now() + Duration::from_millis(450), dur));
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(8)), |_, _, app: &mut App| {
            let done = app.sail.is_some_and(|(t0, d)| Instant::now() >= t0 + Duration::from_secs_f32(d));
            for i in 0..app.bars.len() { app.draw(i); }
            app.draw_widgets();
            if done { app.sail = None; for i in 0..app.bars.len() { app.bars[i].drawn.clear(); app.draw(i); } app.draw_widgets(); return calloop::timer::TimeoutAction::Drop; }
            calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(8))
        });
    }

    /// the bar's blur on screen `i`: Blur behind panels, but not over a fullscreen app when Blur over
    /// fullscreen apps is off, nor in Game mode (the shell's Theme.blurOverFullscreen)
    fn blur_here(&self, i: usize) -> bool {
        if !self.bar_blur { return false; }
        let Some(name) = self.bars.get(i).map(|b| b.name.clone()) else { return true };
        let over_ok = settings::get("theme.blurOverFullscreen").as_bool() != Some(false) && self.game.is_none();
        over_ok || !self.quick_fullscreen(&name)
    }

    /// a second's numbers against Settings → System monitor's limits (the shell's core/Stats.qml):
    /// ten seconds over one, an urgent notification (it shows over games too); said again only
    /// after it's been fine for a minute
    fn sysmon_warn(&mut self) {
        let w = &prefs::load()["sysmon"]["warn"];
        if w["on"].as_bool() != Some(true) { self.warn_over.clear(); return; }
        let st = &self.stats;
        let gb = |b: u64| format!("{:.1} GB", b as f64 / 1_073_741_824.0);
        let lim = |k: &str, d: f64| w[k].as_f64().unwrap_or(d) as f32;
        let checks: [(&'static str, f32, f32, &str, String); 4] = [
            ("vram", if st.vram_total > 0 { st.vram_used as f32 * 100.0 / st.vram_total as f32 } else { 0.0 }, lim("vram", 95.0), "Video memory almost full",
                format!("{}% of {} is in use. Close a game or a heavy app, or the GPU may stall.", if st.vram_total > 0 { st.vram_used * 100 / st.vram_total } else { 0 }, gb(st.vram_total))),
            ("cpuTemp", st.temp, lim("cpuTemp", 90.0), "The CPU is very hot", format!("{} °C", st.temp.round())),
            ("gpuTemp", st.gpu_temp, lim("gpuTemp", 90.0), "The GPU is very hot", format!("{} °C (its hottest sensor can be higher)", st.gpu_temp.round())),
            ("mem", st.mem as f32, lim("mem", 95.0), "Memory almost full", format!("{}% of {} is in use", st.mem, gb(st.mem_total))),
        ];
        for (k, v, max, title, body) in checks {
            let n = self.warn_over.entry(k).or_insert(0);
            if v > 0.0 && v >= max { *n = (*n).max(0) + 1; } else { *n = (*n).min(0) - 1; if *n <= -60 { self.warn_told.remove(k); } }
            if *n >= 10 && self.warn_told.insert(k) {
                let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "-i", "dialog-warning", title, &body]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
            }
        }
    }

    /// the notifications held back while their screen had a fullscreen app: once it hasn't, one
    /// comes up as it is, more as one summary (they're all in the bell's list)
    fn release_held(&mut self) {
        if self.held.is_empty() { return; }
        let back: Vec<(notify::Note, String)> = { let (back, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held).into_iter().partition(|(_, out)| !self.quick_fullscreen(out)); self.held = keep; back };
        // (closed since by their apps: gone from the list, not brought back)
        let alive: Vec<(notify::Note, String)> = back.into_iter().filter(|(n, _)| self.history.iter().any(|h| h.id == n.id)).collect();
        let Some((_, out)) = alive.first().cloned() else { return };
        self.popup_on = self.bars.iter().find(|b| b.name == out).map(|b| b.output.clone());
        let n = if alive.len() == 1 { let mut n = alive[0].0.clone(); n.born = Instant::now(); if n.expires.is_some() { n.expires = Some(Instant::now() + Duration::from_millis(5000)); } n } else {
            let mut per: Vec<(String, usize)> = Vec::new();
            for (h, _) in &alive { let app = if h.app.is_empty() { "An app".to_string() } else { h.app.clone() }; match per.iter_mut().find(|p| p.0 == app) { Some(p) => p.1 += 1, None => per.push((app, 1)) } }
            let body = per.iter().map(|(a, c)| if *c > 1 { format!("{a} ({c})") } else { a.clone() }).collect::<Vec<_>>().join(", ");
            static SUMMARY_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX - 1000);
            notify::Note { id: SUMMARY_ID.fetch_add(1, Ordering::Relaxed), app: "Monolith".into(), summary: format!("{} notifications while you were in fullscreen", alive.len()),
                body: format!("{body}. They're in the notification list."), actions: Vec::new(), critical: false, quiet: true, icon: String::new(),
                expires: Some(Instant::now() + Duration::from_millis(5000)), born: Instant::now() }
        };
        notify::forget(n.id);
        self.notes.retain(|o| o.id != n.id);
        self.notes.insert(0, n);
        self.notes.truncate(10);
        self.draw_popups();
    }

    fn refresh(&mut self) {
        self.release_held();
        // (the lumen clock moving: this second's redraw of the bar and the rest waits for its next
        // frame and comes right after it. Run at any moment, its 1.5 ms of drawing could hold the
        // clock's frame past the screen's deadline: a dropped frame every second. Not when the
        // clock hasn't drawn lately (off screen, covered: no frames come) or it waited once already)
        if !self.refresh_wait && self.widgets.iter().any(|w| matches!(w.spec.face.as_str(), "lumen" | "round") && w.frame_asked && w.drawn_at.elapsed() < Duration::from_millis(50)) {
            self.refresh_wait = true;
            return;
        }
        self.refresh_wait = false;
        if hypr::here() { let want = self.menus_open(); self.hypr_mouse.tick(want); }
        self.model.workspaces = self.niri.workspaces.clone();
        self.model.title = self.niri.focused_title();
        self.model.cpu = self.stats.cpu;
        self.model.mem = self.stats.mem;
        let clock = stats::clock();
        let minute = clock != self.model.clock;
        self.model.clock = clock;
        // (cava: while a song plays and the media mini bar, the record or the sound card shows)
        self.lock_sound = self.lock.is_some() && widgets::load_lock().0.iter().any(|w| w.kind == "visualizer" || (w.kind == "media" && matches!(w.face.as_str(), "round" | "full")));
        let wants = self.media.playing && (!self.media.title.is_empty() && self.bars.iter().any(|b| b.minis.iter().any(|m| m.shown && !m.tucked && m.spec.modules.iter().any(|x| x == "media" || x == "visualizer")))
            || self.widgets.iter().any(|w| w.spec.kind == "media" && (w.spec.face == "round" || (w.spec.face == "full" && w.spec.opts["showBars"].as_bool() != Some(false)))) || self.sound.is_some()
            || self.hub.as_ref().is_some_and(|h| h.tab == 6 && h.mp_tab == 0 && h.p.closing.is_none()))
            // (the Visualiser widget shows any sound, a song or not)
            || self.widgets.iter().any(|w| w.spec.kind == "visualizer")
            // (the bar's own visualiser: its bars only moved when something else had cava running,
            // and then only with the bar's other changes, about once a second)
            || self.island_vis()
            // (the lock screen's visualiser or record, while it's up)
            || self.lock_sound
            // (the widget editor's)
            || self.widedit.as_ref().is_some_and(|we| we.e.items.iter().any(|it| it["type"] == "visualizer" || (it["type"] == "media" && matches!(it["face"].as_str(), Some("round" | "full")))));
        if wants && self.cava.is_none() { self.cava = cava::start(self.levels_tx.clone()); }
        if !wants && self.cava.is_some() { self.cava = None; self.levels.clear(); }
        for i in 0..self.bars.len() { self.draw(i); }
        // (each new second: the widgets that show it (Lumen's hands), the lock screen's clock)
        let second = stats::clock_parts().0 .2;
        let tick = second != self.model.second;
        self.model.second = second;
        if tick || minute { self.draw_widgets(); }
        if minute { self.draw_hub(); }
        // (Settings showing a clock, the bar's preview or the themes' cards: it goes with the seconds
        // too. It was drawn again only when something else changed: a clock that went every 2 seconds)
        if tick && self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) && barclock::IN_SETTINGS.load(std::sync::atomic::Ordering::Relaxed) { self.draw_settings(); }
        if tick { self.draw_sys(); if self.hub.as_ref().is_some_and(|h| h.tab == 2 || h.tab == 6) { self.draw_hub(); } }
        if tick { for i in 0..self.lock.as_ref().map_or(0, |l| l.surfaces.len()) { self.draw_lock(i); } }
    }

    // ── being idle ──

    /// the idle timers as the settings say (idle.enabled, lockAfter, screenOffAfter, suspendAfter, in seconds)
    fn setup_idle(&mut self) {
        for n in self.idle.drain(..) { n.destroy(); }
        // (the dimming's own notification gone with them: its "back" would never come)
        self.dim_screens(false);
        // (the media watched for Not while playing too, as the idle settings say now)
        let shown = self.media_shown;
        self.media_feed_sync(shown);
        // (screen time's: 2 minutes without input, whatever the idle settings)
        if self.wb_idle_n.is_none() { if let (Some(mgr), Some(seat)) = (&self.idle_mgr, &self.seat) { self.wb_idle_n = Some(mgr.get_idle_notification(120_000, seat, &self.qh, IdleWhat::Quiet)); } }
        // (staying awake: nothing to watch for)
        if self.awake { return; }
        let (Some(mgr), Some(seat)) = (&self.idle_mgr, &self.seat) else { return };
        let v: serde_json::Value = (*crate::settings::current()).clone();
        let i = &v["idle"];
        if i["enabled"].as_bool() != Some(true) { return; }
        // (Not while playing, on unless switched off: nothing counts while music or a video plays;
        // set up again, from now, once it stops)
        self.idle_playing = self.media.playing;
        if i["mediaPauses"].as_bool() != Some(false) && self.media.playing { return; }
        let secs = |k: &str, d: u64| i[k].as_u64().unwrap_or(d);
        // (Dim first: that many seconds before the lock, the screens dim; 0: not)
        let (lock_after, dim_before) = (secs("lockAfter", 300), secs("dimBefore", 20));
        let dim_at = (lock_after > 0 && dim_before > 0 && lock_after > dim_before).then(|| lock_after - dim_before);
        for (what, t) in [(IdleWhat::Lock, lock_after), (IdleWhat::ScreenOff, secs("screenOffAfter", 450)), (IdleWhat::Suspend, secs("suspendAfter", 0)), (IdleWhat::Dim, dim_at.unwrap_or(0))] {
            if t > 0 { self.idle.push(mgr.get_idle_notification((t * 1000).min(u32::MAX as u64) as u32, seat, &self.qh, what)); }
        }
        // (your own: after so many seconds, a command; another when you're back)
        for a in i["actions"].as_array().into_iter().flatten() {
            let (after, cmd) = (a["after"].as_f64().unwrap_or(0.0) as u64, a["command"].as_str().unwrap_or("").to_string());
            if after == 0 || cmd.trim().is_empty() { continue; }
            let what = IdleWhat::Action(cmd, a["resume"].as_str().unwrap_or("").to_string());
            self.idle.push(mgr.get_idle_notification((after * 1000).min(u32::MAX as u64) as u32, seat, &self.qh, what));
        }
    }

    /// the screens dimmed (`on`, 55 % black over 2.5 s) or back (a quarter second), as the shell's
    /// status/Dim.qml; clicks go through
    fn dim_screens(&mut self, on: bool) {
        if !on && self.dim.is_empty() { return; }
        let now_a = self.dim_alpha();
        self.dim_to = Some((on, Instant::now(), now_a));
        if on && self.dim.is_empty() {
            for b in &self.bars {
                let qh = self.qh.clone();
                let s = self.compositor.create_surface(&qh);
                let layer = self.layer_shell.create_layer_surface(&qh, s, Layer::Overlay, Some("monolith-dim"), Some(&b.output));
                layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
                let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(layer.wl_surface(), &qh, ()));
                layer.commit();
                let Ok(pool) = SlotPool::new(64, &self.shm) else { continue };
                self.dim.push(DimSurf { layer, viewport, pool, size: (0, 0), configured: false });
            }
        }
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(1)), |_, _, app: &mut App| {
            if app.dim_tick() { calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(8)) } else { calloop::timer::TimeoutAction::Drop }
        });
    }

    /// how dark the dimming is now (0..0.55)
    fn dim_alpha(&self) -> f32 {
        let Some((on, t0, from)) = self.dim_to else { return 0.0 };
        let dur = if on { 2.5 } else { draw::ms(250.0).max(0.001) };
        let k = (t0.elapsed().as_secs_f32() / dur).min(1.0);
        let e = 1.0 - (1.0 - k).powi(3);
        from + ((if on { 0.55 } else { 0.0 }) - from) * e
    }

    /// a step of the dimming: each screen's pixel at its darkness; false once it's settled (gone, when undimmed)
    fn dim_tick(&mut self) -> bool {
        let Some((on, t0, _)) = self.dim_to else { return false };
        let a = self.dim_alpha();
        let dur = if on { 2.5 } else { draw::ms(250.0).max(0.001) };
        for d in &mut self.dim {
            if !d.configured { continue; }
            if let Ok((buffer, canvas)) = d.pool.buffer_exact(1, 1, 4, wl_shm::Format::Argb8888) {
                // (the pool hands out more than the pixel's 4 bytes: only those written)
                canvas[..4].copy_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
                if let Some(v) = &d.viewport { v.set_destination(d.size.0.max(1) as i32, d.size.1.max(1) as i32); }
                let s = d.layer.wl_surface();
                let _ = buffer.attach_to(s);
                s.damage_buffer(0, 0, 1, 1);
                d.layer.commit();
            }
        }
        let done = t0.elapsed().as_secs_f32() >= dur;
        // (undimmed: the surfaces go)
        if done && !on { self.dim.clear(); self.dim_to = None; }
        !done || self.dim.iter().any(|d| !d.configured)
    }

    fn screens(&self, on: bool) {
        if hypr::here() { hypr::screens(on); }
        else if mango::here() { mango::screens(on); }
        else { let _ = std::process::Command::new("niri").args(["msg", "action", if on { "power-on-monitors" } else { "power-off-monitors" }]).spawn(); }
    }

    /// the monitor you're on (niri's focused workspace's), else the first
    fn focused_output(&self) -> Option<wl_output::WlOutput> {
        let name = self.niri.workspaces.iter().find(|w| w.focused).and_then(|w| w.output.clone());
        self.bars.iter().find(|b| Some(&b.name) == name.as_ref()).or(self.bars.first()).map(|b| b.output.clone())
    }

    /// what the taskbar shows now
    fn bottom(&self) -> desk::Bottom {
        let (open, focused) = self.niri.apps();
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b) || a.to_lowercase().ends_with(&format!(".{}", b.to_lowercase())) || b.to_lowercase().ends_with(&format!(".{}", a.to_lowercase()));
        let mut apps: Vec<desk::App> = self.pinned.iter().map(|(id, ic)| desk::App {
            id: id.clone(), icon: ic.clone(),
            running: open.iter().any(|o| same(o, id)),
            focused: focused.as_deref().is_some_and(|f| same(f, id)),
        }).collect();
        for o in &open {
            if !self.pinned.iter().any(|(id, _)| same(o, id)) { apps.push(desk::App { id: o.clone(), icon: o.clone(), running: true, focused: focused.as_deref() == Some(o.as_str()) }); }
        }
        let which = &self.stat_keys;
        let stats = [("cpu", "memory", format!("{}%", self.stats.cpu)), ("mem", "data_usage", format!("{}%", self.stats.mem)), ("temp", "thermostat", format!("{}°", self.stats.temp.round())), ("gpu", "videogame_asset", format!("{}%", self.stats.gpu))]
            .into_iter().filter(|(k, _, _)| which.iter().any(|w| w == k)).map(|(_, ic, t)| (ic, t)).collect();
        desk::Bottom { stats, cpu: self.stats.cpu, mem: self.stats.mem, gpu: self.stats.gpu, apps, tray: self.tray.iter().filter(|t| !t.passive).count(),
            notes: self.history.len(), dnd: self.dnd, net: if self.status.net.is_empty() { "signal_disconnected".into() } else { self.status.net.clone() }, volume: self.status.volume,
            editing: self.task_edit, pinned_n: self.pinned.len(), drag: self.task_drag.map(|(i, _, d)| (i, d)),
            zoom: self.task_zoom.clone(), offs: self.task_offs.clone(), wiggle: (self.task_edit && draw::animations_on()).then(|| self.started.elapsed().as_secs_f32() % 3600.0),
            start_grid: settings::get("desktop.startIcon").as_str() == Some("grid"),
            apps_first: settings::get("desktop.appsAt").as_str() == Some("start") }
    }

    /// Desktop mode on: the bar is the taskbar (your bar at the taskbar's edge, the start button and
    /// your apps in it; no dock)
    fn desk(&self) -> bool { self.island.as_ref().is_some_and(|s| s.desk) }
    /// the bar's box on screen `i` (logical: x, y, w, h)
    fn bar_at(&self, i: usize) -> Option<[f32; 4]> {
        let (b, sp) = (self.bars.get(i)?, self.island.as_ref()?);
        Some(sp.place(b.wall.size.0 as f32, b.wall.size.1 as f32, b.width as f32))
    }
    /// where on its screen a place along bar `i` is (a bar along the top or bottom: how far from
    /// the left; one down a side: how far down)
    fn bar_along(&self, i: usize, along: f64) -> f64 {
        match (self.bar_at(i), self.island.as_ref().map_or(0, |s| s.side)) { (Some(r), 0) => r[0] as f64 + along, (Some(r), _) => r[1] as f64 + along, _ => along }
    }
    /// how far apart the taskbar's apps are along it (logical)
    fn app_slot(&self) -> f32 { self.island.as_ref().map_or(42.0, island::slot) }
    /// how long a bar with these settings is on that screen, along its edge (an island's ears with it)
    fn bar_len(&mut self, spec: &island::Spec, name: &str, sw: f64, sh: f64) -> u32 {
        let d = self.island_data(name);
        let tray: Vec<Option<&tiny_skia::Pixmap>> = self.tray.iter().filter(|t| !t.passive).map(|t| t.icon.as_ref()).collect();
        if spec.side != 0 { island::side_len(&mut self.painter, spec, &d, &tray, sh) }
        else { spec.width(sw, island::content_width(&mut self.painter, spec, &d, &tray)) + (2.0 * island::ear(spec)).round() as u32 }
    }
    /// a bar with these settings as it draws itself, that long: its picture, how wide and tall
    fn bar_pic(&mut self, spec: &island::Spec, name: &str, len: u32, sc: i32) -> morph::Pic {
        let d = self.island_data(name);
        let tray: Vec<Option<&tiny_skia::Pixmap>> = self.tray.iter().filter(|t| !t.passive).map(|t| t.icon.as_ref()).collect();
        let levels = self.bar_levels.clone();
        let (lw, lh) = if spec.side != 0 { (spec.height, len) } else { (len, spec.height) };
        let (w, h) = (lw as usize * sc as usize, lh as usize * sc as usize);
        let mut px = vec![0u8; w * h * 4];
        if spec.side != 0 { let _ = island::paint_side(&mut self.painter, &mut px, w as u32, h as u32, sc as f32, spec, &d, &tray, &levels); }
        else { let _ = island::paint(&mut self.painter, &mut px, w as u32, h as u32, sc as f32, spec, &d, &tray, &levels); }
        morph::Pic { px, w, h }
    }

    /// arranging: the apps making room for the one carried slide there (and back, and a dropped
    /// one settles into its slot), a step nearer by the time gone. Whether anything's still moving
    fn task_step(&mut self) -> bool {
        let n = self.pinned.len();
        if self.task_offs.len() != n { self.task_offs = vec![0.0; n]; }
        let dt = self.task_anim_at.elapsed().as_secs_f32().min(0.05);
        self.task_anim_at = Instant::now();
        let drag = self.task_drag.map(|(i, _, d)| (i, d));
        let k = if draw::animations_on() { 1.0 - (-dt / 0.055).exp() } else { 1.0 };
        let mut moving = false;
        for i in 0..n {
            if drag.is_some_and(|(f, _)| f == i) { self.task_offs[i] = 0.0; continue; }
            let target = island::shift_for(drag, n, i, self.app_slot());
            let o = &mut self.task_offs[i];
            *o += (target - *o) * k;
            if (target - *o).abs() < 0.3 { *o = target; } else { moving = true; }
        }
        moving || drag.is_some()
    }

    /// the apps' icons a step nearer their size: the one under the pointer grows (1.08, or 1.3 with
    /// the dock's "magnify"), the one pressed gives (0.9), the rest their own, over 220 ms, as the
    /// shell's did. Whether any is still changing
    fn zoom_step(&mut self) -> bool {
        let pressed = self.task_press.map(|(i, _)| i);
        let n = self.task_zoom.len().max(self.task_hover.map_or(0, |i| i + 1)).max(pressed.map_or(0, |i| i + 1));
        self.task_zoom.resize(n, 1.0);
        let dt = self.zoom_at.elapsed().as_secs_f32().min(0.05);
        self.zoom_at = Instant::now();
        let k = if draw::animations_on() { 1.0 - (-dt / 0.055).exp() } else { 1.0 };
        let big = if self.zoom_big { 1.3 } else { 1.08 };
        let mut moving = false;
        for i in 0..n {
            let target = if self.task_edit { 1.0 } else if pressed == Some(i) { 0.9 } else if self.task_hover == Some(i) { big } else { 1.0 };
            let z = &mut self.task_zoom[i];
            *z += (target - *z) * k;
            if (target - *z).abs() < 0.003 { *z = target; } else { moving = true; }
        }
        moving
    }

    /// the workspaces' marks sent to their look (the one you're on tall and bright, the rest
    /// short): the height over 520 ms a touch past and back, the colour over 220, as the shell's
    /// did. Whether they move still
    fn ws_step(&mut self) -> bool {
        let speed = draw::anim_speed();
        let want: Vec<(u64, (f32, f32))> = self.niri.workspaces.iter().map(|w| (w.id, desk::ws_look(w))).collect();
        self.ws_look.retain(|id, _| want.iter().any(|(i, _)| i == id));
        let mut moving = false;
        for (id, (th, tt)) in want {
            let e = self.ws_look.entry(id).or_insert((draw::Tween::at(th), draw::Tween::at(tt)));
            if speed <= 0.0 { *e = (draw::Tween::at(th), draw::Tween::at(tt)); continue; }
            e.0.go(th, 0.52 / speed, draw::SPRING);
            e.1.go(tt, 0.22 / speed, draw::OUT_CUBIC);
            moving |= e.0.moving() || e.1.moving();
        }
        moving
    }

    fn draw(&mut self, i: usize) {
        // (Blur behind panels, not over a fullscreen app when Blur over fullscreen apps is off or Game mode is on)
        let blur_on = self.blur_here(i);
        let _prof = prof::Span::new("draw_taskbar");
        let _ = blur_on;
        self.draw_minis(i); self.draw_island(i); self.draw_dock(i);
    }

    // ── Desktop mode off: the bar (island.rs) and the dock (dock.rs) ──

    /// the settings read again: the bar's mode switched (the taskbar's surface set up the other
    /// way), or its settings changed
    /// the Frame style's border round each screen with the bar: made when it's the style, gone when not
    fn frame_sync(&mut self) {
        let spec = self.island.clone();
        let want: Vec<String> = match &spec {
            Some(sp) if sp.style == "frame" && sp.side == 0 => self.bars.iter().filter(|b| !sp.hidden.contains(&b.name)).map(|b| b.name.clone()).collect(),
            _ => Vec::new(),
        };
        let v = prefs::load();
        let fw = v["bar"]["frameWidth"].as_f64().unwrap_or(8.0).clamp(2.0, 40.0) as u32;
        let fr = v["bar"]["frameRadius"].as_f64().unwrap_or(20.0).clamp(0.0, 60.0) as u32;
        self.frame_parts.retain(|f| want.contains(&f.screen));
        // (a new width or corners: made again, their exclusive zones change)
        let key = |side: u8| format!("{fw} {fr} {side}");
        self.frame_parts.retain(|f| f.drawn.is_empty() || f.drawn.starts_with(&key(f.side)));
        for name in want {
            let Some(b) = self.bars.iter().find(|b| b.name == name) else { continue };
            let output = b.output.clone();
            for side in 0u8..3 {
                if self.frame_parts.iter().any(|f| f.screen == name && f.side == side) { continue; }
                let s_ = self.compositor.create_surface(&self.qh);
                let layer = self.layer_shell.create_layer_surface(&self.qh, s_, Layer::Top, Some("monolith-native-frame"), Some(&output));
                match side {
                    0 => { layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT); layer.set_size(fw + fr, 0); }
                    1 => { layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::RIGHT); layer.set_size(fw + fr, 0); }
                    _ => { layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT); layer.set_size(0, fw); }
                }
                layer.set_exclusive_zone(fw as i32);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                // (clicks go through: it's a frame, not a control)
                if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
                layer.commit();
                self.frame_parts.push(FramePart { screen: name.clone(), side, layer, pool: None, size: (0, 0), configured: false, drawn: String::new() });
            }
        }
        self.draw_frame();
    }

    /// the frame's strips drawn: the bar's colour, the inside corners rounded (the sides' strips carry
    /// them, top and bottom), an outline along the inside edge if asked
    fn draw_frame(&mut self) {
        if self.frame_parts.is_empty() { return; }
        let Some(spec) = self.island.clone() else { return };
        let v = prefs::load();
        let b = &v["bar"];
        let fw = b["frameWidth"].as_f64().unwrap_or(8.0).clamp(2.0, 40.0) as f32;
        let fr = b["frameRadius"].as_f64().unwrap_or(20.0).clamp(0.0, 60.0) as f32;
        let ow = b["frameOutlineWidth"].as_f64().unwrap_or(2.0).clamp(1.0, 8.0) as f32;
        let colors = &self.painter.colors;
        let frame = colors.frame();
        let fill = tiny_skia::Color::from_rgba(frame.red(), frame.green(), frame.blue(), (spec.opacity).clamp(0.0, 1.0)).unwrap_or(frame);
        let (sow, soc) = draw::outline(colors.text, colors.accent);
        let line = match b["frameOutline"].as_str().unwrap_or("style") {
            "off" => None,
            "accent" => Some(colors.accent),
            "text" => Some(colors.text),
            "subtle" => Some(colors.hair),
            _ => (sow > 0.0).then_some(soc),
        };
        // (niri starts the side strips under the bar, past its room kept from windows: the inside starts at their top)
        let top_h = 0.0f32;
        for i in 0..self.frame_parts.len() {
            let f = &self.frame_parts[i];
            if !f.configured || f.size.0 == 0 || f.size.1 == 0 { continue; }
            let scale = self.bars.iter().find(|bb| bb.name == f.screen).map_or(1, |bb| bb.scale);
            let key = format!("{fw} {fr} {} {:?} {:?} {ow} {} {:?}", f.side, fill, line, top_h, f.size);
            if f.drawn == key { continue; }
            let (lw, lh) = f.size;
            let (w, h) = ((lw as i32) * scale, (lh as i32) * scale);
            let sc = scale as f32;
            let f = &mut self.frame_parts[i];
            if f.pool.is_none() { f.pool = SlotPool::new((w * h * 4) as usize + 4096, &self.shm).ok(); }
            let Some(pool) = &mut f.pool else { continue };
            let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            canvas.fill(0);
            if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
                // the frame here: all of the strip but what's inside the screen's rounded inner box
                let (wf, hf) = (w as f32, h as f32);
                let mut pb = tiny_skia::PathBuilder::new();
                pb.push_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, wf, hf).unwrap_or(tiny_skia::Rect::from_xywh(0.0, 0.0, 1.0, 1.0).unwrap()));
                // (the inner box, in this strip's coordinates: its edge fw in from the screen's)
                let (ix, iy, iw, ih) = match f.side {
                    0 => (fw * sc, top_h * sc, wf * 4.0, hf - top_h * sc - fw * sc),
                    1 => (-wf * 3.0, top_h * sc, wf * 4.0 - fw * sc, hf - top_h * sc - fw * sc),
                    _ => (-1.0, -hf * 4.0, wf + 2.0, hf * 4.0),
                };
                if iw > 0.0 && ih > 0.0 {
                    if let Some(rr) = tiny_skia::Rect::from_xywh(ix, iy, iw, ih) {
                        let r = (fr * sc).min(iw / 2.0).min(ih / 2.0);
                        let (x0, y0, x1, y1) = (rr.left(), rr.top(), rr.right(), rr.bottom());
                        let k = 0.5523 * r;
                        pb.move_to(x0 + r, y0); pb.line_to(x1 - r, y0); pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
                        pb.line_to(x1, y1 - r); pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
                        pb.line_to(x0 + r, y1); pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
                        pb.line_to(x0, y0 + r); pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0); pb.close();
                        if let Some(path) = pb.finish() {
                            let mut paint = tiny_skia::Paint::default();
                            paint.set_color(fill); paint.anti_alias = true;
                            pm.fill_path(&path, &paint, tiny_skia::FillRule::EvenOdd, tiny_skia::Transform::identity(), None);
                            // the outline along the inside edge
                            if let Some(lc) = line {
                                let mut ib = tiny_skia::PathBuilder::new();
                                let r2 = r;
                                ib.move_to(x0 + r2, y0); ib.line_to(x1 - r2, y0); ib.cubic_to(x1 - r2 + k, y0, x1, y0 + r2 - k, x1, y0 + r2);
                                ib.line_to(x1, y1 - r2); ib.cubic_to(x1, y1 - r2 + k, x1 - r2 + k, y1, x1 - r2, y1);
                                ib.line_to(x0 + r2, y1); ib.cubic_to(x0 + r2 - k, y1, x0, y1 - r2 + k, x0, y1 - r2);
                                ib.line_to(x0, y0 + r2); ib.cubic_to(x0, y0 + r2 - k, x0 + r2 - k, y0, x0 + r2, y0); ib.close();
                                if let Some(ip) = ib.finish() {
                                    let mut lp = tiny_skia::Paint::default();
                                    lp.set_color(lc); lp.anti_alias = true;
                                    pm.stroke_path(&ip, &lp, &tiny_skia::Stroke { width: ow * sc, ..Default::default() }, tiny_skia::Transform::identity(), None);
                                }
                            }
                        }
                    }
                } else {
                    // (the bottom strip: all fill, its outline along its top)
                    draw::Painter::pill_plain(&mut pm, 0.0, 0.0, wf, hf, 0.0, fill);
                    if let Some(lc) = line { draw::Painter::pill_plain(&mut pm, 0.0, 0.0, wf, ow * sc, 0.0, lc); }
                }
            }
            let srf = f.layer.wl_surface();
            srf.set_buffer_scale(scale);
            srf.damage_buffer(0, 0, w, h);
            if buffer.attach_to(srf).is_ok() { f.layer.commit(); }
            f.drawn = key;
        }
    }

    fn island_settings(&mut self) {
        // (Quick access's settings, and its strips as they say: the bar's edge may have moved too)
        let qs = quick::Spec::load();
        if qs != self.quick_spec { self.quick_spec = qs; }
        if self.ticks >= 2 { self.quick_sync(); self.edge_sync(); }
        let mut want = Some(island::Spec::load());
        // (Desktop mode switched on: the bar goes to the taskbar's place first, and the switch is
        // made when it has landed; switched off again on the way, it's the bar again at once)
        // (and switched off: the taskbar goes back to the bar's place the same way; the taskbar
        // sent to another edge travels there too)
        let moved = match (&self.island, &want) { (Some(a), Some(b)) => a.desk != b.desk || (b.desk && a.edge() != b.edge()), _ => false };
        if moved {
            let waiting = match &self.fall { Some(f) => f.switched.is_none(), None => self.fall_begin(want.as_ref()) };
            if waiting { want = self.island.clone(); }
        } else if self.fall.as_ref().is_some_and(|f| f.switched.is_none()) {
            self.fall = None;
            for b in &mut self.bars { b.drawn.clear(); if let Some(d) = &mut b.dock { d.drawn.clear(); } }
        }
        self.dock_spec = dock::Spec::load();
        self.stat_keys = prefs::multi_on(&prefs::load(), "bar.stats");
        self.rebuild_minis();
        if moved {
            // (the taskbar's apps are the dock's: none beside it; back with the bar)
            self.task_edit = false; self.task_drag = None; self.task_press = None; self.task_offs.clear();
            for b in &mut self.bars {
                b.applied.clear();
                // (there at its new place, whatever it was doing at the old one: one that was away
                // stayed unseen, its slide still at "gone")
                b.tucked = false;
                b.slide = draw::Tween::at(1.0);
                b.away_set = false;
                b.drawn.clear();
                b.hover_x = None;
                b.morph = None;
                b.edge = None; b.edge_hovered = false;
                b.dock = None;
            }
        }
        // (another style, height, gap or length: the bar morphs from the old one, as the shell's did)
        if let (Some(old), Some(new)) = (&self.island, &want) {
            let shape = |x: &island::Spec| (x.style.clone(), x.height, x.margin, x.len_mode.clone(), (x.len * 1000.0) as i64, x.len_px as i64, x.bottom);
            if shape(old) != shape(new) && old.bottom == new.bottom && old.desk == new.desk && old.side == 0 && new.side == 0 && draw::anim_speed() > 0.0 {
                for b in &mut self.bars { if b.configured && !b.tucked { b.morph = Some((old.clone(), b.width, Instant::now())); } }
            }
        }
        if want != self.island {
            desk::set_minis(want.as_ref().map(|s| s.height));
            for b in &mut self.bars {
                b.drawn.clear(); b.applied.clear();
                for m in &mut b.minis { m.drawn.clear(); m.top = -1; }
            }
        }
        self.island = want;
        // (the Frame style's border round the screen, as it says)
        self.frame_sync();
        // (the player watched while the bar has a module that shows it)
        let shown = self.widgets.iter().any(|w| w.spec.kind == "media") || mini_has("top", "media") || bar_has_media();
        if shown != self.media_shown { self.media_feed_sync(shown); }
    }

    fn island_data(&self, output_name: &str) -> island::Data {
        let at = self.bars.iter().position(|b| b.name == output_name);
        let (hms, d1, d2) = stats::clock_parts();
        let b = self.bottom();
        island::Data {
            cpu: self.stats.cpu, mem: self.stats.mem, gpu: self.stats.gpu, temp: self.stats.temp,
            notes: b.notes, dnd: b.dnd, net: b.net, volume: b.volume,
            game: self.game.is_some(), night: nightlight::NightLight::enabled(), awake: self.awake,
            hms, date: (d1, d2), weather: self.status.weather.clone(),
            ws: self.niri.workspaces.iter().filter(|w| w.output.as_deref() == Some(output_name)).cloned().collect(),
            title: self.niri.focused_title(), media: if self.media.title.is_empty() { String::new() } else { self.media.title.clone() }, layout: self.niri.layout(),
            battery: battery_now(), apps: b.apps, tray: b.tray,
            vram: if self.stats.vram_total > 0 { (self.stats.vram_used as f64 * 100.0 / self.stats.vram_total as f64).round() as u32 } else { 0 }, gtemp: self.stats.gpu_temp,
            artist: self.media.artist.clone(), art: self.media_art.is_some(),
            app: { let id = self.niri.apps().1.unwrap_or_default(); (self.app_names.iter().find(|(k, _)| k.eq_ignore_ascii_case(&id) || k.to_lowercase().ends_with(&format!(".{}", id.to_lowercase()))).map(|(_, n)| n.clone()).unwrap_or_else(|| id.clone()), id) },
            bar_id: at.unwrap_or(0), hover: at.and_then(|i| self.bars[i].hover_x),
            edit: self.task_edit, pinned_n: self.pinned.len(), drag: self.task_drag.map(|(i, _, d)| (i, d)), offs: self.task_offs.clone(),
            wiggle: (self.task_edit && draw::animations_on()).then(|| self.started.elapsed().as_secs_f32() % 3600.0),
            zoom: self.task_zoom.clone(), start_grid: settings::get("desktop.startIcon").as_str() == Some("grid"),
            bt: if self.island.as_ref().is_some_and(|sp| sp.zones.iter().flatten().chain(sp.free.iter().map(|f| &f.0)).any(|m| m == "bluetooth")) || self.mini_specs.iter().any(|m| m.modules.iter().any(|x| x == "bluetooth")) { bluetooth_now() } else { None },
        }
    }

    fn draw_island(&mut self, i: usize) {
        let vis_on = self.island_vis();
        // (Blur behind panels, not over a fullscreen app when Blur over fullscreen apps is off or Game mode is on)
        let blur_on = self.blur_here(i);
        // (Smooth sailing: the bar glides in first)
        let sail_bar = self.sail_k(0.0, 0.45);
        let _prof = prof::Span::new("draw_island");
        let Some(spec) = self.island.clone() else { return };
        let name = self.bars[i].name.clone();
        let hidden = spec.hidden.contains(&name);
        let falling = self.fall_hides(&name);
        // (one frame at a time: carrying an app drew the taskbar for every move of the mouse)
        if self.task_drag.is_some() && self.bars[i].configured && !hidden { let surf = self.bars[i].layer.wl_surface().clone(); if self.hold(&surf) { return; } }
        // (the taskbar's apps: arranging and the icon under the pointer move by themselves)
        let apps_moving = (self.task_step() | self.zoom_step()) && !hidden;
        let d = self.island_data(&name);
        let tray: Vec<Option<&tiny_skia::Pixmap>> = self.tray.iter().filter(|t| !t.passive).map(|t| t.icon.as_ref()).collect();
        let bar = &mut self.bars[i];
        let sw = self.outputs.info(&bar.output).and_then(|i| i.logical_size).map(|(w, _)| w as f64).unwrap_or(bar.wall.size.0 as f64);
        let sh = self.outputs.info(&bar.output).and_then(|i| i.logical_size).map(|(_, h)| h as f64).unwrap_or(bar.wall.size.1 as f64);
        // (how long it is along its edge: the island's ears each side, past its body; down a side,
        // as tall as what's on it or as its length says)
        let side = spec.side != 0;
        let want_w = if side { island::side_len(&mut self.painter, &spec, &d, &tray, sh) }
            else { spec.width(sw, island::content_width(&mut self.painter, &spec, &d, &tray)) + (2.0 * island::ear(&spec)).round() as u32 };

        // (auto-hide, "When it shows": away when it's only to come at the edge, or while a window is
        // where it sits; never while the pointer's on it (a moment's grace after) or a menu's open)
        let always = spec.show != "edge" && spec.show != "dodge";
        let grace = bar.left_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500));
        let menus = self.hub.as_ref().is_some_and(|h| h.p.closing.is_none()) || self.launcher.as_ref().is_some_and(|l| l.p.closing.is_none())
            || self.sysdrop.as_ref().is_some_and(|d| d.p.closing.is_none()) || self.sound.as_ref().is_some_and(|d| d.p.closing.is_none()) || self.notelist.as_ref().is_some_and(|d| d.p.closing.is_none());
        let at = spec.place(sw as f32, sh as f32, want_w as f32);
        let want_away = !hidden && !always && !bar.hovered && !bar.edge_hovered && !grace && !menus && !self.task_edit && match spec.show.as_str() {
            "edge" => true,
            _ => self.niri.overlaps(&name, at[0] as f64, at[1] as f64, at[2] as f64, at[3] as f64),
        };
        let edge_anchor = match spec.edge() { "left" => Anchor::LEFT, "right" => Anchor::RIGHT, "bottom" => Anchor::BOTTOM, _ => Anchor::TOP };
        let edge_t = self.edge_thickness(&self.bars[i].output, spec.edge());
        let bar = &mut self.bars[i];
        let speed = draw::anim_speed();
        // (auto-hide: a strip along the screen's edge, as wide as the bar, to touch: the bar floats a
        // little off the edge, so a pointer pushed against it wasn't on the bar)
        if always || hidden { if let Some(e) = bar.edge.take() { drop(e); } bar.edge_hovered = false; }
        else if bar.edge.is_none() {
            let surface = self.compositor.create_surface(&self.qh);
            let e = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Top, Some("monolith-native-bar-edge"), Some(&bar.output));
            e.set_anchor(edge_anchor);
            if side { e.set_size(edge_t, want_w.max(200)); } else { e.set_size(want_w.max(200), edge_t); }
            e.set_exclusive_zone(-1);
            e.set_keyboard_interactivity(KeyboardInteractivity::None);
            e.commit();
            bar.edge = Some(e);
        }
        if want_away != bar.tucked {
            bar.tucked = want_away;
            bar.slide.go(if want_away { 0.0 } else { 1.0 }, if speed > 0.0 { (if want_away { 0.2 } else { 0.3 }) / speed } else { 0.0 }, if want_away { draw::EXIT } else { draw::ENTER });
            bar.drawn.clear();
        }
        let away = bar.tucked && !bar.slide.moving();
        // (changing style: the background moving from the old shape to the new over a moment, what's
        // on the bar crossfading; the surface as big as both meanwhile)
        if side { bar.morph = None; }
        if let Some((from, fw, t0)) = bar.morph.clone() {
            let speed = draw::anim_speed();
            let t = if speed > 0.0 { t0.elapsed().as_secs_f32() / (0.38 / speed) } else { 1.0 };
            if t < 1.0 && !hidden && !away {
                let k = draw::curve(draw::OUT_CUBIC, t.clamp(0.0, 1.0));
                let (w0, h0, m0, w1, h1, m1) = (fw.max(1), from.height.max(1), from.margin, want_w.max(1), spec.height.max(1), spec.margin);
                let (uw, uh) = (w0.max(w1), (m0 + h0).max(m1 + h1));
                let mkey = format!("morph|{uw}|{uh}|{}", spec.bottom);
                if bar.applied != mkey {
                    let resized = !bar.configured || bar.size_set != Some((uw, uh, false, false));
                    bar.size_set = Some((uw, uh, false, false));
                    bar.applied = mkey;
                    bar.width = uw;
                    if resized { bar.configured = false; }
                    bar.layer.set_anchor(if spec.bottom { Anchor::BOTTOM } else { Anchor::TOP });
                    bar.layer.set_margin(0, 0, 0, 0);
                    bar.layer.set_exclusive_zone(if always { spec.reserve() } else { 0 });
                    bar.layer.set_size(uw, uh);
                    bar.layer.wl_surface().set_input_region(None);
                    bar.layer.commit();
                    if resized { return; }
                }
                if !bar.configured { return; }
                let sc = bar.scale;
                let (cw, ch) = (uw as i32 * sc, uh as i32 * sc);
                let levels = self.levels.clone();
                let Ok((buffer, canvas)) = self.pool.buffer_exact(cw, ch, cw * 4, wl_shm::Format::Argb8888) else { return };
                canvas.fill(0);
                let scf = sc as f32;
                // (each style's place in the surface, and the one in between)
                let place = |w: u32, h: u32, m: u32| -> (f32, f32, f32, f32) { let x = (uw - w) as f32 / 2.0; let y = if spec.bottom { (uh - m - h) as f32 } else { m as f32 }; (x * scf, y * scf, w as f32 * scf, h as f32 * scf) };
                let (a, b) = (place(w0, h0, m0), place(w1, h1, m1));
                let lerp = |x: f32, y: f32| x + (y - x) * k;
                let (ix, iy, iw, ih) = (lerp(a.0, b.0), lerp(a.1, b.1), lerp(a.2, b.2), lerp(a.3, b.3));
                let (f0, r0, e0, on0) = island::bg_look(&self.painter, &from, scf);
                let (f1, r1, e1, on1) = island::bg_look(&self.painter, &spec, scf);
                let (r, e) = (lerp(r0, r1), lerp(e0, e1));
                let on = lerp(on0 as u8 as f32, on1 as u8 as f32, );
                let mix = |c0: tiny_skia::Color, c1: tiny_skia::Color| tiny_skia::Color::from_rgba(lerp(c0.red(), c1.red()), lerp(c0.green(), c1.green()), lerp(c0.blue(), c1.blue()), lerp(c0.alpha(), c1.alpha()) * on).unwrap_or(c1);
                if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, cw as u32, ch as u32) {
                    let ey = if spec.bottom { 0.0 } else { e };
                    let c = mix(f0, f1);
                    draw::capped(r.max(0.0), || draw::Painter::pill(&mut pm, ix, iy - ey, iw, ih + e, iw.min(ih + e) / 2.0, c));
                }
                // (what's on each, faded across, kept in the middle of the moving background)
                for (sp, w, h, fade) in [(&from, w0, h0, 1.0 - k), (&spec, w1, h1, k)] {
                    if fade <= 0.01 { continue; }
                    let (pw, ph) = (w as i32 * sc, h as i32 * sc);
                    let mut layer = vec![0u8; (pw * ph * 4) as usize];
                    let _ = island::paint_with(&mut self.painter, &mut layer, pw as u32, ph as u32, scf, sp, &d, &tray, &levels, false);
                    let (ox, oy) = ((ix + (iw - pw as f32) / 2.0).round() as i32, (iy + (ih - ph as f32) / 2.0).round() as i32);
                    let fa = (fade * 256.0) as u32;
                    for row in 0..ph {
                        let ty = oy + row;
                        if ty < 0 || ty >= ch { continue; }
                        for col in 0..pw {
                            let tx = ox + col;
                            if tx < 0 || tx >= cw { continue; }
                            let si = ((row * pw + col) * 4) as usize;
                            let sa = layer[si + 3] as u32 * fa >> 8;
                            if sa == 0 { continue; }
                            let di = ((ty * cw + tx) * 4) as usize;
                            for c in 0..4 { canvas[di + c] = ((layer[si + c] as u32 * fa >> 8) + (canvas[di + c] as u32 * (255 - sa) / 255)).min(255) as u8; }
                        }
                    }
                }
                let bar = &mut self.bars[i];
                bar.hits.clear();
                let s = bar.layer.wl_surface();
                s.set_buffer_scale(sc);
                s.damage_buffer(0, 0, cw, ch);
                if !bar.frame_asked { bar.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
                bar.blur.update(&self.compositor, blur_on, canvas, cw, sc);
                if buffer.attach_to(s).is_ok() { bar.layer.commit(); }
                bar.drawn.clear();
                return;
            }
            bar.morph = None;
            bar.applied.clear();
            bar.frame_asked = false;
        }
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("island: away {away} want {want_away} hov {} edge {} k {:.2} conf {} applied {}", bar.hovered, bar.edge_hovered, bar.slide.now(), bar.configured, bar.applied); }
        // (its place: the edge, the gap, the room kept, its size; set again when one changed)
        let key = format!("island|{}|{}|{}|{want_w}|{hidden}|{always}|{away}|{}", spec.edge(), spec.height, spec.margin, bar.zone_min);
        if bar.applied != key {
            // (only a new size waits for the compositor's answer: a move alone gets none)
            // (an emptied record alone is no resize: a settings reload clears it, and waiting then for an
            // answer that never comes left the bar away for good)
            // (the edge it's on isn't its size: moved from the top to the bottom, no answer comes, and
            // waiting for one left the bar never drawn again, menus going to where it had been)
            let size_now = if side { (spec.height.max(1), want_w.max(1), true, hidden) } else { (want_w.max(1), spec.height.max(1), false, hidden) };
            let resized = !bar.configured || bar.size_set != Some(size_now);
            bar.size_set = Some(size_now);
            bar.applied = key.clone();
            bar.hidden = hidden;
            bar.width = want_w;
            if resized { bar.configured = false; }
            bar.drawn.clear();
            bar.layer.set_layer(Layer::Top);
            bar.layer.set_anchor(edge_anchor);
            // (fully away: moved up past the edge; the strip along the edge brings it back)
            let m = if away { -(spec.height as i32) - 4 } else if side { spec.side_gap() as i32 } else { spec.margin as i32 };
            match spec.edge() { "left" => bar.layer.set_margin(0, 0, 0, m), "right" => bar.layer.set_margin(0, m, 0, 0), "bottom" => bar.layer.set_margin(0, 0, m, 0), _ => bar.layer.set_margin(m, 0, 0, 0) }
            bar.away_set = away;
            // (a frame asked for while it went off screen never comes: ask again from here)
            bar.frame_asked = false;
            // (keeping no room, it's placed whatever else keeps some: a mini bar's strip at its edge
            // pushed it down the screen)
            bar.layer.set_exclusive_zone(if hidden || !always { -1 } else { spec.reserve().max(bar.zone_min) });
            bar.kept = if hidden || !always { None } else { Some((spec.edge(), spec.reserve().max(bar.zone_min))) };
            bar.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            bar.layer.set_size(size_now.0, size_now.1);
            if !hidden { bar.layer.wl_surface().set_input_region(None); }
            bar.layer.commit();
            if resized { return; }
        }
        if !bar.configured { return; }
        if hidden {
            if bar.drawn.is_empty() && hide_layer(&bar.layer, &self.compositor, &mut self.pool) {
                bar.blur.clear();
                bar.layer.commit();
                bar.drawn = key;
            }
            return;
        }
        // (on its way down to the taskbar's place: drawn there, on the journey's surface; clear here)
        let k_slide = if falling { 0.0 } else { bar.slide.now() * sail_bar };
        // (Liquid glass: the bar bends the wallpaper where it sits, centred on its edge)
        let _glass = if draw::look().liquid && !bar.away_set {
            finish::glass_ctx(&bar.name, wall::path_for(&bar.name), bar.wall.size, (at[0] as i32, at[1] as i32), bar.scale as f32)
        } else { finish::GlassCtx };
        // (the Christmas lights twinkle: drawn again with the clock)
        let twinkle = if finish::lights_on() && draw::animations_on() { (draw::clock_s() * 2.0) as u64 } else { 0 };
        let key = format!("{d:?}|{}|{}|{k_slide:.4}|{}|{}|{:?}|{twinkle}", self.model.tray_rev, self.palette_stamp.map(|t| format!("{t:?}")).unwrap_or_default(), bar.away_set, finish::glass_stamp(), shadow::look_in(&self.painter.colors));
        // (its visualiser: the levels it shows are part of the picture)
        let key = if vis_on { format!("{key}|{:?}", self.bar_levels.iter().map(|v| (v * 200.0) as u16).collect::<Vec<_>>()) } else { key };
        if bar.drawn == key && bar.click.0.is_none() { return; }
        let (w, h) = if side { (spec.height as i32 * bar.scale, bar.width as i32 * bar.scale) } else { (bar.width as i32 * bar.scale, spec.height as i32 * bar.scale) };
        let Ok((buffer, canvas)) = self.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let levels = self.bar_levels.clone();
        bar.hits = if side { island::paint_side(&mut self.painter, canvas, w as u32, h as u32, bar.scale as f32, &spec, &d, &tray, &levels) }
            else { island::paint(&mut self.painter, canvas, w as u32, h as u32, bar.scale as f32, &spec, &d, &tray, &levels) }.into_iter().map(|(a, z, h)| (a as f64, z as f64, h)).collect();
        bar.drawn_at = Instant::now();
        let s = bar.layer.wl_surface();
        s.set_buffer_scale(bar.scale);
        s.damage_buffer(0, 0, w, h);
        // (a module's highlight still fading: a frame after this one)
        let fading = island::hover_moving() | bar.click.paint(canvas, w, h, bar.scale);
        // (sliding: towards its edge and fading; fully away, nothing of it drawn)
        let sliding = bar.slide.moving();
        if bar.away_set || k_slide <= 0.001 { canvas.fill(0); bar.hits.clear(); }
        // (down a side: it fades where it stands)
        else if k_slide < 0.999 && side { let a = (k_slide * 256.0) as u32; for b in canvas.iter_mut() { *b = (*b as u32 * a >> 8) as u8; } }
        else if k_slide < 0.999 { slide_rows(canvas, w as usize, h as usize, ((1.0 - k_slide) * h as f32).round() as usize, spec.bottom, k_slide); }
        if (fading || sliding || apps_moving || d.wiggle.is_some()) && !bar.frame_asked { bar.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
        bar.blur.update(&self.compositor, blur_on && !bar.away_set && k_slide > 0.001, canvas, w, bar.scale);
        // (its shadow: an island or a full bar at the edge in its own shape (the ears are part of it,
        // so nothing lies grey in them); a floating bar all round; a frame or separate pills none)
        if let Some(sh) = &mut bar.shadow {
            let (lw, lh) = if side { (spec.height as f32, bar.width as f32) } else { (bar.width as f32, spec.height as f32) };
            let r = island::bar_round(lw.min(lh));
            let e = island::ear(&spec);
            let l = shadow::look_in(&self.painter.colors).filter(|_| !bar.away_set && !falling && spec.opacity > 0.15);
            match spec.style.as_str() {
                // (down a side: a panel off the edge, its shadow all round)
                _ if side => shadow::frame(sh, (0.0, 0.0, lw, lh), r, k_slide, l),
                // (grown out of the edge: the shadow of its real shape, its ears and round corners.
                // A plain box's shadow cut off along a line just above its bottom showed that line
                // beside the corners)
                "island" => shadow::frame_edge(sh, (0.0, 0.0, lw, lh), r, k_slide, l, shadow::Edge { e, bottom: spec.bottom }),
                "fill" => shadow::frame_edge(sh, (0.0, 0.0, lw, lh), island::fill_round(&spec), k_slide, l, shadow::Edge { e: 0.0, bottom: spec.bottom }),
                "solid" => shadow::frame(sh, (0.0, 0.0, lw, lh), r, k_slide, l),
                _ => shadow::frame(sh, (0.0, 0.0, 1.0, 1.0), 0.0, 0.0, None),
            }
        }
        let s = &s.clone();
        if buffer.attach_to(s).is_ok() { bar.layer.commit(); }
        bar.drawn = if fading { String::new() } else { key };
    }

    /// the dock: made on a screen that has it, away while a window is where it sits ("dodge")
    /// the dock's apps on a screen: the pinned ones, then the open ones that aren't (all of them, the
    /// ones on this workspace or on this screen: dock.runningScope), without those that are only
    /// on another screen's dock (dock.ownScreen), cut to dock.maxApps. With each, its place in the
    /// taskbar's own list (what a click, a hover and the arranging go by)
    fn dock_apps(&self, i: usize) -> Vec<(usize, desk::App)> {
        let spec = &self.dock_spec;
        let all = self.bottom().apps;
        let name = &self.bars[i].name;
        let low = |s: &str| s.to_lowercase();
        let wins = self.niri.window_apps();
        let ws_on: Vec<u64> = self.niri.workspaces.iter().filter(|w| w.output.as_deref() == Some(name.as_str())).map(|w| w.id).collect();
        let active = self.niri.workspaces.iter().find(|w| w.output.as_deref() == Some(name.as_str()) && w.active).map(|w| w.id);
        // (apps whose windows are all on another screen that has a dock: left to that one)
        let mut elsewhere: Vec<String> = Vec::new();
        if spec.own_screen {
            let docked: Vec<&str> = self.bars.iter().map(|b| b.name.as_str()).filter(|n| !spec.hidden.iter().any(|h| h == n)).collect();
            if docked.len() >= 2 && docked.contains(&name.as_str()) {
                let out_of = |ws: Option<u64>| ws.and_then(|id| self.niri.workspaces.iter().find(|w| w.id == id)).and_then(|w| w.output.clone());
                let here: Vec<String> = wins.iter().filter(|(ws, _)| out_of(*ws).as_deref() == Some(name.as_str())).map(|(_, a)| low(a)).collect();
                for (ws, a) in &wins {
                    let Some(o) = out_of(*ws) else { continue };
                    if o != *name && docked.contains(&o.as_str()) && !here.contains(&low(a)) && !elsewhere.contains(&low(a)) { elsewhere.push(low(a)); }
                }
            }
        }
        let n_pinned = self.pinned.len();
        let in_scope = |id: &str| match spec.scope.as_str() {
            "workspace" => wins.iter().any(|(ws, a)| low(a) == low(id) && *ws == active && active.is_some()),
            "screen" => wins.iter().any(|(ws, a)| low(a) == low(id) && ws.is_some_and(|w| ws_on.contains(&w))),
            _ => true,
        };
        let mut out: Vec<(usize, desk::App)> = all.into_iter().enumerate().filter(|(k, a)| {
            if elsewhere.contains(&low(&a.id)) { return false; }
            *k < n_pinned || (spec.running && in_scope(&a.id))
        }).collect();
        if spec.max_apps > 0 { out.truncate(spec.max_apps); }
        out
    }

    /// the dock: on a screen that has it; in its place or slid away past the edge as "When it
    /// shows" says (always, out of a window's way, on an empty workspace, or only when the edge is
    /// touched), coming back while the pointer's on the edge or on it
    fn draw_dock(&mut self, i: usize) {
        // (Blur behind panels, not over a fullscreen app when Blur over fullscreen apps is off or Game mode is on)
        let blur_on = self.blur_here(i);
        // (Smooth sailing: the dock comes up last)
        let sail_dock = self.sail_k(0.5, 1.0);
        let _prof = prof::Span::new("draw_dock");
        let spec = self.dock_spec.clone();
        let name = self.bars[i].name.clone();
        // (arranging: every pinned one, and room for + and ✓ too)
        let ed = dock::Edit { on: self.task_edit, pinned_n: self.pinned.len(), drag: self.task_drag.map(|(i, _, d)| (i, d)) };
        let listed: Vec<(usize, desk::App)> = if ed.on { self.bottom().apps.into_iter().enumerate().collect() } else { self.dock_apps(i) };
        let apps: Vec<desk::App> = listed.iter().map(|x| x.1.clone()).collect();
        // (Desktop mode: its apps are in the taskbar; it sinks into it as the bar goes there)
        let sunk = self.desk() && !self.fall.as_ref().is_some_and(|f| f.switched.is_none());
        let want = spec.enabled && !spec.hidden.contains(&name) && !apps.is_empty() && !sunk;
        if !want { self.bars[i].dock = None; return; }
        let cap = spec.size(apps.len() + if ed.on { 2 } else { 0 });
        // (on the bar's own edge it sits past the bar)
        let vert = spec.vert();
        let past_bar = match &self.island { Some(b) if !vert && !spec.exclusive && b.bottom != spec.top && !b.hidden.contains(&name) => b.height + b.margin, _ => 0 };
        let room = spec.margin + past_bar;
        // (the surface: the capsule and the room between it and the edge; across a side, turned)
        let size = if vert { (cap.1 + room, cap.0) } else { (cap.0, cap.1 + room) };
        let cross0 = if spec.edge == "left" || spec.edge == "top" { room as f64 } else { 0.0 };
        let layer_kind = if spec.on_top { Layer::Overlay } else { Layer::Top };
        let (sw, sh) = self.outputs.info(&self.bars[i].output).and_then(|i| i.logical_size).map(|(w, h)| (w as f64, h as f64)).unwrap_or((1920.0, 1080.0));
        let (cx, cy, cw_, ch_) = match spec.edge.as_str() {
            "top" => ((sw - cap.0 as f64) / 2.0, room as f64, cap.0 as f64, cap.1 as f64),
            "left" => (room as f64, (sh - cap.0 as f64) / 2.0, cap.1 as f64, cap.0 as f64),
            "right" => (sw - cap.1 as f64 - room as f64, (sh - cap.0 as f64) / 2.0, cap.1 as f64, cap.0 as f64),
            _ => ((sw - cap.0 as f64) / 2.0, sh - cap.1 as f64 - room as f64, cap.0 as f64, cap.1 as f64),
        };
        let covered = spec.show == "dodge" && self.niri.overlaps(&name, cx, cy, cw_, ch_);
        let _glass = {
            let b = &self.bars[i];
            // (its own glass, Dock → Glass, whatever the style)
            if spec.glass { finish::glass_ctx(&b.name, wall::path_for(&b.name), b.wall.size, (cx.round() as i32, cy.round() as i32), b.scale as f32) }
            else { let o = b.output.clone(); self.glass_for(&o, Some((cx.round() as i32, cy.round() as i32)), cw_ as f32) }
        };
        let empty_ws = self.niri.workspaces.iter().find(|w| w.output.as_deref() == Some(name.as_str()) && w.active).is_some_and(|w| !w.has_windows);
        let base = ed.on || spec.exclusive || match spec.show.as_str() { "always" => true, "empty" => empty_ws, "dodge" => !covered, _ => false };
        let anchor = match spec.edge.as_str() { "top" => Anchor::TOP, "left" => Anchor::LEFT, "right" => Anchor::RIGHT, _ => Anchor::BOTTOM };
        // (moved to another edge: made again there)
        if self.bars[i].dock.as_ref().is_some_and(|d| d.vert != vert || d.cross0 != cross0 || d.anchor != anchor) { self.bars[i].dock = None; }
        if self.bars[i].dock.is_none() {
            let surface = self.compositor.create_surface(&self.qh);
            let layer = self.make_layer(surface, layer_kind, "monolith-native-dock", &self.bars[i].output);
            layer.set_anchor(anchor);
            layer.set_exclusive_zone(if spec.exclusive { (if vert { size.0 } else { size.1 }) as i32 } else { -1 });
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(size.0, size.1);
            layer.commit();
            let dock_shadow = self.make_shadow(&layer);
            self.bars[i].dock = Some(DockSurf { shadow: dock_shadow, click: ClickPulse::default(), blur: BarBlur::new(self.blur.as_ref(), &layer, &self.qh), layer, pool: None, size, configured: false, hidden: false, hits: Vec::new(), drawn: String::new(), frame_asked: false,
                edge: None, hovering: false, edge_hover: false, left_at: None, grace: 0, show: draw::Tween::at(if base { 1.0 } else { 0.0 }), cap, vert, cross0, anchor });
            return;
        }
        let zooming = self.zoom_step();
        // (each one's size under the pointer, by its place in the taskbar's list)
        let zoom: Vec<f32> = listed.iter().map(|(k, _)| self.task_zoom.get(*k).copied().unwrap_or(1.0)).collect();
        let sc = self.bars[i].scale;
        let speed = draw::anim_speed();
        let out = self.bars[i].output.clone();
        let dock_edge_t = self.edge_thickness(&out, &spec.edge);
        let sinking = self.fall.as_ref().is_some_and(|f| f.down && f.t0.is_some());
        let Some(dk) = &mut self.bars[i].dock else { return };
        // the strip along the edge: there unless the dock always is
        let strip = !(spec.show == "always" || spec.exclusive);
        if !strip { dk.edge = None; dk.edge_hover = false; }
        else if dk.edge.is_none() {
            let surface = self.compositor.create_surface(&self.qh);
            let e = self.layer_shell.create_layer_surface(&self.qh, surface, layer_kind, Some("monolith-native-dock-edge"), Some(&out));
            if vert { e.set_anchor(anchor | Anchor::TOP | Anchor::BOTTOM); e.set_size(dock_edge_t, 0); }
            else { e.set_anchor(anchor | Anchor::LEFT | Anchor::RIGHT); e.set_size(0, dock_edge_t); }
            e.set_exclusive_zone(-1);
            e.set_keyboard_interactivity(KeyboardInteractivity::None);
            e.commit();
            dk.edge = Some(e);
        }
        let stay = dk.hovering || dk.edge_hover || dk.left_at.is_some_and(|t| t.elapsed() < Duration::from_millis(dk.grace.max(spec.hide_delay)));
        // (the bar falling to the taskbar's place: the dock sinks out of its way)
        let shown = (base || stay) && !sinking;
        // (in over half a second, out in a fifth, on the shell's curves)
        dk.show.go(if shown { 1.0 } else { 0.0 }, if speed > 0.0 { (if shown { 0.5 } else { 0.2 }) / speed } else { 0.0 }, if shown { draw::ENTER } else { draw::EXIT });
        let k = dk.show.now() * sail_dock;
        let sliding = dk.show.moving() || sail_dock < 1.0;
        let away = !shown && !sliding;
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("dock: base {base} covered {covered} hover {} edge {} shown {shown} k {k:.2} sliding {sliding} hidden {} configured {}", dk.hovering, dk.edge_hover, dk.hidden, dk.configured); }
        // (away, it stays where it is, clear, and lets every click through: taken off the screen and
        // put back, it didn't come back)
        if away != dk.hidden {
            dk.hidden = away;
            dk.drawn.clear();
            if away { if let Ok(r) = Region::new(&self.compositor) { dk.layer.wl_surface().set_input_region(Some(r.wl_region())); } }
            else { dk.layer.wl_surface().set_input_region(None); }
        }
        if size != dk.size {
            dk.size = size; dk.cap = cap;
            dk.layer.set_size(size.0, size.1);
            dk.drawn.clear();
            // (drawn once it's that size; or the size goes with this picture: size_with_picture)
            if !(dk.configured && size_with_picture()) { dk.configured = false; dk.layer.commit(); return; }
        }
        if !dk.configured { return; }
        let key = format!("{apps:?}|{spec:?}|{ed:?}|{zoom:?}|{k}|{away}|{:?}|{}|{}|{:?}|{}", self.task_hover, self.palette_stamp.map(|t| format!("{t:?}")).unwrap_or_default(), finish::glass_stamp(), shadow::look_in(&self.painter.colors), self.start_hover);
        if dk.drawn == key && dk.click.0.is_none() { return; }
        let (w, h) = (size.0 as i32 * sc, size.1 as i32 * sc);
        let (cw, ch) = if vert { (cap.1 as i32 * sc, cap.0 as i32 * sc) } else { (cap.0 as i32 * sc, cap.1 as i32 * sc) };
        if dk.pool.is_none() { dk.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut dk.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        // the capsule drawn by itself, then set where it is on its way (and as faint as it's far)
        let mut face = vec![0u8; (cw * ch * 4) as usize];
        // (the app under the pointer: its tile lit, as the shell's dock)
        let hover = if self.start_hover { Some(usize::MAX) } else { self.task_hover.and_then(|h| listed.iter().position(|(k, _)| *k == h)) };
        self.dock_mo.begin();
        let t = self.started.elapsed().as_secs_f32();
        let hits = dock::paint(&mut self.painter, &mut face, cw as u32, ch as u32, sc as f32, &spec, &apps, hover, ed, &zoom, &mut self.dock_mo, t);
        // (arranging, the icons wiggle the whole time; something easing: frames until it's there)
        let animating = ed.on || self.dock_mo.moving;
        dk.hits = if away { Vec::new() } else { hits }.into_iter().map(|(a, z, h)| (a as f64, z as f64, match h { desk::Hit::App(n) => desk::Hit::App(listed.get(n).map_or(n, |x| x.0)), o => o })).collect();
        canvas.fill(0);
        // (slid in from its edge, across: as far as the surface is deep, and a little more)
        let deep = if vert { w } else { h };
        let travel = ((deep as f32 + 8.0 * sc as f32) * (1.0 - k)).round() as i32;
        let start = (room as i32 * sc) - travel;
        let (x0, y0) = match spec.edge.as_str() { "top" => (0, start), "left" => (start, 0), "right" => (travel, 0), _ => (0, travel) };
        let fade = ((if shown { (k * 1.5).min(1.0) } else { k }) * 256.0) as u32;
        let (cx0, cx1) = (x0.max(0), (x0 + cw).min(w));
        if cx1 > cx0 {
            for row in 0..ch {
                let ty = y0 + row;
                if ty < 0 || ty >= h { continue; }
                let src = &face[((row * cw + (cx0 - x0)) * 4) as usize..((row * cw + (cx1 - x0)) * 4) as usize];
                let dst = &mut canvas[((ty * w + cx0) * 4) as usize..((ty * w + cx1) * 4) as usize];
                if fade >= 256 { dst.copy_from_slice(src); } else { for (o, v) in dst.iter_mut().zip(src) { *o = (*v as u32 * fade >> 8) as u8; } }
            }
        }
        let s = dk.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        let clicked = dk.click.paint(canvas, w, h, sc);
        if (clicked || zooming || sliding || animating) && !dk.frame_asked { dk.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
        dk.blur.update(&self.compositor, blur_on && !away, canvas, w, sc);
        // (its shadow, under the capsule where it is on its way, as faint as it is; not under a
        // dock that's all but see-through)
        if let Some(sh) = &mut dk.shadow {
            let (lx, ly, lw, lh) = (x0 as f32 / sc as f32, y0 as f32 / sc as f32, cw as f32 / sc as f32, ch as f32 / sc as f32);
            let r = if spec.radius >= 0.0 { (spec.radius as f32).min(lw.min(lh) / 2.0) } else { (lw.min(lh) / 2.0).min(22.0) };
            let l = shadow::look_in(&self.painter.colors).filter(|_| !away && spec.opacity > 0.15);
            shadow::frame(sh, (lx, ly, lw, lh), r, fade as f32 / 256.0, l);
        }
        let s = &s.clone();
        if buffer.attach_to(s).is_ok() { dk.layer.commit(); }
        dk.drawn = if sliding || animating { String::new() } else { key };
    }

    /// the pointer came onto the dock (or the strip that brings it back), or left it
    fn dock_hover(&mut self, i: usize, on_edge: bool, inside: bool) {
        // (off its strip along the edge: a moment to get onto the dock, whatever Hides after says;
        // at 0 the dock went the instant the pointer left the strip, before it could reach it)
        let delay = if on_edge && !inside { self.dock_spec.hide_delay.max(600) } else { self.dock_spec.hide_delay };
        let Some(dk) = &mut self.bars[i].dock else { return };
        if on_edge { dk.edge_hover = inside; } else { dk.hovering = inside; }
        if !inside {
            dk.left_at = Some(Instant::now());
            dk.grace = delay;
            // (looked at again once its moment is up)
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(delay + 30)), move |_, _, app: &mut App| { if i < app.bars.len() { app.draw_dock(i); } TimeoutAction::Drop });
        }
        self.draw_dock(i);
    }

    /// the room a mini bar along the bottom keeps from it: clear of the taskbar, or a bar there
    fn mini_bottom(&self) -> i32 {
        match &self.island {
            Some(s) if s.low() => desk::MARGIN + s.reserve() + 6,
            _ => desk::MARGIN,
        }
    }

    /// where each mini bar of a monitor sits (logical, on its screen), and whether it's level
    /// with the bar. As the shell's MiniBars: a corner, the middle of an edge, the middle of a
    /// side; several at one spot side by side (down a side: one under the other); on the bar's
    /// edge, beside the bar and level with it, else clear of it; clear of the dock where it's over it
    fn mini_homes(&self, i: usize) -> Vec<((i32, i32), bool)> {
        let b = &self.bars[i];
        let (sw, sh) = (b.wall.size.0 as i32, b.wall.size.1 as i32);
        let m = desk::MARGIN;
        let there = |x: &Mini| x.shown && !x.leaving && x.size.0 > 0;
        // (the bar along the top: its box, its distance from the edge, the room under it)
        let bar_box = self.island.as_ref().filter(|s| s.top() && !b.hidden).map(|s| ((sw - b.width as i32) / 2, b.width as i32, s.margin as i32, s.reserve()));
        // (a bar down a side: the mini bars on that side stand in from it)
        let side_room = |side: u8| self.island.as_ref().filter(|s| s.side == side && !b.hidden && !s.hidden.contains(&b.name)).map_or(0, |s| s.reserve() + 6 - m).max(0);
        let (room_l, room_r) = (side_room(1), side_room(2));
        let bottom_room = self.mini_bottom();
        // (the dock along the bottom, in the middle: one over it sits above it)
        let dock = b.dock.as_ref().filter(|_| !self.desk() && self.dock_spec.enabled && self.dock_spec.edge == "bottom")
            .map(|d| ((sw - d.size.0 as i32) / 2, d.size.0 as i32, (self.dock_spec.cell + 16.0) as i32 + self.dock_spec.margin as i32 + 8));
        (0..b.minis.len()).map(|k| {
            let me = &b.minis[k];
            let p = me.spec.place.as_str();
            let (w, h) = (me.size.0 as i32, me.size.1 as i32);
            let along = |x: &Mini| if x.vert() { x.size.1 as i32 } else { x.size.0 as i32 };
            let same = |x: &&Mini| x.spec.place == p && there(x);
            let before: i32 = b.minis[..k].iter().filter(same).map(|x| along(x) + 8).sum();
            let group: i32 = { let v: Vec<i32> = b.minis.iter().filter(same).map(along).collect(); v.iter().sum::<i32>() + (v.len() as i32 - 1).max(0) * 8 };
            if me.vert() {
                let x = if p == "left" { m + room_l } else { sw - w - m - room_r };
                return ((x, (sh - group) / 2 + before), false);
            }
            let x = if p.ends_with("left") { m + room_l + before } else if p.ends_with("right") { sw - w - m - room_r - before } else { (sw - group) / 2 + before };
            if p.starts_with("top") {
                match bar_box {
                    Some((bx, bw, margin, reserve)) => if x + w + 10 < bx || x > bx + bw + 10 { ((x, margin), true) } else { ((x, 10 + reserve + 6), false) },
                    None => ((x, desk::mini_top()), false),
                }
            } else {
                let room = match dock { Some((dx, dw, dr)) if x < dx + dw + 8 && x + w > dx - 8 => bottom_room.max(dr), _ => bottom_room };
                ((x, sh - room - h), false)
            }
        }).collect()
    }

    /// the mini bars of a monitor (bar.minis): each its modules, at its place
    fn draw_minis(&mut self, i: usize) {
        // (none set up, nothing of theirs left at the edges: nothing to do. It's asked for with
        // every one of the sound's levels, and read the settings and the modules' data each time)
        if self.bars.get(i).is_none_or(|b| b.minis.is_empty() && b.mini_zones.is_empty()) { return; }
        // (Blur behind panels, not over a fullscreen app when Blur over fullscreen apps is off or Game mode is on)
        let blur_on = self.blur_here(i);
        let sail_bar = self.sail_k(0.0, 0.45);
        let _prof = prof::Span::new("draw_minis");
        let ws_moving = self.ws_step();
        let ws: Vec<niri::Workspace> = self.niri.workspaces.iter().filter(|w| w.output.as_deref() == Some(self.bars[i].name.as_str())).cloned().collect();
        let looks: Vec<(f32, f32)> = ws.iter().map(|w| self.ws_look.get(&w.id).map_or(desk::ws_look(w), |l| (l.0.now(), l.1.now()))).collect();
        let (hms, d1, d2) = stats::clock_parts();
        let weather = self.status.weather.clone();
        let stamp = self.palette_stamp.map(|t| format!("{t:?}")).unwrap_or_default();
        let name = self.bars[i].name.clone();
        let (sw, sh) = (self.bars[i].wall.size.0 as i32, self.bars[i].wall.size.1 as i32);
        if sw == 0 || sh == 0 { return; }
        // what the modules show (the shell's module drawing, for mini bars other than the usual three)
        let isl_spec = { let mut sp = island::Spec::load(); sp.height = desk::H; sp };
        let data = self.island_data(&name);
        let playing_title = self.media.title.clone();
        let turn = if self.media.playing { (self.started.elapsed().as_secs_f32() * 40.0) % 360.0 } else { 0.0 };
        let levels = self.levels.clone();
        let speed = draw::anim_speed();
        let editing = self.mini_edit.as_ref().is_some_and(|e| e.bar == i);

        // ── each one's size, for what's on it now (nothing to show, a song gone: away) ──
        {
            let tray: Vec<Option<&tiny_skia::Pixmap>> = self.tray.iter().filter(|t| !t.passive).map(|t| t.icon.as_ref()).collect();
            let bar = &mut self.bars[i];
            for m in bar.minis.iter_mut() {
                let mods = m.spec.modules.clone();
                let kind = if m.vert() { MiniKind::Any } else { mini_kind(&mods, &isl_spec) };
                let base: (u32, u32) = if m.vert() { island::mini_size_v(&mut self.painter, &isl_spec, &mods, &data, &tray) } else {
                    (match kind {
                        MiniKind::Workspaces => desk::ws_width(ws.len()),
                        MiniKind::Clock => desk::clock_layout(&mut self.painter, None, 1.0, hms, (&d1, &d2), if mods.iter().any(|x| x == "weather") { weather.as_ref() } else { None }),
                        MiniKind::Media => if playing_title.is_empty() { 0 } else { desk::media_layout(&mut self.painter, None, 1.0, &playing_title, None, 0.0, &[]) },
                        MiniKind::Any => island::mini_width(&mut self.painter, &isl_spec, &mods, &data, &tray),
                    }, desk::H)
                };
                if base.0 == 0 || base.1 == 0 {
                    if m.shown && m.configured && hide_layer(&m.layer, &self.compositor, &mut self.pool) {
                        m.blur.clear();
                        m.shown = false;
                        m.layer.commit();
                        m.drawn.clear();
                        m.hits.clear();
                    }
                    if !m.configured { m.shown = false; }
                    continue;
                }
                if !m.shown { m.shown = true; m.layer.wl_surface().set_input_region(None); m.drawn.clear(); }
                // (its own size: everything on it bigger or smaller)
                let k = m.spec.scale;
                let surf = ((base.0 as f32 * k).round() as u32, (base.1 as f32 * k).round() as u32);
                if surf != m.size {
                    m.width = base.0;
                    m.size = surf;
                    m.layer.set_size(surf.0, surf.1);
                    m.drawn.clear();
                    if !(m.configured && size_with_picture()) { m.configured = false; m.layer.commit(); }
                }
            }
        }

        // ── where each sits; away off its edge while a window is over it or until it's touched ──
        let homes = self.mini_homes(i);
        let tucks: Vec<bool> = (0..self.bars[i].minis.len()).map(|k| {
            let m = &self.bars[i].minis[k];
            if m.leaving { return true; }
            if m.hovered || m.strip_held || editing || m.left_at.is_some_and(|t| t.elapsed() < Duration::from_millis(MINI_STAY)) { return false; }
            let (x, y) = homes[k].0;
            match m.spec.show.as_str() { "edge" => true, "dodge" => self.niri.overlaps(&name, x as f64, y as f64, m.size.0 as f64, m.size.1 as f64), _ => false }
        }).collect();
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("minis on {name} (w {sw}): at {:?} tucked {tucks:?}; {}", homes.iter().map(|h| h.0).collect::<Vec<_>>(), self.niri.debug_tiles()); }
        let mut more = false;
        // (the one carried under the pointer while they're moved: off the screen meanwhile)
        let carried = self.mini_edit.as_ref().filter(|e| e.bar == i).and_then(|e| e.drag.map(|d| d.0));
        {
            let bar = &mut self.bars[i];
            for (n, ((m, t), (home, level))) in bar.minis.iter_mut().zip(&tucks).zip(&homes).enumerate() {
                if !m.shown { continue; }
                m.level = *level;
                if carried == Some(n) {
                    m.home = *home;
                    if m.at.1 != -10000 { m.at = (m.at.0, -10000); m.layer.set_margin(-10000, 0, 0, m.at.0); m.layer.commit(); }
                    continue;
                }
                // (away: it slides off its edge first, then its surface moves so only a strip to
                // touch is left on the screen, and nothing of it shows; back: in place at once, sliding in)
                if m.tucked != *t {
                    m.tucked = *t;
                    m.slide.go(if *t { 0.0 } else { 1.0 }, if speed > 0.0 { (if *t { 0.2 } else { 0.3 }) / speed } else { 0.0 }, if *t { draw::EXIT } else { draw::ENTER });
                    m.drawn.clear();
                }
                let away = m.tucked && !m.slide.moving();
                if away != m.away_set { m.away_set = away; m.strip_at = away.then(Instant::now); m.frame_asked = false; m.drawn.clear(); }
                // (to another place, or beside a neighbour that grew: it glides there)
                if *home != m.home {
                    if m.placed && !away && speed > 0.0 && draw::animations_on() { m.glide = Some((Instant::now(), m.at)); }
                    m.home = *home;
                }
                let want = if away {
                    let (w, h) = (m.size.0 as i32, m.size.1 as i32);
                    match m.edge() { "top" => (home.0, 2 - h), "bottom" => (home.0, sh - 2), "left" => (2 - w, home.1), _ => (sw - 2, home.1) }
                } else {
                    match m.glide {
                        Some((t0, from)) => {
                            let k = (t0.elapsed().as_secs_f32() * speed.max(0.05) / 0.38).clamp(0.0, 1.0);
                            if k >= 1.0 { m.glide = None; *home } else {
                                // (a touch past its place and back, as the shell's pills went)
                                let e = draw::curve(draw::SPRINGY, k);
                                more = true;
                                ((from.0 as f32 + (home.0 - from.0) as f32 * e).round() as i32, (from.1 as f32 + (home.1 - from.1) as f32 * e).round() as i32)
                            }
                        }
                        None => *home,
                    }
                };
                if want != m.at || !m.placed {
                    m.at = want; m.placed = true;
                    m.layer.set_margin(want.1, 0, 0, want.0);
                    m.layer.commit();
                }
            }
        }

        // ── their pictures ──
        let tray: Vec<Option<&tiny_skia::Pixmap>> = self.tray.iter().filter(|t| !t.passive).map(|t| t.icon.as_ref()).collect();
        let media_art = self.media_art.as_ref().map(|a| &a.1);
        let bar = &mut self.bars[i];
        let sc = bar.scale;
        let mut mini_n = 0usize;
        for m in bar.minis.iter_mut() {
            if !m.shown || !m.configured { mini_n += 1; continue; }
            let mods = m.spec.modules.clone();
            let vert = m.vert();
            let kind = if vert { MiniKind::Any } else { mini_kind(&mods, &isl_spec) };
            let surf = m.size;
            let k = m.spec.scale;
            let key = match kind {
                MiniKind::Workspaces => format!("{ws:?}|{looks:?}|{stamp}"),
                MiniKind::Clock => format!("{hms:?}{d1}{d2}{weather:?}|{stamp}"),
                MiniKind::Media => format!("{playing_title}|{turn:.0}|{:?}|{}|{stamp}", levels, media_art.is_some()),
                MiniKind::Any => format!("{data:?}|{levels:?}|{stamp}"),
            };
            let k_slide = m.slide.now() * sail_bar;
            // (lit under the pointer: what it's over, by its own place; not while they're moved)
            let over = m.hover_at.filter(|_| m.hovered && !editing);
            m.hover_k.go(if over.is_some() { 1.0 } else { 0.0 }, draw::ms(220.0), draw::OUT_CUBIC);
            let lit = m.hover_k.now();
            // (whether the pointer's on it is part of what's drawn: the light's way out starts at the
            // very value it had, so without that nothing said to draw again and it stayed lit)
            let key = format!("{key}|{k_slide:.4}|{}|{surf:?}|{k}|{mods:?}|{editing}|{:?}|{}|{lit:.3}", m.away_set, m.hover_hit.filter(|_| over.is_some()), over.is_some());
            if m.drawn == key && m.click.0.is_none() { continue; }
            let mut data = data.clone();
            data.bar_id = 1000 + i * 64 + mini_n;
            data.hover = over.map(|(x, y)| ((if vert { y } else { x }) / k as f64) as f32);
            mini_n += 1;
            island::hover_begin();
            let (w, h) = (surf.0 as i32 * sc, surf.1 as i32 * sc);
            if m.pool.as_ref().is_none_or(|p| p.len() < (w * h * 4) as usize) { m.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
            let Some(pool) = &mut m.pool else { continue };
            let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            let ps = sc as f32 * k;
            let kk = k as f64;
            m.ys.clear();
            m.hits = if vert {
                let hits = island::paint_mini_v(&mut self.painter, canvas, w as u32, h as u32, ps, &isl_spec, &mods, &data, &tray, &levels);
                m.ys = hits.iter().map(|t| (t.2 as f64 * kk, t.3 as f64 * kk)).collect();
                hits.into_iter().map(|(a, z, _, _, hit)| (a as f64 * kk, z as f64 * kk, hit)).collect()
            } else { match kind {
                MiniKind::Media => { desk::media_layout(&mut self.painter, Some((canvas, w as u32, h as u32)), ps, &playing_title, media_art, turn, &levels); vec![(0.0, surf.0 as f64, desk::Hit::Media)] }
                MiniKind::Workspaces => desk::paint_workspaces(&mut self.painter, canvas, w as u32, h as u32, ps, &ws, &looks).into_iter().map(|(a, z, h)| (a as f64 * kk, z as f64 * kk, h)).collect(),
                MiniKind::Clock => { desk::clock_layout(&mut self.painter, Some((canvas, w as u32, h as u32)), ps, hms, (&d1, &d2), if mods.iter().any(|x| x == "weather") { weather.as_ref() } else { None }); vec![(0.0, surf.0 as f64, desk::Hit::Clock)] }
                MiniKind::Any => island::paint_mini(&mut self.painter, canvas, w as u32, h as u32, ps, &isl_spec, &mods, &data, &tray, &levels).into_iter().map(|(a, z, h)| (a as f64 * kk, z as f64 * kk, h)).collect(),
            } };
            // (one that's a single thing (the clock, the song, the workspaces' row): all of it lit a little)
            let whole = !vert && !matches!(kind, MiniKind::Any | MiniKind::Workspaces);
            if whole && lit > 0.003 {
                if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
                    let mut c = self.painter.colors.text; c.set_alpha(0.07 * lit);
                    let (pw, ph) = (w as f32, h as f32);
                    draw::Painter::pill(&mut pm, 4.0 * ps, 4.0 * ps, pw - 8.0 * ps, ph - 8.0 * ps, island::bar_round((ph / ps - 8.0).max(1.0)) * ps, c);
                }
            }
            let fading = if whole { m.hover_k.moving() } else { island::hover_fading() };
            // (kept: what's carried under the pointer while they're moved)
            match &mut m.pic { Some((px, pw, ph)) if *pw == w as u32 && *ph == h as u32 => px.copy_from_slice(canvas), _ => m.pic = Some((canvas.to_vec(), w as u32, h as u32)) }
            let s = m.layer.wl_surface();
            s.set_buffer_scale(sc);
            s.damage_buffer(0, 0, w, h);
            // (the workspaces' marks still gliding: drawn again next frame)
            let clicked = m.click.paint(canvas, w, h, sc);
            // (sliding: moved towards its edge and fading (one down a side: fading); fully away, nothing of it drawn)
            let sliding = m.slide.moving();
            if m.away_set || k_slide <= 0.001 { canvas.fill(0); m.hits.clear(); m.ys.clear(); }
            else if k_slide < 0.999 {
                if vert { let a = (k_slide * 256.0) as u32; for b in canvas.iter_mut() { *b = ((*b as u32 * a) >> 8) as u8; } }
                else { slide_rows(canvas, w as usize, h as usize, ((1.0 - k_slide) * h as f32).round() as usize, m.spec.place.starts_with("bottom"), k_slide); }
            }
            if (clicked || sliding || fading || (matches!(kind, MiniKind::Workspaces) && ws_moving)) && !m.frame_asked { m.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
            m.blur.update(&self.compositor, blur_on && !m.away_set && k_slide > 0.001, canvas, w, sc);
            if let Some(shd) = &mut m.shadow {
                let l = shadow::look_in(&self.painter.colors).filter(|_| !m.away_set).map(|mut l| { if !l.hard { l.dx = 0.0; l.dy = 0.0; } l });
                let (lw, lh) = (w as f32 / sc as f32, h as f32 / sc as f32);
                shadow::frame(shd, (0.0, 0.0, lw, lh), island::bar_round(lw.min(lh)), k_slide, l);
            }
            let s = &s.clone();
            if buffer.attach_to(s).is_ok() { m.layer.commit(); }
            // (the light still coming or going: drawn again with the next frame)
            m.drawn = if fading { String::new() } else { key };
        }
        // (one gliding to its place: the next step with the next frame)
        if more {
            if let Some(m) = self.bars[i].minis.iter_mut().find(|m| m.glide.is_some() && m.shown && m.configured && !m.frame_asked) {
                m.frame_asked = true;
                let s = m.layer.wl_surface();
                s.frame(&self.qh, FrameCallbackData(s.clone()));
                s.commit();
            }
        }
        // (taken out of bar.minis and slid away now: gone)
        self.bars[i].minis.retain(|m| !(m.leaving && (m.away_set || !m.shown)));
        self.mini_zones(i);
    }

    /// the pointer on a mini bar (or off it): what it's over is lit, drawn again when that's another thing
    fn mini_hover(&mut self, id: &wayland_client::backend::ObjectId, at: Option<(f64, f64)>, entered: bool) {
        let Some((i, n)) = self.bars.iter().enumerate().find_map(|(i, b)| b.minis.iter().position(|m| m.layer.wl_surface().id() == *id).map(|n| (i, n))) else { return };
        let m = &mut self.bars[i].minis[n];
        match at {
            Some((x, y)) => {
                // (one that's away leaves a strip at its edge to touch. Out, it sits clear of the
                // edge, so a pointer resting on the edge is off it: it goes away again, and its
                // strip arrives under that pointer. That isn't a touch: it comes out for a pointer
                // that comes onto the strip or moves on it, else it went in and out for ever)
                if entered && m.away_set && m.strip_at.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) { return; }
                // (away, only its strip touched: out once the pointer has rested there a moment)
                if m.away_set && !m.hovered {
                    let since = match m.strip_rest { Some((t, _)) => t, None => {
                        let idc = id.clone();
                        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(MINI_REST + 10)), move |_, _, app: &mut App| { app.mini_rested(&idc); TimeoutAction::Drop });
                        Instant::now()
                    } };
                    m.strip_rest = Some((since, (x, y)));
                    if since.elapsed() < Duration::from_millis(MINI_REST) { return; }
                }
                m.strip_rest = None;
                let hit = m.hits.iter().enumerate().position(|(k, (a, z, _))| x >= *a && x <= *z && m.ys.get(k).is_none_or(|(t, b)| y >= *t && y <= *b));
                let same = m.hovered && m.hover_hit == hit;
                m.hovered = true;
                m.left_at = None;
                m.hover_at = Some((x, y));
                m.hover_hit = hit;
                if !same { m.drawn.clear(); self.draw_minis(i); }
            }
            None => {
                m.strip_rest = None;
                if !m.hovered { return; }
                // (off it: where the pointer last was kept, so what was lit fades out in its place;
                // one that goes away when it's not touched stays its moment first: the pointer
                // crossing from the edge onto it is off both on the way)
                m.hovered = false;
                m.hover_hit = None;
                m.left_at = Some(Instant::now());
                m.drawn.clear();
                self.draw_minis(i);
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(MINI_STAY + 20)), move |_, _, app: &mut App| { if i < app.bars.len() { app.draw_minis(i); } TimeoutAction::Drop });
            }
        }
    }

    /// the pointer still on an away mini bar's strip after its moment there: it comes out
    fn mini_rested(&mut self, id: &wayland_client::backend::ObjectId) {
        let found = self.bars.iter().flat_map(|b| b.minis.iter()).find(|m| m.layer.wl_surface().id() == *id).and_then(|m| m.strip_rest);
        if let Some((t, at)) = found { if t.elapsed() >= Duration::from_millis(MINI_REST) { self.mini_hover(id, Some(at), false); } }
    }

    /// the pointer on the dock's strip along a screen edge, `along` that edge (None: gone from it):
    /// a mini bar that's away there has its own strip under the dock's (whichever was made last is
    /// on top), so it never felt the pointer and couldn't be brought out. It's out while the
    /// pointer is on the strip before it, and stays its moment after, as when the pointer leaves it
    fn mini_edge_touch(&mut self, i: usize, edge: &str, along: Option<f64>) {
        let (mut any, mut let_go) = (false, false);
        for m in self.bars[i].minis.iter_mut() {
            if !m.shown || m.leaving || m.edge() != edge || !matches!(m.spec.show.as_str(), "edge" | "dodge") { continue; }
            let (a, len) = if edge == "top" || edge == "bottom" { (m.home.0 as f64, m.size.0 as f64) } else { (m.home.1 as f64, m.size.1 as f64) };
            let on = along.is_some_and(|p| p >= a && p <= a + len);
            if on == m.strip_held { continue; }
            m.strip_held = on;
            if !on { m.left_at = Some(Instant::now()); let_go = true; }
            m.drawn.clear();
            any = true;
        }
        if !any { return; }
        self.draw_minis(i);
        if let_go { let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(MINI_STAY + 20)), move |_, _, app: &mut App| { if i < app.bars.len() { app.draw_minis(i); } TimeoutAction::Drop }); }
    }

    /// a press on a mini bar, on a part nothing's on: held 600 ms without letting go, they're moved
    fn mini_hold_begin(&mut self, id: &wayland_client::backend::ObjectId) {
        let at = Instant::now();
        self.mini_hold = Some((id.clone(), at));
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(600)), move |_, _, app: &mut App| {
            if let Some((id, t)) = app.mini_hold.clone().filter(|h| h.1 == at) {
                let _ = t;
                app.mini_hold = None;
                if let Some(i) = app.bars.iter().position(|b| b.minis.iter().any(|m| m.layer.wl_surface().id() == id)) { app.mini_edit_begin(i); }
            }
            TimeoutAction::Drop
        });
    }

    /// the mini bars of a screen moved from now on, until Done, Esc or a click beside them
    fn mini_edit_begin(&mut self, i: usize) {
        if self.mini_edit.is_some() || i >= self.bars.len() || self.lock.is_some() { return; }
        let out = self.bars[i].output.clone();
        let qh = self.qh.clone();
        let s = self.compositor.create_surface(&qh);
        let layer = self.layer_shell.create_layer_surface(&qh, s, Layer::Overlay, Some("monolith-native-mini-move"), Some(&out));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        self.mini_edit = Some(MiniEdit { bar: i, layer, pool: None, size: (0, 0), configured: false, drag: None, hover_done: false, opened: Instant::now(), closing: None, motion: Default::default(), lift: draw::Tween::at(1.0), frame_asked: false });
        self.close_hub(); self.close_settings();
        self.draw_minis(i);
    }

    /// done moving them: the dimmed screen and the spots fade away, then it's over
    fn mini_edit_end(&mut self) {
        let Some(e) = &mut self.mini_edit else { return };
        if e.configured && e.drag.is_none() && draw::anim_speed() > 0.0 {
            if e.closing.is_none() { e.closing = Some(Instant::now()); self.draw_mini_edit(); }
            return;
        }
        self.mini_edit_gone();
    }
    fn mini_edit_gone(&mut self) {
        let Some(e) = self.mini_edit.take() else { return };
        if e.bar < self.bars.len() { for m in &mut self.bars[e.bar].minis { m.drawn.clear(); } self.draw_minis(e.bar); }
    }

    /// the spot a mini bar let go at (x, y) goes to: the third of the screen it's in, each way
    /// (the very middle: it stays where it was)
    fn mini_spot(size: (u32, u32), x: f64, y: f64, was: &str) -> String {
        let c = if x < size.0 as f64 / 3.0 { "left" } else if x > size.0 as f64 * 2.0 / 3.0 { "right" } else { "mid" };
        let r = if y < size.1 as f64 / 3.0 { "top" } else if y > size.1 as f64 * 2.0 / 3.0 { "bottom" } else { "mid" };
        match (r, c) { ("mid", "mid") => was.to_string(), ("mid", c) => c.to_string(), (r, "mid") => r.to_string(), (r, c) => format!("{r}-{c}") }
    }

    /// the Done button's box on the move layer
    fn mini_done_box(&mut self, size: (u32, u32)) -> (f32, f32, f32, f32) {
        let w = self.painter.width_k("Done: drag a mini bar to move it", 14.0, 5) + 20.0 + 8.0 + 32.0;
        ((size.0 as f32 - w) / 2.0, (size.1 as f32 - 44.0) / 2.0, w, 44.0)
    }

    fn draw_mini_edit(&mut self) {
        let Some(e) = &mut self.mini_edit else { return };
        if !e.configured || e.size.0 == 0 || e.bar >= self.bars.len() { return; }
        // (coming in and going: all of it fades)
        let (t_in, t_out) = (draw::ms(180.0), draw::ms(140.0));
        let fade = match e.closing {
            Some(t) => if t_out <= 0.0 { 0.0 } else { 1.0 - (t.elapsed().as_secs_f32() / t_out).min(1.0) },
            None => if t_in <= 0.0 { 1.0 } else { draw::curve(draw::OUT_CUBIC, (e.opened.elapsed().as_secs_f32() / t_in).min(1.0)) },
        };
        if e.closing.is_some() && fade <= 0.0 { self.mini_edit_gone(); return; }
        let (i, size, drag, hover_done) = (e.bar, e.size, e.drag, e.hover_done);
        let sc = self.bars[i].scale;
        let (w, h) = (size.0 as i32 * sc, size.1 as i32 * sc);
        let s = sc as f32;
        let done = self.mini_done_box(size);
        // (the spots: where a mini bar sits at each, clear of the bar)
        let m = desk::MARGIN as f32;
        let bar_top = self.island.as_ref().filter(|x| x.top() && !self.bars[i].hidden).map_or(m, |x| 10.0 + x.reserve() as f32 + 6.0);
        let bottom = self.mini_bottom() as f32;
        let hh = desk::H as f32;
        let spots: Vec<(&str, [f32; 4])> = MINI_PLACES.iter().map(|p| {
            let vert = *p == "left" || *p == "right";
            let (bw, bh) = if vert { (hh, 180.0) } else { (180.0, hh) };
            let x = if p.ends_with("left") { m } else if p.ends_with("right") { size.0 as f32 - bw - m } else { (size.0 as f32 - bw) / 2.0 };
            let y = if p.starts_with("top") { if *p == "top" { bar_top } else { m } } else if p.starts_with("bottom") { size.1 as f32 - bh - bottom } else { (size.1 as f32 - bh) / 2.0 };
            (*p, [x, y, bw, bh])
        }).collect();
        let hot = drag.map(|(k, _, at)| Self::mini_spot(size, at.0, at.1, self.bars[i].minis.get(k).map_or("", |m| m.spec.place.as_str())));
        let carried = drag.and_then(|(k, grab, at)| self.bars[i].minis.get(k).and_then(|m| m.pic.clone()).map(|p| (p, at.0 - grab.0, at.1 - grab.1)));
        let (accent, text, on_accent) = (self.painter.colors.accent, self.painter.colors.text, self.painter.colors.m("on_primary", (0, 0, 0), 1.0));
        // (the mini bars themselves, where they are now: each left bright with an outline in the
        // accent, the shell's way of saying these are what's picked up; the one carried apart)
        let held = drag.map(|d| d.0);
        let boxes: Vec<[f32; 4]> = self.bars[i].minis.iter().enumerate().filter(|(k, m)| held != Some(*k) && m.shown && !m.leaving && m.placed && m.at.1 > -5000 && m.size.0 > 0)
            .map(|(_, m)| [m.at.0 as f32, m.at.1 as f32, m.size.0 as f32, m.size.1 as f32]).collect();
        let gliding = self.bars[i].minis.iter().any(|m| m.glide.is_some() || m.slide.moving());
        let Some(e) = &mut self.mini_edit else { return };
        // (each spot lighting up as what's carried comes over it, and going out after; the Done
        // button under the pointer; the one picked up a little bigger)
        e.motion.begin();
        let lit: Vec<f32> = spots.iter().enumerate().map(|(n, (p, _))| e.motion.to(draw::mid("minispot", n), (hot.as_deref() == Some(*p)) as u8 as f32, 150.0, draw::OUT_CUBIC)).collect();
        let done_k = e.motion.to(draw::mid("minidone", 0), hover_done as u8 as f32, 150.0, draw::OUT_CUBIC);
        e.lift.go(if drag.is_some() { 1.05 } else { 1.0 }, draw::ms(160.0), draw::OUT_CUBIC);
        let lift = e.lift.now();
        let moving = e.motion.moving || e.lift.moving() || fade < 0.999 || e.closing.is_some() || gliding;
        if e.pool.is_none() { e.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut e.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        // (the screen dimmed: black at 35 %)
        for px in canvas.chunks_exact_mut(4) { px[0] = 0; px[1] = 0; px[2] = 0; px[3] = 89; }
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            let al = |c: tiny_skia::Color, a: f32| { let mut c = c; c.set_alpha(a); c };
            let mix = |a: tiny_skia::Color, b: tiny_skia::Color, k: f32| tiny_skia::Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha() + (b.alpha() - a.alpha()) * k).unwrap_or(b);
            for ((_, r), on) in spots.iter().zip(&lit) {
                // (its outline, then its inside over the dimmed screen)
                let rr = island::bar_round(r[2].min(r[3]));
                draw::Painter::pill(&mut pm, r[0] * s, r[1] * s, r[2] * s, r[3] * s, rr * s, mix(al(text, 0.25), accent, *on));
                let (ix, iy, iw, ih, ir) = ((r[0] + 2.0) * s, (r[1] + 2.0) * s, (r[2] - 4.0) * s, (r[3] - 4.0) * s, (rr - 2.0).max(0.0) * s);
                draw::Painter::clear_box(&mut pm, ix, iy, iw, ih, ir);
                draw::Painter::pill(&mut pm, ix, iy, iw, ih, ir, tiny_skia::Color::from_rgba(0.0, 0.0, 0.0, 0.35).unwrap());
                draw::Painter::pill(&mut pm, ix, iy, iw, ih, ir, mix(al(text, 0.08), al(accent, 0.3), *on));
            }
            for b in &boxes {
                let rr = island::bar_round(b[2].min(b[3]));
                draw::Painter::pill(&mut pm, (b[0] - 2.0) * s, (b[1] - 2.0) * s, (b[2] + 4.0) * s, (b[3] + 4.0) * s, (rr + 2.0) * s, accent);
                draw::Painter::clear_box(&mut pm, b[0] * s, b[1] * s, b[2] * s, b[3] * s, rr * s);
            }
            draw::Painter::pill(&mut pm, done.0 * s, done.1 * s, done.2 * s, done.3 * s, 22.0 * s, al(accent, 1.0 - 0.15 * done_k));
            cc::glyph_f(&mut self.painter, &mut pm, "check", done.0 + 16.0 + 10.0, done.1 + 22.0, 20.0, on_accent, s, false);
            self.painter.text_k(&mut pm, "Done: drag a mini bar to move it", (done.0 + 16.0 + 28.0) * s, (done.1 + 22.0) * s, 14.0 * s, on_accent, 5);
        }
        // (fading: everything on it by as much, before what's carried goes on)
        if fade < 0.999 { let a = (fade.clamp(0.0, 1.0) * 256.0) as u32; for b in canvas.iter_mut() { *b = ((*b as u32 * a) >> 8) as u8; } }
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            if let Some(((px, pw, ph), x, y)) = &carried {
                if let Some(pic) = tiny_skia::PixmapRef::from_bytes(px, *pw, *ph) {
                    // (lifted: a little bigger about its middle)
                    let (ox, oy) = ((x * s as f64).round() as f32, (y * s as f64).round() as f32);
                    let (cx, cy) = (ox + *pw as f32 / 2.0, oy + *ph as f32 / 2.0);
                    let tf = tiny_skia::Transform::from_translate(-cx, -cy).post_scale(lift, lift).post_translate(cx, cy).pre_translate(ox, oy);
                    let q = if (lift - 1.0).abs() < 0.001 { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
                    pm.draw_pixmap(0, 0, pic, &tiny_skia::PixmapPaint { quality: q, ..Default::default() }, tf, None);
                }
            }
        }
        let sf = e.layer.wl_surface();
        sf.set_buffer_scale(sc);
        sf.damage_buffer(0, 0, w, h);
        if moving && !e.frame_asked { e.frame_asked = true; sf.frame(&self.qh, FrameCallbackData(sf.clone())); }
        if buffer.attach_to(sf).is_ok() { e.layer.commit(); }
    }

    /// the pointer on the move layer: a mini bar picked up, carried, let go at a spot; Done or a
    /// click beside them ends it
    fn mini_edit_pointer(&mut self, e: &PointerEvent) {
        let Some(ed) = &self.mini_edit else { return };
        if ed.closing.is_some() { return; }
        let (i, size) = (ed.bar, ed.size);
        let (x, y) = e.position;
        let done = self.mini_done_box(size);
        let on_done = (x as f32) >= done.0 && (x as f32) <= done.0 + done.2 && (y as f32) >= done.1 && (y as f32) <= done.1 + done.3;
        match e.kind {
            PointerEventKind::Press { button: 0x110, .. } => {
                if on_done { self.mini_edit_end(); return; }
                let hit = self.bars.get(i).and_then(|b| b.minis.iter().position(|m| m.shown && !m.leaving && x >= m.at.0 as f64 && x <= (m.at.0 + m.size.0 as i32) as f64 && y >= m.at.1 as f64 && y <= (m.at.1 + m.size.1 as i32) as f64));
                match hit {
                    Some(k) => {
                        let m = &self.bars[i].minis[k];
                        let grab = (x - m.at.0 as f64, y - m.at.1 as f64);
                        if let Some(ed) = &mut self.mini_edit { ed.drag = Some((k, grab, (x, y))); }
                        // (picked up: the one on the screen goes, its picture's under the pointer)
                        self.draw_minis(i);
                    }
                    None => { self.mini_edit_end(); return; }
                }
            }
            PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                let Some(ed) = &mut self.mini_edit else { return };
                match &mut ed.drag {
                    Some(d) => d.2 = (x, y),
                    None => { if ed.hover_done == on_done { return; } ed.hover_done = on_done; }
                }
            }
            PointerEventKind::Release { button: 0x110, .. } => {
                let Some((k, grab, at)) = self.mini_edit.as_mut().and_then(|ed| ed.drag.take()) else { return };
                // (let go: it's on the screen again where it was dropped, and glides to its spot from there)
                if let Some(m) = self.bars[i].minis.get_mut(k) {
                    let drop = ((at.0 - grab.0).round() as i32, (at.1 - grab.1).round() as i32);
                    m.at = drop; m.placed = true;
                    m.layer.set_margin(drop.1, 0, 0, drop.0);
                    m.layer.commit();
                    if draw::animations_on() && draw::anim_speed() > 0.0 { m.glide = Some((Instant::now(), drop)); }
                }
                // (which of bar.minis it is: the ones with nothing on them and the ones leaving aren't in the list as they are here)
                let specs = self.mini_specs.clone();
                if let Some(m) = self.bars[i].minis.get(k) {
                    let to = Self::mini_spot(size, at.0, at.1, &m.spec.place);
                    if to != m.spec.place {
                        // (the ones still here are in bar.minis' own order, the ones leaving after them)
                        if k < specs.len() && !m.leaving {
                            let mut l = settings::get("bar.minis").as_array().cloned().unwrap_or_default();
                            if k < l.len() { l[k]["place"] = to.into(); settings::write("bar.minis", serde_json::Value::Array(l)); }
                        }
                        self.rebuild_minis();
                    }
                }
                self.draw_minis(i);
            }
            _ => return,
        }
        self.draw_mini_edit();
    }

    /// windows keeping clear of the mini bars that want it (and stay out): a strip along that
    /// edge, as thick as the thickest there; made anew when that changes
    fn mini_zones(&mut self, i: usize) {
        let mut want: Vec<(&'static str, i32)> = Vec::new();
        for m in &self.bars[i].minis {
            // (level with the bar: its room is the bar's; one that goes away gets out of the way itself)
            if !m.shown || m.leaving || m.level || !m.spec.clear || m.spec.show != "always" || !m.configured { continue; }
            let e = m.edge();
            // (as far as it reaches from its edge: one over the dock sits higher)
            let (sw, sh) = (self.bars[i].wall.size.0 as i32, self.bars[i].wall.size.1 as i32);
            let z = 4 + match e { "top" => m.home.1 + m.size.1 as i32, "bottom" => sh - m.home.1, "left" => m.home.0 + m.size.0 as i32, _ => sw - m.home.0 };
            match want.iter_mut().find(|w| w.0 == e) { Some(w) => w.1 = w.1.max(z), None => want.push((e, z)) }
        }
        // (on the bar's own edge, where the bar keeps room: the bar keeps theirs too)
        let own = self.island.as_ref().filter(|s| s.show != "edge" && s.show != "dodge" && !s.hidden.contains(&self.bars[i].name)).map(|s| s.edge());
        let mine = want.iter().position(|w| Some(w.0) == own).map(|k| want.remove(k).1).unwrap_or(0);
        if mine != self.bars[i].zone_min { self.bars[i].zone_min = mine; self.bars[i].applied.clear(); }
        want.sort();
        let have: Vec<(&'static str, i32)> = self.bars[i].mini_zones.iter().map(|z| (z.0, z.1)).collect();
        if have == want { return; }
        let out = self.bars[i].output.clone();
        let qh = self.qh.clone();
        let made: Vec<(&'static str, i32, LayerSurface, bool)> = want.into_iter().map(|(e, z)| {
            let s = self.compositor.create_surface(&qh);
            let l = self.layer_shell.create_layer_surface(&qh, s, Layer::Bottom, Some("monolith-native-mini-reserve"), Some(&out));
            l.set_anchor(match e { "top" => Anchor::TOP | Anchor::LEFT | Anchor::RIGHT, "bottom" => Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT, "left" => Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM, _ => Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM });
            if e == "left" || e == "right" { l.set_size(1, 0); } else { l.set_size(0, 1); }
            l.set_exclusive_zone(z);
            l.set_keyboard_interactivity(KeyboardInteractivity::None);
            l.commit();
            (e, z, l, false)
        }).collect();
        self.bars[i].mini_zones = made;
    }

    /// a mini bar's surface (bar.minis): put at its place once its size is known
    fn make_mini(&self, qh: &QueueHandle<Self>, output: &wl_output::WlOutput, spec: MiniSpec) -> Mini {
        let ms = self.compositor.create_surface(qh);
        let ml = self.make_layer(ms, Layer::Top, "monolith-native-mini", output);
        // (held by its corner, at its place on the screen: it can go anywhere from there, gliding)
        ml.set_anchor(Anchor::TOP | Anchor::LEFT);
        ml.set_size(40, desk::H);
        ml.set_exclusive_zone(-1);
        ml.set_margin(-200, 0, 0, 0);
        ml.set_keyboard_interactivity(KeyboardInteractivity::None);
        ml.commit();
        Mini { shadow: self.make_shadow(&ml), click: ClickPulse::default(), blur: BarBlur::new(self.blur.as_ref(), &ml, qh), layer: ml, width: 40, configured: false, drawn: String::new(), frame_asked: false, hits: Vec::new(), pool: None, dodge: spec.show == "dodge", tucked: false, hovered: false, shown: true,
            top: 0, slide: draw::Tween::at(1.0), away_set: false, leaving: false, size: (0, 0), at: (0, -200), home: (0, 0), glide: None, placed: false, level: false, ys: Vec::new(), pic: None, hover_at: None, hover_hit: None, hover_k: draw::Tween::at(0.0), left_at: None, strip_at: None, strip_held: false, strip_rest: None, spec }
    }

    /// bar.minis changed: each keeps its surface and takes its new settings (another place: it
    /// glides there), new ones slide in, the ones taken out slide away first. (One whose settings
    /// changed was taken away and made again: every step of its size slider, every module added,
    /// it left and came back)
    fn rebuild_minis(&mut self) {
        let specs = mini_specs();
        if specs == self.mini_specs { return; }
        self.mini_specs = specs.clone();
        let qh = self.qh.clone();
        let anim = draw::anim_speed() > 0.0;
        for i in 0..self.bars.len() {
            let out = self.bars[i].output.clone();
            let mut old: Vec<Mini> = std::mem::take(&mut self.bars[i].minis);
            let mut gone: Vec<Mini> = Vec::new();
            let mut k = 0;
            while k < old.len() { if old[k].leaving { gone.push(old.remove(k)); } else { k += 1; } }
            // (one taken out from among the others: that one goes, the rest stay as they are)
            if old.len() == specs.len() + 1 {
                let k = (0..specs.len()).find(|k| old[*k].spec != specs[*k]).unwrap_or(specs.len());
                gone.push(old.remove(k));
            }
            let mut made: Vec<Mini> = Vec::new();
            let mut old = old.into_iter();
            for sp in &specs {
                match old.next() {
                    Some(mut m) => {
                        if m.spec != *sp { m.dodge = sp.show == "dodge"; m.spec = sp.clone(); m.drawn.clear(); }
                        made.push(m);
                    }
                    None => {
                        let mut m = self.make_mini(&qh, &out, sp.clone());
                        if anim { m.slide = draw::Tween::at(0.0); m.tucked = true; }
                        made.push(m);
                    }
                }
            }
            gone.extend(old);
            for mut m in gone {
                if !anim || !m.configured || !m.shown { continue; }
                m.leaving = true;
                m.drawn.clear();
                made.push(m);
            }
            self.bars[i].minis = made;
        }
    }

    fn add_bar(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let info = self.outputs.info(&output);
        let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default();
        let scale = info.as_ref().map(|i| i.scale_factor).unwrap_or(1).max(1);
        // the taskbar: along the bottom, the room it takes kept from windows
        let hidden = self.hidden_screens.contains(&name);
        let surface = self.compositor.create_surface(qh);
        let layer = self.make_layer(surface, Layer::Top, "monolith-native-taskbar", &output);
        layer.set_anchor(Anchor::BOTTOM);
        layer.set_size(600, desk::H);
        layer.set_exclusive_zone(if hidden { 0 } else { desk::H as i32 + desk::DOCK_MARGIN });
        layer.set_margin(0, 0, desk::DOCK_MARGIN, 0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        // the mini bars (bar.minis), each at its place
        let specs = self.mini_specs.clone();
        let minis: Vec<Mini> = specs.into_iter().map(|sp| self.make_mini(qh, &output, sp)).collect();
        let ws = self.compositor.create_surface(qh);
        let wl = self.layer_shell.create_layer_surface(qh, ws, Layer::Background, Some("monolith-native-wallpaper"), Some(&output));
        wl.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        wl.set_exclusive_zone(-1);
        wl.set_keyboard_interactivity(KeyboardInteractivity::None);
        wl.commit();
        let wall = Wall { layer: wl, size: (0, 0), path: None, pool: None, shown: None, fx: None, turn: 0, live: None, live_pool: None, live_view: None, live_old: Vec::new(), still_wait: None };
        let bar_shadow = self.make_shadow(&layer);
        self.bars.push(Bar { mini_zones: Vec::new(), zone_min: 0, kept: None, shadow: bar_shadow, morph: None, size_set: None, click: ClickPulse::default(), blur: BarBlur::new(self.blur.as_ref(), &layer, qh), output, name, layer, width: 600, scale, configured: false, drawn: String::new(), hover_x: None, frame_asked: false, drawn_at: Instant::now(), fade: Default::default(), hits: Vec::new(), hidden, tucked: false, hovered: false, applied: String::new(), slide: draw::Tween::at(1.0), away_set: false, extra: 0, edge: None, edge_hovered: false, left_at: None, minis, wall, dock: None });
    }

    /// a monitor's wallpaper decoded (on a thread) when its picture isn't the one shown
    fn load_wall(&mut self, i: usize) {
        self.sync_live(i);
        let b = &mut self.bars[i];
        if b.wall.size.0 == 0 { return; }
        let Some(path) = wall::path_for(&b.name) else { return };
        if b.wall.path.as_ref() == Some(&path) { return; }
        b.wall.path = Some(path.clone());
        let (w, h) = (b.wall.size.0 * b.scale as u32, b.wall.size.1 * b.scale as u32);
        let (tx, name) = (self.wall_tx.clone(), b.name.clone());
        // (a change with a transition: the picture it starts from decoded again beside the new
        // one, as none is kept between changes)
        let video_turn = b.wall.live.as_ref().is_some_and(|l| l.gpu.is_some()) || b.wall.live_old.iter().any(|l| l.leave_out);
        let from = b.wall.shown.clone().filter(|o| *o != path && !video_turn && wall::transition(&settings::current()).is_some());
        std::thread::spawn(move || {
            let Some(px) = wall::render(&path, w, h) else { return };
            let old = from.and_then(|o| wall::render(&o, w, h));
            let _ = tx.send((name, path, w, h, px, old));
        });
    }

    /// the next frame of a wallpaper change (`end`: its last one now), then the pictures let go
    fn wall_step(&mut self, i: usize, end: bool) {
        let qh = self.qh.clone();
        let Some(b) = self.bars.get_mut(i) else { return };
        let Some(fx) = b.wall.fx.as_mut() else { return };
        let t = if end { 1.0 } else { (fx.start.elapsed().as_secs_f32() * 1000.0 / fx.ms.max(1.0)).min(1.0) };
        let (w, h) = (fx.w, fx.h);
        let s = b.wall.layer.wl_surface().clone();
        if let Ok((buffer, canvas)) = fx.pool.buffer_exact(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888) {
            let began = Instant::now();
            if t >= 1.0 { canvas.copy_from_slice(&fx.new); } else { wall::blend(fx.kind, t, &fx.old, &fx.new, canvas, w as usize, h as usize); }
            fx.frames += 1; fx.spent += began.elapsed();
            s.set_buffer_scale(b.scale);
            s.damage_buffer(0, 0, w as i32, h as i32);
            if t < 1.0 { s.frame(&qh, WallFrame(s.clone(), b.wall.turn)); }
            if buffer.attach_to(&s).is_ok() { b.wall.layer.commit(); }
        } else if t < 1.0 {
            // (no buffer free yet: the screen hasn't let the last one go. At its next frame)
            s.frame(&qh, WallFrame(s.clone(), b.wall.turn));
            b.wall.layer.commit();
        }
        if t >= 1.0 {
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("wall change {} {}x{}: {} frames in {:.0} ms, {:.2} ms each", fx.kind, w, h, fx.frames, fx.start.elapsed().as_secs_f32() * 1000.0, fx.spent.as_secs_f32() * 1000.0 / fx.frames.max(1) as f32); }
            b.wall.fx = None;
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0); }
        }
    }

    /// a monitor's video wallpaper started, changed or stopped, as its wallpaper is now
    fn sync_live(&mut self, i: usize) {
        // (the sound plays on one screen only: the first that has a live wallpaper)
        let first = self.bars.iter().position(|b| b.wall.size.0 > 0 && wall::live_for(&b.name).is_some());
        let v = settings::current();
        let Some(b) = self.bars.get_mut(i) else { return };
        let (w, h) = (b.wall.size.0 * b.scale.max(1) as u32, b.wall.size.1 * b.scale.max(1) as u32);
        let want = if w == 0 || h == 0 { None } else { wall::live_for(&b.name) };
        let cfg = match want.as_ref() { Some(p) => wall::LiveCfg::for_path(&v, first == Some(i), p), None => wall::LiveCfg::of(&v, false, false) };
        if b.wall.live.as_ref().map(|l| (&l.src, l.size, &l.cfg)) == want.as_ref().map(|p| (p, (w, h), &cfg)) { return; }
        // (only how it plays changed: the player told, nothing started again)
        if let (Some(l), Some(p)) = (b.wall.live.as_mut(), want.as_ref()) {
            if l.gpu.is_some() && &l.src == p && l.size == (w, h) { l.set_cfg(cfg); return; }
        }
        // (the one playing: kept under the new one until it's in, with a transition; replaced
        // by a still, it plays the transition out once the still is under it)
        let trans = wall::transition(&v);
        if let Some(old) = b.wall.live.take() {
            if old.gpu.is_some() && old.shown && trans.is_some() {
                old.let_go();
                let mut old = old;
                old.leave_out = want.is_none();
                let t = old.turn;
                b.wall.live_old.push(old);
                let who = b.name.clone();
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(6000)), move |_, _, app: &mut App| {
                    if let Some(b) = app.bars.iter_mut().find(|b| b.name == who) { b.wall.live_old.retain(|l| l.turn != t); }
                    TimeoutAction::Drop
                });
            }
        }
        b.wall.live_pool = None;
        let come_in = trans.filter(|_| !b.wall.live_old.is_empty() || b.wall.shown.is_some());
        let Some(src) = want else {
            // (no video any more: the screen's own size again for the still that comes)
            if let Some(vp) = b.wall.live_view.take() { vp.destroy(); }
            return;
        };
        self.live_turn = self.live_turn.wrapping_add(1);
        // (on the graphics card if it can: no pictures through here; else the older way)
        b.wall.live = wall::play_gpu(src.clone(), w, h, b.scale.max(1), self.live_turn, b.name.clone(), self.live_tx.clone(), cfg.clone(), come_in);
        if b.wall.live.is_some() {
            if let Some(vp) = b.wall.live_view.take() { vp.destroy(); }
            let (who, turn) = (b.name.clone(), self.live_turn);
            // (held still under what covers the screen, as "Pause under" says: looked at twice a second)
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(500)), move |_, _, app: &mut App| {
                let still = app.live_hold(&who);
                let Some(b) = app.bars.iter_mut().find(|b| b.name == who) else { return TimeoutAction::Drop };
                let Some(lv) = b.wall.live.as_mut().filter(|l| l.turn == turn && l.gpu.is_some()) else { return TimeoutAction::Drop };
                lv.hold(still);
                TimeoutAction::ToDuration(Duration::from_millis(500))
            });
        } else {
            b.wall.live = wall::play(src, w, h, self.live_turn, b.name.clone(), self.live_tx.clone(), cfg);
        }
        // (sound moves to another screen when the first one's changes)
        if first == Some(i) { for k in 0..self.bars.len() { if k != i && self.bars[k].wall.live.as_ref().is_some_and(|l| l.cfg.sound) { self.sync_live(k); } } }
    }

    /// a live wallpaper held still on this screen now (Settings → Wallpaper → Live wallpapers):
    /// on battery with that on; else what covers the screen, as "Pause under" says
    fn live_hold(&self, name: &str) -> bool {
        let v = settings::current();
        let w = &v["wallpaper"];
        if w["liveBattery"].as_bool() == Some(true) && wall::on_battery() { return true; }
        if w["livePause"].as_bool() == Some(false) { return false; }
        let Some(size) = self.bars.iter().find(|b| b.name == name).map(|b| b.wall.size) else { return false };
        match w["livePauseWhen"].as_str() {
            Some("windows") => self.niri.has_windows(name),
            Some("maximized") => self.niri.covers_most(name, size.0 as f64, size.1 as f64),
            _ => self.quick_fullscreen(name),
        }
    }

    /// a picture of a video wallpaper: onto the wallpaper. Its memory goes back to the player (which
    /// then reads the next one) once the screen has shown it, so nothing is decoded for a wallpaper
    /// that isn't seen (under a full screen app); at once with "Pause under fullscreen apps" off
    fn live_frame(&mut self, name: &str, turn: u32, px: Vec<u8>) {
        // (a hovered card's video in the picker)
        if name == PREVIEW {
            let Some(pk) = &mut self.picker else { return };
            let Some((idx, lv)) = pk.st.preview_play.as_ref().filter(|p| p.1.turn == turn) else { return };
            let (w, h) = lv.pic;
            let _ = lv.back.send(Vec::new());
            if px.len() == (w * h * 4) as usize { if let Some(pm) = tiny_skia::IntSize::from_wh(w, h).and_then(|sz| tiny_skia::Pixmap::from_vec(px, sz)) { pk.st.preview = Some((*idx, pm)); } }
            self.draw_picker();
            return;
        }
        // (a GPU player all in: what it took over from goes, its still goes under it)
        if px.len() == 1 {
            let Some(b) = self.bars.iter_mut().find(|b| b.name == name) else { return };
            let Some(lv) = b.wall.live.as_mut().filter(|l| l.turn == turn) else { return };
            lv.shown = true;
            b.wall.live_old.clear();
            if let Some((path, w, h, px)) = b.wall.still_wait.take() { self.show_wall(name, path, w, h, px, None); }
            return;
        }
        // (the graphics card player stopped: played the older way)
        if px.is_empty() {
            let Some(i) = self.bars.iter().position(|b| b.name == name) else { return };
            if self.bars[i].wall.live.as_ref().is_some_and(|l| l.turn == turn && l.gpu.is_some()) {
                self.bars[i].wall.live = None;
                self.bars[i].wall.live_old.clear();
                if let Some((path, w, h, px)) = self.bars[i].wall.still_wait.take() { self.show_wall(name, path, w, h, px, None); }
                self.sync_live(i);
            }
            return;
        }
        let qh = self.qh.clone();
        let wait = settings::current()["wallpaper"]["livePause"].as_bool() != Some(false);
        // (under a full screen app, "Pause under fullscreen apps" on (or what else it's set to
        // pause under, or on battery): this picture is held, so the player stops; looked at again
        // twice a second, and on it goes once the app is gone)
        let covered = self.live_hold(name);
        if std::env::var_os("MONOLITH_LIVE_DEBUG").is_some() { eprintln!("live {name}: covered {covered} size {:?} {}", self.bars.iter().find(|b| b.name == name).map(|b| b.wall.size), self.niri.debug_tiles()); }
        if covered {
            let Some(b) = self.bars.iter_mut().find(|b| b.name == name) else { return };
            let Some(lv) = b.wall.live.as_mut().filter(|l| l.turn == turn) else { return };
            lv.held = Some(px);
            if !lv.paused {
                lv.paused = true;
                let who = name.to_string();
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(500)), move |_, _, app: &mut App| {
                    let still = app.live_hold(&who);
                    let Some(b) = app.bars.iter_mut().find(|b| b.name == who) else { return TimeoutAction::Drop };
                    let Some(lv) = b.wall.live.as_mut().filter(|l| l.turn == turn && l.paused) else { return TimeoutAction::Drop };
                    if still { return TimeoutAction::ToDuration(Duration::from_millis(500)); }
                    lv.paused = false;
                    if let Some(px) = lv.held.take() { let _ = lv.back.send(px); }
                    TimeoutAction::Drop
                });
            }
            return;
        }
        let viewporter = self.viewporter.get().ok().cloned();
        let Some(b) = self.bars.iter_mut().find(|b| b.name == name) else { return };
        let (sw, sh) = (b.wall.size.0 * b.scale.max(1) as u32, b.wall.size.1 * b.scale.max(1) as u32);
        let Some(lv) = b.wall.live.as_mut().filter(|l| l.turn == turn) else { return };
        let (w, h) = lv.pic;
        // (its still coming in over the last wallpaper: after that)
        if b.wall.fx.is_some() || lv.size != (sw, sh) || px.len() != (w * h * 4) as usize { let _ = lv.back.send(px); return; }
        // (smaller than the screen: the compositor scales it up)
        let small = (w, h) != (sw, sh);
        if small && b.wall.live_view.is_none() { b.wall.live_view = viewporter.map(|v| v.get_viewport(b.wall.layer.wl_surface(), &qh, ())); }
        if small && b.wall.live_view.is_none() { let _ = lv.back.send(px); return; }
        if let Some(vp) = &b.wall.live_view { vp.set_destination(b.wall.size.0 as i32, b.wall.size.1 as i32); }
        if b.wall.live_pool.is_none() { b.wall.live_pool = SlotPool::new(px.len() * 3, &self.shm).ok(); }
        let Some(pool) = b.wall.live_pool.as_mut() else { let _ = lv.back.send(px); return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888) else { let _ = lv.back.send(px); return };
        canvas.copy_from_slice(&px);
        let s = b.wall.layer.wl_surface().clone();
        s.set_buffer_scale(if small { 1 } else { b.scale });
        s.damage_buffer(0, 0, w as i32, h as i32);
        if wait { s.frame(&qh, LiveFrame(s.clone(), turn)); }
        if buffer.attach_to(&s).is_ok() { b.wall.layer.commit(); }
        if wait { if let Some(old) = lv.held.replace(px) { let _ = lv.back.send(old); } } else { let _ = lv.back.send(px); }
    }

    /// the screen showed a video wallpaper's picture: the next one
    fn live_shown(&mut self, s: &wl_surface::WlSurface, turn: u32) {
        let Some(b) = self.bars.iter_mut().find(|b| b.wall.layer.wl_surface() == s) else { return };
        let Some(lv) = b.wall.live.as_mut().filter(|l| l.turn == turn && !l.paused) else { return };
        if let Some(px) = lv.held.take() { let _ = lv.back.send(px); }
    }

    fn wall_frame(&mut self, s: &wl_surface::WlSurface, turn: u32) {
        if let Some(i) = self.bars.iter().position(|b| b.wall.layer.wl_surface() == s && b.wall.turn == turn) { self.wall_step(i, false); }
    }

    fn show_wall(&mut self, name: &str, path: std::path::PathBuf, w: u32, h: u32, px: Vec<u8>, old: Option<Vec<u8>>) {
        // (a video's still while its player isn't all in yet: put under it once it is)
        if let Some(b) = self.bars.iter_mut().find(|b| b.name == name) {
            if b.wall.live.as_ref().is_some_and(|l| l.gpu.is_some() && !l.shown && l.src == path) {
                if b.wall.path.as_ref() == Some(&path) { b.wall.still_wait = Some((path, w, h, px)); }
                return;
            }
        }
        // (the change shown over a moment: Settings → Wallpaper → Transition)
        if let Some(old) = old.filter(|o| o.len() == px.len()) {
            let Some(i) = self.bars.iter().position(|b| b.name == name) else { return };
            let b = &mut self.bars[i];
            if b.wall.path.as_ref() != Some(&path) || w != b.wall.size.0 * b.scale as u32 { return; }
            if let (Some((kind, ms)), Ok(pool)) = (wall::transition(&settings::current()), SlotPool::new(px.len() * 2, &self.shm)) {
                if draw::look().liquid { drop(finish::glass_ctx(name, Some(path.clone()), b.wall.size, (0, 0), b.scale as f32)); }
                b.wall.shown = Some(path);
                b.wall.turn = b.wall.turn.wrapping_add(1);
                b.wall.fx = Some(WallFx { old, new: px, w, h, kind, ms, start: Instant::now(), pool, frames: 0, spent: Duration::ZERO });
                // (a wallpaper nothing shows, under a full screen app, gets no frames: ended by the clock then)
                let (who, turn) = (name.to_string(), b.wall.turn);
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(ms as u64 + 400)), move |_, _, app: &mut App| {
                    if let Some(i) = app.bars.iter().position(|b| b.name == who && b.wall.turn == turn) { app.wall_step(i, true); }
                    TimeoutAction::Drop
                });
                self.wall_step(i, false);
                return;
            }
        }
        let Some(b) = self.bars.iter_mut().find(|b| b.name == name) else { return };
        b.wall.fx = None;
        b.wall.turn = b.wall.turn.wrapping_add(1);
        // (only the newest wish: a slower decode of an older one doesn't win)
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("wall decoded {w}x{h}, surface {:?} scale {}", b.wall.size, b.scale); }
        if b.wall.path.as_ref() != Some(&path) || w != b.wall.size.0 * b.scale as u32 { return; }
        b.wall.shown = Some(path.clone());
        // (Liquid glass: its copy of this wallpaper made now, before a menu wants it)
        if draw::look().liquid { drop(finish::glass_ctx(name, Some(path.clone()), b.wall.size, (0, 0), b.scale as f32)); }
        let mut pool = match SlotPool::new(px.len(), &self.shm) { Ok(p) => p, Err(_) => return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888) else { return };
        canvas.copy_from_slice(&px);
        drop(px);
        let s = b.wall.layer.wl_surface();
        s.set_buffer_scale(b.scale);
        s.damage_buffer(0, 0, w as i32, h as i32);
        if buffer.attach_to(s).is_ok() { b.wall.layer.commit(); }
        if std::env::var_os("MONOLITH_WALL_KEEP").is_some() { b.wall.pool = Some(pool); } else { drop(buffer); drop(pool); }
        // (a video replaced by this still: it plays the transition out over it now, then ends)
        if b.wall.live_old.iter().any(|l| l.leave_out) {
            let (kind, ms) = wall::transition(&settings::current()).unwrap_or(("fade", 400.0));
            for l in b.wall.live_old.iter_mut().filter(|l| l.leave_out) { l.leave_out = false; l.tell(&format!("out {kind} {ms:.0}")); }
            let (who, turn) = (name.to_string(), self.live_turn);
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(ms as u64 + 500)), move |_, _, app: &mut App| {
                if let Some(b) = app.bars.iter_mut().find(|b| b.name == who) { if app.live_turn == turn { b.wall.live_old.clear(); } }
                TimeoutAction::Drop
            });
        }
        // (the full-size picture was freed after decoding, but glibc keeps freed memory in the
        // decoding thread's pool: handed back)
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }

    /// the volume pop-up, on the monitor you're on, for a moment
    /// Desktop mode: the desktop shown (every window in view minimised), or those windows back
    fn show_desktop(&mut self) {
        if !prefs::desk_on(&prefs::load()) { return; }
        if hypr::here() { hyprdesk::show_desktop(); } else if mango::here() { mango::show_desktop(); } else if niri_here() { self.deskwin.show_desktop(); self.desk_due(); }
    }

    fn show_osd(&mut self, level: osd::Level) { self.flash_osd(level, None); }

    /// the OSD a moment: a level, or (the keyboard's layout switched) its name
    fn flash_osd(&mut self, level: osd::Level, layout: Option<String>) {
        if layout.is_none() { sounds::play("tick"); }
        let kind = if layout.is_some() { "layout" } else if level.brightness { "brightness" } else { "volume" };
        self.flash_osd_as(kind, level, layout, None);
    }

    /// the pop-up for `kind` (osd.show.<kind>): a level, or words (`layout`) with their `icon`
    fn flash_osd_as(&mut self, kind: &str, level: osd::Level, layout: Option<String>, icon: Option<&'static str>) {
        let was = self.osd_was.take().filter(|_| layout.is_none());
        if !osd::wanted(kind) { return; }
        let now = Instant::now();
        let until = now + Duration::from_millis(osd::SHOW_MS);
        let (size, upright) = (osd::size(), osd::vertical());
        // (its direction changed since it came up: a new one, the other shape)
        if self.osd.as_ref().is_some_and(|o| o.upright != upright) { self.osd = None; }
        if let Some(o) = &mut self.osd {
            // (the level it shows slides on from where it is now; another kind of level, or words
            // before: from that level's own last)
            if layout.is_some() || o.layout.is_some() || o.level.brightness != level.brightness { o.glide = osd::Glide::still(was.unwrap_or(level.volume)); }
            else if let Some(t) = o.glided { o.glide.step(o.level.volume, now.duration_since(t).as_secs_f32()); }
            if o.glided.is_some() { o.glided = Some(now); }
            o.level = level; o.layout = layout; o.icon = icon; o.until = until;
            self.draw_osd();
            return;
        }
        let Some(output) = self.focused_output() else { return };
        let qh = self.qh.clone();
        let scale = self.outputs.info(&output).map(|i| i.scale_factor).unwrap_or(1).max(1);
        let s = self.compositor.create_surface(&qh);
        // (clicks go through it)
        if let Ok(r) = Region::new(&self.compositor) { s.set_input_region(Some(r.wl_region())); }
        let layer = self.layer_shell.create_layer_surface(&qh, s, Layer::Overlay, Some("monolith-native-osd"), Some(&output));
        // (where the shell's sits: a share of the room left on the screen, over everything)
        let screen = self.bars.iter().find(|b| b.output == output).map(|b| b.wall.size).unwrap_or((1920, 1080));
        let (fx, fy) = osd::place();
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        layer.set_margin((fy * (screen.1 as f32 - size.1 as f32)).round() as i32, 0, 0, (fx * (screen.0 as f32 - size.0 as f32)).round() as i32);
        layer.set_size(size.0, size.1);
        let blur = self.blur.as_ref().filter(|_| self.bar_blur).map(|m| m.get_background_effect(layer.wl_surface(), &qh, ()));
        if let (Some(b), Ok(r)) = (&blur, Region::new(&self.compositor)) {
            for (x, y, w, h) in hub::blur_rects(size.0 as i32, size.1 as i32, 18) { r.add(x, y, w, h); }
            b.set_blur_region(Some(r.wl_region()));
        }
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        let pool = SlotPool::new((size.0 * size.1 * 4) as usize * (scale * scale) as usize * 2, &self.shm).expect("osd pool");
        self.osd = Some(Osd { output, layer, pool, scale, configured: false, level, shown: now, until, layout, blur, icon, size, upright, glide: osd::Glide::still(was.unwrap_or(level.volume)), glided: None });
    }

    fn draw_osd(&mut self) {
        let _prof = prof::Span::new("draw_osd");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.osd.as_ref().filter(|h| h.configured).map(|h| h.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let Some(o) = &mut self.osd else { return };
        if !o.configured { return; }
        let progress = ease_out(o.shown.elapsed().as_secs_f32() * 1000.0 / 120.0);
        let sc = o.scale;
        let (w, h) = (o.size.0 as i32 * sc, o.size.1 as i32 * sc);
        let Ok((buffer, canvas)) = o.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        // (the level slid on by the time since its last picture)
        let now = Instant::now();
        let sliding = o.layout.is_none() && o.glide.step(o.level.volume, o.glided.map_or(0.0, |t| now.duration_since(t).as_secs_f32()));
        o.glided = Some(now);
        if prof::on() { eprintln!("osd at {:.4} of {:.2} at {:.1}", o.glide.at, o.level.volume, prof::since_start_ms()); }
        osd::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, o.level, o.glide.at, o.layout.as_deref(), o.icon, o.upright);
        let s = o.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if progress < 1.0 || sliding { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(s).is_ok() { o.layer.commit(); }
    }

    /// where a drop-down opened by a key goes on this screen: at its module on the bar or on a
    /// mini bar (beside a bar down a side), else in the middle
    fn key_drop_x(&mut self, out: &wl_output::WlOutput, want: desk::Hit) -> f64 {
        let Some(i) = self.bars.iter().position(|b| &b.output == out) else { return 0.0 };
        let b = &self.bars[i];
        let on_bar = if b.hidden || b.tucked || !b.configured { None } else { b.hits.iter().find(|t| t.2 == want).map(|(a, z, _)| (a + z) / 2.0) };
        let side = self.island.as_ref().map_or(0, |s| s.side);
        match on_bar {
            Some(m) if side != 0 => {
                if let (Some(r), Some(edge)) = (self.bar_at(i), self.island.as_ref().map(|s| s.edge())) {
                    self.drop_from = Some((Instant::now(), [r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32], edge, r[1] as f64 + m));
                }
                0.0
            }
            Some(m) => self.bar_along(i, m),
            None => {
                let mini = b.minis.iter().find(|m| m.shown && !m.tucked && m.module_at(want).is_some()).map(|m| ([m.at.0, m.at.1, m.size.0 as i32, m.size.1 as i32], m.edge(), m.module_at(want).unwrap_or((0.0, 0.0))));
                match mini {
                    Some((r, e, c)) => { self.drop_from = Some((Instant::now(), r, e, c.1)); c.0 }
                    None => b.wall.size.0 as f64 / 2.0,
                }
            }
        }
    }

    /// a menu by the shell's page name (`monolith msg page …`, an edge hovered): its native place
    fn open_page(&mut self, out: &wl_output::WlOutput, p: &str) {
        let cc = |app: &mut App, t: usize| app.toggle_hub_tab(out, t);
        match p {
            "search" | "launcher" | "apps" => self.toggle_launcher(out, launcher::Kind::Apps),
            "clipboard" => self.toggle_launcher(out, launcher::Kind::Clipboard),
            "emoji" => self.toggle_launcher(out, launcher::Kind::Emoji),
            "keys" | "cheatsheet" => self.toggle_launcher(out, launcher::Kind::Keys),
            "windows" | "switcher" | "overview" => self.toggle_launcher(out, launcher::Kind::Windows),
            "power" | "session" => self.toggle_launcher(out, launcher::Kind::Power),
            "quick" | "system" | "dashboard" => self.toggle_hub(out),
            // (Mod+V: the Media menu on its Audio tab, the big sound page with the mixer and the
            // outputs. Not the small Sound menu that hangs from the bar's module (a click on that
            // still opens it), nor the control center, which is Mod+D's)
            "sound" | "volume" | "audio" => self.toggle_media_audio(out),
            "notifications" => { let x = self.key_drop_x(out, desk::Hit::Notes); self.toggle_notes(out, x) }
            // (Mod+V: notifications with the time, the weather, the month and the song, at the side)
            "sidebar" | "side" | "panel" => self.toggle_side(out),
            "gaming" => cc(self, 3), "calendar" | "clock" => cc(self, 4), "network" => cc(self, 5), "media" | "music" => cc(self, 6),
            "wellbeing" => cc(self, 7), "tools" | "notes" => cc(self, 8),
            "wallpaper" | "wallpapers" => self.toggle_picker(out),
            "capture" => self.capture_after_delay(false),
            "settings" => self.open_settings(out, ""),
            _ => match p.strip_prefix("settings ") { Some(sec) => self.open_settings(out, sec), None => notify_missing(p) },
        }
    }

    // ── Menus share one window with tabs (menutabs.rs) ──

    /// the menu with a tab that's open now (its page), and the screen it's on
    fn tab_now(&self) -> Option<(&'static str, wl_output::WlOutput)> {
        if let Some(h) = self.hub.as_ref().filter(|h| h.p.closing.is_none()) { return Some((hub_tab_page(h.tab), h.p.output.clone())); }
        let l = self.launcher.as_ref().filter(|l| l.p.closing.is_none())?;
        let page = match l.kind { launcher::Kind::Clipboard => "clipboard", launcher::Kind::Windows => "windows", launcher::Kind::Keys => "keys", launcher::Kind::Apps => "search", _ => "" };
        Some((page, l.p.output.clone()))
    }
    /// to another menu's tab: the control center's pages within it (gliding there), the rest in its place
    fn tab_go(&mut self, page: &str) {
        let Some((now, out)) = self.tab_now() else { return };
        if now == page { return; }
        let hub_tab = match page { "quick" => Some(0), "gaming" => Some(3), "calendar" => Some(4), "network" => Some(5), "media" => Some(6), "wellbeing" => Some(7), "tools" => Some(8), _ => None };
        match hub_tab {
            Some(t) if self.hub.as_ref().is_some_and(|h| h.p.closing.is_none()) => self.hub_tab(t),
            Some(_) if page == "quick" => self.toggle_hub(&out),
            _ => self.open_page(&out, page),
        }
    }
    /// Tab / Shift+Tab: the next or the one before
    fn tab_step(&mut self, d: i32) {
        let Some((now, _)) = self.tab_now() else { return };
        let n = menutabs::PAGES.len() as i32;
        let i = menutabs::PAGES.iter().position(|p| p.0 == now).map_or(0, |i| i as i32);
        let next = menutabs::PAGES[((i + d).rem_euclid(n)) as usize].0;
        self.tab_go(next);
    }

    // ── Open by hovering the edge (Settings → Menus & launcher; the shell's Island EdgeSensor) ──

    /// a menu opened by resting the pointer on its edge: noted, so leaving it closes it
    fn hover_open(&mut self, out: &wl_output::WlOutput, page: &str) {
        self.open_page(out, page);
        self.hover_menu = if self.hub.as_ref().is_some_and(|h| h.p.closing.is_none()) { Some("hub") }
            else if self.launcher.as_ref().is_some_and(|l| l.p.closing.is_none()) { Some("launcher") }
            else if self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { Some("settings") }
            else { None };
    }
    /// the surface of the menu the edge opened (gone, or another one now: None)
    fn hover_surface(&self) -> Option<wl_surface::WlSurface> {
        match self.hover_menu? {
            "hub" => self.hub.as_ref().filter(|h| h.p.closing.is_none()).map(|h| h.p.layer.wl_surface().clone()),
            "launcher" => self.launcher.as_ref().filter(|l| l.p.closing.is_none()).map(|l| l.p.layer.wl_surface().clone()),
            _ => self.settings_win.as_ref().filter(|w| w.p.closing.is_none()).map(|w| w.p.layer.wl_surface().clone()),
        }
    }
    /// the pointer left the menu the edge opened: it closes
    fn hover_close(&mut self) {
        match self.hover_menu.take() {
            Some("hub") => self.close_hub(),
            Some("launcher") => self.close_launcher(),
            Some(_) => self.close_settings(),
            None => {}
        }
    }

    /// each screen's sensors: a thin strip along the middle of each side (left, right, bottom; not
    /// the bar's own) that a menu is set to come out of, while that setting is on
    fn edge_sync(&mut self) {
        let v = prefs::load();
        let bar_edge = self.quick_bar_edge();
        let want: Vec<(String, String, String)> = if v["menus"]["edgeHover"].as_bool() == Some(true) {
            self.bars.iter().flat_map(|b| ["left", "right", "bottom"].into_iter().filter(|e| *e != bar_edge).filter_map(|e| {
                pages::MENUS.iter().find(|m| menu_where(&v, m.0).0 == e).map(|m| (b.name.clone(), e.to_string(), m.0.to_string()))
            }).collect::<Vec<_>>()).collect()
        } else { Vec::new() };
        let have: Vec<(String, String, String)> = self.edge_sensors.iter().map(|s| (s.name.clone(), s.edge.clone(), s.page.clone())).collect();
        if want == have { return; }
        self.edge_sensors.clear();
        for (name, edge, page) in want {
            let Some(b) = self.bars.iter().find(|b| b.name == name) else { continue };
            let len = ((if edge == "bottom" { b.wall.size.0 } else { b.wall.size.1 }) as f32 * 0.4).round().max(40.0) as u32;
            let s = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(&self.qh, s, Layer::Top, Some("monolith-native-edge-hover"), Some(&b.output));
            match edge.as_str() { "left" => layer.set_anchor(Anchor::LEFT), "right" => layer.set_anchor(Anchor::RIGHT), _ => layer.set_anchor(Anchor::BOTTOM) }
            if edge == "bottom" { layer.set_size(len, 3); } else { layer.set_size(3, len); }
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(layer.wl_surface(), &self.qh, ()));
            layer.commit();
            let Ok(pool) = SlotPool::new(64, &self.shm) else { continue };
            self.edge_sensors.push(EdgeSensor { name, edge, page, layer, viewport, pool });
        }
    }

    /// A layer surface that can have a shadow (a bar, the dock, a menu, a widget). On Hyprland the
    /// shadow is a layer surface of its own, made here first so it sits right under this one
    /// (shadow.rs: a subsurface reaching past its parent is squeezed there)
    fn make_layer(&self, surface: wl_surface::WlSurface, kind: Layer, ns: &str, output: &wl_output::WlOutput) -> shadow::Placed {
        let own = shadow::own_layers().then(|| {
            let s = self.compositor.create_surface(&self.qh);
            // (the bar's has its own name: Hyprland is told to leave the bar and it alone when they move)
            let l = self.layer_shell.create_layer_surface(&self.qh, s, kind, Some(match ns { "monolith-native-taskbar" => "monolith-native-taskbar-shadow", "monolith-native-mini" => "monolith-native-mini-shadow", _ => "monolith-native-shadow" }), Some(output));
            l.set_anchor(Anchor::TOP | Anchor::LEFT);
            l.set_size(1, 1);
            l.set_exclusive_zone(-1);
            l.set_keyboard_interactivity(KeyboardInteractivity::None);
            // (clicks go through it)
            if let Ok(r) = Region::new(&self.compositor) { l.wl_surface().set_input_region(Some(r.wl_region())); }
            let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(l.wl_surface(), &self.qh, ()));
            l.commit();
            shadow::Own::new(l, viewport)
        });
        let placed = shadow::Placed::new(self.layer_shell.create_layer_surface(&self.qh, surface, kind, Some(ns), Some(output)), own);
        if shadow::own_layers() {
            let mut links = self.shadow_links.borrow_mut();
            links.retain(|w| w.strong_count() > 0);
            links.push(std::rc::Rc::downgrade(&placed.link));
        }
        placed
    }

    /// a shadow under `parent` (a subsurface below it, clicks going through; drawn by shadow::frame),
    /// or the layer surface made for it with its parent
    fn make_shadow(&self, parent: &shadow::Placed) -> Option<shadow::Shadow> {
        if let Some(own) = &parent.link.borrow().own {
            let pool = SlotPool::new(64 * 1024, &self.shm).ok()?;
            return Some(shadow::Shadow { sub: None, surface: own.layer.wl_surface().clone(), viewport: None, pool, drawn: String::new(), at: (i32::MIN, 0), dest: (0, 0), own: Some(parent.link.clone()) });
        }
        let parent = parent.wl_surface();
        let sc = self.subcomp.as_ref()?;
        let surface = self.compositor.create_surface(&self.qh);
        let sub = sc.get_subsurface(&surface, parent, &self.qh, ());
        sub.place_below(parent);
        if let Ok(r) = Region::new(&self.compositor) { surface.set_input_region(Some(r.wl_region())); }
        let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(&surface, &self.qh, ()));
        let pool = SlotPool::new(64 * 1024, &self.shm).ok()?;
        Some(shadow::Shadow { sub: Some(sub), surface, viewport, pool, drawn: String::new(), at: (i32::MIN, 0), dest: (0, 0), own: None })
    }

    /// a panel and the cover under it (see Panel)
    #[allow(clippy::too_many_arguments)]
    fn make_panel(&mut self, output: &wl_output::WlOutput, ns: &str, layer: Layer, anchor: Anchor, size: (u32, u32), margin: (i32, i32), keys: KeyboardInteractivity) -> Panel {
        let qh = self.qh.clone();
        let scale = self.outputs.info(output).map(|i| i.scale_factor).unwrap_or(1).max(1);
        let cs = self.compositor.create_surface(&qh);
        let cover = self.layer_shell.create_layer_surface(&qh, cs, layer, Some("monolith-native-cover"), Some(output));
        cover.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        cover.set_exclusive_zone(-1);
        cover.set_keyboard_interactivity(KeyboardInteractivity::None);
        cover.commit();
        let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(cover.wl_surface(), &qh, ()));
        let ps = self.compositor.create_surface(&qh);
        let panel = self.make_layer(ps, layer, ns, output);
        // (the big menus on a screen too small for them: drawn as ever, shown smaller)
        let zoom = if matches!(ns, "monolith-native-hub" | "monolith-native-settings" | "monolith-native-launcher" | "monolith-native-appimages") {
            fit_of(self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0)))
        } else { 1.0 };
        if zoom < 1.0 {
            panel.zoom(zoom, self.viewporter.get().ok().map(|v| v.get_viewport(panel.wl_surface(), &qh, ())));
            self.zooms.retain(|z| z.0.is_alive());
            self.zooms.push((panel.wl_surface().clone(), zoom as f64));
        }
        panel.set_anchor(anchor);
        panel.set_size(size.0, size.1);
        panel.set_margin(margin.0, margin.1, 0, 0);
        panel.set_keyboard_interactivity(keys);
        let blur = self.blur.as_ref().filter(|_| self.bar_blur).map(|m| m.get_background_effect(panel.wl_surface(), &qh, ()));
        panel.commit();
        let pool = SlotPool::new((size.0 * size.1 * 4) as usize * (scale * scale) as usize + 64, &self.shm).expect("panel pool");
        // (its shadow: a subsurface under it, there from the start (drawn once it shows))
        let shadow = self.make_shadow(&panel);
        // (the tab row, for the menus that have a tab, while that setting is on)
        let tabs = (menutabs::on() && matches!(ns, "monolith-native-hub" | "monolith-native-launcher")).then(|| self.subcomp.as_ref().and_then(|sc| {
            let surface = self.compositor.create_surface(&qh);
            let sub = sc.get_subsurface(&surface, panel.wl_surface(), &qh, ());
            sub.place_above(panel.wl_surface());
            let pool = SlotPool::new(1200 * 40 * 4 * 4, &self.shm).ok()?;
            Some(TabRow { sub, surface, pool, hits: Vec::new(), hover: None, at: (i32::MIN, 0), drawn: String::new() })
        })).flatten();
        Panel { shadow, tabs, zoom, output: output.clone(), layer: panel, cover, viewport, blur, pool, scale, size, configured: false, opened: Instant::now(), fresh: 1, closing: None, morph: 0, still: None, anim: draw::menu_anim(), timing: draw::menu_timing(), blur_r: match ns { "monolith-native-hub" | "monolith-native-launcher" => 16, "monolith-native-settings" | "monolith-native-appimages" | "monolith-native-shotprev" => 22, _ => 24 }, blur_state: 2, fade: Default::default(), more: false, scan: Default::default(), scan_turn: 0, scan_build: false, touched: Instant::now(), scan_seen: Instant::now(), keys }
    }

    // ── the hub ──

    fn toggle_hub(&mut self, output: &wl_output::WlOutput) {
        // (one or the other: Settings goes when the hub comes)
        self.morph_begin("hub");
        self.close_settings();
        if let Some(h) = &self.hub {
            let same = &h.p.output == output && h.p.closing.is_none();
            self.close_hub();
            if same { return; }
            self.hub = None;
        }
        self.close_others("hub");
        // (the control center, in the middle of the screen)
        // (over the whole screen, not the room the taskbar leaves: where the shell puts it)
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0));
        let mut hub_at = (0, 0);
        let p = if screen.0 > 0 {
            let p = self.make_panel(output, "monolith-native-hub", Layer::Top, Anchor::TOP | Anchor::LEFT, (cc::W, cc::H), (0, 0), KeyboardInteractivity::OnDemand);
            p.layer.set_exclusive_zone(-1);
            let (top, left) = hub_place(screen, (cc::W, cc::H), 0);
            p.layer.set_margin(top, 0, 0, left);
            p.layer.commit();
            hub_at = (left, top);
            p
        } else { self.make_panel(output, "monolith-native-hub", Layer::Top, Anchor::empty(), (cc::W, cc::H), (0, 0), KeyboardInteractivity::OnDemand) };
        self.hub = Some(HubWin { reopen: false, ht: draw::Tween::at(0.0), ht_wait: None, place_next: None, at: hub_at, bx: None, dyn_want: draw::menu_dynamic() && draw::animations_on() && !self.by_key && p.zoom >= 1.0, dyn_from: None, dynm: None, motion: Default::default(), pressed: None, p, hits: Vec::new(), hover: None, drag: None, last_set: Instant::now() - Duration::from_secs(1), uptime: cc::uptime(),
            tab: 0, clips: Vec::new(), info: Vec::new(), disks: Vec::new(), pings: Vec::new(), ping_feed: Arc::new(AtomicBool::new(false)), hold: None, hint: None, month: 0,
            net: netpage::State::default(), net_data: self.net_last.clone(), net_feed: Arc::new(AtomicBool::new(false)), net_hits: std::cell::RefCell::new(Vec::new()), net_hover: None,
            mp_tab: 0, mp_player: mediapage::Player::default(), mp_sound: sound::Data::default(), mp_eq: mediapage::Eq::default(), mp_out_open: false, mp_feed: Arc::new(AtomicBool::new(false)),
            mp_hits: std::cell::RefCell::new(Vec::new()), mp_hover: None, mp_tone: None, mp_drag: None, mp_wave: None, wb_back: 0, wb_data: serde_json::Value::Null, wb_hits: Default::default(), wb_hover: None,
            tl: Default::default(), tl_notes: Vec::new(), tl_hover: None, tl_hits: Default::default() });
        self.hub_feed.store(false, Ordering::Relaxed);
        self.hub_feed = Arc::new(AtomicBool::new(true));
        hub::watch(self.hub_tx.clone(), self.hub_feed.clone());
    }

    fn close_hub(&mut self) {
        if let Some(h) = &mut self.hub {
            if h.p.closing.is_none() { h.p.closing = Some(Instant::now()); sounds::play("close"); h.hover = None; h.ping_feed.store(false, Ordering::Relaxed); h.net_feed.store(false, Ordering::Relaxed); h.mp_feed.store(false, Ordering::Relaxed); self.hub_feed.store(false, Ordering::Relaxed); self.draw_hub(); }
        }
    }

    /// Liquid glass: panes drawn while the returned value is held bend the wallpaper of `output`
    /// behind them, the canvas's top left being at `at` on it (logical) and `logical_w` across
    fn glass_for(&self, output: &wl_output::WlOutput, at: Option<(i32, i32)>, logical_w: f32) -> finish::GlassCtx { self.glass_for_h(output, at, logical_w, 0) }
    /// the same for a surface `logical_h` tall whose place may be kept from the bottom (y < 0: its
    /// bottom that far up from the screen's)
    fn glass_for_h(&self, output: &wl_output::WlOutput, at: Option<(i32, i32)>, _logical_w: f32, logical_h: u32) -> finish::GlassCtx {
        if !draw::look().liquid { return finish::GlassCtx; }
        let Some(mut at) = at else { return finish::GlassCtx };
        let Some(b) = self.bars.iter().find(|b| &b.output == output) else { return finish::GlassCtx };
        if at.1 < 0 { at.1 = b.wall.size.1 as i32 + at.1 - logical_h as i32; }
        finish::glass_ctx(&b.name, wall::path_for(&b.name), b.wall.size, at, b.scale as f32)
    }

    fn draw_hub(&mut self) {
        let _prof = prof::Span::new("draw_hub");
        if self.morph_has(self.hub.as_ref().map(|h| &h.p)) { return; }
        if self.hub.as_ref().is_some_and(|h| h.p.closing.is_none()) && self.carried(0) { return; }
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.hub.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let mline = self.lyric_now();
        let mbal = self.mp_balance();
        let _glass = match self.hub.as_ref() { Some(h) => self.glass_for(&h.p.output, Some(h.at), h.p.size.0 as f32), None => finish::GlassCtx };
        let Some(h) = &mut self.hub else { return };
        if !h.p.configured { return; }
        let closing = h.p.closing.is_some();
        // (Dynamic: out of its module of the bar, and back into the same one; on its spring, not the clock)
        if closing && h.dynm.is_none() && h.dyn_from.is_some() && draw::animations_on() { h.dyn_want = true; }
        let dynamic = h.dynm.is_some() || h.dyn_want;
        h.p.first_draw();
        let progress = if dynamic { match &mut h.dynm { Some(d) => d.step(closing), None => if closing { 0.9985 } else { 0.0005 } } } else { h.p.progress(hub::OPEN_MS, hub::CLOSE_MS) };
        if closing && progress <= 0.0 { h.p.gone(); self.hub = None; mediapage::forget(); self.media_feed_sync(self.media_shown); return; }
        if h.tab == 6 && !closing && !self.media_feed.load(Ordering::Relaxed) { self.media_feed_sync(self.media_shown); }
        let Some(h) = &mut self.hub else { return };
        if h.ht.goal() <= 0.0 { h.ht = draw::Tween::at(h.p.size.1 as f32); }
        // (what the threads read for Overview and Monitor, in)
        if let Ok(mut f) = cc::FRESH.lock() { if let Some(c) = f.0.take() { h.clips = c; } if let Some(d) = f.1.take() { h.disks = d; } }
        // (the box there: the surface down to it, in its place, sent with its first picture)
        if let Some(b) = h.bx.as_mut().filter(|_| !closing) {
            if !b.now().1 {
                let to = b.to;
                h.bx = None;
                let size = (to[2].round() as u32, to[3].round() as u32);
                h.place_next = Some((h.at.1 + to[1].round() as i32, h.at.0 + to[0].round() as i32));
                h.ht = draw::Tween::at(size.1 as f32);
                if size != h.p.size && !panel_size(&mut h.p, size) { return; }
            }
        }
        if closing && h.bx.is_some() { h.bx = None; }
        // (its height there: the surface down to it, moved as much as it shrank: nothing jumps)
        if h.bx.is_none() && !h.ht.moving() && h.p.size.1 != h.ht.goal().round() as u32 && !closing {
            let screen = self.bars.iter().find(|b| b.output == h.p.output).map(|b| b.wall.size).unwrap_or((0, 0));
            let (ww, want) = (h.p.size.0, h.ht.goal().round() as u32);
            hub_resize(h, ww, want, screen, false);
            if !h.p.configured { return; }
        }
        // (the box gliding to another page's (its box now, and the page's own height))
        let box_now: Option<([f32; 4], f32)> = h.bx.as_mut().map(|b| (b.now().0, b.to[3]));
        let gliding = h.ht.moving() || box_now.is_some();
        // (the Network and Media pages: a new height for what's on them, glided to after this frame)
        let mut refit: Option<u32> = None;
        let gh = (h.ht.now().round() as u32).clamp(1, h.p.size.1);
        let goy = (h.p.size.1 - gh) / 2;
        // (what moves on it said again by this frame's drawing: begun here for every page (only the
        // first three pages began it, so on the others it stayed set and they drew every frame))
        let was_moving = { let mut m = h.motion.borrow_mut(); let was = m.moving; m.begin(); if gliding { m.moving = true; } was };
        let sc = h.p.scale;
        let (w, hh) = (h.p.size.0 as i32 * sc, h.p.size.1 as i32 * sc);
        if h.p.pool.len() < (w * hh * 4) as usize { h.p.pool.resize((w * hh * 4) as usize * 2).ok(); }
        // (on its way out of the module the menu's own surface is clear: no blur behind it until it's there)
        let fade_a = if dynamic { if progress >= 1.0 { 1.0 } else { 0.0 } } else { h.p.alpha() };
        { let anim = if dynamic { draw::Anim::Fade } else { h.p.anim }; blur_follow(&mut h.p, &self.compositor, progress, fade_a, anim); }
        let scan_live = finish::scan_live();
        let _lines_at = finish::scan_clock();
        let keep = h.p.scan_begin(self.scan_call) && scan_live;
        let Ok((buffer, canvas)) = h.p.pool.buffer_exact(w, hh, w * 4, wl_shm::Format::Argb8888) else { return };
        let date = stats::long_date();
        let user = std::env::var("USER").unwrap_or_else(|_| lock::user());
        let layout = self.niri.layout();
        let extra = cc::Extra { weather: self.status.weather.as_ref(), clips: &h.clips, info: &h.info, stats: Some(&self.stats), disks: &h.disks, pings: &h.pings };
        let gv: serde_json::Value = (*crate::settings::current()).clone();
        let gaming = cc::Gaming { active: self.game.is_some(), overlay: gv["gaming"]["overlay"].as_bool() == Some(true), lean: gv["gaming"]["lean"].as_bool() != Some(false),
            hide_island: gv["gaming"]["hideIsland"].as_bool() == Some(true), armed: self.kill_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(4)), focused_app: self.niri.apps().1.unwrap_or_default() };
        // (a power button held a whole second: done)
        let level = h.hold.map(|(i, t)| (i, (t.elapsed().as_secs_f32() / 1.0).min(1.0)));
        if let Some((i, l)) = level { if l >= 1.0 { h.hold = None; self.power_action(i); return; } }
        if h.hint.is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(1600)) { h.hint = None; }
        let hint = h.hint.map(|(i, _)| i);
        let holding = h.hold.is_some();
        if h.tab == 5 {
            // (the page as tall as what's on it, centred again when that changes)
            let content = netpage::height(&mut self.painter, &h.net_data, &h.net, netpage::W as f32 - 23.0);
            let want = cc::net_height(content);
            // (fitted to what's on it once it's open (not part-way through opening): gliding there)
            if want != h.ht.goal().round() as u32 && progress >= 0.999 && !closing { refit = Some(want); }
            h.net_hits.borrow_mut().clear();
        }
        if h.tab == 6 {
            // (with a song or without: the page's size; the cover's colour worked out once a cover)
            let want = cc::media_height(!self.media.title.is_empty());
            // (fitted to what's on it once it's open (not part-way through opening): gliding there)
            if want != h.ht.goal().round() as u32 && progress >= 0.999 && !closing { refit = Some(want); }
            let art_key = self.media_art.as_ref().map(|a| a.0.clone()).unwrap_or_default();
            if h.mp_tone.as_ref().is_none_or(|t| t.0 != art_key) { h.mp_tone = Some((art_key, mediapage::tone(self.media_art.as_ref().map(|a| &a.1), self.painter.colors.accent))); }
            h.mp_hits.borrow_mut().clear();
        }
        let mpos = self.media.pos + if self.media.playing { self.media_at.elapsed().as_secs_f64() } else { 0.0 };
        // (a preset's wave through the equaliser's bands: where they are now, and more frames while it runs)
        let eq_shown = match h.mp_wave {
            Some((t0, from)) => {
                let (g, more) = mediapage::eq_wave(&from, &h.mp_eq.gains, t0.elapsed().as_secs_f32() * 1000.0 * draw::anim_speed().max(0.05));
                if more && h.tab == 6 { h.motion.borrow_mut().moving = true; } else { h.mp_wave = None; }
                g
            }
            None => h.mp_eq.gains,
        };
        let mv = (h.tab == 6).then(|| mediapage::View { media: &self.media, pos: mpos.min(if self.media.len > 0.0 { self.media.len } else { f64::MAX }), art: self.media_art.as_ref().map(|a| &a.1),
            tone: h.mp_tone.as_ref().map_or(self.painter.colors.accent, |t| t.1), player: &h.mp_player, sound: &h.mp_sound, eq: &h.mp_eq, eq_shown, tab: h.mp_tab, lyrics: &self.lyrics, line: mline,
            levels: &self.levels, balance: mbal, out_open: h.mp_out_open, hover: h.mp_hover.as_ref() });
        let view = cc::View { motion: &h.motion, pressed: h.pressed, tools: (h.tab == 8).then_some((&h.tl, self.timer, &h.tl_notes[..], h.tl_hover, &h.tl_hits)), well: (h.tab == 7).then_some((&h.wb_data, h.wb_back, &self.app_names[..], h.wb_hover, &h.wb_hits)), media: mv.map(|m| (m, &h.mp_hits)), net: (h.tab == 5).then_some((&h.net_data, &h.net, &h.net_hits, h.net_hover.as_ref())), month: h.month, hold: level, hint, data: &self.hub_data, dnd: self.dnd, hover: h.hover, drag: h.drag, brightness: self.brightness.unwrap_or(0.5), avatar: self.avatar.as_ref(), user: &user, date: &date, uptime: &h.uptime, layout: &layout, tab: h.tab, extra, gaming: &gaming, awake: self.awake, night: nightlight::NightLight::enabled(), recording: self.recording.as_ref().map(|(_, t)| t.elapsed().as_secs()) };
        let still_mode = draw::still_mode(&h.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        h.p.more = false;
        // (while something on it moves by itself it's drawn each frame: no fade laid over that)
        let lively = was_moving || h.motion.borrow().moving;
        let fading = !lively && still_mode == draw::Still::Paint && self.in_frame && match h.p.fade.frame(canvas, w as usize, draw::fade_ms()) { Some(more) => { h.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &h.p.still {
            if !dynamic { draw::still_apply(v, canvas, w as u32, hh as u32, progress, fade_a, h.p.anim, sc as f32); }
            // (Dynamic: the journey is on its own surface; this one clear meanwhile. Going, it
            // shows the menu until the journey's first frame is up)
            else if closing && !h.dynm.as_ref().is_some_and(|d| d.drawn) { canvas.copy_from_slice(v); }
            else { canvas.fill(0); }
        } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        h.motion.borrow_mut().instant = still_mode == draw::Still::Make;
        if let Some((bx, page_h)) = box_now {
            // (the box gliding: the page drawn as wide as the box is now (it lays out to that), as
            // tall as its own height (cut to the box's with its bottom edge, as the height's glide
            // does) or the box's when that's taller, then set where the box is in the surface)
            let (bw, bh) = (((bx[2] * sc as f32).round() as u32).max(1), ((bx[3] * sc as f32).round() as u32).max(1));
            let ph = bh.max((page_h * sc as f32).round() as u32);
            canvas.fill(0);
            if let Some(mut tmp) = tiny_skia::Pixmap::new(bw, ph) {
                let _ptr = draw::pointer_ctx(h.p.layer.wl_surface().id().protocol_id(), sc as f32, (bx[0], bx[1]));
                let hits = cc::paint(&mut self.painter, tmp.data_mut(), bw, ph, sc as f32, progress, &view);
                let row = (bw * 4) as usize;
                let edge = ((48 * sc) as u32).min(bh / 2) as usize;
                let src = tmp.data();
                // (which of the drawn rows each of the box's is: the top as drawn, the bottom edge its own)
                let pick = |y: usize| if y + edge >= bh as usize { ph as usize - (bh as usize - y) } else { y };
                let (ox, oy) = ((bx[0] * sc as f32).round().max(0.0) as usize, (bx[1] * sc as f32).round().max(0.0) as usize);
                let crow = (w * 4) as usize;
                let n = (bw as usize).min((w as usize).saturating_sub(ox));
                let _ = pick;
                // (the page down to where the box ends now, then the picture's own bottom edge laid
                // on its last rows: lay_bottom_edge)
                let strip = &src[(ph as usize - edge) * row..ph as usize * row];
                let mut last = src[(bh as usize - edge) * row..bh as usize * row].to_vec();
                lay_bottom_edge(&mut last, strip, row, sc as usize);
                for y in 0..(bh as usize) {
                    let dy = oy + y;
                    if dy >= hh as usize { break; }
                    let from = if y + edge >= bh as usize { let k = y + edge - bh as usize; &last[k * row..k * row + n * 4] } else { &src[y * row..y * row + n * 4] };
                    canvas[dy * crow + ox * 4..dy * crow + (ox + n) * 4].copy_from_slice(from);
                }
                let cut = (bx[3] - 4.0).max(0.0);
                h.hits = hits.into_iter().filter(|t| t.1 < cut).map(|t| (t.0 + bx[0], t.1 + bx[1], t.2, t.3, t.4)).collect();
            }
        } else {
        let _ptr = draw::pointer_ctx(h.p.layer.wl_surface().id().protocol_id(), sc as f32, (0.0, if gh < h.p.size.1 { goy as f32 } else { 0.0 }));
        if keep && still_mode == draw::Still::Paint && gh >= h.p.size.1 {
            // (left alone a moment, Cyberpunk's lines moving: kept, so they go on without all this)
            let mut kept = std::mem::take(&mut h.p.scan);
            let (painter, hits) = (&mut self.painter, &mut h.hits);
            kept.build(canvas, w as usize, |c| { *hits = cc::paint(painter, c, w as u32, hh as u32, sc as f32, progress, &view); });
            h.p.scan = kept;
        } else {
        h.hits = cc::paint(&mut self.painter, canvas, w as u32, hh as u32, sc as f32, progress, &view);
        if still_mode == draw::Still::Paint && gh >= h.p.size.1 { h.p.scan.still_same(canvas); }
        }
        }
        if box_now.is_none() && gh < h.p.size.1 {
            // (gliding to another page's height: drawn its full height (its finish kept, nothing
            // worked out again), then made that tall: its top as drawn, its own bottom edge (the
            // rounded corners, the outline) moved up to there, set in the surface's middle)
            let row = (w * 4) as usize;
            let (full, ghp, oy) = (hh as usize, (gh as i32 * sc) as usize, (goy as i32 * sc) as usize);
            let edge = ((48 * sc) as usize).min(ghp / 2);
            // (in place: the bottom edge kept aside, the top moved down to its place, the edge after it)
            let strip = canvas[(full - edge) * row..full * row].to_vec();
            canvas.copy_within(0..ghp * row, oy * row);
            lay_bottom_edge(&mut canvas[(oy + ghp - edge) * row..(oy + ghp) * row], &strip, row, sc as usize);
            canvas[..oy * row].fill(0);
            canvas[(oy + ghp) * row..].fill(0);
            let cut = (gh as f32 - 4.0).max(0.0);
            h.hits = std::mem::take(&mut h.hits).into_iter().filter(|t| t.1 < cut).map(|t| (t.0, t.1 + goy as f32, t.2, t.3, t.4)).collect();
        }

        h.motion.borrow_mut().instant = false;
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if h.p.fresh == 2 { h.p.fresh = 0; h.p.opened = Instant::now(); } if !dynamic { draw::still_apply(&v, canvas, w as u32, hh as u32, progress_now, fade_a, h.p.anim, sc as f32); } else if !closing { canvas.fill(0); } h.p.still = Some(v); h.p.fade.reset(); } else { h.p.still = None; if still_mode == draw::Still::Paint { h.p.more = h.p.fade.present(canvas, w as usize, !draw::no_fade() && (!h.motion.borrow().moving && h.tab != 0 && h.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150)), draw::fade_ms()); } }
        }
        if dynamic {
            if h.dynm.is_none() {
                // the journey's surface: the box round the module and the menu
                let screen = self.bars.iter().find(|b| b.output == h.p.output).map(|b| b.wall.size).unwrap_or((0, 0));
                let (top, left) = hub_place(screen, h.p.size, h.tab);
                let card = [left as f32, top as f32, h.p.size.0 as f32, h.p.size.1 as f32];
                // (where its module is now: the bar may have moved since it opened, another place,
                // style or size; where it came out of only when the module isn't there any more)
                let from = module_box(&self.bars, &h.p.output, h.tab, self.island.as_ref()).or(if closing { h.dyn_from } else { None });
                if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("dyn {} from {from:?} (opened from {:?})", if closing { "close" } else { "open" }, h.dyn_from); }
                match from.filter(|_| screen.0 > 0) {
                    Some(f) => {
                        let bb = dynmenu::bbox(f, card, screen.0 as f32, screen.1 as f32);
                        let surface = self.compositor.create_surface(&self.qh);
                        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Top, Some("monolith-native-dyn"), Some(&h.p.output));
                        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
                        layer.set_margin(bb[1], 0, 0, bb[0]);
                        layer.set_size(bb[2] as u32, bb[3] as u32);
                        layer.set_exclusive_zone(-1);
                        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                        // (it takes no clicks: they go to what's under it)
                        if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
                        layer.commit();
                        h.dyn_from = Some(f);
                        h.dynm = Some(dynmenu::Dyn::new(layer, bb, f, card, sc, closing, draw::dyn_fast()));
                    }
                    // (no module of the bar for this menu here: the usual way, from now)
                    None => { h.dyn_want = false; h.dyn_from = None; if closing { h.p.closing = Some(Instant::now()); } else { h.p.opened = Instant::now(); } }
                }
            }
            if let (Some(d), Some(v)) = (&mut h.dynm, &h.p.still) {
                if d.configured && progress < 1.0 {
                    let c = self.painter.colors.card().premultiply().to_color_u8();
                    d.draw(&self.shm, v, w as usize, hh as usize, [c.red(), c.green(), c.blue(), c.alpha()], 16.0);
                }
            }
        }
        morph_feed(&mut self.morph, h.p.morph, h.p.still.as_ref(), canvas, w as usize, hh as usize);
        // (the blur behind it: the panel's shape as drawn while it glides, all of it after)
        if let Some(b) = &h.p.blur {
            if gliding && progress >= 0.999 {
                if let Ok(region) = Region::new(&self.compositor) {
                    // (the box as drawn: gliding to another page's, that box; to another height, the middle)
                    let (bx0, by0, bw0, bh0) = match box_now { Some((b, _)) => (b[0].round() as i32, b[1].round() as i32, b[2].round() as i32, b[3].round() as i32), None => (0, goy as i32, h.p.size.0 as i32, gh as i32) };
                    let r = draw::corner_now(h.p.blur_r as f32, bw0 as f32, bh0 as f32).round() as i32;
                    for (x, y, ww, hh2) in hub::blur_rects(bw0, bh0, r) { region.add(bx0 + x, by0 + y, ww, hh2); }
                    b.set_blur_region(Some(region.wl_region()));
                    h.p.blur_state = 1;
                }
            } else if h.p.blur_state == 1 && progress >= 0.999 { let r = h.p.blur_r; set_blur(&mut h.p, &self.compositor, r); }
        }
        let s = h.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, hh);
        if h.motion.borrow().moving || (h.p.closing.is_none() && draw::jiggling()) { h.p.more = true; }
        if h.p.more || h.p.closing.is_some() || progress < 1.0 || holding { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        // (nothing on it moves but Cyberpunk's lines: their next frame, scan_frame)
        else if scan_live { s.frame(&self.qh, ScanFrame(s.clone(), h.p.scan_turn)); }
        // (a new size's place goes with its first picture: the two shown together)
        if let Some((top, left)) = h.place_next.take() { h.p.layer.set_margin(top, 0, 0, left); h.at = (left, top); }
        // (its shadow under the box as drawn: gliding to another page's height, that box)
        let shadow_box = match box_now { Some((b, _)) => Some((b[0], b[1], b[2], b[3])), None => (gh < h.p.size.1).then(|| (0.0, goy as f32, h.p.size.0 as f32, gh as f32)) };
        let s = &s.clone();
        // (Dynamic: there only once the journey's over, as its picture is)
        let beside = if dynamic { fade_a.clamp(0.0, 1.0) } else { h.p.beside_alpha() };
        h.p.shadow_frame(shadow_box, beside, &self.painter.colors);
        let tab_box = shadow_box.map_or((0.0, 0.0, h.p.size.0 as f32), |b| (b.0, b.1, b.2));
        let page_now = hub_tab_page(h.tab);
        h.p.tabs_frame(&mut self.painter, tab_box, page_now, beside);
        if buffer.attach_to(s).is_ok() { h.p.layer.commit(); }
        // (there: the menu's own surface has it now, the journey's goes)
        // (there: whole from now on, whatever its own clock says of an opening it didn't make)
        if dynamic && !closing && progress >= 1.0 { h.dynm = None; h.dyn_want = false; h.p.opened = Instant::now() - Duration::from_secs(120); }
        if let Some(want) = refit {
            let screen = self.bars.iter().find(|b| b.output == h.p.output).map(|b| b.wall.size).unwrap_or((0, 0));
            let ww = h.p.size.0;
            hub_resize(h, ww, want, screen, true);
            // (a size that goes with its next picture: that one, now)
            if h.p.configured && size_with_picture() { self.handle.insert_idle(|app: &mut App| app.draw_hub()); }
        }
    }

    /// lock, sleep, log out, restart, power off (the launcher's power list does them)
    fn power_action(&mut self, i: usize) {
        // (sleep, log out, restart and off: the goodbye first, the action as it ends)
        if (1..=4).contains(&i) { self.goodbye_start(["", "suspend", "logout", "reboot", "poweroff"][i]); return; }
        let name = ["Lock", "Suspend", "Log out", "Restart", "Shut down"][i.min(4)];
        self.close_hub();
        let lock = launcher::load(launcher::Kind::Power).iter().find(|e| e.name == name).is_some_and(launcher::launch);
        if lock { self.lock_now(); }
    }

    /// the goodbye: each screen pictured first (grim, all at once), then shown once they're in (or
    /// after 0.7 s without them, dimmed instead); it plays 1.7 s, fades to black in 0.45 s and the
    /// action runs; if nothing happened (or after sleep) it goes again
    fn goodbye_start(&mut self, action: &str) { self.goodbye_play(action, goodbye::Style::now(), false); }

    /// the goodbye as Settings' Preview plays it: shutting down, done at its end without shutting down
    fn goodbye_preview(&mut self, style: Option<goodbye::Style>) { self.goodbye_play("poweroff", style.unwrap_or_else(goodbye::Style::now), true); }

    fn goodbye_play(&mut self, action: &str, style: goodbye::Style, preview: bool) {
        if self.bye.is_some() { return; }
        let names: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect();
        let shots = Arc::new(std::sync::Mutex::new((0usize, Vec::new())));
        for n in &names {
            let (n, shots) = (n.clone(), shots.clone());
            std::thread::spawn(move || {
                let got = goodbye::grab(&n).and_then(|px| { let (w, h) = (px.width(), px.height()); goodbye::shot(&px, w, h) });
                if let Ok(mut g) = shots.lock() { g.0 += 1; if let Some(sh) = got { g.1.push((n, sh)); } }
            });
        }
        self.bye = Some(ByeWin { action: action.into(), began: Instant::now(), shown: None, closing: None, acted: None, shots, want: names.len(), surfs: Vec::new(), style, preview });
        // (looked at each 3 ms: a screen is drawn as soon as it has shown the frame before (hold),
        // so as often as it refreshes. Each 16 ms it was 60 a second at most, less once a frame
        // took longer)
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(3)), |_, _, app: &mut App| {
            if app.goodbye_tick() { calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(3)) } else { calloop::timer::TimeoutAction::Drop }
        });
    }

    /// a step of the goodbye; false once it's over
    fn goodbye_tick(&mut self) -> bool {
        let speed = crate::draw::anim_speed();
        let (fire, act_after) = if speed > 0.0 { (1700, 450) } else { (350, 0) };
        let Some(b) = &mut self.bye else { return false };
        if b.shown.is_none() {
            let ready = b.shots.lock().map(|g| g.0 >= b.want).unwrap_or(true);
            if !ready && b.began.elapsed() < Duration::from_millis(700) { return true; }
            let mut got = b.shots.lock().map(|mut g| std::mem::take(&mut g.1)).unwrap_or_default();
            let mut surfs = Vec::new();
            for bar in &self.bars {
                let surface = self.compositor.create_surface(&self.qh);
                let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-goodbye"), Some(&bar.output));
                layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
                layer.commit();
                let shot = got.iter().position(|(n, _)| *n == bar.name).map(|i| got.swap_remove(i).1);
                // (the black over it all, for the last fade: a subsurface, above its parent)
                let fade = match (&self.subcomp, self.viewporter.get().ok(), SlotPool::new(64, &self.shm).ok()) {
                    (Some(sc), Some(vpr), Some(fp)) => {
                        let fs = self.compositor.create_surface(&self.qh);
                        let sub = sc.get_subsurface(&fs, layer.wl_surface(), &self.qh, ());
                        sub.set_desync();
                        if let Ok(r) = Region::new(&self.compositor) { fs.set_input_region(Some(r.wl_region())); }
                        let vp = vpr.get_viewport(&fs, &self.qh, ());
                        Some((fs, sub, vp, fp))
                    }
                    _ => None,
                };
                surfs.push(ByeSurf { name: bar.name.clone(), layer, pool: None, bufs: Vec::new(), size: (0, 0), scale: bar.scale, configured: false, shot, back: None, fade });
            }
            b.surfs = surfs;
            b.shown = Some(Instant::now());
            self.close_hub();
            self.close_launcher();
            return true;
        }
        let since = b.shown.map_or(0, |t| t.elapsed().as_millis() as u64);
        if b.closing.is_none() && since >= fire { b.closing = Some(Instant::now()); }
        if b.acted.is_none() && b.closing.is_some_and(|c| c.elapsed() >= Duration::from_millis(act_after)) {
            b.acted = Some(Instant::now());
            let name = match b.action.as_str() { "suspend" => "Suspend", "logout" => "Log out", "reboot" => "Restart", _ => "Shut down" };
            // (MONOLITH_POWER=off: test sessions say what they'd do instead of doing it)
            if b.preview { }
            else if std::env::var("MONOLITH_POWER").as_deref() == Ok("off") { eprintln!("goodbye: would {name} now"); }
            else { launcher::load(launcher::Kind::Power).iter().find(|e| e.name == name).map(launcher::launch); }
        }
        let back_in = if b.preview { 250 } else if b.action == "suspend" { 2500 } else { 12000 };
        if b.acted.is_some_and(|t| t.elapsed() >= Duration::from_millis(back_in)) {
            self.bye = None;
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0); }
            return false;
        }
        // (black all over once it's done: nothing more to draw)
        if b.closing.is_none_or(|c| c.elapsed() < Duration::from_millis(act_after + 600)) { self.draw_goodbye(); }
        true
    }

    fn draw_goodbye(&mut self) {
        let _prof = prof::Span::new("draw_goodbye");
        let speed = crate::draw::anim_speed();
        let square = { let lk = crate::draw::look(); lk.square || lk.chamfer };
        let Some(b) = &self.bye else { return };
        let ms_in = b.shown.map_or(0.0, |t| t.elapsed().as_secs_f32() * 1000.0);
        let at = goodbye::At::new(ms_in, b.closing.map(|c| c.elapsed().as_secs_f32() * 1000.0), speed);
        let (action, style) = (b.action.clone(), b.style);
        for i in 0..self.bye.as_ref().map_or(0, |b| b.surfs.len()) {
            let surface = { let sf = &self.bye.as_ref().unwrap().surfs[i]; if !sf.configured || sf.size.0 == 0 { continue; } sf.layer.wl_surface().clone() };
            if self.hold(&surface) { continue; }
            let Some(b) = &mut self.bye else { return };
            let sf = &mut b.surfs[i];
            let (w, h) = (sf.size.0 as i32 * sf.scale, sf.size.1 as i32 * sf.scale);
            if sf.pool.is_none() { sf.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
            // (a picture of another size, fractional scaling: made to this one's, once)
            if sf.shot.as_ref().is_some_and(|sh| (sh.sharp.width(), sh.sharp.height()) != (w as u32, h as u32)) {
                sf.shot = sf.shot.take().and_then(|sh| goodbye::shot(&sh.sharp, w as u32, h as u32));
            }
            let Some(pool) = &mut sf.pool else { continue };
            // (buffers of another size: gone)
            if sf.bufs.first().is_some_and(|b| (b.0.height(), b.0.stride()) != (h, w * 4)) { sf.bufs.clear(); sf.back = None; }
            let mut at_i = (0..sf.bufs.len()).find(|i| sf.bufs[*i].0.canvas(pool).is_some());
            if at_i.is_none() && sf.bufs.len() < 3 {
                if let Ok((bf, _)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) { sf.bufs.push((bf, false)); at_i = Some(sf.bufs.len() - 1); }
            }
            // (none free: the next look)
            let Some(at_i) = at_i else { continue };
            let held = sf.bufs[at_i].1;
            let Some(canvas) = sf.bufs[at_i].0.canvas(pool) else { continue };
            let black_here = sf.fade.is_none();
            let bx = goodbye::card_box(w as u32, h as u32, sf.scale as f32, style);
            // (the whole picture changes: the background still moving, Old TV going off, or the
            // black drawn into it)
            let whole = !held || sf.back.as_ref().is_none_or(|bk| bk.len() != canvas.len()) || (style == goodbye::Style::Tv && at.close > 0.0) || (black_here && at.black > 0.0);
            let s = sf.layer.wl_surface();
            if whole {
                match &sf.back {
                    Some(bk) if bk.len() == canvas.len() => canvas.copy_from_slice(bk),
                    _ => {
                        goodbye::back(canvas, w as usize, sf.shot.as_ref(), at.bg, style);
                        if at.bg >= 1.0 { sf.back = Some(canvas.to_vec()); sf.shot = None; }
                    }
                }
                goodbye::paint(&mut self.painter, canvas, w as u32, h as u32, sf.scale as f32, &action, &at, square, style, black_here);
                s.damage_buffer(0, 0, w, h);
            } else if let Some(bk) = &sf.back {
                // (only the card's box: back to the background there, the card drawn again)
                let (row, x0, x1) = (w as usize * 4, bx[0] as usize * 4, (bx[0] + bx[2]) as usize * 4);
                for y in bx[1] as usize..(bx[1] + bx[3]) as usize { let o = y * row; canvas[o + x0..o + x1].copy_from_slice(&bk[o + x0..o + x1]); }
                goodbye::paint(&mut self.painter, canvas, w as u32, h as u32, sf.scale as f32, &action, &at, square, style, black_here);
                s.damage_buffer(bx[0], bx[1], bx[2], bx[3]);
            }
            // (this buffer holds the settled background now, but for the box: unless it's
            // been darkened or squeezed)
            let spoilt = (style == goodbye::Style::Tv && at.close > 0.0) || (black_here && at.black > 0.0);
            sf.bufs[at_i].1 = sf.back.is_some() && !spoilt;
            // the last fade: the black pixel over it at its opacity
            if let Some((fs, _, vp, fp)) = &mut sf.fade {
                if style != goodbye::Style::Tv && at.black > 0.0 {
                    if let Ok((fb, px)) = fp.buffer_exact(1, 1, 4, wl_shm::Format::Argb8888) {
                        px[..4].copy_from_slice(&[0, 0, 0, (at.black * 255.0).round() as u8]);
                        vp.set_destination(sf.size.0 as i32, sf.size.1 as i32);
                        if fb.attach_to(fs).is_ok() { fs.damage_buffer(0, 0, 1, 1); fs.commit(); }
                    }
                }
            }
            s.set_buffer_scale(sf.scale);
            if sf.bufs[at_i].0.attach_to(s).is_ok() { sf.layer.commit(); }
        }
    }

    /// another tab: what it shows read, the panel the tab's height (centred again on the screen)
    /// a hub page's key: opens the hub there; pressed again with that page showing, closes it
    /// one of the bar's icons that opens a page of the control center (the clock, the network,
    /// the media, gaming, the stats) clicked: the page opens; open already, it closes. A click with
    /// the menu open reaches the bar itself while the pointer hasn't moved since the menu came
    /// (the cover that takes clicks outside gets them only once it has): those clicks did nothing,
    /// so an icon clicked again and again answered once, until the pointer was moved off and back
    fn bar_page(&mut self, out: &wl_output::WlOutput, t: usize) {
        if self.hub.as_ref().is_some_and(|h| h.p.closing.is_none() && h.tab == t) { self.close_hub(); return; }
        if self.hub.as_ref().is_none_or(|h| h.p.closing.is_some()) { self.toggle_hub(out); }
        self.hub_tab(t);
    }

    /// the Media menu on its Audio tab (Mod+V); again while it shows that, closed
    fn toggle_media_audio(&mut self, out: &wl_output::WlOutput) {
        let open = self.hub.as_ref().is_some_and(|h| h.p.closing.is_none() && h.tab == 6);
        if open && self.hub.as_ref().is_some_and(|h| h.mp_tab == 1) { self.close_hub(); return; }
        if !open { self.toggle_hub_tab(out, 6); }
        if let Some(h) = &mut self.hub { h.mp_tab = 1; h.mp_out_open = false; }
        self.draw_hub();
    }

    fn toggle_hub_tab(&mut self, out: &wl_output::WlOutput, t: usize) {
        if self.hub.as_ref().is_some_and(|h| h.p.closing.is_none() && h.tab == t) { self.close_hub(); return; }
        if self.hub.as_ref().is_none_or(|h| h.p.closing.is_some()) { self.toggle_hub(out); }
        self.hub_tab(t);
    }

    fn hub_tab(&mut self, t: usize) {
        let Some(h) = &mut self.hub else { return };
        if h.tab == t { return; }
        h.tab = t;
        h.hover = None;
        match t {
            // (what copying and the disks say, read on a thread: run here, they held the switch's first frame)
            1 => { std::thread::spawn(|| { let c = cc::clips(); if let Ok(mut f) = cc::FRESH.lock() { f.0 = Some(c); } }); if h.info.is_empty() { h.info = cc::info(); } }
            2 => { std::thread::spawn(|| { let d = cc::disks(); if let Ok(mut f) = cc::FRESH.lock() { f.1 = Some(d); } }); }
            4 => { if h.info.is_empty() { h.info = cc::info(); } }
            8 => { h.tl_notes = toolspage::notes(); if h.tl.sel.is_none() { h.tl.sel = h.tl_notes.first().map(|n| n.id.clone()); } }
            _ => {}
        }
        // (pinging only while Monitor shows)
        h.ping_feed.store(false, Ordering::Relaxed);
        if t == 2 {
            let feed = Arc::new(AtomicBool::new(true));
            h.ping_feed = feed.clone();
            let tx = self.ping_tx.clone();
            std::thread::spawn(move || while feed.load(Ordering::Relaxed) {
                let v = cc::ping();
                if !feed.load(Ordering::Relaxed) || tx.send(v).is_err() { return; }
                std::thread::sleep(Duration::from_secs(3));
            });
        }
        // (the Network page: its data read while it shows; the Media page's, a second apart)
        h.net_feed.store(false, Ordering::Relaxed);
        h.mp_feed.store(false, Ordering::Relaxed);
        if t == 6 {
            h.mp_eq = mediapage::eq_read();
            h.mp_out_open = false;
            let feed = Arc::new(AtomicBool::new(true));
            h.mp_feed = feed.clone();
            let tx = self.mp_tx.clone();
            std::thread::spawn(move || while feed.load(Ordering::Relaxed) {
                if tx.send((mediapage::player_read(), sound::read())).is_err() { return; }
                for _ in 0..10 { if !feed.load(Ordering::Relaxed) { return; } std::thread::sleep(Duration::from_millis(100)); }
            });
        }
        if t == 5 {
            h.net = netpage::State::default();
            let feed = Arc::new(AtomicBool::new(true));
            h.net_feed = feed.clone();
            netpage::watch(self.net_tx.clone(), feed);
        }
        // (Wellbeing: the screen time as counted till now, the day before…)
        if t == 7 { h.wb_back = 0; h.wb_data = self.wellbeing.data().clone(); }
        // (the Network page as tall as what it showed last time: no growing while it opens)
        if t == 5 && h.net_data == netpage::Data::default() { h.net_data = self.net_last.clone(); }
        let net_h = netpage::height(&mut self.painter, &h.net_data, &h.net, netpage::W as f32 - 23.0);
        let want = match t { 5 => cc::net_height(if h.net_data == netpage::Data::default() { 200.0 } else { net_h }), 6 => cc::media_height(!self.media.title.is_empty()), _ => cc::height(t) };
        let ww = cc::width(t);
        if t == 4 { h.month = 0; }
        let screen = self.bars.iter().find(|b| b.output == h.p.output).map(|b| b.wall.size).unwrap_or((0, 0));
        // (its height glides there; another width or place: its whole box (hub_resize))
        let glide = true;
        hub_resize(h, ww, want, screen, glide);
        // (the same surface: drawn now; a new size is drawn once it's that size)
        if h.p.configured { self.draw_hub(); }
    }

    /// game mode on: performance power, Do not disturb, staying awake (what was there kept, also
    /// as gaming.session for the shell); off: all of it put back
    fn game_mode(&mut self, on: bool) {
        // (stripped down first: the settings written below have everything read again, plain)
        self.game_lean(on && settings::raw()["gaming"]["lean"].as_bool() != Some(false));
        if on && self.game.is_none() {
            let profile = hub::profile_get();
            let before = GameBefore { dnd: self.dnd, awake: self.awake, profile: profile.clone() };
            settings::write("gaming.session", serde_json::json!({ "dnd": before.dnd, "awake": before.awake, "profile": profile }));
            self.game = Some(before);
            self.set_dnd(true);
            settings::write("notifications.dnd", true.into());
            self.awake = true;
            self.setup_idle();
            hub::profile_set("performance".into());
            self.hub_data.profile = "performance".into();
        } else if !on {
            if let Some(b) = self.game.take() {
                self.set_dnd(b.dnd);
                settings::write("notifications.dnd", b.dnd.into());
                self.awake = b.awake;
                self.setup_idle();
                if !b.profile.is_empty() { hub::profile_set(b.profile.clone()); self.hub_data.profile = b.profile; }
            }
            settings::write("gaming.session", serde_json::Value::Null);
        }
        self.draw_hub();
    }

    /// game mode's "Strip the shell down": the shell drawn without its effects (settings::current
    /// reads them as off) and Hyprland's own off; or all of it back
    fn game_lean(&mut self, want: bool) {
        if settings::lean() == want { return; }
        settings::set_lean(want);
        hypr::lean(want);
    }

    /// game mode's other two: the bar tucked away (as its "only when you touch the edge"), the
    /// performance overlay; as the switches say now (`v`: the settings as you set them)
    fn game_extras(&mut self, v: &serde_json::Value) {
        let on = self.game.is_some();
        let tuck = on && v["gaming"]["hideIsland"].as_bool() == Some(true);
        if settings::tuck() != tuck {
            settings::set_tuck(tuck);
            if self.lock.is_none() { self.island_settings(); for i in 0..self.bars.len() { self.draw_minis(i); } self.redraw_bars(); }
        }
        self.perf_sync(on && v["gaming"]["overlay"].as_bool() == Some(true));
    }

    /// the overlay up (on the focused screen) and drawn, or gone
    fn perf_sync(&mut self, want: bool) {
        if !want { self.perf = None; return; }
        if self.perf.is_none() {
            let Some(output) = self.focused_output() else { return };
            let qh = self.qh.clone();
            let scale = self.outputs.info(&output).map(|i| i.scale_factor).unwrap_or(1).max(1);
            let s = self.compositor.create_surface(&qh);
            if let Ok(r) = Region::new(&self.compositor) { s.set_input_region(Some(r.wl_region())); }
            let layer = self.layer_shell.create_layer_surface(&qh, s, Layer::Overlay, Some("monolith-native-perf"), Some(&output));
            // (the top left corner, clear of the bar: exclusive zones kept)
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_exclusive_zone(0);
            layer.set_margin(10, 0, 0, 10);
            layer.set_size(PERF_SIZE.0, PERF_SIZE.1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();
            let Ok(pool) = SlotPool::new((PERF_SIZE.0 * PERF_SIZE.1 * 4) as usize * (scale * scale) as usize * 2, &self.shm) else { return };
            self.perf = Some(PerfWin { output, layer, pool, scale, configured: false });
            return;
        }
        self.draw_perf();
    }

    fn draw_perf(&mut self) {
        let Some(o) = &mut self.perf else { return };
        if !o.configured { return; }
        let sc = o.scale;
        let (w, h) = (PERF_SIZE.0 as i32 * sc, PERF_SIZE.1 as i32 * sc);
        let Ok((buffer, canvas)) = o.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        let st = &self.stats;
        let p = &mut self.painter;
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            let s = sc as f32;
            let (text, accent) = (p.colors.text, p.colors.accent);
            let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
            draw::Painter::pill(&mut pm, 0.0, 0.0, w as f32, h as f32, 12.0 * s, p.colors.card());
            let deg = |t: f32| if t > 0.0 { format!("{t:.0}°C") } else { "—".into() };
            let rows = [("CPU", format!("{}%", st.cpu), deg(st.temp), String::new()),
                ("GPU", format!("{}%", st.gpu), deg(st.gpu_temp), if st.gpu_watts > 0.0 { format!("{:.0} W", st.gpu_watts) } else { String::new() })];
            for (k, (name, pct, t, wt)) in rows.iter().enumerate() {
                let y = (20.0 + k as f32 * 22.0) * s;
                p.text_k(&mut pm, name, 14.0 * s, y, 12.0 * s, accent, 5);
                p.text_k(&mut pm, pct, 56.0 * s, y, 13.0 * s, text, 5);
                p.text_k(&mut pm, t, 112.0 * s, y, 12.0 * s, sub, 0);
                if !wt.is_empty() { p.text_k(&mut pm, wt, 172.0 * s, y, 12.0 * s, sub, 0); }
            }
        }
        let s = o.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if buffer.attach_to(s).is_ok() { o.layer.commit(); }
    }

    // ── the Media page ──

    fn mp_balance(&self) -> f64 {
        self.hub.as_ref().and_then(|h| h.mp_sound.sink.clone()).map_or(0.0, |n| balance::value(&n))
    }

    fn press_media(&mut self, hit: mediapage::Hit, r: (f32, f32, f32, f32), x: f64, y: f64) {
        use mediapage::Hit::*;
        let frac = (((x as f32) - r.0) / r.2).clamp(0.0, 1.0);
        let Some(h) = &mut self.hub else { return };
        let pc = |a: &[&str]| hub::act("playerctl", a.iter().map(|x| x.to_string()).collect());
        match hit {
            Tab(t) => { h.mp_tab = t; h.mp_out_open = false; }
            Shuffle => { pc(&["shuffle", "toggle"]); if let Some(sh) = &mut h.mp_player.shuffle { *sh = !*sh; } }
            Prev => pc(&["previous"]),
            Next => pc(&["next"]),
            Play => { pc(&["play-pause"]); self.media.playing = !self.media.playing; self.media_at = Instant::now(); }
            Repeat => {
                let next = match h.mp_player.looping.as_deref() { Some("None") => "Playlist", Some("Playlist") => "Track", _ => "None" };
                pc(&["loop", next]);
                h.mp_player.looping = Some(next.into());
            }
            Seek => { if self.media.len > 0.0 { let t = self.media.len * frac as f64; pc(&["position", &format!("{t:.1}")]); self.media.pos = t; self.media_at = Instant::now(); } }
            Output => { if h.mp_tab == 1 { h.mp_out_open = !h.mp_out_open; } else { h.mp_tab = 1; } }
            Player => {}
            EqToggle => { h.mp_eq.enabled = !h.mp_eq.enabled; mediapage::eq_apply(&h.mp_eq); }
            Preset(i) => {
                let (name, g) = mediapage::PRESETS[i];
                // (the bands go there as a wave, from where they are (a wave still running: from where it had them))
                let from = match h.mp_wave { Some((t0, f)) => mediapage::eq_wave(&f, &h.mp_eq.gains, t0.elapsed().as_secs_f32() * 1000.0 * draw::anim_speed().max(0.05)).0, None => h.mp_eq.gains };
                if draw::animations_on() && draw::anim_speed() > 0.0 { h.mp_wave = Some((Instant::now(), from)); }
                h.mp_eq.gains = g; h.mp_eq.preset = name.into(); h.mp_eq.enabled = true; mediapage::eq_apply(&h.mp_eq);
            }
            Band(i) => {
                // (from the band's middle: up to +12, down to −12, half steps; held, it follows the
                // pointer: heard at once, kept when it's let go)
                let mid = r.1 + r.3 / 2.0;
                let g = (((mid - y as f32) / mediapage::eq_reach(r.3) * 12.0 * 2.0).round() / 2.0).clamp(-12.0, 12.0);
                let held = h.mp_drag.is_some();
                if held && h.mp_eq.gains[i] == g && h.mp_eq.enabled { return; }
                h.mp_wave = None;
                h.mp_eq.gains[i] = g;
                h.mp_eq.preset = "Custom".into();
                h.mp_eq.enabled = true;
                mediapage::eq_send(&h.mp_eq);
            }
            OutPick(i) => { if let Some(d) = h.mp_sound.sinks.get(i).cloned() { sound::act(vec!["set-default-sink".into(), d.name.clone()]); h.mp_sound.sink = Some(d.name); } h.mp_out_open = false; }
            Volume => { sound::act(vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), format!("{}%", (frac * 100.0).round())]); if let Some(n) = h.mp_sound.sink.clone() { if let Some(d) = h.mp_sound.sinks.iter_mut().find(|d| d.name == n) { d.vol = frac; d.muted = false; } } }
            VolIcon => { sound::act(vec!["set-sink-mute".into(), "@DEFAULT_SINK@".into(), "toggle".into()]); }
            Balance => { if let Some(n) = h.mp_sound.sink.clone() { let b = frac as f64 * 2.0 - 1.0; balance::set(&n, if (frac - 0.5).abs() < 0.03 { 0.0 } else { b }); } }
            BalIcon => { if let Some(n) = h.mp_sound.sink.clone() { balance::set(&n, 0.0); } }
            PickLyrics => { let (m, tx) = (self.media.clone(), self.lyrics_tx.clone()); std::thread::spawn(move || { if lyrics::pick(&m) { let _ = tx.send(lyrics::fetch(&m)); } }); }
        }
        self.draw_hub();
    }

    // ── the Network page ──

    fn press_net(&mut self, hit: netpage::Hit) {
        use netpage::Hit::*;
        let Some(h) = &mut self.hub else { return };
        let st = &mut h.net;
        let d = &h.net_data;
        match hit {
            Tab(t) => { st.tab = t; st.open = None; st.error = None; }
            Switch | TurnOn => { let on = !d.wifi_on || matches!(hit, TurnOn); hub::act("nmcli", vec!["radio".into(), "wifi".into(), (if on { "on" } else { "off" }).into()]); h.net_data.wifi_on = on; if !on { h.net_data.nets.clear(); st.open = None; } }
            Rescan => { if !st.scanning { st.scanning = true; let tx = self.net_tx.clone(); std::thread::spawn(move || { let _ = std::process::Command::new("nmcli").args(["dev", "wifi", "rescan"]).status(); let _ = tx.send(netpage::read()); }); } }
            Row(ssid) => {
                if st.busy.as_deref() == Some(ssid.as_str()) { return; }
                let n = d.nets.iter().find(|n| n.ssid == ssid).cloned().unwrap_or_default();
                if st.open.as_deref() == Some(ssid.as_str()) { st.open = None; st.error = None; }
                else if n.active { st.open = Some(ssid); st.asking = false; }
                else if n.secure && !n.saved { st.open = Some(ssid); st.asking = true; st.pw.clear(); st.reveal = false; st.error = None; }
                else { st.open = None; self.net_connect(ssid, String::new()); return; }
            }
            Expand(ssid) => { if st.open.as_deref() == Some(ssid.as_str()) { st.open = None; } else { st.open = Some(ssid); st.asking = false; } }
            Eye => st.reveal = !st.reveal,
            Connect(ssid) => { let pw = if st.asking { st.pw.clone() } else { String::new() }; if !st.asking { st.open = None; } self.net_connect(ssid, pw); return; }
            Forget(ssid) => { st.open = None; std::thread::spawn(move || { let _ = std::process::Command::new("sh").args(["-c", "if [ \"$(nmcli -g connection.type connection show id \"$1\" 2>/dev/null)\" = 802-11-wireless ]; then nmcli connection delete id \"$1\"; fi", "sh", &ssid]).status(); }); }
            Disconnect => { if let Some(dev) = d.wifi_dev() { hub::act("nmcli", vec!["dev".into(), "disconnect".into(), dev.name.clone()]); } st.open = None; }
            Wired(dev, on) => hub::act("nmcli", vec!["dev".into(), (if on { "connect" } else { "disconnect" }).into(), dev]),
            BtSwitch => { let on = !d.bt_on; hub::act("bluetoothctl", vec!["power".into(), (if on { "on" } else { "off" }).into()]); h.net_data.bt_on = on; }
            Discover => { st.discovering = !st.discovering; if st.discovering { hub::act("bluetoothctl", vec!["--timeout".into(), "20".into(), "scan".into(), "on".into()]); } else { hub::act("bluetoothctl", vec!["scan".into(), "off".into()]); } }
            BtRow(a) => {
                if let Some(b) = d.bt.iter().find(|b| b.addr == a) {
                    let verb = if b.connected { "disconnect" } else if b.paired { "connect" } else { "pair" };
                    hub::act("bluetoothctl", vec![verb.into(), a]);
                }
            }
        }
        self.draw_hub();
    }

    /// a connection to a Wi-Fi network (on a thread; its end comes back to net_connected)
    fn net_connect(&mut self, ssid: String, pw: String) {
        let Some(h) = &mut self.hub else { return };
        if h.net.busy.is_some() { return; }
        h.net.busy = Some(ssid.clone());
        h.net.error = None;
        let was_saved = h.net_data.nets.iter().any(|n| n.ssid == ssid && n.saved);
        let tx = self.net_done_tx.clone();
        std::thread::spawn(move || { let (code, said) = netpage::connect(&ssid, &pw); let _ = tx.send((ssid, !pw.is_empty(), was_saved, code, said)); });
        self.draw_hub();
    }

    fn net_connected(&mut self, ssid: String, had_pw: bool, was_saved: bool, code: i32, said: String) {
        let Some(h) = &mut self.hub else { return };
        h.net.busy = None;
        if code == 0 {
            if h.net.open.as_deref() == Some(ssid.as_str()) { h.net.open = None; }
        } else {
            let secure = h.net_data.nets.iter().any(|n| n.ssid == ssid && n.secure);
            // (a password that didn't work isn't kept, as the shell does)
            if !was_saved || had_pw { let s2 = ssid.clone(); std::thread::spawn(move || { let _ = std::process::Command::new("sh").args(["-c", "if [ \"$(nmcli -g connection.type connection show id \"$1\" 2>/dev/null)\" = 802-11-wireless ]; then nmcli connection delete id \"$1\"; fi", "sh", &s2]).status(); }); }
            let (msg, ask) = netpage::trouble(&said, secure, had_pw, was_saved);
            h.net.error = Some((ssid.clone(), msg));
            if ask { h.net.open = Some(ssid); h.net.asking = true; h.net.pw.clear(); }
        }
        let tx = self.net_tx.clone();
        std::thread::spawn(move || { let _ = tx.send(netpage::read()); });
        self.draw_hub();
    }

    fn net_key(&mut self, e: &KeyEvent) {
        let Some(h) = &mut self.hub else { return };
        match e.keysym {
            Keysym::Escape => { h.net.open = None; h.net.error = None; }
            Keysym::Return | Keysym::KP_Enter => {
                let Some(ssid) = h.net.open.clone() else { return };
                let min = h.net_data.nets.iter().find(|n| n.ssid == ssid).map_or(1, |n| if ["WPA", "SAE", "RSN"].iter().any(|k| n.security.contains(k)) { 8 } else { 1 });
                if h.net.pw.chars().count() >= min && h.net.busy.is_none() { let pw = h.net.pw.clone(); self.net_connect(ssid, pw); return; }
            }
            // (a password: select all, paste, delete; never copied)
            _ => {
                let shown_dots = !h.net.reveal;
                if typed::edit(&mut h.net.pw, e.keysym, e.utf8.as_deref(), self.ctrl, self.mods4[3], if shown_dots { Some('•') } else { None }, 64) == typed::Edit::Changed
                    && h.net.error.as_ref().is_some_and(|(s2, _)| Some(s2) == h.net.open.as_ref()) { h.net.error = None; }
            }
        }
        self.draw_hub();
    }

    fn hub_hit(&self, x: f64, y: f64) -> Option<cc::Hit> {
        let h = self.hub.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        h.hits.iter().find(|(hx, hy, hw, hh, _)| x >= *hx && x <= hx + hw && y >= *hy && y <= hy + hh).map(|t| t.4)
    }

    /// where along a level the pointer is (0..1)
    fn level_at(&self, i: usize, x: f64) -> Option<f32> {
        let h = self.hub.as_ref()?;
        let (hx, _, hw, _, _) = *h.hits.iter().find(|t| t.4 == cc::Hit::Level(i))?;
        Some((((x as f32) - hx) / hw).clamp(0.0, 1.0))
    }

    /// a level set (volume, microphone, brightness): shown at once, sent at most every 40 ms
    fn set_level(&mut self, i: usize, v: f32, now: bool) {
        let Some(h) = &mut self.hub else { return };
        h.drag = Some((i, v));
        if now || h.last_set.elapsed() >= Duration::from_millis(40) {
            h.last_set = Instant::now();
            match i {
                0 => hub::act("wpctl", vec!["set-volume".into(), "@DEFAULT_AUDIO_SINK@".into(), format!("{v:.2}")]),
                1 => hub::act("wpctl", vec!["set-volume".into(), "@DEFAULT_AUDIO_SOURCE@".into(), format!("{v:.2}")]),
                _ => { let _ = self.bright.send(bright::Ask::Set((v * 100.0).round() as u32)); }
            }
        }
        self.draw_hub();
    }

    fn press_hub(&mut self, hit: cc::Hit, x: f64) {
        if let Some(h) = &mut self.hub { h.pressed = Some(hit); }
        use cc::Hit::*;
        let radio = |on: bool| (if on { "on" } else { "off" }).to_string();
        match hit {
            Level(i) => { if let Some(v) = self.level_at(i, x) { self.set_level(i, v, true); } }
            LevelIcon(0) => { hub::act("wpctl", vec!["set-mute".into(), "@DEFAULT_AUDIO_SINK@".into(), "toggle".into()]); self.hub_data.muted = !self.hub_data.muted; }
            LevelIcon(1) => { hub::act("wpctl", vec!["set-mute".into(), "@DEFAULT_AUDIO_SOURCE@".into(), "toggle".into()]); self.hub_data.mic_muted = !self.hub_data.mic_muted; }
            Prev => hub::act("playerctl", vec!["previous".into()]),
            Play => { hub::act("playerctl", vec!["play-pause".into()]); if let Some(m) = &mut self.hub_data.media { m.0 = !m.0; } }
            Next => hub::act("playerctl", vec!["next".into()]),
            Tile(0) => { let on = !self.hub_data.wifi.unwrap_or(false); hub::act("nmcli", vec!["radio".into(), "wifi".into(), radio(on)]); self.hub_data.wifi = Some(on); }
            Tile(1) => if let Some(on) = self.hub_data.bluetooth { hub::act("bluetoothctl", vec!["power".into(), radio(!on)]); self.hub_data.bluetooth = Some(!on); },
            Tile(2) => { let on = !self.dnd; self.set_dnd(on); settings::write("notifications.dnd", on.into()); }
            Tile(5) => {
                // (airplane mode: everything off, or back on)
                let off = self.hub_data.wifi.unwrap_or(false) || self.hub_data.bluetooth.unwrap_or(false);
                hub::act("nmcli", vec!["radio".into(), "wifi".into(), radio(!off)]);
                self.hub_data.wifi = Some(!off);
                if self.hub_data.bluetooth.is_some() { hub::act("bluetoothctl", vec!["power".into(), radio(!off)]); self.hub_data.bluetooth = Some(!off); }
            }
            Tile(6) => {
                let order = ["power-saver", "balanced", "performance"];
                let next = order[(order.iter().position(|p| *p == self.hub_data.profile).map_or(0, |i| i + 1)) % 3];
                hub::profile_set(next.into());
                self.hub_data.profile = next.into();
            }
            Tile(7) => if mango::here() { mango::next_layout() } else if hypr::here() { hub::act("hyprctl", vec!["switchxkblayout".into(), "all".into(), "next".into()]) } else { hub::act("niri", vec!["msg".into(), "action".into(), "switch-layout".into(), "next".into()]) },
            // (Lock at a click; the rest held a second, as the shell asks)
            Power(0) => self.power_action(0),
            Power(i) => { if let Some(h) = &mut self.hub { h.hold = Some((i, Instant::now())); h.hint = None; } }
            Avatar => { let out = self.hub.as_ref().map(|h| h.p.output.clone()); self.close_hub(); if let Some(o) = out { self.open_settings(&o, "general"); } }
            Tile(3) => nightlight::NightLight::toggle(),
            Tile(8) => { self.toggle_recording(); return; }
            Tab(t) => { self.hub_tab(t); return; }
            Back => { self.hub_tab(0); return; }
            MonthPrev => { if let Some(h) = &mut self.hub { h.month -= 1; } }
            MonthNext => { if let Some(h) = &mut self.hub { h.month += 1; } }
            Tile(4) => { self.awake = !self.awake; self.setup_idle(); }
            GameMode => self.game_mode(self.game.is_none()),
            GameSetting(i) => {
                let key = ["gaming.overlay", "gaming.lean", "gaming.hideIsland"][i.min(2)];
                let v: serde_json::Value = (*crate::settings::current()).clone();
                let now = match i { 1 => v["gaming"]["lean"].as_bool() != Some(false), 0 => v["gaming"]["overlay"].as_bool() == Some(true), _ => v["gaming"]["hideIsland"].as_bool() == Some(true) };
                // (switched while game mode is on: at once)
                if i == 1 && self.game.is_some() { self.game_lean(!now); }
                settings::write(key, (!now).into());
            }
            Kill => {
                if self.kill_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) {
                    self.kill_armed = None;
                    // (the focused window's program, as the shell's GameMode.killFocused)
                    let pid = if hypr::here() { hypr::focused_pid() } else if mango::here() { mango::focused_pid() } else { std::process::Command::new("niri").args(["msg", "-j", "focused-window"]).output().ok()
                        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok()).and_then(|v| v["pid"].as_u64()) };
                    if let Some(pid) = pid.filter(|p| *p > 1 && *p != std::process::id() as u64) {
                        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).spawn();
                    }
                } else { self.kill_armed = Some(Instant::now()); }
            }
            Lact => { let _ = std::process::Command::new("lact").arg("gui").spawn(); self.close_hub(); }
            Steam => { let _ = std::process::Command::new("steam").spawn(); self.close_hub(); }
            Clip(i) => {
                if let Some(line) = self.hub.as_ref().and_then(|h| h.clips.get(i).cloned()) {
                    let _ = std::process::Command::new("sh").args(["-c", "printf '%s' \"$1\" | cliphist decode | wl-copy", "_", &line]).spawn();
                }
                self.close_hub();
            }
            _ => {}
        }
        self.draw_hub();
    }

    // ── the speaker's drop-down ──

    /// the peek opened under the media module (`cx`: its middle on the screen)
    fn open_peek(&mut self, output: &wl_output::WlOutput, cx: f64) {
        if self.peek.as_ref().is_some_and(|p| p.p.closing.is_none()) || self.media.title.is_empty() { return; }
        if self.hub.is_some() || self.launcher.is_some() || self.sound.is_some() || self.sysdrop.is_some() || self.notelist.is_some() { return; }
        if let Some(pk) = &mut self.peek { pk.p.gone(); }
        let p = self.drop_panel(output, cx, "monolith-native-peek", (peek::W, peek::H));
        // (it takes no keys: it's only looked at and clicked; and its cover takes no clicks: the
        // bar under it keeps working, it goes when the pointer leaves it)
        p.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        p.layer.commit();
        if let Ok(r) = Region::new(&self.compositor) { p.cover.wl_surface().set_input_region(Some(r.wl_region())); p.cover.commit(); }
        self.peek = Some(PeekWin { p, hits: Vec::new(), hover: None });
    }

    fn close_peek(&mut self) {
        if let Some(n) = &mut self.peek { if n.p.closing.is_none() { n.p.closing = Some(Instant::now()); self.draw_peek(); } }
    }

    fn draw_peek(&mut self) {
        let _prof = prof::Span::new("draw_peek");
        if let Some(s) = self.peek.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let _glass = match self.peek.as_ref() { Some(x) => self.glass_for_h(&x.p.output, self.glass_at.get(&x.p.layer.wl_surface().id()).copied(), x.p.size.0 as f32, x.p.size.1), None => finish::GlassCtx };
        let at = self.media.pos + if self.media.playing { self.media_at.elapsed().as_secs_f64() } else { 0.0 };
        let art = self.media_art.as_ref().map(|a| a.1.clone());
        let Some(n) = &mut self.peek else { return };
        if !n.p.configured { return; }
        n.p.first_draw();
        let progress = n.p.progress(hub::OPEN_MS, hub::CLOSE_MS);
        if n.p.closing.is_some() && progress <= 0.0 { n.p.gone(); self.peek = None; return; }
        let sc = n.p.scale;
        let (w, h) = (peek::W as i32 * sc, peek::H as i32 * sc);
        if n.p.pool.len() < (w * h * 4) as usize * 2 { n.p.pool.resize((w * h * 4) as usize * 2).ok(); }
        let fx_anim = n.p.anim; let fade_a = n.p.alpha(); blur_follow(&mut n.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = n.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        n.hits = peek::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, &self.media, at, art.as_ref(), n.hover);
        let s = n.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        // (while it plays, the progress moves: a frame now and then; while opening or closing, every frame)
        if n.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        n.p.shadow_frame(None, n.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { n.p.layer.commit(); }
    }

    fn peek_hit(&self, x: f64, y: f64) -> Option<peek::Hit> {
        let pk = self.peek.as_ref()?;
        pk.hits.iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4)
    }

    fn toggle_sound(&mut self, output: &wl_output::WlOutput, cx: f64) {
        if self.sound.as_ref().is_some_and(|n| n.p.closing.is_none() && &n.p.output == output) { self.close_sound(); return; }
        if let Some(n) = &mut self.sound { n.p.gone(); n.feed.store(false, Ordering::Relaxed); }
        self.sound = None;
        self.close_hub(); self.close_launcher(); self.close_notes(); self.close_sys();
        // (read once now, so it opens at its size; then every second on a thread)
        let data = sound::read();
        let p = self.drop_panel(output, cx, "monolith-native-sound", (sound::W, sound::height(&data, false)));
        let feed = Arc::new(AtomicBool::new(true));
        sound::watch(self.sound_tx.clone(), feed.clone());
        self.sound = Some(SoundWin { p, hits: Vec::new(), hover: None, drag: None, expanded: false, last_set: Instant::now() - Duration::from_secs(1), feed, data });
    }

    fn close_sound(&mut self) {
        if let Some(n) = &mut self.sound { if n.p.closing.is_none() { n.p.closing = Some(Instant::now()); n.hover = None; n.feed.store(false, Ordering::Relaxed); self.draw_sound(); } }
    }

    fn draw_sound(&mut self) {
        let _prof = prof::Span::new("draw_sound");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.sound.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let _glass = match self.sound.as_ref() { Some(x) => self.glass_for_h(&x.p.output, self.glass_at.get(&x.p.layer.wl_surface().id()).copied(), x.p.size.0 as f32, x.p.size.1), None => finish::GlassCtx };
        let Some(n) = &mut self.sound else { return };
        if !n.p.configured { return; }
        n.p.first_draw();
        let progress = n.p.progress(hub::OPEN_MS, hub::CLOSE_MS);
        if n.p.closing.is_some() && progress <= 0.0 { n.p.gone(); self.sound = None; return; }
        let want = sound::height(&n.data, n.expanded);
        if want != n.p.size.1 && !panel_size(&mut n.p, (sound::W, want)) { return; }
        let sc = n.p.scale;
        let (w, h) = (sound::W as i32 * sc, want as i32 * sc);
        if n.p.pool.len() < (w * h * 4) as usize * 2 { n.p.pool.resize((w * h * 4) as usize * 2).ok(); }
        let fx_anim = n.p.anim; let fade_a = n.p.alpha(); blur_follow(&mut n.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = n.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let view = sound::View { data: &n.data, expanded: n.expanded, hover: n.hover, drag: n.drag };
        let still_mode = draw::still_mode(&n.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        n.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match n.p.fade.frame(canvas, w as usize, draw::fade_ms()) { Some(more) => { n.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &n.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        n.hits = sound::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, &view);
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if n.p.fresh == 2 { n.p.fresh = 0; n.p.opened = Instant::now(); } draw::still_apply(&v, canvas, w as u32, h as u32, progress_now, fade_a, fx_anim, 1.0); n.p.still = Some(v); n.p.fade.reset(); } else { n.p.still = None; if still_mode == draw::Still::Paint { n.p.more = n.p.fade.present(canvas, w as usize, n.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150), draw::fade_ms()); } }
        }
        let s = n.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if n.p.more || n.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        n.p.shadow_frame(None, n.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { n.p.layer.commit(); }
    }

    fn sound_at(&self, lv: sound::Level, x: f64) -> Option<f32> {
        let w = self.sound.as_ref()?;
        let (hx, _, hw, _, _) = *w.hits.iter().find(|t| t.4 == sound::Hit::Level(lv))?;
        Some((((x as f32) - hx) / hw).clamp(0.0, 1.0))
    }

    /// a level set: shown at once, sent at most every 40 ms
    fn set_sound(&mut self, lv: sound::Level, v: f32, now: bool) {
        let Some(w) = &mut self.sound else { return };
        w.drag = Some((lv, v));
        if now || w.last_set.elapsed() >= Duration::from_millis(40) {
            w.last_set = Instant::now();
            let pct = format!("{}%", (v * 100.0).round());
            let args: Vec<String> = match lv {
                sound::Level::Out => vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), pct],
                sound::Level::Mic => vec!["set-source-volume".into(), "@DEFAULT_SOURCE@".into(), pct],
                sound::Level::App(i) => vec!["set-sink-input-volume".into(), i.to_string(), pct],
            };
            sound::act(args);
            // (the data catches up a moment later: show it set now)
            match lv {
                sound::Level::Out => { if let Some(name) = w.data.sink.clone() { if let Some(d) = w.data.sinks.iter_mut().find(|d| d.name == name) { d.vol = v; } } }
                sound::Level::Mic => { if let Some(src) = &mut w.data.source { src.vol = v; } }
                sound::Level::App(i) => { if let Some(st) = w.data.streams.iter_mut().find(|t| t.index == i) { st.vol = v; } }
            }
        }
        self.draw_sound();
    }

    fn press_sound(&mut self, hit: sound::Hit, x: f64) {
        match hit {
            sound::Hit::Level(lv) => { if let Some(v) = self.sound_at(lv, x) { self.set_sound(lv, v, true); } return; }
            sound::Hit::Mute | sound::Hit::Icon(sound::Level::Out) => sound::act(vec!["set-sink-mute".into(), "@DEFAULT_SINK@".into(), "toggle".into()]),
            sound::Hit::Icon(sound::Level::Mic) => sound::act(vec!["set-source-mute".into(), "@DEFAULT_SOURCE@".into(), "toggle".into()]),
            sound::Hit::Icon(sound::Level::App(i)) => sound::act(vec!["set-sink-input-mute".into(), i.to_string(), "toggle".into()]),
            sound::Hit::Outputs => { if let Some(w) = &mut self.sound { w.expanded = !w.expanded; } }
            sound::Hit::More => {
                // (the full mixer: the first one installed)
                self.close_sound();
                for m in ["pavucontrol", "pwvucontrol", "pavucontrol-qt"] { if std::process::Command::new(m).spawn().is_ok() { break; } }
                return;
            }
            sound::Hit::Device(i) => {
                if let Some(w) = &mut self.sound { if let Some(d) = w.data.sinks.get(i) { sound::act(vec!["set-default-sink".into(), d.name.clone()]); w.data.sink = Some(d.name.clone()); } }
            }
        }
        // (mutes: flipped here at once; the data confirms it)
        if let Some(w) = &mut self.sound {
            match hit {
                sound::Hit::Mute | sound::Hit::Icon(sound::Level::Out) => { if let Some(name) = w.data.sink.clone() { if let Some(d) = w.data.sinks.iter_mut().find(|d| d.name == name) { d.muted = !d.muted; } } }
                sound::Hit::Icon(sound::Level::Mic) => { if let Some(src) = &mut w.data.source { src.muted = !src.muted; } }
                sound::Hit::Icon(sound::Level::App(i)) => { if let Some(st) = w.data.streams.iter_mut().find(|t| t.index == i) { st.muted = !st.muted; } }
                _ => {}
            }
        }
        self.draw_sound();
    }

    // ── the stats' drop-down ──

    /// a drop-down's panel over a taskbar module at `cx`: 10 above the taskbar's top (the shell's
    /// point is inside the module, 6 down), kept 12 from the screen's sides
    /// a drop-down opened from a mini bar a moment ago: whether it hangs from the top, how far
    /// from that edge (the top, or the bottom), how far from the left. Under one along the top,
    /// over one along the bottom, beside one down a side
    fn drop_from_mini(&mut self, screen: (u32, u32), size: (u32, u32)) -> Option<(bool, i32, i32)> {
        let (at, r, edge, cy) = self.drop_from.take()?;
        if at.elapsed() > Duration::from_millis(150) { return None; }
        let (sw, sh, w, h) = (screen.0 as i32, screen.1 as i32, size.0 as i32, size.1 as i32);
        let mid_x = (r[0] + r[2] / 2 - w / 2).clamp(12, (sw - w - 12).max(12));
        let mid_y = (cy as i32 - h / 2).clamp(12, (sh - h - 12).max(12));
        Some(match edge {
            "top" => (true, r[1] + r[3] + 6, mid_x),
            "bottom" => (false, sh - r[1] + 6, mid_x),
            "left" => (true, mid_y, r[0] + r[2] + 6),
            _ => (true, mid_y, (r[0] - w - 6).max(12)),
        })
    }

    fn drop_panel(&mut self, output: &wl_output::WlOutput, cx: f64, ns: &str, size: (u32, u32)) -> Panel {
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((1920, 1080));
        let left = (cx - size.0 as f64 / 2.0).clamp(12.0, (screen.0 as f64 - size.0 as f64 - 12.0).max(12.0)) as i32;
        // (under the bar at the top, over it at the bottom)
        let top = self.island.as_ref().is_none_or(|s| !s.low());
        let gap = self.island.as_ref().map_or(12, |s| if s.side != 0 { 12 } else { s.reserve() + 4 });
        // (a bar down a side: clear of it)
        let left = match self.island.as_ref().map(|s| (s.side, s.reserve() + 6)) {
            Some((1, room)) => left.max(room),
            Some((2, room)) => left.min((screen.0 as i32 - size.0 as i32 - room).max(12)),
            _ => left,
        };
        // (opened from a mini bar: away from it, where it is)
        let (top, gap, left) = self.drop_from_mini(screen, size).unwrap_or((top, gap, left));
        self.drop_last = (top, gap, left);
        let mut p = self.make_panel(output, ns, Layer::Overlay, if top { Anchor::TOP | Anchor::LEFT } else { Anchor::BOTTOM | Anchor::LEFT }, size, (0, 0), KeyboardInteractivity::OnDemand);
        p.layer.set_exclusive_zone(-1);
        p.anim = if top { draw::Anim::Drop } else { draw::Anim::Slide };
        if top { p.layer.set_margin(gap, 0, 0, left); } else { p.layer.set_margin(0, 0, gap, left); }
        self.glass_at.insert(p.layer.wl_surface().id(), (left, if top { gap } else { -gap }));
        p.layer.commit();
        p
    }

    fn toggle_sys(&mut self, output: &wl_output::WlOutput, cx: f64) {
        if self.sysdrop.as_ref().is_some_and(|n| n.p.closing.is_none() && &n.p.output == output) { self.close_sys(); return; }
        if let Some(n) = &mut self.sysdrop { n.p.gone(); }
        self.sysdrop = None;
        self.close_hub(); self.close_launcher(); self.close_notes(); self.close_sound();
        let p = self.drop_panel(output, cx, "monolith-native-system", (sysdrop::W, sysdrop::H));
        self.sysdrop = Some(SysWin { p, hits: Vec::new(), hover: None });
    }

    fn close_sys(&mut self) {
        if let Some(n) = &mut self.sysdrop { if n.p.closing.is_none() { n.p.closing = Some(Instant::now()); n.hover = None; self.draw_sys(); } }
    }

    fn draw_sys(&mut self) {
        let _prof = prof::Span::new("draw_sys");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.sysdrop.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let _glass = match self.sysdrop.as_ref() { Some(x) => self.glass_for_h(&x.p.output, self.glass_at.get(&x.p.layer.wl_surface().id()).copied(), x.p.size.0 as f32, x.p.size.1), None => finish::GlassCtx };
        let Some(n) = &mut self.sysdrop else { return };
        if !n.p.configured { return; }
        n.p.first_draw();
        let progress = n.p.progress(hub::OPEN_MS, hub::CLOSE_MS);
        if n.p.closing.is_some() && progress <= 0.0 { n.p.gone(); self.sysdrop = None; return; }
        let sc = n.p.scale;
        let (w, h) = (sysdrop::W as i32 * sc, sysdrop::H as i32 * sc);
        let fx_anim = n.p.anim; let fade_a = n.p.alpha(); blur_follow(&mut n.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = n.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&n.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        n.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match n.p.fade.frame(canvas, w as usize, draw::fade_ms()) { Some(more) => { n.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &n.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        n.hits = sysdrop::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, &self.stats, n.hover);
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if n.p.fresh == 2 { n.p.fresh = 0; n.p.opened = Instant::now(); } draw::still_apply(&v, canvas, w as u32, h as u32, progress_now, fade_a, fx_anim, 1.0); n.p.still = Some(v); n.p.fade.reset(); } else { n.p.still = None; if still_mode == draw::Still::Paint { n.p.more = n.p.fade.present(canvas, w as usize, n.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150), draw::fade_ms()); } }
        }
        let s = n.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if n.p.more || n.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        n.p.shadow_frame(None, n.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { n.p.layer.commit(); }
    }

    // ── the helpers, the services ──

    /// Settings: the Quickshell shell's, as a helper; without one, this shell's own few
    fn open_settings(&mut self, output: &wl_output::WlOutput, section: &str) {
        prefs::SCREENS.store(self.bars.len().max(1), std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut l) = pages::SCREENS.lock() { *l = self.bars.iter().map(|b| (b.name.clone(), b.wall.size.0, b.wall.size.1)).collect(); }
        self.close_others("settings");
        self.show_settings(output, section);
    }

    /// every second: helpers reaped, the services helper kept, screen time, updates, the playlist
    fn services_tick(&mut self) {
        self.ticks += 1;
        // (the Frame style's border: its screens there once the bars are (at the start they weren't yet))
        if self.island.as_ref().is_some_and(|s| s.style == "frame") && self.frame_parts.len() < 3 * self.bars.iter().filter(|b| self.island.as_ref().is_some_and(|s| !s.hidden.contains(&b.name))).count() { self.frame_sync(); }
        // (the fonts let go when nothing new's been written for a while; made again when your font or
        // the style changed, and everything drawn again in them)
        self.painter.rest();
        if self.painter.fonts_changed() { self.redraw_bars(); self.draw_widgets(); if self.hub.is_some() { self.draw_hub(); } if self.launcher.is_some() { self.draw_launcher(); } if let Some(w) = &mut self.settings_win { w.st.chrome = None; } if self.settings_win.is_some() { self.draw_settings(); } }
        // (blur behind panels only while something shows through them: see blur_wanted)
        let blur = blur_wanted();
        // (mango: that blur and Desktop mode's windows are rules in its config)
        if mango::here() { niriconf::mango_sync(&settings::raw(), blur); }
        if blur != self.bar_blur {
            self.bar_blur = blur;
            for bar in &mut self.bars { bar.drawn.clear(); if let Some(d) = &mut bar.dock { d.drawn.clear(); } for m in &mut bar.minis { m.drawn.clear(); } }
            self.refresh();
        }
        // (Desktop mode on Hyprland: the first sync, and each app's window size noted)
        if hypr::here() {
            let v = prefs::load();
            if self.ticks == 3 { self.hyprdesk.sync(&v, &self.painter.colors, false); }
            // (a config reload it didn't hear of: the title bars set up again)
            if self.ticks % 4 == 0 && self.hyprdesk.bars_lost(&v) { self.hyprdesk.sync(&v, &self.painter.colors, true); }
            if let Some(sizes) = self.hyprdesk.note_sizes(&v) { settings::write("desktop.sizes", sizes); }
        }
        self.updates.tick();
        let screens: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect();
        self.playlist.tick(&screens, self.game.is_some());
        if self.ticks % 10 == 0 {
            let app = self.niri.apps().1.unwrap_or_default();
            let entries = &self.app_names;
            let name = |id: &str| entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(id)).map(|(_, n)| n.clone()).unwrap_or_else(|| id.to_string());
            self.wellbeing.tick(&app, self.wb_idle || self.lock.is_some(), &name);
        }
        if self.ticks % 60 == 0 { self.wellbeing.save(); }
        if self.ticks % 30 == 0 { self.nightlight.tick(self.status.weather.as_ref()); }
        // (Monolith's state folder: screen time, palettes; yours alone)
        if self.ticks == 1 { crate::secure::private_dir(std::path::Path::new(&format!("{}/.local/state/monolith", std::env::var("HOME").unwrap_or_default()))); }
        // (it was locked when the shell went away: locked again before anything else)
        if self.ticks == 1 && lock_marker().exists() && self.lock.is_none() { self.lock_quick(); }
        if self.ticks == 2 { self.quick_sync(); self.edge_sync(); }
        // (the side panel: its clock and the song's place move)
        if self.notelist.as_ref().is_some_and(|n| n.side && n.p.closing.is_none()) { self.draw_notes(); }
        // (Quick access's timer and usage: their numbers move every second)
        for qi in 0..self.quick.len() {
            let live = self.quick[qi].bar.as_ref().filter(|b| b.expanded).and_then(|b| self.quick_spec.tools.get(b.tool)).is_some_and(|t| t == "timer" || t == "usage");
            if live { self.draw_quick(qi); }
        }
        if self.ticks == 2 {
            let v: serde_json::Value = (*crate::settings::current()).clone();
            self.palette_key = helper::palette_key(&v);
            self.nightlight.tick(self.status.weather.as_ref());
            self.makepal.request();
            if niri_here() { self.screens_for_desk(); self.deskwin.settings(&v); self.desk_due(); }
        }
        // the equaliser back on at login, and EasyEffects started again if it went (as core/Eq.qml)
        if self.ticks == 3 || self.ticks % 30 == 0 {
            let first = self.ticks == 3;
            std::thread::spawn(move || {
                let e = mediapage::eq_read();
                if !e.enabled || e.missing == "app" { return; }
                let running = std::process::Command::new("pgrep").args(["-x", "easyeffects"]).stdout(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
                if first || !running { mediapage::eq_apply(&e); }
            });
        }
        // a recording that ended by itself
        if self.recording.as_mut().is_some_and(|(c, _)| !matches!(c.try_wait(), Ok(None))) { self.recording = None; self.draw_hub(); }
        if self.recording.is_some() && self.hub.is_some() { self.draw_hub(); }
    }

    // ── the taskbar, arranged ──

    fn redraw_bars(&mut self) { for b in &mut self.bars { b.drawn.clear(); } self.refresh(); }

    fn reload_pinned(&mut self) { (self.pinned, self.hidden_screens) = bar_settings(); self.redraw_bars(); }

    fn end_task_edit(&mut self) { self.task_edit = false; self.task_drag = None; self.task_press = None; self.task_offs.clear(); self.redraw_bars(); }

    /// an app picked in the launcher (the taskbar's +): pinned at the end
    fn pin_entry(&mut self, e: &launcher::Entry) {
        self.pin_pick = false;
        if e.id.is_empty() || self.pinned.iter().any(|(id, _)| id == &e.id) { return; }
        let (id, name, icon) = (e.id.clone(), e.name.clone(), e.icon.clone());
        pinned_edit(|l| l.push(serde_json::json!({ "id": id, "name": name, "icon": icon })));
        self.reload_pinned();
    }

    /// a taskbar app clicked: its windows (deskwin.rs: minimise, the next one), else started
    fn task_activate(&mut self, i: usize) {
        let b = self.bottom();
        let Some(a) = b.apps.get(i).cloned() else { return };
        if niri_here() && (self.deskwin.activate(&a.id) || self.niri.apps().0.iter().find(|o| deskwin::DeskWin::same_app(o, &a.id)).is_some_and(|o| { let o = o.clone(); self.deskwin.activate(&o) })) { return; }
        if hypr::here() && hyprdesk::want(&prefs::load()).on && hyprdesk::activate(&a.id) { return; }
        match self.niri.window_of(&a.id) {
            Some(w) if hypr::here() => hypr::focus_window(w),
            Some(w) if mango::here() => mango::focus_window(w),
            _ => { launcher::start(&a.id); }
        }
    }

    /// each screen's logical size, for Desktop mode's windows
    fn screens_for_desk(&mut self) {
        let m = self.bars.iter().filter_map(|b| { let (w, h) = self.outputs.info(&b.output)?.logical_size?; Some((b.name.clone(), [w as f64, h as f64])) }).collect();
        self.deskwin.set_screens(m);
        // (each screen's working area, as far as the shell knows it: the screen less the bar's room;
        // niri's own word for it, when it has said, comes first)
        let areas = self.bars.iter().filter_map(|b| {
            let (w, h) = self.outputs.info(&b.output)?.logical_size?;
            let (dw, dh) = match b.kept { Some(("left" | "right", r)) => (r, 0), Some((_, r)) => (0, r), None => (0, 0) };
            Some((b.name.clone(), [(w - dw) as f64, (h - dh) as f64]))
        }).collect();
        self.deskwin.set_areas(areas);
    }

    /// Desktop mode's windows: their next timer, and the outline shown or gone
    fn desk_due(&mut self) {
        if niri_here() { self.screens_for_desk(); }
        if self.deskwin.preview_changed { self.deskwin.preview_changed = false; self.show_preview(); }
        let Some(next) = self.deskwin.tick() else { return };
        if let Some(t) = self.desk_timer.take() { self.handle.remove(t); }
        self.desk_timer = self.handle.insert_source(Timer::from_duration(next), |_, _, app: &mut App| {
            app.desk_timer = None;
            app.desk_due();
            TimeoutAction::Drop
        }).ok();
    }

    /// the outline of where a dragged window goes (TilePreview.qml): a card with the accent's edge
    fn show_preview(&mut self) {
        if let Some(mut p) = self.preview_win.take() { p.gone(); }
        let Some((out_name, r)) = self.deskwin.preview.clone() else { return };
        let Some(out) = self.bars.iter().find(|b| b.name == out_name).map(|b| b.output.clone()) else { return };
        let p = self.make_panel(&out, "monolith-native-tile-preview", Layer::Overlay, Anchor::TOP | Anchor::LEFT, (r[2].max(1.0) as u32, r[3].max(1.0) as u32), (0, 0), KeyboardInteractivity::None);
        p.layer.set_margin(r[1].round() as i32, 0, 0, r[0].round() as i32);
        p.layer.set_exclusive_zone(-1);
        if let Ok(region) = Region::new(&self.compositor) { p.layer.wl_surface().set_input_region(Some(region.wl_region())); }
        p.layer.commit();
        self.preview_win = Some(p);
    }

    fn draw_preview(&mut self) {
        let _prof = prof::Span::new("draw_preview");
        let Some(p) = &mut self.preview_win else { return };
        if !p.configured { return; }
        let sc = p.scale;
        let (pw, ph) = (p.size.0 as i32 * sc, p.size.1 as i32 * sc);
        if p.pool.len() < (pw * ph * 4) as usize { p.pool.resize((pw * ph * 4) as usize).ok(); }
        let Ok((buffer, canvas)) = p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, pw as u32, ph as u32) {
            let s = sc as f32;
            let r = 16.0 * s;
            let mut a = self.painter.colors.accent; a.set_alpha(0.9);
            draw::Painter::pill(&mut pm, 0.0, 0.0, pw as f32, ph as f32, r, a);
            notify::clear_inside(&mut pm, 2.0 * s, 2.0 * s, pw as f32 - 4.0 * s, ph as f32 - 4.0 * s, r - 2.0 * s);
            let mut f = self.painter.colors.card(); f.set_alpha(0.35);
            draw::Painter::pill(&mut pm, 2.0 * s, 2.0 * s, pw as f32 - 4.0 * s, ph as f32 - 4.0 * s, r - 2.0 * s, f);
        }
        let surf = p.layer.wl_surface();
        surf.set_buffer_scale(sc);
        surf.damage_buffer(0, 0, pw, ph);
        if buffer.attach_to(surf).is_ok() { p.layer.commit(); }
    }

    /// the weather's place: a city by name (Open-Meteo's geocoding, its first match), or (None) from
    /// your connection (ipwho.is): on a thread, said when found
    fn find_place(&mut self, city: Option<String>) {
        // (as General.qml did: a name's matches are listed to pick from, the connection's place is taken)
        let say = |t: &str| { if let Ok(mut s) = pages::PLACE_SAID.lock() { *s = t.to_string(); } };
        if city.as_ref().is_some_and(|q| q.trim().is_empty()) { return; }
        say("Looking…");
        if let Ok(mut f) = pages::FOUND.lock() { f.clear(); }
        std::thread::spawn(move || {
            let say = |t: &str| { if let Ok(mut s) = pages::PLACE_SAID.lock() { *s = t.to_string(); } };
            let url = match &city {
                Some(q) => {
                    let enc: String = q.trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
                    format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language=en&name={enc}")
                }
                None => "https://ipwho.is/?fields=city,latitude,longitude,timezone".to_string(),
            };
            let out = std::process::Command::new("curl").args(["-sf", "--proto", "=https", "--tlsv1.2", "--max-time", "10", &url]).output().map(|o| o.stdout).unwrap_or_default();
            let v: serde_json::Value = serde_json::from_slice(&out).unwrap_or_default();
            if city.is_some() {
                let found: Vec<(String, serde_json::Value)> = v["results"].as_array().into_iter().flatten().map(|r| {
                    let label = [r["name"].as_str(), r["admin1"].as_str(), r["country"].as_str()].into_iter().flatten().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
                    (label, serde_json::json!({ "city": r["name"], "latitude": r["latitude"], "longitude": r["longitude"], "timezone": r["timezone"].as_str().unwrap_or("auto") }))
                }).collect();
                say(if found.is_empty() { "Nothing found" } else { "" });
                if let Ok(mut f) = pages::FOUND.lock() { *f = found; }
            } else if v.get("latitude").is_some_and(|x| !x.is_null()) {
                settings::write("weather.location", serde_json::json!({ "city": v["city"].as_str().unwrap_or(""), "latitude": v["latitude"], "longitude": v["longitude"], "timezone": v["timezone"]["id"].as_str().unwrap_or("auto") }));
                say("");
            } else { say("Couldn't find it"); }
            pages::redraw();
        });
        self.draw_settings();
    }

    /// a screen recording: an area picked (slurp), then wf-recorder to ~/Videos/Recordings; again: stopped
    fn toggle_recording(&mut self) {
        if let Some((c, _)) = &self.recording { unsafe { libc::kill(c.id() as i32, libc::SIGINT); } return; }
        // (not recording: the capture menu, set to video, once the control center is gone)
        self.close_hub();
        self.capture_after_delay(true);
    }

    // ── polkit ──

    fn polkit_event(&mut self, e: polkit::Ev) {
        match e {
            polkit::Ev::Begin { cookie, action, message, user, reply } => {
                self.polkit.waiting.push_back(polkit::Request { cookie, action, message, user, reply });
                self.polkit_next();
            }
            polkit::Ev::Cancel(cookie) => {
                if self.polkit.now.as_ref().is_some_and(|r| r.cookie == cookie) { self.polkit_finish(false); }
                else { self.polkit.waiting.retain(|r| r.cookie != cookie); }
            }
            polkit::Ev::Done { cookie, result } => {
                if !self.polkit.now.as_ref().is_some_and(|r| r.cookie == cookie) { return; }
                self.polkit.busy = false;
                match result {
                    Ok(()) => self.polkit_finish(true),
                    Err(m) => { self.polkit.error = m; crate::secure::wipe(&mut self.polkit.typed); self.polkit.shake = Some(Instant::now()); self.draw_polkit(); }
                }
            }
        }
    }

    /// the next request shown (when none is)
    fn polkit_next(&mut self) {
        if self.polkit.now.is_some() { return; }
        let Some(r) = self.polkit.waiting.pop_front() else { return };
        self.polkit.now = Some(r);
        self.polkit.typed.clear();
        self.polkit.error.clear();
        self.polkit.busy = false;
        let Some(out) = self.focused_output() else { return };
        let h = polkit::height(&mut self.painter, &self.polkit);
        let p = self.make_panel(&out, "monolith-native-polkit", Layer::Overlay, Anchor::empty(), (polkit::W, h), (0, 0), KeyboardInteractivity::Exclusive);
        p.layer.set_exclusive_zone(-1);
        p.layer.commit();
        self.polkit_win = Some(PolkitWin { p, hits: Vec::new(), hover: None });
    }

    /// answered (or not): polkit told, the dialog gone, the next one
    fn polkit_finish(&mut self, ok: bool) {
        if let Some(r) = self.polkit.now.take() { let _ = r.reply.try_send(ok); }
        crate::secure::wipe(&mut self.polkit.typed);
        if let Some(w) = &mut self.polkit_win { w.p.gone(); }
        self.polkit_win = None;
        self.polkit_next();
    }

    fn polkit_submit(&mut self) {
        if self.polkit.busy || self.polkit.typed.is_empty() { return; }
        let Some(r) = &self.polkit.now else { return };
        self.polkit.busy = true;
        self.polkit.error.clear();
        polkit::check(r.user.clone(), r.cookie.clone(), std::mem::take(&mut self.polkit.typed), self.polkit_tx.clone());
        self.draw_polkit();
    }

    fn draw_polkit(&mut self) {
        let _prof = prof::Span::new("draw_polkit");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.polkit_win.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let want = polkit::height(&mut self.painter, &self.polkit);
        let Some(w) = &mut self.polkit_win else { return };
        if !w.p.configured { return; }
        if want != w.p.size.1 { w.p.size.1 = want; w.p.configured = false; w.p.layer.set_size(polkit::W, want); w.p.layer.commit(); return; }
        let sc = w.p.scale;
        let (pw, ph) = (polkit::W as i32 * sc, want as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize * 2).ok(); }
        w.p.first_draw();
        let progress = w.p.progress(hub::OPEN_MS, hub::CLOSE_MS);
        let fx_anim = w.p.anim.or_fade(); let fade_a = w.p.alpha(); blur_follow(&mut w.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&w.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        w.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match w.p.fade.frame(canvas, pw as usize, draw::fade_ms()) { Some(more) => { w.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &w.p.still { draw::still_apply(v, canvas, pw as u32, ph as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        w.hits = polkit::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, progress, &self.polkit, w.hover);
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if w.p.fresh == 2 { w.p.fresh = 0; w.p.opened = Instant::now(); } draw::still_apply(&v, canvas, pw as u32, ph as u32, progress_now, fade_a, fx_anim, 1.0); w.p.still = Some(v); w.p.fade.reset(); } else { w.p.still = None; if still_mode == draw::Still::Paint { w.p.more = w.p.fade.present(canvas, pw as usize, !draw::no_fade() && (w.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150)), draw::fade_ms()); } }
        }
        let s = w.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        let shaking = self.polkit.shake.is_some_and(|t| t.elapsed().as_secs_f32() < 0.45);
        if w.p.more || progress < 1.0 || shaking { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { w.p.layer.commit(); }
    }

    fn polkit_key(&mut self, e: &KeyEvent) {
        match e.keysym {
            Keysym::Escape => { self.polkit_finish(false); return; }
            Keysym::Return | Keysym::KP_Enter => { self.polkit_submit(); return; }
            // (a password: select all, paste, delete; never copied)
            _ => { if !self.polkit.busy { typed::edit(&mut self.polkit.typed, e.keysym, e.utf8.as_deref(), self.ctrl, self.mods4[3], Some('•'), 512); } }
        }
        self.draw_polkit();
    }

    // ── the bell's list ──

    fn toggle_notes(&mut self, output: &wl_output::WlOutput, bell_x: f64) {
        if self.notelist.as_ref().is_some_and(|n| n.p.closing.is_none() && &n.p.output == output && !n.side) { self.close_notes(); return; }
        if let Some(n) = &mut self.notelist { n.p.gone(); }
        self.notelist = None;
        self.close_hub(); self.close_launcher();
        let hs = self.history.clone();
        let h = notelist::height(&mut self.painter, &hs);
        self.close_sys(); self.close_sound();
        let p = self.drop_panel(output, bell_x, "monolith-native-notifications-list", (notelist::W, h));
        // (as drop_panel placed it)
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((1920, 1080));
        let _ = screen;
        let (top, gap, left) = self.drop_last;
        notelist::reset();
        self.notelist = Some(NoteListWin { p, hits: Vec::new(), hover: None, scroll: 0.0, glide: draw::Glide::default(), left, gap, top, shown: (h as f32, 0.0), side: false, side_top: None });
    }

    fn close_notes(&mut self) {
        if let Some(n) = &mut self.notelist { if n.p.closing.is_none() { n.p.closing = Some(Instant::now()); n.hover = None; self.draw_notes(); } }
    }

    fn draw_notes(&mut self) {
        let _prof = prof::Span::new("draw_notes");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.notelist.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        if self.notelist.as_ref().is_some_and(|n| n.side) { self.draw_side(); return; }
        let hs = self.history.clone();
        let want = notelist::height(&mut self.painter, &hs);
        let max = notelist::max_scroll(&mut self.painter, &hs);
        let Some(n) = &mut self.notelist else { return };
        if !n.p.configured { return; }
        n.p.first_draw();
        let progress = n.p.progress(hub::OPEN_MS, hub::CLOSE_MS);
        if n.p.closing.is_some() && progress <= 0.0 { n.p.gone(); self.notelist = None; return; }
        // (one came or went: the list grows first, drawn once it has; shorter only once everything
        // on it has settled, its card easing to its new height meanwhile)
        let (ph, busy) = notelist::tick(want as f32, &hs);
        let surf = if busy { want.max(n.p.size.1) } else { want };
        if surf != n.p.size.1 && !panel_size(&mut n.p, (notelist::W, surf)) { return; }
        let want = surf;
        n.scroll = n.scroll.min(max);
        // (drawn where it's gliding to; moved some other way, there at once)
        if (n.glide.to - n.scroll).abs() > 0.01 { n.glide.go(n.scroll, false); }
        let scroll_now = n.glide.now();
        let sc = n.p.scale;
        let (w, h) = (notelist::W as i32 * sc, want as i32 * sc);
        if n.p.pool.len() < (w * h * 4) as usize { n.p.pool.resize((w * h * 4) as usize * 2).ok(); }
        let fx_anim = n.p.anim; let fade_a = n.p.alpha(); blur_follow(&mut n.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = n.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&n.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        n.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match n.p.fade.frame(canvas, w as usize, draw::fade_ms()) { Some(more) => { n.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &n.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        // (its card as tall as it is now, at the edge the surface hangs from)
        let ph_px = ((ph * sc as f32).round() as i32).clamp(1, h);
        let oy_px = if n.top { 0 } else { h - ph_px };
        canvas.fill(0);
        let oy = oy_px as f32 / sc as f32;
        n.shown = (ph_px as f32 / sc as f32, oy);
        // (Fluid: its cards feel the pointer)
        let _ptr = draw::pointer_ctx(n.p.layer.wl_surface().id().protocol_id(), sc as f32, (0.0, oy));
        n.hits = notelist::paint(&mut self.painter, &mut canvas[(oy_px * w * 4) as usize..((oy_px + ph_px) * w * 4) as usize], w as u32, ph_px as u32, sc as f32, progress, &hs, self.dnd, n.hover.as_ref(), scroll_now, false)
            .into_iter().map(|(x, y, ww, hh, hit)| (x, y + oy, ww, hh, hit)).collect();
        // (the blur behind it follows the card while it's not as tall as its surface)
        if ph_px != h && progress >= 0.999 {
            if let (Some(b), Ok(region)) = (&n.p.blur, Region::new(&self.compositor)) {
                let r = draw::corner_now(n.p.blur_r as f32, notelist::W as f32, ph).round() as i32;
                for (x, y, ww, hh) in hub::blur_rects(notelist::W as i32, ph.round() as i32, r) { region.add(x, oy.round() as i32 + y, ww, hh); }
                b.set_blur_region(Some(region.wl_region()));
                n.p.blur_state = 1;
            }
        }
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if n.p.fresh == 2 { n.p.fresh = 0; n.p.opened = Instant::now(); } draw::still_apply(&v, canvas, w as u32, h as u32, progress_now, fade_a, fx_anim, 1.0); n.p.still = Some(v); n.p.fade.reset(); } else { n.p.still = None; n.p.fade.reset(); }
        }
        let s = n.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        // (cards still moving, the card still easing to its height, or the surface taller than it
        // needs to be now: a frame more. Without the card's own easing here, a list that had
        // grown stopped a few pixels short, its surface and shadow already at the full height)
        let settle = busy || notelist::moving() || n.glide.moving() || notelist::height(&mut self.painter, &hs) != n.p.size.1;
        if n.p.more || n.p.closing.is_some() || progress < 1.0 || settle || draw::jiggling() { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        // (its shadow under its card as tall as it's drawn: easing to a shorter list the surface
        // stays as tall as it was for a moment, and the shadow stood out under the card)
        let card = (n.shown.0 < n.p.size.1 as f32 - 0.5).then(|| (0.0, n.shown.1, n.p.size.0 as f32, n.shown.0));
        n.p.shadow_frame(card, n.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { n.p.layer.commit(); }
    }

    // ── the side panel (sidepanel.rs) ──

    /// Mod+V: the side panel on this screen, or away when it's open there
    fn toggle_side(&mut self, output: &wl_output::WlOutput) {
        if self.notelist.as_ref().is_some_and(|n| n.p.closing.is_none() && &n.p.output == output && n.side) { self.close_notes(); return; }
        if let Some(n) = &mut self.notelist { n.p.gone(); }
        self.notelist = None;
        self.close_hub(); self.close_launcher(); self.close_sys(); self.close_sound();
        let screen = self.outputs.info(output).and_then(|i| i.logical_size).map(|(w, h)| (w.max(1) as u32, h.max(1) as u32))
            .or_else(|| self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size)).unwrap_or((1920, 1080));
        // (clear of the bar: under it at the top, over it at the bottom, beside it down the right)
        let (top_gap, bottom_gap, right) = match self.island.as_ref() {
            Some(s) if s.side == 2 => (12, 12, s.reserve() + 6),
            Some(s) if s.side != 0 => (12, 12, 10),
            Some(s) if s.low() => (12, s.reserve() + 4, 10),
            Some(s) => (s.reserve() + 4, 12, 10),
            None => (12, 12, 10),
        };
        let h = (screen.1 as i32 - top_gap - bottom_gap).max(420) as u32;
        let mut p = self.make_panel(output, "monolith-native-sidebar", Layer::Overlay, Anchor::TOP | Anchor::RIGHT, (sidepanel::W, h), (top_gap, right), KeyboardInteractivity::OnDemand);
        p.layer.set_exclusive_zone(-1);
        p.anim = draw::Anim::Side;
        let left = screen.0 as i32 - sidepanel::W as i32 - right;
        self.glass_at.insert(p.layer.wl_surface().id(), (left, top_gap));
        p.layer.commit();
        notelist::reset();
        self.notelist = Some(NoteListWin { p, hits: Vec::new(), hover: None, scroll: 0.0, glide: draw::Glide::default(), left, gap: top_gap, top: true, shown: (0.0, 0.0), side: true, side_top: None });
        let shown = self.media_shown; self.media_feed_sync(shown);
    }

    /// how far the notifications can scroll in the window open (the bell's list or the side panel's)
    fn notes_max_scroll(&mut self) -> f32 {
        let hs = self.history.clone();
        match self.notelist.as_ref().filter(|n| n.side).map(|n| n.p.size.1 as f32 - sidepanel::lay(!self.media.title.is_empty()).list) {
            Some(lh) => notelist::max_scroll_in(&mut self.painter, &hs, lh),
            None => notelist::max_scroll(&mut self.painter, &hs),
        }
    }

    fn draw_side(&mut self) {
        let _prof = prof::Span::new("draw_side");
        let hs = self.history.clone();
        let max = self.notes_max_scroll();
        let vol = self.status.volume.map(|(v, m)| if m { 0.0 } else { v }).unwrap_or(0.0);
        let media_now = if self.media.playing { let at = self.media.pos + self.media_at.elapsed().as_secs_f64(); widgets::Media { pos: if self.media.len > 0.0 { at.min(self.media.len) } else { at }, ..self.media.clone() } } else { self.media.clone() };
        let Some(n) = &mut self.notelist else { return };
        if !n.p.configured { return; }
        n.p.first_draw();
        let progress = n.p.progress(hub::OPEN_MS, hub::CLOSE_MS);
        if n.p.closing.is_some() && progress <= 0.0 { n.p.gone(); self.notelist = None; let shown = self.media_shown; self.media_feed_sync(shown); return; }
        let sc = n.p.scale;
        let (wl, hl) = (sidepanel::W as f32, n.p.size.1 as f32);
        let (w, h) = (sidepanel::W as i32 * sc, n.p.size.1 as i32 * sc);
        let need = (w * h * 4) as usize;
        if n.p.pool.len() < need { n.p.pool.resize(need * 2).ok(); }
        let fx_anim = n.p.anim; let fade_a = n.p.alpha(); blur_follow(&mut n.p, &self.compositor, progress, fade_a, fx_anim);
        let (_, busy) = notelist::tick(0.0, &hs);
        n.scroll = n.scroll.min(max);
        if (n.glide.to - n.scroll).abs() > 0.01 { n.glide.go(n.scroll, false); }
        let scroll_now = n.glide.now();
        // (on its way in or out: the picture it had open, moved; open: drawn as it is now)
        let moving_in = progress < 0.999 && n.p.still.is_some();
        let Ok((buffer, canvas)) = n.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        if moving_in {
            if let Some(v) = &n.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, sc as f32); }
        } else {
            let lay = sidepanel::lay(!media_now.title.is_empty());
            let hover_b = match &n.hover { Some(notelist::Hit::Media(b)) => Some(*b), _ => None };
            let ctx = widgets::Ctx { fp: Default::default(), sys: sys_of(&self.stats), weather: self.status.weather.as_ref(), feed: &hs, editing: false, frost: n.p.blur.is_some(), hold: None, media: &media_now, art: self.media_art.as_ref().map(|a| &a.1), hover: hover_b, notes: hs.len(), volume: vol, avatar: self.avatar.as_ref(), lyrics: None, levels: &[] };
            let key = sidepanel::top_key(&media_now, ctx.art, ctx.weather, n.hover.as_ref(), sc as f32, n.p.size.1) + &format!("|{:?}|{:?}|{}|{}", self.painter.colors.accent, self.painter.colors.text, draw::style_now()["id"].as_str().unwrap_or(""), finish::glass_stamp());
            // (Fluid: the cards feel the pointer, so they're drawn every frame; the faces on them
            // and the background are kept in sidepanel.rs, so that's a few bubbles and three copies)
            let jelly = draw::look().blobs && draw::animations_on();
            let sid = n.p.layer.wl_surface().id().protocol_id();
            if jelly || n.side_top.as_ref().is_none_or(|t| t.0 != key) {
                let _ptr = draw::pointer_ctx(sid, sc as f32, (0.0, 0.0));
                let mut top = n.side_top.take().map(|t| t.1).filter(|t| t.len() == need).unwrap_or_else(|| vec![0u8; need]);
                let hits = sidepanel::paint_top(&mut self.painter, &mut top, w as u32, h as u32, sc as f32, &ctx, &key);
                n.side_top = Some((key, top, hits));
            }
            let Some((_, top, top_hits)) = &n.side_top else { return };
            canvas[..need].copy_from_slice(&top[..need]);
            // (the notifications under the rest: the bell's list without its card)
            let ly_px = ((lay.list * sc as f32).round() as i32).clamp(0, h - 1);
            let ly = ly_px as f32 / sc as f32;
            n.shown = (hl - ly, ly);
            let mut hits: Vec<(f32, f32, f32, f32, notelist::Hit)> = top_hits.clone();
            let _ptr = draw::pointer_ctx(sid, sc as f32, (0.0, ly));
            hits.extend(notelist::paint(&mut self.painter, &mut canvas[(ly_px * w * 4) as usize..need], w as u32, (h - ly_px) as u32, sc as f32, 1.0, &hs, self.dnd, n.hover.as_ref(), scroll_now, true)
                .into_iter().map(|(x, y, ww, hh, hit)| (x, y + ly, ww, hh, hit)));
            n.hits = hits;
            let open = canvas[..need].to_vec();
            if progress < 0.999 {
                if n.p.fresh == 2 { n.p.fresh = 0; n.p.opened = Instant::now(); }
                draw::still_apply(&open, canvas, w as u32, h as u32, progress, fade_a, fx_anim, sc as f32);
            }
            n.p.still = Some(open);
        }
        let _ = wl;
        let s = n.p.layer.wl_surface().clone();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if n.p.closing.is_some() || progress < 1.0 || busy || notelist::moving() || n.glide.moving() || draw::jiggling() { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        n.p.shadow_frame(None, n.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(&s).is_ok() { n.p.layer.commit(); }
        let _ = hl;
    }

    fn press_notes(&mut self, hit: notelist::Hit) {
        match hit {
            notelist::Hit::Media(which) => {
                hub::act("playerctl", vec![["previous", "play-pause", "next"][(which as usize).min(2)].into()]);
                if which == faces::PLAY { self.media.playing = !self.media.playing; self.draw_widgets(); }
            }
            notelist::Hit::Dnd => { let on = !self.dnd; self.set_dnd(on); settings::write("notifications.dnd", on.into()); }
            notelist::Hit::Clear => { self.clear_notes(); return; }
            notelist::Hit::Close(id) => { self.history.retain(|n| n.id != id); self.drop_note(id, 2); }
            notelist::Hit::Card(id) => {
                let has_default = self.history.iter().find(|n| n.id == id).is_some_and(|n| n.actions.iter().any(|a| a.0 == "default"));
                if let (Some(b), true) = (&self.bus, has_default) { notify::invoked(b, id, "default"); }
                self.history.retain(|n| n.id != id);
                self.drop_note(id, 2);
            }
            notelist::Hit::Action(id, key) => {
                if let Some(b) = &self.bus { notify::invoked(b, id, &key); }
                self.history.retain(|n| n.id != id);
                self.drop_note(id, 2);
            }
        }
        self.draw_notes();
        self.draw_widgets();
        self.refresh();
    }

    fn set_dnd(&mut self, on: bool) {
        self.dnd = on;
        if on { self.notes.retain(|n| n.critical); }
        self.draw_popups();
        self.draw_hub();
    }

    // ── settings ──

    fn toggle_settings(&mut self, output: &wl_output::WlOutput) {
        if self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { self.close_settings(); return; }
        self.show_settings(output, "");
    }

    // ── switching workspaces: the effect over the switch (wsfx.rs) ──

    /// the wallpapers made ahead for a style that uses them, once the settings change (so the
    /// first switch isn't late: a big picture takes a moment to read)
    fn ws_prepare(&mut self) {
        let stamp = wall::stamp();
        if stamp == self.ws_stamp { return; }
        self.ws_stamp = stamp;
        let (style, _, _) = wsfx::setting();
        match wsfx::kind_of(&style, ws_own()) {
            Some(k) if k.uses_cover(ws_own()) => {
                let screens: Vec<(String, u32, u32)> = self.bars.iter().filter_map(|b| { let (w, h) = self.outputs.info(&b.output)?.logical_size?; Some((b.name.clone(), w as u32 * b.scale as u32, h as u32 * b.scale as u32)) }).collect();
                for (n, w, h) in screens { let (cw, ch) = self.ws_px(k, w, h); self.ws_covers.get(&n, cw, ch); }
            }
            _ => self.ws_covers.clear(),
        }
    }

    fn ws_switched(&mut self) {
        self.ws_prepare();
        let changed = self.ws_seen.changed(&self.niri.workspaces);
        if changed.is_empty() { return; }
        sounds::ambient("workspace");
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("workspace switch: {changed:?} style {:?}", wsfx::setting()); }
        let (style, speed, _) = wsfx::setting();
        let Some(kind) = wsfx::kind_of(&style, ws_own()) else { self.ws_covers.clear(); return; };
        let covered = kind.uses_cover(ws_own());
        if !covered { self.ws_covers.clear(); }
        let ms = wsfx::ms_of(kind, &speed);
        for (screen, dir) in changed {
            let Some(b) = self.bars.iter().find(|b| b.name == screen) else { continue };
            let seed = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) % 9700) as f32 / 100.0 + dir;
            if let Some(a) = self.ws_anims.iter_mut().find(|a| a.name == screen) { a.start = Instant::now(); a.kind = kind; a.ms = ms; a.dir = dir; a.seed = seed; continue; }
            // (the wallpaper ready before it shows: made now for the first switch, kept after)
            if covered {
                let (w, h) = self.outputs.info(&b.output).and_then(|i| i.logical_size).map(|(w, h)| (w as u32 * b.scale as u32, h as u32 * b.scale as u32)).unwrap_or((1920, 1080));
                let (cw, ch) = self.ws_px(kind, w, h);
                if self.ws_covers.get(&screen, cw, ch).is_none() { continue; }
            }
            let surface = self.compositor.create_surface(&self.qh);
            if let Ok(r) = Region::new(&self.compositor) { surface.set_input_region(Some(r.wl_region())); }
            let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Top, Some("monolith-native-wsfx"), Some(&b.output));
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            let viewport = self.viewporter.get().ok().map(|v| v.get_viewport(layer.wl_surface(), &self.qh, ()));
            layer.commit();
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("workspace effect {kind:?} on {screen} for {ms} ms"); }
            self.ws_anims.push(WsAnim { name: screen.clone(), layer, pool: None, size: (0, 0), scale: b.scale, configured: false, start: Instant::now(), ms, kind, dir, seed, viewport });
        }
        // (its frames come when the compositor asks for the next one (redraw_surface); this only
        // takes away the ones that are over on a screen that asks for none, say one turned off)
        if !self.ws_ticking && !self.ws_anims.is_empty() {
            self.ws_ticking = true;
            let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(100)), |_, _, app: &mut App| {
                app.ws_anims.retain(|a| a.start.elapsed().as_millis() < a.ms as u128 + 300);
                if app.ws_anims.is_empty() { app.ws_ticking = false; calloop::timer::TimeoutAction::Drop } else { calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(100)) }
            });
        }
    }

    /// the size an effect is drawn at on a screen `w` × `h` pixels (smaller, without a viewporter: as big)
    fn ws_px(&self, kind: wsfx::Kind, w: u32, h: u32) -> (u32, u32) {
        let f = if self.viewporter.get().is_ok() { wsfx::shrink(kind, w, h, kind.uses_cover(ws_own())) } else { 1.0 };
        (((w as f32 * f).round() as u32).max(1), ((h as f32 * f).round() as u32).max(1))
    }

    /// a frame of each effect playing; those that are over go
    /// where each screen's bar, dock and mini bars are (logical: x, y, w, h, corner)
    fn bar_boxes(&self) -> Vec<(String, Vec<(f32, f32, f32, f32, f32)>)> {
        (0..self.bars.len()).map(|i| {
            let b = &self.bars[i];
            let (sw, sh) = (b.wall.size.0 as f32, b.wall.size.1 as f32);
            let mut l = Vec::new();
            match &self.island {
                None => {}
                Some(sp) => {
                    if !b.hidden && b.configured { let hh = sp.height as f32; let r = sp.place(sw, sh, b.width as f32); l.push((r[0], r[1], r[2], r[3], (hh / 2.0).min(16.0))); }
                    if let Some(d) = b.dock.as_ref().filter(|d| d.configured && !d.hidden) {
                        let (cw, ch) = if d.vert { (d.cap.1 as f32, d.cap.0 as f32) } else { (d.cap.0 as f32, d.cap.1 as f32) };
                        let (dw, dh) = (d.size.0 as f32, d.size.1 as f32);
                        let r = (cw.min(ch) / 2.0).min(22.0);
                        // (where the dock is on its way in or out: the hole at its resting place stayed
                        // behind as it slid away, a dark capsule in the effect until it was all gone)
                        let k = d.show.now() as f32;
                        let travel = ((if d.vert { dw } else { dh }) + 8.0) * (1.0 - k);
                        if k > 0.02 {
                            l.push(match self.dock_spec.edge.as_str() {
                                "top" => ((sw - cw) / 2.0, dh - ch - travel, cw, ch, r),
                                "left" => (dw - cw - travel, (sh - ch) / 2.0, cw, ch, r),
                                "right" => (sw - dw + travel, (sh - ch) / 2.0, cw, ch, r),
                                _ => ((sw - cw) / 2.0, sh - dh + travel, cw, ch, r),
                            });
                        }
                    }
                }
            }
            for m in &b.minis {
                if !m.shown || m.tucked || !m.configured { continue; }
                l.push((m.at.0 as f32, m.at.1 as f32, m.size.0 as f32, m.size.1 as f32, m.size.0.min(m.size.1) as f32 / 2.0));
            }
            (b.name.clone(), l)
        }).collect()
    }

    fn draw_ws(&mut self) { self.draw_ws_on(None) }
    /// a frame of each effect playing (or the one on `only`, whose frame the compositor asked for)
    fn draw_ws_on(&mut self, only: Option<&wl_surface::WlSurface>) {
        let _prof = prof::Span::new("draw_ws");
        let holes_by = self.bar_boxes();
        self.ws_anims.retain(|a| a.start.elapsed().as_millis() < a.ms as u128 + 40);
        let dims: Vec<(u32, u32)> = self.ws_anims.iter().map(|a| { let (w, h) = (a.size.0 * a.scale as u32, a.size.1 * a.scale as u32); if a.viewport.is_some() { self.ws_px(a.kind, w, h) } else { (w, h) } }).collect();
        for (a, (bw, bh)) in self.ws_anims.iter_mut().zip(dims) {
            if !a.configured || a.size.0 == 0 { continue; }
            if only.is_some_and(|o| a.layer.wl_surface() != o) { continue; }
            let (w, h) = (bw as i32, bh as i32);
            if a.pool.is_none() { a.pool = SlotPool::new((w * h * 4) as usize * 3, &self.shm).ok(); }
            let Some(pool) = &mut a.pool else { continue };
            let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            let el = a.start.elapsed().as_secs_f32() * 1000.0;
            let cover = if a.kind.uses_cover(ws_own()) { self.ws_covers.peek(&a.name) } else { None };
            // (the bar, the dock and the mini bars on this screen stay on top)
            let k = w as f32 / a.size.0.max(1) as f32;
            let holes: Vec<(f32, f32, f32, f32, f32)> = holes_by.iter().find(|(n, _)| *n == a.name).map(|(_, l)| l.iter().map(|h| (h.0 * k, h.1 * k, h.2 * k, h.3 * k, h.4 * k)).collect()).unwrap_or_default();
            let cover = cover.filter(|c| c.width() == w as u32 && c.height() == h as u32);
            wsfx::paint(canvas, w as u32, h as u32, a.kind, el / a.ms.max(1) as f32, el, a.dir, a.seed, cover, &self.painter.colors, &holes, k);
            let s = a.layer.wl_surface();
            match &a.viewport {
                Some(v) => { s.set_buffer_scale(1); v.set_destination(a.size.0 as i32, a.size.1 as i32); }
                None => s.set_buffer_scale(a.scale),
            }
            s.damage_buffer(0, 0, w, h);
            // (the next frame when the screen's ready for it, at its own rate)
            s.frame(&self.qh, FrameCallbackData(s.clone()));
            if buffer.attach_to(s).is_ok() { a.layer.commit(); }
        }
        #[cfg(target_env = "gnu")]
        if self.ws_anims.is_empty() { unsafe { libc::malloc_trim(0); } }
    }

    // ── arranging the widgets ──

    fn start_widedit(&mut self, lock: bool) {
        // (one still fading away: gone at once, this is a new one)
        if self.widedit.as_ref().is_some_and(|w| w.closing) { self.widedit = None; widgets::forget_shadows(); }
        if self.widedit.is_some() { self.close_widedit(true); return; }
        self.close_hub(); self.close_launcher(); self.close_settings(); self.close_appimages();
        let focused = self.focused_output().and_then(|o| self.bars.iter().find(|b| b.output == o).map(|b| b.name.clone())).or_else(|| self.bars.first().map(|b| b.name.clone())).unwrap_or_default();
        let screens: Vec<(String, (f32, f32))> = self.bars.iter().filter_map(|b| { let (w, h) = self.outputs.info(&b.output)?.logical_size?; Some((b.name.clone(), (w as f32, h as f32))) }).collect();
        let mut surfs = Vec::new();
        for b in &self.bars {
            let surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-widgets"), Some(&b.output));
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(if b.name == focused { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None });
            layer.commit();
            surfs.push(WSurf { name: b.name.clone(), layer, pool: None, bufs: Vec::new(), stage: widpaint::Stage::new(), size: (0, 0), scale: b.scale, configured: false, hits: Vec::new(), dirty: true, anim: false });
        }
        self.widedit = Some(WEditWin { live: Default::default(), e: widedit::Edit::new(screens, focused, lock), surfs, last: String::new(), picking: false, closing: false, shut_at: None, fading: false });
        // (the desktop's own widgets away meanwhile: the editor draws the ones being arranged)
        self.widget_specs.clear();
        self.place_widgets();
    }

    /// the screens whose editor changed (None: all of them), drawn
    fn widedit_dirty(&mut self, names: Option<&[&str]>) {
        let Some(we) = &mut self.widedit else { return };
        for sf in &mut we.surfs { if names.is_none_or(|n| n.contains(&sf.name.as_str())) { sf.dirty = true; } }
        self.draw_widedit();
    }

    /// the editor's screens that changed, each at most once a frame. Every pointer move drew every
    /// screen in full (4-14 ms each): a fast mouse asked for many a frame, and dragging lagged.
    /// Now a frame draws only what changed on it (widpaint::Stage) into a buffer that still holds
    /// the rest, and tells the compositor only that part: something popping in or gliding costs
    /// a fraction of a millisecond whatever the screen's size, so it moves at the screen's own rate
    fn draw_widedit(&mut self) { self.draw_widedit_on(None) }
    fn draw_widedit_on(&mut self, only: Option<&wl_surface::WlSurface>) {
        let _prof = prof::Span::new("draw_widedit");
        let ready: Vec<wl_surface::WlSurface> = self.widedit.as_ref().map(|we| we.surfs.iter().filter(|sf| (sf.dirty || sf.anim) && sf.configured && sf.size.0 > 0 && only.is_none_or(|o| sf.layer.wl_surface() == o)).map(|sf| sf.layer.wl_surface().clone()).collect()).unwrap_or_default();
        let go: Vec<wl_surface::WlSurface> = ready.into_iter().filter(|s| !self.hold(s)).collect();
        if go.is_empty() { return; }
        let line = self.lyric_now();
        let Some(we) = &mut self.widedit else { return };
        let vol = self.status.volume.map(|(v, m)| if m { 0.0 } else { v }).unwrap_or(0.0);
        // (as the placed ones show it: the song where it is by now, its lyric line, its sound)
        let media_now = if self.media.playing { let at = self.media.pos + self.media_at.elapsed().as_secs_f64(); widgets::Media { pos: if self.media.len > 0.0 { at.min(self.media.len) } else { at }, ..self.media.clone() } } else { self.media.clone() };
        let ctx = widgets::Ctx { fp: Default::default(), sys: sys_of(&self.stats), weather: self.status.weather.as_ref(), feed: &self.history, editing: true, frost: false, media: &media_now, art: self.media_art.as_ref().map(|a| &a.1), hover: None, notes: self.history.len(), volume: vol, avatar: self.avatar.as_ref(), lyrics: Some((&self.lyrics, line)), levels: &self.levels, hold: None };
        let debug = std::env::var_os("MONOLITH_BAR_DEBUG").is_some();
        if we.closing && !we.fading { we.fading = self.widgets.iter().all(|w| w.configured && !w.drawn.is_empty()) || we.shut_at.is_none_or(|t| t.elapsed() > Duration::from_millis(250)); }
        let closing = we.fading;
        for sf in &mut we.surfs {
            if !go.contains(sf.layer.wl_surface()) { continue; }
            let fresh = std::mem::take(&mut sf.dirty);
            sf.anim = false;
            let (w, h) = (sf.size.0 as i32 * sf.scale, sf.size.1 as i32 * sf.scale);
            if sf.pool.is_none() { sf.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); sf.bufs.clear(); }
            let Some(pool) = &mut sf.pool else { continue };
            let t0 = Instant::now();
            let dirty = sf.stage.update(&mut self.painter, w as u32, h as u32, sf.scale as f32, &mut we.e, &sf.name, &ctx, fresh, closing);
            let t1 = t0.elapsed().as_secs_f64() * 1000.0;
            sf.hits.clone_from(&sf.stage.zones);
            // (the test session: where each thing to press is, said in the log)
            if debug && fresh { for z in &sf.hits { if !matches!(z.hit, widedit::Hit::Edge(..)) { eprintln!("wz {:?} @ {:.0} {:.0}", z.hit, z.r[0] + z.r[2] / 2.0, z.r[1] + z.r[3] / 2.0); } } eprintln!("wz --"); }
            let s = sf.layer.wl_surface();
            // (still moving: the next frame asked for with this one)
            if sf.stage.moving { sf.anim = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
            if dirty.is_empty() {
                // (nothing to show: no frame of this one's to wait for)
                if let Some(e) = self.pace.get_mut(&s.id()) { e.0 = None; }
                if sf.stage.moving { sf.layer.commit(); }
                continue;
            }
            // (every buffer owes these boxes; the one drawn now is given all it owes)
            for b in &mut sf.bufs { if let Some(v) = &mut b.1 { v.extend(dirty.iter().copied()); if v.len() > 24 { b.1 = None; } } }
            let mut at = (0..sf.bufs.len()).find(|i| sf.bufs[*i].0.canvas(pool).is_some());
            if at.is_none() && sf.bufs.len() < 4 {
                if let Ok((b, _)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) { sf.bufs.push((b, None)); at = Some(sf.bufs.len() - 1); }
            }
            // (none free: tried again next frame)
            let Some(at) = at else { sf.anim = true; sf.dirty |= fresh; s.frame(&self.qh, FrameCallbackData(s.clone())); sf.layer.commit(); continue };
            let owed = sf.bufs[at].1.replace(Vec::new());
            let Some(canvas) = sf.bufs[at].0.canvas(pool) else { continue };
            match owed { Some(v) => for r in widpaint::merge(v) { sf.stage.compose(canvas, r); }, None => sf.stage.compose(canvas, [0, 0, w, h]) }
            if debug { eprintln!("wedit frame {:.2} ms, {} boxes, {} px, update {t1:.2} ms, {} drawn{}{}", t0.elapsed().as_secs_f64() * 1000.0, dirty.len(), dirty.iter().map(|r| r[2] as i64 * r[3] as i64).sum::<i64>(), sf.stage.drew, if fresh { ", fresh" } else { "" }, if sf.stage.moving { ", moving" } else { "" }); eprintln!("wedit at {:.1}", prof::since_start_ms()); }
            s.set_buffer_scale(sf.scale);
            for r in &dirty { s.damage_buffer(r[0], r[1], r[2], r[3]); }
            if sf.bufs[at].0.attach_to(s).is_ok() { sf.layer.commit(); }
        }
        if std::mem::take(&mut we.e.more) {
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(15)), |_, _, app: &mut App| { app.widedit_dirty(None); TimeoutAction::Drop });
        }
        // (closed and faded away on every screen: gone)
        if closing && we.surfs.iter().all(|sf| !sf.configured || sf.stage.gone()) { self.widedit = None; widgets::forget_shadows(); }
    }

    /// closed: what was arranged is kept (`keep`), the desktop's widgets back as they are now. It
    /// fades away first (the widgets are back under it meanwhile)
    fn close_widedit(&mut self, keep: bool) {
        let Some(we) = &mut self.widedit else { return };
        if we.closing { return; }
        if keep && !we.e.save() { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Couldn't save the widgets"]).spawn(); }
        we.closing = true;
        we.shut_at = Some(Instant::now());
        for sf in &we.surfs { sf.layer.set_keyboard_interactivity(KeyboardInteractivity::None); }
        // (the widgets not back in a moment: it goes anyway; a screen that shows no frames, switched off: not waited for)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(260)), |_, _, app: &mut App| { app.widedit_dirty(None); TimeoutAction::Drop });
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(900)), |_, _, app: &mut App| { if app.widedit.as_ref().is_some_and(|w| w.closing) { app.widedit = None; } TimeoutAction::Drop });
        self.widget_specs.clear();
        self.place_widgets();
        self.draw_widgets();
        self.widedit_dirty(None);
    }

    /// what the editor asked for after a press or a key
    fn widedit_act(&mut self, a: widedit::Act) {
        match a {
            widedit::Act::None => {}
            widedit::Act::Close => self.close_widedit(true),
            widedit::Act::Pick(item, key) => {
                // (the file dialog opens under an overlay: the editor goes beneath the windows until
                // a picture is chosen, as the shell hid it)
                if let Some(we) = &mut self.widedit {
                    we.picking = true;
                    for sf in &we.surfs { sf.layer.set_layer(Layer::Bottom); sf.layer.set_keyboard_interactivity(KeyboardInteractivity::None); sf.layer.commit(); }
                }
                std::thread::spawn(move || {
                    let home = std::env::var("HOME").unwrap_or_default();
                    let o = std::process::Command::new("zenity").args(["--file-selection", "--title=Choose a picture for the widget", &format!("--filename={home}/Pictures/"), "--file-filter=Pictures | *.png *.jpg *.jpeg *.webp *.gif *.bmp *.PNG *.JPG *.JPEG"]).output();
                    let f = match o { Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(), Err(_) => { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Couldn't open the file dialog", "Install zenity, or type the picture's path in the widget's settings"]).spawn(); String::new() } };
                    widedit::PICKED.lock().unwrap_or_else(|e| e.into_inner()).push((item, key, f));
                    pages::redraw();
                });
            }
        }
    }

    /// a file dialog closed: the picture set (when one was chosen), the editor back on top
    fn widedit_picked(&mut self) {
        let got: Vec<(String, String, String)> = std::mem::take(&mut *widedit::PICKED.lock().unwrap_or_else(|e| e.into_inner()));
        if got.is_empty() { return; }
        let Some(we) = &mut self.widedit else { return };
        for (item, key, f) in got { if !f.is_empty() { we.e.picked(&item, &key, &f); } }
        if we.picking {
            we.picking = false;
            let focused = we.e.focused.clone();
            for sf in &we.surfs { sf.layer.set_layer(Layer::Overlay); sf.layer.set_keyboard_interactivity(if sf.name == focused { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None }); sf.layer.commit(); }
        }
        self.widedit_dirty(None);
    }

    fn widedit_pointer(&mut self, i: usize, e: &PointerEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(we) = self.widedit.as_mut().filter(|w| !w.closing) else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        let name = we.surfs[i].name.clone();
        let zone = widedit::hit_at(&we.surfs[i].hits, x, y).copied();
        let hit = zone.map(|z| z.hit);
        (we.e.ctrl, we.e.shift) = (ctrl, shift);
        let was_focus = we.e.focused.clone();
        let mut all = false;
        match e.kind {
            PointerEventKind::Press { button: 0x110, .. } => {
                let a = we.e.press(&name, zone, x, y);
                all = true;
                if a != widedit::Act::None { self.widedit_act(a); if self.widedit.is_none() { return; } }
            }
            PointerEventKind::Motion { .. } => { if we.e.drag.is_some() { we.e.motion(&name, x, y); } else if we.e.hover != hit { we.e.hover = hit; } else { return; } }
            PointerEventKind::Release { button: 0x110, .. } => {
                let over = matches!(hit, Some(widedit::Hit::Strip | widedit::Hit::Card(_) | widedit::Hit::Cat(_)));
                we.e.release(&name, over);
                all = true;
            }
            PointerEventKind::Axis { vertical, .. } => {
                let d = if vertical.discrete != 0 { vertical.discrete as f32 * 48.0 } else { vertical.absolute as f32 };
                if d == 0.0 || !we.e.wheel(hit, d) { return; }
            }
            _ => return,
        }
        let Some(we) = &mut self.widedit else { return };
        // (the toolbar went to another screen: the keys go there too)
        if we.e.focused != was_focus {
            let focused = we.e.focused.clone();
            for sf in &we.surfs { sf.layer.set_keyboard_interactivity(if sf.name == focused { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None }); sf.layer.commit(); }
        }
        // (this screen, and the one the pointer was on before when that's another; a press can
        // change any of them)
        let last = std::mem::replace(&mut we.last, name.clone());
        if all { self.widedit_dirty(None); } else { self.widedit_dirty(Some(&[name.as_str(), last.as_str()])); }
    }

    fn widedit_key(&mut self, e: &KeyEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(we) = self.widedit.as_mut().filter(|w| !w.closing) else { return };
        (we.e.ctrl, we.e.shift) = (ctrl, shift);
        let k = match e.keysym {
            Keysym::Escape => widedit::Key::Esc,
            Keysym::Return | Keysym::KP_Enter => widedit::Key::Enter,
            Keysym::BackSpace => widedit::Key::Back,
            Keysym::Delete => widedit::Key::Delete,
            Keysym::Left => widedit::Key::Left, Keysym::Right => widedit::Key::Right, Keysym::Up => widedit::Key::Up, Keysym::Down => widedit::Key::Down,
            _ => widedit::Key::Other,
        };
        let a = we.e.key(k, e.utf8.as_deref());
        self.widedit_act(a);
        self.widedit_dirty(None);
    }

    // ── Tools: the timer, notes, the converter ──

    fn start_timer(&mut self, min: u32) {
        if min == 0 { return; }
        self.timer = toolspage::Timer { total: min as u64 * 60, remaining: min as u64 * 60, timing: true };
        // (in quick access's Timer history, as the shell kept them)
        quicktools::remember(serde_json::json!({ "k": "timer", "s": min as u64 * 60 }));
        self.quick_tools.hist = quicktools::history();
        self.draw_hub();
    }

    /// a second gone: the timer counts down; done, a notification (and its sound)
    fn timer_tick(&mut self) {
        if !self.timer.timing || self.timer.remaining == 0 { return; }
        self.timer.remaining -= 1;
        if self.timer.remaining == 0 {
            self.timer.timing = false;
            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-u", "critical", "Timer done", &format!("{} min are up", (self.timer.total as f64 / 60.0).round())]).spawn();
        }
        if self.hub.as_ref().is_some_and(|h| h.tab == 8) { self.draw_hub(); }
    }

    fn press_tools(&mut self, hit: toolspage::Hit) {
        use toolspage::Hit::*;
        let Some(h) = &mut self.hub else { return };
        // (a click elsewhere: writing in a note or the amount stops)
        if hit != Editor { h.tl.editing = false; }
        if hit != Amount { h.tl.amount_on = false; }
        match hit {
            Preset(m) => { let m = m; self.start_timer(m); return; }
            Less => h.tl.custom = h.tl.custom.saturating_sub(5).max(1),
            More => h.tl.custom = (h.tl.custom + 5).min(600),
            Start => { let m = h.tl.custom; self.start_timer(m); return; }
            Pause => { if self.timer.remaining == 0 { self.timer = Default::default(); } else { self.timer.timing = !self.timer.timing; } }
            NewNote => { let id = toolspage::create(); h.tl_notes = toolspage::notes(); h.tl.sel = Some(id); h.tl.editing = true; h.tl.cursor = 0; }
            Note(i) => { if let Some(n) = h.tl_notes.get(i) { h.tl.sel = Some(n.id.clone()); h.tl.cursor = n.content.chars().count(); } }
            Editor => { if !h.tl.editing { h.tl.editing = true; if let Some(n) = h.tl.sel.as_ref().and_then(|id| h.tl_notes.iter().find(|n| &n.id == id)) { h.tl.cursor = n.content.chars().count(); } } }
            Pin => { if let Some(id) = h.tl.sel.clone() { toolspage::toggle_pin(&id); h.tl_notes = toolspage::notes(); } }
            Delete => { if let Some(id) = h.tl.sel.take() { toolspage::remove(&id); h.tl_notes = toolspage::notes(); h.tl.sel = h.tl_notes.first().map(|n| n.id.clone()); } }
            Kind(k) => { h.tl.kind = k; h.tl.from = 0; h.tl.to = 1; }
            From(i) => h.tl.from = i,
            To(i) => h.tl.to = i,
            Amount => h.tl.amount_on = true,
        }
        self.draw_hub();
    }

    /// typing in a note (saved as you type) or in the converter's amount
    fn tools_key(&mut self, e: &KeyEvent) {
        let Some(h) = &mut self.hub else { return };
        let t = e.utf8.clone().unwrap_or_default();
        let printable = !t.is_empty() && t.chars().all(|c| !c.is_control());
        if h.tl.amount_on {
            match e.keysym {
                Keysym::Escape | Keysym::Return | Keysym::KP_Enter => h.tl.amount_on = false,
                Keysym::BackSpace => { h.tl.amount.pop(); }
                _ => if printable && t.chars().all(|c| c.is_ascii_digit() || ".,-eE".contains(c)) && h.tl.amount.len() < 24 { h.tl.amount.push_str(&t); },
            }
            self.draw_hub();
            return;
        }
        let Some(id) = h.tl.sel.clone() else { return };
        let Some(n) = h.tl_notes.iter_mut().find(|n| n.id == id) else { return };
        let mut chars: Vec<char> = n.content.chars().collect();
        let cur = h.tl.cursor.min(chars.len());
        let mut cur2 = cur;
        match e.keysym {
            Keysym::Escape => { h.tl.editing = false; self.draw_hub(); return; }
            Keysym::BackSpace => { if cur > 0 { chars.remove(cur - 1); cur2 = cur - 1; } }
            Keysym::Delete => { if cur < chars.len() { chars.remove(cur); } }
            Keysym::Left => cur2 = cur.saturating_sub(1),
            Keysym::Right => cur2 = (cur + 1).min(chars.len()),
            Keysym::Home => { while cur2 > 0 && chars[cur2 - 1] != '\n' { cur2 -= 1; } }
            Keysym::End => { while cur2 < chars.len() && chars[cur2] != '\n' { cur2 += 1; } }
            Keysym::Return | Keysym::KP_Enter => { chars.insert(cur, '\n'); cur2 = cur + 1; }
            _ => if printable && chars.len() < 20000 { for (k, ch) in t.chars().enumerate() { chars.insert(cur + k, ch); } cur2 = cur + t.chars().count(); } else { return },
        }
        let text: String = chars.into_iter().collect();
        if text != n.content { n.content = text.clone(); toolspage::set_content(&id, &text); }
        h.tl.cursor = cur2;
        self.draw_hub();
    }

    // ── Desktop mode on Hyprland: the outline, a window's menu ──

    /// the outline of where a dragged window lands (desktop coordinates), or gone
    fn hypr_preview(&mut self, r: Option<(i32, i32, i32, i32)>) {
        let Some((x, y, w, h)) = r else { self.deskwin.preview = None; self.show_preview(); return; };
        // (on the screen it's on, in that screen's own coordinates)
        let found = self.bars.iter().find_map(|b| {
            let i = self.outputs.info(&b.output)?;
            let ((ox, oy), (ow, oh)) = (i.logical_position?, i.logical_size?);
            (x >= ox && x < ox + ow && y >= oy && y < oy + oh).then(|| (b.name.clone(), ox, oy))
        });
        let Some((name, ox, oy)) = found else { return };
        self.deskwin.preview = Some((name, [(x - ox) as f64, (y - oy) as f64, w as f64, h as f64]));
        self.show_preview();
    }

    fn open_winmenu(&mut self, addr: String, x: i32, y: i32, max: bool, pin: bool, title: String) {
        if let Some(mut w) = self.winmenu.take() { w.p.gone(); }
        let m = winmenu::Menu { addr, max, pin, title };
        let found = self.bars.iter().find_map(|b| {
            let i = self.outputs.info(&b.output)?;
            let ((ox, oy), (ow, oh)) = (i.logical_position?, i.logical_size?);
            (x >= ox && x < ox + ow && y >= oy && y < oy + oh).then(|| (b.output.clone(), x - ox, y - oy, ow, oh))
        });
        let Some((out, lx, ly, ow, oh)) = found else { return };
        let (mw, mh) = (winmenu::W as i32, winmenu::height(&m) as i32);
        let p = self.make_panel(&out, "monolith-native-window-menu", Layer::Overlay, Anchor::TOP | Anchor::LEFT, (mw as u32, mh as u32), (0, 0), KeyboardInteractivity::OnDemand);
        p.layer.set_margin(ly.clamp(0, (oh - mh).max(0)), 0, 0, lx.clamp(0, (ow - mw).max(0)));
        p.layer.set_exclusive_zone(-1);
        p.layer.commit();
        self.winmenu = Some(WinMenuWin { m, p, hits: Vec::new(), hover: None });
    }

    fn draw_winmenu(&mut self) {
        let _prof = prof::Span::new("draw_winmenu");
        let Some(w) = &mut self.winmenu else { return };
        if !w.p.configured { return; }
        let sc = w.p.scale;
        let (pw, ph) = (w.p.size.0 as i32 * sc, w.p.size.1 as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize).ok(); }
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        w.hits = winmenu::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, &w.m, w.hover);
        let s = w.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        let s = &s.clone();
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { w.p.layer.commit(); }
    }

    // ── Alt+Tab on Hyprland ──

    fn global_key(&mut self, name: &str, pressed: bool) {
        match (name, pressed) {
            ("monolith-alttab", true) => self.alt_step(1),
            ("monolith-alttab-back", true) => self.alt_step(-1),
            ("monolith-alttab-done", _) => self.alt_done(),
            _ => {}
        }
    }

    fn alt_step(&mut self, d: i32) {
        let wl = self.niri.window_list();
        self.alt.prune(&wl.iter().map(|w| (w.0, w.3)).collect::<Vec<_>>());
        let wins: Vec<alttab::Win> = wl.into_iter().map(|w| alttab::Win { id: w.0, app: w.1, title: w.2 }).collect();
        let was = self.alt.active;
        let f = self.niri.focused_id();
        self.alt.step(d, wins, f);
        if !was && self.alt.active {
            // (there at once; a wait can be set (alttab.hyprDelay, ms): then a quick Alt+Tab just goes back to the last window)
            let delay = settings::get("alttab.hyprDelay").as_u64().unwrap_or(0);
            let show = settings::get("alttab.hyprShow").as_bool() != Some(false);
            if show && delay == 0 { self.alt_show(); }
            else if show {
                let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(delay)), |_, _, app: &mut App| { if app.alt.active { app.alt_show(); } calloop::timer::TimeoutAction::Drop });
            }
            // (a lost release, say Alt let go while a game had the keyboard: not left open)
            let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_secs(15)), |_, _, app: &mut App| { if app.alt.since.is_some_and(|t| t.elapsed() >= Duration::from_secs(15)) { app.alt.active = false; app.alt.list.clear(); app.alt_win = None; } calloop::timer::TimeoutAction::Drop });
        }
        self.draw_alt();
    }

    fn alt_done(&mut self) {
        let f = self.niri.focused_id();
        let pick = self.alt.done(f);
        // (the card fades out as the window comes; nothing drawn yet, or no animations: gone)
        match &mut self.alt_win {
            Some(aw) if aw.pic.is_some() && aw.configured && draw::anim_speed() > 0.0 => { if aw.closing.is_none() { aw.closing = Some(Instant::now()); } }
            _ => self.alt_win = None,
        }
        if let Some(id) = pick { hypr::focus_window(id); }
        self.draw_alt();
    }

    fn alt_show(&mut self) {
        // (one still fading out from the last time: that one goes)
        if self.alt_win.as_ref().is_some_and(|a| a.closing.is_some()) { self.alt_win = None; }
        if self.alt_win.is_some() { return; }
        let Some(o) = self.focused_output().or_else(|| self.bars.first().map(|b| b.output.clone())) else { return };
        let Some(b) = self.bars.iter().find(|b| b.output == o) else { return };
        let sw = self.outputs.info(&o).and_then(|i| i.logical_size).map(|(w, _)| w as f32).unwrap_or(1920.0);
        let (w, h, geo) = alttab::size(self.alt.list.len(), sw);
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-alttab"), Some(&o));
        layer.set_size(w, h);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        self.alt_win = Some(AltWin { layer, pool: None, size: (w, h), scale: b.scale, configured: false, geo, hits: Vec::new(), opened: None, closing: None, ring: None, first_row: 0, pic: None, frame_asked: false });
        // (each window's picture: the one from the last time shown at once, a new one taken in
        // the background; the app's icon until there is one. Closed windows' pictures go)
        let live: Vec<u64> = self.alt.list.iter().map(|w| w.id).collect();
        self.alt_thumbs.retain(|id, _| live.contains(id));
        let room = geo.pic();
        let (fw, fh) = ((room.0 * b.scale as f32) as u32, (room.1 * b.scale as f32) as u32);
        let r = (alttab::ROUND - alttab::INSET) * b.scale as f32;
        for win in self.alt.list.iter().take(3 * geo.across) {
            let Some(ident) = self.tl_addr.get(&win.id).cloned() else { continue };
            let (tx, id) = (self.shot_tx.clone(), win.id);
            std::thread::spawn(move || { if let Some(px) = alttab::shot(&ident, fw, fh, r) { let _ = tx.send((id, px)); } });
        }
    }

    fn draw_alt(&mut self) {
        let _prof = prof::Span::new("draw_alt");
        let Some(aw) = &mut self.alt_win else { return };
        if !aw.configured { return; }
        // (coming in: it grows a little and fades in; going: it fades, and is gone)
        let (t_in, t_out) = (draw::ms(170.0), draw::ms(110.0));
        let opened = *aw.opened.get_or_insert_with(Instant::now);
        let k = match aw.closing {
            Some(t) => if t_out <= 0.0 { 0.0 } else { 1.0 - (t.elapsed().as_secs_f32() / t_out).min(1.0) },
            None => if t_in <= 0.0 { 1.0 } else { draw::curve(draw::OUT_CUBIC, (opened.elapsed().as_secs_f32() / t_in).min(1.0)) },
        };
        if aw.closing.is_some() && k <= 0.0 { self.alt_win = None; return; }
        let (w, h) = (aw.size.0 as i32 * aw.scale, aw.size.1 as i32 * aw.scale);
        if aw.pool.is_none() { aw.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut aw.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let mut moving = false;
        if aw.closing.is_none() {
            // (the outline: at the chosen window, gliding there from the one before; another row
            // scrolled into view: there at once)
            let first = aw.geo.first_row(self.alt.index);
            let to = aw.geo.cell(self.alt.index.saturating_sub(first * aw.geo.across));
            match &mut aw.ring {
                Some((x, y)) if aw.first_row == first => { let d = draw::ms(150.0); x.go(to.0, d, draw::OUT_CUBIC); y.go(to.1, d, draw::OUT_CUBIC); }
                _ => aw.ring = Some((draw::Tween::at(to.0), draw::Tween::at(to.1))),
            }
            aw.first_row = first;
            let ring = aw.ring.as_ref().map_or(to, |(x, y)| (x.now(), y.now()));
            moving = aw.ring.as_ref().is_some_and(|(x, y)| x.moving() || y.moving());
            let view = alttab::View { sw: &self.alt, geo: aw.geo, ring, thumbs: &self.alt_thumbs };
            if aw.pic.as_ref().is_none_or(|p| p.width() != w as u32 || p.height() != h as u32) { aw.pic = tiny_skia::Pixmap::new(w as u32, h as u32); }
            let Some(pic) = &mut aw.pic else { return };
            aw.hits = alttab::paint(&mut self.painter, pic.data_mut(), w as u32, h as u32, aw.scale as f32, &view);
        }
        let Some(pic) = &aw.pic else { return };
        // (a picture of another size, the list changed while it was going: not drawn (it stopped the shell))
        if pic.data().len() != canvas.len() { canvas.fill(0); }
        else if k >= 0.999 { canvas.copy_from_slice(pic.data()); }
        else {
            canvas.fill(0);
            if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
                let z = if aw.closing.is_some() { 1.0 } else { 0.95 + 0.05 * k };
                let tf = tiny_skia::Transform::from_scale(z, z).post_translate(w as f32 * (1.0 - z) / 2.0, h as f32 * (1.0 - z) / 2.0);
                pm.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { opacity: k.clamp(0.0, 1.0), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tf, None);
            }
        }
        let s = aw.layer.wl_surface();
        s.set_buffer_scale(aw.scale);
        s.damage_buffer(0, 0, w, h);
        if (k < 0.999 || moving || aw.closing.is_some()) && !aw.frame_asked { aw.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(s).is_ok() { aw.layer.commit(); }
    }

    // ── the welcome tour ──

    fn start_welcome(&mut self, step: usize) {
        if let Some(w) = &mut self.welcome { if w.tour.closing.is_none() { w.tour.go_to(step); self.draw_welcome(); return; } }
        self.welcome = None;
        self.close_hub(); self.close_launcher(); self.close_settings();
        let Some(o) = self.focused_output().or_else(|| self.bars.first().map(|b| b.output.clone())) else { return };
        let Some(b) = self.bars.iter().find(|b| b.output == o) else { return };
        let mut tour = welcome::Tour::new();
        tour.step = step.min(welcome::STEPS - 1);
        tour.back = welcome::backdrop(&b.name);
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-welcome"), Some(&o));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        // (its intro, in time with its chime; not when coming back from the wallpaper picker)
        if !self.welcome_resume && step == 0 { tour.play_intro(); }
        self.welcome = Some(WelcomeWin { drawn: Instant::now() - Duration::from_secs(1), tour, output: o, layer, pool: None, size: (0, 0), scale: b.scale, configured: false, hits: Vec::new(), hover: None });
        if !self.welcome_resume { sounds::welcome("intro"); }
        // (it moves all the time it's open: motes drifting, the slab floating; drawn each frame
        // that comes, a gone one let go of once it's faded out)
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(16)), |_, _, app: &mut App| {
            if app.welcome.as_ref().is_some_and(|w| w.tour.gone()) { app.welcome = None; #[cfg(target_env = "gnu")] unsafe { libc::malloc_trim(0); } }
            if app.welcome.is_none() { return calloop::timer::TimeoutAction::Drop; }
            app.draw_welcome();
            calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(16))
        });
    }

    fn draw_welcome(&mut self) {
        let _prof = prof::Span::new("draw_welcome");
        let v = prefs::load();
        let Some(surf) = self.welcome.as_ref().filter(|w| w.configured && w.size.0 > 0).map(|w| w.layer.wl_surface().clone()) else { return };
        // (a compositor that says "shown" at once, without waiting for the screen: not drawn flat
        // out; the timer draws the next one)
        if self.welcome.as_ref().is_some_and(|w| w.drawn.elapsed() < Duration::from_micros(1500)) { return; }
        if self.hold(&surf) { return; }
        let Some(w) = &mut self.welcome else { return };
        w.drawn = Instant::now();
        let (pw, ph) = (w.size.0 as i32 * w.scale, w.size.1 as i32 * w.scale);
        if w.pool.is_none() { w.pool = SlotPool::new((pw * ph * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut w.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        w.hits = welcome::paint(&mut self.painter, canvas, pw as u32, ph as u32, w.scale as f32, &mut w.tour, &v, w.hover.as_ref());
        let s = w.layer.wl_surface();
        s.set_buffer_scale(w.scale);
        // (only what changed is sent on: the card and the motes, once the rest is still)
        match &w.tour.damage {
            Some(boxes) => for b in boxes { let (x0, y0, x1, y1) = (b.0.max(0), b.1.max(0), (b.0 + b.2).min(pw), (b.1 + b.3).min(ph)); if x1 > x0 && y1 > y0 { s.damage_buffer(x0, y0, x1 - x0, y1 - y0); } },
            None => s.damage_buffer(0, 0, pw, ph),
        }
        if buffer.attach_to(s).is_ok() { w.layer.commit(); }
        // (it moves all the time: the next frame is drawn as soon as this one is on screen, so it
        // keeps the screen's own rate; the timer alone gave it 60 a second at best)
        if draw::anim_speed() > 0.0 { if let Some(e) = self.pace.get_mut(&surf.id()) { e.1 = true; } }
    }

    /// done or skipped: not shown again at start
    fn end_welcome(&mut self) {
        sounds::welcome_stop();
        settings::write("welcome.done", true.into());
        // (it fades out, then goes: the frame timer lets go of it)
        if let Some(w) = &mut self.welcome { w.tour.close(); w.hits.clear(); w.layer.set_keyboard_interactivity(KeyboardInteractivity::None); w.layer.commit(); }
    }

    fn press_welcome(&mut self, hit: welcome::Hit) {
        use welcome::Hit::*;
        let Some(w) = &mut self.welcome else { return };
        if w.tour.closing.is_some() { return; }
        // (a click in the intro only skips it)
        if w.tour.in_intro() { w.tour.skip_intro(); return; }
        let before = w.tour.step;
        match hit {
            Skip | Done => { self.end_welcome(); return; }
            Next => { if w.tour.step + 1 >= welcome::STEPS { self.end_welcome(); return; } let n = w.tour.step + 1; w.tour.go_to(n); }
            Back => { let n = w.tour.step.saturating_sub(1); w.tour.go_to(n); }
            Dot(k) => w.tour.go_to(k),
            Settings => { let o = w.output.clone(); self.end_welcome(); self.open_settings(&o, ""); return; }
            Wallpaper => { let o = w.output.clone(); self.welcome = None; self.welcome_resume = true; self.toggle_picker(&o); return; }
            Mode(m) => self.settings_do(prefs::Do::Write("theme.mode", m.into())),
            Style(id) => { let id: &'static str = Box::leak(id.into_boxed_str()); self.settings_do(prefs::Do::Write("theme.style", id.into())); }
            Bar(b) => { settings::write("bar.style", b.into()); }
            DockOn => { let on = settings::get("dock.enabled").as_bool() != Some(false); settings::write("dock.enabled", (!on).into()); }
            DockShow(m) => { settings::write("dock.show", m.into()); }
        }
        // (a page turning has its sound; the last page its own)
        if let Some(w) = &self.welcome { if w.tour.step != before { sounds::welcome(if w.tour.step + 1 >= welcome::STEPS { "done" } else { "step" }); } }
        self.draw_welcome();
    }

    fn welcome_key(&mut self, e: &KeyEvent) {
        let Some(w) = &mut self.welcome else { return };
        if w.tour.closing.is_some() { return; }
        // (any key in the intro only skips it)
        if w.tour.in_intro() { w.tour.skip_intro(); return; }
        let step = w.tour.step;
        match e.keysym {
            Keysym::Escape => self.end_welcome(),
            Keysym::Return | Keysym::KP_Enter | Keysym::Right => self.press_welcome(welcome::Hit::Next),
            Keysym::Left if step > 0 => self.press_welcome(welcome::Hit::Back),
            _ => {}
        }
    }

    // ── pinned screenshots ──

    fn add_pin(&mut self, img: tiny_skia::Pixmap, output: &wl_output::WlOutput, at: Option<(f32, f32)>, pw: f32, ph: f32) {
        let Some(b) = self.bars.iter().find(|b| &b.output == output) else { return };
        let (sw, sh) = self.outputs.info(output).and_then(|i| i.logical_size).map(|(w, h)| (w as f32, h as f32)).unwrap_or((1920.0, 1080.0));
        let (x, y, w, h) = pin::place(at, pw, ph, sw, sh);
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Top, Some("monolith-pin"), Some(output));
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        layer.set_margin(y, 0, 0, x);
        layer.set_size(w, h);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        let mut shown = img.clone();
        for px in shown.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
        self.pins.push(PinWin { img, shown, output: output.clone(), x, y, w, h, see: 1.0, hover: false, hit: None, grab: None, last: None, layer, pool: None, configured: false, scale: b.scale, hits: Vec::new() });
    }

    /// a picture file pinned, its own size, centred on the focused screen
    fn pin_file(&mut self, f: &str) {
        let Some(img) = wall::decode(&std::path::PathBuf::from(f)) else { return };
        let Some(o) = self.focused_output().or_else(|| self.bars.first().map(|b| b.output.clone())) else { return };
        let k = self.bars.iter().find(|b| b.output == o).map_or(1, |b| b.scale) as f32;
        let (w, h) = (img.width() as f32 / k, img.height() as f32 / k);
        self.add_pin(img, &o, None, w, h);
    }

    // ── the screenshot editor ──

    fn open_editor(&mut self, file: &str, out: &str) {
        let Some(ed) = editor::Editor::new(file, out) else { return };
        let Some(xdg) = &self.xdg else { capture::edit_external(file.to_string(), Some(out.to_string())); return };
        let surface = self.compositor.create_surface(&self.qh);
        let win = xdg.create_window(surface, smithay_client_toolkit::shell::xdg::window::WindowDecorations::RequestServer, &self.qh);
        win.set_title("Screenshot editor");
        win.set_app_id("monolith-shot-editor");
        win.set_min_size(Some((760, 520)));
        win.commit();
        let scale = self.focused_output().and_then(|o| self.outputs.info(&o)).map(|i| i.scale_factor).unwrap_or(1).max(1);
        self.editor = Some(EditWin { win, pool: None, size: (1280, 860), scale, configured: false, ed, hits: Vec::new(), at: (0.0, 0.0) });
    }

    fn draw_editor(&mut self) {
        let _prof = prof::Span::new("draw_editor");
        if let Some(s) = self.editor.as_ref().filter(|e| e.configured).map(|e| e.win.wl_surface().clone()) { if self.hold(&s) { return; } }
        let Some(e) = &mut self.editor else { return };
        if !e.configured { return; }
        let (w, h) = (e.size.0 as i32 * e.scale, e.size.1 as i32 * e.scale);
        let need = (w * h * 4) as usize;
        if e.pool.as_ref().is_none_or(|p| p.len() < need) { e.pool = SlotPool::new(need * 2, &self.shm).ok(); }
        let Some(pool) = &mut e.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        e.hits = e.ed.paint(&mut self.painter, canvas, w as u32, h as u32, e.scale as f32);
        let s = e.win.wl_surface();
        s.set_buffer_scale(e.scale);
        s.damage_buffer(0, 0, w, h);
        if buffer.attach_to(s).is_ok() { e.win.commit(); }
    }

    fn editor_do(&mut self, act: editor::Act) {
        let Some(e) = &mut self.editor else { return };
        match act {
            editor::Act::None => {}
            editor::Act::Close => { self.editor = None; return; }
            editor::Act::Save | editor::Act::Copy | editor::Act::Pin => {
                if e.ed.busy { return; }
                let Some(doc) = e.ed.flatten(&mut self.painter) else { return };
                let out = e.ed.out.clone();
                let screen = self.focused_output().and_then(|o| self.bars.iter().find(|b| b.output == o).map(|b| (b.name.clone(), b.output.clone(), b.scale)));
                match act {
                    // (saved where it was to go, copied too when that's on; its card or a notification says so)
                    editor::Act::Save => { capture::finish_to(doc, capture::Hit::Save, screen.map(|s| s.0).unwrap_or_default(), Some(out)); self.editor = None; return; }
                    editor::Act::Copy => capture::copy_edited(doc),
                    _ => {
                        if let Some((_, o, sc)) = screen { let (pw, ph) = (doc.width() as f32 / sc as f32, doc.height() as f32 / sc as f32); self.add_pin(doc, &o, None, pw, ph); }
                        self.editor = None;
                        return;
                    }
                }
            }
        }
        self.draw_editor();
    }

    fn editor_pointer(&mut self, ev: &PointerEvent) {
        let Some(e) = &mut self.editor else { return };
        let (x, y) = (ev.position.0 as f32, ev.position.1 as f32);
        let hit = e.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4);
        match ev.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                e.at = (x, y);
                let moved = e.ed.drag(x, y);
                if moved || e.ed.hover != hit { e.ed.hover = hit; self.draw_editor(); }
            }
            PointerEventKind::Leave { .. } => { if e.ed.hover.take().is_some() { self.draw_editor(); } }
            PointerEventKind::Press { button: 0x110, .. } => {
                let Some(h) = hit else { e.ed.end_text(); self.draw_editor(); return };
                if h != editor::Hit::Stage { sounds::play("click"); }
                let act = e.ed.press(h, x, y);
                self.editor_do(act);
                self.draw_editor();
            }
            PointerEventKind::Release { button: 0x110, .. } => { if e.ed.release() { self.draw_editor(); } }
            _ => {}
        }
    }

    fn editor_key(&mut self, ev: &KeyEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(e) = &mut self.editor else { return };
        let act = e.ed.key(ev.keysym, ev.utf8.as_deref(), ctrl, shift);
        self.editor_do(act);
        self.draw_editor();
    }

    // ── the card after a screenshot ──

    fn show_shot(&mut self, d: capture::Done) {
        let Some(out) = self.bars.iter().find(|b| b.name == d.screen).or_else(|| self.bars.first()).map(|b| (b.output.clone(), b.scale)) else { return };
        // (one already there, on that screen: the new picture in it, its time again)
        if let Some(w) = self.shot_prev.as_mut().filter(|w| w.output == out.0) {
            w.file = d.file; w.saved = d.saved; w.img = d.thumb; w.since = Instant::now(); w.stay = shotprev::stay();
            if w.closing.take().is_some() { w.shown = Instant::now(); }
            self.draw_shot();
            return;
        }
        let (right, top) = shotprev::corner();
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-shot-preview"), Some(&out.0));
        layer.set_anchor((if top { Anchor::TOP } else { Anchor::BOTTOM }) | (if right { Anchor::RIGHT } else { Anchor::LEFT }));
        layer.set_exclusive_zone(-1);
        layer.set_margin(64, 24, 24, 24);
        layer.set_size(shotprev::W, shotprev::H);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        self.shot_prev = Some(ShotWin { file: d.file, saved: d.saved, img: d.thumb, output: out.0, layer, pool: None, scale: out.1, configured: false, hits: Vec::new(), hover: None, over: false,
            since: Instant::now(), stay: shotprev::stay(), shown: Instant::now(), closing: None });
    }

    fn draw_shot(&mut self) {
        let Some(w) = &mut self.shot_prev else { return };
        if !w.configured { return; }
        let speed = draw::anim_speed();
        let (tin, tout) = if speed > 0.0 { (320.0 / speed, 180.0 / speed) } else { (0.0, 0.0) };
        // its time: held while the pointer's on it, run out: it goes
        let remain = if w.over { 1.0 } else { 1.0 - w.since.elapsed().as_secs_f32() / w.stay };
        if remain <= 0.0 && w.closing.is_none() { w.closing = Some(Instant::now()); }
        let see = match w.closing {
            Some(t) => { let k = if tout > 0.0 { t.elapsed().as_secs_f32() * 1000.0 / tout } else { 1.0 }; if k >= 1.0 { self.shot_prev = None; return; } 1.0 - draw::curve(draw::EXIT, k) }
            None => if tin > 0.0 { draw::curve(draw::ENTER, (w.shown.elapsed().as_secs_f32() * 1000.0 / tin).min(1.0)) } else { 1.0 },
        };
        let (bw, bh) = (shotprev::W as i32 * w.scale, shotprev::H as i32 * w.scale);
        if w.pool.is_none() { w.pool = SlotPool::new((bw * bh * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut w.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(bw, bh, bw * 4, wl_shm::Format::Argb8888) else { return };
        w.hits = shotprev::paint(&mut self.painter, canvas, bw as u32, bh as u32, w.scale as f32, w.img.as_ref(), w.saved, see, remain, w.hover);
        let s = w.layer.wl_surface();
        s.set_buffer_scale(w.scale);
        s.damage_buffer(0, 0, bw, bh);
        // (its line runs out and it fades: a frame after this one, as long as it's there)
        s.frame(&self.qh, FrameCallbackData(s.clone()));
        if buffer.attach_to(s).is_ok() { w.layer.commit(); }
    }

    fn shot_pointer(&mut self, e: &PointerEvent) {
        let Some(w) = &mut self.shot_prev else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        let hit = w.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4);
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => { w.over = true; w.hover = hit; }
            // (the pointer gone from it: its time again, from the start)
            PointerEventKind::Leave { .. } => { w.over = false; w.hover = None; w.since = Instant::now(); }
            PointerEventKind::Release { button: 0x110, .. } => {
                let Some(h) = hit else { return };
                if w.closing.is_some() { return; }
                sounds::play("click");
                let (file, saved, out, scale) = (w.file.clone(), w.saved, w.output.clone(), w.scale);
                // (Delete stays for a moment on the old shell too: the card goes with its file)
                w.closing = Some(Instant::now());
                match h {
                    shotprev::Hit::Picture | shotprev::Hit::Edit => capture::edit_file(file.clone(), if saved { Some(file) } else { None }),
                    shotprev::Hit::Pin => {
                        if let Some(img) = wall::decode(&std::path::PathBuf::from(&file)) {
                            let (pw, ph) = (img.width() as f32 / scale as f32, img.height() as f32 / scale as f32);
                            self.add_pin(img, &out, None, pw, ph);
                        }
                    }
                    shotprev::Hit::Close => {}
                    other => shotprev::act(other, &file),
                }
            }
            _ => {}
        }
    }

    fn draw_pin(&mut self, i: usize) {
        let _prof = prof::Span::new("draw_pin");
        let Some(pw) = self.pins.get_mut(i) else { return };
        if !pw.configured { return; }
        let (w, h) = (pw.w as i32 * pw.scale, pw.h as i32 * pw.scale);
        if pw.pool.is_none() { pw.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut pw.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        pw.hits = pin::paint(&mut self.painter, canvas, w as u32, h as u32, pw.scale as f32, &pw.shown, pw.see, pw.hover, pw.hit);
        let s = pw.layer.wl_surface();
        s.set_buffer_scale(pw.scale);
        s.damage_buffer(0, 0, w, h);
        if buffer.attach_to(s).is_ok() { pw.layer.commit(); }
    }

    fn pin_pointer(&mut self, i: usize, e: &PointerEvent) {
        let (x, y) = e.position;
        let Some(pw) = self.pins.get_mut(i) else { return };
        let hit = pw.hits.iter().find(|h| x as f32 >= h.0 && x as f32 <= h.0 + h.2 && y as f32 >= h.1 && y as f32 <= h.1 + h.3).map(|h| h.4);
        match e.kind {
            PointerEventKind::Enter { .. } => { pw.hover = true; pw.hit = hit; }
            PointerEventKind::Leave { .. } => { if pw.grab.is_none() { pw.hover = false; pw.hit = None; } }
            PointerEventKind::Motion { .. } => {
                // (held: moved by the pointer's own movements, relative_pointer_motion)
                if pw.grab.is_some() { return; }
                if pw.hit == hit { return; }
                pw.hit = hit;
            }
            PointerEventKind::Press { button: 0x110, .. } => {
                match hit {
                    Some(pin::Hit::Close) => { self.pins.remove(i); return; }
                    Some(pin::Hit::Copy) => { if let Ok(png) = pw.img.encode_png() { std::thread::spawn(move || { if let Ok(mut c) = std::process::Command::new("wl-copy").args(["--type", "image/png"]).stdin(std::process::Stdio::piped()).spawn() { use std::io::Write; if let Some(si) = c.stdin.as_mut() { let _ = si.write_all(&png); } drop(c.stdin.take()); let _ = c.wait(); } }); } return; }
                    Some(pin::Hit::Edit) => {
                        let f = crate::secure::runtime_dir().join(format!("monolith-pin-{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
                        if let Ok(png) = pw.img.encode_png() { if crate::secure::write_private(&f, &png) { capture::edit_file(f.to_string_lossy().to_string(), None); } }
                        return;
                    }
                    _ => {}
                }
                if pw.last.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) { self.pins.remove(i); return; }
                pw.last = Some(Instant::now());
                pw.grab = Some((0.0, 0.0, false));
                return;
            }
            PointerEventKind::Release { button: 0x110, .. } => { self.pin_move_send(true); if let Some(pw) = self.pins.get_mut(i) { pw.grab = None; } return; }
            PointerEventKind::Axis { vertical, .. } => {
                let d = if vertical.discrete != 0 { vertical.discrete as f64 } else { vertical.absolute };
                if d == 0.0 { return; }
                pw.see = (pw.see + if d < 0.0 { 0.1 } else { -0.1 }).clamp(0.2, 1.0);
            }
            _ => return,
        }
        self.draw_pin(i);
    }

    // ── the capture menu ──

    fn capture_pointer(&mut self, i: usize, e: &PointerEvent) {
        let Some(c) = &mut self.capture else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        let name = c.surfs[i].name.clone();
        let hit = c.surfs[i].hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4);
        match e.kind {
            PointerEventKind::Press { button: 0x110, .. } => match hit { Some(h) => { self.press_capture(h); return; } None => c.cap.press(&name, x, y) },
            PointerEventKind::Press { button: 0x111, .. } => { self.close_capture(); return; }
            PointerEventKind::Motion { .. } => { if c.cap.drag.is_some() { c.cap.motion(&name, x, y); } else if c.cap.hover != hit { c.cap.hover = hit; } else { return; } }
            PointerEventKind::Release { button: 0x110, .. } => {
                // (Save and copy as soon as you let go, capture.onRelease: a new area just drawn for a
                // picture is done at once, as Enter does it (the shell's CaptureOverlay.qml))
                let drawn = matches!(c.cap.drag, Some(capture::Drag::New(..)));
                c.cap.release();
                if drawn && c.cap.kind == capture::Kind::Photo && c.cap.has_sel() && settings::get("capture.onRelease").as_bool() == Some(true) {
                    let a = if c.cap.edit { capture::Hit::Edit } else { capture::Hit::Save };
                    self.finish_capture(a);
                    return;
                }
            }
            _ => return,
        }
        self.draw_capture();
    }

    /// every screen frozen, then the menu over them all (the focused one takes the keys)
    /// the capture menu opened from the shell itself (its page, the Record tile), after Capture →
    /// Delay if set: time to open a menu or bring a window up first; a pop-up says it's coming
    fn capture_after_delay(&mut self, video: bool) {
        let secs = settings::get("capture.delay").as_f64().unwrap_or(0.0).clamp(0.0, 30.0);
        if secs < 0.5 { self.start_capture(video, false, false); return; }
        self.flash_osd_as("capture", osd::Level { volume: 1.0, muted: false, brightness: false }, Some(format!("Capture in {} s", secs.round())), Some("timer"));
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_secs_f64(secs)), move |_, _, app: &mut App| {
            if app.lock.is_none() { app.start_capture(video, false, false); }
            TimeoutAction::Drop
        });
    }

    fn start_capture(&mut self, video: bool, screen: bool, edit: bool) {
        if self.capture.is_some() { return; }
        let screens: Vec<(String, (u32, u32), (i32, i32))> = self.bars.iter().filter_map(|b| {
            let i = self.outputs.info(&b.output)?;
            let (w, h) = i.logical_size?;
            Some((b.name.clone(), (w as u32, h as u32), i.logical_position.unwrap_or((0, 0))))
        }).collect();
        let frozen = capture::freeze(&screens);
        // (open menus stay open and are in the picture, as the shell did it: a screenshot of a menu
        // is often the point. They let the keyboard go while the capture's over them)
        if frozen.is_empty() { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Couldn't take a screenshot", "The screen couldn't be read (grim didn't answer)"]).spawn(); return; }
        self.menus_keys(false);
        let focused = self.focused_output().and_then(|o| self.bars.iter().find(|b| b.output == o).map(|b| b.name.clone())).unwrap_or_default();
        let mut surfs = Vec::new();
        for b in &self.bars {
            let surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-capture"), Some(&b.output));
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            // (niri gives the keyboard to the screen the pointer is on: each screen's takes it, or
            // the keys stopped once the pointer went to the other screen. Hyprland has one focus:
            // the focused screen's alone)
            layer.set_keyboard_interactivity(if b.name == focused || !hypr::here() { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None });
            layer.commit();
            surfs.push(CapSurf { name: b.name.clone(), layer, pool: None, size: (0, 0), scale: b.scale, configured: false, hits: Vec::new(), base: None, drawn: String::new() });
        }
        let mut cap = capture::Cap { frozen, screen: String::new(), sel: None, kind: if video { capture::Kind::Video } else { capture::Kind::Photo }, mode: if screen { capture::Mode::Screen } else { capture::Mode::Region }, edit, drag: None, hover: None, focused: focused.clone(), tools: prefs::multi_on(&prefs::load(), "capture.tools") };
        if screen { cap.screen = focused; }
        self.capture = Some(CapWin { cap, surfs });
    }

    /// the palette's colours for a style's own effects (fx.rs)
    fn fx_colors(&self) {
        let c = &self.painter.colors;
        let (card, acc) = (c.card(), c.accent);
        fx::set_colors(fx::Colors { panel: [card.red(), card.green(), card.blue()], accent: [acc.red(), acc.green(), acc.blue()], text: [c.text.red(), c.text.green(), c.text.blue()], danger: { let d = c.m("error", (255, 180, 171), 1.0); [d.red(), d.green(), d.blue()] }, see: card.alpha() });
    }

    /// the open menus' hold on the keyboard: let go for a capture, taken back after
    fn menus_keys(&mut self, on: bool) {
        if let Some(x) = &self.hub { x.p.hold_keys(on); }
        if let Some(x) = &self.launcher { x.p.hold_keys(on); }
        if let Some(x) = &self.settings_win { x.p.hold_keys(on); }
        if let Some(x) = &self.picker { x.p.hold_keys(on); }
        if let Some(x) = &self.appimg_win { x.p.hold_keys(on); }
        if let Some(x) = &self.dock_pick { x.p.hold_keys(on); }
    }

    fn draw_capture(&mut self) {
        let _prof = prof::Span::new("draw_capture");
        let Some(c) = &self.capture else { return };
        // (only a screen whose picture changed: the other one stays as it is; and at most a frame at a time)
        let due: Vec<(usize, String, wl_surface::WlSurface)> = c.surfs.iter().enumerate().filter(|(_, sf)| sf.configured && sf.size.0 > 0)
            .map(|(i, sf)| (i, c.cap.state_for(&sf.name), sf.layer.wl_surface().clone())).filter(|(i, key, _)| *key != c.surfs[*i].drawn).collect();
        for (i, key, surface) in due {
            if self.hold(&surface) { continue; }
            let Some(c) = &mut self.capture else { return };
            let sf = &mut c.surfs[i];
            let (w, h) = (sf.size.0 as i32 * sf.scale, sf.size.1 as i32 * sf.scale);
            if sf.pool.is_none() { sf.pool = SlotPool::new((w * h * 4) as usize * 2, &self.shm).ok(); }
            if sf.base.as_ref().is_none_or(|b| b.w != w as u32 || b.h != h as u32) { sf.base = capture::Base::new(&c.cap, &sf.name, w as u32, h as u32); }
            let Some(pool) = &mut sf.pool else { continue };
            let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { continue };
            sf.hits = capture::paint(&mut self.painter, canvas, w as u32, h as u32, sf.scale as f32, &c.cap, &sf.name, sf.base.as_ref());
            sf.drawn = key;
            let s = sf.layer.wl_surface();
            s.set_buffer_scale(sf.scale);
            s.damage_buffer(0, 0, w, h);
            if buffer.attach_to(s).is_ok() { sf.layer.commit(); }
        }
    }

    /// the menu gone (its frozen screens let go)
    fn close_capture(&mut self) {
        self.capture = None;
        self.menus_keys(true);
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }

    /// what was picked done: the picture cut and handed on, or the area recorded
    fn finish_capture(&mut self, action: capture::Hit) {
        let Some(c) = &self.capture else { return };
        let live = c.cap.has_sel() || (c.cap.mode == capture::Mode::Screen && !c.cap.screen.is_empty());
        if !live { return; }
        if !(action == capture::Hit::Record || c.cap.kind == capture::Kind::Video) { sounds::play("shutter"); }
        if action == capture::Hit::Record || c.cap.kind == capture::Kind::Video {
            let g = c.cap.geometry();
            self.close_capture();
            if let Some(g) = g { self.record_area(&g); }
            return;
        }
        let shot = c.cap.crop();
        // (pinned: where it was taken, on that screen)
        let at = c.cap.area().map(|(f, a)| (f.name.clone(), a));
        self.close_capture();
        let Some(shot) = shot else { return };
        if action == capture::Hit::Pin {
            if let Some((screen, a)) = at { if let Some(o) = self.bars.iter().find(|b| b.name == screen).map(|b| b.output.clone()) { self.add_pin(shot, &o, Some((a[0], a[1])), a[2], a[3]); } }
            return;
        }
        capture::finish(shot, action, at.map(|a| a.0).unwrap_or_default());
    }

    fn press_capture(&mut self, hit: capture::Hit) {
        use capture::Hit::*;
        let Some(c) = &mut self.capture else { return };
        match hit {
            Photo => c.cap.kind = capture::Kind::Photo,
            Video => c.cap.kind = capture::Kind::Video,
            Region => { c.cap.mode = capture::Mode::Region; }
            Screen => { c.cap.mode = capture::Mode::Screen; if c.cap.screen.is_empty() { c.cap.screen = c.cap.focused.clone(); } }
            Close => { self.close_capture(); return; }
            a => { self.finish_capture(a); return; }
        }
        self.draw_capture();
    }

    fn capture_key(&mut self, e: &KeyEvent) {
        use capture::Hit;
        let Some(c) = &mut self.capture else { return };
        let ctrl = self.ctrl;
        let photo = c.cap.kind == capture::Kind::Photo;
        let t = e.utf8.as_deref().unwrap_or("").to_lowercase();
        // (the key where that letter is on a US keyboard, when the layout in use types another:
        // Greek, Cyrillic…)
        let t = if matches!(t.as_str(), "f" | "c" | "e" | "p" | "t" | "q") { t } else {
            match e.raw_code { 33 => "f", 46 => "c", 18 => "e", 25 => "p", 20 => "t", 16 => "q", _ => t.as_str() }.to_string()
        };
        match e.keysym {
            Keysym::Escape => { self.close_capture(); return; }
            Keysym::Return | Keysym::KP_Enter => { let a = if !photo { Hit::Record } else if c.cap.edit { Hit::Edit } else { Hit::Save }; self.finish_capture(a); return; }
            Keysym::Tab => { c.cap.kind = if photo { capture::Kind::Video } else { capture::Kind::Photo }; }
            _ => match t.as_str() {
                "f" => { c.cap.mode = if c.cap.mode == capture::Mode::Screen { capture::Mode::Region } else { capture::Mode::Screen }; if c.cap.screen.is_empty() { c.cap.screen = c.cap.focused.clone(); } }
                // (a tool switched off loses its key too)
                k @ ("c" | "e" | "p" | "t" | "q") if photo => {
                    let (tool, hit) = match k { "c" => ("copy", Hit::Copy), "e" => ("edit", Hit::Edit), "p" => ("pin", Hit::Pin), "t" => ("text", Hit::Text), _ => ("qr", Hit::Qr) };
                    if (k != "c" || ctrl) && (c.cap.tools.iter().any(|x| x == tool) || (tool == "edit" && c.cap.edit)) { self.finish_capture(hit); }
                    return;
                }
                _ => return,
            },
        }
        self.draw_capture();
    }

    /// an area recorded (wf-recorder, to ~/Videos/Recordings); the Record tile stops it
    fn record_area(&mut self, geometry: &str) {
        if self.recording.is_some() { return; }
        let dir = format!("{}/Videos/Recordings", std::env::var("HOME").unwrap_or_default());
        let name = { let (h, m, sec) = stats::clock_parts().0; let d = wellbeing::today(); format!("{dir}/Recording_{}_{h:02}{m:02}{sec:02}.mp4", d.replace('-', "")) };
        let c = std::process::Command::new("sh").args(["-c", "mkdir -p \"$1\" && exec wf-recorder -g \"$3\" -f \"$2\"", "_", &dir, &name, geometry]).spawn();
        if let Ok(c) = c { self.recording = Some((c, Instant::now())); }
    }

    // ── AppImages ──

    fn toggle_appimages(&mut self, output: &wl_output::WlOutput) {
        if self.appimg_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { self.close_appimages(); return; }
        if let Some(w) = &mut self.appimg_win { w.p.gone(); }
        self.close_others("appimages");
        // (in the middle, or where you dragged it to: menus.moved.appimages)
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0));
        let p = if screen.0 > 0 {
            let p = self.make_panel(output, "monolith-native-appimages", Layer::Overlay, Anchor::TOP | Anchor::LEFT, (appimages::W, appimages::H), (0, 0), KeyboardInteractivity::OnDemand);
            p.layer.set_exclusive_zone(-1);
            let (top, left) = menu_place(screen, (appimages::W, appimages::H), "appimages", (0, 0));
            p.layer.set_margin(top, 0, 0, left);
            self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
            p.layer.commit();
            p
        } else { self.make_panel(output, "monolith-native-appimages", Layer::Overlay, Anchor::empty(), (appimages::W, appimages::H), (0, 0), KeyboardInteractivity::OnDemand) };
        self.appimg_win = Some(AppImgWin { p, st: appimages::State::new(), hits: Vec::new() });
    }

    /// the dock's + : the picker, over the dock (on the dock's side of the screen)
    fn open_dock_pick(&mut self, output: &wl_output::WlOutput) {
        if self.dock_pick.as_ref().is_some_and(|w| w.p.closing.is_none()) { return; }
        if let Some(w) = &mut self.dock_pick { w.p.gone(); }
        self.close_others("dockpick");
        let edge = self.dock_spec.edge.clone();
        let deep = (self.dock_spec.cell + 16.0) as i32 + desk::DOCK_MARGIN as i32 + 12;
        let anchor = match edge.as_str() { "top" => Anchor::TOP, "left" => Anchor::LEFT, "right" => Anchor::RIGHT, _ => Anchor::BOTTOM };
        let p = self.make_panel(output, "monolith-native-dock-pick", Layer::Overlay, anchor, (dockpick::W, dockpick::H), (0, 0), KeyboardInteractivity::Exclusive);
        p.layer.set_exclusive_zone(-1);
        match edge.as_str() { "top" => p.layer.set_margin(deep, 0, 0, 0), "left" => p.layer.set_margin(0, 0, 0, deep), "right" => p.layer.set_margin(0, deep, 0, 0), _ => p.layer.set_margin(0, 0, deep, 0) }
        p.layer.commit();
        self.dock_pick = Some(DockPickWin { p, st: dockpick::State::new(&self.painter.colors.text_hex), hits: Vec::new() });
        // (the caret blinks: drawn again now and then while it's open)
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(265)), |_, _, app: &mut App| {
            if app.dock_pick.is_none() { return calloop::timer::TimeoutAction::Drop; }
            app.draw_dock_pick();
            calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(265))
        });
    }

    /// a taskbar or dock app held a second: arranging (the app still held is the one carried: no
    /// letting go and picking it up again; where it's held from is taken once it has its arranging width)
    fn task_hold_check(&mut self) {
        if self.task_press.is_some_and(|(_, t)| t.elapsed() >= Duration::from_millis(1000)) && !self.task_held {
            self.task_held = true;
            self.task_edit = true;
            if let Some((i, _)) = self.task_press { if i < self.pinned.len() { self.task_drag = Some((i, f64::NAN, 0.0)); } }
            self.redraw_bars();
        }
    }

    /// the user card's power button pressed: it fills while held (from where a drain left it)
    fn whold_start(&mut self, wi: usize, id: u8) {
        if self.bye.is_some() { return; }
        let from = self.whold.as_ref().filter(|h| h.wi == wi && h.id == id && h.done.is_none()).and_then(|h| h.now()).map_or(0.0, |x| x.0);
        if self.whold.as_ref().is_some_and(|h| h.done.is_some()) { return; }
        let ticking = self.whold.is_some();
        self.whold = Some(WHold { wi, id, since: Some((Instant::now(), from)), drain: None, done: None });
        if ticking { return; }
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(16)), |_, _, app: &mut App| {
            let Some(h) = &mut app.whold else { return calloop::timer::TimeoutAction::Drop };
            let wi = h.wi;
            // (full and still held: it happens, the goodbye first)
            if h.since.is_some() && h.now().is_some_and(|x| x.0 >= 1.0) {
                h.since = None; h.done = Some(Instant::now());
                let action = match h.id { faces::SLEEP => "suspend", faces::REBOOT => "reboot", _ => "poweroff" };
                app.goodbye_start(action);
            }
            let over = app.whold.as_ref().is_none_or(|h| h.now().is_none());
            if over { app.whold = None; }
            if let Some(w) = app.widgets.get_mut(wi) { w.drawn.clear(); }
            app.draw_widget(wi);
            if over { calloop::timer::TimeoutAction::Drop } else { calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(16)) }
        });
    }

    fn close_dock_pick(&mut self) {
        if let Some(w) = &mut self.dock_pick { if w.p.closing.is_none() { w.p.closing = Some(Instant::now()); self.draw_dock_pick(); } }
    }

    fn draw_dock_pick(&mut self) {
        let _prof = prof::Span::new("draw_dock_pick");
        if let Some(s) = self.dock_pick.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let pinned: Vec<String> = self.pinned.iter().map(|(id, _)| id.clone()).collect();
        let Some(w) = &mut self.dock_pick else { return };
        if !w.p.configured { return; }
        w.p.first_draw();
        let progress = w.p.progress(150.0, 110.0);
        if w.p.closing.is_some() && progress <= 0.0 { w.p.gone(); self.dock_pick = None; return; }
        let sc = w.p.scale;
        let (pw, ph) = (dockpick::W as i32 * sc, dockpick::H as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize * 2).ok(); }
        let fx_anim = w.p.anim.or_fade(); let fade_a = w.p.alpha(); blur_follow(&mut w.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        w.hits = dockpick::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, &mut w.st, &pinned);
        // (opening and closing: grown in from the dock, as the other menus)
        if progress < 1.0 { let v = canvas.to_vec(); draw::still_apply(&v, canvas, pw as u32, ph as u32, progress, fade_a, fx_anim, 1.0); }
        let s = w.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        if w.st.moving() || w.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { w.p.layer.commit(); }
    }

    fn dock_pick_hit(&self, x: f64, y: f64) -> Option<dockpick::Hit> {
        let (x, y) = (x as f32, y as f32);
        self.dock_pick.as_ref()?.hits.iter().rev().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4.clone())
    }

    fn press_dock_pick(&mut self, h: dockpick::Hit) {
        match h {
            dockpick::Hit::Close => self.close_dock_pick(),
            dockpick::Hit::Clear => { if let Some(w) = &mut self.dock_pick { w.st.query.clear(); w.st.typed(); } self.draw_dock_pick(); }
            dockpick::Hit::App(app) => {
                let e = self.dock_pick.as_ref().and_then(|w| w.st.entry(&app));
                if let Some(e) = e { sounds::play("click"); self.pin_entry(&e); self.redraw_bars(); }
                if let Some(w) = &mut self.dock_pick { w.st.hover = None; }
                self.draw_dock_pick();
            }
        }
    }

    fn dock_pick_key(&mut self, e: &KeyEvent) {
        match e.keysym {
            Keysym::Escape => { self.close_dock_pick(); return; }
            Keysym::Return | Keysym::KP_Enter => {
                let pinned: Vec<String> = self.pinned.iter().map(|(id, _)| id.clone()).collect();
                let first = self.dock_pick.as_ref().and_then(|w| w.st.first(&pinned));
                if let Some(f) = first { self.pin_entry(&f); self.redraw_bars(); }
            }
            _ => {
                let (ctrl, shift) = (self.ctrl, self.mods4[3]);
                if let Some(w) = &mut self.dock_pick {
                    match typed::edit(&mut w.st.query, e.keysym, e.utf8.as_deref(), ctrl, shift, None, 200) { typed::Edit::Changed => w.st.typed(), typed::Edit::Handled => {} typed::Edit::None => return }
                }
            }
        }
        self.draw_dock_pick();
    }

    fn close_appimages(&mut self) {
        if let Some(w) = &mut self.appimg_win { if w.p.closing.is_none() { w.p.closing = Some(Instant::now()); self.draw_appimages(); } }
    }

    fn draw_appimages(&mut self) {
        let _prof = prof::Span::new("draw_appimages");
        if self.morph_has(self.appimg_win.as_ref().map(|w| &w.p)) { return; }
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.appimg_win.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let Some(w) = &mut self.appimg_win else { return };
        if !w.p.configured { return; }
        w.p.first_draw();
        let progress = w.p.progress(150.0, 110.0);
        if w.p.closing.is_some() && progress <= 0.0 { w.p.gone(); self.appimg_win = None; return; }
        let sc = w.p.scale;
        let (pw, ph) = (appimages::W as i32 * sc, appimages::H as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize * 2).ok(); }
        let fx_anim = w.p.anim.or_fade(); let fade_a = w.p.alpha(); blur_follow(&mut w.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&w.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        w.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match w.p.fade.frame(canvas, pw as usize, draw::fade_ms()) { Some(more) => { w.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &w.p.still { draw::still_apply(v, canvas, pw as u32, ph as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        w.hits = appimages::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, progress, &mut w.st);
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if w.p.fresh == 2 { w.p.fresh = 0; w.p.opened = Instant::now(); } draw::still_apply(&v, canvas, pw as u32, ph as u32, progress_now, fade_a, fx_anim, 1.0); w.p.still = Some(v); w.p.fade.reset(); } else { w.p.still = None; if still_mode == draw::Still::Paint { w.p.more = w.p.fade.present(canvas, pw as usize, !draw::no_fade() && (w.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150)), draw::fade_ms()); } }
        }
        morph_feed(&mut self.morph, w.p.morph, w.p.still.as_ref(), canvas, pw as usize, ph as usize);
        let s = w.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        if w.p.more || w.st.glide.moving() || w.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { w.p.layer.commit(); }
    }

    fn appimages_hit(&self, x: f64, y: f64) -> Option<appimages::Hit> {
        let w = self.appimg_win.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        w.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4)
    }

    /// AppImages dropped (or added): each set up in the background, a row saying how it's going
    fn add_appimages(&mut self, files: Vec<String>) { self.add_appimages_keep(files, appimages::keep_files()); }
    fn add_appimages_keep(&mut self, files: Vec<String>, keep: bool) {
        let Some(tx) = self.appimg_tx.clone() else { return };
        let mut any = false;
        for f in files {
            if !f.to_lowercase().ends_with(".appimage") && !std::path::Path::new(&f).is_file() { continue; }
            let name = std::path::Path::new(&f).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| f.clone());
            if let Some(w) = &mut self.appimg_win {
                w.st.jobs.retain(|j| j.file != f);
                w.st.jobs.push(appimages::Job { name, file: f.clone(), state: 0, error: String::new() });
            }
            let tx = tx.clone();
            std::thread::spawn(move || { let v = appimages::add(&f, keep); let _ = tx.send((f, v)); });
            any = true;
        }
        if any { self.draw_appimages(); self.appimg_spin(); }
    }

    /// the jobs' spinner turning while any is working
    fn appimg_spin(&mut self) {
        let working = self.appimg_win.as_ref().is_some_and(|w| w.st.jobs.iter().any(|j| j.state == 0));
        if !working { return; }
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(120)), |_, _, app: &mut App| { app.draw_appimages(); app.appimg_spin(); TimeoutAction::Drop });
    }

    /// one set up (or not): its row says so, and the list has it now
    fn appimg_done(&mut self, file: String, v: serde_json::Value) {
        let ok = v["ok"].as_bool() == Some(true);
        if ok { sounds::play("done"); } else { sounds::play("error"); }
        if let Some(w) = &mut self.appimg_win {
            if let Some(j) = w.st.jobs.iter_mut().find(|j| j.file == file) {
                j.state = if ok { 1 } else { 2 };
                if let Some(n) = v["name"].as_str().filter(|n| !n.is_empty()) { j.name = n.to_string(); }
                if let Some(f) = v["file"].as_str() { j.file = f.to_string(); }
                j.error = v["error"].as_str().unwrap_or("it couldn't be set up").to_string();
            }
            w.st.items = appimages::list();
        }
        pages::software_load();
        self.draw_appimages();
    }

    fn press_appimages(&mut self, hit: appimages::Hit) {
        use appimages::Hit::*;
        let Some(w) = &mut self.appimg_win else { return };
        let run = |file: &str| { let _ = std::process::Command::new("setsid").arg("-f").arg(file).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn(); };
        match hit {
            Close => { self.close_appimages(); return; }
            Folder => { let f = appimages::folder(); let _ = std::fs::create_dir_all(&f); let _ = std::process::Command::new("xdg-open").arg(&f).spawn(); }
            KeepFiles => { settings::write("software.appimagesKeep", (!appimages::keep_files()).into()); }
            Run(i) => { if let Some(it) = w.st.items.get(i) { sounds::play("launch"); run(&it.file); } }
            OpenJob(k) => { if let Some(j) = w.st.jobs.get(k) { sounds::play("launch"); run(&j.file); } }
            Add(i) => { if let Some(f) = w.st.items.get(i).map(|it| it.file.clone()) { self.add_appimages_keep(vec![f], true); return; } }
            Remove(i) => { if let Some(it) = w.st.items.get(i) { appimages::remove(&it.file, false); } w.st.items = appimages::list(); }
            // (twice: the first press asks, for 4 seconds)
            Delete(i) => {
                if w.st.confirm.is_some_and(|(k, t)| k == i && t.elapsed().as_secs() < 4) {
                    w.st.confirm = None;
                    if let Some(it) = w.st.items.get(i) { appimages::remove(&it.file, true); }
                    w.st.items = appimages::list();
                } else {
                    w.st.confirm = Some((i, Instant::now()));
                    let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(4050)), |_, _, app: &mut App| { app.draw_appimages(); TimeoutAction::Drop });
                }
            }
        }
        self.draw_appimages();
    }

    /// Settings, native, at a page (a tab id, "" the first)
    fn show_settings(&mut self, output: &wl_output::WlOutput, at: &str) {
        // (opened without a page: where it was left, the page and how far down)
        let last = if at.is_empty() { settings_last() } else { None };
        let at = last.as_ref().map_or(at, |l| l.0.as_str()).to_string();
        let at = at.as_str();
        let put_back = |st: &mut prefs::Prefs| if let Some((tab, scroll)) = &last { if st.tab == tab.as_str() { st.scroll = *scroll; st.pending_scroll = true; } };
        // (the window's background kept: it's the same window, only at another page)
        if let Some(w) = &mut self.settings_win { if w.p.closing.is_none() { let chrome = w.st.chrome.take(); w.st = prefs::Prefs::new(at); w.st.chrome = chrome; put_back(&mut w.st); self.draw_settings(); return; } w.p.gone(); }
        self.close_hub(); self.close_launcher(); self.close_picker();
        let sh = self.outputs.info(output).and_then(|i| i.logical_size).map_or(1080, |(_, h)| h.max(400) as u32);
        // (in the middle, or where you dragged Settings to: menus.moved.settings)
        let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0));
        // (a small screen, where it's shown smaller: as tall as that screen takes, in its own measure)
        let h = if fit_of(screen) < 1.0 { prefs::H.min(fit_screen(screen).1.saturating_sub(48)).max(360) } else { prefs::H.min(sh.saturating_sub(120)).max(360) };
        let p = if screen.0 > 0 {
            let p = self.make_panel(output, "monolith-native-settings", Layer::Overlay, Anchor::TOP | Anchor::LEFT, (prefs::W, h), (0, 0), KeyboardInteractivity::OnDemand);
            p.layer.set_exclusive_zone(-1);
            let (top, left) = menu_place(screen, (prefs::W, h), "settings", (0, 0));
            p.layer.set_margin(top, 0, 0, left);
            self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
            p.layer.commit();
            p
        } else { self.make_panel(output, "monolith-native-settings", Layer::Overlay, Anchor::empty(), (prefs::W, h), (0, 0), KeyboardInteractivity::OnDemand) };
        let mut st = prefs::Prefs::new(at);
        put_back(&mut st);
        self.settings_win = Some(SetWin { p, page_tab: st.tab, st, hits: Vec::new(), h, page_from: None });
    }

    /// a slider let go on Hyprland: its value written to the config file, once
    fn slide_flush(&mut self) {
        let Some((key, value)) = self.slide_pending.take() else { return };
        if key == "theme.blurStrength" { prefs::hypr_blur_write(value.as_f64().unwrap_or(3.0)); return; }
        prefs::niri_write(key, &value);
        if key.contains("layout/border") { draw::edges_load(); }
        if let Some(w) = &mut self.settings_win { w.st.refresh(); }
    }

    fn close_settings(&mut self) {
        self.slide_flush();
        updates::ABOUT_OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Some(w) = self.settings_win.as_ref().filter(|w| w.p.closing.is_none()) { settings_keep(w.st.tab, w.st.scroll); }
        if let Some(w) = &mut self.settings_win { if w.p.closing.is_none() { w.p.closing = Some(Instant::now()); self.draw_settings(); } }
    }

    /// the compositor's shortcuts paused while Settings records one, back as soon as it doesn't
    fn keys_inhibit_sync(&mut self) {
        let want = self.settings_win.as_ref().filter(|w| w.p.closing.is_none() && w.st.recording.is_some()).map(|w| w.p.layer.wl_surface().clone());
        if self.keys_inhibit.as_ref().map(|k| &k.0) == want.as_ref() { return; }
        if let Some((_, i)) = self.keys_inhibit.take() { i.destroy(); }
        if let (Some(s), Some(mgr), Some(seat)) = (want, &self.keys_inhibit_mgr, &self.seat) {
            let i = mgr.inhibit_shortcuts(&s, seat, &self.qh, ());
            self.keys_inhibit = Some((s, i));
        }
    }

    fn draw_settings(&mut self) {
        self.keys_inhibit_sync();
        let _prof = prof::Span::new("draw_settings");
        if self.morph_has(self.settings_win.as_ref().map(|w| &w.p)) { return; }
        if self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) && self.carried(1) { return; }
        prefs::SCREENS.store(self.bars.len().max(1), std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut l) = pages::SCREENS.lock() { *l = self.bars.iter().map(|b| (b.name.clone(), b.wall.size.0, b.wall.size.1)).collect(); }
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.settings_win.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        updates::ABOUT_OPEN.store(self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none() && w.st.file() == "About"), std::sync::atomic::Ordering::Relaxed);
        let _glass = match self.settings_win.as_ref() { Some(x) => self.glass_for(&x.p.output, self.glass_at.get(&x.p.layer.wl_surface().id()).copied(), x.p.size.0 as f32), None => finish::GlassCtx };
        let Some(w) = &mut self.settings_win else { return };
        if !w.p.configured { return; }
        w.p.first_draw();
        let progress = w.p.progress(150.0, 110.0);
        if w.p.closing.is_some() && progress <= 0.0 { w.p.gone(); self.settings_win = None; return; }
        let sc = w.p.scale;
        let (pw, ph) = (prefs::W as i32 * sc, w.h as i32 * sc);
        if w.p.pool.len() < (pw * ph * 4) as usize { w.p.pool.resize((pw * ph * 4) as usize * 2).ok(); }
        let fade_a = w.p.alpha(); { let anim = w.p.anim; blur_follow(&mut w.p, &self.compositor, progress, fade_a, anim); }
        let scan_live = finish::scan_live();
        let _lines_at = finish::scan_clock();
        let keep = w.p.scan_begin(self.scan_call) && scan_live;
        let Ok((buffer, canvas)) = w.p.pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&w.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        w.p.more = false;
        // (the list of sections on its way somewhere, or a page fading in: drawn each frame, no fade over it)
        // (everything on it moves by itself now, st.motion: no fade laid over a change)
        let live = true;
        let fading = !live && still_mode == draw::Still::Paint && self.in_frame && match w.p.fade.frame(canvas, pw as usize, draw::fade_ms()) { Some(more) => { w.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &w.p.still { draw::still_apply(v, canvas, pw as u32, ph as u32, progress, fade_a, w.p.anim, sc as f32); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        w.st.motion.instant = still_mode == draw::Still::Make;
        let _ptr = draw::pointer_ctx(w.p.layer.wl_surface().id().protocol_id(), sc as f32, (0.0, 0.0));
        barclock::SAMPLED.store(false, std::sync::atomic::Ordering::Relaxed);
        if keep && still_mode == draw::Still::Paint {
            // (left alone a moment, Cyberpunk's lines moving: kept, so they go on without all this)
            let mut kept = std::mem::take(&mut w.p.scan);
            let (painter, st, hits) = (&mut self.painter, &mut w.st, &mut w.hits);
            kept.build(canvas, pw as usize, |c| { *hits = prefs::paint(painter, c, pw as u32, ph as u32, sc as f32, progress, st); });
            w.p.scan = kept;
        } else {
        w.hits = prefs::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, progress, &mut w.st);
        if still_mode == draw::Still::Paint { w.p.scan.still_same(canvas); }
        }
        barclock::IN_SETTINGS.store(barclock::SAMPLED.load(std::sync::atomic::Ordering::Relaxed), std::sync::atomic::Ordering::Relaxed);
        w.st.motion.instant = false;
        // (the test session: the sliders on show, said whenever they change)
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() {
            static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
            let now = format!("{} {}|{}", w.st.file(), w.h, w.st.debug_sliders(&w.hits));
            if let Ok(mut l) = LAST.lock() { if *l != now { eprintln!("sliders: {now}"); *l = now; } }
        }
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if w.p.fresh == 2 { w.p.fresh = 0; w.p.opened = Instant::now(); } draw::still_apply(&v, canvas, pw as u32, ph as u32, progress_now, fade_a, w.p.anim, sc as f32); w.p.still = Some(v); w.p.fade.reset(); } else { w.p.still = None; if still_mode == draw::Still::Paint {
            w.page_tab = w.st.tab;
            let moving = w.st.side.moving || w.st.motion.moving;
            // (a bubble swinging under the pointer: drawn with each of the screen's frames until it's still)
            w.p.more = moving || draw::jiggling();
        } }
        }
        morph_feed(&mut self.morph, w.p.morph, w.p.still.as_ref(), canvas, pw as usize, ph as usize);
        let s = w.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        if w.p.more || w.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        // (nothing on it moves but Cyberpunk's lines: their next frame, scan_frame)
        else if scan_live { s.frame(&self.qh, ScanFrame(s.clone(), w.p.scan_turn)); }
        let s = &s.clone();
        w.p.shadow_frame(None, w.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { w.p.layer.commit(); }
    }

    fn settings_hit(&self, x: f64, y: f64) -> Option<prefs::Hit> {
        let w = self.settings_win.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        w.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4.clone())
    }

    fn press_settings(&mut self, hit: prefs::Hit) {
        let Some(w) = &mut self.settings_win else { return };
        let d = w.st.press(hit);
        self.settings_do(d);
    }

    /// a shortcut changed, added or taken away (scripts/keys.py: it checks with niri or Hyprland and
    /// undoes what they don't take); what went wrong said on its row. Whether it went
    fn keys_py(&mut self, key: &str, args: &[&str]) -> bool {
        let Some(d) = makepal::shell_dir() else { return false };
        let out = std::process::Command::new("python3").arg(d.join("scripts/keys.py")).args(args).stderr(std::process::Stdio::null()).output().map(|o| o.stdout).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_slice(&out).unwrap_or_default();
        if v["ok"].as_bool() == Some(true) {
            if let Some(w) = &mut self.settings_win { w.st.bind_msg = None; w.st.refresh(); }
            self.draw_settings();
            return true;
        }
        let err = v["error"].as_str().unwrap_or("That didn't work").to_string();
        // (another shortcut has those keys: it can give them up, unless it's in your own config)
        let can = err.contains("is already used in") && !err.contains("your own config");
        let keys = args.get(if args.first() == Some(&"change") { 2 } else { 1 }).copied().unwrap_or("").to_string();
        self.bind_said(key, &keys, err, can);
        false
    }

    fn bind_said(&mut self, key: &str, keys: &str, msg: String, can_replace: bool) {
        if let Some(w) = &mut self.settings_win {
            if let Some(i) = w.st.rows.iter().position(|r| r.key == key) { w.st.bind_msg = Some((i, keys.to_string(), msg, can_replace)); }
        }
        self.draw_settings();
    }

    /// what the native Settings asked for: a setting written (and acted on), a button's action
    /// the shell's colours changed (a new wallpaper, style or colour theme): everything again
    fn palette_check(&mut self) {
        let stamp = palette::stamp();
        if stamp == self.palette_stamp { return; }
        self.palette_stamp = stamp;
        self.painter.colors = palette::load();
        self.fx_colors();
        if hypr::here() { let v = prefs::load(); self.hyprdesk.sync(&v, &self.painter.colors, false); }
        for b in &mut self.bars { b.drawn.clear(); if let Some(d) = &mut b.dock { d.drawn.clear(); } for m in &mut b.minis { m.drawn.clear(); } }
        for w in &mut self.widgets { w.drawn.clear(); }
        self.icons_restyle();
        self.refresh();
        self.draw_widgets(); self.draw_hub(); self.draw_launcher(); self.draw_popups(); self.draw_settings();
        // (the wallpaper picker too: its Dark and Light show at once)
        self.draw_picker();
    }

    /// The pointer hiding by itself (Devices → Keyboard & mouse) is the compositor's to do: told a
    /// moment after the last change, so a slider being dragged writes its config once. `value`:
    /// what `key` was just set to (None: back to its default; the file may not have it yet)
    fn pointer_hide_sync(&mut self, key: &str, value: Option<&serde_json::Value>) {
        static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mine = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        let cur = prefs::load();
        let pick = |k: &str| if key.ends_with(k) { value.cloned().unwrap_or(serde_json::Value::Null) } else { cur["input"][k].clone() };
        let (on, secs) = (pick("hidePointer").as_bool() == Some(true), pick("hidePointerAfter").as_f64().unwrap_or(3.0));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            if TURN.load(Ordering::Relaxed) == mine { prefs::pointer_hide_apply(on, secs); }
        });
    }

    fn settings_do(&mut self, d: prefs::Do) {
        // (the colours' settings: made again at once, not on the next look at the settings file)
        let colours = matches!(&d, prefs::Do::Write(k, _) | prefs::Do::Unset(k) if k.starts_with("theme.") || k.starts_with("apps."));
        // (the bar's and the mini bars' settings: at once too, not on the next look a second later)
        let bar_now = matches!(&d, prefs::Do::Write(k, _) | prefs::Do::Unset(k) if k.starts_with("bar.") || k.starts_with("quick.") || k.starts_with("dock."));
        let picture = matches!(&d, prefs::Do::Write(k, _) | prefs::Do::Unset(k) if *k == "general.avatar");
        self.settings_do_inner(d);
        if picture { pages::redraw(); }
        if colours { self.makepal.request(); }
        if bar_now && self.lock.is_none() { self.island_settings(); for i in 0..self.bars.len() { self.draw_minis(i); } self.redraw_bars(); }
    }

    fn settings_do_inner(&mut self, d: prefs::Do) {
        match &d {
            prefs::Do::Write(_, serde_json::Value::Bool(b)) => sounds::play(if *b { "toggle-on" } else { "toggle-off" }),
            prefs::Do::Write(..) | prefs::Do::Act(_) | prefs::Do::Unset(_) => sounds::play("click"),
            _ => {}
        }
        match d {
            prefs::Do::Nothing => {}
            prefs::Do::Close => { self.close_settings(); return; }
            prefs::Do::Unset(key) if key.starts_with("bind:") => { self.keys_py(key, &["remove", &key[5..]]); return; }
            // (the screens where they were dragged: each one's position in niri's config)
            prefs::Do::Write("arrange", value) => {
                // (mango: every screen's place in one go, one reload)
                if mango::here() {
                    let moves: Vec<(String, String, serde_json::Value)> = value.as_array().into_iter().flatten().filter_map(|s| Some((s["name"].as_str()?.to_string(), "position".to_string(), serde_json::Value::String(format!("x={} y={}", s["x"].as_i64()?, s["y"].as_i64()?))))).collect();
                    prefs::mango_screens(&moves);
                }
                for s in value.as_array().into_iter().flatten() {
                    if mango::here() { break; }
                    let (Some(n), Some(x), Some(y)) = (s["name"].as_str(), s["x"].as_i64(), s["y"].as_i64()) else { continue };
                    if n.contains('"') || n.contains('\\') { continue; }
                    prefs::niri_write(&format!("niri:output \"{n}\"|position"), &serde_json::Value::String(format!("x={x} y={y}")));
                    // (niri reads its config again only on its next look at the file: set live too,
                    // or the page read the old places back and the screens jumped back)
                    if niri_here() {
                        let _ = std::process::Command::new("niri").args(["msg", "output", n, "position", "set", "--", &x.to_string(), &y.to_string()])
                            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                    }
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                // (and read once more when the compositor has settled)
                let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(800)), |_, _, app: &mut App| {
                    if let Some(w) = &mut app.settings_win { if !w.st.arr.dirty && w.st.arr.drag.is_none() { w.st.arr.load(); } }
                    app.draw_settings();
                    calloop::timer::TimeoutAction::Drop
                });
                return;
            }
            // (HDMI scaling: once the clicks stop, since every change turns the screen off and on)
            prefs::Do::Write(key, value) if key.starts_with("underscan:") => {
                let name = key[10..].to_string();
                let pct = value.as_f64().unwrap_or(0.0);
                if let Ok(mut u) = prefs::underscan().lock() { u["outputs"][name.as_str()]["pct"] = pct.into(); }
                self.underscan_gen += 1;
                let n_gen = self.underscan_gen;
                let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(900)), move |_, _, app: &mut App| {
                    if app.underscan_gen == n_gen {
                        if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("python3").arg(d.join("scripts/underscan.py")).args(["set", &name, &format!("{pct:.1}")]).spawn(); }
                    }
                    calloop::timer::TimeoutAction::Drop
                });
                self.draw_settings();
                return;
            }
            prefs::Do::Write(key, value) if key.starts_with("animations.workspaceSwitch.") => {
                settings::write(key, value);
                wsfx::apply();
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a mini bar's place, when it shows, its modules: bar.minis)
            // (not its modules' chips, "mini:mod": those came here too and were written into a field
            // with no name, so no module was ever added and every mini bar stayed empty, unseen)
            prefs::Do::Write(key, value) if key.starts_with("mini:") && key != "mini:mod" => {
                let rest = &key[5..];
                let (i, what) = rest.split_once(':').unwrap_or(("0", ""));
                let mut l = settings::get("bar.minis").as_array().cloned().unwrap_or_default();
                if let Some(m) = l.get_mut(i.parse::<usize>().unwrap_or(usize::MAX)).filter(|_| !what.is_empty()) { m[what] = value; }
                settings::write("bar.minis", serde_json::Value::Array(l));
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (each screen its own lock screen, or one for all: as the shell switches it, every screen
            // starting from a copy of the shared layout; back, the first screen's is the shared one)
            prefs::Do::Write("lock:perScreen", value) => {
                let on = value.as_bool() == Some(true);
                let lv = settings::get("lock");
                if on != (lv["perScreen"].as_bool() == Some(true)) {
                    let names: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect();
                    let first = names.first().cloned().unwrap_or_default();
                    let items = lv["items"].as_array().cloned().unwrap_or_default();
                    if on {
                        let mut out = Vec::new();
                        for (k, n) in names.iter().enumerate() { for (j, it) in items.iter().enumerate() { let mut c = it.clone(); c["id"] = format!("{}-{k}-{j}", it["id"].as_str().unwrap_or("w")).into(); c["screen"] = n.clone().into(); out.push(c); } }
                        settings::write("lock.items", serde_json::Value::Array(out));
                        if lv["password"].is_object() { for n in &names { settings::write(&format!("lock.passwordAt.{}", n.replace('.', "_")), lv["password"].clone()); } }
                    } else {
                        let out: Vec<serde_json::Value> = items.into_iter().filter(|i| { let sc = i["screen"].as_str().unwrap_or(""); sc.is_empty() || sc == first }).map(|mut i| { i["screen"] = "".into(); i }).collect();
                        settings::write("lock.items", serde_json::Value::Array(out));
                        let pa = lv["passwordAt"][first.replace('.', "_").as_str()].clone();
                        if pa.is_object() { settings::write("lock.password", pa); }
                        settings::unset("lock.passwordAt");
                    }
                    settings::write("lock.perScreen", on.into());
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a ready-made set of niri's animations: each one set, or back to niri's own)
            // (one of niri's animations changed from its card: shown at once, written a moment after the last change)
            prefs::Do::Write(key, value) if key.starts_with("anim:") && key != "anim:preset" => {
                let Some(w) = &mut self.settings_win else { return };
                if let Some((name, val)) = pages::anim_change(key, &value, &w.st.niri) {
                    match &val { Some(v) => { w.st.niri.insert(format!("animations|{name}"), serde_json::Value::String(v.clone())); } None => { w.st.niri.remove(&format!("animations|{name}")); } }
                    if let Ok(mut l) = pages::ANIM_PENDING.lock() { l.retain(|x| x.0 != name); l.push((name, val)); }
                    let generation = pages::ANIM_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(350)), move |_, _, _app: &mut App| {
                        if pages::ANIM_GEN.load(std::sync::atomic::Ordering::Relaxed) == generation { std::thread::spawn(pages::anim_flush); }
                        TimeoutAction::Drop
                    });
                    w.st.rows = prefs::rows_of(&w.st.v, &w.st.niri, w.st.file());
                }
                self.draw_settings();
                return;
            }
            prefs::Do::Write("anim:preset", value) => {
                if let (Some(set), true) = (prefs::ANIM_PRESETS.iter().find(|(n, _)| Some(*n) == value.as_str()), mango::here()) {
                    for k in pages::MANGO_ANIMS { prefs::mango_anim(k, set.1.iter().find(|(n, _)| n == k).map(|x| x.1)); }
                } else if let (Some(set), Some(d)) = (prefs::ANIM_PRESETS.iter().find(|(n, _)| Some(*n) == value.as_str()), makepal::shell_dir()) {
                    let nd = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
                    let script = d.join("scripts/niri_conf.py");
                    for k in prefs::ANIM_KINDS {
                        let mut c = std::process::Command::new("python3");
                        c.arg(&script);
                        match set.1.iter().find(|(n, _)| n == k) { Some((_, v)) => { c.args(["set", &nd, "animations", k, v]); } None => { c.args(["unset", &nd, "animations", k]); } }
                        let _ = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                    }
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a window border's colours, niri: one colour, or a gradient from it to another at an angle)
            // (Fastfetchlings: a preset used, copied, deleted (asked twice), edited, given a picture or its size)
            prefs::Do::Write(key, value) if key.starts_with("ff:") => {
                let name = value.as_str().unwrap_or("").to_string();
                match key {
                    "ff:use" => pages::ff_run(vec!["apply".into(), name]),
                    "ff:copy" => pages::ff_run(vec!["duplicate".into(), name]),
                    "ff:text" => pages::ff_run(vec!["text".into(), name]),
                    "ff:delete" => { if pages::ff_arm(&name) { pages::ff_run(vec!["delete".into(), name]); } }
                    "ff:size" => { if let Some((n, sz)) = name.split_once('\u{1f}') { pages::ff_run(vec!["picsize".into(), n.into(), sz.into()]); } }
                    "ff:edit" => {
                        let f = format!("{}/.config/monolith/fastfetch/{name}.jsonc", std::env::var("HOME").unwrap_or_default());
                        let t = launcher::terminal_argv();
                        if let Some((first, rest)) = t.split_first() { let _ = std::process::Command::new(first).args(rest).args(["sh", "-c", "${EDITOR:-nano} \"$1\"", "_"]).arg(&f).spawn(); }
                        self.close_settings();
                        return;
                    }
                    "ff:picture" => {
                        std::thread::spawn(move || {
                            let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", &format!("--title=A picture for {name}"), "--file-filter=Pictures | *.png *.jpg *.jpeg *.webp *.gif *.PNG *.JPG *.JPEG"]).output() else { return };
                            let f = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if !f.is_empty() { pages::ff_run(vec!["picture".into(), name, f]); }
                        });
                    }
                    _ => {}
                }
                self.draw_settings();
                return;
            }
            // (Monitors: the screen to set up; a resolution (at its fastest rate); a Hyprland mirror)
            prefs::Do::Write("display:pick", value) => { if let Ok(mut p) = prefs::DISPLAY_PICK.lock() { *p = value.as_str().unwrap_or("").to_string(); } if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); return; }
            prefs::Do::Write(key, value) if key.starts_with("dispsize:") => {
                prefs::niri_write(&format!("niri:{}|mode", &key[9..]), &value);
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(1200)), |_, _, app: &mut App| { if let Some(w) = &mut app.settings_win { w.st.refresh(); } app.draw_settings(); TimeoutAction::Drop });
                return;
            }
            // (a screen turned: the compositor's, read back once it has turned)
            prefs::Do::Write(key, value) if key.starts_with("disprot:") => {
                prefs::niri_write(&format!("niri:{}|transform", &key[8..]), &value);
                let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(1200)), |_, _, app: &mut App| { if let Some(w) = &mut app.settings_win { w.st.refresh(); } app.draw_settings(); TimeoutAction::Drop });
                return;
            }
            prefs::Do::Write(key, value) if key.starts_with("hyprmirror:") => {
                if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("python3").arg(d.join("scripts/hypr_monitors.py")).args(["set", &key[11..], "mirror", value.as_str().unwrap_or("")]).status(); }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (Startup apps: what's typed to find one; an app switched on or off; an AppImage run, set up or taken off)
            // (Where menus open: the default out of the bar; a menu's own two choices, as Menus.qml setOwn)
            prefs::Do::Write("menus:barplace", value) => {
                settings::write("menus.barPlace", value);
                if settings::get("menus.position").as_str() == Some("top") { settings::write("menus.position", "center".into()); }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write(key, value) if key.starts_with("menuown:") || key.starts_with("menufloat:") => {
                let (id, is_bar) = match key.strip_prefix("menuown:") { Some(i) => (i, true), None => (&key[10..], false) };
                let (mut bar, mut fl) = pages::menu_own(&prefs::load(), id);
                if is_bar { bar = value.as_str().unwrap_or("same").to_string(); } else { fl = value.as_str().unwrap_or("").to_string(); }
                let (bk, pk) = (format!("menus.barPlaces.{id}"), format!("menus.positions.{id}"));
                if bar == "same" { if fl.is_empty() { settings::unset(&bk); } else { settings::write(&bk, "same".into()); } } else { settings::write(&bk, bar.into()); }
                if fl.is_empty() { settings::unset(&pk); } else { settings::write(&pk, fl.into()); }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a keyboard language picked: in, or out when it's in; four at most)
            prefs::Do::Write("kb:layouts", value) => {
                let code = value.as_str().unwrap_or("").to_string();
                let cur = prefs::niri_read(&["input/keyboard/xkb|layout".to_string()]).get("input/keyboard/xkb|layout").and_then(|x| x.as_str()).map(|t| t.trim_matches('"').to_string()).unwrap_or_default();
                let mut l: Vec<String> = cur.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                if let Some(k) = l.iter().position(|x| *x == code) { if l.len() > 1 { l.remove(k); } } else if l.len() < 4 && !code.is_empty() { l.push(code); }
                prefs::niri_write("niri-str:input/keyboard/xkb|layout", &serde_json::Value::String(l.join(",")));
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write("dock:radiuspx", value) => { settings::write("dock.radius", value); if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); return; }
            prefs::Do::Write("apps:find", value) => { if let Ok(mut f) = pages::APPS_FIND.lock() { *f = value.as_str().unwrap_or("").to_string(); } self.draw_settings(); return; }
            prefs::Do::Write("app:toggle", value) => {
                let id = value.as_str().unwrap_or("").to_string();
                let mut l: Vec<serde_json::Value> = settings::get("search.hidden").as_array().cloned().unwrap_or_default();
                if let Some(k) = l.iter().position(|x| x.as_str() == Some(id.as_str())) { l.remove(k); } else if !id.is_empty() { l.push(id.into()); }
                settings::write("search.hidden", serde_json::Value::Array(l));
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write("app:open", value) => {
                if let Some(e) = launcher::apps().into_iter().find(|e| Some(e.id.as_str()) == value.as_str()) { sounds::play("launch"); launcher::launch(&e); }
                return;
            }
            prefs::Do::Write("startup:find", value) => { if let Ok(mut f) = pages::STARTUP_FIND.lock() { *f = value.as_str().unwrap_or("").to_string(); } self.draw_settings(); return; }
            prefs::Do::Write("su:toggle", value) => {
                let id = value.as_str().unwrap_or("").to_string();
                let on = pages::SOFTWARE.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.apps.iter().find(|a| a.0 == id).map(|a| a.3))).unwrap_or(false);
                if !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || " ._-".contains(c)) {
                    if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("python3").arg(d.join("scripts/startup.py")).args(["set", &id, if on { "off" } else { "on" }]).status(); }
                }
                pages::software_load();
                return;
            }
            prefs::Do::Write("ai:run", value) => { if let Some(f) = value.as_str() { let _ = std::process::Command::new(f).spawn(); } return; }
            prefs::Do::Write("ai:add", value) => { if let Some(f) = value.as_str() { appimages::add(f, true); } pages::software_load(); return; }
            prefs::Do::Write("ai:remove", value) => { if let Some(f) = value.as_str() { appimages::remove(f, false); } pages::software_load(); return; }
            // (a sound pack picked: heard at once, the style's own sounds off then)
            prefs::Do::Write("snd:pack", value) => {
                settings::write("sounds.pack", value);
                settings::write("sounds.followStyle", false.into());
                sounds::demo();
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (Edit colours: one colour set or put back; the whole theme turned)
            prefs::Do::Write(key, value) if key.starts_with("ovr:") || key == "ovr:reset" || key == "adj:reset" || key == "adj:set" => {
                let v = prefs::load();
                let Some((tkey, _, _)) = makepal::shell_dir().and_then(|d| makepal::editing(&v, &d)) else { return };
                if key == "adj:reset" || key == "adj:set" {
                    let (what, x) = if key == "adj:reset" { (value.as_str().unwrap_or("").to_string(), 0.0) } else { (value["k"].as_str().unwrap_or("").to_string(), value["v"].as_f64().unwrap_or(0.0)) };
                    if ["hue", "saturation", "brightness", "contrast"].contains(&what.as_str()) {
                        let mut all = settings::get("theme.adjust"); if !all.is_object() { all = serde_json::json!({}); }
                        let mut mine = all[&tkey].clone(); if !mine.is_object() { mine = serde_json::json!({}); }
                        if let Some(o) = mine.as_object_mut() { if x != 0.0 { o.insert(what, x.round().into()); } else { o.remove(&what); } }
                        if let Some(o) = all.as_object_mut() { if mine.as_object().is_some_and(|m| m.is_empty()) { o.remove(&tkey); } else { o.insert(tkey.clone(), mine); } }
                        settings::write("theme.adjust", all);
                    }
                } else {
                    let (k, x) = if key == "ovr:reset" { (value.as_str().unwrap_or("").to_string(), None) } else { (key[4..].to_string(), value.as_str().map(String::from)) };
                    let mut all = settings::get("theme.overrides"); if !all.is_object() { all = serde_json::json!({}); }
                    let mut mine = all[&tkey].clone(); if !mine.is_object() { mine = serde_json::json!({}); }
                    if let Some(o) = mine.as_object_mut() { match x { Some(c) => { o.insert(k, c.into()); } None => { o.remove(&k); } } }
                    if let Some(o) = all.as_object_mut() { if mine.as_object().is_some_and(|m| m.is_empty()) { o.remove(&tkey); } else { o.insert(tkey.clone(), mine); } }
                    settings::write("theme.overrides", all);
                }
                self.makepal.request();
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write(key, value) if key.starts_with("colour:") => {
                settings::write(&key[7..], value);
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write(key, value) if key.starts_with("border:") => {
                let rest = &key[7..];
                let (side, what) = rest.split_once(':').unwrap_or(("active", "mode"));
                if side != "active" && side != "inactive" { return; }
                let niri = prefs::niri_read(&[format!("layout/border|{side}-color"), format!("layout/border|{side}-gradient")]);
                let (mut a, mut b, mut angle) = prefs::border_side(&niri, side);
                let hex = |v: &serde_json::Value| v.as_str().map(|t| t.trim().to_string()).filter(|t| t.starts_with('#') && (t.len() == 7 || t.len() == 9) && t[1..].chars().all(|c| c.is_ascii_hexdigit()));
                let acc = { let c = self.painter.colors.accent; format!("#{:02x}{:02x}{:02x}", (c.blue() * 255.0) as u8, (c.green() * 255.0) as u8, (c.red() * 255.0) as u8) };
                match what {
                    "mode" => { if value.as_str() == Some("fade") { if b.is_empty() { b = acc; } } else { b.clear(); } }
                    "a" => { if let Some(h) = hex(&value) { a = h; } }
                    "b" => { if let Some(h) = hex(&value) { b = h; } }
                    _ => { angle = value.as_f64().unwrap_or(angle); }
                }
                let nd = format!("{}/niri", std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", std::env::var("HOME").unwrap_or_default())));
                // (mango: one colour a side, focus_color and border_color)
                if mango::here() {
                    if what == "a" { if let Some(c) = prefs::mango_colour_out(&a) { prefs::mango_set(&[(if side == "active" { "focus_color" } else { "border_color" }, c)]); } }
                } else
                // (Hyprland: its own borders file, scripts/hypr_borders.py, the width kept)
                if let (true, Some(d)) = (hypr::here(), makepal::shell_dir()) {
                    let script = d.join("scripts/hypr_borders.py");
                    let mut cur: serde_json::Value = std::process::Command::new("python3").arg(&script).arg("read").output().ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).filter(|x: &serde_json::Value| x.is_object()).unwrap_or_else(|| serde_json::json!({}));
                    cur[side] = serde_json::json!({ "a": a, "b": b, "angle": angle.round() });
                    let _ = std::process::Command::new("python3").arg(&script).arg("apply").arg(cur.to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                } else if let Some(d) = makepal::shell_dir() {
                    let script = d.join("scripts/niri_conf.py");
                    let run = |args: &[&str]| { let _ = std::process::Command::new("python3").arg(&script).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); };
                    if b.is_empty() { run(&["unset", &nd, "layout/border", &format!("{side}-gradient")]); }
                    else { run(&["set", &nd, "layout/border", &format!("{side}-gradient"), &format!("from=\"{a}\" to=\"{b}\" angle={}", angle.round())]); }
                    run(&["set", &nd, "layout/border", &format!("{side}-color"), &format!("\"{a}\"")]);
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a screen's workspaces: every screen's written at once, in order, scripts/workspaces.py)
            prefs::Do::Write("wscount:*", value) => {
                let n = value.as_f64().unwrap_or(0.0).round() as i64;
                let n = if n <= 0 { None } else { Some(n.min(31).to_string()) };
                std::thread::spawn(move || { prefs::mango_tags(n.as_deref()); });
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write(key, value) if key.starts_with("wscount:") => {
                let name = &key[8..];
                let (screens, counts) = prefs::workspaces().lock().map(|w| w.clone()).unwrap_or_default();
                let list: Vec<serde_json::Value> = screens.iter().map(|n| { let c = if n == name { value.as_f64().unwrap_or(0.0) } else { counts[n.as_str()].as_f64().unwrap_or(0.0) }; serde_json::json!([n, c.round() as i64]) }).collect();
                if let Some(d) = makepal::shell_dir() {
                    let _ = std::process::Command::new("python3").arg(d.join("scripts/workspaces.py")).arg("apply").arg(serde_json::json!({ "screens": list }).to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (the bar's modules arranged: its zones, and where the free ones sit along it)
            prefs::Do::Write("bar:zones", value) => {
                settings::write("bar.modules", value["modules"].clone());
                settings::write("bar.freeAt", value["freeAt"].clone());
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.refresh();
                self.draw_settings();
                return;
            }
            // (the bar or the dock on a screen: in or out of the list of screens without it)
            prefs::Do::Write(key, value) if key.starts_with("scrbar:") || key.starts_with("scrdock:") => {
                let (list, name) = if let Some(n) = key.strip_prefix("scrbar:") { ("bar.hiddenScreens", n) } else { ("dock.hiddenScreens", &key[8..]) };
                let mut l: Vec<String> = settings::get(list).as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                l.retain(|x| x != name);
                if value.as_bool() == Some(false) { l.push(name.to_string()); }
                settings::write(list, serde_json::json!(l));
                (self.pinned, self.hidden_screens) = bar_settings();
                self.redraw_bars();
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a sound effect's switch: sounds.events, each event by name)
            prefs::Do::Write(key, value) if key.starts_with("sndev:") => {
                settings::write(&format!("sounds.events.{}", &key[6..]), value);
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (a timed wallpaper's time: only a real one, written 07:30)
            prefs::Do::Write(key, value) if key.starts_with("pltime:") => {
                let i: usize = key[7..].parse().unwrap_or(usize::MAX);
                let t = value.as_str().unwrap_or("").trim().to_string();
                if let Some((h, m)) = t.split_once(':') {
                    if let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) {
                        if h < 24 && m < 60 {
                            let mut l = settings::get("wallpaper.playlist.times").as_array().cloned().unwrap_or_default();
                            if let Some(e) = l.get_mut(i) { e["at"] = format!("{h:02}:{m:02}").into(); }
                            settings::write("wallpaper.playlist.times", serde_json::Value::Array(l));
                        }
                    }
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (your own idle actions: one's after / command / when back, idle.actions)
            prefs::Do::Write(key, value) if key.starts_with("idleact:") => {
                let rest = &key[8..];
                let (i, what) = rest.split_once(':').unwrap_or(("0", ""));
                let mut l = settings::get("idle.actions").as_array().cloned().unwrap_or_default();
                if let Some(a) = l.get_mut(i.parse::<usize>().unwrap_or(usize::MAX)) { a[what] = value; }
                settings::write("idle.actions", serde_json::Value::Array(l));
                self.setup_idle();
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (Hyprland's apps without a title bar: kept as a list)
            prefs::Do::Write("desk:nobar", value) => {
                let l: Vec<String> = value.as_str().unwrap_or("").split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                settings::write("desktop.noBar", serde_json::json!(l));
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (Quick access's edges: kept as a list)
            prefs::Do::Write("quick:edges", value) => {
                let l: &[&str] = match value.as_str().unwrap_or("all") { "left" => &["left"], "right" => &["right"], "top" => &["top"], "bottom" => &["bottom"], "sides" => &["left", "right"], "topbottom" => &["top", "bottom"], _ => &["left", "right", "top", "bottom"] };
                settings::write("quick.edges", serde_json::json!(l));
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (night light's hours: only a time like 21:00, written 21:00)
            prefs::Do::Write(key, value) if key == "nightlight.from" || key == "nightlight.to" => {
                let t = value.as_str().unwrap_or("").trim().to_string();
                if let Some((h, m)) = t.split_once(':') {
                    if let (Ok(h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) { if h < 24 && m < 60 { settings::write(key, format!("{h:02}:{m:02}").into()); } }
                }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            // (an app picked from the add row's list: its command; one of Monolith's: that instead)
            prefs::Do::Write("bind:app", value) => {
                if let Some(c) = value.as_str().and_then(pages::app_command) { *prefs::bind_cmd().lock().unwrap_or_else(|e| e.into_inner()) = c; prefs::bind_mono().lock().unwrap_or_else(|e| e.into_inner()).clear(); }
                prefs::BIND_ALL.store(false, std::sync::atomic::Ordering::Relaxed);
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                self.draw_settings();
                return;
            }
            prefs::Do::Write("bind-mono", value) => {
                let v = value.as_str().unwrap_or("").to_string();
                if !v.is_empty() { prefs::bind_cmd().lock().unwrap_or_else(|e| e.into_inner()).clear(); }
                *prefs::bind_mono().lock().unwrap_or_else(|e| e.into_inner()) = v;
                self.draw_settings();
                return;
            }
            prefs::Do::Write(key, value) if key == "bind-cmd" => { if value.as_str().is_some_and(|v| !v.trim().is_empty()) { prefs::bind_mono().lock().unwrap_or_else(|e| e.into_inner()).clear(); } *prefs::bind_cmd().lock().unwrap_or_else(|e| e.into_inner()) = value.as_str().unwrap_or("").trim().to_string(); self.draw_settings(); return; }
            prefs::Do::Write(key, value) if key.starts_with("bind") => {
                if value["clear"].as_bool() == Some(true) { self.keys_py(key, &["clear", &key[5..]]); return; }
                let keys = value["keys"].as_str().unwrap_or("").to_string();
                let replace = value["replace"].as_bool() == Some(true);
                let mut args: Vec<String> = if key == "bind-add" {
                    let cmd = prefs::bind_cmd().lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let mono = prefs::bind_mono().lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if cmd.is_empty() && mono.is_empty() { self.bind_said(key, &keys, "Pick an app, type a command or pick one of Monolith's first (the rows above)".into(), false); return; }
                    let what = if !mono.is_empty() { serde_json::json!({ "type": "monolith", "sub": mono }) } else { serde_json::json!({ "type": "app", "cmd": cmd }) };
                    vec!["add".into(), keys.clone(), what.to_string()]
                } else { vec!["change".into(), key[5..].to_string(), keys.clone()] };
                if replace { args.push("--replace".into()); }
                let a: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
                if self.keys_py(key, &a) && key == "bind-add" { prefs::bind_cmd().lock().unwrap_or_else(|e| e.into_inner()).clear(); prefs::bind_mono().lock().unwrap_or_else(|e| e.into_inner()).clear(); if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); }
                return;
            }
            prefs::Do::Unset(key) => {
                // (the style put back to the default: the workspaces the Christmas style took back too)
                if key == "theme.style" {
                    let kept = settings::get("bar.wsBeforeChristmas");
                    if !kept.is_null() {
                        if settings::get("bar.workspaces").as_str() == Some("stockings") {
                            match kept.as_str() { Some(k) if !k.is_empty() => { settings::write("bar.workspaces", k.into()); } _ => { settings::unset("bar.workspaces"); } }
                        }
                        settings::unset("bar.wsBeforeChristmas");
                    }
                }
                settings::unset(key);
                if key == "input.hidePointer" || key == "input.hidePointerAfter" { self.pointer_hide_sync(key, None); }
                if key.starts_with("theme.") { self.makepal.request(); }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
            }
            prefs::Do::Write(key, value) => {
                // (a new style with "The style's own" switching picked: the compositor's told its effect)
                if key == "theme.style" && wsfx::setting().0 == "fx" {
                    let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(400)), |_, _, _app: &mut App| { wsfx::apply(); calloop::timer::TimeoutAction::Drop });
                }
                // (with what it changes besides itself)
                // (niri's own settings go into niri's config; it picks them up by itself)
                if key == "profile:apply" || key == "profile:save" {
                    let name = value.as_str().unwrap_or("").to_string();
                    let r = if key == "profile:apply" { profiles::apply(&name) } else { profiles::save(&name, settings::get("profile.withWallpaper").as_bool() != Some(false)) };
                    let msg = match &r { Ok(()) if key == "profile:apply" => format!("Switched to “{name}”"), Ok(()) => format!("Saved “{name}”"), Err(e) => e.clone() };
                    let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", &msg]).spawn();
                    self.makepal.request();
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                // (values that are stored another way than as they're shown)
                let value = match key {
                    "dock.iconTint" => if value.as_bool() == Some(true) { serde_json::Value::String(makepal::shell_dir().map(|d| makepal::compute(&prefs::load(), &d).accent).unwrap_or_default()) } else { "".into() },
                    "dock.radius" => if value.as_bool() == Some(true) { 24.into() } else { (-1).into() },
                    "software.appimages" | "sounds.customDir" => { let h = std::env::var("HOME").unwrap_or_default(); let t = value.as_str().unwrap_or("").trim().to_string(); if let Some(r) = t.strip_prefix('~') { format!("{h}{r}").into() } else { t.into() } }
                    _ => value,
                };
                // (the microphone's level, an icon pack, a city: not settings of Monolith's own)
                if key == "wpctl:source" { let _ = std::process::Command::new("wpctl").args(["set-volume", "@DEFAULT_AUDIO_SOURCE@", &format!("{:.2}", value.as_f64().unwrap_or(1.0))]).status(); if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); return; }
                if key == "icons:theme" {
                    if let (Some(d), Some(name)) = (makepal::shell_dir(), value.as_str()) { if !name.is_empty() { let _ = std::process::Command::new("sh").arg(d.join("scripts/icon_theme.sh")).arg(name).status(); } }
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); return;
                }
                // (an app started at login, or not: ~/.config/autostart, scripts/startup.py)
                if let Some(id) = key.strip_prefix("startup:").map(String::from).or_else(|| (key == "startup-add").then(|| value.as_str().unwrap_or("").to_string())) {
                    let on = key == "startup-add" || value.as_bool() == Some(true);
                    if !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) {
                        if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("python3").arg(d.join("scripts/startup.py")).args(["set", &id, if on { "on" } else { "off" }]).status(); }
                    }
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                if key == "weather:city" { if let Some(q) = value.as_str() { self.find_place(Some(q.to_string())); } return; }
                // (Microphone & camera: the microphone to use, picked from the list)
                if key == "dev:mic" {
                    if let Some(id) = value.as_str().filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())) { let _ = std::process::Command::new("wpctl").args(["set-default", id]).status(); }
                    pages::devices_load();
                    self.draw_settings();
                    return;
                }
                // (a mini bar's modules: one added, taken out or moved along, from its card's chips)
                if key == "mini:mod" {
                    let t = value.as_str().unwrap_or("").to_string();
                    let mut it = t.splitn(3, ':');
                    if let (Some(i), Some(op), Some(id)) = (it.next().and_then(|x| x.parse::<usize>().ok()), it.next(), it.next()) {
                        let mut l = settings::get("bar.minis").as_array().cloned().unwrap_or_default();
                        if let Some(m) = l.get_mut(i) {
                            let mut mods: Vec<String> = m["modules"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                            let at = mods.iter().position(|x| x == id);
                            match (op, at) {
                                ("add", _) => { mods.retain(|x| x != id); mods.push(id.to_string()); }
                                ("remove", _) => mods.retain(|x| x != id),
                                ("left", Some(k)) if k > 0 => mods.swap(k, k - 1),
                                ("right", Some(k)) if k + 1 < mods.len() => mods.swap(k, k + 1),
                                _ => {}
                            }
                            m["modules"] = serde_json::Value::Array(mods.into_iter().map(serde_json::Value::String).collect());
                            // (what the fault above left behind)
                            if let Some(o) = m.as_object_mut() { o.remove(""); }
                            settings::write("bar.minis", serde_json::Value::Array(l));
                        }
                    }
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                // (How menus open: the style's own way is "zoom" in the settings, as the page kept it)
                if key == "menu:anim" {
                    let a = value.as_str().unwrap_or("zoom");
                    self.settings_do(prefs::Do::Write("theme.menuAnim", (if a == "style" { "zoom" } else { a }).into()));
                    return;
                }
                // (a style picked: its own colours with it, as Look.pickStyle did)
                if key == "theme.style" { settings::write("theme.palette", "".into()); }
                // (the Christmas style hangs stockings for the workspaces, the style picked before
                // kept; another style later gives it back, unless they were changed meanwhile)
                if key == "theme.style" {
                    let xmas = value.as_str() == Some("christmas");
                    let ws = settings::get("bar.workspaces");
                    let kept = settings::get("bar.wsBeforeChristmas");
                    if xmas && ws.as_str() != Some("stockings") {
                        settings::write("bar.wsBeforeChristmas", if ws.is_null() { "".into() } else { ws });
                        settings::write("bar.workspaces", "stockings".into());
                    } else if !xmas && !kept.is_null() {
                        if ws.as_str() == Some("stockings") {
                            let _ = match kept.as_str() { Some(k) if !k.is_empty() => settings::write("bar.workspaces", k.into()), _ => settings::unset("bar.workspaces") };
                        }
                        settings::unset("bar.wsBeforeChristmas");
                    }
                }
                // (Style & colours: what's typed to find a colour theme)
                if key == "look:themefilter" {
                    if let Ok(mut f) = pages::THEME_FILTER.lock() { *f = value.as_str().unwrap_or("").to_string(); }
                    self.draw_settings();
                    return;
                }
                // (Appearance: an icon pack or a cursor theme picked from its card)
                if key == "look:icons" {
                    if let (Some(d), Some(name)) = (makepal::shell_dir(), value.as_str()) {
                        if !name.is_empty() && pages::themes_now().icon_theme != name { pages::themes_set(Some(name), None); let _ = std::process::Command::new("sh").arg(d.join("scripts/icon_theme.sh")).arg(name).spawn(); }
                    }
                    self.draw_settings();
                    return;
                }
                if key == "look:cursor" {
                    if let Some(name) = value.as_str().filter(|n| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || " ._-+".contains(c))) {
                        pages::themes_set(None, Some(name));
                        let size = prefs::niri_read(&["cursor|xcursor-size".to_string()]).get("cursor|xcursor-size").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|t| t.parse().ok()))).unwrap_or(24.0).round() as i64;
                        if hypr::here() { if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("sh").arg(d.join("scripts/hypr_cursor.sh")).arg(name).arg(size.to_string()).spawn(); } }
                        // (mango: its cursor_theme and cursor_size, and GTK's, by scripts/mango_conf.py)
                        else if mango::here() { prefs::mango_set(&[("cursor_theme", name.to_string()), ("cursor_size", size.to_string())]); }
                        else {
                            prefs::niri_write("niri:cursor|xcursor-theme", &serde_json::Value::String(format!("\"{name}\"")));
                            let _ = std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "cursor-theme", name]).spawn();
                            let _ = std::process::Command::new("gsettings").args(["set", "org.gnome.desktop.interface", "cursor-size", &size.to_string()]).spawn();
                        }
                    }
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                // (Updates & about: the version's card, the warning before Experimental features, cleaning up)
                // (What's new: a change opened or closed, all of them shown or the newest few)
                // (General → Your picture's +: an image chosen in the file dialog, on a thread)
                if key == "avatar:pick" {
                    std::thread::spawn(|| {
                        let home = std::env::var("HOME").unwrap_or_default();
                        let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--title=Choose your picture", &format!("--filename={home}/Pictures/"), "--file-filter=Pictures | *.png *.jpg *.jpeg *.webp *.gif *.bmp *.svg"]).output() else {
                            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Couldn't open the file dialog", "Install zenity, or type the picture's path in the box"]).spawn();
                            return;
                        };
                        let f = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        if !f.is_empty() { settings::write("general.avatar", f.into()); pages::redraw(); }
                    });
                    return;
                }
                if key == "about:changes" {
                    pages::changes_toggle(value.as_str().unwrap_or(""));
                    self.draw_settings();
                    return;
                }
                if key == "about:log" {
                    pages::log_toggle(value.as_str().unwrap_or(""));
                    self.draw_settings();
                    return;
                }
                if key == "about:do" {
                    match value.as_str().unwrap_or("") {
                        "check" => pages::about_check(),
                        "update" => { updates::update(); self.close_settings(); return; }
                        "exp-on" => { pages::about_ask(false); settings::write("experimental.enabled", true.into()); }
                        "exp-cancel" => pages::about_ask(false),
                        "clean-check" => pages::about_clean(),
                        _ => {}
                    }
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                // (Experimental features switched on: asked first, as the page did)
                if key == "experimental.enabled" && value.as_bool() == Some(true) {
                    pages::about_ask(true);
                    self.draw_settings();
                    return;
                }
                // (and switched off: everything experimental stops with it. Desktop mode's own switch
                // goes off too, so the taskbar, the start menu, the title bars and the floating
                // windows are gone at once, and it doesn't come back by itself with the switch)
                if key == "experimental.enabled" && value.as_bool() == Some(false) { settings::write("desktop.enabled", false.into()); }
                // (one of the places found, picked)
                if key == "weather:pick" {
                    let place = value.as_str().and_then(|i| i.parse::<usize>().ok()).and_then(|i| pages::FOUND.lock().ok().and_then(|f| f.get(i).map(|x| x.1.clone())));
                    if let Some(p) = place { settings::write("weather.location", p); }
                    if let Ok(mut f) = pages::FOUND.lock() { f.clear(); }
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                // (a screen's bar or dock: the list of screens without one)
                if let Some((which, name)) = key.strip_prefix("hide:").and_then(|k| k.split_once('|')) {
                    let list_key = if which == "bar" { "bar.hiddenScreens" } else { "dock.hiddenScreens" };
                    let mut l: Vec<String> = settings::get(list_key).as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                    l.retain(|x| x != name);
                    if value.as_bool() == Some(false) { l.push(name.to_string()); }
                    settings::write(list_key, serde_json::json!(l));
                    (self.pinned, self.hidden_screens) = bar_settings();
                    if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                if key.starts_with("defapp:") { prefs::defapp_write(key, &value); if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); return; }
                // (the last screen that's on stays on)
                if key.starts_with("niri-off:output") && value.as_bool() == Some(false) {
                    let on = prefs::outputs().as_object().map_or(1, |m| m.values().filter(|o| !o["current_mode"].is_null()).count());
                    if on <= 1 { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Displays", "That's the only screen that's on: it stays on"]).spawn(); return; }
                }
                // (a slider dragged on Hyprland: set live, shown at once, written when it's let go)
                if prefs::is_niri_key(key) && (hypr::here() || mango::here()) && self.settings_win.as_ref().is_some_and(|w| w.st.slide.is_some()) {
                    if mango::here() { prefs::mango_live(key, &value); } else { prefs::hypr_live(key, &value); }
                    if let Some(w) = &mut self.settings_win { w.st.niri_shown(key, &value); }
                    self.slide_pending = Some((key, value));
                    self.draw_settings();
                    return;
                }
                if prefs::is_niri_key(key) {
                    prefs::niri_write(key, &value);
                    if key.contains("layout/border") { draw::edges_load(); }
                    // (dragged: shown from what was set, the config not read back at every step)
                    if let Some(w) = &mut self.settings_win { if w.st.slide.is_some() { w.st.niri_shown(key, &value); } w.st.refresh(); }
                    self.draw_settings();
                    return;
                }
                // (also with the Settings window closed: the picker's Dark and Light, a style with
                // colours of its own flipped with it)
                let more = match self.settings_win.as_ref() { Some(w) => prefs::also(key, &value, &w.st.v), None => prefs::also(key, &value, &settings::current()) };
                settings::write(key, value.clone());
                // (Blur strength on Hyprland: Hyprland's own blur, as niri's is on niri. Live at
                // once; its file written when a slider is let go, or now when it was a click)
                if key == "theme.blurStrength" && hypr::here() {
                    let n = value.as_f64().unwrap_or(3.0);
                    prefs::hypr_blur_live(n);
                    if self.settings_win.as_ref().is_some_and(|w| w.st.slide.is_some()) { self.slide_pending = Some((key, value.clone())); } else { prefs::hypr_blur_write(n); }
                }
                for (k, v) in more { match v { Some(v) => { settings::write(k, v); } None => { settings::unset(k); } } }
                // (the pointer hiding by itself: the compositor's to do, told a moment after the
                // last change, so a slider being dragged writes its config once)
                if key == "input.hidePointer" || key == "input.hidePointerAfter" { self.pointer_hide_sync(key, Some(&value)); }
                if key == "theme.appsFollow" && value.as_bool() == Some(true) { self.makepal.reapply_apps(); }
                // (an app's colours switched off: its own back, AppColours.switchOff)
                if let (Some(t), Some(false)) = (key.strip_prefix("apps."), value.as_bool()) {
                    if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("python3").arg(d.join("scripts/app_colours.py")).args(["off", t]).status(); }
                    if t == "qt" { self.makepal.reapply_apps(); }
                }
                // (what needs more than the next look at the settings: now)
                if key.starts_with("idle.") { self.setup_idle(); }
                if key == "notifications.dnd" { self.set_dnd(value.as_bool() == Some(true)); }
                if key.starts_with("nightlight.") { self.nightlight.tick(self.status.weather.as_ref()); }
                if key.starts_with("theme.") || key.starts_with("apps.") || key.starts_with("wallpaper.") { self.makepal.request(); }
                if key == "fastfetch.defaultColors" { if let Some(d) = makepal::shell_dir() { let _ = std::process::Command::new("python3").arg(d.join("scripts/fastfetch.py")).arg("render").spawn(); } }
                if let Some(w) = &mut self.settings_win { w.st.refresh(); }
            }
            prefs::Do::Act(a) => {
                let out = self.settings_win.as_ref().map(|w| w.p.output.clone());
                match a {
                    "updates.check" => self.updates.check_now(),
                    "widgets.clearimage" => { self.settings_do(prefs::Do::Unset("widgets.imagePath")); return; }
                    "widgets.pickimage" => {
                        // (a picture chosen in the file dialog, on a thread: the page shows it once it's set)
                        std::thread::spawn(|| {
                            let home = std::env::var("HOME").unwrap_or_default();
                            let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--title=Choose a picture for the picture widget", &format!("--filename={home}/Pictures/"), "--file-filter=Pictures | *.png *.jpg *.jpeg *.webp *.gif *.bmp *.PNG *.JPG *.JPEG"]).output() else { return };
                            let f = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if !f.is_empty() { settings::write("widgets.imagePath", f.into()); pages::redraw(); }
                        });
                    }
                    "bar.style.reset" => { self.settings_do(prefs::Do::Unset("bar.shape")); self.settings_do(prefs::Do::Unset("bar.style")); return; }
                    "palette:wallpaper" => { self.settings_do(prefs::Do::Write("theme.palette", "wallpaper".into())); return; }
                    "palette:style" => { self.settings_do(prefs::Do::Write("theme.palette", "style".into())); return; }
                    "look.revert" => { self.settings_do(prefs::Do::Unset("theme.palette")); self.settings_do(prefs::Do::Unset("theme.style")); return; }
                    "look.addfonts" => pages::themes_add("fonts"),
                    "look.addicons" => pages::themes_add("icons"),
                    "look.addcursors" => pages::themes_add("cursors"),
                    "open:github" => { let _ = std::process::Command::new("xdg-open").arg("https://github.com/apolloKapa/monolith").spawn(); }
                    a if a.starts_with("clean:") => {
                        // (in your terminal: what it'd remove is shown and asked about there)
                        if let Some(script) = helper::shell_dir().map(|d| d.join("scripts/cleanup.sh")) {
                            let t = launcher::terminal_argv();
                            let started = t.split_first().is_some_and(|(first, rest)| std::process::Command::new(first).args(rest).arg("sh").arg(&script).arg("run").arg(&a[6..]).spawn().is_ok());
                            // (no terminal to run it in: said, and Settings stays as it is)
                            if !started {
                                let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Clean up", "No terminal could be started. Pick yours in Settings → Menus & launcher → Search → Terminal"]).spawn();
                                return;
                            }
                        }
                        self.close_settings();
                        return;
                    }
                    "wallpaper.pick" => { if let Ok(mut a) = wallpick::AIM.lock() { a.clear(); } self.close_settings(); if let Some(o) = out { self.toggle_picker(&o); } return; }
                    a if a.starts_with("wall.pick:") => { if let Ok(mut aim) = wallpick::AIM.lock() { *aim = a[10..].to_string(); } self.close_settings(); if let Some(o) = out { self.toggle_picker(&o); } return; }
                    a if a.starts_with("wall.shared:") => { wallpick::set_for(&a[12..], ""); }
                    "goodbye.preview" => { self.goodbye_preview(None); return; }
                    "wengine.browse" => {
                        if let Ok(mut a) = wallpick::AIM.lock() { a.clear(); }
                        self.close_settings();
                        if let Some(o) = out { if self.picker.is_none() { self.toggle_picker(&o); } if self.picker.as_ref().is_some_and(|p| !(p.st.online && p.st.ws)) { self.picker_press(wallpick::Hit::Workshop, false); } }
                        return;
                    }
                    "wengine.store" => wengine::open_store(),
                    "wengine.folder" => wengine::open_folder(),
                    "wallpaper.next" => { let sc: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect(); self.playlist.next_now(&sc); }
                    "lock" => { self.close_settings(); self.lock_now(); return; }
                    "location.ip" => { self.find_place(None); }
                    "welcome" => { self.close_settings(); self.start_welcome(0); return; }
                    a if a.starts_with("cleanup:") => {
                        // (in a terminal: every step asks first)
                        let id = a[8..].to_string();
                        if id.chars().all(|c| c.is_ascii_alphanumeric()) {
                            if let Some(d) = makepal::shell_dir() {
                                let script = d.join("scripts/cleanup.sh").to_string_lossy().to_string();
                                let mut argv = launcher::terminal_argv();
                                argv.extend(["sh".into(), "-c".into(), "sh \"$1\" run \"$2\"; echo; echo 'You can close this window.'; read -r _".into(), "_".into(), script, id]);
                                if let Some((cmd, rest)) = argv.split_first() { let _ = std::process::Command::new(cmd).args(rest).spawn(); }
                            }
                        }
                    }
                    "sounds:demo" => sounds::demo(),
                    a if a.starts_with("snd.hear:") => sounds::hear(&a[9..]),
                    "bind.allapps" => { let on = prefs::BIND_ALL.load(std::sync::atomic::Ordering::Relaxed); prefs::BIND_ALL.store(!on, std::sync::atomic::Ordering::Relaxed); if let Some(w) = &mut self.settings_win { w.st.refresh(); } self.draw_settings(); return; }
                    "su.all" => { let on = pages::STARTUP_ALL.load(std::sync::atomic::Ordering::Relaxed); pages::STARTUP_ALL.store(!on, std::sync::atomic::Ordering::Relaxed); }
                    a if a.starts_with("snd.group:") => {
                        // (a group's sounds all on, or all off when any is on)
                        let g = &a[10..];
                        let v = prefs::load();
                        let any = pages::SOUND_EVENTS.iter().filter(|e| e.1 == g).any(|e| v["sounds"]["events"][e.0].as_bool() != Some(false));
                        for e in pages::SOUND_EVENTS.iter().filter(|e| e.1 == g) { settings::write(&format!("sounds.events.{}", e.0), (!any).into()); }
                        // (the page read again: it kept showing them as they were, "All off" and
                        // every switch on, so the click seemed to do nothing; a second one put
                        // them all back on)
                        if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                        self.draw_settings();
                    }
                    "camera" => {
                        // (the first camera, in mpv or ffplay: whichever is there)
                        let _ = std::process::Command::new("sh").args(["-c", "dev=$(ls /dev/video* 2>/dev/null | head -1); [ -n \"$dev\" ] || { notify-send -a Monolith 'No camera found'; exit; }; if command -v mpv >/dev/null; then exec mpv --profile=low-latency --untimed \"av://v4l2:$dev\"; elif command -v ffplay >/dev/null; then exec ffplay -f v4l2 \"$dev\"; else notify-send -a Monolith 'Looking through the camera' 'Needs mpv or ffplay'; fi"]).spawn();
                    }
                    "pl.add" => {
                        let mut l = settings::get("wallpaper.playlist.times").as_array().cloned().unwrap_or_default();
                        let ((h, m, _), _, _) = stats::clock_parts();
                        let path = wallpick::current().unwrap_or_default();
                        l.push(serde_json::json!({ "at": format!("{h:02}:{m:02}"), "path": path }));
                        settings::write("wallpaper.playlist.times", serde_json::Value::Array(l));
                    }
                    a if a.starts_with("pl.remove:") => {
                        let i: usize = a[10..].parse().unwrap_or(usize::MAX);
                        let mut l = settings::get("wallpaper.playlist.times").as_array().cloned().unwrap_or_default();
                        if i < l.len() { l.remove(i); }
                        settings::write("wallpaper.playlist.times", serde_json::Value::Array(l));
                    }
                    "idle.add" => {
                        let mut l = settings::get("idle.actions").as_array().cloned().unwrap_or_default();
                        let n = l.len() + 1;
                        l.push(serde_json::json!({ "name": format!("Action {n}"), "after": 600, "command": "", "resume": "" }));
                        settings::write("idle.actions", serde_json::Value::Array(l));
                    }
                    a if a.starts_with("idle.remove:") => {
                        let i: usize = a[12..].parse().unwrap_or(usize::MAX);
                        let mut l = settings::get("idle.actions").as_array().cloned().unwrap_or_default();
                        if i < l.len() { l.remove(i); }
                        settings::write("idle.actions", serde_json::Value::Array(l));
                        self.setup_idle();
                    }
                    "mini.move" => {
                        // (on the screen Settings is on; Settings out of the way)
                        let out = self.settings_win.as_ref().map(|w| w.p.output.clone());
                        let i = out.and_then(|o| self.bars.iter().position(|b| b.output == o)).unwrap_or(0);
                        self.mini_edit_begin(i);
                        return;
                    }
                    "mini.add" => {
                        // (a spot no other one has yet, if there is one)
                        let mut l = settings::get("bar.minis").as_array().cloned().unwrap_or_default();
                        let used: Vec<String> = l.iter().filter_map(|m| m["place"].as_str().map(String::from)).collect();
                        let free = ["top-right", "top-left", "bottom-right", "bottom-left", "top", "bottom", "right", "left"].into_iter().find(|p| !used.iter().any(|u| u == p)).unwrap_or("top-right");
                        l.push(serde_json::json!({ "place": free, "modules": [] }));
                        settings::write("bar.minis", serde_json::Value::Array(l));
                        // (its card there at once: the page stayed as it was, as if nothing had happened)
                        if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    }
                    a if a.starts_with("mini.remove:") => {
                        let i: usize = a[12..].parse().unwrap_or(usize::MAX);
                        let mut l = settings::get("bar.minis").as_array().cloned().unwrap_or_default();
                        if i < l.len() { l.remove(i); }
                        settings::write("bar.minis", serde_json::Value::Array(l));
                        if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    }
                    "desk.buildbars" => {
                        // (in a terminal, so you see it happen)
                        if let Some(d) = makepal::shell_dir() {
                            let script = d.join("scripts/hyprbars.sh").to_string_lossy().to_string();
                            let mut argv = launcher::terminal_argv();
                            argv.extend(["sh".into(), "-c".into(), "sh \"$1\"; echo; echo 'You can close this window.'; read -r _".into(), "_".into(), script]);
                            if let Some((cmd, rest)) = argv.split_first() { let _ = std::process::Command::new(cmd).args(rest).spawn(); }
                        }
                    }
                    "dock.edit" => { self.close_settings(); self.task_edit = true; self.redraw_bars(); return; }
                    "widgets.desktop" => { self.close_settings(); self.start_widedit(false); return; }
                    "widgets.lock" => { self.close_settings(); self.start_widedit(true); return; }
                    "keys" => { self.close_settings(); if let Some(o) = out { self.toggle_launcher(&o, launcher::Kind::Keys); } return; }
                    "appimages" => { self.close_settings(); if let Some(o) = out { self.toggle_appimages(&o); } return; }
                    "fastfetch.new" => pages::ff_run(vec!["new".into()]),
                    "ff.reload" => pages::ff_load(),
                    "quick.drawKeys.reset" => { settings::unset("quick.drawKeys"); }
                    "colours.edit" => { let on = pages::EDITING.load(std::sync::atomic::Ordering::Relaxed); pages::EDITING.store(!on, std::sync::atomic::Ordering::Relaxed); if let Some(w) = &mut self.settings_win { w.st.refresh(); } }
                    "colours.resetadjust" => {
                        if let Some((key, _, _)) = makepal::shell_dir().and_then(|d| makepal::editing(&prefs::load(), &d)) {
                            let mut m = settings::get("theme.adjust");
                            if let Some(o) = m.as_object_mut() { o.remove(&key); settings::write("theme.adjust", m); }
                            self.makepal.request();
                        }
                    }
                    "colours.reset" => {
                        // (this colour theme's own colours and adjustments back: Look.resetColours/resetAdjust)
                        let v = prefs::load();
                        let picked = v["theme"]["palette"].as_str().unwrap_or("").to_string();
                        let key = if picked.is_empty() { format!("style:{}", v["theme"]["style"].as_str().unwrap_or("material")) } else { picked };
                        for k in ["theme.overrides", "theme.adjust"] {
                            let mut m = settings::get(k);
                            if let Some(o) = m.as_object_mut() { o.remove(&key); settings::write(k, m); }
                        }
                        self.makepal.request();
                    }
                    a if a.starts_with("profile.apply:") || a.starts_with("profile.update:") || a.starts_with("profile.remove:") => {
                        let (what, name) = a.split_once(':').unwrap_or((a, ""));
                        let msg = match what {
                            "profile.apply" => match profiles::apply(name) { Ok(()) => format!("Switched to “{name}”"), Err(e) => e },
                            "profile.update" => {
                                // (as it was saved: with the wallpaper or without)
                                let wall = profiles::info().into_iter().find(|p| p.0 == name).is_none_or(|p| p.2);
                                match profiles::save(name, wall) { Ok(()) => format!("Saved “{name}”"), Err(e) => e }
                            }
                            _ => { if profiles::remove(name) { format!("“{name}” is gone") } else { format!("Couldn't remove “{name}”") } }
                        };
                        let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", &msg]).spawn();
                        self.makepal.request();
                        if let Some(w) = &mut self.settings_win { w.st.refresh(); }
                    }
                    "profile.shareexport" => {
                        std::thread::spawn(|| {
                            let name = settings::get("profile.current").as_str().filter(|n| !n.is_empty()).unwrap_or("My look").to_string();
                            let file: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-".contains(c) { c } else { '_' }).collect();
                            let start = format!("--filename={}/{file}.monolith.json", std::env::var("HOME").unwrap_or_default());
                            let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--save", "--confirm-overwrite", "--title=Export a Monolith profile", &start]).output() else { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", "That needs zenity (a file dialog)"]).spawn(); return };
                            let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if path.is_empty() { return; }
                            let msg = profiles::share_out(&name, &path).unwrap_or_else(|e| e);
                            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", &msg]).spawn();
                        });
                    }
                    "profile.share" | "profile.shareimport" => {
                        std::thread::spawn(|| {
                            let Ok(o) = std::process::Command::new("zenity").args(["--file-selection", "--title=Import a Monolith profile", "--file-filter=Monolith profiles | *.json"]).output() else { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", "That needs zenity (a file dialog)"]).spawn(); return };
                            let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if path.is_empty() { return; }
                            let msg = profiles::share_in(&path).unwrap_or_else(|e| e);
                            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", &msg]).spawn();
                        });
                    }
                    "profile.export" | "profile.import" => {
                        // (a file picked with the system's file dialog, on a thread: it waits for you)
                        let export = a == "profile.export";
                        std::thread::spawn(move || {
                            let args: Vec<&str> = if export { vec!["--file-selection", "--save", "--confirm-overwrite", "--title=Back up Monolith's settings", "--filename=monolith-backup.json"] } else { vec!["--file-selection", "--title=Bring back Monolith's settings", "--file-filter=*.json"] };
                            let Ok(o) = std::process::Command::new("zenity").args(&args).output() else { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", "That needs zenity (a file dialog)"]).spawn(); return };
                            let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if path.is_empty() { return; }
                            let msg = if export { profiles::export_to(&path) } else { profiles::import_from(&path) };
                            let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Profiles", &msg.unwrap_or_else(|e| e)]).spawn();
                        });
                    }
                    "bar.modules.reset" => { settings::unset("bar.modules"); settings::unset("bar.freeAt"); self.refresh(); }
                    "launches.reset" => { settings::write("launches", serde_json::json!({})); }
                    "search.hidden.reset" => { settings::write("search.hidden", serde_json::json!([])); }
                    "dock.pinned.reset" => { settings::unset("dock.pinned"); (self.pinned, self.hidden_screens) = bar_settings(); self.redraw_bars(); }
                    "colours.apply" => self.makepal.reapply_apps(),
                    "desktop.sizes.reset" => {  settings::unset("desktop.sizes"); self.makepal.request(); }
                    "notify.test" => { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "This is how it looks", "Notifications pop up like this."]).spawn(); }
                    _ => {}
                }
            }
            // (not ported yet: that page in the Quickshell shell's Settings)
        }
        self.draw_settings();
    }

    fn settings_key(&mut self, e: &KeyEvent) {
        let Some(w) = &mut self.settings_win else { return };
        if w.st.recording.is_none() { key_sound(e, self.mods4[0] || self.mods4[1]); }
        let d = if w.st.recording.is_some() { w.st.record(e.raw_code, e.keysym, self.mods4) } else { { let (ctrl, shift) = (self.ctrl, self.mods4[3]); w.st.key(e.keysym, e.utf8.as_deref(), ctrl, shift) } };
        // (typing a city: looked up a moment after the typing stops, its places dropping down)
        let city = w.st.editing.as_ref().filter(|(i, _)| w.st.rows.get(*i).is_some_and(|r| r.key == "weather:city")).map(|(_, t)| t.clone());
        if e.keysym == Keysym::Escape { if let Ok(mut f) = pages::FOUND.lock() { f.clear(); } }
        if let Some(t) = city.filter(|t| *t != self.city_typed) {
            self.city_typed = t.clone();
            if t.trim().chars().count() < 2 { if let Ok(mut f) = pages::FOUND.lock() { f.clear(); } }
            else {
                let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(350)), move |_, _, app: &mut App| {
                    let still = app.settings_win.as_ref().and_then(|w| w.st.editing.as_ref().map(|(_, x)| x.clone())).is_some_and(|x| x == t);
                    if still && app.city_searched != t { app.city_searched = t.clone(); app.find_place(Some(t.clone())); }
                    calloop::timer::TimeoutAction::Drop
                });
            }
        }
        self.settings_do(d);
        self.draw_settings();
    }

    // ── desktop widgets ──

    /// the widgets made on their monitors (again when they changed in the settings)
    fn place_widgets(&mut self) {
        self.sync_icons();
        let specs = if self.widedit.as_ref().is_some_and(|w| !w.closing) { Vec::new() } else { widgets::load() };
        let key = format!("{specs:?}|{} {}|{}", draw::see_through(), draw::blur_on(), self.bars.iter().map(|b| format!("{}:{:?}", b.name, b.wall.size)).collect::<Vec<_>>().join(","));
        if key == self.widget_specs { return; }
        self.widget_specs = key;
        for w in self.widgets.drain(..) { if let Some(b) = w.blur { b.destroy(); } }
        let first = self.bars.first().map(|b| b.name.clone()).unwrap_or_default();
        let first_h = self.bars.first().map(|b| b.wall.size.1).unwrap_or(0);
        let mut placed = Vec::new();
        for mut spec in specs {
            let screen = if spec.screen.is_empty() { first.clone() } else { spec.screen.clone() };
            let Some(b) = self.bars.iter().find(|b| b.name == screen) else { continue };
            if b.wall.size.0 == 0 { continue; }
            let (sw, sh) = b.wall.size;
            // (sized on a taller screen (`dh`): shown smaller in proportion, as the shell does)
            let refh = if spec.dh > 0.0 { spec.dh } else { first_h as f64 };
            if refh > 0.0 && (sh as f64) < refh {
                let k = sh as f64 / refh;
                spec.w = ((spec.w as f64 * k).round() as u32).max(1);
                spec.h = ((spec.h as f64 * k).round() as u32).max(1);
            }
            // (turned: the box it takes; x/y are that box's top-left)
            let rot = wspec::rot(&spec.opts);
            let boxed = { let (bw, bh) = wspec::turned_box(spec.w as f32, spec.h as f32, rot); (bw.ceil().max(1.0) as u32, bh.ceil().max(1.0) as u32) };
            // (kept on the screen, whatever its size now)
            let x = ((spec.x * sw as f64) as i32).clamp(0, (sw as i32 - boxed.0 as i32).max(0));
            let y = ((spec.y * sh as f64) as i32).clamp(0, (sh as i32 - boxed.1 as i32).max(0));
            let s = self.compositor.create_surface(&self.qh);
            let layer = self.make_layer(s, Layer::Bottom, "monolith-native-widget", &b.output);
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_exclusive_zone(-1);
            layer.set_margin(y, 0, 0, x);
            placed.push((layer.wl_surface().id(), (x, y)));
            layer.set_size(boxed.0, boxed.1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            // (a widget's own frosted background: its option, when Effects has blur on; a turned
            // one has its tinted card: what's frosted is a box that can't be turned)
            let blur = (widgets::glass(&spec) && rot == 0.0).then(|| self.blur.as_ref().map(|m| m.get_background_effect(layer.wl_surface(), &self.qh, ()))).flatten();
            layer.commit();
            let w_shadow = self.make_shadow(&layer);
            self.widgets.push(WidgetWin { rot, boxed, spec, output: b.output.clone(), layer, blur, pool: None, scale: b.scale, configured: false, buttons: Vec::new(), hover: None, drawn: String::new(), frame_asked: false, drawn_at: Instant::now(), sweep_wait: false, shadow: w_shadow });
        }
        self.glass_at.extend(placed);
        // the media playing read only while a media widget shows it (or idle waits on it)
        // (the widget editor's and the lock screen's media widgets too)
        let elsewhere = self.widedit.is_some() || widgets::load_lock().0.iter().any(|w| w.kind == "media");
        self.media_feed_sync(self.widgets.iter().any(|w| w.spec.kind == "media") || mini_has("top", "media") || bar_has_media() || elsewhere);
    }

    /// the media playing read (a thread) while something wants it: a media widget or mini bar
    /// (`shown`), or idle's Not while playing
    fn media_feed_sync(&mut self, shown: bool) {
        self.media_shown = shown;
        let i = &prefs::load()["idle"];
        // (the Media menu open too: with no media widget anywhere and idle's "Not while playing"
        // off, it said "Nothing is playing" whatever played)
        let menu = self.hub.as_ref().is_some_and(|h| h.tab == 6 && h.p.closing.is_none())
            || self.notelist.as_ref().is_some_and(|n| n.side && n.p.closing.is_none());
        let want = shown || menu || (i["enabled"].as_bool() == Some(true) && i["mediaPauses"].as_bool() != Some(false));
        if want != self.media_feed.load(Ordering::Relaxed) {
            self.media_feed.store(false, Ordering::Relaxed);
            self.media_feed = Arc::new(AtomicBool::new(want));
            if want { widgets::watch_media(self.media_tx.clone(), self.media_feed.clone()); }
        }
    }

    /// where the song is now, seconds (the position read last, moved on while playing)
    fn song_now(&self) -> f64 { self.media.pos + if self.media.playing { self.media_at.elapsed().as_secs_f64() } else { 0.0 } }

    /// each lyrics widget's line and how many of its words are in (word by word), with its own
    /// Timing; and when the next of those comes, seconds from now
    fn lyric_ticks(&self) -> (Vec<(Option<usize>, usize)>, Option<f64>) {
        let pos = self.song_now();
        let mut out = Vec::new();
        let mut next: Option<f64> = None;
        for w in &self.widgets {
            if w.spec.kind != "media" || !matches!(w.spec.face.as_str(), "lyrics" | "simpleLyrics" | "karaoke") { continue; }
            let off = faces::opt_num(&w.spec.opts, "lyricsOffset", 0.0);
            let at = pos - off;
            let words = w.spec.face == "karaoke" || (w.spec.face == "simpleLyrics" && matches!(w.spec.opts["lyricsStyle"].as_str(), Some("words" | "typewriter")));
            let line = lyrics::index_at(&self.lyrics.lines, at);
            out.push((line, if words { line.map_or(0, |i| lyrics::words_due(&self.lyrics, i, at)) } else { 0 }));
            if self.media.playing { if let Some(t) = lyrics::next_after(&self.lyrics, line, at, words) { let d = t - at; next = Some(next.map_or(d, |n: f64| n.min(d))); } }
        }
        (out, next)
    }

    /// the lyric line playing now (the position read last, moved on while playing)
    fn lyric_now(&self) -> Option<usize> {
        if self.lyrics.lines.is_empty() { return None; }
        let pos = self.media.pos + if self.media.playing { self.media_at.elapsed().as_secs_f64() } else { 0.0 };
        lyrics::index_at(&self.lyrics.lines, pos)
    }

    fn draw_widgets(&mut self) {
        let _prof = prof::Span::new("draw_widgets"); for i in 0..self.widgets.len() { self.draw_widget(i); }
        // (the lock screen's too: a song, a notification… its widgets that didn't change are skipped)
        if self.lock.is_some() { self.redraw_lock(); }
        self.widedit_live(); }

    /// what a widget of this kind shows now, as text: when it changes, it's drawn again (the
    /// widget editor's, which otherwise kept the picture it was first drawn with)
    fn live_key(&self, kind: &str, face: &str) -> String {
        let hms = stats::clock_parts().0;
        let pos = if self.media.playing { self.media.pos + self.media_at.elapsed().as_secs_f64() } else { self.media.pos };
        match (kind, face) {
            ("visualizer", _) => format!("{:?}", self.levels),
            ("media", "round" | "full") => format!("{:?}|{:?}|{}|{:?}|{:?}", self.media.title, self.media.playing, (pos * 2.0) as i64, self.media_art.as_ref().map(|a| &a.0), self.levels),
            ("media", _) => format!("{:?}|{:?}|{}|{:?}|{:?}|{:?}", self.media.title, self.media.playing, (pos * 2.0) as i64, self.media_art.as_ref().map(|a| &a.0), self.lyric_now(), self.status.volume),
            ("wellbeing", _) => self.model.clock.clone(),
            ("user", _) => format!("{}", self.avatar.is_some()),
            ("greeting" | "notifications", _) => format!("{}:{}|{}|{:?}", hms.0, hms.1, self.history.len(), self.history.first().map(|n| n.id)),
            ("github", _) => format!("{}|{}", github::GEN.load(Ordering::Relaxed), settings::get("widgets.github.user")),
            ("notes", _) => format!("{:?}", wfaces::notes_stamp()),
            ("weather", _) => format!("{}|{:?}", hms.0, self.status.weather.as_ref().map(|w| (w.temp, w.code, w.day, w.hours.len(), w.days.len()))),
            ("usage" | "cpu" | "ram" | "temp" | "disk", _) => format!("{hms:?}|{:?}", sys_of(&self.stats)),
            ("battery", _) => format!("{hms:?}|{:?}", wfaces::battery()),
            ("clock", _) => format!("{hms:?}"),
            _ => format!("{}:{}|{}", hms.0, hms.1, stats::long_date()),
        }
    }

    /// the widget editor's widgets whose picture is out of date (the time, the song, the stats
    /// moved on): drawn again, as the placed ones are
    fn widedit_live(&mut self) {
        let Some(we) = &self.widedit else { return };
        if we.closing { return; }
        let keys: Vec<(String, String)> = we.e.items.iter().map(|it| (it["id"].as_str().unwrap_or("").to_string(), self.live_key(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or("")))).collect();
        let Some(we) = &mut self.widedit else { return };
        let mut changed = false;
        for (i, (id, k)) in keys.into_iter().enumerate() {
            if we.live.get(&id) == Some(&k) { continue; }
            // (the first time: it was just drawn with it)
            if we.live.insert(id, k).is_some() { if let Some(c) = we.e.cache.get_mut(i) { *c = None; changed = true; } }
        }
        if changed { self.widedit_dirty(None); }
    }

    /// the shown levels a step nearer cava's (as the old record's bars did, over ~70 ms), the
    /// record turned (once in 24 s while playing): by the time gone, so every frame moves it right.
    /// Whether it's still moving
    /// What moves with the sound drawn with the levels as they are now: the mini bars, the
    /// visualisers, the record, the Media page, the lock screen's. Once for each round of the
    /// loop at most, and never more than half the time: a round of pictures that took 30 ms is
    /// followed by 30 ms for everything else (the levels go on being kept meanwhile)
    fn draw_levels(&mut self) {
        if self.levels_drawn.elapsed() < self.levels_took.min(Duration::from_millis(100)) { return; }
        self.levels_due = false;
        if self.cava.is_none() { return; }
        let t = Instant::now();
        self.advance_levels();
        // (behind the lock screen nothing of the desktop shows: only the lock's own are drawn)
        if !self.lock_covers() {
            for i in 0..self.bars.len() { self.draw_minis(i); }
            if self.island_vis() { for i in 0..self.bars.len() { self.draw_island(i); } }
            for i in 0..self.widgets.len() { if self.widgets[i].spec.kind == "visualizer" || (self.widgets[i].spec.kind == "media" && matches!(self.widgets[i].spec.face.as_str(), "round" | "full")) { self.draw_widget(i); } }
            if self.hub.as_ref().is_some_and(|h| h.tab == 6 && h.mp_tab == 0) { self.draw_hub(); }
        }
        if self.lock.is_some() && self.lock_sound { self.redraw_lock(); }
        self.widedit_live();
        // (quick rounds, a few ms: every line of levels gets its picture, as before)
        let took = t.elapsed();
        self.levels_took = if took < Duration::from_millis(6) { Duration::ZERO } else { took };
        self.levels_drawn = Instant::now();
    }

    /// the bar shows a visualiser that moves now (a song playing, or set to show any sound)
    fn island_vis(&self) -> bool {
        self.island.as_ref().is_some_and(|sp| (self.media.playing || sp.vis_always)
            && (sp.zones.iter().flatten().any(|x| x == "visualizer") || sp.free.iter().any(|f| f.0 == "visualizer")))
    }

    fn advance_levels(&mut self) -> bool {
        let dt = self.levels_at.elapsed().as_secs_f32().min(0.25);
        self.levels_at = Instant::now();
        if self.levels.len() != self.levels_target.len() { self.levels = self.levels_target.clone(); }
        let k = 1.0 - (-dt / 0.045).exp();
        let mut moving = false;
        for (l, t) in self.levels.iter_mut().zip(&self.levels_target) {
            *l += (t - *l) * k;
            if (t - *l).abs() > 0.002 { moving = true; } else { *l = *t; }
        }
        // (the bar's: Instant follows the sound as it comes, Slowest drifts after it)
        let ms = settings::get("bar.vis.smoothing").as_f64().unwrap_or(70.0).clamp(0.0, 400.0) as f32;
        if self.bar_levels.len() != self.levels_target.len() { self.bar_levels = self.levels_target.clone(); }
        let kb = if ms <= 0.5 { 1.0 } else { 1.0 - (-dt / (ms / 1000.0 * 0.65)).exp() };
        for (l, t) in self.bar_levels.iter_mut().zip(&self.levels_target) {
            *l += (t - *l) * kb;
            if (t - *l).abs() > 0.002 { moving = true; } else { *l = *t; }
        }
        // (not wrapped at a turn: each record turns at its own speed, a multiple of this)
        if self.media.playing { self.spin += dt as f64 * 15.0; }
        faces::SPIN.store(self.spin.to_bits(), std::sync::atomic::Ordering::Relaxed);
        moving || self.media.playing
    }

    /// a window lies wholly over this widget: nothing of it shows (niri; elsewhere not known: no)
    fn widget_covered(&self, i: usize) -> bool {
        if !niri_here() { return false; }
        let Some(w) = self.widgets.get(i) else { return false };
        let (Some(&(x, y)), Some(b)) = (self.glass_at.get(&w.layer.wl_surface().id()), self.bars.iter().find(|b| b.output == w.output)) else { return false };
        self.niri.hides(&b.name, x as f64, y as f64, w.spec.w as f64, w.spec.h as f64)
    }

    fn draw_widget(&mut self, i: usize) {
        // (behind the lock screen: not drawn; as it is by then when the lock screen leaves)
        if self.lock_covers() { return; }
        // (timed under its kind's own name: which widget costs what, read from a profile)
        let _prof = prof::Span::new(match self.widgets.get(i).map(|w| (w.spec.kind.as_str(), w.spec.face.as_str())) {
            Some(("clock", "lumen")) => "widget_lumen", Some(("clock", _)) => "widget_clock",
            Some(("media", "round")) => "widget_record", Some(("media", "lyrics" | "simpleLyrics" | "karaoke")) => "widget_lyrics", Some(("media", "cover")) => "widget_cover", Some(("media", _)) => "widget_media",
            Some(("visualizer", _)) => "widget_visualizer", _ => "draw_widget" });
        let sail_w = { let j = i.min(6) as f32; self.sail_k(0.25 + j * 0.07, 0.7 + j * 0.05) };
        // (the record: drawn every frame while it turns or its bars move)
        // (under a window, wholly: nothing of it moves, it's drawn once a second as the rest are; a
        // hand swept 60 times a second where nobody could see it)
        // (the media controls: the played part of their line is a wave that runs while it plays,
        // and the knob and the times go on between playerctl's answers, 2 s apart)
        let controls = self.widgets.get(i).is_some_and(|w| w.spec.kind == "media" && !matches!(w.spec.face.as_str(), "round" | "lyrics" | "simpleLyrics" | "karaoke" | "cover" | "dot" | "cyber"));
        let covered = (controls || self.widgets.get(i).is_some_and(|w| (w.spec.kind == "media" && w.spec.face == "round") || (w.spec.kind == "clock" && w.spec.face == "lumen"))) && self.widget_covered(i);
        let waves = controls && !covered && self.media.playing && !self.media.title.is_empty() && draw::animations_on();
        let live = !covered && self.widgets.get(i).is_some_and(|w| w.spec.kind == "media" && w.spec.face == "round") && self.advance_levels();
        // (the lumen clock: its second hand sweeps, so it's drawn every frame too, 60 a second at most)
        let sweeps = !covered && self.widgets.get(i).is_some_and(|w| w.spec.kind == "clock" && w.spec.face == "lumen");
        let live = live || sweeps || waves;
        let flip = !covered && self.widgets.get(i).is_some_and(|w| w.spec.kind == "clock" && w.spec.face == "flip");
        faces::SWEEP.store(sweeps, std::sync::atomic::Ordering::Relaxed);
        let date = stats::date();
        // (a lyrics widget's line by its own Timing, and how many words are in: word by word)
        let (line, words_in) = match self.widgets.get(i) {
            Some(w) if w.spec.kind == "media" && matches!(w.spec.face.as_str(), "lyrics" | "simpleLyrics" | "karaoke") => {
                let at = self.song_now() - faces::opt_num(&w.spec.opts, "lyricsOffset", 0.0);
                let l = lyrics::index_at(&self.lyrics.lines, at);
                (l, if w.spec.face == "karaoke" || matches!(w.spec.opts["lyricsStyle"].as_str(), Some("words" | "typewriter")) { l.map_or(0, |k| lyrics::words_due(&self.lyrics, k, at)) } else { 0 })
            }
            _ => (self.lyric_now(), 0),
        };
        let _glass = match self.widgets.get(i) { Some(w) => self.glass_for(&w.output, self.glass_at.get(&w.layer.wl_surface().id()).copied(), w.spec.w as f32), None => finish::GlassCtx };
        let Some(w) = self.widgets.get_mut(i) else { return };
        if !w.configured { return; }
        // (one that moves all the time, the lumen clock's hand, the turning record: 60 pictures a
        // second at most. On a 240 Hz screen it was drawn 240 times a second, and the compositor put
        // the screen together as often, for a hand that moves a third of a px a picture. Too soon
        // after the last one: a timer for when it's due)
        if live && !w.drawn.is_empty() {
            // (a hand that only sweeps: as often as its tip's way shows, 30 to 60 a second)
            let only_sweeps = sweeps && !waves && !(w.spec.kind == "media");
            let (since, step) = (w.drawn_at.elapsed(), if only_sweeps { widgets::sweep_step((w.spec.w.min(w.spec.h) as i32 * w.scale) as f32) } else { Duration::from_micros(16_200) });
            if since < step {
                if !w.sweep_wait {
                    w.sweep_wait = true;
                    let _ = self.handle.insert_source(Timer::from_duration(step - since), move |_, _, app: &mut App| {
                        if let Some(w) = app.widgets.get_mut(i) { w.sweep_wait = false; }
                        app.draw_widget(i);
                        TimeoutAction::Drop
                    });
                }
                return;
            }
        }
        // (drawn by its own frames already (the lumen clock, the turning record): a draw between
        // them, the bar's once-a-second refresh, took a frame's place and the next one waited:
        // the clock stuttered every second or two)
        if !self.in_frame && w.frame_asked && live { return; }
        // (what it shows: nothing new, no drawing)
        let (hms, _, _) = stats::clock_parts();
        let key = match (w.spec.kind.as_str(), w.spec.face.as_str()) {
            ("media", "lyrics" | "simpleLyrics" | "karaoke") => format!("{}|{:?}|{:?}|{:?}|{}|{words_in}|{:?}", self.media.title, self.lyrics.state, line, w.hover, self.lyrics.lines.len(), w.spec.opts),
            ("media", "round") => format!("{:?}|{:?}|{:?}|{:.2}", self.media.title, self.levels, self.media_art.is_some(), self.spin),
            ("visualizer", _) => format!("{:?}", self.levels),
            ("media", "cover") => format!("{:?}|{:?}|{:?}", self.media.title, self.media.artist, self.media_art.as_ref().map(|a| &a.0)),
            ("media", "full") => format!("{:?}|{:?}|{:?}|{}|{:?}|{:?}|{:?}", self.media, w.hover, self.media_art.as_ref().map(|a| &a.0), if waves { self.media_at.elapsed().as_micros() / 500 } else { 0 }, self.wseek.filter(|k| k.0 == i).map(|k| k.3), self.levels, 0),
            ("media", _) => format!("{:?}|{:?}|{:?}|{}|{:?}", self.media, w.hover, self.status.volume, if waves { self.media_at.elapsed().as_micros() / 500 } else { 0 }, self.wseek.filter(|k| k.0 == i).map(|k| k.3)),
            ("wellbeing", _) => format!("{}", self.model.clock),
            ("user", _) => format!("user|{:?}|{}", w.hover, self.avatar.is_some()),
            ("clock", "lumen") => format!("{hms:?} {}", if sweeps { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_micros() / 500) } else { 0 }),
            ("greeting", _) => format!("{}|{}", hms.0, self.history.len()),
            ("github", _) => format!("gh|{}|{}", github::GEN.load(Ordering::Relaxed), settings::get("widgets.github.user")),
            ("clock", "analog" | "materialAnalog" | "dot" | "cyber") => format!("{hms:?}"),
            ("usage" | "cpu" | "ram" | "temp" | "disk", _) => format!("{:?}", sys_of(&self.stats)),
            ("battery", _) => format!("{:?}", wfaces::battery()),
            ("weather", _) => format!("{}|{:?}", hms.0, self.status.weather.as_ref().map(|w| (w.temp, w.code, w.day, w.hours.len(), w.days.len()))),
            ("notifications", _) => format!("{}|{:?}", self.history.len(), self.history.first().map(|n| n.id)),
            ("notes", _) => format!("{:?}", wfaces::notes_stamp()),
            _ => format!("{}|{date}", self.model.clock),
        };
        let key = format!("{key}|{}|{sail_w:.3}", self.palette_stamp.map(|t| format!("{t:?}")).unwrap_or_default());
        // (the lyrics scrolling to the next line: drawn every frame until they're there)
        let lyrics = w.spec.kind == "media" && matches!(w.spec.face.as_str(), "lyrics" | "simpleLyrics" | "karaoke");
        let scrolling = (lyrics && faces::LYRIC_MOVING.load(std::sync::atomic::Ordering::Relaxed)) || (flip && wclocks::MOVING.load(std::sync::atomic::Ordering::Relaxed));
        let key = format!("{key}|{}|{}|{:?}|{}", finish::glass_stamp(), settings::get("widgets.shadow"), shadow::look_in(&self.painter.colors), draw::see_through());
        if key == w.drawn && !scrolling { return; }
        let sc = w.scale;
        let turned = w.rot != 0.0;
        let (fw, fh) = (w.spec.w as i32 * sc, w.spec.h as i32 * sc);
        let (pw, ph) = (w.boxed.0 as i32 * sc, w.boxed.1 as i32 * sc);
        if w.pool.is_none() { w.pool = SlotPool::new((pw * ph * 4) as usize * 2, &self.shm).ok(); }
        let Some(pool) = &mut w.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        let vol = self.status.volume.map(|(v, m)| if m { 0.0 } else { v }).unwrap_or(0.0);
        let hold = self.whold.as_ref().filter(|h| h.wi == i).and_then(|h| h.now().map(|(l, f)| (h.id, l, f)));
        // (where the song is by now, not where it was when playerctl last said)
        let media_now;
        let held = self.wseek.filter(|k| k.0 == i && self.media.len > 0.0).map(|k| k.3 as f64 * self.media.len);
        let media = if let Some(at) = held {
            media_now = widgets::Media { pos: at, ..self.media.clone() };
            &media_now
        } else if (controls || lyrics) && self.media.playing {
            let at = self.media.pos + self.media_at.elapsed().as_secs_f64();
            media_now = widgets::Media { pos: if self.media.len > 0.0 { at.min(self.media.len) } else { at }, ..self.media.clone() };
            &media_now
        } else { &self.media };
        let ctx = widgets::Ctx { fp: Default::default(), sys: sys_of(&self.stats), weather: self.status.weather.as_ref(), feed: &self.history, editing: false, frost: w.blur.is_some(), hold, media, art: self.media_art.as_ref().map(|a| &a.1), hover: w.hover, notes: self.history.len(), volume: vol, avatar: self.avatar.as_ref(), lyrics: Some((&self.lyrics, line)), levels: &self.levels };
        if turned {
            // (its own picture, then turned about the middle of the box it takes)
            canvas.fill(0);
            if let (Some(mut face), Some(mut pm)) = (tiny_skia::Pixmap::new(fw as u32, fh as u32), tiny_skia::PixmapMut::from_bytes(canvas, pw as u32, ph as u32)) {
                w.buttons = widgets::paint(&mut self.painter, face.data_mut(), fw as u32, fh as u32, sc as f32, &w.spec, &ctx);
                pm.draw_pixmap((pw - fw) / 2, (ph - fh) / 2, face.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() },
                    tiny_skia::Transform::from_rotate_at(w.rot, pw as f32 / 2.0, ph as f32 / 2.0), None);
            }
        } else { w.buttons = widgets::paint(&mut self.painter, canvas, pw as u32, ph as u32, sc as f32, &w.spec, &ctx); }
        // (a card for each notification: what's frosted follows how many there are)
        if w.spec.kind == "notifications" {
            if let (Some(b), Ok(region)) = (&w.blur, Region::new(&self.compositor)) {
                for (x, y, ww, hh) in widgets::blur_shape(&w.spec, self.history.len()) { region.add(x, y, ww, hh); }
                b.set_blur_region(Some(region.wl_region()));
            }
        }
        // (Smooth sailing: each widget rises in a little after the one before)
        if sail_w < 1.0 { slide_rows(canvas, pw as usize, ph as usize, ((1.0 - sail_w) * 24.0 * sc as f32).round() as usize, true, sail_w); }
        let live = live || (lyrics && faces::LYRIC_MOVING.load(std::sync::atomic::Ordering::Relaxed));
        // (a flip clock turning a card: known once it's drawn)
        let live = live || (flip && wclocks::MOVING.load(std::sync::atomic::Ordering::Relaxed));
        let s = w.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, pw, ph);
        w.drawn_at = Instant::now();
        if live && !w.frame_asked { w.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
        // (its shadow, as the shell's: under widgets that have a card (its left and right edges'
        // middles solid), Desktop → Widget shadows unless it says its own; soft or strong)
        if let Some(sh) = &mut w.shadow {
            // (one with a card: the card's; any other, what it draws, its text, its rings…)
            let l = widgets::shadow_look(&self.painter, &w.spec.opts);
            if l.is_none() || (!turned && widgets::has_card(canvas, pw, ph, sc)) {
                shadow::frame(sh, (0.0, 0.0, w.spec.w as f32, w.spec.h as f32), widgets::radius(&w.spec) as f32, 1.0, l);
            } else {
                let m = shadow::mask_of(canvas, pw as usize, ph as usize, sc as usize);
                shadow::frame_mask(sh, (0.0, 0.0, w.boxed.0 as f32, w.boxed.1 as f32), 1.0, l, &m);
            }
        }
        let s = &s.clone();
        if buffer.attach_to(s).is_ok() { w.layer.commit(); }
        w.drawn = key;
        // (the widget editor waiting to fade away over them: they're back)
        if self.widedit.as_ref().is_some_and(|we| we.closing && !we.fading) { self.widedit_dirty(None); }
    }

    // ── the wallpaper picker ──

    fn toggle_picker(&mut self, output: &wl_output::WlOutput) {
        if self.picker.as_ref().is_some_and(|p| p.p.closing.is_none()) { self.close_picker(); return; }
        if let Some(pk) = &mut self.picker { pk.p.gone(); }
        self.picker = None;
        self.close_others("picker");
        let (sw, sh) = self.outputs.info(output).and_then(|i| i.logical_size).map(|(w, h)| (w.max(0) as u32, h.max(0) as u32)).unwrap_or((1920, 1080));
        let size = wallpick::size_for(sw, sh);
        let p = self.make_panel(output, "monolith-native-wallpapers", Layer::Overlay, Anchor::empty(), size, (0, 0), KeyboardInteractivity::Exclusive);
        // (in the middle of the whole screen, over the bar, as it was)
        p.layer.set_exclusive_zone(-1);
        p.layer.commit();
        let v = prefs::load();
        let tab = match v["wallpaper"]["tab"].as_str() { Some("live") => 1, Some("favs") => 2, _ => 0 };
        let flow = v["wallpaper"]["view"].as_str().unwrap_or("flow") == "flow";
        let favs: Vec<String> = v["wallpaper"]["favourites"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        let current = self.picker_current(output);
        let list = wallpick::list();
        wallpick::make_stills(list.clone());
        wallpick::OPEN.store(true, std::sync::atomic::Ordering::SeqCst);
        wallpick::watch();
        std::thread::spawn(wengine::refresh_local);
        let st = wallpick::State::new(list, current.as_deref(), favs, tab, flow);
        let (asks, rx) = std::sync::mpsc::channel();
        wallpick::worker(rx, self.thumb_tx.clone());
        self.picker = Some(PickWin { p, st, asked: Default::default(), asks, hits: Vec::new(), cover_ok: false, hold: None, hold_gen: 0, frame_pending: false, dirty: false });
        // (Wallhaven or the Workshop, if that's where it was left)
        match v["wallpaper"]["online"].as_str() { Some("wallhaven") => self.open_wallhaven_view(false), Some("workshop") => self.open_workshop_view(), _ => {} }
        self.wh_prefetch();
    }

    /// the picker's Workshop view, and kept as where it was left. Only with Wallpaper Engine
    /// installed: else the notice alone, nothing browsed
    fn open_workshop_view(&mut self) {
        let screen = self.biggest_screen();
        let warn = !wengine::found().installed;
        let Some(pk) = &mut self.picker else { return };
        wallpick::keep_scroll(&pk.st);
        pk.st.ws_warn = warn;
        pk.st.online = true; pk.st.ws = true;
        // (where it was left, with what it had found)
        let at = if warn { 0.0 } else { wallpick::kept_scroll(true) };
        pk.st.wh_typing = None; pk.st.wh_scroll = at; pk.st.wh_scroll_to = at; pk.st.ws_filters = false;
        pk.st.side_close();
        if !warn {
            pk.st.ws_q = wengine::Search::saved(screen);
            std::thread::spawn(wengine::refresh_local);
            if wengine::ws(|d| d.items.is_empty() && d.phase != "loading") { wengine::load(true, pk.st.ws_q.clone()); }
        }
        settings::write("wallpaper.online", "workshop".into());
    }

    /// the picker's Wallhaven view, kept as where it was left (`type_now`: straight into its search)
    fn open_wallhaven_view(&mut self, type_now: bool) {
        let screen = self.biggest_screen();
        let Some(pk) = &mut self.picker else { return };
        wallpick::keep_scroll(&pk.st);
        pk.st.online = true; pk.st.ws = false;
        let at = wallpick::kept_scroll(false);
        pk.st.wh_typing = None; pk.st.wh_scroll = at; pk.st.wh_scroll_to = at;
        pk.st.side_close();
        pk.st.wh = wh_saved(screen);
        if wallpick::wh(|d| d.items.is_empty() && d.phase != "loading") { wallpick::wh_load(true, pk.st.wh.clone()); }
        // (straight into its search only when coming back to the top, not to a place down the results)
        if type_now && at == 0.0 { pk.st.wh_typing = Some(pk.st.wh.query.clone()); }
        settings::write("wallpaper.online", "wallhaven".into());
    }

    /// out of Wallhaven / the Workshop, back to the wallpapers (and opening there next time)
    fn leave_online(&mut self) {
        if let Some(pk) = &mut self.picker { wallpick::keep_scroll(&pk.st); pk.st.online = false; pk.st.ws = false; pk.st.ws_warn = false; pk.st.wh_typing = None; pk.st.side_close(); }
        typed::unselect();
        settings::write("wallpaper.online", "".into());
    }

    /// the wallpaper on the screen picks go to (the one set in "Set on", else the screen it's on)
    fn picker_current(&self, output: &wl_output::WlOutput) -> Option<String> {
        let aim = wallpick::AIM.lock().map(|a| a.clone()).unwrap_or_default();
        let name = if aim.is_empty() { self.bars.iter().find(|b| &b.output == output).map(|b| b.name.clone()).unwrap_or_default() } else { aim };
        // (the settings as kept, not a copy of them all: asked on every frame the picker draws)
        let v = settings::current();
        v["wallpaper"]["screens"][name.replace('.', "_")].as_str().filter(|x| !x.is_empty()).or(v["wallpaper"]["path"].as_str()).map(String::from)
    }

    /// the live wallpaper the gear's panel tunes: the one on now on the picker's screen
    fn tune_path(&self) -> Option<std::path::PathBuf> {
        let out = self.picker.as_ref()?.p.output.clone();
        self.picker_current(&out).map(std::path::PathBuf::from).filter(|p| wallpick::moving(p))
    }

    /// something in the gear's panel pressed (not a slider: those are dragged)
    fn tune_press(&mut self, k: wallpick::Tune, v: i32) {
        use wallpick::Tune;
        if k == Tune::Close { if let Some(pk) = &mut self.picker { pk.st.side_close(); } return; }
        let Some(path) = self.tune_path() else { return };
        let cur = settings::current();
        match k {
            Tune::FpsPick => wall::each_write(&path, Some("fps"), Some((v.max(0) as f64).into())),
            Tune::Quality => wall::each_write(&path, Some("quality"), Some(["full", "high", "medium", "low"][(v.max(0) as usize).min(3)].into())),
            Tune::Fit => wall::each_write(&path, Some("fit"), Some(["fill", "fit", "stretch"][(v.max(0) as usize).min(2)].into())),
            Tune::Sound => { let on = wall::live_values(&cur, &path)["liveSound"].as_bool() == Some(true); wall::each_write(&path, Some("sound"), Some((!on).into())); }
            Tune::Reset => wall::each_write(&path, None, None),
            _ => {}
        }
        sounds::play("click");
    }

    /// a slider of the gear's panel pressed: held from here (true), its value where it's pressed
    fn tune_grab(&mut self, h: wallpick::Hit, x: f32, y: f32) -> bool {
        let wallpick::Hit::Tune(k, _) = h else { return false };
        if !k.slider() { return false; }
        let Some(pk) = &mut self.picker else { return false };
        let Some(r) = pk.hits.iter().rev().find(|t| t.4 == h && x >= t.0 && x <= t.0 + t.2 && y >= t.1 && y <= t.1 + t.3) else { return false };
        pk.st.tune_drag = Some((k, r.0 + 10.0, (r.2 - 20.0).max(1.0)));
        self.tune_drag_to(x);
        true
    }

    /// the held slider's value where the pointer is (shown; kept when it's let go)
    fn tune_drag_to(&mut self, x: f32) {
        use wallpick::Tune;
        let path = self.tune_path();
        let Some(pk) = &mut self.picker else { return };
        let Some((k, tx, tw)) = pk.st.tune_drag else { return };
        let f = ((x - tx) / tw).clamp(0.0, 1.0) as f64;
        let max = path.as_ref().and_then(|p| wall::own_fps(p)).unwrap_or(60.0).max(1.0);
        let val = match k {
            Tune::Fps => (1.0 + f * (max - 1.0)).round(),
            Tune::Speed => ((25.0 + f * 275.0) / 5.0).round() * 5.0,
            _ => (f * 100.0).round(),
        };
        if pk.st.tune_val != Some((k, val)) { pk.st.tune_val = Some((k, val)); self.draw_picker(); }
    }

    /// the held slider let go: its value kept for this wallpaper (it plays so at once)
    fn tune_let_go(&mut self) {
        use wallpick::Tune;
        let path = self.tune_path();
        let Some(pk) = &mut self.picker else { return };
        let drag = pk.st.tune_drag.take();
        let val = pk.st.tune_val.take();
        let (Some((k, _, _)), Some((vk, v)), Some(path)) = (drag, val, path) else { self.draw_picker(); return };
        if k != vk { self.draw_picker(); return; }
        let max = wall::own_fps(&path).unwrap_or(60.0).max(1.0);
        match k {
            // (its own rate at the top: 0, "the video's own", so a faster copy of it plays faster too)
            Tune::Fps => wall::each_write(&path, Some("fps"), Some((if v >= max { 0.0 } else { v }).into())),
            Tune::Speed => wall::each_write(&path, Some("speed"), Some(v.into())),
            Tune::Volume => wall::each_write(&path, Some("volume"), Some(v.into())),
            _ => {}
        }
        self.draw_picker();
    }

    /// the hovered live card's video played in it (a moment after the pointer stops on it), and
    /// stopped when it leaves: small, so it costs little
    fn picker_preview(&mut self) {
        let Some(pk) = &mut self.picker else { return };
        let target = match pk.st.hover {
            Some(wallpick::Hit::Card(i)) if !pk.st.online && pk.st.tab != 0 && pk.p.closing.is_none() && pk.st.list.get(i).is_some_and(|p| wallpick::moving(p)) => Some(i),
            _ => None,
        };
        if pk.st.preview_play.as_ref().map(|p| p.0) == target { return; }
        let had = pk.st.preview.is_some();
        pk.st.preview_play = None;
        pk.st.preview = None;
        if had { self.draw_picker(); }
        let Some(i) = target else { return };
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(250)), move |_, _, app: &mut App| {
            app.live_turn = app.live_turn.wrapping_add(1);
            let turn = app.live_turn;
            let tx = app.live_tx.clone();
            let Some(pk) = &mut app.picker else { return TimeoutAction::Drop };
            if pk.st.hover != Some(wallpick::Hit::Card(i)) || pk.st.preview_play.is_some() || pk.p.closing.is_some() { return TimeoutAction::Drop; }
            let Some(path) = pk.st.list.get(i).cloned() else { return TimeoutAction::Drop };
            let cfg = wall::LiveCfg { fps: 24.0, quality: 1.0, speed: 1.0, fit: "fill".into(), sound: false, volume: 0.0 };
            if let Some(lv) = wall::play(path, 640, 360, turn, PREVIEW.into(), tx, cfg) { pk.st.preview_play = Some((i, lv)); }
            TimeoutAction::Drop
        });
    }

    fn close_picker(&mut self) {
        if let Some(pk) = &mut self.picker { wallpick::keep_scroll(&pk.st); pk.st.preview_play = None; pk.st.preview = None; }
        wallpick::OPEN.store(false, std::sync::atomic::Ordering::SeqCst);
        if let Some(pk) = &mut self.picker { if pk.p.closing.is_none() { pk.p.closing = Some(Instant::now()); self.draw_picker(); } }
        // (the welcome sent you here: back to its look page)
        if self.welcome_resume { self.start_welcome(1); self.welcome_resume = false; }
    }

    fn draw_picker(&mut self) {
        let _prof = prof::Span::new("draw_picker");
        let screens: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect();
        let Some(out) = self.picker.as_ref().map(|p| p.p.output.clone()) else { return };
        let current = self.picker_current(&out);
        let Some(pk) = &mut self.picker else { return };
        if !pk.p.configured { return; }
        if pk.frame_pending { pk.dirty = true; return; }
        pk.dirty = false;
        pk.p.first_draw();
        let progress = pk.p.progress(150.0, 110.0);
        if pk.p.closing.is_some() && progress <= 0.0 {
            pk.p.gone();
            self.picker = None;
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0); }
            return;
        }
        let sc = pk.p.scale;
        let (w, h) = (pk.p.size.0 as i32 * sc, pk.p.size.1 as i32 * sc);
        let fx_anim = pk.p.anim.or_fade(); let fade_a = pk.p.alpha(); blur_follow(&mut pk.p, &self.compositor, progress, fade_a, fx_anim);
        // (the screen behind it dimmed, as much as it's open)
        if pk.cover_ok {
            if let Ok((cb, cc)) = pk.p.pool.buffer_exact(1, 1, 4, wl_shm::Format::Argb8888) {
                let a = (0.38 * progress.clamp(0.0, 1.0) * 255.0).round() as u8;
                cc[..4].copy_from_slice(&[0, 0, 0, a]);
                let cs = pk.p.cover.wl_surface();
                cs.damage_buffer(0, 0, 1, 1);
                if cb.attach_to(cs).is_ok() { pk.p.cover.commit(); }
            }
        }
        let _c = prof::Span::new("wp_buffer");
        let Ok((buffer, canvas)) = pk.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        drop(_c);
        let _d = prof::Span::new("wp_prefs");
        let v = settings::current();
        drop(_d);
        let aim_name = wallpick::AIM.lock().map(|a| a.clone()).unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        // (the folder as the picker lists it: yours, else the one the installer put the pictures in)
        let dir = wallpick::dir().to_string_lossy().to_string();
        let cx = wallpick::Ctx {
            current: current.as_deref(), screens: &screens, aim: screens.iter().position(|n| *n == aim_name).map_or(0, |i| i + 1),
            dark: v["theme"]["mode"].as_str() != Some("light"), live_sound: v["wallpaper"]["liveSound"].as_bool() == Some(true), live_pause: v["wallpaper"]["livePause"].as_bool() != Some(false),
            dir: if !home.is_empty() && dir.starts_with(&home) { format!("~{}", &dir[home.len()..]) } else { dir }, speed: draw::anim_speed(),
        };
        let still_mode = draw::still_mode(&pk.p.still, canvas.len(), progress, true);
        let want = if still_mode == draw::Still::Use {
            if let Some(v) = &pk.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, 1.0); }
            Vec::new()
        } else {
            let (hits, want) = wallpick::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, if still_mode == draw::Still::Make { 1.0 } else { progress }, &mut pk.st, &cx);
            if still_mode == draw::Still::Make { let v = canvas.to_vec(); if pk.p.fresh == 2 { pk.p.fresh = 0; pk.p.opened = Instant::now(); } draw::still_apply(&v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, 1.0); pk.p.still = Some(v); } else { pk.p.still = None; }
            pk.hits = hits;
            want
        };
        if still_mode != draw::Still::Use && pk.asked != want {
            let batch = want.iter().filter_map(|&key| {
                pk.st.list.get(key & !wallpick::BIG_KEY).map(|path| (key, path.clone()))
            }).collect();
            let _ = pk.asks.send(batch);
            pk.asked = want;
        }
        let s = pk.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        s.frame(&self.qh, FrameCallbackData(s.clone()));
        pk.frame_pending = true;
        pk.dirty = !(pk.p.closing.is_none() && progress >= 1.0 && !pk.st.moving());
        if pk.st.online && pk.st.wh_more { pk.st.wh_more = false; if pk.st.ws { wengine::load(false, pk.st.ws_q.clone()); } else { wallpick::wh_load(false, pk.st.wh.clone()); } }
        let s = &s.clone();
        pk.p.shadow_frame(None, pk.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { pk.p.layer.commit(); }
    }

    /// that wallpaper set (both shells read the setting): on every screen, or the one in "Set on";
    /// `here`: on the screen the picker is on (a right click)
    fn pick_wall(&mut self, i: usize, here: bool) {
        let Some(pk) = &mut self.picker else { return };
        let Some(path) = pk.st.list.get(i).cloned() else { return };
        let ok = if here { let o = pk.p.output.clone(); self.bars.iter().find(|b| b.output == o).is_some_and(|b| wallpick::set_for(&b.name, &path.to_string_lossy())) } else { wallpick::set(&path) };
        if ok {
            self.wall_stamp = wall::stamp();
            for b in 0..self.bars.len() { self.load_wall(b); }
        }
        self.draw_picker();
    }

    /// a part of the picker clicked (`right`: the right button)
    fn picker_press(&mut self, hit: wallpick::Hit, right: bool) {
        use wallpick::Hit;
        let speed = draw::anim_speed();
        match hit {
            Hit::MenuOff => { if let Some(pk) = &mut self.picker { pk.st.close_menu(); } }
            Hit::MenuDo(d) => { self.card_menu_do(d); }
            Hit::Panel => return,
            Hit::Close => { self.close_picker(); return; }
            Hit::Card(i) => { self.pick_wall(i, right); return; }
            Hit::Step(k) => { if let Some(pk) = &mut self.picker { pk.st.go(k, speed); } }
            Hit::Tab(t) => { if let Some(pk) = &mut self.picker { wallpick::keep_scroll(&pk.st); pk.st.online = false; pk.st.wh_typing = None; pk.st.side_close(); pk.st.set_tab(t, speed); } settings::write("wallpaper.tab", ["pictures", "live", "favs"][t].into()); settings::write("wallpaper.online", "".into()); }
            Hit::View(f) => { if let Some(pk) = &mut self.picker { pk.st.flow = f; } settings::write("wallpaper.view", (if f { "flow" } else { "grid" }).into()); }
            Hit::Mode(d) => { self.settings_do(prefs::Do::Write("theme.mode", (if d { "dark" } else { "light" }).into())); }
            Hit::Aim(a) => {
                let name = if a == 0 { String::new() } else { self.bars.get(a - 1).map(|b| b.name.clone()).unwrap_or_default() };
                if let Ok(mut aim) = wallpick::AIM.lock() { *aim = name; }
            }
            Hit::Star(i) => self.picker_fav(i),
            Hit::LiveTune => { if let Some(pk) = &mut self.picker { pk.st.side_toggle(1); } }
            Hit::Tune(k, v) => self.tune_press(k, v),
            Hit::Workshop => {
                let open = !self.picker.as_ref().is_some_and(|p| p.st.online && p.st.ws);
                if open { self.open_workshop_view(); } else { self.leave_online(); }
            }
            Hit::WsSort(i) => { let v = wengine::SORTS[i.min(wengine::SORTS.len() - 1)].0; self.ws_search(|q| q.sort = v.into()); }
            Hit::WsFilters => {
                // (closing the filters searches with them)
                let Some(pk) = &mut self.picker else { return };
                pk.st.ws_filters = !pk.st.ws_filters;
                pk.st.side_close();
                if !pk.st.ws_filters { self.ws_search(|_| {}); }
            }
            Hit::WsDays(i) => { let v = wengine::DAYS[i.min(wengine::DAYS.len() - 1)].0; self.ws_filter(|q| { q.days = v; q.sort = "trend".into(); }); }
            Hit::WsAge(i) => { let v = wengine::AGES[i.min(wengine::AGES.len() - 1)]; self.ws_filter(|q| q.age = v.into()); }
            // (from the gear's menu: searched again at once)
            Hit::WsRes(i) => { self.ws_search(|q| q.res = match i { 0 => String::new(), 1 => "screen".into(), _ => wengine::RESOLUTIONS.get(i - 2).map(|x| x.to_string()).unwrap_or_default() }); }
            Hit::WsGenre(i) => { let g = wengine::GENRES[i.min(wengine::GENRES.len() - 1)].to_string(); self.ws_filter(|q| { if let Some(k) = q.genres.iter().position(|x| *x == g) { q.genres.remove(k); } else { q.genres.push(g); } }); }
            Hit::WsMisc(i) => { let g = wengine::MISC[i.min(wengine::MISC.len() - 1)].to_string(); self.ws_filter(|q| { if let Some(k) = q.misc.iter().position(|x| *x == g) { q.misc.remove(k); } else { q.misc.push(g); } }); }
            Hit::WsReset => { self.ws_filter(|q| { q.age = "Everyone".into(); q.genres.clear(); q.misc.clear(); q.days = 7; }); }
            Hit::WsRetry => self.ws_search(|_| {}),
            Hit::WsInstall => wengine::open_store(),
            Hit::WsSettings => { if let Some(pk) = &mut self.picker { pk.st.ws_filters = false; pk.st.side_toggle(2); } }
            // (Back: out of the Workshop view, to the wallpapers)
            Hit::WsWarnOk => self.leave_online(),
            Hit::WsGet(n) => { if let Some(id) = wengine::ws(|d| d.items.get(n).map(|i| i.id.clone())) { wengine::get(id); } }
            Hit::Wallhaven => {
                let open = !self.picker.as_ref().is_some_and(|p| p.st.online && !p.st.ws);
                if open { self.open_wallhaven_view(true); } else { self.leave_online(); }
            }
            Hit::WhField => {
                if let Some(pk) = &mut self.picker {
                    // (pressed again soon after while typing: all of it selected, as a double click)
                    let again = pk.st.wh_typing.is_some() && pk.st.field_press.is_some_and(|t| t.elapsed().as_millis() < 450);
                    pk.st.field_press = Some(std::time::Instant::now());
                    if again { if let Some(tx) = &pk.st.wh_typing { typed::select_all(tx); } }
                    else if pk.st.wh_typing.is_none() { pk.st.wh_typing = Some(if pk.st.ws { pk.st.ws_q.query.clone() } else { pk.st.wh.query.clone() }); }
                    else { typed::unselect(); }
                }
            }
            Hit::WhSort(i) => { let v = ["toplist", "date_added", "views", "random"][i.min(3)]; settings::write("wallpaper.whSort", v.into()); self.wh_search(|q| q.sort = v.into()); }
            Hit::WhCats(i) => { let v = ["100", "010", "110"][i.min(2)]; settings::write("wallpaper.whCats", v.into()); self.wh_search(|q| q.cats = v.into()); }
            Hit::WhFit => { let on = !self.picker.as_ref().is_some_and(|p| p.st.wh.fit); settings::write("wallpaper.whFit", on.into()); self.wh_search(|q| q.fit = on); }
            Hit::WhRetry => self.wh_search(|_| {}),
            Hit::WhGet(n) => {
                if let Some((id, url)) = wallpick::wh(|d| d.items.get(n).map(|i| (i.id.clone(), i.path.clone()))) { wallpick::wh_download(id, url); }
            }
            Hit::LiveSound => { let on = prefs::load()["wallpaper"]["liveSound"].as_bool() == Some(true); settings::write("wallpaper.liveSound", (!on).into()); }
            Hit::LivePause => { let on = prefs::load()["wallpaper"]["livePause"].as_bool() != Some(false); settings::write("wallpaper.livePause", (!on).into()); }
            Hit::LiveWe => {
                std::thread::spawn(|| {
                    let f = wengine::found();
                    wengine::open_workshop(f.installed);
                    let (title, body) = if !f.steam { ("Wallpaper Engine needs Steam", "Install Steam, then Wallpaper Engine in it. The video wallpapers you subscribe to show up in Live by themselves.".to_string()) }
                        else if !f.installed { ("Install Wallpaper Engine in Steam", "It never has to run here: Steam downloads the wallpapers you subscribe to, and the video ones show up in Live by themselves.".to_string()) }
                        else {
                            let other = if f.other > 0 { format!(" {} of yours are scenes or web pages, which only Wallpaper Engine can play.", f.other) } else { String::new() };
                            ("Subscribe to a video wallpaper", format!("It shows up in Live by itself once Steam has downloaded it. Only videos play here.{other}"))
                        };
                    let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "preferences-desktop-wallpaper", title, &body]).status();
                });
            }
            Hit::LiveOpen => {
                let d = format!("{}/Live", wallpick::dir().to_string_lossy());
                let _ = std::fs::create_dir_all(&d);
                let _ = std::process::Command::new("xdg-open").arg(&d).spawn();
            }
            Hit::LiveAdd => {
                // (a video or a GIF picked, copied into the Live folder and put on; the list read
                // again. The picker goes first: over everything with the keyboard, the chooser
                // opened under it where it couldn't be seen or typed in)
                self.close_picker();
                let d = format!("{}/Live", wallpick::dir().to_string_lossy());
                let home = std::env::var("HOME").unwrap_or_default();
                std::thread::spawn(move || {
                    let exts = ["mp4", "webm", "mkv", "mov", "m4v", "avi", "gif"];
                    let f = match wallpick::ask_file("Add a live wallpaper", "Videos and GIFs", &exts, &format!("{home}/Videos")) {
                        Ok(Some(f)) => f,
                        Ok(None) => return,
                        Err(()) => {
                            // (no file chooser at all: the folder, to put videos in by hand)
                            let _ = std::fs::create_dir_all(&d);
                            wengine::notify("No file chooser found", "Install zenity (or kdialog) to pick videos. Videos put in this folder show up as live wallpapers.");
                            let _ = std::process::Command::new("xdg-open").arg(&d).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(|mut c| std::thread::spawn(move || { let _ = c.wait(); }));
                            return;
                        }
                    };
                    let from = std::path::Path::new(&f);
                    if !from.is_file() { return; }
                    let _ = std::fs::create_dir_all(&d);
                    let to = std::path::Path::new(&d).join(from.file_name().unwrap_or_default());
                    let ok = to.exists() || std::fs::copy(from, &to).is_ok();
                    if !ok { wengine::notify("Couldn't add the video", &format!("It couldn't be copied into {d}")); return; }
                    wallpick::set(&to);
                    wallpick::redraw();
                });
            }
        }
        self.draw_picker();
    }

    /// (Wallhaven's last search started as the picker opens: its slow answer is often there by the
    /// time the button's pressed)
    fn wh_prefetch(&mut self) {
        let screen = self.biggest_screen();
        let Some(pk) = &mut self.picker else { return };
        pk.st.wh = wh_saved(screen);
        if wallpick::wh(|d| d.items.is_empty() && d.phase != "loading") { wallpick::wh_load(true, pk.st.wh.clone()); }
    }

    /// the biggest screen in pixels ("2560x1440"): what Wallhaven's "sharp on my screen" asks for
    fn biggest_screen(&self) -> String {
        self.bars.iter().map(|b| (b.wall.size.0 * b.scale as u32, b.wall.size.1 * b.scale as u32)).max_by_key(|(w, h)| w * h).filter(|(w, h)| *w > 0 && *h > 0).map(|(w, h)| format!("{w}x{h}")).unwrap_or_default()
    }

    /// the Workshop searched again (and the search kept), with `f` changing it first
    fn ws_search(&mut self, f: impl FnOnce(&mut wengine::Search)) {
        let Some(pk) = &mut self.picker else { return };
        f(&mut pk.st.ws_q);
        pk.st.ws_q.save();
        pk.st.ws_filters = false;
        pk.st.wh_scroll = 0.0; pk.st.wh_scroll_to = 0.0;
        wengine::load(true, pk.st.ws_q.clone());
    }
    /// a filter changed (kept; searched when the filters close)
    fn ws_filter(&mut self, f: impl FnOnce(&mut wengine::Search)) {
        let Some(pk) = &mut self.picker else { return };
        f(&mut pk.st.ws_q);
        pk.st.ws_q.save();
    }

    /// Wallhaven searched again, with `f` changing the search first
    fn wh_search(&mut self, f: impl FnOnce(&mut wallpick::WhSearch)) {
        let Some(pk) = &mut self.picker else { return };
        f(&mut pk.st.wh);
        pk.st.wh_scroll = 0.0; pk.st.wh_scroll_to = 0.0;
        wallpick::wh_load(true, pk.st.wh.clone());
    }

    /// a step every so often while an arrow's held, quicker the longer it is (180 ms to 35 ms)
    fn picker_hold_tick(&mut self, generation: u64) -> Option<Duration> {
        let speed = draw::anim_speed();
        let pk = self.picker.as_mut()?;
        let (dir, since, g) = pk.hold?;
        if g != generation || pk.p.closing.is_some() || pk.st.online || pk.st.tab != 0 || !pk.st.flow || pk.st.of(0).len() < 2 { return None; }
        let t = since.elapsed().as_secs_f32();
        let every = 35.0 + 145.0 * (-t / 1.4).exp();
        pk.st.flow_to += dir as f32;
        // (moving on as long as a step lasts: one smooth glide, not hops)
        let secs = (every / 1000.0).min(if speed > 0.0 { 0.38 / speed } else { 0.0 });
        pk.st.flow_at.go(pk.st.flow_to, secs, [0.0, 0.0, 1.0, 1.0]);
        self.draw_picker();
        Some(Duration::from_millis(every as u64))
    }

    /// a wallpaper starred or not (wallpaper.favourites, as the shell kept them)
    fn picker_fav(&mut self, i: usize) {
        let Some(pk) = &mut self.picker else { return };
        let Some(path) = pk.st.list.get(i).map(|p| p.to_string_lossy().to_string()) else { return };
        if let Some(k) = pk.st.favs.iter().position(|f| *f == path) { pk.st.favs.remove(k); } else { pk.st.favs.push(path); }
        settings::write("wallpaper.favourites", serde_json::Value::Array(pk.st.favs.iter().cloned().map(serde_json::Value::String).collect()));
    }

    /// what a wallpaper's right-click menu was asked to do, for its wallpaper; the menu closes
    fn card_menu_do(&mut self, d: wallpick::MenuDo) {
        use wallpick::MenuDo;
        let screens: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect();
        let Some(pk) = &mut self.picker else { return };
        let Some(card) = pk.st.menu.as_ref().map(|m| m.card) else { return };
        pk.st.close_menu();
        let Some(path) = pk.st.list.get(card).cloned() else { return };
        let name = path.to_string_lossy().to_string();
        match d {
            MenuDo::Set => {
                if settings::write("wallpaper.path", name.into()) && settings::write("wallpaper.screens", serde_json::json!({})) { self.walls_changed(); }
            }
            MenuDo::SetOn(i) => { if let Some(sn) = screens.get(i) { if wallpick::set_for(sn, &name) { self.walls_changed(); } } }
            MenuDo::Fav => self.picker_fav(card),
            MenuDo::Folder => { std::thread::spawn(move || wallpick::show_in_folder(&path)); }
            MenuDo::CopyPath => {
                std::thread::spawn(move || {
                    if let Ok(mut c) = std::process::Command::new("wl-copy").arg("--").arg(&name).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() { let _ = c.wait(); }
                });
            }
            MenuDo::Steam => { if let Some(id) = wallpick::workshop_id(&path) { wengine::open_page(&id); } }
            MenuDo::Trash => {
                std::thread::spawn(move || {
                    if deskicons::to_trash(std::slice::from_ref(&path)) { wallpick::LISTED.store(true, std::sync::atomic::Ordering::SeqCst); wallpick::redraw(); }
                    else { wengine::notify("Couldn't move it to the trash", "Monolith uses gio (from GLib) for the trash, and it didn't work here. The wallpaper is still where it was."); }
                });
            }
        }
        self.draw_picker();
    }

    /// the wallpaper settings changed: each screen's wallpaper read again
    fn walls_changed(&mut self) {
        self.wall_stamp = wall::stamp();
        for b in 0..self.bars.len() { self.load_wall(b); }
    }

    /// what's typed in the online view's search box searched for (if it's another search than the
    /// one shown); `end`: typing's over too
    fn picker_query(&mut self, end: bool) {
        let Some(pk) = &mut self.picker else { return };
        let Some(q) = pk.st.wh_typing.as_ref().map(|t| t.trim().to_string()) else { return };
        if end { pk.st.wh_typing = None; }
        if pk.st.ws { if q != pk.st.ws_q.query { self.ws_search(|w| w.query = q); } }
        else if q != pk.st.wh.query { settings::write("wallpaper.whQuery", q.clone().into()); self.wh_search(|w| w.query = q); }
    }

    /// searched as you type: once the typing stops for a moment
    fn picker_query_soon(&mut self) {
        let Some(pk) = &mut self.picker else { return };
        pk.st.type_gen = pk.st.type_gen.wrapping_add(1);
        let g = pk.st.type_gen;
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(550)), move |_, _, app: &mut App| {
            if app.picker.as_ref().is_some_and(|p| p.st.type_gen == g && p.st.online && p.st.wh_typing.is_some()) { app.picker_query(false); app.draw_picker(); }
            TimeoutAction::Drop
        });
    }

    fn picker_key(&mut self, e: &KeyEvent) {
        let speed = draw::anim_speed();
        // (a wallpaper's menu open: Escape closes it, nothing else goes past it)
        if self.picker.as_ref().is_some_and(|p| p.st.menu_open()) {
            if e.keysym == Keysym::Escape { if let Some(pk) = &mut self.picker { pk.st.close_menu(); } self.draw_picker(); }
            return;
        }
        // (Wallhaven: what's typed in its search; Escape stops typing, then goes back)
        if let Some(pk) = &mut self.picker {
            if pk.st.online {
                if let Some(tx) = &mut pk.st.wh_typing {
                    match e.keysym {
                        // (Escape or Enter: done typing, and what's in the box is the search, even
                        // nothing: emptied, everything shows again)
                        Keysym::Escape | Keysym::Return | Keysym::KP_Enter => { typed::unselect(); self.picker_query(true); }
                        // (the keys every field has: Ctrl+A, C, X, V, Ctrl+Backspace…)
                        _ => match typed::edit(tx, e.keysym, e.utf8.as_deref(), self.ctrl, self.mods4[3], None, 200) {
                            typed::Edit::Changed => self.picker_query_soon(),
                            typed::Edit::Handled => {}
                            typed::Edit::None => return,
                        },
                    }
                    self.draw_picker();
                    return;
                }
                match e.keysym {
                    Keysym::Escape if pk.st.ws_warn => { self.leave_online(); self.draw_picker(); return; }
                    _ if pk.st.ws_warn => return,
                    Keysym::Escape if pk.st.side_on(2) => { pk.st.side_close(); }
                    // (Ctrl+V with nothing typed yet: a search of what's pasted)
                    Keysym::v | Keysym::V if self.ctrl => {
                        let mut tx = String::new();
                        if typed::edit(&mut tx, e.keysym, None, true, false, None, 200) != typed::Edit::Changed { return; }
                        pk.st.wh_typing = Some(tx);
                        self.picker_query_soon();
                    }
                    Keysym::Escape if pk.st.ws_filters => { pk.st.ws_filters = false; self.ws_search(|_| {}); self.draw_picker(); return; }
                    Keysym::Escape => { self.leave_online(); }
                    _ => match e.utf8.as_deref() { Some(c) if !c.chars().any(|c| c.is_control()) && !c.is_empty() => { pk.st.wh_typing = Some(c.to_string()); } _ => return },
                }
                self.draw_picker();
                return;
            }
        }
        // (an arrow in the coverflow: a step now, then quicker and quicker steps while it's held)
        if matches!(e.keysym, Keysym::Left | Keysym::Right) && self.picker.as_ref().is_some_and(|p| p.st.tab == 0 && p.st.flow) {
            let dir = if e.keysym == Keysym::Left { -1 } else { 1 };
            let Some(pk) = &mut self.picker else { return };
            if pk.hold.is_some_and(|h| h.0 == dir) { return; }
            pk.hold_gen += 1;
            let g = pk.hold_gen;
            pk.hold = Some((dir, Instant::now(), g));
            pk.st.go(dir, speed);
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(300)), move |_, _, app: &mut App| {
                match app.picker_hold_tick(g) { Some(d) => TimeoutAction::ToDuration(d), None => TimeoutAction::Drop }
            });
            self.draw_picker();
            return;
        }
        let Some(pk) = &mut self.picker else { return };
        let st = &mut pk.st;
        let flow = st.tab == 0 && st.flow;
        let n = st.of(st.tab).len();
        let cols: usize = match st.tab { 1 => 3, 2 => 4, _ => 5 };
        let tab = st.tab;
        match e.keysym {
            // (the gear's menu open: that closes first)
            Keysym::Escape if st.side_on(1) => { st.side_close(); self.draw_picker(); return; }
            Keysym::Escape => { self.close_picker(); return; }
            Keysym::Return | Keysym::KP_Enter => { if let Some(i) = st.chosen() { self.pick_wall(i, false); } return; }
            Keysym::Tab => { let t = (st.tab + 1) % 3; st.set_tab(t, speed); settings::write("wallpaper.tab", ["pictures", "live", "favs"][t].into()); }
            Keysym::s | Keysym::S => { if let Some(i) = st.chosen() { self.picker_fav(i); } }
            Keysym::Left if flow => st.go(-1, speed),
            Keysym::Right if flow => st.go(1, speed),
            Keysym::Left | Keysym::Right | Keysym::Up | Keysym::Down if !flow && n > 0 => {
                let c = st.sel[tab].min(n - 1);
                st.sel[tab] = match e.keysym { Keysym::Left => c.saturating_sub(1), Keysym::Right => (c + 1).min(n - 1), Keysym::Up => c.saturating_sub(cols), _ => (c + cols).min(n - 1) };
                st.keyed = true;
            }
            _ => return,
        }
        self.draw_picker();
    }

    // ── a tray app's menu ──

    fn open_menu(&mut self, key: String, entries: Vec<tray::Entry>) {
        if entries.is_empty() || self.lock.is_some() { return; }
        self.menu = None;
        self.menu_list = None;
        // under the icon clicked (kept on the screen)
        let (output, cx) = match &self.menu_at {
            Some((output, x)) => (output.clone(), *x),
            None => match self.focused_output() { Some(output) => (output, 0.0), None => return },
        };
        let p = self.drop_panel(&output, cx, "monolith-native-menu", (menu::W, menu::height(&entries)));
        self.menu = Some(MenuWin { p, key, entries, rows: Vec::new(), hover: None });
    }

    /// the desktop's menu (a right click on the wallpaper, as the shell's wall/DesktopMenu): where
    /// the click was (logical, on `output`), kept on the screen
    /// `widget`: the widget right-clicked (its place among the ones shown): its own menu, its name
    /// over its looks, then Move & resize, Add a widget and Remove (the shell's DesktopMenu "on a
    /// widget")
    fn open_desk_menu(&mut self, output: &wl_output::WlOutput, x: f64, y: f64, widget: Option<usize>) {
        if self.lock.is_some() { return; }
        let Some(b) = self.bars.iter().find(|b| &b.output == output) else { return };
        let name = b.name.clone();
        let screen = b.wall.size;
        let night = settings::get("nightlight.enabled").as_bool() == Some(true);
        let e = |id: i32, label: &str| tray::Entry { id, label: label.into(), enabled: true, separator: false, toggle: None, depth: 0 };
        let t = |id: i32, label: &str, on: bool| tray::Entry { id, label: label.into(), enabled: true, separator: false, toggle: Some(on), depth: 0 };
        let sep = || tray::Entry { id: 0, label: String::new(), enabled: false, separator: true, toggle: None, depth: 0 };
        let wspec = widget.and_then(|i| self.widgets.get(i)).map(|w| w.spec.clone()).filter(|sp| !sp.id.is_empty());
        let (key, entries) = match &wspec {
            Some(sp) => {
                let off = |id: i32, label: String| tray::Entry { id, label, enabled: false, separator: false, toggle: None, depth: 0 };
                let (tn, icon) = wspec::type_name(&sp.kind);
                let mut v = vec![off(menu::W_HEAD, format!("{icon}\u{1f}{tn}"))];
                let looks = wspec::faces(&sp.kind);
                if looks.len() > 1 {
                    // (its look in a box that opens the list of them, not the whole list down the menu)
                    v.push(off(menu::W_LABEL, "Style".into()));
                    let now = wspec::face_id(&sp.kind, &sp.face);
                    v.push(t(menu::W_STYLE, looks.iter().find(|l| l.0 == now).map_or("Default", |l| l.1), false));
                }
                v.extend([sep(), e(menu::W_MOVE, "Move & resize"), e(menu::W_ADD, "Add a widget"), e(menu::W_REMOVE, "Remove this widget")]);
                (format!("wmenu:{}", sp.id), v)
            }
            None => (format!("desk:{name}"), Vec::new()),
        };
        let size0 = (menu::W, if entries.is_empty() { 0 } else { menu::desk_height(&entries) });
        // (the same menu asked for where it already is, a second right click on the spot: it stays.
        // It was closed and opened again, dropping in anew each time)
        if let Some(m) = self.menu.as_ref().filter(|m| m.p.closing.is_none() && m.key == key) {
            if let Some(&(l, tp)) = self.glass_at.get(&m.p.layer.wl_surface().id()) {
                let h = m.p.size.1 as i32;
                let left = (x.round() as i32).clamp(8, (screen.0 as i32 - menu::W as i32 - 8).max(8));
                let top = (y.round() as i32).clamp(8, (screen.1 as i32 - h - 8).max(8));
                if (l - left).abs() <= 12 && (tp - top).abs() <= 12 { return; }
            }
        }
        let _ = size0;
        self.close_menus();
        // (its switches and the two things done at once as a row of tiles (menu.rs), then the
        // places it opens)
        let entries = if !entries.is_empty() { entries } else {
            let mut all = vec![t(menu::NIGHT, "Night light", night), t(menu::AWAKE, "Stay awake", self.awake), e(menu::LOCK, "Lock"), e(menu::RESTART, "Restart Monolith"), sep()];
            // (Desktop mode, the icons' screen: a folder made here, the icons put in order)
            all.extend(self.icon_desk_rows(output, x, y));
            all.extend([e(1, "Change wallpaper"), e(3, "Edit widgets"), sep(), e(10, "Displays"), e(6, "Theme"), e(7, "Settings")]);
            all
        };
        let size = (menu::W, menu::desk_height(&entries));
        let left = (x.round() as i32).clamp(8, (screen.0 as i32 - size.0 as i32 - 8).max(8));
        let top = (y.round() as i32).clamp(8, (screen.1 as i32 - size.1 as i32 - 8).max(8));
        let mut p = self.make_panel(output, "monolith-native-menu", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::OnDemand);
        p.layer.set_exclusive_zone(-1);
        p.anim = draw::Anim::Drop;
        p.layer.set_margin(top, 0, 0, left);
        self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
        p.layer.commit();
        self.menu = Some(MenuWin { p, key, entries, rows: Vec::new(), hover: None });
    }

    /// A right click on an app of the dock or the taskbar: its menu, beside it. A new window, the
    /// app's own actions (its desktop file's: a browser's private window…), pinned or not, and
    /// its windows closed. (There was none: a right click there did nothing.) Whether it opened
    fn open_app_menu(&mut self, sid: &wayland_client::backend::ObjectId, x: f64, y: f64) -> bool {
        if self.lock.is_some() || self.task_edit { return false; }
        let Some(b) = self.bars.iter().find(|b| b.layer.wl_surface().id() == *sid || b.dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == *sid)) else { return false };
        let dock = b.dock.as_ref().filter(|d| d.layer.wl_surface().id() == *sid);
        let hits = match dock { Some(d) => &d.hits, None => &b.hits };
        let Some(k) = hits.iter().find_map(|(a, z, h)| match h { desk::Hit::App(k) if x >= *a && x <= *z => Some(*k), _ => None }) else { return false };
        let Some(app) = self.bottom().apps.get(k).cloned() else { return false };
        let output = b.output.clone();
        let (sw, sh) = (b.wall.size.0 as f64, b.wall.size.1 as f64);
        // (where the pointer is on the screen, the edge the dock or taskbar is at, and where its
        // side towards the screen is: the menu stands just off it. A dock at a side: its pointer
        // comes turned, along it first)
        let (px, py, edge, face) = match dock {
            Some(d) => {
                let (dw, dh) = (d.size.0 as f64, d.size.1 as f64);
                match self.dock_spec.edge.as_str() {
                    "top" => ((sw - dw) / 2.0 + x, y, "top", dh),
                    "left" => (y, (sh - dh) / 2.0 + x, "left", dw),
                    "right" => (sw - dw + y, (sh - dh) / 2.0 + x, "right", sw - dw),
                    _ => ((sw - dw) / 2.0 + x, sh - dh + y, "bottom", sh - dh),
                }
            }
            None => {
                // (a bar down a side: its pointer comes turned too)
                let Some(sp) = &self.island else { return false };
                let r = sp.place(sw as f32, sh as f32, b.width as f32).map(|v| v as f64);
                match sp.edge() {
                    "bottom" => (r[0] + x, r[1] + y, "bottom", r[1]),
                    "left" => (r[0] + y, r[1] + x, "left", r[0] + r[2]),
                    "right" => (r[0] + y, r[1] + x, "right", r[0]),
                    _ => (r[0] + x, r[1] + y, "top", r[1] + r[3]),
                }
            }
        };
        let pinned = self.pinned.iter().any(|(id, _)| deskwin::DeskWin::same_app(id, &app.id));
        let file = launcher::desktop_file(&app.id);
        let name = self.app_names.iter().find(|(k, _)| file.as_ref().is_some_and(|f| f.0.eq_ignore_ascii_case(k)) || deskwin::DeskWin::same_app(k, &app.id)).map(|(_, n)| n.clone()).unwrap_or_else(|| app.id.clone());
        let acts = file.as_ref().map(|f| launcher::actions(&f.1)).unwrap_or_default();
        let wins = self.niri.windows_of(&app.id);
        let e = |id: i32, label: &str| tray::Entry { id, label: label.into(), enabled: true, separator: false, toggle: None, depth: 0 };
        let sep = || tray::Entry { id: 0, label: String::new(), enabled: false, separator: true, toggle: None, depth: 0 };
        let mut entries = vec![tray::Entry { id: menu::W_HEAD, label: format!("app:{}\t{}\u{1f}{name}", app.icon, app.id), enabled: false, separator: false, toggle: None, depth: 0 }];
        // (the app's own word for a new window where it has one; ours otherwise)
        let own_new = acts.iter().any(|(n, _)| { let n = n.to_lowercase(); n == "new window" || n == "open a new window" || n == "open new window" });
        if !own_new { entries.push(e(menu::A_NEW, if wins.is_empty() { "Open" } else { "New window" })); }
        for (i, (n, _)) in acts.iter().enumerate() { entries.push(e(menu::A_ACT + i as i32, n)); }
        entries.push(sep());
        entries.push(if pinned { e(menu::A_UNPIN, "Unpin") } else { e(menu::A_PIN, "Pin") });
        if !wins.is_empty() { entries.push(e(menu::A_CLOSE, &if wins.len() > 1 { format!("Close {} windows", wins.len()) } else { "Close window".to_string() })); }
        let key = format!("app:{}", app.id);
        // (the same app's menu asked for again: it goes, as a second click on a tray icon does)
        if self.menu.as_ref().is_some_and(|m| m.p.closing.is_none() && m.key == key) { self.close_menu(); return true; }
        self.close_menus();
        let size = (menu::W, menu::desk_height(&entries));
        let (mw, mh) = (size.0 as f64, size.1 as f64);
        let (left, top) = match edge {
            "top" => (px - mw / 2.0, face + 8.0),
            "left" => (face + 8.0, py - mh / 2.0),
            "right" => (face - mw - 8.0, py - mh / 2.0),
            _ => (px - mw / 2.0, face - mh - 8.0),
        };
        let left = (left.round() as i32).clamp(8, (sw as i32 - size.0 as i32 - 8).max(8));
        let top = (top.round() as i32).clamp(8, (sh as i32 - size.1 as i32 - 8).max(8));
        let mut p = self.make_panel(&output, "monolith-native-menu", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::OnDemand);
        p.layer.set_exclusive_zone(-1);
        p.anim = draw::Anim::Drop;
        p.layer.set_margin(top, 0, 0, left);
        self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
        p.layer.commit();
        self.app_menu = Some(AppMenu { id: app.id.clone(), desktop: file.map(|f| f.0), name, icon: app.icon.clone(), actions: acts.into_iter().map(|a| a.1).collect(), wins });
        self.menu = Some(MenuWin { p, key, entries, rows: Vec::new(), hover: None });
        true
    }

    /// an entry of an app's menu picked
    fn app_menu_pick(&mut self, id: i32) {
        let Some(a) = self.app_menu.take() else { return };
        match id {
            menu::A_NEW => { if !a.desktop.as_ref().is_some_and(|d| launcher::start(d)) { launcher::start(&a.id); } }
            menu::A_PIN => {
                let pin_id = a.desktop.clone().unwrap_or_else(|| a.id.clone());
                pinned_edit(|l| l.push(serde_json::json!({ "id": pin_id, "name": a.name, "icon": a.icon })));
                self.reload_pinned();
            }
            menu::A_UNPIN => {
                pinned_edit(|l| l.retain(|p| !p["id"].as_str().is_some_and(|i| deskwin::DeskWin::same_app(i, &a.id))));
                self.reload_pinned();
            }
            menu::A_CLOSE => {
                for w in &a.wins {
                    if hypr::here() { hypr::close_window(*w); }
                    else if mango::here() { mango::close_window(*w); }
                    else { let _ = std::process::Command::new("niri").args(["msg", "action", "close-window", "--id", &w.to_string()]).spawn(); }
                }
            }
            k if k >= menu::A_ACT => { if let Some(exec) = a.actions.get((k - menu::A_ACT) as usize) { launcher::run_exec(exec); } }
            _ => {}
        }
    }

    /// an entry of a widget's own menu picked (`item`: the widget's id in widgets.items)
    fn widget_menu_pick(&mut self, item: &str, id: i32) {
        let mut items = prefs::load()["widgets"]["items"].as_array().cloned().unwrap_or_default();
        let Some(at) = items.iter().position(|i| i["id"].as_str() == Some(item)) else { return };
        match id {
            menu::W_MOVE => {
                if self.widedit.as_ref().is_none_or(|w| w.closing) { self.start_widedit(false); }
                // (on that widget's screen, with it chosen)
                if let Some(we) = &mut self.widedit { we.e.selected = Some(at); let sc = we.e.screen_of(at); we.e.focused = sc; }
                self.widedit_dirty(None);
            }
            menu::W_ADD => { if self.widedit.as_ref().is_none_or(|w| w.closing) { self.start_widedit(false); } }
            menu::W_REMOVE => { items.remove(at); settings::write("widgets.items", serde_json::Value::Array(items)); self.widget_specs.clear(); self.place_widgets(); self.draw_widgets(); }
            k if k >= menu::W_LOOK => {
                let kind = items[at]["type"].as_str().unwrap_or("").to_string();
                let looks = wspec::faces(&kind);
                let Some((face, _)) = looks.get((k - menu::W_LOOK) as usize) else { return };
                // (its own size to start with when the look has one, else its size kept inside the look's shape)
                let (w, h) = match wspec::face_of(&kind, face).and_then(|f| f.size) { Some(_) => wspec::default_size(&kind, face), None => { let (w, h) = wspec::size(&items[at]); wspec::clamp(&kind, face, w, h) } };
                items[at]["face"] = (*face).into();
                items[at]["w"] = (w as u32).into(); items[at]["h"] = (h as u32).into();
                settings::write("widgets.items", serde_json::Value::Array(items));
                self.widget_specs.clear(); self.place_widgets(); self.draw_widgets();
            }
            _ => {}
        }
    }

    /// an entry of the desktop's menu picked
    fn desk_menu_pick(&mut self, screen: &str, id: i32) {
        let Some(out) = self.bars.iter().find(|b| b.name == screen).map(|b| b.output.clone()) else { return };
        match id {
            1 => self.toggle_picker(&out),
            3 => self.start_widedit(false),
            10 => self.open_settings(&out, "display"),
            4 => { nightlight::NightLight::toggle(); self.redraw_bars(); }
            5 => { self.awake = !self.awake; self.setup_idle(); self.redraw_bars(); }
            6 => self.open_settings(&out, "style"),
            7 => self.open_settings(&out, ""),
            8 => self.lock_now(),
            9 => { let _ = std::process::Command::new("monolith").arg("restart").spawn().map(|mut c| std::thread::spawn(move || { let _ = c.wait(); })); }
            menu::I_NEW_FOLDER | menu::I_FOLDER | menu::I_SORT => self.icon_menu_pick(id),
            _ => {}
        }
    }

    fn close_menu(&mut self) {
        self.close_look_list();
        if let Some(m) = &mut self.menu { if m.p.closing.is_none() { m.p.closing = Some(Instant::now()); self.draw_menu(); } }
    }

    /// the list of looks shut (its box in the menu as it was)
    fn close_look_list(&mut self) {
        let Some(l) = &mut self.menu_list else { return };
        if l.p.closing.is_none() { l.p.closing = Some(Instant::now()); self.draw_menu_win(true); }
        if let Some(m) = &mut self.menu { if let Some(e) = m.entries.iter_mut().find(|e| e.id == menu::W_STYLE) { if e.toggle == Some(true) { e.toggle = Some(false); self.draw_menu(); } } }
    }

    /// a widget's menu's Style box pressed: the list of its looks drops out of it (under it, or
    /// over it where there's no room), or shuts when it's open
    fn toggle_look_list(&mut self) {
        if self.menu_list.as_ref().is_some_and(|l| l.p.closing.is_none()) { self.close_look_list(); return; }
        self.menu_list = None;
        let Some(m) = &self.menu else { return };
        let Some(item) = m.key.strip_prefix("wmenu:").map(String::from) else { return };
        let items = prefs::load()["widgets"]["items"].as_array().cloned().unwrap_or_default();
        let Some(it) = items.iter().find(|i| i["id"].as_str() == Some(item.as_str())) else { return };
        let kind = it["type"].as_str().unwrap_or("").to_string();
        let now = wspec::face_id(&kind, it["face"].as_str().unwrap_or(""));
        let entries: Vec<tray::Entry> = wspec::faces(&kind).iter().enumerate().map(|(k, (id, label))| tray::Entry { id: menu::W_LOOK + k as i32, label: (*label).into(), enabled: true, separator: false, toggle: Some(*id == now), depth: 0 }).collect();
        let Some(&(left, top)) = self.glass_at.get(&m.p.layer.wl_surface().id()) else { return };
        let Some(field) = m.rows.iter().find(|r| m.entries.get(r.4).is_some_and(|e| e.id == menu::W_STYLE)).copied() else { return };
        let output = m.p.output.clone();
        let screen = self.bars.iter().find(|b| b.output == output).map(|b| b.wall.size).unwrap_or((1920, 1080));
        let size = (field.2.round() as u32, menu::list_height(entries.len()).min(screen.1.saturating_sub(16)));
        let x = left + field.0.round() as i32;
        let (under, over) = (top + (field.1 + field.3).round() as i32 + 4, top + field.1.round() as i32 - 4 - size.1 as i32);
        let up = under + size.1 as i32 > screen.1 as i32 - 8 && over >= 8;
        let y = if up { over } else { under.min(screen.1 as i32 - size.1 as i32 - 8).max(8) };
        let mut p = self.make_panel(&output, "monolith-native-menu", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::None);
        p.layer.set_exclusive_zone(-1);
        // (out of its box: down from it, or up)
        if !matches!(p.anim, draw::Anim::Fx(_)) { p.anim = if up { draw::Anim::Slide } else { draw::Anim::Drop }; }
        p.layer.set_margin(y, 0, 0, x);
        self.glass_at.insert(p.layer.wl_surface().id(), (x, y));
        p.layer.commit();
        self.menu_list = Some(MenuWin { p, key: format!("wlook:{item}"), entries, rows: Vec::new(), hover: None });
        if let Some(m) = &mut self.menu { if let Some(e) = m.entries.iter_mut().find(|e| e.id == menu::W_STYLE) { e.toggle = Some(true); } }
        self.draw_menu();
    }

    /// a look picked in the list: the widget takes it, the list shuts, the menu stays (its box
    /// says the new one), as the shell's did
    fn look_list_pick(&mut self, i: usize) {
        let Some((key, id, label)) = self.menu_list.as_ref().and_then(|l| l.entries.get(i).map(|e| (l.key.clone(), e.id, e.label.clone()))) else { return };
        if let Some(m) = &mut self.menu { if let Some(e) = m.entries.iter_mut().find(|e| e.id == menu::W_STYLE) { e.label = label; } }
        // (the list lay over the menu's rows: a second click meant for it isn't one on Remove)
        self.menu_guard = Instant::now();
        self.close_look_list();
        self.widget_menu_pick(&key["wlook:".len()..], id);
    }

    fn draw_menu(&mut self) { self.draw_menu_win(false) }
    /// a menu drawn: the tray's, the desktop's, a widget's (`list`: its list of looks)
    fn draw_menu_win(&mut self, list: bool) {
        let _prof = prof::Span::new("draw_menu");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = (if list { &self.menu_list } else { &self.menu }).as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let slot = if list { &mut self.menu_list } else { &mut self.menu };
        let Some(m) = slot else { return };
        if !m.p.configured { return; }
        m.p.first_draw();
        let progress = m.p.progress(120.0, 90.0);
        if m.p.closing.is_some() && progress <= 0.0 { m.p.gone(); *slot = None; if !list { self.menu_list = None; } return; }
        let sc = m.p.scale;
        let (w, h) = (m.p.size.0 as i32 * sc, m.p.size.1 as i32 * sc);
        let fx_anim = m.p.anim; let fade_a = m.p.alpha(); blur_follow(&mut m.p, &self.compositor, progress, fade_a, fx_anim);
        let Ok((buffer, canvas)) = m.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&m.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        m.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match m.p.fade.frame(canvas, w as usize, draw::fade_ms()) { Some(more) => { m.p.more = more; true } None => false };
        if still_mode == draw::Still::Use { if let Some(v) = &m.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, fx_anim, 1.0); } } else if fading {} else {
        let progress_now = progress;
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        m.rows = if list { menu::paint_list(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, &m.entries, m.hover) }
            else if m.key.starts_with("desk:") || m.key.starts_with("wmenu:") || m.key.starts_with("app:") || m.key.starts_with("icons:") { menu::paint_desk(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, &m.entries, m.hover) }
            else { menu::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, progress, &m.entries, m.hover) };
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if m.p.fresh == 2 { m.p.fresh = 0; m.p.opened = Instant::now(); } draw::still_apply(&v, canvas, w as u32, h as u32, progress_now, fade_a, fx_anim, 1.0); m.p.still = Some(v); m.p.fade.reset(); } else { m.p.still = None; if still_mode == draw::Still::Paint { m.p.more = m.p.fade.present(canvas, w as usize, m.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150), draw::fade_ms()); } }
        }
        let s = m.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if m.p.more || m.p.closing.is_some() || progress < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        let s = &s.clone();
        m.p.shadow_frame(None, m.p.beside_alpha(), &self.painter.colors);
        if buffer.attach_to(s).is_ok() { m.p.layer.commit(); }
    }

    /// the cursor's shape for a place on a surface (see pointer_frame)
    fn cursor_for(&mut self, id: &wayland_client::backend::ObjectId, x: f64, y: f64) {
        let Some(dev) = self.cursor_dev.clone() else { return };
        let (xf, yf) = (x as f32, y as f32);
        let inb = |t: &(f32, f32, f32, f32)| xf >= t.0 && xf <= t.0 + t.2 && yf >= t.1 && yf <= t.1 + t.3;
        let on = |l: &LayerSurface| l.wl_surface().id() == *id;
        let hand = CursorShape::Pointer;
        let shape = if self.moving.as_ref().is_some_and(|m| m.5) { CursorShape::Grabbing }
        else if let Some(b) = self.bars.iter().find(|b| on(&b.layer)) { if b.hits.iter().any(|(a, z, _)| x >= *a && x <= *z) { hand } else { CursorShape::Default } }
        else if let Some(d) = self.bars.iter().find_map(|b| b.dock.as_ref().filter(|d| on(&d.layer))) {
            // (a dock along a side: its hits are along it)
            let along = if d.vert { y } else { x };
            if d.hits.iter().any(|(a, z, _)| along >= *a && along <= *z) { hand } else { CursorShape::Default }
        }
        else if let Some(m) = self.bars.iter().find_map(|b| b.minis.iter().find(|m| on(&m.layer))) { if m.hit(x, y).is_some() { hand } else { CursorShape::Default } }
        else if self.hub.as_ref().is_some_and(|h| on(&h.p.layer)) {
            let h = self.hub.as_ref().unwrap();
            let extra = h.net_hits.borrow().iter().any(|t| inb(&(t.0, t.1, t.2, t.3))) || h.tl_hits.borrow().iter().any(|t| inb(&(t.0, t.1, t.2, t.3)));
            if self.hub_hit(x, y).is_some() || extra { hand } else { CursorShape::Default }
        }
        else if self.launcher.as_ref().is_some_and(|l| on(&l.p.layer)) {
            if self.launcher.as_ref().is_some_and(|l| l.rows.iter().any(|r| inb(&(r.0, r.1, r.2, r.3)))) { hand }
            else if self.launcher.as_ref().is_some_and(|l| l.start.is_none()) && (12.0..=70.0).contains(&yf) { CursorShape::Text } else { CursorShape::Default }
        }
        else if self.settings_win.as_ref().is_some_and(|w| on(&w.p.layer)) {
            match self.settings_hit(x, y) {
                Some(prefs::Hit::Field(_)) | Some(prefs::Hit::Search) => CursorShape::Text,
                Some(prefs::Hit::Over(_)) | None => CursorShape::Default,
                Some(_) => hand,
            }
        }
        else if self.sound.as_ref().is_some_and(|n| on(&n.p.layer) && n.hits.iter().any(|t| inb(&(t.0, t.1, t.2, t.3)))) { hand }
        else if self.sysdrop.as_ref().is_some_and(|n| on(&n.p.layer) && n.hits.iter().any(|t| inb(&(t.0, t.1, t.2, t.3)))) { hand }
        else if self.notelist.as_ref().is_some_and(|n| on(&n.p.layer) && n.hits.iter().any(|t| inb(&(t.0, t.1, t.2, t.3)))) { hand }
        else if self.peek.as_ref().is_some_and(|n| on(&n.p.layer)) { if self.peek_hit(x, y).is_some() { hand } else { CursorShape::Default } }
        else if self.menu.as_ref().is_some_and(|m| on(&m.p.layer)) { if self.menu_row(x, y).is_some() { hand } else { CursorShape::Default } }
        else if let Some(l) = self.menu_list.as_ref().filter(|m| on(&m.p.layer)) { if l.rows.iter().any(|r| inb(&(r.0, r.1, r.2, r.3))) { hand } else { CursorShape::Default } }
        else if self.picker.as_ref().is_some_and(|p| on(&p.p.layer) && p.hits.iter().any(|t| inb(&(t.0, t.1, t.2, t.3)))) { hand }
        else if self.appimg_win.as_ref().is_some_and(|w| on(&w.p.layer)) { if self.appimages_hit(x, y).is_some() { hand } else { CursorShape::Default } }
        else if self.dock_pick.as_ref().is_some_and(|w| on(&w.p.layer)) { if self.dock_pick_hit(x, y).is_some() { hand } else { CursorShape::Default } }
        else if self.popups.as_ref().is_some_and(|p| on(&p.layer)) { if self.popup_hit(x, y).is_some() { hand } else { CursorShape::Default } }
        else if let Some(w) = self.widgets.iter().find(|w| on(&w.layer)) { let (x, y) = w.own(x, y); if w.buttons.iter().any(|b| (x as f32) >= b.0 && (x as f32) <= b.0 + b.2 && (y as f32) >= b.1 && (y as f32) <= b.1 + b.3) { hand } else { CursorShape::Default } }
        else { CursorShape::Default };
        if self.cursor_now != Some(shape) { dev.set_shape(self.cursor_serial, shape); self.cursor_now = Some(shape); }
    }

    fn menu_row(&self, x: f64, y: f64) -> Option<usize> {
        let m = self.menu.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        // (a tray menu's rows run its whole width; the desktop's tiles stand side by side)
        let side = m.key.starts_with("desk:") || m.key.starts_with("wmenu:") || m.key.starts_with("app:");
        m.rows.iter().find(|r| y >= r.1 && y <= r.1 + r.3 && (!side || (x >= r.0 && x <= r.0 + r.2))).map(|r| r.4)
    }

    /// a tray icon clicked (left: the app, right: its menu)
    /// where a tray app's menu opens: under the middle of its icon on this bar (the bar is centred
    /// on its screen). Set on every click: a left click on an app that's only a menu opens it too,
    /// and with nothing set the menu went to the screen's top left corner
    fn tray_menu_at(&mut self, id: &wayland_client::backend::ObjectId, i: usize, x: f64) {
        let Some(k) = self.bars.iter().position(|b| b.layer.wl_surface().id() == *id) else { return };
        let b = &self.bars[k];
        let mid = b.hits.iter().find(|t| t.2 == desk::Hit::Tray(i)).map_or(x, |(a, z, _)| (a + z) / 2.0);
        // (a bar down a side: the menu beside it, where the press said: drop_from)
        self.menu_at = Some((b.output.clone(), if self.island.as_ref().is_some_and(|s| s.side != 0) { 0.0 } else { self.bar_along(k, mid) }));
    }

    fn tray_click(&mut self, i: usize, right: bool, x: f64, y: f64) {
        let shown: Vec<&tray::Item> = self.tray.iter().filter(|t| !t.passive).collect();
        let (Some(it), Some(tx)) = (shown.get(i), &self.tray_ev) else { return };
        let key = it.key.clone();
        let _ = tx.send(if right { tray::Ev::OpenMenu { key } } else { tray::Ev::Activate { key, x: x as i32, y: y as i32 } });
    }

    // ── the launcher ──

    fn toggle_launcher(&mut self, output: &wl_output::WlOutput, kind: launcher::Kind) {
        // (the same list again closes it; another one takes its place)
        if self.launcher.as_ref().is_some_and(|l| l.p.closing.is_none() && l.kind == kind) { self.close_launcher(); return; }
        // (another list of it open: that one turns into this one; kept on screen as it is until
        // the journey's surface is over it)
        self.morph_begin("");
        if let Some(mut l) = self.launcher.take() {
            if l.p.morph == 1 { if let Some(mut o) = self.launcher_old.replace(l) { o.p.gone(); } } else { l.p.gone(); }
        }
        self.close_others("launcher");
        sounds::play("open");
        self.painter.emoji_font(kind == launcher::Kind::Emoji);
        let mut apps = launcher::load(kind);
        let mut results = launcher::search(&apps, "");
        // (Desktop mode: the start menu, over the taskbar)
        // (the start menu on every screen, one with the bar off too, bar.hiddenScreens: the same
        // menu everywhere)
        let bar_here = self.bars.iter().find(|b| &b.output == output).is_none_or(|b| !b.hidden);
        let start = (kind == launcher::Kind::Apps && startmenu::wanted()).then(|| startmenu::Start::new(&apps));
        // (the apps as the shell's search page: in their order, hidden ones left out, its own size)
        let lay = (kind == launcher::Kind::Apps && start.is_none()).then(|| { launcher::rank_apps(&mut apps); results = launcher::search(&apps, ""); launcher::Lay::new(&apps) });
        let size = lay.as_ref().map_or((launcher::W, launcher::H), |l| (l.w, l.h));
        let p = match &start {
            Some(st) => {
                // (just off the taskbar, at its edge: over one along the bottom, under one along the
                // top, beside one down a side)
                let (edge, keeps, room) = self.island.as_ref().map_or(("bottom", true, 0), |s| (s.edge(), s.show != "edge" && s.show != "dodge", s.reserve()));
                let anchor = match edge { "top" => Anchor::TOP, "left" => Anchor::LEFT, "right" => Anchor::RIGHT, _ => Anchor::BOTTOM };
                let mut p = self.make_panel(output, "monolith-native-launcher", Layer::Overlay, anchor, st.size(), (0, 0), KeyboardInteractivity::Exclusive);
                // (the start menu comes out of the taskbar, as it did)
                p.anim = match edge { "top" => draw::Anim::Drop, "bottom" => draw::Anim::Rise, _ => draw::Anim::Pop };
                // (the margin counts from the room the taskbar keeps; one that keeps none (it
                // hides, or dodges windows) is stepped over, or the menu lay on top of it)
                // (no taskbar on this screen at all: as far from the screen's edge as it is from
                // the taskbar elsewhere, not floating over room nothing's in)
                let m = 14 + if keeps || !bar_here { 0 } else { room };
                match edge { "top" => p.layer.set_margin(m, 0, 0, 0), "left" => p.layer.set_margin(0, 0, 0, m), "right" => p.layer.set_margin(0, m, 0, 0), _ => p.layer.set_margin(0, 0, m, 0) }
                p.layer.commit();
                p
            }
            None => {
                // (in the middle, or where you dragged it to: menus.moved.<its name>)
                let screen = self.bars.iter().find(|b| &b.output == output).map(|b| b.wall.size).unwrap_or((0, 0));
                if screen.0 > 0 {
                    let p = self.make_panel(output, "monolith-native-launcher", Layer::Overlay, Anchor::TOP | Anchor::LEFT, size, (0, 0), KeyboardInteractivity::Exclusive);
                    p.layer.set_exclusive_zone(-1);
                    // (each list its own place, as each was its own menu)
                    let page = match kind { launcher::Kind::Clipboard => "clipboard", launcher::Kind::Emoji => "emoji", launcher::Kind::Keys => "keys", launcher::Kind::Windows => "windows", launcher::Kind::Power => "power", _ => "search" };
                    let (top, left) = menu_place(screen, size, page, (0, 0));
                    p.layer.set_margin(top, 0, 0, left);
                    self.glass_at.insert(p.layer.wl_surface().id(), (left, top));
                    p.layer.commit();
                    p
                } else { self.make_panel(output, "monolith-native-launcher", Layer::Overlay, Anchor::empty(), size, (0, 0), KeyboardInteractivity::Exclusive) }
            }
        };
        let icons = icons::Icons::new(&self.painter.colors.text_hex);
        let base = apps.len();
        self.launcher = Some(LauncherWin { p, kind, icons, apps, results, query: String::new(), sel: 0, top: 0, glide: draw::Glide::default(), ptr: None, hover: None, rows: Vec::new(), start, lay, base, emojis: None, keyed: false });
        // (the apps' icons loaded a few at a time while it's open, 2 ms each 8 ms: scrolled to rows
        // not shown yet, their icons were read and drawn then, a 7-20 ms frame)
        if kind == launcher::Kind::Apps {
            let opened = self.launcher.as_ref().map(|l| l.p.opened);
            let mut next = 0usize;
            let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(120)), move |_, _, app: &mut App| {
                let Some(l) = app.launcher.as_mut().filter(|l| Some(l.p.opened) == opened && l.p.closing.is_none()) else { return calloop::timer::TimeoutAction::Drop };
                let px = (40.0 * l.p.scale as f32).round() as u32;
                let t0 = Instant::now();
                while next < l.apps.len() && t0.elapsed() < Duration::from_millis(2) {
                    let icon = l.apps[next].icon.clone();
                    if !icon.is_empty() { let _ = l.icons.get(&icon, px); }
                    next += 1;
                }
                if next < l.apps.len() { calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(8)) } else { calloop::timer::TimeoutAction::Drop }
            });
        }
    }

    fn close_launcher(&mut self) {
        if let Some(l) = &mut self.launcher {
            if l.p.closing.is_none() { l.p.closing = Some(Instant::now()); sounds::play("close"); self.draw_launcher(); }
        }
    }

    fn draw_launcher(&mut self) {
        let _prof = prof::Span::new("draw_launcher");
        if self.morph_has(self.launcher.as_ref().map(|l| &l.p)) { return; }
        if self.launcher.as_ref().is_some_and(|l| l.p.closing.is_none()) && self.carried(2) { return; }
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.launcher.as_ref().filter(|h| h.p.configured).map(|h| h.p.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let _glass = match self.launcher.as_ref() { Some(x) => self.glass_for(&x.p.output, self.glass_at.get(&x.p.layer.wl_surface().id()).copied(), x.p.size.0 as f32), None => finish::GlassCtx };
        let Some(l) = &mut self.launcher else { return };
        if !l.p.configured { return; }
        l.p.first_draw();
        let progress = l.p.progress(150.0, 110.0);
        if l.p.closing.is_some() && progress <= 0.0 {
            l.p.gone();
            self.launcher = None;
            self.painter.emoji_font(false);
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0); }
            return;
        }
        let sc = l.p.scale;
        let _ptr = draw::pointer_ctx(l.p.layer.wl_surface().id().protocol_id(), sc as f32, (0.0, 0.0));
        let (w, h) = (l.p.size.0 as i32 * sc, l.p.size.1 as i32 * sc);
        let fade_a = l.p.alpha(); { let anim = l.p.anim; blur_follow(&mut l.p, &self.compositor, progress, fade_a, anim); }
        let scan_live = finish::scan_live();
        let _lines_at = finish::scan_clock();
        let keep = l.p.scan_begin(self.scan_call) && scan_live;
        let Ok((buffer, canvas)) = l.p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let still_mode = draw::still_mode(&l.p.still, canvas.len(), progress, self.in_frame);
        // (open and something on it changed: a short fade there; its frames are that blend alone)
        l.p.more = false;
        let fading = still_mode == draw::Still::Paint && self.in_frame && match l.p.fade.frame(canvas, w as usize, draw::fade_ms()) { Some(more) => { l.p.more = more; true } None => false };
        let progress_now = progress;
        if still_mode == draw::Still::Use { if let Some(v) = &l.p.still { draw::still_apply(v, canvas, w as u32, h as u32, progress, fade_a, l.p.anim, sc as f32); } } else if fading {} else {
        let progress = if still_mode == draw::Still::Make { 1.0 } else { progress };
        let mut paint_rows = |canvas: &mut [u8]| match &l.start {
            Some(st) => {
                if l.glide.to.floor() as usize != l.top { l.glide.go(l.top as f32, l.glide.to.floor() as usize + 1 >= l.top && l.top + 1 >= l.glide.to.floor() as usize); }
                let view = startmenu::View { st, apps: &l.apps, results: &l.results, query: &l.query, sel: l.sel, top: l.top, top_f: l.glide.now(), hover: l.hover, avatar: self.avatar.as_ref() };
                startmenu::paint(&mut self.painter, &mut l.icons, canvas, w as u32, h as u32, sc as f32, progress, &view)
            }
            None => match &l.lay {
                Some(lay) => {
                    // (moved by the arrows or typing: it glides there; by the wheel, `glide` already has it)
                    if l.glide.to.floor() as usize != l.top { l.glide.go(l.top as f32, l.glide.to.floor() as usize + 1 >= l.top && l.top + 1 >= l.glide.to.floor() as usize); }
                    let view = launcher::AppsView { apps: &l.apps, results: &l.results, query: &l.query, sel: l.sel, keyed: l.keyed, top: l.top, top_f: l.glide.now(), hover: l.hover, lay };
                    launcher::paint_apps(&mut self.painter, &mut l.icons, canvas, w as u32, h as u32, sc as f32, progress, &view)
                }
                None => {
                    if l.glide.to.floor() as usize != l.top { l.glide.go(l.top as f32, l.glide.to.floor() as usize + 1 >= l.top && l.top + 1 >= l.glide.to.floor() as usize); }
                    let view = launcher::View { kind: l.kind, apps: &l.apps, results: &l.results, query: &l.query, sel: l.sel, top: l.top, top_f: l.glide.now(), hover: l.hover };
                    launcher::paint(&mut self.painter, &mut l.icons, canvas, w as u32, h as u32, sc as f32, progress, &view)
                }
            },
        };
        let rows = if keep && still_mode == draw::Still::Paint {
            // (left alone a moment, Cyberpunk's lines moving: kept, so they go on without all this)
            let mut kept = std::mem::take(&mut l.p.scan);
            let mut rows = Vec::new();
            kept.build(canvas, w as usize, |c| rows = paint_rows(c));
            l.p.scan = kept;
            rows
        } else {
            let rows = paint_rows(canvas);
            if still_mode == draw::Still::Paint { l.p.scan.still_same(canvas); }
            rows
        };
        l.rows = rows;
        if still_mode == draw::Still::Make { let v = canvas.to_vec(); if l.p.fresh == 2 { l.p.fresh = 0; l.p.opened = Instant::now(); } draw::still_apply(&v, canvas, w as u32, h as u32, progress_now, fade_a, l.p.anim, sc as f32); l.p.still = Some(v); l.p.fade.reset(); } else { l.p.still = None; if still_mode == draw::Still::Paint { l.p.more = l.p.fade.present(canvas, w as usize, !draw::no_fade() && (l.p.timing.0 > 0.0 && self.snap_at.elapsed() > Duration::from_millis(150)), draw::fade_ms()); } }
        }
        let s = l.p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        // (the list moved under the pointer: what it's over now is lit, next frame)
        if let Some((px, py)) = l.ptr {
            let (px, py) = (px as f32, py as f32);
            let under = l.rows.iter().find(|r| px >= r.0 && px <= r.0 + r.2 && py >= r.1 && py <= r.1 + r.3).map(|r| r.4);
            if under != l.hover && l.lay.is_some() && l.start.is_none() { l.hover = under; l.p.more = true; }
        }
        morph_feed(&mut self.morph, l.p.morph, l.p.still.as_ref(), canvas, w as usize, h as usize);
        if l.p.more || l.glide.moving() || l.p.closing.is_some() || progress < 1.0 || draw::jiggling() { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        // (nothing on it moves but Cyberpunk's lines: their next frame, scan_frame)
        else if scan_live { s.frame(&self.qh, ScanFrame(s.clone(), l.p.scan_turn)); }
        let s = &s.clone();
        l.p.shadow_frame(None, l.p.beside_alpha(), &self.painter.colors);
        let page_now = match l.kind { launcher::Kind::Clipboard => "clipboard", launcher::Kind::Windows => "windows", launcher::Kind::Keys => "keys", launcher::Kind::Apps => "search", _ => "" };
        let lw = l.p.size.0 as f32;
        l.p.tabs_frame(&mut self.painter, (0.0, 0.0, lw), page_now, l.p.beside_alpha());
        if buffer.attach_to(s).is_ok() { l.p.layer.commit(); }
    }

    /// a click in the start menu: an app started, or a rail button
    fn press_start(&mut self, i: usize) {
        let Some(l) = &self.launcher else { return };
        let out = l.p.output.clone();
        if i >= startmenu::RAIL_BASE {
            self.close_launcher();
            match i - startmenu::RAIL_BASE {
                0 => { let _ = std::process::Command::new("xdg-open").arg(std::env::var("HOME").unwrap_or_default()).spawn(); }
                1 => self.toggle_picker(&out),
                3 => self.open_settings(&out, ""),
                10 => self.open_settings(&out, "general"),
                4 => self.toggle_launcher(&out, launcher::Kind::Power),
                _ => {}
            }
            return;
        }
        let i = if i >= startmenu::FAV_BASE { i - startmenu::FAV_BASE } else { i };
        let lock = l.apps.get(i).is_some_and(launcher::launch);
        self.close_launcher();
        if lock { self.lock_now(); }
    }

    /// a category tab picked in the launcher: its apps (the field cleared: the tabs are for browsing)
    fn launcher_cat(&mut self, to: usize) {
        let Some(l) = &mut self.launcher else { return };
        let Some(y) = &mut l.lay else { return };
        if to >= y.cats.len() { return; }
        y.cat = to;
        l.query.clear();
        l.results = launcher::query_apps(&mut l.apps, l.base, &mut l.emojis, "");
        if let Some(y) = &l.lay { y.in_cat(&mut l.results); }
        l.sel = 0; l.top = 0; l.keyed = false;
        l.glide = draw::Glide::default();
        self.draw_launcher();
    }

    fn launcher_key(&mut self, e: &KeyEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let mut changed = false;
        let Some(l) = &mut self.launcher else { return };
        if l.p.closing.is_some() { return; }
        key_sound(e, self.mods4[0] || self.mods4[1]);
        // (Alt+← / →: the category tabs, Search → Category tabs)
        if self.mods4[2] && matches!(e.keysym, Keysym::Left | Keysym::Right) && l.lay.as_ref().is_some_and(|y| y.cats.len() > 1) {
            let n = l.lay.as_ref().map_or(1, |y| y.cats.len());
            let now = l.lay.as_ref().map_or(0, |y| y.cat);
            let to = if e.keysym == Keysym::Right { (now + 1) % n } else { (now + n - 1) % n };
            self.launcher_cat(to);
            return;
        }
        match e.keysym {
            Keysym::Escape => { self.close_launcher(); return; }
            Keysym::Return | Keysym::KP_Enter => {
                if l.start.is_some() && l.query.is_empty() { return; }
                if self.pin_pick { let e = l.results.get(l.sel).map(|&i| l.apps[i].clone()); self.close_launcher(); if let Some(e) = e { self.pin_entry(&e); } return; }
                let lock = l.results.get(l.sel).is_some_and(|&i| { if l.lay.is_some() { launcher::count_launch(&l.apps[i]); } launcher::launch(&l.apps[i]) });
                self.close_launcher();
                if lock { self.lock_now(); }
                return;
            }
            // (the grid: the arrows move in it, a row up or down by its columns)
            Keysym::Left if l.lay.as_ref().is_some_and(|y| y.grid) && l.query.trim().is_empty() => { l.keyed = true; l.sel = l.sel.saturating_sub(1); }
            Keysym::Right if l.lay.as_ref().is_some_and(|y| y.grid) && l.query.trim().is_empty() => { l.keyed = true; l.sel = (l.sel + 1).min(l.results.len().saturating_sub(1)); }
            Keysym::Down if l.lay.as_ref().is_some_and(|y| y.grid) && l.query.trim().is_empty() => { let c = l.lay.as_ref().map_or(1, |y| y.cols); if l.keyed { l.sel = (l.sel + c).min(l.results.len().saturating_sub(1)); } l.keyed = true; }
            Keysym::Up if l.lay.as_ref().is_some_and(|y| y.grid) && l.query.trim().is_empty() => { let c = l.lay.as_ref().map_or(1, |y| y.cols); l.keyed = true; l.sel = l.sel.saturating_sub(c); }
            Keysym::Down | Keysym::Tab => l.sel = (l.sel + 1).min(l.results.len().saturating_sub(1)),
            Keysym::Up | Keysym::ISO_Left_Tab => l.sel = l.sel.saturating_sub(1),
            // (typing, and select all / copy / paste / delete as in any field)
            _ => match typed::edit(&mut l.query, e.keysym, e.utf8.as_deref(), ctrl, shift, None, 400) {
                typed::Edit::None => return,
                typed::Edit::Handled => {}
                typed::Edit::Changed => { changed = true; l.sel = 0; l.top = 0; l.keyed = false; }
            },
        }
        if changed {
            if l.lay.is_some() {
                l.results = launcher::query_apps(&mut l.apps, l.base, &mut l.emojis, &l.query);
                self.painter.emoji_font(l.query.trim_start().starts_with(':'));
                // (nothing typed: the category tab's apps)
                if l.query.trim().is_empty() { if let Some(y) = &l.lay { y.in_cat(&mut l.results); } }
            } else { l.results = launcher::search(&l.apps, &l.query); }
        }
        // (the chosen one kept in view)
        match &l.lay {
            Some(y) if y.grid && l.query.trim().is_empty() => {
                let (row, rows) = (l.sel / y.cols, y.grid_rows());
                if row < l.top { l.top = row; }
                if row >= l.top + rows { l.top = row + 1 - rows; }
            }
            _ => {
                let rows = match (&l.start, &l.lay) { (Some(st), _) => st.list_rows(), (None, Some(y)) => y.list_rows(), _ => launcher::ROWS };
                if l.sel < l.top { l.top = l.sel; }
                if l.sel >= l.top + rows { l.top = l.sel + 1 - rows; }
            }
        }
        self.draw_launcher();
    }

    // ── notifications ──

    fn note(&mut self, m: notify::Msg) {
        match m {
            notify::Msg::New(n) => {
                self.history.retain(|o| o.id != n.id);
                self.history.insert(0, n.clone());
                self.history.truncate(30);
                self.draw_hub();
                // (the greeting counts them, the bell shows them)
                self.draw_widgets();
                self.refresh();
                // (Do not disturb: only critical ones pop up, the rest wait in the hub)
                if self.dnd && !n.critical { return; }
                if !n.quiet && sounds::notify_on(self.fullscreen_now()) { sounds::notify(n.critical); }
                // (While an app is fullscreen, the shell's: on another screen, or held back until it
                // isn't, then one summary; urgent ones always show; only when no popups are up yet,
                // the ones up stay where they are)
                if !n.critical && self.popups.is_none() {
                    let mode = settings::get("notifications.fullscreen").as_str().unwrap_or("other").to_string();
                    let here = self.focused_output().and_then(|o| self.bars.iter().find(|b| b.output == o).map(|b| b.name.clone()));
                    if let Some(here) = here.filter(|h| mode != "show" && self.quick_fullscreen(h)) {
                        let other = (mode == "other").then(|| self.bars.iter().find(|b| b.name != here && !self.quick_fullscreen(&b.name)).map(|b| b.output.clone())).flatten();
                        match other {
                            Some(o) => self.popup_on = Some(o),
                            None => { self.held.retain(|(h, _)| h.id != n.id); self.held.push((n, here)); return; }
                        }
                    }
                }
                // (at most five on screen: a flood from one app can't fill it, or the shell's memory)
                // (the ones sliding off don't count: they're on their way out already)
                let live = |notes: &[notify::Note]| notes.iter().filter(|o| !notify::leaving(o.id)).count();
                while live(&self.notes) >= 5 && !self.notes.iter().any(|o| o.id == n.id) {
                    // (the oldest goes)
                    let Some(id) = self.notes.iter().filter(|o| !notify::leaving(o.id)).min_by_key(|o| o.born).map(|o| o.id) else { break };
                    let before = live(&self.notes);
                    self.drop_note(id, 1);
                    if live(&self.notes) >= before { break; }
                }
                // (replaced by its app: the same card, its new words, staying if it was sliding off;
                // a new one, even under an id used before, starts afresh)
                if let Some(old) = self.notes.iter_mut().find(|o| o.id == n.id) { let born = old.born; let id = n.id; *old = n; old.born = born; notify::revive(id); }
                else { notify::forget(n.id); self.notes.insert(0, n); }
                self.notes.truncate(10);
                self.draw_popups();
            }
            notify::Msg::Close(id) => self.drop_note(id, 3),
        }
    }

    fn drop_note(&mut self, id: u32, reason: u32) {
        // (already on its way out)
        if notify::leaving(id) || !self.notes.iter().any(|n| n.id == id) { return; }
        if reason == 2 { sounds::play("dismiss"); }
        if let Some(b) = &self.bus { notify::closed(b, id, reason); }
        // (it slides off first, then it's let go of: draw_popups)
        // (one never drawn has nothing to slide: gone at once)
        let slides = self.popups.as_ref().is_some_and(|p| p.configured) && draw::anim_speed() > 0.0 && notify::leave(id);
        if !slides { self.notes.retain(|n| n.id != id); notify::forget(id); }
        self.draw_popups();
    }

    /// how thick a strip along this screen's edge has to be to be touched: 3 px on a real edge
    /// (the pointer stops there), 8 where another screen joins it (the pointer goes on into that
    /// one, a few pixels a step: a thinner strip was mostly stepped over)
    fn edge_thickness(&self, output: &wl_output::WlOutput, edge: &str) -> u32 {
        let Some(me) = self.outputs.info(output) else { return 3 };
        let (Some((x, y)), Some((w, h))) = (me.logical_position, me.logical_size) else { return 3 };
        let shared = self.outputs.outputs().filter(|o| o != output).filter_map(|o| self.outputs.info(&o)).any(|i| {
            let (Some((ox, oy)), Some((ow, oh))) = (i.logical_position, i.logical_size) else { return false };
            let along = |a0: i32, a1: i32, b0: i32, b1: i32| a0.max(b0) < a1.min(b1);
            match edge {
                "top" => oy + oh == y && along(x, x + w, ox, ox + ow),
                "bottom" => oy == y + h && along(x, x + w, ox, ox + ow),
                "left" => ox + ow == x && along(y, y + h, oy, oy + oh),
                _ => ox == x + w && along(y, y + h, oy, oy + oh),
            }
        });
        if shared { 8 } else { 3 }
    }

    // ── Quick access (quick.rs) ──

    /// room kept along the left and right edges' ends for the bar (top, bottom)
    fn quick_rooms(&self) -> (f32, f32) {
        match &self.island {
            Some(sp) if !sp.hidden.is_empty() && false => (0.0, 0.0),
            Some(sp) if sp.side != 0 => (0.0, 0.0),
            Some(sp) => { let r = (sp.height + sp.margin) as f32 + 6.0; if sp.bottom { (0.0, r) } else { (r, 0.0) } }
            None => (0.0, 0.0),
        }
    }
    /// the edge the bar is along (no strip there), and the dock's (its middle left to it)
    fn quick_bar_edge(&self) -> &'static str { self.island.as_ref().map_or("top", |sp| sp.edge()) }

    /// it may come out on this screen now (not in Game mode, not over a fullscreen window, maybe
    /// only on an empty workspace)
    fn quick_allowed(&self, name: &str) -> bool {
        let sp = &self.quick_spec;
        if !sp.enabled || self.lock.is_some() { return false; }
        if sp.off_in_game && self.game.is_some() { return false; }
        if !sp.over_fullscreen && self.quick_fullscreen(name) { return false; }
        if sp.empty_only && self.niri.workspaces.iter().any(|w| w.output.as_deref() == Some(name) && w.active && w.has_windows) { return false; }
        true
    }

    /// an app fullscreen on a screen now (notifications quiet then, if their setting says so): from
    /// what the shell knows of the windows, not a program run as each one arrives (on niri that
    /// asked `niri msg` for a field it doesn't have, so it was never fullscreen)
    fn fullscreen_now(&self) -> bool {
        if hypr::here() { return fullscreen_now(); }
        if mango::here() { return mango::fullscreen_now(); }
        self.bars.iter().any(|b| self.quick_fullscreen(&b.name))
    }

    /// a window covers this whole screen (fullscreen) on its workspace now
    fn quick_fullscreen(&self, name: &str) -> bool {
        let Some(size) = self.bars.iter().find(|b| b.name == name).map(|b| b.wall.size) else { return false };
        self.niri.covers(name, size.0 as f64, size.1 as f64)
    }

    /// each screen's strips as the settings say (made, or let go of)
    fn quick_sync(&mut self) {
        let outs: Vec<(wl_output::WlOutput, String)> = self.bars.iter().map(|b| (b.output.clone(), b.name.clone())).collect();
        self.quick.retain(|q| outs.iter().any(|(o, _)| *o == q.output));
        let (top_room, bottom_room) = self.quick_rooms();
        let bar_edge = self.quick_bar_edge();
        for (out, name) in outs {
            if !self.quick.iter().any(|q| q.output == out) { self.quick.push(QuickScreen { output: out.clone(), name: name.clone(), strips: Vec::new(), resting: None, wait: 0, bar: None }); }
            let allowed = self.quick_allowed(&name);
            let want: Vec<String> = if allowed { self.quick_spec.edges.iter().filter(|e| e.as_str() != bar_edge).cloned().collect() } else { Vec::new() };
            let hit = self.quick_spec.hit;
            let qi = self.quick.iter().position(|q| q.output == out).expect("quick screen");
            // (a strip whose edge went, or whose place changed with the bar: made again)
            let key = |e: &str| format!("{e}|{hit}|{top_room}|{bottom_room}");
            self.quick[qi].strips.retain(|(k, _)| want.iter().any(|e| key(e) == *k));
            for e in want {
                if self.quick[qi].strips.iter().any(|(k, _)| *k == key(&e)) { continue; }
                let surface = self.compositor.create_surface(&self.qh);
                let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-quick-edge"), Some(&out));
                match e.as_str() {
                    "left" | "right" => {
                        layer.set_anchor(if e == "left" { Anchor::LEFT } else { Anchor::RIGHT } | Anchor::TOP | Anchor::BOTTOM);
                        layer.set_size(hit, 0);
                        layer.set_margin(top_room as i32, 0, bottom_room as i32, 0);
                    }
                    _ => {
                        layer.set_anchor(if e == "top" { Anchor::TOP } else { Anchor::BOTTOM } | Anchor::LEFT | Anchor::RIGHT);
                        layer.set_size(0, hit);
                    }
                }
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                layer.commit();
                self.quick[qi].strips.push((key(&e), layer));
            }
        }
    }

    /// the pointer on a strip or on the bar: handled here (true), or not Quick access's
    fn quick_pointer(&mut self, id: &wayland_client::backend::ObjectId, e: &PointerEvent, kind: &PointerEventKind) -> bool {
        let (x, y) = e.position;
        // a strip: resting on it a moment brings the bar out there
        if let Some((qi, edge)) = self.quick.iter().enumerate().find_map(|(i, q)| q.strips.iter().find(|(_, l)| l.wl_surface().id() == *id).map(|(k, _)| (i, k.split('|').next().unwrap_or("").to_string()))) {
            let (top_room, _) = self.quick_rooms();
            let along = if edge == "left" || edge == "right" { y + top_room as f64 } else { x };
            let screen = self.bars.iter().find(|b| b.output == self.quick[qi].output).map(|b| b.wall.size).unwrap_or((1920, 1080));
            let ext = if edge == "left" || edge == "right" { screen.1 as f64 } else { screen.0 as f64 };
            // (the middle of the dock's edge is left to the dock)
            let dock_edge = if self.dock_spec.enabled && !self.desk() { self.dock_spec.edge.clone() } else { String::new() };
            let in_gap = dock_edge == edge && (along - ext / 2.0).abs() < ext * 0.25;
            match kind {
                PointerEventKind::Leave { .. } => { self.quick[qi].resting = None; self.quick[qi].wait += 1; }
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if in_gap { self.quick[qi].resting = None; self.quick[qi].wait += 1; return true; }
                    let was = self.quick[qi].resting.is_some();
                    self.quick[qi].resting = Some((edge.clone(), along));
                    if !was && self.quick[qi].bar.is_none() {
                        self.quick[qi].wait += 1;
                        let turn = self.quick[qi].wait;
                        let delay = self.quick_spec.show_delay;
                        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(delay)), move |_, _, app: &mut App| {
                            if let Some(q) = app.quick.get(qi) {
                                if q.wait == turn { if let Some((e, at)) = q.resting.clone() { let full = app.quick_spec.opens_full; app.quick_show(qi, &e, at as f32, full, true); } }
                            }
                            TimeoutAction::Drop
                        });
                    }
                }
                _ => {}
            }
            return true;
        }
        // the bar
        let Some(qi) = self.quick.iter().position(|q| q.bar.as_ref().is_some_and(|b| b.layer.wl_surface().id() == *id)) else { return false };
        let hit = self.quick[qi].bar.as_ref().and_then(|b| b.hits.iter().rev().find(|h| (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3).map(|h| h.4));
        let Some(b) = self.quick[qi].bar.as_mut() else { return true };
        let vertical = b.edge == "left" || b.edge == "right";
        let outward = |b: &QuickBar, from: f64, now: f64| -> f32 { let d = (now - from) as f32; match b.edge.as_str() { "left" | "top" => d, _ => -d } };
        match kind {
            PointerEventKind::Enter { .. } => { b.on_it = true; }
            PointerEventKind::Leave { .. } => {
                b.on_it = false;
                if b.drag.is_none() { self.quick_hide_later(qi); }
            }
            PointerEventKind::Motion { .. } if b.draw_drag.is_none() => {
                let th = b.tool_hits.iter().rev().find(|h| (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3).map(|h| h.4.clone());
                if let Some(from) = b.drag {
                    let now = if vertical { x } else { y };
                    b.pull = outward(b, from, now);
                    self.draw_quick(qi);
                } else if b.hover != hit || b.tool_hover != th { b.hover = hit; b.tool_hover = th; self.draw_quick(qi); }
            }
            // the drawing pad: drawing (the left button), moving around (the right or middle one); the size slider held
            PointerEventKind::Press { button, .. } if matches!(*button, 0x110 | 0x111 | 0x112) && b.tool_hits.iter().any(|h| matches!(h.4, quicktools::Hit::Pad | quicktools::Hit::Size) && (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3) => {
                let h = b.tool_hits.iter().find(|h| matches!(h.4, quicktools::Hit::Pad | quicktools::Hit::Size) && (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3).cloned();
                if let Some((hx, hy, hw, hh, kind)) = h {
                    let pad = kind == quicktools::Hit::Pad;
                    b.draw_drag = Some((hx, hy, hw, hh, pad));
                    let sk = &mut self.quick_tools.draw;
                    if pad {
                        let snap = sk.snap && sk.grid != "off";
                        sk.press(x as f32 - hx, y as f32 - hy, if *button == 0x110 { 0 } else { 1 }, quickdraw::ink_name(sk.ink), snap);
                    } else if *button == 0x110 { sk.sliding = true; sk.size = (1.0 + ((x as f32 - hx) / hw).clamp(0.0, 1.0) * 39.0).round(); }
                }
                self.draw_quick(qi);
            }
            PointerEventKind::Motion { .. } if b.draw_drag.is_some() => {
                if let Some((hx, hy, hw, _, pad)) = b.draw_drag {
                    let sk = &mut self.quick_tools.draw;
                    let changed = if pad {
                        let snap = sk.snap && sk.grid != "off";
                        sk.motion(x as f32 - hx, y as f32 - hy, snap)
                    } else { let ns = (1.0 + ((x as f32 - hx) / hw).clamp(0.0, 1.0) * 39.0).round(); let ch = ns != sk.size; sk.size = ns; ch };
                    if changed { self.draw_quick(qi); }
                }
            }
            PointerEventKind::Release { button, .. } if matches!(*button, 0x110 | 0x111 | 0x112) && b.draw_drag.is_some() => {
                b.draw_drag = None;
                let sk = &mut self.quick_tools.draw;
                sk.release();
                sk.sliding = false;
                self.draw_quick(qi);
            }
            PointerEventKind::Axis { vertical: v, .. } if b.tool_hits.iter().any(|h| h.4 == quicktools::Hit::Pad && (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3) => {
                if let Some(h) = b.tool_hits.iter().find(|h| h.4 == quicktools::Hit::Pad).cloned() {
                    let steps = if v.discrete != 0 { v.discrete as f32 } else { (v.absolute / 15.0) as f32 };
                    if steps != 0.0 {
                        self.quick_tools.draw.zoom_at(x as f32 - h.0, y as f32 - h.1, 1.15f32.powf(-steps));
                        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(600)), |_, _, app: &mut App| { app.quick_tools.draw.save_view(); TimeoutAction::Drop });
                        self.draw_quick(qi);
                    }
                }
            }
            PointerEventKind::Press { button: 0x110, .. } if b.tool_hits.iter().any(|h| (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3) => {
                let th = b.tool_hits.iter().rev().find(|h| (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3).map(|h| h.4.clone());
                if let Some(th) = th { self.quick_tool_press(qi, th); }
            }
            PointerEventKind::Press { button: 0x110, .. } => {
                let n_tools = self.quick_spec.tools.len();
                match hit {
                    Some(quick::Hit::Tool(i)) if i < n_tools => { b.tool = i; b.expanded = true; sounds::play("click"); }
                    Some(quick::Hit::Big) => { let (big, maxed) = (self.quick_spec.big, self.quick_spec.maxed); if maxed { settings::write("quick.max", false.into()); settings::write("quick.big", true.into()); } else { settings::write("quick.big", (!big).into()); } b.expanded = true; self.quick_spec = quick::Spec::load(); }
                    Some(quick::Hit::Max) => { settings::write("quick.max", (!self.quick_spec.maxed).into()); b.expanded = true; self.quick_spec = quick::Spec::load(); }
                    Some(quick::Hit::Pin) => { b.pinned = !b.pinned; sounds::play(if b.pinned { "toggle-on" } else { "toggle-off" }); }
                    Some(quick::Hit::Rail) => { b.drag = Some(if vertical { x } else { y }); b.pull = 0.0; }
                    _ => {}
                }
                self.draw_quick(qi);
            }
            PointerEventKind::Release { button: 0x110, .. } => {
                if b.drag.take().is_some() {
                    if b.pull > 30.0 && !b.expanded { b.expanded = true; }
                    else if b.pull < -30.0 { self.quick_fold(qi); }
                    if let Some(b) = self.quick[qi].bar.as_mut() { b.pull = 0.0; if !b.on_it { self.quick_hide_later(qi); } }
                    self.draw_quick(qi);
                }
            }
            PointerEventKind::Axis { vertical: v, horizontal: h, .. } => {
                if matches!(hit, Some(quick::Hit::Rail) | Some(quick::Hit::Tool(_)) | Some(quick::Hit::Big) | Some(quick::Hit::Max) | Some(quick::Hit::Pin)) {
                    let d = if v.absolute != 0.0 { v.absolute } else { h.absolute };
                    if d != 0.0 { self.quick_step(qi, if d > 0.0 { 1 } else { -1 }); }
                }
            }
            _ => {}
        }
        true
    }

    /// the bar out (at `pos` along `edge`), the tool open too when `full`
    fn quick_show(&mut self, qi: usize, edge: &str, pos: f32, full: bool, by_edge: bool) {
        let name = self.quick[qi].name.clone();
        if !self.quick_allowed(&name) { return; }
        if let Some(b) = &mut self.quick[qi].bar {
            // (going away: it comes back from where it is)
            b.turn += 1;
            b.shown.go(1.0, self.quick_spec.slide_s(), draw::SPRING);
            if full { b.expanded = true; }
            self.draw_quick(qi);
            return;
        }
        let out = self.quick[qi].output.clone();
        let scale = self.outputs.info(&out).map(|i| i.scale_factor).unwrap_or(1).max(1);
        let screen = self.bars.iter().find(|b| b.output == out).map(|b| b.wall.size).unwrap_or((1920, 1080));
        let vertical = edge == "left" || edge == "right";
        let (top_room, bottom_room) = self.quick_rooms();
        let (cw, ch) = quick::content_size(&self.quick_spec, vertical, (screen.0 as f32, screen.1 as f32), top_room, bottom_room);
        // (deep enough for it open, a little more for its spring)
        // (folded it's only the rail: the surface grows when a tool opens, quick::folded_deep)
        let deep = if full { (quick::RAIL + if vertical { cw } else { ch } * 1.06 + 16.0 + 48.0).ceil() as u32 } else { quick::folded_deep() as u32 };
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-quick"), Some(&out));
        match edge {
            "left" | "right" => { layer.set_anchor(if edge == "left" { Anchor::LEFT } else { Anchor::RIGHT } | Anchor::TOP | Anchor::BOTTOM); layer.set_size(deep, 0); }
            _ => { layer.set_anchor(if edge == "top" { Anchor::TOP } else { Anchor::BOTTOM } | Anchor::LEFT | Anchor::RIGHT); layer.set_size(0, deep); }
        }
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        // (no clicks until it's drawn: then only where it is)
        if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
        let blur = self.blur.as_ref().filter(|_| self.bar_blur).map(|m| m.get_background_effect(layer.wl_surface(), &self.qh, ()));
        layer.commit();
        let Ok(pool) = SlotPool::new((deep * screen.0.max(screen.1) * 4) as usize * (scale * scale) as usize, &self.shm) else { return };
        let tool = if self.quick_spec.remember { settings::get("quick.lastTool").as_str().and_then(|t| self.quick_spec.tools.iter().position(|x| x == t)).unwrap_or(0) } else { 0 };
        let mut shown = draw::Tween::at(0.0);
        shown.go(1.0, self.quick_spec.slide_s(), draw::SPRING);
        self.quick[qi].bar = Some(QuickBar { layer, pool, scale, size: (0, 0), configured: false, edge: edge.to_string(), pos, shown, open: draw::Tween::at(0.0), expanded: full, pinned: false, tool,
            hover: None, hits: Vec::new(), on_it: false, by_edge, pull: 0.0, drag: None, frame_asked: false, turn: 0, tool_hits: Vec::new(), tool_hover: None,
            shown_tool: tool, leaving: None, sel: draw::Tween::at(tool as f32), draw_drag: None,
            screen: (screen.0 as f32, screen.1 as f32), cw: draw::Tween::at(cw), ch: draw::Tween::at(ch), snap: None, dmg: None, kept: None, blur, blur_at: None });
        self.quick_notes = toolspage::notes();
        self.quick_gen += 1;
        sounds::play("open");
        // (brought out by the edge and the pointer already gone by the time it's out: it goes again)
        if by_edge {
            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(900)), move |_, _, app: &mut App| {
                if app.quick.get(qi).and_then(|q| q.bar.as_ref()).is_some_and(|b| !b.on_it && !b.pinned && b.drag.is_none()) && app.quick.get(qi).is_some_and(|q| q.resting.is_none()) { app.quick_hide_later(qi); }
                TimeoutAction::Drop
            });
        }
    }

    /// the pointer gone from it: put away after its moment (unless pinned or back on it)
    fn quick_hide_later(&mut self, qi: usize) {
        let Some(b) = self.quick.get_mut(qi).and_then(|q| q.bar.as_mut()) else { return };
        if b.pinned { return; }
        b.turn += 1;
        let turn = b.turn;
        let delay = self.quick_spec.hide_delay;
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(delay)), move |_, _, app: &mut App| {
            let go = app.quick.get(qi).and_then(|q| q.bar.as_ref()).is_some_and(|b| b.turn == turn && !b.on_it && !b.pinned && b.drag.is_none() && b.draw_drag.is_none() && !(b.expanded && app.quick_tools.typing));
            if go && app.quick.get(qi).is_some_and(|q| q.resting.is_none()) { app.quick_hide(qi); }
            TimeoutAction::Drop
        });
    }

    /// put away: an open one folds first, then it slides into the edge
    fn quick_hide(&mut self, qi: usize) {
        let slide = self.quick_spec.slide_s();
        let Some(b) = self.quick.get_mut(qi).and_then(|q| q.bar.as_mut()) else { return };
        b.pinned = false;
        b.expanded = false;
        b.shown.go(0.0, slide, draw::EXIT);
        self.quick_tools.typing = false;
        sounds::play("close");
        self.draw_quick(qi);
    }
    /// Escape, or dragged in: an open one folds, a folded one goes
    fn quick_fold(&mut self, qi: usize) {
        let Some(b) = self.quick.get_mut(qi).and_then(|q| q.bar.as_mut()) else { return };
        if b.expanded { b.expanded = false; self.draw_quick(qi); } else { self.quick_hide(qi); }
    }
    fn quick_step(&mut self, qi: usize, d: i32) {
        let n = self.quick_spec.tools.len() as i32;
        let Some(b) = self.quick.get_mut(qi).and_then(|q| q.bar.as_mut()) else { return };
        b.tool = (b.tool as i32 + d).clamp(0, n - 1) as usize;
        self.draw_quick(qi);
    }
    fn quick_key(&mut self, e: &KeyEvent) {
        let Some(qi) = self.quick.iter().position(|q| q.bar.as_ref().is_some_and(|b| self.kb_on.as_ref() == Some(b.layer.wl_surface()))) else { return };
        // (the open tool takes what it types: the calculator, the converter's amount, a note)
        let tool = self.quick[qi].bar.as_ref().filter(|b| b.expanded).and_then(|b| self.quick_spec.tools.get(b.tool).cloned()).unwrap_or_default();
        if self.quick_tool_key(qi, &tool, e) { self.draw_quick(qi); return; }
        match e.keysym {
            Keysym::Escape => self.quick_fold(qi),
            Keysym::Tab | Keysym::Down | Keysym::Right => self.quick_step(qi, 1),
            Keysym::ISO_Left_Tab | Keysym::Up | Keysym::Left => self.quick_step(qi, -1),
            Keysym::Return | Keysym::KP_Enter => { if let Some(b) = self.quick[qi].bar.as_mut() { b.expanded = true; } self.draw_quick(qi); }
            _ => {}
        }
    }

    /// a key for the open tool: true when it took it
    fn quick_tool_key(&mut self, _qi: usize, tool: &str, e: &KeyEvent) -> bool {
        self.quick_gen += 1;
        let st = &mut self.quick_tools;
        let typed = e.utf8.as_ref().filter(|t| !t.is_empty() && t.chars().all(|c| !c.is_control())).cloned();
        key_sound(e, false);
        match tool {
            "calc" => match e.keysym {
                Keysym::Escape if !st.expr.is_empty() => { st.expr.clear(); st.result.clear(); true }
                Keysym::BackSpace => { st.expr.pop(); st.typing = true; true }
                Keysym::Return | Keysym::KP_Enter => { if let Some(r) = quicktools::press(st, "=") { let e2 = st.expr.clone(); quick_calc_keep(&e2, &r); } true }
                _ => match typed { Some(t) if t.chars().all(|c| c.is_ascii_alphanumeric() || "+-*/^%().,×÷−π√ ".contains(c)) => { st.expr.push_str(&t); st.typing = true; true } _ => false },
            },
            "draw" if self.ctrl => match e.keysym {
                Keysym::z => { st.draw.undo(); true }
                Keysym::Z | Keysym::y => { st.draw.redo(); true }
                _ => false,
            },
            "convert" => match e.keysym {
                Keysym::BackSpace => { st.amount.pop(); st.typing = true; true }
                _ => match typed { Some(t) if t.chars().all(|c| c.is_ascii_digit() || ".,-".contains(c)) => { st.amount.push_str(&t); st.typing = true; true } _ => false },
            },
            "notes" => {
                let Some(id) = st.note.clone() else { return false };
                let mut text = self.quick_notes.iter().find(|n| n.id == id).map(|n| n.content.clone()).unwrap_or_default();
                let len = text.chars().count();
                st.cursor = st.cursor.min(len);
                let at = |t: &str, c: usize| t.char_indices().nth(c).map_or(t.len(), |(i, _)| i);
                let mut changed = false;
                match e.keysym {
                    Keysym::Escape => { st.note = None; st.typing = false; return true; }
                    Keysym::BackSpace => { if st.cursor > 0 { let (a, b) = (at(&text, st.cursor - 1), at(&text, st.cursor)); text.replace_range(a..b, ""); st.cursor -= 1; changed = true; } }
                    Keysym::Delete => { if st.cursor < len { let (a, b) = (at(&text, st.cursor), at(&text, st.cursor + 1)); text.replace_range(a..b, ""); changed = true; } }
                    Keysym::Return | Keysym::KP_Enter => { let a = at(&text, st.cursor); text.insert(a, '\n'); st.cursor += 1; changed = true; }
                    Keysym::Left => { st.cursor = st.cursor.saturating_sub(1); }
                    Keysym::Right => { st.cursor = (st.cursor + 1).min(len); }
                    Keysym::Home => { st.cursor = 0; }
                    Keysym::End => { st.cursor = len; }
                    _ => match typed { Some(t) => { let a = at(&text, st.cursor); text.insert_str(a, &t); st.cursor += t.chars().count(); changed = true; } None => return false },
                }
                if changed { toolspage::set_content(&id, &text); self.quick_notes = toolspage::notes(); }
                self.quick_tools.typing = true;
                true
            }
            _ => false,
        }
    }

    /// something pressed in the open tool
    fn quick_tool_press(&mut self, qi: usize, hit: quicktools::Hit) {
        self.quick_gen += 1;
        use quicktools::Hit::*;
        let copy = |t: &str| { if !t.is_empty() && t != "Error" { let _ = std::process::Command::new("wl-copy").arg("--").arg(t).stdin(std::process::Stdio::null()).spawn(); sounds::play("click"); } };
        let st = &mut self.quick_tools;
        if !matches!(hit, NoteText | Note(_) | NewNote) && st.note.is_none() { st.typing = matches!(hit, Key(_) | Amount); }
        match hit {
            Key(k) => { if let Some(r) = quicktools::press(st, k) { let e = st.expr.clone(); quick_calc_keep(&e, &r); } st.typing = true; }
            Sci => { st.sci = !st.sci; settings::write("quick.calcSci", st.sci.into()); }
            Deg => st.deg = !st.deg,
            CopyAnswer => { let live = quicktools::compute(&st.expr, st.deg, &st.ans); copy(if !live.is_empty() && live != "Error" { &live } else { &st.result }); }
            CalcHist(i) => { if let Some(h) = quicktools::calc_history().get(i) { st.expr = h.0.clone(); st.typing = true; } }
            CopyHist(i) => { if let Some(h) = quicktools::calc_history().get(i) { copy(&h.1); } }
            Kind(i) => { st.kind = i; st.from = 0; st.to = 1; }
            From(i) => st.from = i,
            To(i) => st.to = i,
            Swap => std::mem::swap(&mut st.from, &mut st.to),
            Amount => st.typing = true,
            CopyResult => { let v: f64 = st.amount.replace(',', ".").parse().unwrap_or(0.0); copy(&quicktools::nice(quicktools::convert(st.kind, st.from, st.to, v))); }
            Other(i) => { let v: f64 = st.amount.replace(',', ".").parse().unwrap_or(0.0); copy(&quicktools::nice(quicktools::convert(st.kind, st.from, i, v))); }
            NewNote => { let id = toolspage::create(); st.note = Some(id); st.cursor = 0; st.typing = true; self.quick_notes = toolspage::notes(); }
            Note(i) => { if let Some(n) = self.quick_notes.get(i) { st.note = Some(n.id.clone()); st.cursor = n.content.chars().count(); st.typing = true; } }
            NoteBack => { st.note = None; st.typing = false; self.quick_notes = toolspage::notes(); }
            NotePin => { if let Some(id) = st.note.clone() { toolspage::toggle_pin(&id); self.quick_notes = toolspage::notes(); } }
            NoteDelete => { if let Some(id) = st.note.take() { toolspage::remove(&id); st.typing = false; self.quick_notes = toolspage::notes(); sounds::play("dismiss"); } }
            NoteText => { st.typing = true; if let Some(n) = st.note.as_ref().and_then(|id| self.quick_notes.iter().find(|n| &n.id == id)) { st.cursor = n.content.chars().count(); } }
            Preset(m) => { self.start_timer(m); }
            Add(m) => { self.timer.total += m as u64 * 60; self.timer.remaining += m as u64 * 60; }
            Less => st.mins = if st.mins <= 5 { st.mins.saturating_sub(1).max(1) } else { st.mins - 5 },
            More => st.mins = if st.mins < 5 { st.mins + 1 } else { (st.mins + 5).min(600) },
            Start => { let m = st.mins; self.start_timer(m); }
            Pause => { if self.timer.remaining == 0 { self.timer = Default::default(); } else { self.timer.timing = !self.timer.timing; } }
            Stop => { self.timer = Default::default(); }
            Mode(sw) => st.sw_mode = sw,
            SwGo => st.sw.toggle(),
            SwLap => st.sw.lap(),
            SwReset => {
                // (a run worth keeping goes in the history first)
                let ms = st.sw.ms();
                if ms >= 1000.0 { quicktools::remember(serde_json::json!({ "k": "sw", "ms": ms, "laps": st.sw.laps })); st.hist = quicktools::history(); }
                st.sw = Default::default();
            }
            SwCopy => { let t = quicktools::fmt_ms(st.sw.ms()); copy(&t); }
            CopyLaps => { let t = quicktools::run_text(st.sw.ms(), &st.sw.laps); copy(&t); }
            HistShow => st.show_hist = !st.show_hist,
            Hist(i) => match st.hist.get(i).cloned() {
                Some(quicktools::Past::Timer { s: secs, .. }) => { st.sw_mode = false; st.show_hist = false; self.start_timer(((secs + 30) / 60).max(1) as u32); }
                Some(quicktools::Past::Run { ms, laps, .. }) => copy(&quicktools::run_text(ms, &laps)),
                None => {}
            },
            HistCopy(i) => match st.hist.get(i) {
                Some(quicktools::Past::Timer { s: secs, .. }) => copy(&quicktools::fmt_long(*secs)),
                Some(quicktools::Past::Run { ms, laps, .. }) => copy(&quicktools::run_text(*ms, laps)),
                None => {}
            },
            HistClear => { settings::write("quick.timerHistory", serde_json::json!([])); st.hist.clear(); sounds::play("dismiss"); }
            Graph(i) => st.graph = i,
            CopyReport => { let r = quicktools::report(&self.stats); copy(&r); }
            DTool(t) => st.draw.tool = t,
            Ink(i) => { st.draw.ink = i; if matches!(st.draw.tool, "eraser" | "hand") { st.draw.tool = "pen"; } }
            Undo => st.draw.undo(),
            Redo => st.draw.redo(),
            Clear => {
                if st.draw.clear_armed.is_some_and(|t| t.elapsed().as_millis() < 2500) { st.draw.clear(); st.draw.clear_armed = None; sounds::play("dismiss"); }
                else {
                    st.draw.clear_armed = Some(Instant::now());
                    let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(2550)), move |_, _, app: &mut App| { app.draw_quick(qi); TimeoutAction::Drop });
                }
            }
            CopyDrawing | SaveDrawing => {
                let (a, t, d, bg) = quicktools::real_tones(&self.painter);
                if let Some(png) = st.draw.png(a, t, d, Some(bg)) {
                    let save = hit == SaveDrawing;
                    std::thread::spawn(move || {
                        use std::io::Write;
                        if let Ok(mut c) = std::process::Command::new("wl-copy").args(["-t", "image/png"]).stdin(std::process::Stdio::piped()).spawn() {
                            if let Some(mut i) = c.stdin.take() { let _ = i.write_all(&png); }
                            let _ = c.wait();
                        }
                        if save {
                            let home = std::env::var("HOME").unwrap_or_default();
                            let dir = format!("{home}/Pictures/Drawings");
                            let _ = std::fs::create_dir_all(&dir);
                            let when = std::process::Command::new("date").arg("+%Y-%m-%d %H.%M.%S").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                            let f = format!("{dir}/Drawing {when}.png");
                            if std::fs::write(&f, &png).is_ok() { let _ = std::process::Command::new("notify-send").args(["-a", "Monolith", "Drawing saved", &format!("{} (copied too)", f.replacen(&home, "~", 1))]).spawn(); }
                        }
                    });
                    sounds::play(if save { "shutter" } else { "click" });
                }
            }
            Grid => { let next = match st.draw.grid.as_str() { "off" => "dots", "dots" => "lines", _ => "off" }; st.draw.grid = next.into(); settings::write("quick.drawGrid", next.into()); }
            Snap => { st.draw.snap = !st.draw.snap; settings::write("quick.drawSnap", st.draw.snap.into()); }
            ZoomOut | ZoomIn | Zoom100 | Fit => {
                if let Some(h) = self.quick.get(qi).and_then(|q| q.bar.as_ref()).and_then(|b| b.tool_hits.iter().find(|h| h.4 == Pad).cloned()) {
                    let sk = &mut self.quick_tools.draw;
                    let (cx, cy) = (h.2 / 2.0, h.3 / 2.0);
                    match hit { ZoomOut => sk.zoom_at(cx, cy, 1.0 / 1.25), ZoomIn => sk.zoom_at(cx, cy, 1.25), Zoom100 => { let z = sk.z; sk.zoom_at(cx, cy, 1.0 / z) } _ => sk.fit(h.2, h.3) }
                    sk.save_view();
                }
            }
            Pad | Size => {}
        }
        self.draw_quick(qi);
        self.draw_hub();
    }

    /// the bar a frame on: out or going, folded or open
    fn draw_quick(&mut self, qi: usize) {
        let _prof = prof::Span::new("draw_quick");
        if let Some(s) = self.quick.get(qi).and_then(|q| q.bar.as_ref()).filter(|b| b.configured).map(|b| b.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        let spec = self.quick_spec.clone();
        let (top_room, bottom_room) = self.quick_rooms();
        let sw_shows = self.quick_tools.sw.running() && self.quick_tools.sw_mode && !self.quick_tools.show_hist;
        let Some(q) = self.quick.get_mut(qi) else { return };
        let Some(b) = q.bar.as_mut() else { return };
        if !b.configured { return; }
        // (the open tool's room easing in or out as it opens or folds)
        let slide = spec.slide_s();
        let want_open = if b.expanded { 1.0 } else { 0.0 };
        if (b.open.goal() - want_open).abs() > 0.001 { b.open.go(want_open, slide, if b.expanded { draw::SPRING } else { [0.3, 0.0, 0.1, 1.0] }); }
        // (the drawing pad: its drawing as it was left, the first time)
        if spec.tools.get(b.tool).is_some_and(|t| t == "draw") { self.quick_tools.draw.load(); }
        // (another tool picked: the old one goes as the new one comes, the highlight glides to it)
        if b.tool != b.shown_tool {
            let was = b.shown_tool;
            b.shown_tool = b.tool;
            if b.expanded && b.open.now() > 0.9 && draw::anim_speed() > 0.0 { b.leaving = Some((was, Instant::now())); }
            b.sel.go(b.tool as f32, 0.32 / draw::anim_speed().max(0.1), draw::SPRING);
        }
        let k_out = b.shown.now();
        let k_open = b.open.now();
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("quick draw: out {k_out:.3} open {k_open:.3} in_frame {} size {:?}", self.in_frame, b.size); }
        // gone into the edge: let go of
        if b.shown.goal() <= 0.0 && !b.shown.moving() { q.bar = None; return; }
        let vertical = b.edge == "left" || b.edge == "right";
        let (sw, sh) = (b.size.0 as f32, b.size.1 as f32);
        let long_s = if vertical { sh } else { sw };
        let deep = if vertical { sw } else { sh };
        // the open tool's size: normal, Bigger or Fullscreen, for the real screen; a new one glides there
        let (gw, gh) = quick::content_size(&spec, vertical, b.screen, top_room, bottom_room);
        let new_goal = (b.cw.goal() - gw).abs() > 0.5 || (b.ch.goal() - gh).abs() > 0.5;
        let (cw, ch) = (b.cw.now().max(1.0), b.ch.now().max(1.0));
        // (the surface as deep as the biggest it is on the way: made deeper at once, shallower once it's settled)
        let across_max = if vertical { cw.max(gw) } else { ch.max(gh) };
        // (folded and settled: only the rail's room; open or on its way: the tool's)
        let room_open = b.expanded || b.open.moving() || b.open.now() > 0.001;
        // (open: as deep as the screen, so Bigger and Fullscreen never wait on the compositor for a
        // new size, a good 100 ms; only what changed is sent each frame)
        let _ = across_max;
        let need = if room_open { (if vertical { b.screen.0 } else { b.screen.1 }).ceil() } else { quick::folded_deep() };
        let resizing = b.cw.moving() || b.ch.moving() || b.open.moving();
        // (made deeper first and the glide started once it is: started before, it ran on through
        // the resize and jumped)
        if need > deep + 0.5 || (!resizing && !new_goal && need < deep - 0.5) {
            let n = need as u32;
            if vertical { b.layer.set_size(n, 0); } else { b.layer.set_size(0, n); }
            let bytes = (n as f32 * long_s * 4.0) as usize * (b.scale * b.scale) as usize * 2;
            if b.pool.len() < bytes { let _ = b.pool.resize(bytes); }
            // (Hyprland: the new size goes with the picture drawn for it, in one commit. Sent on
            // its own, the picture it had was shown stretched to the new size until the next came:
            // the bar pulled out sideways each time it opened a tool or folded back)
            if size_with_picture() {
                b.size = if vertical { (n, b.size.1) } else { (b.size.0, n) };
                self.draw_quick(qi);
                return;
            }
            b.layer.commit();
            b.configured = false;
            return;
        }
        if new_goal {
            let t = slide.max(0.001) * 1.2;
            b.cw.go(gw, t, draw::SPRING); b.ch.go(gh, t, draw::SPRING);
        }
        let rail_l = quick::rail_long(spec.tools.len());
        let across = if vertical { cw } else { ch };
        let along = if vertical { ch } else { cw };
        let thick = quick::RAIL + (across + 16.0) * k_open;
        let long = rail_l + ((rail_l.max(along + 24.0)) - rail_l) * k_open;
        let e = quick::ear();
        let (lo, hi) = if vertical { (top_room + 8.0, long_s - bottom_room - 8.0) } else { (8.0, long_s - 8.0) };
        let mid = b.pos.clamp(lo + long / 2.0 + e, (hi - long / 2.0 - e).max(lo + long / 2.0 + e));
        let out_by = b.pull.clamp(-quick::RAIL, 40.0) - (quick::RAIL + e + 30.0) * (1.0 - k_out);
        let g = quick::Geo { long_s, deep, mid, long, thick, out_by, cw, ch, opening: k_open };
        let sc = b.scale;
        let (w, h) = (b.size.0 as i32 * sc, b.size.1 as i32 * sc);
        let Ok((buffer, canvas)) = b.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            b.hits = quick::paint(&mut self.painter, &mut pm, sc as f32, &b.edge, &g, &spec, b.tool, b.sel.now(), b.expanded, b.pinned, b.hover);
            // the open tool (in once it's most of the way open)
            let a = ((k_open - 0.7) / 0.3).clamp(0.0, 1.0);
            b.tool_hits.clear();
            if a > 0.01 {
                let cb = quick::content_box(&b.edge, &g);
                // switching: the old tool slides away and fades towards where the new one's button
                // isn't, the new one comes in from the other side (along the rail), a little smaller
                let dur = 0.26 / draw::anim_speed().max(0.1);
                let mut k = 1.0f32;
                let mut old: Option<usize> = None;
                if let Some((was, at)) = b.leaving {
                    let t = (at.elapsed().as_secs_f32() / dur).min(1.0);
                    if t >= 1.0 { b.leaving = None; } else { k = draw::curve(draw::OUT_CUBIC, t); old = Some(was); }
                }
                let dir = match old { Some(was) if was > b.tool => -1.0, _ => 1.0 };
                let travel = 36.0;
                let shift = |cb: (f32, f32, f32, f32), d: f32| if vertical { (cb.0, cb.1 + d, cb.2, cb.3) } else { (cb.0 + d, cb.1, cb.2, cb.3) };
                let d = quicktools::Data { timer: self.timer, notes: &self.quick_notes, stats: &self.stats };
                let mut draw_tool = |painter: &mut draw::Painter, pm: &mut tiny_skia::PixmapMut, t: &str, cb: (f32, f32, f32, f32), alpha: f32, hover: Option<&quicktools::Hit>| -> Vec<(f32, f32, f32, f32, quicktools::Hit)> {
                    if ["calc", "convert", "notes", "timer", "usage", "draw"].contains(&t) {
                        quicktools::paint(painter, pm, sc as f32, t, (cb.0 + 4.0, cb.1 + 4.0, cb.2 - 8.0, cb.3 - 8.0), &self.quick_tools, &d, hover, alpha)
                    } else { quick::paint_placeholder(painter, pm, sc as f32, cb, t, alpha); Vec::new() }
                };
                if let (Some(was), true) = (old, k < 1.0) {
                    if let Some(t) = spec.tools.get(was) { let _ = draw_tool(&mut self.painter, &mut pm, t, shift(cb, -dir * travel * k), a * (1.0 - k), None); }
                }
                let sizing = (b.cw.moving() || b.ch.moving()) && old.is_none();
                if !sizing { b.snap = None; }
                if let (Some(t), true) = (spec.tools.get(b.tool), sizing) {
                    // its size gliding (normal, Bigger, Fullscreen): the bigger size's tool is drawn
                    // once and shown through the box as it grows or shrinks; the smaller size's,
                    // cheap, live, crossfading with it at the small end (drawn whole each frame, a
                    // big one cost far more than a frame)
                    let (from, to) = ((b.cw.start(), b.ch.start()), (b.cw.goal(), b.ch.goal()));
                    let growing = to.0 * to.1 >= from.0 * from.1;
                    let (big, small) = if growing { (to, from) } else { (from, to) };
                    let p = if (to.0 - from.0).abs() > 1.0 { (cw - from.0) / (to.0 - from.0) } else { (ch - from.1) / (to.1 - from.1).abs().max(1.0) * (to.1 - from.1).signum() };
                    let p = p.clamp(0.0, 1.0);
                    let ss = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
                    let big_a = if growing { ss(p / 0.35) } else { 1.0 - ss((p - 0.65) / 0.35) };
                    let (bw, bh) = ((big.0 * sc as f32).ceil() as u32, (big.1 * sc as f32).ceil() as u32);
                    if !b.snap.as_ref().is_some_and(|sn| sn.0 == *t && sn.1 == bw && sn.2 == bh) {
                        b.snap = tiny_skia::Pixmap::new(bw.max(1), bh.max(1)).map(|mut px| { let _ = draw_tool(&mut self.painter, &mut px.as_mut(), t, (0.0, 0.0, big.0, big.1), 1.0, None); (t.clone(), bw, bh, px) });
                    }
                    if big_a * a > 0.01 {
                        if let Some(sn) = &b.snap {
                            let k = (big_a * a * 256.0) as u32;
                            let (ox, oy) = ((cb.0 * sc as f32).round() as i32, (cb.1 * sc as f32).round() as i32);
                            let (cw_px, ch_px) = ((cb.2 * sc as f32) as i32, (cb.3 * sc as f32) as i32);
                            snap_over(pm.data_mut(), w, h, &sn.3, ox, oy, cw_px.min(sn.1 as i32), ch_px.min(sn.2 as i32), k);
                        }
                    }
                    if (1.0 - big_a) * a > 0.01 {
                        let _ = draw_tool(&mut self.painter, &mut pm, t, (cb.0, cb.1, small.0.min(cb.2), small.1.min(cb.3)), a * (1.0 - big_a), None);
                    }
                } else if let Some(t) = spec.tools.get(b.tool).filter(|t| ["calc", "convert", "notes"].contains(&t.as_str()) && old.is_none() && a >= 1.0 && k >= 1.0) {
                    // (still: drawn again only when something about it changed, else the kept one;
                    // the rail's hover alone redrew a full-screen calculator every frame)
                    let lk = draw::look();
                    let key = format!("{t} {:?} {:?} {} {:?} {:?} {} {} {}", cb, b.tool_hover, self.quick_gen, self.painter.colors.accent, self.painter.colors.text, lk.round, lk.square, lk.chamfer);
                    let (ox, oy) = ((cb.0 * sc as f32).round() as i32, (cb.1 * sc as f32).round() as i32);
                    if b.kept.as_ref().is_none_or(|kp| kp.0 != key) {
                        let (pw, ph) = ((cb.2 * sc as f32).ceil() as u32, (cb.3 * sc as f32).ceil() as u32);
                        b.kept = tiny_skia::Pixmap::new(pw.max(1), ph.max(1)).map(|mut px| { let hits = draw_tool(&mut self.painter, &mut px.as_mut(), t, (0.0, 0.0, cb.2, cb.3), 1.0, b.tool_hover.as_ref()); (key, px, hits) });
                    }
                    if let Some(kp) = &b.kept {
                        snap_over(pm.data_mut(), w, h, &kp.1, ox, oy, kp.1.width() as i32, kp.1.height() as i32, 256);
                        let (dx, dy) = (ox as f32 / sc as f32, oy as f32 / sc as f32);
                        b.tool_hits = kp.2.iter().map(|hh| (hh.0 + dx, hh.1 + dy, hh.2, hh.3, hh.4.clone())).collect();
                    }
                } else if let Some(t) = spec.tools.get(b.tool) {
                    b.kept = None;
                    let hits = draw_tool(&mut self.painter, &mut pm, t, shift(cb, dir * travel * (1.0 - k)), a * k, b.tool_hover.as_ref());
                    if a > 0.9 && k > 0.9 { b.tool_hits = hits; }
                }
            }
        }
        let s = b.layer.wl_surface();
        // (it takes the pointer only where it is: the bar and its curves, and the edge beside it)
        if let Ok(region) = Region::new(&self.compositor) {
            let bb = quick::body_box(&b.edge, &g);
            let (x0, y0, x1, y1) = if vertical { (bb.0.min(if b.edge == "left" { 0.0 } else { sw - 4.0 }), bb.1 - e, (bb.0 + bb.2).max(if b.edge == "left" { 4.0 } else { sw }), bb.1 + bb.3 + e) }
                                   else { (bb.0 - e, bb.1.min(if b.edge == "top" { 0.0 } else { sh - 4.0 }), bb.0 + bb.2 + e, (bb.1 + bb.3).max(if b.edge == "top" { 4.0 } else { sh })) };
            if k_out > 0.05 { region.add(x0.floor().max(0.0) as i32, y0.floor().max(0.0) as i32, (x1 - x0).ceil() as i32, (y1 - y0).ceil() as i32); }
            s.set_input_region(Some(region.wl_region()));
        }
        s.set_buffer_scale(sc);
        // (what changed: where it's drawn now and where it was; all of it on a new size)
        let bb = quick::body_box(&b.edge, &g);
        // (and the open tool's room: folding, the bar narrows while the tool keeps its size as it
        // fades, so the tool reaches past the bar. Left out, the compositor was never told that
        // part was cleared, and a slice of the calculator stayed on the screen after it had gone)
        let dr = if k_open > 0.7 {
            let cb = quick::content_box(&b.edge, &g);
            let t = 36.0;
            let cb = if vertical { (cb.0, cb.1 - t, cb.2, cb.3 + 2.0 * t) } else { (cb.0 - t, cb.1, cb.2 + 2.0 * t, cb.3) };
            let (x0, y0) = (bb.0.min(cb.0), bb.1.min(cb.1));
            (x0, y0, (bb.0 + bb.2).max(cb.0 + cb.2) - x0, (bb.1 + bb.3).max(cb.1 + cb.3) - y0)
        } else { bb };
        let pad = e + 24.0;
        let now_r = { let (x0, y0) = (((dr.0 - pad) * sc as f32).floor().max(0.0) as i32, ((dr.1 - pad) * sc as f32).floor().max(0.0) as i32);
            let (x1, y1) = ((((dr.0 + dr.2 + pad) * sc as f32).ceil() as i32).min(w), (((dr.1 + dr.3 + pad) * sc as f32).ceil() as i32).min(h)); (x0, y0, x1, y1) };
        let r = match b.dmg { Some(p) if p.2 <= w && p.3 <= h => (p.0.min(now_r.0), p.1.min(now_r.1), p.2.max(now_r.2), p.3.max(now_r.3)), _ => (0, 0, w, h) };
        b.dmg = Some(now_r);
        s.damage_buffer(r.0, r.1, (r.2 - r.0).max(1), (r.3 - r.1).max(1));
        // (the blur behind it: its rounded box, once it's most of the way out (a blur can't fade:
        // under a bar still sliding in it was a blurred box ahead of it); set again only when the
        // box moves or changes size)
        if let Some(fx) = &b.blur {
            let want = (self.bar_blur && k_out > 0.6).then(|| { let rr = quick::radius().round() as i32; (bb.0.round() as i32, bb.1.round() as i32, bb.2.round() as i32, bb.3.round() as i32, rr) });
            if want != b.blur_at {
                match want {
                    Some((x, y, bw, bh, rr)) => if let Ok(region) = Region::new(&self.compositor) {
                        for (rx, ry, rw, rh) in hub::blur_rects(bw, bh, rr) { region.add(x + rx, y + ry, rw, rh); }
                        fx.set_blur_region(Some(region.wl_region()));
                    },
                    None => fx.set_blur_region(None),
                }
                b.blur_at = want;
            }
        }
        // (the stopwatch running and showing: its hundredths move every frame)
        let ticking = b.expanded && spec.tools.get(b.tool).is_some_and(|t| t == "timer") && sw_shows;
        let moving = b.shown.moving() || b.open.moving() || b.drag.is_some() || b.sel.moving() || b.leaving.is_some() || b.cw.moving() || b.ch.moving() || ticking;
        // (the pad held: it's drawn as the pointer moves, not on a clock)
        if moving && !b.frame_asked { b.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(s).is_ok() { b.layer.commit(); }
        // (the tool open: remembered for the next time)
        if b.expanded && spec.remember { if let Some(t) = spec.tools.get(b.tool) { if settings::get("quick.lastTool").as_str() != Some(t.as_str()) { settings::write("quick.lastTool", t.clone().into()); } } }
    }

    // ── popups swiped away (thrown.rs) ──

    /// how a swiped popup goes (Settings → Notifications → Thrown away): "fall", "slide", or the
    /// style's own way where it has one ("theme"), else sliding
    fn throw_mode() -> &'static str {
        match settings::get("notifications.throw").as_str().unwrap_or("theme") {
            "fall" => "fall",
            "slide" => "slide",
            _ => if draw::look().fx.is_empty() { "slide" } else { "theme" },
        }
    }

    /// the pointer moved with a popup pressed: past a few pixels sideways it's a swipe, and the
    /// card's copy follows the pointer
    fn pop_drag(&mut self, x: f64) {
        let Some(pp) = &mut self.pop_press else { return };
        let now = Instant::now();
        let ms = now.duration_since(pp.last_t).as_secs_f64() * 1000.0;
        if ms > 0.0 { pp.speed = (x - pp.last_x) / ms; }
        pp.last_x = x; pp.last_t = now;
        let (id, dx, list) = (pp.id, (x - pp.x0) as f32, pp.list.is_some());
        if !pp.dragging {
            if dx.abs() <= 8.0 { return; }
            pp.dragging = true;
            if draw::anim_speed() > 0.0 {
                if let Some((output, scale, card)) = if list { self.list_card(id) } else { self.popup_card(id) } { self.throw_add(output, scale, card); }
            }
        }
        if let Some(t) = &mut self.thrown {
            if let Some(c) = t.cards.iter_mut().find(|c| c.id == id && c.phase == thrown::Phase::Held) { c.drag(dx); }
        }
        self.draw_thrown();
    }

    /// a popup's copy for the throw layer: its picture, where it is on its screen
    fn popup_card(&mut self, id: u32) -> Option<(wl_output::WlOutput, i32, thrown::Card)> {
        let p = self.popups.as_ref()?;
        let (output, scale) = (p.output.clone(), p.scale);
        let note = self.notes.iter().find(|n| n.id == id).cloned()?;
        let y = notify::card_y(id)?;
        let sw = self.outputs.info(&output).and_then(|i| i.logical_size).map_or(1920.0, |(w, _)| w as f32);
        let ch = notify::card_height(&mut self.painter, &note, notify::W as f32, true);
        let s = scale as f32;
        let mut pic = tiny_skia::Pixmap::new((notify::W as f32 * s).ceil() as u32, (ch * s).ceil() as u32 + 2)?;
        notify::draw_card(&mut self.painter, &mut pic.as_mut(), &note, 0.0, 0.0, notify::W as f32, ch, s, true, false);
        // (where the popups are on the screen: the side and the height Notifications has them at.
        // It was taken to be the top right corner, 16 down: anywhere else, and under a bar at
        // the top, a card picked up jumped there)
        let sh = self.outputs.info(&output).and_then(|i| i.logical_size).map_or(1080.0, |(_, h)| h as f32);
        let (pw, ph) = (notify::width() as f32, p.height as f32);
        let ox = if p.anchor.contains(Anchor::RIGHT) { sw - pw } else if p.anchor.contains(Anchor::LEFT) { 0.0 } else { ((sw - pw) / 2.0).round() };
        let oy = if p.anchor.contains(Anchor::TOP) { p.room.0 as f32 } else if p.anchor.contains(Anchor::BOTTOM) { sh - p.room.1 as f32 - ph } else { ((sh - ph) / 2.0).round() };
        Some((output, scale, thrown::Card::new(id, pic, notify::W as f32, ch, (ox + notify::x0(), oy + notify::HEAD + y))))
    }

    /// the same for a card in the notifications' list (one that shows)
    fn list_card(&mut self, id: u32) -> Option<(wl_output::WlOutput, i32, thrown::Card)> {
        let n = self.notelist.as_ref()?;
        let (output, scale) = (n.p.output.clone(), n.p.scale);
        let (rx, ry, rw, rh) = notelist::rect_of(id)?;
        let note = self.history.iter().find(|h| h.id == id).cloned()?;
        let sh = self.outputs.info(&output).and_then(|i| i.logical_size).map_or(1080.0, |(_, h)| h as f32);
        let surf_y = if n.top { n.gap as f32 } else { sh - n.gap as f32 - n.p.size.1 as f32 };
        let home = (n.left as f32 + rx, surf_y + n.shown.1 + ry);
        let s = scale as f32;
        let mut pic = tiny_skia::Pixmap::new((rw * s).ceil() as u32, (rh * s).ceil() as u32 + 2)?;
        notify::draw_card(&mut self.painter, &mut pic.as_mut(), &note, 0.0, 0.0, rw, rh, s, false, false);
        let mut card = thrown::Card::new(id, pic, rw, rh, home);
        card.from_list = true;
        Some((output, scale, card))
    }

    /// a card onto the throw layer (made now if it isn't there)
    fn throw_add(&mut self, output: wl_output::WlOutput, scale: i32, card: thrown::Card) {
        if self.thrown.as_ref().is_some_and(|t| t.output != output) { self.thrown = None; }
        match &mut self.thrown {
            Some(t) => { let (id, list) = (card.id, card.from_list); t.cards.retain(|c| !(c.id == id && c.from_list == list && c.hanging())); t.cards.push(card); }
            None => {
                let qh = self.qh.clone();
                let surface = self.compositor.create_surface(&qh);
                let layer = self.layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("monolith-native-thrown"), Some(&output));
                layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                // (it takes no clicks: what's under it does)
                if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
                layer.commit();
                let Ok(pool) = SlotPool::new(1920 * 1080 * 4 * 2, &self.shm) else { return };
                self.thrown = Some(ThrowWin { output, layer, pool, scale, size: (0, 0), configured: false, cards: vec![card], last: Instant::now(), frame_asked: false, prev: None });
            }
        }
    }

    /// Clear: every notification gone. With animations on, the cards that show (in the list, and
    /// the popups) are thrown all over first, each its own way; the real ones go a moment later,
    /// once the copies are up
    fn clear_notes(&mut self) {
        sounds::play("dismiss");
        let mut n = 0;
        if draw::anim_speed() > 0.0 {
            let mode = Self::throw_mode();
            let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos() as u64) | 1;
            let mut rnd = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % 10_000) as f32 / 10_000.0 };
            let list: Vec<u32> = notelist::shown().into_iter().map(|r| r.0).collect();
            let pops: Vec<u32> = self.notes.iter().filter(|o| !notify::leaving(o.id)).map(|o| o.id).collect();
            for (id, from_list) in list.into_iter().map(|i| (i, true)).chain(pops.into_iter().map(|i| (i, false))) {
                let Some((output, scale, mut card)) = (if from_list { self.list_card(id) } else { self.popup_card(id) }) else { continue };
                // (falling: tossed up and to a side, spinning; sliding: off to a side)
                let dir = if rnd() < 0.5 { -1.0 } else { 1.0 };
                let vx = dir * if mode == "fall" { 300.0 + rnd() * 1700.0 } else { 1100.0 + rnd() * 1600.0 };
                let vy = -(500.0 + rnd() * 1100.0);
                card.scattered = true;
                card.let_go(vx, vy, mode);
                self.throw_add(output, scale, card);
                n += 1;
            }
        }
        if n == 0 { self.clear_now(); return; }
        self.draw_thrown();
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(260)), |_, _, app: &mut App| { app.clear_now(); TimeoutAction::Drop });
    }

    fn clear_now(&mut self) {
        for h in &self.history { notelist::taken(h.id); }
        for o in &self.notes { notelist::taken(o.id); if let Some(b) = &self.bus { notify::closed(b, o.id, 2); } }
        self.history.clear();
        self.notes.clear();
        self.draw_popups();
        self.draw_notes();
        self.draw_hub();
        self.draw_widgets();
        self.refresh();
    }

    /// the popup let go: a click where it wasn't moved; swiped far or fast enough it's thrown (and
    /// its notification dismissed for good), else it springs back
    fn pop_release(&mut self) {
        let Some(pp) = self.pop_press.take() else { return };
        let list = pp.list.is_some();
        if !pp.dragging { match pp.list { Some(h) => self.press_notes(h), None => self.press_popup(pp.id, pp.act) } return; }
        let dx = (pp.last_x - pp.x0) as f32;
        // (a hand that stopped before letting go isn't flicking)
        let speed = if pp.last_t.elapsed() > Duration::from_millis(90) { 0.0 } else { pp.speed as f32 };
        let card_w = self.thrown.as_ref().and_then(|t| t.cards.iter().find(|c| c.id == pp.id && c.phase == thrown::Phase::Held)).map_or(notify::W as f32, |c| c.w);
        let go = dx.abs() > card_w / 3.0 || speed.abs() > 1.2;
        let dir = if dx != 0.0 { dx.signum() } else if speed != 0.0 { speed.signum() } else { 1.0 };
        let mode = Self::throw_mode();
        let held = self.thrown.as_mut().and_then(|t| t.cards.iter_mut().find(|c| c.id == pp.id && c.phase == thrown::Phase::Held));
        match held {
            Some(c) if go => {
                let fast = speed.abs() * 1000.0;
                let vx = dir * if mode == "fall" { fast.clamp(380.0, 2600.0) } else { fast.clamp(1100.0, 3200.0) };
                c.let_go(vx, -520.0, mode);
                if list { notelist::taken(pp.id); }
                self.note_thrown(pp.id);
            }
            Some(c) => c.spring_back(),
            // (no copy: animations off, or it couldn't be made)
            None => if go { if list { self.press_notes(notelist::Hit::Close(pp.id)); } else { self.drop_note(pp.id, 2); } },
        }
        self.draw_thrown();
    }

    /// a popup thrown away: gone for good, out of the notifications' list too, the others closing up
    fn note_thrown(&mut self, id: u32) {
        sounds::play("dismiss");
        if let Some(b) = &self.bus { notify::closed(b, id, 2); }
        self.notes.retain(|n| n.id != id);
        notify::forget(id);
        self.history.retain(|n| n.id != id);
        self.draw_popups();
        self.draw_notes();
        self.draw_hub();
        self.draw_widgets();
        self.refresh();
    }

    /// the swiped popups a frame on: held under the pointer, flying, or back home
    fn draw_thrown(&mut self) {
        let Some(t) = &mut self.thrown else { return };
        if !t.configured { return; }
        if t.frame_asked && !self.in_frame { return; }
        let dt = t.last.elapsed().as_secs_f32();
        t.last = Instant::now();
        let screen = (t.size.0 as f32, t.size.1 as f32);
        let (scale, fx_ms) = (draw::anim_scale(), draw::look().fx_out);
        // (a card held whose notification went meanwhile: it fades away where it is)
        for c in &mut t.cards {
            let there = if c.from_list { self.history.iter().any(|n| n.id == c.id) } else { self.notes.iter().any(|n| n.id == c.id) && !notify::leaving(c.id) };
            if c.hanging() && !there { c.drop_now(); }
        }
        let mut home: Vec<u32> = Vec::new();
        let mut hide: Vec<u32> = Vec::new();
        t.cards.retain_mut(|c| match c.step(dt, screen, scale, fx_ms) {
            thrown::Step::Go => true,
            thrown::Step::Home => { home.push(c.id); false }
            thrown::Step::Gone => false,
        });
        let sc = t.scale;
        let (w, h) = (t.size.0 as i32 * sc, t.size.1 as i32 * sc);
        if t.pool.len() < (w * h * 4) as usize * 2 { let _ = t.pool.resize((w * h * 4) as usize * 2); }
        let Ok((buffer, canvas)) = t.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        let mut touched: Option<(i32, i32, i32, i32)> = None;
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            for c in &mut t.cards {
                let b = c.draw(&mut pm, sc as f32);
                touched = Some(match touched { Some(a) => { let (x0, y0) = (a.0.min(b.0), a.1.min(b.1)); (x0, y0, (a.0 + a.2).max(b.0 + b.2) - x0, (a.1 + a.3).max(b.1 + b.3) - y0) } None => b });
                c.frames += 1;
                // (its copy is on screen: the real card hides now, no gap between the two)
                if c.frames == 2 && (c.hanging() || c.scattered) { hide.push(c.id); }
            }
        }
        let s = t.layer.wl_surface();
        s.set_buffer_scale(sc);
        // (only where a card was or is: the rest of the screen's layer stays as it is, clear)
        for b in [t.prev, touched].into_iter().flatten() { s.damage_buffer(b.0.max(0), b.1.max(0), b.2.max(1), b.3.max(1)); }
        t.prev = touched;
        let more = !t.cards.is_empty();
        if more && !t.frame_asked { t.frame_asked = true; s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(s).is_ok() { t.layer.commit(); }
        // (nothing left on it: the layer goes, a full screen of buffers isn't kept for nothing)
        if !more { self.thrown = None; }
        if !home.is_empty() || !hide.is_empty() {
            for id in home { notify::hold(id, false); notelist::hold(id, false); }
            for id in hide { notify::hold(id, true); notelist::hold(id, true); }
            self.draw_popups();
            self.draw_notes();
        }
    }

    fn hide_popups(&mut self) {
        if let Some(mut p) = self.popups.take() { if let Some(b) = p.blur.take() { b.destroy(); } }
    }

    /// the popups' surface made, resized or let go as the notes come and go; then drawn
    fn draw_popups(&mut self) {
        let _prof = prof::Span::new("draw_popups");
        // (at most one frame at a time: asked again before it's shown, it's drawn once it is)
        if let Some(s) = self.popups.as_ref().filter(|h| h.configured).map(|h| h.layer.wl_surface().clone()) { if self.hold(&s) { return; } }
        // (the dismissed ones that have slid off: let go of now)
        let gone = notify::gone(&self.notes);
        if !gone.is_empty() { self.notes.retain(|n| !gone.contains(&n.id)); for id in &gone { notify::forget(*id); } }
        if self.notes.is_empty() { notify::reset(); self.hide_popups(); return; }
        let hs = notify::heights(&mut self.painter, &self.notes);
        // (and room over them for one dropping in; kept as tall while cards are still gliding up
        // into the room a gone one left, then made shorter)
        let need = notify::total(&hs) + notify::HEAD as u32;
        let moving = notify::arriving(&self.notes);
        let height = match &self.popups { Some(p) if moving && need < p.height => p.height, _ => need };
        if self.popups.is_none() {
            let Some(output) = self.popup_on.take().or_else(|| self.focused_output()) else { return };
            let qh = self.qh.clone();
            let scale = self.outputs.info(&output).map(|i| i.scale_factor).unwrap_or(1).max(1);
            let s = self.compositor.create_surface(&qh);
            let layer = self.layer_shell.create_layer_surface(&qh, s, Layer::Overlay, Some("monolith-native-notifications"), Some(&output));
            // (where Notifications says: Island, dropping out from under the bar in the middle; Side,
            // at one of nine places, clear of the bar where it's on that edge)
            let nv = prefs::load();
            let style = nv["notifications"]["style"].as_str().unwrap_or("island").to_string();
            let pos = if style == "corner" { nv["notifications"]["position"].as_str().unwrap_or("top-right").to_string() } else { "top".to_string() };
            let bar_top = self.island.as_ref().is_some_and(|b| b.top());
            let bar_low = self.island.as_ref().is_some_and(|b| b.low());
            let bar_room = self.island.as_ref().map_or(0, |b| b.reserve());
            let desk_on = self.desk();
            let top_m = (if bar_top && style != "corner" { bar_room + 6 } else if bar_top { 16.max(bar_room + 6) } else { 16 }) - notify::HEAD as i32;
            // (and clear of the dock where it's along the bottom)
            let dock_room = if self.dock_spec.enabled && !desk_on && self.dock_spec.edge == "bottom" { (self.dock_spec.cell + 16.0) as i32 + self.dock_spec.margin as i32 + 8 } else { 0 };
            let bottom_m = (if bar_low { 16.max(bar_room + 6) } else { 16 }).max(dock_room);
            let anchor = match pos.as_str() {
                "top-left" => Anchor::TOP | Anchor::LEFT, "top" => Anchor::TOP, "left" => Anchor::LEFT, "right" => Anchor::RIGHT,
                "bottom-left" => Anchor::BOTTOM | Anchor::LEFT, "bottom" => Anchor::BOTTOM, "bottom-right" => Anchor::BOTTOM | Anchor::RIGHT,
                _ => Anchor::TOP | Anchor::RIGHT,
            };
            layer.set_anchor(anchor);
            layer.set_exclusive_zone(-1);
            let (mt, mb) = (if anchor.contains(Anchor::TOP) { top_m } else { 0 }, if anchor.contains(Anchor::BOTTOM) { bottom_m } else { 0 });
            // (at a side its surface reaches the screen's edge: the cards stand in from it inside the surface)
            notify::set_side(if anchor.contains(Anchor::RIGHT) { 1 } else if anchor.contains(Anchor::LEFT) { -1 } else { 0 });
            // (a taskbar down that side: clear of it)
            let side_room = |side: u8| self.island.as_ref().filter(|b| b.side == side).map_or(0, |b| b.reserve());
            layer.set_margin(mt, if anchor.contains(Anchor::RIGHT) { side_room(2) } else { 0 }, mb, if anchor.contains(Anchor::LEFT) { side_room(1) } else { 0 });
            layer.set_size(notify::width(), height);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            // (no frost behind them: the shell's popups are plain see-through cards)
            let blur: Option<ExtBackgroundEffectSurfaceV1> = None;
            layer.commit();
            let pool = SlotPool::new((notify::width() * 600 * 4) as usize * (scale * scale) as usize, &self.shm).expect("popup pool");
            self.popups = Some(Popups { output, anchor, room: (mt, mb), layer, blur, pool, scale, height, configured: false, boxes: Vec::new(), hover: None });
            return;
        }
        let compositor = &self.compositor;
        let pressed = self.pop_press.as_ref().filter(|pp| pp.list.is_none()).map(|pp| pp.id);
        let Some(p) = self.popups.as_mut() else { return };
        if p.height != height {
            // a new size: drawn once the compositor says it's taken
            p.height = height;
            p.layer.set_size(notify::width(), height);
            if !(p.configured && size_with_picture()) { p.configured = false; p.layer.commit(); return; }
        }
        if !p.configured { return; }
        let sc = p.scale;
        let (w, h) = (notify::width() as i32 * sc, height as i32 * sc);
        let Ok((buffer, canvas)) = p.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        p.boxes = notify::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, &self.notes, &hs, p.hover);
        if let (Some(b), Ok(region)) = (&p.blur, Region::new(compositor)) {
            for (x, y, ww, hh) in notify::blur_rects(&hs) { region.add(x, y, ww, hh); }
            b.set_blur_region(Some(region.wl_region()));
        }
        let s = p.layer.wl_surface();
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if notify::arriving(&self.notes) || height > need { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        // (the pointer only on the cards: not on the room over them, nor where a gone one was)
        if let Ok(region) = Region::new(compositor) {
            for (x, y, ww, hh) in notify::rests(&self.notes, &hs, pressed) { region.add(x, y, ww, hh); }
            s.set_input_region(Some(region.wl_region()));
        }
        if buffer.attach_to(s).is_ok() { p.layer.commit(); }
    }

    fn popup_hit(&self, x: f64, y: f64) -> Option<(u32, Option<String>)> {
        let p = self.popups.as_ref()?;
        let (x, y) = (x as f32, y as f32);
        p.boxes.iter().find(|(bx, by, bw, bh, _, _)| x >= *bx && x <= bx + bw && y >= *by && y <= by + bh).map(|b| (b.4, b.5.clone()))
    }

    /// a click on a card: its button's action (or "default"), then it goes
    fn press_popup(&mut self, id: u32, action: Option<String>) {
        // (its ×: gone, nothing invoked)
        if action.as_deref() == Some("close") { self.drop_note(id, 2); return; }
        let has_default = self.notes.iter().find(|n| n.id == id).is_some_and(|n| n.actions.iter().any(|a| a.0 == "default"));
        let key = action.or(has_default.then(|| "default".to_string()));
        if let (Some(b), Some(k)) = (&self.bus, key) { notify::invoked(b, id, &k); }
        self.drop_note(id, 2);
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, factor: i32) {
        if let Some(i) = self.bars.iter().position(|b| b.layer.wl_surface() == surface) {
            self.bars[i].scale = factor.max(1);
            self.bars[i].drawn.clear();
            self.draw(i);
        }
        if let Some(e) = self.editor.as_mut().filter(|e| e.win.wl_surface() == surface) { if e.scale != factor.max(1) { e.scale = factor.max(1); self.draw_editor(); } }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, time: u32) {
        if self.typing_asked.as_ref().is_some_and(|a| &a.0 == surface) { self.typing_asked = None; }
        // (another callback for a frame already drawn for: one draw a frame)
        if self.frame_seen.insert(surface.id(), time) == Some(time) { return; }
        // (surfaces come and go: forgotten now and then, at worst one frame drawn twice)
        if self.frame_seen.len() > 256 { self.frame_seen.clear(); }
        self.in_frame = true;
        self.redraw_surface(surface);
        self.in_frame = false;
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl App {
    /// the surface drawn again (an animation's next frame, or a draw that waited for its turn)
    fn redraw_surface(&mut self, surface: &wl_surface::WlSurface) {
        if self.lock.is_some() && self.lock_frame(surface) { return; }
        if self.morph.as_ref().is_some_and(|m| m.layer.wl_surface() == surface) { self.draw_morph(); }
        else if self.fall.as_ref().is_some_and(|f| f.parts.iter().any(|p| p.layer.wl_surface() == surface)) { self.draw_fall(Some(surface)); }
        else if self.hub.as_ref().is_some_and(|h| h.p.layer.wl_surface() == surface) { self.draw_hub(); }
        else if self.ws_anims.iter().any(|a| a.layer.wl_surface() == surface) { self.draw_ws_on(Some(surface)); }
        else if self.launcher.as_ref().is_some_and(|l| l.p.layer.wl_surface() == surface) { self.draw_launcher(); }
        else if self.popups.as_ref().is_some_and(|p| p.layer.wl_surface() == surface) { self.draw_popups(); }
        else if let Some(i) = self.quick.iter().position(|q| q.bar.as_ref().is_some_and(|b| b.layer.wl_surface() == surface)) { if let Some(b) = &mut self.quick[i].bar { b.frame_asked = false; } self.draw_quick(i); }
        else if self.thrown.as_ref().is_some_and(|t| t.layer.wl_surface() == surface) { if let Some(t) = &mut self.thrown { t.frame_asked = false; } self.draw_thrown(); }
        else if self.osd.as_ref().is_some_and(|o| o.layer.wl_surface() == surface) { self.draw_osd(); }
        else if self.mini_edit.as_ref().is_some_and(|e| e.layer.wl_surface() == surface) { if let Some(e) = &mut self.mini_edit { e.frame_asked = false; } self.draw_mini_edit(); }
        else if self.alt_win.as_ref().is_some_and(|a| a.layer.wl_surface() == surface) { if let Some(a) = &mut self.alt_win { a.frame_asked = false; } self.draw_alt(); }
        else if self.welcome.as_ref().is_some_and(|w| w.layer.wl_surface() == surface) { self.draw_welcome(); }
        else if self.notelist.as_ref().is_some_and(|n| n.p.layer.wl_surface() == surface) { self.draw_notes(); }
        else if self.sysdrop.as_ref().is_some_and(|n| n.p.layer.wl_surface() == surface) { self.draw_sys(); }
        else if self.sound.as_ref().is_some_and(|n| n.p.layer.wl_surface() == surface) { self.draw_sound(); }
        else if self.peek.as_ref().is_some_and(|n| n.p.layer.wl_surface() == surface) { self.draw_peek(); }
        else if self.polkit_win.as_ref().is_some_and(|n| n.p.layer.wl_surface() == surface) { self.draw_polkit(); }
        else if self.menu.as_ref().is_some_and(|m| m.p.layer.wl_surface() == surface) { self.draw_menu(); }
        else if self.menu_list.as_ref().is_some_and(|m| m.p.layer.wl_surface() == surface) { self.draw_menu_win(true); }
        else if self.settings_win.as_ref().is_some_and(|w| w.p.layer.wl_surface() == surface) { self.draw_settings(); }
        else if self.appimg_win.as_ref().is_some_and(|w| w.p.layer.wl_surface() == surface) { self.draw_appimages(); }
        else if self.dock_pick.as_ref().is_some_and(|w| w.p.layer.wl_surface() == surface) { self.draw_dock_pick(); }
        else if let Some(pk) = self.picker.as_mut().filter(|p| p.p.layer.wl_surface() == surface) {
            pk.frame_pending = false;
            if pk.dirty { self.draw_picker(); }
        }
        else if self.capture.as_ref().is_some_and(|c| c.surfs.iter().any(|f| f.layer.wl_surface() == surface)) { self.draw_capture(); }
        else if self.shot_prev.as_ref().is_some_and(|w| w.layer.wl_surface() == surface) { self.draw_shot(); }
        else if self.editor.as_ref().is_some_and(|w| w.win.wl_surface() == surface) { self.draw_editor(); }
        else if self.widedit.as_ref().is_some_and(|we| we.surfs.iter().any(|sf| sf.layer.wl_surface() == surface)) { self.draw_widedit_on(Some(surface)); }
        else if let Some(i) = self.bars.iter().position(|b| b.layer.wl_surface() == surface) {
            // (arranging with nothing sliding: the wiggle alone, 30 frames a second is plenty)
            let was = std::mem::take(&mut self.bars[i].frame_asked);
            if was && self.task_edit && self.task_drag.is_none() && self.task_offs.iter().all(|o| *o == 0.0) && self.bars[i].drawn_at.elapsed() < Duration::from_millis(30) {
                let s = self.bars[i].layer.wl_surface().clone();
                self.bars[i].frame_asked = true;
                s.frame(&self.qh, FrameCallbackData(s.clone()));
                s.commit();
                return;
            }
            self.bars[i].drawn.clear();
            self.draw(i);
        }
        else if let Some(i) = self.bars.iter().position(|b| b.dock.as_ref().is_some_and(|d| d.layer.wl_surface() == surface)) {
            if let Some(d) = &mut self.bars[i].dock { d.frame_asked = false; }
            self.draw_dock(i);
        }
        else if let Some(i) = self.bars.iter().position(|b| b.minis.iter().any(|m| m.layer.wl_surface() == surface)) {
            for m in &mut self.bars[i].minis { if m.layer.wl_surface() == surface { m.frame_asked = false; } }
            self.draw_minis(i);
        }
        else if let Some(i) = self.widgets.iter().position(|w| w.layer.wl_surface() == surface) {
            // (the lumen clock and the turning record: drawn every frame, so they move as evenly as
            // the screen does. Skipping frames (asking for one and drawing nothing) made them lag:
            // a frame asked for with nothing new isn't sent on time)
            let w = &mut self.widgets[i];
            w.frame_asked = false;
            self.draw_widget(i);
            // (the second's refresh that waited for this frame: now, as if not in a frame (the
            // bar's draws paced as usual, this clock not drawn twice))
            if self.refresh_wait && matches!(self.widgets.get(i).map(|w| w.spec.face.as_str()), Some("lumen" | "round")) { self.in_frame = false; self.refresh(); self.in_frame = true; }
        }
    }

    /// a key pressed: while what was typed is still arriving (typed.rs: letters rising in, the
    /// caret gliding), the window with the keyboard is drawn again, a frame at a time (each draw
    /// waits for the screen's frame itself). It ends once the text has settled.
    fn typing_kick(&mut self) {
        self.typing_key = Instant::now();
        if self.typing_on || !draw::animations_on() { return; }
        self.typing_on = true;
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(5)), |_, _, app: &mut App| {
            if typed::moving() {
                if let Some(s) = app.kb_on.clone() { app.redraw_typing(&s); }
            } else if app.typing_key.elapsed() > Duration::from_millis(200) {
                // (the key's own draw has long been made: nothing came of it, or it's all there)
                app.typing_on = false;
                app.typing_asked = None;
                return calloop::timer::TimeoutAction::Drop;
            }
            calloop::timer::TimeoutAction::ToDuration(Duration::from_millis(5))
        });
    }

    /// the window being typed in, drawn again for its text's next frame
    fn redraw_typing(&mut self, s: &wl_surface::WlSurface) {
        // (the lock screen isn't one of the windows that wait for the screen's frame themselves:
        // some 80 times a second is as fast as its dots need)
        // (the lock screen draws its dots with its own frames: locking.rs)
        if self.lock.is_some() {}
        else if self.picker.as_ref().is_some_and(|p| p.p.layer.wl_surface() == s) { self.draw_picker(); }
        // (the others: asked for the screen's next frame and drawn with it, as their own
        // animations are. A window that asked for that frame itself is still drawn once: frame())
        else if !self.typing_asked.as_ref().is_some_and(|a| &a.0 == s && a.1.elapsed() < Duration::from_millis(120)) {
            s.frame(&self.qh, FrameCallbackData(s.clone()));
            s.commit();
            self.typing_asked = Some((s.clone(), Instant::now()));
        }
    }

    /// whether to wait with this draw: the surface's last frame isn't on screen yet (it's drawn
    /// once that frame is, by pace_done). Otherwise the compositor is asked to tell when this one is
    fn hold(&mut self, s: &wl_surface::WlSurface) -> bool {
        let e = self.pace.entry(s.id()).or_insert_with(|| (None, false, s.clone(), 0));
        if self.in_frame {
            // (a frame's own draw is this frame's picture too: what's asked for after it (the
            // pointer's next step, a millisecond later) waits for the next frame like any other.
            // It used to be drawn at once, a second whole picture for the same frame of the
            // screen, and the frame after came late for it)
            e.0 = Some(Instant::now());
            e.1 = false;
            e.3 = e.3.wrapping_add(1);
            s.frame(&self.qh, PaceFrame(s.clone(), e.3));
            return false;
        }
        // (no answer in a while, a surface not on screen: not waited for)
        if let Some(waited) = e.0.map(|t| t.elapsed()).filter(|w| *w < PACE_WAIT) {
            // (and a draw that waits is looked at again when the wait is over. It used to be drawn
            // only when the answer came, the next thing asked for a draw, or the once-a-second
            // look: when a frame's answer went missing, what had changed showed up to a second
            // late, and a run of such draws moved a few times a second)
            if !std::mem::replace(&mut e.1, true) {
                let _ = self.handle.insert_source(Timer::from_duration(PACE_WAIT - waited + Duration::from_millis(1)), |_, _, app: &mut App| { app.pace_flush(); TimeoutAction::Drop });
            }
            return true;
        }
        e.0 = Some(Instant::now());
        e.1 = false;
        e.3 = e.3.wrapping_add(1);
        s.frame(&self.qh, PaceFrame(s.clone(), e.3));
        false
    }

    /// a frame on screen: the draw that waited for it, if any
    fn pace_done(&mut self, s: &wl_surface::WlSurface, turn: u32) {
        let Some(e) = self.pace.get_mut(&s.id()) else { return };
        // (the answer to an older draw's question, another was drawn since: not this one's)
        if e.3 != turn { return; }
        e.0 = None;
        if e.1 {
            // (once everything that came with this frame is seen to: when the surface's own
            // frame draw is among it, that one is the picture, and this isn't drawn as well)
            let s = s.clone();
            self.handle.insert_idle(move |app: &mut App| {
                let waits = app.pace.get_mut(&s.id()).is_some_and(|e| e.0.is_none() && std::mem::take(&mut e.1));
                if waits { app.redraw_surface(&s); }
            });
        }
    }

    /// the menus with Cyberpunk's moving lines kept: 0 the quick menu, 1 the launcher, 2 Settings
    fn scan_panel(&mut self, which: u8) -> Option<&mut Panel> {
        match which { 0 => self.hub.as_mut().map(|h| &mut h.p), 1 => self.launcher.as_mut().map(|l| &mut l.p), _ => self.settings_win.as_mut().map(|w| &mut w.p) }
    }

    /// The screen showed a menu's last picture and its lines move (Cyberpunk): the next one, in
    /// step with the screen. From what's kept when the menu is as it was (a copy and the bar's
    /// rows: a fraction of a millisecond); drawn whole when something on it moves or changed,
    /// and kept anew once it has been left alone a moment.
    fn scan_frame(&mut self, s: &wl_surface::WlSurface, turn: u32) {
        let which = if self.hub.as_ref().is_some_and(|h| h.p.layer.wl_surface() == s) { 0 }
            else if self.launcher.as_ref().is_some_and(|l| l.p.layer.wl_surface() == s) { 1 }
            else if self.settings_win.as_ref().is_some_and(|w| w.p.layer.wl_surface() == s) { 2 } else { return };
        // (a draw asked for meanwhile waits for this frame: it's the picture, drawn whole)
        let waiting = self.pace.get(&s.id()).is_some_and(|e| e.1);
        let Some(p) = self.scan_panel(which) else { return };
        if p.scan_turn != turn { return; }
        // (that draw is for something on it, though it's made from here)
        if waiting { p.touched = Instant::now(); }
        let still = !waiting && p.closing.is_none() && p.configured && !p.more && p.fresh == 0 && p.lin().0 >= 1.0 && !draw::jiggling() && finish::scan_live();
        let quick = still && p.scan.ready();
        if still && !quick && p.touched.elapsed() >= SCAN_QUIET { p.scan_build = true; }
        let was = std::mem::replace(&mut self.in_frame, true);
        if !(quick && self.scan_paint(which)) {
            self.scan_call = true;
            match which { 0 => self.draw_hub(), 1 => self.draw_launcher(), _ => self.draw_settings() }
            self.scan_call = false;
            if let Some(p) = self.scan_panel(which) { p.scan_build = false; }
        }
        self.in_frame = was;
    }

    /// a kept menu's next picture: the lines where they are now. False: not made (drawn whole instead)
    fn scan_paint(&mut self, which: u8) -> bool {
        let _prof = prof::Span::new("scan_frame");
        let Some(s) = self.scan_panel(which).map(|p| p.layer.wl_surface().clone()) else { return false };
        let qh = self.qh.clone();
        let Some(p) = self.scan_panel(which) else { return false };
        let (w, h) = p.scan.size();
        let Ok((buffer, canvas)) = p.pool.buffer_exact(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888) else { return false };
        let Some((y0, y1)) = p.scan.paint(canvas) else { return false };
        // (only the rows the bar left and came to, unless the light rows moved on too)
        if y1 > y0 { s.damage_buffer(0, y0 as i32, w as i32, (y1 - y0) as i32); }
        p.scan_turn = p.scan_turn.wrapping_add(1);
        p.scan_seen = Instant::now();
        s.frame(&qh, ScanFrame(s.clone(), p.scan_turn));
        if buffer.attach_to(&s).is_ok() { p.layer.commit(); }
        // (a draw asked for before this one is on screen waits for it, as after any other picture)
        let e = self.pace.entry(s.id()).or_insert_with(|| (None, false, s.clone(), 0));
        e.0 = Some(Instant::now());
        e.1 = false;
        e.3 = e.3.wrapping_add(1);
        s.frame(&self.qh, PaceFrame(s.clone(), e.3));
        s.commit();
        true
    }

    /// draws still waiting on frames that never came (a surface off screen); gone surfaces forgotten
    fn pace_flush(&mut self) {
        self.pace.retain(|_, e| e.2.is_alive());
        let late: Vec<wl_surface::WlSurface> = self.pace.values_mut().filter(|e| e.1 && e.0.is_none_or(|t| t.elapsed() >= PACE_WAIT)).map(|e| { e.0 = None; e.1 = false; e.2.clone() }).collect();
        // (a draw that waited the whole time: the screen never said the last picture was shown.
        // Counted in the log (every 50th): many of these in a row is a menu moving in jerks)
        if !late.is_empty() {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(late.len() as u32, Ordering::Relaxed) + late.len() as u32;
            if n % 50 < late.len() as u32 { prof::slow(&format!("{n} draws so far waited {} ms for a frame that wasn't answered, last", PACE_WAIT.as_millis()), PACE_WAIT.as_millis() as f64); }
        }
        for s in late { self.redraw_surface(&s); }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState { &mut self.outputs }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_bar(qh, output.clone());
        prefs::mango_settle_soon();
        if let Some(l) = &mut self.lock {
            if let Some(session) = &l.session {
                let scale = self.outputs.info(&output).map(|i| i.scale_factor).unwrap_or(1).max(1);
                let s = self.compositor.create_surface(qh);
                let ls = session.create_lock_surface(s, &output, qh);
                l.surfaces.push(LockSurf::new(output, ls, scale, None, None));
            }
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let name = self.outputs.info(&output).and_then(|i| i.name).unwrap_or_default();
        if let Some(b) = self.bars.iter_mut().find(|b| b.output == output) { b.name = name; b.drawn.clear(); }
        self.refresh();
        // (its name known only now: the widgets placed on it by name)
        self.place_widgets();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.bars.retain(|b| b.output != output);
        self.widgets.retain(|w| w.output != output);
        // (its widgets went with it: placed anew when the monitor is back, though nothing else changed)
        self.widget_specs.clear();
        if self.hub.as_ref().is_some_and(|h| h.p.output == output) { self.hub = None; }
        if self.launcher.as_ref().is_some_and(|l| l.p.output == output) { self.launcher = None; }
        if self.popups.as_ref().is_some_and(|p| p.output == output) { self.popups = None; self.draw_popups(); }
        if self.osd.as_ref().is_some_and(|o| o.output == output) { self.osd = None; }
        if self.perf.as_ref().is_some_and(|o| o.output == output) { self.perf = None; }
    }
}

/// a cover's one see-through pixel, stretched over the screen (it only takes clicks)
fn fill_cover(p: &mut Panel, c: &LayerSurfaceConfigure) {
    if let Ok((buffer, canvas)) = p.pool.buffer_exact(1, 1, 4, wl_shm::Format::Argb8888) {
        canvas.fill(0);
        if let Some(v) = &p.viewport { v.set_destination(c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32); }
        let _ = buffer.attach_to(p.cover.wl_surface());
        p.cover.wl_surface().damage_buffer(0, 0, 1, 1);
        p.cover.commit();
    }
}

/// a menu's frame, just before it's sent, while one menu turns into another (Panel::morph):
/// the one coming out of the other hands its finished picture to the journey and stays clear
/// itself until that has arrived
fn morph_feed(m: &mut Option<morph::Morph>, state: u8, still: Option<&Vec<u8>>, canvas: &mut [u8], w: usize, h: usize) {
    if state != 2 { return; }
    if let Some(m) = m {
        // (a buffer can be a little longer than its picture: the picture's own bytes)
        if let Some(v) = still.filter(|v| v.len() >= w * h * 4 && w > 0 && h > 0) {
            if m.new.as_ref().is_none_or(|n| (n.w, n.h) != (w, h)) { m.new = Some(morph::Pic { px: v[..w * h * 4].to_vec(), w, h }); }
        }
    }
    canvas.fill(0);
}

fn set_blur(p: &mut Panel, compositor: &CompositorState, r: i32) {
    p.blur_r = r;
    p.blur_state = 2;
    // (as round as the menu is drawn: Roundness and the style, square when they're square; a fixed
    // corner showed the blur past a rounder menu's corners, or round behind a square one)
    let z = |v: f32| (v * p.zoom).round() as i32;
    let r = z(draw::corner_now(r as f32, p.size.0 as f32, p.size.1 as f32));
    if let (Some(b), Ok(region)) = (&p.blur, Region::new(compositor)) {
        for (x, y, w, h) in hub::blur_rects(z(p.size.0 as f32), z(p.size.1 as f32), r) { region.add(x, y, w, h); }
        b.set_blur_region(Some(region.wl_region()));
    }
}

/// the blur behind a menu, by how far it's opened. None until the menu is nearly whole
/// (draw::BLUR_FROM): a blur can't fade, so under a menu still faint it was a bright blurred box
/// flashing up with nothing on it. Then at the animation's shape (`anim`, as the picture is,
/// draw::anim_box), and the whole menu's once it's open
/// the control center to `ww` × `want`: its height gliding there (the surface as tall as the
/// taller meanwhile, the panel in its middle), or at once (another width, or nothing shown yet)
/// Whether a surface's new size goes with its next picture, in one commit. On Hyprland a surface
/// told to be another size shows the picture it has stretched to that size until the next one
/// comes: a frame of the menu pulled out of shape each time it changed size (the control center
/// going to another tab, the dock getting an app). There the size is only said, and the picture
/// drawn right after carries it; elsewhere it's sent and drawn once the compositor answers.
fn size_with_picture() -> bool { hypr::here() }

/// a menu's surface made another size: true when it's to be drawn now (see size_with_picture),
/// else it's drawn once it's configured
fn panel_size(p: &mut Panel, size: (u32, u32)) -> bool {
    p.size = size;
    p.layer.set_size(size.0, size.1);
    if p.configured && size_with_picture() { return true; }
    p.configured = false;
    p.layer.commit();
    false
}

fn hub_resize(h: &mut HubWin, ww: u32, want: u32, screen: (u32, u32), glide: bool) {
    // (another width, or another place on the screen (another page's own place: Gaming): its box
    // glides there, size and place both, inside a surface over the two; before, it changed at once)
    if glide && draw::anim_speed() > 0.0 && h.p.configured && h.p.closing.is_none() && screen.0 > 0 {
        let (nt, nl) = hub_place(screen, (ww, want), h.tab);
        let (ct, cl) = hub_place(screen, h.p.size, h.tab);
        let elsewhere = ww != h.p.size.0 || (cl - h.at.0).abs() > 1 || (ct - h.at.1).abs() > 1 || h.bx.is_some();
        if elsewhere {
            // (the box as it is now, on the screen)
            let cur = match &mut h.bx {
                Some(b) => { let r = b.now().0; [r[0] + h.at.0 as f32, r[1] + h.at.1 as f32, r[2], r[3]] }
                None => { let gh = h.ht.now().clamp(1.0, h.p.size.1 as f32); [h.at.0 as f32, h.at.1 as f32 + (h.p.size.1 as f32 - gh) / 2.0, h.p.size.0 as f32, gh] }
            };
            let to = [nl as f32, nt as f32, ww as f32, want as f32];
            let (ux, uy) = (cur[0].min(to[0]).floor(), cur[1].min(to[1]).floor());
            let (ux1, uy1) = ((cur[0] + cur[2]).max(to[0] + to[2]).ceil(), (cur[1] + cur[3]).max(to[1] + to[3]).ceil());
            h.bx = Some(BoxGlide { from: [cur[0] - ux, cur[1] - uy, cur[2], cur[3]], to: [to[0] - ux, to[1] - uy, to[2], to[3]], t0: None, dur: draw::ms(320.0) });
            h.ht = draw::Tween::at(want as f32);
            h.ht_wait = None;
            let size = ((ux1 - ux) as u32, (uy1 - uy) as u32);
            h.place_next = Some((uy as i32, ux as i32));
            if size != h.p.size { panel_size(&mut h.p, size); }
            return;
        }
    }
    let glide = glide && draw::anim_speed() > 0.0 && h.p.configured && h.p.closing.is_none() && ww == h.p.size.0;
    let tall = if glide {
        let from = h.ht.now();
        h.ht.go(want as f32, draw::ms(320.0), draw::STANDARD);
        (from.ceil() as u32).max(want).max(h.p.size.1.min(from.ceil() as u32))
    } else { h.ht = draw::Tween::at(want as f32); want };
    if (ww, tall) == h.p.size { return; }
    let grows = glide && tall > h.p.size.1;
    if screen.0 > 0 { h.place_next = Some(hub_place(screen, (ww, tall), h.tab)); }
    // (drawn once it's that size: its glide starts then, and an opening it interrupted starts over)
    if !panel_size(&mut h.p, (ww, tall)) {
        if grows { h.ht_wait = Some(h.ht.start()); }
        if h.p.closing.is_none() && h.p.opened.elapsed() < Duration::from_millis(600) && !glide { h.reopen = true; }
    }
}

fn blur_follow(p: &mut Panel, compositor: &CompositorState, progress: f32, alpha: f32, anim: draw::Anim) {
    let Some(b) = &p.blur else { return };
    let t = progress.clamp(0.0, 1.0);
    // (a style's own effect: the blur comes on once the menu's there enough, as the shell timed it)
    if let draw::Anim::Fx(kind) = anim {
        let (come, go) = fx::blur_moments(kind);
        let on = t >= 0.999 || if alpha >= 0.0 { alpha >= come } else { 1.0 + alpha > go };
        if on { if p.blur_state != 2 { let r = p.blur_r; set_blur(p, compositor, r); } }
        else if p.blur_state != 0 { b.set_blur_region(None); p.blur_state = 0; }
        return;
    }
    if alpha < draw::BLUR_FROM {
        if p.blur_state != 0 { b.set_blur_region(None); p.blur_state = 0; }
        return;
    }
    let (sx, sy, dy) = draw::anim_box(anim, t, 1.0);
    let dx = draw::anim_dx(anim, t, p.size.0 as f32 * p.zoom).round() as i32;
    if t >= 0.999 || ((sx, sy, dy) == (1.0, 1.0, 0.0) && dx == 0) {
        if p.blur_state != 2 { let r = p.blur_r; set_blur(p, compositor, r); }
        return;
    }
    let (w, h) = (p.size.0 as f32 * p.zoom, p.size.1 as f32 * p.zoom);
    let dy = dy * p.zoom;
    let (bw, bh) = ((w * sx).round() as i32, (h * sy).round() as i32);
    let (bx, by) = (((w - bw as f32) / 2.0).round() as i32, ((h - bh as f32) / 2.0 + dy).round() as i32);
    if let Ok(region) = Region::new(compositor) {
        let r = ((draw::corner_now(p.blur_r as f32, w, h) * sx.min(sy)) as i32).min(bh / 2).max(0);
        for (x, y, rw, rh) in hub::blur_rects(bw, bh, r) { if rw > 0 && rh > 0 { region.add(bx + dx + x, by + y, rw, rh); } }
        b.set_blur_region(Some(region.wl_region()));
        p.blur_state = 1;
    }
}

impl smithay_client_toolkit::shell::xdg::window::WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, w: &smithay_client_toolkit::shell::xdg::window::Window) {
        if self.editor.as_ref().is_some_and(|e| &e.win == w) { self.editor = None; }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, w: &smithay_client_toolkit::shell::xdg::window::Window, c: smithay_client_toolkit::shell::xdg::window::WindowConfigure, _: u32) {
        let Some(e) = self.editor.as_mut().filter(|e| &e.win == w) else { return };
        // (the size the desktop gives it, or its own: 1280 × 860)
        e.size = (c.new_size.0.map_or(e.size.0, |v| v.get()).max(400), c.new_size.1.map_or(e.size.1, |v| v.get()).max(300));
        e.configured = true;
        self.in_frame = true;
        self.draw_editor();
        self.in_frame = false;
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.bars.retain(|b| &b.layer != layer);
        self.icon_closed(layer);
        if self.morph.as_ref().is_some_and(|m| &m.layer == layer) { self.morph_end(); }
        if self.launcher_old.as_ref().is_some_and(|l| &l.p.layer == layer || &l.p.cover == layer) { self.launcher_old = None; }
        if self.hub.as_ref().is_some_and(|h| &h.p.layer == layer || &h.p.cover == layer) { self.hub = None; }
        if self.launcher.as_ref().is_some_and(|l| &l.p.layer == layer || &l.p.cover == layer) { self.launcher = None; }
        if self.popups.as_ref().is_some_and(|p| &p.layer == layer) { self.popups = None; }
        if self.menu.as_ref().is_some_and(|m| &m.p.layer == layer || &m.p.cover == layer) { self.menu = None; self.menu_list = None; }
        if self.menu_list.as_ref().is_some_and(|m| &m.p.layer == layer || &m.p.cover == layer) { self.menu_list = None; }
        if self.picker.as_ref().is_some_and(|p| &p.p.layer == layer || &p.p.cover == layer) { self.picker = None; }
        if self.settings_win.as_ref().is_some_and(|w| &w.p.layer == layer || &w.p.cover == layer) { self.settings_win = None; }
        if self.appimg_win.as_ref().is_some_and(|w| &w.p.layer == layer || &w.p.cover == layer) { self.appimg_win = None; }
        if self.dock_pick.as_ref().is_some_and(|w| &w.p.layer == layer || &w.p.cover == layer) { self.dock_pick = None; }
        if self.shot_prev.as_ref().is_some_and(|w| &w.layer == layer) { self.shot_prev = None; }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        // (a shadow's own surface, Hyprland: it may be drawn on now)
        if shadow::own_layers() {
            let id = layer.wl_surface().id();
            let link = self.shadow_links.borrow().iter().filter_map(|w| w.upgrade()).find(|l| l.borrow().is(&id));
            if let Some(link) = link { link.borrow_mut().configured(); return; }
        }
        // (a Quick access strip: clear, it only takes the pointer)
        if self.quick.iter().any(|q| q.strips.iter().any(|(_, l)| l == layer)) {
            let (w, h) = (c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32);
            if let Ok((buffer, canvas)) = self.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) {
                canvas.fill(0);
                let s = layer.wl_surface();
                s.damage_buffer(0, 0, w, h);
                if buffer.attach_to(s).is_ok() { layer.commit(); }
            }
            return;
        }
        if let Some(i) = self.quick.iter().position(|q| q.bar.as_ref().is_some_and(|b| &b.layer == layer)) {
            if let Some(b) = &mut self.quick[i].bar { b.size = (c.new_size.0.max(1), c.new_size.1.max(1)); b.configured = true; }
            // (its new size: drawn now, not held for a frame that won't come before it's drawn)
            if let Some(id) = self.quick[i].bar.as_ref().map(|b| b.layer.wl_surface().id()) { self.pace.remove(&id); }
            if let Some(b) = &mut self.quick[i].bar { b.frame_asked = false; }
            self.draw_quick(i);
            return;
        }
        if self.bars.iter().any(|b| b.dock.as_ref().is_some_and(|d| d.edge.as_ref() == Some(layer))) {
            let (w, h) = (c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32);
            if let Ok((buffer, canvas)) = self.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) {
                canvas.fill(0);
                let s = layer.wl_surface();
                s.damage_buffer(0, 0, w, h);
                if buffer.attach_to(s).is_ok() { layer.commit(); }
            }
            return;
        }
        if let Some(i) = self.bars.iter().position(|b| b.edge.as_ref() == Some(layer)) {
            let (w, h) = (c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32);
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("taskbar edge: configured {w}x{h}"); }
            if let Ok((buffer, canvas)) = self.pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) {
                canvas.fill(0);
                let s = layer.wl_surface();
                s.damage_buffer(0, 0, w, h);
                if buffer.attach_to(s).is_ok() { layer.commit(); }
            }
            let _ = i;
            return;
        }
        if let Some(i) = self.bars.iter().position(|b| &b.layer == layer) {
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("taskbar: configured {:?}", c.new_size); }
            let b = &mut self.bars[i];
            b.configured = true;
            b.drawn.clear();
            self.draw(i);
            return;
        }
        if let Some(i) = self.bars.iter().position(|b| b.dock.as_ref().is_some_and(|d| &d.layer == layer)) {
            if let Some(d) = &mut self.bars[i].dock { d.configured = true; d.drawn.clear(); if c.new_size.0 > 0 { d.size = c.new_size; } }
            self.draw_dock(i);
            return;
        }
        // (a strip that keeps windows clear of the mini bars: clear, taking nothing)
        if let Some(z) = self.bars.iter_mut().flat_map(|b| b.mini_zones.iter_mut()).find(|z| &z.2 == layer) {
            if hide_layer(&z.2, &self.compositor, &mut self.pool) { z.2.commit(); }
            z.3 = true;
            return;
        }
        if let Some(e) = self.mini_edit.as_mut().filter(|e| &e.layer == layer) { e.size = c.new_size; e.configured = true; self.draw_mini_edit(); return; }
        if let Some((i, k)) = self.bars.iter().enumerate().find_map(|(i, b)| b.minis.iter().position(|m| &m.layer == layer).map(|k| (i, k))) {
            let m = &mut self.bars[i].minis[k];
            m.configured = true;
            m.drawn.clear();
            self.draw_minis(i);
            return;
        }
        if self.icon_configure(layer, &c) { return; }
        if let Some(i) = self.bars.iter().position(|b| &b.wall.layer == layer) {
            let b = &mut self.bars[i];
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("wall configure {:?} (was {:?}) scale {}", c.new_size, b.wall.size, b.scale); }
            if c.new_size != b.wall.size { b.wall.size = c.new_size; b.wall.path = None; b.wall.shown = None; b.wall.fx = None; b.wall.turn = b.wall.turn.wrapping_add(1); }
            self.load_wall(i);
            self.place_widgets();
            return;
        }
        if let Some(i) = self.widgets.iter().position(|w| &w.layer == layer) {
            let w = &mut self.widgets[i];
            w.configured = true;
            w.drawn.clear();
            if let (Some(b), Ok(region)) = (&w.blur, Region::new(&self.compositor)) {
                for (x, y, ww, hh) in widgets::blur_shape(&w.spec, self.history.len()) { region.add(x, y, ww, hh); }
                b.set_blur_region(Some(region.wl_region()));
            }
            self.draw_widget(i);
            return;
        }
        if let Some(o) = &mut self.osd {
            if &o.layer == layer { o.configured = true; self.draw_osd(); return; }
        }
        if let Some(o) = &mut self.perf {
            if &o.layer == layer { o.configured = true; self.draw_perf(); return; }
        }
        if let Some(m) = self.morph.as_mut().filter(|m| &m.layer == layer) { m.configured = true; self.draw_morph(); return; }
        if let Some(p) = self.fall.as_mut().and_then(|f| f.parts.iter_mut().find(|p| &p.layer == layer)) { p.configured = true; self.draw_fall(None); return; }
        if let Some(h) = &mut self.hub {
            if &h.p.cover == layer { fill_cover(&mut h.p, &c); return; }
            if let Some(d) = h.dynm.as_mut().filter(|d| &d.layer == layer) { d.ready(); self.draw_hub(); return; }
            if &h.p.layer == layer {
                h.p.configured = true;
                if std::mem::take(&mut h.reopen) { h.p.opened = Instant::now(); h.p.still = None; }
                if let Some(from) = h.ht_wait.take() { let to = h.ht.goal(); h.ht = draw::Tween::at(from); h.ht.go(to, draw::ms(320.0), draw::STANDARD); }
                set_blur(&mut h.p, &self.compositor, 16); self.draw_hub(); return;
            }
        }
        if let Some(l) = &mut self.launcher {
            if &l.p.cover == layer { fill_cover(&mut l.p, &c); return; }
            if &l.p.layer == layer { l.p.configured = true; set_blur(&mut l.p, &self.compositor, 16); self.draw_launcher(); return; }
        }
        if let Some(p) = &mut self.popups {
            if &p.layer == layer { p.configured = true; self.draw_popups(); return; }
        }
        if let Some(t) = &mut self.thrown {
            if &t.layer == layer { t.size = (c.new_size.0.max(1), c.new_size.1.max(1)); t.configured = true; t.last = Instant::now(); self.draw_thrown(); return; }
        }
        if let Some(aw) = self.alt_win.as_mut().filter(|a| &a.layer == layer) { aw.configured = true; self.draw_alt(); return; }
        if let Some(w) = self.welcome.as_mut().filter(|w| &w.layer == layer) { w.size = c.new_size; w.configured = true; self.draw_welcome(); return; }
        if let Some(i) = self.pins.iter().position(|p| &p.layer == layer) { self.pins[i].configured = true; self.draw_pin(i); return; }
        if let Some(w) = self.shot_prev.as_mut().filter(|w| &w.layer == layer) { w.configured = true; self.draw_shot(); return; }
        if let Some(a) = self.ws_anims.iter_mut().find(|a| &a.layer == layer) { a.size = c.new_size; a.configured = true; self.draw_ws(); return; }
        if let Some(sf) = self.bye.as_mut().and_then(|b| b.surfs.iter_mut().find(|sf| &sf.layer == layer)) { sf.size = c.new_size; sf.configured = true; self.draw_goodbye(); return; }
        if let Some(es) = self.edge_sensors.iter_mut().find(|e| &e.layer == layer) {
            // (nothing to see: a clear pixel stretched over it, so it's there to rest the pointer on)
            if let Ok((buffer, canvas)) = es.pool.buffer_exact(1, 1, 4, wl_shm::Format::Argb8888) {
                canvas[..4].fill(0);
                if let Some(v) = &es.viewport { v.set_destination(c.new_size.0.max(1) as i32, c.new_size.1.max(1) as i32); }
                let _ = buffer.attach_to(es.layer.wl_surface());
                es.layer.wl_surface().damage_buffer(0, 0, 1, 1);
                es.layer.commit();
            }
            return;
        }
        if let Some(d) = self.dim.iter_mut().find(|d| &d.layer == layer) { d.size = c.new_size; d.configured = true; self.dim_tick(); return; }
        if let Some(f) = self.frame_parts.iter_mut().find(|f| &f.layer == layer) { f.size = c.new_size; f.configured = true; f.drawn.clear(); self.draw_frame(); return; }
        if let Some(we) = &mut self.widedit {
            if let Some(sf) = we.surfs.iter_mut().find(|sf| &sf.layer == layer) { sf.size = c.new_size; sf.configured = true; sf.dirty = true; self.draw_widedit(); return; }
        }
        if let Some(cw) = &mut self.capture {
            if let Some(sf) = cw.surfs.iter_mut().find(|sf| &sf.layer == layer) { sf.size = c.new_size; sf.configured = true; self.draw_capture(); return; }
        }
        if let Some(w) = &mut self.dock_pick {
            if &w.p.cover == layer { fill_cover(&mut w.p, &c); return; }
            if &w.p.layer == layer { w.p.configured = true; set_blur(&mut w.p, &self.compositor, 22); self.draw_dock_pick(); return; }
        }
        if let Some(w) = &mut self.appimg_win {
            if &w.p.cover == layer { fill_cover(&mut w.p, &c); return; }
            if &w.p.layer == layer { w.p.configured = true; set_blur(&mut w.p, &self.compositor, 22); self.draw_appimages(); return; }
        }
        if let Some(p) = &mut self.preview_win {
            if &p.cover == layer { fill_cover(p, &c); return; }
            if &p.layer == layer { p.configured = true; self.draw_preview(); return; }
        }
        if let Some(w) = &mut self.polkit_win {
            if &w.p.cover == layer { fill_cover(&mut w.p, &c); return; }
            if &w.p.layer == layer { w.p.configured = true; set_blur(&mut w.p, &self.compositor, 18); self.draw_polkit(); return; }
        }
        if let Some(n) = &mut self.sound {
            if &n.p.cover == layer { fill_cover(&mut n.p, &c); return; }
            if &n.p.layer == layer { n.p.configured = true; set_blur(&mut n.p, &self.compositor, 24); self.draw_sound(); return; }
        }
        if let Some(n) = &mut self.peek {
            if &n.p.cover == layer { fill_cover(&mut n.p, &c); return; }
            if &n.p.layer == layer { n.p.configured = true; set_blur(&mut n.p, &self.compositor, 18); self.draw_peek(); return; }
        }
        if let Some(n) = &mut self.winmenu {
            if &n.p.cover == layer { fill_cover(&mut n.p, &c); return; }
            if &n.p.layer == layer { n.p.configured = true; set_blur(&mut n.p, &self.compositor, 16); self.draw_winmenu(); return; }
        }
        if let Some(n) = &mut self.sysdrop {
            if &n.p.cover == layer { fill_cover(&mut n.p, &c); return; }
            if &n.p.layer == layer { n.p.configured = true; set_blur(&mut n.p, &self.compositor, 24); self.draw_sys(); return; }
        }
        if let Some(n) = &mut self.notelist {
            if &n.p.cover == layer { fill_cover(&mut n.p, &c); return; }
            if &n.p.layer == layer { n.p.configured = true; set_blur(&mut n.p, &self.compositor, 24); self.draw_notes(); return; }
        }
        if let Some(m) = &mut self.menu {
            if &m.p.cover == layer { fill_cover(&mut m.p, &c); return; }
            if &m.p.layer == layer { m.p.configured = true; set_blur(&mut m.p, &self.compositor, 16); self.draw_menu(); return; }
        }
        if let Some(m) = &mut self.menu_list {
            if &m.p.cover == layer { fill_cover(&mut m.p, &c); return; }
            if &m.p.layer == layer { m.p.configured = true; set_blur(&mut m.p, &self.compositor, 16); self.draw_menu_win(true); return; }
        }
        if let Some(pk) = &mut self.picker {
            if &pk.p.cover == layer { fill_cover(&mut pk.p, &c); pk.cover_ok = true; self.draw_picker(); return; }
            if &pk.p.layer == layer { pk.p.configured = true; set_blur(&mut pk.p, &self.compositor, 24); self.draw_picker(); return; }
        }
        if let Some(w) = &mut self.settings_win {
            if &w.p.cover == layer { fill_cover(&mut w.p, &c); return; }
            if &w.p.layer == layer { w.p.configured = true; set_blur(&mut w.p, &self.compositor, 22); self.draw_settings(); }
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState { &mut self.seats }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if self.seat.is_none() { self.seat = Some(seat.clone()); self.setup_idle(); }
        if self.data_dev.is_none() { if let Some(m) = &self.ddm { self.data_dev = Some(m.get_data_device(qh, &seat)); } }
        if cap == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
            self.cursor_dev = match (&self.cursor_mgr, &self.pointer) { (Some(m), Some(p)) => Some(m.get_pointer(p, qh, ())), _ => None };
            self.cursor_now = None;
            if let Some(p) = &self.pointer { self.rel_ptr = self.rel.get_relative_pointer(p, qh).ok(); }
        }
        if cap == Capability::Keyboard && self.keyboard.is_none() { self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok(); }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer { if let Some(p) = self.pointer.take() { p.release(); } }
        if cap == Capability::Keyboard { if let Some(k) = self.keyboard.take() { k.release(); } }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, s: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) { self.kb_on = Some(s.clone()); if self.icon_has_keys(s) { self.icon_keys_here(); } }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, s: &wl_surface::WlSurface, _: u32) {
        if self.kb_on.as_ref() == Some(s) { self.kb_on = None; }
        // (the keyboard gone from the icon that had it, to a window or a menu: it doesn't keep asking)
        if self.icon_has_keys(s) { self.icon_keys_off(); }
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        // (typing shows at once: no fade on every letter)
        self.snap_at = Instant::now();
        if self.lock.is_some() { self.lock_key(&e); }
        else if self.capture.is_some() { self.capture_key(&e); }
        else if self.mini_edit.is_some() { if matches!(e.keysym, Keysym::Escape | Keysym::Return | Keysym::KP_Enter) { self.mini_edit_end(); } }
        else if self.icon_renaming() { self.icon_rename_key(&e); }
        else if self.kb_on.as_ref().is_some_and(|s| self.icon_has_keys(s)) { self.icon_key(&e); }
        // (Menus share one window with tabs: Tab and Shift+Tab go from menu to menu)
        else if matches!(e.keysym, Keysym::Tab | Keysym::ISO_Left_Tab) && menutabs::on() && self.tab_now().is_some()
            && !self.hub.as_ref().is_some_and(|h| (h.tab == 8 && (h.tl.editing || h.tl.amount_on)) || (h.tab == 5 && h.net.asking)) {
            self.tab_step(if e.keysym == Keysym::ISO_Left_Tab || self.mods4[1] { -1 } else { 1 });
        }
        // (the editor's window has the keyboard: its keys)
        else if self.editor.as_ref().is_some_and(|w| self.kb_on.as_ref() == Some(w.win.wl_surface())) { self.editor_key(&e); }
        else if self.quick.iter().any(|q| q.bar.as_ref().is_some_and(|b| self.kb_on.as_ref() == Some(b.layer.wl_surface()))) { self.quick_key(&e); }
        else if self.welcome.is_some() { self.welcome_key(&e); }
        else if self.widedit.as_ref().is_some_and(|w| !w.closing) { self.widedit_key(&e); }
        else if self.polkit_win.is_some() { self.polkit_key(&e); }
        else if self.dock_pick.as_ref().is_some_and(|w| w.p.closing.is_none()) { self.dock_pick_key(&e); }
        else if self.picker.is_some() { self.picker_key(&e); }
        else if self.launcher.is_some() { self.launcher_key(&e); }
        else if self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { self.settings_key(&e); }
        else if self.appimg_win.as_ref().is_some_and(|w| w.p.closing.is_none()) { if e.keysym == Keysym::Escape { if let Some(w) = &mut self.appimg_win { if w.st.confirm.take().is_none() { self.close_appimages(); } else { self.draw_appimages(); } } } }
        else if self.hub.as_ref().is_some_and(|h| h.tab == 5 && h.net.asking && h.net.open.is_some()) { self.net_key(&e); }
        else if self.hub.as_ref().is_some_and(|h| h.tab == 8 && (h.tl.editing || h.tl.amount_on)) { self.tools_key(&e); }
        else if e.keysym == Keysym::Escape { self.close_hub(); self.close_menu(); self.close_settings(); self.close_notes(); self.close_sys(); self.close_sound(); }
        self.typing_kick();
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.snap_at = Instant::now();
        if self.lock.is_some() { if e.keysym == Keysym::BackSpace { self.lock_key(&e); } }
        else if self.icon_renaming() { if matches!(e.keysym, Keysym::BackSpace | Keysym::Delete | Keysym::Left | Keysym::Right) || e.utf8.is_some() { self.icon_rename_key(&e); } }
        else if self.editor.as_ref().is_some_and(|w| self.kb_on.as_ref() == Some(w.win.wl_surface())) { if e.keysym == Keysym::BackSpace || self.editor.as_ref().is_some_and(|w| w.ed.editing.is_some()) { self.editor_key(&e); } }
        else if self.picker.is_some() { if !matches!(e.keysym, Keysym::Left | Keysym::Right) || self.picker.as_ref().is_some_and(|p| !(p.st.tab == 0 && p.st.flow) || p.st.online) { self.picker_key(&e); } }
        else if self.launcher.is_some() { self.launcher_key(&e); }
        else if self.settings_win.as_ref().is_some_and(|w| w.p.closing.is_none()) && e.keysym == Keysym::BackSpace { self.settings_key(&e); }
        else if self.hub.as_ref().is_some_and(|h| h.tab == 8 && (h.tl.editing || h.tl.amount_on)) { self.tools_key(&e); }
        self.typing_kick();
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        // (an arrow let go in the wallpaper picker: no more steps; it settles on the next one)
        if matches!(e.keysym, Keysym::Left | Keysym::Right) {
            let dir = if e.keysym == Keysym::Left { -1 } else { 1 };
            if let Some(pk) = &mut self.picker {
                if pk.hold.is_some_and(|hold| hold.0 == dir) { pk.hold = None; }
            }
        }
    }
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) { self.ctrl = m.ctrl; self.mods4 = [m.logo, m.ctrl, m.alt, m.shift]; }
}

impl smithay_client_toolkit::seat::relative_pointer::RelativePointerHandler for App {
    fn relative_pointer_motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &smithay_client_toolkit::reexports::protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1, _: &wl_pointer::WlPointer, e: smithay_client_toolkit::seat::relative_pointer::RelativeMotionEvent) {
        // a menu held with Super: it follows
        if self.moving.is_some() { self.menu_move_by(e.delta); return; }
        // a pin held: it follows (once past a few pixels, so a click or double-click doesn't nudge it)
        let Some(i) = self.pins.iter().position(|p| p.grab.is_some()) else { return };
        let pw = &mut self.pins[i];
        let Some((ax, ay, moved)) = pw.grab else { return };
        let (ax, ay) = (ax + e.delta.0, ay + e.delta.1);
        if !moved && ax.abs() + ay.abs() <= 4.0 { pw.grab = Some((ax, ay, false)); return; }
        let (sw, sh) = self.outputs.info(&pw.output).and_then(|i| i.logical_size).unwrap_or((1920, 1080));
        let (nx, ny) = ((pw.x as f64 + ax).round(), (pw.y as f64 + ay).round());
        // (the part not used yet, a fraction of a pixel, carried on)
        pw.grab = Some((pw.x as f64 + ax - nx, pw.y as f64 + ay - ny, true));
        let was = (pw.x, pw.y);
        pw.x = (nx as i32).clamp(0, (sw - 40).max(0));
        pw.y = (ny as i32).clamp(0, (sh - 40).max(0));
        if !moved { self.move_sent = was; let o = self.pins[i].output.clone(); self.move_gap = self.frame_gap(&o); }
        self.pin_move_send(false);
    }
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        // (Hyprland: a menu opened or closed by this, its window bindings off or back at once)
        let _menus_before = self.menus_open();
        // (a left click on something that can be clicked: "click", if what it did had no sound of
        // its own; most menus had none at all)
        let (sounds_before, mut clicked) = (sounds::asked(), false);
        // (the cursor's shape as what's under it: a hand on what can be clicked, a text cursor on a
        // text box, a grab while a menu is carried; the arrow elsewhere)
        let mut jig_kick: Option<wl_surface::WlSurface> = None;
        // (on a menu shown smaller than it's drawn: where the pointer is on it as drawn)
        let scaled: Vec<PointerEvent>;
        // (Hyprland, a window under the pointer gone (minimised from the taskbar): the pointer
        // "enters" the surface it never left at -1,-1, and a click without moving came there too,
        // on nothing. Where it last really was on that surface instead)
        let off = |e: &PointerEvent| e.position.0 < 0.0 && e.position.1 < 0.0;
        // (kept through a leave: Hyprland leaves and enters again at -1,-1 as the focus changes)
        let fix = events.iter().any(|e| off(e) && self.ptr_last.contains_key(&e.surface.id()));
        let events = if self.zooms.is_empty() && !fix { events } else {
            scaled = events.iter().map(|e| {
                let mut e = e.clone();
                if off(&e) { if let Some(p) = self.ptr_last.get(&e.surface.id()) { e.position = *p; } }
                if let Some(z) = self.zooms.iter().find(|z| z.0 == e.surface) { e.position = (e.position.0 / z.1, e.position.1 / z.1); }
                e
            }).collect();
            &scaled[..]
        };
        for e in events {
            if e.position.0 >= 0.0 && e.position.1 >= 0.0 && !matches!(e.kind, PointerEventKind::Leave { .. }) {
                if self.ptr_last.len() > 64 { self.ptr_last.clear(); }
                self.ptr_last.insert(e.surface.id(), e.position);
            }
        }
        for e in events {
            match e.kind {
                PointerEventKind::Enter { serial } => { self.cursor_serial = serial; self.cursor_now = None; self.cursor_for(&e.surface.id(), e.position.0, e.position.1); }
                PointerEventKind::Motion { .. } | PointerEventKind::Press { .. } | PointerEventKind::Release { .. } => self.cursor_for(&e.surface.id(), e.position.0, e.position.1),
                _ => {}
            }
            if matches!(e.kind, PointerEventKind::Press { button: 0x110, .. }) && self.cursor_now == Some(CursorShape::Pointer) { clicked = true; }
            // (the desktop's icons: all theirs)
            if self.icon_pointer(e) { continue; }
            // (the Fluid style's bubbles feel the pointer over the menus they're on)
            if draw::look().blobs {
                let id = e.surface.id();
                let on_menu = [self.hub.as_ref().map(|h| &h.p), self.launcher.as_ref().map(|l| &l.p), self.settings_win.as_ref().map(|w| &w.p), self.notelist.as_ref().map(|n| &n.p)]
                    .into_iter().flatten().any(|p| p.layer.wl_surface().id() == id);
                // (a button held, something dragged: the bubbles keep still meanwhile (jiggle_for))
                match e.kind {
                    PointerEventKind::Press { .. } => draw::pointer_down(true),
                    PointerEventKind::Release { .. } | PointerEventKind::Leave { .. } | PointerEventKind::Enter { .. } => draw::pointer_down(false),
                    _ => {}
                }
                if on_menu {
                    match e.kind {
                        PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                            let speed = draw::pointer_at(id.protocol_id(), e.position.0 as f32, e.position.1 as f32);
                            // (going fast with nothing swinging yet: drawn now, not at the bubbles' next slow beat)
                            if speed > 500.0 && draw::animations_on() && !draw::jiggling() && !draw::PTR_DOWN.load(Ordering::Relaxed) { jig_kick = Some(e.surface.clone()); }
                        }
                        PointerEventKind::Leave { .. } => draw::pointer_gone(id.protocol_id()),
                        _ => {}
                    }
                }
            }
        }
        if let Some(s) = jig_kick { self.redraw_surface(&s); }
        for e in events {
            // (locked: only the lock screen is there to point at)
            if self.lock.is_some() { self.lock_pointer(e); continue; }
            let id = e.surface.id();
            // (a dock along a side is laid out turned: its positions read with x and y swapped, along
            // it then across, so the dock's own handling below stays the same)
            let turned;
            // (and so is a bar down a side: what's on it is found by how far down it the pointer is)
            let side_bar = self.island.as_ref().is_some_and(|s| s.side != 0) && self.bars.iter().any(|b| b.layer.wl_surface().id() == id);
            let e = match self.bars.iter().find_map(|b| b.dock.as_ref().filter(|d| d.vert && d.layer.wl_surface().id() == id)) {
                Some(d) => { turned = PointerEvent { position: (e.position.1, e.position.0 - d.cross0), ..e.clone() }; &turned }
                None if side_bar => { turned = PointerEvent { position: (e.position.1, e.position.0), ..e.clone() }; &turned }
                None => e,
            };
            // (a scroll shows at once: no fade trailing behind the wheel)
            if matches!(e.kind, PointerEventKind::Axis { .. }) { self.snap_at = Instant::now(); }
            // (a menu's tab row: pointed at, a tab lit; pressed, that menu)
            let row_of = |app: &App| -> Option<u8> {
                if app.hub.as_ref().and_then(|h| h.p.tabs.as_ref()).is_some_and(|t| t.surface.id() == id) { return Some(0); }
                if app.launcher.as_ref().and_then(|l| l.p.tabs.as_ref()).is_some_and(|t| t.surface.id() == id) { return Some(1); }
                None
            };
            if let Some(which) = row_of(self) {
                let x = e.position.0 as f32;
                let row = if which == 0 { self.hub.as_mut().and_then(|h| h.p.tabs.as_mut()) } else { self.launcher.as_mut().and_then(|l| l.p.tabs.as_mut()) };
                if let Some(t) = row {
                    let at = t.hits.iter().position(|(tx, tw, _)| x >= *tx && x < tx + tw);
                    match e.kind {
                        PointerEventKind::Press { button: 0x110, .. } => { if let Some(page) = at.and_then(|i| t.hits.get(i)).map(|h| h.2) { self.tab_go(page); } }
                        PointerEventKind::Leave { .. } => { t.hover = None; }
                        _ => { t.hover = at; }
                    }
                }
                if which == 0 { self.draw_hub(); } else { self.draw_launcher(); }
                continue;
            }
            // (the Now playing peek: its buttons lit under the pointer, clicked; left, it goes a moment later)
            if self.peek.as_ref().is_some_and(|pk| pk.p.layer.wl_surface().id() == id) {
                let (x, y) = e.position;
                match e.kind {
                    PointerEventKind::Enter { .. } => { self.ptr_on = Some(id.clone()); }
                    PointerEventKind::Motion { .. } => {
                        let h = self.peek_hit(x, y);
                        if let Some(pk) = &mut self.peek { if pk.hover != h { pk.hover = h; self.draw_peek(); } }
                    }
                    PointerEventKind::Leave { .. } => {
                        if self.ptr_on.as_ref() == Some(&id) { self.ptr_on = None; }
                        if let Some(pk) = &mut self.peek { pk.hover = None; }
                        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(300)), |_, _, app: &mut App| {
                            let on_card = app.peek.as_ref().is_some_and(|p| app.ptr_on.as_ref() == Some(&p.p.layer.wl_surface().id()));
                            if app.peek_wait.is_none() && !on_card { app.close_peek(); }
                            TimeoutAction::Drop
                        });
                    }
                    PointerEventKind::Press { button: 0x110, .. } => {
                        match self.peek_hit(x, y) {
                            Some(peek::Hit::Prev) => hub::act("playerctl", vec!["previous".into()]),
                            Some(peek::Hit::Play) => { hub::act("playerctl", vec!["play-pause".into()]); self.media.playing = !self.media.playing; self.draw_peek(); }
                            Some(peek::Hit::Next) => hub::act("playerctl", vec!["next".into()]),
                            Some(peek::Hit::Art) => {
                                let out = self.peek.as_ref().map(|p| p.p.output.clone());
                                self.close_peek();
                                if let Some(o) = out { if self.hub.as_ref().is_none_or(|h| h.p.closing.is_some()) { self.toggle_hub(&o); } self.hub_tab(6); }
                            }
                            None => {}
                        }
                    }
                    _ => {}
                }
                continue;
            }
            // (Open by hovering the edge: what the pointer is on; resting on a sensor opens its menu a
            // moment later, leaving the menu it opened closes it a moment later)
            match e.kind {
                PointerEventKind::Enter { .. } => {
                    self.ptr_on = Some(id.clone());
                    if let Some(es) = self.edge_sensors.iter().find(|s| s.layer.wl_surface().id() == id) {
                        let (sid, page, name) = (id.clone(), es.page.clone(), es.name.clone());
                        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(160)), move |_, _, app: &mut App| {
                            // (one it opened before, closed some other way since: forgotten)
                            if app.hover_surface().is_none() { app.hover_menu = None; }
                            if app.ptr_on.as_ref() == Some(&sid) && app.hover_menu.is_none() {
                                if let Some(out) = app.bars.iter().find(|b| b.name == name).map(|b| b.output.clone()) { app.hover_open(&out, &page); }
                            }
                            TimeoutAction::Drop
                        });
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.ptr_on.as_ref() == Some(&id) { self.ptr_on = None; }
                    if self.hover_menu.is_some() && self.hover_surface().is_some_and(|s| s.id() == id) {
                        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(600)), move |_, _, app: &mut App| {
                            let on = app.hover_surface().is_some_and(|s| app.ptr_on.as_ref() == Some(&s.id()));
                            if !on { app.hover_close(); }
                            TimeoutAction::Drop
                        });
                    }
                }
                _ => {}
            }
            // (the pointer gone from the launcher: nothing under it lit any more)
            if matches!(e.kind, PointerEventKind::Leave { .. }) {
                if let Some(l) = self.launcher.as_mut().filter(|l| l.p.layer.wl_surface().id() == id) { l.ptr = None; if l.hover.take().is_some() { self.draw_launcher(); } }
            }
            // (the pointer on the dock keeps it there; gone, it stays its moment)
            if matches!(e.kind, PointerEventKind::Enter { .. } | PointerEventKind::Leave { .. }) {
                if let Some(i) = self.bars.iter().position(|b| b.dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == id)) { self.dock_hover(i, false, matches!(e.kind, PointerEventKind::Enter { .. })); }
            }
            // (the taskbar's app under the pointer: lit)
            if let Some(i) = self.bars.iter().position(|b| b.layer.wl_surface().id() == id || b.dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == id)) {
                let hits = match self.bars[i].dock.as_ref().filter(|d| d.layer.wl_surface().id() == id) { Some(d) => &d.hits, None => &self.bars[i].hits };
                let hv = match e.kind {
                    PointerEventKind::Leave { .. } => None,
                    _ => { let x = e.position.0; hits.iter().find(|(a, z, h)| x >= *a && x <= *z && matches!(h, desk::Hit::App(_))).and_then(|(_, _, h)| if let desk::Hit::App(k) = h { Some(*k) } else { None }) }
                };
                let on_start = !matches!(e.kind, PointerEventKind::Leave { .. }) && self.bars[i].dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == id)
                    && hits.iter().any(|(a, z, h)| e.position.0 >= *a && e.position.0 <= *z && *h == desk::Hit::Start);
                // (the bar's module under the pointer lights up)
                if self.island.is_some() && self.bars[i].layer.wl_surface().id() == id {
                    let hx = match e.kind { PointerEventKind::Leave { .. } => None, _ => Some(e.position.0 as f32) };
                    let over = |x: Option<f32>| x.and_then(|x| self.bars[i].hits.iter().position(|(a, z, _)| x as f64 >= *a && x as f64 <= *z));
                    let changed = over(hx) != over(self.bars[i].hover_x);
                    self.bars[i].hover_x = hx;
                    if changed { self.bars[i].drawn.clear(); self.draw_island(i); }
                    // (Now playing peek: on the media module a moment, its player under it)
                    let on_media = hx.and_then(|x| self.bars[i].hits.iter().find(|(a, z, _)| x as f64 >= *a && x as f64 <= *z)).filter(|t| t.2 == desk::Hit::Media).map(|t| (t.0 + t.1) / 2.0);
                    if let Some(mx) = on_media.filter(|_| !side_bar && settings::get("bar.mediaPeek").as_bool() != Some(false)) {
                        if self.peek_wait.as_ref().is_none_or(|w| w.0 != i) {
                            let cx = self.bar_along(i, mx);
                            self.peek_wait = Some((i, cx, Instant::now()));
                            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(350)), |_, _, app: &mut App| {
                                if let Some((bi, cx, t)) = app.peek_wait { if t.elapsed() >= Duration::from_millis(340) { if let Some(o) = app.bars.get(bi).map(|b| b.output.clone()) { app.open_peek(&o, cx); } } }
                                TimeoutAction::Drop
                            });
                        }
                    } else {
                        self.peek_wait = None;
                        // (off the module and not on its way onto the card: it goes after a moment)
                        if self.peek.is_some() {
                            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(300)), |_, _, app: &mut App| {
                                let on_card = app.peek.as_ref().is_some_and(|p| app.ptr_on.as_ref() == Some(&p.p.layer.wl_surface().id()));
                                if app.peek_wait.is_none() && !on_card { app.close_peek(); }
                                TimeoutAction::Drop
                            });
                        }
                    }
                }
                if on_start != self.start_hover { self.start_hover = on_start; self.redraw_bars(); }
                if hv != self.task_hover {
                    self.task_hover = hv;
                    if hv.is_some() { self.zoom_big = settings::get("dock.magnify").as_bool() == Some(true); }
                    self.redraw_bars();
                }
            }
            // (Super + drag: a menu moved, and kept there; Super + double-click: back in the middle)
            if self.menu_move(e) { continue; }
            // (the capture menu: it has every screen and every click while it's up)
            // (a window's menu: a click outside closes it)
            if self.winmenu.as_ref().is_some_and(|w| w.p.cover.wl_surface().id() == id) {
                if let PointerEventKind::Press { .. } = e.kind { if let Some(mut w) = self.winmenu.take() { w.p.gone(); } }
                continue;
            }
            if self.winmenu.as_ref().is_some_and(|w| w.p.layer.wl_surface().id() == id) {
                let (x, y) = (e.position.0 as f32, e.position.1 as f32);
                let hit = self.winmenu.as_ref().and_then(|w| w.hits.iter().position(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3));
                match e.kind {
                    PointerEventKind::Press { button: 0x110, .. } => {
                        if let Some(i) = hit {
                            if let Some(mut w) = self.winmenu.take() { let (_, _, _, _, act, arg) = w.hits[i]; let addr = w.m.addr.clone(); w.p.gone(); hyprdesk::act(act, &addr, arg); }
                        }
                    }
                    PointerEventKind::Motion { .. } => {
                        // (the workspace numbers' hover is their own: 100 + n)
                        let hv = hit.map(|i| { let h = &self.winmenu.as_ref().unwrap().hits[i]; if h.4 == "ws" { 100 + h.5 as usize } else { i } });
                        if let Some(w) = &mut self.winmenu { if w.hover != hv { w.hover = hv; self.draw_winmenu(); } }
                    }
                    _ => {}
                }
                continue;
            }
            if self.alt_win.as_ref().is_some_and(|a| a.layer.wl_surface().id() == id) {
                if let PointerEventKind::Press { button: 0x110, .. } = e.kind {
                    let (x, y) = (e.position.0 as f32, e.position.1 as f32);
                    if let Some(i) = self.alt_win.as_ref().filter(|a| a.closing.is_none()).and_then(|a| a.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4)) { self.alt.index = i; self.alt_done(); }
                }
                continue;
            }
            if self.welcome.as_ref().is_some_and(|w| w.layer.wl_surface().id() == id) {
                let (x, y) = (e.position.0 as f32, e.position.1 as f32);
                let hit = self.welcome.as_ref().and_then(|w| w.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4.clone()));
                match e.kind {
                    PointerEventKind::Press { button: 0x110, .. } => {
                        if let Some(w) = self.welcome.as_mut().filter(|w| w.tour.in_intro()) { w.tour.skip_intro(); }
                        else if let Some(h) = hit { self.press_welcome(h); }
                    }
                    PointerEventKind::Motion { .. } => { if let Some(w) = &mut self.welcome { if w.hover != hit { w.hover = hit; } } }
                    _ => {}
                }
                continue;
            }
            if let Some(i) = self.pins.iter().position(|p| p.layer.wl_surface().id() == id) { self.pin_pointer(i, e); continue; }
            if self.shot_prev.as_ref().is_some_and(|w| w.layer.wl_surface().id() == id) { self.shot_pointer(e); continue; }
            if self.editor.as_ref().is_some_and(|w| w.win.wl_surface().id() == id) { self.editor_pointer(e); continue; }
            if let Some(i) = self.widedit.as_ref().and_then(|c| c.surfs.iter().position(|sf| sf.layer.wl_surface().id() == id)) {
                self.widedit_pointer(i, e);
                continue;
            }
            if let Some(i) = self.capture.as_ref().and_then(|c| c.surfs.iter().position(|sf| sf.layer.wl_surface().id() == id)) {
                self.capture_pointer(i, e);
                continue;
            }
            // (the mini bars being moved: everything on that layer is its own)
            if self.mini_edit.as_ref().is_some_and(|ed| ed.layer.wl_surface().id() == id) { self.mini_edit_pointer(e); continue; }
            // (a press on a mini bar let go, or the pointer gone off it, before it was held long enough)
            if matches!(e.kind, PointerEventKind::Release { .. } | PointerEventKind::Leave { .. }) { self.mini_hold = None; }
            if matches!(e.kind, PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } | PointerEventKind::Leave { .. }) {
                let strip = self.bars.iter().enumerate().find_map(|(i, b)| b.dock.as_ref().filter(|d| d.edge.as_ref().is_some_and(|s| s.wl_surface().id() == id)).map(|d| {
                    let edge = if d.vert { if d.anchor.contains(Anchor::LEFT) { "left" } else { "right" } } else if d.anchor.contains(Anchor::TOP) { "top" } else { "bottom" };
                    (i, edge, if matches!(e.kind, PointerEventKind::Leave { .. }) { None } else { Some(if d.vert { e.position.1 } else { e.position.0 }) })
                }));
                if let Some((i, edge, along)) = strip { self.mini_edge_touch(i, edge, along); }
            }
            match e.kind {
                PointerEventKind::Enter { .. } => self.mini_hover(&id, Some(e.position), true),
                PointerEventKind::Motion { .. } => self.mini_hover(&id, Some(e.position), false),
                PointerEventKind::Leave { .. } => self.mini_hover(&id, None, false),
                _ => {}
            }
            if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() && matches!(e.kind, PointerEventKind::Enter { .. }) {
                let what = if self.bars.iter().any(|b| b.layer.wl_surface().id() == id) { "taskbar" } else if self.bars.iter().any(|b| b.edge.as_ref().is_some_and(|x| x.wl_surface().id() == id)) { "edge" } else if self.widgets.iter().any(|w| w.layer.wl_surface().id() == id) { "a widget" } else { "something else" };
                eprintln!("pointer enters {what} at {:.0},{:.0}", e.position.0, e.position.1);
            }
            let on_hub = self.hub.as_ref().is_some_and(|h| h.p.layer.wl_surface().id() == id);
            let on_launcher = self.launcher.as_ref().is_some_and(|l| l.p.layer.wl_surface().id() == id);
            let on_cover = self.hub.as_ref().is_some_and(|h| h.p.cover.wl_surface().id() == id)
                || self.launcher.as_ref().is_some_and(|l| l.p.cover.wl_surface().id() == id)
                || self.menu.as_ref().is_some_and(|m| m.p.cover.wl_surface().id() == id);
            let on_menu = self.menu.as_ref().is_some_and(|m| m.p.layer.wl_surface().id() == id);
            let on_picker = self.picker.as_ref().is_some_and(|p| p.p.layer.wl_surface().id() == id);
            let on_settings = self.settings_win.as_ref().is_some_and(|w| w.p.layer.wl_surface().id() == id);
            let on_appimg = self.appimg_win.as_ref().is_some_and(|w| w.p.layer.wl_surface().id() == id);
            let on_cover = on_cover || self.appimg_win.as_ref().is_some_and(|w| w.p.cover.wl_surface().id() == id);
            let on_cover = on_cover || self.dock_pick.as_ref().is_some_and(|w| w.p.cover.wl_surface().id() == id);
            let on_dock_pick = self.dock_pick.as_ref().is_some_and(|w| w.p.layer.wl_surface().id() == id && w.p.closing.is_none());
            let on_cover = on_cover || self.settings_win.as_ref().is_some_and(|w| w.p.cover.wl_surface().id() == id);
            let on_cover = on_cover || self.picker.as_ref().is_some_and(|p| p.p.cover.wl_surface().id() == id);
            let on_popups = self.popups.as_ref().is_some_and(|p| p.layer.wl_surface().id() == id);
            let on_notes = self.notelist.as_ref().is_some_and(|n| n.p.layer.wl_surface().id() == id);
            let on_sys = self.sysdrop.as_ref().is_some_and(|n| n.p.layer.wl_surface().id() == id);
            let on_sound = self.sound.as_ref().is_some_and(|n| n.p.layer.wl_surface().id() == id);
            let on_polkit = self.polkit_win.as_ref().is_some_and(|n| n.p.layer.wl_surface().id() == id);
            let polkit_hit = self.polkit_win.as_ref().and_then(|n| n.hits.iter().find(|t| (e.position.0 as f32) >= t.0 && (e.position.0 as f32) <= t.0 + t.2 && (e.position.1 as f32) >= t.1 && (e.position.1 as f32) <= t.1 + t.3).map(|t| t.4));
            let on_cover = on_cover || self.sound.as_ref().is_some_and(|n| n.p.cover.wl_surface().id() == id);
            let on_cover = on_cover || self.sysdrop.as_ref().is_some_and(|n| n.p.cover.wl_surface().id() == id);
            let on_cover = on_cover || self.notelist.as_ref().is_some_and(|n| n.p.cover.wl_surface().id() == id);
            let on_widget = self.widgets.iter().position(|w| w.layer.wl_surface().id() == id);
            let (x, y) = e.position;
            // (a widget's menu's list of looks, open over its menu: a row picks that look; a press
            // anywhere else shuts it, and the menu too when it's off the menu)
            if let Some(l) = &mut self.menu_list {
                let (on_list, on_its_cover) = (l.p.layer.wl_surface().id() == id, l.p.cover.wl_surface().id() == id);
                if on_list {
                    let row = l.rows.iter().find(|r| (x as f32) >= r.0 && (x as f32) <= r.0 + r.2 && (y as f32) >= r.1 && (y as f32) <= r.1 + r.3).map(|r| r.4);
                    match e.kind {
                        PointerEventKind::Press { button: 0x110, .. } => { if let Some(i) = row { self.look_list_pick(i); } }
                        PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => { if l.hover != row { l.hover = row; self.draw_menu_win(true); } }
                        PointerEventKind::Leave { .. } => { if l.hover.is_some() { l.hover = None; self.draw_menu_win(true); } }
                        _ => {}
                    }
                    continue;
                }
                if on_its_cover {
                    if let PointerEventKind::Press { .. } = e.kind {
                        let on_menu = self.menu.as_ref().is_some_and(|m| self.glass_at.get(&m.p.layer.wl_surface().id()).is_some_and(|&(l, t)| x >= l as f64 && x <= (l + m.p.size.0 as i32) as f64 && y >= t as f64 && y <= (t + m.p.size.1 as i32) as f64));
                        if on_menu { self.close_look_list(); } else { self.close_menu(); }
                    }
                    continue;
                }
            }
            // (Quick access: its edge strips and its bar)
            if self.quick_pointer(&id, e, &e.kind) { continue; }
            // (a popup: a click lets go in place, a swipe sideways takes it away; the press keeps
            // the pointer on the popups' surface, so it's followed past its edge)
            if on_popups {
                match e.kind {
                    PointerEventKind::Press { button: 0x110, .. } => {
                        if let Some((nid, act)) = self.popup_hit(x, y) { self.pop_press = Some(PopPress { id: nid, act, x0: x, last_x: x, last_t: Instant::now(), speed: 0.0, dragging: false, list: None }); }
                        continue;
                    }
                    PointerEventKind::Motion { .. } if self.pop_press.is_some() => { self.pop_drag(x); continue; }
                    PointerEventKind::Release { button: 0x110, .. } if self.pop_press.is_some() => { self.pop_release(); continue; }
                    _ => {}
                }
            }
            // (a card in the notifications' list: the same, a click or a swipe)
            if self.notelist.as_ref().is_some_and(|n| n.p.layer.wl_surface().id() == id && n.p.closing.is_none()) {
                match e.kind {
                    PointerEventKind::Press { button: 0x110, .. } => {
                        let hit = self.notelist.as_ref().and_then(|n| n.hits.iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4.clone()));
                        if let Some(h @ (notelist::Hit::Card(_) | notelist::Hit::Close(_) | notelist::Hit::Action(..))) = hit {
                            let nid = match &h { notelist::Hit::Card(i) | notelist::Hit::Close(i) | notelist::Hit::Action(i, _) => *i, _ => 0 };
                            self.pop_press = Some(PopPress { id: nid, act: None, x0: x, last_x: x, last_t: Instant::now(), speed: 0.0, dragging: false, list: Some(h) });
                            continue;
                        }
                    }
                    PointerEventKind::Motion { .. } if self.pop_press.as_ref().is_some_and(|p| p.list.is_some()) => { self.pop_drag(x); continue; }
                    PointerEventKind::Release { button: 0x110, .. } if self.pop_press.as_ref().is_some_and(|p| p.list.is_some()) => { self.pop_release(); continue; }
                    _ => {}
                }
            }
            let sound_hit = |app: &App| app.sound.as_ref().and_then(|n| n.hits.iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
            let sys_hit = |app: &App| app.sysdrop.as_ref().and_then(|n| n.hits.iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
            let note_hit = |app: &App| app.notelist.as_ref().and_then(|n| n.hits.iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4.clone()));
            let tile_at = |app: &App| app.picker.as_ref().and_then(|p| p.hits.iter().rev().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
            let launcher_row = |app: &App| app.launcher.as_ref().and_then(|l| l.rows.iter().find(|r| (x as f32) >= r.0 && (x as f32) <= r.0 + r.2 && (y as f32) >= r.1 && (y as f32) <= r.1 + r.3).map(|r| r.4));
            if matches!(e.kind, PointerEventKind::Press { button: 0x110 | 0x111, .. }) && draw::animations_on() {
                let mut clicked_icon = false;
                for bar in &mut self.bars {
                    let (hits, pulse) = if bar.layer.wl_surface().id() == id {
                        (&bar.hits, &mut bar.click)
                    } else if bar.dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == id) {
                        // (no ripple on the dock: its icons shrink under the press instead)
                        break;
                    } else if let Some(mini) = bar.minis.iter_mut().find(|m| m.layer.wl_surface().id() == id) {
                        (&mini.hits, &mut mini.click)
                    } else { continue };
                    // (no ripple under a click: the owner didn't want it; the icon's own hover says where)
                    let _ = (hits, pulse, &mut clicked_icon);
                    break;
                }
                if clicked_icon { self.redraw_surface(&e.surface); }
            }
            match e.kind {
                // a right click on a tray icon: its menu
                PointerEventKind::Press { button: 0x111, .. } => {
                    let found = self.bars.iter().find(|b| b.layer.wl_surface().id() == id)
                        .and_then(|b| b.hits.iter().find(|(a, z, _)| x >= *a && x <= *z).map(|t| t.2));
                    let wall_of = self.bars.iter().find(|b| b.wall.layer.wl_surface().id() == id).map(|b| b.output.clone());
                    // (the desktop's own menu: the wallpaper right-clicked, or a widget)
                    let widget_on = self.widgets.iter().find(|w| w.layer.wl_surface().id() == id).map(|w| (w.output.clone(), self.glass_at.get(&w.layer.wl_surface().id()).copied().unwrap_or((0, 0))));
                    if let Some(desk::Hit::Tray(i)) = found {
                        self.tray_menu_at(&id, i, x);
                        self.tray_click(i, true, x, y);
                    }
                    // (an app of the dock or the taskbar: its own menu)
                    else if !on_menu && self.open_app_menu(&id, x, y) {}
                    // (on the menu itself: it stays as it is)
                    else if on_menu {}
                    else if let Some(out) = wall_of { self.open_desk_menu(&out, x, y, None); }
                    else if let Some((out, (wx, wy))) = widget_on { self.open_desk_menu(&out, wx as f64 + x, wy as f64 + y, on_widget); }
                    // (a wallpaper right-clicked: on this screen only, as the shell did)
                    else if on_picker {
                        match tile_at(self) {
                            Some(wallpick::Hit::Card(i)) => { if let Some(pk) = &mut self.picker { pk.st.open_menu(i, x as f32, y as f32); } sounds::play("menu"); self.draw_picker(); }
                            _ => { if let Some(pk) = &mut self.picker { pk.st.close_menu(); } self.draw_picker(); }
                        }
                    }
                    else if on_cover { self.close_hub(); self.close_launcher(); self.close_menu(); }
                    else if on_hub {
                        let hit = self.hub.as_ref().filter(|h| h.tab == 5).and_then(|h| h.net_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4.clone()));
                        match hit {
                            Some(netpage::Hit::BtRow(a)) => hub::act("bluetoothctl", vec!["remove".into(), a]),
                            Some(netpage::Hit::Row(ssid)) => { if let Some(h) = &mut self.hub { h.net.open = Some(ssid); h.net.asking = false; } self.draw_hub(); }
                            _ => {}
                        }
                    }
                }
                PointerEventKind::Press { button: 0x110, .. } => {
                    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("press at {x:.0},{y:.0} hits {:?}", self.bars.iter().find(|b| b.layer.wl_surface().id() == id).map(|b| &b.hits)); }
                    if on_dock_pick { if let Some(h) = self.dock_pick_hit(x, y) { self.press_dock_pick(h); } continue; }
                    // (a click outside a menu that lands on one of the bar's icons: the menu goes and the
                    // icon is clicked, in the one click. The cover that takes clicks outside lies over
                    // the bar too: the icon took a second click)
                    let fwd = if on_cover { self.cover_to_bar(&id, x, y) } else { None };
                    if let Some((_, _, _, hit)) = &fwd {
                        let hub_tab = self.hub.as_ref().filter(|h| h.p.closing.is_none()).map(|h| h.tab);
                        // (its own menu's icon: the menu just closes)
                        let own = match hit {
                            desk::Hit::Notes => self.notelist.as_ref().is_some_and(|n| n.p.closing.is_none()),
                            desk::Hit::Stats => self.sysdrop.as_ref().is_some_and(|n| n.p.closing.is_none()) && settings::get("sysmon.dropdown").as_bool() != Some(false),
                            desk::Hit::Sound => self.sound.as_ref().is_some_and(|n| n.p.closing.is_none()),
                            desk::Hit::Power => hub_tab.is_some(),
                            // (the start button with the apps' list open: it closed, then opened again)
                            desk::Hit::Start => self.launcher.as_ref().is_some_and(|l| l.p.closing.is_none() && l.kind == launcher::Kind::Apps),
                            _ => false,
                        };
                        let stats_page = settings::get("sysmon.dropdown").as_bool() == Some(false);
                        let want_tab = match hit { desk::Hit::Clock => Some(4), desk::Hit::Net => Some(5), desk::Hit::Media => Some(6), desk::Hit::Gaming => Some(3), desk::Hit::Stats if stats_page => Some(2), _ => None };
                        if own || (hub_tab.is_some() && hub_tab == want_tab) { self.close_menus(); continue; }
                        // (the control center open, another of its pages asked for: it turns to it)
                        if let (Some(_), Some(t)) = (hub_tab, want_tab) { self.hub_tab(t); self.draw_hub(); continue; }
                        self.close_menus();
                    }
                    let (id, x, y, on_cover) = match fwd { Some((bid, bx, by, _)) => (bid, bx, by, false), None => (id.clone(), x, y, on_cover) };
                    if on_cover { self.close_menus(); }
                    else if on_notes { if let Some(h) = note_hit(self) { self.press_notes(h); } }
                    else if on_polkit { match polkit_hit { Some(polkit::Hit::Cancel) => self.polkit_finish(false), Some(polkit::Hit::Go) => self.polkit_submit(), None => {} } }
                    else if on_sound { if let Some(h) = sound_hit(self) { self.press_sound(h, x); } }
                    else if on_sys { if sys_hit(self) == Some(sysdrop::Hit::More) { let o = self.sysdrop.as_ref().map(|d| d.p.output.clone()); self.close_sys(); if let Some(o) = o { self.toggle_hub(&o); } } }
                    else if on_settings {
                        // (a click anywhere but the places found or Location's box: the list goes)
                        {
                            let h = self.settings_hit(x, y);
                            let on_city = |i: &usize| self.settings_win.as_ref().and_then(|w| w.st.rows.get(*i)).is_some_and(|r| r.key == "weather:city");
                            let keep = matches!(h, Some(prefs::Hit::Set("weather:pick", _))) || matches!(&h, Some(prefs::Hit::Field(i)) if on_city(i));
                            if !keep { if let Ok(mut f) = pages::FOUND.lock() { f.clear(); } }
                        }
                        if let Some(h) = self.settings_hit(x, y) {
                            if let Some(w) = &mut self.settings_win { w.st.pressed = Some(h.clone()); }
                            if let (prefs::Hit::Screen(k), Some(w)) = (&h, &mut self.settings_win) {
                                // (a screen clicked in the arrangement: the one set up below, as picked from the list)
                                if let Some(name) = w.st.arr.screens.get(*k).map(|s| s.0.clone()) {
                                    let other = prefs::DISPLAY_PICK.lock().map(|mut p| { let o = *p != name; *p = name; o }).unwrap_or(false);
                                    if other { w.st.refresh(); }
                                }
                                w.st.arr.grab(*k, x as f32, y as f32);
                                self.draw_settings();
                            }
                            // (a module's chip in the bar's zones: held, maybe dragged)
                            else if let (prefs::Hit::Chip(z, k), Some(w)) = (&h, &mut self.settings_win) { barpage::zone_press(&mut w.st, *z, *k, x as f32, y as f32); self.draw_settings(); }
                            // (Edit colours: a colour's card opens a picker for it; an adjustment's track is held)
                            else if let (prefs::Hit::Set("ovr:open", t), Some(w)) = (&h, &mut self.settings_win) {
                                let p: Vec<&str> = t.split('\u{1f}').collect();
                                if p.len() == 5 {
                                    let k: &'static str = prefs::intern(&format!("ovr:{}", p[0]));
                                    let at = (p[1].parse().unwrap_or(0.0), p[2].parse().unwrap_or(0.0), p[3].parse().unwrap_or(120.0), p[4].parse().unwrap_or(36.0));
                                    let cur = pages::edit_theme(&w.st.v).and_then(|t| t.2.get(p[0]).and_then(|x| x.as_str()).map(String::from)).unwrap_or_else(|| "#ffffff".into());
                                    if w.st.cpick.as_ref().is_some_and(|c| c.key == k) { w.st.cpick = None; } else { w.st.cpick = Some(cpick::CPick::new(k, usize::MAX, &cur, false, at)); }
                                }
                                self.draw_settings();
                            }
                            else if let (prefs::Hit::Set("adj:track", t), Some(w)) = (&h, &mut self.settings_win) {
                                let p: Vec<&str> = t.split('\u{1f}').collect();
                                if p.len() == 4 {
                                    let what: &'static str = match p[0] { "hue" => "hue", "saturation" => "saturation", "brightness" => "brightness", _ => "contrast" };
                                    let (tx, tw, most) = (p[1].parse().unwrap_or(0.0), p[2].parse().unwrap_or(1.0), p[3].parse().unwrap_or(100.0));
                                    w.st.adrag = Some((what, 0.0, tx, tw, most));
                                    adj_follow(&mut w.st, x as f32);
                                }
                                self.draw_settings();
                            }
                            // (a colour picker's square, hue or opacity: held, the colour follows)
                            else if let (prefs::Hit::CpPart(k @ 1..=3), Some(w)) = (&h, &mut self.settings_win) { w.st.cdrag = Some(*k); w.st.cp_drag(x as f32, y as f32); self.draw_settings(); }
                            else if let (prefs::Hit::CpPart(k @ 10..), Some(w)) = (&h, &mut self.settings_win) { let code = cpick::preset(&self.painter, (*k - 10) as usize); let d = w.st.cp_preset(code); self.settings_do(d); self.draw_settings(); }
                            // (a number's track: held, it follows the pointer)
                            // (a switch itself: held, it can be dragged on or off; a click as before)
                            else if let (prefs::Hit::Row(k), Some(w)) = (&h, &mut self.settings_win) && w.st.tog_grab(*k, x as f32) { self.draw_settings(); }
                            else if let (prefs::Hit::Slide(k), Some(w)) = (&h, &mut self.settings_win) {
                                // (leaving a text box as any other click does)
                                let d0 = w.st.press(h.clone());
                                w.st.slide = Some(*k);
                                let d = w.st.slide_to(*k, x as f32);
                                self.settings_do(d0);
                                self.settings_do(d);
                                self.draw_settings();
                            }
                            else { self.press_settings(h); }
                        }
                    }
                    else if on_appimg {
                        if let Some(h) = self.appimages_hit(x, y) { self.press_appimages(h); }
                        // (its header, off its buttons: held to move it, like a window's title bar)
                        else if y < 76.0 { self.start_move(&id); }
                    }
                    else if on_picker { if let Some(h) = tile_at(self) { if !self.tune_grab(h, x as f32, y as f32) { self.picker_press(h, false); } } }
                    else if on_menu {
                        if let Some(i) = self.menu_row(x, y) {
                            let picked = self.menu.as_ref().map(|m| (m.key.clone(), m.entries[i].id));
                            // (a widget's Style box: its list drops out of it, the menu stays)
                            if picked.as_ref().is_some_and(|(key, id)| key.starts_with("wmenu:") && *id == menu::W_STYLE) { self.toggle_look_list(); continue; }
                            if self.menu_guard.elapsed() < Duration::from_millis(350) { continue; }
                            self.close_menu();
                            match picked {
                                Some((key, id)) if key.starts_with("desk:") => self.desk_menu_pick(&key["desk:".len()..], id),
                                Some((key, id)) if key.starts_with("wmenu:") => { self.close_menu(); self.widget_menu_pick(&key["wmenu:".len()..], id); }
                                Some((key, id)) if key.starts_with("app:") => self.app_menu_pick(id),
                                Some((key, id)) if key.starts_with("icons:") => self.icon_menu_pick(id),
                                Some((key, id)) => if let Some(tx) = &self.tray_ev { let _ = tx.send(tray::Ev::Click { key, id }); },
                                None => {}
                            }
                        }
                    }
                    else if on_hub && self.hub.as_ref().is_some_and(|h| h.tab == 8) {
                        let hit = self.hub.as_ref().and_then(|h| h.tl_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
                        match hit {
                            Some(t) => self.press_tools(t),
                            None => { if let Some(h) = &mut self.hub { h.tl.editing = false; h.tl.amount_on = false; } if let Some(hit) = self.hub_hit(x, y) { self.press_hub(hit, x); } else { self.draw_hub(); } }
                        }
                    }
                    else if on_hub && self.hub.as_ref().is_some_and(|h| h.tab == 7) {
                        let hit = self.hub.as_ref().and_then(|h| h.wb_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
                        match hit {
                            Some(w) => { if let Some(h) = &mut self.hub { h.wb_back = match w { wellpage::Hit::Prev => (h.wb_back + 1).min(41), wellpage::Hit::Next => (h.wb_back - 1).max(0), wellpage::Hit::Today => 0 }; } self.draw_hub(); }
                            None => { if let Some(hit) = self.hub_hit(x, y) { self.press_hub(hit, x); } }
                        }
                    }
                    else if on_hub && self.hub.as_ref().is_some_and(|h| h.tab == 6) {
                        let hit = self.hub.as_ref().and_then(|h| h.mp_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| (t.4.clone(), (t.0, t.1, t.2, t.3))));
                        // (a band, the volume, the balance: held from here, it follows the pointer)
                        if let (Some((m, r)), Some(h)) = (&hit, &mut self.hub) { if matches!(m, mediapage::Hit::Band(_) | mediapage::Hit::Volume | mediapage::Hit::Balance) { h.mp_drag = Some((m.clone(), *r)); } }
                        match hit { Some((m, r)) => self.press_media(m, r, x, y), None => { if self.hub.as_ref().is_some_and(|h| h.mp_out_open) { if let Some(h) = &mut self.hub { h.mp_out_open = false; } self.draw_hub(); } else if let Some(hit) = self.hub_hit(x, y) { self.press_hub(hit, x); } } }
                    }
                    else if on_hub && self.hub.as_ref().is_some_and(|h| h.tab == 5) {
                        let hit = self.hub.as_ref().and_then(|h| h.net_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4.clone()));
                        match hit { Some(n) => self.press_net(n), None => { if let Some(hit) = self.hub_hit(x, y) { self.press_hub(hit, x); } } }
                    }
                    else if on_hub { if let Some(hit) = self.hub_hit(x, y) { self.press_hub(hit, x); } }
                    else if on_launcher {
                        if let Some(i) = launcher_row(self) {
                            if i >= launcher::CAT_BASE && self.launcher.as_ref().is_some_and(|l| l.start.is_none()) { self.launcher_cat(i - launcher::CAT_BASE); continue; }
                            if self.launcher.as_ref().is_some_and(|l| l.start.is_some()) { self.press_start(i); }
                            else {
                                // (a favourite: its app; else the result there)
                                let picked = self.launcher.as_ref().and_then(|l| if i >= launcher::FAV_BASE { l.apps.get(i - launcher::FAV_BASE).cloned() } else { l.results.get(i).map(|&a| l.apps[a].clone()) });
                                if self.pin_pick { self.close_launcher(); if let Some(e) = picked { self.pin_entry(&e); } continue; }
                                let shell_page = self.launcher.as_ref().is_some_and(|l| l.lay.is_some());
                                let lock = picked.as_ref().is_some_and(|e| { if shell_page { launcher::count_launch(e); } launcher::launch(e) });
                                self.close_launcher();
                                if lock { self.lock_now(); }
                            }
                        }
                    }
                    else if on_popups { if let Some((nid, act)) = self.popup_hit(x, y) { self.press_popup(nid, act); } }
                    else if let Some(wi) = on_widget {
                        let (x, y) = self.widgets[wi].own(x, y);
                        let b = self.widgets[wi].buttons.iter().find(|b| (x as f32) >= b.0 && (x as f32) <= b.0 + b.2 && (y as f32) >= b.1 && (y as f32) <= b.1 + b.3).map(|b| b.4);
                        match b {
                            Some(which @ (faces::PREV | faces::PLAY | faces::NEXT)) => {
                                hub::act("playerctl", vec![["previous", "play-pause", "next"][which as usize].into()]);
                                if which == faces::PLAY { self.media.playing = !self.media.playing; self.draw_widgets(); }
                            }
                            Some(faces::MUTE) => hub::act("wpctl", vec!["set-mute".into(), "@DEFAULT_AUDIO_SINK@".into(), "toggle".into()]),
                            // (the line: the knob follows the pointer while it's held; let go, the song goes there)
                            Some(faces::SEEK) => {
                                if let Some(bx) = self.widgets[wi].buttons.iter().find(|b| b.4 == faces::SEEK).map(|b| (b.0, b.2)) {
                                    self.wseek = Some((wi, bx.0, bx.1, ((x as f32 - bx.0) / bx.1.max(1.0)).clamp(0.0, 1.0)));
                                    self.draw_widget(wi);
                                }
                            }
                            Some(faces::LOCK) => self.lock_now(),
                            Some(faces::PICK) => {
                                let (m, tx) = (self.media.clone(), self.lyrics_tx.clone());
                                std::thread::spawn(move || { if lyrics::pick(&m) { let _ = tx.send(lyrics::fetch(&m)); } });
                            }
                            Some(faces::SETTINGS) => { let out = self.widgets[wi].output.clone(); self.toggle_settings(&out); }
                            Some(id @ (faces::SLEEP | faces::REBOOT | faces::OFF)) => self.whold_start(wi, id),
                            _ => {}
                        }
                    }
                    else {
                        // (from a mini bar: what opens, opens away from it, where it is)
                        if let Some((r, e)) = self.bars.iter().find_map(|b| b.minis.iter().find(|m| m.layer.wl_surface().id() == id).map(|m| ([m.at.0, m.at.1, m.size.0 as i32, m.size.1 as i32], m.edge()))) {
                            self.drop_from = Some((Instant::now(), r, e, r[1] as f64 + y));
                            // (held a moment on a part of it nothing's on: the mini bars are moved)
                            let on_module = self.bars.iter().find_map(|b| b.minis.iter().find(|m| m.layer.wl_surface().id() == id)).is_some_and(|m| m.hit(x, y).is_some());
                            if !on_module { self.mini_hold_begin(&id); }
                        }
                        let found = self.bars.iter().find_map(|b| {
                            if let Some(m) = b.minis.iter().find(|m| m.layer.wl_surface().id() == id) { return m.hit(x, y).map(|h| (h, b.output.clone())); }
                            let hits = if b.layer.wl_surface().id() == id { &b.hits }
                                else if let Some(d) = b.dock.as_ref().filter(|d| d.layer.wl_surface().id() == id) { &d.hits }
                                else { return None };
                            // (arranging: an app's × or pin only from its top corner, where it's drawn; under
                            // it, the app itself: a press there to drag it took it off. Down a side the
                            // pointer comes turned: the corner is the far half across)
                            let corner = if side_bar { y >= self.island.as_ref().map_or(24.0, |s| s.height as f64 / 2.0) } else { y <= 24.0 };
                            hits.iter().find(|(a, z, h)| x >= *a && x <= *z && (!matches!(h, desk::Hit::Unpin(_) | desk::Hit::Pin(_)) || corner)).map(|t| (t.2, b.output.clone()))
                        });
                        self.task_dock = self.bars.iter().any(|b| b.dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == id));
                        // (from a bar down a side: what opens, opens beside it, level with the pointer)
                        if side_bar {
                            if let Some(k) = self.bars.iter().position(|b| b.layer.wl_surface().id() == id) {
                                if let (Some(r), Some(edge)) = (self.bar_at(k), self.island.as_ref().map(|s| s.edge())) {
                                    self.drop_from = Some((Instant::now(), [r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32], edge, r[1] as f64 + x));
                                }
                            }
                        }
                        // (where on the screen the bell is: the taskbar is centred)
                        let mod_x = |want: desk::Hit| self.bars.iter().find_map(|b| {
                            if b.layer.wl_surface().id() == id {
                                let (a, z, _) = b.hits.iter().find(|t| t.2 == want)?;
                                // (a bar down a side: the menu is placed by drop_from, above)
                                return Some(if side_bar { 0.0 } else { self.island.as_ref().map_or(0.0, |sp| sp.place(b.wall.size.0 as f32, b.wall.size.1 as f32, b.width as f32)[0] as f64) + (a + z) / 2.0 });
                            }
                            b.minis.iter().find(|m| m.layer.wl_surface().id() == id)?.module_at(want).map(|c| c.0)
                        });
                        if let (Some((desk::Hit::Notes, out)), Some(bx)) = (&found, mod_x(desk::Hit::Notes)) { let out = out.clone(); self.toggle_notes(&out, bx); continue; }
                        // (System monitor → Clicking the bar's stats: the drop-down, or the control center's Monitor tab)
                        if let (Some((desk::Hit::Stats, out)), Some(bx)) = (&found, mod_x(desk::Hit::Stats)) {
                            let out = out.clone();
                            if settings::get("sysmon.dropdown").as_bool() == Some(false) { self.bar_page(&out, 2); }
                            else { self.toggle_sys(&out, bx); }
                            continue;
                        }
                        if let (Some((desk::Hit::Sound, out)), Some(bx)) = (&found, mod_x(desk::Hit::Sound)) { let out = out.clone(); self.toggle_sound(&out, bx); continue; }
                        match found {
                            Some((desk::Hit::Workspace(wid), _)) => { island::ws_tap(wid); if hypr::here() { hypr::focus_workspace(wid) } else if mango::here() { mango::focus_workspace(wid) } else { niri::focus_workspace(wid) } }
                            Some((desk::Hit::Clock, out)) => self.bar_page(&out, 4),
                            Some((desk::Hit::Net, out)) => self.bar_page(&out, 5),
                            Some((desk::Hit::Stats | desk::Hit::Notes | desk::Hit::Sound, out)) => self.toggle_hub(&out),
                            Some((desk::Hit::Power, out)) => self.toggle_hub(&out),
                            Some((desk::Hit::Media, out)) => self.bar_page(&out, 6),
                            Some((desk::Hit::Start, out)) => self.toggle_launcher(&out, launcher::Kind::Apps),
                            // (an app that's only a menu opens it on a left click too: under its icon)
                            Some((desk::Hit::Tray(i), _)) => { self.tray_menu_at(&id, i, x); self.tray_click(i, false, x, y) }
                            // (an app: opened on release; held a second, arranging. Arranging: a pinned one dragged)
                            Some((desk::Hit::App(i), _)) => {
                                if self.task_edit { if i < self.pinned.len() { self.task_drag = Some((i, x, 0.0)); self.redraw_bars(); } }
                                else {
                                    self.task_press = Some((i, Instant::now())); self.task_held = false; self.redraw_bars();
                                    // (right at the second, not at the next quarter-second tick: it was late, and let go
                                    // at just over a second the app opened instead)
                                    let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(1000)), |_, _, app: &mut App| { app.task_hold_check(); calloop::timer::TimeoutAction::Drop });
                                }
                            }
                            Some((desk::Hit::Unpin(i), _)) => { pinned_edit(|l| { if i < l.len() { l.remove(i); } }); self.reload_pinned(); }
                            Some((desk::Hit::Pin(i), _)) => {
                                if let Some(a) = self.bottom().apps.get(i).cloned() {
                                    let name = self.app_names.iter().find(|(k, _)| deskwin::DeskWin::same_app(k, &a.id)).map(|(_, n)| n.clone()).unwrap_or_else(|| a.id.clone());
                                    let id = self.app_names.iter().find(|(k, _)| deskwin::DeskWin::same_app(k, &a.id)).map(|(k, _)| k.clone()).unwrap_or(a.id.clone());
                                    pinned_edit(|l| l.push(serde_json::json!({ "id": id, "name": name, "icon": a.icon })));
                                    self.reload_pinned();
                                }
                            }
                            Some((desk::Hit::Add, out)) => self.open_dock_pick(&out),
                            Some((desk::Hit::Done, _)) => self.end_task_edit(),
                            Some((desk::Hit::Night, _)) => { nightlight::NightLight::toggle(); self.redraw_bars(); }
                            Some((desk::Hit::Awake, _)) => { self.awake = !self.awake; self.setup_idle(); self.redraw_bars(); }
                            Some((desk::Hit::ShowDesk, _)) => self.show_desktop(),
                            Some((desk::Hit::Shuffle, _)) => { let sc: Vec<String> = self.bars.iter().map(|b| b.name.clone()).collect(); self.playlist.next_now(&sc); }
                            Some((desk::Hit::Title, out)) => self.toggle_launcher(&out, launcher::Kind::Windows),
                            Some((desk::Hit::Keyboard, _)) => {
                                if mango::here() { mango::next_layout(); }
                                else if hypr::here() { let _ = std::process::Command::new("hyprctl").args(["switchxkblayout", "all", "next"]).stdout(std::process::Stdio::null()).spawn(); }
                                else { let _ = std::process::Command::new("niri").args(["msg", "action", "switch-layout", "next"]).spawn(); }
                            }
                            Some((desk::Hit::Gaming, out)) => self.bar_page(&out, 3),
                            // (a click beside the apps while arranging: done)
                            None => { if self.task_edit { self.end_task_edit(); } }
                        }
                    }
                }
                PointerEventKind::Release { button: 0x110, .. } => {
                    // (a slider of the picker's gear panel let go: kept)
                    if self.picker.as_ref().is_some_and(|p| p.st.tune_drag.is_some()) { self.tune_let_go(); }
                    // (a slider of the Media page let go: where it is; a band's gain kept from here)
                    if let Some((m, r)) = self.hub.as_mut().and_then(|h| h.mp_drag.take()) {
                        if matches!(m, mediapage::Hit::Band(_)) { if let Some(h) = &self.hub { mediapage::eq_apply(&h.mp_eq); } }
                        else if on_hub { self.press_media(m, r, x, y); }
                    }
                    if let Some((wi, _, _, frac)) = self.wseek.take() {
                        if self.media.len > 0.0 {
                            let t = self.media.len * frac as f64;
                            hub::act("playerctl", vec!["position".into(), format!("{t:.1}")]);
                            // (shown there at once; the player's own word comes with its next answer)
                            self.media.pos = t; self.media_said = t; self.media_at = Instant::now();
                        }
                        if wi < self.widgets.len() { self.draw_widget(wi); }
                    }
                    // (a power button let go before it's full: it drains, nothing happens)
                    if let Some(h) = self.whold.as_mut().filter(|h| h.since.is_some() && h.done.is_none()) {
                        let lvl = h.now().map_or(0.0, |x| x.0);
                        h.since = None; h.drain = Some((lvl, Instant::now()));
                    }
                    if let Some(w) = &mut self.settings_win { if w.st.arr.drag.is_some() { w.st.arr.drop_it(); self.draw_settings(); } }
                    if self.hub.as_ref().is_some_and(|h| h.pressed.is_some()) { if let Some(h) = &mut self.hub { h.pressed = None; } self.draw_hub(); }
                    if self.settings_win.as_ref().is_some_and(|w| w.st.zdrag.is_some()) {
                        let d = self.settings_win.as_mut().map(|w| barpage::zone_release(&mut w.st));
                        if let Some(d) = d { self.settings_do(d); }
                        self.draw_settings();
                    }
                    if let Some(d) = self.settings_win.as_mut().filter(|w| w.st.cdrag.is_some()).map(|w| w.st.cp_release()) { self.settings_do(d); }
                    if let Some(d) = self.settings_win.as_mut().filter(|w| w.st.tdrag.is_some()).map(|w| w.st.tog_release()) { self.settings_do(d); self.draw_settings(); }
                    if let Some((what, v, ..)) = self.settings_win.as_mut().and_then(|w| w.st.adrag.take()) { self.settings_do(prefs::Do::Write("adj:set", serde_json::json!({ "k": what, "v": v }))); }
                    if self.settings_win.as_ref().is_some_and(|w| w.st.pressed.is_some() || w.st.slide.is_some()) {
                        if let Some(w) = &mut self.settings_win { w.st.pressed = None; w.st.slide = None; }
                        self.slide_flush();
                        self.draw_settings();
                    }
                    if let Some((f, _, d)) = self.task_drag {
                        let slot = self.app_slot();
                        let t = if self.task_dock { Some(self.dock_spec.drop_index(f, d, self.pinned.len())) } else { island::drop_index(Some((f, d)), self.pinned.len(), slot) };
                        self.task_drag = None;
                        // (each stays where it is on screen as the order changes under it: the one
                        // let go settles into its slot from there, no jump)
                        let n = self.pinned.len();
                        if let (Some(t), true) = (t, self.task_offs.len() == n && f < n) {
                            let mut at: Vec<f32> = (0..n).map(|i| i as f32 * slot + if i == f { d } else { self.task_offs[i] }).collect();
                            let it = at.remove(f);
                            at.insert(t.min(at.len()), it);
                            self.task_offs = at.iter().enumerate().map(|(k, v)| v - k as f32 * slot).collect();
                            self.task_anim_at = Instant::now();
                        }
                        if let Some(t) = t { if t != f { pinned_edit(|l| { if f < l.len() { let it = l.remove(f); l.insert(t.min(l.len()), it); } }); } }
                        self.reload_pinned();
                    }
                    if let Some((i, _)) = self.task_press.take() { if !std::mem::take(&mut self.task_held) { self.task_activate(i); } }
                    if let Some((lv, v)) = self.sound.as_ref().and_then(|w| w.drag) {
                        self.set_sound(lv, v, true);
                        if let Some(w) = &mut self.sound { w.drag = None; }
                        self.draw_sound();
                    }
                    if let Some(h) = &mut self.hub { if let Some((i, _)) = h.hold.take() { h.hint = Some((i, Instant::now())); self.draw_hub(); } }
                    if let Some((i, v)) = self.hub.as_ref().and_then(|h| h.drag) {
                        self.set_level(i, v, true);
                        match i { 0 => self.hub_data.volume = v, 1 => self.hub_data.mic = v, _ => self.brightness = Some(v) }
                        if let Some(h) = &mut self.hub { h.drag = None; }
                        self.draw_hub();
                    }
                }
                PointerEventKind::Enter { .. } | PointerEventKind::Leave { .. } if self.bars.iter().any(|b| b.dock.as_ref().is_some_and(|d| d.edge.as_ref().is_some_and(|e| e.wl_surface().id() == id))) => {
                    let inside = matches!(e.kind, PointerEventKind::Enter { .. });
                    if let Some(i) = self.bars.iter().position(|b| b.dock.as_ref().is_some_and(|d| d.edge.as_ref().is_some_and(|e| e.wl_surface().id() == id))) { self.dock_hover(i, true, inside); }
                }
                PointerEventKind::Enter { .. } if self.bars.iter().any(|b| b.edge.as_ref().is_some_and(|e| e.wl_surface().id() == id)) => {
                    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("taskbar edge: pointer in"); }
                    for i in 0..self.bars.len() { if self.bars[i].edge.as_ref().is_some_and(|e| e.wl_surface().id() == id) { self.bars[i].edge_hovered = true; self.draw_island(i); } }
                }
                PointerEventKind::Leave { .. } if self.bars.iter().any(|b| b.edge.as_ref().is_some_and(|e| e.wl_surface().id() == id)) => {
                    for i in 0..self.bars.len() { if self.bars[i].edge.as_ref().is_some_and(|e| e.wl_surface().id() == id) { self.bars[i].edge_hovered = false; self.bars[i].left_at = Some(Instant::now()); } }
                    if self.island.is_some() {
                        if let Some(i) = self.bars.iter().position(|b| b.edge.as_ref().is_some_and(|e| e.wl_surface().id() == id)) {
                            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(560)), move |_, _, app: &mut App| { if i < app.bars.len() { app.draw_island(i); } TimeoutAction::Drop });
                        }
                    }
                }
                PointerEventKind::Enter { .. } if self.bars.iter().any(|b| b.layer.wl_surface().id() == id) => {
                    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("taskbar: pointer in at {x:.0},{y:.0}"); }
                    for i in 0..self.bars.len() { if self.bars[i].layer.wl_surface().id() == id { self.bars[i].hovered = true; self.draw_island(i); } }
                }
                PointerEventKind::Leave { .. } if self.bars.iter().any(|b| b.layer.wl_surface().id() == id) => {
                    for i in 0..self.bars.len() { if self.bars[i].layer.wl_surface().id() == id { self.bars[i].hovered = false; self.bars[i].left_at = Some(Instant::now()); } }
                    // (looked at again once its moment of grace is over)
                    if self.island.is_some() {
                        if let Some(i) = self.bars.iter().position(|b| b.layer.wl_surface().id() == id) {
                            let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(560)), move |_, _, app: &mut App| { if i < app.bars.len() { app.draw_island(i); } TimeoutAction::Drop });
                        }
                    }
                }
                PointerEventKind::Enter { .. } if self.bars.iter().any(|b| b.minis.iter().any(|m| m.layer.wl_surface().id() == id)) => {
                    // (mini_hover, above, has it)
                }
                PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                    if let Some((i, x0, _)) = self.task_drag { if self.bars.iter().any(|b| b.layer.wl_surface().id() == id || b.dock.as_ref().is_some_and(|d| d.layer.wl_surface().id() == id)) {
                        if x0.is_nan() { if self.bars.iter().all(|b| b.configured || b.hidden) { self.task_drag = Some((i, x, 0.0)); } continue; }
                        self.task_drag = Some((i, x0, (x - x0) as f32)); self.redraw_bars(); continue;
                    } }
                    if on_hub && self.hub.as_ref().is_some_and(|h| h.tab == 8) {
                        let hit = self.hub.as_ref().and_then(|h| h.tl_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
                        if let Some(h) = &mut self.hub { if h.tl_hover != hit { h.tl_hover = hit; self.draw_hub(); } }
                    }
                    if on_hub && self.hub.as_ref().is_some_and(|h| h.tab == 7) {
                        let hit = self.hub.as_ref().and_then(|h| h.wb_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4));
                        if let Some(h) = &mut self.hub { if h.wb_hover != hit { h.wb_hover = hit; self.draw_hub(); } }
                    }
                    if on_polkit { if let Some(w) = &mut self.polkit_win { if w.hover != polkit_hit { w.hover = polkit_hit; self.draw_polkit(); } } }
                    if on_sound {
                        if let Some((lv, _)) = self.sound.as_ref().and_then(|w| w.drag) { if let Some(v) = self.sound_at(lv, x) { self.set_sound(lv, v, false); } continue; }
                        let h = sound_hit(self);
                        if let Some(n) = &mut self.sound { if n.hover != h { n.hover = h; self.draw_sound(); } }
                    }
                    if on_sys {
                        let h = sys_hit(self);
                        if let Some(n) = &mut self.sysdrop { if n.hover != h { n.hover = h; self.draw_sys(); } }
                    }
                    if on_notes {
                        let h = note_hit(self);
                        // (Fluid: its cards are jelly under the pointer, drawn as it moves over them)
                        let jelly = draw::look().blobs && draw::animations_on();
                        if let Some(n) = &mut self.notelist { if n.hover != h || jelly { n.hover = h; self.draw_notes(); } }
                    }
                    if on_hub {
                        if let Some((m, r)) = self.hub.as_ref().and_then(|h| h.mp_drag.clone()) {
                            // (the volume and the balance are a command each: not one for every move of the pointer)
                            let band = matches!(m, mediapage::Hit::Band(_));
                            if band || self.mp_drag_at.elapsed() >= Duration::from_millis(30) { self.mp_drag_at = Instant::now(); self.press_media(m, r, x, y); }
                            continue;
                        }
                        if let Some((i, _)) = self.hub.as_ref().and_then(|h| h.drag) { if let Some(v) = self.level_at(i, x) { self.set_level(i, v, false); } continue; }
                        let hit = self.hub_hit(x, y);
                        let nh = self.hub.as_ref().filter(|h| h.tab == 5).and_then(|h| h.net_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4.clone()));
                        let mh = self.hub.as_ref().filter(|h| h.tab == 6).and_then(|h| h.mp_hits.borrow().iter().find(|t| (x as f32) >= t.0 && (x as f32) <= t.0 + t.2 && (y as f32) >= t.1 && (y as f32) <= t.1 + t.3).map(|t| t.4.clone()));
                        if let Some(h) = &mut self.hub { if h.hover != hit || h.net_hover != nh || h.mp_hover != mh { h.hover = hit; h.net_hover = nh; h.mp_hover = mh; self.draw_hub(); } }
                    } else if on_launcher {
                        let row = launcher_row(self);
                        if let Some(l) = &mut self.launcher { l.ptr = Some((x, y)); if l.hover != row { l.hover = row; self.draw_launcher(); } }
                    } else if on_dock_pick {
                        let h = self.dock_pick_hit(x, y);
                        if let Some(w) = &mut self.dock_pick { if w.st.hover != h { w.st.hover = h; self.draw_dock_pick(); } }
                    } else if on_appimg {
                        let h = self.appimages_hit(x, y);
                        if let Some(w) = &mut self.appimg_win { if w.st.hover != h { w.st.hover = h; self.draw_appimages(); } }
                    } else if on_settings && self.settings_win.as_ref().is_some_and(|w| w.st.arr.drag.is_some()) {
                        if let Some(w) = &mut self.settings_win { w.st.arr.moved(x as f32, y as f32); }
                        self.draw_settings();
                    } else if on_settings && self.settings_win.as_ref().is_some_and(|w| w.st.zdrag.is_some()) {
                        if self.settings_win.as_mut().is_some_and(|w| barpage::zone_move(&mut w.st, x as f32, y as f32)) { self.draw_settings(); }
                    } else if on_settings && self.settings_win.as_ref().is_some_and(|w| w.st.adrag.is_some()) {
                        if let Some(w) = &mut self.settings_win { adj_follow(&mut w.st, x as f32); }
                        self.draw_settings();
                    } else if on_settings && self.settings_win.as_ref().is_some_and(|w| w.st.cdrag.is_some()) {
                        if let Some(w) = &mut self.settings_win { w.st.cp_drag(x as f32, y as f32); }
                        self.draw_settings();
                    } else if on_settings && self.settings_win.as_ref().is_some_and(|w| w.st.tdrag.is_some()) {
                        if self.settings_win.as_mut().is_some_and(|w| w.st.tog_move(x as f32)) { self.draw_settings(); }
                    } else if on_settings && self.settings_win.as_ref().is_some_and(|w| w.st.slide.is_some()) {
                        let d = self.settings_win.as_mut().map(|w| { let k = w.st.slide.unwrap_or(0); w.st.slide_to(k, x as f32) });
                        if let Some(d) = d { if !matches!(d, prefs::Do::Nothing) { self.settings_do(d); self.draw_settings(); } }
                    } else if on_settings {
                        let h = self.settings_hit(x, y);
                        if let Some(w) = &mut self.settings_win { if w.st.hover != h { w.st.hover = h; self.draw_settings(); } }
                    } else if let (Some(wi), Some((si, x0, len, _))) = (on_widget, self.wseek) {
                        if wi == si { let (x, _) = self.widgets[wi].own(x, y); self.wseek = Some((si, x0, len, ((x as f32 - x0) / len.max(1.0)).clamp(0.0, 1.0))); self.draw_widget(wi); }
                    } else if let Some(wi) = on_widget {
                        let (x, y) = self.widgets[wi].own(x, y);
                        let b = self.widgets[wi].buttons.iter().find(|b| (x as f32) >= b.0 && (x as f32) <= b.0 + b.2 && (y as f32) >= b.1 && (y as f32) <= b.1 + b.3).map(|b| b.4);
                        if self.widgets[wi].hover != b { self.widgets[wi].hover = b; self.draw_widget(wi); }
                    } else if on_picker && self.picker.as_ref().is_some_and(|p| p.st.tune_drag.is_some()) {
                        self.tune_drag_to(x as f32);
                    } else if on_picker {
                        let t = tile_at(self).filter(|h| *h != wallpick::Hit::Panel);
                        if let Some(pk) = &mut self.picker { if pk.st.hover != t { pk.st.hover = t; self.draw_picker(); self.picker_preview(); } }
                    } else if on_menu {
                        let row = self.menu_row(x, y);
                        if let Some(m) = &mut self.menu { if m.hover != row { m.hover = row; self.draw_menu(); } }
                    } else if on_popups {
                        let hit = self.popup_hit(x, y).map(|h| h.0);
                        if let Some(p) = &mut self.popups { if p.hover != hit { p.hover = hit; self.draw_popups(); } }
                    }
                }
                PointerEventKind::Leave { .. } if self.bars.iter().any(|b| b.minis.iter().any(|m| m.layer.wl_surface().id() == id)) => {
                    // (mini_hover, above, has it)
                }
                PointerEventKind::Leave { .. } => {
                    if on_hub { if let Some(h) = &mut self.hub { if h.hover.is_some() && h.drag.is_none() { h.hover = None; self.draw_hub(); } } }
                    if on_launcher { if let Some(l) = &mut self.launcher { l.hover = None; } self.draw_launcher(); }
                    if on_popups { if let Some(p) = &mut self.popups { p.hover = None; } self.draw_popups(); }
                    if on_settings { if let Some(w) = &mut self.settings_win { if w.st.hover.is_some() && w.st.slide.is_none() { w.st.hover = None; self.draw_settings(); } } }
                    // (the pointer gone from the picker: a hovered video stops)
                    if on_picker && self.picker.as_ref().is_some_and(|p| p.st.tune_drag.is_some()) { self.tune_let_go(); }
                    if on_picker { if let Some(pk) = &mut self.picker { pk.st.hover = None; } self.picker_preview(); self.draw_picker(); }
                }
                // the wheel over the bar (or a mini bar): the next or previous workspace over the
                // workspaces, the volume over the sound module (Bar → Workspaces / Sound: on unless switched off)
                PointerEventKind::Axis { vertical, .. } if self.bars.iter().any(|b| b.layer.wl_surface().id() == id || b.minis.iter().any(|m| m.layer.wl_surface().id() == id)) => {
                    let dy = if vertical.discrete != 0 { vertical.discrete as f64 * 15.0 } else { vertical.absolute };
                    self.bar_wheel += dy;
                    if self.bar_wheel.abs() < 15.0 { continue; }
                    let up = self.bar_wheel < 0.0;
                    self.bar_wheel = 0.0;
                    let found = self.bars.iter().find_map(|b| {
                        if b.layer.wl_surface().id() == id { return b.hits.iter().find(|(a, z, _)| x >= *a && x <= *z).map(|t| (t.2, b.name.clone())); }
                        b.minis.iter().find(|m| m.layer.wl_surface().id() == id)?.hit(x, y).map(|h| (h, b.name.clone()))
                    });
                    let sp = island::Spec::load();
                    match found {
                        Some((desk::Hit::Workspace(_), screen)) if sp.on("ws.scroll", true) => {
                            let l: Vec<&niri::Workspace> = self.niri.workspaces.iter().filter(|w| w.output.as_deref() == Some(screen.as_str())).collect();
                            if let Some(i) = l.iter().position(|w| w.active) {
                                let to = i as i64 + if up { -1 } else { 1 };
                                if to >= 0 && (to as usize) < l.len() { let wid = l[to as usize].id; if hypr::here() { hypr::focus_workspace(wid) } else if mango::here() { mango::focus_workspace(wid) } else { niri::focus_workspace(wid) } }
                            }
                        }
                        Some((desk::Hit::Sound, _)) if sp.on("sound.scroll", true) => {
                            if let Some((v, _)) = self.bottom().volume {
                                let step = (sp.num("sound.step", 5.0) / 100.0).clamp(0.01, 0.2);
                                let to = (((v + if up { step } else { -step }) * 100.0).round() / 100.0).clamp(0.0, 1.0);
                                hub::act("wpctl", vec!["set-volume".into(), "@DEFAULT_AUDIO_SINK@".into(), format!("{to:.2}")]);
                            }
                        }
                        _ => {}
                    }
                }
                PointerEventKind::Axis { vertical, .. } if on_dock_pick => {
                    let (d, notch) = draw::wheel_px(&vertical);
                    if let Some(w) = &mut self.dock_pick { w.st.scroll_by(d, notch); }
                    self.draw_dock_pick();
                }
                PointerEventKind::Axis { vertical, .. } if on_appimg => {
                    let (d, notch) = draw::wheel_px(&vertical);
                    if let Some(w) = &mut self.appimg_win { w.st.glide.to = w.st.scroll; w.st.glide.by(d, notch, 0.0, w.st.max_scroll); w.st.scroll = w.st.glide.to; }
                    self.draw_appimages();
                }
                PointerEventKind::Axis { vertical, .. } if on_settings => {
                    let (dy, notch) = draw::wheel_px(&vertical);
                    if let Some(w) = &mut self.settings_win {
                        // (the list scrolls, over a slider too: the wheel never changes a value)
                        w.st.wheel(x as f32, dy, notch);
                    }
                    self.draw_settings();
                }
                PointerEventKind::Axis { vertical, .. } if on_picker => {
                    let speed = draw::anim_speed();
                    if let Some(pk) = &mut self.picker {
                        let st = &mut pk.st;
                        // (scrolling away from a wallpaper's menu closes it)
                        st.close_menu();
                        if st.online {
                            let d = draw::wheel_px(&vertical).0;
                            st.wh_scroll_to = (st.wh_scroll_to + d).max(0.0);
                        } else if st.tab == 0 && st.flow {
                            // (a notch, or a touchpad's swipe a step at a time)
                            let d = if vertical.value120 != 0 { vertical.value120 as f64 / 120.0 } else if vertical.discrete != 0 { vertical.discrete as f64 } else { vertical.absolute / 15.0 };
                            if d.abs() >= 0.5 { st.go(if d > 0.0 { 1 } else { -1 }, speed); }
                        } else {
                            let d = draw::wheel_px(&vertical).0;
                            let t = st.tab;
                            st.scroll_to[t] = (st.scroll_to[t] + d).max(0.0);
                            st.keyed = false;
                        }
                    }
                    self.draw_picker();
                }
                PointerEventKind::Axis { vertical, .. } if on_notes => {
                    let max = self.notes_max_scroll();
                    if let Some(n) = &mut self.notelist {
                        let (d, notch) = draw::wheel_px(&vertical);
                        n.glide.to = n.scroll; n.glide.by(d, notch, 0.0, max); n.scroll = n.glide.to;
                    }
                    self.draw_notes();
                }
                PointerEventKind::Axis { vertical, .. } if on_launcher => {
                    if let Some(l) = &mut self.launcher {
                        // (the app launcher, the start menu and the other lists: by pixels, gliding)
                        if let Some(st) = &l.start {
                            let (max_top, row) = if l.query.is_empty() { (st.grid_rows().saturating_sub(st.rows_shown().saturating_sub(1)), startmenu::GRID_ROW) } else { (l.results.len().saturating_sub(st.list_rows()), startmenu::LIST_ROW) };
                            let (d, notch) = draw::wheel_px(&vertical);
                            if l.glide.to.floor() as usize != l.top { l.glide.go(l.top as f32, false); }
                            l.glide.by(d / row, notch, 0.0, max_top as f32);
                            l.top = l.glide.to.floor() as usize;
                            self.draw_launcher();
                            continue;
                        }
                        if l.start.is_none() && l.lay.is_none() {
                            let max_top = l.results.len().saturating_sub(launcher::ROWS);
                            let (d, notch) = draw::wheel_px(&vertical);
                            if l.glide.to.floor() as usize != l.top { l.glide.go(l.top as f32, false); }
                            l.glide.by(d / launcher::ROW, notch, 0.0, max_top as f32);
                            l.top = l.glide.to.floor() as usize;
                            self.draw_launcher();
                            continue;
                        }
                        if let (None, Some(y)) = (&l.start, &l.lay) {
                            let grid = y.grid && l.query.trim().is_empty();
                            let max_top = if grid { l.results.len().div_ceil(y.cols).saturating_sub(y.grid_rows()) } else { l.results.len().saturating_sub(y.list_rows()) };
                            let (d, notch) = draw::wheel_px(&vertical);
                            let row = if grid { launcher::GRID_H } else { launcher::LROW };
                            if l.glide.to.floor() as usize != l.top { l.glide.go(l.top as f32, false); }
                            l.glide.by(d / row, notch, 0.0, max_top as f32);
                            l.top = l.glide.to.floor() as usize;
                            self.draw_launcher();
                            continue;
                        }
                        let step: i64 = if vertical.absolute > 0.0 { 1 } else if vertical.absolute < 0.0 { -1 } else { 0 };
                        let max_top = match &l.start {
                            Some(st) if l.query.is_empty() => st.grid_rows().saturating_sub(st.rows_shown().saturating_sub(1)),
                            Some(st) => l.results.len().saturating_sub(st.list_rows()),
                            None => match &l.lay {
                                Some(y) if y.grid && l.query.trim().is_empty() => l.results.len().div_ceil(y.cols).saturating_sub(y.grid_rows()),
                                Some(y) => l.results.len().saturating_sub(y.list_rows()),
                                None => l.results.len().saturating_sub(launcher::ROWS),
                            },
                        };
                        l.top = (l.top as i64 + step).clamp(0, max_top as i64) as usize;
                    }
                    self.draw_launcher();
                }
                _ => {}
            }
        }
        if clicked { sounds::click_if_quiet(sounds_before); }
        if hypr::here() && self.menus_open() != _menus_before { let want = self.menus_open(); self.hypr_mouse.tick(want); }
    }
}

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        if let Some(t) = &self.locked_tx { let _ = t.send(()); }
        // (noted: the shell crashing now and coming back locks again at once)
        let _ = crate::secure::write_private(&lock_marker(), b"locked\n");
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        // (the compositor wouldn't lock: another locker has it)
        self.lock_gone();
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: SessionLockSurface, c: SessionLockSurfaceConfigure, _: u32) {
        let Some(l) = &mut self.lock else { return };
        let Some(i) = l.surfaces.iter().position(|s| s.surface.wl_surface() == surface.wl_surface()) else { return };
        l.surfaces[i].resized(c.new_size);
        self.draw_lock(i);
    }
}

impl Dispatch<ExtIdleNotificationV1, IdleWhat> for App {
    fn event(app: &mut Self, _: &ExtIdleNotificationV1, e: ext_idle_notification_v1::Event, what: &IdleWhat, _: &Connection, _: &QueueHandle<Self>) {
        match (e, what) {
            (ext_idle_notification_v1::Event::Idled, IdleWhat::Action(cmd, _)) => { let _ = std::process::Command::new("sh").args(["-c", cmd]).spawn(); }
            (ext_idle_notification_v1::Event::Resumed, IdleWhat::Action(_, back)) => { if !back.trim().is_empty() { let _ = std::process::Command::new("sh").args(["-c", back]).spawn(); } }
            (ext_idle_notification_v1::Event::Idled, IdleWhat::Dim) => { if app.lock.is_none() { app.dim_screens(true); } }
            (ext_idle_notification_v1::Event::Resumed, IdleWhat::Dim) => app.dim_screens(false),
            (ext_idle_notification_v1::Event::Idled, IdleWhat::Lock) => { app.dim_screens(false); app.lock_now(); }
            (ext_idle_notification_v1::Event::Idled, IdleWhat::ScreenOff) => app.screens(false),
            (ext_idle_notification_v1::Event::Resumed, IdleWhat::ScreenOff) => app.screens(true),
            (ext_idle_notification_v1::Event::Idled, IdleWhat::Quiet) => app.wb_idle = true,
            (ext_idle_notification_v1::Event::Resumed, IdleWhat::Quiet) => app.wb_idle = false,
            (ext_idle_notification_v1::Event::Idled, IdleWhat::Suspend) => { app.lock_quick(); power::act("suspend"); }
            _ => {}
        }
    }
}

/// logind's (or elogind's) PrepareForSleep: a delay is held (taken again after each wake) so the
/// lock is up before the computer sleeps; let go once the shell says it's locked (2 s at most)
fn sleep_watch(tx: channel::Sender<()>, locked: std::sync::mpsc::Receiver<()>) {
    let Ok(conn) = zbus::blocking::Connection::system() else { return };
    let Ok(proxy) = zbus::blocking::Proxy::new(&conn, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager") else { return };
    let take = || proxy.call::<_, _, zbus::zvariant::OwnedFd>("Inhibit", &("sleep", "Monolith", "Locking the screen first", "delay")).ok();
    let mut hold = take();
    let Ok(signals) = proxy.receive_signal("PrepareForSleep") else { return };
    for m in signals {
        let Ok(going) = m.body().deserialize::<bool>() else { continue };
        if going {
            while locked.try_recv().is_ok() {}
            if tx.send(()).is_err() { return; }
            let _ = locked.recv_timeout(Duration::from_secs(2));
            hold = None;
        } else if hold.is_none() {
            hold = take();
        }
    }
    drop(hold);
}

// ── drag and drop: files from an app (text/uri-list) on the AppImages window, or on a desktop
// icon that takes them (the Trash, Home, a folder) ──
use smithay_client_toolkit::data_device_manager::{data_device::DataDeviceHandler, data_offer::{DataOfferHandler, DragOffer}};
use smithay_client_toolkit::reexports::client::protocol::{wl_data_device, wl_data_device_manager::DndAction};

/// where dropped files go
#[derive(Clone, Debug, PartialEq)]
pub enum DropTo { AppImages, Trash, Into(std::path::PathBuf) }

/// Dropped files put where they were dropped (on a thread: a big folder moved to another drive takes
/// a while). Only local files; nothing is ever written over: a name the folder has already stays put
fn drop_files(to: DropTo, uris: &str) {
    let files: Vec<std::path::PathBuf> = uris.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.strip_prefix("file://")).map(|p| std::path::PathBuf::from(pct_decode(p)))
        .filter(|p| p.is_absolute() && (p.exists() || p.is_symlink())).collect();
    if files.is_empty() { return; }
    match to {
        DropTo::Trash => { deskicons::to_trash(&files); }
        DropTo::Into(dir) => {
            for f in files {
                let Some(n) = f.file_name() else { continue };
                let to = dir.join(n);
                // (into itself, or where it already is: left alone)
                if to.exists() || to.is_symlink() || dir.starts_with(&f) { continue; }
                if std::fs::rename(&f, &to).is_err() {
                    // (another drive: mv copies then removes; -n never writes over)
                    let _ = std::process::Command::new("mv").arg("-n").arg("--").arg(&f).arg(&dir).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                }
            }
        }
        DropTo::AppImages => {}
    }
}

/// a uri's %xx decoded (names with spaces and the like)
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) { out.push(v); i += 3; continue; }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod drop_tests {
    use super::*;
    #[test]
    fn names_decoded() {
        assert_eq!(pct_decode("/a%20b%20%C3%A9.txt"), "/a b é.txt");
        // (a stray % or one before a non-ASCII letter stays as it is: no panic)
        assert_eq!(pct_decode("/50%"), "/50%");
        assert_eq!(pct_decode("/x%é1"), "/x%é1");
    }
    #[test]
    fn dropped_into_a_folder_never_overwrites() {
        let d = std::env::temp_dir().join(format!("monolith-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("into")).unwrap();
        std::fs::write(d.join("new.txt"), "new").unwrap();
        std::fs::write(d.join("same.txt"), "mine").unwrap();
        std::fs::write(d.join("into/same.txt"), "theirs").unwrap();
        let uris = format!("file://{0}/new.txt\r\nfile://{0}/same.txt\r\nfile://{0}/into\r\n", d.display());
        drop_files(DropTo::Into(d.join("into")), &uris);
        assert_eq!(std::fs::read_to_string(d.join("into/new.txt")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(d.join("into/same.txt")).unwrap(), "theirs");
        assert!(d.join("same.txt").exists() && d.join("into").is_dir());
        let _ = std::fs::remove_dir_all(&d);
    }
}

impl App {
    /// where files held over a surface would go
    fn drop_target(&self, surface: &wl_surface::WlSurface) -> Option<DropTo> {
        if self.appimg_win.as_ref().is_some_and(|w| w.p.layer.wl_surface() == surface && w.p.closing.is_none()) { return Some(DropTo::AppImages); }
        self.icon_drop_into(surface).map(|(_, to)| to)
    }
}

impl DataDeviceHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, dev: &wl_data_device::WlDataDevice, _: f64, _: f64, surface: &wl_surface::WlSurface) {
        let Some(offer) = self.data_dev.as_ref().filter(|d| d.inner() == dev).and_then(|d| d.data().drag_offer()) else { return };
        let files = offer.with_mime_types(|m| m.iter().any(|t| t == "text/uri-list"));
        let to = if files { self.drop_target(surface) } else { None };
        match &to {
            Some(DropTo::AppImages) => {
                offer.accept_mime_type(offer.serial, Some("text/uri-list".into()));
                offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                if let Some(w) = &mut self.appimg_win { w.st.drop_hover = true; }
                self.draw_appimages();
            }
            Some(_) => {
                // (moved: the file manager shows a move, and these are moved, not copied)
                offer.accept_mime_type(offer.serial, Some("text/uri-list".into()));
                offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
                let key = self.icon_drop_into(surface).map(|(k, _)| k);
                self.icon_drop_hover(key);
            }
            None => {
                offer.accept_mime_type(offer.serial, None);
                offer.set_actions(DndAction::empty(), DndAction::empty());
            }
        }
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_data_device::WlDataDevice) {
        if let Some(w) = &mut self.appimg_win { if w.st.drop_hover { w.st.drop_hover = false; self.draw_appimages(); } }
        self.icon_drop_hover(None);
    }
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_data_device::WlDataDevice, _: f64, _: f64) {}
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_data_device::WlDataDevice) {}
    fn drop_performed(&mut self, conn: &Connection, _: &QueueHandle<Self>, dev: &wl_data_device::WlDataDevice) {
        if let Some(w) = &mut self.appimg_win { w.st.drop_hover = false; }
        self.icon_drop_hover(None);
        let Some(offer) = self.data_dev.as_ref().filter(|d| d.inner() == dev).and_then(|d| d.data().drag_offer()) else { return };
        let Some(to) = self.drop_target(&offer.surface) else { return };
        // (what was dropped, read off the pipe on a thread: the other app writes it once asked)
        if let Ok(pipe) = offer.receive("text/uri-list".into()) {
            let _ = conn.flush();
            use std::os::unix::io::{AsRawFd, FromRawFd};
            let fd = unsafe { libc::dup(pipe.as_raw_fd()) };
            drop(pipe);
            if fd >= 0 {
                let tx = self.drop_tx.clone();
                std::thread::spawn(move || {
                    use std::io::Read;
                    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
                    let mut text = String::new();
                    let _ = f.read_to_string(&mut text);
                    if let Some(tx) = tx { let _ = tx.send((to, text)); }
                });
            }
        }
        offer.finish();
        offer.destroy();
        self.draw_appimages();
    }
}
impl DataOfferHandler for App {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, offer: &mut DragOffer, _: DndAction) {
        match self.drop_target(&offer.surface) {
            Some(DropTo::AppImages) => offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy),
            Some(_) => offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move),
            None => {}
        }
    }
    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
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
delegate_noop!(App: ignore WlSubcompositor);
delegate_noop!(App: ignore WlSubsurface);
delegate_noop!(App: WpViewport);
delegate_noop!(App: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(App: ignore WpCursorShapeManagerV1);
delegate_noop!(App: ignore WpCursorShapeDeviceV1);
delegate_noop!(App: ExtBackgroundEffectSurfaceV1);
delegate_noop!(App: ExtIdleNotifierV1);
delegate_noop!(App: ignore ZwpKeyboardShortcutsInhibitManagerV1);
delegate_noop!(App: ignore ZwpKeyboardShortcutsInhibitorV1);
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1, zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1};
delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

/// Bluetooth for the bar's module: on, and how many devices are connected (None: no adapter).
/// Asked of bluetoothctl on a thread every 5 s once something wants it; the last answer meanwhile
fn bluetooth_now() -> Option<(bool, usize)> {
    use std::sync::{Mutex, OnceLock};
    static LAST: Mutex<Option<(bool, usize)>> = Mutex::new(None);
    static GOING: OnceLock<()> = OnceLock::new();
    GOING.get_or_init(|| {
        std::thread::spawn(|| loop {
            let adapter = std::fs::read_dir("/sys/class/bluetooth").map(|mut d| d.next().is_some()).unwrap_or(false);
            let run = |args: &[&str]| std::process::Command::new("timeout").arg("2").arg("bluetoothctl").args(args).stderr(std::process::Stdio::null()).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string());
            let v = if !adapter { None } else {
                run(&["show"]).filter(|s| s.contains("Powered:")).map(|s| {
                    let on = s.contains("Powered: yes");
                    (on, if on { run(&["devices", "Connected"]).map_or(0, |l| l.lines().filter(|x| x.starts_with("Device ")).count()) } else { 0 })
                })
            };
            *LAST.lock().unwrap_or_else(|e| e.into_inner()) = v;
            std::thread::sleep(Duration::from_secs(5));
        });
    });
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// the computer's use as the widgets show it
fn sys_of(st: &stats::Stats) -> widgets::Sys {
    let h = &st.hist[0];
    widgets::Sys { cpu: st.cpu as f32 / 100.0, mem: st.mem as f32 / 100.0, gpu: st.gpu as f32 / 100.0, temp: st.temp, gpu_temp: st.gpu_temp, mem_used: st.mem_used, mem_total: st.mem_total,
        cpu_avg: if h.is_empty() { 0.0 } else { h.iter().sum::<f32>() / h.len() as f32 } }
}

/// the laptop's battery: how full (0..1) and whether it's charging; None without one
fn battery_now() -> Option<(f32, bool)> {
    use std::sync::Mutex;
    // (read again every 20 s: asked for with every drawing of the bar)
    static LAST: Mutex<Option<(Instant, Option<(f32, bool)>)>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref() { if at.elapsed() < Duration::from_secs(20) { return *v; } }
    let v = std::fs::read_dir("/sys/class/power_supply").ok().and_then(|rd| rd.flatten().find_map(|e| {
        let p = e.path();
        if std::fs::read_to_string(p.join("type")).ok()?.trim() != "Battery" { return None; }
        // (a mouse's or a headset's battery isn't the laptop's)
        if std::fs::read_to_string(p.join("scope")).is_ok_and(|s| s.trim() == "Device") { return None; }
        let lv: f32 = std::fs::read_to_string(p.join("capacity")).ok()?.trim().parse().ok()?;
        Some((lv / 100.0, std::fs::read_to_string(p.join("status")).is_ok_and(|s| s.trim() == "Charging")))
    }));
    *g = Some((Instant::now(), v));
    v
}

/// a key typed in one of Monolith's fields: its sound (printable keys, and Backspace/Delete)
/// niri: neither Hyprland nor mango (niri's own commands, its Desktop mode windows, its outputs)
/// the compositor animates a workspace switch itself (Hyprland, mango): the shell only draws light
/// over it. On niri the switch can be at once, with the wallpaper over it taken away by the effect
fn ws_own() -> bool { hypr::here() || mango::here() }
fn niri_here() -> bool { !hypr::here() && !mango::here() }

fn key_sound(e: &KeyEvent, mods: bool) {
    if matches!(e.keysym, Keysym::BackSpace | Keysym::Delete) { sounds::key(true); }
    else if !mods && e.utf8.as_deref().is_some_and(|t| t.chars().next().is_some_and(|c| !c.is_control())) { sounds::key(false); }
}

/// Hyprland: whether the focused window is fullscreen (hyprctl says it outright)
fn fullscreen_now() -> bool {
    std::process::Command::new("hyprctl").args(["activewindow", "-j"]).output().ok().and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .is_some_and(|w| w["fullscreen"].as_i64().unwrap_or(0) > 0 || w["fullscreen"].as_bool() == Some(true))
}

// ── Hyprland's toplevels: each window's identifier, by its address (Alt+Tab's pictures) ──
struct TlList;
struct TlHandle;
struct TlMapMgr;
struct TlMapping(String);
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{ext_foreign_toplevel_handle_v1 as tl_handle, ext_foreign_toplevel_list_v1 as tl_list};
use hyprmap::client::{hyprland_toplevel_mapping_manager_v1 as tl_mapmgr, hyprland_toplevel_window_mapping_handle_v1 as tl_mapping};
impl smithay_client_toolkit::dispatch2::Dispatch2<tl_list::ExtForeignToplevelListV1, App> for TlList {
    fn event(&self, _: &mut App, _: &tl_list::ExtForeignToplevelListV1, _: tl_list::Event, _: &Connection, _: &QueueHandle<App>) {}
    fn event_created_child(_: u16, qh: &QueueHandle<App>) -> std::sync::Arc<dyn wayland_client::backend::ObjectData> { qh.make_data::<tl_handle::ExtForeignToplevelHandleV1, TlHandle>(TlHandle) }
}
impl smithay_client_toolkit::dispatch2::Dispatch2<tl_handle::ExtForeignToplevelHandleV1, App> for TlHandle {
    fn event(&self, app: &mut App, h: &tl_handle::ExtForeignToplevelHandleV1, e: tl_handle::Event, _: &Connection, qh: &QueueHandle<App>) {
        match e {
            tl_handle::Event::Identifier { identifier } => {
                app.tl_ids.insert(h.id().protocol_id(), identifier.clone());
                if let Some(m) = &app.tl_map { m.get_window_for_toplevel(h, qh, TlMapping(identifier)); }
            }
            tl_handle::Event::Closed => {
                if let Some(ident) = app.tl_ids.remove(&h.id().protocol_id()) { app.tl_addr.retain(|_, v| *v != ident); }
                h.destroy();
            }
            _ => {}
        }
    }
}
impl smithay_client_toolkit::dispatch2::Dispatch2<tl_mapmgr::HyprlandToplevelMappingManagerV1, App> for TlMapMgr {
    fn event(&self, _: &mut App, _: &tl_mapmgr::HyprlandToplevelMappingManagerV1, _: tl_mapmgr::Event, _: &Connection, _: &QueueHandle<App>) {}
}
impl smithay_client_toolkit::dispatch2::Dispatch2<tl_mapping::HyprlandToplevelWindowMappingHandleV1, App> for TlMapping {
    fn event(&self, app: &mut App, m: &tl_mapping::HyprlandToplevelWindowMappingHandleV1, e: tl_mapping::Event, _: &Connection, _: &QueueHandle<App>) {
        if let tl_mapping::Event::WindowAddress { address_hi, address } = e { app.tl_addr.insert(((address_hi as u64) << 32) | address as u64, self.0.clone()); }
        m.destroy();
    }
}

/// a frame on screen, for pacing (App::hold)
/// A menu shown shorter than it was drawn (gliding to another height): the picture's own bottom
/// edge laid on the rows where it ends now. Only what makes the edge is taken from it: the rounded
/// corners with what's outside them, the outline along them, and the last rows. Between the
/// corners the page itself shows right down to the edge. (All 48 rows of the picture's bottom
/// used to be laid there, and those are empty panel: a dark band went across the last card on
/// the page all the way, and the card was whole again only when the menu arrived.)
/// `rows`: the page's rows there, `strip`: as many rows from the picture's bottom, `row`: bytes a row
fn lay_bottom_edge(rows: &mut [u8], strip: &[u8], row: usize, sc: usize) {
    if row < 16 || rows.len() != strip.len() { return; }
    let (n, w) = (strip.len() / row, row / 4);
    let line = (3 * sc.max(1)).min(n);
    for y in 0..n {
        let s = &strip[y * row..(y + 1) * row];
        let d = &mut rows[y * row..(y + 1) * row];
        if y + line >= n { d.copy_from_slice(s); continue; }
        // (how solid the panel is where it's whole: in the row's middle; a corner's rows are
        // less than that from each side in, then the outline, then whole)
        let full = s[(w / 2) * 4 + 3] as i32;
        let whole = |x: usize| (s[x.min(w - 1) * 4 + 3] as i32 - full).abs() <= 3;
        let mut l = 0;
        while l < w / 2 && !(whole(l) && whole(l + 1) && whole(l + 2)) { l += 1; }
        let mut r = 0;
        while r < w / 2 && !(whole(w - 1 - r) && whole((w - 1).saturating_sub(r + 1)) && whole((w - 1).saturating_sub(r + 2))) { r += 1; }
        let (l, r) = ((l + line).min(w / 2), (r + line).min(w / 2));
        d[..l * 4].copy_from_slice(&s[..l * 4]);
        d[(w - r) * 4..].copy_from_slice(&s[(w - r) * 4..]);
    }
}

/// A buffer with exactly its picture's bytes to draw on. The pool's own `create_buffer` hands back
/// its slot, which is rounded up to 64 bytes: up to 60 bytes longer than width × height × 4
/// whenever those don't divide. A saved picture copied onto it then didn't fit (copy_from_slice
/// stops the shell: the window switcher did, at some numbers of windows), and one compared with
/// it by length never matched (drawn again each time)
pub(crate) trait ExactBuffer {
    fn buffer_exact(&mut self, w: i32, h: i32, stride: i32, format: wl_shm::Format) -> Result<(smithay_client_toolkit::shm::slot::Buffer, &mut [u8]), smithay_client_toolkit::shm::slot::CreateBufferError>;
}
impl ExactBuffer for SlotPool {
    fn buffer_exact(&mut self, w: i32, h: i32, stride: i32, format: wl_shm::Format) -> Result<(smithay_client_toolkit::shm::slot::Buffer, &mut [u8]), smithay_client_toolkit::shm::slot::CreateBufferError> {
        let (buffer, canvas) = self.create_buffer(w, h, stride, format)?;
        let n = ((h.max(0) as usize) * (stride.max(0) as usize)).min(canvas.len());
        Ok((buffer, &mut canvas[..n]))
    }
}

/// how long a draw waits for the screen to show the surface's last picture before it goes ahead
/// anyway (3 frames of a 60 Hz screen: the answer comes within one; a surface that isn't on
/// screen gets none). It was 100 ms: a missing answer meant 10 pictures a second
const PACE_WAIT: Duration = Duration::from_millis(50);

/// how long a menu is left alone before it's kept for its moving lines (three drawings of it:
/// not while the pointer goes over it, each of whose steps draws it anyway)
const SCAN_QUIET: Duration = Duration::from_millis(120);

/// a frame for a menu's moving lines (App::scan_frame): its surface, and which one (Panel::scan_turn)
struct ScanFrame(wl_surface::WlSurface, u32);
impl smithay_client_toolkit::dispatch2::Dispatch2<wl_callback::WlCallback, App> for ScanFrame {
    fn event(&self, app: &mut App, _: &wl_callback::WlCallback, e: wl_callback::Event, _: &Connection, _: &QueueHandle<App>) {
        if let wl_callback::Event::Done { .. } = e { app.scan_frame(&self.0, self.1); }
    }
}

/// a frame of a wallpaper change (App::wall_frame): its surface, and which change (Wall::turn)
struct WallFrame(wl_surface::WlSurface, u32);
impl smithay_client_toolkit::dispatch2::Dispatch2<wl_callback::WlCallback, App> for WallFrame {
    fn event(&self, app: &mut App, _: &wl_callback::WlCallback, e: wl_callback::Event, _: &Connection, _: &QueueHandle<App>) {
        if let wl_callback::Event::Done { .. } = e { app.wall_frame(&self.0, self.1); }
    }
}

/// a video wallpaper's picture shown (App::live_shown): its surface, and which playing (wall::Live::turn)
struct LiveFrame(wl_surface::WlSurface, u32);
/// the name a hovered card's video plays under (no screen has it)
const PREVIEW: &str = "\u{1}preview";
impl smithay_client_toolkit::dispatch2::Dispatch2<wl_callback::WlCallback, App> for LiveFrame {
    fn event(&self, app: &mut App, _: &wl_callback::WlCallback, e: wl_callback::Event, _: &Connection, _: &QueueHandle<App>) {
        if let wl_callback::Event::Done { .. } = e { app.live_shown(&self.0, self.1); }
    }
}

struct PaceFrame(wl_surface::WlSurface, u32);
impl smithay_client_toolkit::dispatch2::Dispatch2<wl_callback::WlCallback, App> for PaceFrame {
    fn event(&self, app: &mut App, _: &wl_callback::WlCallback, e: wl_callback::Event, _: &Connection, _: &QueueHandle<App>) {
        if let wl_callback::Event::Done { .. } = e { app.pace_done(&self.0, self.1); }
    }
}

/// a hub tab's menu name, as the shell's settings call it (menus.moved.<name>)
fn hub_page(tab: usize) -> &'static str {
    match tab { 3 => "gaming", 4 => "calendar", 5 => "network", 6 => "media", 7 => "wellbeing", 8 => "tools", _ => "quick" }
}

/// where a menu goes on its screen (its top and left margins): in the middle, moved by where you
/// dragged that menu to (menus.moved.<page>: pixels from the middle, as the shell kept it), kept
/// on the screen
/// a sum worked out with = in Quick access's calculator: kept in its history (newest first, 60 at most)
fn quick_calc_keep(e: &str, r: &str) {
    let mut l: Vec<serde_json::Value> = settings::get("quick.calcHistory").as_array().cloned().unwrap_or_default();
    l.retain(|h| h["e"].as_str() != Some(e));
    l.insert(0, serde_json::json!({ "e": e, "r": r }));
    l.truncate(60);
    settings::write("quick.calcHistory", serde_json::Value::Array(l));
}

/// where Settings was left (its page and how far down), kept in Monolith's state folder so it opens
/// there again, after a restart too
fn settings_last_file() -> String { format!("{}/.local/state/monolith/settings-last", std::env::var("HOME").unwrap_or_default()) }
fn settings_keep(tab: &str, scroll: f32) { let _ = std::fs::write(settings_last_file(), format!("{tab}\n{scroll:.0}\n")); }
fn settings_last() -> Option<(String, f32)> {
    let t = std::fs::read_to_string(settings_last_file()).ok()?;
    let mut l = t.lines();
    let tab = l.next()?.trim().to_string();
    if tab.is_empty() { return None; }
    Some((tab, l.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0.0)))
}

fn menu_place(screen: (u32, u32), size: (u32, u32), page: &str, nudge: (i32, i32)) -> (i32, i32) {
    let m = settings::get(&format!("menus.moved.{page}"));
    let (mx, my) = (m["x"].as_f64().unwrap_or(0.0).round() as i32, m["y"].as_f64().unwrap_or(0.0).round() as i32);
    // (Where menus open: its own place, else the default; out of the bar it hangs under the bar at
    // its place, floating it goes where the floating place says)
    let v = prefs::load();
    let (bar_place, float_place) = menu_where(&v, page);
    // (a small screen: the menu is shown smaller (fit_of), so its place is worked out on a screen
    // that much bigger, in the menu's own measure, and goes to the screen with it)
    let fit = fit_of(screen) as f64;
    let (sw, sh, w, h) = ((screen.0 as f64 / fit).round() as i32, (screen.1 as f64 / fit).round() as i32, size.0 as i32, size.1 as i32);
    let isl = island::Spec::of(&v);
    // (the room the bar takes at its edge, whichever it's at: a menu there stands clear of it)
    let room = (isl.reserve() as f64 + 8.0) / fit;
    let room_at = |edge: &str, d: i32| if isl.edge() == edge { (room.round() as i32).max(d) } else { d };
    let bar_room = room_at("top", 0);
    let gap = 12;
    let (gl, gr, gb) = (room_at("left", gap), room_at("right", gap), room_at("bottom", gap));
    let (bx, by) = match bar_place.as_str() {
        "start" | "center" | "end" if isl.side == 0 => {
            let bar_w = (isl.width(screen.0 as f64, 0.0) as f64 / fit) as i32;
            let x0 = (sw - bar_w) / 2;
            let x = match bar_place.as_str() { "start" => x0, "end" => x0 + bar_w - w, _ => (sw - w) / 2 };
            (x, if isl.bottom { sh - room.round() as i32 - h } else { room.round() as i32 })
        }
        // (out of a bar down a side: beside it, at its top, its middle or its bottom)
        "start" | "center" | "end" => {
            let x = if isl.side == 1 { gl } else { sw - w - gr };
            (x, match bar_place.as_str() { "start" => gap, "end" => sh - h - gap, _ => (sh - h) / 2 })
        }
        "left" => (gl, (sh - h) / 2),
        "right" => (sw - w - gr, (sh - h) / 2),
        "bottom" => ((sw - w) / 2, sh - h - gb),
        _ => match float_place.as_str() {
            "top-center" => ((sw - w) / 2, bar_room.max(gap)),
            "bottom" => ((sw - w) / 2, sh - h - gb),
            "left" => (gl, (sh - h) / 2),
            "right" => (sw - w - gr, (sh - h) / 2),
            "top-left" => (gl, bar_room.max(gap)),
            "top-right" => (sw - w - gr, bar_room.max(gap)),
            "bottom-left" => (gl, sh - h - gb),
            "bottom-right" => (sw - w - gr, sh - h - gb),
            _ => ((sw - w) / 2 + nudge.0, (sh - h) / 2 + nudge.1),
        },
    };
    let left = (bx + mx).clamp(0, (sw - w).max(0));
    let top = (by + my).clamp(0, (sh - h).max(0));
    (top, left)
}

/// where a menu opens (Settings → Where menus open): out of the bar ("off", "start", "center",
/// "end", "left", "right", "bottom") and where it floats ("center", "top-center", …), its own or the default
fn menu_where(v: &serde_json::Value, page: &str) -> (String, String) {
    let m = &v["menus"];
    let outs = ["off", "start", "center", "end", "left", "right", "bottom"];
    let def_bar = m["barPlace"].as_str().filter(|b| outs.contains(b)).map(String::from).unwrap_or_else(|| if m["position"].as_str().unwrap_or("top") == "top" { "off".into() } else { "off".into() });
    let def_float = { let p = m["position"].as_str().unwrap_or("center"); if p == "top" { "center".to_string() } else { p.to_string() } };
    let own = m["positions"][page].as_str().unwrap_or("").to_string();
    let own_bar = m["barPlaces"][page].as_str().unwrap_or("").to_string();
    let fl = if !own.is_empty() && own != "top" && !own.starts_with("bar-") { own.clone() } else { String::new() };
    let bar = if outs.contains(&own_bar.as_str()) { own_bar } else if own == "top" { "center".into() } else if let Some(b) = own.strip_prefix("bar-") { b.to_string() } else if !fl.is_empty() { "off".into() } else { def_bar };
    (bar, if fl.is_empty() { def_float } else { fl })
}

/// an adjustment of the whole theme following the pointer along its track (near the middle: none)
fn adj_follow(st: &mut prefs::Prefs, x: f32) {
    let Some((what, _, tx, tw, most)) = st.adrag else { return };
    let mut v = (((x - tx) / tw.max(1.0)) * 2.0 - 1.0) * most;
    v = v.clamp(-most, most).round();
    if v.abs() <= most * 0.03 { v = 0.0; }
    st.adrag = Some((what, v, tx, tw, most));
}

/// Wallhaven's search as last set (Settings keeps it)
fn wh_saved(screen: String) -> wallpick::WhSearch {
    let v = prefs::load();
    let w = &v["wallpaper"];
    wallpick::WhSearch { query: w["whQuery"].as_str().unwrap_or("").into(), sort: w["whSort"].as_str().unwrap_or("toplist").into(),
        cats: w["whCats"].as_str().filter(|c| ["100", "010", "110"].contains(c)).unwrap_or("100").into(), fit: w["whFit"].as_bool() != Some(false), screen }
}

/// the hub's place for a tab (the control center's pages sit 4 px off the middle, as they did)
/// a control center page's name among the menus' tabs (menutabs::PAGES)
/// Blur behind panels (Settings → Effects) is asked of the compositor only while something shows
/// through the panels: the setting on, and the panels see-through (the style's own, or Transparency
/// with the panels under full strength). Opaque panels blurred what nobody could see, on every
/// frame the screen was put together. Liquid glass: its panes are glass edge to edge once the
/// wallpaper's copy is ready (until then, or with a wallpaper it can't read, it's frosted by the blur)
fn blur_wanted() -> bool {
    let v = settings::current();
    let th = &v["theme"];
    if th["blur"].as_bool() != Some(true) { return false; }
    let st = draw::style_now();
    if st["liquid"].as_bool() == Some(true) { return !finish::glass_ready(); }
    st["opaque"].as_bool() == Some(false) || (th["transparency"].as_bool() != Some(false) && th["panelOpacity"].as_f64().unwrap_or(1.0) < 0.995)
}

/// with MONOLITH_BAR_MEM: what's in use now, said with a name (where the memory goes at start)
fn mem_mark(tag: &str) {
    if std::env::var_os("MONOLITH_BAR_MEM").is_none() { return; }
    let m = unsafe { libc::mallinfo2() };
    eprintln!("mem at {tag}: in use {:.1} MB, mapped apart {:.1}", m.uordblks as f64 / 1048576.0, m.hblkhd as f64 / 1048576.0);
}

fn hub_tab_page(tab: usize) -> &'static str {
    match tab { 3 => "gaming", 4 => "calendar", 5 => "network", 6 => "media", 7 => "wellbeing", 8 => "tools", _ => "quick" }
}

/// how much smaller the big menus are shown on this screen: they're made for a screen of 1200 by
/// 720 at least (Settings is 1160 wide, the control center up to 640 tall under the bar); on a
/// smaller one (a laptop's 1366 by 768 scaled up) they went off its edges with no way to reach
/// what was there. 1 on every screen big enough
fn fit_of(screen: (u32, u32)) -> f32 {
    if screen.0 == 0 || screen.1 == 0 { return 1.0; }
    let k = (screen.0 as f32 / 1200.0).min(screen.1 as f32 / 720.0);
    if k >= 1.0 { 1.0 } else { ((k * 100.0).floor() / 100.0).max(0.4) }
}
/// the screen as a menu shown smaller on it measures it
fn fit_screen(screen: (u32, u32)) -> (u32, u32) {
    let k = fit_of(screen);
    if k >= 1.0 { screen } else { ((screen.0 as f32 / k).round() as u32, (screen.1 as f32 / k).round() as u32) }
}

fn hub_place(screen: (u32, u32), size: (u32, u32), tab: usize) -> (i32, i32) {
    menu_place(screen, size, hub_page(tab), if tab >= 3 { (0, 0) } else { (-4, 4) })
}

impl App {
    /// the menu under a pointer event that can be moved: (which, its name, its layer, size, screen, nudge)
    fn movable(&self, id: &wayland_client::backend::ObjectId) -> Option<(u8, String, shadow::Placed, (u32, u32), (u32, u32), (i32, i32))> {
        let screen_of = |o: &wl_output::WlOutput| self.bars.iter().find(|b| &b.output == o).map(|b| b.wall.size).unwrap_or((0, 0));
        if let Some(h) = self.hub.as_ref().filter(|h| h.p.layer.wl_surface().id() == *id && h.p.closing.is_none()) {
            return Some((0, hub_page(h.tab).into(), h.p.layer.clone(), h.p.size, screen_of(&h.p.output), if h.tab >= 3 { (0, 0) } else { (-4, 4) }));
        }
        if let Some(w) = self.settings_win.as_ref().filter(|w| w.p.layer.wl_surface().id() == *id && w.p.closing.is_none()) {
            return Some((1, "settings".into(), w.p.layer.clone(), w.p.size, screen_of(&w.p.output), (0, 0)));
        }
        if let Some(l) = self.launcher.as_ref().filter(|l| l.p.layer.wl_surface().id() == *id && l.p.closing.is_none() && l.start.is_none()) {
            let page = match l.kind { launcher::Kind::Clipboard => "clipboard", launcher::Kind::Emoji => "emoji", launcher::Kind::Keys => "keys", launcher::Kind::Windows => "windows", launcher::Kind::Power => "power", _ => "search" };
            return Some((2, page.into(), l.p.layer.clone(), l.p.size, screen_of(&l.p.output), (0, 0)));
        }
        if let Some(w) = self.appimg_win.as_ref().filter(|w| w.p.layer.wl_surface().id() == *id && w.p.closing.is_none()) {
            return Some((3, "appimages".into(), w.p.layer.clone(), w.p.size, screen_of(&w.p.output), (0, 0)));
        }
        None
    }

    /// Super + drag on the hub, Settings or a launcher list moves it, and it opens there after
    /// (menus.moved.<page>, as the shell kept it); Super + double-click puts it back in the middle.
    /// Whether the event was that
    /// the held menu follows the pointer's own movement (`d`: how far it just went)
    /// a menu was moved to `at`: Liquid glass bends what's behind it there (drawn again)
    fn glass_moved(&mut self, which: u8, layer: &LayerSurface, at: (i32, i32)) {
        self.glass_at.insert(layer.wl_surface().id(), at);
        if !draw::look().liquid { return; }
        finish::glass_moved_now();
        match which { 0 => self.draw_hub(), 1 => self.draw_settings(), 3 => self.draw_appimages(), _ => self.draw_launcher() }
    }

    // ── One menu turning into another (morph.rs) ──

    /// a menu's panel by kind: 0 the control center, 1 Settings, 2 the launcher's lists, 3 AppImages
    fn menu_panel(&mut self, kind: u8) -> Option<&mut Panel> {
        match kind { 0 => self.hub.as_mut().map(|h| &mut h.p), 1 => self.settings_win.as_mut().map(|w| &mut w.p), 2 => self.launcher.as_mut().map(|l| &mut l.p), _ => self.appimg_win.as_mut().map(|w| &mut w.p) }
    }
    /// where that menu is on its screen (x, y, w, h); None: nowhere a journey can start or end
    /// (the control center between two pages or out of the bar, the start menu)
    fn menu_box(&self, kind: u8) -> Option<[f32; 4]> {
        if kind == 0 {
            let h = self.hub.as_ref()?;
            if h.bx.is_some() || h.dynm.is_some() { return None; }
            if self.bars.iter().find(|b| b.output == h.p.output).is_none_or(|b| b.wall.size.0 == 0) { return None; }
            let (l, t) = h.place_next.map_or(h.at, |(t, l)| (l, t));
            return Some([l as f32, t as f32, h.p.size.0 as f32, h.p.size.1 as f32]);
        }
        let p = match kind {
            1 => &self.settings_win.as_ref()?.p,
            2 => { let l = self.launcher.as_ref()?; if l.start.is_some() { return None; } &l.p }
            _ => &self.appimg_win.as_ref()?.p,
        };
        let (l, t) = *self.glass_at.get(&p.layer.wl_surface().id())?;
        Some([l as f32, t as f32, p.size.0 as f32, p.size.1 as f32])
    }
    /// this menu is coming out of another and the journey has its picture: nothing of it to draw
    /// until that's over (its own surface is clear meanwhile; drawn each frame all the same, it
    /// took the time the journey's frames need)
    fn morph_has(&self, p: Option<&Panel>) -> bool {
        p.is_some_and(|p| p.morph == 2 && p.closing.is_none() && p.configured) && self.morph.as_ref().is_some_and(|m| m.new.is_some())
    }
    fn menu_draw(&mut self, kind: u8) {
        match kind { 0 => self.draw_hub(), 1 => self.draw_settings(), 2 => self.draw_launcher(), _ => self.draw_appimages() }
    }

    /// another menu is about to open (`keep`: its own kind, left alone): the one open now, noted
    /// with its picture, turns into it (morph_resolve, once the other is made) instead of going
    fn morph_begin(&mut self, keep: &str) {
        // (one key's own steps, a page of the control center: the center first, then the page: once)
        if self.morph_from.as_ref().is_some_and(|f| f.at.elapsed() < Duration::from_millis(40)) { return; }
        if let Some(f) = self.morph_from.take() { self.morph_old_go(f.kind, false); }
        // (one under way: there at once, and this one starts from where it got)
        self.morph_end();
        if !draw::animations_on() || draw::anim_speed() <= 0.0 || draw::menu_timing().0 <= 0.0 { return; }
        // (menus shown smaller, a small screen: one goes and the other comes, no journey between)
        if self.bars.iter().any(|b| fit_of(b.wall.size) < 1.0) { return; }
        let skip = match keep { "hub" => 0u8, "settings" => 1, "launcher" => 2, "appimages" => 3, _ => 9 };
        let Some(kind) = (0..4u8).find(|k| *k != skip && self.menu_panel(*k).is_some_and(|p| p.configured && p.closing.is_none() && p.morph == 0)) else { return };
        let Some(rect) = self.menu_box(kind) else { return };
        // (its finished picture: drawn as it starts to go; out of its bar module's way of going)
        // (drawn now whatever frame of it is still on its way: waited for, there was no picture
        // and no journey, most often on a menu that moves by itself (snow, bubbles))
        let was = std::mem::replace(&mut self.in_frame, true);
        match kind {
            0 => { if let Some(h) = &mut self.hub { h.dyn_from = None; h.dyn_want = false; } self.close_hub() }
            1 => self.close_settings(), 2 => self.close_launcher(), _ => self.close_appimages(),
        }
        self.in_frame = was;
        let Some(p) = self.menu_panel(kind) else { return };
        let (pw, ph) = (p.size.0 as usize * p.scale.max(1) as usize, p.size.1 as usize * p.scale.max(1) as usize);
        // (a buffer can be a little longer than its picture: the picture's own bytes)
        let Some(px) = p.still.as_ref().filter(|v| pw > 0 && ph > 0 && v.len() >= pw * ph * 4).map(|v| v[..pw * ph * 4].to_vec()) else { return };
        p.morph = 1;
        let blur = (p.blur.is_some() && p.blur_state != 0).then_some(p.blur_r);
        let (output, scale) = (p.output.clone(), p.scale.max(1));
        self.morph_from = Some(MorphFrom { kind, pic: morph::Pic { px, w: pw, h: ph }, rect, output, scale, blur, at: Instant::now() });
    }

    /// the old menu let go: at once when the journey's surface is over it (`covered`), else on
    /// its own way out (no journey after all)
    fn morph_old_go(&mut self, kind: u8, covered: bool) {
        if let Some(mut l) = self.launcher_old.take() { l.p.gone(); }
        let Some(p) = self.menu_panel(kind).filter(|p| p.morph == 1) else { return };
        p.morph = 0;
        p.closing = Some(if covered { Instant::now().checked_sub(Duration::from_secs(30)).unwrap_or_else(Instant::now) } else { Instant::now() });
        self.menu_draw(kind);
    }

    /// the bar on this screen is on its way down (fall.rs): its own surface stays clear
    fn fall_hides(&self, screen: &str) -> bool {
        self.fall.as_ref().is_some_and(|f| f.t0.is_some() && f.switched.is_none() && f.parts.iter().any(|p| p.screen == screen))
    }

    /// Desktop mode switched on: the bar starts its fall to the taskbar's place, on each screen
    /// that shows it; switched off (`to_bar`: the bar's settings), the taskbar rises to the bar's.
    /// False: no journey (animations off, nothing to see), the switch is made at once
    fn fall_begin(&mut self, to: Option<&island::Spec>) -> bool {
        if self.ticks < 2 || self.lock.is_some() || !draw::animations_on() || draw::anim_speed() <= 0.0 { return false; }
        let (Some(was), Some(spec)) = (self.island.clone(), to.cloned()) else { return false };
        // (to the taskbar: the dock sinks into it on the way)
        let down = spec.desk && !was.desk;
        let mut parts = Vec::new();
        for i in 0..self.bars.len() {
            let (name, sc, bw, output, wall) = { let x = &self.bars[i]; (x.name.clone(), x.scale.max(1), x.width, x.output.clone(), x.wall.size) };
            { let x = &self.bars[i]; if x.hidden || !x.configured || x.tucked || x.away_set || x.morph.is_some() || bw < 2 || spec.hidden.contains(&name) || was.hidden.contains(&name) { continue; } }
            let (sw, sh) = self.outputs.info(&output).and_then(|i| i.logical_size).map(|(w, h)| (w as f32, h as f32)).unwrap_or((wall.0 as f32, wall.1 as f32));
            if sw < 2.0 || sh < 2.0 { continue; }
            // (how long each is: the one showing as it is, the other as it will be; each as it draws itself)
            let nl = self.bar_len(&spec, &name, sw as f64, sh as f64);
            if nl < 2 { continue; }
            let old = self.bar_pic(&was, &name, bw, sc);
            let new = self.bar_pic(&spec, &name, nl, sc);
            let (from, to) = (was.place(sw, sh, bw as f32), spec.place(sw, sh, nl as f32));
            let bb = morph::bbox(from, to, sw, sh);
            let surface = self.compositor.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-morph"), Some(&output));
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_margin(bb[1], 0, 0, bb[0]);
            layer.set_size(bb[2] as u32, bb[3] as u32);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            // (it takes no clicks)
            if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
            layer.commit();
            parts.push(fall::Part::new(name, layer, bb, from, to, old, new, sc));
        }
        if parts.is_empty() { return false; }
        self.fall_serial += 1;
        let serial = self.fall_serial;
        let dur_ms = draw::ms(620.0) * 1000.0;
        // (arranging the apps ends with the bar they were on)
        self.task_edit = false; self.task_drag = None; self.task_press = None;
        self.fall = Some(fall::Fall::new(parts, dur_ms, serial, down));
        // (whatever happens (a screen gone, no frame ever shown): the switch is made all the same)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(1500 + dur_ms as u64)), move |_, _, app: &mut App| {
            if app.fall.as_ref().is_some_and(|f| f.serial == serial) { app.fall_end(); }
            TimeoutAction::Drop
        });
        true
    }

    /// the fall over: the switch made if it wasn't yet, its surfaces gone
    fn fall_end(&mut self) {
        let Some(f) = &mut self.fall else { return };
        if f.switched.is_none() { f.switched = Some(Instant::now()); self.fall_switch(); }
        self.fall = None;
        self.redraw_bars();
    }

    /// the box has landed: the bar becomes the taskbar (the settings read again, this time for real)
    fn fall_switch(&mut self) {
        if self.lock.is_some() { return; }
        self.island_settings();
        for i in 0..self.bars.len() { self.draw_minis(i); }
        self.redraw_bars();
    }

    /// a frame of the fall (`only`: that surface's, its frame came; None: every screen's)
    fn draw_fall(&mut self, only: Option<&wl_surface::WlSurface>) {
        let Some(f) = &mut self.fall else { return };
        if !f.ready() { return; }
        let first = f.t0.is_none();
        let t = f.t();
        for p in &mut f.parts {
            if !p.configured || (!first && only.is_some_and(|s| p.layer.wl_surface() != s)) { continue; }
            let s = p.layer.wl_surface().clone();
            s.frame(&self.qh, FrameCallbackData(s.clone()));
            if p.draw(&self.shm, t) { p.layer.commit(); }
        }
        // (its first frame, the bar where it is, is on its way to the screen: the bar's own surface
        // clears and the dock starts to sink; the clock starts)
        if std::env::var_os("MONOLITH_MORPH_DEBUG").is_some() { eprintln!("fall t {t:.2} first {first} switched {} parts {}", f.switched.is_some(), f.parts.len()); }
        if first { f.t0 = Some(Instant::now()); self.redraw_bars(); return; }
        if t >= 1.0 && f.switched.is_none() { f.switched = Some(Instant::now()); self.fall_switch(); return; }
        // (landed and switched: gone once the taskbar has drawn itself under it)
        let Some(f) = &self.fall else { return };
        if let Some(at) = f.switched {
            let there = f.parts.iter().all(|p| self.bars.iter().find(|b| b.name == p.screen).is_none_or(|b| b.hidden || (b.configured && !b.drawn.is_empty())));
            if (there && at.elapsed() > Duration::from_millis(50)) || at.elapsed() > Duration::from_millis(600) { self.fall = None; }
        }
    }

    /// the other menu is made: the journey's surface, over the box round the two
    fn morph_resolve(&mut self) {
        let Some(f) = self.morph_from.take() else { return };
        let to = (0..4u8).find(|k| self.menu_panel(*k).is_some_and(|p| p.closing.is_none() && p.morph == 0 && p.output == f.output));
        let screen = self.bars.iter().find(|b| b.output == f.output).map(|b| b.wall.size).unwrap_or((0, 0));
        let (Some(to), true) = (to, screen.0 > 0) else { self.morph_old_go(f.kind, false); return };
        let Some(tb) = self.menu_box(to) else { self.morph_old_go(f.kind, false); return };
        let bb = morph::bbox(f.rect, tb, screen.0 as f32, screen.1 as f32);
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-morph"), Some(&f.output));
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(bb[1], 0, 0, bb[0]);
        layer.set_size(bb[2] as u32, bb[3] as u32);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // (it takes no clicks: they go to the menu under it)
        if let Ok(r) = Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
        // (the blur behind the old menu goes on behind the box)
        if let Some(b) = self.morph_blur.take() { b.destroy(); }
        self.morph_blur = f.blur.and_then(|_| self.blur.as_ref().filter(|_| self.bar_blur).map(|m| m.get_background_effect(layer.wl_surface(), &self.qh, ())));
        layer.commit();
        if to == 0 { if let Some(h) = &mut self.hub { h.dyn_want = false; h.dyn_from = None; } }
        let Some(p) = self.menu_panel(to) else { self.morph_old_go(f.kind, false); return };
        p.morph = 2;
        let target = p.layer.wl_surface().id();
        self.morph_serial += 1;
        let serial = self.morph_serial;
        // (as long as the control center's own pages take to change, at the animations' speed)
        let dur_ms = draw::ms(320.0) * 1000.0;
        let mut m = morph::Morph::new(layer, bb, f.rect, f.pic, f.kind, to, target, f.scale, dur_ms, serial);
        m.blur_r = f.blur;
        self.morph = Some(m);
        // (whatever happens (its screen gone, no frame ever shown): never left half way)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(1200 + dur_ms as u64)), move |_, _, app: &mut App| {
            if app.morph.as_ref().is_some_and(|m| m.serial == serial) { app.morph_end(); }
            TimeoutAction::Drop
        });
    }

    /// a frame of the journey
    fn draw_morph(&mut self) {
        let Some(m) = &self.morph else { return };
        if !m.configured { return; }
        let (to_kind, from_kind, target, was_drawn) = (m.to_kind, m.from_kind, m.target.clone(), m.drawn);
        let stop = m.stale() || m.t() >= 1.0;
        let alive = self.menu_panel(to_kind).is_some_and(|p| p.closing.is_none() && p.morph == 2 && p.layer.wl_surface().id() == target);
        let (false, true, Some(to)) = (stop, alive, self.menu_box(to_kind)) else { self.morph_end(); return };
        let Some(m) = &mut self.morph else { return };
        let s = m.layer.wl_surface().clone();
        s.frame(&self.qh, FrameCallbackData(s.clone()));
        if !m.draw(&self.shm, to) { self.morph_end(); return; }
        if std::env::var_os("MONOLITH_MORPH_DEBUG").is_some() { eprintln!("morph {from_kind}->{to_kind} t {:.2} box {:?} new {}", m.t(), m.now.map(|v| v.round() as i32), m.new.is_some()); }
        if let (Some(b), Some(r)) = (&self.morph_blur, m.blur_r) {
            if let Ok(region) = Region::new(&self.compositor) {
                let (bw, bh) = (m.now[2].round() as i32, m.now[3].round() as i32);
                let (bx, by) = ((m.now[0] - m.bbox[0] as f32).round() as i32, (m.now[1] - m.bbox[1] as f32).round() as i32);
                let r = draw::corner_now(r as f32, bw as f32, bh as f32).round() as i32;
                for (x, y, rw, rh) in hub::blur_rects(bw, bh, r) { if rw > 0 && rh > 0 { region.add(bx + x, by + y, rw, rh); } }
                b.set_blur_region(Some(region.wl_region()));
            }
        }
        m.layer.commit();
        m.drawn = true;
        // (it's over the old menu now: that one goes, nothing to see of it)
        if !was_drawn { self.morph_old_go(from_kind, true); }
    }

    /// the journey over (arrived, or given up): the new menu's own surface has it from here
    fn morph_end(&mut self) {
        let Some(m) = self.morph.take() else { return };
        self.morph_old_go(m.from_kind, true);
        if let Some(p) = self.menu_panel(m.to_kind).filter(|p| p.morph == 2) {
            p.morph = 0;
            // (whole from now on, whatever its own clock says of an opening it didn't make)
            if p.closing.is_none() { p.opened = Instant::now().checked_sub(Duration::from_secs(120)).unwrap_or_else(Instant::now); p.still = None; }
            // (drawn now, with the journey's last frame still up: no frame with neither)
            let was = std::mem::replace(&mut self.in_frame, true);
            self.menu_draw(m.to_kind);
            self.in_frame = was;
        }
        if let Some(b) = self.morph_blur.take() { b.destroy(); }
        drop(m);
    }

    /// the big windows are one at a time: opening one closes every other (they're all over the same
    /// layer, so one stayed under the next, took the keys or the clicks meant for the other)
    fn close_others(&mut self, keep: &str) {
        // (one of the menus that can turn into another: the one open now does, instead of going)
        if matches!(keep, "hub" | "launcher" | "settings" | "appimages") { self.morph_begin(keep); }
        if keep != "hub" { self.close_hub(); }
        if keep != "launcher" { self.close_launcher(); }
        if keep != "settings" { self.close_settings(); }
        if keep != "picker" { self.close_picker(); }
        if keep != "appimages" { self.close_appimages(); }
        if keep != "dockpick" { self.close_dock_pick(); }
        self.close_menu(); self.close_notes(); self.close_sys(); self.close_sound();
    }

    /// every menu open closed (a click outside them)
    fn close_menus(&mut self) {
        self.close_dock_pick(); self.close_hub(); self.close_launcher(); self.close_menu(); self.close_picker(); self.close_settings(); self.close_appimages(); self.close_notes(); self.close_sys(); self.close_sound();
    }

    /// a click on a menu's cover (the see-through surface that takes clicks outside it) at (x, y):
    /// the bar's icon under it, if there's one: the bar's surface, the click's place on it, the icon
    fn cover_to_bar(&self, cover: &wayland_client::backend::ObjectId, x: f64, y: f64) -> Option<(wayland_client::backend::ObjectId, f64, f64, desk::Hit)> {
        let panels = [self.hub.as_ref().map(|h| &h.p), self.launcher.as_ref().map(|l| &l.p), self.settings_win.as_ref().map(|w| &w.p), self.appimg_win.as_ref().map(|w| &w.p),
            self.sound.as_ref().map(|n| &n.p), self.sysdrop.as_ref().map(|n| &n.p), self.notelist.as_ref().map(|n| &n.p)];
        let out = panels.into_iter().flatten().find(|p| p.cover.wl_surface().id() == *cover).map(|p| p.output.clone())?;
        let b = self.bars.iter().find(|b| b.output == out)?;
        let spec = self.island.as_ref()?;
        if spec.hidden.contains(&b.name) || b.away_set { return None; }
        let r = spec.place(b.wall.size.0 as f32, b.wall.size.1 as f32, b.width as f32).map(|v| v as f64);
        // (along the bar, then across it: one down a side is read turned, as its own pointer is)
        let (bx, by) = if spec.side != 0 { (y - r[1], x - r[0]) } else { (x - r[0], y - r[1]) };
        if by < 0.0 || by > spec.height as f64 { return None; }
        let hit = b.hits.iter().find(|(a, z, _)| bx >= *a && bx <= *z).map(|t| t.2)?;
        Some((b.layer.wl_surface().id(), bx, by, hit))
    }

    fn menu_move_by(&mut self, d: (f64, f64)) {
        let Some((which, page, (sx, sy), (l0, t0), _, moved)) = self.moving.clone() else { return };
        let (sx, sy) = (sx + d.0, sy + d.1);
        if !moved && sx.abs() + sy.abs() < 6.0 { self.moving = Some((which, page, (sx, sy), (l0, t0), (l0, t0), false)); return; }
        let found = match which {
            0 => self.hub.as_ref().map(|h| (h.p.layer.clone(), h.p.size, h.p.output.clone())),
            1 => self.settings_win.as_ref().map(|w| (w.p.layer.clone(), w.p.size, w.p.output.clone())),
            3 => self.appimg_win.as_ref().map(|w| (w.p.layer.clone(), w.p.size, w.p.output.clone())),
            _ => self.launcher.as_ref().map(|l| (l.p.layer.clone(), l.p.size, l.p.output.clone())),
        };
        let Some((layer, size, out)) = found else { self.moving = None; return };
        let screen = self.bars.iter().find(|b| b.output == out).map(|b| b.wall.size).unwrap_or((0, 0));
        let nl = (l0 + sx.round() as i32).clamp(0, (screen.0 as i32 - size.0 as i32).max(0));
        let nt = (t0 + sy.round() as i32).clamp(0, (screen.1 as i32 - size.1 as i32).max(0));
        let _ = layer;
        self.moving = Some((which, page, (sx, sy), (l0, t0), (nl, nt), true));
        self.menu_move_send(false);
    }

    /// A menu that's being carried (Super + drag) stands as it is until it's let go: nothing on it
    /// is drawn again meanwhile. Each of its pictures takes several of a fast screen's frames to
    /// draw (a page with a visualiser asks for one every frame), and while one is drawn the menu
    /// can't be told where the pointer has gone: it followed in jerks, a few times a second.
    /// Liquid glass is drawn again as it moves on purpose (what's behind it bends where it is)
    fn carried(&mut self, which: u8) -> bool {
        if draw::look().liquid { return false; }
        let on = self.moving.as_ref().is_some_and(|m| m.0 == which && m.5);
        if on { self.carry_stale = true; }
        on
    }

    /// the held menu told where it is now, once a frame (`now`: at once, as when it's let go)
    fn menu_move_send(&mut self, now: bool) {
        let Some((which, _, _, _, at, true)) = self.moving.clone() else { return };
        if at == self.move_sent { return; }
        if !now && self.move_soon() { return; }
        let layer = match which {
            0 => self.hub.as_ref().map(|h| h.p.layer.clone()),
            1 => self.settings_win.as_ref().map(|w| w.p.layer.clone()),
            3 => self.appimg_win.as_ref().map(|w| w.p.layer.clone()),
            _ => self.launcher.as_ref().map(|l| l.p.layer.clone()),
        };
        let Some(layer) = layer else { return };
        let (nl, nt) = at;
        self.move_wait = Some(Instant::now());
        self.move_sent = at;
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("menu moved to {nl} {nt} (gap {:?}) at {:.1}", self.move_gap, prof::since_start_ms()); }
        layer.set_margin(nt, 0, 0, nl);
        // (Liquid glass: its new place goes with its new picture, in one commit; apart, the menu
        // moved first and what's behind it caught up a frame later)
        if !draw::look().liquid { layer.commit(); }
        if which == 0 { if let Some(h) = &mut self.hub { h.at = (nl, nt); } }
        self.glass_moved(which, &layer, (nl, nt));
    }

    /// one frame of `out` (its refresh rate; 240 Hz when it isn't known), less a little
    fn frame_gap(&self, out: &wl_output::WlOutput) -> Duration {
        let mhz = self.outputs.info(out).and_then(|i| i.modes.iter().find(|m| m.current).map(|m| m.refresh_rate)).filter(|r| *r > 1000).unwrap_or(240_000);
        // (a test session whose screen says another rate than it runs at)
        let mhz = std::env::var("MONOLITH_FRAME_HZ").ok().and_then(|v| v.parse::<i32>().ok()).map_or(mhz, |hz| hz * 1000);
        Duration::from_micros((1_000_000_000u64 / mhz as u64).saturating_sub(500))
    }

    /// too soon after the last move for another: true, and the timer that sends it then is set
    fn move_soon(&mut self) -> bool {
        let Some(t) = self.move_wait else { return false };
        let el = t.elapsed();
        if el >= self.move_gap { return false; }
        if !self.move_timer {
            self.move_timer = true;
            let _ = self.handle.insert_source(Timer::from_duration(self.move_gap - el), |_, _, app: &mut App| {
                app.move_timer = false;
                app.menu_move_send(false);
                app.pin_move_send(false);
                TimeoutAction::Drop
            });
        }
        true
    }

    /// a held pin told where it is now, once a frame (as a menu is)
    fn pin_move_send(&mut self, now: bool) {
        let Some(i) = self.pins.iter().position(|p| p.grab.is_some_and(|g| g.2)) else { return };
        let at = (self.pins[i].x, self.pins[i].y);
        if at == self.move_sent { return; }
        if !now && self.move_soon() { return; }
        let pw = &self.pins[i];
        pw.layer.set_margin(at.1, 0, 0, at.0);
        pw.layer.commit();
        self.move_wait = Some(Instant::now());
        self.move_sent = at;
    }

    /// a panel held to move: it follows the pointer's own movement from where it is
    fn start_move(&mut self, id: &wayland_client::backend::ObjectId) {
        let Some((which, page, _, size, screen, nudge)) = self.movable(id) else { return };
        if screen.0 == 0 { return; }
        let (top, left) = menu_place(screen, size, &page, nudge);
        self.moving = Some((which, page, (0.0, 0.0), (left, top), (left, top), false));
        self.move_sent = (left, top);
        let out = match which { 0 => self.hub.as_ref().map(|h| h.p.output.clone()), 1 => self.settings_win.as_ref().map(|w| w.p.output.clone()), 3 => self.appimg_win.as_ref().map(|w| w.p.output.clone()), _ => self.launcher.as_ref().map(|l| l.p.output.clone()) };
        if let Some(o) = out { self.move_gap = self.frame_gap(&o); }
    }

    fn menu_move(&mut self, e: &PointerEvent) -> bool {
        let id = e.surface.id();
        let (x, y) = e.position;
        match e.kind {
            PointerEventKind::Press { button: 0x110, .. } if self.mods4[0] => {
                let Some((which, page, layer, size, screen, nudge)) = self.movable(&id) else { return false };
                if screen.0 == 0 { return false; }
                // (a double click puts it back where it belongs: two presses that carry it nowhere,
                // told when the second is let go. Told at the second press, by the time since the
                // first press alone, a menu grabbed twice in a row, as when it's carried somewhere
                // in two goes, jumped back to the middle and wouldn't follow)
                let _ = (x, y, layer, which, nudge, size);
                self.move_twice = self.move_last.take().is_some_and(|(p, t)| p == page && t.elapsed() < Duration::from_millis(400));
                self.start_move(&id);
                true
            }
            PointerEventKind::Motion { .. } if self.moving.is_some() => true,
            PointerEventKind::Release { button: 0x110, .. } if self.moving.is_some() => {
                // (where it was let go: there, whatever frame it's waiting for)
                self.menu_move_send(true);
                let Some((_, page, _, _, (left, top), moved)) = self.moving.take() else { return false };
                // (what changed on it while it was carried: drawn now it's down)
                if std::mem::take(&mut self.carry_stale) { self.draw_hub(); self.draw_settings(); self.draw_launcher(); }
                let twice = std::mem::take(&mut self.move_twice);
                let Some((which, _, layer, size, screen, nudge)) = self.movable(&id) else { return true };
                if moved {
                    let screen = fit_screen(screen);
                    let (cl, ct) = ((screen.0 as i32 - size.0 as i32) / 2 + nudge.0, (screen.1 as i32 - size.1 as i32) / 2 + nudge.1);
                    settings::write(&format!("menus.moved.{page}"), serde_json::json!({ "x": left - cl, "y": top - ct }));
                } else if twice {
                    settings::unset(&format!("menus.moved.{page}"));
                    let (top, left) = menu_place(screen, size, &page, nudge);
                    layer.set_margin(top, 0, 0, left);
                    if !draw::look().liquid { layer.commit(); }
                    if which == 0 { if let Some(h) = &mut self.hub { h.at = (left, top); } }
                    self.glass_moved(which, &layer, (left, top));
                } else {
                    self.move_last = Some((page, Instant::now()));
                }
                true
            }
            _ => false,
        }
    }
}

/// Where the song is, for what the player just said (`m`), given what it said before (`was`: the
/// media as shown, the place it last told, the seconds since, and where the shell has it by now)
/// and whether the shell was already counting itself: (counting itself now, the place to show).
/// The same song, playing then and now, a second or more on, and the place it tells hasn't moved:
/// it isn't telling, the shell counts. A place that moves again is the player's again
fn media_place(own: bool, was: (&widgets::Media, f64, f64, f64), m: &widgets::Media) -> (bool, f64) {
    let (prev, said, since, ours) = was;
    let same = !m.title.is_empty() && m.title == prev.title && m.artist == prev.artist && m.url == prev.url;
    if !same { return (false, m.pos); }
    let moved = (m.pos - said).abs() > 0.3;
    let own = if moved { false } else if prev.playing && m.playing && since >= 1.0 { true } else { own };
    if !own { return (false, m.pos); }
    (true, if m.len > 0.0 { ours.min(m.len) } else { ours })
}

#[cfg(test)]
mod media_place_test {
    use super::*;
    fn m(playing: bool, title: &str, pos: f64, len: f64) -> widgets::Media { widgets::Media { playing, title: title.into(), pos, len, ..Default::default() } }
    /// a player that tells its place is believed; one that plays on without its place moving is
    /// counted for, through a pause, until the song changes
    #[test]
    fn a_player_that_tells_no_place_is_counted_for() {
        // (a proper player: 2 s on, it says 2 s more)
        assert_eq!(media_place(false, (&m(true, "a", 10.0, 200.0), 10.0, 2.0, 12.0), &m(true, "a", 12.0, 200.0)), (false, 12.0));
        // (a browser tab: playing, 2 s on, still "0")
        assert_eq!(media_place(false, (&m(true, "a", 0.0, 0.0), 0.00001, 2.0, 2.0), &m(true, "a", 0.000016, 0.0)), (true, 2.0));
        // (…paused: kept where it was; and on again from there)
        assert_eq!(media_place(true, (&m(true, "a", 2.0, 0.0), 0.000016, 2.0, 4.0), &m(false, "a", 0.000005, 0.0)), (true, 4.0));
        assert_eq!(media_place(true, (&m(false, "a", 4.0, 0.0), 0.000005, 30.0, 4.0), &m(true, "a", 0.000016, 0.0)), (true, 4.0));
        // (a proper player paused just after it was asked: its own place, not a guess)
        assert_eq!(media_place(false, (&m(true, "a", 10.0, 200.0), 10.0, 2.0, 12.0), &m(false, "a", 10.1, 200.0)), (false, 10.1));
        // (the next song: from what the player says)
        assert_eq!(media_place(true, (&m(true, "a", 50.0, 0.0), 0.0, 2.0, 52.0), &m(true, "b", 0.0, 0.0)), (false, 0.0));
        // (a counted place never passes the song's end)
        assert_eq!(media_place(true, (&m(true, "a", 199.0, 200.0), 0.0, 2.0, 201.0), &m(true, "a", 0.0, 200.0)), (true, 200.0));
    }
}

/// the bar's module a hub page belongs to, where it is on its screen (x, y, w, h): what the page
/// grows out of when menus open the Dynamic way. The control center: the power button; gaming,
/// the network: theirs on the taskbar; the calendar and the media page: the clock's and the
/// media's mini bars. None: no such module on this screen now (the bar off, or tucked away)
fn module_box(bars: &[Bar], output: &wl_output::WlOutput, tab: usize, island: Option<&island::Spec>) -> Option<[f32; 4]> {
    let b = bars.iter().find(|b| &b.output == output)?;
    let (sw, sh) = (b.wall.size.0 as f32, b.wall.size.1 as f32);
    if sw <= 0.0 { return None; }
    let wants = |h: &desk::Hit| match tab { 0..=2 => matches!(h, desk::Hit::Power), 3 => matches!(h, desk::Hit::Gaming), 4 => matches!(h, desk::Hit::Clock), 5 => matches!(h, desk::Hit::Net), 6 => matches!(h, desk::Hit::Media), _ => false };
    if !b.hidden && !b.tucked && b.configured {
        if let Some((a, z, _)) = b.hits.iter().find(|(_, _, h)| wants(h)) {
            let spec = island?;
            let r = spec.place(sw, sh, b.width as f32);
            let long = ((*z - *a) as f32).max(8.0);
            return Some(if spec.side != 0 { [r[0] + 3.0, r[1] + *a as f32, r[2] - 6.0, long] } else { [r[0] + *a as f32, r[1] + 3.0, long, r[3] - 6.0] });
        }
    }
    for m in &b.minis {
        if !m.shown || m.tucked || !m.configured || !m.hits.iter().any(|(_, _, h)| wants(h)) { continue; }
        return Some([m.at.0 as f32, m.at.1 as f32, m.size.0 as f32, m.size.1 as f32]);
    }
    None
}

/// a picture laid over the canvas (both premultiplied, 4 bytes a pixel) at `ox`,`oy`, only its
/// first `cw`×`ch`, at `k`/256: its empty pixels skipped, its solid ones copied when whole
#[allow(clippy::too_many_arguments)]
fn snap_over(dst: &mut [u8], w: i32, h: i32, src: &tiny_skia::Pixmap, ox: i32, oy: i32, cw: i32, ch: i32, k: u32) {
    let sw = src.width() as i32;
    let sd = src.data();
    let (x0, x1) = (ox.max(0), (ox + cw).min(w));
    if x1 <= x0 { return; }
    for y in oy.max(0)..(oy + ch).min(h) {
        let sy = y - oy;
        let srow = &sd[(sy * sw + (x0 - ox)) as usize * 4..(sy * sw + (x1 - ox)) as usize * 4];
        let drow = &mut dst[(y * w + x0) as usize * 4..(y * w + x1) as usize * 4];
        for (d, s) in drow.chunks_exact_mut(4).zip(srow.chunks_exact(4)) {
            let sa = s[3] as u32;
            if sa == 0 { continue; }
            if sa == 255 && k >= 256 { d.copy_from_slice(s); continue; }
            let a = sa * k >> 8;
            for c in 0..4 { d[c] = ((s[c] as u32 * k >> 8) + (d[c] as u32 * (255 - a) / 255)).min(255) as u8; }
        }
    }
}
