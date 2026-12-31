//! Your desktop as the menu: over the screen in use, a label on each piece of it (the bar, the
//! dock, your widgets, windows…) where it really is, and the other parts of Settings down one side.
//! What's pressed opens Settings there. deskmapwin.rs has its window; this draws it and knows
//! what's where.

use smithay_client_toolkit::seat::keyboard::Keysym as K;
use tiny_skia::{Color, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::{lerp, mid as id, Painter, OUT_BACK, OUT_CUBIC};
use crate::prefs::{alpha, boxed, Prefs};

/// x, y, wide, tall
pub type Box4 = (f32, f32, f32, f32);

/// what's on the screen (logical), as the shell knows it
#[derive(Default, Clone, Debug)]
pub struct Seen {
    pub size: (f32, f32),
    /// the bar and the dock: where they are now (None: off, or away), and the edge they're at
    pub bar: Option<Box4>, pub bar_edge: String, pub bar_off: bool,
    pub dock: Option<Box4>, pub dock_edge: String, pub dock_off: bool,
    pub minis: Vec<Box4>, pub widgets: Vec<Box4>,
    /// back to front
    pub windows: Vec<Box4>,
    /// where notifications come ("top-right")
    pub notes: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What { Bar, Dock, Minis, Menus, Windows, Widgets, Notes, Wall, Part(usize) }

/// one thing to press: what it is, its page, its label's place (none: only its boxes are pressed)
pub struct Piece { pub what: What, pub tab: &'static str, pub icon: &'static str, pub name: &'static str, pub note: &'static str, pub pill: Box4, pub boxes: Vec<Box4> }

pub enum Act { None, Close, /// a page, and the setting on it
    Go(&'static str, Option<&'static str>) }

pub struct Map {
    pub seen: Seen, pub pieces: Vec<Piece>,
    /// the strip of the other parts: its box, and how tall one of them is
    rail: Box4, cell: f32, find: Box4,
    pub on: Option<usize>, pub q: String, found: Vec<(&'static str, &'static str, String)>, pub fat: usize,
    list: Vec<(Box4, usize)>,
    pub motion: crate::draw::Motion, laid: bool,
}

const PILL: f32 = 36.0;
const RAIL: f32 = 52.0;

fn meet(a: &Box4, b: &Box4, gap: f32) -> bool { a.0 < b.0 + b.2 + gap && a.0 + a.2 + gap > b.0 && a.1 < b.1 + b.3 + gap && a.1 + a.3 + gap > b.1 }
fn inside(a: &Box4, x: f32, y: f32) -> bool { x >= a.0 && x < a.0 + a.2 && y >= a.1 && y < a.1 + a.3 }
fn covered(w: &Box4, by: &[Box4]) -> bool { let (x, y) = (w.0 + w.2 / 2.0, w.1 + w.3 / 2.0); by.iter().any(|b| inside(b, x, y)) }

/// the first of these places where a label `w` wide is on the screen and over nothing taken; none:
/// the first free one looked for down the screen's left side
fn settle(tries: &[(f32, f32)], w: f32, size: (f32, f32), taken: &[Box4]) -> Box4 {
    let fits = |x: f32, y: f32| -> Option<Box4> {
        let b = (x.clamp(8.0, (size.0 - w - 8.0).max(8.0)), y.clamp(8.0, (size.1 - PILL - 8.0).max(8.0)), w, PILL);
        (!taken.iter().any(|t| meet(&b, t, 6.0))).then_some(b)
    };
    tries.iter().find_map(|t| fits(t.0, t.1))
        .or_else(|| (0..60).find_map(|k| fits(20.0 + (k / 15) as f32 * 200.0, 60.0 + (k % 15) as f32 * 46.0)))
        .unwrap_or((tries.first().map_or(20.0, |t| t.0).clamp(8.0, (size.0 - w - 8.0).max(8.0)), tries.first().map_or(60.0, |t| t.1).clamp(8.0, (size.1 - PILL - 8.0).max(8.0)), w, PILL))
}
/// the places beside a piece at an edge of the screen, along it from its start
fn beside(b: &Box4, edge: &str) -> Vec<(f32, f32)> {
    let along = |k: f32| match edge {
        "top" => (b.0 + b.2 * k, b.1 + b.3 + 10.0),
        "left" => (b.0 + b.2 + 10.0, b.1 + b.3 * k),
        "right" => (b.0 - 10.0 - 130.0, b.1 + b.3 * k),
        _ => (b.0 + b.2 * k, b.1 - PILL - 10.0),
    };
    [0.12, 0.2, 0.3, 0.42, 0.55, 0.68, 0.8, 0.02].into_iter().map(along).collect()
}
/// a piece that's off or away: a place along its edge
fn at_edge(edge: &str, size: (f32, f32), w: f32) -> Vec<(f32, f32)> {
    [0.5, 0.38, 0.62, 0.26, 0.74].into_iter().map(|k| match edge {
        "top" => (size.0 * k - w / 2.0, 14.0), "left" => (14.0, size.1 * k - PILL / 2.0), "right" => (size.0 - w - 14.0, size.1 * k - PILL / 2.0),
        _ => (size.0 * k - w / 2.0, size.1 - PILL - 14.0),
    }).collect()
}

impl Map {
    /// how far down its search field goes (nothing till it's laid out)
    pub fn find_low(&self) -> i32 { (self.find.1 + self.find.3).ceil() as i32 }
    pub fn new(seen: Seen) -> Map {
        Map { seen, pieces: Vec::new(), rail: (0.0, 0.0, 0.0, 0.0), cell: 43.0, find: (0.0, 0.0, 0.0, 0.0), on: None, q: String::new(), found: Vec::new(), fat: 0, list: Vec::new(), motion: Default::default(), laid: false }
    }

    /// where everything goes, once (its words measured with the font in use)
    fn lay(&mut self, p: &mut Painter) {
        let n = self.seen.clone();
        let (w, h) = n.size;
        self.pieces.clear();
        let cats = crate::prefs::cats_now();
        const HERE: [&str; 7] = ["bar", "dock", "menus", "desktop", "windows", "wallpaper", "alerts"];
        let rest: Vec<usize> = (0..cats.len()).filter(|k| !HERE.contains(&cats[*k].id)).collect();
        // what no label goes over: the bar, the dock, the mini bars
        let mut taken: Vec<Box4> = n.bar.iter().chain(n.dock.iter()).chain(n.minis.iter()).copied().collect();
        // the search, under what's at the top there
        let fw = 320.0f32.min(w - 40.0);
        let mut fy = 20.0;
        for _ in 0..4 { let f = ((w - fw) / 2.0, fy, fw, 42.0); match taken.iter().find(|t| meet(&f, t, 8.0)) { Some(t) => fy = t.1 + t.3 + 14.0, None => break } }
        self.find = ((w - fw) / 2.0, if fy > h * 0.4 { 20.0 } else { fy }, fw, 42.0);
        taken.push(self.find);
        // the other parts, down the right side (or the left, with a bar or a dock standing at the right)
        let tall = |b: &Option<Box4>| b.is_some_and(|b| b.3 > b.2 && b.0 > w / 2.0);
        let left = tall(&n.bar) || tall(&n.dock);
        let (mut top, mut foot) = (14.0f32, h - 14.0);
        for b in &taken { if b.2 >= b.3 && (if left { b.0 < RAIL + 24.0 } else { b.0 + b.2 > w - RAIL - 24.0 }) { if b.1 < h / 2.0 { top = top.max(b.1 + b.3 + 12.0); } else { foot = foot.min(b.1 - 12.0); } } }
        self.cell = ((foot - top - 12.0) / rest.len().max(1) as f32).clamp(24.0, 43.0);
        let rh = self.cell * rest.len() as f32 + 12.0;
        self.rail = (if left { 12.0 } else { w - RAIL - 12.0 }, top + ((foot - top - rh) / 2.0).max(0.0), RAIL, rh);
        taken.push(self.rail);

        let label = |p: &mut Painter, name: &str, note: &str| 11.0 + 17.0 + 8.0 + p.width_k(name, 13.0, 3) + if note.is_empty() { 0.0 } else { 7.0 + p.width_k(note, 12.0, 0) } + 15.0;
        let mut put = |p: &mut Painter, me: &mut Vec<Piece>, what: What, tab: &'static str, icon: &'static str, name: &'static str, note: &'static str, tries: &dyn Fn(f32) -> Vec<(f32, f32)>, boxes: Vec<Box4>| {
            let lw = label(p, name, note);
            let pill = settle(&tries(lw), lw, n.size, &taken);
            taken.push(pill);
            me.push(Piece { what, tab, icon, name, note, pill, boxes });
        };
        let me = &mut self.pieces;
        let gone = |off: bool| if off { "off" } else { "hidden now" };
        match n.bar {
            Some(b) => put(p, me, What::Bar, "bar", "toolbar", "Bar", "", &|_| beside(&b, &n.bar_edge), vec![b]),
            None => put(p, me, What::Bar, "bar", "toolbar", "Bar", gone(n.bar_off), &|w| at_edge(&n.bar_edge, n.size, w), Vec::new()),
        }
        match n.dock {
            // (at the end of it, as there's room there; else over it)
            Some(b) => put(p, me, What::Dock, "dock", "dock_to_bottom", "Dock", "", &|w| {
                let mut l = match n.dock_edge.as_str() { "left" | "right" => vec![(b.0 + (b.2 - w) / 2.0, b.1 + b.3 + 14.0), (b.0 + (b.2 - w) / 2.0, b.1 - PILL - 14.0)], _ => vec![(b.0 + b.2 + 16.0, b.1 + (b.3 - PILL) / 2.0), (b.0 - w - 16.0, b.1 + (b.3 - PILL) / 2.0)] };
                l.retain(|t| t.0 >= 8.0 && t.0 + w <= n.size.0 - 8.0 && t.1 >= 8.0 && t.1 + PILL <= n.size.1 - 8.0);
                l.extend(beside(&b, &n.dock_edge)); l
            }, vec![b]),
            None => put(p, me, What::Dock, "dock", "dock_to_bottom", "Dock", gone(n.dock_off), &|w| at_edge(&n.dock_edge, n.size, w), Vec::new()),
        }
        if let Some(b) = n.minis.first().copied() {
            put(p, me, What::Minis, "minibars", "splitscreen", "Mini bars", "", &|w| if b.2 >= b.3 { let (up, down) = ((b.0 + (b.2 - w) / 2.0, b.1 - PILL - 10.0), (b.0 + (b.2 - w) / 2.0, b.1 + b.3 + 10.0)); if b.1 > n.size.1 / 2.0 { vec![up, down] } else { vec![down, up] } } else { vec![(b.0 + b.2 + 10.0, b.1 + b.3 / 2.0), (b.0 - w - 10.0, b.1 + b.3 / 2.0)] }, n.minis.clone());
        }
        // (a widget behind a window can't be seen: it's a window's place)
        let seen: Vec<Box4> = n.widgets.iter().filter(|b| !covered(b, &n.windows)).copied().collect();
        match seen.first().copied() {
            Some(b) => put(p, me, What::Widgets, "desktop", "widgets", "Widgets", "", &|w| {
                let mut l = Vec::new();
                for b in std::iter::once(&b).chain(seen.iter().skip(1)) { l.extend([(b.0 + (b.2 - w) / 2.0, b.1 - PILL - 8.0), (b.0 + (b.2 - w) / 2.0, b.1 + b.3 + 8.0), (b.0 + b.2 - w, b.1 - PILL / 2.0)]); }
                l.retain(|t| t.1 >= 8.0 && t.1 + PILL <= n.size.1 - 8.0); l.push((b.0 + 10.0, b.1 + 10.0)); l
            }, seen.clone()),
            None => put(p, me, What::Widgets, "desktop", "widgets", "Widgets", "", &|w| vec![(n.size.0 * 0.74, n.size.1 * 0.3), (n.size.0 * 0.6 - w, n.size.1 * 0.3), (n.size.0 * 0.74, n.size.1 * 0.42)], Vec::new()),
        }
        let front = n.windows.last().copied();
        put(p, me, What::Windows, "windows", "select_window", "Windows", "", &|w| match front {
            Some(b) => vec![(b.0 + 26.0, b.1 + b.3 - PILL - 14.0), (b.0 + b.2 - w - 26.0, b.1 + b.3 - PILL - 14.0), (b.0 + 26.0, b.1 + 14.0), (b.0 + (b.2 - w) / 2.0, b.1 + b.3 / 2.0)],
            None => vec![((n.size.0 - w) / 2.0, n.size.1 * 0.5), (n.size.0 * 0.3, n.size.1 * 0.5)],
        }, n.windows.clone());
        put(p, me, What::Notes, "notifications", "notifications", "Notifications", "", &|w| {
            let x = if n.notes.contains("left") { 24.0 } else if n.notes.contains("right") { n.size.0 - w - if left { 24.0 } else { RAIL + 30.0 } } else { (n.size.0 - w) / 2.0 };
            let up = n.notes.contains("bottom");
            (0..7).map(|k| (x, if up { n.size.1 - 70.0 - k as f32 * 46.0 } else { 70.0 + k as f32 * 46.0 })).collect()
        }, Vec::new());
        let wx = if left { RAIL + 40.0 } else { 34.0 };
        put(p, me, What::Menus, "menus", "apps", "Menus", "", &|_| [0.42, 0.5, 0.34, 0.58, 0.26].into_iter().map(|k| (wx, n.size.1 * k)).collect(), Vec::new());
        put(p, me, What::Wall, "wallpaper", "wallpaper", "Wallpaper", "", &|_| [0.8, 0.74, 0.68, 0.86, 0.62].into_iter().map(|k| (wx + 20.0, n.size.1 * k)).collect(), Vec::new());
        for (i, k) in rest.into_iter().enumerate() {
            let c = &cats[k];
            me.push(Piece { what: What::Part(k), tab: c.tabs[0].0, icon: c.icon, name: c.title, note: "", pill: (self.rail.0 + 6.0, self.rail.1 + 6.0 + i as f32 * self.cell, RAIL - 12.0, self.cell - 3.0), boxes: Vec::new() });
        }
        self.laid = true;
    }

    /// what's under the pointer: a label, then the piece itself (what's in front first)
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(i) = self.pieces.iter().position(|q| inside(&q.pill, x, y)) { return Some(i); }
        [What::Bar, What::Dock, What::Minis, What::Windows, What::Widgets].into_iter().find_map(|w| self.pieces.iter().position(|q| q.what == w && q.boxes.iter().any(|b| inside(b, x, y))))
    }
    pub fn hand(&self, x: f32, y: f32) -> bool { self.list.iter().any(|l| inside(&l.0, x, y)) || inside(&self.find, x, y) || (!self.over_list(x, y) && self.at(x, y).is_some()) }
    pub fn text(&self, x: f32, y: f32) -> bool { inside(&self.find, x, y) }
    /// the found settings are over what's under them
    fn over_list(&self, x: f32, y: f32) -> bool { !self.q.is_empty() && x >= self.find.0 && x < self.find.0 + self.find.2 && y >= self.find.1 && y < self.find.1 + self.find.3 + 12.0 + self.found.len().max(1) as f32 * 46.0 }

    pub fn motion(&mut self, x: f32, y: f32) -> bool {
        if let Some(l) = self.list.iter().find(|l| inside(&l.0, x, y)) { let was = self.fat; self.fat = l.1; return was != self.fat; }
        let on = if self.over_list(x, y) || inside(&self.find, x, y) { None } else { self.at(x, y) };
        std::mem::replace(&mut self.on, on) != on
    }
    pub fn press(&mut self, x: f32, y: f32) -> Act {
        if let Some(l) = self.list.iter().find(|l| inside(&l.0, x, y)) { return self.found.get(l.1).map_or(Act::None, |f| Act::Go(f.0, Some(f.1))); }
        if inside(&self.find, x, y) || self.over_list(x, y) { return Act::None; }
        // (beside everything: the desktop itself, put away as a menu is)
        self.at(x, y).map_or(Act::Close, |i| Act::Go(self.pieces[i].tab, None))
    }

    fn look_for(&mut self) {
        self.fat = 0;
        if !self.q.is_empty() { self.on = None; }
        self.found = Prefs::looked_up(&self.q);
        self.found.truncate(((self.seen.size.1 - self.find.1 - 80.0) / 46.0).clamp(1.0, 8.0) as usize);
    }

    pub fn key(&mut self, k: K, said: Option<&str>, ctrl: bool, shift: bool) -> Act {
        // (the search, as any field: selected, copied, pasted, a word at a time)
        if !self.q.is_empty() && !matches!(k, K::Escape) || k == K::XF86_Paste || ctrl && matches!(crate::typed::latin(k), K::v | K::V) || shift && k == K::Insert {
            match crate::typed::edit(&mut self.q, k, said, ctrl, shift, None, 60) {
                crate::typed::Edit::Changed => { self.look_for(); return Act::None; }
                crate::typed::Edit::Handled => return Act::None,
                crate::typed::Edit::None => {}
            }
        }
        match k {
            K::Escape if !self.q.is_empty() => { crate::typed::unselect(); self.q.clear(); self.look_for(); }
            K::Escape => return Act::Close,
            K::Return | K::KP_Enter => return if !self.q.is_empty() { self.found.get(self.fat).map_or(Act::None, |f| Act::Go(f.0, Some(f.1))) } else { self.on.and_then(|i| self.pieces.get(i)).map_or(Act::None, |q| Act::Go(q.tab, None)) },
            K::Up | K::Down | K::Tab | K::ISO_Left_Tab if !self.q.is_empty() => {
                let n = self.found.len().max(1);
                self.fat = if k == K::Up || k == K::ISO_Left_Tab || (k == K::Tab && shift) { (self.fat + n - 1) % n } else { (self.fat + 1) % n };
            }
            K::Tab | K::ISO_Left_Tab => {
                let n = self.pieces.len().max(1);
                let back = k == K::ISO_Left_Tab || shift;
                self.on = Some(match self.on { None => if back { n - 1 } else { 0 }, Some(i) => if back { (i + n - 1) % n } else { (i + 1) % n } });
            }
            K::Left | K::Right if !self.q.is_empty() => {}
            K::Left | K::Right | K::Up | K::Down => self.on = Some(self.toward(match k { K::Left => (-1.0, 0.0), K::Right => (1.0, 0.0), K::Up => (0.0, -1.0), _ => (0.0, 1.0) })),
            _ => if let Some(t) = said.filter(|t| !ctrl && !t.is_empty() && !t.chars().any(|c| c.is_control())) {
                if t.trim().is_empty() { return if t == " " { self.key(K::Return, None, false, false) } else { Act::None }; }
                crate::typed::insert(&mut self.q, t, 60); self.look_for();
            },
        }
        Act::None
    }
    /// the nearest label that way (none there: it stays)
    fn toward(&self, d: (f32, f32)) -> usize {
        let mid = |b: &Box4| (b.0 + b.2 / 2.0, b.1 + b.3 / 2.0);
        let Some(i) = self.on else { return 0 };
        let a = mid(&self.pieces[i].pill);
        let score = |j: usize| -> Option<f32> {
            let b = mid(&self.pieces[j].pill);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let (on, off) = (dx * d.0 + dy * d.1, (dx * d.1 + dy * d.0).abs());
            (j != i && on > 4.0).then_some(on + off * 2.2)
        };
        (0..self.pieces.len()).filter_map(|j| Some((score(j)?, j))).min_by(|x, y| x.0.total_cmp(&y.0)).map_or(i, |x| x.1)
    }

    /// `k`: how far it's in (0..1)
    pub fn paint(&mut self, p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, k: f32) {
        if !self.laid { self.lay(p); }
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
        let pm = &mut pm;
        self.motion.moving = false;
        self.list.clear();
        let c = p.colors.clone();
        let (text, sub, accent, on_accent) = (c.text, crate::prefrail::dim(&c), c.accent, c.m("on_primary", (0, 0, 0), 1.0));
        // (the desktop a little darker: enough to tell it's being looked at, all of it still seen)
        pm.fill(Color::from_rgba8(8, 8, 10, (80.0 * k) as u8));
        let mut ground = c.m("surface", (19, 19, 19), 1.0);
        ground.set_alpha((0.86 + 0.14 * c.see) * k);
        let (ow, oc) = crate::draw::outline(text, accent);
        let (ow, oc) = if ow > 0.0 { (ow, oc) } else { (1.0, lerp(c.m("surface_container_highest", (42, 42, 42), 1.0), sub, 0.35)) };

        // the rings: round the piece pointed at, 5 away from it
        for (i, q) in self.pieces.iter().enumerate() {
            let rk = self.motion.to(id("mapring", i), (self.on == Some(i)) as u8 as f32, 170.0, OUT_CUBIC) * k;
            if rk < 0.004 { continue; }
            if q.what == What::Wall { let m = 6.0; Painter::ring_plain(pm, m * s, m * s, (self.seen.size.0 - 2.0 * m) * s, (self.seen.size.1 - 2.0 * m) * s, 18.0 * s, 3.0 * s, alpha(Color::WHITE, rk)); }
            for b in &q.boxes {
                let g = 5.0 + 5.0 * (1.0 - rk);
                let (x, y) = ((b.0 - g).max(1.5), (b.1 - g).max(1.5));
                let (x2, y2) = ((b.0 + b.2 + g).min(self.seen.size.0 - 1.5), (b.1 + b.3 + g).min(self.seen.size.1 - 1.5));
                let r = if q.what == What::Windows { 16.0 } else { (b.2.min(b.3) / 2.0).min(22.0) + 5.0 };
                Painter::ring_plain(pm, x * s, y * s, (x2 - x) * s, (y2 - y) * s, r * s, 3.0 * s, alpha(Color::WHITE, rk));
            }
        }

        // the other parts
        let r = self.rail;
        boxed(pm, r.0, r.1, r.2, r.3, 18.0, ground, ow, alpha(oc, k), s);
        let left = r.0 < self.seen.size.0 / 2.0;
        for i in 0..self.pieces.len() {
            let q = &self.pieces[i];
            let on = self.motion.to(id("mapon", i), (self.on == Some(i)) as u8 as f32, 160.0, OUT_CUBIC);
            let b = q.pill;
            if let What::Part(_) = q.what {
                if on > 0.004 { Painter::pill(pm, b.0 * s, b.1 * s, b.2 * s, b.3 * s, 12.0 * s, alpha(accent, on * k)); }
                glyph_f(p, pm, q.icon, b.0 + b.2 / 2.0, b.1 + b.3 / 2.0, (18.0 + on).min(self.cell - 8.0), alpha(lerp(text, on_accent, on), k), s, false);
                continue;
            }
            // (they come in one after the other, a moment apart)
            let up = self.motion.arrive(id("mapin", i), 0.0, 1.0, i as f32 * 18.0, 260.0, OUT_BACK);
            let y = b.1 + 10.0 * (1.0 - up);
            let k = k * up.clamp(0.0, 1.0);
            let mut g = ground; g.set_alpha((0.86 + 0.14 * c.see) * k);
            boxed(pm, b.0, y, b.2, b.3, 18.0, lerp(g, alpha(accent, k), on), ow, alpha(lerp(oc, accent, on), k), s);
            glyph_f(p, pm, q.icon, b.0 + 11.0 + 8.5, y + b.3 / 2.0, 17.0, alpha(lerp(text, on_accent, on), k), s, false);
            let e = p.text_k(pm, q.name, (b.0 + 36.0) * s, (y + b.3 / 2.0) * s, 13.0 * s, alpha(lerp(text, on_accent, on), k), if on > 0.5 { 3 } else { 0 }) / s;
            if !q.note.is_empty() { p.text_k(pm, q.note, (e + 7.0) * s, (y + b.3 / 2.0) * s, 12.0 * s, alpha(lerp(sub, on_accent, on), k), 0); }
        }
        // (the name of the one pointed at, beside the strip)
        if let Some(q) = self.on.and_then(|i| self.pieces.get(i)).filter(|q| matches!(q.what, What::Part(_))) {
            let tw = p.width_k(q.name, 13.0 * s, 3) / s + 26.0;
            let (x, y) = (if left { r.0 + r.2 + 10.0 } else { r.0 - 10.0 - tw }, q.pill.1 + (q.pill.3 - 32.0) / 2.0);
            boxed(pm, x, y, tw, 32.0, 16.0, ground, ow, alpha(oc, k), s);
            p.text_k(pm, q.name, (x + 13.0) * s, (y + 16.0) * s, 13.0 * s, alpha(text, k), 3);
        }

        // the search, and what it found
        let f = self.find;
        let typing = !self.q.is_empty();
        boxed(pm, f.0, f.1, f.2, f.3, 21.0, ground, if typing { ow.max(2.0) } else { ow }, alpha(if typing { accent } else { oc }, k), s);
        glyph_f(p, pm, "search", f.0 + 22.0, f.1 + f.3 / 2.0, 17.0, alpha(if typing { accent } else { sub }, k), s, false);
        let (tx, tm, room) = ((f.0 + 42.0) * s, (f.1 + f.3 / 2.0) * s, (f.2 - 62.0) * s);
        let e = if typing { p.typed_in(pm, crate::draw::mid("typed-map", 0), &self.q, tx, tm, 13.5 * s, room, alpha(text, k), 0, false) }
            else { let said = p.fit("Search settings", 13.5 * s, 0, room); p.text_k(pm, &said, tx, tm, 13.5 * s, alpha(sub, k), 0) } / s;
        if typing {
            Painter::pill(pm, (e + 1.5) * s, (f.1 + 12.0) * s, 1.5 * s, 18.0 * s, 0.0, accent);
            let n = self.found.len();
            let lh = n.max(1) as f32 * 46.0 + 12.0;
            boxed(pm, f.0, f.1 + f.3 + 8.0, f.2, lh, 18.0, ground, ow, alpha(oc, k), s);
            if n == 0 { let t = p.fit("Nothing found", 13.0 * s, 0, (f.2 - 40.0) * s); p.text_k(pm, &t, (f.0 + 20.0) * s, (f.1 + f.3 + 8.0 + lh / 2.0) * s, 13.0 * s, sub, 0); }
            for (i, (_, title, under)) in self.found.iter().enumerate() {
                let y = f.1 + f.3 + 14.0 + i as f32 * 46.0;
                let b = (f.0 + 6.0, y, f.2 - 12.0, 44.0);
                if i == self.fat { Painter::pill(pm, b.0 * s, b.1 * s, b.2 * s, b.3 * s, 13.0 * s, alpha(text, 0.12)); }
                let t = p.fit(title, 13.5 * s, 3, (b.2 - 28.0) * s);
                p.text_k(pm, &t, (b.0 + 14.0) * s, (y + 14.5) * s, 13.5 * s, text, 3);
                let t = p.fit(under, 11.5 * s, 0, (b.2 - 28.0) * s);
                p.text_k(pm, &t, (b.0 + 14.0) * s, (y + 31.5) * s, 11.5 * s, sub, 0);
                self.list.push((b, i));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(size: (f32, f32), edge: &str) -> Seen {
        let (w, h) = size;
        let bar = match edge { "top" => (0.0, 0.0, w, 44.0), "left" => (0.0, 0.0, 48.0, h), "right" => (w - 48.0, 0.0, 48.0, h), _ => (0.0, h - 44.0, w, 44.0) };
        Seen { size, bar: Some(bar), bar_edge: edge.into(), dock: (edge != "bottom").then_some((w * 0.3, h - 76.0, w * 0.4, 66.0)), dock_edge: "bottom".into(),
            widgets: vec![(w * 0.7, h * 0.12, 260.0, 120.0), (w * 0.7, h * 0.3, 260.0, 160.0)], windows: vec![(60.0, 90.0, w * 0.5, h * 0.6)], notes: "top-right".into(), ..Default::default() }
    }

    #[test]
    fn every_label_is_on_the_screen_and_over_no_other() {
        let mut p = Painter::new();
        for size in [(1280.0, 720.0), (1366.0, 768.0), (1920.0, 1080.0), (2560.0, 1440.0), (1080.0, 1920.0)] {
            for edge in ["top", "bottom", "left", "right"] {
                for bare in [false, true] {
                    let mut m = Map::new(if bare { Seen { size, bar_edge: edge.into(), dock_edge: "bottom".into(), notes: "bottom-left".into(), ..Default::default() } } else { some(size, edge) });
                    m.lay(&mut p);
                    let all: Vec<Box4> = m.pieces.iter().map(|q| q.pill).collect();
                    for (i, a) in all.iter().enumerate() {
                        assert!(a.0 >= 0.0 && a.1 >= 0.0 && a.0 + a.2 <= size.0 && a.1 + a.3 <= size.1, "{size:?} {edge} {:?} {a:?}", m.pieces[i].what);
                        for (j, b) in all.iter().enumerate().skip(i + 1) { assert!(!meet(a, b, 0.0), "{size:?} {edge} {:?} over {:?}", m.pieces[i].what, m.pieces[j].what); }
                    }
                    assert!(!all.iter().any(|a| meet(a, &m.find, 0.0)));
                    // (every part of Settings can be reached from it)
                    for c in crate::prefs::cats_now() { assert!(m.pieces.iter().any(|q| c.tabs.iter().any(|t| t.0 == q.tab)), "{}", c.id); }
                }
            }
        }
    }

    #[test]
    fn a_press_opens_what_is_in_front() {
        let mut p = Painter::new();
        let mut m = Map::new(some((1920.0, 1080.0), "top"));
        m.seen.widgets.push((100.0, 200.0, 100.0, 100.0)); // (behind the window)
        m.lay(&mut p);
        let go = |m: &mut Map, x: f32, y: f32| match m.press(x, y) { Act::Go(t, _) => t, Act::Close => "close", Act::None => "none" };
        assert_eq!(go(&mut m, 900.0, 10.0), "bar");
        assert_eq!(go(&mut m, 960.0, 1040.0), "dock");
        assert_eq!(go(&mut m, 150.0, 250.0), "windows");
        assert_eq!(go(&mut m, 1400.0, 200.0), "desktop");
        assert_eq!(go(&mut m, 1250.0, 900.0), "close");
        // (typing looks a setting up, Enter opens it, Esc gives the desktop back, then puts it away)
        for l in ["n", "i", "g", "h", "t"] { m.key(K::a, Some(l), false, false); }
        assert!(matches!(m.key(K::Return, None, false, false), Act::Go("nightlight", _)));
        assert!(matches!(m.key(K::Escape, None, false, false), Act::None));
        assert!(matches!(m.key(K::Escape, None, false, false), Act::Close));
        // (the arrows go from one to the next, Enter opens it)
        m.on = None;
        m.key(K::Down, None, false, false);
        assert!(m.on.is_some());
        let was = m.on; m.key(K::Right, None, false, false);
        assert_ne!(m.on, was);
        assert!(matches!(m.key(K::Return, None, false, false), Act::Go(..)));
    }

    /// its picture, to look at: `MAP_OUT=… cargo test -- --ignored desk_map_picture`
    /// its search is a field like any other
    #[test]
    fn its_search_takes_a_fields_keys() {
        let mut p = Painter::new();
        let mut m = Map::new(some((1920.0, 1080.0), "top"));
        m.lay(&mut p);
        for c in ["n", "i", "g", "h", "t", " ", "l"] { m.key(K::NoSymbol, Some(c), false, false); }
        m.key(K::BackSpace, None, true, false);
        assert_eq!(m.q, "night ");
        m.key(K::Left, None, false, true); m.key(K::BackSpace, None, false, false);
        assert_eq!(m.q, "night");
        m.key(K::a, None, true, false); m.key(K::b, Some("b"), false, false);
        assert_eq!(m.q, "b");
        m.key(K::Escape, None, false, false);
        assert!(m.q.is_empty() && matches!(m.key(K::Escape, None, false, false), Act::Close));
    }
    #[test]
    #[ignore]
    fn desk_map_picture() {
        let Ok(dir) = std::env::var("MAP_OUT") else { return };
        let mut p = Painter::new();
        for (name, size, edge, bare, q) in [("a", (1920.0, 1080.0), "top", false, ""), ("b", (1366.0, 768.0), "bottom", true, "night"), ("c", (2560.0, 1440.0), "right", false, "")] {
            let mut m = Map::new(if bare { Seen { size, bar_edge: edge.into(), dock_edge: "bottom".into(), notes: "top-right".into(), dock_off: true, ..Default::default() } } else { some(size, edge) });
            m.motion.instant = true;
            let (w, h) = (size.0 as u32, size.1 as u32);
            let mut buf = vec![0u8; (w * h * 4) as usize];
            m.paint(&mut p, &mut buf, w, h, 1.0, 1.0);
            m.on = Some(if bare { m.pieces.len() - 4 } else { 1 });
            for l in q.chars() { m.key(K::a, Some(&l.to_string()), false, false); }
            m.paint(&mut p, &mut buf, w, h, 1.0, 1.0);
            let mut out = tiny_skia::Pixmap::new(w, h).unwrap();
            out.fill(Color::from_rgba8(90, 100, 120, 255));
            for b in m.seen.widgets.iter().chain(&m.seen.windows).chain(m.seen.bar.iter()).chain(m.seen.dock.iter()) { Painter::pill(&mut out.as_mut(), b.0, b.1, b.2, b.3, 14.0, Color::from_rgba8(30, 30, 34, 255)); }
            out.draw_pixmap(0, 0, tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap(), &Default::default(), Default::default(), None);
            out.save_png(format!("{dir}/{name}.png")).unwrap();
        }
    }
}
