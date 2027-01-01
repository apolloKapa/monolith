//! The widgets' Paper look: ink on a sheet of paper. A cream sheet with its fibres, a fine double
//! rule round it, the shell's (serif) words in blue-black ink, brick red for the one thing that
//! matters, drawings as an engraver cuts them: outlines and hatching, no greys. In dark mode it's a
//! dark sheet and pale ink.
//!
//! How full something is, is strokes of a pen, side by side round a dial or along a ruler. To a new
//! reading they're drawn one after the other, blue-black, then green, ochre, orange and red; back down the
//! last ones are taken off again (`Reading`).
//!
//! On its own: nothing here is shared with another look but the shell's own helpers.

use crate::draw::{c, Painter};
use crate::faces::{fill, opt_num, opt_on, opt_str, stroke, Buttons, Now};
use crate::wfaces::{elide, fit_px, icon, lh};
use crate::wmanga::kept;
use std::f32::consts::{PI, TAU};
use tiny_skia::{Color, FillRule, LineCap, Mask, Paint, Path, PathBuilder, Pixmap, PixmapMut, Rect, Stroke, Transform};

// ── the inks ──

/// #rrggbb, `a` of it
fn hex(v: u32, a: f32) -> Color { c((v >> 16) as u8, (v >> 8) as u8, v as u8, (a.clamp(0.0, 1.0) * 255.0) as u8) }
/// `a` toward `b`
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let m = |k: u32| { let (x, y) = ((a >> k & 255) as f32, (b >> k & 255) as f32); ((x + (y - x) * t.clamp(0.0, 1.0)).round() as u32) << k };
    m(16) | m(8) | m(0)
}

/// the sheet and its inks: by day, or at night (the Paper style itself in dark mode; with any other
/// style it's a light sheet, as Manga's is)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sheet { night: bool }
impl Sheet {
    fn now() -> Sheet {
        #[cfg(test)]
        if let Some(night) = test::NIGHT.with(|n| n.get()) { return Sheet { night }; }
        let f = crate::fx::colors();
        Sheet { night: f.text[1] > f.panel[1] && crate::settings::current()["theme"]["style"].as_str() == Some("paper") }
    }
    fn pick(self, day: u32, night: u32) -> u32 { if self.night { night } else { day } }
    /// the paper, and where it's a little darker, at its edges
    fn page(self) -> u32 { self.pick(0xf7f3ea, 0x2a251e) }
    fn edge(self) -> u32 { self.pick(0xe9e1d0, 0x1d1914) }
    /// a second sheet on it (a photo's mount, a calendar's leaf)
    fn leaf(self) -> u32 { self.pick(0xfdfbf6, 0x352f27) }
    fn ink(self) -> u32 { self.pick(0x26272d, 0xefe7d7) }
    /// quieter words
    fn soft(self) -> u32 { self.pick(0x6b6355, 0xb3a792) }
    /// the fine rules
    fn rule(self) -> u32 { self.pick(0xa99d88, 0x6d6250) }
    fn red(self) -> u32 { self.pick(0x9c3a2b, 0xe08570) }
    fn blue(self) -> u32 { self.pick(0x2f5277, 0x8fb4d6) }
    fn ochre(self) -> u32 { self.pick(0xc1892a, 0xe0b354) }
    fn green(self) -> u32 { self.pick(0x4a7a3d, 0x93bd7f) }
    /// the ink of a stroke at `v` of the way round: blue-black, green from 60 %, ochre from 70 %, orange, red from 87 %
    fn level(self, v: f32) -> u32 {
        let l = [(0.5, self.blue()), (0.6, self.green()), (0.7, self.ochre()), (0.79, self.pick(0xb8602a, 0xe08f50)), (0.87, self.pick(0xa82f27, 0xea6c5a))];
        if v <= l[0].0 { return l[0].1; }
        l.windows(2).find(|q| v < q[1].0).map_or(l[4].1, |q| mix(q[0].1, q[1].1, (v - q[0].0) / (q[1].0 - q[0].0)))
    }
}

/// a number written in the ink of `v`: by day a little darker than its strokes, to be read
fn level_word(t: Sheet, v: f32) -> u32 { if v <= 0.6 { t.ink() } else if t.night { t.level(v) } else { mix(t.level(v), t.ink(), 0.35) } }

// ── the pen ──

fn rr(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> { let mut pb = PathBuilder::new(); push_rr(&mut pb, x, y, w, h, r); pb.finish() }
fn push_rr(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if w <= 0.0 || h <= 0.0 { return; }
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if r < 0.3 { if let Some(q) = Rect::from_xywh(x, y, w, h) { pb.push_rect(q); } return; }
    let k = r * 0.4477;
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
}
fn ring(x: f32, y: f32, r: f32) -> Option<Path> { PathBuilder::from_circle(x, y, r.max(0.1)) }
fn mask(pm: &PixmapMut, path: &Path) -> Option<Mask> { let mut m = Mask::new(pm.width(), pm.height())?; m.fill_path(path, FillRule::Winding, true, Transform::identity()); Some(m) }
/// lines with round ends, inside `clip`
fn pen(pm: &mut PixmapMut, pb: PathBuilder, col: Color, wide: f32, clip: Option<&Mask>) {
    let Some(q) = pb.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.stroke_path(&q, &paint, &Stroke { width: wide.max(0.4), line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), clip);
}
fn dash(pb: &mut PathBuilder, a: (f32, f32), b: (f32, f32)) { pb.move_to(a.0, a.1); pb.line_to(b.0, b.1); }
/// a fine rule
fn rule(pm: &mut PixmapMut, x0: f32, x1: f32, y: f32, s: f32, col: Color) { if x1 > x0 && let Some(q) = Rect::from_xywh(x0, (y - s * 0.5).round(), x1 - x0, s.max(1.0)) { let mut p = Paint::default(); p.set_color(col); pm.fill_rect(q, &p, Transform::identity(), None); } }
/// a rule with a lozenge in its middle, as between a page's parts
fn ornament(pm: &mut PixmapMut, x0: f32, x1: f32, y: f32, s: f32, t: Sheet) {
    let (cx, r) = ((x0 + x1) / 2.0, 2.6 * s);
    rule(pm, x0, cx - r * 2.4, y, s * 0.8, hex(t.rule(), 1.0)); rule(pm, cx + r * 2.4, x1, y, s * 0.8, hex(t.rule(), 1.0));
    lozenge(pm, cx, y, r, hex(t.red(), 1.0));
}
fn lozenge(pm: &mut PixmapMut, x: f32, y: f32, r: f32, col: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(x, y - r); pb.line_to(x + r, y); pb.line_to(x, y + r); pb.line_to(x - r, y); pb.close();
    if let Some(q) = pb.finish() { fill(pm, &q, col); }
}
/// hatching inside a shape: slanted lines `gap` apart
fn hatch(pm: &mut PixmapMut, shape: &Path, gap: f32, wide: f32, col: Color) {
    let Some(m) = mask(pm, shape) else { return };
    let b = shape.bounds();
    let mut pb = PathBuilder::new();
    let mut x = b.left() - b.height();
    while x < b.right() { dash(&mut pb, (x, b.bottom()), (x + b.height(), b.top())); x += gap.max(1.2); }
    pen(pm, pb, col, wide, Some(&m));
}
/// drawn on a small picture of its own, then laid there (a mask as big as the widget is slow)
fn local(pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), room: f32, draw: impl FnOnce(&mut PixmapMut, f32, f32)) {
    let (ox, oy) = ((x - room).floor(), (y - room).floor());
    let Some(mut l) = Pixmap::new((w + 2.0 * room + 2.0).ceil().max(1.0) as u32, (h + 2.0 * room + 2.0).ceil().max(1.0) as u32) else { return };
    draw(&mut l.as_mut(), x - ox, y - oy);
    crate::draw::blit_over(pm, &l, ox as i32, oy as i32, None);
}
struct Dice(u32);
impl Dice { fn n(&mut self, lo: f32, hi: f32) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; lo + (hi - lo) * (self.0 >> 8) as f32 / 16_777_216.0 } }

// ── the sheet ──

/// the sheet's corner (logical): barely round, unless Rounding says
pub fn corner(o: &serde_json::Value, w: f32, h: f32) -> f32 { crate::faces::plate_r(o, 4.0, w, h) }
fn solid(o: &serde_json::Value) -> f32 { if opt_str(o, "background", "") == "clear" { 0.0 } else { (opt_num(o, "bgOpacity", 1.0) as f32).clamp(0.0, 1.0) } }

/// the sheet with its rules. Returns how far in what's on it starts (px)
fn sheet(pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet, seed: u32) -> f32 {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let r = corner(n.o, w / s, h / s) * s;
    let (a, grain) = (solid(n.o), opt_on(n.o, "grain", true));
    if a > 0.001 { kept(pm, &format!("paper|{t:?}|{a}|{r}|{grain}|{seed}"), true, |pm| page(pm, w, h, r, s, a, t, grain, seed)); }
    (w.min(h) * 0.1).clamp(12.0 * s, 20.0 * s).max(r * 0.32 + 5.0 * s)
}
#[allow(clippy::too_many_arguments)]
fn page(pm: &mut PixmapMut, w: f32, h: f32, r: f32, s: f32, a: f32, t: Sheet, grain: bool, seed: u32) {
    let Some(mut l) = Pixmap::new(pm.width(), pm.height()) else { return };
    // (a little darker toward the edges, as old paper is)
    let part = |v: u32| [(v & 255) as f32, (v >> 8 & 255) as f32, (v >> 16 & 255) as f32];
    let (mid, rim) = (part(t.page()), part(t.edge()));
    let reach = (w.min(h) * 0.42).min(90.0 * s);
    for (i, q) in l.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % w as usize) as f32, (i / w as usize) as f32);
        let k = 1.0 - (x.min(w - x).min(y).min(h - y) / reach).min(1.0);
        for b in 0..3 { q[b] = (mid[b] + (rim[b] - mid[b]) * k * k) as u8; }
        q[3] = 255;
    }
    {
        let l = &mut l.as_mut();
        if grain {
            // (its fibres, and a speck here and there)
            let mut d = Dice(seed.wrapping_mul(2_654_435_761) | 1);
            let (mut dark, mut light) = (PathBuilder::new(), PathBuilder::new());
            for i in 0..((w * h) / (s * s) / 420.0).clamp(24.0, 1400.0) as usize {
                let (x, y, long, turn) = (d.n(0.0, w), d.n(0.0, h), d.n(3.0, 13.0) * s, d.n(0.0, PI));
                let pb = if i % 2 == 0 { &mut dark } else { &mut light };
                pb.move_to(x, y); pb.quad_to(x + long * 0.5 * turn.cos() + d.n(-2.0, 2.0) * s, y + long * 0.5 * turn.sin(), x + long * turn.cos(), y + long * turn.sin());
            }
            pen(l, dark, hex(t.pick(0x8a7a5c, 0x000000), t.pick(20, 34) as f32 / 100.0), 0.6 * s, None);
            pen(l, light, hex(t.pick(0xffffff, 0x9a8a6c), t.pick(60, 14) as f32 / 100.0), 0.6 * s, None);
            for _ in 0..((w * h) / (s * s) / 2600.0).clamp(4.0, 160.0) as usize { if let Some(q) = ring(d.n(0.0, w), d.n(0.0, h), d.n(0.3, 0.8) * s) { fill(l, &q, hex(t.pick(0x6b5636, 0xb8a684), 0.3)); } }
        }
        // (the double rule: a firm line, a fine one inside it)
        for (e, wide, a) in [(4.5f32, 1.1f32, 0.75f32), (7.2, 0.6, 0.55)] {
            if let Some(q) = rr(e * s, e * s, w - 2.0 * e * s, h - 2.0 * e * s, (r - e * s * 0.8).max(0.0)) { stroke(l, &q, hex(t.pick(0x5a5144, 0xa89a80), a), wide * s); }
        }
    }
    let Some(mut cut) = Pixmap::new(pm.width(), pm.height()) else { return };
    crate::draw::exact(|| Painter::pill_plain(&mut cut.as_mut(), 0.0, 0.0, w, h, r, hex(0xffffff, 1.0)));
    for (q, m) in l.data_mut().chunks_exact_mut(4).zip(cut.data().chunks_exact(4)) {
        let v = (m[3] as f32 * a) as u32;
        if v < 255 { for b in q { *b = (*b as u32 * v / 255) as u8; } }
    }
    crate::draw::blit_over(pm, &l, 0, 0, None);
}

