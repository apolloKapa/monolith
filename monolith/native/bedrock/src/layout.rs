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
    /// the window it's a dialog of: on the canvas it goes over that one's middle, and stays in
    /// front of it
    pub over: Option<u64>,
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
    /// the same, kept with `desk_rect` while Desktop mode is off
    pub desk_snap_kept: Option<(Size<i32, Logical>, crate::desk::Snap)>,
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
            over: None,
            minimized: false,
            fullscreen: false,
            maxed: None,
            want_size: false,
            natural: Size::from((0, 0)),
            desk_was: None,
            desk_wait: false,
            desk_rect: None,
            desk_snapped: None,
            desk_snap_kept: None,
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
                if wide(r.size) {
                    let (wa, at, wb) = parts(r.size.w, gap, *ratio);
                    a.place(Rectangle::new(r.loc, (wa, r.size.h).into()), gap, out);
                    b.place(Rectangle::new((r.loc.x + at, r.loc.y).into(), (wb, r.size.h).into()), gap, out);
                } else {
                    let (ha, at, hb) = parts(r.size.h, gap, *ratio);
                    a.place(Rectangle::new(r.loc, (r.size.w, ha).into()), gap, out);
                    b.place(Rectangle::new((r.loc.x, r.loc.y + at).into(), (r.size.w, hb).into()), gap, out);
                }
            }
        }
    }
}

/// a tile split side by side (else one over the other): a square one too
pub fn wide(s: Size<i32, Logical>) -> bool {
    s.w >= s.h
}

/// a length split in two: the first part, where the second starts and how long that is. The gap
/// gives way when there's little room, and neither part is ever nothing (many tiles deep, both
/// halves were no pixels wide (#832); with no room for two, they lie over each other)
fn parts(long: i32, gap: i32, ratio: f64) -> (i32, i32, i32) {
    let gap = gap.min(long / 4).max(0);
    let room = long - gap;
    let a = ((room as f64 * ratio).round() as i32).clamp(1, (room - 1).max(1));
    let at = (a + gap).min((long - 1).max(0));
    (a, at, (long - at).max(1))
}

