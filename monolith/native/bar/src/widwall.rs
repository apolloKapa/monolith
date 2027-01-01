//! Adding widgets: the desktop steps back and is a screen on a wall. Every kind of widget is a card
//! in your hand under it; the raised card's looks hang on pins either side of the screen. A card or
//! a look is dragged onto the small screen (it catches on the lines there), or clicked for a free
//! place. widedit.rs keeps what's picked and held; this draws it.
//! Everything on the wall is a picture of its own laid at a place, an angle and a size (`Obj`):
//! what changed since the last frame is laid again, the rest stays.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::*;
use crate::draw::spring;

/// where things are for a screen of this size
#[derive(Clone, Copy, Debug)]
pub struct Room {
    /// the small screen: its box, and how much smaller it is
    pub small: [f32; 4],
    pub k: f32,
    /// a card, how many the hand holds, the angle from one to the next and the hand's radius
    pub card: (f32, f32),
    pub seats: usize,
    step: f32,
    radius: f32,
    /// the pins' cells on each side: columns, rows, one's size; where they begin
    cols: usize,
    rows: usize,
    cell: (f32, f32),
    top: f32,
    lh: f32,
    lw: f32,
}
/// the toolbar and its line are over this
const HEAD: f32 = 116.0;
const BEZEL: f32 = 14.0;
/// room round a card's or a pin's picture, for its shadow
const EDGE: f32 = 18.0;

impl Room {
    pub fn of(lw: f32, lh: f32) -> Room {
        let ch = (lh * 0.22).clamp(150.0, 320.0).round();
        let cw = (ch * 0.69).round();
        let room = (lh - HEAD - 1.24 * ch - 2.0 * BEZEL - 14.0).max(120.0);
        // (as large as fits between the toolbar and a raised card, the owner: "still too small";
        // it stopped at 0.54 of the screen with room to spare. On a narrow screen the looks beside
        // it keep 190 px a side)
        let k = (room / lh).min(0.66).min(((lw - 2.0 * (190.0 + BEZEL + 40.0)) / lw).max(0.4));
        let (w, h) = ((lw * k).round(), (lh * k).round());
        let small = [((lw - w) / 2.0).round(), HEAD + BEZEL, w, h];
        let radius = ch * 5.2;
        let step = 0.62 * cw / radius;
        let seats = (((lw - 2.0 * SIDE).max(cw) / (0.64 * cw)) as usize).clamp(3, 11);
        let seats = if seats % 2 == 0 { seats - 1 } else { seats };
        let side = small[0] - BEZEL - 40.0;
        let cols = ((side / 118.0) as usize).clamp(1, 2);
        let cell_w = (side / cols as f32).min(290.0);
        let top = HEAD + 30.0;
        let deep = lh - (ch + 24.0).max(FOOT) - top;
        let rows = ((deep / (cell_w * 0.62 + 52.0)) as usize).clamp(1, 5);
        let cell = (cell_w, (deep / rows as f32).min(cell_w * 0.62 + 66.0));
        Room { small, k, card: (cw, ch), seats, step, radius, cols, rows, cell, top, lh, lw }
    }
    /// a place on the wall as one on the desktop
    pub fn desk(&self, x: f32, y: f32) -> (f32, f32) { ((x - self.small[0]) / self.k, (y - self.small[1]) / self.k) }
    pub fn holds(&self, x: f32, y: f32) -> bool { let s = self.small; x >= s[0] && x <= s[0] + s[2] && y >= s[1] && y <= s[1] + s[3] }
    /// a box on the desktop as it is on the small screen
    fn onto(&self, b: [f32; 4]) -> [f32; 4] { [self.small[0] + b[0] * self.k, self.small[1] + b[1] * self.k, b[2] * self.k, b[3] * self.k] }
    /// a card's middle and angle, `slot` cards from the hand's middle
    fn seat(&self, slot: f32) -> (f32, f32, f32) {
        let a = slot * self.step;
        let cy = self.lh - 0.36 * self.card.1 + self.radius;
        (self.lw / 2.0 + self.radius * a.sin(), cy - self.radius * a.cos(), a.to_degrees())
    }
    /// a pin's place: the j-th of n on this page. Half of them on each side
    fn pin(&self, j: usize, n: usize) -> (f32, f32) {
        let left = n.div_ceil(2);
        let (at, on, side) = if j < left { (j, left, 0) } else { (j - left, n - left, 1) };
        let (row, col) = (at / self.cols, at % self.cols);
        // (a last one on its own in a row: in the middle of it)
        let alone = self.cols == 2 && on % 2 == 1 && at == on - 1;
        let edge = self.small[0] - BEZEL;
        let mid = if side == 0 { edge / 2.0 } else { self.small[0] + self.small[2] + BEZEL + (self.lw - self.small[0] - self.small[2] - BEZEL) / 2.0 };
        let dx = if alone || self.cols == 1 { 0.0 } else { (col as f32 - 0.5) * self.cell.0 };
        (mid + dx, self.top + 34.0 + row as f32 * self.cell.1 + if col == 1 && !alone { 8.0 } else { 0.0 })
    }
    pub fn page(&self) -> usize { self.cols * self.rows * 2 }
}
/// what the groups' column and the deck take beside the hand
const SIDE: f32 = 196.0;
/// how high the groups' column is
const FOOT: f32 = 334.0;

/// a kind's looks of a style, in their groups' order, the ones drawn here
pub fn looks(kind: &str, style: &str) -> Vec<(&'static str, &'static str)> {
    wspec::face_groups(kind).into_iter().flat_map(|g| g.1).filter(|f| wspec::in_style(style, f.0) && crate::widgets::drawn(kind, f.0)).collect()
}

#[derive(Clone)]
enum Look { Pic(Arc<Pixmap>), Fill([f32; 2], u32) }
/// something on the wall: its picture, its middle (on the screen), its angle, size and how solid;
/// the box it's cut off at (a widget at the small screen's edge)
#[derive(Clone)]
struct Obj { key: u64, look: Look, x: f32, y: f32, a: f32, k: f32, o: f32, cut: Option<[f32; 4]> }
impl Obj {
    fn same(&self, b: &Obj) -> bool {
        self.key == b.key && self.x == b.x && self.y == b.y && self.a == b.a && self.k == b.k && self.o == b.o && self.cut == b.cut
            && match (&self.look, &b.look) { (Look::Pic(p), Look::Pic(q)) => Arc::ptr_eq(p, q), (Look::Fill(p, c), Look::Fill(q, d)) => p == q && c == d, _ => false }
    }
    fn size(&self, s: f32) -> (f32, f32) { match &self.look { Look::Pic(p) => (p.width() as f32, p.height() as f32), Look::Fill(z, _) => ((z[0] * s).max(1.0), (z[1] * s).max(1.0)) } }
    /// what it covers (px)
    fn rect(&self, s: f32) -> [i32; 4] {
        if self.o <= 0.003 { return [0; 4]; }
        let (w, h) = self.size(s);
        let (c, i) = (self.a.to_radians().cos().abs(), self.a.to_radians().sin().abs());
        let (hw, hh) = ((w * c + h * i) * self.k / 2.0 + 1.5, (w * i + h * c) * self.k / 2.0 + 1.5);
        let (x0, y0) = ((self.x * s - hw).floor() as i32, (self.y * s - hh).floor() as i32);
        let (x1, y1) = ((self.x * s + hw).ceil() as i32, (self.y * s + hh).ceil() as i32);
        let Some(c) = self.cut.map(|c| [(c[0] * s).round() as i32, (c[1] * s).round() as i32, ((c[0] + c[2]) * s).round() as i32, ((c[1] + c[3]) * s).round() as i32]) else { return [x0, y0, x1 - x0, y1 - y0] };
        let (x0, y0, x1, y1) = (x0.max(c[0]), y0.max(c[1]), x1.min(c[2]), y1.min(c[3]));
        if x0 >= x1 || y0 >= y1 { [0; 4] } else { [x0, y0, x1 - x0, y1 - y0] }
    }
    /// laid over rows of the screen (`w` px wide, the first the screen's `row0`), inside `clip`
    fn lay(&self, out: &mut [u8], w: i32, row0: i32, clip: [i32; 4], s: f32) {
        let r = self.rect(s);
        let (x0, y0) = (r[0].max(clip[0]), r[1].max(clip[1]));
        let (x1, y1) = ((r[0] + r[2]).min(clip[0] + clip[2]), (r[1] + r[3]).min(clip[1] + clip[3]));
        if x0 >= x1 || y0 >= y1 { return; }
        let o = (self.o.clamp(0.0, 1.0) * 256.0) as u32;
        let px = match &self.look {
            Look::Fill(_, col) => {
                let (sw, sh) = self.size(s);
                let (l, t) = ((self.x * s - sw / 2.0).round() as i32, (self.y * s - sh / 2.0).round() as i32);
                let (l, t, rr, b) = (l.max(x0), t.max(y0), (l + sw.round() as i32).min(x1), (t + sh.round() as i32).min(y1));
                for y in t..b { for x in l..rr { let i = (((y - row0) * w + x) * 4) as usize; put(&mut out[i..i + 4], fade(*col, o)); } }
                return;
            }
            Look::Pic(p) => p,
        };
        let (sw, sh) = (px.width() as i32, px.height() as i32);
        let d: &[u8] = px.data();
        if self.a == 0.0 && self.k == 1.0 {
            // (as it is: its rows, at a whole pixel)
            let (l, t) = ((self.x * s - sw as f32 / 2.0).round() as i32, (self.y * s - sh as f32 / 2.0).round() as i32);
            let (x0, y0, x1, y1) = (x0.max(l), y0.max(t), x1.min(l + sw), y1.min(t + sh));
            if x0 >= x1 { return; }
            for y in y0..y1 {
                let from = (((y - t) * sw + x0 - l) * 4) as usize;
                let to = (((y - row0) * w + x0) * 4) as usize;
                let n = ((x1 - x0) * 4) as usize;
                for (a, b) in out[to..to + n].chunks_exact_mut(4).zip(d[from..from + n].chunks_exact(4)) { put(a, fade_if(get(b), o)); }
            }
            return;
        }
        if sw < 2 || sh < 2 || self.k <= 0.001 { return; }
        // (turned or sized: each pixel from the four round where it comes from)
        let (co, si) = (self.a.to_radians().cos() / self.k, self.a.to_radians().sin() / self.k);
        let (mx, my) = (sw as f32 / 2.0, sh as f32 / 2.0);
        const ONE: f32 = 65536.0;
        let (du, dv) = ((co * ONE) as i32, (-si * ONE) as i32);
        // (in whole numbers: past 256 px an f32 has no room for the "- 2", so the last row and column
        // counted as inside, and the four pixels round one there reached past the picture's end: the shell went down)
        let (tu, tv) = ((sw as i64 - 1) * 65536 - 2, (sh as i64 - 1) * 65536 - 2);
        for y in y0..y1 {
            let fy = y as f32 + 0.5 - self.y * s;
            let fx = x0 as f32 + 0.5 - self.x * s;
            let (u0, v0) = (((fx * co + fy * si + mx - 0.5) * ONE) as i64, ((-fx * si + fy * co + my - 0.5) * ONE) as i64);
            // (the part of the row that's on the picture)
            let (mut a, mut b) = (0i64, (x1 - x0) as i64);
            for (p, dp, top) in [(u0, du as i64, tu), (v0, dv as i64, tv)] {
                if dp == 0 { if p < 0 || p > top { b = 0; } continue; }
                let (q0, q1) = (-p, top - p);
                let (lo, hi) = if dp > 0 { (q0.div_euclid(dp) + (q0.rem_euclid(dp) != 0) as i64, q1.div_euclid(dp)) } else { let (e, f) = (-q1, -q0); let n = -dp; (e.div_euclid(n) + (e.rem_euclid(n) != 0) as i64, f.div_euclid(n)) };
                a = a.max(lo); b = b.min(hi + 1);
            }
            if a >= b { continue; }
            let (mut u, mut v) = ((u0 + a * du as i64) as i32, (v0 + a * dv as i64) as i32);
            let i = (((y - row0) * w + x0) as i64 + a) as usize * 4;
            for q in out[i..i + (b - a) as usize * 4].chunks_exact_mut(4) {
                let at = ((v >> 16) * sw + (u >> 16)) as usize * 4;
                let (p, n) = (&d[at..at + 8], &d[at + sw as usize * 4..at + sw as usize * 4 + 8]);
                let (fu, fv) = ((u as u32 >> 8) & 255, (v as u32 >> 8) & 255);
                put(q, fade_if(four([get(&p[..4]), get(&p[4..]), get(&n[..4]), get(&n[4..])], fu, fv), o));
                u += du; v += dv;
            }
        }
    }
}
#[inline(always)]
fn get(b: &[u8]) -> u32 { u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) }
#[inline(always)]
fn put(d: &mut [u8], p: u32) { if p >> 24 == 255 { d.copy_from_slice(&p.to_ne_bytes()); } else if p != 0 { let v = over(p, get(d)); d.copy_from_slice(&v.to_ne_bytes()); } }
#[inline(always)]
fn fade_if(p: u32, o: u32) -> u32 { if o >= 256 { p } else { fade(p, o) } }
/// four pixels by how near each is (256ths across and down): their four parts in one number at once
#[inline(always)]
fn four(p: [u32; 4], fu: u32, fv: u32) -> u32 {
    if p[0] == p[1] && p[0] == p[2] && p[0] == p[3] { return p[0]; }
    const M: u64 = 0x00ff_00ff_00ff_00ff;
    let wide = |v: u32| (v as u64 | (v as u64) << 24) & M;
    let d = (fu * fv) >> 8;
    let (b, c) = (fu - d, fv - d);
    let r = ((wide(p[0]) * (256 - b - c - d) as u64 + wide(p[1]) * b as u64 + wide(p[2]) * c as u64 + wide(p[3]) * d as u64) >> 8) & M;
    (r | r >> 24) as u32
}
pub fn packed(c: Color) -> u32 { let p = c.premultiply().to_color_u8(); u32::from_ne_bytes([p.red(), p.green(), p.blue(), p.alpha()]) }

