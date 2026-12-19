//! The side panel's sheet of parts: the gear at the panel's top right slides it out of the panel's
//! other side. A row for each part the panel can have (sidepanel::Part), a switch on each; a row
//! dragged up or down takes the others out of its way, and the panel follows as it goes. A click
//! on a row switches it. Saved at once as `sidebar.parts`. Over the rows: the panel's size
//! (`sidebar.scale`, − and +) and its shape (`sidebar.shape`, three to pick from). It goes with the gear again, Escape or
//! a click outside it (main.rs: its own window beside the panel's).

use std::time::Instant;

use tiny_skia::{Color, PixmapMut};

use crate::draw::Painter;
use crate::sidepanel::{self, Part};

pub const W: u32 = 300;
/// its corners
const R: f32 = 24.0;
const HEAD: f32 = 56.0;
/// the size and the shape, under the title: a line each
const TOOL: f32 = 30.0;
const TOOLS: f32 = 2.0 * TOOL + 6.0 + 14.0;
const ROW: f32 = 44.0;
/// a row and the space under it
const STEP: f32 = 48.0;
/// how far the pointer goes before a press is a drag
const SLOP: f32 = 4.0;

fn pad() -> f32 { crate::draw::pad_in(R, W as f32, 2000.0, 12.0) }
pub fn height() -> u32 { (2.0 * pad() + HEAD + TOOLS + STEP * Part::ALL.len() as f32 - (STEP - ROW)).ceil() as u32 }
/// the top of the row at `i`
fn row_y(i: usize) -> f32 { pad() + HEAD + TOOLS + i as f32 * STEP }
/// the place a row held with its top at `top` would land in
fn slot_of(top: f32, n: usize) -> usize { ((top - row_y(0)) / STEP).round().clamp(0.0, n.saturating_sub(1) as f32) as usize }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Row(usize), Reset, Smaller, Bigger, Shape(u8) }

/// a row held: which (in the list), where it was taken (pointer y minus its top), where the
/// pointer went down and is now, and whether it has moved past the slop yet
pub struct Drag { pub from: usize, grab: f32, y0: f32, y: f32, pub moved: bool }

pub struct State {
    pub list: Vec<(Part, bool)>,
    pub hover: Option<Hit>,
    pub drag: Option<Drag>,
    /// each part's row as drawn: its top, its switch's knob (0 off … 1 on), how pointed at; and
    /// the Reset button's
    y: [f32; 7], knob: [f32; 7], lit: [f32; 7], reset: f32,
    /// − and + pointed at, each shape pointed at, where the picked shape's marker is
    tools: [f32; 5], seg: f32,
    last: Option<Instant>, seen: bool,
    pub moving: bool,
}