// ── words ──

/// one line as big as its box allows (cut with … when it would get too small to read), its middle at
/// `mid`; `at`: 0 left, 0.5 centred, 1 right. Returns where it starts and ends
#[allow(clippy::too_many_arguments)]
fn put(p: &mut Painter, pm: &mut PixmapMut, w: &str, (x, mid, wide, tall): (f32, f32, f32, f32), s: f32, k: u8, col: u32, at: f32) -> (f32, f32) {
    if wide < 2.0 || tall < 2.0 || w.is_empty() { return (x, x); }
    let w = crate::i18n::tr(w);
    let least = (9.0 * s).min(tall);
    let mut px = fit_px(p, w, k, wide, tall).max(least);
    while px > least && p.width_k(w, px, k) > wide { px = (px * 0.97).max(least); }
    let w = elide(p, w, px, k, wide);
    let tw = p.width_k(&w, px, k);
    let x = x + (wide - tw).max(0.0) * at;
    p.text_k(pm, &w, x, mid, px, hex(col, 1.0), k);
    (x, x + tw)
}
/// a heading: its icon and words, a rule under them. Returns where it ends
#[allow(clippy::too_many_arguments)]
fn heading(p: &mut Painter, pm: &mut PixmapMut, g: &str, w: &str, m: f32, room: f32, px: f32, s: f32, t: Sheet) -> f32 {
    icon(p, pm, g, m + px * 0.6, m + px * 0.5, px * 1.2, hex(t.red(), 1.0), false);
    put(p, pm, w, (m + px * 1.55, m + px * 0.5, room - px * 1.55, px * 1.4), s, 3, t.ink(), 0.0);
    let y = m + px * 1.45;
    rule(pm, m, pm.width() as f32 - m, y, s * 0.9, hex(t.rule(), 1.0));
    y + 2.0 * s
}

// ── readings, stroke by stroke ──

/// the way from one reading to the next: from, to, since when
struct Reading { from: f32, to: f32, since: std::time::Instant }
thread_local! {
    /// by the widget's kind and which of its readings
    static READ: std::cell::RefCell<std::collections::HashMap<(String, usize), Reading>> = Default::default();
    /// the desktop's widget is being drawn, which can ask for frames; the editor's, the lock
    /// screen's and one under a window show each reading at once
    pub static LIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// how long the pen takes (s): the further, the longer, but there before the next reading
fn pen_time(far: f32) -> f32 { crate::draw::ms(320.0 + 560.0 * far.min(1.0)) }
fn read_at(r: &Reading, secs: f32) -> f32 {
    // (an even hand: it starts at once and only slows at the very end)
    let x = (secs / pen_time((r.to - r.from).abs()).max(0.001)).clamp(0.0, 1.0);
    r.from + (r.to - r.from) * if x < 0.8 { x * 1.125 } else { 1.0 - (1.0 - x).powi(2) * 2.5 }
}
/// how far the strokes have got for a reading of `v`, and whether the pen is still at it
fn reading(kind: &str, i: usize, v: f32) -> (f32, bool) {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    if !LIVE.with(|f| f.get()) || !crate::draw::animations_on() { return (v, false); }
    READ.with(|f| {
        let (mut f, now) = (f.borrow_mut(), std::time::Instant::now());
        // (a clean sheet when it first comes)
        let e = f.entry((kind.to_string(), i)).or_insert(Reading { from: 0.0, to: v, since: now });
        let at = read_at(e, e.since.elapsed().as_secs_f32());
        // (less than half a stroke isn't worth taking up the pen)
        if (e.to - v).abs() >= 0.012 { *e = Reading { from: at, to: v, since: now }; }
        (at, (at - e.to).abs() > 1e-4)
    })
}
/// a widget of this kind has strokes being drawn (and a moment more, for the last picture)
pub fn moving(kind: &str) -> bool {
    crate::draw::animations_on() && READ.with(|f| f.borrow().iter().any(|(k, e)| k.0 == kind && e.since.elapsed().as_secs_f32() < pen_time((e.to - e.from).abs()) + 0.1))
}
/// how much of stroke `i` of `n` is drawn when the pen is `v` of the way: 0..1
fn drawn(v: f32, i: usize, n: usize) -> f32 { let k = (v * n as f32 - i as f32).clamp(0.0, 1.0); if k < 0.02 { 0.0 } else { k } }

/// a dial of `STROKES` strokes, from lower left round the top to lower right
const STROKES: usize = 45;
const FROM: f32 = 0.75 * PI;
const ROUND: f32 = 1.5 * PI;
fn dial_at(i: usize) -> (f32, f32) { let a = FROM + ROUND * i as f32 / (STROKES - 1) as f32; (a.cos(), a.sin()) }
/// what's printed on it: the fine rings, and where each stroke will go
fn dial_print(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32, t: Sheet) {
    let arc = |pm: &mut PixmapMut, r: f32, wide: f32, a: f32| {
        let mut pb = PathBuilder::new();
        for i in 0..=60 { let q = FROM + ROUND * i as f32 / 60.0; let at = (x + r * q.cos(), y + r * q.sin()); if i == 0 { pb.move_to(at.0, at.1) } else { pb.line_to(at.0, at.1) } }
        pen(pm, pb, hex(t.rule(), a), wide, None);
    };
    arc(pm, r, 0.9 * s, 1.0); arc(pm, r * 0.7, 0.6 * s, 0.7);
    let mut pb = PathBuilder::new();
    for i in 0..STROKES { let (cx, cy) = dial_at(i); let long = if i % 11 == 0 { 0.74 } else { 0.88 }; dash(&mut pb, (x + cx * r * 0.95, y + cy * r * 0.95), (x + cx * r * long, y + cy * r * long)); }
    pen(pm, pb, hex(t.rule(), 0.75), 0.6 * s, None);
}
/// the strokes, up to `v`: each drawn from the rim inwards, the one under the pen thick and wet
#[allow(clippy::too_many_arguments)]
fn dial_ink(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32, t: Sheet, v: f32, going: bool) {
    let wide = (r * 0.055).max(1.0 * s);
    // (at rest there's no half a stroke)
    let v = if going { v } else { (v * STROKES as f32).round() / STROKES as f32 };
    let mut i = 0;
    while i < STROKES {
        // (the ones of one colour together)
        let col = t.level(i as f32 / (STROKES - 1) as f32);
        let mut pb = PathBuilder::new();
        while i < STROKES && t.level(i as f32 / (STROKES - 1) as f32) == col {
            let k = drawn(v, i, STROKES);
            if k > 0.0 { let (cx, cy) = dial_at(i); dash(&mut pb, (x + cx * r * 0.96, y + cy * r * 0.96), (x + cx * r * (0.96 - 0.22 * k), y + cy * r * (0.96 - 0.22 * k))); }
            i += 1;
        }
        pen(pm, pb, hex(col, 1.0), wide, None);
    }
    if going && v > 0.0 {
        let i = ((v * STROKES as f32) as usize).min(STROKES - 1);
        let ((cx, cy), k) = (dial_at(i), 0.96 - 0.22 * drawn(v, i, STROKES));
        if let Some(q) = ring(x + cx * r * k, y + cy * r * k, wide * 1.25) { fill(pm, &q, hex(t.level(i as f32 / (STROKES - 1) as f32), 1.0)); }
    }
}
/// a ruler of slanted strokes, inked from the left
#[allow(clippy::too_many_arguments)]
fn ruler(pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), v: f32, going: bool, ink: &dyn Fn(f32) -> u32, s: f32, t: Sheet) {
    if w < 4.0 || h < 2.0 { return; }
    if let Some(q) = rr(x, y, w, h, 1.5 * s) { fill(pm, &q, hex(t.leaf(), 0.55)); stroke(pm, &q, hex(t.rule(), 1.0), 0.9 * s); }
    let (e, lean) = (2.2 * s, (h - 4.4 * s).max(1.0) * 0.35);
    let gap = (h * 0.3).clamp(3.0 * s, 7.0 * s);
    let n = (((w - 2.0 * e - lean) / gap) as usize).max(2);
    let step = (w - 2.0 * e - lean - gap * 0.4) / (n - 1) as f32;
    // (at rest there's no half a stroke)
    let v = if going { v } else { (v * n as f32).round() / n as f32 };
    let mut i = 0;
    while i < n {
        let col = ink(i as f32 / (n - 1) as f32);
        let mut pb = PathBuilder::new();
        while i < n && ink(i as f32 / (n - 1) as f32) == col {
            let k = drawn(v, i, n);
            if k > 0.0 { let x = x + e + gap * 0.2 + step * i as f32; dash(&mut pb, (x + lean, y + e + s * 0.4), (x + lean * (1.0 - k), y + e + s * 0.4 + (h - 2.0 * e - 0.8 * s) * k)); }
            i += 1;
        }
        pen(pm, pb, hex(col, 1.0), gap * 0.42, None);
    }
}

/// a button: an outline in ink (`full`: a solid stamp); hatched with the pointer over it
#[allow(clippy::too_many_arguments)]
fn key(pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), r: f32, col: u32, full: bool, hover: bool, z: f32, t: Sheet) {
    local(pm, (x, y, w, h), 2.0 * z, |pm, x, y| {
        let Some(q) = rr(x, y, w, h, r) else { return };
        fill(pm, &q, if full { hex(col, 1.0) } else { hex(t.leaf(), 0.8) });
        if hover { hatch(pm, &q, 3.4 * z, 0.8 * z, if full { hex(t.page(), 0.35) } else { hex(col, 0.4) }); }
        stroke(pm, &q, hex(col, 1.0), 1.1 * z);
        if full && let Some(i) = rr(x + 2.2 * z, y + 2.2 * z, w - 4.4 * z, h - 4.4 * z, (r - 2.2 * z).max(0.0)) { stroke(pm, &i, hex(t.page(), 0.55), 0.7 * z); }
    });
}

// ── the looks ──

pub fn paint(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, kind: &str, well: Option<&crate::faces::Well>) -> Buttons {
    let t = Sheet::now();
    match kind {
        "clock" => clock(p, pm, s, n, t),
        "date" => date(p, pm, s, n, t),
        "weather" => weather(p, pm, s, n, t),
        "media" => return music(p, pm, s, n, t),
        "visualizer" => visualizer(p, pm, s, n, t),
        "calendar" => calendar(p, pm, s, n, t),
        "usage" => usage(p, pm, s, n, t),
        "cpu" | "ram" | "temp" | "disk" | "battery" => metric(p, pm, s, n, t, kind),
        "github" => github(p, pm, s, n, t, &crate::github::days()),
        "notes" => notes(p, pm, s, n, t),
        "text" => words(p, pm, s, n, t),
        "image" => picture(p, pm, s, n, t),
        "user" => return user(p, pm, s, n, t),
        "greeting" => greeting(p, pm, s, n, t),
        "notifications" => notifications(p, pm, s, n, t),
        "wellbeing" => if let Some(d) = well { wellbeing(p, pm, s, n, t, d) },
        "fingerprint" => fingerprint(p, pm, s, n, t),
        _ => {}
    }
    Buttons::new()
}