#[derive(Clone, Debug, Default)]
pub struct Ws {
    pub wins: Vec<Win>,
    pub focus: Option<u64>,
    /// how far the Tiling strip is scrolled (px)
    pub scroll: f64,
    /// where the strip was when that window was maximised, for when it's back from it
    pub scroll_was: Option<(u64, f64)>,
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
    /// the window this workspace gives the keys to: the one it had, unless that one was minimised
    /// since or is gone (then the first one shown)
    pub fn shown_focus(&self) -> Option<u64> {
        self.focus.filter(|f| self.get(*f).is_some_and(|w| !w.minimized)).or_else(|| self.shown().next().map(|w| w.id))
    }
    /// the fullscreen windows shown here that cover window `id` (never `id` itself). One put away
    /// (minimised) covers nothing: it's left as it is, and comes back fullscreen (#967)
    pub fn full_over(&self, id: u64) -> Vec<u64> {
        self.shown().filter(|w| w.id != id && w.fullscreen).map(|w| w.id).collect()
    }
    /// Show Desktop toggled: everything shown put away, or what it put away brought back (true:
    /// brought back). Only the ones still put away by it come back: closed or brought back by
    /// hand since, they're out of its list; a list of only closed ones restored nothing and left
    /// new windows up (#242)
    pub fn show_desktop(&mut self) -> bool {
        let wins = &self.wins;
        self.hidden_by_desktop.retain(|id| wins.iter().any(|w| w.id == *id && w.minimized));
        if self.hidden_by_desktop.is_empty() {
            let ids: Vec<u64> = self.shown().map(|w| w.id).collect();
            for w in self.wins.iter_mut() {
                w.minimized = true;
            }
            self.hidden_by_desktop = ids;
            false
        } else {
            let ids = std::mem::take(&mut self.hidden_by_desktop);
            for w in self.wins.iter_mut().filter(|w| ids.contains(&w.id)) {
                w.minimized = false;
            }
            true
        }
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

    /// a tile taken to the start or the end of the strip, one place at a time (Tiling's tree with it)
    pub fn move_to_end(&mut self, id: u64, mode: Mode, last: bool) {
        loop {
            let l = self.tiled_ids(mode);
            let Some(i) = l.iter().position(|x| *x == id) else { return };
            let to = if last { i + 1 } else { i.wrapping_sub(1) };
            let Some(other) = l.get(to).copied() else { return };
            self.swap_tiles(id, other);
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
    /// the workspaces sliding by, while they do
    pub column: Option<crate::wm::Column>,
}

pub const WORKSPACES: usize = 10;

/// a screen that went (switched off, unplugged), as it was then: its windows go back there when
/// it comes on again
#[derive(Clone, Debug)]
pub struct Away {
    pub screen: Screen,
    /// Desktop mode was on
    pub desk: bool,
    /// the screen each window was put on meanwhile (moved by hand since, it stays where it is)
    pub put: std::collections::HashMap<u64, String>,
}

/// a screen that's back: its windows out of the ones they were put on, as they stood on their own.
/// One moved by hand since stays where it is. `desk`: Desktop mode is on or off as it was then
/// (else each keeps the place it has now)
pub fn give_back(others: &mut [Screen], away: Away, desk: bool) -> Screen {
    let Away { mut screen, put, .. } = away;
    for (k, ws) in screen.wss.iter_mut().enumerate() {
        ws.hidden_by_desktop.clear();
        for was in std::mem::take(&mut ws.wins) {
            let Some(there) = put.get(&was.id).and_then(|n| others.iter_mut().find(|s| s.name == *n)).map(|s| &mut s.wss[k]) else { continue };
            let Some(i) = there.wins.iter().position(|w| w.id == was.id) else { continue };
            let mut w = there.wins.remove(i);
            if desk {
                // (what was changed meanwhile stays: minimised, floating, fullscreen, maximised)
                w.float_rect = was.float_rect.or(w.float_rect);
                w.canvas = was.canvas;
                w.width = was.width;
                w.by_hand = was.by_hand;
                w.desk_snapped = was.desk_snapped;
                w.want_size = true;
            }
            // (put away by Show Desktop over there: its own list has it here)
            if let Some(h) = there.hidden_by_desktop.iter().position(|h| *h == w.id) {
                there.hidden_by_desktop.remove(h);
                ws.hidden_by_desktop.push(w.id);
            }
            if there.focus == Some(w.id) {
                let next = there.shown().next().map(|w| w.id);
                there.focus = next;
            }
            ws.wins.push(w);
        }
        ws.focus = ws.focus.filter(|f| ws.wins.iter().any(|w| w.id == *f));
    }
    screen
}

impl Screen {
    pub fn new(name: &str) -> Screen {
        Screen { name: name.to_string(), wss: vec![Ws::default(); WORKSPACES], active: 0, column: None }
    }
    pub fn ws(&self) -> &Ws {
        &self.wss[self.active]
    }
    pub fn ws_mut(&mut self) -> &mut Ws {
        &mut self.wss[self.active]
    }
    /// another's windows, each on its workspace, after those here
    pub fn take_in(&mut self, other: Screen) {
        for (ws, o) in self.wss.iter_mut().zip(other.wss) {
            ws.wins.extend(o.wins);
            ws.hidden_by_desktop.extend(o.hidden_by_desktop);
            ws.focus = ws.focus.or(o.focus);
        }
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
            // (a maximised one is a column as wide as the screen, and goes along with the strip, as
            // on niri. It was put over the whole workspace while the others slid on over it as if
            // it were still a half column: a browser that starts maximised stayed under the
            // terminals opened after it)
            let maxed = |w: &Win| w.maxed.is_some() && !w.fullscreen;
            let lone_w = ws.get(ids.first().copied().unwrap_or(0)).filter(|w| w.by_hand && w.width < 0.999 && !maxed(w)).map(|w| w.width);
            if n == 1 && lone_w.is_some() {
                // (alone but made narrower by hand: that width, in the middle, as niri's one column)
                let f = lone_w.unwrap_or(1.0).clamp(0.1, 1.0);
                let w = ((inner.size.w as f64) * f).round() as i32;
                let r = Rectangle::new((inner.loc.x + (inner.size.w - w) / 2, inner.loc.y).into(), (w, inner.size.h).into());
                out.push(Place { id: ids[0], rect: r, sized: true, tiled: true, above: false });
            } else if n == 1 {
                out.push(Place { id: ids[0], rect: inner, sized: true, tiled: true, above: false });
            } else if n > 1 {
                // (from edge to edge, each edge rounded: rounded one by one, two halves of an odd
                // width came a pixel too wide, and the strip moved with the focus (#913))
                let (mut widths, mut xs) = (Vec::with_capacity(n), Vec::with_capacity(n));
                let (mut upto, mut x) = (0.0f64, 0);
                for i in &ids {
                    upto += ws.get(*i).map_or(0.5, |w| if maxed(w) { 1.0 } else { w.width }).clamp(0.1, 1.0);
                    let next = ((inner.size.w + look.gap_in) as f64 * upto + 1e-6).round() as i32;
                    xs.push(x);
                    widths.push((next - x - look.gap_in).max(1));
                    x = next;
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
            let (focus, known) = (ws.focus, ws.wins.iter().filter(|w| !w.minimized && w.canvas.is_some()).map(|w| w.id).collect::<Vec<_>>());
            let anchor_rect = anchor.and_then(|a| ws.get(a)).and_then(|w| w.canvas);
            let there: Vec<(u64, Rectangle<i32, Logical>)> = ws.wins.iter().filter(|w| !w.minimized).filter_map(|w| w.canvas.map(|c| (w.id, c))).collect();
            for w in ws.wins.iter_mut().filter(|w| !w.minimized && w.canvas.is_none()) {
                let s = if w.natural.w > 0 && w.natural.h > 0 { w.natural } else { Size::from((area.size.w * 3 / 5, area.size.h * 3 / 5)) };
                // (a dialog: over the middle of the window it belongs to. Beside it, as any new
                // window, the view glided over to it and left its window half out of sight)
                let r = match w.over.and_then(|p| there.iter().find(|x| x.0 == p)) {
                    Some((_, p)) => Rectangle::new((p.loc.x + p.size.w / 2 - s.w / 2, p.loc.y + p.size.h / 2 - s.h / 2).into(), s),
                    None => free_spot(&placed, s, view, anchor_rect),
                };
                w.canvas = Some(r);
                w.guessed = !(w.natural.w > 0 && w.natural.h > 0);
                placed.push(r);
                // (one placed at a guess isn't gone after yet: it's placed again once it says its
                // size, a dialog over its window, and wm.rs moves the view then. The view set off
                // at once and had moved a little by the time a dialog was back over its window)
                // (nor after one that hasn't the keys: another has them, and it's in view)
                if !w.guessed && focus.is_none_or(|f| f == w.id || !known.contains(&f)) {
                    show = Some(r);
                }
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
        // (in Scrolling a tile's place is its column's)
        let col = if mode == Mode::Tiling && !w.floating { out.iter().find(|p| p.id == w.id).map(|p| p.rect) } else { None };
        out.retain(|p| p.id != w.id);
        out.push(Place { id: w.id, rect: col.unwrap_or(inner), sized: true, tiled: false, above: true });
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
/// `zoom`: what the Canvas is drawn at
pub fn neighbour(places: &[Place], from: u64, dir: Dir, mode: Mode, order: &[u64], zoom: f64) -> Option<u64> {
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
    // (on a zoomed Canvas the places are where they're drawn, the sizes the windows' own: the
    // middles came out far right and down of what's seen (#911). A maximised or fullscreen one is
    // drawn as big as it is)
    let mid = |p: &Place| {
        let z = if mode == Mode::Drift && !p.above { zoom } else { 1.0 };
        (p.rect.loc.x as f64 + p.rect.size.w as f64 * z / 2.0, p.rect.loc.y as f64 + p.rect.size.h as f64 * z / 2.0)
    };
    let (mx, my) = mid(places.iter().find(|p| p.id == from)?);
    places
        .iter()
        .filter(|p| p.id != from)
        .filter_map(|p| {
            let (x, y) = mid(p);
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
/// the canvas. `room`: the screen's usable part, which a floating one stays in reach of
pub fn move_window(ws: &mut Ws, mode: Mode, places: &[Place], id: u64, dir: Dir, room: Size<i32, Logical>) {
    match mode {
        Mode::Tiling => {
            // (a floating one moves 60 px, as in Hypr)
            if let Some(r) = ws.get_mut(id).filter(|w| w.floating).and_then(|w| w.float_rect.as_mut()) {
                r.loc = float_step(*r, dir, room);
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
                // (in Tiling's tree too, as a drag does: the other mode had the old order (#830))
                let other = ws.wins[j as usize].id;
                ws.swap_tiles(id, other);
            }
        }
        Mode::Hypr => {
            if ws.get(id).is_some_and(|w| w.floating) {
                if let Some(w) = ws.get_mut(id) {
                    if let Some(r) = &mut w.float_rect {
                        r.loc = float_step(*r, dir, room);
                    }
                }
                return;
            }
            let order = ws.tiled_ids(mode);
            // (with another tile of the tree only: a floating one has no place in it, and the
            // swap lost the tile's place and split (#146))
            let tiles: Vec<Place> = places.iter().filter(|p| p.id == id || order.contains(&p.id)).cloned().collect();
            if let Some(other) = neighbour(&tiles, id, dir, mode, &order, 1.0).filter(|o| order.contains(o)) {
                ws.swap_tiles(id, other);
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

/// a floating window moved 60 px by the keys: enough of it stays on the screen to take hold of
/// (pressed on and on, it went right off it (#831))
fn float_step(r: Rectangle<i32, Logical>, dir: Dir, room: Size<i32, Logical>) -> Point<i32, Logical> {
    const KEEP: i32 = 64;
    let (dx, dy) = dir_step(dir, 60);
    let (most_x, most_y) = ((room.w - KEEP).max(0), (room.h - KEEP).max(0));
    Point::from(((r.loc.x + dx).clamp((KEEP - r.size.w).min(0), most_x), (r.loc.y + dy).clamp(0, most_y)))
}

/// Alt+Tab's next one in `list` from place `at` (`d`: 1 on, -1 back), the ones gone since passed
/// over: from where the one picked was, if it's gone itself (it went back to the first (#847))
pub fn cycle_next(list: &mut Vec<u64>, at: usize, d: i32, there: impl Fn(u64) -> bool) -> Option<usize> {
    let before = list.iter().take(at).filter(|i| there(**i)).count() as i32;
    let here = list.get(at).is_some_and(|i| there(*i));
    list.retain(|i| there(*i));
    let n = list.len() as i32;
    (n > 0).then(|| (if here { before + d } else if d > 0 { before } else { before - 1 }).rem_euclid(n) as usize)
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
                // (maximised: from the whole width, and made narrower it isn't any longer. Its width
                // changed out of sight)
                if w.maxed.is_some() && d >= 0.0 { return; }
                let from = if w.maxed.take().is_some() || lone && !w.by_hand { 1.0 } else { w.width };
                w.width = (from + d).clamp(0.2, 1.0);
                w.by_hand = true;
            }
        }
        Mode::Hypr => {
            // (maximised: its split changed out of sight)
            if ws.get(id).is_some_and(|w| w.maxed.is_some()) { return; }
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

/// the same the other way
pub fn prev_width(w: f64) -> f64 {
    const STEPS: [f64; 4] = [1.0, 2.0 / 3.0, 0.5, 1.0 / 3.0];
    STEPS.iter().copied().find(|s| *s < w - 0.01).unwrap_or(STEPS[0])
}

/// the workspace a key names ("3", "next", "prev"), from 1, seen from the one shown (from 0): the
/// ends stay where they are
pub fn which_workspace(arg: &str, now: usize) -> Option<usize> {
    match arg {
        "next" => Some((now + 2).min(WORKSPACES)),
        "prev" | "previous" => Some(now.max(1)),
        n => n.parse().ok().filter(|n| (1..=WORKSPACES).contains(n)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_screen_that_is_back_gets_its_windows() {
        let mut own = Screen::new("B");
        for i in 1..=4 { own.wss[2].wins.push(Win::new(i)); }
        own.active = 2;
        own.wss[2].focus = Some(3);
        own.wss[2].wins[0].width = 0.3;
        // (3 closed meanwhile, 1 minimised, 2 moved by hand to another workspace; 9 is that screen's own)
        let mut a = Screen::new("A");
        for i in [9, 1, 4] { a.wss[2].wins.push(Win::new(i)); }
        a.wss[2].wins[1].minimized = true;
        a.wss[2].focus = Some(4);
        a.wss[0].wins.push(Win::new(2));
        let put = (1..=4).map(|i| (i, "A".to_string())).collect();
        let mut all = [a];
        let b = give_back(&mut all, Away { screen: own, desk: false, put }, true);
        let ids = |w: &Ws| w.wins.iter().map(|w| w.id).collect::<Vec<_>>();
        assert_eq!((ids(&b.wss[2]), ids(&all[0].wss[2]), ids(&all[0].wss[0])), (vec![1, 4], vec![9], vec![2]));
        assert_eq!((b.active, b.wss[2].wins[0].width, b.wss[2].wins[0].minimized), (2, 0.3, true));
        assert_eq!((b.wss[2].focus, all[0].wss[2].focus), (None, Some(9)));
    }

    /// A was off, B goes as A comes back: B's windows went to A, and stay there with A's own
    #[test]
    fn a_screen_back_as_another_goes_keeps_both_their_windows() {
        let mut own = Screen::new("A");
        for i in [1, 2] { own.wss[0].wins.push(Win::new(i)); }
        let mut now = Screen::new("A");
        for i in [7, 1, 2, 8] { now.wss[0].wins.push(Win::new(i)); }
        now.wss[3].wins.push(Win::new(9));
        now.wss[3].focus = Some(9);
        let put = [1, 2].map(|i| (i, "A".to_string())).into_iter().collect();
        let mut all = [now];
        let mut a = give_back(&mut all, Away { screen: own, desk: false, put }, true);
        let [had] = all;
        a.take_in(had);
        let ids = |w: &Ws| w.wins.iter().map(|w| w.id).collect::<Vec<_>>();
        assert_eq!((ids(&a.wss[0]), ids(&a.wss[3]), a.wss[3].focus), (vec![1, 2, 7, 8], vec![9], Some(9)));
    }

    #[test]
    fn keys_for_ends_widths_and_workspaces() {
        use super::*;
        let mut ws = Ws::default();
        for i in 1..=4 { ws.wins.push(Win::new(i)); }
        ws.wins[1].floating = true;
        ws.move_to_end(3, Mode::Tiling, false);
        assert_eq!(ws.tiled_ids(Mode::Tiling), [3, 1, 4]);
        ws.move_to_end(3, Mode::Tiling, true);
        assert_eq!(ws.tiled_ids(Mode::Tiling), [1, 4, 3]);
        // (a floating one isn't on the strip)
        ws.move_to_end(2, Mode::Tiling, true);
        assert_eq!(ws.tiled_ids(Mode::Tiling), [1, 4, 3]);
        assert_eq!((prev_width(0.5), prev_width(1.0 / 3.0), prev_width(1.0)), (1.0 / 3.0, 1.0, 2.0 / 3.0));
        assert_eq!((which_workspace("next", 0), which_workspace("prev", 0), which_workspace("next", WORKSPACES - 1), which_workspace("3", 7), which_workspace("0", 1)), (Some(2), Some(1), Some(WORKSPACES), Some(3), None));
    }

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

    /// what focusing a window does to its workspace (wm.rs wm_focus): shown again, out of Show
    /// Desktop's list (#394), the one with the keys
    fn bring_back(ws: &mut Ws, id: u64) {
        ws.get_mut(id).unwrap().minimized = false;
        ws.hidden_by_desktop.retain(|x| *x != id);
        ws.focus = Some(id);
    }

    /// the window that had the keys closed while Show Desktop had it put away: the one that comes
    /// back gets them (#965)
    #[test]
    fn show_desktop_gives_the_keys_to_a_window_that_is_left() {
        let mut ws = ws_with(2);
        assert!(!ws.show_desktop());
        assert!(ws.wins.iter().all(|w| w.minimized));
        assert_eq!(ws.shown_focus(), None);
        // (window 2 goes, as wm_remove takes it out: none shown beside it, no focus left)
        ws.wins.retain(|w| w.id != 2);
        ws.focus = None;
        assert!(ws.show_desktop());
        assert!(!ws.get(1).unwrap().minimized);
        assert_eq!(ws.shown_focus(), Some(1));
    }

    /// brought back from the taskbar and minimised again by hand, a window stays put away when
    /// Show Desktop brings the others back, and the keys go to one of those (#394, #966)
    #[test]
    fn show_desktop_leaves_a_window_minimised_by_hand_alone() {
        let mut ws = ws_with(2);
        ws.focus = Some(1);
        assert!(!ws.show_desktop());
        assert_eq!(ws.hidden_by_desktop, vec![1, 2]);
        bring_back(&mut ws, 1);
        assert_eq!(ws.hidden_by_desktop, vec![2]);
        ws.get_mut(1).unwrap().minimized = true;
        // (the workspace still names it as the one that had the keys)
        assert_eq!(ws.focus, Some(1));
        assert!(ws.show_desktop());
        assert!(ws.get(1).unwrap().minimized, "the one minimised by hand stays so");
        assert!(!ws.get(2).unwrap().minimized);
        assert_eq!(ws.shown_focus(), Some(2));
        // (and the next toggle puts away only what is shown)
        assert!(!ws.show_desktop());
        assert_eq!(ws.hidden_by_desktop, vec![2]);
    }

    /// Show Desktop twice is where it began: the same windows shown, the same one with the keys
    #[test]
    fn show_desktop_twice_changes_nothing() {
        let mut ws = ws_with(3);
        ws.focus = Some(2);
        ws.get_mut(3).unwrap().minimized = true;
        assert!(!ws.show_desktop());
        assert!(ws.show_desktop());
        assert_eq!(ws.wins.iter().map(|w| w.minimized).collect::<Vec<_>>(), vec![false, false, true]);
        assert_eq!(ws.shown_focus(), Some(2));
    }

    /// a fullscreen window that's minimised covers nothing: another window asked for leaves it
    /// fullscreen (#967); shown, it's in the way of the tile beside it (#964)
    #[test]
    fn only_a_shown_fullscreen_window_is_in_the_way() {
        let mut ws = ws_with(2);
        ws.get_mut(1).unwrap().fullscreen = true;
        assert_eq!(ws.full_over(2), vec![1]);
        assert!(ws.full_over(1).is_empty(), "never in its own way");
        // (the tile the focus key goes to from the fullscreen one is behind it)
        let p = arrange(&mut ws, Mode::Tiling, area(), area(), LOOK);
        let order = ws.tiled_ids(Mode::Tiling);
        let to = neighbour(&p, 1, Dir::Right, Mode::Tiling, &order, 1.0);
        assert_eq!(to, Some(2));
        assert_eq!(ws.full_over(to.unwrap()), vec![1]);
        ws.get_mut(1).unwrap().minimized = true;
        assert!(ws.full_over(2).is_empty());
        assert!(ws.get(1).unwrap().fullscreen, "still fullscreen for when it comes back");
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

    /// a maximised window is a column as wide as the screen: the strip takes it along
    #[test]
    fn a_maximised_column_goes_along_with_the_strip() {
        let mut ws = ws_with(1);
        ws.wins[0].maxed = Some((800, 600).into());
        let at = |ws: &mut Ws, id: u64| arrange(ws, Mode::Tiling, area(), area(), Look { gap_out: 6, gap_in: 6, border: 1 }).into_iter().find(|p| p.id == id).unwrap().rect;
        let whole = at(&mut ws, 1);
        // (alone and once made narrower by hand: maximised is still the whole width)
        ws.wins[0].by_hand = true;
        ws.wins[0].width = 0.3;
        assert_eq!(at(&mut ws, 1), whole);
        for id in 2..=3 {
            ws.wins.push(Win::new(id));
            ws.focus = Some(id);
            let (z, t) = (at(&mut ws, 1), at(&mut ws, 2));
            assert_eq!(z.size, whole.size, "still maximised");
            assert_eq!(z.loc.x + z.size.w + 6, t.loc.x, "never under the next column");
        }
        assert!(!at(&mut ws, 1).overlaps(area()), "two half columns fill the screen: it's off it");
        ws.focus = Some(1);
        assert_eq!(at(&mut ws, 1), whole, "gone back to, it fills the screen again");
        // (made wider: nothing; narrower: from the whole width, and not maximised any longer)
        resize(&mut ws, Mode::Tiling, 1, 0.1);
        assert!(ws.wins[0].maxed.is_some());
        resize(&mut ws, Mode::Tiling, 1, -0.1);
        assert!(ws.wins[0].maxed.is_none() && (ws.wins[0].width - 0.9).abs() < 1e-9);
    }

    /// a floating window between two tiles takes no part in a move (#24), and focusing it leaves
    /// the strip where it was (#145)
    #[test]
    fn floats_stay_out_of_the_strip() {
        let mut ws = ws_with(3);
        ws.get_mut(2).unwrap().floating = true;
        move_window(&mut ws, Mode::Tiling, &[], 1, Dir::Right, area().size);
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
        move_window(&mut ws, Mode::Tiling, &p, 3, Dir::Left, area().size);
        assert_eq!(ws.wins.iter().map(|w| w.id).collect::<Vec<_>>(), vec![1, 3, 2]);
    }

    #[test]
    fn neighbours_are_found_by_direction() {
        let mut ws = ws_with(2);
        let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
        assert_eq!(neighbour(&p, 1, Dir::Right, Mode::Hypr, &[], 1.0), Some(2));
        assert_eq!(neighbour(&p, 1, Dir::Left, Mode::Hypr, &[], 1.0), None);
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

    /// (#830)
    #[test]
    fn a_keyboard_swap_holds_in_both_layouts() {
        for (one, two) in [(Mode::Hypr, Mode::Tiling), (Mode::Tiling, Mode::Hypr)] {
            let mut ws = ws_with(2);
            arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
            let p = arrange(&mut ws, one, area(), area(), LOOK);
            move_window(&mut ws, one, &p, 1, Dir::Right, area().size);
            for m in [one, two] {
                let p = arrange(&mut ws, m, area(), area(), LOOK);
                let x = |id: u64| p.iter().find(|p| p.id == id).unwrap().rect.loc.x;
                assert!(x(2) < x(1), "{one:?} then {m:?}");
            }
        }
    }

    /// (#831)
    #[test]
    fn a_float_stays_in_reach_of_the_mouse() {
        for mode in [Mode::Tiling, Mode::Hypr] {
            for dir in [Dir::Left, Dir::Right, Dir::Up, Dir::Down] {
                let mut ws = ws_with(1);
                let w = ws.get_mut(1).unwrap();
                w.floating = true;
                w.float_rect = Some(Rectangle::new((200, 100).into(), (600, 400).into()));
                for _ in 0..60 {
                    move_window(&mut ws, mode, &[], 1, dir, area().size);
                }
                let r = ws.get(1).unwrap().float_rect.unwrap();
                let seen = r.intersection(area()).unwrap();
                assert!(seen.size.w >= 64 && seen.size.h >= 64 && r.loc.y >= 0, "{mode:?} {dir:?} {r:?}");
            }
        }
    }

    /// (#832, #912: a square tile splits side by side)
    #[test]
    fn tiles_never_shrink_to_nothing() {
        let mut ws = Ws::default();
        for i in 1..=20 {
            ws.wins.push(Win::new(i));
            let p = arrange(&mut ws, Mode::Hypr, area(), area(), LOOK);
            ws.focus = Some(i);
            assert!(p.iter().all(|p| p.rect.size.w > 0 && p.rect.size.h > 0), "{i}: {p:?}");
        }
        assert_eq!(parts(1000, 10, 0.5), (495, 505, 495));
        assert_eq!(parts(1, 10, 0.5), (1, 0, 1));
        assert!(wide((300, 300).into()) && !wide((299, 300).into()));
    }

    /// (#913)
    #[test]
    fn columns_fill_an_odd_width_exactly() {
        for w in [1899, 1900, 1901, 2533] {
            for (n, f) in [(2u64, 0.5), (3, 1.0 / 3.0)] {
                let a = Rectangle::new((0, 0).into(), (w, 600).into());
                let mut ws = ws_with(n);
                ws.wins.iter_mut().for_each(|w| w.width = f);
                for i in 1..=n {
                    ws.focus = Some(i);
                    let p = arrange(&mut ws, Mode::Tiling, a, a, Look { gap_in: 6, gap_out: 0, border: 2 });
                    let last = p.last().unwrap().rect;
                    assert_eq!((p[0].rect.loc.x, last.loc.x + last.size.w, ws.scroll as i32), (0, w, 0), "{w} / {n}");
                }
            }
        }
    }

    /// (#911)
    #[test]
    fn a_zoomed_canvas_is_walked_as_it_is_seen() {
        let at = |id: u64, x: i32, y: i32, w: i32| Place { id, rect: Rectangle::new((x, y).into(), (w, 200).into()), sized: false, tiled: false, above: false };
        let p = [at(1, 0, 0, 1000), at(2, 300, 150, 100)];
        assert_eq!(neighbour(&p, 1, Dir::Right, Mode::Drift, &[], 0.5), Some(2));
        assert_eq!(neighbour(&p, 2, Dir::Left, Mode::Drift, &[], 0.5), Some(1));
        assert_eq!(neighbour(&p, 1, Dir::Right, Mode::Drift, &[], 1.0), None);
    }

    /// (#847)
    #[test]
    fn alt_tab_goes_on_from_a_window_that_closed() {
        let all = || vec![1u64, 2, 3];
        let (mut l, mut back) = (all(), all());
        assert_eq!(cycle_next(&mut l, 1, 1, |i| i != 2).map(|k| l[k]), Some(3));
        assert_eq!(cycle_next(&mut back, 1, -1, |i| i != 2).map(|k| back[k]), Some(1));
        let mut l = all();
        assert_eq!(cycle_next(&mut l, 1, 1, |_| true).map(|k| l[k]), Some(3));
        assert_eq!(cycle_next(&mut l, 2, 1, |i| i != 3).map(|k| l[k]), Some(1));
        assert_eq!(cycle_next(&mut all(), 0, 1, |_| false), None);
    }

    #[test]
    fn column_widths_go_round() {
        assert!((next_width(0.5) - 2.0 / 3.0).abs() < 1e-9);
        assert!((next_width(1.0) - 1.0 / 3.0).abs() < 1e-9);
    }
}

/// as far as the canvas goes, each way
pub const CANVAS_FAR: f64 = 10_000_000.0;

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
    // (a view moved absurdly far by a script: no sums past what a number holds)
    let far = |v: f64| v.clamp(-CANVAS_FAR, CANVAS_FAR);
    let mid = (far(view.loc.x + view.size.w / 2.0), far(view.loc.y + view.size.h / 2.0));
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
