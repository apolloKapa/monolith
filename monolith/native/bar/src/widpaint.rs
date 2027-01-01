//! The widget editor drawn (widedit.rs is what it knows and does): a screen's widgets where they
//! sit (turned ones turned), their frames and handles, the lines a moving one catches on, the
//! chosen one's little bar and settings, the toolbar, the strips to add from, an open list.

use serde_json::Value;
use tiny_skia::{Color, FilterQuality, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::{lerp, mid, Motion, Painter, ENTER, EXIT, OUT_CUBIC, STANDARD};
use crate::wshape::Turn;
use crate::widedit::{geo, spec_of, Drag, DropWhat, Edit, FieldKind, Geo, Hit, Zone, PW};
use crate::wspec::{self, Ctl, Opt};

#[path = "widwall.rs"]
mod wall;
pub use wall::{looks, Room};
#[path = "widbench.rs"]
mod bench;

#[derive(Clone, Copy)]
struct Pal { accent: Color, on_accent: Color, text: Color, sub: Color, frame: Color, high: Color, control: Color, danger: Color, hair: Color, cont: Color, on_cont: Color }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a name for what's pressed there (its moving values are kept under it)
fn hid(h: &Hit) -> usize { use std::hash::{Hash, Hasher}; let mut s = std::collections::hash_map::DefaultHasher::new(); h.hash(&mut s); s.finish() as usize }

/// a box whose outline waves (the shell's WavyFrame): whole waves along each side, so they meet
/// at the corners. `view` (left, top, right, bottom): only what of it is near there. A sliver of
/// a wide widget's outline drawn again had the whole of it worked out and stroked, up to 1 ms
/// each, several a frame: most of what made the widget editor slow with wavy lines on
fn wavy_box(x: f32, y: f32, w: f32, h: f32, amp: f32, wl: f32, view: Option<[f32; 4]>) -> Option<tiny_skia::Path> {
    let sides = [(x, y, 1.0f32, 0.0f32, w), (x + w, y, 0.0, 1.0, h), (x + w, y + h, -1.0, 0.0, w), (x, y + h, 0.0, -1.0, h)];
    // each side's points that count: the first, the last, of how many
    let span = |&(x0, y0, dx, dy, len): &(f32, f32, f32, f32, f32)| -> Option<(usize, usize, usize)> {
        let n = (len / 3.0).ceil().max(2.0) as usize;
        let Some(v) = view else { return Some((0, n, n)) };
        let pad = amp + 8.0;
        let (across, lo, hi, a0, a1, from, dir) = if dx != 0.0 { (y0, v[1], v[3], v[0], v[2], x0, dx) } else { (x0, v[0], v[2], v[1], v[3], y0, dy) };
        if across + pad < lo || across - pad > hi || len <= 0.0 { return None; }
        let (ta, tb) = ((a0 - pad - from) / (dir * len), (a1 + pad - from) / (dir * len));
        let (t0, t1) = (ta.min(tb), ta.max(tb));
        if t1 < 0.0 || t0 > 1.0 { return None; }
        let (mut i0, mut i1) = ((t0.max(0.0) * n as f32).floor() as usize, ((t1.min(1.0) * n as f32).ceil() as usize).min(n));
        if i0 >= i1 { if i1 < n { i1 = i0 + 1; } else { i0 = n - 1; i1 = n; } }
        Some((i0, i1, n))
    };
    let spans = [span(&sides[0]), span(&sides[1]), span(&sides[2]), span(&sides[3])];
    let whole = spans.iter().all(|s| s.is_some_and(|(a, b, n)| a == 0 && b == n));
    // (a side goes on from the one before when their corner is there: joined as in the whole one)
    let joined = |k: usize| spans[(k + 3) % 4].is_some_and(|(_, b, n)| b == n) && spans[k].is_some_and(|(a, _, _)| a == 0);
    let first = if whole { 0 } else { (0..4).find(|k| !joined(*k)).unwrap_or(0) };
    let mut pb = PathBuilder::new();
    for j in 0..4 {
        let k = (first + j) % 4;
        let Some((i0, i1, n)) = spans[k] else { continue };
        let (x0, y0, dx, dy, len) = sides[k];
        let waves = (len / wl).round().max(1.0);
        let on = j > 0 && joined(k);
        for i in i0..=i1 {
            let t = i as f32 / n as f32;
            let off = (t * waves * std::f32::consts::TAU).sin() * amp.min(len / 10.0);
            let (px, py) = (x0 + dx * len * t - dy * off, y0 + dy * len * t + dx * off);
            if i == i0 && !on { pb.move_to(px, py); } else { pb.line_to(px, py); }
        }
    }
    if whole { pb.close(); }
    pb.finish()
}

/// a wavy outline's four sides as pictures (top, bottom, left, right), made as they're wanted
struct Ring { key: (u32, u32, u32, u32), sides: [Option<Pixmap>; 4], used: u64 }
thread_local! { static RINGS: std::cell::RefCell<(u64, Vec<Ring>)> = const { std::cell::RefCell::new((0, Vec::new())) }; }
/// the editor's closed: the outlines' pictures let go
pub fn forget() { RINGS.with(|r| r.borrow_mut().1.clear()); }

/// drawing in logical px on a pixmap whose top-left is (ox, oy) of the screen. `m`: what's on its
/// way somewhere (a hover's tint, a switch's knob); `salt`: whose they are (the chosen widget)
/// `back`: a panel's own box with its shadow, kept from the last time it was drawn (five big boxes
/// blended were most of a wide strip's drawing)
struct Ui<'a, 'b> { p: &'a mut Painter, pm: PixmapMut<'b>, s: f32, ox: f32, oy: f32, c: Pal, m: &'a mut Motion, salt: usize, back: Option<&'a mut Back> }
type Back = Option<([u32; 5], Vec<u8>)>;

impl Ui<'_, '_> {
    /// how much the pointer's on something (0..1), on its way there
    fn hov(&mut self, hit: Hit, on: bool) -> f32 { self.m.to(mid("hov", hid(&hit) ^ self.salt.wrapping_mul(0x9E37)), on as u8 as f32, 160.0, OUT_CUBIC) }
    /// a value of this panel's on its way to `goal`
    fn tw(&mut self, kind: &str, i: usize, goal: f32, ms: f32, curve: [f32; 4]) -> f32 { self.m.to(mid(kind, i ^ self.salt.wrapping_mul(0x9E37)), goal, ms, curve) }
    /// an icon turned about its middle (a list's arrow turning over)
    #[allow(clippy::too_many_arguments)]
    fn icon_turn(&mut self, name: &str, cx: f32, cy: f32, px: f32, col: Color, deg: f32) {
        crate::prefs::glyph_turn(self.p, &mut self.pm, name, cx - self.ox, cy - self.oy, px, col, self.s, false, deg, 1.0);
    }
    /// a box that opens a list: what's chosen and an arrow that turns over while it's open
    #[allow(clippy::too_many_arguments)]
    fn drop_field(&mut self, zones: &mut Vec<Zone>, x: f32, y: f32, w: f32, h: f32, r: f32, label: &str, open: bool, hover: bool, hit: Hit) {
        let c = self.c;
        let k = self.hov(hit, open || hover);
        self.rect(x, y, w, h, r, lerp(c.high, c.control, k));
        let t = self.fit(label, 12.5, 0, w - 44.0);
        self.text(&t, x + 12.0, y + h / 2.0, 12.5, c.text, 0);
        let rot = self.tw("arrow", hid(&hit), if open { 180.0 } else { 0.0 }, 160.0, OUT_CUBIC);
        self.icon_turn("expand_more", x + w - 18.0, y + h / 2.0, 18.0, c.sub, rot);
        zones.push(Zone { r: [x, y, w, h], turn: None, hit });
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        if w <= 0.0 || h <= 0.0 { return; }
        Painter::pill(&mut self.pm, (x - self.ox) * self.s, (y - self.oy) * self.s, w * self.s, h * self.s, r * self.s, col);
    }
    /// a panel of the editor: the shell's frame colour with a thin edge
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let s = self.s;
        // (the first thing on a panel's picture: as it was drawn before, when it's the same box)
        let key = [(x - self.ox).to_bits(), (y - self.oy).to_bits(), w.to_bits(), h.to_bits(), r.to_bits()];
        if let Some(Some((k, px))) = self.back.as_deref() { if *k == key && px.len() == self.pm.data_mut().len() { self.pm.data_mut().copy_from_slice(px); return; } }
        // (a soft shadow under it: it lies over the wallpaper and the widgets)
        for (k, a) in [(6.0, 0.05), (3.0, 0.08), (1.0, 0.1)] { Painter::pill(&mut self.pm, (x - self.ox - k) * s, (y - self.oy - k + 3.0) * s, (w + 2.0 * k) * s, (h + 2.0 * k) * s, (r + k) * s, crate::draw::c(0, 0, 0, (a * 255.0) as u8)); }
        Painter::pill(&mut self.pm, (x - self.ox) * s, (y - self.oy) * s, w * s, h * s, r * s, self.c.hair);
        Painter::clear_box(&mut self.pm, (x - self.ox) * s + s, (y - self.oy) * s + s, w * s - 2.0 * s, h * s - 2.0 * s, (r * s - s).max(0.0));
        Painter::pill(&mut self.pm, (x - self.ox) * s + s, (y - self.oy) * s + s, w * s - 2.0 * s, h * s - 2.0 * s, (r * s - s).max(0.0), self.c.frame);
        if let Some(b) = self.back.as_deref_mut() { *b = Some((key, self.pm.data_mut().to_vec())); }
    }
    fn w(&mut self, t: &str, px: f32, k: u8) -> f32 { self.p.width_k(t, px * self.s, k) / self.s }
    fn text(&mut self, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) {
        self.p.text_k(&mut self.pm, t, (x - self.ox) * self.s, (mid - self.oy) * self.s, px * self.s, col, k);
    }
    /// centred on cx
    fn text_c(&mut self, t: &str, cx: f32, mid: f32, px: f32, col: Color, k: u8) { let w = self.w(t, px, k); self.text(t, cx - w / 2.0, mid, px, col, k); }
    fn icon(&mut self, name: &str, cx: f32, cy: f32, px: f32, col: Color, filled: bool) {
        crate::cc::glyph_f(self.p, &mut self.pm, name, cx - self.ox, cy - self.oy, px, col, self.s, filled);
    }
    /// cut to fit `room`, with an ellipsis
    fn fit(&mut self, t: &str, px: f32, k: u8, room: f32) -> String {
        if self.w(t, px, k) <= room { return t.to_string(); }
        let mut out: String = t.to_string();
        while !out.is_empty() && self.w(&format!("{out}…"), px, k) > room { out.pop(); }
        format!("{out}…")
    }
    /// a part that's cut to a window (a list that scrolls): drawn on its own picture, laid in
    fn sub(&mut self, win: [f32; 4], zones: &mut Vec<Zone>, f: impl FnOnce(&mut Ui<'_, '_>, &mut Vec<Zone>)) {
        let (pw, ph) = ((win[2] * self.s).round() as u32, (win[3] * self.s).round() as u32);
        if pw == 0 || ph == 0 { return; }
        let Some(mut px) = Pixmap::new(pw, ph) else { return };
        let mut local = Vec::new();
        {
            let mut u = Ui { p: &mut *self.p, pm: px.as_mut(), s: self.s, ox: win[0], oy: win[1], c: self.c, m: &mut *self.m, salt: self.salt, back: None };
            f(&mut u, &mut local);
        }
        crate::draw::blit_over(&mut self.pm, &px, ((win[0] - self.ox) * self.s).round() as i32, ((win[1] - self.oy) * self.s).round() as i32, None);
        for mut z in local {
            let (x0, y0) = (z.r[0].max(win[0]), z.r[1].max(win[1]));
            let (x1, y1) = ((z.r[0] + z.r[2]).min(win[0] + win[2]), (z.r[1] + z.r[3]).min(win[1] + win[3]));
            // (a slider's zone keeps its whole length: the press reads the track from it)
            if x1 > x0 && y1 > y0 { if !matches!(z.hit, Hit::Slide(_)) { z.r[0] = x0; z.r[2] = x1 - x0; } z.r[1] = y0; z.r[3] = y1 - y0; zones.push(z); }
        }
    }
    /// a box's outline, turned with its widget
    fn outline(&mut self, own: [f32; 4], turn: Option<Turn>, col: Color, width: f32) { self.outline_kept(own, turn, col, width, true) }
    /// …`keep`: its picture kept for the next time (not while it's being sized: each size once)
    fn outline_kept(&mut self, own: [f32; 4], turn: Option<Turn>, col: Color, width: f32, keep: bool) {
        let s = self.s;
        let (x, y, w, h) = ((own[0] - self.ox) * s, (own[1] - self.oy) * s, (own[2] * s).max(1.0), (own[3] * s).max(1.0));
        let wavy = crate::draw::look().wavy && own[2] >= 40.0 && own[3] >= 40.0;
        let stroke = tiny_skia::Stroke { width: width * s, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col); paint.anti_alias = true;
        // (wavy and upright: its four sides as pictures, laid where they fall on this one. A wavy
        // line is thousands of short strokes: carried, a wide widget's cost 4 ms a frame to draw
        // again, a picture of it a fraction of that)
        if wavy && turn.is_none() && x.fract() == 0.0 && y.fract() == 0.0 {
            let pad = (2.5 * s + width * s + 3.0).ceil() as i32;
            let (wi, hi) = (w.ceil() as i32, h.ceil() as i32);
            let key = (w.to_bits(), h.to_bits(), wall::packed(col), (width * s).to_bits());
            let boxes = [[-pad, -pad, wi + 2 * pad, 2 * pad], [-pad, hi - pad, wi + 2 * pad, 2 * pad], [-pad, pad, 2 * pad, hi - 2 * pad], [wi - pad, pad, 2 * pad, hi - 2 * pad]];
            let (xi, yi, pw, ph) = (x as i32, y as i32, self.pm.width() as i32, self.pm.height() as i32);
            let done = RINGS.with(|r| {
                let mut r = r.borrow_mut();
                r.0 += 1;
                let now = r.0;
                let at = match r.1.iter().position(|e| e.key == key) {
                    Some(i) => i,
                    None if keep => { if r.1.len() >= 96 { if let Some(i) = (0..r.1.len()).min_by_key(|i| r.1[*i].used) { r.1.swap_remove(i); } } r.1.push(Ring { key, sides: Default::default(), used: now }); r.1.len() - 1 }
                    None => return false,
                };
                r.1[at].used = now;
                for (k, b) in boxes.iter().enumerate() {
                    if b[2] <= 0 || b[3] <= 0 || xi + b[0] >= pw || xi + b[0] + b[2] <= 0 || yi + b[1] >= ph || yi + b[1] + b[3] <= 0 { continue; }
                    if r.1[at].sides[k].is_none() {
                        let Some(mut px) = Pixmap::new(b[2] as u32, b[3] as u32) else { return false };
                        let view = [-width * s, -width * s, b[2] as f32 + width * s, b[3] as f32 + width * s];
                        if let Some(path) = wavy_box(-b[0] as f32, -b[1] as f32, w, h, 2.5 * s, 22.0 * s, Some(view)) { px.stroke_path(&path, &paint, &stroke, Transform::identity(), None); }
                        r.1[at].sides[k] = Some(px);
                    }
                    if let Some(px) = &r.1[at].sides[k] { crate::draw::blit_over(&mut self.pm, px, xi + b[0], yi + b[1], None); }
                }
                true
            });
            if done { return; }
        }
        // (upright: only what of it is on this picture)
        let view = turn.is_none().then(|| [-width * s, -width * s, self.pm.width() as f32 + width * s, self.pm.height() as f32 + width * s]);
        let path = if wavy { wavy_box(x, y, w, h, 2.5 * s, 22.0 * s, view) } else { tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect) };
        let Some(path) = path else { return };
        let t = match turn { Some(Turn::By(cx, cy, a)) => Transform::from_rotate_at(a, (cx - self.ox) * s, (cy - self.oy) * s), _ => Transform::identity() };
        let (ox, oy) = (self.ox, self.oy);
        let path = match turn { Some(w @ Turn::Warp(_)) => { let Some(p) = laid(&path, |p| { let q = w.onto(p.x / s + ox, p.y / s + oy); ((q.0 - ox) * s, (q.1 - oy) * s) }) else { return }; p } _ => path };
        self.pm.stroke_path(&path, &paint, &stroke, t, None);
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), col: Color, width: f32) {
        let s = self.s;
        let mut pb = PathBuilder::new();
        pb.move_to((a.0 - self.ox) * s, (a.1 - self.oy) * s); pb.line_to((b.0 - self.ox) * s, (b.1 - self.oy) * s);
        let Some(path) = pb.finish() else { return };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col); paint.anti_alias = true;
        self.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: width * s, ..Default::default() }, Transform::identity(), None);
    }
    /// a button of the toolbar's kind; returns its width
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, zones: &mut Vec<Zone>, x: f32, y: f32, h: f32, label: &str, icon: &str, primary: bool, hover: bool, hit: Hit) -> f32 {
        let tw = if label.is_empty() { 0.0 } else { self.w(label, 12.5, 5) };
        let w = 12.0 + if icon.is_empty() { 0.0 } else { 18.0 + if label.is_empty() { 0.0 } else { 6.0 } } + tw + 12.0;
        let c = self.c;
        let k = self.hov(hit, hover);
        self.rect(x, y, w, h, 10.0, if primary { lerp(c.accent, c.on_accent, 0.12 * k) } else { lerp(c.high, c.control, k) });
        let ink = if primary { c.on_accent } else { c.text };
        let mut tx = x + 12.0;
        if !icon.is_empty() { self.icon(icon, tx + 9.0, y + h / 2.0, 18.0, ink, primary); tx += 24.0; }
        if !label.is_empty() { self.text(label, tx, y + h / 2.0, 12.5, ink, 5); }
        zones.push(Zone { r: [x, y, w, h], turn: None, hit });
        w
    }
    /// a few choices side by side
    #[allow(clippy::too_many_arguments)]
    fn segmented(&mut self, zones: &mut Vec<Zone>, id: usize, x: f32, y: f32, w: f32, h: f32, names: &[String], on: Option<usize>, hover: impl Fn(usize) -> bool, hit: impl Fn(usize) -> Hit) {
        let c = self.c;
        self.rect(x, y, w, h, 10.0, c.high);
        let n = names.len().max(1) as f32;
        let cw = (w - 6.0) / n;
        // (the chosen one's pill glides to where it's put)
        let at = on.map(|j| self.tw("seg", id, j as f32, 260.0, STANDARD));
        for j in 0..names.len() { let k = self.hov(hit(j), hover(j) && on != Some(j)); if k > 0.01 { self.rect(x + 3.0 + j as f32 * cw, y + 3.0, cw, h - 6.0, 8.0, alpha(c.control, k)); } }
        if let Some(at) = at { self.rect(x + 3.0 + at * cw, y + 3.0, cw, h - 6.0, 8.0, c.accent); }
        for (j, name) in names.iter().enumerate() {
            let cx = x + 3.0 + j as f32 * cw;
            let sel = at.is_some_and(|a| (a - j as f32).abs() < 0.5);
            let t = self.fit(name, 12.0, if sel { 5 } else { 0 }, cw - 8.0);
            self.text_c(&t, cx + cw / 2.0, y + h / 2.0, 12.0, if sel { c.on_accent } else { c.text }, if sel { 5 } else { 0 });
            zones.push(Zone { r: [cx, y, cw, h], turn: None, hit: hit(j) });
        }
    }
    /// a box to type in (or one that shows what's set)
    #[allow(clippy::too_many_arguments)]
    fn field(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, hint: &str, active: bool) {
        let c = self.c;
        if active { self.rect(x, y, w, h, 9.0, c.accent); self.rect(x + 1.5, y + 1.5, w - 3.0, h - 3.0, 7.5, c.high); } else { self.rect(x, y, w, h, 9.0, c.high); }
        if active {
            let s = self.s;
            let at = crate::typed::laid_at(self.ox * s, self.oy * s, || self.p.typed_in(&mut self.pm, crate::draw::mid("typed-widget", 0), crate::i18n::ours(text), (x + 10.0 - self.ox) * s, (y + h / 2.0 - self.oy) * s, 12.0 * s, (w - 22.0) * s, c.text, 0, true)) / s + self.ox;
            self.rect(at + 0.5, y + h / 2.0 - 8.0, 1.5, 16.0, 0.0, c.accent);
            return;
        }
        let shown = text.to_string();
        if shown.is_empty() { let t = self.fit(hint, 12.0, 0, w - 20.0); self.text(&t, x + 10.0, y + h / 2.0, 12.0, alpha(c.sub, 0.8), 0); }
        else {
            // (too long: its end shows, where you're typing)
            let mut t = shown;
            while t.chars().count() > 1 && self.w(&t, 12.0, 0) > w - 20.0 { t.remove(0); }
            self.text(&t, x + 10.0, y + h / 2.0, 12.0, c.text, 0);
        }
    }
}

