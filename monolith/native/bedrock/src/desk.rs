//! Monolith's Desktop mode on Bedrock: windows as on a classic desktop (KDE Plasma's way). While
//! it's on (Monolith's Settings → Desktop → Desktop mode; Bedrock reads it from Monolith's
//! settings file each second):
//! - every window floats and stacks, at its own size: the size it picks itself (or the one it had
//!   when it was last resized here, or Monolith's per-app size), in the middle of the screen,
//!   a new one a step down and right of one already there
//! - Bedrock's title bars on the windows that let it decorate them (GTK apps draw their own), in
//!   Monolith's colours and font: drag to move, double-click to maximise, middle-click to send it
//!   back, minimise, maximise and close buttons; the windows' edges resize them
//! - maximised fills the screen up to the bar and dock, no gaps, square corners
//! The keys stay as they are. Off again: the windows go back into the mode's layout as they were.

use std::collections::HashMap;
use std::time::Instant;

use smithay::{
    desktop::space::SpaceElement,
    input::{pointer::Focus, Seat},
    utils::{Logical, Point, Rectangle, Serial, Size},
};

use crate::{
    layout::Mode,
    shell::{PointerMoveSurfaceGrab, WindowElement},
    state::{AnvilState, Backend},
    wm::{areas, win_id},
};

/// Desktop mode's state, kept in the Wm
#[derive(Default, Debug)]
pub struct Desk {
    pub on: bool,
    pub titlebars: bool,
    /// the mode before it came on (Desktop mode lays out as Tiling with every window floating)
    pub was_mode: Option<Mode>,
    pub polled: Option<Instant>,
    /// sizes windows were left at by hand here, by app (their own part, without the title bar)
    pub sizes: HashMap<String, (i32, i32)>,
    pub sizes_loaded: bool,
    /// Monolith's own per-app sizes (its settings' desktop.sizes)
    pub monolith_sizes: HashMap<String, (i32, i32)>,
    /// the pointer's cursor was set here (a window's edge): put back when it leaves
    pub edge_cursor: bool,
    /// how quick a title bar's two clicks have to be to maximise (desktop.doubleClickMs)
    pub double_ms: u64,
    /// windows dragged to a screen's edge take its half, quarter, or the whole of it (desktop.snap)
    pub snap: bool,
    /// the place a window being dragged would snap to, were it let go now (its screen's name, and
    /// the place in the screen's coordinates)
    pub snap_to: Option<(u64, Snap, String, Rectangle<i32, Logical>)>,
}

/// where a window dragged to a screen's edge goes
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Snap {
    Max,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn sizes_file() -> std::path::PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state")))
        .unwrap_or_default();
    state.join("bedrock/desktop-sizes.json")
}