/// the time as a title page's: big, the date under it between two rules, the seconds round a small ring
fn clock(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 7);
    let secs = opt_on(n.o, "showSeconds", true);
    let r = if secs { (h * 0.15).min(w * 0.075) } else { 0.0 };
    let gap = if secs { r * 0.6 } else { 0.0 };
    let mut under = Vec::new();
    if opt_on(n.o, "showDate", true) { let d = crate::wfaces::today(); under.push(format!("{} {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon))); }
    if crate::faces::hour12(n.o) { under.push(if crate::stats::clock_parts().0.0 < 12 { "AM" } else { "PM" }.into()); }
    let under = under.join(" · ");
    let foot = if under.is_empty() { 0.0 } else { h * 0.19 };
    let (wide, tall) = (w - 2.0 * m - 2.0 * r - gap, h - 2.0 * m - foot);
    let time = format!("{:02}:{:02}", n.hms.0, n.hms.1);
    // (its size by the widest digits: it stays put as the minutes go)
    let px = fit_px(p, "88:88", 0, wide, tall * 1.2);
    let tw = p.width_k(&time, px, 0);
    let (x, mid) = ((w - tw - 2.0 * r - gap) / 2.0, m + tall / 2.0);
    if !under.is_empty() {
        let y = h - m - foot * 0.42;
        let (a, b) = put(p, pm, &under, (m + 14.0 * s, y, w - 2.0 * m - 28.0 * s, foot * 0.92), s, 0, t.soft(), 0.5);
        rule(pm, m, a - 7.0 * s, y, s * 0.8, hex(t.rule(), 1.0)); rule(pm, b + 7.0 * s, w - m, y, s * 0.8, hex(t.rule(), 1.0));
    }
    crate::digitfade::text_k(p, pm, 0, &time, x, mid, px, hex(t.ink(), 1.0), 0);
    if secs {
        let (cx, cy) = (x + tw + gap + r, mid);
        let mut pb = PathBuilder::new();
        for i in 0..60 { let a = TAU * i as f32 / 60.0 - PI / 2.0; let k = if i % 5 == 0 { 0.82 } else { 0.9 }; dash(&mut pb, (cx + r * a.cos(), cy + r * a.sin()), (cx + r * k * a.cos(), cy + r * k * a.sin())); }
        pen(pm, pb, hex(t.rule(), 0.9), 0.7 * s, None);
        // (a red stroke for each second that's gone)
        let mut pb = PathBuilder::new();
        for i in 0..=n.hms.2 as usize { let a = TAU * i as f32 / 60.0 - PI / 2.0; dash(&mut pb, (cx + r * a.cos(), cy + r * a.sin()), (cx + r * 0.8 * a.cos(), cy + r * 0.8 * a.sin())); }
        pen(pm, pb, hex(t.red(), 1.0), (r * 0.055).max(0.9 * s), None);
        let px = fit_px(p, "88", 3, r * 1.05, r * 1.1);
        let sw = p.width_k("88", px, 3);
        crate::digitfade::text_k(p, pm, 1, &format!("{:02}", n.hms.2), cx - sw / 2.0, cy, px, hex(t.ink(), 1.0), 3);
    }
}

/// a leaf of a tear-off calendar, the next ones under it
fn date(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 23);
    let d = crate::wfaces::today();
    let side = (h - 2.0 * m - 4.0 * s).min(w * 0.34);
    let (x, y) = (m + 1.0 * s, (h - side) / 2.0 - 1.0 * s);
    for i in (0..3).rev() { let e = i as f32 * 2.0 * s; if let Some(q) = rr(x + e, y + e, side, side, 1.5 * s) { fill(pm, &q, hex(t.leaf(), 1.0)); stroke(pm, &q, hex(t.pick(0x5a5144, 0xa89a80), 0.9), 0.9 * s); } }
    let top = side * 0.3;
    if let Some(q) = rr(x, y, side, top, 1.5 * s) { fill(pm, &q, hex(t.red(), 1.0)); }
    put(p, pm, crate::wfaces::month3(d.mon), (x + side * 0.12, y + top * 0.52, side * 0.76, top * 0.8), s, 3, t.pick(0xfdfbf6, 0x241c16), 0.5);
    // (where it's torn off)
    let mut pb = PathBuilder::new();
    let mut at = x + 3.0 * s; while at < x + side - 3.0 * s { dash(&mut pb, (at, y + top + 2.5 * s), (at + 1.6 * s, y + top + 2.5 * s)); at += 4.4 * s; }
    pen(pm, pb, hex(t.rule(), 1.0), 0.8 * s, None);
    put(p, pm, &d.mday.to_string(), (x + side * 0.08, y + top + (side - top) * 0.54, side * 0.84, (side - top) * 0.98), s, 0, t.ink(), 0.5);
    let (x, room) = (x + side + m + 3.0 * s, w - side - 3.0 * m - 4.0 * s);
    put(p, pm, crate::wfaces::day(d.wday), (x, h * 0.36, room, h * 0.38), s, 0, t.ink(), 0.0);
    rule(pm, x, x + room, h * 0.55, s * 0.9, hex(t.red(), 0.9));
    put(p, pm, &format!("{} {}", crate::wfaces::month(d.mon), d.year), (x, h * 0.7, room, h * 0.21), s, 0, t.soft(), 0.0);
}

// ── the weather, engraved ──

fn sun(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32, t: Sheet) {
    // (a long ray, a short one, in turn)
    for i in 0..24 {
        let (a, long) = (TAU * i as f32 / 24.0, if i % 2 == 0 { 1.62 } else { 1.38 });
        let mut pb = PathBuilder::new();
        if i % 2 == 0 {
            let e = 0.055;
            pb.move_to(x + r * 1.16 * (a - e).cos(), y + r * 1.16 * (a - e).sin()); pb.line_to(x + r * long * a.cos(), y + r * long * a.sin()); pb.line_to(x + r * 1.16 * (a + e).cos(), y + r * 1.16 * (a + e).sin()); pb.close();
            if let Some(q) = pb.finish() { fill(pm, &q, hex(t.red(), 1.0)); }
        } else { dash(&mut pb, (x + r * 1.16 * a.cos(), y + r * 1.16 * a.sin()), (x + r * long * a.cos(), y + r * long * a.sin())); pen(pm, pb, hex(t.ink(), 0.9), (r * 0.04).max(0.8 * s), None); }
    }
    let Some(q) = ring(x, y, r) else { return };
    fill(pm, &q, hex(t.ochre(), 1.0));
    // (shaded on the side away from the light)
    if let Some(cut) = lune(x, y, r, 0.42) { hatch(pm, &cut, (r * 0.13).max(2.0 * s), (r * 0.035).max(0.6 * s), hex(t.pick(0x5a3a10, 0x3a2608), 0.95)); }
    stroke(pm, &q, hex(t.pick(0x26272d, 0x1a1510), 1.0), (r * 0.06).max(1.1 * s));
}
/// the part of a disc past a smaller arc, at its lower right: a shadow (or, turned, a new moon)
fn lune(x: f32, y: f32, r: f32, thick: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let (a0, a1) = (-0.25 * PI, 0.75 * PI);
    for i in 0..=30 { let a = a0 + (a1 - a0) * i as f32 / 30.0; let q = (x + r * a.cos(), y + r * a.sin()); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    let (dx, dy) = (0.25f32 * PI).sin_cos();
    for i in 0..=30 { let f = 1.0 - i as f32 / 30.0; let a = a0 + (a1 - a0) * f; let k = 1.0 - thick * 2.0 * (f * PI).sin() * 0.5 * 1.6; let along = (a.cos() * dx + a.sin() * dy).max(0.0); let _ = along; pb.line_to(x + r * k * a.cos(), y + r * k * a.sin()); }
    pb.close(); pb.finish()
}
fn moon(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32, t: Sheet) {
    // (a crescent: the disc without a second one over its upper right)
    let mut pb = PathBuilder::new();
    let (ox, oy, k) = (0.42 * r, -0.3 * r, 0.86 * r);
    let d = ox.hypot(oy);
    let to = oy.atan2(ox);
    let half = ((r * r + d * d - k * k) / (2.0 * d * r)).clamp(-1.0, 1.0).acos();
    for i in 0..=48 { let a = to + half + (TAU - 2.0 * half) * i as f32 / 48.0; let q = (x + r * a.cos(), y + r * a.sin()); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    let (hx, hy) = (r * (to - half).cos() - ox, r * (to - half).sin() - oy);
    let start = hy.atan2(hx);
    let (ex, ey) = (r * (to + half).cos() - ox, r * (to + half).sin() - oy);
    let mut end = ey.atan2(ex);
    while end > start { end -= TAU; }
    for i in 0..=32 { let a = start + (end - start) * i as f32 / 32.0; pb.line_to(x + ox + k * a.cos(), y + oy + k * a.sin()); }
    pb.close();
    let Some(q) = pb.finish() else { return };
    fill(pm, &q, hex(t.pick(0xe6dcc4, 0xe9dcc0), 1.0));
    hatch(pm, &q, (r * 0.17).max(2.2 * s), (r * 0.035).max(0.6 * s), hex(t.pick(0x5a5144, 0x7a6a50), 0.8));
    stroke(pm, &q, hex(t.pick(0x26272d, 0xefe7d7), 1.0), (r * 0.055).max(1.0 * s));
    for (dx, dy, k) in [(0.72f32, -0.62f32, 0.2f32), (0.42, 0.08, 0.13), (1.08, -0.02, 0.12)] { star(pm, x + dx * r, y + dy * r, k * r, hex(t.red(), 1.0)); }
}
fn star(pm: &mut PixmapMut, x: f32, y: f32, r: f32, col: Color) {
    let mut pb = PathBuilder::new();
    for i in 0..8 { let (a, k) = (TAU * i as f32 / 8.0 - PI / 2.0, if i % 2 == 0 { r } else { r * 0.28 }); let q = (x + k * a.cos(), y + k * a.sin()); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    pb.close(); if let Some(q) = pb.finish() { fill(pm, &q, col); }
}
/// a cloud `wide` across, its flat foot at `y`, `grown` px bigger all round
fn cloud_shape(x: f32, y: f32, wide: f32, grown: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for (dx, dy, r) in [(-0.27f32, 0.13f32, 0.13f32), (-0.1, 0.2, 0.2), (0.12, 0.17, 0.165), (0.29, 0.11, 0.11)] { pb.push_circle(x + dx * wide, y - dy * wide, r * wide + grown); }
    push_rr(&mut pb, x - 0.4 * wide - grown, y - 0.24 * wide - grown, 0.8 * wide + 2.0 * grown, 0.24 * wide + 2.0 * grown, 0.12 * wide + grown);
    pb.finish()
}
fn cloud(pm: &mut PixmapMut, x: f32, y: f32, wide: f32, s: f32, t: Sheet, heavy: bool) {
    let e = (wide * 0.016).max(1.0 * s);
    if let Some(q) = cloud_shape(x, y, wide, e) { fill(pm, &q, hex(t.ink(), 1.0)); }
    let Some(q) = cloud_shape(x, y, wide, 0.0) else { return };
    fill(pm, &q, hex(t.leaf(), 1.0));
    // (level lines at its foot, closer the lower: how an engraver shades a cloud)
    if let Some(m) = mask(pm, &q) {
        let mut pb = PathBuilder::new();
        let (mut up, mut gap) = (0.025 * wide, 0.032 * wide);
        while up < wide * if heavy { 0.3 } else { 0.19 } { let f = up / (0.3 * wide); dash(&mut pb, (x - wide * (0.5 - 0.34 * f), y - up), (x + wide * (0.5 - 0.1 * f), y - up)); up += gap; gap *= if heavy { 1.05 } else { 1.18 }; }
        pen(pm, pb, hex(t.ink(), if heavy { 0.8 } else { 0.6 }), (wide * 0.009).max(0.7 * s), Some(&m));
    }
}
/// the weather as an engraving, `side` big round (`x`, `y`)
fn picture_of(pm: &mut PixmapMut, name: &str, x: f32, y: f32, side: f32, s: f32, t: Sheet) {
    let light = |pm: &mut PixmapMut, x: f32, y: f32, r: f32| if t.night { moon(pm, x, y, r, s, t) } else { sun(pm, x, y, r, s, t) };
    let has = |l: &[&str]| l.iter().any(|q| name.contains(q));
    if has(&["clear", "sunny"]) { return light(pm, x, y, side * 0.29); }
    let falls = has(&["rain", "snow", "thunder", "bolt", "drizzle", "sleet", "hail"]);
    if has(&["partly"]) { light(pm, x + side * 0.17, y - side * 0.12, side * 0.2); }
    let foot = y + side * if falls { 0.1 } else { 0.25 };
    cloud(pm, x, foot, side * 0.95, s, t, falls || has(&["fog"]));
    let line = (side * 0.026).max(1.1 * s);
    if has(&["fog"]) {
        for i in 0..3 {
            let (y, e) = (foot + side * (0.08 + 0.085 * i as f32), side * (0.05 + 0.05 * ((i * 2) % 3) as f32));
            let mut pb = PathBuilder::new();
            pb.move_to(x - side * 0.44 + e, y);
            for k in 0..6 { let x0 = x - side * 0.44 + e + k as f32 * side * 0.13; pb.quad_to(x0 + side * 0.065, y + side * if k % 2 == 0 { -0.035 } else { 0.035 }, x0 + side * 0.13, y); }
            pen(pm, pb, hex(t.soft(), 1.0), line * 0.8, None);
        }
    }
    if has(&["thunder", "bolt"]) {
        let mut pb = PathBuilder::new();
        for (i, (dx, dy)) in [(0.04f32, 0.0f32), (-0.12, 0.19), (-0.01, 0.19), (-0.07, 0.38), (0.13, 0.13), (0.02, 0.13), (0.12, 0.0)].into_iter().enumerate() { let q = (x + dx * side, foot + dy * side - side * 0.03); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        pb.close();
        if let Some(q) = pb.finish() { fill(pm, &q, hex(t.ochre(), 1.0)); stroke(pm, &q, hex(t.ink(), 1.0), line * 0.6); }
    } else if falls {
        let mut pb = PathBuilder::new();
        for i in 0..5 {
            let (dx, dy) = (x + (i as f32 - 2.0) * side * 0.15, foot + side * if i % 2 == 0 { 0.1 } else { 0.16 });
            if has(&["snow", "hail", "sleet"]) { if i % 2 == 0 || side > 60.0 * s { for k in 0..3 { let a = PI * k as f32 / 3.0 + 0.5; let r = side * 0.042; dash(&mut pb, (dx - r * a.cos(), dy + side * 0.04 - r * a.sin()), (dx + r * a.cos(), dy + side * 0.04 + r * a.sin())); } } }
            else { dash(&mut pb, (dx + side * 0.025, dy - side * 0.03), (dx - side * 0.035, dy + side * if has(&["drizzle"]) { 0.05 } else { 0.13 })); }
        }
        pen(pm, pb, hex(t.blue(), 1.0), if has(&["snow", "hail", "sleet"]) { line * 0.6 } else { line * 0.9 }, None);
    }
}

fn weather(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 31);
    let (g, temp, what, city) = match n.weather {
        Some(q) => (crate::desk::weather_icon(q.code, q.day), format!("{}°", q.temp.round()), crate::desk::describe(q.code), q.city.as_str()),
        None => ("cloud", "--°".to_string(), "No weather yet", ""),
    };
    let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
    let side = (ih * 0.78).min(iw * 0.44);
    picture_of(pm, g, w - m - side * 0.5, m + ih * 0.36, side, s, t);
    put(p, pm, &temp, (m, m + ih * 0.26, iw - side - 6.0 * s, ih * 0.6), s, 0, t.ink(), 0.0);
    rule(pm, m, m + (iw - side) * 0.72, m + ih * 0.56, s * 0.9, hex(t.red(), 0.9));
    put(p, pm, what, (m, m + ih * 0.71, iw * 0.82, ih * 0.2), s, 3, t.ink(), 0.0);
    put(p, pm, city, (m, m + ih * 0.91, iw * 0.82, ih * 0.16), s, 0, t.soft(), 0.0);
}

// ── the music ──

fn stamp(t: f64) -> String { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) }
/// the cover pasted in with paper corners, the buttons in outline, the song a line being inked
fn music(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) -> Buttons {
    use crate::faces::{NEXT, PLAY, PREV, SEEK};
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let e = (sheet(pm, s, n, t, 47) - 16.0 * s).max(0.0);
    let z = ((w - 2.0 * e) / 400.0).min((h - 2.0 * e) / 176.0).max(0.05);
    let (ox, oy) = (e, (h - 176.0 * z) / 2.0);
    let lw = (w - 2.0 * e) / z;
    let (q, has) = (n.media, !n.media.title.is_empty());
    let (x, right) = (136.0, lw - 21.0);
    let (px, py) = ((x + right) / 2.0, 91.0);
    let btn = [("skip_previous", PREV, px - 52.0, 16.0), (if has && q.playing { "pause" } else { "play_arrow" }, PLAY, px, 21.0), ("skip_next", NEXT, px + 52.0, 16.0)];
    // (the cover by a few of its dots: another song's may come at the same place)
    let art = n.art.map(|a| a.data().iter().step_by(a.data().len() / 97 + 1).fold(a.width(), |k, b| (k ^ *b as u32).wrapping_mul(16_777_619)));
    let key_ = format!("papermusic|{t:?}|{}|{}|{}|{}|{:?}|{art:?}|{e}", q.title, q.artist, q.playing, q.len as u64, n.hover);
    kept(pm, &key_, false, |pm| {
        let (cx, cy, side) = (ox + 22.0 * z, oy + 20.0 * z, 96.0 * z);
        mount(pm, (cx, cy, side, side), z, t, |pm| match n.art.filter(|_| has) {
            Some(a) => crate::wfaces::cover(pm, a, cx, cy, side, side, 0.0, 1.0),
            None => { if let Some(q) = rr(cx, cy, side, side, 0.0) { fill(pm, &q, hex(t.edge(), 1.0)); hatch(pm, &q, 6.0 * z, 0.6 * z, hex(t.rule(), 0.7)); } icon(p, pm, "music_note", cx + side / 2.0, cy + side / 2.0, side * 0.5, hex(t.red(), 1.0), true); }
        });
        let name = elide(p, if has { &q.title } else { crate::i18n::tr("Nothing playing") }, 18.0 * z, 3, (right - x) * z);
        p.text_k(pm, &name, ox + x * z, oy + 29.0 * z, 18.0 * z, hex(t.ink(), 1.0), 3);
        let by = elide(p, &q.artist, 13.0 * z, 0, (right - x) * z);
        p.text_k(pm, &by, ox + x * z, oy + 50.0 * z, 13.0 * z, hex(t.soft(), 1.0), 0);
        for (g, id, bx, r) in btn {
            let full = id == PLAY;
            key(pm, (ox + (bx - r) * z, oy + (py - r) * z, 2.0 * r * z, 2.0 * r * z), r * z, if full { t.red() } else { t.ink() }, full, n.hover == Some(id), z, t);
            icon(p, pm, g, ox + bx * z, oy + py * z, r * 1.2 * z, hex(if full { t.page() } else { t.ink() }, 1.0), true);
        }
        let end = if has && q.len > 0.0 { stamp(q.len) } else if has { "--:--".into() } else { "0:00".into() };
        let ew = p.width_k(&end, 11.0 * z, 0);
        p.text_k(pm, &end, ox + right * z - ew, oy + 154.0 * z, 11.0 * z, hex(t.soft(), 1.0), 0);
        rule(pm, ox + 22.0 * z, ox + right * z, oy + 139.0 * z, z, hex(t.rule(), 1.0));
    });
    let frac = if has && q.len > 0.0 { (q.pos / q.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (bx, by, bw) = (ox + 22.0 * z, oy + 139.0 * z, (right - 22.0) * z);
    if frac > 0.0 { let mut pb = PathBuilder::new(); dash(&mut pb, (bx, by), (bx + bw * frac, by)); pen(pm, pb, hex(t.red(), 1.0), 2.6 * z, None); }
    if has && q.len > 0.0 { let at = bx + (bw * frac).clamp(5.0 * z, bw - 5.0 * z); lozenge(pm, at, by, 7.0 * z, hex(t.page(), 1.0)); lozenge(pm, at, by, 5.4 * z, hex(t.red(), 1.0)); }
    p.text_k(pm, &if has { stamp(q.pos) } else { "0:00".into() }, bx, oy + 154.0 * z, 11.0 * z, hex(t.soft(), 1.0), 0);
    let mut hits: Buttons = btn.iter().map(|q| { let r = q.3.max(18.0); ((ox + (q.2 - r) * z) / s, (oy + (py - r) * z) / s, 2.0 * r * z / s, 2.0 * r * z / s, q.1) }).collect();
    if has && q.len > 0.0 { hits.push((bx / s, (by - 10.0 * z) / s, bw / s, 20.0 * z / s, SEEK)); }
    hits
}
/// a picture on a leaf of its own, held by four paper corners
fn mount(pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), z: f32, t: Sheet, draw: impl FnOnce(&mut PixmapMut)) {
    let e = 4.0 * z;
    if let Some(q) = rr(x - e, y - e, w + 2.0 * e, h + 2.0 * e, 0.0) { fill(pm, &q, hex(t.leaf(), 1.0)); }
    draw(pm);
    if let Some(q) = rr(x, y, w, h, 0.0) { stroke(pm, &q, hex(t.ink(), 0.8), 0.8 * z); }
    let c = (w.min(h) * 0.16).min(22.0 * z);
    for (cx, cy, dx, dy) in [(x - e, y - e, 1.0f32, 1.0f32), (x + w + e, y - e, -1.0, 1.0), (x - e, y + h + e, 1.0, -1.0), (x + w + e, y + h + e, -1.0, -1.0)] {
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy); pb.line_to(cx + dx * c, cy); pb.line_to(cx, cy + dy * c); pb.close();
        if let Some(q) = pb.finish() { fill(pm, &q, hex(t.edge(), 1.0)); stroke(pm, &q, hex(t.rule(), 1.0), 0.8 * z); }
    }
}

/// the sound as strokes of ink standing on a rule, a red tip on each (the visualiser's own settings,
/// but for its colours and fading)
fn visualizer(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 59);
    let mut v = crate::wfaces::vis_of(p, n.o, s, false);
    (v.fade, v.dynamic) = (false, false);
    let tall = h - 2.0 * m - 2.0 * s;
    if !v.mirror { rule(pm, m, w - m, if v.flip { m } else { m + tall + 1.0 * s }, s, hex(t.rule(), 1.0)); }
    for b in crate::wfaces::bars_of(m, m, w - 2.0 * m, tall, n.levels, n.editing, &v, 1.0) {
        block(pm, b.x, b.y, b.w, b.h, t.ink());
        // (in silence, a row of dots in ink)
        let tip = 2.4 * s;
        if b.h < 2.5 * tip { continue; }
        if !v.flip || v.mirror { block(pm, b.x, b.y, b.w, tip, t.red()); }
        if v.flip || v.mirror { block(pm, b.x, b.y + b.h - tip, b.w, tip, t.red()); }
    }
}
/// a straight block of ink, right onto the pixels (a hundred of these, sixty times a second)
fn block(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, col: u32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let over = |a: f32, b: f32, at: i32| (b.min(at as f32 + 1.0) - a.max(at as f32)).clamp(0.0, 1.0);
    let data = pm.data_mut();
    for py in (y.floor() as i32).max(0)..((y + h).ceil() as i32).min(ch) {
        let ky = over(y, y + h, py);
        for px in (x.floor() as i32).max(0)..((x + w).ceil() as i32).min(cw) {
            let a = ky * over(x, x + w, px);
            let q = &mut data[((py * cw + px) * 4) as usize..][..4];
            for (i, k) in [0, 8, 16].into_iter().enumerate() { q[i] = (q[i] as f32 * (1.0 - a) + (col >> k & 255) as f32 * a) as u8; }
            q[3] = (q[3] as f32 * (1.0 - a) + 255.0 * a) as u8;
        }
    }
}

// ── the month ──

fn calendar(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 67);
    let d = crate::wfaces::today();
    let head = (h * 0.1).clamp(14.0 * s, 34.0 * s);
    put(p, pm, &format!("{} {}", crate::wfaces::month(d.mon), d.year), (m, m + head * 0.5, w - 2.0 * m, head), s, 3, t.ink(), 0.5);
    ornament(pm, m, w - m, m + head + 4.0 * s, s, t);
    let (x0, y0) = (m, m + head + 9.0 * s);
    let (iw, ih) = (w - 2.0 * m, h - m - y0);
    // (the week starts on Monday: where the 1st falls)
    let first = ((d.wday + 7 - ((d.mday as usize - 1) % 7)) % 7 + 6) % 7;
    let days = crate::wfaces::month_days(d.year, d.mon) as usize;
    let rows = 1 + (first + days).div_ceil(7);
    let (cw, ch) = (iw / 7.0, ih / rows as f32);
    let (dx, r) = ((cw.min(ch) * 0.54).max(6.0 * s), cw.min(ch) * 0.47);
    let at = |i: usize, row: usize| (x0 + (i as f32 + 0.5) * cw, y0 + (row as f32 + 0.5) * ch);
    let heads = crate::cc::day_heads();
    let wide = heads.iter().map(|l| p.width_k(l, dx, 3)).fold(1.0, f32::max);
    let hpx = dx * (cw * 0.84 / wide).min(1.0);
    for (i, l) in heads.iter().enumerate() { let (cx, cy) = at(i, 0); let tw = p.width_k(l, hpx, 3); p.text_k(pm, l, cx - tw / 2.0, cy, hpx, hex(if i >= 5 { t.red() } else { t.soft() }, 1.0), 3); }
    for row in 1..rows { rule(pm, m, w - m, y0 + row as f32 * ch, s * 0.7, hex(t.rule(), if row == 1 { 1.0 } else { 0.4 })); }
    let off = crate::holidays::of_month(d.year, d.mon as u32 + 1);
    for day in 1..=days {
        let i = first + day - 1;
        let (cx, cy) = at(i % 7, 1 + i / 7);
        let (now, free) = (day == d.mday as usize, off >> day & 1 == 1);
        // (today is stamped, a holiday ringed)
        if now { if let Some(q) = ring(cx, cy, r) { fill(pm, &q, hex(t.red(), 1.0)); } if let Some(q) = ring(cx, cy, r - 1.8 * s) { stroke(pm, &q, hex(t.page(), 0.6), 0.7 * s); } }
        else if free && let Some(q) = ring(cx, cy, r) { stroke(pm, &q, hex(t.red(), 0.9), 1.0 * s); }
        let (txt, k) = (day.to_string(), if now || free { 3 } else { 0 });
        let tw = p.width_k(&txt, dx, k);
        p.text_k(pm, &txt, cx - tw / 2.0, cy, dx, hex(if now { t.page() } else if free { t.red() } else if i % 7 >= 5 { t.soft() } else { t.ink() }, 1.0), k);
    }
}

// ── the computer ──

/// three dials, a pen's strokes round each as far as it's used
fn usage(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 71);
    let y = &n.sys;
    let r = ((h - 1.5 * m) * 0.54).min(w / 6.0 * 0.86);
    let gb = y.mem_used as f64 / 1073741824.0;
    let all = [("CPU", y.cpu, format!("{}%", (y.cpu * 100.0).round())), ("Memory", y.mem, format!("{gb:.1}G")), ("Temp", (y.temp / 100.0).min(1.0), crate::stats::temp_text(y.temp, "°"))];
    // (the dial is open at its foot, where its name is: a little lower than the middle)
    let at = |i: usize| (w * (0.5 + (i as f32 - 1.0) * 0.31), h / 2.0 + r * 0.08);
    kept(pm, &format!("paperdials|{t:?}|{r}"), false, |pm| for i in 0..3 { let (cx, cy) = at(i); dial_print(pm, cx, cy, r, s, t); });
    for (i, (name, v, val)) in all.iter().enumerate() {
        let ((cx, cy), (shown, going)) = (at(i), reading("usage", i, *v));
        dial_ink(pm, cx, cy, r, s, t, shown, going);
        put(p, pm, val, (cx - r * 0.58, cy - r * 0.04, r * 1.16, r * 0.56), s, 3, level_word(t, shown), 0.5);
        put(p, pm, name, (cx - r * 0.47, cy + r * 0.7, r * 0.94, r * 0.36), s, 0, t.soft(), 0.5);
    }
}

