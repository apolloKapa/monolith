//! What moves by itself on the newer control center's pages (#120): the record and its sleeve, the
//! song's line, the sound's bars, the sky, and the three scenes with depth (the chip on Monitor, the
//! pillars on Overview, the sheet of waves on Media). A page puts each down as a part as it's drawn;
//! from then on only these are drawn anew, over the page as it was kept (`live`).

use super::*;
use tiny_skia::{FillRule, GradientStop, LinearGradient, Pixmap, Point, SpreadMode};

type Draw = Box<dyn Fn(&mut Painter, &mut PixmapMut, f32)>;
/// a part: where it is (what a frame of it damages), how long till its next picture while it moves
/// (ms), whether it moves now, and its drawing
struct Part {
    at: Vec<[f32; 4]>, gap: u32, alive: Box<dyn Fn() -> bool>, draw: Draw, from: f32,
    /// drawn last when, moving then; how often so far, and what it came out as (each box's pixels):
    /// the window's other canvas gets that, not a drawing of its own
    last: std::cell::Cell<Option<std::time::Instant>>, was: std::cell::Cell<bool>, turn: std::cell::Cell<u32>, pic: std::cell::RefCell<Vec<Vec<u8>>>,
}
/// a box as whole pixels of a canvas: from, to
fn px_box(b: &[f32; 4], from: f32, w: u32, h: u32, s: f32) -> (usize, usize, usize, usize) {
    let (x0, y0) = (((b[0] + from) * s).floor().max(0.0) as usize, (b[1] * s).floor().max(0.0) as usize);
    let (x1, y1) = (((b[0] + from + b[2]) * s).ceil().max(0.0) as usize + 1, ((b[1] + b[3]) * s).ceil().max(0.0) as usize + 1);
    (x0.min(w as usize), y0.min(h as usize), x1.min(w as usize), y1.min(h as usize))
}
impl Part {
    fn paint(&self, p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32) {
        // (its pace counts from here: from the drawing's end, each picture came later by what it took)
        self.last.set(Some(std::time::Instant::now()));
        let row = w as usize * 4;
        let o = (self.from * s).round() as usize;
        let pm = if o == 0 { PixmapMut::from_bytes(canvas, w, h) } else { PixmapMut::from_bytes(&mut canvas[o * 4..o * 4 + row * (h as usize - 1)], w, h - 1) };
        if let Some(mut pm) = pm { (self.draw)(p, &mut pm, s); }
    }
    /// its boxes' pixels as they are on the canvas, kept
    fn keep(&self, canvas: &[u8], w: u32, h: u32, s: f32) {
        let row = w as usize * 4;
        let mut pic = self.pic.borrow_mut();
        pic.resize_with(self.at.len(), Vec::new);
        for (b, o) in self.at.iter().zip(pic.iter_mut()) {
            let (x0, y0, x1, y1) = px_box(b, self.from, w, h, s);
            o.clear();
            for y in y0..y1 { o.extend_from_slice(&canvas[y * row + x0 * 4..y * row + x1.max(x0) * 4]); }
        }
        self.was.set((self.alive)());
        self.turn.set(self.turn.get() + 1);
    }
    fn lay(&self, canvas: &mut [u8], w: u32, h: u32, s: f32) {
        let row = w as usize * 4;
        for (b, o) in self.at.iter().zip(self.pic.borrow().iter()) {
            let (x0, y0, x1, y1) = px_box(b, self.from, w, h, s);
            let n = x1.saturating_sub(x0) * 4;
            if n > 0 { for (y, l) in (y0..y1).zip(o.chunks_exact(n)) { canvas[y * row + x0 * 4..y * row + x0 * 4 + n].copy_from_slice(l); } }
        }
    }
    /// how long till its next picture (ms); None: it's at rest, and was the last time too
    fn wait(&self) -> Option<u32> { (self.was.get() || (self.alive)()).then(|| self.gap.saturating_sub(self.last.get().map_or(self.gap, |t| t.elapsed().as_millis() as u32))) }
}

thread_local! {
    static PARTS: std::cell::RefCell<Vec<Part>> = const { std::cell::RefCell::new(Vec::new()) };
    /// the page without its parts, as last drawn whole
    static BASE: std::cell::RefCell<Option<(Vec<u8>, u32, u32, f32)>> = const { std::cell::RefCell::new(None) };
    /// how far right the canvas a page draws on begins
    static FROM: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    /// which page `BASE` is (each kept one its own number), and the canvases that hold it already
    static HELD: std::cell::RefCell<(u64, Vec<(usize, u64, Vec<u32>)>)> = const { std::cell::RefCell::new((0, Vec::new())) };
    static LEVELS: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
    static GLIDES: std::cell::RefCell<std::collections::HashMap<u64, crate::draw::Tween>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// how far the record is out of its cover (0..1). It slides out as the menu has come in, as its page
/// has, and as another song begins; back in as the song's paused
#[derive(Default)]
struct Slide { tab: Option<usize>, wait: bool, song: String }
thread_local! {
    static SLIDE: std::cell::RefCell<Slide> = std::cell::RefCell::new(Slide::default());
    static COMING_IN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// the menu or the page is still on its way in
pub fn coming_in(on: bool) { COMING_IN.set(on); }
/// the page that's drawn now
pub fn page_is(tab: usize) { SLIDE.with(|s| { let mut s = s.borrow_mut(); if s.tab != Some(tab) { s.tab = Some(tab); s.wait = true; } if COMING_IN.get() { s.wait = true; } }); }
fn slid(id: u64, song: &str, goal: f32) -> f32 {
    let (hold, begin) = SLIDE.with(|s| {
        let mut s = s.borrow_mut();
        let hold = s.wait && COMING_IN.get();
        let begin = std::mem::take(&mut s.wait) || s.song != song;
        if hold { s.wait = true; }
        if s.song != song { s.song = song.to_string(); }
        (hold, begin)
    });
    GLIDES.with(|g| {
        let mut g = g.borrow_mut();
        let t = g.entry(id).or_insert_with(|| crate::draw::Tween::at(0.0));
        if !moves() { *t = crate::draw::Tween::at(goal); return goal; }
        if hold || begin { *t = crate::draw::Tween::at(0.0); }
        if hold { return 0.0; }
        if (t.goal() - goal).abs() > 0.0005 { t.go(goal, crate::draw::ms(if goal > 0.5 { 750.0 } else { 420.0 }), crate::draw::STANDARD); }
        t.now()
    })
}
pub fn begin() { PARTS.with(|p| p.borrow_mut().clear()); FROM.set(0.0); }
pub fn from(x: f32) { FROM.set(x); }
pub fn put(at: [f32; 4], gap: u32, alive: impl Fn() -> bool + 'static, draw: impl Fn(&mut Painter, &mut PixmapMut, f32) + 'static) { puts(vec![at], gap, alive, draw) }
/// one that's in several places. No two parts' boxes may meet: each is put back by itself
pub fn puts(at: Vec<[f32; 4]>, gap: u32, alive: impl Fn() -> bool + 'static, draw: impl Fn(&mut Painter, &mut PixmapMut, f32) + 'static) {
    PARTS.with(|p| p.borrow_mut().push(Part { at, gap, alive: Box::new(alive), draw: Box::new(draw), from: FROM.get(), last: Default::default(), was: Default::default(), turn: Default::default(), pic: Default::default() }));
}
/// all of it gone (the menu's away)
pub fn forget() {
    SLIDE.with(|s| *s.borrow_mut() = Slide::default());
    begin();
    BASE.with(|b| *b.borrow_mut() = None);
    LEVELS.with(|l| l.borrow_mut().clear());
    GLIDES.with(|g| g.borrow_mut().clear());
    COVER.with(|c| *c.borrow_mut() = None);
    VINYL.with(|c| *c.borrow_mut() = None);
    BOARD.with(|c| *c.borrow_mut() = None);
    STILL.with(|c| *c.borrow_mut() = Vec::new());
    SUNG.with(|c| *c.borrow_mut() = Sung::default());
    TONES.with(|c| *c.borrow_mut() = None);
    TONES_SHOWN.with(|c| c.borrow_mut().clear());
}
/// the sound's levels as they're shown now
pub fn hear(l: &[f32]) { LEVELS.with(|v| { let mut v = v.borrow_mut(); v.clear(); v.extend_from_slice(l); }); }
fn level(i: usize, n: usize) -> f32 {
    LEVELS.with(|l| { let l = l.borrow(); if l.is_empty() { return 0.0; } let p = i as f32 / (n.max(2) - 1) as f32 * (l.len() - 1) as f32; let (a, b) = (p as usize, (p as usize + 1).min(l.len() - 1)); (l[a] + (l[b] - l[a]) * (p - a as f32)).clamp(0.0, 1.0) })
}
fn heard() -> bool { LEVELS.with(|l| l.borrow().iter().any(|x| *x > 0.004)) }

/// `goal`, on its way there over `ms` (the first time: there)
pub fn glide(id: u64, goal: f32, ms: f32) -> f32 {
    GLIDES.with(|g| {
        let mut g = g.borrow_mut();
        let t = g.entry(id).or_insert_with(|| crate::draw::Tween::at(goal));
        if (t.goal() - goal).abs() > 0.0005 { if moves() { t.go(goal, crate::draw::ms(ms), crate::draw::OUT_CUBIC); } else { *t = crate::draw::Tween::at(goal); } }
        t.now()
    })
}
/// `goal` from nothing, the first time it's asked for since `renew`
pub fn rise(id: u64, goal: f32, ms: f32) -> f32 {
    GLIDES.with(|g| { g.borrow_mut().entry(id).or_insert_with(|| crate::draw::Tween::at(if moves() { 0.0 } else { goal })); });
    glide(id, goal, ms)
}
/// what's read once a second, on its way at one pace until the next reading (the first: up from nothing)
fn flow(id: u64, goal: f32) -> f32 {
    GLIDES.with(|g| {
        let mut g = g.borrow_mut();
        let new = !g.contains_key(&id);
        let t = g.entry(id).or_insert_with(|| crate::draw::Tween::at(if moves() { 0.0 } else { goal }));
        if (t.goal() - goal).abs() > 0.0005 { if moves() { t.go(goal, crate::draw::ms(if new { 800.0 } else { 1050.0 }), if new { crate::draw::OUT_CUBIC } else { [0.3, 0.3, 0.7, 0.7] }); } else { *t = crate::draw::Tween::at(goal); } }
        t.now()
    })
}
pub fn renew(ids: &[u64]) { GLIDES.with(|g| { let mut g = g.borrow_mut(); for i in ids { g.remove(i); } }); }
fn gliding(id: u64) -> bool { GLIDES.with(|g| g.borrow().get(&id).is_some_and(|t| t.moving())) }
fn moves() -> bool { crate::draw::animations_on() && !crate::draw::reduced_motion() && !crate::draw::still() }
pub fn moving_on() -> bool { moves() }
pub fn on_way(id: u64) -> bool { gliding(id) }
/// seconds, for what drifts (stands still with animations off: posed)
fn time() -> f32 { if moves() { (crate::draw::clock() % 3600.0) as f32 } else { 4.2 } }

/// the page as it is now kept, then its parts drawn on it
pub fn keep(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32) {
    if PARTS.with(|l| l.borrow().is_empty()) { BASE.with(|b| *b.borrow_mut() = None); return; }
    BASE.with(|b| { let mut b = b.borrow_mut(); match b.as_mut().filter(|b| b.0.len() == canvas.len()) { Some(b) => { b.0.copy_from_slice(canvas); (b.1, b.2, b.3) = (w, h, s); } None => *b = Some((canvas.to_vec(), w, h, s)) } });
    over(p, canvas, w, h, s);
    PARTS.with(|l| {
        let l = l.borrow();
        for t in l.iter() { t.keep(canvas, w, h, s); }
        HELD.with(|h| { let mut h = h.borrow_mut(); h.0 += 1; let n = h.0; h.1.clear(); h.1.push((canvas.as_ptr() as usize, n, l.iter().map(|t| t.turn.get()).collect())); });
    });
}
pub fn drop_base() { BASE.with(|b| *b.borrow_mut() = None); HELD.with(|h| h.borrow_mut().1.clear()); }
/// the page as it shows now (none: nothing on it moves, or it isn't kept)
pub fn picture(p: &mut Painter) -> Option<Vec<u8>> {
    let (mut c, w, h, s) = BASE.with(|b| b.borrow().as_ref().map(|b| (b.0.clone(), b.1, b.2, b.3)))?;
    over(p, &mut c, w, h, s);
    Some(c)
}
/// all the parts drawn where they are
pub fn over(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32) { PARTS.with(|l| for t in l.borrow().iter() { t.paint(p, canvas, w, h, s); }); }
/// a frame of the parts alone, over the page as kept: those whose turn it is are drawn anew. Where
/// that was (none of them: an empty list). None: the page isn't kept
pub fn live(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32) -> Option<Vec<[f32; 4]>> {
    BASE.with(|b| {
        let b = b.borrow();
        let b = b.as_ref().filter(|b| b.0.len() == canvas.len() && (b.1, b.2, b.3) == (w, h, s))?;
        let at = canvas.as_ptr() as usize;
        let row = w as usize * 4;
        PARTS.with(|l| HELD.with(|h_| {
            let l = l.borrow();
            let mut held = h_.borrow_mut();
            let n = held.0;
            // (a canvas this page isn't on yet: all of it)
            let i = match held.1.iter().position(|t| t.0 == at && t.1 == n) { Some(i) => i, None => {
                canvas.copy_from_slice(&b.0);
                held.1.retain(|t| t.0 != at);
                if held.1.len() > 5 { held.1.remove(0); }
                held.1.push((at, n, vec![0; l.len()]));
                held.1.len() - 1
            } };
            let on = &mut held.1[i].2;
            let mut out = Vec::new();
            for (t, on) in l.iter().zip(on.iter_mut()) {
                // (a few ms early is its turn too: parts of about the same pace go together)
                if t.wait().is_some_and(|w| w <= 4) {
                    for b_ in &t.at {
                        let (x0, y0, x1, y1) = px_box(b_, t.from, w, h, s);
                        if x1 > x0 { for y in y0..y1 { let (a, z) = (y * row + x0 * 4, y * row + x1 * 4); canvas[a..z].copy_from_slice(&b.0[a..z]); } }
                    }
                    t.paint(p, canvas, w, h, s);
                    t.keep(canvas, w, h, s);
                    out.extend(t.at.iter().map(|b| [b[0] + t.from, b[1], b[2], b[3]]));
                } else if *on != t.turn.get() { t.lay(canvas, w, h, s); }
                *on = t.turn.get();
            }
            Some(out)
        }))
    })
}
/// how long till the parts want another picture (ms); None: they're all at rest
pub fn next() -> Option<u32> { PARTS.with(|l| l.borrow().iter().filter_map(Part::wait).min()) }

/// whether one of them has its turn now
pub fn due() -> bool { next().is_some_and(|w| w <= 4) }

/// something that stands still over what moves: drawn once on nothing, kept, and laid down each time
fn still(pm: &mut PixmapMut, key: impl std::hash::Hash, (x0, y0, x1, y1): (i32, i32, i32, i32), draw: impl FnOnce(&mut PixmapMut)) {
    use std::hash::{Hash, Hasher};
    let (x0, y0) = (x0.max(0), y0.max(0));
    let (x1, y1) = (x1.min(pm.width() as i32), y1.min(pm.height() as i32));
    if x0 >= x1 || y0 >= y1 { return; }
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    (key, x0, y0, x1, y1).hash(&mut hs);
    let k = hs.finish();
    STILL.with(|l| {
        let mut l = l.borrow_mut();
        if !l.iter().any(|t| t.0 == k) {
            // (drawn at its own place, then only its box kept)
            let Some(mut whole) = crate::draw::scratch(x1 as u32, y1 as u32) else { return };
            draw(&mut whole.as_mut());
            let Some(mut own) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
            let (a, b) = (whole.width() as usize * 4, own.width() as usize * 4);
            for r in 0..own.height() as usize { let i = (y0 as usize + r) * a + x0 as usize * 4; own.data_mut()[r * b..(r + 1) * b].copy_from_slice(&whole.data()[i..i + b]); }
            if l.len() >= 6 { l.remove(0); }
            l.push((k, own));
        }
        if let Some(t) = l.iter().find(|t| t.0 == k) { crate::draw::blit_over(pm, &t.1, x0, y0, None); }
    });
}
thread_local! { static STILL: std::cell::RefCell<Vec<(u64, Pixmap)>> = const { std::cell::RefCell::new(Vec::new()) }; }

/// a part's own small layer: `draw` on it with (x, y) as its corner's place, laid where it goes
/// (`only`: just these boxes of it)
fn layered(pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), s: f32, only: &[[f32; 4]], draw: impl FnOnce(&mut PixmapMut, f32, f32)) {
    let Some(mut layer) = crate::draw::scratch((w * s).ceil().max(1.0) as u32, (h * s).ceil().max(1.0) as u32) else { return };
    let (ox, oy) = ((x * s).round(), (y * s).round());
    draw(&mut layer.as_mut(), x - ox / s, y - oy / s);
    if only.is_empty() { crate::draw::blit_over(pm, &layer, ox as i32, oy as i32, None); }
    for g in only { crate::draw::blit_over(pm, &layer, ox as i32, oy as i32, Some(((g[0] * s).round() as i32, (g[1] * s).round() as i32, ((g[0] + g[2]) * s).round() as i32, ((g[1] + g[3]) * s).round() as i32))); }
}

// ── small things ──

pub fn a(c: Color, k: f32) -> Color { alpha(c, k) }
fn white(k: f32) -> Color { Color::from_rgba(1.0, 1.0, 1.0, k.clamp(0.0, 1.0)).unwrap_or(Color::WHITE) }
fn black(k: f32) -> Color { Color::from_rgba(0.0, 0.0, 0.0, k.clamp(0.0, 1.0)).unwrap_or(Color::BLACK) }
fn path(pts: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    let mut b = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() { if i == 0 { b.move_to(*x, *y); } else { b.line_to(*x, *y); } }
    if close { b.close(); }
    b.finish()
}
fn poly(pm: &mut PixmapMut, pts: &[(f32, f32)], c: Color) {
    let Some(p) = path(pts, true) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(c);
    pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
}
/// the same with rough edges, a good deal quicker: for what's covered along them
fn quick(pm: &mut PixmapMut, pts: &[(f32, f32)], c: Color) {
    let Some(p) = path(pts, true) else { return };
    let mut paint = Paint { anti_alias: false, ..Default::default() };
    paint.set_color(c);
    pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
}
fn poly_down(pm: &mut PixmapMut, pts: &[(f32, f32)], (y0, y1): (f32, f32), c0: Color, c1: Color) {
    let Some(p) = path(pts, true) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let Some(sh) = LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1.max(y0 + 0.5)), vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)], SpreadMode::Pad, Transform::identity()) else { return };
    paint.shader = sh;
    pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
}
fn stroke(pm: &mut PixmapMut, pts: &[(f32, f32)], close: bool, w: f32, c: Color) {
    let Some(p) = path(pts, close) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(c);
    pm.stroke_path(&p, &paint, &Stroke { width: w, line_cap: LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, Transform::identity(), None);
}

/// a small graph: a line `1` thick with a light fill under it (each 0..1, the newest at the right)
#[allow(clippy::too_many_arguments)]
pub fn graph(pm: &mut PixmapMut, vals: &[f32], (x, y, w, h): (f32, f32, f32, f32), s: f32, col: Color) {
    let n = vals.len();
    if n < 2 { Painter::pill_plain(pm, x * s, (y + h - 1.0) * s, w * s, s, 0.0, alpha(col, 0.35)); return; }
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n * 4);
    let at = |i: i32| vals[i.clamp(0, n as i32 - 1) as usize].clamp(0.0, 1.0);
    // (rounded between the readings, never past them)
    for i in 0..(n - 1) * 6 + 1 {
        let (k, f) = ((i / 6) as i32, (i % 6) as f32 / 6.0);
        let (p0, p1, p2, p3) = (at(k - 1), at(k), at(k + 1), at(k + 2));
        let v = p1 + 0.5 * f * ((p2 - p0) + f * ((2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) + f * (3.0 * (p1 - p2) + p3 - p0)));
        let v = v.clamp(p1.min(p2), p1.max(p2));
        pts.push(((x + w * i as f32 / ((n - 1) * 6) as f32) * s, (y + h - 1.0 - v * (h - 3.0)) * s));
    }
    let mut under = pts.clone();
    under.push(((x + w) * s, (y + h) * s));
    under.push((x * s, (y + h) * s));
    poly(pm, &under, alpha(col, 0.15));
    stroke(pm, &pts, false, 1.4 * s, col);
}