impl State {
    pub fn new() -> State {
        let list = sidepanel::parts();
        State { list, hover: None, drag: None, y: [0.0; 7], knob: [0.0; 7], lit: [0.0; 7], reset: 0.0, tools: [0.0; 5], seg: 0.0, last: None, seen: false, moving: false }
    }
    /// the order shown: as saved, or with the held row where it would land
    pub fn order(&self) -> Vec<(Part, bool)> {
        match &self.drag {
            Some(d) if d.moved => sidepanel::moved(&self.list, d.from, slot_of(d.y - d.grab, self.list.len())),
            _ => self.list.clone(),
        }
    }
    /// a press on it: a row is held (a drag, or a click once it's let go); Reset puts back the
    /// panel as it came. Whether what's saved changed
    pub fn press(&mut self, hit: Option<Hit>, y: f32) -> bool {
        match hit {
            Some(Hit::Row(i)) if i < self.list.len() => { self.drag = Some(Drag { from: i, grab: y - row_y(i), y0: y, y, moved: false }); false }
            Some(Hit::Reset) => {
                self.list = sidepanel::parse(&serde_json::Value::Null);
                sidepanel::save(&self.list);
                true
            }
            // (5 % a click, within 80 … 130 %)
            Some(Hit::Smaller) if sidepanel::scale() > 0.8 => sidepanel::save_scale(sidepanel::scale() - 0.05),
            Some(Hit::Bigger) if sidepanel::scale() < 1.3 => sidepanel::save_scale(sidepanel::scale() + 0.05),
            Some(Hit::Shape(x)) if x != sidepanel::shape() => sidepanel::save_shape(x),
            _ => false,
        }
    }
    /// the pointer moved with a row held: whether the order shown changed (the panel follows it,
    /// not saved yet)
    pub fn drag_to(&mut self, y: f32) -> bool {
        let before = self.order();
        let Some(d) = &mut self.drag else { return false };
        d.y = y;
        if !d.moved && (y - d.y0).abs() > SLOP { d.moved = true; }
        let after = self.order();
        if after != before { sidepanel::set_live(Some(after)); true } else { false }
    }
    /// let go: a drag puts the row where it is, a click switches it. Whether what's saved changed
    pub fn release(&mut self) -> bool {
        let order = self.order();
        let Some(d) = self.drag.take() else { return false };
        if d.moved {
            // (where it's dropped: from there it glides into its place)
            self.list = order;
        } else if let Some(x) = self.list.get_mut(d.from) { x.1 = !x.1; }
        sidepanel::save(&self.list);
        sidepanel::set_live(None);
        true
    }
    /// gone mid-drag (closed): nothing moved
    pub fn cancel(&mut self) {
        if self.drag.take().is_some_and(|d| d.moved) { sidepanel::set_live(None); }
    }
    /// a frame on: every row eased towards where it goes
    fn tick(&mut self) {
        // (changed elsewhere meanwhile (Settings, another screen): as saved)
        if self.drag.is_none() { self.list = sidepanel::parts(); }
        let dt = self.last.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.05);
        self.last = Some(Instant::now());
        let scale = crate::draw::anim_scale();
        let a = if scale <= 0.0 || !self.seen { 1.0 } else { 1.0 - (-dt / (0.07 * scale)).exp() };
        let mut moving = false;
        let mut ease = |v: &mut f32, to: f32, snap: f32| { *v += (to - *v) * a; if (to - *v).abs() < snap { *v = to; } if *v != to { moving = true; } };
        let order = self.order();
        let held = self.drag.as_ref().filter(|d| d.moved).map(|d| (self.list[d.from].0, d.y - d.grab));
        let n = order.len();
        for (slot, (p, on)) in order.iter().enumerate() {
            let i = p.idx();
            match held {
                // (the one held: under the pointer, kept within the list)
                Some((hp, top)) if hp == *p => self.y[i] = top.clamp(row_y(0) - 8.0, row_y(n - 1) + 8.0),
                _ => ease(&mut self.y[i], row_y(slot), 0.25),
            }
            ease(&mut self.knob[i], *on as u8 as f32, 0.005);
            ease(&mut self.lit[i], (self.hover == Some(Hit::Row(slot)) && self.drag.is_none()) as u8 as f32, 0.005);
        }
        ease(&mut self.reset, (self.hover == Some(Hit::Reset)) as u8 as f32, 0.005);
        let tools = [Hit::Smaller, Hit::Bigger, Hit::Shape(0), Hit::Shape(1), Hit::Shape(2)];
        for (i, t) in tools.into_iter().enumerate() { ease(&mut self.tools[i], (self.hover == Some(t)) as u8 as f32, 0.005); }
        ease(&mut self.seg, sidepanel::shape() as f32, 0.003);
        self.seen = true;
        self.moving = moving || held.is_some_and(|(_, top)| top != top.clamp(row_y(0) - 8.0, row_y(n - 1) + 8.0));
    }
}

fn fade(c: Color, k: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * k).clamp(0.0, 1.0)); x }

