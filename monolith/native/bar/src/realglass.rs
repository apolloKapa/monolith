//! Glass that shows what's really behind it (Bedrock only: protocols/monolith-glass-v1.xml). On
//! other desktops Liquid glass bends a copy of the wallpaper the shell keeps, so a menu over a
//! window showed the wallpaper as if the window weren't there. Bedrock draws the screen under its
//! panels into a picture of its own, and here the shell tells it where its panes are: they're
//! painted see-through (finish.rs, `real`), and Bedrock frosts and bends what's behind them, the
//! windows and the widgets too, as they move.
#![allow(dead_code, non_camel_case_types, unused_unsafe, unused_variables, non_upper_case_globals, non_snake_case, unused_imports, missing_docs, clippy::all)]

pub mod client {
    use wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/monolith-glass-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/monolith-glass-v1.xml");
}

use self::client::{monolith_glass_manager_v1::MonolithGlassManagerV1, monolith_glass_surface_v1::MonolithGlassSurfaceV1};
use std::cell::RefCell;
use wayland_client::{protocol::wl_surface::WlSurface, Proxy, QueueHandle};

/// a pane as Bedrock is told of it: in its surface's own coordinates (logical px)
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pane {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    /// how much it is glass (a card coming in under the pointer)
    pub k: f32,
    /// the rows it shows in (both 0: all of it): a card half scrolled out of its list
    pub rows: (f32, f32),
    /// only frosted, its edge not bent
    pub flat: bool,
    /// its continuous corner (draw::smooth_corner): reach and power, 0 for a plain round one
    pub corner: (f32, f32),
    /// the curves joining it to the screen's edge: size, the row they start at, hanging from it
    pub ears: (f32, f32, bool),
    /// one of its corners cut out round, as wide and tall as it is (the curve where two sides of the
    /// Frame meet): 1 top left, 2 top right, 3 bottom left, 4 bottom right. Bedrock from 8.2.8 on
    pub cut: u8,
}

impl Pane {
    fn floats(&self) -> [f32; 16] {
        [self.x, self.y, self.w, self.h, self.r, self.k, self.rows.0, self.rows.1, if self.flat { 1.0 } else { 0.0 }, self.corner.0, self.corner.1, self.ears.0, self.ears.1, if self.ears.2 { 1.0 } else { 0.0 }, 0.0, self.cut as f32]
    }
}

/// how a menu's picture is shown this frame: shown `z` times its drawn size, then grown `sx` by
/// `sy` about (`cx`, `cy`) and moved (`dx`, `dy`), as solid as `k` (draw::still_apply's way)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shown { pub z: f32, pub sx: f32, pub sy: f32, pub dx: f32, pub dy: f32, pub cx: f32, pub cy: f32, pub k: f32 }
impl Default for Shown {
    fn default() -> Self { Shown { z: 1.0, sx: 1.0, sy: 1.0, dx: 0.0, dy: 0.0, cx: 0.0, cy: 0.0, k: 1.0 } }
}

impl Shown {
    /// a pane as it's shown
    pub fn of(&self, p: &Pane) -> Pane {
        let z = self.z;
        let (x, y, w, h) = (p.x * z, p.y * z, p.w * z, p.h * z);
        let at = |v: f32, c: f32, s: f32, d: f32| c + (v - c) * s + d;
        let m = self.sx.min(self.sy) * z;
        let rows = if p.rows.1 > p.rows.0 { (at(p.rows.0 * z, self.cy, self.sy, self.dy), at(p.rows.1 * z, self.cy, self.sy, self.dy)) } else { (0.0, 0.0) };
        Pane {
            x: at(x, self.cx, self.sx, self.dx), y: at(y, self.cy, self.sy, self.dy), w: w * self.sx, h: h * self.sy,
            r: p.r * m, k: p.k * self.k.clamp(0.0, 1.0), rows, flat: p.flat, corner: (p.corner.0 * m, p.corner.1),
            ears: (p.ears.0 * m, at(p.ears.1 * z, self.cy, self.sy, self.dy), p.ears.2), cut: p.cut,
        }
    }
}

struct Surf {
    surface: WlSurface,
    obj: MonolithGlassSurfaceV1,
    /// its panes as last painted, the menu whole and at rest
    rest: Vec<Pane>,
    /// ones that stay where they are, however its picture is shown (the curves at the foot of what
    /// comes out of the Frame)
    more: Vec<Pane>,
    /// none of it seen for now: the menu's surface is clear while another turns into it (morph.rs)
    held: bool,
    shown: Shown,
    sent: Vec<f32>,
    look: [f32; 8],
    /// a blur of its own, whatever the style (soft)
    own: Option<[f32; 8]>,
}

struct State {
    manager: MonolithGlassManagerV1,
    qh: QueueHandle<crate::App>,
    surfs: Vec<Surf>,
    /// how a surface is shown, said before it had any glass (a menu's first frame): what it starts with
    early: Option<(WlSurface, Shown)>,
}

thread_local! { static ST: RefCell<Option<State>> = const { RefCell::new(None) }; }