/// a gauge: a ring with a part of it lit, from 150° round to 390°; the part glides to its value
#[allow(clippy::too_many_arguments)]
pub fn gauge(pm: &mut PixmapMut, id: u64, (cx, cy, d, thick): (f32, f32, f32, f32), s: f32, value: f32, col: Color, track: Color) {
    let r = d / 2.0 - thick / 2.0;
    arc(pm, (cx, cy), (r, r), 0.0, 360.0, thick, s, track);
    let v = value.clamp(0.0, 1.0);
    put([cx - d / 2.0 - 1.0, cy - d / 2.0 - 1.0, d + 2.0, d + 2.0], 33, move || gliding(id), move |_, pm, s| {
        let k = rise(id, v, 300.0);
        if k > 0.002 { arc(pm, (cx, cy), (r, r), 150.0, 240.0 * k, thick, s, col); }
    });
}
#[allow(clippy::too_many_arguments)]
fn arc(pm: &mut PixmapMut, (cx, cy): (f32, f32), (rx, ry): (f32, f32), start: f32, sweep: f32, thick: f32, s: f32, col: Color) {
    let n = ((sweep.abs() / 3.0).ceil() as usize).max(2);
    let pts: Vec<_> = (0..=n).map(|i| { let t = (start + sweep * i as f32 / n as f32).to_radians(); ((cx + rx * t.cos()) * s, (cy + ry * t.sin()) * s) }).collect();
    stroke(pm, &pts, false, thick * s, col);
}

/// a part of a ring, from `start` over `sweep` degrees
#[allow(clippy::too_many_arguments)]
pub fn ring_part(pm: &mut PixmapMut, (cx, cy): (f32, f32), r: f32, start: f32, sweep: f32, thick: f32, s: f32, col: Color) {
    let n = ((sweep.abs() / 3.0).ceil() as usize).max(2);
    let pts: Vec<_> = (0..=n).map(|i| { let t = (start + sweep * i as f32 / n as f32).to_radians(); ((cx + r * t.cos()) * s, (cy + r * t.sin()) * s) }).collect();
    let Some(p) = path(&pts, false) else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.stroke_path(&p, &paint, &Stroke { width: thick * s, line_cap: LineCap::Butt, ..Default::default() }, Transform::identity(), None);
}

/// a day hour by hour: its line with a light fill, a dot an hour, the peak marked and named, the
/// hours still to come dashed. Drawn in from the left the first time it shows
#[allow(clippy::too_many_arguments)]
pub fn day_line(id: u64, (x, y, w, h): (f32, f32, f32, f32), line: Vec<(f32, f32)>, ahead: Vec<(f32, f32)>, base: f32, top: Option<((f32, f32), String)>, col: Color, text: Color, card: Color) {
    put([x, y, w, h], 16, move || gliding(id), move |p, pm, s| {
        let k = rise(id, 1.0, 750.0);
        let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) else { return };
        let mut lm = layer.as_mut();
        let px = |l: &[(f32, f32)]| -> Vec<(f32, f32)> { l.iter().map(|t| (t.0 * s, t.1 * s)).collect() };
        if let (Some(a), Some(b)) = (line.first(), line.last()) {
            let mut under = px(&line);
            under.push((b.0 * s, base * s));
            under.push((a.0 * s, base * s));
            let high = line.iter().map(|t| t.1).fold(base, f32::min);
            poly_down(&mut lm, &under, (high * s, base * s), alpha(col, 0.50), alpha(col, 0.02));
            stroke(&mut lm, &px(&line), false, 2.0 * s, col);
            let mut l = vec![*b];
            l.extend(ahead.iter().copied());
            if l.len() > 1 {
                if let Some(pa) = path(&px(&l), false) {
                    let mut paint = Paint { anti_alias: true, ..Default::default() };
                    paint.set_color(alpha(col, 0.8));
                    lm.stroke_path(&pa, &paint, &Stroke { width: 1.8 * s, dash: tiny_skia::StrokeDash::new(vec![5.0 * s, 4.0 * s], 0.0), ..Default::default() }, Transform::identity(), None);
                }
            }
        }
        let dot = |lm: &mut PixmapMut, (cx, cy): (f32, f32), r: f32, c: Color| Painter::pill_plain(lm, (cx - r) * s, (cy - r) * s, 2.0 * r * s, 2.0 * r * s, r * s, c);
        for t in &line { dot(&mut lm, *t, 2.6, card); dot(&mut lm, *t, 1.8, col); }
        for t in &ahead { dot(&mut lm, *t, 3.0, col); dot(&mut lm, *t, 1.7, card); }
        if let Some((at, say)) = &top {
            let mut yy = at.1 + 8.0;
            while yy < base - 1.0 { Painter::pill_plain(&mut lm, (at.0 - 0.5) * s, yy * s, s, 3.0 * s, 0.0, alpha(col, 0.5)); yy += 6.0; }
            dot(&mut lm, *at, 7.0, alpha(col, 0.25));
            dot(&mut lm, *at, 4.6, col);
            let tw = p.width_k(say, 11.0 * s, 5) / s;
            let tx = if at.0 + 12.0 + tw > x + w { at.0 - 12.0 - tw } else { at.0 + 12.0 };
            p.text_k(&mut lm, say, tx * s, (at.1 - 11.0).max(y + 7.0) * s, 11.0 * s, text, 5);
        }
        crate::draw::blit_clip(pm, &layer, x * s, y * s, w * k * s, h * s);
    });
}

// ── the song ──