/// what the widgets' pictures show, kept for the helpers
struct Snap { sys: crate::widgets::Sys, weather: Option<crate::desk::Weather>, feed: Vec<crate::notify::Note>, media: crate::widgets::Media, art: Option<Pixmap>, avatar: Option<Pixmap>, lyrics: Option<(crate::lyrics::Lyrics, Option<usize>)>, levels: Vec<f32>, notes: usize, volume: f32 }
impl Snap {
    fn of(c: &crate::widgets::Ctx) -> Snap {
        Snap { sys: c.sys, weather: c.weather.cloned(), feed: c.feed.to_vec(), media: c.media.clone(), art: c.art.cloned(), avatar: c.avatar.cloned(), lyrics: c.lyrics.map(|(l, i)| (l.clone(), i)), levels: c.levels.to_vec(), notes: c.notes, volume: c.volume }
    }
    fn ctx(&self) -> crate::widgets::Ctx<'_> {
        crate::widgets::Ctx { fp: Default::default(), sys: self.sys, weather: self.weather.as_ref(), feed: &self.feed, editing: true, frost: false, media: &self.media, art: self.art.as_ref(), hover: None, notes: self.notes, volume: self.volume, avatar: self.avatar.as_ref(), lyrics: self.lyrics.as_ref().map(|(l, i)| (l, *i)), levels: &self.levels, hold: None }
    }
}
/// a picture to make: how big, and what draws it (none: it's the whole picture given back)
type Draw = Box<dyn FnOnce(&mut Painter, &crate::widgets::Ctx) -> Option<Pixmap> + Send>;
#[derive(Default)]
struct Jobs { todo: std::collections::VecDeque<(String, Arc<Snap>, Draw)>, done: Vec<(String, Option<Pixmap>)>, stop: bool }
/// the helpers: two threads with a painter each that make the pictures while the wall is up, so
/// drawing one never holds a frame
struct Makers { jobs: Arc<(Mutex<Jobs>, std::sync::Condvar)>, asked: std::collections::HashSet<String>, snap: Arc<Snap> }
impl Makers {
    fn new(snap: Snap) -> Makers {
        let jobs: Arc<(Mutex<Jobs>, std::sync::Condvar)> = Default::default();
        let accent = crate::draw::AERO_ACCENT.with(|a| a.get());
        for _ in 0..2 {
            let j = jobs.clone();
            std::thread::spawn(move || {
                let mut p: Option<Painter> = None;
                crate::draw::AERO_ACCENT.with(|a| a.set(accent));
                loop {
                    let (key, snap, draw) = {
                        let mut g = j.0.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if g.stop { return; }
                            if let Some(x) = g.todo.pop_front() { break x; }
                            g = j.1.wait(g).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let p = p.get_or_insert_with(Painter::new);
                    // (one that fails is one that isn't there: the wall stays)
                    let px = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(p, &snap.ctx()))).unwrap_or(None);
                    j.0.lock().unwrap_or_else(|e| e.into_inner()).done.push((key, px));
                }
            });
        }
        Makers { jobs, asked: Default::default(), snap: Arc::new(snap) }
    }
    fn ask(&mut self, key: &str, draw: Draw) {
        if !self.asked.insert(key.to_string()) { return; }
        self.jobs.0.lock().unwrap_or_else(|e| e.into_inner()).todo.push_back((key.to_string(), self.snap.clone(), draw));
        self.jobs.1.notify_one();
    }
    fn take(&mut self) -> Vec<(String, Option<Pixmap>)> { std::mem::take(&mut self.jobs.0.lock().unwrap_or_else(|e| e.into_inner()).done) }
    /// the small screen's widgets still waiting: not wanted any more (those that are, are asked for again)
    fn drop_minis(&mut self) {
        let mut g = self.jobs.0.lock().unwrap_or_else(|e| e.into_inner());
        let asked = &mut self.asked;
        g.todo.retain(|x| { let mini = x.0.starts_with("mini "); if mini { asked.remove(&x.0); } !mini });
    }
    /// what was waited for isn't wanted any more
    fn drop_waiting(&mut self) { for x in self.jobs.0.lock().unwrap_or_else(|e| e.into_inner()).todo.drain(..) { self.asked.remove(&x.0); } }
}
impl Drop for Makers { fn drop(&mut self) { let mut g = self.jobs.0.lock().unwrap_or_else(|e| e.into_inner()); g.stop = true; g.todo.clear(); drop(g); self.jobs.1.notify_all(); } }

/// the wallpaper at the small screen's size, read on a thread
type Paper = Arc<Mutex<Option<Option<Pixmap>>>>;

pub struct Wall {
    objs: Vec<Obj>,
    px: Pixmap,
    size: (u32, u32),
    pics: HashMap<String, Arc<Pixmap>>,
    paper: Option<(String, Paper)>,
    /// the desktop's own widgets, small: by what they show
    minis: HashMap<String, Arc<Pixmap>>,
    /// the last picture of each, by its id, and the widget's size in it
    shown: HashMap<String, (Arc<Pixmap>, f32, f32)>,
    /// the wallpaper in its frame, and which one it is
    small: Option<Arc<Pixmap>>,
    papered: String,
    /// opened when; the cards dealt, the pins put up
    born: Instant,
    dealt: (usize, Instant),
    pinned: (String, Instant),
    /// the kinds raised last
    lately: Vec<&'static str>,
    /// what's falling off the wall
    falling: Vec<(Obj, Instant, f32)>,
    /// one on its way from where it was let go to its place: its id, its picture, from, when
    fly: Option<(String, Obj, [f32; 4], Instant)>,
    held: Option<(Obj, f32)>,
    last_x: (f32, Instant),
    pub zones: Vec<Zone>,
    pub moving: bool,
    /// how solid it is (0..1)
    pub a: f32,
    pal: Option<u64>,
    makers: Option<Makers>,
    /// when a picture came
    came: HashMap<String, Instant>,
    /// everything on the small screen is there; the first pictures are: it steps back
    whole: bool,
    ready: bool,
    asked_at: Instant,
}

/// a length at the animation speed, in seconds (0: animations off)
/// the same for what answers the pointer: never slower than at the usual speed
fn soon(ms: f32) -> f32 { let k = crate::draw::anim_speed(); if k > 0.0 { ms / 1000.0 / k.max(1.0) } else { 0.0 } }
fn secs(ms: f32) -> f32 { let k = crate::draw::anim_speed(); if k > 0.0 { ms / 1000.0 / k } else { 0.0 } }
/// how far along `ms` something is that began then, after `late` ms (0..1)
fn since(t: Instant, late: f32, ms: f32) -> f32 { let l = secs(ms); if l <= 0.0 { 1.0 } else { ((t.elapsed().as_secs_f32() - secs(late)) / l).clamp(0.0, 1.0) } }
fn ease(t: f32) -> f32 { 1.0 - (1.0 - t).powi(3) }
fn glide(t: f32) -> f32 { if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 } }
fn hash(v: &dyn std::fmt::Debug) -> u64 { keyed(v) }
/// a small leaning of its own, always the same for the same thing (-1..1)
fn lean(id: &str) -> f32 { ((mid(id, 7) >> 20) % 2001) as f32 / 1000.0 - 1.0 }

impl Wall {
    pub fn new(w: u32, h: u32) -> Option<Wall> {
        let now = Instant::now();
        Some(Wall { objs: Vec::new(), px: Pixmap::new(w, h)?, size: (w, h), pics: HashMap::new(), paper: None, minis: HashMap::new(), shown: HashMap::new(), small: None, papered: String::new(), born: now, dealt: (usize::MAX, now), pinned: (String::new(), now),
            falling: Vec::new(), lately: Vec::new(), fly: None, held: None, last_x: (0.0, now), zones: Vec::new(), moving: true, a: 0.0, pal: None, makers: None, came: HashMap::new(), whole: false, ready: false, asked_at: now })
    }
    pub fn data(&self) -> &[u8] { self.px.data() }

    /// a picture of `w`×`h` with room round it, drawn once
    fn pic(&mut self, key: String, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, w: f32, h: f32, f: impl FnOnce(&mut Ui)) -> Option<Arc<Pixmap>> {
        if let Some(x) = self.pics.get(&key) { return Some(x.clone()); }
        let t = Instant::now();
        let mut px = Pixmap::new(((w + 2.0 * EDGE) * s).ceil() as u32, ((h + 2.0 * EDGE) * s).ceil() as u32)?;
        f(&mut Ui { p, pm: px.as_mut(), s, ox: -EDGE, oy: -EDGE, c: pal, m, salt: 0, back: None });
        let a = Arc::new(px);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        if ms > 1.5 && crate::widedit::told() { eprintln!("wall pic {key} {ms:.1} ms"); }
        self.pics.insert(key, a.clone());
        Some(a)
    }
    /// a widget's picture on its card or pin: made by a helper, there when it's there
    fn make(&mut self, key: String, pal: Pal, s: f32, w: f32, h: f32, f: impl FnOnce(&mut Ui, &crate::widgets::Ctx) + Send + 'static) -> Option<Arc<Pixmap>> {
        if let Some(x) = self.pics.get(&key) { return Some(x.clone()); }
        self.moving = true;
        self.makers.as_mut()?.ask(&key, Box::new(move |p, ctx| {
            let mut px = Pixmap::new(((w + 2.0 * EDGE) * s).ceil() as u32, ((h + 2.0 * EDGE) * s).ceil() as u32)?;
            f(&mut Ui { p, pm: px.as_mut(), s, ox: -EDGE, oy: -EDGE, c: pal, m: &mut Motion::default(), salt: 0, back: None }, ctx);
            Some(px)
        }));
        None
    }