fn turn_pt(x: f32, y: f32, turn: Option<Turn>) -> (f32, f32) { turn.map_or((x, y), |t| t.onto(x, y)) }
/// an outline laid where the widget is: each of its points where that's shown
fn laid(path: &tiny_skia::Path, f: impl Fn(tiny_skia::Point) -> (f32, f32)) -> Option<tiny_skia::Path> {
    use tiny_skia::PathSegment as S;
    let mut b = PathBuilder::new();
    for g in path.segments() { match g {
        S::MoveTo(p) => { let p = f(p); b.move_to(p.0, p.1); }
        S::LineTo(p) => { let p = f(p); b.line_to(p.0, p.1); }
        S::QuadTo(q, p) => { let (q, p) = (f(q), f(p)); b.quad_to(q.0, q.1, p.0, p.1); }
        S::CubicTo(q, r, p) => { let (q, r, p) = (f(q), f(r), f(p)); b.cubic_to(q.0, q.1, r.0, r.1, p.0, p.1); }
        S::Close => b.close(),
    } }
    b.finish()
}
fn num(v: &Value) -> f64 { v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0) }
/// a value as the lists name it
pub(crate) fn val_str(v: &Value) -> String {
    match v { Value::String(s) => s.clone(), Value::Number(n) => { let f = n.as_f64().unwrap_or(0.0); if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f}") } } Value::Bool(b) => b.to_string(), _ => String::new() }
}

/// a look of a kind's picture at its starting size, fitted into max_w × max_h, or whole and see-through
/// a widget that draws nothing while nothing plays (the other music ones say so themselves: the
/// editor's words were over theirs)
pub fn empty_when_quiet(it: &serde_json::Value) -> bool { it["type"].as_str() == Some("media") && matches!(wspec::face_id("media", it["face"].as_str().unwrap_or("")), "simpleLyrics" | "karaoke") }

fn preview_face(p: &mut Painter, kind: &str, face: &str, s: f32, ctx: &crate::widgets::Ctx, fit: Option<(f32, f32)>) -> Option<Pixmap> {
    let face = wspec::face_id(kind, face);
    let (w, h) = wspec::default_size(kind, face);
    let (pw, ph) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
    let spec = crate::widgets::Spec { id: String::new(), kind: kind.into(), face: face.into(), screen: String::new(), x: 0.0, y: 0.0, w: w as u32, h: h as u32, opts: crate::ownlib::opts(face).unwrap_or(Value::Null), dh: 0.0 };
    let mut full = Pixmap::new(pw, ph)?;
    crate::widgets::paint(p, full.data_mut(), pw, ph, s, &spec, ctx);
    match fit {
        Some((mw, mh)) => {
            let k = (mw / w).min(mh / h).min(1.0);
            let mut out = Pixmap::new(((w * k * s).round() as u32).max(1), ((h * k * s).round() as u32).max(1))?;
            out.draw_pixmap(0, 0, full.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k), None);
            Some(out)
        }
        None => { for b in full.data_mut().iter_mut() { *b = ((*b as u16 * 192) >> 8) as u8; } Some(full) }
    }
}

fn widgets(ui: &mut Ui, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, zones: &mut Vec<Zone>) {
    let (s, c) = (ui.s, ui.c);
    let hover_i = match e.hover { Some(Hit::Item(i)) | Some(Hit::Edge(i, _)) | Some(Hit::Twist(i)) => Some(i), _ => None };
    let held = match e.drag { Some(Drag::Move { i, .. }) | Some(Drag::Resize { i, .. }) | Some(Drag::Twist { i, .. }) | Some(Drag::Shape { i, .. }) => Some(i), _ => None };
    let mut top: Option<(usize, Geo)> = None;
    let hosted = e.hosted();
    for (i, g) in e.on(name) {
        let (pw, ph) = ((g.w * s).round().max(1.0) as u32, (g.h * s).round().max(1.0) as u32);
        // (the desktop's own widget is there, live, under the editor: nothing drawn of it here)
        if !hosted && e.cache.get(i).and_then(|c| c.as_ref()).is_none_or(|c| c.0 != pw || c.1 != ph) {
            if let (Some(spec), Some(mut px)) = (spec_of(&e.items[i], g.w, g.h), Pixmap::new(pw, ph)) {
                crate::widgets::paint(ui.p, px.data_mut(), pw, ph, s, &spec, ctx);
                // (with its shadow or glow, as it'll be on the desktop)
                let px = crate::widgets::with_shadow(ui.p, &px, &spec, s).map_or(px, |b| b.0);
                if let Some(slot) = e.cache.get_mut(i) { *slot = Some((pw, ph, px)); }
            }
        }
        let own = g.own();
        // (upright: its outline on whole pixels, where the desktop puts the widget itself: it was
        // up to a pixel beside it)
        let own = if g.turn().is_none() { [(own[0] * s).floor() / s, (own[1] * s).floor() / s, own[2], own[3]] } else { own };
        // (a part of the scene drawn again: a widget nowhere near it isn't drawn, only told where it is)
        let near = { let (vx, vy, vw, vh) = (ui.ox, ui.oy, ui.pm.width() as f32 / s, ui.pm.height() as f32 / s);
            let (x0, y0, x1, y1) = (g.x.min(own[0]) - 64.0, g.y.min(own[1]) - 64.0, (g.x + g.bw).max(own[0] + own[2]) + 64.0, (g.y + g.bh).max(own[1] + own[3]) + 64.0);
            x0 < vx + vw && x1 > vx && y0 < vy + vh && y1 > vy };
        if !near {
            zones.push(Zone { r: own, turn: g.turn(), hit: Hit::Item(i) });
            if !e.fixed(i) { edge_zones(zones, i, g.own(), g.turn()); }
            if e.selected == Some(i) { top = Some((i, g)); }
            continue;
        }
        if let Some(Some((fw, _, px))) = e.cache.get(i).filter(|_| !hosted) {
            // (how far its shadow reaches past it)
            let room = (px.width() as i32 - *fw as i32) / 2;
            let own = [own[0] - room as f32 / s, own[1] - room as f32 / s, own[2], own[3]];
            match g.turn() {
                // (laid over with the shell's own blend: tiny-skia's draw_pixmap took most of a frame)
                None => crate::draw::blit_over(&mut ui.pm, px, ((own[0] - ui.ox) * s).round() as i32, ((own[1] - ui.oy) * s).round() as i32, None),
                Some(Turn::Warp(_)) => if let Some(m) = &g.map { crate::wshape::blit(&mut ui.pm, px, m, s, room as f32, (ui.ox - g.x) * s, (ui.oy - g.y) * s) },
                Some(Turn::By(cx, cy, a)) => crate::draw::blit_turned(&mut ui.pm, px, ((own[0] - ui.ox) * s).round() as i32, ((own[1] - ui.oy) * s).round() as i32, a, (cx - ui.ox) * s, (cy - ui.oy) * s),
            }
        }
        let sel = e.selected == Some(i);
        let hot = sel || hover_i == Some(i) || held == Some(i);
        let sizing = held == Some(i) && matches!(e.drag, Some(Drag::Resize { .. }));
        ui.outline_kept(own, g.turn(), if hot { c.accent } else { alpha(c.text, 0.3) }, if sel { 2.0 } else { 1.5 }, !sizing);
        // (one of lyrics with nothing playing is empty: a bare outline nobody could place)
        if e.quiet && g.turn().is_none() && empty_when_quiet(&e.items[i]) && own[2] > 120.0 && own[3] > 40.0 {
            let t = ui.fit("Music · when something plays", 13.0, 0, own[2] - 24.0);
            ui.text_c(&t, own[0] + own[2] / 2.0, own[1] + own[3] / 2.0, 13.0, alpha(c.text, 0.55), 0);
        }
        zones.push(Zone { r: own, turn: g.turn(), hit: Hit::Item(i) });
        if !e.fixed(i) { edge_zones(zones, i, g.own(), g.turn()); }
        if hot && !sel && !e.fixed(i) { corners(ui, own, g.turn()); }
        if sel { top = Some((i, g)); }
    }
    // the chosen one's handles over everything: its corners, and the round one that twists it
    if let Some((i, g)) = top {
        let own = g.own();
        zones.push(Zone { r: own, turn: g.turn(), hit: Hit::Item(i) });
        if !e.fixed(i) { edge_zones(zones, i, g.own(), g.turn()); }
        // (on whole pixels with its outline)
        let own = if g.turn().is_none() { [(own[0] * s).floor() / s, (own[1] * s).floor() / s, own[2], own[3]] } else { own };
        let pulled = e.shaping(i);
        if pulled { grips(ui, own, g.turn()); } else if !e.fixed(i) { corners(ui, own, g.turn()); }
        // (a part of the lock screen's design isn't turned)
        if e.part(i).is_some() { return; }
        let corner = turn_pt(own[0] + own[2], own[1], g.turn());
        let knob = turn_pt(own[0] + own[2] + 18.0, own[1] - 18.0, g.turn());
        ui.line(corner, knob, alpha(c.accent, 0.8), 1.5);
        let hov = e.hover == Some(Hit::Twist(i)) || matches!(e.drag, Some(Drag::Twist { .. }));
        ui.rect(knob.0 - 12.0, knob.1 - 12.0, 24.0, 24.0, 12.0, if hov { c.text } else { c.accent });
        ui.icon("rotate_right", knob.0, knob.1, 15.0, if hov { c.frame } else { c.on_accent }, false);
        zones.push(Zone { r: [own[0] + own[2] + 18.0 - 13.0, own[1] - 18.0 - 13.0, 26.0, 26.0], turn: g.turn(), hit: Hit::Twist(i) });
        // (its angle, while it's being twisted: upright, over its middle)
        if matches!(e.drag, Some(Drag::Twist { .. })) {
            let (cx, cy) = g.mid();
            let t = format!("{:.0}°", g.a);
            let tw = ui.w(&t, 13.0, 5) + 20.0;
            ui.rect(cx - tw / 2.0, cy - 15.0, tw, 30.0, 15.0, c.accent);
            ui.text_c(&t, cx, cy, 13.0, c.on_accent, 5);
        }
    }
}

/// a widget's edges and corners to hold (over its own zone)
fn edge_zones(zones: &mut Vec<Zone>, i: usize, o: [f32; 4], turn: Option<Turn>) {
    let t = 10f32.min(o[2] / 4.0).min(o[3] / 4.0).max(4.0);
    let cs = 18f32.min(o[2] / 3.0).min(o[3] / 3.0).max(6.0);
    let mut z = |r: [f32; 4], e: u8| zones.push(Zone { r, turn, hit: Hit::Edge(i, e) });
    z([o[0] - t / 2.0, o[1] + cs / 2.0, t, o[3] - cs], 1);
    z([o[0] + o[2] - t / 2.0, o[1] + cs / 2.0, t, o[3] - cs], 4);
    z([o[0] + cs / 2.0, o[1] - t / 2.0, o[2] - cs, t], 2);
    z([o[0] + cs / 2.0, o[1] + o[3] - t / 2.0, o[2] - cs, t], 8);
    z([o[0] - cs / 2.0, o[1] - cs / 2.0, cs, cs], 1 | 2);
    z([o[0] + o[2] - cs / 2.0, o[1] - cs / 2.0, cs, cs], 4 | 2);
    z([o[0] - cs / 2.0, o[1] + o[3] - cs / 2.0, cs, cs], 1 | 8);
    z([o[0] + o[2] - cs / 2.0, o[1] + o[3] - cs / 2.0, cs, cs], 4 | 8);
}
/// the dots at its corners and the middles of its sides: where it's held to resize
fn corners(ui: &mut Ui, o: [f32; 4], turn: Option<Turn>) {
    let c = ui.c;
    for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.0), (0.5, 1.0), (0.0, 0.5), (1.0, 0.5)] {
        let (x, y) = turn_pt(o[0] + o[2] * fx, o[1] + o[3] * fy, turn);
        let r = if fx == 0.5 || fy == 0.5 { 3.5 } else { 5.0 };
        ui.rect(x - r - 1.5, y - r - 1.5, 2.0 * r + 3.0, 2.0 * r + 3.0, r + 1.5, c.frame);
        ui.rect(x - r, y - r, 2.0 * r, 2.0 * r, r, c.accent);
    }
}

/// its four corners to pull, each by itself (the corners button on its bar): squares, not dots
fn grips(ui: &mut Ui, o: [f32; 4], turn: Option<Turn>) {
    let c = ui.c;
    for (fx, fy) in [(0.5, 0.0), (0.5, 1.0), (0.0, 0.5), (1.0, 0.5)] {
        let (x, y) = turn_pt(o[0] + o[2] * fx, o[1] + o[3] * fy, turn);
        ui.rect(x - 5.0, y - 5.0, 10.0, 10.0, 2.5, c.frame);
        ui.rect(x - 3.5, y - 3.5, 7.0, 7.0, 1.5, c.accent);
    }
    for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (x, y) = turn_pt(o[0] + o[2] * fx, o[1] + o[3] * fy, turn);
        ui.rect(x - 9.0, y - 9.0, 18.0, 18.0, 4.5, c.frame);
        ui.rect(x - 7.0, y - 7.0, 14.0, 14.0, 3.0, c.accent);
        ui.rect(x - 3.5, y - 3.5, 7.0, 7.0, 1.5, c.on_accent);
    }
}

/// the lock screen's password box: drag it where it goes
fn password(ui: &mut Ui, e: &Edit, name: &str, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    let Some((fx, fy)) = e.pw_on(name) else { return };
    let c = ui.c;
    let (bx, by) = (fx * lw - PW.0 / 2.0, fy * lh - PW.1 / 2.0);
    let on = matches!(e.drag, Some(Drag::Password(..))) || e.hover == Some(Hit::Password);
    ui.rect(bx, by, PW.0, PW.1, 16.0, alpha(c.frame, 0.85));
    ui.rect(bx + PW.0 / 2.0 - 32.0, by + 4.0, 64.0, 64.0, 32.0, c.high);
    ui.icon("person", bx + PW.0 / 2.0, by + 36.0, 30.0, c.sub, true);
    ui.rect(bx + 20.0, by + 78.0, PW.0 - 40.0, 40.0, 12.0, c.high);
    ui.icon("lock", bx + 42.0, by + 98.0, 17.0, c.accent, true);
    ui.text("Password: drag to move", bx + 62.0, by + 98.0, 12.5, c.sub, 0);
    ui.outline([bx, by, PW.0, PW.1], None, if on { c.accent } else { alpha(c.text, 0.3) }, 1.5);
    zones.push(Zone { r: [bx, by, PW.0, PW.1], turn: None, hit: Hit::Password });
}

/// a gap with end caps and its length
fn gap(ui: &mut Ui, h: bool, from: f32, to: f32, cross: f32) {
    let c = ui.c;
    let len = (to - from).abs();
    if len < 1.0 { return; }
    let (a, b) = (from.min(to), from.max(to));
    if h { ui.rect(a, cross - 1.0, len, 2.0, 0.0, c.accent); ui.rect(a, cross - 5.0, 2.0, 10.0, 0.0, c.accent); ui.rect(b - 2.0, cross - 5.0, 2.0, 10.0, 0.0, c.accent); }
    else { ui.rect(cross - 1.0, a, 2.0, len, 0.0, c.accent); ui.rect(cross - 5.0, a, 10.0, 2.0, 0.0, c.accent); ui.rect(cross - 5.0, b - 2.0, 10.0, 2.0, 0.0, c.accent); }
    if len > 30.0 {
        let t = format!("{} px", len.round());
        let tw = ui.w(&t, 11.0, 3) + 12.0;
        let (cx, cy) = if h { ((a + b) / 2.0, cross) } else { (cross, (a + b) / 2.0) };
        ui.rect(cx - tw / 2.0, cy - 11.0, tw, 22.0, 11.0, c.accent);
        ui.text_c(&t, cx, cy, 11.0, c.on_accent, 3);
    }
}

/// what a moving widget is lined up with, the equal gaps, and (Distances) how far it is from each edge
fn guides(ui: &mut Ui, e: &Edit, name: &str, lw: f32, lh: f32) {
    let c = ui.c;
    if e.guide_screen == name {
        for g in &e.guides { ui.rect(g[0], g[1], g[2].max(1.0), g[3].max(1.0), 0.0, c.accent); }
        for m in &e.measures { gap(ui, m.h, m.from, m.to, m.cross); }
    }
    if !e.distances() { return; }
    let r = match e.drag {
        Some(Drag::Move { i, .. }) if e.screen_of(i) == name => { let g = geo(&e.items[i], lw, lh); Some([g.x, g.y, g.bw, g.bh]) }
        Some(Drag::Card { kind, out: true, x, y, .. }) if e.guide_screen == name => { let (w, h) = wspec::default_size(kind, ""); Some([x, y, w, h]) }
        _ => None,
    };
    if let Some(r) = r {
        gap(ui, true, 0.0, r[0], r[1] + r[3] / 2.0);
        gap(ui, true, r[0] + r[2], lw, r[1] + r[3] / 2.0);
        gap(ui, false, 0.0, r[1], r[0] + r[2] / 2.0);
        gap(ui, false, r[1] + r[3], lh, r[0] + r[2] / 2.0);
    }
}

/// how tall a setting's row is
fn opt_height(e: &mut Edit, o: &Opt, v: &Value, cw: f32) -> f32 {
    match &o.ctl {
        Ctl::Toggle(_) => 28.0,
        Ctl::Header => 26.0,
        Ctl::Dropdown(..) | Ctl::Font | Ctl::Icon | Ctl::App | Ctl::Choice(..) | Ctl::Text(_) => 20.0 + 34.0,
        Ctl::Go(_) => 40.0,
        Ctl::Slider { .. } => 20.0 + 30.0,
        // (a row each, then the box to add one)
        Ctl::Apps => 20.0 + v.as_array().map_or(0, |l| l.len()) as f32 * 32.0 + 34.0,
        Ctl::Colour => 20.0 + 30.0,
        Ctl::File => {
            let n = e.recent_list().len();
            let th = (cw - 18.0) / 4.0 * 0.7;
            let _ = v;
            20.0 + 34.0 + 6.0 + 16.0 + if n > 0 { 6.0 + 16.0 + 6.0 + n.div_ceil(4) as f32 * (th + 6.0) } else { 6.0 } + 34.0
        }
    }
}

/// a setting's number as it's shown
fn slider_text(key: &str, v: f64) -> String {
    match key {
        "opacity" | "bgOpacity" | "blurStrength" => format!("{:.0} %", v * 100.0),
        "rotation" | "turn" | "gradTurn" => format!("{v:.0}°"),
        // (your own widget's pieces)
        "x" | "y" | "w" | "h" => format!("{:.1} %", v * 100.0),
        "alpha" | "track" | "cardA" => format!("{:.0} %", v * 100.0),
        k if k.ends_with("Pc") => format!("{v:.0} %"),
        "size" if v < 1.0 => "Fits".into(),
        "lyricsOffset" => format!("{v:+.1} s"),
        "radius" if v < 0.0 => "Auto".into(),
        "radius" | "lineThickness" | "shadowDistance" => format!("{v:.0} px"),
        _ => format!("{v:.0}"),
    }
}