/// one reading: its name, the number big, a ruler of strokes under it (a battery's has its knob)
fn metric(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet, kind: &str) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 83 + kind.len() as u32);
    let b = (kind == "battery").then(crate::wfaces::battery);
    let there = b.as_ref().is_none_or(|b| b.present);
    let (g, name, v) = match (kind, &b) {
        ("battery", Some(b)) => (if b.charging { "bolt" } else { "battery_full" }, if !b.present { "No battery" } else if b.full { "Fully charged" } else if b.charging { "Charging" } else { "Battery" }, b.level),
        ("ram", _) => ("memory_alt", "Memory", n.sys.mem),
        ("temp", _) => ("device_thermostat", "Temperature", (n.sys.temp / 100.0).min(1.0)),
        ("disk", _) => { let (used, all) = crate::wfaces::disk(); ("hard_drive", "Disk", if all > 0 { used as f32 / all as f32 } else { 0.0 }) }
        _ => ("developer_board", "CPU", n.sys.cpu),
    };
    let number = if !there { "--".into() } else if kind == "temp" { crate::stats::temp_text(n.sys.temp, "°") } else { format!("{}%", (v * 100.0).round()) };
    let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
    let px = (ih * 0.15).clamp(8.0 * s, 24.0 * s);
    let top = heading(p, pm, g, name, m, iw, px, s, t);
    let gh = (ih * 0.2).clamp(8.0 * s, 32.0 * s);
    let (shown, going) = reading(kind, 0, if there { v } else { 0.0 });
    // (a battery worries when it's low, the rest when they're high)
    let worry = if !there { 0.0 } else if kind == "battery" { 1.0 - shown } else { shown };
    put(p, pm, &number, (m, (top + h - m - gh) / 2.0, iw, (h - m - gh - top) * 1.05), s, 0, level_word(t, worry), 0.5);
    let knob = if b.is_some() { gh * 0.3 } else { 0.0 };
    // (a battery's strokes are all of the one ink it's at)
    let ink = |f: f32| if kind == "battery" { t.level(worry) } else { t.level(f) };
    ruler(pm, (m, h - m - gh, iw - knob, gh), shown, going, &ink, s, t);
    if knob > 0.0 && let Some(q) = rr(w - m - knob, h - m - gh * 0.72, knob, gh * 0.44, 0.8 * s) { fill(pm, &q, hex(t.rule(), 1.0)); }
}