thread_local! {
    static COVER: std::cell::RefCell<Option<(String, Pixmap)>> = const { std::cell::RefCell::new(None) };
    static VINYL: std::cell::RefCell<Option<(String, Pixmap)>> = const { std::cell::RefCell::new(None) };
    static TONES: std::cell::RefCell<Option<(String, [Color; 3])>> = const { std::cell::RefCell::new(None) };
    /// the three as they're shown (for each accent asked with): on their way to the next cover's
    static TONES_SHOWN: std::cell::RefCell<Vec<([u8; 4], [crate::draw::Hue; 3])>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn art_key(a: Option<&Pixmap>) -> String { a.map_or(String::new(), |a| format!("{:?} {}", crate::draw::pic_key(a), a.width())) }

/// a cover's three colours, dark to light (none: the accent's own three), as they're shown now:
/// the next song's cover has others, and they go over to those (they jumped)
pub fn tones(accent: Color) -> [Color; 3] {
    let want = tones_of(accent);
    let a = accent.to_color_u8();
    let key = [a.red(), a.green(), a.blue(), a.alpha()];
    TONES_SHOWN.with(|g| {
        let mut g = g.borrow_mut();
        match g.iter_mut().find(|e| e.0 == key) {
            Some(e) => { for (h, to) in e.1.iter_mut().zip(want) { h.go(to, crate::draw::HUE_MS); } std::array::from_fn(|i| e.1[i].now().0) }
            None => { if g.len() >= 6 { g.remove(0); } g.push((key, want.map(crate::draw::Hue::at))); want }
        }
    })
}
/// (still on their way: what's drawn in them is drawn again)
pub fn tones_moving() -> bool { TONES_SHOWN.with(|g| g.borrow().iter().any(|e| e.1.iter().any(|h| h.now().1))) }
/// a cover's three colours themselves
fn tones_of(accent: Color) -> [Color; 3] {
    crate::island::with_art(|art| {
        let key = format!("{} {:?}", art_key(art), accent.to_color_u8());
        TONES.with(|t| {
            let mut t = t.borrow_mut();
            if let Some(k) = t.as_ref().filter(|k| k.0 == key) { return k.1; }
            let main = crate::mediapage::tone(art, accent);
            // (its pixels by how bright they are, in three parts, each part's colour leaning on what's coloured in it)
            let mut px: Vec<(f32, [f32; 3], f32)> = art.map(|a| { let step = (a.pixels().len() / 900).max(1); a.pixels().iter().step_by(step).filter(|p| p.alpha() > 0).map(|p| {
                let c = p.demultiply();
                let (r, g, b) = (c.blue() as f32 / 255.0, c.green() as f32 / 255.0, c.red() as f32 / 255.0);
                (0.3 * r + 0.59 * g + 0.11 * b, [r, g, b], 0.08 + (r.max(g).max(b) - r.min(g).min(b)))
            }).collect() }).unwrap_or_default();
            px.sort_by(|a, b| a.0.total_cmp(&b.0));
            let part = |i: usize, want: f32| -> Color {
                let n = px.len();
                if n < 30 { return crate::draw::lerp(main, if i == 0 { Color::BLACK } else { Color::WHITE }, [0.45, 0.0, 0.6][i]); }
                let l = &px[n * i / 3..n * (i + 1) / 3];
                let sum: f32 = l.iter().map(|x| x.2).sum();
                let m: [f32; 3] = std::array::from_fn(|c| l.iter().map(|x| x.1[c] * x.2).sum::<f32>() / sum.max(0.001));
                // (bright enough to be seen on the dark card, and apart from each other)
                let lum = (0.3 * m[0] + 0.59 * m[1] + 0.11 * m[2]).max(0.02);
                let k = (want / lum).clamp(0.7, 5.0);
                let grey = want.min(1.0);
                let f = |x: f32| ((x * k).min(1.0) * 0.85 + grey * 0.15).clamp(0.0, 1.0);
                crate::draw::c((f(m[0]) * 255.0) as u8, (f(m[1]) * 255.0) as u8, (f(m[2]) * 255.0) as u8, 255)
            };
            let got = [part(0, 0.32), if art.is_some() { main } else { part(1, 0.6) }, part(2, 0.86)];
            *t = Some((key, got));
            got
        })
    })
}

/// a black record `d` px across: its grooves, the label with the cover in it, the hole
fn vinyl(d: f32, art: Option<&Pixmap>, tone: Color) -> Option<Pixmap> {
    let n = d.ceil().max(4.0) as u32;
    let mut pic = Pixmap::new(n, n)?;
    let (c, r) = (n as f32 / 2.0, d / 2.0);
    let round = |pic: &mut Pixmap, r: f32, col: Color| { if let Some(p) = PathBuilder::from_circle(c, c, r) { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(col); pic.fill_path(&p, &q, FillRule::Winding, Transform::identity(), None); } };
    let ring = |pic: &mut Pixmap, r: f32, w: f32, col: Color| { if let Some(p) = PathBuilder::from_circle(c, c, r) { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(col); pic.stroke_path(&p, &q, &Stroke { width: w, ..Default::default() }, Transform::identity(), None); } };
    round(&mut pic, r - 0.5, crate::draw::c(22, 21, 24, 255));
    let mut k = 0.40;
    let mut i = 0;
    while k < 0.97 { ring(&mut pic, r * k, 1.0, if i % 4 == 3 { black(0.55) } else { white(0.055) }); k += 0.036; i += 1; }
    ring(&mut pic, r - 1.0, 1.0, white(0.16));
    // (two bands of light across it: they turn with it, so the turning is seen)
    for (from, kk) in [(28.0f32, 0.10), (208.0, 0.075)] {
        for j in 0..5 {
            let half = 17.0 - j as f32 * 3.2;
            let mut b = vec![(c, c)];
            for m in 0..=8 { let t = (from - half + 2.0 * half * m as f32 / 8.0).to_radians(); b.push((c + (r - 1.5) * t.cos(), c + (r - 1.5) * t.sin())); }
            if let Some(p) = path(&b, true) { let mut q = Paint { anti_alias: true, ..Default::default() }; q.set_color(white(kk / 4.0)); pic.fill_path(&p, &q, FillRule::Winding, Transform::identity(), None); }
        }
    }
    let lr = r * 0.36;
    round(&mut pic, lr, tone);
    if let Some(a) = art {
        let mut m = tiny_skia::Mask::new(n, n)?;
        if let Some(p) = PathBuilder::from_circle(c, c, lr - 1.0) { m.fill_path(&p, FillRule::Winding, true, Transform::identity()); }
        let z = 2.0 * lr / a.width().min(a.height()).max(1) as f32;
        pic.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, opacity: 0.9, ..Default::default() }, Transform::from_row(z, 0.0, 0.0, z, c - a.width() as f32 * z / 2.0, c - a.height() as f32 * z / 2.0), Some(&m));
    }
    ring(&mut pic, lr, 1.2, black(0.35));
    round(&mut pic, r * 0.045, crate::draw::c(12, 12, 14, 255));
    Some(pic)
}

/// the cover at (x, y), `cv` across, its record half out of it while the song plays and back in it
/// when it's paused (`has`: there's a song)
#[allow(clippy::too_many_arguments)]
pub fn sleeve(x: f32, y: f32, cv: f32, song: &str, playing: bool, control: Color, ink: Color, accent: Color) {
    use crate::songline::{speed, spun, winding, wound, Of::Shell};
    let id = crate::draw::mid("hubdisc", 0);
    let (has, song) = (!song.is_empty(), song.to_string());
    put([x - 12.0, y - 7.0, cv * 1.5 + 24.0, cv + 24.0], 16, move || gliding(id) || tones_moving() || (has && (speed(Shell) > 0.0 || winding(Shell)) && moves()), move |p, pm, s| {
        let out = slid(id, &song, (has && playing) as u8 as f32);
        // (its ground, its picture and its rim all exactly this round: with Roundness on them again
        // the rim ran across the picture)
        let r = crate::draw::theme_corner(cv, 4.0).min(18.0);
        crate::island::with_art(|art| {
            let art = art.filter(|_| has);
            if out > 0.004 {
                let d = (cv * 0.88 * s).round();
                let tone = tones(accent)[1];
                let key = format!("{d} {} {:?}", art_key(art), tone.to_color_u8());
                VINYL.with(|c| {
                    let mut c = c.borrow_mut();
                    if c.as_ref().is_none_or(|k| k.0 != key) { *c = vinyl(d, art, tone).map(|v| (key, v)); }
                    let Some((_, v)) = c.as_ref() else { return };
                    let z = 0.94 + 0.06 * out;
                    let (cx, cy) = ((x + cv / 2.0 + cv * 0.47 * out) * s, (y + cv / 2.0) * s);
                    // (it rolls out of the cover, and back in)
                    let turn = ((spun(Shell) * 45.0 - wound(Shell) * 360.0) % 360.0) as f32 - 300.0 * (1.0 - out);
                    let half = v.width() as f32 / 2.0;
                    let at = Transform::from_translate(-half, -half).post_scale(z, z).post_rotate(if moves() { turn } else { 0.0 }).post_translate(cx, cy);
                    // (a dark rim under it, where it goes past the picture: the rest is under the record)
                    for i in 0..3 { let e = i as f32 * 1.6 + 0.8; ring_part(pm, (cx / s, cy / s + 1.2), d / 2.0 / s + e, -80.0, 160.0, 1.7, s, black((0.15 - 0.05 * i as f32) * out)); }
                    pm.draw_pixmap(0, 0, v.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, at, None);
                });
            }
            // (the picture with its shadow, kept: `pad` round it for that)
            let n = (cv * s).round().max(2.0);
            let pad = (13.0 * s).round();
            let key = format!("{n} {r} {} {:?} {:?}", art_key(art), control.to_color_u8(), ink.to_color_u8());
            COVER.with(|c| {
                let mut c = c.borrow_mut();
                if c.as_ref().is_none_or(|k| k.0 != key) {
                    crate::draw::exact(|| {
                    let mut one = Pixmap::new(n as u32, n as u32);
                    if let Some(pic) = &mut one {
                        let mut m = pic.as_mut();
                        Painter::pill_plain(&mut m, 0.0, 0.0, n, n, r * s, control);
                        match art { Some(a) => crate::wfaces::cover(&mut m, a, 0.0, 0.0, n, n, r * s, 1.0), None => glyph(p, &mut m, if has { "music_note" } else { "music_off" }, cv / 2.0, cv / 2.0, cv * 0.34, alpha(ink, 0.45), s) }
                        // (the light along its edge)
                        Painter::ring_plain(&mut m, 0.0, 0.0, n, n, r * s, s.max(1.0), white(0.16));
                    }
                    *c = one.zip(Pixmap::new((n + 2.0 * pad) as u32, (n + 2.0 * pad) as u32)).map(|(one, mut all)| {
                        let mut m = all.as_mut();
                        for i in 0..7 { let e = i as f32 * 1.6; Painter::pill_plain(&mut m, pad - e * s, pad + (5.0 - e * 0.5) * s, n + 2.0 * e * s, n + 1.4 * e * s, (r + e) * s, black(0.055)); }
                        crate::draw::blit_over(&mut m, &one, pad as i32, pad as i32, None);
                        (key, all)
                    });
                    });
                }
                if let Some((_, pic)) = c.as_ref() { crate::draw::blit_over(pm, pic, (x * s).round() as i32 - pad as i32, (y * s).round() as i32 - pad as i32, None); }
            });
        });
    });
}

/// the song's line, wavy while it plays and flat at rest, with a knob
pub fn seek(x: f32, mid: f32, w: f32, live: bool, grab: f32, col: Color, track: Color, knob: Color) {
    use crate::songline::{line, waves, Of::Shell};
    put([x - 9.0, mid - 9.0, w + 18.0, 18.0], 16, move || live && waves(Shell), move |_, pm, s| {
        if !live { Painter::pill_plain(pm, x * s, (mid - 2.0) * s, w * s, 4.0 * s, 2.0 * s, track); return; }
        let (pos, len) = song();
        let f = if len > 0.0 { (pos / len).clamp(0.0, 1.0) as f32 } else { 0.0 };
        line(pm, Shell, x, mid, w, f, 4.0, s, col, track);
        // (bigger under the pointer, and while it's held)
        let r = 5.0 + 2.5 * grab;
        if grab > 0.01 { Painter::pill_plain(pm, (x + w * f - r - 1.5 * grab) * s, (mid - r - 1.5 * grab) * s, (2.0 * r + 3.0 * grab) * s, (2.0 * r + 3.0 * grab) * s, (r + 1.5 * grab) * s, alpha(knob, 0.22 * grab)); }
        Painter::pill_plain(pm, (x + w * f - r) * s, (mid - r) * s, 2.0 * r * s, 2.0 * r * s, r * s, knob);
    });
}

// ── the words being sung ──

/// a line of the song: which one, its text (none: only music there), its translation, its words
#[derive(Clone, Default, PartialEq)]
pub struct Verse { pub at: usize, pub line: String, pub tr: String, pub sung: Vec<crate::lyrics::Word> }
/// the line shown, the one before it (on its way out), when it came
#[derive(Default)]
struct Sung { now: Verse, was: Option<Verse>, since: Option<std::time::Instant> }
thread_local! { static SUNG: std::cell::RefCell<Sung> = std::cell::RefCell::new(Sung::default()); }
const TURN: f32 = 560.0;
/// written from the right: its words are laid out by the text's own rules, so it's drawn whole
fn from_right(t: &str) -> bool { t.chars().any(|c| matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFEFC)) }
/// how long word `i` is sung: till the next one, within reason
fn held(l: &[crate::lyrics::Word], i: usize) -> f32 { l.get(i + 1).map_or(0.45, |n| n.t - l[i].t).clamp(0.14, 0.75) }

