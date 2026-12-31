//! The bongo cat: a small cat that taps along as you type. On the bar, the dock and the mini bars
//! (the module "bongocat") it's told only that a key was pressed, never which (keyfeed::typing),
//! and its paws take turns. Over Keys on screen (gamehud.rs) it sits behind the keys you picked and
//! taps the one you press, with the paw on that side. This one is drawn from lines; the real Bongo Cat
//! is catreal.rs's, and which of them it is a setting (`kind`).
//! It keeps still between keys: nothing is drawn while nothing is pressed.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde_json::Value;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::{c, lerp, Painter};
use crate::catreal::{self, Kind, Real};
use crate::keyfeed::{self, Feed, Msg};

/// the module's name on the bar
pub const MODULE: &str = "bongocat";
/// (id, name)
pub const FURS: &[(&str, &str)] = &[("white", "White"), ("black", "Black"), ("ginger", "Ginger"), ("grey", "Grey"), ("accent", "Accent"), ("text", "Like the text")];

/// the bar's, never set
pub const BAR_KIND: &str = "4k";
/// and the one over Keys on screen
pub const PAD_KIND: &str = "4k";

/// how long a paw takes down and back up, and is down at least (s)
const DOWN: f32 = 0.045;
const UP: f32 = 0.17;
const LEAST: f32 = 0.07;
/// no key for this long: asleep
const SLEEPS: Duration = Duration::from_secs(60);

/// a paw: from where it was to what it hits since `hit`, back up from `up`
#[derive(Clone, Copy, Debug)]
struct Arm { from: [f32; 2], to: [f32; 2], hit: Instant, up: Option<Instant>, key: u32 }
impl Arm {
    fn home_from(&self) -> Option<Instant> { self.up.map(|u| u.max(self.hit + Duration::from_secs_f32(LEAST))) }
    fn at(&self, home: [f32; 2], now: Instant) -> [f32; 2] {
        let go = crate::draw::animations_on();
        let part = |t: Instant, takes: f32| { let e = now.saturating_duration_since(t).as_secs_f32() / takes; if !go { 1.0 } else { 1.0 - (1.0 - e.min(1.0)).powi(3) } };
        let mix = |a: [f32; 2], b: [f32; 2], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
        match self.home_from() { Some(u) if now >= u => mix(self.to, home, part(u, UP)), _ => mix(self.from, self.to, part(self.hit, DOWN)) }
    }
    fn moves(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.hit).as_secs_f32() < DOWN || self.home_from().is_some_and(|u| now.saturating_duration_since(u).as_secs_f32() < UP)
    }
    fn held(&self) -> bool { self.up.is_none() }
}

/// one cat: its paws and the presses of the last second
#[derive(Clone, Default, Debug)]
pub struct Cat { arms: [Option<Arm>; 2], next: usize, seen: VecDeque<Instant>, last: Option<Instant>,
    /// how far it has moved over to keys out of its reach, since when, and whether it's still on its way
    over: f32, over_at: Option<Instant>, goes: bool }