/// the year in little squares: the more was done on a day, the closer they're hatched, then inked
fn github(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet, seen: &crate::github::Seen) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 97);
    let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
    let shown = if seen.loaded { seen.total.to_string() } else if seen.failed && !seen.user.is_empty() { "--".into() } else { "…".into() };
    let head = ih * 0.3;
    let (_, x) = put(p, pm, &shown, (m, m + head * 0.42, iw * 0.4, head * 1.1), s, 0, t.red(), 0.0);
    let x = x + 11.0 * s;
    put(p, pm, if seen.user.is_empty() { "Set a GitHub username" } else { &seen.user }, (x, m + head * 0.22, w - m - x, head * 0.46), s, 3, t.ink(), 0.0);
    put(p, pm, "contributions in the last year", (x, m + head * 0.66, w - m - x, head * 0.4), s, 0, t.soft(), 0.0);
    rule(pm, m, w - m, m + head + 1.0 * s, s * 0.8, hex(t.rule(), 1.0));
    let (top, tall) = (m + head + 7.0 * s, ih - head - 7.0 * s);
    let step = tall / 7.0;
    let cell = step * 0.82;
    let cols = crate::github::weeks(&seen.days);
    let fit = (((iw + step - cell) / step).floor() as usize).max(1);
    let cols = &cols[cols.len().saturating_sub(fit)..];
    let mut tiles: [PathBuilder; 5] = Default::default();
    let x0 = m + (iw - (cols.len() as f32 * step - (step - cell))).max(0.0) / 2.0;
    for (i, col) in cols.iter().enumerate() { for (j, d) in col.iter().enumerate() {
        let Some(d) = d else { continue };
        push_rr(&mut tiles[d.level.min(4) as usize], x0 + i as f32 * step, top + j as f32 * step, cell, cell, 0.0);
    } }
    for (l, pb) in tiles.into_iter().enumerate() {
        let Some(q) = pb.finish() else { continue };
        fill(pm, &q, hex(mix(t.leaf(), t.red(), [0.0, 0.2, 0.45, 0.72, 1.0][l]), if l == 0 { 0.7 } else { 1.0 }));
        stroke(pm, &q, hex(if l == 0 { t.rule() } else { t.red() }, if l == 0 { 0.7 } else { 0.9 }), 0.6 * s);
    }
}

// ── words ──