/// the sheet on a canvas `w` × `h` px; its rows and button (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    st.tick();
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let mark = c.m("secondary_container", (79, 79, 79), 1.0);
    // the card: as the side panel's own (the island's fill, the style's edge, its finish)
    let edge = fade(accent, 0.5);
    Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, R * s, c.drop_fill(), s, crate::draw::rim(edge, c.drop_fill()));
    crate::finish::panel(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s);
    crate::finish::lava(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, accent, 0.0);
    crate::finish::waves(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, accent, 0.0, 0.8);
    let mut hits = Vec::new();
    let pd = pad();
    // the title, what to do, and Reset
    p.text_k(&mut pm, "Side panel", (pd + 4.0) * s, (pd + 14.0) * s, 15.0 * s, text, 5);
    // (smaller when it's longer in your language)
    let hint = crate::i18n::tr("Switch parts on or off, drag to move them");
    let room = wf - 2.0 * pd - 8.0;
    let hp = (11.0 * (room * s / p.width_k(hint, 11.0 * s, 0).max(1.0)).min(1.0)).max(8.0);
    p.text_k(&mut pm, hint, (pd + 4.0) * s, (pd + 36.0) * s, hp * s, sub, 0);
    let rl = crate::i18n::tr("Reset");
    let rw = p.width_k(rl, 11.0 * s, 0) / s + 20.0;
    let (rx, ry) = (wf - pd - rw, pd + 2.0);
    if st.reset > 0.001 { Painter::pill(&mut pm, rx * s, ry * s, rw * s, 26.0 * s, crate::draw::theme_corner(26.0, 0.0).min(9.0) * s, fade(highest, st.reset)); }
    p.text_k(&mut pm, rl, (rx + 10.0) * s, (ry + 13.0) * s, 11.0 * s, crate::draw::lerp(sub, text, st.reset), 0);
    hits.push((rx, ry, rw, 26.0, Hit::Reset));
    // its size: − 100 % +; its shape: three side by side, the one picked marked
    let (lx, lw) = (pd + 4.0, wf - 2.0 * pd - 4.0);
    let label = 64.0;
    let rb = crate::draw::theme_corner(TOOL, 0.0).min(TOOL / 2.0);
    let size_y = pd + HEAD;
    p.text_k(&mut pm, "Size", lx * s, (size_y + TOOL / 2.0) * s, 12.0 * s, sub, 5);
    let z = sidepanel::scale();
    let (bx0, bx1) = (lx + label, lx + lw - TOOL);
    for (i, (bx, icon, hit, can)) in [(bx0, "remove", Hit::Smaller, z > 0.8), (bx1, "add", Hit::Bigger, z < 1.3)].into_iter().enumerate() {
        let lit = st.tools[i] * can as u8 as f32;
        Painter::pill(&mut pm, bx * s, size_y * s, TOOL * s, TOOL * s, rb * s, crate::draw::lerp(high, highest, lit));
        crate::cc::glyph_f(p, &mut pm, icon, bx + TOOL / 2.0, size_y + TOOL / 2.0, 16.0, if can { text } else { fade(sub, 0.45) }, s, false);
        hits.push((bx, size_y, TOOL, TOOL, hit));
    }
    let pct = format!("{} %", (z * 100.0).round() as i32);
    let tw = p.width_k(&pct, 13.0 * s, 0) / s;
    p.text_k(&mut pm, &pct, ((bx0 + TOOL + bx1) / 2.0 - tw / 2.0) * s, (size_y + TOOL / 2.0) * s, 13.0 * s, text, 0);
    let shape_y = size_y + TOOL + 6.0;
    p.text_k(&mut pm, "Shape", lx * s, (shape_y + TOOL / 2.0) * s, 12.0 * s, sub, 5);
    let (gx, gw) = (lx + label, lw - label);
    Painter::pill(&mut pm, gx * s, shape_y * s, gw * s, TOOL * s, rb * s, high);
    let sw = gw / sidepanel::SHAPES.len() as f32;
    let rm = crate::draw::theme_corner(TOOL - 6.0, 0.0).min((TOOL - 6.0) / 2.0);
    Painter::pill(&mut pm, (gx + 3.0 + st.seg * sw) * s, (shape_y + 3.0) * s, (sw - 6.0) * s, (TOOL - 6.0) * s, rm * s, mark);
    for (i, (_, name)) in sidepanel::SHAPES.iter().enumerate() {
        let x = gx + i as f32 * sw;
        let on = (1.0 - (st.seg - i as f32).abs()).clamp(0.0, 1.0);
        if st.tools[2 + i] > 0.001 && on < 0.5 { Painter::pill(&mut pm, (x + 3.0) * s, (shape_y + 3.0) * s, (sw - 6.0) * s, (TOOL - 6.0) * s, rm * s, fade(highest, st.tools[2 + i])); }
        // (smaller when it's longer in your language)
        let name = crate::i18n::tr(name);
        let px = (11.0 * ((sw - 10.0) * s / p.width_k(name, 11.0 * s, 0).max(1.0)).min(1.0)).max(8.0);
        let nw = p.width_k(name, px * s, 0) / s;
        p.text_k(&mut pm, name, (x + sw / 2.0 - nw / 2.0) * s, (shape_y + TOOL / 2.0) * s, px * s, crate::draw::lerp(sub, text, on.max(st.tools[2 + i] * 0.6)), 0);
        hits.push((x, shape_y, sw, TOOL, Hit::Shape(i as u8)));
    }
    // the rows: the one held drawn last, over the others
    let order = st.order();
    let held = st.drag.as_ref().filter(|d| d.moved).map(|d| st.list[d.from].0);
    let (rx, rw) = (pd, wf - 2.0 * pd);
    let rr = crate::draw::theme_corner(ROW, 0.0).min(12.0);
    let draw_row = |p: &mut Painter, pm: &mut PixmapMut, part: Part, on: bool, lifted: bool| {
        let i = part.idx();
        let y = st.y[i];
        let lit = if lifted { 1.0 } else { st.lit[i] };
        // (no fill of its own, minimal: one under the pointer or held is lit)
        if lit > 0.001 { Painter::pill(pm, rx * s, y * s, rw * s, ROW * s, rr * s, fade(if lifted { highest } else { high }, lit)); }
        // (the grip: two columns of dots)
        let dot = crate::draw::lerp(sub, text, lit * 0.5);
        for col in 0..2 { for r in 0..3 { Painter::pill(pm, (rx + 12.0 + col as f32 * 5.0) * s, (y + ROW / 2.0 - 6.5 + r as f32 * 5.0) * s, 3.0 * s, 3.0 * s, 1.5 * s, dot); } }
        let ink = crate::draw::lerp(sub, text, 0.35 + 0.65 * st.knob[i]);
        crate::cc::glyph_f(p, pm, part.icon(), rx + 42.0, y + ROW / 2.0, 18.0, ink, s, false);
        // (the name, smaller when it's long in your language)
        let name = crate::i18n::tr(part.name());
        let room = rw - 60.0 - 56.0;
        let px = (13.0 * (room * s / p.width_k(name, 13.0 * s, 0).max(1.0)).min(1.0)).max(9.0);
        p.text_k(pm, name, (rx + 60.0) * s, (y + ROW / 2.0) * s, px * s, ink, 0);
        // (the switch: its knob sliding across, the track filling with the accent)
        let (tw, th) = (36.0, 20.0);
        let (tx, ty) = (rx + rw - 12.0 - tw, y + (ROW - th) / 2.0);
        let k = st.knob[i];
        Painter::pill(pm, tx * s, ty * s, tw * s, th * s, th / 2.0 * s, crate::draw::lerp(highest, accent, k));
        let d = 14.0;
        let kx = tx + 3.0 + (tw - 6.0 - d) * k;
        Painter::pill(pm, kx * s, (ty + (th - d) / 2.0) * s, d * s, d * s, d / 2.0 * s, crate::draw::lerp(sub, c_on(p), k));
        let _ = on;
    };
    for (part, on) in order.iter().filter(|x| Some(x.0) != held) { draw_row(p, &mut pm, *part, *on, false); }
    if let Some((part, on)) = order.iter().find(|x| Some(x.0) == held) { draw_row(p, &mut pm, *part, *on, true); }
    if st.drag.is_none() { for i in 0..order.len() { hits.push((rx, row_y(i), rw, ROW, Hit::Row(i))); } }
    hits
}