/// one setting drawn at (x, y), cw wide
#[allow(clippy::too_many_arguments)]
fn opt_row(ui: &mut Ui, e: &mut Edit, k: usize, o: &Opt, v: &Value, x: f32, y: f32, cw: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let typing = e.field.as_ref().filter(|f| f.k == k).map(|f| (f.kind, f.buf.clone()));
    match &o.ctl {
        Ctl::Toggle(_) => {
            let on = v.as_bool().unwrap_or(false);
            let t = ui.fit(&o.label, 12.5, 0, cw - 56.0);
            ui.text(&t, x, y + 14.0, 12.5, c.text, 0);
            let (tx, ty) = (x + cw - 44.0, y + 2.0);
            // (its knob slides across, its colours turning with it)
            let kn = ui.tw("knob", k, on as u8 as f32, 260.0, STANDARD);
            ui.rect(tx, ty, 44.0, 24.0, 12.0, lerp(c.control, c.accent, kn));
            ui.rect(tx + 3.0 + 20.0 * kn, ty + 3.0, 18.0, 18.0, 9.0, lerp(c.sub, c.on_accent, kn));
            zones.push(Zone { r: [x, y, cw, 28.0], turn: None, hit: Hit::Toggle(k) });
            return;
        }
        Ctl::Header => { ui.text(&o.label, x, y + 16.0, 12.5, c.accent, 5); return; }
        // (a wide button of its own: onto the workbench)
        Ctl::Go(name) => {
            let hk = ui.hov(Hit::Go(k), hov == Some(Hit::Go(k)));
            ui.rect(x, y, cw, 38.0, 11.0, lerp(c.accent, c.on_accent, 0.12 * hk));
            let t = ui.fit(crate::i18n::tr(name), 12.5, 5, cw - 60.0);
            let tw = ui.w(&t, 12.5, 5);
            let tx = x + (cw - tw - 26.0) / 2.0;
            ui.icon(if o.key == "flat" { "deployed_code" } else { "edit" }, tx + 9.0, y + 19.0, 18.0, c.on_accent, true);
            ui.text(&t, tx + 26.0, y + 19.0, 12.5, c.on_accent, 5);
            zones.push(Zone { r: [x, y, cw, 38.0], turn: None, hit: Hit::Go(k) });
            return;
        }
        _ => {}
    }
    let t = ui.fit(&o.label, 11.0, 0, if o.ctl == Ctl::Colour { cw - 70.0 } else { cw });
    ui.text(&t, x, y + 8.0, 11.0, c.sub, 0);
    let y = y + 20.0;
    match &o.ctl {
        Ctl::Dropdown(_, list) => {
            let cur = val_str(v);
            let label = list.iter().find(|(a, _)| *a == cur).map(|(_, b)| b.clone()).unwrap_or(cur);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            ui.drop_field(zones, x, y, cw, 34.0, 9.0, &label, open, hov == Some(Hit::Drop(k)), Hit::Drop(k));
        }
        Ctl::Icon | Ctl::App => {
            let cur = val_str(v);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            let icon = o.ctl == Ctl::Icon;
            let label = if icon { match cur.as_str() { "" => "No icon".to_string(), "play" => "Play or pause".into(), _ => crate::glyphs::names().iter().find(|n| n.0 == cur).map_or(cur.replace('_', " "), |n| n.1.clone()) } }
                else if cur.is_empty() { "Pick an app".into() } else { e.app_list().iter().find(|a| a.id == cur).map_or(cur.clone(), |a| a.name.clone()) };
            let inset = if icon && !cur.is_empty() { 28.0 } else { 0.0 };
            ui.drop_field(zones, x, y, cw, 34.0, 9.0, "", open, hov == Some(Hit::Drop(k)), Hit::Drop(k));
            if inset > 0.0 { ui.icon(if cur == "play" { "play_arrow" } else { &cur }, x + 20.0, y + 17.0, 19.0, c.text, false); }
            let t = ui.fit(&label, 12.5, 0, cw - 44.0 - inset);
            ui.text(&t, x + 12.0 + inset, y + 17.0, 12.5, c.text, 0);
        }
        Ctl::Font => {
            let cur = val_str(v);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            ui.drop_field(zones, x, y, cw, 34.0, 9.0, if cur.is_empty() { "The look's own" } else { &cur }, open, hov == Some(Hit::Drop(k)), Hit::Drop(k));
        }
        Ctl::Choice(_, list) => {
            let cur = val_str(v);
            let names: Vec<String> = list.iter().map(|(_, b)| b.clone()).collect();
            ui.segmented(zones, 100 + k, x, y, cw, 34.0, &names, list.iter().position(|(a, _)| *a == cur), |j| hov == Some(Hit::Choice(k, j)), |j| Hit::Choice(k, j));
        }
        Ctl::Slider { from, to, .. } => {
            let val = num(v);
            for (bx, ic, hit) in [(x, "remove", Hit::Less(k)), (x + cw - 58.0 - 26.0, "add", Hit::More(k))] {
                let hk = ui.hov(hit, hov == Some(hit));
                ui.rect(bx, y + 2.0, 26.0, 26.0, 13.0, lerp(c.high, c.control, hk));
                ui.icon(ic, bx + 13.0, y + 15.0, 15.0, c.text, false);
                zones.push(Zone { r: [bx, y + 2.0, 26.0, 26.0], turn: None, hit });
            }
            let (tx, tl) = (x + 26.0 + 14.0, cw - 58.0 - 26.0 - 14.0 - 26.0 - 14.0);
            let f = (((val.max(*from)) - from) / (to - from).max(1e-9)).clamp(0.0, 1.0) as f32;
            let held = matches!(e.drag, Some(Drag::Slide { k: kk, .. }) if kk == k) || hov == Some(Hit::Slide(k));
            let grow = ui.hov(Hit::Slide(k), held);
            // (wavy lines on: the shell's wavy level, its handle a little taller under the pointer)
            if crate::draw::look().wavy {
                crate::cc::wavy(&mut ui.pm, tx - ui.ox, y + 15.0 - ui.oy, tl, f, ui.s, c.accent, c.control);
                if grow > 0.01 { ui.rect(tx + tl * f - 3.0, y + 15.0 - 12.0 - 2.0 * grow, 6.0, 24.0 + 4.0 * grow, 3.0, c.accent); }
            } else {
                ui.rect(tx, y + 13.0, tl, 4.0, 2.0, c.control);
                ui.rect(tx, y + 13.0, tl * f, 4.0, 2.0, c.accent);
                let r = 7.0 + 2.0 * grow;
                ui.rect(tx + tl * f - r, y + 15.0 - r, 2.0 * r, 2.0 * r, r, c.accent);
            }
            zones.push(Zone { r: [tx, y, tl, 30.0], turn: None, hit: Hit::Slide(k) });
            let t = slider_text(&o.key, val);
            let tw = ui.w(&t, 12.0, 3);
            ui.text(&t, x + cw - tw, y + 15.0, 12.0, c.text, 3);
        }
        Ctl::Colour => {
            let cur = val_str(v);
            let mine = cur.starts_with('#');
            let open = e.cpick.as_ref().is_some_and(|p| p.row == k);
            for (j, (id, _)) in wspec::COLOURS.iter().enumerate() {
                let sx = x + j as f32 * 36.0;
                let on = cur == *id;
                let col = if id.is_empty() { c.high } else { crate::faces::opt_col(ui.p, &serde_json::json!({ "c": id }), "c", c.text) };
                ui.rect(sx, y, 30.0, 30.0, 15.0, if on { c.accent } else { c.hair });
                let inset = if on { 3.0 } else { 1.0 };
                ui.rect(sx + inset, y + inset, 30.0 - 2.0 * inset, 30.0 - 2.0 * inset, 15.0 - inset, col);
                if id.is_empty() { ui.icon("format_color_reset", sx + 15.0, y + 15.0, 16.0, c.sub, false); }
                zones.push(Zone { r: [sx, y, 30.0, 30.0], turn: None, hit: Hit::Colour(k, j) });
            }
            // (any colour at all: the last swatch, one's own colour in it once there is one, opens
            // a picker: a square and a hue bar to drag, the code to type, a row of colours)
            let code = match (&typing, e.cpick.as_ref().filter(|p| p.row == k)) {
                (Some((FieldKind::Hex, b)), _) if b.len() == 7 => b.clone(),
                (_, Some(p)) => p.code(),
                _ if mine => cur.clone(),
                _ => { let col = if cur.is_empty() { c.accent } else { crate::faces::opt_col(ui.p, &serde_json::json!({ "c": cur }), "c", c.text) }; format!("#{:02x}{:02x}{:02x}", (col.blue() * 255.0) as u8, (col.green() * 255.0) as u8, (col.red() * 255.0) as u8) }
            };
            e.cp_shown.insert(k, code.clone());
            let sx = x + wspec::COLOURS.len() as f32 * 36.0;
            let hk = ui.hov(Hit::CpOpen(k), hov == Some(Hit::CpOpen(k)));
            let ring = if mine || open { c.accent } else { lerp(c.hair, c.sub, hk) };
            ui.rect(sx, y, 30.0, 30.0, 15.0, ring);
            let inset = if mine || open { 3.0 } else { 1.0 };
            if mine || open {
                let own = crate::faces::opt_col(ui.p, &serde_json::json!({ "c": code }), "c", c.text);
                ui.rect(sx + inset, y + inset, 30.0 - 2.0 * inset, 30.0 - 2.0 * inset, 15.0 - inset, own);
            } else {
                ui.rect(sx + inset, y + inset, 30.0 - 2.0 * inset, 30.0 - 2.0 * inset, 15.0 - inset, lerp(c.high, c.control, hk));
                ui.icon("palette", sx + 15.0, y + 15.0, 16.0, c.text, false);
            }
            zones.push(Zone { r: [sx, y, 30.0, 30.0], turn: None, hit: Hit::CpOpen(k) });
            // (its code on the name's line, at the right)
            if mine || open { let cw2 = ui.w(&code.to_uppercase(), 11.0, 3); ui.text(&code.to_uppercase(), x + cw - cw2, y - 12.0, 11.0, c.sub, 3); }
        }
        Ctl::Text(_) => {
            let (active, text) = match &typing { Some((_, b)) => (true, b.clone()), None => (false, val_str(v)) };
            ui.field(x, y, cw, 34.0, &crate::i18n::theirs(&text), "Type, then Enter", active);
            zones.push(Zone { r: [x, y, cw, 34.0], turn: None, hit: Hit::Field(k) });
        }
        Ctl::File => {
            let cur = val_str(v);
            let bw = ui.button(zones, x, y, 34.0, "Choose…", "folder_open", true, false, Hit::FileChoose(k));
            if !cur.is_empty() { ui.button(zones, x + bw + 6.0, y, 34.0, crate::i18n::clear(), "", false, hov == Some(Hit::FileClear(k)), Hit::FileClear(k)); }
            let home = std::env::var("HOME").unwrap_or_default();
            let said = if cur.is_empty() { "No picture yet".to_string() } else { cur.replacen(&home, "~", 1) };
            let t = ui.fit(&said, 10.5, 0, cw);
            let mut yy = y + 34.0 + 6.0;
            ui.text(&t, x, yy + 8.0, 10.5, c.sub, 0);
            yy += 16.0 + 6.0;
            let recent = e.recent_list().clone();
            if !recent.is_empty() {
                ui.text("Recent pictures", x, yy + 8.0, 10.5, c.sub, 0);
                yy += 16.0 + 6.0;
                let tw = (cw - 18.0) / 4.0;
                let th = tw * 0.7;
                let (pw, ph) = ((tw * ui.s).round() as u32, (th * ui.s).round() as u32);
                let mut loaded = 0;
                for (j, f) in recent.iter().enumerate() {
                    let (tx, ty) = (x + (j % 4) as f32 * (tw + 6.0), yy + (j / 4) as f32 * (th + 6.0));
                    let on = cur == *f;
                    ui.rect(tx, ty, tw, th, 8.0, if on { c.accent } else { c.high });
                    // (a couple read each time it's drawn: twelve big pictures at once held the editor up)
                    if !e.thumbs.contains_key(f) {
                        if loaded < 2 { loaded += 1; let px = crate::wall::render(&std::path::PathBuf::from(f), pw, ph).and_then(|d| Pixmap::from_vec(d, tiny_skia::IntSize::from_wh(pw, ph)?)); e.thumbs.insert(f.clone(), px); }
                        else { e.more = true; }
                    }
                    if let Some(Some(px)) = e.thumbs.get(f) {
                        let inset = if on { 3.0 } else { 0.0 };
                        let (dx, dy) = (((tx - ui.ox) * ui.s).round() as i32, ((ty - ui.oy) * ui.s).round() as i32);
                        let k = (inset * ui.s).round() as i32;
                        crate::draw::blit_over(&mut ui.pm, px, dx, dy, Some((dx + k, dy + k, dx + pw as i32 - k, dy + ph as i32 - k)));
                    }
                    zones.push(Zone { r: [tx, ty, tw, th], turn: None, hit: Hit::Recent(k, j) });
                }
                yy += recent.len().div_ceil(4) as f32 * (th + 6.0);
            }
            let (active, text) = match &typing { Some((FieldKind::Path, b)) => (true, b.clone()), _ => (false, String::new()) };
            ui.field(x, yy, cw, 34.0, &text, "…or type a path, then Enter", active);
            zones.push(Zone { r: [x, yy, cw, 34.0], turn: None, hit: Hit::Field(k) });
        }
        Ctl::Apps => {
            let list: Vec<crate::wapps::App> = crate::wapps::chosen(&serde_json::json!({ "apps": v.clone() }));
            let mut yy = y;
            for (j, a) in list.iter().enumerate() {
                ui.rect(x, yy, cw, 28.0, 9.0, c.high);
                // (its own icon, as the widget shows it)
                let ip = (18.0 * ui.s).round() as u32;
                if let Some(pic) = crate::widgets::app_icon(&a.icon, ip) {
                    let (dx, dy) = (((x + 6.0 - ui.ox) * ui.s).round() as i32, ((yy + 5.0 - ui.oy) * ui.s).round() as i32);
                    crate::draw::blit_over(&mut ui.pm, &pic, dx, dy, None);
                } else { ui.icon("apps", x + 15.0, yy + 14.0, 15.0, c.sub, false); }
                let nm = ui.fit(&a.name, 12.0, 0, cw - 32.0 - 60.0);
                ui.text(&nm, x + 32.0, yy + 14.0, 12.0, c.text, 0);
                for (bx, ic, hit) in [(x + cw - 56.0, "arrow_upward", Hit::AppUp(k, j)), (x + cw - 28.0, "close", Hit::AppDel(k, j))] {
                    if ic == "arrow_upward" && j == 0 { continue; }
                    let hk = ui.hov(hit, hov == Some(hit));
                    ui.rect(bx, yy + 2.0, 24.0, 24.0, 12.0, lerp(c.high, c.control, hk));
                    ui.icon(ic, bx + 12.0, yy + 14.0, 14.0, c.text, false);
                    zones.push(Zone { r: [bx, yy + 2.0, 24.0, 24.0], turn: None, hit });
                }
                yy += 32.0;
            }
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            // (as many as it shows: no Add past them (#632))
            if list.len() >= crate::wapps::MAX { ui.text(&crate::i18n::trf("That's the most it shows ({})", &[&crate::wapps::MAX]), x + 4.0, yy + 17.0, 12.0, c.sub, 0); }
            else { ui.drop_field(zones, x, yy, cw, 34.0, 9.0, if list.is_empty() { "Add an app (type to find one)" } else { "Add another app" }, open, hov == Some(Hit::Drop(k)), Hit::Drop(k)); }
        }
        Ctl::Toggle(_) | Ctl::Header | Ctl::Go(_) => {}
    }
}


/// the chosen widget's panel, at the side of the screen away from it: a head (its kind, its look,
/// a quarter turn, remove) and under it its settings, which scroll: its looks as little pictures
/// (a clock's in groups: Digital, Analog, …), then its settings in sections
struct Chosen { i: usize, kind: String, bar: [f32; 4], panel: Option<[f32; 4]>, dock: char, rows: Vec<(Opt, Value, f32)>, content: f32, cw: f32, gal: Gallery }

/// the looks on the panel: the groups' names (none: one group), the one shown, its looks (their
/// place in the kind's list, id, name), how tall it is with its heading
struct Gallery { tabs: Vec<String>, tab: usize, tiles: Vec<(usize, &'static str, &'static str)>, h: f32, cols: usize, tw: f32, th: f32 }

const PANEL_W: f32 = 380.0;
const HEAD_H: f32 = 60.0;

fn gallery(e: &Edit, i: usize, kind: &str, cw: f32) -> Gallery {
    let all = wspec::faces(kind);
    let none = Gallery { tabs: Vec::new(), tab: 0, tiles: Vec::new(), h: 0.0, cols: 3, tw: 0.0, th: 0.0 };
    // (your own widget: its looks are what a new one starts as; put together, it has none)
    if all.len() < 2 || kind == crate::wcustom::KIND && (e.building() || e.items[i]["opts"]["pieces"].is_array()) { return none; }
    let groups = wspec::face_groups(kind);
    let cur = wspec::face_id(kind, e.items[i]["face"].as_str().unwrap_or(""));
    // (the group shown: the one picked on its tabs, else the one its look is in)
    let tab = e.look_tab.filter(|t| t.0 == i).map(|t| t.1).filter(|t| *t < groups.len())
        .or_else(|| groups.iter().position(|g| g.1.iter().any(|f| f.0 == cur))).unwrap_or(0);
    let tabs: Vec<String> = if groups.len() > 1 { groups.iter().map(|g| g.0.to_string()).collect() } else { Vec::new() };
    let tiles = groups[tab].1.iter().map(|f| (all.iter().position(|a| a.0 == f.0).unwrap_or(0), f.0, f.1)).collect::<Vec<_>>();
    let cols = 3;
    let tw = (cw - 8.0 * (cols - 1) as f32) / cols as f32;
    let th = (tw * 0.62).round() + 26.0;
    let rows = tiles.len().div_ceil(cols) as f32;
    let h = 26.0 + if tabs.is_empty() { 0.0 } else { 34.0 + 10.0 } + rows * (th + 8.0) - 8.0 + 18.0;
    Gallery { tabs, tab, tiles, h, cols, tw, th }
}

fn chosen_lay(_p: &mut Painter, _s: f32, e: &mut Edit, name: &str, lw: f32, lh: f32) -> Option<Chosen> {
    let i = e.selected?;
    if e.adding || i >= e.items.len() || !matches!(e.drag, None | Some(Drag::Slide { .. } | Drag::Piece { .. } | Drag::PieceSize { .. } | Drag::Bar { .. })) || e.screen_of(i) != name { return None; }
    let g = geo(&e.items[i], lw, lh);
    let kind = e.items[i]["type"].as_str().unwrap_or("").to_string();
    let panel_w = PANEL_W.min(lw - 32.0);
    let cw = panel_w - 28.0;
    let gal = gallery(e, i, &kind, cw);
    let opts = e.options(i);
    let rows: Vec<(Opt, Value, f32)> = opts.into_iter().map(|o| { let v = e.value(i, &o); let h = opt_height(e, &o, &v, cw); (o, v, h) }).collect();
    let content: f32 = gal.h + rows.iter().map(|r| r.2).sum::<f32>() + 10.0 * rows.len().saturating_sub(1) as f32;
    // (on the side away from it: the widget stays in sight)
    let dock = if !e.building() && g.x + g.bw / 2.0 > lw / 2.0 { 'l' } else { 'r' };
    let x = if dock == 'l' { 16.0 } else { lw - 16.0 - panel_w };
    let top = 112.0;
    // (clear of the strip along the bottom while it's open)
    let bottom = if e.presets_open { preset_box(e, lw, lh).map_or(lh, |b| b[1]) } else { lh } - 16.0;
    let want = content + 2.0 * crate::draw::pad_v(16.0, panel_w, 2000.0, 14.0, 14.0);
    let py = top + HEAD_H + 8.0;
    let panel_h = want.min((bottom - py).max(120.0));
    let shown = !rows.is_empty() || gal.h > 0.0;
    let whole = |b: [f32; 4]| [b[0].round(), b[1].round(), b[2], b[3]];
    Some(Chosen { i, kind, bar: whole([x, top, panel_w, HEAD_H]), panel: shown.then(|| whole([x, py, panel_w, panel_h])), dock, rows, content, cw, gal })
}

/// the panel's head: the kind's icon and name, the look it has, a quarter turn, remove
fn bar(ui: &mut Ui, e: &mut Edit, l: &Chosen, zones: &mut Vec<Zone>) {
    if e.building() { bench::head(ui, e, l.bar, zones); return; }
    let c = ui.c;
    let i = l.i;
    let [x0, y0, w, h] = l.bar;
    let part = e.group(i);
    let (tname, ticon) = part.map_or_else(|| wspec::type_name(&l.kind), |g| (g.name, g.icon));
    let face = wspec::face_id(&l.kind, e.items[i]["face"].as_str().unwrap_or(""));
    let looks = wspec::faces(&l.kind);
    ui.panel(x0, y0, w, h, 16.0);
    zones.push(Zone { r: [x0, y0, w, h], turn: None, hit: Hit::Bar });
    let mid_y = y0 + h / 2.0;
    let hp = crate::draw::pad_in(16.0, w, h, 12.0);
    ui.rect(x0 + hp, mid_y - 18.0, 36.0, 36.0, 18.0, c.cont);
    ui.icon(ticon, x0 + hp + 18.0, mid_y, 20.0, c.on_cont, false);
    // (the buttons from the right: remove, a quarter turn, a picture for the Picture widget)
    let mut bx = x0 + w - hp - 32.0;
    let mut btns: Vec<(&str, Hit, bool)> = vec![("delete", Hit::Remove(i), true), ("rotate_right", Hit::Turn(i), false)];
    // (a part of the design: back where it was drawn; what holds the password stays)
    if let Some(g) = part { btns = if g.stays { Vec::new() } else { vec![("delete", Hit::Remove(i), true)] }; btns.push(("undo", Hit::Turn(i), false)); }
    if l.kind == crate::wcustom::KIND { btns.push(("ios_share", Hit::Export(i), false)); }
    if l.kind == "image" { btns.push(("add_photo_alternate", Hit::Picture(i), false)); }
    // (a second one of it; a part of the lock screen's design is the only one)
    if part.is_none() { btns.push(("content_copy", Hit::Twin(i), false)); btns.push(("deployed_code", Hit::Shape(i), false)); }
    for (n, (ic, hit, danger)) in btns.iter().enumerate() {
        let k = ui.hov(*hit, e.hover == Some(*hit));
        if *danger { if k > 0.01 { ui.rect(bx, mid_y - 16.0, 32.0, 32.0, 10.0, alpha(c.danger, 0.2 * k)); } }
        // (its corners being pulled: lit)
        let lit = matches!(hit, Hit::Shape(i) if e.shaping(*i));
        if !*danger { ui.rect(bx, mid_y - 16.0, 32.0, 32.0, 10.0, if lit { lerp(c.accent, c.on_accent, 0.12 * k) } else { lerp(c.high, c.control, k) }); }
        ui.icon(ic, bx + 16.0, mid_y, 19.0, if *danger { c.danger } else if lit { c.on_accent } else { c.text }, lit);
        zones.push(Zone { r: [bx, mid_y - 16.0, 32.0, 32.0], turn: None, hit: *hit });
        if n == 0 && btns.len() > 1 { ui.rect(bx - 6.0, mid_y - 11.0, 1.0, 22.0, 0.0, c.hair); bx -= 12.0; }
        bx -= 38.0;
    }
    let tx = x0 + hp + 48.0;
    let room = bx + 32.0 - 8.0 - tx;
    let t = ui.fit(tname, 14.0, 5, room);
    // (your own: by the name you gave it)
    let own = e.items[i]["opts"]["name"].as_str().map(str::trim).filter(|n| l.kind == crate::wcustom::KIND && !n.is_empty()).map(crate::i18n::theirs);
    if l.kind == crate::wcustom::KIND && e.items[i]["opts"]["pieces"].is_array() {
        let Some(n) = own else { ui.text(&t, tx, mid_y, 14.0, c.text, 5); return };
        let (n, u) = (ui.fit(&n, 14.0, 5, room), ui.fit(tname, 11.5, 0, room));
        ui.text(&n, tx, mid_y - 8.0, 14.0, c.text, 5);
        ui.text(&u, tx, mid_y + 10.0, 11.5, c.sub, 0);
    } else if looks.len() > 1 {
        let ln = looks.iter().find(|k| k.0 == face).map_or("", |k| k.1);
        ui.text(&t, tx, mid_y - 8.0, 14.0, c.text, 5);
        let sub = ui.fit(&crate::i18n::trf("{} look", &[&crate::i18n::tr(ln)]), 11.5, 0, room);
        ui.text(&sub, tx, mid_y + 10.0, 11.5, c.sub, 0);
    } else { ui.text(&t, tx, mid_y, 14.0, c.text, 5); }
}