/// Bedrock offers it: from now on glass shows what's really behind it
pub fn start(manager: MonolithGlassManagerV1, qh: QueueHandle<crate::App>) {
    ST.with(|s| *s.borrow_mut() = Some(State { manager, qh, surfs: Vec::new(), early: None }));
    crate::finish::real_set(true);
}

fn bytes(v: &[f32]) -> Vec<u8> { v.iter().flat_map(|f| f.to_ne_bytes()).collect() }

/// how many panes one message holds (Wayland's 4096 bytes, less its head): one more and the
/// compositor ends the connection, the whole shell with it (the logos to pick from are ninety)
const HOLDS: usize = 63;

/// a pane with none of it in the rows it shows in (scrolled away): not worth a word
fn away(q: &Pane) -> bool { q.rows.1 > q.rows.0 && (q.y + q.h <= q.rows.0 || q.y >= q.rows.1) }

/// at most `most` of them, in their order: the smallest go without
fn fit(mut v: Vec<[f32; 16]>, most: usize) -> Vec<[f32; 16]> {
    if v.len() <= most { return v; }
    let mut by: Vec<usize> = (0..v.len()).collect();
    by.sort_by(|a, b| (v[*b][2] * v[*b][3]).total_cmp(&(v[*a][2] * v[*a][3])));
    by.truncate(most);
    by.sort_unstable();
    let mut k = 0;
    v.retain(|_| { k += 1; by.binary_search(&(k - 1)).is_ok() });
    v
}

fn send(s: &mut Surf, look: [f32; 8]) {
    let look = s.own.unwrap_or(look);
    let all: Vec<[f32; 16]> = s.rest.iter().map(|p| s.shown.of(p)).chain(s.more.iter().copied()).filter(|_| !s.held).filter(|q| q.cut == 0 || s.obj.version() >= 4).filter(|q| q.k > 0.003 && q.w >= 2.0 && q.h >= 2.0 && !away(q)).map(|q| q.floats()).collect();
    // (a Bedrock from before `add_panes`, still running after an update: what one message holds)
    let more = s.obj.version() >= 2;
    let v: Vec<f32> = fit(all, if more { 256 } else { HOLDS }).concat();
    if !v.is_empty() && look != s.look { s.obj.set_look(bytes(&look)); s.look = look; }
    if v != s.sent {
        s.obj.set_panes(bytes(&v[..v.len().min(HOLDS * 16)]));
        for c in v.chunks(HOLDS * 16).skip(1) { s.obj.add_panes(bytes(c)); }
        s.sent = v;
    }
}

fn with_surf(surface: &WlSurface, make: bool, f: impl FnOnce(&mut Surf)) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(st) = st.as_mut() else { return };
        let i = match st.surfs.iter().position(|s| &s.surface == surface) {
            Some(i) => i,
            None if make && surface.is_alive() => {
                let obj = st.manager.get_glass(surface, &st.qh, ());
                // (a menu's first frame says how much of it is there before its glass is laid. That
                // was lost, and the whole pane stood there for a frame before the menu came in)
                let shown = st.early.take().filter(|e| &e.0 == surface).map_or(Shown::default(), |e| e.1);
                st.surfs.push(Surf { surface: surface.clone(), obj, rest: Vec::new(), more: Vec::new(), held: false, shown, sent: Vec::new(), look: [f32::NAN; 8], own: None });
                st.surfs.len() - 1
            }
            None => return,
        };
        f(&mut st.surfs[i]);
    });
}

/// a surface's panes as just painted (the menu whole, at rest): told at once, as it's shown now
pub fn painted(surface: &WlSurface, panes: Vec<Pane>) {
    let look = crate::finish::real_look();
    with_surf(surface, !panes.is_empty(), |s| {
        if s.rest.len() != panes.len() && std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("glass panes {:?}: {} (were {})", s.surface.id(), panes.len(), s.rest.len()); }
        s.rest = panes;
        send(s, look);
    });
}

/// how a surface's picture is shown this frame (on its way in or out): its panes with it
pub fn shown(surface: &WlSurface, how: Shown) {
    let look = crate::finish::real_look();
    let mut here = false;
    with_surf(surface, false, |s| { here = true; if s.shown != how { s.shown = how; send(s, look); } });
    if !here { ST.with(|st| if let Some(st) = st.borrow_mut().as_mut() { st.early = Some((surface.clone(), how)); }); }
}

/// where a surface's own picture is put on it this frame (the dock, slid from its edge and
/// fading): as `shown`, and said before its panes are, which then go there
pub fn place(surface: &WlSurface, how: Shown) {
    let look = crate::finish::real_look();
    with_surf(surface, true, |s| { if s.shown != how { s.shown = how; send(s, look); } });
}

/// a surface that's clear for now has no glass either (its panes kept)
pub fn hold(surface: &WlSurface, on: bool) {
    let look = crate::finish::real_look();
    with_surf(surface, on, |s| { if s.held != on { s.held = on; send(s, look); } });
}