impl Cat {
    /// a key down, hit at `to` by the paw `side` (0 left, 1 right; None: by turns). A paw that holds
    /// another key leaves it to the free one
    pub fn press(&mut self, key: u32, side: Option<usize>, to: impl Fn(usize) -> [f32; 2], home: [[f32; 2]; 2], now: Instant) {
        let mut i = side.unwrap_or(self.next);
        if self.arms[i].is_some_and(|a| a.held()) && !self.arms[1 - i].is_some_and(|a| a.held()) && side.is_some() { i = 1 - i; }
        // (by turns: the one before is let go, whatever is still held)
        if side.is_none() { if let Some(a) = &mut self.arms[1 - i] { a.up.get_or_insert(now); } }
        let from = self.arms[i].map_or(home[i], |a| a.at(home[i], now));
        self.arms[i] = Some(Arm { from, to: to(i), hit: now, up: None, key });
        // (both down with its arms crossed: they change keys)
        if let [Some(l), Some(r)] = self.arms { if l.held() && r.held() && l.to[0] > r.to[0] {
            let (pl, pr) = (l.at(home[0], now), r.at(home[1], now));
            self.arms = [Some(Arm { from: pl, to: r.to, hit: now, up: None, key: r.key }), Some(Arm { from: pr, to: l.to, hit: now, up: None, key: l.key })];
        } }
        self.next = 1 - i;
        self.last = Some(now);
        self.seen.push_back(now);
        while self.seen.len() > 64 || self.seen.front().is_some_and(|t| now.saturating_duration_since(*t).as_secs_f32() > 1.0) { self.seen.pop_front(); }
    }
    /// a key let go (None: all of them)
    pub fn release(&mut self, key: Option<u32>, now: Instant) { for a in self.arms.iter_mut().flatten() { if key.is_none_or(|k| k == a.key) { a.up.get_or_insert(now); } } }
    /// something of it moves by itself
    pub fn moving(&self, now: Instant) -> bool { self.goes || self.arms.iter().flatten().any(|a| a.moves(now)) }
    /// the cat moves over by `to`, softer than its paws: where it is now
    pub fn slide(&mut self, to: f32, now: Instant) -> f32 {
        let dt = self.over_at.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        self.over_at = Some(now);
        self.over = if crate::draw::animations_on() { self.over + (to - self.over) * (1.0 - (-dt / 0.09).exp()) } else { to };
        self.goes = (to - self.over).abs() > 0.4;
        if !self.goes { self.over = to; }
        self.over
    }
    /// how much of the way each paw is from where it rests to its key
    pub fn reach(&self, now: Instant) -> [f32; 2] { [0, 1].map(|i| self.arms[i].map_or(0.0, |a| Arm { from: [0.0; 2], to: [1.0; 2], ..a }.at([0.0; 2], now)[0])) }
    pub fn asleep(&self, born: Instant, now: Instant) -> bool { now.saturating_duration_since(self.last.unwrap_or(born)) > SLEEPS }
    fn busy(&self, now: Instant) -> bool { self.seen.iter().filter(|t| now.saturating_duration_since(**t).as_secs_f32() < 1.0).count() >= 9 }
    /// where its paws are, how it looks
    pub fn paws(&self, home: [[f32; 2]; 2], now: Instant) -> [[f32; 2]; 2] { [0, 1].map(|i| self.arms[i].map_or(home[i], |a| a.at(home[i], now))) }
    pub fn face(&self, sleeps: bool, born: Instant, now: Instant) -> Face { if sleeps && self.asleep(born, now) { Face::Asleep } else if self.busy(now) { Face::Busy } else { Face::Awake } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face { Awake, Busy, Asleep }

/// its colours: the fur, the lines, the ears' insides and cheeks
#[derive(Clone, Copy, Debug)]
pub struct Coat { fur: Color, line: Color, pink: Color }
impl Coat {
    pub fn of(p: &Painter, id: &str) -> Coat {
        let own = |fur: Color| {
            // (its lines: whichever of near black and near white stands out on it)
            let l = 0.114 * fur.red() + 0.587 * fur.green() + 0.299 * fur.blue();
            let mut fur = fur;
            fur.set_alpha(1.0);
            let line = if l > 0.45 { c(34, 32, 40, 255) } else { c(240, 240, 246, 255) };
            Coat { fur, line, pink: lerp(fur, line, 0.35) }
        };
        match id {
            "black" => Coat { fur: c(44, 42, 50, 255), line: c(232, 232, 240, 255), pink: c(224, 138, 150, 255) },
            "ginger" => Coat { fur: c(246, 174, 98, 255), line: c(74, 42, 24, 255), pink: c(255, 214, 186, 255) },
            "grey" => Coat { fur: c(168, 173, 186, 255), line: c(36, 38, 48, 255), pink: c(240, 180, 188, 255) },
            "accent" => own(p.colors.accent),
            "text" => own(p.colors.text),
            _ => Coat { fur: c(252, 252, 254, 255), line: c(38, 36, 44, 255), pink: c(255, 176, 186, 255) },
        }
    }
}

/// where its paws rest: beside its chest, off what's in front of it (in its heights, from the middle of its foot)
pub const HOME: [[f32; 2]; 2] = [[-0.5, -0.27], [0.5, -0.27]];
/// how wide it is, in its heights: ears, sides and paws included
pub const WIDE: f32 = 1.62;

fn fill(pm: &mut PixmapMut, path: &tiny_skia::Path, col: Color) {
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}
fn line(pm: &mut PixmapMut, path: &tiny_skia::Path, col: Color, w: f32) {
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.stroke_path(path, &paint, &Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, Transform::identity(), None);
}

/// the cat without its paws: its foot's middle at (x, y), `h` tall (px), leaning `lean` (-1 to 1)
pub fn body(pm: &mut PixmapMut, (x, y): (f32, f32), h: f32, coat: &Coat, face: Face, lean: f32) {
    let q = |a: f32, b: f32| (x + (a - lean * 0.12 * b) * h, y + b * h);
    let pen = (0.05 * h).max(1.0);
    let mut pb = PathBuilder::new();
    let to = |pb: &mut PathBuilder, a: (f32, f32)| { let p = q(a.0, a.1); pb.line_to(p.0, p.1); };
    let by = |pb: &mut PathBuilder, a: (f32, f32), b: (f32, f32), d: (f32, f32)| { let (a, b, d) = (q(a.0, a.1), q(b.0, b.1), q(d.0, d.1)); pb.cubic_to(a.0, a.1, b.0, b.1, d.0, d.1); };
    let s = q(-0.72, 0.0);
    pb.move_to(s.0, s.1);
    by(&mut pb, (-0.74, -0.26), (-0.62, -0.42), (-0.52, -0.58));
    // (the ears: a little round at the tip)
    to(&mut pb, (-0.475, -0.88));
    by(&mut pb, (-0.465, -0.955), (-0.42, -0.965), (-0.37, -0.925));
    to(&mut pb, (-0.2, -0.79));
    by(&mut pb, (-0.07, -0.815), (0.07, -0.815), (0.2, -0.79));
    to(&mut pb, (0.37, -0.925));
    by(&mut pb, (0.42, -0.965), (0.465, -0.955), (0.475, -0.88));
    to(&mut pb, (0.52, -0.58));
    by(&mut pb, (0.62, -0.42), (0.74, -0.26), (0.72, 0.0));
    pb.close();
    let Some(path) = pb.finish() else { return };
    fill(pm, &path, coat.fur);
    for side in [-1.0f32, 1.0] {
        let mut pb = PathBuilder::new();
        let a = q(side * 0.425, -0.84); pb.move_to(a.0, a.1);
        let a = q(side * 0.44, -0.67); pb.line_to(a.0, a.1);
        let a = q(side * 0.29, -0.755); pb.line_to(a.0, a.1);
        pb.close();
        if let Some(e) = pb.finish() { fill(pm, &e, coat.pink); }
        // (its cheeks: too small to be seen on a bar)
        if h > 40.0 {
            let a = q(side * 0.335, -0.375);
            let mut blush = coat.pink; blush.set_alpha(0.7);
            if let Some(o) = tiny_skia::Rect::from_xywh(a.0 - 0.06 * h, a.1 - 0.032 * h, 0.12 * h, 0.064 * h).and_then(PathBuilder::from_oval) { fill(pm, &o, blush); }
        }
    }
    line(pm, &path, coat.line, pen);
    // its eyes and mouth
    let thin = (0.045 * h).max(1.0);
    for side in [-1.0f32, 1.0] {
        let mut pb = PathBuilder::new();
        match face {
            Face::Awake => {
                let r = (0.05 * h).max(1.1);
                let a = q(side * 0.22, -0.5);
                if let Some(o) = PathBuilder::from_circle(a.0, a.1, r) { fill(pm, &o, coat.line); }
                continue;
            }
            // (> <)
            Face::Busy => for (k, (a, b)) in [(0.28, -0.56), (0.17, -0.5), (0.28, -0.44)].into_iter().enumerate() { let a = q(side * a, b); if k == 0 { pb.move_to(a.0, a.1) } else { pb.line_to(a.0, a.1) } },
            Face::Asleep => { let (a, m, b) = (q(side * 0.29, -0.5), q(side * 0.22, -0.43), q(side * 0.15, -0.5)); pb.move_to(a.0, a.1); pb.quad_to(m.0, m.1, b.0, b.1); }
        }
        if let Some(e) = pb.finish() { line(pm, &e, coat.line, thin); }
    }
    if face == Face::Busy {
        // (its mouth open)
        let a = q(0.0, -0.36);
        if let Some(o) = tiny_skia::Rect::from_xywh(a.0 - 0.07 * h, a.1 - 0.055 * h, 0.14 * h, 0.13 * h).and_then(PathBuilder::from_oval) { fill(pm, &o, coat.line); }
    } else {
        let mut pb = PathBuilder::new();
        let (a, b, m, d, e) = (q(-0.11, -0.41), q(-0.055, -0.33), q(0.0, -0.41), q(0.055, -0.33), q(0.11, -0.41));
        pb.move_to(a.0, a.1); pb.quad_to(b.0, b.1, m.0, m.1); pb.quad_to(d.0, d.1, e.0, e.1);
        if let Some(l) = pb.finish() { line(pm, &l, coat.line, thin); }
    }
}

/// how tall a cat has the thickest arms
const ARMS: f32 = 84.0;
/// one arm over it: from its shoulder to its paw at `paw` (px); `size`: the real pixels of one
pub fn arm(pm: &mut PixmapMut, (x, y): (f32, f32), h: f32, coat: &Coat, side: usize, paw: [f32; 2], size: f32) {
    let way = if side == 0 { -1.0 } else { 1.0 };
    let (sx, sy) = (x + way * 0.5 * h, y - 0.13 * h);
    let pen = (0.05 * h).max(1.0);
    // (a big cat's paws no bigger than a key can do with)
    let thick = 0.2 * h.min(ARMS * size);
    // (bent a little outwards)
    let (mx, my) = ((sx + paw[0]) / 2.0 + way * 0.05 * h, (sy + paw[1]) / 2.0 - 0.03 * h);
    let mut pb = PathBuilder::new();
    pb.move_to(sx, sy);
    pb.quad_to(mx, my, paw[0], paw[1]);
    let Some(path) = pb.finish() else { return };
    let Some(end) = PathBuilder::from_circle(paw[0], paw[1], thick * 0.6) else { return };
    line(pm, &path, coat.line, thick + pen);
    line(pm, &end, coat.line, pen * 1.6);
    line(pm, &path, coat.fur, thick - pen);
    fill(pm, &end, coat.fur);
    // (its shoulder grows out of its side: no line across it there)
    if let Some(o) = PathBuilder::from_circle(sx - way * 0.05 * h, sy + 0.01 * h, thick * 0.42) { fill(pm, &o, coat.fur); }
    if h > 40.0 {
        // (its toes)
        let h = h.min(ARMS * size);
        for dx in [-0.035f32, 0.035] {
            let mut pb = PathBuilder::new();
            pb.move_to(paw[0] + dx * h, paw[1] + thick * 0.22);
            pb.line_to(paw[0] + dx * h, paw[1] + thick * 0.45);
            if let Some(l) = pb.finish() { line(pm, &l, coat.line, (0.03 * h).max(1.0)); }
        }
    }
}

/// "z", asleep: beside its head
pub fn zs(p: &mut Painter, pm: &mut PixmapMut, (x, y): (f32, f32), h: f32, col: Color) {
    for (dx, dy, px, a) in [(0.56, -0.74, 0.22, 0.9), (0.7, -0.93, 0.16, 0.6)] { let mut k = col; k.set_alpha(k.alpha() * a); p.text_k(pm, "z", x + dx * h, y + dy * h, (px * h).max(6.0), k, 5); }
}

// ── on the bar ──

thread_local! {
    /// the real one on the bar, and whether its next picture is on its way already
    static REAL: RefCell<(Real, bool)> = RefCell::new(Default::default());
    static BAR: RefCell<(Cat, Option<Feed>, Option<Instant>)> = const { RefCell::new((Cat { arms: [None; 2], next: 0, seen: VecDeque::new(), last: None, over: 0.0, over_at: None, goes: false }, None, None)) };
}

/// what the module's settings say
fn word<'a>(v: &'a Value, k: &str, d: &'a str) -> &'a str { v["bar"]["cat"][k].as_str().unwrap_or(d) }

/// which real cat the bar's is (None: the one drawn here)
pub fn kind() -> Option<Kind> { Kind::of(word(&crate::settings::current(), "kind", BAR_KIND)) }
/// the real one's picture let go of
pub fn forget() { REAL.with(|r| r.borrow_mut().0 = Real::default()); }
pub fn waits() -> bool { REAL.with(|r| r.borrow().1) }
pub fn set_waits(on: bool) { REAL.with(|r| r.borrow_mut().1 = on); }

/// its keys told while it's shown somewhere (`on`), and only then
pub fn listen(on: bool, tx: &calloop::channel::Sender<Msg>) {
    BAR.with(|b| {
        let mut b = b.borrow_mut();
        if on == b.1.is_some() { return; }
        b.0.release(None, Instant::now());
        REAL.with(|r| r.borrow_mut().0.release(None, Instant::now()));
        b.1 = on.then(|| keyfeed::typing(tx.clone()));
        if on { b.2 = Some(Instant::now()); }
    });
}
/// where the bar's paws land: on what's in front of it, or its table
fn hits(i: usize) -> [f32; 2] { [if i == 0 { -0.34 } else { 0.34 }, -0.07] }
/// a key was pressed or let go. Bedrock doesn't say which, so its paws take turns
pub fn heard(m: Msg) {
    let now = Instant::now();
    if let Some(kind) = kind() {
        // (told which on some desktops: it isn't used)
        REAL.with(|r| { let r = &mut r.borrow_mut().0; match m { Msg::Key(k, true) => r.some_key(kind, k, now), Msg::Key(k, false) => r.release(Some(k), now), _ => r.release(None, now) } });
        return;
    }
    BAR.with(|b| match m {
        Msg::Key(k, true) => b.borrow_mut().0.press(k, None, hits, HOME, now),
        // (a key let go may be another than the last one pressed: the last paw stays with its own)
        Msg::Key(k, false) => b.borrow_mut().0.release(Some(k), now),
        _ => b.borrow_mut().0.release(None, now),
    });
}
/// clicked: both paws at once
pub fn poked() {
    let now = Instant::now();
    if let Some(kind) = kind() { REAL.with(|r| r.borrow_mut().0.both(kind, now)); return; }
    BAR.with(|b| { let c = &mut b.borrow_mut().0; for i in [0, 1] { c.press(u32::MAX, Some(i), hits, HOME, now); } c.release(Some(u32::MAX), now); });
}
pub fn moving() -> bool {
    if let Some(kind) = kind() { return REAL.with(|r| r.borrow().0.moving(kind, Instant::now())); }
    BAR.with(|b| b.borrow().0.moving(Instant::now()))
}
/// what's drawn of it now, as a number: the same number, the same picture
pub fn stamp() -> u64 {
    let now = Instant::now();
    if let Some(kind) = kind() { return REAL.with(|r| r.borrow().0.stamp(kind, now)); }
    BAR.with(|b| {
        let b = b.borrow();
        let paws = b.0.paws(HOME, now);
        let n = |v: f32| ((v + 2.0) * 200.0) as u64 & 0xfff;
        paws.iter().flatten().fold(b.0.face(true, b.2.unwrap_or(now), now) as u64, |a, v| a << 12 | n(*v))
    })
}

/// the module: `mh` tall (px), from `x`; how wide it is. Drawn apart from the rest of the bar when
/// it's being recorded (digitfade), so a key pressed redraws its own box and nothing else
pub fn module(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, mid: f32, s: f32, mh: f32, still: bool) -> f32 {
    let v = crate::settings::current();
    if let Some(kind) = Kind::of(word(&v, "kind", BAR_KIND)) {
        let h = (mh * 0.96).min(38.0 * s);
        let wide = (h / catreal::TALL).round();
        let w = wide + 8.0 * s;
        let Some(pm) = pm else { return w };
        let draw = move |pm: &mut PixmapMut, _: &[f32]| REAL.with(|r| catreal::draw(pm, kind, &mut r.borrow_mut().0, (x + (w - wide) / 2.0, mid - h / 2.0), wide, Instant::now(), still));
        if crate::digitfade::recording() { crate::digitfade::note_vis(std::rc::Rc::new(draw), (x - s, mid - mh / 2.0 - 3.0 * s, x + w + s, mid + mh / 2.0 + 3.0 * s)); } else { draw(pm, &[]); }
        return w;
    }
    // (as tall as the bar's modules, and no taller than it needs to be)
    let h = (mh * 0.92).min(34.0 * s);
    let w = h * WIDE + 8.0 * s;
    let Some(pm) = pm else { return w };
    let (cx, foot) = (x + w / 2.0, mid + h * 0.47);
    let coat = Coat::of(p, word(&v, "fur", "white"));
    let (front, sleeps) = (word(&v, "front", "keyboard").to_string(), v["bar"]["cat"]["sleeps"].as_bool() != Some(false));
    let (dim, accent, text) = (p.colors.dim, p.colors.accent, p.colors.text);
    let zcol = text;
    // (the letters are laid out now: drawing it later has no painter)
    let mut z = tiny_skia::Pixmap::new((w.ceil() as u32).max(1), (mh.ceil() as u32 + 4).max(1));
    if let Some(z) = &mut z { zs(p, &mut z.as_mut(), (w / 2.0, mh / 2.0 + 2.0 + h * 0.47), h, zcol); }
    let draw = move |pm: &mut PixmapMut, _: &[f32]| {
        let now = Instant::now();
        let (paws, face) = if still { ([hits(0), HOME[1]], Face::Awake) } else { BAR.with(|b| { let b = b.borrow(); (b.0.paws(HOME, now), b.0.face(sleeps, b.2.unwrap_or(now), now)) }) };
        body(pm, (cx, foot), h, &coat, face, 0.0);
        prop(pm, &front, (cx, foot), h, dim, accent, text);
        for (i, q) in paws.iter().enumerate() { arm(pm, (cx, foot), h, &coat, i, [cx + q[0] * h, foot + (q[1] - if front == "drums" { 0.13 } else { 0.0 }) * h], s); }
        if face == Face::Asleep { if let Some(z) = &z { pm.draw_pixmap(x.round() as i32, (mid - mh / 2.0 - 2.0).round() as i32, z.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None); } }
    };
    if crate::digitfade::recording() { crate::digitfade::note_vis(std::rc::Rc::new(draw), (x - s, mid - mh / 2.0 - 3.0 * s, x + w + s, mid + mh / 2.0 + 3.0 * s)); } else { draw(pm, &[]); }
    w
}

/// what it taps on: a small keyboard, two drums, or the table's edge
fn prop(pm: &mut PixmapMut, what: &str, (x, y): (f32, f32), h: f32, dim: Color, accent: Color, text: Color) {
    let mut card = lerp(dim, text, 0.25); card.set_alpha(1.0);
    match what {
        "none" => {}
        "drums" => for side in [-1.0f32, 1.0] {
            let cx = x + side * 0.34 * h;
            let mut pb = PathBuilder::new();
            pb.move_to(cx - 0.25 * h, y - 0.17 * h); pb.line_to(cx + 0.25 * h, y - 0.17 * h); pb.line_to(cx + 0.19 * h, y + 0.05 * h); pb.line_to(cx - 0.19 * h, y + 0.05 * h); pb.close();
            if let Some(q) = pb.finish() { fill(pm, &q, accent); }
            Painter::pill_plain(pm, cx - 0.28 * h, y - 0.21 * h, 0.56 * h, 0.09 * h, 0.045 * h, card);
        },
        _ => {
            Painter::pill_plain(pm, x - 0.7 * h, y - 0.1 * h, 1.4 * h, 0.16 * h, 0.05 * h, card);
            let mut key = accent; key.set_alpha(1.0);
            let n = 9;
            let (kw, gap) = (1.26 * h / n as f32, 0.035 * h);
            for i in 0..n { Painter::pill_plain(pm, x - 0.63 * h + i as f32 * kw + gap / 2.0, y - 0.06 * h, kw - gap, 0.08 * h, 0.02 * h, key); }
        }
    }
}
/// its head alone, one colour, as big as an icon (the module's own, in Settings)
pub fn icon(pm: &mut PixmapMut, cx: f32, cy: f32, px: f32, col: Color) {
    let q = |a: f32, b: f32| (cx + a * px, cy + b * px);
    let mut pb = PathBuilder::new();
    let ear = [(-0.40, 0.02), (-0.37, -0.38), (-0.12, -0.22), (0.12, -0.22), (0.37, -0.38), (0.40, 0.02)];
    for (i, a) in ear.iter().enumerate() { let a = q(a.0, a.1); if i == 0 { pb.move_to(a.0, a.1) } else { pb.line_to(a.0, a.1) } }
    let (a, b, d) = (q(0.44, 0.40), q(-0.44, 0.40), q(-0.40, 0.02));
    pb.cubic_to(a.0, a.1, b.0, b.1, d.0, d.1);
    pb.close();
    if let Some(l) = pb.finish() { line(pm, &l, col, (0.085 * px).max(1.0)); }
    for side in [-1.0f32, 1.0] { let a = q(side * 0.16, 0.02); if let Some(o) = PathBuilder::from_circle(a.0, a.1, (0.055 * px).max(0.9)) { fill(pm, &o, col); } }
}
/// why it can't hear any key here, for its settings
pub fn deaf() -> bool { BAR.with(|b| b.borrow().1.is_some()) && keyfeed::SOURCE.load(std::sync::atomic::Ordering::Relaxed) == 3 }

#[cfg(test)]
mod tests {
    use super::*;
    fn at(t: Instant, ms: u64) -> Instant { t + Duration::from_millis(ms) }

    #[test]
    fn the_paws_take_turns_and_come_to_rest() {
        let (mut q, t) = (Cat::default(), Instant::now());
        assert!(!q.moving(t));
        q.press(200, None, hits, HOME, t);
        let p = q.paws(HOME, at(t, 60));
        let same = |a: [[f32; 2]; 2], b: [[f32; 2]; 2]| assert!(a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 0.001), "{a:?} {b:?}");
        same(p, [hits(0), HOME[1]]);
        // (the next key the other paw, though the first is still held)
        q.press(201, None, hits, HOME, at(t, 100));
        let p = q.paws(HOME, at(t, 400));
        same(p, [HOME[0], hits(1)]);
        q.release(Some(201), at(t, 410));
        assert!(q.moving(at(t, 420)) && !q.moving(at(t, 700)));
        same(q.paws(HOME, at(t, 700)), HOME);
        // (down for a moment at least, however short the press)
        q.press(202, None, hits, HOME, at(t, 1000)); q.release(Some(202), at(t, 1002));
        same(q.paws(HOME, at(t, 1060)), [hits(0), HOME[1]]);
        assert!(q.asleep(t, at(t, 1000 + 61_000)) && !q.asleep(t, at(t, 59_000)));
    }

    /// what it looks like (MONOLITH_CAT_PIC=file: kept as a picture)
    #[test]
    fn it_stays_in_its_own_box() {
        let mut p = Painter::new();
        let mut all = tiny_skia::Pixmap::new(1200, 860).unwrap();
        all.fill(c(40, 44, 60, 255));
        for (i, fur) in FURS.iter().enumerate() { for (j, face) in [Face::Awake, Face::Busy, Face::Asleep].into_iter().enumerate() {
            for (h, bx) in [(120.0f32, 10.0 + i as f32 * 198.0), (28.0, 10.0 + i as f32 * 198.0)] {
                let mut pm = tiny_skia::Pixmap::new((h * WIDE + 8.0).ceil() as u32 + 20, (h * 1.1) as u32 + 24).unwrap();
                let foot = (pm.width() as f32 / 2.0, h + 14.0);
                let coat = Coat::of(&p, fur.0);
                body(&mut pm.as_mut(), foot, h, &coat, face, 0.0);
                prop(&mut pm.as_mut(), ["keyboard", "drums", "none"][j], foot, h, p.colors.dim, p.colors.accent, p.colors.text);
                let paws = [hits(0), if j == 1 { hits(1) } else { HOME[1] }];
                for (k, q) in paws.iter().enumerate() { arm(&mut pm.as_mut(), foot, h, &coat, k, [foot.0 + q[0] * h, foot.1 + (q[1] - if j == 1 { 0.13 } else { 0.0 }) * h], 1.0); }
                let ink = |x: u32, y: u32| pm.pixel(x, y).is_some_and(|c| c.alpha() > 8);
                for y in 0..pm.height() { for x in (0..8).chain(pm.width() - 8..pm.width()) { assert!(!ink(x, y), "{fur:?} {face:?} {h}: ink at {x},{y}"); } }
                if face == Face::Asleep { zs(&mut p, &mut pm.as_mut(), foot, h, coat.fur); }
                let by = if h > 40.0 { 10.0 + j as f32 * 170.0 } else { 560.0 + j as f32 * 60.0 };
                all.draw_pixmap(bx as i32, by as i32, pm.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
            }
        } icon(&mut all.as_mut(), 40.0 + i as f32 * 60.0, 800.0, 17.0 * (i + 1) as f32 / 1.5, c(230, 230, 240, 255)); }
        if let Ok(f) = std::env::var("MONOLITH_CAT_PIC") { for q in all.data_mut().chunks_exact_mut(4) { q.swap(0, 2); } all.save_png(f).unwrap(); }
    }
}
