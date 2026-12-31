//! The drawing's finer tools, for the whiteboard (board.rs): texts and numbered marks, picking
//! things up (one, several, or a box dragged round them) to move, resize, restyle, copy, put in
//! front or take away, and smoothing a pen line. All of it is undone step by step like a stroke.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tiny_skia::{Color, FilterQuality, Mask, Pixmap, PixmapMut, PixmapPaint, Transform};

use super::{line_box, near, real_colour, Line, Sketch, Tones};
use crate::draw::Painter;

/// a text's line to the next, of its letters' size
const LEAD: f32 = 1.25;

/// which corner of the selection is held
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grip { TopLeft, TopRight, BottomLeft, BottomRight }

/// what's held of the selection: moved (no corner) or resized by one, from where, its box then,
/// and the drawing before
pub struct Held { grip: Option<Grip>, from: (f32, f32), was: [f32; 4], before: Vec<Line>, moved: bool }

// ── texts and numbered marks ──

struct Label { pic: Pixmap, dx: f32, dy: f32 }
static LABELS: Mutex<Option<HashMap<u64, Arc<Label>>>> = Mutex::new(None);

/// black or white, whichever is read on `c`
fn on(c: (u8, u8, u8)) -> (u8, u8, u8) { if c.0 as f32 * 0.299 + c.1 as f32 * 0.587 + c.2 as f32 * 0.114 > 150.0 { (0x14, 0x14, 0x16) } else { (255, 255, 255) } }

fn key(l: &Line, col: Color, k: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let c = col.to_color_u8();
    (l.t.as_str(), &l.text, l.s.to_bits(), l.fill, k.to_bits(), c.red(), c.green(), c.blue()).hash(&mut h);
    // (its plate's size)
    if l.t == "text" { for v in &l.pts[2.min(l.pts.len())..] { v.to_bits().hash(&mut h); } }
    h.finish()
}

/// the texts and marks in `lines` made into pictures at `k` pixels a unit (the pad is painted by
/// several threads at once, letters by one). Those no longer used are let go
pub fn ready(p: &mut Painter, lines: &[Line], k: f32, tones: Tones, swapped: bool) {
    if !lines.iter().any(|l| matches!(l.t.as_str(), "text" | "step")) { return; }
    let mut all = LABELS.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    let mut used = std::collections::HashSet::new();
    for l in lines.iter().filter(|l| matches!(l.t.as_str(), "text" | "step")) {
        let c = real_colour(&l.c, tones.0, tones.1, tones.2);
        let rgb = ((c.red() * 255.0) as u8, (c.green() * 255.0) as u8, (c.blue() * 255.0) as u8);
        let col = |c: (u8, u8, u8)| if swapped { Color::from_rgba8(c.2, c.1, c.0, 255) } else { Color::from_rgba8(c.0, c.1, c.2, 255) };
        let id = key(l, col(rgb), k);
        used.insert(id);
        if all.contains_key(&id) { continue; }
        // (zoomed far in: no bigger than this, then scaled)
        let kk = k.min(420.0 / l.s.max(0.001)).min(3000.0 / l.pts.get(2).copied().filter(|_| l.t == "text").unwrap_or(1.0).max(1.0));
        let px = l.s * kk;
        if px < 1.0 { continue; }
        let made = if l.t == "text" {
            let m = (px * 0.45).ceil();
            let (w, h) = (l.pts.get(2).copied().unwrap_or(1.0) * kk, l.pts.get(3).copied().unwrap_or(1.0) * kk);
            let Some(mut pic) = Pixmap::new((w + 2.0 * m).ceil() as u32 + 1, (h + 2.0 * m).ceil() as u32 + 1) else { continue };
            let ink = if l.fill > 0 { on(rgb) } else { rgb };
            if l.fill > 0 { plate(&mut pic.as_mut(), m - px * 0.35, m - px * 0.16, w + px * 0.7, h + px * 0.32, px * 0.32, col(rgb)); }
            for (i, t) in l.text.split('\n').enumerate() { p.text_k(&mut pic.as_mut(), t, m, m + px * LEAD * (i as f32 + 0.5), px, col(ink), 5); }
            Label { pic, dx: -m / kk, dy: -m / kk }
        } else {
            let d = px;
            let Some(mut pic) = Pixmap::new(d.ceil() as u32 + 4, d.ceil() as u32 + 4) else { continue };
            let mid = (d.ceil() + 4.0) / 2.0;
            let mut pm = pic.as_mut();
            // (a hair of the other colour round it: it stands out on its own colour too)
            plate(&mut pm, mid - d / 2.0 - 1.0, mid - d / 2.0 - 1.0, d + 2.0, d + 2.0, d, { let mut c = col(on(rgb)); c.set_alpha(0.35); c });
            plate(&mut pm, mid - d / 2.0, mid - d / 2.0, d, d, d, col(rgb));
            let f = d * if l.text.len() > 2 { 0.4 } else { 0.54 };
            let tw = p.width_k(&l.text, f, 5);
            p.text_k(&mut pm, &l.text, mid - tw / 2.0, mid, f, col(on(rgb)), 5);
            Label { pic, dx: -mid / kk, dy: -mid / kk }
        };
        all.insert(id, Arc::new(made));
    }
    if all.len() > used.len() + 64 { all.retain(|k, _| used.contains(k)); }
}