/// the looks as little pictures, a group at a time
fn gallery_draw(ui: &mut Ui, e: &mut Edit, l: &Chosen, ctx: &crate::widgets::Ctx, x: f32, y: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let gl = &l.gal;
    let hov = e.hover;
    let cur = wspec::face_id(&l.kind, e.items[l.i]["face"].as_str().unwrap_or(""));
    ui.text("Look", x, y + 16.0, 12.5, c.accent, 5);
    let mut y = y + 26.0;
    if !gl.tabs.is_empty() {
        ui.segmented(zones, 90, x, y, l.cw, 34.0, &gl.tabs, Some(gl.tab), |j| hov == Some(Hit::Group(j)), Hit::Group);
        y += 44.0;
    }
    let ph = gl.th - 26.0;
    let mut made = 0;
    let began = std::time::Instant::now();
    for (n, (j, id, name)) in gl.tiles.iter().enumerate() {
        let (tx, ty) = (x + (n % gl.cols) as f32 * (gl.tw + 8.0), y + (n / gl.cols) as f32 * (gl.th + 8.0));
        let on = *id == cur;
        let k = ui.hov(Hit::Face(*j), hov == Some(Hit::Face(*j)) && !on);
        if on { ui.rect(tx, ty, gl.tw, gl.th, 12.0, c.accent); ui.rect(tx + 2.0, ty + 2.0, gl.tw - 4.0, gl.th - 4.0, 10.0, c.cont); }
        else { ui.rect(tx, ty, gl.tw, gl.th, 12.0, lerp(c.high, c.control, k)); }
        // (each look's own little picture, made a few at a time: many at once held the editor up)
        let key = format!("look:{}:{id}", l.kind);
        if !e.previews.contains_key(&key) {
            // (as many as 4 ms take, one at least: three of a big kind's were 25 ms in one frame)
            if made == 0 || made < 3 && began.elapsed().as_micros() < 4000 { made += 1; if let Some(px) = preview_face(ui.p, &l.kind, id, ui.s, ctx, Some((gl.tw - 14.0, ph - 8.0))) { e.previews.insert(key.clone(), px); } }
            else { e.more = true; }
        }
        if let Some(px) = e.previews.get(&key) {
            let (pw, pph) = (px.width() as f32 / ui.s, px.height() as f32 / ui.s);
            let (px0, py0) = (tx + (gl.tw - pw) / 2.0, ty + 6.0 + (ph - 4.0 - pph) / 2.0);
            crate::draw::blit_over(&mut ui.pm, px, ((px0 - ui.ox) * ui.s).round() as i32, ((py0 - ui.oy) * ui.s).round() as i32, None);
        }
        let t = ui.fit(&crate::i18n::tr(name), 11.5, if on { 5 } else { 0 }, gl.tw - 10.0);
        ui.text_c(&t, tx + gl.tw / 2.0, ty + gl.th - 14.0, 11.5, if on { c.on_cont } else { c.text }, if on { 5 } else { 0 });
        zones.push(Zone { r: [tx, ty, gl.tw, gl.th], turn: None, hit: Hit::Face(*j) });
    }
}

/// the chosen widget's settings, under its head
fn opts(ui: &mut Ui, e: &mut Edit, l: &Chosen, ctx: &crate::widgets::Ctx, zones: &mut Vec<Zone>) {
    let Some([panel_x, panel_y, panel_w, panel_h]) = l.panel else { return };
    let c = ui.c;
    let (cw, content) = (l.cw, l.content);
    ui.panel(panel_x, panel_y, panel_w, panel_h, 16.0);
    zones.push(Zone { r: [panel_x, panel_y, panel_w, panel_h], turn: None, hit: Hit::Panel });
    let vp = crate::draw::pad_v(16.0, panel_w, panel_h, 14.0, 14.0);
    let win = [panel_x + 14.0, panel_y + vp, cw, panel_h - 2.0 * vp];
    e.opt_room = (content - win[3]).max(0.0);
    e.opt_scroll = e.opt_scroll.clamp(0.0, e.opt_room);
    // (by whole pixels: the long picture below moves by those, and the rows drawn one by one are
    // then exactly where it had them, no letter half a pixel off when the pointer moves after)
    let scroll = (e.opt_scroll * ui.s).round() / ui.s;
    let rows = &l.rows;
    // Scrolled and nothing else changed: all of them are drawn once as one long picture, and each
    // step of the way is that picture moved. Every step drew every row in sight anew, 5 ms of a
    // frame: a glide after the wheel came to a hundred pictures a second at best. (Anything else,
    // the pointer on another row: only the rows in sight, as before, and the long picture is let go)
    let s = ui.s;
    let (state, last) = (e.opt_key, e.opt_last);
    e.opt_last = (state, scroll);
    if e.opt_strip.as_ref().is_some_and(|x| x.0 != state) { e.opt_strip = None; }
    if e.opt_strip.is_none() && state != 0 && last.0 == state && last.1 != scroll && e.opt_room > 0.0 {
        let (pw, ph) = ((cw * s).round() as u32, (content * s).ceil() as u32);
        if let Some(mut px) = Pixmap::new(pw.max(1), ph.clamp(1, 60_000)) {
            // (on the panel's own fill, which is all there is behind the rows: the picture is then
            // copied into its place, row by row, not laid over it pixel by pixel)
            let (bx, by) = (((win[0] - ui.ox) * s).round() as usize, ((win[1] - ui.oy) * s).round() as usize);
            let (bw, bd) = (ui.pm.width() as usize, ui.pm.data_mut());
            let fill: [u8; 4] = bd.get((by * bw + bx) * 4..(by * bw + bx) * 4 + 4).and_then(|x| x.try_into().ok()).unwrap_or([0; 4]);
            for q in px.data_mut().chunks_exact_mut(4) { q.copy_from_slice(&fill); }
            let mut local = Vec::new();
            let was = std::mem::replace(&mut ui.m.moving, false);
            {
                let mut u = Ui { p: &mut *ui.p, pm: px.as_mut(), s, ox: win[0], oy: win[1], c: ui.c, m: &mut *ui.m, salt: ui.salt, back: None };
                let mut y = win[1];
                if l.gal.h > 0.0 { gallery_draw(&mut u, e, l, ctx, win[0], y, &mut local); y += l.gal.h; }
                for (k, (o, v, h)) in rows.iter().enumerate() {
                    if o.ctl == Ctl::Header && (k > 0 || l.gal.h > 0.0) { u.rect(win[0], y - 4.0, cw, 1.0, 0.0, c.hair); }
                    opt_row(&mut u, e, k, o, v, win[0], y, cw, &mut local);
                    y += h + 10.0;
                }
            }
            // (something on it still moving, a switch on its way, more little pictures to come: not kept)
            let moving = std::mem::replace(&mut ui.m.moving, was) || e.more;
            ui.m.moving |= moving;
            if !moving { e.opt_strip = Some((state, px, local)); }
        }
    }
    if let Some((_, px, local)) = &e.opt_strip {
        let (x0, y0) = (((win[0] - ui.ox) * s).round() as i32, ((win[1] - ui.oy) * s).round() as i32);
        let off = (scroll * s).round() as i32;
        let (dw, dh, sw, sh) = (ui.pm.width() as i32, ui.pm.height() as i32, px.width() as i32, px.height() as i32);
        let (wd, hd) = (sw.min(dw - x0), ((win[3] * s).round() as i32).min(dh - y0));
        if x0 >= 0 && y0 >= 0 && wd > 0 {
            let (dst, src) = (ui.pm.data_mut(), px.data());
            for row in 0..hd {
                let v = row + off;
                if v < 0 || v >= sh { continue; }
                let (o, a) = ((((y0 + row) * dw + x0) * 4) as usize, ((v * sw) * 4) as usize);
                dst[o..o + (wd * 4) as usize].copy_from_slice(&src[a..a + (wd * 4) as usize]);
            }
        }
        for z in local {
            let mut z = *z;
            z.r[1] -= off as f32 / s;
            let (zx0, zy0) = (z.r[0].max(win[0]), z.r[1].max(win[1]));
            let (zx1, zy1) = ((z.r[0] + z.r[2]).min(win[0] + win[2]), (z.r[1] + z.r[3]).min(win[1] + win[3]));
            // (a slider's zone keeps its whole length: the press reads the track from it)
            if zx1 > zx0 && zy1 > zy0 { if !matches!(z.hit, Hit::Slide(_)) { z.r[0] = zx0; z.r[2] = zx1 - zx0; } z.r[1] = zy0; z.r[3] = zy1 - zy0; zones.push(z); }
        }
    } else {
    ui.sub(win, zones, |u, z| {
        let mut y = win[1] - scroll;
        if l.gal.h > 0.0 {
            if y + l.gal.h >= win[1] { gallery_draw(u, e, l, ctx, win[0], y, z); }
            y += l.gal.h;
        }
        for (k, (o, v, h)) in rows.iter().enumerate() {
            // (a section's heading: a thin line over it, but the first)
            if o.ctl == Ctl::Header && (k > 0 || l.gal.h > 0.0) { u.rect(win[0], y - 4.0, cw, 1.0, 0.0, c.hair); }
            if y + h >= win[1] && y <= win[1] + win[3] { opt_row(u, e, k, o, v, win[0], y, cw, z); }
            y += h + 10.0;
        }
    });
    }
    // (more than fits: a thin bar says where you are)
    if e.opt_room > 0.0 {
        let th = (win[3] * win[3] / content).max(24.0);
        let ty = win[1] + (win[3] - th) * scroll / e.opt_room;
        e.opt_track = [win[1], win[3], th];
        // (held, or the pointer on it: wider and brighter, to be taken and dragged)
        let held = matches!(e.drag, Some(crate::widedit::Drag::Bar { list: false, .. }));
        let on = held || e.hover == Some(Hit::OptBar);
        let bw = if on { 6.0 } else { 3.0 };
        ui.rect(panel_x + panel_w - 5.5 - bw / 2.0, ty, bw, th, bw / 2.0, alpha(c.text, if held { 0.6 } else if on { 0.45 } else { 0.25 }));
        zones.push(Zone { r: [panel_x + panel_w - 14.0, win[1], 14.0, win[3]], turn: None, hit: Hit::OptBar });
    }
}

/// the bar at the top: Desktop / Lock screen, the screen, Add widget, Presets, Grid, Distances, Reset, Done
struct Tool { parts: Vec<(String, &'static str, bool, Hit)>, short: bool, total: f32, bx: f32, by: f32, lead: f32, hint: &'static str, hw: f32 }

fn tool_lay(p: &mut Painter, s: f32, e: &mut Edit, name: &str, lw: f32) -> Tool {
    let tw = |p: &mut Painter, t: &str, px: f32, k: u8| p.width_k(t, px * s, k) / s;
    let snap = e.snap();
    let armed = e.reset_armed.is_some_and(|t| t.elapsed().as_secs() < 4);
    let has_presets = !e.presets().is_empty();
    if e.building() {
        // (the workbench's own: back and forth, ready-made pieces, done)
        let parts: Vec<(String, &str, bool, Hit)> = vec![("Undo".into(), "undo", false, Hit::Undo), ("Redo".into(), "redo", false, Hit::Redo), ("$".into(), "", false, Hit::Start),
            ("Import".into(), "file_open", false, Hit::Import), ("Export".into(), "ios_share", false, Hit::Give),
            (if e.own_saved() { "Saved" } else { "Save widget" }.into(), if e.own_saved() { "check" } else { "save" }, false, Hit::Save), ("Done".into(), "check", true, Hit::BuildDone)];
        let lead = 22.0 + 8.0 + tw(p, "Workbench", 13.0, 5) + 12.0;
        // (saved or not: as wide, so nothing moves. Too wide for a narrow screen: the icons alone)
        let wide = tw(p, "Saved", 12.5, 5).max(tw(p, "Save widget", 12.5, 5));
        let mut width = |short: bool| lead + parts.iter().map(|(l, _, _, h)| 8.0 + if l == "$" { 170.0 } else if short && *h != Hit::BuildDone { 42.0 } else { 48.0 + if *h == Hit::Save { wide } else { tw(p, l, 12.5, 5) } }).sum::<f32>() + 16.0 + 18.0;
        let short = width(false) > lw - 32.0;
        let total = width(short);
        let hint = if e.piece().is_none() && e.own_saved() { "Saved: it's under Add widget, in Your own" } else if e.piece().is_none() { "Click a piece to change it  ·  add one at the left  ·  double-click words to type" } else if lw < 1500.0 { "Drag to move  ·  pull an edge to size it" } else { "Drag to move (Ctrl: freely)  ·  pull an edge to size it (Shift: in its shape)  ·  Ctrl Z undoes  ·  Ctrl D copies  ·  Delete" };
        let hw = tw(p, hint, 11.5, 0);
        return Tool { parts, short, total, bx: ((lw - total) / 2.0).round(), by: 18.0, lead, hint, hw };
    }
    // (name, icon, lit, hit); "": the two-way switch, "#": the grid's size
    let mut parts: Vec<(String, &str, bool, Hit)> = vec![(String::new(), "", false, Hit::Tool)];
    if e.screens.len() > 1 { parts.push((name.to_string(), "monitor", false, Hit::Screen)); }
    parts.push(("Add widget".into(), "add", e.adding, Hit::Add));
    // (a widget of your own from a file)
    parts.push(("Import".into(), "file_open", false, Hit::Import));
    if has_presets { parts.push((if e.design.is_some() { "Parts" } else { "Presets" }.into(), "auto_awesome_mosaic", e.presets_open, Hit::Presets)); }
    parts.push(("Grid".into(), if snap { "grid_on" } else { "grid_off" }, snap, Hit::Grid));
    if snap { parts.push(("#".into(), "", false, Hit::GridSize)); }
    parts.push(("Distances".into(), "straighten", e.distances(), Hit::Distances));
    parts.push(("Undo".into(), "undo", false, Hit::Undo));
    parts.push(("Redo".into(), "redo", false, Hit::Redo));
    parts.push((if armed { "Sure?" } else { "Reset" }.into(), "restart_alt", armed, Hit::Reset));
    parts.push(("Done".into(), "check", true, Hit::Done));
    let lead = 22.0 + 8.0 + tw(p, "Editing", 13.0, 5) + 12.0;
    // (too wide for a narrow screen: the buttons keep only their icons; Undo and Redo are only that)
    let bare = |h: &Hit| matches!(h, Hit::Undo | Hit::Redo);
    let width = |p: &mut Painter, short: bool| -> f32 {
        let mut t = lead;
        for (label, icon, _, _h) in &parts {
            if matches!(_h, Hit::Add | Hit::Grid | Hit::Undo) { t += 9.0; }
            t += 8.0 + if label.is_empty() { 240.0 } else if label == "#" { 104.0 } else if bare(_h) || short && !icon.is_empty() && label != "Done" { 42.0 } else { 24.0 + if icon.is_empty() { 0.0 } else { 24.0 } + tw(p, label, 12.5, 5) };
        }
        t + 16.0
    };
    let short = width(p, false) > lw - 32.0;
    let total = width(p, short);
    // what to do, under it
    let none = e.on(name).is_empty();
    // (what to do next: nothing chosen, pick one; one chosen, how to move it)
    let hint = if e.adding && lw < 1500.0 { "Drag a card or one of its looks onto the screen  ·  type to find one" }
        else if e.adding { "Drag a card or one of its looks onto the screen  ·  click one for a free place  ·  pull a widget's edge to resize it  ·  type to find one" } else if none { "Nothing here yet: Add widget" }
        else if e.design.is_some() && e.selected.is_none() { "Click a part to change it  ·  drag one to move it  ·  Parts brings back what was taken away" }
        else if e.selected.is_some_and(|i| e.part(i).is_some()) { if e.selected.is_some_and(|i| e.fixed(i)) { "Drag to move" } else { "Drag to move  ·  pull an edge to resize" } } else if e.selected.is_none() { "Click a widget to change its look and settings  ·  drag one to move it" }
        else if e.selected.is_some_and(|i| e.shaping(i)) { "Pull a corner where you want it  ·  a side moves both of its corners  ·  Ctrl: freely  ·  the cube again when it's done" }
        else if lw < 1500.0 { "Drag to move  ·  pull an edge to resize  ·  the round handle turns it" }
        else { "Drag to move (Ctrl: freely)  ·  pull an edge to resize  ·  the round handle turns it" };
    let hw = tw(p, hint, 11.5, 0);
    Tool { parts, short, total, bx: ((lw - total) / 2.0).round(), by: 18.0, lead, hint, hw }
}
/// the toolbar's box with the line under it
fn tool_box(t: &Tool, lw: f32) -> [f32; 4] {
    let x0 = t.bx.min((lw - t.hw) / 2.0 - 13.0).floor();
    let x1 = (t.bx + t.total).max((lw + t.hw) / 2.0 + 14.0).ceil();
    [x0, t.by, x1 - x0, 52.0 + 30.0]
}

/// Add widget's style, top right: beside the toolbar, or under it where that's too wide
fn style_box(t: &Tool, lw: f32) -> [f32; 4] {
    let w = 190.0f32.min(lw * 0.14).max(140.0).round();
    let x = lw - 20.0 - w;
    if t.bx + t.total + 12.0 <= x { [x, t.by + 7.0, w, 38.0] } else { [x, t.by + 54.0, w, 25.0] }
}
#[cfg(test)]
pub fn style_clear(w: f32, h: f32) {
    let mut p = Painter::new();
    let mut e = Edit::new(vec![("A".into(), (w, h)), ("B".into(), (w, h))], "A".into(), false);
    e.adding = true;
    let t = tool_lay(&mut p, 1.0, &mut e, "A", w);
    let b = style_box(&t, w);
    let hits = |o: [f32; 4]| b[0] < o[0] + o[2] && o[0] < b[0] + b[2] && b[1] < o[1] + o[3] && o[1] < b[1] + b[3];
    assert!(!hits([t.bx, t.by, t.total, 52.0]), "{w}x{h}: {b:?} on the toolbar, {} to {}", t.bx, t.bx + t.total);
    assert!(!hits([(w - t.hw) / 2.0 - 13.0, t.by + 54.0, t.hw + 26.0, 28.0]), "{w}x{h}: {b:?} on the line, {} wide", t.hw);
    assert!(b[1] + b[3] <= 97.0 && b[0] + b[2] <= w, "{w}x{h}: {b:?} on the looks' pages");
}
/// the workbench's toolbar fits the screen, its icons alone where its words don't
#[cfg(test)]
pub fn bench_bar_fits(w: f32, h: f32) {
    let mut p = Painter::new();
    let mut e = Edit::new(vec![("A".into(), (w, h))], "A".into(), false);
    e.build_new();
    let t = tool_lay(&mut p, 1.0, &mut e, "A", w);
    assert!(t.bx >= 8.0 && t.total <= w - 16.0, "{w}: {} wide", t.total);
}
fn style_field(ui: &mut Ui, e: &Edit, b: [f32; 4], zones: &mut Vec<Zone>) {
    ui.panel(b[0], b[1], b[2], b[3], 12.0);
    let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Style);
    let name = wspec::STYLES.iter().find(|s| s.0 == e.style).map_or("", |s| s.1);
    ui.drop_field(zones, b[0], b[1], b[2], b[3], 12.0, name, open, e.hover == Some(Hit::Style), Hit::Style);
}