/// the line being sung: a new one glides up into its place as the old one leaves, and each word
/// lights up, lifted a little, as it's sung. Only music: the note floats
pub fn verse((x, y, w, h): (f32, f32, f32, f32), v: Verse, playing: bool, text: Color, sub: Color) {
    SUNG.with(|s| {
        let mut s = s.borrow_mut();
        if s.now.at != v.at || s.now.line != v.line {
            let first = s.since.is_none();
            let was = std::mem::take(&mut s.now);
            s.was = (!first && moves()).then_some(was);
            s.since = Some(std::time::Instant::now());
        }
        s.now = v;
    });
    let gone = || SUNG.with(|s| s.borrow().since.map_or(1e6, |t| t.elapsed().as_secs_f32() * 1000.0 * crate::draw::anim_speed().max(0.2)));
    let alive = move || moves() && SUNG.with(|s| {
        let s = s.borrow();
        if s.was.is_some() { return true; }
        if !playing { return false; }
        if s.now.line.is_empty() { return true; }
        let n = s.now.sung.len();
        n > 0 && !from_right(&s.now.line) && (song().0 as f32) < s.now.sung[n - 1].t + held(&s.now.sung, n - 1) + 0.1
    });
    let dim = if playing { 1.0 } else { 0.6 };
    put([x, y, w, h], 16, alive, move |p, pm, s| {
        let ms = gone();
        let (now, was, back) = SUNG.with(|s| {
            let mut s = s.borrow_mut();
            if ms >= TURN { s.was = None; }
            (s.now.clone(), s.was.clone(), s.was.as_ref().is_some_and(|w| w.at > s.now.at))
        });
        layered(pm, (x, y, w, h), s, &[], |lm, x, y| {
            let way = if back { -1.0 } else { 1.0 };
            let area = (x + 4.0, y, w - 6.0, h);
            if let Some(was) = was {
                let q = (ms / 320.0).clamp(0.0, 1.0);
                let e = crate::draw::curve(crate::draw::STANDARD, q);
                one_verse(p, lm, area, &was, None, |_| (-26.0 * e * way, (1.0 - q) * dim), text, sub, s);
                // (the words of the new one come up one a little after the other)
                one_verse(p, lm, area, &now, Some(song().0 as f32), |i| { let q = ((ms - 90.0 - 26.0 * i.min(8) as f32) / 340.0).clamp(0.0, 1.0); let e = crate::draw::curve(crate::draw::OUT_CUBIC, q); (24.0 * (1.0 - e) * way, e * dim) }, text, sub, s);
            } else { one_verse(p, lm, area, &now, Some(song().0 as f32), |_| (0.0, dim), text, sub, s); }
        });
    });
}
/// one line in its box, in two rows at most, its translation under it. `pos`: where the song is (none:
/// all of it sung); `put`: how far each word is from its place, and how much of it shows
#[allow(clippy::too_many_arguments)]
fn one_verse(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), v: &Verse, pos: Option<f32>, put: impl Fn(usize) -> (f32, f32), text: Color, sub: Color, s: f32) {
    const PX: f32 = 15.0;
    const ROW: f32 = 19.0;
    if v.line.is_empty() {
        // (only music: three notes, up and down one after another)
        let (dy, a) = put(0);
        for i in 0..3 {
            let q = (time() * 2.6 - i as f32 * 0.75).sin();
            p.text_k(pm, "\u{266a}", (x + 17.0 * i as f32) * s, (y + h / 2.0 + dy - 3.2 * q) * s, PX * s, alpha(text, a * (0.55 + 0.35 * q)), 5);
        }
        return;
    }
    // (word by word when their times are known and nothing in it is written from the right)
    let own: Vec<(String, bool)> = v.sung.iter().map(|w| (w.text.clone(), w.space)).collect();
    let timed = !own.is_empty() && !from_right(&v.line);
    let mut rows: Vec<Vec<(usize, String, f32)>> = vec![Vec::new()];
    if timed {
        let (mut at, mut row) = (0.0, String::new());
        for (i, (t, space)) in own.iter().enumerate() {
            let wd = p.width_k(t, PX * s, 5) / s;
            if at + wd > w && !row.is_empty() { rows.push(Vec::new()); at = 0.0; row.clear(); }
            rows.last_mut().unwrap().push((i, t.clone(), at));
            row.push_str(t);
            if *space { row.push(' '); }
            // (measured with what's before it: as wide as the line written in one)
            at = p.width_k(&row, PX * s, 5) / s;
            if *space && row.ends_with(' ') { let one = p.width_k("a a", PX * s, 5) / s - p.width_k("aa", PX * s, 5) / s; at = at.max(p.width_k(row.trim_end(), PX * s, 5) / s + one); }
        }
    } else { rows = crate::faces::wrap_pub(p, &crate::i18n::theirs(&v.line), PX * s, w * s, 5).into_iter().enumerate().map(|(i, l)| vec![(i, l, 0.0)]).collect(); }
    // (more than two rows: the two with the word being sung)
    let many = rows.len();
    let from = match pos.filter(|_| timed && many > 2) {
        Some(at) => rows.iter().position(|r| r.iter().any(|w| v.sung[w.0].t + held(&v.sung, w.0) > at)).unwrap_or(many - 1).min(many - 2),
        None => 0,
    };
    let shown = many.min(2);
    let all = shown as f32 * ROW + if v.tr.is_empty() { 0.0 } else { 18.0 };
    let mut yy = y + (h - all) / 2.0 + 9.5;
    for (n, r) in rows.iter().enumerate().skip(from).take(2) {
        // (more of it after these two)
        let more = n == from + 1 && n + 1 < many;
        for (k, (i, t, at)) in r.iter().enumerate() {
            let t = &if more && k + 1 == r.len() { format!("{t}…") } else { t.clone() };
            let (dy, a) = put(*i);
            let (mut lift, mut lit) = (0.0, 1.0);
            if let (Some(pos), true, true) = (pos, timed, moves()) {
                let q = ((pos - v.sung[*i].t) / held(&v.sung, *i)).clamp(0.0, 1.0);
                let up = (q * 2.2).min(1.0);
                lit = 0.36 + 0.64 * up * up * (3.0 - 2.0 * up);
                lift = -2.6 * (q * std::f32::consts::PI).sin();
            }
            if a * lit > 0.004 { p.text_k(pm, t, (x + at) * s, (yy + dy + lift) * s, PX * s, alpha(text, a * lit), 5); }
        }
        yy += ROW;
    }
    if !v.tr.is_empty() {
        let (dy, a) = put(own.len().min(6));
        let t = p.fit(&crate::i18n::theirs(&v.tr), 12.0 * s, 0, w * s);
        p.text_k(pm, &t, x * s, (yy + dy) * s, 12.0 * s, alpha(sub, a), 0);
    }
}

/// the sound: `n` rounded bars both ways from a middle line; flat with nothing heard
#[allow(clippy::too_many_arguments)]
pub fn capsules((x, y, w, h): (f32, f32, f32, f32), n: usize, playing: bool, col: Color) {
    let id = crate::draw::mid("hubcaps", (y * 3.0) as usize);
    put([x - 4.0, y - 4.0, w + 8.0, h + 8.0], 16, move || heard() || gliding(id), move |_, pm, s| {
        let k = glide(id, if playing { 1.0 } else { 0.5 }, 300.0);
        let step = w / n as f32;
        let bw = (step * 0.66).max(1.5);
        let mid = y + h / 2.0;
        Painter::pill_plain(pm, x * s, (mid - 0.5) * s, w * s, s, 0.0, alpha(col, 0.14));
        for i in 0..n {
            let v = level(i, n);
            let bh = (v * h).max(h * 0.06).max(2.0);
            let bx = x + i as f32 * step + (step - bw) / 2.0;
            // (a little light round the loud ones)
            if v > 0.3 { Painter::pill_plain(pm, (bx - 1.5) * s, (mid - bh / 2.0 - 1.5) * s, (bw + 3.0) * s, (bh + 3.0) * s, (bw / 2.0 + 1.5) * s, alpha(col, 0.10 * v)); }
            Painter::pill_plain(pm, bx * s, (mid - bh / 2.0) * s, bw * s, bh * s, bw / 2.0 * s, alpha(col, (0.55 + 0.35 * v) * k));
        }
    });
}

/// how deep the sea goes: its far row and its near one
const FAR: f32 = 5.2;
const NEAR: f32 = 0.58;
const ROWS: usize = 64;
/// the sound's shape across the sea
const BANDS: usize = 20;
#[derive(Default)]
struct Sea { last: Option<std::time::Instant>, phase: f32, due: f32, past: std::collections::VecDeque<[f32; BANDS]>, now: [f32; BANDS], mask: Option<(String, Vec<u8>)> }
thread_local! { static SEA: std::cell::RefCell<Sea> = std::cell::RefCell::new(Sea::default()); }
fn soft(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// the sea of waves: one smooth surface with depth in the card (`x`..`w`: its right part), coming in
/// at the right edge and down to the bottom one, and gone past them. What's heard comes in far off
/// and rolls nearer. It's lit from the upper left, in the cover's three colours, a fine line along
/// each second row; the far end fades away, and so does its left (`r`: the card's corner, pixels).
/// `c` over one pixel, `a` of it
fn dab(lm: &mut PixmapMut, x: i32, y: i32, c: [f32; 3], a: f32) {
    if a <= 0.003 || x < 0 || y < 0 || x >= lm.width() as i32 || y >= lm.height() as i32 { return; }
    let (o, a) = ((y as usize * lm.width() as usize + x as usize) * 4, a.min(1.0));
    let d = lm.data_mut();
    for (n, v) in [c[0] * 255.0, c[1] * 255.0, c[2] * 255.0, 255.0].into_iter().enumerate() { d[o + n] = (v * a + d[o + n] as f32 * (1.0 - a) + 0.5) as u8; }
}
fn rgb(c: Color) -> [f32; 3] { [c.red(), c.green(), c.blue()] }
fn mix3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k) }
/// smooth noise (0..1), round again every `per` along x
fn noise(x: f32, y: f32, per: i32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (u, v) = (x - fx, y - fy);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let at = |i: i32, j: i32| { let n = (i.rem_euclid(per) as u32).wrapping_mul(374_761_393).wrapping_add((j as u32).wrapping_mul(668_265_263)); let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177); ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0 };
    let (i, j) = (fx as i32, fy as i32);
    let (a, b) = (at(i, j) + (at(i + 1, j) - at(i, j)) * u, at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * u);
    a + (b - a) * v
}
const MOON_W: usize = 256;
const MOON_H: usize = 128;
/// the moon's ground laid out flat: how bright, and how it leans each way (its seas, its craters)
fn moon_map() -> &'static Vec<[f32; 3]> {
    static MAP: std::sync::OnceLock<Vec<[f32; 3]>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        let mut high = vec![0.0f32; MOON_W * MOON_H];
        let mut pale = vec![0.0f32; MOON_W * MOON_H];
        // (craters: where on the ball, how wide)
        let pits: Vec<([f32; 3], f32)> = (0..90).map(|i| {
            let (lon, z) = (fall(i + 3, 12.989) * std::f32::consts::TAU, fall(i + 7, 78.233) * 1.8 - 0.9);
            let r = (1.0 - z * z).sqrt();
            ([r * lon.cos(), z, r * lon.sin()], 0.045 + 0.20 * fall(i + 11, 39.42).powi(4))
        }).collect();
        for j in 0..MOON_H { for i in 0..MOON_W {
            let (lon, lat) = (i as f32 / MOON_W as f32 * std::f32::consts::TAU, (j as f32 + 0.5) / MOON_H as f32 * std::f32::consts::PI);
            let p = [lat.sin() * lon.cos(), -lat.cos(), lat.sin() * lon.sin()];
            let (u, v) = (i as f32 / MOON_W as f32, j as f32 / MOON_H as f32);
            let big = 0.6 * noise(u * 6.0, v * 3.5 + 9.0, 6) + 0.3 * noise(u * 12.0, v * 7.0 + 31.0, 12) + 0.1 * noise(u * 26.0, v * 14.0, 26);
            let fine = noise(u * 48.0, v * 26.0, 48);
            let sea = soft(0.50, 0.62, big);
            let (mut h, mut a) = (0.05 * fine - 0.03 * sea, 0.96 - 0.36 * sea + 0.09 * (fine - 0.5));
            for (c, r) in &pits {
                let d = (2.0 - 2.0 * (p[0] * c[0] + p[1] * c[1] + p[2] * c[2])).max(0.0).sqrt() / r;
                if d < 1.0 { h -= r * 0.75 * (1.0 - d * d); a -= 0.10 * (1.0 - d); }
                if d < 1.7 { let e = (-((d - 1.05) / 0.20).powi(2)).exp(); h += r * 0.32 * e; a += 0.10 * e; }
            }
            high[j * MOON_W + i] = h;
            pale[j * MOON_W + i] = a;
        } }
        (0..MOON_W * MOON_H).map(|o| {
            let (i, j) = (o % MOON_W, o / MOON_W);
            let at = |i: usize, j: usize| high[j * MOON_W + i % MOON_W];
            [pale[o], (at(i + 1, j) - at(i + MOON_W - 1, j)) * 10.0, (at(i, (j + 1).min(MOON_H - 1)) - at(i, j.saturating_sub(1))) * 10.0]
        }).collect()
    })
}
/// a light round something round: gone `far` of its radius past its edge
fn halo(lm: &mut PixmapMut, (cx, cy): (f32, f32), r: f32, far: f32, c: [f32; 3], a: f32) {
    let end = r * (1.0 + far);
    for y in (cy - end).floor() as i32..=(cy + end).ceil() as i32 { for x in (cx - end).floor() as i32..=(cx + end).ceil() as i32 {
        let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
        if d < r - 1.0 || d >= end { continue; }
        let k = 1.0 - (d - r).max(0.0) / (end - r);
        dab(lm, x, y, c, a * k * k * k);
    } }
}
/// the moon as a ball lit from the upper left, turning slowly (pixels)
fn moon(lm: &mut PixmapMut, (cx, cy): (f32, f32), r: f32, t: f32, tint: [f32; 3]) {
    let map = moon_map();
    halo(lm, (cx, cy), r, 1.0, tint, 0.20 + 0.03 * (t * 0.6).sin());
    let turn = t * 0.055;
    let (sn, cs) = 0.32f32.sin_cos();
    let light = [-0.50f32, -0.46, 0.733];
    for y in (cy - r).floor() as i32 - 1..=(cy + r).ceil() as i32 { for x in (cx - r).floor() as i32 - 1..=(cx + r).ceil() as i32 {
        let (dx, dy) = ((x as f32 + 0.5 - cx) / r, (y as f32 + 0.5 - cy) / r);
        let d2 = dx * dx + dy * dy;
        let edge = ((1.0 - d2.sqrt()) * r + 0.5).clamp(0.0, 1.0);
        if edge <= 0.0 { continue; }
        let z = (1.0 - d2).max(0.0).sqrt();
        // (its axis leans; round it the ground goes by)
        let (px, py) = (dx * cs + dy * sn, dy * cs - dx * sn);
        let u = ((px.atan2(z) + turn) / std::f32::consts::TAU).rem_euclid(1.0) * MOON_W as f32;
        let v = (py.clamp(-1.0, 1.0).asin() / std::f32::consts::PI + 0.5) * MOON_H as f32 - 0.5;
        let (iu, iv) = (u.floor(), v.floor());
        let (fu, fv) = (u - iu, v - iv);
        let at = |i: i32, j: i32| map[(j.clamp(0, MOON_H as i32 - 1) as usize) * MOON_W + i.rem_euclid(MOON_W as i32) as usize];
        let (i, j) = (iu as i32, iv as i32);
        let g: [f32; 3] = std::array::from_fn(|k| (at(i, j)[k] * (1.0 - fu) + at(i + 1, j)[k] * fu) * (1.0 - fv) + (at(i, j + 1)[k] * (1.0 - fu) + at(i + 1, j + 1)[k] * fu) * fv);
        let (nx, ny) = (dx - (g[1] * cs - g[2] * sn), dy - (g[2] * cs + g[1] * sn));
        let l = 1.0 / (nx * nx + ny * ny + z * z).sqrt().max(0.2);
        let lit = ((nx * light[0] + ny * light[1] + z * light[2]) * l).max(0.0);
        let k = (g[0] * (0.13 + 1.02 * lit.powf(0.8)) * (0.80 + 0.20 * z)).clamp(0.0, 1.0);
        dab(lm, x, y, mix3([0.0; 3], tint, k), edge);
    } }
}
/// the sun: a bright ball with its ground stirring, two rounds of rays turning against each other
fn sun(lm: &mut PixmapMut, (cx, cy): (f32, f32), r: f32, t: f32, tint: [f32; 3]) {
    let end = r * 1.95;
    for y in (cy - end).floor() as i32..=(cy + end).ceil() as i32 { for x in (cx - end).floor() as i32..=(cx + end).ceil() as i32 {
        let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let d = (dx * dx + dy * dy).sqrt();
        if d >= end { continue; }
        if d > r - 1.0 {
            let a = dy.atan2(dx);
            let k = 1.0 - (d - r).max(0.0) / (end - r);
            let one = 0.5 + 0.5 * (a * 8.0 + t * 0.30 + 0.9 * (a * 3.0 - t * 0.21).sin()).sin();
            let two = 0.5 + 0.5 * (a * 13.0 - t * 0.42 + 0.7 * (a * 5.0 + t * 0.17).sin()).sin();
            dab(lm, x, y, mix3(tint, [1.0; 3], 0.25 * k), k * k * (0.30 * k + 0.34 * one * one + 0.20 * two * two) * (0.94 + 0.06 * (t * 0.8).sin()));
        }
        let edge = (r - d + 0.5).clamp(0.0, 1.0);
        if edge > 0.0 {
            let q = (d / r).min(1.0);
            let z = (1.0 - q * q).sqrt();
            // (the ground bulges: what stirs is drawn together at its edge)
            let (u, v) = (dx / r / (0.45 + 0.55 * z), dy / r / (0.45 + 0.55 * z));
            let stir = 0.6 * noise(u * 2.6 + t * 0.16 + 40.0, v * 2.6 - t * 0.07 + 40.0, 4096) + 0.4 * noise(u * 5.6 - t * 0.20 + 90.0, v * 5.6 + t * 0.12 + 90.0, 4096);
            let k = (0.30 + 0.55 * z + 0.42 * (stir - 0.5)).clamp(0.0, 1.0);
            dab(lm, x, y, mix3(mix3(tint, [0.0; 3], 0.10 * (1.0 - z)), [1.0; 3], k * 0.85), edge);
        }
    } }
}