/// ruled paper with its red margin
fn notes(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 101);
    let top = heading(p, pm, "edit", "Notes", m, w - 2.0 * m, 14.0 * s, s, t) + 5.0 * s;
    let (px, x, room) = (13.0 * s, m + 20.0 * s, w - 2.0 * m - 22.0 * s);
    let step = (lh(p, px, 0) + 2.0 * s).max(4.0);
    let mut y = top + step;
    while y < h - m { rule(pm, m, w - m, y, s * 0.7, hex(t.blue(), 0.28)); y += step; }
    if let Some(q) = Rect::from_xywh((m + 13.0 * s).round(), top - 6.0 * s, s.max(1.0), h - m - top + 6.0 * s) { let mut k = Paint::default(); k.set_color(hex(t.red(), 0.55)); pm.fill_rect(q, &k, Transform::identity(), None); }
    // (every line stands on a rule; a lozenge in the margin where a note starts)
    let notes = crate::toolspage::notes();
    if notes.is_empty() { put(p, pm, "Nothing written yet", (x, top + step / 2.0, room, step), s, 0, t.soft(), 0.0); return; }
    crate::i18n::as_it_is(|| write_notes(p, pm, &notes.iter().map(|q| (q.title.trim(), q.content.as_str())).collect::<Vec<_>>(), (x, top, room, h - m), px, step, s, t));
}
#[allow(clippy::too_many_arguments)]
fn write_notes(p: &mut Painter, pm: &mut PixmapMut, notes: &[(&str, &str)], (x, top, room, end): (f32, f32, f32, f32), px: f32, step: f32, s: f32, t: Sheet) {
    let mut y = top;
    for (title, body) in notes {
        let mut lines: Vec<(String, u8)> = Vec::new();
        if !title.is_empty() { lines.push((title.to_string(), 3)); }
        for q in body.lines() { lines.extend(crate::faces::wrap_pub(p, q, px, room, 0).into_iter().map(|l| (l, 0))); }
        for (i, (l, k)) in lines.iter().enumerate() {
            if y + step > end { return; }
            if i == 0 { lozenge(pm, x - 13.5 * s, y + step / 2.0, 3.2 * s, hex(t.red(), 1.0)); }
            let l = elide(p, l, px, *k, room);
            p.text_k(pm, &l, x, y + step / 2.0, px, hex(if *k == 3 || title.is_empty() { t.ink() } else { t.soft() }, 1.0), *k);
            y += step;
        }
    }
}

/// your words, over as many lines as makes them biggest, between two ornaments
fn words(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 103);
    let e = if h > 90.0 * s { 9.0 * s } else { 0.0 };
    if e > 0.0 { let k = (w * 0.26).min(120.0 * s); ornament(pm, w / 2.0 - k, w / 2.0 + k, m + 3.0 * s, s, t); ornament(pm, w / 2.0 - k, w / 2.0 + k, h - m - 3.0 * s, s, t); }
    // (measured as drawn: your own words, not their translation's width)
    crate::i18n::as_it_is(|| {
        let own = match opt_str(n.o, "textContent", "") { "" => crate::i18n::tr("Write something here!"), t => t };
        let (iw, ih) = (w - 2.4 * m, h - 2.0 * m - 2.0 * e);
        let mut px = ih.min(140.0 * s);
        let (lines, tall) = loop {
            let l: Vec<String> = own.lines().flat_map(|l| crate::faces::wrap_pub(p, l, px, iw, 0)).collect();
            let tall = lh(p, px, 0);
            if px <= 9.0 * s || (l.len() as f32 * tall <= ih && l.iter().all(|x| p.width_k(x, px, 0) <= iw)) { break (l, tall); }
            px *= 0.92;
        };
        let lines = &lines[..lines.len().min(((ih / tall) as usize).max(1))];
        for (i, l) in lines.iter().enumerate() {
            let l = elide(p, l, px, 0, iw);
            let tw = p.width_k(&l, px, 0);
            p.text_k(pm, &l, (w - tw) / 2.0, h / 2.0 + (i as f32 + 0.5 - lines.len() as f32 / 2.0) * tall, px, hex(t.ink(), 1.0), 0);
        }
    });
}

/// a letterhead: the sun (the moon in dark mode), good morning, a rule
fn greeting(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let hr = n.hms.0;
    let m = sheet(pm, s, n, t, 107);
    let side = (h - 2.0 * m).min(w * 0.24);
    if t.night { moon(pm, m + side * 0.48, h * 0.5, side * 0.36, s, t) } else { sun(pm, m + side * 0.5, h * 0.5, side * 0.3, s, t) }
    let part = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
    let (x, room) = (m + side + m * 0.7, w - side - 2.7 * m);
    put(p, pm, &format!("{}, {}!", crate::i18n::tr(part), n.user), (x, h * 0.38, room, h * 0.36), s, 0, t.ink(), 0.0);
    rule(pm, x, x + room, h * 0.56, s * 0.9, hex(t.red(), 0.9));
    let what = match n.notes { 0 => crate::i18n::tr("Nothing new for you").to_string(), 1 => crate::i18n::tr("1 notification waiting").to_string(), k => crate::i18n::trf("{} notifications waiting", &[&k]) };
    put(p, pm, &what, (x, h * 0.71, room, h * 0.18), s, 0, t.soft(), 0.0);
}

/// a column of the paper: who, and what they said, a rule between
fn notifications(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 109);
    let px = 14.0 * s;
    let top = heading(p, pm, "notifications", "Notifications", m, w - 2.0 * m - 30.0 * s, px, s, t);
    let (iw, ih) = (w - 2.0 * m, h - top - m);
    if n.feed.is_empty() { put(p, pm, "All quiet…", (m, top + ih / 2.0, iw, 24.0 * s), s, 0, t.soft(), 0.5); return; }
    let r = 9.5 * s;
    if let Some(q) = ring(w - m - r, m + px * 0.5, r) { fill(pm, &q, hex(t.red(), 1.0)); }
    put(p, pm, &n.feed.len().min(99).to_string(), (w - m - r * 1.7, m + px * 0.5, r * 1.4, r * 1.4), s, 3, t.page(), 0.5);
    let (l1, l2) = (lh(p, 10.5 * s, 0), lh(p, 13.0 * s, 3));
    let row = l1 + l2 + 6.0 * s;
    let fit = ((ih / row).floor() as usize).max(1);
    for (i, note) in n.feed.iter().take(fit).enumerate() {
        let y = top + 2.0 * s + i as f32 * row;
        if i > 0 { rule(pm, m, w - m, y - s, s * 0.7, hex(t.rule(), 0.6)); }
        let app = elide(p, &if note.app.is_empty() { crate::i18n::tr("Notification").to_string() } else { crate::i18n::theirs(&note.app) }, 10.5 * s, 0, iw);
        p.text_k(pm, &app, m, y + l1 / 2.0 + s, 10.5 * s, hex(t.red(), 1.0), 0);
        let what = elide(p, &crate::i18n::theirs(&note.summary), 13.0 * s, 3, iw);
        p.text_k(pm, &what, m, y + l1 + l2 / 2.0 + s, 13.0 * s, hex(t.ink(), 1.0), 3);
    }
}

/// today at the screen, kept as a ledger: how long, against the goal, and the busiest apps
fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet, d: &crate::faces::Well) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = sheet(pm, s, n, t, 113);
    let px = (h * 0.065).clamp(10.0 * s, 22.0 * s);
    let top = heading(p, pm, "self_improvement", "Screen time", m, w - 2.0 * m, px, s, t);
    let (iw, ih) = (w - 2.0 * m, h - m - top);
    let share = d.total as f32 / if d.goal > 0 { d.goal } else { 8 * 3600 } as f32;
    put(p, pm, &crate::faces::fmt_short(d.total), (m, top + ih * 0.18, iw, ih * 0.34), s, 0, t.ink(), 0.0);
    let gh = (ih * 0.11).clamp(7.0 * s, 24.0 * s);
    ruler(pm, (m, top + ih * 0.37, iw, gh), share.min(1.0), false, &|f| if share >= 1.0 { t.red() } else { t.level(f * 0.8) }, s, t);
    let y0 = top + ih * 0.37 + gh + 5.0 * s;
    let row = ((h - m - y0) / 3.0).min(34.0 * s);
    if row < 11.0 * s { return; }
    for (i, (name, _, secs)) in d.top.iter().take(3).enumerate() {
        let (mid, tall) = (y0 + (i as f32 + 0.5) * row, (row * 0.82).min(20.0 * s));
        let (end, _) = put(p, pm, &crate::faces::fmt_short(*secs), (m + iw * 0.65, mid, iw * 0.35, tall), s, 3, t.ink(), 1.0);
        let (_, from) = put(p, pm, name, (m, mid, end - m - 12.0 * s, tall), s, 0, t.soft(), 0.0);
        // (dots lead from one to the other)
        let mut pb = PathBuilder::new();
        let mut x = from + 5.0 * s; while x < end - 4.0 * s { pb.push_circle(x, mid + tall * 0.2, 0.65 * s); x += 4.0 * s; }
        if let Some(q) = pb.finish() { fill(pm, &q, hex(t.rule(), 1.0)); }
    }
}

// ── you, a photo, your finger ──

/// your portrait mounted, the buttons in outline (held a second, a power button is hatched full and goes)
fn user(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) -> Buttons {
    use crate::faces::{LOCK, OFF, REBOOT, SETTINGS, SLEEP};
    let (fw, fh) = (pm.width() as f32, pm.height() as f32);
    let e = (sheet(pm, s, n, t, 127) - 15.0 * s).max(0.0);
    let k = ((fw - 2.0 * e) / 290.0).min((fh - 2.0 * e) / 150.0);
    let (iw, ih) = ((fw - 2.0 * e) / k, (fh - 2.0 * e) / k);
    let row = ih - 49.0;
    let mid = (14.0 + row) / 2.0;
    let r = 2.0 * k;
    let (x, right) = (100.0, iw - 17.0);
    let one = (right - 17.0 - 16.0) / 3.0;
    let mut b = vec![(x, mid - 32.0, right - x, 29.0, "person", n.user, SETTINGS), (x, mid + 3.0, right - x, 29.0, "lock", "Lock", LOCK)];
    for (i, (g, id)) in [("bedtime", SLEEP), ("restart_alt", REBOOT), ("power_settings_new", OFF)].into_iter().enumerate() { b.push((17.0 + i as f32 * (one + 8.0), row, one, 32.0, g, "", id)); }
    let (ax, ay, side) = (e + 21.0 * k, e + (mid - 31.0) * k, 62.0 * k);
    mount(pm, (ax, ay, side, side), k, t, |pm| match n.avatar {
        Some(a) => crate::wfaces::cover(pm, a, ax, ay, side, side, 0.0, 1.0),
        None => { if let Some(q) = rr(ax, ay, side, side, 0.0) { fill(pm, &q, hex(t.edge(), 1.0)); hatch(pm, &q, 5.0 * k, 0.6 * k, hex(t.rule(), 0.7)); } icon(p, pm, "person", ax + side / 2.0, ay + side / 2.0, side * 0.68, hex(t.ink(), 1.0), true); }
    });
    let mut hits = Buttons::new();
    for (bx, by, bw, bh, g, name, id) in b {
        let at = (e + bx * k, e + by * k, bw * k, bh * k);
        let (x, y, w, h) = at;
        let (level, flash) = n.hold.filter(|q| q.0 == id).map_or((0.0, 0.0), |q| (q.1, q.2));
        let full = id == OFF;
        let col = if full { t.red() } else { t.ink() };
        key(pm, at, r, col, full, n.hover == Some(id), k, t);
        // (held: pen strokes fill it from the left)
        if level > 0.001 {
            let mut pb = PathBuilder::new();
            let count = (w / (4.0 * k)) as usize;
            for i in 0..count { let q = drawn(level, i, count); if q > 0.0 { let x = x + (i as f32 + 0.5) * w / count as f32; dash(&mut pb, (x + 1.5 * k, y + 3.0 * k), (x + 1.5 * k - 3.0 * k * q, y + 3.0 * k + (h - 6.0 * k) * q)); } }
            pen(pm, pb, hex(t.ochre(), 1.0), 2.4 * k, None);
        }
        let ink = hex(if full { t.page() } else { t.ink() }, 1.0);
        if name.is_empty() { icon(p, pm, g, x + w / 2.0, y + h / 2.0, 18.0 * k, ink, true); } else {
            icon(p, pm, g, x + 17.0 * k, y + h / 2.0, 16.0 * k, hex(t.red(), 1.0), true);
            let name = elide(p, crate::i18n::tr(name), 13.0 * k, 3, w - 40.0 * k);
            p.text_k(pm, &name, x + 32.0 * k, y + h / 2.0, 13.0 * k, ink, 3);
        }
        if flash > 0.0 && let Some(q) = rr(x, y, w, h, r) { fill(pm, &q, hex(t.ochre(), 0.8 * flash)); }
        hits.push((x / s, y / s, w / s, h / s, id));
    }
    hits
}

