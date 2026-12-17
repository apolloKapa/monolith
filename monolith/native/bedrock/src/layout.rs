//! Bedrock's window arrangement: every screen has its own workspaces, and the windows on one are
//! arranged by the mode Bedrock is in. One mode for all of them, switched with Super+Alt+P:
//!
//! - **Scrolling** (the default; `Mode::Tiling` in the code): Umbriel's scrolling strip. The first window on a workspace fills
//!   it; the next ones open as columns beside it, half the screen wide, and the strip scrolls to
//!   keep the focused one in view.
//! - **Tiling** (`Mode::Hypr`): dwindle tiling, as Hyprland does it. A new window splits the
//!   tile under the pointer in two, on the pointer's side (side by side when the tile is wider than tall, else one over the other); any window can
//!   float on top (Super+V).
//! - **Canvas** (`Mode::Drift`): DriftWM's endless canvas. Windows stay where they're put, at their own size; the
//!   view pans over the canvas (Super+Ctrl+arrows, or Super and drag on empty canvas).
//!
//! Switching keeps every window: the columns' order is the dwindle tree's order, and a window
//! entering Drift stays on the canvas where it was on the screen, so nothing jumps far.
//!
//! This module is plain arithmetic over window numbers and rectangles; `wm.rs` puts its answers
//! on the screen.

use smithay::utils::{Logical, Point, Rectangle, Size};

/// (shown as: Tiling = "Scrolling", Hypr = "Tiling", Drift = "Canvas" (renamed 12-11); the
/// names here stay as the code was written)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Tiling,
    Hypr,
    Drift,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Tiling => "scrolling",
            Mode::Hypr => "tiling",
            Mode::Drift => "canvas",
        }
    }
    /// how it's said on screen
    pub fn title(self) -> &'static str {
        match self {
            Mode::Tiling => "Scrolling",
            Mode::Hypr => "Tiling",
            Mode::Drift => "Canvas",
        }
    }
    pub fn next(self) -> Mode {
        match self {
            Mode::Tiling => Mode::Hypr,
            Mode::Hypr => Mode::Drift,
            Mode::Drift => Mode::Tiling,
        }
    }
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "scrolling" | "scroll" | "strip" | "umbriel" | "niri" => Some(Mode::Tiling),
            "tiling" | "tile" | "hyprland" | "hypr" | "dwindle" => Some(Mode::Hypr),
            "canvas" | "board" | "drift" | "driftwm" | "floating" => Some(Mode::Drift),
            _ => None,
        }
    }
}

/// a window as the layout knows it (its number; the window itself is wm.rs's)
#[derive(Clone, Debug)]
pub struct Win {
    pub id: u64,
    /// floating over the tiles (Hyprland mode)
    pub floating: bool,
    /// where it floats, from the screen's usable area's corner (None: centred when it first floats)
    pub float_rect: Option<Rectangle<i32, Logical>>,
    /// its place and size on the Drift canvas (None: not placed there yet)
    pub canvas: Option<Rectangle<i32, Logical>>,
    /// its column's width, a share of the screen (Tiling)
    pub width: f64,
    /// its width set by hand (Super+right drag, the width key): kept even when it's alone, which
    /// otherwise fills the screen
    pub by_hand: bool,
    /// placed on the canvas before it said how big it is: placed again (still clear of the
    /// others) once it does
    pub guessed: bool,
    pub minimized: bool,
    pub fullscreen: bool,
    /// maximised (Super+T): the screen's usable part inside the outer gaps, its borders kept; the
    /// size it had before, to go back to
    pub maxed: Option<Size<i32, Logical>>,
    /// its place's size to be told to it once more (back from maximised: on the canvas a window
    /// keeps its own size, so it's told its old one)
    pub want_size: bool,
    /// the size it asked for or had last (a floating or drifting window keeps it)
    pub natural: Size<i32, Logical>,
    /// Desktop mode (desk.rs): whether it floated, and where, and whether it was maximised (the
    /// size to go back to), before it came on (None: off)
    pub desk_was: Option<(bool, Option<Rectangle<i32, Logical>>, Option<Size<i32, Logical>>)>,
    /// Desktop mode: its place waits for the size it picks itself
    pub desk_wait: bool,
    /// where it was on the desktop when Desktop mode went off (back there when it comes on)
    pub desk_rect: Option<Rectangle<i32, Logical>>,
    /// Desktop mode: snapped to a half or a quarter of its screen, and the size it had before
    /// (dragged away, it gets it back), and which part (taken again when the screen changes)
    pub desk_snapped: Option<(Size<i32, Logical>, crate::desk::Snap)>,
}

impl Win {
    pub fn new(id: u64) -> Win {
        Win {
            id,
            floating: false,
            float_rect: None,
            canvas: None,
            width: 0.5,
            by_hand: false,
            guessed: false,
            minimized: false,
            fullscreen: false,
            maxed: None,
            want_size: false,
            natural: Size::from((0, 0)),
            desk_was: None,
            desk_wait: false,
            desk_rect: None,
            desk_snapped: None,
        }
    }
}