    /// brought up to date; the boxes (px) that changed on it
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, open: bool) -> Vec<[i32; 4]> {
        let (lw, lh) = (self.size.0 as f32 / s, self.size.1 as f32 / s);
        let room = Room::of(lw, lh);
        let col = |c: Color| packed(c);
        // (other colours: every picture again)
        let ph = hash(&[pal.accent, pal.frame, pal.text, pal.high, pal.sub].map(col));
        if self.pal != Some(ph) { self.pal = Some(ph); self.pics.clear(); self.minis.clear(); self.shown.clear(); self.paper = None; self.makers = Some(Makers::new(Snap::of(ctx))); }
        for (key, px) in self.makers.as_mut().map(Makers::take).unwrap_or_default() {
            let Some(px) = px else { continue };
            let px = Arc::new(px);
            self.came.insert(key.clone(), Instant::now());
            if key.starts_with("mini ") { self.minis.insert(key, px); } else { self.pics.insert(key, px); }
        }
        let t0 = Instant::now();
        self.moving = false;
        m.moving = false;
        // (the first pictures: the board, the wallpaper, the widgets on it; then it steps back)
        let wall = lerp(pal.frame, pal.text, 0.09);
        if !self.pics.contains_key("wall") { let z = self.size; if let Some(k) = &mut self.makers { k.ask("wall", Box::new(move |_, _| board(z, s, wall, pal))); } }
        let screen = self.screen(p, m, pal, s, e, name, &room);
        let whole = self.whole && self.pics.contains_key("wall");
        if !self.ready {
            self.moving = true;
            // (made ready while the editor's open: Add widget steps back at once)
            if !open { self.a = 0.0; self.asked_at = Instant::now(); if whole { self.moving = false; } return Vec::new(); }
            if !(whole || self.pics.contains_key("wall") && self.asked_at.elapsed().as_millis() > 700) { return Vec::new(); }
            self.ready = true;
            self.born = Instant::now();
            if crate::widedit::told() { eprintln!("wall ready after {:.0} ms", self.asked_at.elapsed().as_secs_f32() * 1000.0); }
        }
        // (stepped in again: the next time begins anew)
        if !open && self.a <= 0.003 {
            self.ready = false; self.asked_at = Instant::now(); self.zones.clear(); self.objs.clear(); self.falling.clear();
            (self.fly, self.held, self.dealt.0) = (None, None, usize::MAX);
            self.pinned.0.clear();
            m.forget(mid("wall", 0)); m.forget(mid("walla", 0));
            self.moving = false;
            return Vec::new();
        }
        // the way there and back
        let far = m.arrive(mid("wall", 0), 0.0, open as u8 as f32, 0.0, if open { 560.0 } else { 380.0 }, STANDARD);
        self.a = if open { m.arrive(mid("walla", 0), 0.0, 1.0, 0.0, 170.0, OUT_CUBIC) } else { ((far - 0.02) / 0.3).clamp(0.0, 1.0) };
        let mut next: Vec<Obj> = Vec::new();
        let one = |px: Arc<Pixmap>, key: u64, x: f32, y: f32, a: f32, k: f32, o: f32| Obj { key, look: Look::Pic(px), x, y, a, k, o, cut: None };

        // the wall: a board of holes, a little lighter in the middle
        let (w, h) = (lw, lh);
        if let Some(px) = self.pics.get("wall") { next.push(one(px.clone(), 1, w / 2.0, h / 2.0, 0.0, 1.0, 1.0)); }

        // the screen
        if let (Some(px), minis) = screen {
            let k0 = 1.0 / room.k;
            let k = k0 + (1.0 - k0) * far;
            let (sx, sy) = (room.small[0] + room.small[2] / 2.0, room.small[1] + room.small[3] / 2.0);
            let (x, y) = (w / 2.0 + (sx - w / 2.0) * far, h / 2.0 + (sy - h / 2.0) * far);
            // (there: laid pixel for pixel)
            let still = far >= 0.9995;
            let k = if still { 1.0 } else { k };
            let cut = [x - room.small[2] / 2.0 * k, y - room.small[3] / 2.0 * k, room.small[2] * k, room.small[3] * k];
            next.push(one(px, 2, x, y, 0.0, k, 1.0));
            for mut o in minis { o.x = x + (o.x - sx) * k; o.y = y + (o.y - sy) * k; o.k *= k; o.cut = Some(cut); next.push(o); }
        }
        self.zones.clear();
        if open {
            self.zones.push(Zone { r: [0.0, 0.0, lw, lh], turn: None, hit: Hit::Wall });
            self.zones.push(Zone { r: room.small, turn: None, hit: Hit::Small });
            let lit = lit_mini(e);
            for (i, g) in e.on(name) {
                let o = g.own();
                let turn = g.turn().map(|t| t.moved(room.k, room.small[0], room.small[1]));
                self.zones.push(Zone { r: room.onto(o), turn, hit: Hit::Mini(i) });
                // (the way from it to its handle and bin is still it, so they don't go as the pointer crosses)
                if lit == Some(i) { for r in way(room.onto(o)) { self.zones.push(Zone { r, turn, hit: Hit::Mini(i) }); } }
                edge_zones(&mut self.zones, i, room.onto(o), turn);
                // (the one under the pointer: its round handle and its bin, off its top right corner)
                if lit == Some(i) {
                    let (knob, bin) = knobs(room.onto(o));
                    self.zones.push(Zone { r: [knob.0 - 13.0, knob.1 - 13.0, 26.0, 26.0], turn, hit: Hit::Twist(i) });
                    self.zones.push(Zone { r: [bin.0 - 13.0, bin.1 - 13.0, 26.0, 26.0], turn, hit: Hit::Remove(i) });
                }
            }
        }
        // the lines a held one catches on
        if e.guide_screen == name && e.drag.is_some() {
            for (i, g) in e.guides.iter().enumerate() {
                let r = room.onto(*g);
                let (gw, gh) = (r[2].max(1.5), r[3].max(1.5));
                next.push(Obj { key: 100 + i as u64, look: Look::Fill([gw, gh], col(pal.accent)), x: r[0] + r[2] / 2.0, y: r[1] + r[3] / 2.0, a: 0.0, k: 1.0, o: 1.0, cut: None });
            }
        }
        self.pins(&mut next, p, m, pal, s, e, &room, open, far);
        self.sides(&mut next, p, m, pal, s, e, &room, open, far);
        self.cards(&mut next, p, m, pal, s, e, &room, open, far);
        self.held(&mut next, m, pal, s, e, &room, name);
        self.falls(&mut next, &room);
        self.flies(&mut next, e, &room, name, s);
        self.moving |= m.moving;

        // what differs from the last frame
        let full = [0, 0, self.size.0 as i32, self.size.1 as i32];
        let mut dirty: Vec<[i32; 4]> = Vec::new();
        let old: HashMap<u64, &Obj> = self.objs.iter().map(|o| (o.key, o)).collect();
        let new: HashMap<u64, &Obj> = next.iter().map(|o| (o.key, o)).collect();
        for o in &next { match old.get(&o.key) { Some(b) if b.same(o) => {} Some(b) => { dirty.push(b.rect(s)); dirty.push(o.rect(s)); } None => dirty.push(o.rect(s)) } }
        for o in &self.objs { if !new.contains_key(&o.key) { dirty.push(o.rect(s)); } }
        let clip = |r: [i32; 4]| { let (x0, y0) = (r[0].max(0), r[1].max(0)); [x0, y0, (r[0] + r[2]).min(full[2]) - x0, (r[1] + r[3]).min(full[3]) - y0] };
        let mut dirty = merge(dirty.into_iter().map(clip).collect());
        if dirty.iter().map(|r| r[2] as i64 * r[3] as i64).sum::<i64>() * 10 > full[2] as i64 * full[3] as i64 * 8 { dirty = vec![full]; }
        self.objs = next;
        let t = Instant::now();
        for r in &dirty { self.compose(*r, s); }
        if crate::widedit::told() && !dirty.is_empty() { eprintln!("wall laid {:.1} ms, all {:.1}", t.elapsed().as_secs_f32() * 1000.0, t0.elapsed().as_secs_f32() * 1000.0); }
        dirty
    }

    /// a box of it put together, its rows shared out when it's big
    fn compose(&mut self, r: [i32; 4], s: f32) {
        let w = self.size.0 as i32;
        let objs = &self.objs;
        let rows = &mut self.px.data_mut()[(r[1] * w * 4) as usize..((r[1] + r[3]) * w * 4) as usize];
        let area = r[2] as i64 * r[3] as i64;
        let n = if area > 1_000_000 { 8 } else if area > 120_000 { 4 } else { 1 };
        // (the board under the screen isn't seen: only what's round it is laid)
        let cover = objs.iter().find(|o| o.key == 2 && o.a == 0.0 && o.o >= 1.0).map(|o| { let q = o.rect(s); let e = (28.0 * s * o.k.max(1.0)).ceil() as i32; [q[0] + e, q[1] + e, q[2] - 2 * e, q[3] - 2 * e] }).filter(|q| q[2] > 0 && q[3] > 0);
        // (in strips, each thread taking the next one: some have far more on them than others)
        let tall = if n == 1 { r[3] } else { (r[3] / (n * 5)).max(8) };
        let strips = Mutex::new(rows.chunks_mut((tall * w * 4) as usize).enumerate());
        let work = || loop {
            let Some((i, a)) = strips.lock().unwrap_or_else(|e| e.into_inner()).next() else { return };
            let y = r[1] + i as i32 * tall;
            let clip = [r[0], y, r[2], a.len() as i32 / (w * 4)];
            for o in objs {
                match cover {
                    Some(q) if o.key == 1 => for c in around(clip, q) { o.lay(a, w, y, c, s); },
                    _ => o.lay(a, w, y, clip, s),
                }
            }
        };
        std::thread::scope(|sc| { for _ in 1..n { sc.spawn(work); } work(); });
    }

    // ── the screen ──

    /// the desktop as it is now, small: its wallpaper in its frame, and what's on it (at its place there)
    #[allow(clippy::too_many_arguments)]
    fn screen(&mut self, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, e: &mut Edit, name: &str, room: &Room) -> (Option<Arc<Pixmap>>, Vec<Obj>) {
        let b = room.small;
        let (sw, sh) = ((b[2] * s).round() as u32, (b[3] * s).round() as u32);
        let path = crate::wink::wall_of(name);
        // (a design of the lock screen: its own backdrop. Its round window is cut anew once it's let go of, not at every step)
        let design = e.design.map(|d| { let mut t = crate::lockdesign::Tones::of(p); t.win = e.places[0]; (d, t) });
        let want = format!("{path:?} {sw}x{sh} {} {:?}", e.lock, design.map(|(d, t)| (d, t.win)));
        let want = match &self.paper { Some(x) if e.drag.is_some() && design.is_some() => x.0.clone(), _ => want };
        if self.paper.as_ref().is_none_or(|x| x.0 != want) {
            let slot: Paper = Arc::new(Mutex::new(None));
            self.paper = Some((want.clone(), slot.clone()));
            self.whole = false;
            let f = pal.frame.to_color_u8();
            let lock = e.lock;
            std::thread::spawn(move || {
                let t = Instant::now();
                let px = if let Some((d, t)) = design { crate::lockdesign::backdrop(d, path.as_ref(), sw, sh, t) }
                    else if lock { crate::lock::backdrop(path.as_ref(), sw, sh, (f.blue(), f.green(), f.red())) }
                    else { path.and_then(|x| crate::wall::render_big(&x, sw, sh)).and_then(|v| Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(sw, sh)?)) };
                if crate::widedit::told() { eprintln!("wall paper read in {:.0} ms", t.elapsed().as_secs_f32() * 1000.0); }
                // (in its frame)
                let edge = BEZEL + 2.0;
                let framed = (|| {
                    let mut out = Pixmap::new(((b[2] + 2.0 * edge) * s).round() as u32, ((b[3] + 2.0 * edge) * s).round() as u32)?;
                    let black = crate::draw::c(0, 0, 0, 255);
                    let mut view = Pixmap::new(sw, sh)?;
                    match &px { Some(q) => view.data_mut().copy_from_slice(q.data()), None => view.fill(lerp(pal.frame, black, 0.4)) }
                    corners_off(&mut view, 9.0 * s);
                    let mut pm = out.as_mut();
                    crate::draw::exact(|| {
                        let mut box_ = |d: f32, r: f32, c: Color| Painter::pill(&mut pm, (edge - d) * s, (edge - d) * s, (b[2] + 2.0 * d) * s, (b[3] + 2.0 * d) * s, r * s, c);
                        box_(BEZEL + 1.0, 23.0, pal.hair);
                        box_(BEZEL, 22.0, lerp(pal.frame, black, 0.55));
                    });
                    crate::draw::blit_over(&mut pm, &view, (edge * s).round() as i32, (edge * s).round() as i32, None);
                    Some(out)
                })();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(framed);
            });
        }
        // (the new one there: laid from now on; till then the one before)
        if let Some(slot) = self.paper.as_ref().map(|x| x.1.clone()) { if let Some(x) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if let Some(px) = x { self.small = Some(Arc::new(px)); }
            self.papered = want.clone();
        } }
        let mut whole = self.papered == want;
        let clock = crate::widedit::minute();
        let song = self.makers.as_ref().map_or(String::new(), |k| k.snap.media.title.clone());
        let held = match e.drag { Some(Drag::Move { i, .. } | Drag::Resize { i, .. } | Drag::Twist { i, .. }) => Some(i), _ => None };
        let sizing = matches!(e.drag, Some(Drag::Resize { .. }));
        let hot = match e.hover { Some(Hit::Mini(i) | Hit::Edge(i, _) | Hit::Twist(i) | Hit::Remove(i)) if e.drag.is_none() => Some(i), _ => None };
        let away = self.fly.as_ref().map(|f| f.0.clone()).or_else(|| e.put.as_ref().map(|x| x.0.clone()));
        let on: Vec<(usize, Geo)> = e.on(name);
        let mut out = Vec::new();
        let mut keep = Vec::new();
        for (n, (i, g)) in on.iter().enumerate() {
            let it = &e.items[*i];
            let id = it["id"].as_str().unwrap_or("").to_string();
            // (the ink it has on the desktop, where the theme's can't be read on the wallpaper)
            let spec = spec_of(it, g.w, g.h);
            let ink = spec.as_ref().filter(|_| !e.lock).and_then(|q| crate::wink::for_spec(&p.colors, q, name, ((b[2] / room.k).round() as u32, (b[3] / room.k).round() as u32), (g.x, g.y), self.makers.as_ref().is_some_and(|m| m.snap.art.is_some())));
            let k = format!("{} {ink:?}", mini_key(it, g, clock, &song));
            if !self.minis.contains_key(&k) {
                whole = false;
                let ks = s * room.k;
                let (pw, ph) = ((g.w * ks).round().max(1.0) as u32, (g.h * ks).round().max(1.0) as u32);
                if let (Some(spec), Some(mk)) = (spec, &mut self.makers) {
                    // (being resized: only the size it is now, not each one on the way)
                    if sizing && held == Some(*i) { mk.drop_minis(); }
                    mk.ask(&k, Box::new(move |p, ctx| {
                    let mut px = Pixmap::new(pw, ph)?;
                    let was = ink.map(|o| o.put(&mut p.colors));
                    crate::widgets::paint(p, px.data_mut(), pw, ph, ks, &spec, ctx);
                    if let Some(w) = was { w.back(&mut p.colors); }
                    Some(crate::widgets::with_shadow(p, &px, &spec, ks).map_or(px, |x| x.0))
                })); }
            }
            // (the picture before, till the new one's there: a clock's minute)
            let px = self.minis.get(&k).cloned().map(|p| (p, g.w, g.h)).or_else(|| self.shown.get(&id).cloned());
            keep.push(k);
            let (cx, cy) = g.mid();
            let q = room.onto([cx, cy, 0.0, 0.0]);
            if let Some((px, w0, h0)) = px {
                self.shown.insert(id.clone(), (px.clone(), w0, h0));
                // (one of another size: as large as fits in its box)
                let fit = if (w0, h0) == (g.w, g.h) { 1.0 } else { (g.w / w0.max(1.0)).min(g.h / h0.max(1.0)) };
                if away.as_deref() != Some(&id) { out.push(Obj { key: MINI << 32 | (mid(&id, 0) & 0xffff_ffff), look: Look::Pic(px), x: q[0], y: q[1], a: g.a, k: fit, o: 1.0, cut: None }); }
            }
            // (under the pointer or held: its outline; none playing, a music widget is only that)
            let lit = held == Some(*i) || hot == Some(*i);
            if (lit || e.quiet && crate::widpaint::empty_when_quiet(it)) && away.as_deref() != Some(&id) {
                let (rw, rh) = ((g.w * room.k).round(), (g.h * room.k).round());
                // (its line at each size on the way isn't kept)
                if sizing && lit { self.pics.retain(|k, _| !k.starts_with("line ")); }
                let col = if lit { pal.accent } else { alpha(pal.text, 0.3) };
                let (mx, my) = (g.x + g.bw / 2.0, g.y + g.bh / 2.0);
                let q = room.onto([mx, my, 0.0, 0.0]);
                if let Some(px) = self.pic(format!("line {rw}x{rh} {lit}"), p, m, pal, s, rw, rh, |ui| { ui.outline([0.0, 0.0, rw, rh], None, col, 2.0); if lit { corners(ui, [0.0, 0.0, rw, rh], None); } }) { out.push(Obj { key: LINE << 32 | n as u64, look: Look::Pic(px), x: q[0], y: q[1], a: g.a, k: 1.0, o: 1.0, cut: None }); }
                // (turned and taken away here too: the round handle and a bin, off its top right
                // corner. They were only in the editor, a click and its settings away)
                if lit && !matches!(e.drag, Some(Drag::Move { .. } | Drag::Resize { .. })) {
                    let (knob, bin) = knobs(room.onto(g.own()));
                    let turn = g.turn().map(|t| t.moved(room.k, room.small[0], room.small[1]));
                    let turned = |pt: (f32, f32)| turn.map_or(pt, |t| t.onto(pt.0, pt.1));
                    let twisting = matches!(e.drag, Some(Drag::Twist { .. }));
                    for (j, (at, icon, hit)) in [(knob, "rotate_right", Hit::Twist(*i)), (bin, "delete", Hit::Remove(*i))].into_iter().enumerate() {
                        if twisting && j == 1 { continue; }
                        // (a part of the lock screen's design isn't turned, and what holds the password stays)
                        if e.group(*i).is_some_and(|g| j == 0 || g.stays) { continue; }
                        let on = e.hover == Some(hit) || twisting && j == 0;
                        let (fill, ink) = match (j, on) { (0, false) => (pal.accent, pal.on_accent), (0, true) => (pal.text, pal.frame), (_, false) => (pal.frame, pal.text), (_, true) => (pal.danger, pal.frame) };
                        if let Some(px) = self.pic(format!("knob {icon} {on}"), p, m, pal, s, 26.0, 26.0, |ui| { ui.rect(0.0, 0.0, 26.0, 26.0, 13.0, pal.hair); ui.rect(1.0, 1.0, 24.0, 24.0, 12.0, fill); ui.icon(icon, 13.0, 13.0, 15.0, ink, false); }) {
                            let (x, y) = turned(at);
                            out.push(Obj { key: LINE << 32 | (10_000 + n * 2 + j) as u64, look: Look::Pic(px), x, y, a: 0.0, k: 1.0, o: 1.0, cut: None });
                        }
                    }
                }
            }
        }
        if let Some((fx, fy)) = e.pw_on(name) {
            let (w, h) = (PW.0 * room.k, PW.1 * room.k);
            if let Some(px) = self.pic("password".into(), p, m, pal, s, w, h, |ui| {
                ui.rect(0.0, 0.0, w, h, 16.0, alpha(pal.frame, 0.85));
                let d = (h * 0.09).max(3.0);
                for j in 0..6 { ui.rect(w / 2.0 + (j as f32 - 2.5) * d * 2.6 - d, h / 2.0 - d, 2.0 * d, 2.0 * d, d, pal.sub); }
            }) { out.push(Obj { key: 45, look: Look::Pic(px), x: b[0] + fx * b[2], y: b[1] + fy * b[3], a: 0.0, k: 1.0, o: 1.0, cut: None }); }
        }
        // (let go of, and to be asked for again when it's wanted: it never was, and the wall was drawn without end)
        if self.minis.len() > on.len() * 2 + 24 {
            self.minis.retain(|k, _| keep.contains(k));
            if let Some(mk) = &mut self.makers { mk.asked.retain(|k| !k.starts_with("mini ") || keep.contains(k)); }
        }
        if !whole { self.moving = true; }
        self.whole = whole;
        (self.small.clone(), out)
    }

    // ── the looks on their pins ──

    #[allow(clippy::too_many_arguments)]
    fn pins(&mut self, next: &mut Vec<Obj>, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, e: &mut Edit, room: &Room, open: bool, far: f32) {
        // (the pointer on a card raises it, at once. It waited 80 ms and stood half up meanwhile:
        // two steps for one thing, the owner: "rough")
        if let (Some(Hit::Card(j)), None, true) = (e.hover, e.drag, open) {
            if e.over_at.is_some() && e.cards().get(j).is_some_and(|k| e.picked != Some(k.id)) { e.raise(j); }
        }
        let Some(kind) = e.picked else { return };
        let all = looks(kind, e.style);
        let per = room.page();
        let pages = all.len().div_ceil(per).max(1);
        e.look_page = e.look_page.min(pages - 1);
        let from = e.look_page * per;
        let show = &all[from.min(all.len())..(from + per).min(all.len())];
        let what = format!("{kind} {} {}", e.look_page, e.style);
        if self.pinned.0 != what {
            // (the ones there drop off the wall)
            let fell = self.objs.iter().any(|o| o.key >> 32 == PIN && o.o > 0.05);
            for o in self.objs.iter().filter(|o| o.key >> 32 == PIN) { self.falling.push((o.clone(), Instant::now(), lean(&format!("{}", o.key)))); }
            // (the pictures of the last few kinds are kept: back to one, its looks are there at once.
            // The ones before are let go; what was still to be made for them too)
            self.lately.retain(|k| *k != kind);
            self.lately.insert(0, kind);
            self.lately.truncate(5);
            let of_these = |k: &str| k.strip_prefix("pin ").is_none_or(|r| self.lately.iter().any(|l| r.strip_prefix(l).is_some_and(|r| r.starts_with(' '))));
            self.pics.retain(|k, _| of_these(k) || held_face(e, k));
            if let Some(mk) = &mut self.makers { mk.drop_waiting(); mk.asked.retain(|k| of_these(k)); }
            let first = self.pinned.0.is_empty();
            // (the next ones a moment later, when the old are as good as gone: both were there at
            // once in the same places, one set through the other, for a third of a second)
            self.pinned = (what, if first { self.born + std::time::Duration::from_secs_f32(secs(260.0)) } else { Instant::now() + std::time::Duration::from_secs_f32(soon(if fell { AFTER } else { 0.0 })) });
        }
        // the tapes: whose looks they are, and which page of them
        let title = crate::wspec::type_name(kind).0;
        let side = room.small[0] - BEZEL;
        let ty = room.top - 4.0;
        if let Some(px) = self.tape(p, m, pal, s, title) { next.push(Obj { key: 40, look: Look::Pic(px), x: side / 2.0, y: ty - 10.0 * (1.0 - far), a: -2.0, k: 1.0, o: far, cut: None }); }
        let count = if pages > 1 { format!("{} / {pages}", e.look_page + 1) } else if all.len() == 1 { crate::i18n::tr("1 look").to_string() } else { crate::i18n::trf("{} looks", &[&all.len()]) };
        let rx = room.lw - side / 2.0;
        if let Some(px) = self.tape(p, m, pal, s, &count) { next.push(Obj { key: 41, look: Look::Pic(px), x: rx, y: ty - 10.0 * (1.0 - far), a: 1.6, k: 1.0, o: far, cut: None }); }
        if pages > 1 {
            for (on, dx, ic) in [(false, -74.0, "chevron_left"), (true, 74.0, "chevron_right")] {
                let can = if on { e.look_page + 1 < pages } else { e.look_page > 0 };
                let k = m.to(mid("page", on as usize), (e.hover == Some(Hit::Page(on)) && can) as u8 as f32, 160.0, OUT_CUBIC);
                if let Some(px) = self.pic(format!("page {ic}"), p, m, pal, s, 34.0, 34.0, |ui| { ui.panel(0.0, 0.0, 34.0, 34.0, 17.0); ui.icon(ic, 17.0, 17.0, 20.0, pal.text, false); }) {
                    next.push(Obj { key: 42 + on as u64, look: Look::Pic(px), x: rx + dx, y: ty, a: 0.0, k: 1.0 + 0.1 * k, o: far * if can { 1.0 } else { 0.35 }, cut: None });
                }
                if open && can { self.zones.push(Zone { r: [rx + dx - 20.0, ty - 20.0, 40.0, 40.0], turn: None, hit: Hit::Page(on) }); }
            }
        }
        let started = self.pinned.1;
        let held = match e.drag { Some(Drag::Card { face, pin: true, out: true, .. }) => Some(face), _ => None };
        for (j, (face, name)) in show.iter().enumerate() {
            let (cw, ch) = (room.cell.0 - 22.0, room.cell.1 - 48.0);
            let key = format!("pin {kind} {face} {cw} {ch}");
            let size = pin_size(kind, face, cw, ch);
            let (pw, ph) = (size.0, size.1 + 30.0);
            let (kind2, face2, name2) = (kind, *face, *name);
            let Some(px) = self.make(key.clone(), pal, s, pw, ph, move |ui, ctx| pin_card(ui, kind2, face2, name2, size, ctx)) else { continue };
            let started = self.came.get(&key).map_or(started, |c| started.max(*c - std::time::Duration::from_secs_f32(soon(16.0 * j as f32))));
            let (x, y) = room.pin(j, show.len());
            // (it comes in swinging from its pin, and hangs still soon)
            let t = if started > Instant::now() { 0.0 } else { (started.elapsed().as_secs_f32() - soon(16.0 * j as f32)).max(0.0) };
            let sp = match crate::draw::anim_speed() { v if v > 0.0 => v.max(1.0), v => v };
            let (come, swing) = if sp <= 0.0 { (1.0, 0.0) } else { let t = t * sp; ((t / 0.18).min(1.0), if t < 1.6 { (1.0 - spring(t, 1.5, 0.22)) * 15.0 * crate::draw::intensity().min(1.2) * if j % 2 == 0 { 1.0 } else { -1.0 } } else { 0.0 }) };
            if sp > 0.0 && t * sp < 1.6 { self.moving = true; }
            let hit = Hit::Pin(from + j);
            let hov = m.follow(mid("pin", from + j), (matches!(e.hover, Some(Hit::Pin(n) | Hit::PinOut(n) | Hit::PinDel(n)) if n == from + j) && e.drag.is_none()) as u8 as f32, 200.0, OUT_CUBIC);
            let gone = m.to(mid("pinned", from + j), (held == Some(*face)) as u8 as f32, 160.0, OUT_CUBIC);
            let a = lean(face) * 1.7 * (1.0 - hov) + swing;
            let k = 1.0 + 0.05 * hov;
            // (it turns about its pin, not its middle)
            let (r, down) = (a.to_radians(), ph / 2.0 * k);
            next.push(Obj { key: PIN << 32 | (hash(&(kind, face)) & 0xffff_ffff), look: Look::Pic(px), x: x - down * r.sin(), y: y + down * r.cos() - 16.0 * (1.0 - ease(come)), a, k, o: ease(come) * far * (1.0 - 0.75 * gone), cut: None });
            if open { self.zones.push(Zone { r: [x - pw / 2.0, y - 8.0, pw, ph + 8.0], turn: None, hit }); }
            // (one of your own: to a file, or gone, in its corners while the pointer's on it)
            if hov < 0.02 || !crate::ownlib::is(face) { continue; }
            let sure = e.gone_armed.as_ref().is_some_and(|g| g.0 == *face && g.1.elapsed().as_secs() < 4);
            let sw = if sure { 24.0 + p.width_k(crate::i18n::tr("Sure?"), 12.0 * s, 5) / s } else { 30.0 };
            let half = pw / 2.0 * k;
            for (n, ic, w, bx, hit) in [(0u64, "ios_share", 30.0, x - half + 6.0, Hit::PinOut(from + j)), (1, "delete", sw, x + half - 6.0, Hit::PinDel(from + j))] {
                let bx = if n == 0 { bx + w / 2.0 - 15.0 } else { bx - w / 2.0 + 15.0 };
                let lit = e.hover == Some(hit);
                let px = self.pic(format!("own {ic} {lit} {} {w}", sure && n == 1), p, m, pal, s, w, 30.0, |ui| {
                    ui.panel(0.0, 0.0, w, 30.0, 15.0);
                    let red = n == 1;
                    if sure && red { ui.rect(0.0, 0.0, w, 30.0, 15.0, pal.danger); let ink = crate::wsegs::ink_on(pal.danger); ui.text_c("Sure?", w / 2.0, 15.0, 12.0, ink, 5); return; }
                    if lit { ui.rect(1.0, 1.0, w - 2.0, 28.0, 14.0, if red { alpha(pal.danger, 0.25) } else { pal.control }); }
                    ui.icon(ic, 15.0, 15.0, 17.0, if red { pal.danger } else { pal.text }, false);
                });
                if let Some(px) = px { next.push(Obj { key: OWN << 32 | (from + j) as u64 * 2 + n, look: Look::Pic(px), x: bx, y: y + 8.0, a: 0.0, k: 1.0, o: hov * far, cut: None }); }
                if open { self.zones.push(Zone { r: [bx - w / 2.0 - 3.0, y - 10.0, w + 6.0, 36.0], turn: None, hit }); }
            }
        }
    }
    fn tape(&mut self, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, t: &str) -> Option<Arc<Pixmap>> {
        let w = p.width_k(crate::i18n::tr(t), 13.0 * s, 5) / s + 40.0;
        let t = t.to_string();
        self.pic(format!("tape {t}"), p, m, pal, s, w, 30.0, move |ui| {
            // (torn at its ends)
            let col = lerp(pal.text, pal.accent, 0.18);
            let ink = pal.frame;
            crate::draw::exact(|| {
                ui.rect(1.0, 3.0, w - 2.0, 30.0, 0.0, crate::draw::c(0, 0, 0, 50));
                ui.rect(3.0, 0.0, w - 6.0, 30.0, 0.0, col);
                for i in 0..10 { let d = if i % 2 == 0 { 3.0 } else { 1.0 }; ui.rect(3.0 - d, i as f32 * 3.0, d, 3.0, 0.0, col); ui.rect(w - 3.0, i as f32 * 3.0, 4.0 - d, 3.0, 0.0, col); }
            });
            ui.text_c(&t, w / 2.0, 15.0, 13.0, ink, 5);
        })
    }

    // ── beside the hand: the groups and what's typed, the deck ──

    #[allow(clippy::too_many_arguments)]
    fn sides(&mut self, next: &mut Vec<Obj>, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, e: &mut Edit, room: &Room, open: bool, far: f32) {
        let cats = e.cats();
        let (cw, ch, gap) = (150.0, 36.0, 6.0);
        let x = 20.0 + cw / 2.0;
        let top = room.lh - 20.0 - (cats.len() + 1) as f32 * (ch + gap) + gap;
        let slide = (1.0 - far) * -60.0;
        // (typed: on a paper of its own above them)
        let find = e.find.clone();
        if let Some(px) = crate::typed::laid_at((x - cw / 2.0) * s, top * s, || self.typed(p, m, pal, s, &find, cw, ch)) { next.push(Obj { key: 50, look: Look::Pic(px), x: x + slide, y: top + ch / 2.0, a: 0.0, k: 1.0, o: far, cut: None }); }
        for (j, c) in cats.iter().enumerate() {
            let on = *c == e.cat && e.find.is_empty();
            let (id, name, _) = wspec::CATEGORIES[*c];
            let icon = match id { "all" => "apps", "time" => "schedule", "media" => "music_note", "system" => "monitoring", "info" => "info", "own" => "dashboard_customize", _ => "person" };
            let y = top + (j + 1) as f32 * (ch + gap) + ch / 2.0;
            let k = m.to(mid("cat", *c), (e.hover == Some(Hit::Cat(*c))) as u8 as f32, 160.0, OUT_CUBIC);
            let px = self.pic(format!("cat {id} {on}"), p, m, pal, s, cw, ch, |ui| {
                ui.panel(0.0, 0.0, cw, ch, 12.0);
                if on { ui.rect(0.0, 0.0, cw, ch, 12.0, pal.accent); }
                let ink = if on { pal.on_accent } else { pal.text };
                ui.icon(icon, 20.0, ch / 2.0, 18.0, if on { ink } else { pal.accent }, on);
                let t = ui.fit(name, 12.5, 5, cw - 48.0);
                ui.text(&t, 38.0, ch / 2.0, 12.5, ink, 5);
            });
            if let Some(px) = px { next.push(Obj { key: 51 + j as u64, look: Look::Pic(px), x: x + slide * (1.0 + j as f32 * 0.25) + 6.0 * k, y, a: 0.0, k: 1.0, o: far, cut: None }); }
            if open { self.zones.push(Zone { r: [x - cw / 2.0, y - ch / 2.0 - gap / 2.0, cw + 6.0, ch + gap], turn: None, hit: Hit::Cat(*c) }); }
        }
        // the deck: the cards that aren't in the hand
        let n = e.cards().len();
        if n <= room.seats { return; }
        let (dw, dh) = ((room.card.0 * 0.6).min(130.0).round(), (room.card.1 * 0.6).min(188.0).round());
        let (dx, dy) = (room.lw - SIDE / 2.0, room.lh - 46.0 - dh / 2.0);
        let hov = m.to(mid("deck", 0), (e.hover == Some(Hit::Deck)) as u8 as f32, 200.0, OUT_CUBIC);
        if let Some(px) = self.pic("deck".into(), p, m, pal, s, dw, dh, |ui| {
            let z = ui.s;
            held(14.0, dw, dh, z, || ui.panel(0.0, 0.0, dw, dh, 14.0));
            held(9.0, dw - 14.0, dh - 14.0, z, || ui.rect(7.0, 7.0, dw - 14.0, dh - 14.0, 9.0, pal.high));
            ui.icon("widgets", dw / 2.0, dh / 2.0, 34.0, pal.accent, false);
        }) {
            for j in 0..4 {
                let f = 3 - j;
                next.push(Obj { key: 60 + j as u64, look: Look::Pic(px.clone()), x: dx + f as f32 * (3.0 + 5.0 * hov) + (1.0 - far) * 160.0, y: dy + f as f32 * 3.0 - 6.0 * hov, a: f as f32 * (1.2 + 3.0 * hov), k: 1.0, o: far, cut: None });
            }
        }
        let t = crate::i18n::trf("{} more: draw", &[&(n - room.seats)]);
        if let Some(px) = self.pic(format!("more {t}"), p, m, pal, s, SIDE - 10.0, 20.0, |ui| ui.text_c(&t, (SIDE - 10.0) / 2.0, 10.0, 12.0, pal.text, 5)) { next.push(Obj { key: 66, look: Look::Pic(px), x: dx, y: room.lh - 22.0, a: 0.0, k: 1.0, o: far, cut: None }); }
        if open { self.zones.push(Zone { r: [dx - dw / 2.0 - 8.0, dy - dh / 2.0 - 10.0, dw + 30.0, dh + 50.0], turn: None, hit: Hit::Deck }); }
    }
    #[allow(clippy::too_many_arguments)]
    fn typed(&mut self, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, find: &str, w: f32, h: f32) -> Option<Arc<Pixmap>> {
        // (one of these at a time is kept)
        let key = format!("find {find} {:?}", crate::typed::stamp(find));
        if !self.pics.contains_key(&key) { self.pics.retain(|k, _| !k.starts_with("find ")); }
        self.pic(key, p, m, pal, s, w, h, |ui| {
            ui.panel(0.0, 0.0, w, h, 12.0);
            ui.icon("search", 20.0, h / 2.0, 18.0, pal.sub, false);
            if find.is_empty() { let t = ui.fit("Type to find", 12.0, 0, w - 46.0); ui.text(&t, 38.0, h / 2.0, 12.0, pal.sub, 0); }
            else {
                let s = ui.s;
                // (its place on the window: laid_at has it from the card's corner)
                let at = ui.p.typed_in(&mut ui.pm, crate::draw::mid("typed-widget", 2), find, (38.0 - ui.ox) * s, (h / 2.0 - ui.oy) * s, 12.5 * s, (w - 50.0) * s, pal.text, 5, true) / s + ui.ox;
                crate::typed::moved_by(ui.ox * s, ui.oy * s);
                ui.rect(at + 0.5, h / 2.0 - 8.0, 1.5, 16.0, 0.0, pal.accent);
            }
        })
    }

    // ── the hand ──

    #[allow(clippy::too_many_arguments)]
    fn cards(&mut self, next: &mut Vec<Obj>, p: &mut Painter, m: &mut Motion, pal: Pal, s: f32, e: &mut Edit, room: &Room, open: bool, far: f32) {
        if self.dealt.0 != e.deal {
            let first = self.dealt.0 == usize::MAX;
            for o in self.objs.iter().filter(|o| o.key >> 32 == CARD) { self.falling.push((o.clone(), Instant::now(), 0.0)); }
            self.dealt = (e.deal, if first { self.born + std::time::Duration::from_secs_f32(secs(120.0)) } else { Instant::now() });
            m.set(mid("hand", 0), 0.0);
        }
        let cards = e.cards();
        let n = cards.len();
        if n == 0 {
            if let Some(px) = self.pic("none".into(), p, m, pal, s, 360.0, 24.0, |ui| ui.text_c("Nothing by that name", 180.0, 12.0, 14.0, pal.text, 5)) { next.push(Obj { key: 70, look: Look::Pic(px), x: room.lw / 2.0, y: room.lh - room.card.1 * 0.45, a: 0.0, k: 1.0, o: far, cut: None }); }
            return;
        }
        let round = n > room.seats;
        let at = m.follow(mid("hand", 0), e.hand as f32, 380.0, OUT_CUBIC);
        let half = (room.seats as f32 - 1.0) / 2.0;
        let held = match e.drag { Some(Drag::Card { kind, pin: false, out: true, .. }) => Some(kind), _ => None };
        // (the one that stands out; the others lean away from it)
        let slot_of = |i: usize, at: f32| if round { let f = n as f32; (i as f32 - at + f / 2.0).rem_euclid(f) - f / 2.0 } else { i as f32 - (n as f32 - 1.0) / 2.0 };
        let up: Vec<f32> = cards.iter().map(|k| { let on = e.picked == Some(k.id) && held != Some(k.id); m.follow(mid("up", mid(k.id, 0) as usize), on as u8 as f32, if on { RISE } else { SINK }, OUT_CUBIC) }).collect();
        let slots: Vec<f32> = (0..n).map(|i| slot_of(i, at)).collect();
        let main = cards.iter().position(|k| e.picked == Some(k.id)).map(|i| slots[i]);
        let mut order: Vec<(usize, f32)> = (0..n).map(|i| (i, slots[i])).filter(|x| x.1.abs() <= half + 1.0).collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        // (the higher over the lower, and the one going up over the one coming down)
        order.sort_by(|a, b| (e.picked == Some(cards[a.0].id)).cmp(&(e.picked == Some(cards[b.0].id))).then(up[a.0].total_cmp(&up[b.0])).then(a.1.total_cmp(&b.1)));
        let (cw, ch) = room.card;
        let mut zones = Vec::new();
        let (mut seen, mut waiting) = (Vec::new(), false);
        for (i, slot) in order {
            let k = cards[i];
            let hotk = up[i];
            let face = e.card_face(k.id);
            let key = format!("card {} {face} {cw}", k.id);
            let Some(px) = self.make(key.clone(), pal, s, cw, ch, move |ui, ctx| card(ui, k, face, cw, ch, false, ctx)) else { waiting = true; continue };
            // (the same in the accent colour: the picked one's now, the others' once every card is there)
            if e.picked == Some(k.id) { self.make(format!("lit {} {face} {cw}", k.id), pal, s, cw, ch, move |ui, ctx| card(ui, k, face, cw, ch, true, ctx)); }
            seen.push((k, face));
            // (dealt from under the screen's edge, one after another)
            let late = (slot + half).max(0.0) * 26.0;
            let from = self.came.get(&key).map_or(self.dealt.1, |c| self.dealt.1.max(*c - std::time::Duration::from_secs_f32(secs(late))));
            let t = if from > Instant::now() { 0.0 } else { since(from, late, 460.0) };
            if t < 1.0 { self.moving = true; }
            let come = if crate::draw::intensity() > 0.0 { crate::draw::out_back(t, 1.1) } else { ease(t) };
            let lean = lean_of(i, &slots, &up);
            let (x, y, a) = room.seat(slot + lean);
            let edge = (half + 1.0 - slot.abs()).clamp(0.0, 1.0);
            let y = y + (1.0 - come) * ch * 1.1 + (1.0 - far) * ch * 1.2 - hotk * ch * 0.28 + (1.0 - edge) * ch * 0.4;
            let away = m.to(mid("out", mid(k.id, 0) as usize), (held == Some(k.id)) as u8 as f32, 160.0, OUT_CUBIC);
            let o = edge * (1.0 - 0.8 * away);
            let ob = Obj { key: CARD << 32 | (mid(k.id, 0) & 0x7fff_ffff), look: Look::Pic(px), x, y, a: a * (1.0 - 0.75 * hotk), k: 1.0 + 0.1 * hotk, o, cut: None };
            // (picked: the same card in the accent colour comes over it)
            // (at once, both ways: faded in, a card going up and the one coming down were both
            // grey for a moment, one over the other)
            let lit = (e.picked == Some(k.id) && held != Some(k.id)) as u8 as f32;
            next.push(ob.clone());
            if lit > 0.01 { if let Some(px) = self.pics.get(&format!("lit {} {face} {cw}", k.id)).cloned() { next.push(Obj { key: ob.key | 0x8000_0000, look: Look::Pic(px), o: o * lit, ..ob }); } }
            // (where it stands once it's still: a card that rose under the pointer doesn't slip from it)
            if open && edge > 0.5 {
                let rest = slot_of(i, e.hand as f32);
                let rl = main.map_or(0.0, |ms| if (slot - ms).abs() < 0.01 { 0.0 } else { (slot - ms).signum() * 0.42 / (1.0 + (slot - ms).abs() * 0.35) });
                let (x, y, a) = room.seat(rest + rl);
                // (the raised card is as wide as it shows, no wider: it was 0.74 of a card to each side,
                // a fifth of a card past its edge, and the pointer had to go that far onto the next
                // card before that one rose (the owner: "i have to move it more outside"). The fifth
                // was for a card raised by its far edge while it leant away: it straightens by that
                // much and slipped from under the pointer to the next. That is kept only on the side
                // the pointer was on when it rose, as far as that place, till the pointer has been on
                // the card itself)
                if e.picked == Some(k.id) {
                    let (l, r) = picked_span(x, cw, e.ptr.0, &mut e.rose_at);
                    zones.push(Zone { r: [l, y - ch * 0.84, r - l, ch * 1.9], turn: None, hit: Hit::Card(i) });
                }
                else { zones.push(Zone { r: [x - cw / 2.0, y - ch / 2.0, cw, ch * 1.6], turn: Some(Turn::By(x, y, a)), hit: Hit::Card(i) }); }
            }
        }
        self.zones.extend(zones);
        // (every card's accent picture, made before it's pointed at: a card raised at once stood
        // there dark until its picture came. After the cards themselves, so they aren't dealt later)
        if !waiting { for (k, face) in seen { self.make(format!("lit {} {face} {cw}", k.id), pal, s, cw, ch, move |ui, ctx| card(ui, k, face, cw, ch, true, ctx)); } }
    }

    // ── one held, one let go ──

    #[allow(clippy::too_many_arguments)]
    fn held(&mut self, next: &mut Vec<Obj>, m: &mut Motion, pal: Pal, s: f32, e: &mut Edit, room: &Room, name: &str) {
        let Some(Drag::Card { kind, face, pin, out: true, x, y, .. }) = e.drag else {
            // (let go over the wall: it fades where it was)
            if let Some((o, _)) = self.held.take() { if e.put.is_none() { self.falling.push((o, Instant::now(), 0.4)); } }
            m.forget(mid("tilt", 0)); m.forget(mid("in", 0));
            return;
        };
        let look = wspec::face_id(kind, face);
        let inside = m.arrive(mid("in", 0), 0.0, e.land.is_some() as u8 as f32, 0.0, 170.0, OUT_CUBIC);
        // (it leans with the hand's speed)
        let dt = self.last_x.1.elapsed().as_secs_f32().max(0.004);
        let v = if dt > 0.2 { 0.0 } else { (x - self.last_x.0) / dt };
        self.last_x = (x, Instant::now());
        let tilt = m.to(mid("tilt", 0), (v * 0.012).clamp(-14.0, 14.0) * crate::draw::intensity().min(1.0), 260.0, OUT_CUBIC);
        if v.abs() > 1.0 { self.moving = true; }
        let (cw, ch) = room.card;
        let px = if pin {
            let size = pin_size(kind, look, room.cell.0 - 22.0, room.cell.1 - 48.0);
            let nm = looks(kind, "all").iter().find(|f| f.0 == look).map_or("", |f| f.1);
            self.make(format!("pin {kind} {look} {} {}", room.cell.0 - 22.0, room.cell.1 - 48.0), pal, s, size.0, size.1 + 30.0, move |ui, ctx| pin_card(ui, kind, look, nm, size, ctx))
        } else { wspec::kind(kind).and_then(|k| self.make(format!("lit {kind} {face} {cw}"), pal, s, cw, ch, move |ui, ctx| card(ui, k, face, cw, ch, true, ctx))) };
        if let Some(px) = px {
            let o = Obj { key: 80, look: Look::Pic(px), x, y, a: tilt, k: (if pin { 1.06 } else { 0.92 }) * (1.0 - 0.35 * inside), o: 1.0 - inside, cut: None };
            self.held = Some((o.clone(), inside));
            next.push(o);
        }
        // the widget itself where it lands (made as soon as it's taken up)
        let (w, h) = wspec::default_size(kind, look);
        let real = self.real(pal, s, kind, look, room);
        if let (Some((lx, ly)), true) = (e.land, e.guide_screen == name || e.land.is_some()) {
            let r = room.onto([lx, ly, w, h]);
            if let Some(px) = real { next.push(Obj { key: 81, look: Look::Pic(px), x: r[0] + r[2] / 2.0, y: r[1] + r[3] / 2.0, a: 0.0, k: 1.0, o: inside, cut: None }); }
        }
    }
    /// a kind's widget as big as it is on the small screen, in an outline
    #[allow(clippy::too_many_arguments)]
    fn real(&mut self, pal: Pal, s: f32, kind: &'static str, face: &'static str, room: &Room) -> Option<Arc<Pixmap>> {
        let (w, h) = wspec::default_size(kind, face);
        let (rw, rh) = (w * room.k, h * room.k);
        self.make(format!("real {kind} {face}"), pal, s, rw, rh, move |ui, ctx| {
            if let Some(px) = preview_face(ui.p, kind, face, s, ctx, Some((rw, rh))) { crate::draw::blit_over(&mut ui.pm, &px, (EDGE * s).round() as i32, (EDGE * s).round() as i32, None); }
            ui.outline([-3.0, -3.0, rw + 6.0, rh + 6.0], None, pal.accent, 2.0);
        })
    }
    /// what came off the wall falls and is gone
    fn falls(&mut self, next: &mut Vec<Obj>, room: &Room) {
        // (a look: quick, and gone mostly at its start, as the next looks take its place. A card
        // or one let go falls as it did)
        let look = |o: &Obj| o.key >> 32 == PIN;
        let along = |o: &Obj, t: Instant| { let l = soon(if look(o) { 130.0 } else { 300.0 }); if l <= 0.0 { 1.0 } else { (t.elapsed().as_secs_f32() / l).clamp(0.0, 1.0) } };
        self.falling.retain(|f| along(&f.0, f.1) < 1.0);
        let scale = (room.lh / 1440.0).max(0.6);
        for (j, (o, t, turn)) in self.falling.iter().enumerate() {
            let k = along(o, *t);
            next.push(if look(o) { Obj { key: 1 << 40 | j as u64, y: o.y + crate::draw::travel(34.0) * scale * k * k, a: o.a + turn * 5.0 * k, k: o.k * (1.0 - 0.05 * k), o: o.o * (1.0 - ease(k)), ..o.clone() } }
                else { Obj { key: 1 << 40 | j as u64, y: o.y + crate::draw::travel(120.0) * scale * k * k, a: o.a + turn * 16.0 * k, o: o.o * (1.0 - k), ..o.clone() } });
            self.moving = true;
        }
    }
    /// a new one from where it was let go to its place
    fn flies(&mut self, next: &mut Vec<Obj>, e: &mut Edit, room: &Room, name: &str, s: f32) {
        if let Some((id, (x, y), pin)) = e.put.take() {
            let to = e.on(name).into_iter().find(|(i, _)| e.items[*i]["id"].as_str() == Some(id.as_str()));
            if let Some((i, g)) = to {
                let r = room.onto([g.x, g.y, g.bw, g.bh]);
                let (kind, face) = (e.items[i]["type"].as_str().unwrap_or("").to_string(), e.items[i]["face"].as_str().unwrap_or("").to_string());
                let px = self.pics.get(&format!("real {kind} {face}")).cloned().or_else(|| self.pics.get(&if pin { format!("pin {kind} {face} {} {}", room.cell.0 - 22.0, room.cell.1 - 48.0) } else { format!("lit {kind} {}", room.card.0) }).cloned());
                if let Some(px) = px { self.fly = Some((id, Obj { key: 82, look: Look::Pic(px), x, y, a: 0.0, k: 1.0, o: 1.0, cut: None }, r, Instant::now())); }
            }
            self.held = None;
            self.moving = true;
        }
        let Some((_, o, r, t)) = &self.fly else { return };
        let near = (o.x - r[0] - r[2] / 2.0).hypot(o.y - r[1] - r[3] / 2.0) < 60.0 + r[2] + r[3];
        let k = since(*t, 0.0, if near { 160.0 } else { 420.0 });
        self.moving = true;
        if k >= 1.0 { self.fly = None; return; }
        let g = glide(k);
        let own = o.size(s);
        // (as wide as its place when it gets there)
        let end = ((r[2] + 2.0 * EDGE) * s / own.0).min((r[3] + 2.0 * EDGE) * s / own.1);
        let (tx, ty) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let arc = if near { 0.0 } else { -(g * std::f32::consts::PI).sin() * 60.0 };
        next.push(Obj { x: o.x + (tx - o.x) * g, y: o.y + (ty - o.y) * g + arc, k: 1.0 + (end - 1.0) * g, a: (g * std::f32::consts::PI).sin() * if near { 0.0 } else { 6.0 }, ..o.clone() });
    }
}
/// a box without another: what's over, under and beside it
fn around(c: [i32; 4], q: [i32; 4]) -> Vec<[i32; 4]> {
    let (x1, y1) = (c[0] + c[2], c[1] + c[3]);
    let (qx0, qy0, qx1, qy1) = (q[0].clamp(c[0], x1), q[1].clamp(c[1], y1), (q[0] + q[2]).clamp(c[0], x1), (q[1] + q[3]).clamp(c[1], y1));
    if qx0 >= qx1 || qy0 >= qy1 { return vec![c]; }
    [[c[0], c[1], c[2], qy0 - c[1]], [c[0], qy1, c[2], y1 - qy1], [c[0], qy0, qx0 - c[0], qy1 - qy0], [qx1, qy0, x1 - qx1, qy1 - qy0]].into_iter().filter(|b| b[2] > 0 && b[3] > 0).collect()
}
/// a picture's corners cut round
fn corners_off(px: &mut Pixmap, r: f32) {
    let (w, h) = (px.width() as i32, px.height() as i32);
    let n = (r.ceil() as i32).min(w / 2).min(h / 2);
    let d = px.data_mut();
    for y in 0..n { for x in 0..n {
        let k = (r + 0.5 - (r - x as f32 - 0.5).hypot(r - y as f32 - 0.5)).clamp(0.0, 1.0);
        if k >= 1.0 { continue; }
        for (a, b) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] { let i = ((b * w + a) * 4) as usize; for v in &mut d[i..i + 4] { *v = (*v as f32 * k) as u8; } }
    } }
}
const MINI: u64 = 3;
const LINE: u64 = 4;
const PIN: u64 = 5;
/// a saved one's two buttons on its pin
const OWN: u64 = 7;
/// how long after the old looks begin to go the next ones begin to come (ms)
const AFTER: f32 = 70.0;
/// a card going up under the pointer, and the last one coming down, in ms: as good as at once
const RISE: f32 = 70.0;
const SINK: f32 = 110.0;
/// how far a card leans aside (in seats) for the ones standing up, each as much as it is up: one
/// coming down and one going up pass the lean on between them, nothing jumps. (It was all for the
/// picked one from its first frame: every card stepped aside at once, while the last was still up)
fn lean_of(i: usize, slots: &[f32], up: &[f32]) -> f32 {
    let mut l = 0.0;
    for (j, u) in up.iter().enumerate() {
        let d = slots[i] - slots[j];
        if j != i && *u > 0.001 && d.abs() >= 0.01 { l += u * d.signum() * 0.42 / (1.0 + d.abs() * 0.35); }
    }
    (l * (1.0 - up[i])).clamp(-0.42, 0.42)
}
const CARD: u64 = 6;
/// the raised card's sides for the pointer (cards()): what it shows (1.1 its size, and a hair), and
/// on the side the pointer stood when it rose (`rose`) out to that place, 0.74 of a card at most.
/// `rose` is forgotten once the pointer is on the card
fn picked_span(x: f32, cw: f32, ptr: f32, rose: &mut Option<f32>) -> (f32, f32) {
    let (shown, most) = (cw * 0.57, cw * 0.74);
    let (mut l, mut r) = (x - shown, x + shown);
    if ptr >= l && ptr <= r { *rose = None; }
    if let Some(at) = *rose {
        if at < l { l = (at - 4.0).max(x - most); }
        if at > r { r = (at + 4.0).min(x + most); }
    }
    (l, r)
}