/// a rounded box with its corners exactly so (a drawing's, not the theme's)
fn plate(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = r * 0.4477;
    let (x1, y1) = (x + w, y + h);
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(x + r, y); b.line_to(x1 - r, y); b.cubic_to(x1 - k, y, x1, y + k, x1, y + r);
    b.line_to(x1, y1 - r); b.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
    b.line_to(x + r, y1); b.cubic_to(x + k, y1, x, y1 - k, x, y1 - r);
    b.line_to(x, y + r); b.cubic_to(x, y + k, x + k, y, x + r, y); b.close();
    let Some(path) = b.finish() else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(c); paint.anti_alias = true;
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}

/// a text or a mark, as made ready, at its place (`col` as it's shown; `t` only scales and moves)
pub fn draw_label(pm: &mut PixmapMut, l: &Line, col: Color, t: Transform, mask: Option<&Mask>) {
    if l.pts.len() < 2 { return; }
    let Some(lab) = LABELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|a| a.get(&key(l, col, t.sx)).cloned()) else { return };
    let kk = if l.t == "text" { t.sx.min(420.0 / l.s.max(0.001)).min(3000.0 / l.pts.get(2).copied().unwrap_or(1.0).max(1.0)) } else { t.sx.min(420.0 / l.s.max(0.001)) };
    let (x, y) = ((l.pts[0] + lab.dx) * t.sx + t.tx, (l.pts[1] + lab.dy) * t.sy + t.ty);
    let up = t.sx / kk;
    if (up - 1.0).abs() < 1e-4 {
        pm.draw_pixmap(x.round() as i32, y.round() as i32, lab.pic.as_ref(), &PixmapPaint::default(), Transform::identity(), mask);
    } else {
        pm.draw_pixmap(0, 0, lab.pic.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(up, up).post_translate(x, y), mask);
    }
}

/// a text's box, measured from its letters
pub fn measure(p: &mut Painter, l: &mut Line) {
    if l.t != "text" || l.pts.len() < 4 { return; }
    // (at a size of its own, then scaled: the same box at any zoom)
    let w = l.text.split('\n').map(|t| p.width_k(t, 40.0, 5)).fold(0.0f32, f32::max) / 40.0 * l.s;
    l.pts[2] = w.max(l.s * 0.3);
    l.pts[3] = l.text.split('\n').count() as f32 * l.s * LEAD;
}

// ── a pen line, smoothed ──

/// a pen line's points evened out (a shaky hand, a mouse's steps): each the mean of it and its
/// neighbours, `n` 0 not at all, 1 a little, 2 a lot. Its ends stay where they were put
pub fn smooth(pts: &mut Vec<f32>, n: u8) {
    if n == 0 || pts.len() < 8 { return; }
    for _ in 0..if n == 1 { 2 } else { 8 } {
        let old = pts.clone();
        for i in 1..old.len() / 2 - 1 {
            for d in 0..2 { pts[i * 2 + d] = (old[(i - 1) * 2 + d] + old[i * 2 + d] * 2.0 + old[(i + 1) * 2 + d]) / 4.0; }
        }
    }
}

/// a line held straight with Shift: across, down or slantwise; a box or an oval as wide as tall
pub fn straight(t: &str, a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    if matches!(t, "rect" | "ellipse") {
        let d = dx.abs().max(dy.abs());
        return (a.0 + d * if dx < 0.0 { -1.0 } else { 1.0 }, a.1 + d * if dy < 0.0 { -1.0 } else { 1.0 });
    }
    let step = std::f32::consts::FRAC_PI_4;
    let an = (dy.atan2(dx) / step).round() * step;
    let d = (dx * dx + dy * dy).sqrt();
    (a.0 + an.cos() * d, a.1 + an.sin() * d)
}

// ── picking things up ──

/// the box a thing's own points take, the thickness of its line left out
fn core(l: &Line) -> Option<[f32; 4]> {
    let p = &l.pts;
    if p.len() < 2 { return None; }
    match l.t.as_str() {
        "img" | "text" if p.len() >= 4 => Some([p[0], p[1], p[0] + p[2], p[1] + p[3]]),
        "step" => Some([p[0] - l.s / 2.0, p[1] - l.s / 2.0, p[0] + l.s / 2.0, p[1] + l.s / 2.0]),
        _ => p.chunks_exact(2).map(|q| [q[0], q[1], q[0], q[1]]).reduce(|a, c| [a[0].min(c[0]), a[1].min(c[1]), a[2].max(c[2]), a[3].max(c[3])]),
    }
}