/// the panes of a menu `w` × `h` that is glass itself, its own first (None: it isn't)
pub fn menu(surface: &WlSurface, (w, h): (f32, f32)) -> Option<Vec<Pane>> {
    let mut v = Vec::new();
    with_surf(surface, false, |s| v = s.rest.clone());
    let i = (0..v.len()).max_by(|a, b| (v[*a].w * v[*a].h).total_cmp(&(v[*b].w * v[*b].h)))?;
    if v[i].w * v[i].h < 0.6 * w * h { return None; }
    let own = v.remove(i);
    v.insert(0, own);
    Some(v)
}

/// panes of a surface that don't go along with its picture
pub fn more(surface: &WlSurface, panes: Vec<Pane>) {
    let look = crate::finish::real_look();
    with_surf(surface, !panes.is_empty(), |s| { if s.more != panes { s.more = panes; send(s, look); } });
}

/// no glass behind it (the style isn't glass any more)
pub fn none(surface: &WlSurface) {
    with_surf(surface, false, |s| { if !s.rest.is_empty() || !s.more.is_empty() || !s.sent.is_empty() { s.rest.clear(); s.more.clear(); send(s, [0.0; 8]); } });
}

/// (as none, but not a blur of its own: asked each frame of what isn't glass)
pub fn unglass(surface: &WlSurface) {
    let mut own = false;
    with_surf(surface, false, |s| own = s.own.is_some());
    if !own { none(surface); }
}

/// parts of a surface with what's behind them blurred and nothing else, in any style: `far` how
/// much (px). None: no such blur any more
pub fn soft(surface: &WlSurface, panes: Option<Vec<Pane>>, far: f32) {
    let Some(panes) = panes else {
        let mut had = false;
        with_surf(surface, false, |s| had = s.own.take().is_some());
        if had { none(surface); }
        return;
    };
    with_surf(surface, true, |s| {
        s.own = Some([far, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        s.rest = panes;
        send(s, [0.0; 8]);
    });
}

/// surfaces that are gone are let go of (asked once a second)
pub fn tidy() {
    ST.with(|st| {
        if let Some(st) = st.borrow_mut().as_mut() {
            st.surfs.retain(|s| { let there = s.surface.is_alive(); if !there { s.obj.destroy(); } there });
        }
    });
}

/// how many surfaces have glass (debug)
pub fn count() -> (usize, usize) { ST.with(|st| st.borrow().as_ref().map_or((0, 0), |s| (s.surfs.len(), s.surfs.iter().map(|x| x.sent.len() / 16).sum()))) }

#[cfg(test)]
mod tests {
    use super::*;

    /// a menu growing in about its middle: its panes grow with its picture, and are as much glass
    /// as the menu is there
    #[test]
    fn panes_follow_the_picture() {
        let p = Pane { x: 10.0, y: 20.0, w: 100.0, h: 50.0, r: 12.0, k: 1.0, ..Default::default() };
        assert_eq!(Shown::default().of(&p), p);
        let half = Shown { sx: 0.5, sy: 0.5, cx: 100.0, cy: 100.0, k: 0.4, ..Default::default() }.of(&p);
        assert_eq!((half.x, half.y, half.w, half.h, half.r, half.k), (55.0, 60.0, 50.0, 25.0, 6.0, 0.4));
        // (moved down as it comes: all of it, the rows it shows in too)
        let q = Pane { rows: (30.0, 60.0), ..p };
        let moved = Shown { dy: 8.0, ..Default::default() }.of(&q);
        assert_eq!((moved.y, moved.rows), (28.0, (38.0, 68.0)));
        // (shown smaller than it's drawn)
        let small = Shown { z: 0.5, ..Default::default() }.of(&p);
        assert_eq!((small.x, small.w, small.r), (5.0, 50.0, 6.0));
        assert_eq!(p.floats().len(), 16);
        assert_eq!(&p.floats()[..6], &[10.0, 20.0, 100.0, 50.0, 12.0, 1.0]);
    }

    /// a page of ninety logos: one message with all of them ended the shell (#115)
    #[test]
    fn a_message_never_holds_too_many_panes() {
        // (its head and the list's length: 12 bytes)
        assert!(HOLDS * 16 * 4 + 12 <= 4096 && (HOLDS + 1) * 16 * 4 + 12 > 4096);
        let all: Vec<[f32; 16]> = (0..90).map(|i| { let mut f = [0.0; 16]; f[0] = i as f32; f[2] = if i == 40 { 900.0 } else { 20.0 + i as f32 }; f[3] = 50.0; f }).collect();
        assert_eq!(fit(all.clone(), 90), all);
        let cut = fit(all, HOLDS);
        assert_eq!(cut.len(), HOLDS);
        // (the big ones, in their order)
        assert!(cut.windows(2).all(|w| w[0][0] < w[1][0]) && cut.iter().any(|f| f[0] == 40.0) && cut.iter().all(|f| f[0] >= 27.0));
        // (scrolled out of the rows it shows in, above and below; a line of it still in)
        let p = Pane { x: 0.0, y: 10.0, w: 50.0, h: 20.0, k: 1.0, ..Default::default() };
        assert!(away(&Pane { rows: (30.0, 90.0), ..p }) && away(&Pane { rows: (2.0, 10.0), ..p }));
        assert!(!away(&Pane { rows: (29.0, 90.0), ..p }) && !away(&p));
    }
}