/// It lies down and stops as the song's paused
pub fn sheet((x, y, w, h): (f32, f32, f32, f32), r: f32, playing: bool, accent: Color, card: Color) {
    let id = crate::draw::mid("hubsheet", 0);
    put([x, y, w, h], 16, move || gliding(id) || heard() || tones_moving() || (playing && moves()), move |_, pm, s| {
        let up = glide(id, playing as u8 as f32, 900.0);
        let c = tones(accent);
        let rgb = |c: Color| [c.red() * 255.0, c.green() * 255.0, c.blue() * 255.0];
        let mix = |a: [f32; 3], b: [f32; 3], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
        let pale = card.red() + card.green() + card.blue() > 1.5;
        let (deep, body) = (mix(rgb(card), rgb(c[0]), if pale { 0.55 } else { 0.30 }), mix(rgb(card), rgb(c[1]), 0.62));
        let crest = mix(rgb(c[2]), [255.0; 3], if pale { 0.55 } else { 0.30 });
        let line = if pale { mix(rgb(c[0]), [0.0; 3], 0.25) } else { mix(rgb(c[2]), [255.0; 3], 0.55) };
        SEA.with(|sea| {
            let sea = &mut *sea.borrow_mut();
            // (it goes on as fast as the song's up, so it slows down to a stop)
            let now = std::time::Instant::now();
            let dt = if moves() { sea.last.map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1)) } else { 0.0 };
            sea.last = Some(now);
            sea.phase = (sea.phase + dt * (0.03 + 0.97 * up) * if playing || up > 0.001 { 1.0 } else { 0.0 }) % 7200.0;
            // (the sound, softened along itself and in time)
            let raw: Vec<f32> = (0..BANDS).map(|i| level(i, BANDS)).collect();
            let near = if dt > 0.0 { 1.0 - (-dt * 9.0).exp() } else { 1.0 };
            for i in 0..BANDS {
                let v = (raw[i.saturating_sub(1)] + 2.0 * raw[i] + raw[(i + 1).min(BANDS - 1)]) / 4.0;
                sea.now[i] += (v - sea.now[i]) * near;
            }
            const PACE: f32 = 1.05;
            const EACH: f32 = 0.05;
            sea.due += dt;
            while sea.due >= EACH { sea.due -= EACH; let n = sea.now; sea.past.push_front(n); }
            sea.past.truncate((FAR / PACE / EACH) as usize + 4);
            let part = sea.due / EACH;
            // (between the bands and the moments: rounded, no corners anywhere)
            let bend = |f: f32| { let g = 1.0 - f; [g * g * g / 6.0, (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0, (3.0 * g * g * g - 6.0 * g * g + 4.0) / 6.0, f * f * f / 6.0] };
            let moment = |age: f32| -> [f32; BANDS] {
                let q = age.max(0.0) / EACH + part;
                let (i, k) = (q as usize, bend(q.fract()));
                let at = |i: usize, b: usize| if i == 0 { sea.now[b] } else { sea.past.get(i - 1).map_or(0.0, |l| l[b]) };
                std::array::from_fn(|b| 0.38 * sea.now[b] + 0.62 * (k[0] * at(i.saturating_sub(1), b) + k[1] * at(i, b) + k[2] * at(i + 1, b) + k[3] * at(i + 2, b)))
            };
            let band = |l: &[f32; BANDS], wx: f32| {
                let q = (0.5 + 0.5 * (wx * 0.5).tanh()) * (BANDS - 1) as f32;
                let (i, k) = (q as usize, bend(q.fract()));
                let at = |i: usize| l[i.min(BANDS - 1)];
                k[0] * at(i.saturating_sub(1)) + k[1] * at(i) + k[2] * at(i + 1) + k[3] * at(i + 2)
            };
            let t = sea.phase * 0.55 + 5.0;
            let calm = (if crate::draw::look().wavy { 1.0 } else { 0.8 }) * (0.8 + 0.2 * up);
            let height = |wx: f32, z: f32, l: &[f32; BANDS]| {
                let q = z + t * 0.58;
                let swell = 0.36 * (wx * 0.8 + q * 2.1).sin() + 0.20 * (wx * -1.2 + q * 2.9 + 1.3).sin() + 0.05 * (wx * 2.2 + q * 5.0 + 0.4).sin();
                swell * calm + band(l, wx) * 0.72
            };
            let (pw, ph) = ((w * s).ceil() as usize, (h * s).ceil() as usize);
            let Some(mut layer) = crate::draw::scratch(pw as u32, ph as u32) else { return };
            // (worked out at every fourth pixel across, drawn at all of them)
            const STEP: usize = 4;
            let cols = pw / STEP + 2;
            let hp = h * s;
            let mut was: Option<Vec<[f32; 3]>> = None;
            let row_of = |r: usize| { let k = r as f32 / (ROWS - 1) as f32; FAR * (NEAR / FAR).powf(k) };
            let data = layer.data_mut();
            for row in 0..ROWS {
                let z = row_of(row);
                let down = 0.95 * (1.0 / z - 1.0 / FAR);
                let fog = soft(FAR, FAR * 0.45, z);
                const D: f32 = 0.05;
                let (here, behind) = (moment((FAR - z) / PACE), moment((FAR - z - D) / PACE));
                // (each: how far down, how lit, how bright its line)
                let l: Vec<[f32; 3]> = (0..cols).map(|i| {
                    let a = (pw as f32 - (i * STEP) as f32) / hp;
                    let wx = (0.55 - a) * z * 1.05;
                    let e = height(wx, z, &here);
                    let (dx, dz) = ((height(wx + D, z, &here) - e) / D, (height(wx, z + D, &behind) - e) / D);
                    // (its lean, lit from the upper left, softly at both ends; a gleam where it faces the light)
                    let n = 1.0 / (1.0 + dx * dx + dz * dz).sqrt();
                    let lit = 0.5 + 0.5 * (1.5 * ((-0.5 * dx + 0.75 * dz + 0.42) * n - 0.5)).tanh();
                    let gleam = lit.powi(5);
                    let y = (0.05 + 0.72 * a + 0.12 * a * a + down - e * 0.30 / z) * hp;
                    [if row == ROWS - 1 { y.max(hp + 2.0) } else { y }, 0.95 * lit + 0.35 * gleam + 0.06 * e - 0.10, 0.3 + 0.7 * gleam]
                }).collect();
                if let Some(back) = &was {
                    for px in 0..pw {
                        let (i, f) = (px / STEP, (px % STEP) as f32 / STEP as f32);
                        let at = |l: &Vec<[f32; 3]>, k: usize| l[i][k] + (l[i + 1][k] - l[i][k]) * f;
                        let (y0, y1) = (at(back, 0), at(&l, 0));
                        if y1 <= y0 || y0 >= ph as f32 { continue; }
                        let (s0, s1) = (at(back, 1), at(&l, 1));
                        let end = (y1 + 1.0).min(ph as f32);
                        let mut yy = y0.max(0.0).floor() as usize;
                        while (yy as f32) < end {
                            let cover = ((yy as f32 + 1.0).min(end) - (yy as f32).max(y0)).clamp(0.0, 1.0);
                            let k = ((yy as f32 + 0.5 - y0) / (y1 - y0)).clamp(0.0, 1.0);
                            let sh = s0 + (s1 - s0) * k;
                            let col = if sh < 0.5 { mix(deep, body, (sh * 2.0).max(0.0)) } else { mix(body, crest, ((sh - 0.5) * 1.25).clamp(0.0, 1.0)) };
                            let o = (yy * pw + px) * 4;
                            for (n, v) in [col[0] * fog, col[1] * fog, col[2] * fog, 255.0 * fog].into_iter().enumerate() { let d = data[o + n] as f32; data[o + n] = (d + (v - d) * cover + 0.5) as u8; }
                            yy += 1;
                        }
                    }
                }
                // (a line along each second row)
                if row % 2 == 1 {
                    let thick = (0.75 + 0.75 * (1.0 - (z - NEAR) / (FAR - NEAR)).powi(3)) * s;
                    for px in 0..pw {
                        let (i, f) = (px / STEP, (px % STEP) as f32 / STEP as f32);
                        let at = |k: usize| l[i][k] + (l[i + 1][k] - l[i][k]) * f;
                        let lean = (l[i + 1][0] - l[i][0]) / STEP as f32;
                        let half = thick * (1.0 + lean * lean).sqrt() / 2.0;
                        let (a, b) = (at(0) - half, at(0) + half);
                        if b <= 0.0 || a >= ph as f32 { continue; }
                        let k = 0.45 * at(2) * fog;
                        for yy in a.max(0.0) as usize..(b.ceil() as usize).min(ph) {
                            let cover = ((yy as f32 + 1.0).min(b) - (yy as f32).max(a)).clamp(0.0, 1.0) * k;
                            let o = (yy * pw + px) * 4;
                            let al = data[o + 3] as f32;
                            for (n, v) in line.iter().enumerate() { let d = data[o + n] as f32; data[o + n] = (d + (v * al / 255.0 - d) * cover + 0.5) as u8; }
                        }
                    }
                }
                was = Some(l);
            }
            // (gone towards the words, and cut by the card's own corners)
            let key = format!("{pw} {ph} {r} {s}");
            if sea.mask.as_ref().is_none_or(|m| m.0 != key) {
                let mut m = vec![0u8; pw * ph];
                if let Some(mut cut) = tiny_skia::Mask::new(pw as u32, ph as u32) {
                    crate::draw::capped(r, || crate::draw::pill_mask(&mut cut, -(4.0 * r), 0.0, pw as f32 + 4.0 * r, ph as f32, r));
                    for (i, (m, c)) in m.iter_mut().zip(cut.data()).enumerate() { *m = (*c as f32 * soft(0.0, pw as f32 * 0.42, (i % pw) as f32)) as u8; }
                }
                sea.mask = Some((key, m));
            }
            if let Some((_, m)) = &sea.mask { for (d, k) in data.chunks_exact_mut(4).zip(m) { if *k < 255 { for b in d { *b = ((*b as u32 * *k as u32 + 127) / 255) as u8; } } } }
            crate::draw::blit_over(pm, &layer, (x * s).round() as i32, (y * s).round() as i32, None);
        });
    });
}