/// a photo in an album
fn picture(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = (sheet(pm, s, n, t, 131) + 2.0 * s).round();
    let (iw, ih) = ((w - 2.0 * m).round(), (h - 2.0 * m).round());
    if iw < 4.0 || ih < 4.0 { return; }
    let own = opt_str(n.o, "imagePath", "");
    let path = if own.is_empty() { crate::settings::get("widgets.imagePath").as_str().unwrap_or("").to_string() } else { own.to_string() };
    let pic = crate::wfaces::pic_for(path.trim_start_matches("file://"), true, 1, iw, ih);
    mount(pm, (m, m, iw, ih), s, t, |pm| match pic {
        Some(pic) => crate::wfaces::cover(pm, &pic, m, m, iw, ih, 0.0, 1.0),
        None => { if let Some(q) = rr(m, m, iw, ih, 0.0) { fill(pm, &q, hex(t.edge(), 1.0)); hatch(pm, &q, 7.0 * s, 0.6 * s, hex(t.rule(), 0.6)); } icon(p, pm, "image", w / 2.0, h / 2.0, iw.min(ih) * 0.4, hex(t.red(), 1.0), true); }
    });
}

/// the box for a thumbprint on a form: a line reads it while it waits, a green tick for the right
/// one, red and a shake for a wrong one
fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (ok, shake, breath, wrong) = crate::wfaces::fp_moves(n);
    let there = n.fp.there || n.fp.st != 0 || n.editing;
    let m = sheet(pm, s, n, t, 137);
    let foot = (h * 0.17).min(30.0 * s);
    let r = (w - 2.0 * m).min(h - 2.0 * m - foot) / 2.0;
    let (cx, cy) = (w / 2.0 + shake * m * 0.6, m + (h - 2.0 * m - foot) / 2.0);
    let col = if ok > 0.0 { t.green() } else if wrong { t.red() } else if there { t.blue() } else { t.soft() };
    if let Some(q) = rr(cx - r * 0.94, cy - r * 0.94, r * 1.88, r * 1.88, 2.0 * s) { fill(pm, &q, hex(t.leaf(), 0.9)); stroke(pm, &q, hex(col, 1.0), 1.3 * s); }
    if let Some(q) = rr(cx - r * 0.86, cy - r * 0.86, r * 1.72, r * 1.72, 1.0 * s) { stroke(pm, &q, hex(col, 0.5), 0.7 * s); }
    let g = if ok > 0.0 { ("check", r * 1.2 * ok.min(1.1)) } else { ("fingerprint", r * 1.45) };
    icon(p, pm, g.0, cx, cy, g.1, hex(col, 1.0), ok > 0.0);
    if n.fp.st == 1 {
        let y = cy + (breath - 0.5) * r * 1.5;
        let mut pb = PathBuilder::new(); dash(&mut pb, (cx - r * 0.8, y), (cx + r * 0.8, y));
        pen(pm, pb, hex(t.red(), 1.0), 1.8 * s, None);
    }
    let say = if ok > 0.0 { "Welcome!" } else if wrong { "Not you!" } else if there { "Scan finger" } else { "No reader" };
    put(p, pm, say, (m, h - m - foot * 0.36, w - 2.0 * m, foot * 0.8), s, 3, if wrong { t.red() } else { t.ink() }, 0.5);
}