/// the look being dragged is that picture
/// the widget on the small screen that shows its handle and bin: the one under the pointer, or being turned
fn lit_mini(e: &Edit) -> Option<usize> {
    match (e.drag, e.hover) { (Some(Drag::Twist { i, .. }), _) => Some(i), (None, Some(Hit::Mini(i) | Hit::Edge(i, _) | Hit::Twist(i) | Hit::Remove(i))) => Some(i), _ => None }
}
/// where they are for a box on the wall, before it's turned: the handle off the corner (as in the
/// editor, where its angle is counted from), the bin under it
fn knobs(o: [f32; 4]) -> ((f32, f32), (f32, f32)) { ((o[0] + o[2] + 16.0, o[1] - 16.0), (o[0] + o[2] + 16.0, o[1] + 12.0)) }
/// what a straight line from inside a box to its handle or bin goes over: a strip down its right
/// side, a band along its top
fn way(o: [f32; 4]) -> [[f32; 4]; 2] { [[o[0] + o[2] - 1.0, o[1] - 30.0, 31.0, o[3] + 30.0], [o[0], o[1] - 20.0, o[2], 20.0]] }
fn held_face(e: &Edit, key: &str) -> bool { matches!(e.drag, Some(Drag::Card { kind, pin: true, .. }) if key.starts_with(&format!("pin {kind} "))) }
fn mini_key(it: &Value, g: &Geo, clock: u64, song: &str) -> String { format!("mini {} {} {} {}x{} {clock} {}", it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or(""), it["opts"], g.w, g.h, if it["type"].as_str() == Some("media") { song } else { "" }) }