fn c_on(p: &Painter) -> Color { p.colors.m("on_primary", (0, 0, 0), 1.0) }

#[cfg(test)]
mod tests {
    use super::*;

    fn st(list: Vec<(Part, bool)>) -> State { State { list, hover: None, drag: None, y: [0.0; 7], knob: [0.0; 7], lit: [0.0; 7], reset: 0.0, tools: [0.0; 5], seg: 0.0, last: None, seen: false, moving: false } }
    fn def() -> Vec<(Part, bool)> { sidepanel::parse(&serde_json::Value::Null) }

    /// a row held and moved past the slop lands in the slot under it; the order shown follows the
    /// pointer, the rows in between make room
    #[test]
    fn dragging_reorders() {
        let mut s = st(def());
        s.drag = Some(Drag { from: 0, grab: 10.0, y0: row_y(0) + 10.0, y: row_y(0) + 10.0, moved: false });
        // (inside the slop: nothing moves)
        let before = s.order();
        s.drag.as_mut().unwrap().y += SLOP - 1.0;
        assert_eq!(s.order(), before);
        for to in 0..s.list.len() {
            let mut t = st(def());
            t.drag = Some(Drag { from: 0, grab: 10.0, y0: row_y(0) + 10.0, y: row_y(to) + 10.0, moved: to != 0 });
            let o = t.order();
            assert_eq!(o[to], def()[0]);
            assert_eq!(o, sidepanel::moved(&def(), 0, to));
        }
        // (dragged past either end: the first or the last place)
        let mut t = st(def());
        t.drag = Some(Drag { from: 2, grab: 0.0, y0: row_y(2), y: -500.0, moved: true });
        assert_eq!(t.order()[0], def()[2]);
        t.drag.as_mut().unwrap().y = 5000.0;
        assert_eq!(*t.order().last().unwrap(), def()[2]);
    }

    /// the slot for a row's top: the nearest place, never past the ends
    #[test]
    fn slots() {
        assert_eq!(slot_of(row_y(0), 7), 0);
        assert_eq!(slot_of(row_y(3) + STEP * 0.4, 7), 3);
        assert_eq!(slot_of(row_y(3) + STEP * 0.6, 7), 4);
        assert_eq!(slot_of(-100.0, 7), 0);
        assert_eq!(slot_of(9000.0, 7), 6);
        // (the sheet is tall enough for every row)
        assert!(row_y(Part::ALL.len() - 1) + ROW + pad() <= height() as f32);
    }
}