#[cfg(test)]
mod test {
    use crate::faces::Buttons;
    use tiny_skia::Pixmap;
    thread_local! { /// day or night, whatever the shell's own mode
        pub static NIGHT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) }; }
    /// every kind with these looks, and the size it's shown at here
    const ALL: [(&str, u32, u32); 21] = [("clock", 330, 160), ("date", 310, 125), ("weather", 290, 150), ("media", 400, 176), ("visualizer", 600, 150), ("calendar", 270, 250), ("usage", 310, 100),
        ("cpu", 180, 130), ("ram", 180, 130), ("temp", 180, 130), ("disk", 180, 130), ("battery", 180, 130), ("github", 560, 180), ("notes", 260, 280), ("text", 320, 130), ("image", 300, 200),
        ("user", 290, 150), ("greeting", 400, 130), ("notifications", 360, 190), ("wellbeing", 300, 230), ("fingerprint", 180, 200)];

    /// one drawn with made-up things to show (but for the disk, the battery and the notes: this computer's)
    #[allow(clippy::too_many_arguments)]
    fn show(p: &mut crate::draw::Painter, face: &str, kind: &str, w: u32, h: u32, s: u32, o: &serde_json::Value, hold: Option<(u8, f32, f32)>, st: u8, code: u32) -> (Pixmap, Buttons) {
        let media = crate::widgets::Media { title: "A Song With a Name".into(), artist: "Some Artist".into(), playing: true, pos: 1285.0, len: 2219.0, ..Default::default() };
        let weather = crate::desk::Weather { temp: 7.0, code, day: true, feels: 5.0, city: "Somewhere".into(), hours: vec![], rain: vec![], days: vec![], humid: None, wind: None, uv: None };
        let feed: Vec<crate::notify::Note> = [("Discord", "New message in #general"), ("Steam", "A download has finished"), ("", "A very long notification that can't possibly fit on one line of this widget")].iter().enumerate()
            .map(|(i, x)| crate::notify::Note { id: i as u32, app: x.0.into(), summary: x.1.into(), body: String::new(), actions: vec![], critical: false, quiet: false, icon: String::new(), expires: None, at: std::time::SystemTime::now(), paused: None, desktop: String::new(), born: std::time::Instant::now() }).collect();
        let levels: Vec<f32> = (0..36).map(|i| ((i as f32 * 0.7).sin() * 0.4 + 0.5) * (1.0 - i as f32 / 60.0)).collect();
        let spec = crate::widgets::from_items(&serde_json::json!([{"type": kind, "face": face, "x": 0, "y": 0, "w": w, "h": h, "opts": o}]), kind == "fingerprint").remove(0);
        assert_eq!((spec.face.as_str(), spec.w, spec.h), (face, w, h), "{kind}: not at the size asked for");
        let sys = crate::widgets::Sys { cpu: 0.35, mem: 0.91, temp: 68.0, mem_used: 6 << 30, mem_total: 31 << 30, ..Default::default() };
        let ctx = crate::widgets::Ctx { sys, weather: Some(&weather), feed: &feed, editing: false, frost: false, media: &media, art: None,
            hover: hold.map(|_| crate::faces::LOCK), notes: feed.len(), volume: 0.5, avatar: None, lyrics: None, levels: &levels, hold, fp: crate::widgets::Fp { st, t: 0.9, there: true } };
        let mut pm = Pixmap::new(w * s, h * s).unwrap();
        let hits = match kind {
            // (these two read files of this computer's: given a year and a day of their own)
            "github" | "wellbeing" => {
                let now = crate::faces::Now { hms: (12, 0, 0), user: "You", notes: 0, media: &media, art: None, hover: None, avatar: None, volume: 0.5, levels: &[], hold: None, fp: Default::default(), o, frost: false, sys: ctx.sys, weather: None, feed: &[], editing: false };
                let t = super::Sheet::now();
                if kind == "github" {
                    let days = (0..364u64).map(|i| crate::github::Day { date: format!("{}-{:02}-{:02}", 2026, i / 31 + 1, i % 28 + 1), count: i % 7, level: ((i * i / 5 + i) % 5) as u8 }).collect();
                    super::github(p, &mut pm.as_mut(), s as f32, &now, t, &crate::github::Seen { days, total: 1204, failed: false, user: "someone".into(), loaded: true });
                } else {
                    let top = [("Firefox", 7300), ("A terminal", 4100), ("Some game with a long name", 2000)].iter().map(|a| (a.0.to_string(), String::new(), a.1)).collect();
                    super::wellbeing(p, &mut pm.as_mut(), s as f32, &now, t, &crate::faces::Well { total: 15300, yesterday: 0, top, week: vec![], goal: 0 });
                }
                Buttons::new()
            }
            _ => crate::widgets::paint_as(p, pm.data_mut(), w * s, h * s, s as f32, &spec, &ctx, "You"),
        };
        for b in &hits { assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= w as f32 + 0.01 && b.1 + b.3 <= h as f32 + 0.01, "{kind} {b:?}"); }
        (pm, hits)
    }
    /// (PAPER_PNG=dir: the pictures kept there, their colours turned from the screen's order)
    fn keep(pm: &Pixmap, name: &str) {
        let Ok(d) = std::env::var("PAPER_PNG") else { return };
        let mut pm = pm.clone();
        for q in pm.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
        pm.save_png(format!("{d}/{name}.png")).unwrap();
    }

    fn every(face: &str) {
        let mut p = crate::draw::Painter::new();
        let none = serde_json::json!({});
        for night in [false, true] {
            NIGHT.with(|n| n.set(Some(night)));
            for (kind, w, h) in ALL {
                for (what, w, h, s) in [("usual", w, h, 1), ("sharp", w, h, 2), ("small", 1, 1, 1), ("big", 9999, 9999, 1)] {
                    // (at night only the pictures worth looking at)
                    if night && what != "sharp" { continue; }
                    // (as small or big as the look's own limits let it)
                    let (w, h) = if matches!(what, "small" | "big") { let (w, h) = crate::wspec::size(&serde_json::json!({"type": kind, "face": face, "w": w, "h": h})); (w as u32, h as u32) } else { (w, h) };
                    // (the biggest visualiser is a screen wide: its height's enough)
                    let (pm, hits) = show(&mut p, face, kind, w, h, s, &none, None, 0, 2);
                    assert!(pm.data().chunks_exact(4).filter(|q| q[3] > 200).count() > pm.data().len() / 8, "{kind} {what}: a card");
                    assert_eq!(hits.len(), match kind { "media" => 4, "user" => 5, _ => 0 });
                    keep(&pm, &format!("{face}-{}{what}-{kind}", if night { "night-" } else { "" }));
                }
            }
        }
    }
    /// every look at its usual size, on a screen twice as sharp, as small and as big as it goes: a card
    /// drawn, its buttons inside it
    #[test]
    fn every_look_draws_inside_its_box() { every("paper"); }

    /// a power button held, the reader's states, each weather
    #[test]
    fn every_state_draws() {
        let mut p = crate::draw::Painter::new();
        let none = serde_json::json!({});
        for (face, night) in [("paper", false), ("paper", true)] {
            NIGHT.with(|n| n.set(Some(night)));
            let keep = |pm: &Pixmap, name: &str| keep(pm, &if night { name.replace("paper-", "paper-night-") } else { name.to_string() });
            keep(&show(&mut p, face, "user", 290, 150, 2, &none, Some((crate::faces::REBOOT, 0.6, 0.0)), 0, 2).0, &format!("{face}-state-held"));
            let l: Vec<Pixmap> = (1..=3).map(|st| show(&mut p, face, "fingerprint", 180, 200, 2, &none, None, st, 2).0).collect();
            assert!(l[0].data() != l[1].data() && l[1].data() != l[2].data());
            for (i, q) in l.iter().enumerate() { keep(q, &format!("{face}-state-finger{}", i + 1)); }
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for code in [0, 2, 3, 45, 61, 73, 95] { let q = show(&mut p, face, "weather", 290, 150, 2, &none, None, 0, code).0; keep(&q, &format!("{face}-weather-{code}")); assert!(!seen.contains(&q.data().to_vec()), "{code} looks like another"); seen.push(q.data().to_vec()); }
        }
    }

    /// Rounding, Background opacity, Opacity and the scenery do what they say on every card
    #[test]
    fn settings_show() {
        let mut p = crate::draw::Painter::new();
        NIGHT.with(|n| n.set(Some(false)));
        let at = |pm: &Pixmap, x: u32, y: u32| pm.data()[((y * pm.width() + x) * 4 + 3) as usize];
        for face in ["paper"] { for (k, w, h) in ALL {
            let mut run = |o: serde_json::Value| show(&mut p, face, k, w, h, 1, &o, None, 0, 2).0;
            assert!(at(&run(serde_json::json!({"radius": 0.0})), 1, 1) > 200, "{k}: square");
            let round = run(serde_json::json!({"radius": 40.0}));
            assert!(at(&round, 1, 1) == 0 && at(&round, w / 2, 3) > 200, "{k}: its corner cut");
            keep(&round, &format!("{face}-round-{k}"));
            let thin = at(&run(serde_json::json!({"radius": 0.0, "bgOpacity": 0.5})), 4, h - 5);
            assert!((90..=175).contains(&thin), "{k}: half there: {thin}");
            assert_eq!(at(&run(serde_json::json!({"radius": 0.0, "bgOpacity": 0.0})), 4, h - 5), 0, "{k}: gone");
            if !matches!(k, "github" | "wellbeing") { assert!(run(serde_json::json!({"opacity": 0.5})).data().chunks_exact(4).all(|q| q[3] <= 128), "{k}: opacity"); }
        }
            let mut run = |o: serde_json::Value| show(&mut p, face, "text", 320, 130, 1, &o, None, 0, 2).0;
            let (with, bare) = (run(serde_json::json!({})), run(serde_json::json!({"grain": false})));
            assert_ne!(with.data(), bare.data());
            keep(&bare, &format!("{face}-bare"));
        }
    }

    /// two notes on the ruled lines, cut where the sheet ends (this computer's own may be empty)
    #[test]
    fn notes_stand_on_the_rules() {
        let mut p = crate::draw::Painter::new();
        for night in [false, true] {
            let t = super::Sheet { night };
            let mut pm = Pixmap::new(520, 260).unwrap();
            for q in pm.data_mut().chunks_exact_mut(4) { q.copy_from_slice(&[t.page() as u8, (t.page() >> 8) as u8, (t.page() >> 16) as u8, 255]); }
            let step = (crate::wfaces::lh(&p, 26.0, 0) + 4.0).max(4.0);
            for i in 1..8 { super::rule(&mut pm.as_mut(), 10.0, 510.0, i as f32 * step, 1.4, super::hex(t.blue(), 0.28)); }
            super::write_notes(&mut p, &mut pm.as_mut(), &[("Shopping", "milk\nbread and something that is far too long to fit on just one line"), ("", "a note with no title"), ("Never seen", "x\ny\nz\nq")], (40.0, 0.0, 460.0, 240.0), 26.0, step, 2.0, t);
            keep(&pm, &format!("paper-{}notes-written", if night { "night-" } else { "" }));
            let bottom = &pm.data()[(250 * 520 * 4)..];
            assert!(bottom.chunks_exact(4).all(|q| q == &bottom[..4]), "written past the end");
        }
    }
    /// tilted a little, as widgets can be, its outline is smooth
    #[test]
    fn tilted_ones_draw() {
        let mut p = crate::draw::Painter::new();
        NIGHT.with(|n| n.set(Some(false)));
        for (k, w, h) in ALL {
            let pic = show(&mut p, "paper", k, w, h, 1, &serde_json::json!({}), None, 0, 2).0;
            let mut out = Pixmap::new(w + 30, h + 30).unwrap();
            crate::draw::blit_turned(&mut out.as_mut(), &pic, 15, 15, 2.0, w as f32 / 2.0 + 15.0, h as f32 / 2.0 + 15.0);
            // (down the middle, in from above: the first dot of it is a part of one)
            let a: Vec<u8> = (0..60).map(|x| (0..40).map(|y| out.data()[((y * (w + 30) + w / 2 - 30 + x) * 4 + 3) as usize]).find(|a| *a > 0).unwrap_or(0)).collect();
            assert!(a.iter().filter(|a| **a < 250).count() > 45, "{k}: steps {a:?}");
            keep(&out, &format!("paper-tilted-{k}"));
        }
    }

    /// long words are wrapped and cut; empty ones are fine
    #[test]
    fn any_words_fit() {
        let mut p = crate::draw::Painter::new();
        for (i, t) in ["Hi!", "Two\nlines", "What should I do today? Maybe draw something, or just stay in bed and look at the clouds until the evening…", "Donaudampfschifffahrtsgesellschaftskapitän", "\n\n", " "].iter().enumerate() {
            for (w, h) in [(320, 130), (120, 70), (600, 100)] { let (pm, _) = show(&mut p, "paper", "text", w, h, 1, &serde_json::json!({"textContent": t}), None, 0, 2); if w == 320 { keep(&pm, &format!("paper-words-{i}")); } }
        }
    }

    /// drawn again from the kept scene it's the very same picture
    #[test]
    fn kept_is_as_drawn() {
        let mut p = crate::draw::Painter::new();
        NIGHT.with(|n| n.set(Some(false)));
        for face in ["paper"] {
            let l: Vec<Pixmap> = (0..3).map(|_| show(&mut p, face, "media", 400, 176, 2, &serde_json::json!({}), None, 0, 2).0).collect();
            let far = |a: &Pixmap, b: &Pixmap| a.data().iter().zip(b.data()).map(|q| q.0.abs_diff(*q.1)).max().unwrap();
            assert!(far(&l[0], &l[1]) <= 2 && far(&l[1], &l[2]) <= 2);
        }
    }

    /// the pen goes from one reading to the next without a jump, up and down, is there at the end, and
    /// its strokes go from blue-black to red; one that can't ask for frames shows the reading at once
    #[test]
    fn the_pen_gets_to_the_reading() {
        for (from, to) in [(0.1f32, 0.95f32), (0.9, 0.05)] {
            let f = super::Reading { from, to, since: std::time::Instant::now() };
            let mut was = from;
            for i in 0..=60 {
                let v = super::read_at(&f, super::pen_time((to - from).abs()) * i as f32 / 60.0);
                assert!((v - was) * (to - from).signum() >= -1e-4 && (v - was).abs() < 0.05, "a jump at {i}: {was} to {v}");
                was = v;
            }
            assert!((was - to).abs() < 1e-4);
        }
        for night in [false, true] {
            let t = super::Sheet { night };
            assert_eq!((t.level(0.1), t.level(0.7), t.level(1.0)), (t.blue(), t.ochre(), t.level(0.87)));
        }
        assert_eq!((super::drawn(0.5, 0, 10), super::drawn(0.55, 5, 10), super::drawn(0.5, 9, 10)), (1.0, 0.5, 0.0));
        assert_eq!(super::reading("none", 0, 0.7), (0.7, false));
        assert!(!super::moving("none"));
        super::LIVE.with(|q| q.set(true));
        let (first, going) = super::reading("some", 0, 0.7);
        // (there, and then a hair's difference: the pen's put down and stays down)
        if crate::draw::animations_on() {
            super::READ.with(|f| f.borrow_mut().insert(("still".into(), 0), super::Reading { from: 0.2, to: 0.5, since: std::time::Instant::now() - std::time::Duration::from_secs(5) }));
            assert_eq!(super::reading("still", 0, 0.508), (0.5, false));
        }
        super::LIVE.with(|q| q.set(false));
        if crate::draw::animations_on() { assert!(first < 0.1 && going && super::moving("some") && !super::moving("none")); } else { assert_eq!(first, 0.7); }
    }
    /// words can be read on the sheet, by day and at night: 4.5 to 1, the big red and level ones 3 to 1
    #[test]
    fn the_inks_can_be_read() {
        let lum = |v: u32| { let f = |k: u32| { let c = (v >> k & 255) as f32 / 255.0; if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }; 0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0) };
        let far = |a: u32, b: u32| { let (a, b) = (lum(a), lum(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) };
        for night in [false, true] {
            let t = super::Sheet { night };
            for page in [t.page(), t.edge(), t.leaf()] {
                for ink in [t.ink(), t.soft(), t.red(), t.blue()] { assert!(far(ink, page) >= 4.5, "night {night}: {ink:06x} on {page:06x}: {:.1}", far(ink, page)); }
            }
            for i in 0..=20 { let v = i as f32 / 20.0; assert!(far(super::level_word(t, v), t.page()) >= 4.5, "night {night}: a number at {v}: {:.1}", far(super::level_word(t, v), t.page())); }
        }
    }
    /// the way from low to high as pictures (PAPER_PNG)
    #[test]
    fn the_way_up_draws() {
        let f = super::Reading { from: 0.1, to: 0.95, since: std::time::Instant::now() };
        for night in [false, true] {
            let t = super::Sheet { night };
            let mut pm = Pixmap::new(8 * 200, 200).unwrap();
            for q in pm.data_mut().chunks_exact_mut(4) { q.copy_from_slice(&[t.page() as u8, (t.page() >> 8) as u8, (t.page() >> 16) as u8, 255]); }
            let mut seen: Vec<usize> = Vec::new();
            for i in 0..8 {
                let (v, x) = (super::read_at(&f, super::pen_time(0.85) * i as f32 / 7.0), 100.0 + 200.0 * i as f32);
                let m = &mut pm.as_mut();
                super::dial_print(m, x, 104.0, 88.0, 2.0, t);
                super::dial_ink(m, x, 104.0, 88.0, 2.0, t, v, i < 7);
                let ink = [t.blue() as u8, (t.blue() >> 8) as u8];
                seen.push(pm.data().chunks_exact(4).enumerate().filter(|(k, q)| k % 1600 / 200 == i && q[0].abs_diff(ink[0]) < 6 && q[1].abs_diff(ink[1]) < 6).count());
            }
            assert!(seen[0] < seen[2], "{seen:?}");
            keep(&pm, &format!("paper-{}way-up", if night { "night-" } else { "" }));
        }
    }
    /// how long each takes to draw again: `cargo test --release paper_times -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn paper_times() {
        let mut p = crate::draw::Painter::new();
        for face in ["paper"] { for (k, w, h) in ALL {
            let mut took: Vec<f64> = (0..16).map(|_| { let t = std::time::Instant::now(); show(&mut p, face, k, w, h, 2, &serde_json::json!({}), None, 0, 2); t.elapsed().as_secs_f64() * 1e3 }).collect();
            let first = took[0];
            took.sort_by(f64::total_cmp);
            eprintln!("{face:5} {k:13} first {first:6.2} ms, again {:5.2} ms", took[8]);
        } }
    }
}