/// a ring that empties in `secs` from `since` on (the place shown for a moment)
pub fn countdown((cx, cy): (f32, f32), r: f32, since: std::time::Instant, secs: f32, col: Color) {
    put([cx - r - 2.0, cy - r - 2.0, 2.0 * r + 4.0, 2.0 * r + 4.0], 16, move || since.elapsed().as_secs_f32() < secs + 0.1, move |_, pm, s| {
        let q = 1.0 - (since.elapsed().as_secs_f32() / secs).clamp(0.0, 1.0);
        if q > 0.002 { arc(pm, (cx, cy), (r, r), -90.0, 360.0 * q, 1.8, s, col); }
    });
}

// ── the sky ──

fn fall(i: usize, k: f32) -> f32 { ((i as f32 * k).sin() * 43758.547).rem_euclid(1.0) }
/// what the sky does, in its own part of the weather card: the sun or the moon, clouds going by,
/// rain, snow, fog, lightning's cloud without the flash
pub fn sky((x, y, w, h): (f32, f32, f32, f32), code: u32, day: bool, accent: Color, text: Color) {
    let cloudy = code >= 1;
    let wet = (51..=67).contains(&code) || (80..=82).contains(&code) || code >= 95;
    let snow = (71..=77).contains(&code) || (85..=86).contains(&code);
    let fog = (45..=48).contains(&code);
    put([x, y, w, h], 33, moves, move |_, pm, s| {
        let t = time();
        layered(pm, (x, y, w, h), s, &[], |lm, x, y| {
        let dot = |lm: &mut PixmapMut, cx: f32, cy: f32, r: f32, c: Color| Painter::pill_plain(lm, (cx - r) * s, (cy - r) * s, 2.0 * r * s, 2.0 * r * s, r * s, c);
        let r = (h * 0.355).min(36.0);
        let (cx, cy) = (x + w - r * 1.72, y + h * 0.47);
        let shown = code <= 3 || !cloudy;
        // (stars, each at its own pace, the brightest with a small glint: all of them drift by, slowly)
        let many = if day { 0 } else if code <= 1 { 34 } else { 18 };
        for i in 0..many {
            let near = fall(i, 3.1);
            let sx = x + (fall(i + 1, 12.9) - t * (0.0006 + 0.0014 * near)).rem_euclid(1.0) * w;
            let sy = y + fall(i + 1, 78.2) * h;
            if shown && ((sx - cx).powi(2) + (sy - cy).powi(2)).sqrt() < r * 1.12 { continue; }
            let tw = 0.5 + 0.5 * (t * (0.7 + 1.3 * fall(i, 6.7)) + i as f32 * 1.7).sin();
            let big = i % 6 == 0;
            let a = (0.22 + 0.68 * tw) * if big { 1.0 } else { 0.45 + 0.4 * near };
            let sr = if big { 1.15 } else { 0.5 + 0.45 * near };
            if big {
                let l = 2.4 + 3.0 * tw;
                for (gx, gy) in [(l, 0.0), (0.0, l)] { for (k, aa) in [(1.0f32, 0.16f32), (0.55, 0.34)] { stroke(lm, &[((sx - gx * k) * s, (sy - gy * k) * s), ((sx + gx * k) * s, (sy + gy * k) * s)], false, 0.7 * s, alpha(text, a * aa)); } }
                dot(lm, sx, sy, sr * 2.1, alpha(text, a * 0.13));
            }
            dot(lm, sx, sy, sr, alpha(text, a));
        }
        // (now and then one falls)
        if many > 0 && moves() {
            let (n, q) = ((t / 9.0) as usize, (t % 9.0) / 1.1);
            if q < 1.0 {
                let (fx, fy) = (x + w * (0.10 + 0.45 * fall(n, 21.7)), y + h * (0.05 + 0.25 * fall(n, 33.1)));
                let (go, a) = (q * 74.0, (q * std::f32::consts::PI).sin());
                for k in 0..7 { let (b, e) = ((go - 5.0 * k as f32).max(0.0), (go - 5.0 * (k + 1) as f32).max(0.0)); if b > e { stroke(lm, &[((fx + b) * s, (fy + b * 0.42) * s), ((fx + e) * s, (fy + e * 0.42) * s)], false, (1.5 - 0.16 * k as f32) * s, alpha(text, a * (0.85 - 0.12 * k as f32))); } }
            }
        }
        if shown {
            let at = (cx * s, cy * s);
            if day { sun(lm, at, r * 0.80 * s, t, rgb(crate::draw::lerp(accent, Color::WHITE, 0.10))); }
            else { moon(lm, at, r * 0.96 * s, t, rgb(crate::draw::lerp(accent, Color::WHITE, 0.72))); }
        }
        if cloudy {
            let many = if code <= 2 { 2 } else { 4 };
            for i in 0..many {
                let pace = 2.2 + i as f32 * 0.9;
                let cw = 74.0 + 22.0 * fall(i, 5.3);
                let px = x - cw + (fall(i, 9.7) * (w + cw) + t * pace).rem_euclid(w + cw);
                let py = y + h * (0.16 + 0.19 * i as f32);
                // (one shape, so where its rounds meet isn't darker)
                let mut b = PathBuilder::new();
                for (dx, dy, r) in [(0.13, 16.0, 7.5), (0.33, 11.0, 11.0), (0.57, 8.5, 13.0), (0.78, 13.0, 9.5), (0.90, 17.0, 6.5)] { b.push_circle((px + cw * dx) * s, (py + dy) * s, r * s); }
                if let Some(r) = tiny_skia::Rect::from_xywh((px + cw * 0.13) * s, (py + 14.0) * s, cw * 0.77 * s, 9.5 * s) { b.push_rect(r); }
                let mut paint = Paint { anti_alias: true, ..Default::default() };
                // (lit from above: paler at its top, thin at its foot)
                let (c, a) = (crate::draw::lerp(text, accent, 0.25), if day { 0.42 } else { 0.34 });
                match LinearGradient::new(Point::from_xy(0.0, (py - 4.0) * s), Point::from_xy(0.0, (py + 25.0) * s), vec![GradientStop::new(0.0, alpha(c, a)), GradientStop::new(1.0, alpha(c, a * 0.28))], SpreadMode::Pad, Transform::identity()) { Some(g) => paint.shader = g, None => paint.set_color(alpha(c, a * 0.6)) }
                if let Some(path) = b.finish() { lm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None); }
            }
        }
        // (soft at its sides: what drifts comes from nowhere, and is gone before it's behind the words)
        let (x0, x1, x2) = ((x * s).max(0.0) as usize, ((x + 46.0) * s) as usize, (((x + w) * s).ceil() as usize + 1).min(lm.width() as usize));
        let far = (18.0 * s).max(1.0) as usize;
        let row = lm.width() as usize * 4;
        for y in (y * s).max(0.0) as usize..(((y + h) * s).ceil() as usize).min(lm.height() as usize) {
            for x in (x0..x1.min(x2)).chain(x2.saturating_sub(far).max(x1.min(x2))..x2) { let k = (((x - x0) * 255 / (x1 - x0).max(1)).min((x2 - 1 - x) * 255 / far)) as u32; for b in &mut lm.data_mut()[y * row + x * 4..y * row + x * 4 + 4] { *b = (*b as u32 * k / 255) as u8; } }
        }
        if fog { for i in 0..5 { let o = (t * 0.25 + i as f32).sin() * 12.0; Painter::pill_plain(lm, (x + 6.0 + o) * s, (y + h * (0.2 + 0.16 * i as f32)) * s, (w - 24.0) * s, 6.0 * s, 3.0 * s, alpha(text, 0.12)); } }
        if wet { for i in 0..34 { let q = (fall(i, 17.3) + t * (0.9 + 0.4 * fall(i, 2.3))).rem_euclid(1.0); let (px, py) = (x + fall(i, 41.7) * w - q * 8.0, y + q * (h + 10.0) - 10.0); stroke(lm, &[(px * s, py * s), ((px - 2.0) * s, (py + 8.0) * s)], false, 1.2 * s, alpha(accent, 0.5)); } }
        if snow { for i in 0..30 { let q = (fall(i, 17.3) + t * (0.10 + 0.08 * fall(i, 2.3))).rem_euclid(1.0); dot(lm, x + fall(i, 41.7) * w + (t * 0.8 + i as f32).sin() * 5.0, y + q * (h + 6.0) - 3.0, 1.3 + fall(i, 7.7), alpha(text, 0.7)); } }
        });
    });
}

// ── the pillars ──