/// the board: holes in rows, the light on it from above
fn board((w, h): (u32, u32), s: f32, col: Color, pal: Pal) -> Option<Pixmap> {
    let mut px = Pixmap::new(w, h)?;
    let step = (30.0 * s).round().max(8.0) as u32;
    // (one cell drawn, then laid all over)
    let mut cell = Pixmap::new(step, step)?;
    cell.fill(col);
    let (c, r) = (step as f32 / 2.0, 3.1 * s);
    let black = crate::draw::c(0, 0, 0, 255);
    crate::draw::exact(|| {
        let mut pm = cell.as_mut();
        Painter::pill(&mut pm, c - r - s, c - r, 2.0 * (r + s), 2.0 * (r + s), r + s, lerp(col, pal.text, 0.07));
        Painter::pill(&mut pm, c - r, c - r, 2.0 * r, 2.0 * r, r, lerp(col, black, 0.42));
    });
    let (cd, row) = (cell.data(), step as usize * 4);
    let wide = w as usize * 4;
    for (y, line) in px.data_mut().chunks_exact_mut(wide).enumerate() {
        let from = (y % step as usize) * row;
        for (i, b) in line.chunks_mut(row).enumerate() { let _ = i; let n = b.len(); b.copy_from_slice(&cd[from..from + n]); }
        // (darker towards the foot, where the hand is)
        let t = y as f32 / h as f32;
        let k = 256 - (46.0 * t * t) as u32;
        for q in line.chunks_exact_mut(4) { for v in &mut q[..3] { *v = ((*v as u32 * k) >> 8) as u8; } }
    }
    Some(px)
}