impl Sketch {
    /// what's drawn over the kept picture of the rest: what's held, or the text being written
    pub fn lifted(&self) -> Vec<usize> {
        if let Some((i, _, _)) = &self.typing { return vec![*i]; }
        if self.held.is_some() { let mut v = self.sel.clone(); v.sort_unstable(); return v; }
        Vec::new()
    }
    /// the selection's box in the drawing's units
    pub fn sel_box(&self) -> Option<[f32; 4]> {
        let mut b: Option<[f32; 4]> = None;
        for l in self.sel.iter().filter_map(|i| self.lines.get(*i)) {
            let Some((x0, y0, x1, y1)) = line_box(l) else { continue };
            b = Some(match b { Some(a) => [a[0].min(x0), a[1].min(y0), a[2].max(x1), a[3].max(y1)], None => [x0, y0, x1, y1] });
        }
        b
    }
    /// the corner of the selection at the pad's point (px, py)
    pub fn grip_at(&self, px: f32, py: f32) -> Option<Grip> {
        let b = self.sel_box()?;
        let at = |x: f32, y: f32| { let (sx, sy) = ((x - self.ox) * self.z, (y - self.oy) * self.z); (sx - px).abs() <= 11.0 && (sy - py).abs() <= 11.0 };
        // (out by the frame's own gap: edit frame's GAP)
        let g = 6.0 / self.z;
        if at(b[2] + g, b[3] + g) { Some(Grip::BottomRight) } else if at(b[0] - g, b[1] - g) { Some(Grip::TopLeft) } else if at(b[2] + g, b[1] - g) { Some(Grip::TopRight) } else if at(b[0] - g, b[3] + g) { Some(Grip::BottomLeft) } else { None }
    }
    /// the topmost thing at the pad's point
    pub fn thing_at(&self, px: f32, py: f32) -> Option<usize> {
        let w = self.world(px, py);
        self.lines.iter().rposition(|l| near(l, w.0, w.1, 6.0 / self.z))
    }
    fn in_sel(&self, px: f32, py: f32) -> bool {
        let (w, m) = (self.world(px, py), 6.0 / self.z);
        self.sel_box().is_some_and(|b| w.0 >= b[0] - m && w.0 <= b[2] + m && w.1 >= b[1] - m && w.1 <= b[3] + m)
    }
    /// pressed with the Select tool (`add`: Shift, one more or one less)
    pub fn pick(&mut self, px: f32, py: f32, add: bool) {
        let w = self.world(px, py);
        self.sel.retain(|i| *i < self.lines.len());
        let grip = if add { None } else { self.grip_at(px, py) };
        if grip.is_none() && !(self.in_sel(px, py) && !add) {
            match self.thing_at(px, py) {
                Some(i) if add => { if let Some(k) = self.sel.iter().position(|s| *s == i) { self.sel.remove(k); return; } self.sel.push(i); }
                Some(i) => self.sel = vec![i],
                None => { if !add { self.sel.clear(); } self.lasso = Some([w.0, w.1, w.0, w.1]); return; }
            }
        }
        let Some(was) = self.sel_box() else { return };
        self.held = Some(Held { grip, from: w, was, before: self.lines.clone(), moved: false });
    }
    /// moved while held: true when something changed (`even`: Shift, its shape kept)
    pub fn pick_motion(&mut self, px: f32, py: f32, even: bool, snap: bool) -> bool {
        let w = self.world(px, py);
        if let Some(b) = &mut self.lasso { b[2] = w.0; b[3] = w.1; return true; }
        let step = self.grid_step();
        let z = self.z;
        let Some(h) = &mut self.held else { return false };
        let (mut dx, mut dy) = (w.0 - h.from.0, w.1 - h.from.1);
        // (a click that shook a little isn't a move)
        if !h.moved && (dx * dx + dy * dy).sqrt() * z < 3.0 { return false; }
        h.moved = true;
        let b = h.was;
        let Some(g) = h.grip else {
            if even { if dx.abs() > dy.abs() { dy = 0.0; } else { dx = 0.0; } }
            if snap { dx = ((b[0] + dx) / step).round() * step - b[0]; dy = ((b[1] + dy) / step).round() * step - b[1]; }
            for i in &self.sel { if let (Some(l), Some(o)) = (self.lines.get_mut(*i), h.before.get(*i)) { shift(l, o, dx, dy); } }
            return true;
        };
        // (what grows is the things' own points: the strokes' thickness round them stays, and the
        // corner stays under the pointer)
        let b = self.sel.iter().filter_map(|i| h.before.get(*i)).filter_map(core).reduce(|a, c| [a[0].min(c[0]), a[1].min(c[1]), a[2].max(c[2]), a[3].max(c[3])]).unwrap_or(b);
        let (bw, bh) = ((b[2] - b[0]).max(0.001), (b[3] - b[1]).max(0.001));
        let (right, down) = (matches!(g, Grip::TopRight | Grip::BottomRight), matches!(g, Grip::BottomLeft | Grip::BottomRight));
        let min = 8.0 / z;
        let (mut kx, mut ky) = ((bw + if right { dx } else { -dx }).max(min.min(bw)) / bw, (bh + if down { dy } else { -dy }).max(min.min(bh)) / bh);
        // (letters, marks and pictures keep their shape, and what's selected with them)
        if even || self.sel.iter().filter_map(|i| h.before.get(*i)).any(|l| matches!(l.t.as_str(), "img" | "text" | "step")) {
            // (a level or upright line has no height or width to go by)
            let k = if bw < min && bh >= min { ky } else if bh < min && bw >= min { kx } else { kx.max(ky) };
            kx = k; ky = k;
        }
        let (fx, fy) = (if right { b[0] } else { b[2] }, if down { b[1] } else { b[3] });
        for i in &self.sel { if let (Some(l), Some(o)) = (self.lines.get_mut(*i), h.before.get(*i)) { scale(l, o, kx, ky, fx, fy); } }
        true
    }
    /// let go: the move is one step to undo; a box dragged takes what's wholly in it
    pub fn pick_release(&mut self) {
        if let Some(b) = self.lasso.take() {
            let (x0, y0, x1, y1) = (b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3]));
            for (i, l) in self.lines.iter().enumerate() {
                if line_box(l).is_some_and(|q| q.0 >= x0 && q.1 >= y0 && q.2 <= x1 && q.3 <= y1) && !self.sel.contains(&i) { self.sel.push(i); }
            }
            return;
        }
        if let Some(h) = self.held.take() { if h.moved && h.before != self.lines { self.keep(h.before); } }
    }
    /// the drawing changed from `before` to what it is: one step to undo
    fn keep(&mut self, before: Vec<Line>) { let now = std::mem::replace(&mut self.lines, before); self.commit(now); }

    pub fn select_all(&mut self) { self.sel = (0..self.lines.len()).collect(); }
    pub fn delete_sel(&mut self) -> bool {
        if self.sel.is_empty() { return false; }
        let next: Vec<Line> = self.lines.iter().enumerate().filter(|(i, _)| !self.sel.contains(i)).map(|(_, l)| l.clone()).collect();
        self.sel.clear();
        self.commit(next);
        true
    }
    /// moved by (dx, dy) of the pad's pixels (the arrow keys)
    pub fn nudge(&mut self, dx: f32, dy: f32) -> bool {
        if self.sel.is_empty() { return false; }
        let (dx, dy) = (dx / self.z, dy / self.z);
        let mut next = self.lines.clone();
        for i in &self.sel { if let (Some(l), Some(o)) = (next.get_mut(*i), self.lines.get(*i)) { shift(l, o, dx, dy); } }
        self.commit(next);
        true
    }
    /// copies of `what` put down a little aside (or round the pad's middle, (pw, ph) big), selected
    pub fn put(&mut self, what: &[Line], middle: Option<(f32, f32)>) {
        if what.is_empty() { return; }
        let d = 18.0 / self.z;
        let (dx, dy) = match middle {
            // (copied from what's in view: beside it, as a copy is; from elsewhere: in the middle)
            Some((pw, ph)) => {
                let b = what.iter().filter_map(line_box).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, q| [a[0].min(q.0), a[1].min(q.1), a[2].max(q.2), a[3].max(q.3)]);
                let (m, c) = (((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0), self.world(pw / 2.0, ph / 2.0));
                let seen = { let (a, z) = (self.world(0.0, 0.0), self.world(pw, ph)); m.0 > a.0 && m.0 < z.0 && m.1 > a.1 && m.1 < z.1 };
                if seen { (d, d) } else { (c.0 - m.0, c.1 - m.1) }
            }
            None => (d, d),
        };
        let mut next = self.lines.clone();
        let from = next.len();
        for l in what { let mut n = l.clone(); shift(&mut n, l, dx, dy); next.push(n); }
        self.sel = (from..next.len()).collect();
        self.commit(next);
    }
    pub fn picked(&self) -> Vec<Line> { let mut v = self.sel.clone(); v.sort_unstable(); v.iter().filter_map(|i| self.lines.get(*i).cloned()).collect() }
    /// what's selected drawn over (or under) all the rest
    pub fn restack(&mut self, front: bool) {
        if self.sel.is_empty() { return; }
        let mine = self.picked();
        let rest: Vec<Line> = self.lines.iter().enumerate().filter(|(i, _)| !self.sel.contains(i)).map(|(_, l)| l.clone()).collect();
        let (n, m) = (rest.len(), mine.len());
        let next = if front { self.sel = (n..n + m).collect(); [rest, mine].concat() } else { self.sel = (0..m).collect(); [mine, rest].concat() };
        if next != self.lines { self.commit(next); }
    }
    /// what's selected changed by `f` (its colour, its thickness…), one step to undo. While a
    /// slider is dragged (`live`) the steps before the last are the same one
    pub fn restyle(&mut self, live: bool, f: impl Fn(&mut Line)) {
        if self.sel.is_empty() { return; }
        let mut next = self.lines.clone();
        for i in &self.sel { if let Some(l) = next.get_mut(*i) { f(l); } }
        if next == self.lines { return; }
        if live { self.lines = next; } else { self.commit(next); }
    }
    /// a slider on the selection let go: from `before` to now is one step
    pub fn restyled(&mut self, before: Vec<Line>) { if before != self.lines { self.keep(before); } }

    // ── writing ──

    /// a text begun at the pad's point, or the one there taken up again
    pub fn write_at(&mut self, px: f32, py: f32) {
        self.write_end();
        if let Some(i) = self.thing_at(px, py).filter(|i| self.lines[*i].t == "text") {
            let n = self.lines[i].text.chars().count();
            self.sel.clear();
            crate::typed::unselect();
            self.typing = Some((i, n, self.lines.clone()));
            return;
        }
        self.begin_text(px, py);
    }
    /// a new text begun at the pad's point
    pub fn begin_text(&mut self, px: f32, py: f32) {
        let w = self.world(px, py);
        let before = self.lines.clone();
        let s = self.tsize / self.z;
        self.sel.clear();
        self.lines.push(Line { t: "text".into(), c: self.colour(), s, pts: vec![w.0, w.1 - s * LEAD / 2.0, s * 0.3, s * LEAD], fill: if self.fill > 0 { 2 } else { 0 }, ..Default::default() });
        crate::typed::unselect();
        self.typing = Some((self.lines.len() - 1, 0, before));
    }
    /// which text is being written: its place, and where it begins
    pub fn writing(&self) -> Option<(usize, u32, u32)> { let (i, _, _) = self.typing.as_ref()?; let l = self.lines.get(*i)?; Some((*i, l.pts.first()?.to_bits(), l.pts.get(1)?.to_bits())) }
    /// these taken off the drawing (cut), if it's still as it was then; false: it isn't
    pub fn cut_out(&mut self, sel: &[usize], was: &[Line]) -> bool {
        if self.typing.is_some() || self.held.is_some() || self.lines != was { return false; }
        self.sel = sel.to_vec();
        self.delete_sel()
    }
    /// the text kept as it is (with no letters in it: gone)
    pub fn write_end(&mut self) -> bool {
        let Some((i, _, before)) = self.typing.take() else { return false };
        if self.lines.get(i).is_some_and(|l| l.text.trim().is_empty()) { self.lines.remove(i); }
        if before != self.lines { self.keep(before); }
        true
    }
    /// letters put in at the caret
    pub fn write(&mut self, t: &str) {
        let Some((i, at, _)) = &mut self.typing else { return };
        let Some(l) = self.lines.get_mut(*i) else { return };
        // (in place of what's selected)
        if let Some((a, b)) = crate::typed::selection(&l.text) { let (x, y) = (byte(&l.text, a), byte(&l.text, b)); l.text.replace_range(x..y, ""); *at = a; }
        let t: String = t.chars().filter(|c| *c == '\n' || !c.is_control()).take(4000usize.saturating_sub(l.text.chars().count())).collect();
        l.text.insert_str(byte(&l.text, *at), &t);
        *at += t.chars().count();
        crate::typed::put(&l.text, *at, *at);
    }
    /// a key while writing, as in any field: Ctrl+A, copy and cut, a word at a time, Shift
    /// selecting; up and down, and Home and End go by its lines
    pub fn write_edit(&mut self, sym: crate::Keysym, utf8: Option<&str>, ctrl: bool, shift: bool) {
        use crate::Keysym as K;
        let line = match sym { K::Up | K::KP_Up => Some(WKey::Up), K::Down | K::KP_Down => Some(WKey::Down), K::Home | K::KP_Home if !ctrl => Some(WKey::Home), K::End | K::KP_End if !ctrl => Some(WKey::End), _ => None };
        let Some(text) = self.typing.as_ref().and_then(|t| self.lines.get(t.0)).map(|l| l.text.clone()) else { return };
        let (at, other) = crate::typed::stamp(&text);
        if let Some(t) = &mut self.typing { t.1 = at; }
        if let Some(k) = line {
            self.write_key(k);
            let at = self.typing.as_ref().map_or(at, |t| t.1);
            crate::typed::put(&text, at, if shift { other } else { at });
            return;
        }
        let Some((i, at, _)) = &mut self.typing else { return };
        let Some(l) = self.lines.get_mut(*i) else { return };
        crate::typed::edit(&mut l.text, sym, utf8, ctrl, shift, None, 4000);
        *at = crate::typed::caret(&l.text);
    }
    /// where the letters of the text being written end, line by line (in the drawing's units, from its left)
    pub fn letter_ends(&self, p: &mut Painter) -> Vec<Vec<f32>> {
        let Some(l) = self.typing.as_ref().and_then(|t| self.lines.get(t.0)) else { return Vec::new() };
        l.text.split('\n').map(|r| { let mut q = String::new(); r.chars().map(|c| { q.push(c); p.width_k(&q, 40.0, 5) / 40.0 * l.s }).collect() }).collect()
    }
    /// the letter of the text being written at the pad's point (`rows`: letter_ends); `inside`: only
    /// when that's on the text
    pub fn letter_at(&self, rows: &[Vec<f32>], px: f32, py: f32, inside: bool) -> Option<usize> {
        let l = self.lines.get(self.typing.as_ref()?.0)?;
        let w = self.world(px, py);
        let (x, y) = (w.0 - l.pts[0], (w.1 - l.pts[1]) / (l.s * LEAD));
        let wide = rows.iter().filter_map(|r| r.last()).fold(0.0f32, |a, b| a.max(*b));
        if rows.is_empty() || inside && (x < -l.s * 0.3 || x > wide + l.s * 0.5 || y < 0.0 || y > rows.len() as f32) { return None; }
        let r = (y.floor().max(0.0) as usize).min(rows.len() - 1);
        let before: usize = rows[..r].iter().map(|q| q.len() + 1).sum();
        let mut a = 0.0;
        for (i, e) in rows[r].iter().enumerate() { if x < (a + e) / 2.0 { return Some(before + i); } a = *e; }
        Some(before + rows[r].len())
    }
    /// the caret put at a letter; with `on` what's from where it was to there is selected
    pub fn caret_to(&mut self, n: usize, on: bool) {
        let Some((i, at, _)) = &mut self.typing else { return };
        let Some(l) = self.lines.get(*i) else { return };
        let a = if on { crate::typed::anchor(&l.text) } else { n };
        *at = n;
        crate::typed::put(&l.text, n, a);
    }
    /// the text being written
    pub fn written(&self) -> Option<&str> { self.lines.get(self.typing.as_ref()?.0).map(|l| l.text.as_str()) }
    /// what's selected in the text being written, a box a line (on the pad: x, y, w, h)
    pub fn marked(&self, p: &mut Painter) -> Vec<[f32; 4]> {
        let Some(l) = self.typing.as_ref().and_then(|t| self.lines.get(t.0)) else { return Vec::new() };
        let Some((a, b)) = crate::typed::selection(&l.text) else { return Vec::new() };
        let (mut at, mut out) = (0, Vec::new());
        for (r, ends) in self.letter_ends(p).iter().enumerate() {
            let n = ends.len();
            let (f, t) = (a.max(at), b.min(at + n));
            if f <= t && a <= at + n && b > at {
                let e = |i: usize| if i == at { 0.0 } else { ends[i - at - 1] };
                // (a line's end selected with it: a bit more)
                let (x0, x1) = (e(f), e(t) + if b > at + n { l.s * 0.25 } else { 0.0 });
                if x1 > x0 { out.push([(l.pts[0] + x0 - self.ox) * self.z, (l.pts[1] + r as f32 * l.s * LEAD - self.oy) * self.z, (x1 - x0) * self.z, l.s * LEAD * self.z]); }
            }
            at += n + 1;
        }
        out
    }
    /// the line or shape being drawn made straight (Shift held)
    pub fn straighten(&mut self) {
        let Some(c) = &mut self.cur else { return };
        if c.pts.len() < 4 || matches!(c.t.as_str(), "pen" | "hl") { return; }
        let e = straight(&c.t, (c.pts[0], c.pts[1]), (c.pts[2], c.pts[3]));
        c.pts[2] = e.0; c.pts[3] = e.1;
    }
    /// the view moved by (dx, dy) pixels (the wheel with Shift, or tilted)
    pub fn slide_view(&mut self, dx: f32, dy: f32) { self.ox += dx / self.z; self.oy += dy / self.z; self.dirty_view = true; }
    /// a key while writing: Backspace, Delete, the arrows, Home and End. False: not one of them
    pub fn write_key(&mut self, k: WKey) -> bool {
        let Some((i, at, _)) = &mut self.typing else { return false };
        let Some(l) = self.lines.get_mut(*i) else { return false };
        let n = l.text.chars().count();
        *at = (*at).min(n);
        let chars: Vec<char> = l.text.chars().collect();
        // (its line's first letter, and the place past its last)
        let start = chars[..*at].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1);
        let end = chars[*at..].iter().position(|c| *c == '\n').map_or(n, |p| *at + p);
        match k {
            WKey::Back => if *at > 0 { let a = byte(&l.text, *at - 1); l.text.remove(a); *at -= 1; },
            WKey::Delete => if *at < n { let a = byte(&l.text, *at); l.text.remove(a); },
            WKey::Left => *at = at.saturating_sub(1),
            WKey::Right => *at = (*at + 1).min(n),
            WKey::Home => *at = start,
            WKey::End => *at = end,
            WKey::Up => if start > 0 { let col = *at - start; let up = chars[..start - 1].iter().rposition(|c| *c == '\n').map_or(0, |p| p + 1); *at = (up + col).min(start - 1); },
            WKey::Down => if end < n { let col = *at - start; let next = end + 1; let stop = chars[next..].iter().position(|c| *c == '\n').map_or(n, |p| next + p); *at = (next + col).min(stop); },
        }
        true
    }
    /// where the caret is on the pad (its top, and how tall it is)
    pub fn caret(&self, p: &mut Painter) -> Option<(f32, f32, f32)> {
        let (i, at, _) = self.typing.as_ref()?;
        let l = self.lines.get(*i)?;
        let before: String = l.text.chars().take(*at).collect();
        let row = before.matches('\n').count() as f32;
        let w = p.width_k(before.rsplit('\n').next().unwrap_or(""), 40.0, 5) / 40.0 * l.s;
        Some(((l.pts[0] + w - self.ox) * self.z, (l.pts[1] + (row + 0.1) * l.s * LEAD - self.oy) * self.z, l.s * LEAD * 0.8 * self.z))
    }
    /// read from its file if it wasn't yet (a drawing over the screen has none)
    pub fn load_view(&mut self) { if !self.loose { self.load(); } }
    /// what the other drawing was drawn with (`glass`: this one is over the apps, at its real size)
    pub fn take_tools(&mut self, o: &Sketch, glass: bool) {
        self.tool = if glass && o.tool == "hand" { "pen" } else { o.tool };
        self.ink = o.ink; self.own.clone_from(&o.own); self.size = o.size; self.fill = o.fill; self.round = o.round; self.dash = o.dash; self.tsize = o.tsize; self.smooth = o.smooth;
        self.sel.clear();
        if glass { self.ox = 0.0; self.oy = 0.0; self.z = 1.0; self.grid = "off".into(); }
        else if self.lines.is_empty() { self.z = 1.0; }
    }
    /// the next numbered mark put at the pad's point: one more than the highest there
    pub fn mark_at(&mut self, px: f32, py: f32) {
        let w = self.world(px, py);
        let n = self.lines.iter().filter(|l| l.t == "step").filter_map(|l| l.text.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let mut next = self.lines.clone();
        next.push(Line { t: "step".into(), c: self.colour(), s: self.tsize * 1.5 / self.z, pts: vec![w.0, w.1], text: n.to_string(), ..Default::default() });
        self.commit(next);
    }
    /// the letters made ready for a pad at `s` pixels a point (before it's painted)
    pub fn ready(&mut self, p: &mut Painter, s: f32, tones: Tones) {
        if let Some((i, _, _)) = &self.typing { if let Some(l) = self.lines.get_mut(*i) { measure(p, l); } }
        ready(p, &self.lines, self.z * s, tones, true);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WKey { Back, Delete, Left, Right, Up, Down, Home, End }

fn byte(t: &str, n: usize) -> usize { t.char_indices().nth(n).map_or(t.len(), |(i, _)| i) }

/// `l` where `o` was, moved
fn shift(l: &mut Line, o: &Line, dx: f32, dy: f32) {
    l.pts.clone_from(&o.pts);
    // (a picture's and a text's third and fourth are its size, not a place)
    let n = if matches!(o.t.as_str(), "img" | "text") { 2 } else { o.pts.len() };
    for (i, v) in l.pts.iter_mut().take(n).enumerate() { *v += if i % 2 == 0 { dx } else { dy }; }
}
/// `l` as `o` was, resized round the point (fx, fy)
fn scale(l: &mut Line, o: &Line, kx: f32, ky: f32, fx: f32, fy: f32) {
    l.clone_from(o);
    if matches!(o.t.as_str(), "img" | "text") {
        l.pts[0] = fx + (o.pts[0] - fx) * kx; l.pts[1] = fy + (o.pts[1] - fy) * ky;
        l.pts[2] *= kx; l.pts[3] *= ky; l.s *= kx;
        return;
    }
    for (i, v) in l.pts.iter_mut().enumerate() { *v = if i % 2 == 0 { fx + (*v - fx) * kx } else { fy + (*v - fy) * ky }; }
    if o.t == "step" { l.s *= kx; }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sk() -> Sketch { Sketch { loaded: true, loose: true, ..Default::default() } }
    fn boxed(s: &mut Sketch, a: (f32, f32), b: (f32, f32)) { s.tool = "rect"; s.press(a.0, a.1, 0, "#ff0000", false); s.motion(b.0, b.1, false); s.release(); }

    /// picked up, moved, resized, put in front, copied and taken away; each one step to undo
    #[test]
    fn picks_things_up() {
        let mut s = sk();
        boxed(&mut s, (10.0, 10.0), (50.0, 50.0));
        boxed(&mut s, (100.0, 100.0), (160.0, 140.0));
        s.tool = "select";
        s.pick(10.0, 30.0, false);
        assert_eq!(s.sel, [0]);
        s.pick_motion(30.0, 30.0, false, false); s.pick_release();
        assert_eq!(s.lines[0].pts, [30.0, 10.0, 70.0, 50.0]);
        s.undo();
        assert_eq!(s.lines[0].pts, [10.0, 10.0, 50.0, 50.0]);
        // (a click that shook: nothing moved, nothing to undo)
        s.pick(10.0, 30.0, false); s.pick_motion(11.0, 30.0, false, false); s.pick_release();
        assert_eq!(s.lines[0].pts, [10.0, 10.0, 50.0, 50.0]);
        // (a box round both, then Shift takes one out)
        s.pick(300.0, 300.0, false); s.pick_motion(-5.0, -5.0, false, false); s.pick_release();
        assert_eq!(s.sel.len(), 2);
        s.pick(100.0, 120.0, true);
        assert_eq!(s.sel, [0]);
        s.restack(true);
        assert_eq!(s.lines[1].pts[0], 10.0);
        let what = s.picked();
        s.put(&what, None);
        assert_eq!((s.lines.len(), s.sel.clone()), (3, vec![2]));
        // (by its corner)
        let b = s.sel_box().unwrap();
        let g = (b[2] + 6.0, b[3] + 6.0);
        assert_eq!(s.grip_at(g.0, g.1), Some(Grip::BottomRight));
        s.pick(g.0, g.1, false); s.pick_motion(g.0 + (b[2] - b[0]), g.1, false, false); s.pick_release();
        let n = s.sel_box().unwrap();
        assert!((n[2] - (b[2] + (b[2] - b[0]))).abs() < 0.01 && (n[3] - b[3]).abs() < 0.01 && n[0] == b[0] && n[1] == b[1], "the corner is where it was dragged to");
        s.restyle(false, |l| l.c = "#00ff00".into());
        assert_eq!(s.lines[2].c, "#00ff00");
        assert!(s.delete_sel());
        assert_eq!(s.lines.len(), 2);
    }

    /// a text of two lines: selected, typed over, a word at a time, pressed where a letter is
    #[test]
    fn a_text_is_gone_through_as_a_field_is() {
        use crate::Keysym as K;
        let mut p = Painter::new();
        let mut s = sk();
        s.write_at(40.0, 40.0);
        s.write("one two\nthree");
        s.write_edit(K::BackSpace, None, true, false);
        assert_eq!(s.written(), Some("one two\n"));
        s.write("three");
        // (up with Shift: from the end of the second line to under it in the first)
        s.write_edit(K::Up, None, false, true);
        assert_eq!(crate::typed::selection(s.written().unwrap()), Some((5, 13)));
        assert_eq!(s.marked(&mut p).len(), 2);
        s.write_edit(K::NoSymbol, Some("w"), false, false);
        assert_eq!(s.written(), Some("one tw"));
        s.write_edit(K::a, None, true, false);
        s.write("ab\ncd");
        assert_eq!(s.written(), Some("ab\ncd"));
        let rows = s.letter_ends(&mut p);
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
        let (z, l) = (s.z, s.lines[0].clone());
        let at = |x: f32, row: f32| ((l.pts[0] + x - s.ox) * z, (l.pts[1] + (row + 0.5) * l.s * LEAD - s.oy) * z);
        let q = at(rows[1][0], 1.0);
        assert_eq!(s.letter_at(&rows, q.0, q.1, true), Some(4));
        let q = at(-l.s * 2.0, 0.0);
        assert_eq!((s.letter_at(&rows, q.0, q.1, true), s.letter_at(&rows, q.0, q.1, false)), (None, Some(0)));
        s.caret_to(1, false); s.caret_to(4, true);
        s.write_edit(K::Delete, None, false, false);
        assert_eq!(s.written(), Some("ad"));
    }

    /// texts: written, moved about in, kept as one step; an empty one leaves nothing behind
    #[test]
    fn writes_and_counts() {
        let mut s = sk();
        s.write_at(40.0, 40.0);
        s.write("Helo");
        s.write_key(WKey::Left); s.write("l"); s.write_key(WKey::End); s.write("\nthere");
        s.write_key(WKey::Up); s.write_key(WKey::Home); s.write("¡");
        assert!(s.write_end());
        assert_eq!(s.lines[0].text, "¡Hello\nthere");
        let kept = super::super::read_line(&super::super::write_line(&s.lines[0])).unwrap();
        assert_eq!(kept, s.lines[0]);
        s.write_at(300.0, 300.0); s.write_end();
        assert_eq!(s.lines.len(), 1);
        s.undo();
        assert!(s.lines.is_empty());
        for i in 0..3 { s.mark_at(i as f32 * 50.0, 10.0); }
        assert_eq!(s.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["1", "2", "3"]);
        s.undo(); s.mark_at(5.0, 5.0);
        assert_eq!(s.lines[2].text, "3");
    }

    #[test]
    fn smooths_and_straightens() {
        let mut p: Vec<f32> = (0..40).flat_map(|i| [i as f32 * 4.0, if i % 2 == 0 { 3.0 } else { -3.0 }]).collect();
        let ends = (p[0], p[1], p[78], p[79]);
        smooth(&mut p, 1);
        assert_eq!(ends, (p[0], p[1], p[78], p[79]));
        assert!(p[20..60].chunks(2).all(|q| q[1].abs() < 0.5));
        let e = straight("line", (0.0, 0.0), (100.0, 8.0));
        assert!((e.0 - 100.3).abs() < 0.2 && e.1.abs() < 0.01);
        assert_eq!(straight("rect", (0.0, 0.0), (-30.0, 10.0)), (-30.0, 30.0));
    }

    /// the pad's a stroke as thick as it's set at any zoom
    #[test]
    fn as_thick_at_any_zoom() {
        let mut s = sk();
        s.z = 0.25;
        s.press(0.0, 0.0, 0, "#ffffff", false); s.motion(50.0, 0.0, false); s.release();
        assert_eq!(s.lines[0].s, 16.0);
    }

    #[test]
    fn cut_takes_nothing_off_a_drawing_that_changed() {
        let mut k = sk();
        k.lines = (0..3).map(|i| Line { t: "line".into(), pts: vec![i as f32, 0.0, 5.0, 5.0], s: 1.0, ..Default::default() }).collect();
        let was = k.lines.clone();
        k.lines.push(was[0].clone());
        assert!(!k.cut_out(&[1], &was) && k.lines.len() == 4);
        k.lines.pop();
        assert!(k.cut_out(&[1], &was));
        assert_eq!(k.lines.iter().map(|l| l.pts[0]).collect::<Vec<_>>(), [0.0, 2.0]);
    }
}