/// a tank of glass filled as high as `value` (0..1; none: nothing known, empty and dull), seen from a
/// little above: the water's top is a surface of its own with waves going over it, higher the fuller
/// it is and as it rises or sinks; bubbles come up in it. `depth`: with its side and top
#[allow(clippy::too_many_arguments)]
pub fn pillar(n: usize, (x, y, w, h): (f32, f32, f32, f32), value: Option<f32>, accent: Color, text: Color, depth: bool) {
    let id = crate::draw::mid("hubpillar", n);
    let full = value.unwrap_or(0.0).clamp(0.0, 1.0);
    let known = value.is_some();
    put([x - 7.0, y - 5.0, w + 14.0, h + 14.0], 33, move || known && moves(), move |_, pm, s| {
        let v = glide(id, full, 1100.0);
        let t = time() * (1.0 + 0.9 * v) + n as f32 * 2.3;
        // (the front's box, and how far back it goes: to the right and up)
        let (bx, by) = if depth { (w * 0.24, h * 0.085) } else { (0.0, 0.0) };
        let (fw, top, foot) = (w - bx, y + by, y + h);
        // (a place in it: across, how high, how far back)
        let at = |u: f32, up: f32, z: f32| ((x + fw * u + bx * z) * s, (foot - (foot - top) * up - by * z) * s);
        // (dark glass; on a light theme, where the words are dark, clear)
        let light = text.red() + text.green() + text.blue() < 1.5;
        let glass = |k: f32| if light { crate::draw::lerp(crate::draw::c(206, 216, 226, 255), Color::WHITE, (k * 3.6).min(1.0)) } else { crate::draw::lerp(crate::draw::c(12, 12, 14, 255), Color::WHITE, k) };
        // (the glass stands still: made once and laid down; only the water is drawn each time)
        let bits = |c: Color| [c.red().to_bits(), c.green().to_bits(), c.blue().to_bits()];
        let key = |part: &'static str| (part, [x, y, w, h, s, depth as u8 as f32, known as u8 as f32].iter().map(|v| v.to_bits()).collect::<Vec<_>>(), bits(accent).to_vec(), bits(text).to_vec());
        let area = (((x - 7.0) * s).floor() as i32, ((y - 5.0) * s).floor() as i32, ((x + w + 7.0) * s).ceil() as i32, ((y + h + 9.0) * s).ceil() as i32);
        crate::kept::over(pm, key("tankback"), area, |pm| {
        for i in 0..5 { let e = i as f32 * 1.5; Painter::pill_plain(pm, (x - e) * s, (foot - 4.0 - e * 0.4) * s, (fw + bx * 0.6 + 2.0 * e) * s, (7.0 + e) * s, (3.0 + e) * s, alpha(if known { accent } else { text }, 0.035)); }
        // (the back and the floor seen through it, the front, the side)
        poly_down(pm, &[at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), at(1.0, 0.0, 1.0), at(1.0, 1.0, 1.0), at(0.0, 1.0, 1.0), at(0.0, 1.0, 0.0)], (y * s, foot * s), glass(0.13), glass(0.02));
        if depth {
            poly_down(pm, &[at(1.0, 0.0, 0.0), at(1.0, 0.0, 1.0), at(1.0, 1.0, 1.0), at(1.0, 1.0, 0.0)], (y * s, foot * s), glass(0.20), glass(0.06));
            for l in [[at(0.0, 1.0, 1.0), at(0.0, 0.0, 1.0)], [at(0.0, 0.0, 1.0), at(1.0, 0.0, 1.0)], [at(0.0, 0.0, 0.0), at(0.0, 0.0, 1.0)]] { stroke(pm, &l, false, 0.7 * s, white(0.10)); }
        }
        });
        if known && v > 0.003 {
            // (it sloshes while its level is on its way)
            let slosh = ((full - v) * 1.4).clamp(-0.10, 0.10) * (time() * 5.2).sin();
            let amp = (if crate::draw::look().wavy { 0.020 + 0.030 * v } else { 0.006 }).min(v * 0.45);
            let lie = v * 0.95;
            let high = |u: f32, z: f32| (lie + amp * ((u * 4.4 + z * 1.5 + t * 1.5).sin() + 0.55 * (u * 7.3 - z * 2.2 - t * 1.05).sin() + 0.25 * (u * 12.0 + z * 3.0 + t * 2.3).sin()) + slosh * (u - 0.5) * 2.0).clamp(0.004, 0.985);
            let pale = crate::draw::lerp(accent, Color::WHITE, 0.18);
            let deep = crate::draw::lerp(accent, crate::draw::c(16, 20, 40, 255), 0.62);
            const N: usize = 18;
            let us = |i: usize| i as f32 / N as f32;
            let crest = at(0.5, lie, 0.0).1;
            let zz = if depth { 1.0 } else { 0.0 };
            // (its body: the far wall's water, the side's, then the front's)
            let mut pts = vec![at(1.0, 0.0, 0.0), at(0.0, 0.0, 0.0)];
            for i in 0..=N { pts.push(at(us(i), high(us(i), zz), zz)); }
            poly_down(pm, &pts, (crest, foot * s), alpha(crate::draw::lerp(pale, deep, 0.35), 0.75), alpha(deep, 0.85));
            if depth {
                let mut pts = vec![at(1.0, 0.0, 1.0), at(1.0, 0.0, 0.0)];
                for i in 0..=6 { let z = i as f32 / 6.0; pts.push(at(1.0, high(1.0, z), z)); }
                poly_down(pm, &pts, (crest, foot * s), alpha(crate::draw::lerp(pale, deep, 0.45), 0.95), alpha(crate::draw::lerp(deep, Color::BLACK, 0.25), 0.95));
                // (the surface, a strip at a time from the back: each as bright as it leans to the light)
                const Z: usize = 4;
                for k in (0..Z).rev() {
                    let (z0, z1) = (k as f32 / Z as f32, (k + 1) as f32 / Z as f32);
                    for i in 0..N {
                        let (u0, u1) = (us(i), us(i + 1));
                        let lean = (high(u1, z0) - high(u0, z0)) * N as f32 * 1.3 + (high(u0, z1) - high(u0, z0)) * Z as f32 * 0.7;
                        let c = crate::draw::lerp(crate::draw::lerp(pale, deep, 0.42), Color::WHITE, (0.30 + 1.9 * lean).clamp(0.0, 0.85));
                        // (a little over its neighbours: no seams)
                        let e = 0.012;
                        quick(pm, &[at(u0, high(u0, z0), z0), at((u1 + e).min(1.0), high(u1, z0), z0), at((u1 + e).min(1.0), high(u1, z1), z1), at(u0, high(u0, z1), z1)], c);
                    }
                }
                // (its far edge and its sides drawn over, so they're smooth)
                let mut rim: Vec<_> = (0..=Z).map(|k| { let z = k as f32 / Z as f32; at(0.0, high(0.0, z), z) }).collect();
                rim.extend((1..=N).map(|i| at(us(i), high(us(i), 1.0), 1.0)));
                rim.extend((0..Z).rev().map(|k| { let z = k as f32 / Z as f32; at(1.0, high(1.0, z), z) }));
                stroke(pm, &rim, false, 0.9 * s, white(0.34));
            }
            let mut pts = vec![at(1.0, 0.0, 0.0), at(0.0, 0.0, 0.0)];
            for i in 0..=N { pts.push(at(us(i), high(us(i), 0.0), 0.0)); }
            poly_down(pm, &pts, (crest, foot * s), alpha(pale, 0.80), alpha(deep, 0.70));
            // (light bent by the waves, wandering in it)
            if v > 0.12 {
                for i in 0..3 {
                    let u = 0.18 + 0.30 * i as f32 + 0.06 * (t * 0.5 + i as f32 * 2.1).sin();
                    let hi = high(u, 0.0) - 0.02;
                    let wd = 0.045 + 0.02 * (t * 0.8 + i as f32).sin();
                    poly_down(pm, &[at(u, hi, 0.0), at(u + wd, hi, 0.0), at(u + wd * 1.9 - 0.05, 0.02, 0.0), at(u - 0.09, 0.02, 0.0)], (crest, foot * s), white(0.17), white(0.0));
                }
            }
            // (bubbles: from the floor, wobbling, gone at the top)
            let room = (foot - top) * lie;
            for i in 0..if room > 14.0 { 7 } else { 3 } {
                let q = (fall(i + 5, 17.3) + time() * (0.10 + 0.13 * fall(i, 2.3)) * (0.7 + v)).rem_euclid(1.0);
                let r = (0.8 + 1.5 * fall(i, 7.7)) * (0.7 + 0.4 * q);
                let u = 0.12 + 0.76 * fall(i + 2, 41.7) + 0.035 * (time() * 2.1 + i as f32 * 1.9).sin();
                let (px, py) = at(u, q * (high(u, 0.0) - 0.02).max(0.0), 0.0);
                let a = (q * 6.0).min(1.0) * ((1.0 - q) * 7.0).min(1.0);
                if r * s < 0.8 || room < 5.0 { continue; }
                Painter::ring_plain(pm, px - r * s, py - r * s, 2.0 * r * s, 2.0 * r * s, r * s, 0.8 * s, white(0.55 * a));
                Painter::pill_plain(pm, px - r * 0.45 * s, py - r * 0.55 * s, r * 0.7 * s, r * 0.7 * s, r * 0.35 * s, white(0.65 * a));
            }
            let line: Vec<_> = (0..=N).map(|i| at(us(i), high(us(i), 0.0), 0.0)).collect();
            stroke(pm, &line, false, 1.3 * s, white(0.80));
        }
        // (the marks on it, its edges, the light down its left)
        still(pm, key("tankfront"), area, |pm| {
        for m in 1..4 { let up = m as f32 / 4.0; stroke(pm, &[at(1.0, up, 0.0), at(if m == 2 { 0.80 } else { 0.88 }, up, 0.0)], false, 0.9 * s, white(0.26)); }
        let edge = alpha(crate::draw::lerp(accent, Color::WHITE, 0.25), if known { 0.80 } else { 0.3 });
        if depth {
            stroke(pm, &[at(1.0, 0.0, 0.0), at(1.0, 0.0, 1.0), at(1.0, 1.0, 1.0), at(0.0, 1.0, 1.0), at(0.0, 1.0, 0.0)], false, s, alpha(edge, 0.7));
            stroke(pm, &[at(1.0, 1.0, 0.0), at(1.0, 1.0, 1.0)], false, s, alpha(edge, 0.7));
        }
        stroke(pm, &[at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), at(1.0, 1.0, 0.0), at(0.0, 1.0, 0.0)], true, 1.2 * s, edge);
        poly_down(pm, &[at(0.08, 0.05, 0.0), at(0.17, 0.05, 0.0), at(0.17, 0.95, 0.0), at(0.08, 0.95, 0.0)], (y * s, foot * s), white(0.20), white(0.02));
        poly_down(pm, &[at(0.21, 0.05, 0.0), at(0.235, 0.05, 0.0), at(0.235, 0.95, 0.0), at(0.21, 0.95, 0.0)], (y * s, foot * s), white(0.12), white(0.0));
        });
    });
}

// ── the chip ──