fn settings() -> serde_json::Value {
    let conf = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_default();
    std::fs::read_to_string(conf.join("monolith/next.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// how far outside a window's box its edge still takes the pointer (logical px)
const EDGE: f64 = 8.0;

/// the title bar's height on this window now (0: none)
pub fn bar_h(w: &WindowElement) -> i32 {
    if w.decoration_state().is_ssd {
        crate::titlebar::HEIGHT
    } else {
        0
    }
}

/// whether Bedrock may draw a title bar on this window: a Wayland one that took Bedrock's
/// decorations (it has a decoration object), an X11 one that didn't ask to go without
pub fn wants_bar(w: &WindowElement) -> bool {
    if let Some(t) = w.0.toplevel() {
        // (one drawing its own title bar gets none of Bedrock's over it)
        return smithay::wayland::compositor::with_states(t.wl_surface(), |st| st.data_map.get::<crate::state::TakesDecoration>().is_some()) && !crate::state::asks_own_bar(t);
    }
    #[cfg(feature = "xwayland")]
    if let Some(x) = w.0.x11_surface() {
        return !x.is_override_redirect() && !x.is_decorated() && !x.is_popup() && !x.is_transient_for().is_some();
    }
    false
}

/// the snap preview being shown: the dragged window, its screen, the place (global logical), and
/// its picture once drawn (for that size and scale)
struct Preview {
    id: u64,
    output: String,
    rect: Rectangle<i32, Logical>,
    buf: Option<(Size<i32, Logical>, u64, smithay::backend::renderer::element::memory::MemoryRenderBuffer)>,
}

thread_local! {
    static PREVIEW: std::cell::RefCell<Option<Preview>> = const { std::cell::RefCell::new(None) };
}

fn preview_set(p: Option<(u64, String, Rectangle<i32, Logical>)>) {
    PREVIEW.with(|g| {
        let mut g = g.borrow_mut();
        *g = p.map(|(id, output, rect)| Preview { id, output, rect, buf: g.take().and_then(|old| old.buf) });
    });
}

/// the snap preview on this screen, if one is shown there: the dragged window's id, the place
/// (global logical) and its picture
pub fn preview_for(output: &str, scale: f64) -> Option<(u64, Rectangle<i32, Logical>, smithay::backend::renderer::element::memory::MemoryRenderBuffer)> {
    use smithay::backend::allocator::Fourcc;
    PREVIEW.with(|g| {
        let mut g = g.borrow_mut();
        let p = g.as_mut()?;
        if p.output != output {
            return None;
        }
        let key = (p.rect.size, scale.to_bits());
        if p.buf.as_ref().map(|b| (b.0, b.1)) != Some(key) {
            let (bytes, w, h) = crate::titlebar::draw_snap((p.rect.size.w, p.rect.size.h), scale);
            let buf = smithay::backend::renderer::element::memory::MemoryRenderBuffer::from_slice(
                &bytes,
                Fourcc::Abgr8888,
                (w, h),
                1,
                smithay::utils::Transform::Normal,
                None,
            );
            p.buf = Some((p.rect.size, scale.to_bits(), buf));
        }
        Some((p.id, p.rect, p.buf.as_ref()?.2.clone()))
    })
}

/// a new window while Desktop mode is on: floating, its place waiting for its own size
pub fn desk_new(win: &mut crate::layout::Win) {
    win.desk_was = Some((win.floating, None));
    win.floating = true;
    win.desk_wait = true;
}

impl<B: Backend> AnvilState<B> {
    /// about once a second: Desktop mode on or off as Monolith's settings say, and its look
    pub fn desk_poll(&mut self) {
        if self.wm.desk.polled.is_some_and(|t| t.elapsed().as_millis() < 1000) {
            return;
        }
        self.wm.desk.polled = Some(Instant::now());
        let v = settings();
        let on = std::env::var("BEDROCK_DESKTOP").map(|x| x == "1").unwrap_or_else(|_| {
            v["desktop"]["enabled"].as_bool() == Some(true) && v["experimental"]["enabled"].as_bool() != Some(false) && v["desktop"]["floating"].as_bool() != Some(false)
        });
        let bars = on && v["desktop"]["titlebars"].as_bool() != Some(false);
        self.wm.desk.double_ms = v["desktop"]["doubleClickMs"].as_u64().unwrap_or(300).clamp(100, 700);
        self.wm.desk.snap = v["desktop"]["snap"].as_bool() != Some(false);
        if on {
            crate::titlebar::refresh(&v);
            self.wm.desk.monolith_sizes = v["desktop"]["sizes"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, s)| Some((k.clone(), (s[0].as_i64()? as i32, s[1].as_i64()? as i32))))
                        .collect()
                })
                .unwrap_or_default();
        }
        if on != self.wm.desk.on || bars != self.wm.desk.titlebars {
            self.set_desktop(on, bars);
        }
    }

    pub fn set_desktop(&mut self, on: bool, bars: bool) {
        let was = self.wm.desk.on;
        // (in or out of Desktop mode: the windows that draw their own title bars told which they have now)
        if on != was {
            for w in self.wm.windows.values() {
                if let Some(t) = w.0.toplevel() { if crate::state::asks_own_bar(t) { crate::state::decoration_answer(t, on); } }
            }
        }
        self.wm.desk.titlebars = bars;
        if on && !self.wm.desk.sizes_loaded {
            self.wm.desk.sizes_loaded = true;
            let v: serde_json::Value = std::fs::read_to_string(sizes_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            if let Some(m) = v.as_object() {
                for (k, s) in m {
                    if let (Some(w), Some(h)) = (s[0].as_i64(), s[1].as_i64()) {
                        self.wm.desk.sizes.insert(k.clone(), (w as i32, h as i32));
                    }
                }
            }
        }
        if on != was {
            tracing::info!("desktop mode {}", if on { "on" } else { "off" });
            self.wm.desk.on = on;
            if on {
                self.wm.desk.was_mode = Some(self.wm.mode);
                self.wm.mode = Mode::Hypr;
            } else if let Some(m) = self.wm.desk.was_mode.take() {
                self.wm.mode = m;
            }
            for sc in &mut self.wm.screens {
                for ws in &mut sc.wss {
                    for w in &mut ws.wins {
                        if on {
                            if w.desk_was.is_none() {
                                w.desk_was = Some((w.floating, w.float_rect));
                            }
                            w.floating = true;
                            w.float_rect = w.desk_rect.take();
                            // (one that has its size already: placed at it now; the rest when they say)
                            w.desk_wait = w.float_rect.is_none();
                        } else {
                            w.desk_rect = w.float_rect.filter(|_| w.floating);
                            if let Some((f, r)) = w.desk_was.take() {
                                w.floating = f;
                                w.float_rect = r;
                            }
                            w.desk_wait = false;
                            w.maxed = None;
                        }
                    }
                }
            }
            // (windows already open: placed now at the size they have, as if they'd just opened)
            if on {
                let ids: Vec<u64> = self.wm.windows.keys().copied().collect();
                for id in ids {
                    if let Some(w) = self.wm.windows.get(&id).cloned() {
                        let size = SpaceElement::geometry(&w.0).size;
                        if !size.is_empty() && self.wm.win(id).is_some_and(|x| x.desk_wait) {
                            self.desk_first_size(&w, size, false);
                        }
                    }
                }
            }
        }
        self.relayout();
    }

    /// a window's commit while Desktop mode is on: a new one placed once its size is known
    pub fn desk_size_seen(&mut self, w: &WindowElement) {
        let id = win_id(w);
        if !self.wm.win(id).is_some_and(|x| x.desk_wait && x.floating && !x.fullscreen) {
            return;
        }
        // (its size as of this commit: Smithay's window learns it only after this hook, and a
        // window that draws once and then waits (pavucontrol) would never be placed)
        w.0.on_commit();
        let size = SpaceElement::geometry(&w.0).size;
        if size.is_empty() {
            return;
        }
        self.desk_first_size(w, size, true);
        self.relayout();
    }

    /// the place a window gets on the desktop: its size (`own`: its own part, no title bar) as it
    /// asked, or as it was left here last, or Monolith's for the app; in the middle of the screen,
    /// clear of another's corner
    fn desk_first_size(&mut self, w: &WindowElement, own: Size<i32, Logical>, fresh: bool) {
        let id = win_id(w);
        let Some((s, k, _)) = self.wm.find(id) else { return };
        let name = self.wm.screens[s].name.clone();
        let Some(o) = self.space.outputs().find(|o| o.name() == name).cloned() else { return };
        let Some((area, _)) = areas(&self.space, &o) else { return };
        let app = crate::wm::window_names(w).1;
        let bar = if self.wm.desk.titlebars && wants_bar(w) { crate::titlebar::HEIGHT } else { 0 };
        let mut size = own;
        // (a new one: the size it was left at here, else Monolith's for it)
        if fresh && !crate::wm::is_dialog_pub(w) {
            if let Some((sw, sh)) = self.wm.desk.sizes.get(&app).or_else(|| self.wm.desk.monolith_sizes.get(&app)).copied() {
                size = Size::from((sw, sh));
            }
        }
        // (never bigger than the screen's free part; one that wants all of it (most apps that
        // remember being maximised) gets most of it, as a window should open)
        let room: Size<i32, Logical> = Size::from((area.size.w - 2 * self.wm.look.gap_out.max(8), area.size.h - bar - 2 * self.wm.look.gap_out.max(8)));
        if size.w >= room.w && size.h >= room.h {
            size = Size::from((room.w * 7 / 10, room.h * 3 / 4));
        }
        size = Size::from((size.w.clamp(1, room.w.max(1)), size.h.clamp(1, room.h.max(1))));
        let whole = Size::from((size.w, size.h + bar));
        tracing::info!("desktop: {app} at {}x{} (it asked {}x{}, room {}x{})", size.w, size.h, own.w, own.h, room.w, room.h);
        let ws = &mut self.wm.screens[s].wss[k];
        let mut at = Point::<i32, Logical>::from(((area.size.w - whole.w) / 2, (area.size.h - whole.h) / 2));
        // (a step down and right of any other window's corner there, as long as it fits)
        for _ in 0..12 {
            let taken = ws.wins.iter().any(|x| x.id != id && !x.minimized && x.floating && x.float_rect.is_some_and(|r| (r.loc.x - at.x).abs() < 24 && (r.loc.y - at.y).abs() < 24));
            if !taken {
                break;
            }
            let next = at + Point::from((32, 32));
            if next.x + whole.w > area.size.w || next.y + whole.h > area.size.h {
                break;
            }
            at = next;
        }
        if let Some(x) = ws.get_mut(id) {
            x.float_rect = Some(Rectangle::new(at, whole));
            x.desk_wait = false;
            x.natural = whole;
        }
        // (straight there: not gliding in from where it was mapped before it had a size)
        self.wm.anims.remove(&id);
        self.space.map_element(w.clone(), area.loc + at, false);
    }

    /// a window resized by hand on the desktop: the size kept for its app's next window
    pub fn desk_resized(&mut self, w: &WindowElement, whole: Size<i32, Logical>) {
        if !self.wm.desk.on {
            return;
        }
        let app = crate::wm::window_names(w).1;
        if app.is_empty() || crate::wm::is_dialog_pub(w) {
            return;
        }
        let own = (whole.w, whole.h - bar_h(w));
        self.wm.desk.sizes.insert(app, own);
        let m: serde_json::Map<String, serde_json::Value> = self.wm.desk.sizes.iter().map(|(k, v)| (k.clone(), serde_json::json!([v.0, v.1]))).collect();
        let f = sizes_file();
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::Value::Object(m).to_string()).is_ok() {
            let _ = std::fs::rename(tmp, f);
        }
    }

    /// maximised, or back (the title bar's button, a double click on it)
    pub fn wm_toggle_max(&mut self, id: u64) {
        if !self.wm.windows.contains_key(&id) {
            return;
        }
        self.wm_focus(Some(id));
        let _ = self.wm_action("maximize");
    }

    /// an app's own maximise or restore button (GTK's title bars) on the desktop. true: done here
    pub fn desk_max_request(&mut self, surface: &smithay::wayland::shell::xdg::ToplevelSurface, max: bool) -> bool {
        if !self.wm.desk.on {
            return false;
        }
        let Some(id) = self.wm.windows.iter().find(|(_, w)| w.0.toplevel() == Some(surface)).map(|(i, _)| *i) else { return false };
        let is = self.wm.win(id).is_some_and(|x| x.maxed.is_some());
        if is != max {
            self.wm_toggle_max(id);
        } else if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
        true
    }

    /// sent behind the others (a middle click on its title bar)
    pub fn wm_lower(&mut self, id: u64) {
        self.wm.stack.retain(|x| *x != id);
        self.wm.stack.insert(0, id);
        let next = self.wm.stack.iter().rev().copied().find(|x| *x != id && self.wm.win(*x).is_some_and(|w| !w.minimized));
        self.relayout();
        if next.is_some() {
            self.wm_focus(next);
        }
    }

    /// its title bar held: the window follows the pointer. A maximised one comes back to its
    /// size first, under the pointer where it was held (`at`: on the bar, from its corner)
    /// where a window let go at `p` would snap to (Plasma's way): a screen's top edge maximises,
    /// its left or right edge takes that half, a corner a quarter. Only edges with no other screen
    /// past them; the place is in the screen's room (the taskbar's kept out)
    fn snap_zone(&self, p: Point<f64, Logical>) -> Option<(Snap, String, Rectangle<i32, Logical>)> {
        // (the screen under the pointer; past every screen's edge, the nearest one, the pointer
        // taken as on its edge)
        let o = self.space.output_under(p).next().cloned().or_else(|| {
            self.space.outputs().min_by_key(|o| {
                let g = self.space.output_geometry(o).unwrap_or_default();
                let dx = (g.loc.x as f64 - p.x).max(p.x - (g.loc.x + g.size.w) as f64).max(0.0);
                let dy = (g.loc.y as f64 - p.y).max(p.y - (g.loc.y + g.size.h) as f64).max(0.0);
                (dx * dx + dy * dy) as i64
            }).cloned()
        })?;
        let og = self.space.output_geometry(&o)?;
        let p = Point::<f64, Logical>::from((
            p.x.clamp(og.loc.x as f64, (og.loc.x + og.size.w) as f64 - 1.0),
            p.y.clamp(og.loc.y as f64, (og.loc.y + og.size.h) as f64 - 1.0),
        ));
        let (area, _) = areas(&self.space, &o)?;
        const E: f64 = 4.0;
        let corner = (og.size.w.min(og.size.h) as f64 / 6.0).clamp(40.0, 160.0);
        let free = |x: f64, y: f64| self.space.output_under(Point::from((x, y))).next().is_none();
        let (l, t) = (og.loc.x as f64, og.loc.y as f64);
        let (r, b) = (l + og.size.w as f64, t + og.size.h as f64);
        let at_l = p.x <= l + E && free(l - 2.0, p.y);
        let at_r = p.x >= r - 1.0 - E && free(r + 1.0, p.y);
        let at_t = p.y <= t + E && free(p.x, t - 2.0);
        let at_b = p.y >= b - 1.0 - E && free(p.x, b + 1.0);
        let (near_l, near_r, near_t, near_b) = (p.x < l + corner, p.x > r - corner, p.y < t + corner, p.y > b - corner);
        let z = if (at_l && near_t) || (at_t && near_l) {
            Snap::TopLeft
        } else if (at_r && near_t) || (at_t && near_r) {
            Snap::TopRight
        } else if (at_l && near_b) || (at_b && near_l) {
            Snap::BottomLeft
        } else if (at_r && near_b) || (at_b && near_r) {
            Snap::BottomRight
        } else if at_t {
            Snap::Max
        } else if at_l {
            Snap::Left
        } else if at_r {
            Snap::Right
        } else {
            return None;
        };
        let (ax, ay, aw, ah) = (area.loc.x, area.loc.y, area.size.w, area.size.h);
        let (hw, hh) = (aw / 2, ah / 2);
        let (x, y, w, h) = match z {
            Snap::Max => (ax, ay, aw, ah),
            Snap::Left => (ax, ay, hw, ah),
            Snap::Right => (ax + hw, ay, aw - hw, ah),
            Snap::TopLeft => (ax, ay, hw, hh),
            Snap::TopRight => (ax + hw, ay, aw - hw, hh),
            Snap::BottomLeft => (ax, ay + hh, hw, ah - hh),
            Snap::BottomRight => (ax + hw, ay + hh, aw - hw, ah - hh),
        };
        Some((z, o.name(), Rectangle::new((x, y).into(), (w, h).into())))
    }

    /// a window being dragged: the place it'd snap to, shown, as the pointer reaches an edge
    pub fn desk_drag_snap(&mut self, w: &WindowElement, p: Point<f64, Logical>) {
        let id = win_id(w);
        let can = self.wm.desk.on && self.wm.desk.snap && self.wm.win(id).is_some_and(|x| x.floating && !x.fullscreen);
        let want = if can { self.snap_zone(p).map(|(z, n, r)| (id, z, n, r)) } else { None };
        if want != self.wm.desk.snap_to {
            preview_set(want.as_ref().map(|(id, _, n, r)| (*id, n.clone(), *r)));
            self.wm.desk.snap_to = want;
        }
    }

    /// the drag over: let go where a place was shown, the window takes it
    pub fn desk_drag_end(&mut self, w: &WindowElement) {
        preview_set(None);
        let Some((id, z, name, rect)) = self.wm.desk.snap_to.take() else { return };
        if id != win_id(w) || !self.wm.desk.on || !smithay::utils::IsAlive::alive(w) {
            return;
        }
        let Some(o) = self.space.outputs().find(|o| o.name() == name).cloned() else { return };
        let Some((area, _)) = areas(&self.space, &o) else { return };
        if z == Snap::Max {
            if self.wm.win(id).is_some_and(|x| x.maxed.is_none()) {
                self.wm_toggle_max(id);
            }
            return;
        }
        let now = SpaceElement::geometry(w).size;
        if let Some(x) = self.wm.win_mut(id) {
            // (the size it had before the first snap: a window moved from one half to the other
            // keeps the one from before)
            if x.desk_snapped.is_none() {
                x.desk_snapped = Some(x.float_rect.map(|r| r.size).unwrap_or(now));
            }
            x.maxed = None;
            x.float_rect = Some(Rectangle::new(rect.loc - area.loc, rect.size));
            x.want_size = true;
        }
        self.wm.anims.remove(&id);
        self.relayout();
    }

    pub fn wm_title_drag(&mut self, w: &WindowElement, seat: &Seat<Self>, serial: Serial, at: Point<f64, Logical>) {
        let Some(pointer) = seat.get_pointer() else { return };
        // (let go already: nothing to drag)
        if !pointer.has_grab(serial) {
            return;
        }
        let Some(start_data) = pointer.grab_start_data() else { return };
        let id = win_id(w);
        // (maximised or snapped: back to its size from before, under the pointer as far across as
        // it was held; snapped and then maximised: the size from before the snap)
        let maxed = self.wm.win(id).and_then(|x| x.desk_snapped.or(x.maxed));
        if let Some(was) = maxed {
            let p = pointer.current_location();
            let width = SpaceElement::geometry(w).size.w.max(1) as f64;
            let frac = (at.x / width).clamp(0.0, 1.0);
            let area = self.wm.find(id).and_then(|(s, _, _)| {
                let n = self.wm.screens[s].name.clone();
                self.space.outputs().find(|o| o.name() == n).cloned()
            });
            let area = area.and_then(|o| areas(&self.space, &o)).map(|a| a.0);
            if let (Some(x), Some(area)) = (self.wm.win_mut(id), area) {
                x.maxed = None;
                x.desk_snapped = None;
                let loc = Point::from(((p.x - frac * was.w as f64) as i32 - area.loc.x, (p.y - at.y) as i32 - area.loc.y));
                x.float_rect = Some(Rectangle::new(loc, was));
                x.want_size = true;
                self.wm.anims.remove(&id);
                self.relayout();
                self.space.map_element(w.clone(), area.loc + loc, false);
            }
        }
        if !self.wm_can_move(w) {
            return;
        }
        let initial_window_location = self.space.element_location(w).unwrap_or_default();
        let grab = PointerMoveSurfaceGrab { start_data, window: w.clone(), initial_window_location };
        pointer.set_grab(self, grab, serial, Focus::Clear);
    }

    /// the floating window whose edge is at this point, not over another window, and which
    /// edges (none: not near one)
    fn desk_edge_at(&self, p: Point<f64, Logical>) -> Option<(WindowElement, crate::shell::ResizeEdge)> {
        use crate::shell::ResizeEdge;
        if !self.wm.desk.on {
            return None;
        }
        let under = self.window_under(p).map(|(w, _)| win_id(&w));
        // (front to back, as they're stacked)
        for id in self.wm.stack.iter().rev() {
            let Some(w) = self.wm.windows.get(id) else { continue };
            let Some(x) = self.wm.win(*id) else { continue };
            if x.minimized || x.fullscreen || x.maxed.is_some() || !x.floating {
                continue;
            }
            let Some(loc) = self.space.element_location(w) else { continue };
            let geo = SpaceElement::geometry(w);
            let r = Rectangle::<f64, Logical>::new(loc.to_f64(), geo.size.to_f64());
            let (l, t, rr, b) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
            let near = p.x >= l - EDGE && p.x <= rr + EDGE && p.y >= t - EDGE && p.y <= b + EDGE;
            if !near {
                continue;
            }
            let inside = p.x >= l && p.x < rr && p.y >= t && p.y < b;
            if inside {
                // (on this window itself: its own, no edge (a window in front won already))
                return None;
            }
            // (another window in front covers this point: that one's)
            if under.is_some_and(|u| u != *id) {
                return None;
            }
            let mut e = ResizeEdge::empty();
            let corner: f64 = 16.0;
            if p.x < l + corner.min(r.size.w / 3.0) && (p.x < l || p.y < t || p.y > b) && (p.x < l || p.y < t + corner || p.y > b - corner) {
                e |= ResizeEdge::LEFT;
            }
            if p.x > rr - corner.min(r.size.w / 3.0) && (p.x > rr || p.y < t || p.y > b) && (p.x > rr || p.y < t + corner || p.y > b - corner) {
                e |= ResizeEdge::RIGHT;
            }
            if p.y < t + corner.min(r.size.h / 3.0) && (p.y < t || p.x < l || p.x > rr) && (p.y < t || p.x < l + corner || p.x > rr - corner) {
                e |= ResizeEdge::TOP;
            }
            if p.y > b - corner.min(r.size.h / 3.0) && (p.y > b || p.x < l || p.x > rr) && (p.y > b || p.x < l + corner || p.x > rr - corner) {
                e |= ResizeEdge::BOTTOM;
            }
            if e.is_empty() {
                return None;
            }
            return Some((w.clone(), e));
        }
        None
    }

    /// the pointer over a window's edge: the resize arrows (and back to the plain one off it)
    pub fn desk_hover(&mut self) {
        if !self.wm.desk.on && !self.wm.desk.edge_cursor {
            return;
        }
        use smithay::input::pointer::{CursorIcon, CursorImageStatus};
        use crate::shell::ResizeEdge;
        let p = self.pointer.current_location();
        let edge = if self.pointer.is_grabbed() || self.shell_layer_under_pub(p) { None } else { self.desk_edge_at(p) };
        match edge {
            Some((_, e)) => {
                let icon = match e {
                    x if x == ResizeEdge::TOP_LEFT => CursorIcon::NwResize,
                    x if x == ResizeEdge::TOP_RIGHT => CursorIcon::NeResize,
                    x if x == ResizeEdge::BOTTOM_LEFT => CursorIcon::SwResize,
                    x if x == ResizeEdge::BOTTOM_RIGHT => CursorIcon::SeResize,
                    x if x == ResizeEdge::LEFT => CursorIcon::WResize,
                    x if x == ResizeEdge::RIGHT => CursorIcon::EResize,
                    x if x == ResizeEdge::TOP => CursorIcon::NResize,
                    _ => CursorIcon::SResize,
                };
                self.cursor_status = CursorImageStatus::Named(icon);
                self.wm.desk.edge_cursor = true;
            }
            None if self.wm.desk.edge_cursor => {
                self.wm.desk.edge_cursor = false;
                if !self.pointer.is_grabbed() {
                    self.cursor_status = CursorImageStatus::default_named();
                }
            }
            None => {}
        }
    }

    /// a press on a window's edge: it's resized from there. true: taken
    pub fn desk_edge_press(&mut self, button: u32, serial: Serial) -> bool {
        const LEFT: u32 = 0x110;
        if button != LEFT || self.pointer.is_grabbed() {
            return false;
        }
        let p = self.pointer.current_location();
        if self.shell_layer_under_pub(p) {
            return false;
        }
        let Some((w, edges)) = self.desk_edge_at(p) else { return false };
        self.wm_focus(Some(win_id(&w)));
        self.start_resize(w, edges, button, serial, p)
    }
}