fn toolbar(ui: &mut Ui, e: &mut Edit, t: &Tool, lw: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let (bx, by, total, short) = (t.bx, t.by, t.total, t.short);
    ui.panel(bx, by, total, 52.0, 16.0);
    zones.push(Zone { r: [bx, by, total, 52.0], turn: None, hit: Hit::Tool });
    let mid_y = by + 26.0;
    ui.icon("dashboard_customize", bx + 8.0 + 11.0, mid_y, 22.0, c.accent, false);
    ui.text(if e.building() { "Workbench" } else { "Editing" }, bx + 8.0 + 30.0, mid_y, 13.0, c.text, 5);
    let mut x = bx + 8.0 + t.lead;
    for (label, icon, lit, hit) in &t.parts {
        // (a thin line between the groups: adding, the grid, starting over and done)
        if matches!(hit, Hit::Add | Hit::Grid | Hit::Save) || (*hit == Hit::Import && e.building()) || (*hit == Hit::Undo && !e.building()) { ui.rect(x + 0.5, mid_y - 12.0, 1.0, 24.0, 0.0, c.hair); x += 9.0; }
        if label.is_empty() {
            ui.segmented(zones, 1, x, by + 7.0, 240.0, 38.0, &["Desktop".to_string(), "Lock screen".to_string()], Some(e.lock as usize), |j| hov == Some(Hit::Mode(j == 1)), |j| Hit::Mode(j == 1));
            x += 248.0;
        } else if label == "$" {
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Start);
            ui.drop_field(zones, x, by + 7.0, 170.0, 38.0, 10.0, "Start from…", open, hov == Some(Hit::Start), Hit::Start);
            x += 178.0;
        } else if label == "#" {
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Grid);
            ui.drop_field(zones, x, by + 7.0, 104.0, 38.0, 10.0, &format!("{} px", e.grid() as i32), open, hov == Some(Hit::GridSize), Hit::GridSize);
            x += 112.0;
        } else if !e.building() && matches!(hit, Hit::Undo | Hit::Redo) {
            // (only their arrows; nothing to take back: faint, and not to be pressed)
            let can = !(if *hit == Hit::Undo { &e.undo } else { &e.redo }).is_empty();
            if can { ui.button(zones, x, by + 7.0, 38.0, "", icon, false, hov == Some(*hit), *hit); }
            else { ui.icon(icon, x + 21.0, by + 26.0, 18.0, alpha(c.text, 0.35), false); }
            x += 50.0;
        } else if e.building() && matches!(hit, Hit::Save | Hit::Give) {
            // (nothing on it yet: nothing to save or give away)
            let label = if short { "" } else { label.as_str() };
            let wide = if short { 42.0 } else { 48.0 + if *hit == Hit::Save { ui.w("Saved", 12.5, 5).max(ui.w("Save widget", 12.5, 5)) } else { ui.w(label, 12.5, 5) } };
            if e.pieces().is_empty() {
                let ink = alpha(c.text, 0.35);
                ui.icon(icon, x + 21.0, by + 26.0, 18.0, ink, false);
                if !label.is_empty() { ui.text(label, x + 36.0, by + 26.0, 12.5, ink, 5); }
            } else if *hit == Hit::Save && !short {
                // (saved or not: one width, what's on it in its middle)
                let k = ui.hov(*hit, hov == Some(*hit));
                ui.rect(x, by + 7.0, wide, 38.0, 10.0, lerp(c.high, c.control, k));
                let at = x + (wide - 24.0 - ui.w(label, 12.5, 5)) / 2.0;
                ui.icon(icon, at + 9.0, by + 26.0, 18.0, c.text, false);
                ui.text(label, at + 24.0, by + 26.0, 12.5, c.text, 5);
                zones.push(Zone { r: [x, by + 7.0, wide, 38.0], turn: None, hit: *hit });
            } else { ui.button(zones, x, by + 7.0, 38.0, label, icon, *lit, hov == Some(*hit), *hit); }
            x += wide + 8.0;
        } else {
            x += ui.button(zones, x, by + 7.0, 38.0, if short && label != "Done" { "" } else { label }, icon, *lit, hov == Some(*hit), *hit) + 8.0;
        }
    }
    // (the line on a pill of the frame's colour: bare, it ran into a widget's words under it, the
    // greeting's; and white text vanished on a light look)
    let (hx, hy) = (((lw - t.hw) / 2.0 - 12.0).floor(), by + 52.0 + 4.0);
    ui.rect(hx, hy, (t.hw + 24.0).ceil(), 24.0, 12.0, c.hair);
    ui.rect(hx + 1.0, hy + 1.0, (t.hw + 24.0).ceil() - 2.0, 22.0, 11.0, c.frame);
    ui.text(t.hint, (lw - t.hw) / 2.0, by + 52.0 + 16.0, 11.5, c.text, 0);
}

/// a preset card's width: narrower where the row of them is wider than the screen
fn preset_w(n: usize, lw: f32) -> f32 { ((lw - 32.0 - 24.0 + 8.0) / n.max(1) as f32 - 8.0).clamp(60.0, 150.0) }
/// presets: ready-made arrangements, in place of this screen's widgets
fn preset_box(e: &Edit, lw: f32, lh: f32) -> Option<[f32; 4]> {
    let n = e.presets().len();
    if n == 0 { return None; }
    let sw = n as f32 * (preset_w(n, lw) + 8.0) - 8.0 + 24.0;
    Some([((lw - sw) / 2.0).round(), lh - 28.0 - 132.0, sw, 132.0])
}
fn preset_strip(ui: &mut Ui, e: &mut Edit, bx: [f32; 4], zones: &mut Vec<Zone>) {
    let c = ui.c;
    let list = e.presets();
    let [sx, sy, sw, _] = bx;
    let cw = (sw - 24.0 + 8.0) / list.len().max(1) as f32 - 8.0;
    ui.panel(sx, sy, sw, 132.0, 18.0);
    zones.push(Zone { r: [sx, sy, sw, 132.0], turn: None, hit: Hit::Strip });
    for (j, pi) in list.iter().enumerate() {
        // (a design: its parts, there or taken away)
        let part = e.design.and_then(|_| e.parts().get(*pi).copied());
        let (pname, icon, items) = part.map_or_else(|| { let x = wspec::PRESETS[*pi]; (x.1, x.2, x.3.len()) }, |g| (g.0.name, g.0.icon, 0));
        let gone = part.is_some_and(|g| !g.1);
        let (cx, cy) = (sx + 12.0 + j as f32 * (cw + 8.0), sy + 12.0);
        let hk = ui.hov(Hit::Preset(*pi), e.hover == Some(Hit::Preset(*pi)));
        ui.rect(cx, cy, cw, 108.0, 12.0, lerp(c.high, c.control, hk));
        ui.rect(cx + cw / 2.0 - 22.0, cy + 10.0, 44.0, 44.0, 22.0, if gone { c.control } else { c.cont });
        ui.icon(icon, cx + cw / 2.0, cy + 32.0, 22.0, if gone { c.sub } else { c.on_cont }, false);
        let t = ui.fit(crate::i18n::tr(pname), 12.0, 5, cw - 8.0);
        ui.text_c(&t, cx + cw / 2.0, cy + 70.0, 12.0, if gone { c.sub } else { c.text }, 5);
        let t = ui.fit(crate::i18n::tr(&match part { Some(g) => if g.1 { "Shown".to_string() } else { "Hidden".into() }, None => format!("{items} widgets") }), 11.0, 0, cw - 8.0);
        ui.text_c(&t, cx + cw / 2.0, cy + 88.0, 11.0, c.sub, 0);
        zones.push(Zone { r: [cx, cy, cw, 108.0], turn: None, hit: Hit::Preset(*pi) });
    }
}

/// an open list (a look, a setting's choices, the fonts, the grid's size): under what it hangs
/// from, or over it where there's no room; long ones scroll and narrow as you type
struct List { bx: [f32; 4], up: bool, items: Vec<(String, String)>, cur: String, filter: String, head: f32, rows: f32, tag: usize,
    /// a Font setting's: each name in its own font, rows `rh` high
    fonts: bool, rh: f32 }

fn list_lay(p: &mut Painter, s: f32, e: &mut Edit, name: &str, lw: f32, lh: f32) -> Option<List> {
    if e.drop.as_ref().is_none_or(|d| d.screen != name) { return None; }
    let items = e.drop_items();
    let d = e.drop.as_ref()?;
    let (at, filter, what) = (d.at, d.filter.clone(), d.what.clone());
    let (cur, tag) = match &what {
        DropWhat::Look(i) => (e.items.get(*i).map(|it| wspec::face_id(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or("")).to_string()).unwrap_or_default(), 1000 + *i),
        DropWhat::Grid => (format!("{}", e.grid() as i32), 1),
        DropWhat::Style => (e.style.to_string(), 2),
        DropWhat::Start => (String::from("?"), 3),
        DropWhat::Menu(i) => (String::from("?"), 5000 + *i),
        DropWhat::Opt(k) => (e.selected.and_then(|i| e.options(i).get(*k).map(|o| val_str(&e.value(i, o)))).unwrap_or_default(), 2000 + *k),
    };
    let searching = items.len() > 12 || !filter.is_empty();
    let head = if searching { 34.0 } else { 0.0 };
    let (fonts, rh) = (e.drop_fonts(), e.drop_rh());
    // (as many rows as it has, up to its most, and no more than fit under its box or over it)
    let room = (lh - 8.0 - (at[1] + at[3] + 4.0)).max(at[1] - 4.0 - 8.0) - 12.0 - head;
    let rows = items.len().clamp(1, e.drop_most()).min(((room / rh).floor() as usize).max(3)) as f32;
    let hgt = 12.0 + head + rows * rh;
    let widest = if fonts { 440.0 } else if items.len() > 40 { 240.0 } else { items.iter().map(|(_, n)| p.width_k(n, 12.5 * s, 0) / s).fold(0.0, f32::max) + if matches!(what, DropWhat::Menu(_)) { 88.0 } else { 60.0 } };
    let w = at[2].max(widest).clamp(140.0, if fonts { 440.0 } else { 380.0 }).min(lw - 16.0);
    let x = at[0].clamp(8.0, (lw - w - 8.0).max(8.0));
    let mut y = at[1] + at[3] + 4.0;
    let up = y + hgt > lh - 8.0;
    if up { y = (at[1] - 4.0 - hgt).max(8.0); }
    Some(List { bx: [x.round(), y.round(), w, hgt], up, items, cur, filter, head, rows, tag, fonts, rh })
}

fn drop_list(ui: &mut Ui, e: &mut Edit, l: &List, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let [x, y, w, hgt] = l.bx;
    let (items, filter, head) = (&l.items, &l.filter, l.head);
    ui.panel(x, y, w, hgt, 14.0);
    zones.push(Zone { r: [x, y, w, hgt], turn: None, hit: Hit::DropList });
    if head > 0.0 {
        ui.icon("search", x + 20.0, y + 6.0 + 17.0, 16.0, c.sub, false);
        if filter.is_empty() { ui.text("Type to search", x + 34.0, y + 6.0 + 17.0, 12.0, alpha(c.sub, 0.8), 0); } else {
            let s = ui.s;
            let at = crate::typed::laid_at(ui.ox * s, ui.oy * s, || ui.p.typed_in(&mut ui.pm, crate::draw::mid("typed-widget", 1), filter, (x + 34.0 - ui.ox) * s, (y + 23.0 - ui.oy) * s, 12.0 * s, (w - 48.0) * s, c.text, 0, true)) / s + ui.ox;
            ui.rect(at + 0.5, y + 15.0, 1.5, 16.0, 0.0, c.accent);
        }
    }
    let rh = l.rh;
    let win = [x + 6.0, y + 6.0 + head, w - 12.0, l.rows * rh];
    e.drop_room = (items.len() as f32 * rh - win[3]).max(0.0);
    let room = e.drop_room;
    let scroll = match &mut e.drop { Some(d) => { d.scroll = d.scroll.clamp(0.0, room); d.scroll } None => 0.0 };
    if items.is_empty() { ui.text("Nothing by that name", win[0] + 10.0, win[1] + 17.0, 12.0, c.sub, 0); return; }
    let hov = e.hover;
    let icons = e.drop_icons();
    let cur = &l.cur;
    ui.sub(win, zones, |u, z| {
        for (j, (v, n)) in items.iter().enumerate() {
            let ry = win[1] - scroll + j as f32 * rh;
            if ry + rh < win[1] || ry > win[1] + win[3] { continue; }
            // (the one chosen in the accent's soft colour, ticked; the pointer's row lit on its way)
            let on = v == cur;
            let hk = u.hov(Hit::DropItem(j), hov == Some(Hit::DropItem(j)) && !on);
            if on { u.rect(win[0], ry + 1.0, win[2], rh - 2.0, 9.0, c.cont); } else if hk > 0.01 { u.rect(win[0], ry + 1.0, win[2], rh - 2.0, 9.0, alpha(c.high, hk)); }
            let ink = if on { c.on_cont } else if l.tag >= 5000 && v == crate::widedit::M_GONE { c.danger } else { c.text };
            // (a font: its name in that font, once it's made; till then, or when the font can't
            // write it, in the shell's)
            let own = (l.fonts && !v.is_empty()).then(|| crate::draw::name_pic(v, 16.0 * u.s)).flatten().flatten();
            match own {
                Some(pic) => crate::draw::put_name(&mut u.pm, &pic, (win[0] + 12.0 - u.ox) * u.s, (ry + rh / 2.0 - u.oy) * u.s, ink, (win[2] - 44.0) * u.s),
                None => {
                    let px = if l.fonts { 14.0 } else { 12.5 };
                    let inset = if icons && !v.is_empty() { u.icon(if v == "play" { "play_arrow" } else { v }, win[0] + 21.0, ry + rh / 2.0, 19.0, ink, false); 28.0 } else { 0.0 };
                    let t = u.fit(n, px, if on { 5 } else { 0 }, win[2] - 44.0 - inset);
                    u.text(&t, win[0] + 12.0 + inset, ry + rh / 2.0, px, ink, if on { 5 } else { 0 });
                }
            }
            if on { u.icon("check", win[0] + win[2] - 16.0, ry + rh / 2.0, 16.0, c.on_cont, false); }
            z.push(Zone { r: [win[0], ry, win[2], rh], turn: None, hit: Hit::DropItem(j) });
        }
    });
    if room > 0.0 {
        let th = (win[3] * win[3] / (items.len() as f32 * rh)).max(20.0);
        e.drop_track = [win[1], win[3], th];
        let held = matches!(e.drag, Some(crate::widedit::Drag::Bar { list: true, .. }));
        let on = held || e.hover == Some(Hit::DropBar);
        let bw = if on { 6.0 } else { 3.0 };
        ui.rect(x + w - 3.5 - bw / 2.0, win[1] + (win[3] - th) * scroll / room, bw, th, bw / 2.0, alpha(c.text, if held { 0.6 } else if on { 0.45 } else { 0.25 }));
        zones.push(Zone { r: [x + w - 14.0, win[1], 14.0, win[3]], turn: None, hit: Hit::DropBar });
    }
}

/// a colour setting's picker card (cpick's, as Settings has it), drawn on its own sheet
fn pick_card(ui: &mut Ui, e: &mut Edit, c: &crate::cpick::CPick, typing: Option<String>, bounds: (f32, f32, f32, f32), zones: &mut Vec<Zone>) {
    let (ox, oy) = (ui.ox, ui.oy);
    // (drawn where the sheet is: everything moved by its corner, its parts moved back)
    let mut here = c.clone();
    here.at = (c.at.0 - ox, c.at.1 - oy, c.at.2, c.at.3);
    here.typing = typing;
    let b = (bounds.0 - ox, bounds.1 - oy, bounds.2 - ox, bounds.3 - oy);
    let (cx, cy, cw, ch) = c.card(bounds);
    // (a soft shadow under it: it lies over the panel and the widgets)
    for (k, a) in [(6.0, 0.05), (3.0, 0.08), (1.0, 0.1)] { Painter::pill(&mut ui.pm, (cx - ox - k) * ui.s, (cy - oy - k + 3.0) * ui.s, (cw + 2.0 * k) * ui.s, (ch + 2.0 * k) * ui.s, (16.0 + k) * ui.s, crate::draw::c(0, 0, 0, (a * 255.0) as u8)); }
    let parts = crate::typed::laid_at(ox * ui.s, oy * ui.s, || crate::cpick::card(ui.p, &mut ui.pm, &here, b, ui.s));
    e.cp_presets = (0..12).map(|n| crate::cpick::preset(ui.p, n)).collect();
    zones.push(Zone { r: [cx, cy, cw, ch], turn: None, hit: Hit::Cp(0) });
    for (x, y, w, h, part) in parts { zones.push(Zone { r: [x + ox, y + oy, w, h], turn: None, hit: Hit::Cp(part) }); }
}

// ── the editor's picture, kept between frames ──
//
// A screen's editor is one surface the size of the screen. Drawn whole for every frame it was 4 to
// 14 ms, more than a frame of a fast screen: nothing on it could move smoothly. So its picture is
// kept in parts: the scene (the dimmed screen, the grid, the widgets with their frames, the lines
// a moving one catches on), drawn again only where something on it changed, and each panel (the
// toolbar, the chosen widget's bar and settings, the strips, an open list) on a picture of its
// own, drawn again only when what's on it changes. A frame lays the scene's part and the panels
// over it into the screen's buffer, only where something changed: a panel popping in costs its own
// few hundred pixels across, whatever the screen's size.

/// room round a panel's box on its picture (its shadow)
const ROOM: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part { Opts, Bar, Tool, Presets, List, Pick, Style, Scrim, Bench, Pieces }
/// bottom to top
const ORDER: [Part; 10] = [Part::Scrim, Part::Bench, Part::Pieces, Part::Opts, Part::Bar, Part::Tool, Part::Style, Part::Presets, Part::List, Part::Pick];

/// how a panel is laid now: moved by so much (gliding to where it goes), its size, how solid
/// how dark the screen behind the widgets is made while they're arranged
pub const VEIL: f32 = 70.0 / 255.0;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Laid { dx: f32, dy: f32, sc: f32, a: f32 }

/// a panel on its own picture: its box, which one it is (another widget's bar is another panel),
/// where it grows from (shares of its box), what's on it to press
struct Sheet { uid: usize, tag: usize, key: u64, back: Back, px: Pixmap, org: (f32, f32), bx: [f32; 4], grow: (f32, f32), zones: Vec<Zone>, want: bool, inner: bool, fresh: bool, plain: bool, laid: Laid, rect: [i32; 4],
    /// drawn again where it was: the part of its picture that isn't as before (px; None: all of it)
    diff: Option<Vec<[i32; 4]>> }

pub struct Stage {
    /// the wall while widgets are added (widwall.rs)
    wall: Option<Box<wall::Wall>>,
    scene: Option<Pixmap>,
    size: (u32, u32),
    s: f32,
    /// what the scene was drawn from, part by part (a key and its box): what differs is drawn again
    parts: Vec<(u64, [f32; 4])>,
    /// the editor's count of drags let go, as last drawn for (Edit::settled)
    settled: u64,
    /// each widget's picture counted: it changed when its number does
    gens: std::collections::HashMap<String, u64>,
    scene_zones: Vec<Zone>,
    sheets: [Option<Sheet>; 10],
    /// each panel's own box with its shadow, kept while the panel's away: the settings go while a
    /// widget is carried and come back when it's let go, and the box was drawn anew each time (5 ms)
    backs: [Back; 10],
    /// panels on their way out
    leaving: Vec<Sheet>,
    /// the workbench's widget in parts, and what lies over it (widbench.rs)
    layers: Option<crate::wcustom::Layers>,
    marks: Vec<bench::Mark>,
    /// when something on the bench last changed
    moved_at: Option<std::time::Instant>,
    motion: Motion,
    pal: Option<Pal>,
    uid: usize,
    /// how solid the whole editor is (it fades in, and out when it's closed)
    veil: f32,
    pub zones: Vec<Zone>,
    /// something's still on its way: another frame wanted
    pub moving: bool,
    /// how many panels were drawn anew this time (the test session's log)
    pub drew: u32,
}

fn pal_of(p: &Painter) -> Pal {
    let c = &p.colors;
    Pal { accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), frame: { let f = c.frame; crate::draw::c(f.0, f.1, f.2, 255) },
        high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0), danger: c.m("error", (255, 180, 171), 1.0),
        hair: alpha(c.text, 0.12), cont: c.m("primary_container", (60, 60, 60), 1.0), on_cont: c.m("on_primary_container", (230, 230, 230), 1.0) }
}

/// the scene on `ui` (the whole of it, or a part: what falls outside the picture isn't drawn)
fn scene(ui: &mut Ui, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    let s = ui.s;
    // (the desktop's own widgets arranged: the dimming is under them (the editor's veil surface);
    // the lock screen's drawn here: on a dimmed scene)
    if e.hosted() { ui.pm.fill(tiny_skia::Color::TRANSPARENT); } else { ui.pm.fill(crate::draw::c(0, 0, 0, (VEIL * 255.0) as u8)); }
    // (the workbench over it all: nothing of the desktop to arrange now)
    if e.building() { return; }
    // (the grid: its lines are exactly where widgets snap)
    if e.snap() {
        let g = e.grid();
        let mut x = g; while x < lw { ui.rect(x, 0.0, 1.0 / s, lh, 0.0, crate::draw::c(255, 255, 255, 14)); x += g; }
        let mut y = g; while y < lh { ui.rect(0.0, y, lw, 1.0 / s, 0.0, crate::draw::c(255, 255, 255, 14)); y += g; }
    }
    widgets(ui, e, name, ctx, zones);
    password(ui, e, name, lw, lh, zones);
    guides(ui, e, name, lw, lh);
}