/// the computer as a chip seen from above and aside: a column for each thread, taller the busier it
/// is; round it four arcs (CPU, GPU, memory, temperature). A reading comes once a second: everything
/// is on its way to it till the next, and light runs from the chip out to the arcs, so it never
/// stands. What stands still is kept as a picture
#[allow(clippy::too_many_arguments)]
pub fn chip((x, y, w, h): (f32, f32, f32, f32), cores: Vec<f32>, arcs: [f32; 4], known: bool, accent: Color, text: Color, card: Color) {
    let hot = crate::draw::lerp(accent, crate::draw::c(255, 120, 110, 255), 0.45);
    let ids: Vec<u64> = (0..cores.len() + 4).map(|i| crate::draw::mid("hubchip", i)).collect();
    let ids2 = ids.clone();
    put([x, y, w, h], 33, move || ids2.iter().any(|i| gliding(*i)) || (known && moves()), move |_, pm, s| {
        let k = (w / 2.13).min(h * 0.665);
        let (cx, cy) = (x + w / 2.0, y + h * 0.55);
        const TILT: f32 = 0.60;
        let turn = (-24.0f32).to_radians();
        let (sn, cs) = turn.sin_cos();
        // (a place on the floor, `z` over it; what's nearer is a little bigger)
        let at = |fx: f32, fy: f32, z: f32| {
            let (px, py) = (fx * cs - fy * sn, fx * sn + fy * cs);
            let near = 1.0 / (1.0 - 0.13 * py);
            ((cx + px * near * k) * s, (cy + py * TILT * near * k - z * k) * s)
        };
        let tracks = [0.98f32, 0.905, 0.835, 0.765];
        let cols = [hot, crate::draw::lerp(accent, text, 0.10), crate::draw::lerp(accent, Color::WHITE, 0.35), accent];
        let round = |r: f32, from: f32, sweep: f32| -> Vec<(f32, f32)> { let n = ((sweep.abs() / 3.0) as usize).max(2); (0..=n).map(|j| { let t = (from + sweep * j as f32 / n as f32).to_radians(); let near = 1.0 / (1.0 - 0.10 * t.sin() * r); ((cx + r * t.cos() * near * k) * s, (cy + r * t.sin() * TILT * near * k) * s) }).collect() };
        const E: f32 = 0.545;
        const G: f32 = 0.435;
        let n = cores.len();
        let across = (n as f32).sqrt().ceil().max(2.0) as usize;
        let down = n.div_ceil(across).max(1);
        let (gx, gy) = (2.0 * G * 0.93 / across as f32, 2.0 * G * 0.93 / down as f32);
        let e = gx.min(gy) * 0.37;
        let spot = |i: usize| (-G * 0.93 + gx * ((i % across) as f32 + 0.5), -G * 0.93 + gy * ((i / across) as f32 + 0.5));
        // (one step of a column: its corners cut)
        let step = |fx: f32, fy: f32, z: f32| {
            let top = [at(fx - e, fy - e, z), at(fx + e, fy - e, z), at(fx + e, fy + e, z), at(fx - e, fy + e, z)];
            let c = 0.24;
            let mut r = Vec::with_capacity(8);
            for j in 0..4 { let (p, n, m) = (top[(j + 3) % 4], top[j], top[(j + 1) % 4]); r.push((n.0 + (p.0 - n.0) * c, n.1 + (p.1 - n.1) * c)); r.push((n.0 + (m.0 - n.0) * c, n.1 + (m.1 - n.1) * c)); }
            r
        };
        // (what stands still: the tracks, the board, where each column stands)
        let rgba = |c: Color| c.to_color_u8();
        let key = format!("{x} {y} {w} {h} {s} {n} {:?} {:?} {:?}", rgba(accent), rgba(text), rgba(card));
        BOARD.with(|b| {
            let mut b = b.borrow_mut();
            if b.as_ref().is_none_or(|b| b.0 != key) {
                let (ox, oy) = ((x * s).floor(), (y * s).floor());
                let Some(mut pic) = Pixmap::new((w * s).ceil() as u32 + 2, (h * s).ceil() as u32 + 2) else { return };
                let mut one = pic.as_mut();
                let off = |l: Vec<(f32, f32)>| -> Vec<(f32, f32)> { l.into_iter().map(|q| (q.0 - ox, q.1 - oy)).collect() };
                for r in tracks { stroke(&mut one, &off(round(r, 0.0, 360.0)), true, 3.4 * s, alpha(text, 0.10)); }
                let q = |e: f32, z: f32| -> Vec<(f32, f32)> {
                    // (its corners cut round)
                    let c = 0.11 * e / 0.5;
                    let mut out = Vec::new();
                    for (sx, sy) in [(1.0f32, -1.0f32), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                        let (ox, oy) = (sx * (e - c), sy * (e - c));
                        let a0 = match (sx > 0.0, sy > 0.0) { (true, false) => -90.0f32, (true, true) => 0.0, (false, true) => 90.0, _ => 180.0 };
                        for j in 0..=6 { let t = (a0 + 15.0 * j as f32).to_radians(); out.push(at(ox + c * t.cos(), oy + c * t.sin(), z)); }
                    }
                    off(out)
                };
                // (how thick it is, seen at its front)
                poly(&mut one, &q(E + 0.03, -0.055), black(0.35));
                for i in (0..5).rev() { poly(&mut one, &q(E, -0.010 * i as f32), crate::draw::lerp(crate::draw::lerp(card, accent, 0.22), Color::BLACK, 0.12 * i as f32)); }
                poly(&mut one, &q(E, 0.0), crate::draw::lerp(card, accent, 0.13));
                stroke(&mut one, &q(E, 0.0), true, 1.2 * s, alpha(accent, 0.75));
                stroke(&mut one, &q(E * 0.91, 0.0), true, 0.8 * s, alpha(accent, 0.30));
                poly(&mut one, &q(G, 0.0), crate::draw::lerp(card, Color::BLACK, 0.35));
                stroke(&mut one, &q(G, 0.0), true, 0.8 * s, alpha(accent, 0.55));
                for i in 1..8 { let g = -G + 2.0 * G * i as f32 / 8.0; stroke(&mut one, &off(vec![at(g, -G, 0.0), at(g, G, 0.0)]), false, 0.6 * s, alpha(text, 0.11)); stroke(&mut one, &off(vec![at(-G, g, 0.0), at(G, g, 0.0)]), false, 0.6 * s, alpha(text, 0.11)); }
                for (fx, fy) in [(0.64, 0.0), (-0.64, 0.0), (0.0, 0.64), (0.0, -0.64)] { let e = 0.028; poly(&mut one, &off(vec![at(fx - e, fy - e, 0.0), at(fx + e, fy - e, 0.0), at(fx + e, fy + e, 0.0), at(fx - e, fy + e, 0.0)]), alpha(accent, 0.6)); }
                for i in 0..n { let (fx, fy) = spot(i); poly(&mut one, &off(step(fx, fy, 0.0)), alpha(accent, 0.14)); }
                *b = Some((key, pic));
            }
            if let Some((_, pic)) = b.as_ref() { crate::draw::blit_over(pm, pic, (x * s).floor() as i32, (y * s).floor() as i32, Some(((x * s).floor() as i32, (y * s).floor() as i32, ((x + w) * s).ceil() as i32, ((y + h) * s).ceil() as i32))); }
        });
        let t = time();
        // (light out of the chip's four pads, each to a track in turn)
        if known && moves() {
            for (i, (dx, dy)) in [(1.0f32, 0.0f32), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].into_iter().enumerate() {
                let q = (t * 0.42 + i as f32 * 0.25).rem_euclid(1.0);
                let d = E + 0.02 + (0.95 - E) * q;
                let a = (q * std::f32::consts::PI).sin();
                for j in 0..5 { let (b, c) = (d - 0.022 * j as f32, d - 0.022 * (j + 1) as f32); if c > E { stroke(pm, &[at(dx * b, dy * b, 0.0), at(dx * c, dy * c, 0.0)], false, 2.0 * s, alpha(accent, a * (0.75 - 0.14 * j as f32))); } }
            }
        }
        for (i, r) in tracks.iter().enumerate() {
            let v = flow(ids[i], arcs[i].clamp(0.0, 1.0));
            if !known || v < 0.003 { continue; }
            let sweep = 240.0 * v;
            stroke(pm, &round(*r, 150.0, sweep), false, 3.6 * s, alpha(cols[i], if i == 1 { 0.65 } else { 0.95 }));
            // (a gleam that goes along it)
            if moves() && sweep > 24.0 {
                let g = (t * (0.20 + 0.04 * i as f32) + i as f32 * 0.3).rem_euclid(1.0);
                let (len, a) = (18.0, (g * std::f32::consts::PI).sin());
                stroke(pm, &round(*r, 150.0 + (sweep - len) * g, len), false, 3.6 * s, white(0.42 * a));
                stroke(pm, &round(*r, 150.0 + (sweep - len) * g + len * 0.3, len * 0.4), false, 3.6 * s, white(0.35 * a));
            }
        }
        // (the columns, the far ones first)
        if n == 0 || !known { return; }
        let mut order: Vec<(f32, usize, f32, f32)> = (0..n).map(|i| { let (fx, fy) = spot(i); (fx * sn + fy * cs, i, fx, fy) }).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        const TALL: f32 = 0.45;
        const EACH: f32 = 0.045;
        for (_, i, fx, fy) in order {
            let v = flow(ids[4 + i], cores[i].clamp(0.0, 1.0));
            // (it breathes a little, so an idle one isn't dead)
            let v = (v + if moves() { 0.006 * (t * 1.3 + i as f32 * 0.9).sin() } else { 0.0 }).clamp(0.0, 1.0);
            let top = 0.014 + v * TALL;
            // (whole steps, the last one rising out of them as far as it's got)
            let steps = (v * TALL / EACH) as usize;
            for b in 0..=steps {
                let z = if b == steps { top } else { 0.014 + b as f32 * EACH };
                let r = step(fx, fy, z);
                let low: Vec<_> = r.iter().map(|p| (p.0, p.1 + 2.6 * s)).collect();
                poly(pm, &low, crate::draw::lerp(accent, Color::BLACK, 0.52));
                let shade = 0.30 - 0.30 * (z / (TALL + 0.014)).min(1.0);
                poly(pm, &r, crate::draw::lerp(accent, Color::BLACK, if b == steps { shade * 0.45 } else { shade + 0.10 }));
                if b == steps { stroke(pm, &r, true, 0.8 * s, white(0.40)); }
            }
        }
    });
}
thread_local! { static BOARD: std::cell::RefCell<Option<(String, Pixmap)>> = const { std::cell::RefCell::new(None) }; }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_over_a_kept_page() {
        let mut p = Painter::new();
        forget();
        let (w, h) = (300u32, 200u32);
        let mut c = vec![0u8; (w * h * 4) as usize];
        // (nothing on it that moves: nothing kept, no frames asked for)
        keep(&mut p, &mut c, w, h, 1.0);
        assert!(live(&mut p, &mut c, w, h, 1.0).is_none() && next().is_none());
        let col = crate::draw::c(200, 100, 100, 255);
        hear(&[0.5; 36]);
        begin();
        capsules((20.0, 20.0, 200.0, 40.0), 36, true, col);
        from(40.0);
        chip((0.0, 60.0, 200.0, 130.0), vec![0.2, 0.9, 0.0, 1.0], [0.2, 0.4, 0.6, 0.8], true, col, Color::WHITE, Color::BLACK);
        c.fill(9);
        keep(&mut p, &mut c, w, h, 1.0);
        let mut d = vec![0u8; c.len()];
        // (just drawn: the other canvas has the same picture, with nothing drawn for it)
        assert_eq!(live(&mut p, &mut d, w, h, 1.0).expect("kept").len(), 0);
        assert!(d == c, "the other canvas shows what this one does");
        std::thread::sleep(std::time::Duration::from_millis(40));
        let boxes = live(&mut p, &mut d, w, h, 1.0).expect("kept");
        assert_eq!((boxes.len(), boxes[1][0]), (2, 40.0), "a part is where its page's canvas begins");
        // (and then the first one again gets what the second was given)
        assert_eq!(live(&mut p, &mut c, w, h, 1.0).expect("kept").len(), 0);
        assert!(d == c);
        assert!(d.iter().zip(&c).filter(|(a, b)| a.abs_diff(**b) > 40).count() < c.len() / 20, "the page kept under them");
        assert!(d[..(w * 10 * 4) as usize].iter().all(|x| *x == 9), "nothing outside their boxes");
        assert!(next().is_some(), "the sound moves it");
        // (another size: not this page's)
        assert!(live(&mut p, &mut vec![0; 40], 5, 2, 1.0).is_none());
        hear(&[]);
        assert_eq!(level(3, 36), 0.0);
        forget();
        assert!(next().is_none());
    }

    /// how long one drawing of each takes (LONG=1: printed)
    #[test]
    fn how_long_each_takes() {
        if std::env::var_os("LONG").is_none() { return; }
        let mut p = Painter::new();
        let col = crate::draw::c(225, 186, 183, 255);
        let mut pm = Pixmap::new(1200, 800).unwrap();
        let l: Vec<(&str, Box<dyn Fn()>)> = vec![
            ("pillar", Box::new(move || pillar(0, (100.0, 20.0, 74.0, 96.0), Some(0.4), col, Color::WHITE, true))),
            ("moon", Box::new(move || sky((160.0, 10.0, 260.0, 104.0), 0, false, col, Color::WHITE))),
            ("sun", Box::new(move || sky((160.0, 10.0, 260.0, 104.0), 0, true, col, Color::WHITE))),
            ("clouds", Box::new(move || sky((160.0, 10.0, 260.0, 104.0), 3, false, col, Color::WHITE))),
            ("rain", Box::new(move || sky((160.0, 10.0, 260.0, 104.0), 61, true, col, Color::WHITE))),
            ("chip", Box::new(move || chip((10.0, 60.0, 400.0, 280.0), vec![0.9; 16], [1.0; 4], true, col, Color::WHITE, Color::BLACK))),
        ];
        for (name, put) in &l {
            forget(); begin(); put();
            let part = PARTS.with(|l| l.borrow_mut().pop()).unwrap();
            let mut d = |n: usize| { let t = std::time::Instant::now(); for _ in 0..n { (part.draw)(&mut p, &mut pm.as_mut(), 1.5); } t.elapsed().as_secs_f32() * 1000.0 / n as f32 };
            d(5);
            eprintln!("{name}: {:.2} ms", d(60));
        }
        forget();
    }

    #[test]
    fn parts_stay_in_their_boxes() {
        // (drawn again and again on one canvas, only the boxes put back: nothing's left behind outside them)
        let mut p = Painter::new();
        let (w, h) = (760u32, 520u32);
        let col = crate::draw::c(225, 186, 183, 255);
        for s in [1.0f32, 1.5] {
            let (cw, ch) = ((w as f32 * s) as u32, (h as f32 * s) as u32);
            type Put = Box<dyn Fn(f32)>;
            let all: Vec<(&str, Put)> = vec![
                ("sheet", Box::new(move |_| sheet((10.0, 10.0, 230.0, 180.0), 12.0, true, col, Color::BLACK))),
                ("sleeve", Box::new(move |_| sleeve(260.0, 20.0, 118.0, "a", true, col, Color::WHITE, col))),
                ("seek", Box::new(move |_| seek(30.0, 210.0, 200.0, true, 1.0, col, col, col))),
                ("verse", Box::new(move |_| for n in 1..3 { let w = |t: f32, x: &str| crate::lyrics::Word { t, text: x.into(), space: true }; verse((20.0, 440.0, 200.0, 70.0), Verse { at: n, line: "one two three four five six seven eight".into(), tr: "uno".into(), sung: ["one", "two", "three", "four", "five", "six", "seven", "eight"].iter().enumerate().map(|(i, x)| w(i as f32 * 0.3 - 1.0, x)).collect() }, true, col, col); })),
                ("capsules", Box::new(move |_| capsules((260.0, 180.0, 200.0, 40.0), 36, true, col))),
                ("pillar", Box::new(move |_| pillar(0, (500.0, 20.0, 34.0, 74.0), Some(0.7), col, Color::WHITE, true))),
                ("sky", Box::new(move |_| sky((560.0, 10.0, 180.0, 90.0), 61, true, col, Color::WHITE))),
                ("chip", Box::new(move |_| chip((10.0, 260.0, 366.0, 222.0), vec![0.9; 16], [1.0; 4], true, col, Color::WHITE, Color::BLACK))),
                ("gauge", Box::new(move |s| { let mut m = Pixmap::new(1200, 800).unwrap(); gauge(&mut m.as_mut(), 77, (450.0, 330.0, 74.0, 6.0), s, 0.9, col, col); })),
                ("day", Box::new(move |_| day_line(78, (520.0, 260.0, 220.0, 120.0), vec![(530.0, 370.0), (600.0, 300.0)], vec![(640.0, 340.0)], 372.0, Some(((600.0, 300.0), "17 · 52 min".into())), col, Color::WHITE, Color::BLACK))),
            ];
            for (name, put) in &all {
                forget();
                hear(&[1.0; 36]);
                begin();
                put(s);
                let mut c = vec![7u8; (cw * ch * 4) as usize];
                keep(&mut p, &mut c, cw, ch, s);
                for _ in 0..3 { live(&mut p, &mut c, cw, ch, s).expect("kept"); std::thread::sleep(std::time::Duration::from_millis(30)); }
                live(&mut p, &mut c, cw, ch, s).unwrap();
                let boxes: Vec<[f32; 4]> = PARTS.with(|l| l.borrow().iter().flat_map(|t| t.at.clone()).collect());
                let mut bad = Vec::new();
                for y in 0..ch { for x in 0..cw {
                    let i = ((y * cw + x) * 4) as usize;
                    if c[i..i + 4] != [7; 4] && !boxes.iter().any(|b| (x as f32) >= (b[0] * s).floor() && (x as f32) <= ((b[0] + b[2]) * s).ceil() && (y as f32) >= (b[1] * s).floor() && (y as f32) <= ((b[1] + b[3]) * s).ceil()) { bad.push((x as f32 / s, y as f32 / s)); }
                } }
                if !bad.is_empty() { eprintln!("{name}: {} outside at {s}, {:?}..{:?}, across {:?}", bad.len(), bad[0], bad[bad.len() - 1], (bad.iter().map(|b| b.0).fold(f32::MAX, f32::min), bad.iter().map(|b| b.0).fold(0.0, f32::max))); }
                assert!(bad.is_empty() || std::env::var_os("ALL").is_some(), "{name}: {} pixels outside at {s}, first {:?} last {:?}, across {:?}", bad.len(), bad[0], bad[bad.len() - 1], (bad.iter().map(|b| b.0).fold(f32::MAX, f32::min), bad.iter().map(|b| b.0).fold(0.0, f32::max)));
            }
        }
        forget();
    }

    #[test]
    fn every_scene_draws_whatever_it_is_told() {
        let mut p = Painter::new();
        let (w, h) = (360u32, 260u32);
        let col = crate::draw::c(225, 186, 183, 255);
        let area = (10.0, 10.0, 330.0, 230.0);
        for lv in [vec![], vec![0.0; 36], vec![1.0; 36], vec![0.4; 4]] {
            hear(&lv);
            for on in [false, true] {
                begin();
                sheet(area, 12.0, on, col, Color::BLACK);
                sleeve(10.0, 10.0, 90.0, if on { "a" } else { "" }, on, col, Color::WHITE, col);
                seek(10.0, 200.0, 200.0, on, on as u8 as f32, col, col, col);
                for v in [None, Some(0.0), Some(1.0), Some(7.0)] { pillar(0, (20.0, 20.0, 40.0, 80.0), v, col, Color::WHITE, on); }
                for n in [0, 1, 7, 8, 16, 32, 64] { chip(area, vec![0.5; n], [0.0, 1.0, -3.0, 9.0], on, col, Color::WHITE, Color::BLACK); }
                for code in [0, 2, 3, 45, 61, 75, 82, 95] { sky((40.0, 10.0, 250.0, 90.0), code, on, col, Color::WHITE); }
                let mut c = vec![0u8; (w * h * 4) as usize];
                keep(&mut p, &mut c, w, h, 1.0);
                assert!(c.iter().any(|x| *x > 20));
            }
        }
        let mut c = Pixmap::new(60, 40).unwrap();
        for v in [&[][..], &[0.5], &[0.0, 1.0], &[2.0, -1.0, 0.3]] { graph(&mut c.as_mut(), v, (2.0, 2.0, 50.0, 30.0), 1.0, col); }
        let t = tones(col);
        assert!(t[0].red() < t[2].red(), "dark to light");
        forget();
    }
}