/// how big a look's picture on its pin is
fn pin_size(kind: &str, face: &str, cw: f32, ch: f32) -> (f32, f32) {
    let (w, h) = wspec::default_size(kind, wspec::face_id(kind, face));
    let k = ((cw - 20.0) / w).min((ch - 20.0) / h).min(1.0);
    ((w * k + 20.0).max(74.0).round(), (h * k + 20.0).max(54.0).round())
}
/// a kind's look fitted into a box, or its icon when it shows nothing now (no song)
fn picture(ui: &mut Ui, kind: &str, face: &str, b: [f32; 4], ctx: &crate::widgets::Ctx) {
    let px = preview_face(ui.p, kind, face, ui.s, ctx, Some((b[2], b[3])));
    // (nothing in it: a card with no words on it, or nothing at all)
    let blank = |q: &Pixmap| {
        let (w, h) = (q.width(), q.height());
        // (its light and its cover: black words on nothing are words)
        let (mut lo, mut hi) = ([255u8; 2], [0u8; 2]);
        for y in (h / 5..h - h / 5).step_by(2) { for x in (w / 5..w - w / 5).step_by(2) { if let Some(p) = q.pixel(x, y) { for (i, v) in [p.green().max(p.red()).max(p.blue()), p.alpha()].into_iter().enumerate() { lo[i] = lo[i].min(v); hi[i] = hi[i].max(v); } } } }
        (0..2).all(|i| hi[i].saturating_sub(lo[i]) < 40)
    };
    let empty = px.as_ref().is_none_or(blank);
    if let Some(q) = px { let (w, h) = (q.width() as f32, q.height() as f32); crate::draw::blit_over(&mut ui.pm, &q, ((b[0] + b[2] / 2.0 - ui.ox) * ui.s - w / 2.0).round() as i32, ((b[1] + b[3] / 2.0 - ui.oy) * ui.s - h / 2.0).round() as i32, None); }
    if empty { let c = ui.c.sub; ui.icon(wspec::type_name(kind).1, b[0] + b[2] / 2.0, b[1] + b[3] / 2.0, 30.0, c, false); }
}
/// a card's corner as Roundness has it, and no rounder than suits its size: its words and its
/// picture stay on it
fn held<R>(r: f32, w: f32, h: f32, s: f32, f: impl FnOnce() -> R) -> R {
    let most = crate::draw::held_corner(r, w.min(h) * 0.17);
    // (as round as Roundness says: nothing to hold)
    if most >= crate::draw::themed(r) - 0.01 { f() } else { crate::draw::capped(most * s, f) }
}
/// a look hung on the wall: its picture, the pin, its name under it
fn pin_card(ui: &mut Ui, kind: &str, face: &str, name: &str, (w, h): (f32, f32), ctx: &crate::widgets::Ctx) {
    let c = ui.c;
    held(12.0, w, h, ui.s, || ui.panel(0.0, 0.0, w, h, 12.0));
    picture(ui, kind, face, [10.0, 10.0, w - 20.0, h - 20.0], ctx);
    crate::draw::exact(|| {
        ui.rect(w / 2.0 - 6.0, -4.0, 13.0, 13.0, 6.5, crate::draw::c(0, 0, 0, 90));
        ui.rect(w / 2.0 - 6.5, -6.5, 13.0, 13.0, 6.5, c.accent);
        ui.rect(w / 2.0 - 4.0, -4.5, 4.5, 4.5, 2.2, alpha(crate::draw::c(255, 255, 255, 255), 0.55));
    });
    let t = ui.fit(name, 12.0, 5, w + 2.0 * EDGE - 8.0);
    ui.text_c(&t, w / 2.0, h + 16.0, 12.0, c.text, 5);
}
/// a card of the hand: the kind's name in two corners, its widget in the middle
fn card(ui: &mut Ui, k: &wspec::Kind, face: &str, w: f32, h: f32, lit: bool, ctx: &crate::widgets::Ctx) {
    let c = ui.c;
    let r = crate::draw::held_corner(18.0, w.min(h) * 0.17);
    held(18.0, w, h, ui.s, || ui.panel(0.0, 0.0, w, h, 18.0));
    let (paper, ink) = if lit { (c.accent, c.on_accent) } else { (c.high, c.text) };
    held(18.0, w, h, ui.s, || ui.rect(1.0, 1.0, w - 2.0, h - 2.0, 17.0, paper));
    // (its name and mark keep clear of the corner)
    let g = crate::draw::clear_of(r, 12.0) - 12.0;
    let head = |ui: &mut Ui| {
        ui.icon(k.icon, 22.0 + g, 21.0, 18.0, if lit { ink } else { c.accent }, lit);
        let t = ui.fit(k.name, 12.5, 5, w - 48.0 - 2.0 * g);
        ui.text(&t, 36.0 + g, 21.0, 12.5, ink, 5);
    };
    head(ui);
    let foot = h > 190.0;
    let b = [10.0, 40.0, w - 20.0, h - 40.0 - if foot { 40.0 } else { 10.0 }];
    crate::draw::capped(crate::draw::held_corner(11.0, r - 8.0) * ui.s, || ui.rect(b[0], b[1], b[2], b[3], 11.0, lerp(c.frame, crate::draw::c(0, 0, 0, 255), 0.18)));
    picture(ui, k.id, face, [b[0] + 8.0, b[1] + 8.0, b[2] - 16.0, b[3] - 16.0], ctx);
    if foot {
        // (the other corner, upside down as on a playing card)
        let (pw, ph) = ((w * ui.s).round() as u32, (40.0 * ui.s).round() as u32);
        let Some(mut q) = Pixmap::new(pw, ph) else { return };
        { let mut u = Ui { p: &mut *ui.p, pm: q.as_mut(), s: ui.s, ox: 0.0, oy: 0.0, c, m: &mut *ui.m, salt: 0, back: None }; head(&mut u); }
        let n = q.pixels().len();
        let px = q.pixels_mut();
        for i in 0..n / 2 { px.swap(i, n - 1 - i); }
        crate::draw::blit_over(&mut ui.pm, &q, ((0.0 - ui.ox) * ui.s).round() as i32, ((h - 40.0 - ui.oy) * ui.s).round() as i32, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// everything has room on the screens people have: the small screen under the toolbar and over
    /// the raised card, the pins beside it
    #[test]
    fn it_fits() {
        for (w, h) in [(1280.0, 720.0), (1366.0, 768.0), (1536.0, 864.0), (1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0), (3840.0, 2160.0), (1080.0, 1920.0)] {
            let r = Room::of(w, h);
            let (_, y, _) = r.seat(0.0);
            assert!(r.small[1] + r.small[3] + BEZEL <= y - r.card.1 * (0.28 + 0.55) + 1.0, "{w}x{h}: the raised card is over the screen {r:?}");
            assert!(r.small[0] > 150.0 && r.page() >= 2, "{w}x{h}: {r:?}");
            for j in 0..r.page() {
                let (x, y) = r.pin(j, r.page());
                let half = r.cell.0 / 2.0;
                assert!(x - half >= -1.0 && x + half <= w + 1.0, "{w}x{h} pin {j} at {x}");
                assert!(x + half - 11.0 <= r.small[0] - BEZEL || x - half + 11.0 >= r.small[0] + r.small[2] + BEZEL, "{w}x{h} pin {j} at {x} is over the screen");
                assert!(y + r.cell.1 <= h, "{w}x{h} pin {j}");
            }
            // (there and back)
            let (dx, dy) = r.desk(r.small[0] + r.small[2], r.small[1] + r.small[3]);
            assert!((dx - w).abs() < 2.0 && (dy - h).abs() < 2.0);
        }
    }
    /// from anywhere in a widget on the small screen, the straight way to its handle or its bin
    /// never leaves it: a step outside and they would be gone before the pointer got there
    #[test]
    fn the_way_to_the_handle_and_bin_has_no_gap() {
        let inside = |r: [f32; 4], x: f32, y: f32| x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3];
        for o in [[100.0, 100.0, 40.0, 30.0], [300.0, 80.0, 260.0, 60.0], [50.0, 200.0, 90.0, 220.0], [10.0, 40.0, 600.0, 24.0]] {
            let (knob, bin) = knobs(o);
            for to in [knob, bin] {
                let pad = [to.0 - 13.0, to.1 - 13.0, 26.0, 26.0];
                for (fx, fy) in [(0.02, 0.02), (0.5, 0.5), (0.02, 0.98), (0.98, 0.98), (0.98, 0.02), (0.3, 0.05), (0.7, 0.9)] {
                    let from = (o[0] + o[2] * fx, o[1] + o[3] * fy);
                    for k in 0..=400 {
                        let t = k as f32 / 400.0;
                        let (x, y) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                        assert!(inside(o, x, y) || way(o).iter().any(|r| inside(*r, x, y)) || inside(pad, x, y), "{o:?}: from {from:?} to {to:?} leaves at {x} {y}");
                    }
                }
            }
            // (they don't cover each other, and neither is on the widget)
            assert!(bin.1 - knob.1 >= 26.0 && bin.0 - 13.0 > o[0] + o[2]);
        }
    }
    /// one card up: the others lean away as they always did, it stands straight. One coming down as
    /// its neighbour goes up: no card steps aside by more than a little from one frame to the next
    #[test]
    fn the_raised_card_is_as_wide_as_it_shows() {
        let (x, cw) = (1000.0, 200.0);
        // (raised with the pointer on it: its own width, the next card starts at its edge)
        let mut rose = Some(1040.0);
        assert_eq!(picked_span(x, cw, 1040.0, &mut rose), (886.0, 1114.0));
        assert_eq!(rose, None);
        // (raised by its far edge, 0.69 of a card out: still it there, and no further than 4 px on)
        let mut rose = Some(1138.0);
        let (l, r) = picked_span(x, cw, 1138.0, &mut rose);
        assert_eq!((l, r), (886.0, 1142.0));
        assert!(rose.is_some());
        // (the pointer comes onto the card: from then on only what shows)
        assert_eq!(picked_span(x, cw, 1100.0, &mut rose), (886.0, 1114.0));
        assert_eq!(picked_span(x, cw, 1138.0, &mut rose), (886.0, 1114.0));
        // (never wider than it was before)
        let mut rose = Some(700.0);
        assert_eq!(picked_span(x, cw, 700.0, &mut rose).0, 852.0);
    }
    #[test]
    fn cards_lean_without_a_jump() {
        let slots: Vec<f32> = (0..9).map(|i| i as f32 - 4.0).collect();
        let mut up = vec![0.0f32; 9];
        up[4] = 1.0;
        assert_eq!(lean_of(4, &slots, &up), 0.0);
        assert!((lean_of(5, &slots, &up) - 0.42 / 1.35).abs() < 1e-5 && (lean_of(3, &slots, &up) + 0.42 / 1.35).abs() < 1e-5);
        assert!(lean_of(8, &slots, &up) > 0.0 && lean_of(8, &slots, &up) < lean_of(5, &slots, &up));
        // (the pointer goes from card 4 to card 5: 4 comes down in SINK, 5 goes up in RISE, a frame every 4 ms)
        let mut last: Vec<f32> = (0..9).map(|i| lean_of(i, &slots, &up)).collect();
        let mut most = 0.0f32;
        for t in 1..=40 {
            let ms = t as f32 * 4.0;
            up[4] = 1.0 - (ms / SINK).min(1.0);
            up[5] = (ms / RISE).min(1.0);
            let now: Vec<f32> = (0..9).map(|i| lean_of(i, &slots, &up)).collect();
            for i in 0..9 { most = most.max((now[i] - last[i]).abs()); }
            last = now;
        }
        assert!(most < 0.05, "a card stepped {most} of a seat in one frame");
        assert_eq!(last[5], 0.0);
        assert!((last[4] + 0.42 / 1.35).abs() < 1e-5);
    }
    #[test]
    fn four_pixels_make_one() {
        let p = [0xff10_2030, 0x8040_5060, 0x0000_0000, 0xffff_ffff];
        assert_eq!(four(p, 0, 0), p[0]);
        assert_eq!(four([7, 7, 7, 7], 99, 201), 7);
        for (u, v) in [(128, 128), (255, 0), (0, 255), (255, 255), (31, 200)] {
            let got = four(p, u, v).to_ne_bytes();
            for i in 0..4 {
                let b = |k: usize| p[k].to_ne_bytes()[i] as f32;
                let (x, y) = (u as f32 / 256.0, v as f32 / 256.0);
                let want = (b(0) * (1.0 - x) + b(1) * x) * (1.0 - y) + (b(2) * (1.0 - x) + b(3) * x) * y;
                assert!((got[i] as f32 - want).abs() <= 3.0, "{u} {v} part {i}: {} of {want}", got[i]);
            }
        }
    }
    /// a picture turned by nothing and sized by one is itself; turned, it stays inside its box
    #[test]
    fn a_picture_is_laid_where_it_belongs() {
        let mut p = Pixmap::new(40, 20).unwrap();
        p.fill(Color::WHITE);
        let p = Arc::new(p);
        let mut out = vec![0u8; 100 * 100 * 4];
        let mut o = Obj { key: 0, look: Look::Pic(p), x: 50.0, y: 50.0, a: 0.0, k: 1.0, o: 1.0, cut: None };
        let count = |v: &[u8]| v.chunks_exact(4).filter(|p| p[3] > 0).count();
        o.lay(&mut out, 100, 0, [0, 0, 100, 100], 1.0);
        assert_eq!(count(&out), 800);
        for (a, k) in [(90.0, 1.0), (33.0, 1.0), (-120.0, 1.5), (180.0, 0.5), (0.0, 2.0)] {
            out.fill(0);
            (o.a, o.k) = (a, k);
            o.lay(&mut out, 100, 0, [0, 0, 100, 100], 1.0);
            let want = 800.0 * k * k;
            let n = count(&out) as f32;
            assert!((n - want).abs() < want * 0.12 + 40.0, "{a} {k}: {n} of {want}");
            let r = o.rect(1.0);
            for y in 0..100 { for x in 0..100 { if out[(y * 100 + x) * 4 + 3] > 0 { assert!(x as i32 >= r[0] && (x as i32) < r[0] + r[2] && y as i32 >= r[1] && (y as i32) < r[1] + r[3]); } } }
        }
        // (cut into rows, the same picture)
        (o.a, o.k) = (17.0, 1.2);
        let mut whole = vec![0u8; 100 * 100 * 4];
        o.lay(&mut whole, 100, 0, [0, 0, 100, 100], 1.0);
        let mut parts = vec![0u8; 100 * 100 * 4];
        for y in 0..10 { o.lay(&mut parts[y * 4000..(y + 1) * 4000], 100, y as i32 * 10, [0, y as i32 * 10, 100, 10], 1.0); }
        assert!(whole == parts);
    }
}