/// what the scene is made of now: a key for each thing on it and the box it's drawn in
fn scene_parts(e: &Edit, name: &str, lw: f32, lh: f32, gens: &mut std::collections::HashMap<String, u64>) -> Vec<(u64, [f32; 4])> {
    use std::hash::{Hash, Hasher};
    let key = |f: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| { let mut h = std::collections::hash_map::DefaultHasher::new(); f(&mut h); h.finish() };
    let bits = |h: &mut std::collections::hash_map::DefaultHasher, v: &[f32]| { for x in v { x.to_bits().hash(h); } };
    let mut out = Vec::new();
    if e.building() { return vec![(key(&|h| { 77u8.hash(h); bits(h, &[lw, lh]); }), [0.0, 0.0, lw, lh])]; }
    out.push((key(&|h| { e.snap().hash(h); bits(h, &[e.grid(), lw, lh]); }), [0.0, 0.0, lw, lh]));
    let hover_i = match e.hover { Some(Hit::Item(i)) | Some(Hit::Edge(i, _)) | Some(Hit::Twist(i)) => Some(i), _ => None };
    let held = match e.drag { Some(Drag::Move { i, .. }) | Some(Drag::Resize { i, .. }) | Some(Drag::Twist { i, .. }) | Some(Drag::Shape { i, .. }) => Some(i), _ => None };
    let twisting = matches!(e.drag, Some(Drag::Twist { .. }));
    for (i, g) in e.on(name) {
        let id = e.items[i]["id"].as_str().unwrap_or("").to_string();
        // (its picture is to be drawn again: counted, so its part is)
        let n = gens.entry(id.clone()).or_insert(0);
        if !e.hosted() && e.cache.get(i).and_then(|c| c.as_ref()).is_none() { *n += 1; }
        let n = *n;
        let sel = e.selected == Some(i);
        let named = e.quiet && empty_when_quiet(&e.items[i]);
        let k = key(&|h| { i.hash(h); id.hash(h); n.hash(h); bits(h, &[g.x, g.y, g.bw, g.bh, g.w, g.h, g.a]); bits(h, &g.pose.corners); bits(h, &[g.pose.tilt.0, g.pose.tilt.1]); (sel && e.shaping(i)).hash(h); (sel, hover_i == Some(i), held == Some(i), sel && twisting, e.hover == Some(Hit::Twist(i)), named).hash(h); });
        let o = g.own();
        // (upright: all that's drawn of it here is its outline and what's on it, so its parts are
        // its four sides, not its whole box. A hover or a step of a drag drew the box again, with
        // everything under it: a wide widget's was most of the screen, 5 to 13 ms each time)
        if g.turn().is_none() {
            const M: f32 = 10.0;
            let mut side = |n: u8, r: [f32; 4]| if r[2] > 0.0 && r[3] > 0.0 { out.push((key(&|h| { k.hash(h); n.hash(h); }), r)); };
            side(0, [o[0] - M, o[1] - M, o[2] + 2.0 * M, 2.0 * M]);
            side(1, [o[0] - M, o[1] + o[3] - M, o[2] + 2.0 * M, 2.0 * M]);
            side(2, [o[0] - M, o[1] + M, 2.0 * M, o[3] - 2.0 * M]);
            side(3, [o[0] + o[2] - M, o[1] + M, 2.0 * M, o[3] - 2.0 * M]);
            let (cx, cy) = g.mid();
            // (the round handle that turns it, off its top-right corner; its angle or its name in its middle)
            if sel { side(4, [o[0] + o[2] - 2.0, o[1] - 34.0, 36.0, 36.0]); }
            if sel && twisting { side(5, [cx - 70.0, cy - 18.0, 140.0, 36.0]); }
            if named { side(6, [o[0] + M, cy - 14.0, o[2] - 2.0 * M, 28.0]); }
            continue;
        }
        let (x0, y0) = (g.x.min(o[0]), g.y.min(o[1]));
        let (x1, y1) = ((g.x + g.bw).max(o[0] + o[2]), (g.y + g.bh).max(o[1] + o[3]));
        // (room for its shadow or glow round it too)
        out.push((k, [x0 - 64.0, y0 - 64.0, x1 - x0 + 128.0, y1 - y0 + 128.0]));
    }
    if let Some((fx, fy)) = e.pw_on(name) {
        let on = matches!(e.drag, Some(Drag::Password(..))) || e.hover == Some(Hit::Password);
        out.push((key(&|h| { bits(h, &[fx, fy]); on.hash(h); }), [fx * lw - PW.0 / 2.0 - 4.0, fy * lh - PW.1 / 2.0 - 4.0, PW.0 + 8.0, PW.1 + 8.0]));
    }
    let gap_box = |hz: bool, from: f32, to: f32, cross: f32| -> [f32; 4] {
        let (a, b) = (from.min(to), from.max(to));
        // (a short one's label is wider than it: its ends stayed behind as the widget went on)
        if hz { let half = ((b - a) / 2.0 + 4.0).max(44.0); [(a + b) / 2.0 - half, cross - 14.0, half * 2.0, 28.0] } else { [cross - 50.0, a - 4.0, 100.0, b - a + 8.0] }
    };
    if e.guide_screen == name {
        for g in &e.guides { let r = [g[0] - 1.0, g[1] - 1.0, g[2].max(1.0) + 2.0, g[3].max(1.0) + 2.0]; out.push((key(&|h| bits(h, &r)), r)); }
        for m in &e.measures { let r = gap_box(m.h, m.from, m.to, m.cross); out.push((key(&|h| { 7u8.hash(h); bits(h, &r); }), r)); }
    }
    if e.distances() {
        let r = match e.drag {
            Some(Drag::Move { i, .. }) if e.screen_of(i) == name => { let g = geo(&e.items[i], lw, lh); Some([g.x, g.y, g.bw, g.bh]) }
            _ => None,
        };
        if let Some(r) = r {
            for b in [gap_box(true, 0.0, lw, r[1] + r[3] / 2.0), gap_box(false, 0.0, lh, r[0] + r[2] / 2.0)] { out.push((key(&|h| { 9u8.hash(h); bits(h, &r); }), b)); }
        }
    }
    out
}

/// boxes that overlap made one, till none do (a few boxes drawn again, not the screen)
pub fn merge(mut v: Vec<[i32; 4]>) -> Vec<[i32; 4]> {
    v.retain(|r| r[2] > 0 && r[3] > 0);
    loop {
        let mut hit = None;
        'find: for a in 0..v.len() { for b in a + 1..v.len() {
            let (p, q) = (v[a], v[b]);
            if !(p[0] <= q[0] + q[2] && q[0] <= p[0] + p[2] && p[1] <= q[1] + q[3] && q[1] <= p[1] + p[3]) { continue; }
            // (two that only touch at a corner stay two: one box round both would be mostly neither)
            let (x0, y0) = (p[0].min(q[0]), p[1].min(q[1]));
            let both = ((p[0] + p[2]).max(q[0] + q[2]) - x0) as i64 * ((p[1] + p[3]).max(q[1] + q[3]) - y0) as i64;
            if both * 2 <= (p[2] as i64 * p[3] as i64 + q[2] as i64 * q[3] as i64) * 3 { hit = Some((a, b)); break 'find; }
        } }
        let Some((a, b)) = hit else { break };
        let q = v.remove(b);
        let p = v[a];
        let (x0, y0) = (p[0].min(q[0]), p[1].min(q[1]));
        v[a] = [x0, y0, (p[0] + p[2]).max(q[0] + q[2]) - x0, (p[1] + p[3]).max(q[1] + q[3]) - y0];
    }
    v
}