/// the dwindle tree (Hyprland mode): every split holds two parts, the first one `ratio` of it
#[derive(Clone, Debug)]
pub enum Node {
    Leaf(u64),
    Split { ratio: f64, a: Box<Node>, b: Box<Node> },
}

impl Node {
    fn ids(&self, out: &mut Vec<u64>) {
        match self {
            Node::Leaf(i) => out.push(*i),
            Node::Split { a, b, .. } => {
                a.ids(out);
                b.ids(out);
            }
        }
    }
    fn has(&self, id: u64) -> bool {
        match self {
            Node::Leaf(i) => *i == id,
            Node::Split { a, b, .. } => a.has(id) || b.has(id),
        }
    }
    /// the tile `at` split in two, the new window in its second half (`first`: its first half,
    /// left or top)
    fn split(self, at: u64, new: u64, first: bool) -> Node {
        match self {
            Node::Leaf(i) if i == at => {
                let (a, b) = if first { (new, i) } else { (i, new) };
                Node::Split { ratio: 0.5, a: Box::new(Node::Leaf(a)), b: Box::new(Node::Leaf(b)) }
            }
            Node::Split { ratio, a, b } => {
                if a.has(at) {
                    Node::Split { ratio, a: Box::new(a.split(at, new, first)), b }
                } else {
                    Node::Split { ratio, a, b: Box::new(b.split(at, new, first)) }
                }
            }
            leaf => leaf,
        }
    }
    /// without this window: its tile's other half takes the whole of it (None: nothing left)
    fn remove(self, id: u64) -> Option<Node> {
        match self {
            Node::Leaf(i) if i == id => None,
            Node::Split { ratio, a, b } => match (a.remove(id), b.remove(id)) {
                (Some(a), Some(b)) => Some(Node::Split { ratio, a: Box::new(a), b: Box::new(b) }),
                (Some(x), None) | (None, Some(x)) => Some(x),
                (None, None) => None,
            },
            leaf => Some(leaf),
        }
    }
    /// two windows trade places
    fn swap(&mut self, x: u64, y: u64) {
        match self {
            Node::Leaf(i) => {
                if *i == x {
                    *i = y
                } else if *i == y {
                    *i = x
                }
            }
            Node::Split { a, b, .. } => {
                a.swap(x, y);
                b.swap(x, y);
            }
        }
    }
    /// the split holding this window as one of its two parts: its ratio moved by `d` (the window's
    /// own part grows with a positive d)
    /// (by the leaves shown: a split whose other side is all hidden isn't seen, so the one
    /// above it is the window's)
    fn grow(&mut self, id: u64, d: f64, shown: &[u64]) -> bool {
        if let Node::Split { ratio, a, b } = self {
            let seen = |n: &Node| {
                let mut v = Vec::new();
                n.ids(&mut v);
                v.retain(|i| shown.contains(i));
                v
            };
            let (sa, sb) = (seen(a), seen(b));
            let in_a = sa == [id] && !sb.is_empty();
            let in_b = sb == [id] && !sa.is_empty();
            if in_a || in_b {
                *ratio = (*ratio + if in_a { d } else { -d }).clamp(0.1, 0.9);
                return true;
            }
            return a.grow(id, d, shown) || b.grow(id, d, shown);
        }
        false
    }
    fn place(&self, r: Rectangle<i32, Logical>, gap: i32, out: &mut Vec<(u64, Rectangle<i32, Logical>)>) {
        match self {
            Node::Leaf(i) => out.push((*i, r)),
            Node::Split { ratio, a, b } => {
                // (side by side when the space is wider than tall, as Hyprland's dwindle does)
                if r.size.w >= r.size.h {
                    let wa = (((r.size.w - gap) as f64) * ratio).round() as i32;
                    a.place(Rectangle::new(r.loc, (wa, r.size.h).into()), gap, out);
                    b.place(Rectangle::new((r.loc.x + wa + gap, r.loc.y).into(), (r.size.w - wa - gap, r.size.h).into()), gap, out);
                } else {
                    let ha = (((r.size.h - gap) as f64) * ratio).round() as i32;
                    a.place(Rectangle::new(r.loc, (r.size.w, ha).into()), gap, out);
                    b.place(Rectangle::new((r.loc.x, r.loc.y + ha + gap).into(), (r.size.w, r.size.h - ha - gap).into()), gap, out);
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Ws {
    pub wins: Vec<Win>,
    pub focus: Option<u64>,
    /// how far the Tiling strip is scrolled (px)
    pub scroll: f64,
    pub tree: Option<Node>,
    /// where the Drift view is on the canvas (its top-left corner)
    pub cam: Point<f64, Logical>,
    /// Show desktop: what it hid, brought back by the next toggle
    pub hidden_by_desktop: Vec<u64>,
    /// the next new window's place in the dwindle tree: the tile it splits (the one under the
    /// pointer, as Hyprland does) and whether it goes in its first half (the pointer's side)
    pub split_at: Option<(u64, bool)>,
    /// the Canvas view as drawn now, gliding to `cam` (None: there already), and its speed
    pub view: Option<Point<f64, Logical>>,
    pub view_v: Point<f64, Logical>,
    /// the Canvas zoom wanted (0: never set, meaning 1), as drawn now while it glides there and
    /// its speed, and the point it zooms about: (on the screen from the area's corner, on the canvas)
    pub zoom: f64,
    pub zoom_view: Option<f64>,
    pub zoom_v: f64,
    pub zoom_anchor: Option<(Point<f64, Logical>, Point<f64, Logical>)>,
    /// the canvas coasting after a pan was let go (canvas px a second), as on DriftWM
    pub fling: Option<Point<f64, Logical>>,
}

impl Ws {
    /// where the Canvas view is drawn now (on its way to `cam`)
    pub fn shown_cam(&self) -> Point<f64, Logical> {
        self.view.unwrap_or(self.cam)
    }
    /// the Canvas zoom wanted (1: none)
    pub fn target_zoom(&self) -> f64 {
        if self.zoom > 0.0 { self.zoom } else { 1.0 }
    }
    /// the Canvas zoom as drawn now
    pub fn shown_zoom(&self) -> f64 {
        self.zoom_view.unwrap_or(self.target_zoom())
    }
    pub fn get(&self, id: u64) -> Option<&Win> {
        self.wins.iter().find(|w| w.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Win> {
        self.wins.iter_mut().find(|w| w.id == id)
    }
    fn shown(&self) -> impl Iterator<Item = &Win> {
        self.wins.iter().filter(|w| !w.minimized)
    }
    /// the windows in the tiles (not floating, not minimised), in the strip's order
    pub fn tiled_ids(&self, mode: Mode) -> Vec<u64> {
        self.shown().filter(|w| mode == Mode::Drift || !w.floating).map(|w| w.id).collect()
    }
    /// the dwindle tree made to hold exactly the tiled windows: gone ones out, new ones splitting
    /// the focused tile (or the last one)
    /// two tiles trade places: in the list (Scrolling's strip) and in Tiling's tree
    pub fn swap_tiles(&mut self, x: u64, y: u64) {
        if let (Some(a), Some(b)) = (self.wins.iter().position(|w| w.id == x), self.wins.iter().position(|w| w.id == y)) {
            self.wins.swap(a, b);
        }
        if let Some(t) = &mut self.tree {
            t.swap(x, y);
        }
    }

    /// (a window minimised, floating for a while (Desktop mode, Super+R) or hidden by Show
    /// Desktop keeps its leaf, and the splits their sizes: only one gone from the workspace leaves
    /// the tree. They were taken out, and came back into new splits at half and half (#144, #395))
    fn sync_tree(&mut self) {
        let want = self.tiled_ids(Mode::Hypr);
        let mut tree = self.tree.take();
        let mut have = Vec::new();
        if let Some(t) = &tree {
            t.ids(&mut have);
        }
        for id in have.iter().filter(|i| !self.wins.iter().any(|w| w.id == **i)) {
            tree = tree.and_then(|t| t.remove(*id));
        }
        for id in want.iter().filter(|i| !have.contains(i)) {
            tree = Some(match tree {
                None => Node::Leaf(*id),
                Some(t) => {
                    let mut ids = Vec::new();
                    t.ids(&mut ids);
                    // (split a tile that's shown: a hidden one's half went with it)
                    ids.retain(|i| want.contains(i));
                    if ids.is_empty() {
                        t.ids(&mut ids);
                    }
                    let hint = self.split_at.take().filter(|(f, _)| ids.contains(f) && f != id);
                    let (at, first) = hint.or_else(|| self.focus.filter(|f| ids.contains(f) && f != id).map(|f| (f, false))).unwrap_or((*ids.last().unwrap(), false));
                    t.split(at, *id, first)
                }
            });
        }
        self.tree = tree;
    }

    /// the tree as it's shown: without the leaves of the windows not tiled now
    fn shown_tree(&self) -> Option<Node> {
        let want = self.tiled_ids(Mode::Hypr);
        let mut tree = self.tree.clone();
        let mut have = Vec::new();
        if let Some(t) = &tree {
            t.ids(&mut have);
        }
        for id in have.iter().filter(|i| !want.contains(i)) {
            tree = tree.and_then(|t| t.remove(*id));
        }
        tree
    }
}

/// a screen's workspaces
#[derive(Clone, Debug)]
pub struct Screen {
    pub name: String,
    pub wss: Vec<Ws>,
    pub active: usize,
}

pub const WORKSPACES: usize = 10;

impl Screen {
    pub fn new(name: &str) -> Screen {
        Screen { name: name.to_string(), wss: vec![Ws::default(); WORKSPACES], active: 0 }
    }
    pub fn ws(&self) -> &Ws {
        &self.wss[self.active]
    }
    pub fn ws_mut(&mut self) -> &mut Ws {
        &mut self.wss[self.active]
    }
}

/// gaps and borders (px)
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub gap_in: i32,
    pub gap_out: i32,
    pub border: i32,
}

/// where each shown window of a workspace goes: (window, box on the screen, size forced on it)
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: u64,
    pub rect: Rectangle<i32, Logical>,
    /// the layout gives it this size (tiles); else it keeps its own (floating, drifting)
    pub sized: bool,
    pub tiled: bool,
    pub above: bool,
}

/// a floating window's box (relative to its screen) moved and shrunk to lie wholly on a screen of
/// this size
pub fn fit_in(r: Rectangle<i32, Logical>, room: Size<i32, Logical>) -> Rectangle<i32, Logical> {
    let s = Size::from((r.size.w.min(room.w).max(1), r.size.h.min(room.h).max(1)));
    let x = r.loc.x.clamp(0, (room.w - s.w).max(0));
    let y = r.loc.y.clamp(0, (room.h - s.h).max(0));
    Rectangle::new((x, y).into(), s)
}

/// the floating windows (Tiling and Hypr) over the tiles, where they float: a new one in the middle
fn place_floats(ws: &mut Ws, area: Rectangle<i32, Logical>, out: &mut Vec<Place>) {
    for w in ws.wins.iter_mut().filter(|w| !w.minimized && w.floating) {
        // (Desktop mode, or a dialog: a new one before it said its size: not sized, in the middle until it does)
        if w.desk_wait && w.float_rect.is_none() {
            let r = Rectangle::new((area.loc.x + area.size.w / 2, area.loc.y + area.size.h / 2).into(), (1, 1).into());
            out.push(Place { id: w.id, rect: r, sized: false, tiled: false, above: true });
            continue;
        }
        let r = *w.float_rect.get_or_insert_with(|| {
            let s = if w.natural.w > 0 && w.natural.h > 0 { w.natural } else { Size::from((area.size.w * 3 / 5, area.size.h * 3 / 5)) };
            let s = Size::from((s.w.min(area.size.w), s.h.min(area.size.h)));
            Rectangle::new(((area.size.w - s.w) / 2, (area.size.h - s.h) / 2).into(), s)
        });
        out.push(Place { id: w.id, rect: Rectangle::new(area.loc + r.loc, r.size), sized: true, tiled: false, above: true });
    }
}

/// where the windows of this workspace go on a screen whose usable part is `area` and whole
/// is `full` (both on the global layout). The Tiling strip's scroll is moved here to keep the
/// focused column in view
pub fn arrange(ws: &mut Ws, mode: Mode, area: Rectangle<i32, Logical>, full: Rectangle<i32, Logical>, look: Look) -> Vec<Place> {
    let mut out = Vec::new();
    let inner = Rectangle::new(
        (area.loc.x + look.gap_out, area.loc.y + look.gap_out).into(),
        ((area.size.w - 2 * look.gap_out).max(1), (area.size.h - 2 * look.gap_out).max(1)).into(),
    );
    match mode {
        Mode::Tiling => {
            let ids = ws.tiled_ids(mode);
            let n = ids.len();
            let lone_w = ws.get(ids.first().copied().unwrap_or(0)).filter(|w| w.by_hand && w.width < 0.999).map(|w| w.width);
            if n == 1 && lone_w.is_some() {
                // (alone but made narrower by hand: that width, in the middle, as niri's one column)
                let f = lone_w.unwrap_or(1.0).clamp(0.1, 1.0);
                let w = ((inner.size.w as f64) * f).round() as i32;
                let r = Rectangle::new((inner.loc.x + (inner.size.w - w) / 2, inner.loc.y).into(), (w, inner.size.h).into());
                out.push(Place { id: ids[0], rect: r, sized: true, tiled: true, above: false });
            } else if n == 1 {
                out.push(Place { id: ids[0], rect: inner, sized: true, tiled: true, above: false });
            } else if n > 1 {
                let widths: Vec<i32> = ids
                    .iter()
                    .map(|i| {
                        let f = ws.get(*i).map_or(0.5, |w| w.width).clamp(0.1, 1.0);
                        (((inner.size.w + look.gap_in) as f64) * f).round() as i32 - look.gap_in
                    })
                    .collect();
                let mut xs = Vec::with_capacity(n);
                let mut x = 0;
                for w in &widths {
                    xs.push(x);
                    x += w + look.gap_in;
                }
                let total = x - look.gap_in;
                // (the focused tile kept in sight; a floating one (a dialog) focused: the strip
                // stays where it is. It went back to the first column (#145))
                let f = ws.focus.and_then(|f| ids.iter().position(|i| *i == f));
                let mut sc = ws.scroll;
                if let Some(f) = f {
                    if (xs[f] as f64) < sc {
                        sc = xs[f] as f64;
                    }
                    if ((xs[f] + widths[f]) as f64) > sc + inner.size.w as f64 {
                        sc = (xs[f] + widths[f] - inner.size.w) as f64;
                    }
                }
                sc = sc.clamp(0.0, ((total - inner.size.w).max(0)) as f64);
                ws.scroll = sc;
                for k in 0..n {
                    let r = Rectangle::new((inner.loc.x + xs[k] - sc as i32, inner.loc.y).into(), (widths[k], inner.size.h).into());
                    out.push(Place { id: ids[k], rect: r, sized: true, tiled: true, above: false });
                }
            }
            // (floating ones over the strip, as on niri: Super+R)
            place_floats(ws, area, &mut out);
        }
        Mode::Hypr => {
            ws.sync_tree();
            if let Some(t) = &ws.shown_tree() {
                let mut l = Vec::new();
                t.place(inner, look.gap_in, &mut l);
                for (id, r) in l {
                    out.push(Place { id, rect: r, sized: true, tiled: true, above: false });
                }
            }
            place_floats(ws, area, &mut out);
        }
        Mode::Drift => {
            // (new ones placed first: in the middle of the view when that's free, else beside the
            // window they came from or another near it, never on top of one, as DriftWM does; the
            // view glides over to one placed out of sight)
            let view_cam = ws.cam;
            let z_target = ws.target_zoom();
            let view = Rectangle::<f64, Logical>::new(view_cam, (area.size.w as f64 / z_target, area.size.h as f64 / z_target).into());
            let anchor = ws.split_at.map(|x| x.0).or(ws.focus);
            let mut placed: Vec<Rectangle<i32, Logical>> = ws.wins.iter().filter(|w| !w.minimized).filter_map(|w| w.canvas).collect();
            let mut show: Option<Rectangle<i32, Logical>> = None;
            let anchor_rect = anchor.and_then(|a| ws.get(a)).and_then(|w| w.canvas);
            for w in ws.wins.iter_mut().filter(|w| !w.minimized && w.canvas.is_none()) {
                let s = if w.natural.w > 0 && w.natural.h > 0 { w.natural } else { Size::from((area.size.w * 3 / 5, area.size.h * 3 / 5)) };
                let r = free_spot(&placed, s, view, anchor_rect);
                w.canvas = Some(r);
                w.guessed = !(w.natural.w > 0 && w.natural.h > 0);
                placed.push(r);
                show = Some(r);
            }
            if let Some(r) = show {
                let rf = r.to_f64();
                let inside = rf.loc.x >= view.loc.x && rf.loc.y >= view.loc.y && rf.loc.x + rf.size.w <= view.loc.x + view.size.w && rf.loc.y + rf.size.h <= view.loc.y + view.size.h;
                if !inside {
                    // (its middle to the view's middle, gliding: wm.rs's cam_tick)
                    ws.view = Some(ws.shown_cam());
                    ws.cam = Point::from((rf.loc.x + rf.size.w / 2.0 - view.size.w / 2.0, rf.loc.y + rf.size.h / 2.0 - view.size.h / 2.0));
                }
            }
            let cam = ws.shown_cam();
            // (zoomed: the canvas drawn smaller about the view's corner; wm.rs shrinks the windows)
            let z = ws.shown_zoom();
            for w in ws.wins.iter_mut().filter(|w| !w.minimized) {
                let Some(r) = w.canvas else { continue };
                let at = Point::from((
                    area.loc.x + ((r.loc.x as f64 - cam.x) * z).round() as i32,
                    area.loc.y + ((r.loc.y as f64 - cam.y) * z).round() as i32,
                ));
                // (back from maximised: told its old size once)
                let sized = std::mem::take(&mut w.want_size);
                out.push(Place { id: w.id, rect: Rectangle::new(at, r.size), sized, tiled: false, above: false });
            }
        }
    }
    // (a maximised one: the usable part inside the outer gaps, over the others, its borders kept)
    for w in ws.wins.iter().filter(|w| w.maxed.is_some() && !w.fullscreen && !w.minimized) {
        out.retain(|p| p.id != w.id);
        out.push(Place { id: w.id, rect: inner, sized: true, tiled: false, above: true });
    }
    // (a fullscreen one: the whole screen, over everything)
    for w in ws.wins.iter().filter(|w| w.fullscreen && !w.minimized) {
        out.retain(|p| p.id != w.id);
        out.push(Place { id: w.id, rect: full, sized: true, tiled: false, above: true });
    }
    out
}

/// the window on the given side of the focused one (focus moves there): in Tiling the strip's
/// neighbours, else the nearest window whose middle is that way
pub fn neighbour(places: &[Place], from: u64, dir: Dir, mode: Mode, order: &[u64]) -> Option<u64> {
    // (the strip's order; from a floating window (a dialog), which isn't in it: by where things
    // are on the screen, as the other modes go. It found nothing, and went to the next screen (#356))
    if mode == Mode::Tiling && order.contains(&from) {
        let k = order.iter().position(|i| *i == from)?;
        return match dir {
            Dir::Left => k.checked_sub(1).map(|j| order[j]),
            Dir::Right => order.get(k + 1).copied(),
            _ => None,
        };
    }
    let me = places.iter().find(|p| p.id == from)?.rect;
    let mid = |r: Rectangle<i32, Logical>| (r.loc.x as f64 + r.size.w as f64 / 2.0, r.loc.y as f64 + r.size.h as f64 / 2.0);
    let (mx, my) = mid(me);
    places
        .iter()
        .filter(|p| p.id != from)
        .filter_map(|p| {
            let (x, y) = mid(p.rect);
            let (dx, dy) = (x - mx, y - my);
            let (along, across) = match dir {
                Dir::Left => (-dx, dy.abs()),
                Dir::Right => (dx, dy.abs()),
                Dir::Up => (-dy, dx.abs()),
                Dir::Down => (dy, dx.abs()),
            };
            (along > 1.0).then_some((p.id, along + across * 2.0))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|p| p.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub fn parse(s: &str) -> Option<Dir> {
        match s.to_ascii_lowercase().as_str() {
            "left" | "l" | "h" => Some(Dir::Left),
            "right" | "r" => Some(Dir::Right),
            "up" | "u" | "k" => Some(Dir::Up),
            "down" | "d" | "j" => Some(Dir::Down),
            _ => None,
        }
    }
}

/// the focused window moved that way: in Tiling it trades places with its neighbour in the strip,
/// in Hyprland with its neighbour in the tree (a floating one moves 60 px), in Drift it moves on
/// the canvas
pub fn move_window(ws: &mut Ws, mode: Mode, places: &[Place], id: u64, dir: Dir) {
    match mode {
        Mode::Tiling => {
            // (a floating one moves 60 px, as in Hypr)
            if let Some(r) = ws.get_mut(id).filter(|w| w.floating).and_then(|w| w.float_rect.as_mut()) {
                let (dx, dy) = dir_step(dir, 60);
                r.loc += Point::from((dx, dy));
                return;
            }
            let Some(k) = ws.wins.iter().position(|w| w.id == id) else { return };
            // (the next tile that way: minimised and floating ones are skipped over; a float in
            // between took the move, and the strip looked the same (#24))
            let step: isize = match dir {
                Dir::Left => -1,
                Dir::Right => 1,
                _ => return,
            };
            let mut j = k as isize + step;
            while j >= 0 && (j as usize) < ws.wins.len() && (ws.wins[j as usize].minimized || ws.wins[j as usize].floating) {
                j += step;
            }
            if j >= 0 && (j as usize) < ws.wins.len() {
                ws.wins.swap(k, j as usize);
            }
        }
        Mode::Hypr => {
            if ws.get(id).is_some_and(|w| w.floating) {
                if let Some(w) = ws.get_mut(id) {
                    if let Some(r) = &mut w.float_rect {
                        let (dx, dy) = dir_step(dir, 60);
                        r.loc += Point::from((dx, dy));
                    }
                }
                return;
            }
            let order = ws.tiled_ids(mode);
            // (with another tile of the tree only: a floating one has no place in it, and the
            // swap lost the tile's place and split (#146))
            let tiles: Vec<Place> = places.iter().filter(|p| p.id == id || order.contains(&p.id)).cloned().collect();
            if let Some(other) = neighbour(&tiles, id, dir, mode, &order).filter(|o| order.contains(o)) {
                if let Some(t) = &mut ws.tree {
                    t.swap(id, other);
                }
            }
        }
        Mode::Drift => {
            if let Some(r) = ws.get_mut(id).and_then(|w| w.canvas.as_mut()) {
                let (dx, dy) = dir_step(dir, 80);
                r.loc += Point::from((dx, dy));
            }
        }
    }
}

pub fn dir_step(dir: Dir, n: i32) -> (i32, i32) {
    match dir {
        Dir::Left => (-n, 0),
        Dir::Right => (n, 0),
        Dir::Up => (0, -n),
        Dir::Down => (0, n),
    }
}

/// the focused window's share made bigger or smaller (`d`, a part of the screen): its column's
/// width in Tiling, its side of the split in Hyprland
pub fn resize(ws: &mut Ws, mode: Mode, id: u64, d: f64) {
    match mode {
        Mode::Tiling => {
            // (alone and filling the screen: from the whole width)
            let lone = ws.tiled_ids(mode).len() == 1;
            if let Some(w) = ws.get_mut(id) {
                let from = if lone && !w.by_hand { 1.0 } else { w.width };
                w.width = (from + d).clamp(0.2, 1.0);
                w.by_hand = true;
            }
        }
        Mode::Hypr => {
            let shown = ws.tiled_ids(Mode::Hypr);
            if let Some(t) = &mut ws.tree {
                t.grow(id, d, &shown);
            }
        }
        Mode::Drift => {}
    }
}

/// Tiling's column widths in turn: a third, a half, two thirds, the whole screen
pub fn next_width(w: f64) -> f64 {
    const STEPS: [f64; 4] = [1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0];
    STEPS.iter().copied().find(|s| *s > w + 0.01).unwrap_or(STEPS[0])
}

#[cfg(test)]
mod tests {
    /// a floating window from a bigger screen lands wholly on the smaller one (#19)
    #[test]
    fn floats_fit_a_smaller_screen() {
        let room: Size<i32, Logical> = (1920, 1080).into();
        let r = super::fit_in(Rectangle::new((2100, 300).into(), (800, 600).into()), room);
        assert_eq!((r.loc.x, r.loc.y, r.size.w, r.size.h), (1120, 300, 800, 600));
        let big = super::fit_in(Rectangle::new((-50, -20).into(), (2560, 1400).into()), room);
        assert_eq!((big.loc.x, big.loc.y, big.size.w, big.size.h), (0, 0, 1920, 1080));
    }

    use super::*;

    fn area() -> Rectangle<i32, Logical> {
        Rectangle::new((0, 0).into(), (1000, 600).into())
    }
    const LOOK: Look = Look { gap_in: 10, gap_out: 0, border: 2 };

    fn ws_with(n: u64) -> Ws {
        let mut ws = Ws::default();
        for i in 1..=n {
            ws.wins.push(Win::new(i));
            ws.focus = Some(i);
        }
        ws
    }

    #[test]
    fn the_first_window_fills_the_screen_in_every_tiled_mode() {
        for mode in [Mode::Tiling, Mode::Hypr] {
            let mut ws = ws_with(1);
            let p = arrange(&mut ws, mode, area(), area(), LOOK);
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].rect, area(), "{mode:?}");
        }
    }

    #[test]
    fn tiling_opens_half_width_columns_and_scrolls_to_the_focused_one() {
        let mut ws = ws_with(3);
        let p = arrange(&mut ws, Mode::Tiling, area(), area(), LOOK);
        assert_eq!(p.len(), 3);
        assert_eq!(p[0].rect.size.w, 495);
        // (the third, focused, is wholly in view: at the right edge)
        let third = p.iter().find(|x| x.id == 3).unwrap().rect;
        assert_eq!(third.loc.x + third.size.w, 1000);
        ws.focus = Some(1);
        let p = arrange(&mut ws, Mode::Tiling, area(), area(), LOOK);
        assert_eq!(p.iter().find(|x| x.id == 1).unwrap().rect.loc.x, 0);
    }

    /// a floating window between two tiles takes no part in a move (#24), and focusing it leaves
    /// the strip where it was (#145)
    #[test]
    fn floats_stay_out_of_the_strip() {
        let mut ws = ws_with(3);
        ws.get_mut(2).unwrap().floating = true;
        move_window(&mut ws, Mode::Tiling, &[], 1, Dir::Right);
        let order: Vec<u64> = ws.wins.iter().filter(|w| !w.floating).map(|w| w.id).collect();
        assert_eq!(order, vec![3, 1]);
        let mut ws = ws_with(4);
        ws.wins.push(Win::new(9));
        ws.get_mut(9).unwrap().floating = true;
        ws.focus = Some(4);
        arrange(&mut ws, Mode::Tiling, area(), area(), LOOK);
        let before = ws.scroll;
        assert!(before > 0.0);
        ws.focus = Some(9);
        arrange(&mut ws, Mode::Tiling, area(), area(), LOOK);
        assert_eq!(ws.scroll, before);
    }

    #[test]
    fn hyprland_splits_the_focused_tile() {
        let mut ws = ws_with(2);
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        let (a, b) = (p.iter().find(|x| x.id == 1).unwrap().rect, p.iter().find(|x| x.id == 2).unwrap().rect);
        assert_eq!((a.size.w, b.size.w), (495, 495));
        assert_eq!(a.loc.y, b.loc.y);
        // (a third splits the second, which is taller than wide now: one over the other)
        ws.wins.push(Win::new(3));
        ws.focus = Some(2);
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        let (b, c) = (p.iter().find(|x| x.id == 2).unwrap().rect, p.iter().find(|x| x.id == 3).unwrap().rect);
        assert_eq!(b.loc.x, c.loc.x);
        assert!(c.loc.y > b.loc.y);
        // (and closing one gives its half back)
        ws.wins.retain(|w| w.id != 3);
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        assert_eq!(p.iter().find(|x| x.id == 2).unwrap().rect.size.h, 600);
    }

    #[test]
    fn drift_keeps_windows_where_they_are_and_pans() {
        let mut ws = ws_with(1);
        ws.wins[0].natural = Size::from((400, 300));
        let p = arrange(&mut ws, Mode::Drift, area(), area(), LOOK);
        assert_eq!(p[0].rect, Rectangle::new((300, 150).into(), (400, 300).into()));
        ws.cam = Point::from((100.0, 0.0));
        let p = arrange(&mut ws, Mode::Drift, area(), area(), LOOK);
        assert_eq!(p[0].rect.loc.x, 200);
        assert!(!p[0].sized);
    }

    #[test]
    fn moving_in_the_strip_trades_places() {
        let mut ws = ws_with(3);
        let p = arrange(&mut ws, Mode::Tiling, area(), area(), LOOK);
        move_window(&mut ws, Mode::Tiling, &p, 3, Dir::Left);
        assert_eq!(ws.wins.iter().map(|w| w.id).collect::<Vec<_>>(), vec![1, 3, 2]);
    }

    #[test]
    fn neighbours_are_found_by_direction() {
        let mut ws = ws_with(2);
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        assert_eq!(neighbour(&p, 1, Dir::Right, Mode::Hypr, &[]), Some(2));
        assert_eq!(neighbour(&p, 1, Dir::Left, Mode::Hypr, &[]), None);
    }

    /// a split's sizes outlive its windows being hidden (Show Desktop, Desktop mode's floating)
    /// for a while (#144, #395)
    #[test]
    fn hidden_tiles_keep_their_split() {
        let mut ws = ws_with(2);
        arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        resize(&mut ws, Mode::Hypr, 1, 0.2);
        let before = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        for w in ws.wins.iter_mut() {
            w.minimized = true;
        }
        assert!(arrange(&mut ws, Mode::Hypr, area(), area(), LOOK).is_empty());
        for w in ws.wins.iter_mut() {
            w.minimized = false;
            w.floating = true;
        }
        arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        for w in ws.wins.iter_mut() {
            w.floating = false;
        }
        assert_eq!(arrange(&mut ws, Mode::Hypr, area(), area(), LOOK), before);
        // (one of three hidden: the other two fill its place, and growing one shows)
        let mut ws = ws_with(3);
        arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        ws.get_mut(2).unwrap().minimized = true;
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        let w3 = p.iter().find(|x| x.id == 3).unwrap().rect.size.w;
        resize(&mut ws, Mode::Hypr, 3, 0.1);
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        assert!(p.iter().find(|x| x.id == 3).unwrap().rect.size.w > w3);
    }

    #[test]
    fn column_widths_go_round() {
        assert!((next_width(0.5) - 2.0 / 3.0).abs() < 1e-9);
        assert!((next_width(1.0) - 1.0 / 3.0).abs() < 1e-9);
    }
}

/// where a new window of this size goes on the canvas: the middle of the view if it's free there,
/// else the free place beside a window (the one it came from first) nearest the view's middle.
/// Never over another (a gap of 24 kept round each)
pub fn free_spot(
    placed: &[Rectangle<i32, Logical>],
    size: Size<i32, Logical>,
    view: Rectangle<f64, Logical>,
    anchor: Option<Rectangle<i32, Logical>>,
) -> Rectangle<i32, Logical> {
    const GAP: i32 = 24;
    let mid = (view.loc.x + view.size.w / 2.0, view.loc.y + view.size.h / 2.0);
    let centred = Rectangle::new(((mid.0 as i32) - size.w / 2, (mid.1 as i32) - size.h / 2).into(), size);
    let free = |r: &Rectangle<i32, Logical>| {
        let grown = Rectangle::new(r.loc - Point::from((GAP - 1, GAP - 1)), r.size + Size::from((2 * GAP - 2, 2 * GAP - 2)));
        !placed.iter().any(|p| p.overlaps(grown))
    };
    if free(&centred) {
        return centred;
    }
    // (beside each window: right, below, left, above, lined up with it, then centred on its side)
    let dist = |r: &Rectangle<i32, Logical>| {
        // (up and down count double: screens are wide, so side by side first)
        let c = (r.loc.x as f64 + r.size.w as f64 / 2.0 - mid.0, (r.loc.y as f64 + r.size.h as f64 / 2.0 - mid.1) * 2.0);
        c.0 * c.0 + c.1 * c.1
    };
    let beside = |o: &Rectangle<i32, Logical>| -> Vec<Rectangle<i32, Logical>> {
        let (x, y, w, h) = (o.loc.x, o.loc.y, o.size.w, o.size.h);
        let (cx, cy) = (x + w / 2 - size.w / 2, y + h / 2 - size.h / 2);
        [
            (x + w + GAP, y), (x, y + h + GAP), (x - GAP - size.w, y), (x, y - GAP - size.h),
            (x + w + GAP, cy), (cx, y + h + GAP), (x - GAP - size.w, cy), (cx, y - GAP - size.h),
        ]
        .into_iter()
        .map(|(a, b)| Rectangle::new((a, b).into(), size))
        .collect()
    };
    if let Some(a) = anchor {
        if let Some(r) = beside(&a).into_iter().filter(|r| free(r)).min_by(|p, q| dist(p).total_cmp(&dist(q))) {
            return r;
        }
    }
    let mut best: Option<Rectangle<i32, Logical>> = None;
    for o in placed {
        for r in beside(o).into_iter().filter(|r| free(r)) {
            if best.is_none_or(|b| dist(&r) < dist(&b)) {
                best = Some(r);
            }
        }
    }
    // (nothing free beside any: right of everything)
    best.unwrap_or_else(|| {
        let right = placed.iter().map(|p| p.loc.x + p.size.w).max().unwrap_or(0);
        Rectangle::new((right + GAP, centred.loc.y).into(), size)
    })
}