/// a pixel (premultiplied) `k` of 256 as solid: its four bytes two by two in one multiply each
#[inline(always)]
fn fade(p: u32, k: u32) -> u32 { (((p & 0x00ff_00ff) * k >> 8) & 0x00ff_00ff) | ((((p >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00) }
/// one pixel over another (both premultiplied, alpha the top byte)
#[inline(always)]
fn over(s: u32, d: u32) -> u32 { let a = s >> 24; s.wrapping_add(fade(d, 256 - a - (a >> 7))) }

/// a picture laid over rows of `out` (`w` px wide, its first row the screen's `row0`), inside `clip`:
/// its top-left at (x0, y0) when whole, `sc` its size about (gx, gy), `a` solid
#[allow(clippy::too_many_arguments)]
fn lay(out: &mut [u8], w: i32, row0: i32, clip: [i32; 4], src: &Pixmap, x0: f32, y0: f32, gx: f32, gy: f32, sc: f32, a: f32) {
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let k = (a.clamp(0.0, 1.0) * 256.0) as u32;
    if k == 0 || sc <= 0.0 { return; }
    let whole = sc == 1.0;
    let (dx0, dy0) = if whole { (x0.round(), y0.round()) } else { (gx + (x0 - gx) * sc, gy + (y0 - gy) * sc) };
    let (ax, ay) = ((dx0.floor() as i32).max(clip[0]), (dy0.floor() as i32).max(clip[1]));
    let (bx, by) = (((dx0 + sw as f32 * sc).ceil() as i32).min(clip[0] + clip[2]), ((dy0 + sh as f32 * sc).ceil() as i32).min(clip[1] + clip[3]));
    if ax >= bx || ay >= by { return; }
    // (each pixel from the one it shows: the columns worked out once)
    let cols: Vec<u32> = if whole { Vec::new() } else { (ax..bx).map(|x| { let u = ((x as f32 + 0.5 - dx0) / sc).floor() as i32; if u < 0 || u >= sw { u32::MAX } else { u as u32 * 4 } }).collect() };
    let sd = src.data();
    let px = |b: &[u8]| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
    for y in ay..by {
        let v = if whole { y - dy0 as i32 } else { ((y as f32 + 0.5 - dy0) / sc).floor() as i32 };
        if v < 0 || v >= sh { continue; }
        let srow = &sd[(v * sw * 4) as usize..((v + 1) * sw * 4) as usize];
        let o = (((y - row0) * w + ax) * 4) as usize;
        let drow = &mut out[o..o + ((bx - ax) * 4) as usize];
        if whole {
            let u0 = ((ax - dx0 as i32) * 4) as usize;
            for (d, sp) in drow.chunks_exact_mut(4).zip(srow[u0..].chunks_exact(4)) {
                let mut p = px(sp);
                if p == 0 { continue; }
                if k < 256 { p = fade(p, k); }
                let v = if p >> 24 == 255 { p } else { over(p, px(d)) };
                d.copy_from_slice(&v.to_ne_bytes());
            }
        } else {
            for (d, &u) in drow.chunks_exact_mut(4).zip(&cols) {
                if u == u32::MAX { continue; }
                let mut p = px(&srow[u as usize..u as usize + 4]);
                if p == 0 { continue; }
                if k < 256 { p = fade(p, k); }
                let v = if p >> 24 == 255 { p } else { over(p, px(d)) };
                d.copy_from_slice(&v.to_ne_bytes());
            }
        }
    }
}

/// the panel something to press is on
/// the box of what differs between two pictures of one size (px; no width: nothing does)
fn changed(a: &Pixmap, b: &Pixmap) -> [i32; 4] {
    let (w, h) = (a.width() as usize, a.height() as usize);
    if (w, h) != (b.width() as usize, b.height() as usize) || w == 0 { return [0, 0, w as i32, h as i32]; }
    let (a, b) = (a.data(), b.data());
    let row = |y: usize| (&a[y * w * 4..(y + 1) * w * 4], &b[y * w * 4..(y + 1) * w * 4]);
    let Some(top) = (0..h).find(|y| { let (p, q) = row(*y); p != q }) else { return [0, 0, 0, 0] };
    let bottom = (top..h).rev().find(|y| { let (p, q) = row(*y); p != q }).unwrap_or(top);
    let (mut left, mut right) = (w, 0);
    for y in top..=bottom {
        let (p, q) = row(y);
        if p == q { continue; }
        let l = p.chunks_exact(4).zip(q.chunks_exact(4)).position(|(x, y)| x != y).unwrap_or(0);
        let r = w - 1 - p.chunks_exact(4).rev().zip(q.chunks_exact(4).rev()).position(|(x, y)| x != y).unwrap_or(0);
        left = left.min(l); right = right.max(r);
    }
    [left as i32, top as i32, (right + 1 - left) as i32, (bottom + 1 - top) as i32]
}

fn part_of(h: &Hit) -> Option<Part> {
    Some(match h {
        Hit::Bar | Hit::Look(_) | Hit::Picture(_) | Hit::Turn(_) | Hit::Shape(_) | Hit::Tune | Hit::Remove(_) | Hit::Twin(_) | Hit::Export(_) | Hit::Dup | Hit::DelPiece => Part::Bar,
        Hit::Undo | Hit::Redo | Hit::Start | Hit::BuildDone | Hit::Save | Hit::Import | Hit::Give => Part::Tool,
        Hit::Go(_) => Part::Opts,
        Hit::Panel | Hit::Face(_) | Hit::Group(_) | Hit::Toggle(_) | Hit::Slide(_) | Hit::Less(_) | Hit::More(_) | Hit::Drop(_) | Hit::Choice(..) | Hit::Colour(..) | Hit::Field(_) | Hit::FileChoose(_) | Hit::FileClear(_) | Hit::Recent(..) | Hit::AppUp(..) | Hit::AppDel(..) => Part::Opts,
        Hit::DropItem(_) | Hit::DropList | Hit::DropBar => Part::List,
        Hit::CpOpen(_) => Part::Opts,
        Hit::Cp(_) => Part::Pick,
        Hit::OptBar => Part::Opts,
        Hit::Tool | Hit::Mode(_) | Hit::Screen | Hit::Add | Hit::Presets | Hit::Grid | Hit::GridSize | Hit::Distances | Hit::Reset | Hit::Done => Part::Tool,
        Hit::Strip | Hit::Preset(_) => Part::Presets,
        Hit::Style => Part::Style,
        _ => return None,
    })
}
/// a key for what a panel shows: it's drawn again when this differs
fn keyed(v: &dyn std::fmt::Debug) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{v:?}").hash(&mut h);
    h.finish() | 1
}

impl Sheet {
    /// where its picture lands on the screen (px), as it's laid now
    fn land(&self, s: f32) -> [i32; 4] {
        let l = self.laid;
        if l.a <= 0.003 { return [0, 0, 0, 0]; }
        let (x0, y0, gx, gy) = self.place(s);
        let (dx0, dy0) = (gx + (x0 - gx) * l.sc, gy + (y0 - gy) * l.sc);
        let (ax, ay) = (dx0.floor() as i32, dy0.floor() as i32);
        [ax, ay, (dx0 + self.px.width() as f32 * l.sc).ceil() as i32 - ax, (dy0 + self.px.height() as f32 * l.sc).ceil() as i32 - ay]
    }
    /// its picture's top-left and the point it grows from (px)
    fn place(&self, s: f32) -> (f32, f32, f32, f32) {
        let l = self.laid;
        let (dx, dy) = ((l.dx * s).round(), (l.dy * s).round());
        (self.org.0 * s + dx, self.org.1 * s + dy, (self.bx[0] + self.bx[2] * self.grow.0) * s + dx, (self.bx[1] + self.bx[3] * self.grow.1) * s + dy)
    }
}

impl Default for Stage { fn default() -> Stage { Stage::new() } }

impl Stage {
    pub fn new() -> Stage {
        Stage { wall: None, layers: None, marks: Vec::new(), moved_at: None, scene: None, size: (0, 0), s: 1.0, parts: Vec::new(), settled: 0, gens: Default::default(), scene_zones: Vec::new(), sheets: Default::default(), backs: Default::default(), leaving: Vec::new(), motion: Motion::default(), pal: None, uid: 0, veil: 0.0, zones: Vec::new(), moving: false, drew: 0 }
    }

    /// closed and faded away: nothing of it shows any more
    pub fn gone(&self) -> bool { self.veil <= 0.003 }
    /// how solid the editor is now (0..1: fading in or out)
    pub fn veil(&self) -> f32 { self.veil }

    /// a panel put, or, with no box, sent away. Drawn anew when what it shows (`key`) changed or
    /// something on it is still moving
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, part: Part, tag: usize, key: u64, bx: Option<[f32; 4]>, grow: (f32, f32), p: &mut Painter, s: f32, salt: usize, draw: impl FnOnce(&mut Ui, &mut Vec<Zone>)) {
        let at = part as usize;
        // (gone, or another one's now: the one there fades out where it is)
        if self.sheets[at].as_ref().is_some_and(|sh| bx.is_none() || sh.tag != tag) {
            if let Some(mut sh) = self.sheets[at].take() { sh.want = false; sh.zones.clear(); if let Some(b) = sh.back.take() { self.backs[at] = Some(b); } if sh.plain { self.forget(&sh); } else { self.leaving.push(sh); } }
        }
        let Some(bx) = bx else { return };
        if self.sheets[at].as_ref().is_some_and(|sh| sh.key == key && !sh.inner) { return; }
        let org = ((bx[0] - ROOM).floor(), (bx[1] - ROOM).floor());
        let (pw, ph) = ((((bx[0] + bx[2] + ROOM - org.0) * s).ceil() as u32).max(1), (((bx[1] + bx[3] + ROOM - org.1) * s).ceil() as u32).max(1));
        let Some(mut px) = Pixmap::new(pw, ph) else { return };
        let mut zones = Vec::new();
        let Some(pal) = self.pal else { return };
        let mut back: Back = self.sheets[at].as_mut().and_then(|sh| sh.back.take()).or_else(|| self.backs[at].take());
        self.motion.moving = false;
        {
            let mut ui = Ui { p, pm: px.as_mut(), s, ox: org.0, oy: org.1, c: pal, m: &mut self.motion, salt, back: Some(&mut back) };
            draw(&mut ui, &mut zones);
        }
        let inner = self.motion.moving;
        self.drew += 1;
        match &mut self.sheets[at] {
            Some(sh) => {
                // (the pointer onto another row: two rows of a panel of 430 000 pixels. Only they
                // are told to the screen; the whole panel was, 4 ms of each frame)
                let same = sh.org == org && sh.bx == bx && (sh.px.width(), sh.px.height()) == (px.width(), px.height());
                let was = if sh.fresh { sh.diff.take() } else { Some(Vec::new()) };
                sh.diff = match (same, was, changed(&sh.px, &px)) {
                    (true, Some(mut a), b) => { a.push(b); Some(a) }
                    _ => None,
                };
                sh.px = px; sh.org = org; sh.bx = bx; sh.grow = grow; sh.zones = zones; sh.inner = inner; sh.fresh = true; sh.key = key; sh.back = back;
            }
            None => {
                self.uid += 1;
                let uid = self.uid;
                let plain = false;
                // (new: it pops in from nothing, where it goes)
                self.motion.set(mid("show", uid), 0.0); self.motion.set(mid("fade", uid), 0.0);
                self.motion.set(mid("gx", uid), bx[0]); self.motion.set(mid("gy", uid), bx[1]);
                self.sheets[at] = Some(Sheet { uid, tag, key, back, px, org, bx, grow, zones, want: true, inner, fresh: true, plain, laid: Laid { dx: 0.0, dy: 0.0, sc: 1.0, a: 0.0 }, rect: [0, 0, 0, 0], diff: None });
            }
        }
    }

    /// the workbench's middle: drawn whole when it comes, after that only what changed of it
    #[allow(clippy::too_many_arguments)]
    fn bench_put(&mut self, e: &mut Edit, ctx: &crate::widgets::Ctx, lw: f32, lh: f32, bb: Option<[f32; 4]>, tones: u64, p: &mut Painter, s: f32) {
        let at = Part::Bench as usize;
        let (Some(bx), Some((r, z)), Some(pal)) = (bb, e.bench(lw, lh), self.pal) else {
            (self.layers, self.marks) = (None, Vec::new());
            return self.put(Part::Bench, 0, 0, None, (0.5, 0.5), p, s, 0, |_, _| {});
        };
        let key = bench::bench_key(e, bb) ^ tones;
        if !self.layers.as_ref().is_some_and(|l| l.more) && self.sheets[at].as_ref().is_some_and(|sh| sh.key == key) { return; }
        self.moved_at = Some(std::time::Instant::now());
        crate::prof::mark("to bench");
        let hurt = bench::layers(p, &mut self.layers, e, ctx, r, z, s, tones);
        crate::prof::mark("pieces");
        let mut zones = Vec::new();
        let marks = bench::marks(e, &pal, r, s, &mut zones);
        let was = std::mem::replace(&mut self.marks, marks);
        let full = self.layers.take();
        let pic = full.as_ref().map(|l| &l.full);
        if self.sheets[at].as_ref().is_none_or(|sh| sh.bx != bx) {
            let marks = std::mem::take(&mut self.marks);
            self.put(Part::Bench, 0, key, bb, (0.5, 0.5), p, s, 0, |ui, zs| { bench::bench(ui, pic, r, &marks); *zs = zones; });
            self.marks = marks;
            // (another size of picture: the widget hasn't moved, so it doesn't glide)
            if let Some(sh) = &self.sheets[at] { self.motion.set(mid("gx", sh.uid), bx[0]); self.motion.set(mid("gy", sh.uid), bx[1]); }
        } else if let Some(sh) = &mut self.sheets[at] {
            let (ox, oy) = (((r[0] - sh.org.0) * s).round() as i32, ((r[1] - sh.org.1) * s).round() as i32);
            let mut v: Vec<[i32; 4]> = hurt.iter().map(|q| [q[0] + ox, q[1] + oy, q[2], q[3]]).collect();
            v.extend(bench::differ(&was, &self.marks).into_iter().map(|q| {
                let (x, y) = (((q[0] - sh.org.0) * s).floor() as i32, ((q[1] - sh.org.1) * s).floor() as i32);
                [x, y, ((q[0] + q[2] - sh.org.0) * s).ceil() as i32 - x, ((q[1] + q[3] - sh.org.1) * s).ceil() as i32 - y]
            }));
            let (pw, ph) = (sh.px.width() as i32, sh.px.height() as i32);
            let v = merge(v.into_iter().map(|q| { let (x, y) = (q[0].max(0), q[1].max(0)); [x, y, (q[0] + q[2]).min(pw) - x, (q[1] + q[3]).min(ph) - y] }).collect());
            for q in &v {
                let Some(mut px) = Pixmap::new(q[2] as u32, q[3] as u32) else { continue };
                {
                    let mut ui = Ui { p, pm: px.as_mut(), s, ox: sh.org.0 + q[0] as f32 / s, oy: sh.org.1 + q[1] as f32 / s, c: pal, m: &mut self.motion, salt: 0, back: None };
                    bench::bench(&mut ui, pic, r, &self.marks);
                }
                let (row, sw) = (q[2] as usize * 4, pw as usize * 4);
                let dst = sh.px.data_mut();
                for (y, line) in px.data().chunks_exact(row).enumerate() { let o = (q[1] as usize + y) * sw + q[0] as usize * 4; dst[o..o + row].copy_from_slice(line); }
            }
            // (one still to be laid whole stays so)
            sh.diff = match if sh.fresh { sh.diff.take() } else { Some(Vec::new()) } { Some(mut d) => { d.extend(v); Some(d) } None => None };
            (sh.key, sh.zones, sh.fresh) = (key, zones, true);
            self.drew += 1;
        }
        if full.as_ref().is_some_and(|l| l.more) { e.more = true; }
        self.layers = full;
        crate::prof::mark("bench");
    }

    fn forget(&mut self, sh: &Sheet) { for k in ["show", "fade", "gx", "gy"] { self.motion.forget(mid(k, sh.uid)); } }

    /// brought up to date. `fresh`: something happened (the pointer, a key, what's edited), else
    /// only what's on its way moves on; `shut`: it's closing. Returns the boxes (px) that changed
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, p: &mut Painter, w: u32, h: u32, s: f32, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, fresh: bool, shut: bool) -> Vec<[i32; 4]> {
        let (lw, lh) = (w as f32 / s, h as f32 / s);
        let full = [0, 0, w as i32, h as i32];
        let mut all = false;
        if self.scene.as_ref().is_none_or(|x| x.width() != w || x.height() != h) || self.s != s {
            self.scene = Pixmap::new(w, h);
            self.parts.clear();
            (self.size, self.s, all) = ((w, h), s, true);
        }
        if self.scene.is_none() { return Vec::new(); }
        // (a drag let go since the last frame: every part of the scene once more, the ones there
        // were and the ones there are, so nothing of where a widget was stays behind. It was the
        // whole screen: each click on a widget held the shell 20 to 30 ms)
        let settle = self.settled != e.settled;
        self.settled = e.settled;
        let pal = pal_of(p);
        self.pal = Some(pal);
        let mut dirty: Vec<[i32; 4]> = Vec::new();
        let mut moving = false;
        // the whole of it fading in, or out
        self.motion.moving = false;
        let veil = if shut { self.motion.to(mid("veil", 0), 0.0, 180.0, OUT_CUBIC) } else { self.motion.arrive(mid("veil", 0), 0.0, 1.0, 0.0, 200.0, OUT_CUBIC) };
        moving |= self.motion.moving;
        // (every pixel changes with it, though nothing's drawn again for it)
        let veiled = (veil - self.veil).abs() > 0.0005;
        self.veil = veil;
        self.drew = 0;

        // the scene: only where it differs from what it was drawn from
        if fresh || all || settle {
            let parts = scene_parts(e, name, lw, lh, &mut self.gens);
            let rects = if all || self.parts.is_empty() { vec![full] } else {
                let mut v: Vec<[f32; 4]> = Vec::new();
                // (the first is the ground under them all, the screen's size: only when it changed)
                for (n, a) in self.parts.iter().enumerate() { if !parts.contains(a) || settle && n > 0 { v.push(a.1); } }
                for (n, a) in parts.iter().enumerate() { if !self.parts.contains(a) || settle && n > 0 { v.push(a.1); } }
                let px: Vec<[i32; 4]> = v.iter().map(|r| {
                    let (x0, y0) = (((r[0] * s).floor() as i32).max(0), ((r[1] * s).floor() as i32).max(0));
                    let (x1, y1) = ((((r[0] + r[2]) * s).ceil() as i32).min(w as i32), (((r[1] + r[3]) * s).ceil() as i32).min(h as i32));
                    [x0, y0, x1 - x0, y1 - y0]
                }).collect();
                let m = merge(px);
                // (most of the screen anyway: all of it at once)
                if m.iter().map(|r| r[2] as i64 * r[3] as i64).sum::<i64>() * 2 > w as i64 * h as i64 { vec![full] } else { m }
            };
            self.parts = parts;
            for (n, r) in rects.iter().enumerate() {
                let mut zones = Vec::new();
                let Some(sc) = self.scene.as_mut() else { break };
                if *r == full {
                    let mut ui = Ui { p, pm: sc.as_mut(), s, ox: 0.0, oy: 0.0, c: pal, m: &mut self.motion, salt: 0, back: None };
                    scene(&mut ui, e, name, ctx, lw, lh, &mut zones);
                } else if let Some(mut px) = Pixmap::new(r[2] as u32, r[3] as u32) {
                    {
                        let mut ui = Ui { p, pm: px.as_mut(), s, ox: r[0] as f32 / s, oy: r[1] as f32 / s, c: pal, m: &mut self.motion, salt: 0, back: None };
                        scene(&mut ui, e, name, ctx, lw, lh, &mut zones);
                    }
                    let (row, sw) = ((r[2] * 4) as usize, w as usize * 4);
                    let dst = sc.data_mut();
                    for (y, line) in px.data().chunks_exact(row).enumerate() { let o = (r[1] as usize + y) * sw + r[0] as usize * 4; dst[o..o + row].copy_from_slice(line); }
                }
                if n == 0 { self.scene_zones = zones; }
            }
            dirty.extend(rects);
        }
        crate::prof::mark("scene");

        // the panels: each drawn anew only when what it shows changed (worked out when something
        // happened), or while something on it is still moving
        let inner = |st: &Stage, part: Part| st.sheets[part as usize].as_ref().is_some_and(|sh| sh.inner);
        let old = |st: &Stage, part: Part| st.sheets[part as usize].as_ref().map_or(0, |sh| sh.key);
        let here = name == e.focused && !shut;
        let hov = |part: Part| e.hover.filter(|h| part_of(h) == Some(part));
        let (hb, ho, ht, hp, hl, hs) = (hov(Part::Bar), hov(Part::Opts), hov(Part::Tool), hov(Part::Presets), hov(Part::List), hov(Part::Style));
        let drop_now = e.drop.as_ref().map(|d| d.what.clone());
        // (the settings or an open list gliding after the wheel: a step on, drawn again)
        // (by the screen that shows them: another one took the last step, and they stopped short of it)
        let (glide_o, glide_l) = if here { e.glide_step() } else { (false, false) };
        // (other colours: its rows' long picture, kept from before, is in the old ones)
        let tones = keyed(&[pal.accent, pal.frame, pal.text, pal.high, pal.sub].map(wall::packed));
        moving |= glide_o || glide_l;
        if fresh || glide_o || inner(self, Part::Bar) || inner(self, Part::Opts) {
            let l = if shut { None } else { chosen_lay(p, s, e, name, lw, lh) };
            if l.as_ref().is_some_and(|l| l.panel.is_none()) { e.opt_room = 0.0; }
            let (tag, dock) = l.as_ref().map_or((0, 'u'), |l| (l.i, l.dock));
            let grow = if dock == 'r' { (1.0, 0.0) } else { (0.0, 0.0) };
            let (kb, ko) = if !fresh && !glide_o { (old(self, Part::Bar), old(self, Part::Opts)) } else { match &l {
                Some(l) => (
                    if e.building() { keyed(&(l.bar, hb, e.piece().map(|(j, o)| (j, crate::wcustom::label(&o), o["t"].to_string())))) } else { keyed(&(l.i, &l.kind, e.items[l.i]["face"].as_str(), e.items[l.i]["opts"]["name"].as_str(), l.bar, hb)) },
                    {
                        // (all but how far they're scrolled: the same and only scrolled, they're one long picture moved)
                        e.opt_key = keyed(&(l.i, l.panel, ho, l.rows.iter().map(|r| (r.0.key.as_str(), r.1.to_string(), r.2)).collect::<Vec<_>>(), e.field.as_ref().map(|f| (f.k, f.kind as u8, f.buf.as_str(), crate::typed::stamp(&f.buf))), &drop_now, format!("{:?}", e.drag), e.thumbs.len(), e.previews.len(), l.gal.tab, (tones, e.cpick.as_ref().map(|c| (c.row, c.code())), name, s.to_bits())));
                        keyed(&(e.opt_key, e.opt_scroll))
                    },
                ),
                None => (0, 0),
            } };
            // (the workbench: under the panels)
            {
                let on = !shut && e.build.as_ref().is_some_and(|b| e.screen_of(b.i) == name);
                let (bb, lb) = if on { (bench::bench_box(e, name, lw, lh), bench::list_box(e, name, lh)) } else { (None, None) };
                self.put(Part::Scrim, 0, keyed(&(lw, lh, tones)), on.then_some([0.0, 0.0, lw, lh]), (0.5, 0.5), p, s, 0, |ui, z| bench::scrim(ui, lw, lh, z));
                self.bench_put(e, ctx, lw, lh, bb, tones, p, s);
                self.put(Part::Pieces, 0, bench::list_key(e, lb) ^ tones, lb, (0.0, 0.0), p, s, 0, |ui, z| if let Some(b) = lb { bench::list(ui, e, b, z) });
            }
            // (a piece in your hand: the panel's numbers once it rests a moment, or is let go. The
            // panel takes longer to draw than all the rest)
            let held = matches!(e.drag, Some(Drag::Piece { .. } | Drag::PieceSize { .. })) && ko != old(self, Part::Opts) && self.sheets[Part::Opts as usize].is_some();
            let ko = if held && self.moved_at.is_some_and(|t| t.elapsed().as_millis() < 110) { e.more = true; old(self, Part::Opts) } else { ko };
            self.put(Part::Opts, tag, ko, l.as_ref().and_then(|l| l.panel), grow, p, s, tag + 1, |ui, z| if let Some(l) = &l { opts(ui, e, l, ctx, z) });
            self.put(Part::Bar, tag, kb, l.as_ref().map(|l| l.bar), grow, p, s, tag + 1, |ui, z| if let Some(l) = &l { bar(ui, e, l, z) });
        }
        if fresh || inner(self, Part::Tool) {
            let t = here.then(|| tool_lay(p, s, e, name, lw));
            let k = if !fresh { old(self, Part::Tool) } else { t.as_ref().map_or(0, |t| keyed(&(format!("{:?}", t.parts), t.short, t.total, t.hint, e.lock, e.grid(), &drop_now, ht, (lw, e.undo.is_empty(), e.redo.is_empty())))) };
            self.put(Part::Tool, 0, k, t.as_ref().map(|t| tool_box(t, lw)), (0.5, 0.0), p, s, 0, |ui, z| if let Some(t) = &t { toolbar(ui, e, t, lw, z) });
        }
        if fresh || inner(self, Part::Style) {
            let b = (here && e.adding).then(|| { let t = tool_lay(p, s, e, name, lw); style_box(&t, lw) });
            let k = if !fresh { old(self, Part::Style) } else { keyed(&(b, e.style, &drop_now, hs)) };
            self.put(Part::Style, 0, k, b, (1.0, 0.0), p, s, 0, |ui, z| if let Some(b) = b { style_field(ui, e, b, z) });
        }
        if fresh || inner(self, Part::Presets) {
            let bx = if here && e.presets_open { preset_box(e, lw, lh) } else { None };
            let k = if !fresh { old(self, Part::Presets) } else { keyed(&(bx, hp)) };
            self.put(Part::Presets, 0, k, bx, (0.5, 1.0), p, s, 0, |ui, z| if let Some(b) = bx { preset_strip(ui, e, b, z) });
        }
        if fresh || glide_l || inner(self, Part::List) {
            let l = if shut { None } else { list_lay(p, s, e, name, lw, lh) };
            let (tag, up) = l.as_ref().map_or((0, false), |l| (l.tag, l.up));
            // (a font list: drawn again as the names in their own fonts come)
            let names = l.as_ref().is_some_and(|l| l.fonts).then(|| crate::draw::NAMES_GEN.load(std::sync::atomic::Ordering::SeqCst));
            let k = if !fresh && !glide_l { old(self, Part::List) } else { l.as_ref().map_or(0, |l| keyed(&(l.bx, l.items.len(), &l.cur, &l.filter, crate::typed::stamp(&l.filter), e.drop.as_ref().map(|d| d.scroll), hl, matches!(e.drag, Some(Drag::Bar { list: true, .. })), names))) };
            self.put(Part::List, tag, k, l.as_ref().map(|l| l.bx), (0.5, if up { 1.0 } else { 0.0 }), p, s, 0, |ui, z| if let Some(l) = &l { drop_list(ui, e, l, z) });
        }

        // a colour setting's picker: over everything, by its button
        if fresh || inner(self, Part::Pick) {
            let c = if shut || e.cp_screen != name { None } else { e.cpick.clone() };
            let bounds = (8.0, 8.0, lw - 8.0, lh - 8.0);
            let bx = c.as_ref().map(|c| { let b = c.card(bounds); [b.0, b.1, b.2, b.3] });
            let typing = e.field.as_ref().filter(|f| f.kind == FieldKind::Hex && c.as_ref().is_some_and(|c| c.row == f.k)).map(|f| f.buf.clone());
            let k = if !fresh { old(self, Part::Pick) } else { keyed(&(bx, c.as_ref().map(|c| (c.row, c.code(), c.h.to_bits())), &typing, typing.as_ref().map(|t| crate::typed::stamp(t)), e.hover.filter(|h| matches!(h, Hit::Cp(_))))) };
            let tag = c.as_ref().map_or(0, |c| c.row);
            self.put(Part::Pick, tag, k, bx, (0.5, 0.0), p, s, 0, |ui, z| if let Some(c) = &c { pick_card(ui, e, c, typing, bounds, z) });
        }

        crate::prof::mark("panels");
        // each panel where it is now on its way (in: from 94 % of its size; out the same way)
        let zoom = crate::fx::kind().is_none();
        self.motion.moving = false;
        let m = &mut self.motion;
        for sh in self.leaving.iter_mut().chain(self.sheets.iter_mut().flatten()) {
            let (k, ko) = if sh.plain { (1.0, 1.0) }
                else if sh.want { (m.to(mid("show", sh.uid), 1.0, 320.0, ENTER), m.to(mid("fade", sh.uid), 1.0, 320.0, OUT_CUBIC)) }
                else { (m.to(mid("show", sh.uid), 0.0, 180.0, EXIT), m.to(mid("fade", sh.uid), 0.0, 180.0, OUT_CUBIC)) };
            // (it glides to where it's moved while it's there)
            let (gx, gy) = if sh.want && !sh.plain { (m.to(mid("gx", sh.uid), sh.bx[0], 280.0, OUT_CUBIC), m.to(mid("gy", sh.uid), sh.bx[1], 280.0, OUT_CUBIC)) } else { (sh.bx[0] + sh.laid.dx, sh.bx[1] + sh.laid.dy) };
            let laid = Laid { dx: gx - sh.bx[0], dy: gy - sh.bx[1], sc: if zoom && sh.bx[2] < lw - 1.0 { 0.94 + 0.06 * k } else { 1.0 }, a: ko };
            match sh.diff.take().filter(|_| sh.fresh && laid == sh.laid && laid.sc == 1.0 && laid.a >= 1.0 && sh.rect == sh.land(s)) {
                // (drawn again where it stands: what's different, a pixel more each way)
                Some(l) => for d in l { if d[2] > 0 { dirty.push([sh.rect[0] + d[0] - 1, sh.rect[1] + d[1] - 1, d[2] + 3, d[3] + 3]); } },
                None => if sh.fresh || laid != sh.laid {
                    dirty.push(sh.rect);
                    sh.laid = laid;
                    sh.rect = sh.land(s);
                    dirty.push(sh.rect);
                },
            }
            sh.fresh = false;
        }
        moving |= self.motion.moving;
        // (faded right out: gone)
        let mut k = 0;
        while k < self.leaving.len() {
            if self.leaving[k].laid.a <= 0.003 { let sh = self.leaving.remove(k); self.forget(&sh); } else { k += 1; }
        }
        moving |= self.sheets.iter().flatten().any(|sh| sh.inner);

        crate::prof::mark("sheets");
        // the wall, while widgets are added: over the scene, under the panels
        let on = here && e.adding;
        if here && !shut && self.wall.is_none() { self.wall = wall::Wall::new(w, h).map(Box::new); self.motion.forget(mid("wall", 0)); self.motion.forget(mid("walla", 0)); }
        let mut turned = false;
        if let Some(mut wl) = self.wall.take() {
            let was = wl.a;
            let d = wl.update(p, &mut self.motion, pal, s, e, name, ctx, on);
            dirty.extend(d);
            moving |= wl.moving;
            // (every pixel while it comes and goes)
            turned = wl.a != was;
            if on || wl.a > 0.003 || here && !shut { self.wall = Some(wl); }
        }

        crate::prof::mark("wall");
        self.zones.clear();
        match &self.wall { Some(wl) if on => self.zones.extend(wl.zones.iter().copied()), _ => self.zones.extend(self.scene_zones.iter().copied()) }
        for part in ORDER { if let Some(sh) = &self.sheets[part as usize] { if sh.want { self.zones.extend(sh.zones.iter().copied()); } } }
        self.moving = moving;
        if all || turned { return vec![full]; }
        if veiled {
            // (the whole of it fading: every pixel there is something on. The rest of the screen is
            // empty at any strength, and was laid and sent again with each step: 3 to 4 ms a frame
            // while the editor came and went)
            if e.snap() || self.wall.as_ref().is_some_and(|x| x.a > 0.003) { return vec![full]; }
            for a in self.parts.iter().skip(1) {
                let r = a.1;
                dirty.push([(r[0] * s).floor() as i32, (r[1] * s).floor() as i32, ((r[0] + r[2]) * s).ceil() as i32 - (r[0] * s).floor() as i32, ((r[1] + r[3]) * s).ceil() as i32 - (r[1] * s).floor() as i32]);
            }
            for sh in self.leaving.iter().chain(self.sheets.iter().flatten()) { dirty.push(sh.rect); }
        }
        let clipped: Vec<[i32; 4]> = dirty.iter().map(|r| { let (x0, y0) = (r[0].max(0), r[1].max(0)); [x0, y0, (r[0] + r[2]).min(w as i32) - x0, (r[1] + r[3]).min(h as i32) - y0] }).collect();
        merge(clipped)
    }

    /// the picture's part `r` (px) laid into the screen's buffer
    pub fn compose(&self, out: &mut [u8], r: [i32; 4]) {
        let w = self.size.0 as i32;
        if r[2] <= 0 || r[3] <= 0 || out.len() < (self.size.0 * self.size.1 * 4) as usize { return; }
        let rows = &mut out[(r[1] * w * 4) as usize..((r[1] + r[3]) * w * 4) as usize];
        // (a big part, the whole screen fading: its rows shared out, each band on its own thread)
        // (a panel being scrolled too: 430 000 px of it were 3.5 ms on one thread, each frame of the way)
        let n = if r[2] as i64 * r[3] as i64 > 250_000 { 4 } else { 1 };
        if n == 1 { self.band(rows, r[1], r); return; }
        std::thread::scope(|sc| {
            let mut rest = rows;
            let mut y = r[1];
            for i in 0..n {
                let hh = if i == n - 1 { r[1] + r[3] - y } else { r[3] / n };
                let (a, b) = rest.split_at_mut((hh * w * 4) as usize);
                rest = b;
                let (yy, rr) = (y, [r[0], y, r[2], hh]);
                sc.spawn(move || self.band(a, yy, rr));
                y += hh;
            }
        });
    }

    /// rows of the picture: `out`'s first row is the screen's `row0`
    fn band(&self, out: &mut [u8], row0: i32, r: [i32; 4]) {
        let Some(scene) = &self.scene else { return };
        let w = self.size.0 as i32;
        let sd = scene.data();
        let len = (r[2] * 4) as usize;
        let wl = self.wall.as_ref().filter(|x| x.a > 0.003 && x.data().len() == sd.len());
        let k = wl.map_or(0, |x| (x.a.clamp(0.0, 1.0) * 256.0) as u32);
        for y in r[1]..r[1] + r[3] {
            let (a, o) = (((y * w + r[0]) * 4) as usize, (((y - row0) * w + r[0]) * 4) as usize);
            match wl {
                Some(x) if k >= 256 => out[o..o + len].copy_from_slice(&x.data()[a..a + len]),
                Some(x) if k > 0 => for ((d, b), c) in out[o..o + len].chunks_exact_mut(4).zip(sd[a..a + len].chunks_exact(4)).zip(x.data()[a..a + len].chunks_exact(4)) {
                    let (b, c) = (u32::from_ne_bytes([b[0], b[1], b[2], b[3]]), u32::from_ne_bytes([c[0], c[1], c[2], c[3]]));
                    d.copy_from_slice(&over(fade(c, k), b).to_ne_bytes());
                },
                _ => out[o..o + len].copy_from_slice(&sd[a..a + len]),
            }
        }
        for sh in self.leaving.iter().chain(ORDER.iter().filter_map(|p| self.sheets[*p as usize].as_ref())) {
            if sh.laid.a <= 0.003 { continue; }
            let (x0, y0, gx, gy) = sh.place(self.s);
            lay(out, w, row0, r, &sh.px, x0, y0, gx, gy, sh.laid.sc, sh.laid.a);
        }
        if self.veil < 0.999 {
            let k = (self.veil.clamp(0.0, 1.0) * 256.0) as u32;
            for y in r[1]..r[1] + r[3] {
                let o = (((y - row0) * w + r[0]) * 4) as usize;
                for px in out[o..o + len].chunks_exact_mut(4) {
                    let v = u32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
                    px.copy_from_slice(&fade(v, k).to_ne_bytes());
                }
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// a sliver of a wavy outline worked out alone is the same pixels as the whole outline drawn
    /// on that sliver, corners too (and near enough the whole one drawn whole)
    #[test]
    fn a_part_of_a_wavy_outline_is_the_whole_ones() {
        let (x, y, w, h) = (37.3f32, 41.6f32, 900.0f32, 310.0f32);
        let stroke = tiny_skia::Stroke { width: 2.0, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(crate::draw::c(255, 255, 255, 255)); paint.anti_alias = true;
        let mut full = Pixmap::new(1000, 400).unwrap();
        full.stroke_path(&wavy_box(x, y, w, h, 2.5, 22.0, None).unwrap(), &paint, &stroke, Transform::identity(), None);
        assert!(full.data().iter().any(|b| *b > 200));
        for (ox, oy, pw, ph) in [(20u32, 30u32, 60u32, 40u32), (400, 30, 200, 24), (920, 30, 40, 40), (925, 100, 24, 200), (20, 330, 60, 40), (900, 335, 60, 30), (27, 100, 20, 200), (0, 0, 1000, 400), (300, 100, 50, 50), (30, 36, 12, 12), (0, 0, 500, 400)] {
            let mut part = Pixmap::new(pw, ph).unwrap();
            if let Some(path) = wavy_box(x - ox as f32, y - oy as f32, w, h, 2.5, 22.0, Some([-2.0, -2.0, pw as f32 + 2.0, ph as f32 + 2.0])) { part.stroke_path(&path, &paint, &stroke, Transform::identity(), None); }
            let mut old = Pixmap::new(pw, ph).unwrap();
            old.stroke_path(&wavy_box(x - ox as f32, y - oy as f32, w, h, 2.5, 22.0, None).unwrap(), &paint, &stroke, Transform::identity(), None);
            for py in 0..ph { for px in 0..pw {
                let (a, b, c) = (part.pixel(px, py).unwrap().alpha() as i32, old.pixel(px, py).unwrap().alpha() as i32, full.pixel(px + ox, py + oy).unwrap().alpha() as i32);
                assert!((a - b).abs() <= 3, "part at {ox},{oy} {pw}x{ph}: pixel {px},{py} is {a}, the whole outline's there {b}");
                // (the library shades a pixel beside a line a little differently when the line is cut by the picture's rim)
                assert!((a - c).abs() <= 40, "part at {ox},{oy} {pw}x{ph}: pixel {px},{py} is {a}, drawn whole {c}");
            } }
        }
    }

    /// the settings' panel stays while its scroll bar (or an open list's) is held: it went away
    /// with every drag but a slider's and a piece's, and the bar under the pointer with it (#119).
    /// A widget carried across the screen still sends it away
    #[test]
    fn a_held_scroll_bar_keeps_its_panel() {
        let mut p = Painter::new();
        let mut e = Edit::new(vec![("A".into(), (1600.0, 900.0))], "A".into(), false);
        e.items.clear(); e.cache.clear();
        e.build_new();
        assert!(chosen_lay(&mut p, 1.0, &mut e, "A", 1600.0, 900.0).is_some_and(|l| l.panel.is_some()), "the panel shows to begin with");
        for list in [false, true] {
            e.drag = Some(Drag::Bar { list, y0: 300.0, s0: 0.0, k: 1.0 });
            assert!(chosen_lay(&mut p, 1.0, &mut e, "A", 1600.0, 900.0).is_some_and(|l| l.panel.is_some()), "gone with a scroll bar held (list {list})");
        }
        e.drag = None;
    }

    /// The workbench keeps each piece's picture and draws only where something changed. After every
    /// step its picture is the one drawn from nothing, and what the screen was told is all of it
    #[test]
    fn the_workbench_is_what_is_drawn_anew() {
        let (w, h) = (1600u32, 900u32);
        let mut p = Painter::new();
        let mut e = Edit::new(vec![("A".into(), (w as f32, h as f32))], "A".into(), false);
        e.items.clear(); e.cache.clear();
        e.build_new();
        let i = e.build.as_ref().unwrap().i;
        let pc = |t: &str, x: f64, y: f64, w: f64, h: f64, more: serde_json::Value| { let mut o = serde_json::json!({ "t": t, "x": x, "y": y, "w": w, "h": h }); for (k, v) in more.as_object().unwrap() { o[k] = v.clone(); } o };
        e.items[i]["opts"] = serde_json::json!({ "pieces": [
            pc("shape", 0.0, 0.0, 1.0, 0.4, serde_json::json!({ "col": "accent", "col2": "#7a3cff", "alpha": 0.5, "gradTurn": 30 })),
            pc("text", 0.05, 0.1, 0.6, 0.2, serde_json::json!({ "words": "Some words", "glow": true })),
            pc("shape", 0.3, 0.5, 0.2, 0.3, serde_json::json!({ "shape": "star", "turn": 15, "col": "#ffcc33" })),
            pc("ring", 0.6, 0.5, 0.2, 0.3, serde_json::json!({ "shows": "own" })),
            pc("icon", 0.1, 0.6, 0.1, 0.2, serde_json::json!({ "off": true })),
        ] });
        let media = crate::widgets::Media::default();
        let ctx = crate::widgets::Ctx { fp: Default::default(), sys: Default::default(), weather: None, feed: &[], editing: true, frost: false, media: &media, art: None, hover: None, notes: 0, volume: 0.0, avatar: None, lyrics: None, levels: &[], hold: None };
        let all = [0, 0, w as i32, h as i32];
        let mut st = Stage::new();
        let mut shown = vec![0u8; (w * h * 4) as usize];
        let mut n = 0;
        let mut step = |st: &mut Stage, e: &mut Edit, p: &mut Painter, what: &str, there: bool| {
            n += 1;
            for r in merge(st.update(p, w, h, 1.0, e, "A", &ctx, true, false)) { st.compose(&mut shown, r); }
            while st.layers.as_ref().is_some_and(|l| l.more) { for r in merge(st.update(p, w, h, 1.0, e, "A", &ctx, true, false)) { st.compose(&mut shown, r); } }
            let mut anew = Stage::new();
            anew.update(p, w, h, 1.0, e, "A", &ctx, true, false);
            while anew.layers.as_ref().is_some_and(|l| l.more) { anew.update(p, w, h, 1.0, e, "A", &ctx, true, false); }
            let (a, b) = (st.sheets[Part::Bench as usize].as_ref().unwrap(), anew.sheets[Part::Bench as usize].as_ref().unwrap());
            assert_eq!((a.bx, a.zones.len()), (b.bx, b.zones.len()), "step {n} ({what})");
            let bad = a.px.data().chunks_exact(4).zip(b.px.data().chunks_exact(4)).position(|(a, b)| a.iter().zip(b).any(|(x, y)| (*x as i32 - *y as i32).abs() > 40));
            assert!(bad.is_none(), "step {n} ({what}): pixel {},{} isn't as drawn anew", bad.unwrap() as u32 % a.px.width(), bad.unwrap() as u32 / a.px.width());
            if there {
                let mut now = vec![0u8; shown.len()];
                st.compose(&mut now, all);
                let bad = shown.chunks_exact(4).zip(now.chunks_exact(4)).position(|(a, b)| a != b);
                assert!(bad.is_none(), "step {n} ({what}): the screen wasn't told of pixel {},{}", bad.unwrap() as u32 % w, bad.unwrap() as u32 / w);
            }
        };
        step(&mut st, &mut e, &mut p, "opened", false);
        std::thread::sleep(std::time::Duration::from_millis(360));
        for _ in 0..2 { step(&mut st, &mut e, &mut p, "there", true); }
        let ([rx, ry, rw, rh], _) = e.bench(w as f32, h as f32).unwrap();
        let mid = |e: &Edit, j: usize| { let a = crate::wcustom::at(&e.pieces()[j]); (rx + (a[0] + a[2] / 2.0) * rw, ry + (a[1] + a[3] / 2.0) * rh) };
        for j in [3, 2, 1] { e.hover = Some(Hit::Piece(j)); step(&mut st, &mut e, &mut p, "hover", true); }
        // (each carried over the others, past the widget's side and back; the turned one too)
        for j in [3usize, 2, 1] {
            let (x, y) = mid(&e, j);
            e.press("A", Some(Zone { r: [0.0; 4], turn: None, hit: Hit::Piece(j) }), x, y);
            step(&mut st, &mut e, &mut p, "held", false);
            std::thread::sleep(std::time::Duration::from_millis(400));
            for _ in 0..2 { step(&mut st, &mut e, &mut p, "held", true); }
            for k in 1..16 { let t = k as f32 / 15.0; e.motion("A", x + (t * 9.0).sin() * 420.0, y - t * 230.0 + (t * 5.0).cos() * 60.0); step(&mut st, &mut e, &mut p, "carried", false); }
            e.release("A");
            step(&mut st, &mut e, &mut p, "let go", false);
        }
        // (sized by a corner, out and in)
        let (x, y) = mid(&e, 3);
        e.press("A", Some(Zone { r: [0.0; 4], turn: None, hit: Hit::PieceEdge(3, 12) }), x, y);
        for k in 1..14 { let t = k as f32; e.motion("A", x + (t * 0.5).sin() * 160.0, y + t * 4.0); step(&mut st, &mut e, &mut p, "sized", false); }
        e.release("A");
        std::thread::sleep(std::time::Duration::from_millis(400));
        for _ in 0..2 { step(&mut st, &mut e, &mut p, "at rest", true); }
        for hit in [Hit::RowUp(1), Hit::RowEye(2), Hit::RowEye(4), Hit::DelPiece] { e.press("A", Some(Zone { r: [0.0; 4], turn: None, hit }), 0.0, 0.0); e.release("A"); step(&mut st, &mut e, &mut p, "the list", false); }
    }

    /// The scene is kept and only what changed is drawn again and told to the screen. After
    /// hovers, a drag over other widgets, a resize, a turn and one taken away, what the screen was
    /// told equals the scene drawn from nothing: nothing left behind, nothing missing
    #[test]
    fn what_is_shown_after_edits_is_the_scene_drawn_anew() {
        let (w, h) = (1280u32, 720u32);
        let mut p = Painter::new();
        // (the toolbar and the wall are on the other screen)
        let mut e = Edit::new(vec![("B".into(), (w as f32, h as f32)), ("A".into(), (w as f32, h as f32))], "B".into(), false);
        e.items = vec![
            serde_json::json!({ "id": "a", "type": "clock", "face": "", "screen": "A", "x": 0.1, "y": 0.2, "w": 300, "h": 200, "opts": {} }),
            serde_json::json!({ "id": "b", "type": "weather", "face": "", "screen": "A", "x": 0.5, "y": 0.4, "w": 360, "h": 160, "opts": {} }),
            serde_json::json!({ "id": "c", "type": "media", "face": "", "screen": "A", "x": 0.05, "y": 0.7, "w": 1100, "h": 120, "opts": {} }),
        ];
        e.cache = vec![None, None, None];
        e.quiet = true;
        let (media, sys) = (crate::widgets::Media::default(), crate::widgets::Sys::default());
        let ctx = crate::widgets::Ctx { fp: Default::default(), sys, weather: None, feed: &[], editing: true, frost: false, media: &media, art: None, hover: None, notes: 0, volume: 0.0, avatar: None, lyrics: None, levels: &[], hold: None };
        let mut st = Stage::new();
        let mut shown = vec![0u8; (w * h * 4) as usize];
        let mut n = 0;
        let mut step = |st: &mut Stage, e: &mut Edit, p: &mut Painter, what: &str| {
            n += 1;
            let dirty = st.update(p, w, h, 1.0, e, "A", &ctx, true, false);
            let sc = st.scene.as_ref().unwrap().data();
            for r in &dirty { for y in r[1]..r[1] + r[3] { let (a, b) = (((y * w as i32 + r[0]) * 4) as usize, ((y * w as i32 + r[0] + r[2]) * 4) as usize); shown[a..b].copy_from_slice(&sc[a..b]); } }
            let mut fresh = Pixmap::new(w, h).unwrap();
            let mut m = Motion::default();
            let pal = pal_of(p);
            let mut ui = Ui { p, pm: fresh.as_mut(), s: 1.0, ox: 0.0, oy: 0.0, c: pal, m: &mut m, salt: 0, back: None };
            scene(&mut ui, e, "A", &ctx, w as f32, h as f32, &mut Vec::new());
            // (a pixel on a part's rim can be a shade off: the lines are cut there. A line left behind or missing is 76 and more)
            let bad = shown.chunks_exact(4).zip(fresh.data().chunks_exact(4)).position(|(a, b)| a.iter().zip(b).any(|(x, y)| (*x as i32 - *y as i32).abs() > 40));
            // (all that differs, to find what it is by: how much, where, and an example)
            if let Some(b) = bad {
                let off: Vec<(u32, u32)> = shown.chunks_exact(4).zip(fresh.data().chunks_exact(4)).enumerate().filter(|(_, (a, b))| a.iter().zip(b.iter()).any(|(x, y)| (*x as i32 - *y as i32).abs() > 40)).map(|(i, _)| (i as u32 % w, i as u32 / w)).collect();
                let (x0, x1) = (off.iter().map(|o| o.0).min().unwrap(), off.iter().map(|o| o.0).max().unwrap());
                let (y0, y1) = (off.iter().map(|o| o.1).min().unwrap(), off.iter().map(|o| o.1).max().unwrap());
                if let Some(to) = std::env::var_os("WIDPAINT_SEE").map(std::path::PathBuf::from) {
                    let mut was = Pixmap::new(w, h).unwrap();
                    was.data_mut().copy_from_slice(&shown);
                    let _ = (was.save_png(to.join("shown.png")), fresh.save_png(to.join("anew.png")));
                    eprintln!("told: {dirty:?}");
                }
                panic!("step {n} ({what}): {} pixels in {x0},{y0} to {x1},{y1} differ from the scene drawn anew ({},{}: {:?} shown, {:?} anew)", off.len(), b as u32 % w, b as u32 / w, &shown[b * 4..b * 4 + 4], &fresh.data()[b * 4..b * 4 + 4]);
            }
            dirty.iter().map(|r| r[2] as i64 * r[3] as i64).sum::<i64>()
        };
        let at = |st: &Stage, x: f32, y: f32| crate::widedit::hit_at(&st.zones, x, y).copied();
        step(&mut st, &mut e, &mut p, "opened");
        // (faded in)
        std::thread::sleep(std::time::Duration::from_millis(260));
        step(&mut st, &mut e, &mut p, "there");
        step(&mut st, &mut e, &mut p, "there");
        for i in [2, 0, 1] { e.hover = Some(Hit::Item(i)); let px = step(&mut st, &mut e, &mut p, "hover"); assert!(px < (w * h / 8) as i64, "a hover told the screen {px} px"); }
        // the first carried over the others and back
        let z = at(&st, 278.0, 244.0);
        assert!(matches!(z.map(|z| z.hit), Some(Hit::Item(0))), "{:?}", z.map(|z| z.hit));
        e.press("A", z, 278.0, 244.0);
        step(&mut st, &mut e, &mut p, "pressed");
        for k in 1..60 { let t = k as f32; e.motion("A", 278.0 + t * 9.0, 244.0 + (t * 0.2).sin() * 260.0 + t * 3.0); step(&mut st, &mut e, &mut p, "carried"); }
        e.release("A");
        step(&mut st, &mut e, &mut p, "let go");
        // the wide one sized by its bottom-right corner
        let i = e.items.iter().position(|it| it["id"] == "c").unwrap();
        let g = geo(&e.items[i], w as f32, h as f32);
        let (cx, cy) = (g.x + g.bw, g.y + g.bh);
        let z = at(&st, cx, cy);
        assert!(matches!(z.map(|z| z.hit), Some(Hit::Edge(..))), "{:?}", z.map(|z| z.hit));
        e.press("A", z, cx, cy);
        step(&mut st, &mut e, &mut p, "corner held");
        for k in 1..30 { let t = k as f32; e.motion("A", cx - t * 11.0, cy - t * 1.5); step(&mut st, &mut e, &mut p, "sized"); }
        e.release("A");
        step(&mut st, &mut e, &mut p, "sized, let go");
        // turned by its round handle
        let o = geo(&e.items[i], w as f32, h as f32).own();
        let (kx, ky) = (o[0] + o[2] + 18.0, o[1] - 18.0);
        let z = at(&st, kx, ky);
        assert!(matches!(z.map(|z| z.hit), Some(Hit::Twist(_))), "{:?}", z.map(|z| z.hit));
        e.press("A", z, kx, ky);
        step(&mut st, &mut e, &mut p, "handle held");
        for k in 1..20 { let t = k as f32; e.motion("A", kx - t * 6.0, ky + t * 9.0); step(&mut st, &mut e, &mut p, "turned"); }
        e.release("A");
        step(&mut st, &mut e, &mut p, "turned, let go");
        // something starts playing; one's taken away; nothing chosen
        e.quiet = false;
        step(&mut st, &mut e, &mut p, "a song");
        e.hover = None; e.selected = None;
        e.items.remove(0); e.cache.remove(0);
        step(&mut st, &mut e, &mut p, "one gone");
    }

    /// A panel drawn again where it stands tells the screen only what's different in it. After
    /// the pointer went over everything in a widget's settings, what the screen was told is the
    /// whole picture laid anew, to the pixel; and one such step is a small part of the panel
    #[test]
    fn a_panel_s_hover_tells_only_what_changed_and_all_of_it() {
        let (w, h) = (1280u32, 720u32);
        let mut p = Painter::new();
        let mut e = Edit::new(vec![("A".into(), (w as f32, h as f32))], "A".into(), false);
        e.items = vec![serde_json::json!({ "id": "a", "type": "clock", "face": "", "screen": "A", "x": 0.1, "y": 0.2, "w": 300, "h": 200, "opts": {} })];
        e.cache = vec![None];
        e.selected = Some(0);
        let (media, sys) = (crate::widgets::Media::default(), crate::widgets::Sys::default());
        let ctx = crate::widgets::Ctx { fp: Default::default(), sys, weather: None, feed: &[], editing: true, frost: false, media: &media, art: None, hover: None, notes: 0, volume: 0.0, avatar: None, lyrics: None, levels: &[], hold: None };
        let mut st = Stage::new();
        let mut shown = vec![0u8; (w * h * 4) as usize];
        let mut whole = vec![0u8; (w * h * 4) as usize];
        let mut step = |st: &mut Stage, e: &mut Edit, p: &mut Painter, what: &str| {
            let dirty = st.update(p, w, h, 1.0, e, "A", &ctx, true, false);
            for r in &dirty { st.compose(&mut shown, *r); }
            st.compose(&mut whole, [0, 0, w as i32, h as i32]);
            let bad = shown.chunks_exact(4).zip(whole.chunks_exact(4)).position(|(a, b)| a != b);
            assert!(bad.is_none(), "{what}: pixel {},{} isn't as the picture laid whole", bad.unwrap() as u32 % w, bad.unwrap() as u32 / w);
            dirty.iter().map(|r| r[2] as i64 * r[3] as i64).sum::<i64>()
        };
        // (everything in, and still)
        for _ in 0..40 { step(&mut st, &mut e, &mut p, "opening"); std::thread::sleep(std::time::Duration::from_millis(20)); }
        let sh = st.sheets[Part::Opts as usize].as_ref().expect("the widget's settings are up");
        let panel = sh.rect[2] as i64 * sh.rect[3] as i64;
        let hits: Vec<Hit> = sh.zones.iter().map(|z| z.hit).filter(|h| !matches!(h, Hit::Panel)).collect();
        assert!(hits.len() >= 3, "{hits:?}");
        let mut least = i64::MAX;
        for hit in hits {
            e.hover = Some(hit);
            for _ in 0..4 { let px = step(&mut st, &mut e, &mut p, "hover"); if px > 0 { least = least.min(px); } std::thread::sleep(std::time::Duration::from_millis(12)); }
        }
        e.hover = None;
        for _ in 0..12 { step(&mut st, &mut e, &mut p, "left"); std::thread::sleep(std::time::Duration::from_millis(20)); }
        assert!(least < panel / 4, "a hover's smallest step told {least} px of the panel's {panel}");
    }
}
