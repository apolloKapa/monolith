//! The clipboard menu's list: what's text a row across it (its icon, its first words, what it is),
//! pictures as pictures, side by side in their own shape with their name under them. A press copies
//! it again; the X on a picture (the bin on a row) takes it out, the pin keeps it. Newest first, as
//! it was copied: pictures copied one after another share a line. The X beside the search field, pressed
//! twice, clears the history (what's pinned stays).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::clipkeep::{self, BIN, PIN};
use crate::draw::{Painter, Tween};
use crate::launcher::{self, Do, Entry, Kind, FIELD, ROW};

/// between two pictures, and round the picture in its box
const GAP: f32 = 6.0;
const IN: f32 = 6.0;
/// a line of pictures: how tall they are as a rule, and the room for the name under them
const TALL: f32 = 124.0;
const NAME: f32 = 40.0;
/// under the search field
const UNDER: f32 = 8.0;

/// how wide the menu is
const WIDE: f32 = 800.0;
/// the X beside the search field was pressed once: how long the second press has
const SURE: f32 = 3.0;

/// how tall the list's room is, how wide the menu (logical px), and when its X was pressed once
#[derive(Debug)]
pub struct Grid { pub room: f32, w: f32, armed: Option<Instant> }
impl Drop for Grid { fn drop(&mut self) { shut(); } }
/// one entry's place in the list (from its top), and whether it's a picture
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub pic: bool }

/// a picture's width by its height, from what the history says of it ("… png 1077x678 ]]")
fn shape(e: &Entry) -> Option<f32> {
    if !e.icon.starts_with("clip:") { return None; }
    let dims = e.id.strip_suffix(" ]]").and_then(|t| t.rsplit(' ').next()).and_then(|d| d.split_once('x')).and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)));
    Some(dims.filter(|d| d.0 >= 1.0 && d.1 >= 1.0).map_or(1.5, |d| d.0 / d.1))
}

/// each entry's place, `shapes` (None: a row of text), in a list `wide` across
fn lay(shapes: &[Option<f32>], wide: f32) -> Vec<Spot> {
    let mut out = Vec::with_capacity(shapes.len());
    let (mut y, mut i) = (0.0, 0);
    while i < shapes.len() {
        if shapes[i].is_none() { out.push(Spot { x: 0.0, y, w: wide, h: ROW - 4.0, pic: false }); y += ROW; i += 1; continue; }
        // (as many as fill the line; a very long or tall one stands in a box that isn't)
        let mut line: Vec<f32> = Vec::new();
        let room = |n: usize| wide - GAP * (n as f32 - 1.0) - 2.0 * IN * n as f32;
        let mut full = false;
        while let Some(Some(a)) = shapes.get(i + line.len()) {
            line.push(a.clamp(0.95, room(1) / TALL));
            if line.iter().sum::<f32>() * TALL >= room(line.len()) || line.len() == 6 { full = true; break; }
        }
        let sum = line.iter().sum::<f32>();
        // (a line that's full: as tall as fits it to both sides. The last one, not full: as tall as
        // they are, from the left)
        let tall = if full { (room(line.len()) / sum).clamp(84.0, 190.0) } else { TALL };
        let k = if full { room(line.len()) / (sum * tall) } else { 1.0 };
        let mut x = 0.0;
        for a in &line {
            let w = a * tall * k + 2.0 * IN;
            out.push(Spot { x, y, w, h: tall + NAME + IN, pic: true });
            x += w + GAP;
        }
        y += tall + NAME + IN + GAP;
        i += line.len();
    }
    out
}

impl Grid {
    /// `screen`: how wide and tall it is (logical)
    pub fn new(screen: (f32, f32)) -> Grid { Grid { room: (screen.1 - 260.0).clamp(ROW * 5.0, 440.0), w: (screen.0 - 80.0).clamp(420.0, WIDE), armed: None } }
    /// its X pressed: whether that was the second time
    pub fn sure(&mut self) -> bool { let s = self.asks(); self.armed = if s { None } else { Some(Instant::now()) }; s }
    pub fn calm(&mut self) { self.armed = None; }
    fn asks(&self) -> bool { self.armed.is_some_and(|t| t.elapsed().as_secs_f32() < SURE) }
    fn wide(&self) -> f32 { self.w - 2.0 * launcher::pad() }
    pub fn size(&self) -> (u32, u32) { (self.w as u32, (launcher::pad() * 2.0 + FIELD + UNDER + self.room) as u32) }
    pub fn spots(&self, apps: &[Entry], results: &[usize]) -> Vec<Spot> { lay(&results.iter().map(|&i| apps.get(i).and_then(shape)).collect::<Vec<_>>(), self.wide()) }
    pub fn end(&self, l: &[Spot]) -> f32 { l.last().map_or(0.0, |s| (s.y + s.h - self.room).max(0.0)) }
    /// how far down the list has to be for this one to show, as near as can be to where it is
    pub fn show(&self, l: &[Spot], sel: usize, y: f32) -> f32 {
        let Some(s) = l.get(sel) else { return y };
        let y = if s.y < y { s.y } else if s.y + s.h > y + self.room { s.y + s.h - self.room } else { y };
        y.min(self.end(l))
    }
    /// the one an arrow goes to: beside it, or the nearest in the line above or below
    pub fn go(l: &[Spot], sel: usize, dx: i32, dy: i32) -> usize {
        let Some(s) = l.get(sel) else { return 0 };
        if dy == 0 { return (sel as i64 + dx as i64).clamp(0, l.len() as i64 - 1) as usize; }
        let line = if dy < 0 { l[..sel].iter().rev().find(|t| t.y < s.y) } else { l[sel..].iter().find(|t| t.y > s.y) };
        let Some(line) = line.map(|t| t.y) else { return sel };
        // (under a row of text: its first picture)
        let mid = if s.pic { s.x + s.w / 2.0 } else { 0.0 };
        let far = |t: &Spot| if mid < t.x { t.x - mid } else { (mid - t.x - t.w).max(0.0) };
        l.iter().enumerate().filter(|(_, t)| t.y == line).min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map_or(sel, |t| t.0)
    }
}

// ── the pictures ──

/// at most this big (px), enough for a line of them at twice the size
const BIG: (u32, u32) = (1080, 320);
/// this many stay read while the menu's open, and once it's shut
const KEPT: usize = 30;
const SHUT: usize = 8;

/// one read: its picture (None: it couldn't be), when it came, when it was last on screen, and it
/// as it was drawn last (at which size)
struct Read { pic: Option<Pixmap>, came: Instant, seen: u64, drawn: Option<Pixmap> }
thread_local! {
    static READ: std::cell::RefCell<(HashMap<String, Read>, u64)> = std::cell::RefCell::new(Default::default());
    /// the box behind the chosen one, on its way; whether something of the list's moves
    static BOX: std::cell::RefCell<Option<[Tween; 4]>> = const { std::cell::RefCell::new(None) };
    /// the X beside the search field: how wide its question has it, how lit it is
    static WIPE_AT: std::cell::RefCell<Option<[Tween; 3]>> = const { std::cell::RefCell::new(None) };
    static MOVES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// the ones to read, the first first; one thread reads them, till there are none
static WANT: Mutex<(Vec<String>, bool)> = Mutex::new((Vec::new(), false));
static READY: Mutex<Vec<(String, Option<Pixmap>)>> = Mutex::new(Vec::new());

pub fn moving() -> bool { MOVES.get() }
/// the menu's gone: the pictures go, but for a few it opens with, and what was still to read
fn shut() {
    if let Ok(mut w) = WANT.lock() { w.0.clear(); }
    READ.with(|r| trim(&mut r.borrow_mut().0, SHUT));
    BOX.with(|b| *b.borrow_mut() = None);
    WIPE_AT.with(|b| *b.borrow_mut() = None);
    MOVES.set(false);
}
fn trim(m: &mut HashMap<String, Read>, n: usize) {
    if m.len() <= n { return; }
    let mut l: Vec<(u64, String)> = m.iter().map(|(k, r)| (r.seen, k.clone())).collect();
    l.sort();
    for (_, k) in &l[..l.len() - n] { m.remove(k); }
}
fn read(id: &str) -> Option<Pixmap> {
    if let Some(p) = id.strip_prefix("pin").and_then(|p| p.parse().ok()) { return crate::wall::fitted(&clipkeep::file(p), BIG.0, BIG.1); }
    let b = clipkeep::decode(id)?;
    let dir = std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("monolith-clip");
    let f = dir.join(format!("{id}.pic"));
    let got = clipkeep::private_dir(&dir).and_then(|_| clipkeep::write(&f, &b)).ok().and_then(|_| crate::wall::fitted(&f, BIG.0, BIG.1));
    let _ = std::fs::remove_file(&f);
    got
}
/// these are looked at (the ones on screen first): what isn't read of them is, on a thread
fn ask(ids: Vec<String>) {
    let Ok(mut w) = WANT.lock() else { return };
    w.0 = ids;
    if w.0.is_empty() || std::mem::replace(&mut w.1, true) { return; }
    drop(w);
    std::thread::spawn(|| loop {
        let id = { let Ok(mut w) = WANT.lock() else { return }; if w.0.is_empty() { w.1 = false; return; } w.0.remove(0) };
        let pic = read(&id);
        if let Ok(mut r) = READY.lock() { r.push((id, pic)); }
        crate::pages::redraw();
    });
}

pub struct View<'a> { pub apps: &'a [Entry], pub results: &'a [usize], pub query: &'a str, pub sel: usize, pub hover: Option<usize>, pub grid: &'a Grid, pub y: f32 }

/// the menu; returns each entry's box (its place in the results), before it its pin's and its bin's
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    MOVES.set(false);
    let dy = (1.0 - progress) * 14.0 * s;
    launcher::sheet(p, &mut pm, dy, s);
    let pad = launcher::pad();
    let took = if v.apps.iter().any(|e| matches!(e.act, Do::Clip(_))) { wiper(p, &mut pm, v, (pad + v.grid.wide(), pad + dy / s), s, &mut hits) + UNDER } else { 0.0 };
    launcher::field(p, &mut pm, Kind::Clipboard, v.query, v.results.len(), (pad * s, dy + pad * s, w as f32 - 2.0 * pad * s - took * s), s);
    let top = pad + FIELD + UNDER + dy / s;
    if v.results.is_empty() {
        p.text(&mut pm, if v.apps.is_empty() { "Nothing copied yet" } else { "Nothing matches that" }, (pad + 14.0) * s, (top + 24.0) * s, 13.5 * s, p.colors.dim, false);
        return fade(pm, progress, hits);
    }
    let spots = v.grid.spots(v.apps, v.results);
    let y = v.y.clamp(0.0, v.grid.end(&spots));
    // (what came since, and what's still to read: on screen, then a screen below and above it)
    let near = |t: &Spot, by: f32| t.pic && t.y + t.h > y - by && t.y < y + v.grid.room + by;
    let id = |i: usize| v.apps[v.results[i]].icon.strip_prefix("clip:").unwrap_or("").to_string();
    READ.with(|r| {
        let (m, n) = &mut *r.borrow_mut();
        *n += 1;
        for (k, pic) in READY.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default() { m.insert(k, Read { pic, came: Instant::now(), seen: *n, drawn: None }); }
        let mut want: Vec<String> = Vec::new();
        for by in [0.0, v.grid.room] {
            for (i, _) in spots.iter().enumerate().filter(|(_, t)| near(t, by)) {
                let k = id(i);
                match m.get_mut(&k) { Some(r) => r.seen = *n, None => if !want.contains(&k) { want.push(k) } }
            }
        }
        trim(m, KEPT);
        ask(want);
    });
    let Some(mut layer) = Pixmap::new(w, h) else { return hits };
    let mut items = Vec::new();
    let round = 15.0;
    let over = v.hover.filter(|h| *h < clipkeep::WIPE).map(clipkeep::row);
    for (at, t) in spots.iter().enumerate() {
        if t.y + t.h <= y || t.y >= y + v.grid.room { continue; }
        let e = &v.apps[v.results[at]];
        let (bx, by) = (pad + t.x, top + t.y - y);
        items.push(crate::rowsway::Item { key: crate::rowsway::entry("clip", e), x: bx * s, y: by * s, w: t.w * s, h: t.h * s });
        let pm = &mut layer.as_mut();
        if at != v.sel && over == Some(at) { Painter::pill(pm, bx * s, by * s, t.w * s, t.h * s, round * s, p.colors.soft); }
        let (from, to) = (by.max(top), (by + t.h).min(top + v.grid.room));
        let own = Own { at, hover: v.hover, near: over == Some(at) || at == v.sel, pinned: matches!(e.act, Do::Pinned(_)), cut: (from, to) };
        if t.pic { picture(p, pm, e, &id(at), (bx, by, t.w, t.h), s, v.query, &own, &mut hits); } else { words(p, pm, e, (bx, by, t.w, t.h), s, &own, &mut hits); }
        // (only what shows can be pressed)
        if to > from + 4.0 { hits.push((bx, from, t.w, to - from, at)); }
    }
    // (the chosen one's box, gliding from one to the next, a row's into a picture's)
    let cut = (0.0, top * s, w as f32, v.grid.room * s);
    if let Some(t) = spots.get(v.sel) {
        let goal = [t.x, t.y, t.w, t.h];
        let b = BOX.with(|b| {
            let mut b = b.borrow_mut();
            let l = b.get_or_insert_with(|| goal.map(Tween::at));
            for (t, g) in l.iter_mut().zip(goal) { t.go(g, if progress < 1.0 { 0.0 } else { crate::draw::ms(170.0) }, crate::draw::OUT_CUBIC); if t.moving() { MOVES.set(true); } }
            [l[0].now(), l[1].now(), l[2].now(), l[3].now()]
        });
        let by = top + b[1] - y;
        if by < top + v.grid.room && by + b[3] > top {
            if by >= top && by + b[3] <= top + v.grid.room { Painter::pill(&mut pm, (pad + b[0]) * s, by * s, b[2] * s, b[3] * s, round * s, p.colors.softer); }
            else if let Some(mut l) = crate::draw::scratch(w, h) {
                Painter::pill(&mut l.as_mut(), (pad + b[0]) * s, by * s, b[2] * s, b[3] * s, round * s, p.colors.softer);
                crate::draw::blit_clip(&mut pm, &l, cut.0, cut.1, cut.2, cut.3);
            }
        }
    }
    crate::rowsway::lay(&mut layer, &items, v.results.iter().filter_map(|i| v.apps.get(*i)).map(|e| crate::rowsway::entry("clip", e)));
    crate::draw::blit_clip(&mut pm, &layer, cut.0, cut.1, cut.2, cut.3);
    fade(pm, progress, hits)
}
fn fade(mut pm: PixmapMut, progress: f32, hits: Vec<(f32, f32, f32, f32, usize)>) -> Vec<(f32, f32, f32, f32, usize)> {
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// the X at the menu's top right (its right end, its top): pressed once it asks, and grows for the
/// words. Returns how wide it is now
fn wiper(p: &mut Painter, pm: &mut PixmapMut, v: &View, (end, y): (f32, f32), s: f32, hits: &mut Hits) -> f32 {
    let ask = v.grid.asks();
    let label = crate::i18n::tr("Again to clear it all").to_string();
    let lw = (p.width(&label, 13.0 * s) / s).min(v.grid.wide() * 0.5);
    let goal = [if ask { 1.0 } else { 0.0 }, if v.hover == Some(clipkeep::WIPE) { 1.0 } else { 0.0 }, lw];
    let [k, hot, lw] = WIPE_AT.with(|b| {
        let mut b = b.borrow_mut();
        let l = b.get_or_insert_with(|| goal.map(Tween::at));
        for (t, (g, ms)) in l.iter_mut().zip(goal.into_iter().zip([220.0, 140.0, 0.0])) { t.go(g, crate::draw::ms(ms), crate::draw::OUT_CUBIC); if t.moving() { MOVES.set(true); } }
        [l[0].now(), l[1].now(), l[2].now()]
    });
    let w = FIELD + (lw + 12.0) * k;
    let (red, on) = (p.colors.m("error", (255, 180, 171), 1.0), p.colors.m("on_error", (105, 0, 5), 1.0));
    let mix = |a: Color, b: Color, k: f32| Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha() + (b.alpha() - a.alpha()) * k).unwrap_or(b);
    let x = end - w;
    Painter::pill(pm, x * s, y * s, w * s, FIELD * s, 18.0 * s, mix(p.colors.soft, red, k.max(hot * 0.25)));
    let ink = mix(mix(p.colors.dim, p.colors.text, hot), on, k);
    let g = crate::glyphs::icon("close").to_string();
    let gw = p.width_k(&g, 20.0 * s, 1);
    p.text_k(pm, &g, (end - FIELD / 2.0) * s - gw / 2.0, (y + FIELD / 2.0) * s, 20.0 * s, ink, 1);
    if k > 0.5 {
        let mut c = on;
        c.set_alpha(on.alpha() * ((k - 0.5) * 2.0).clamp(0.0, 1.0));
        let t = p.fit(&label, 13.0 * s, 0, lw * s + 1.0);
        p.text(pm, &t, (x + 16.0) * s, (y + FIELD / 2.0) * s, 13.0 * s, c, false);
    }
    hits.push((x, y, w, FIELD, clipkeep::WIPE));
    w
}

/// one entry as it's drawn: which, what's under the pointer, whether it's this one (or it's chosen),
/// and the part of the list that shows
struct Own { at: usize, hover: Option<usize>, near: bool, pinned: bool, cut: (f32, f32) }
type Hits = Vec<(f32, f32, f32, f32, usize)>;

/// a small button at (x, mid): a box under the pointer; `plate`: over a picture, on a dark disc
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, name: &str, base: usize, o: &Own, (x, mid): (f32, f32), plate: bool, s: f32, hits: &mut Hits) {
    let hot = o.hover == Some(base + o.at);
    let (red, on) = (p.colors.m("error", (255, 180, 171), 1.0), p.colors.m("on_error", (105, 0, 5), 1.0));
    let ink = if plate {
        let d = 26.0;
        let back = if hot && base == BIN { red } else { Color::from_rgba8(0, 0, 0, if hot { 235 } else { 165 }) };
        Painter::pill_plain(pm, (x + 15.0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, back);
        if hot && base == BIN { on } else if base == PIN && o.pinned { p.colors.accent } else { Color::WHITE }
    } else {
        if hot { Painter::pill(pm, x * s, (mid - 15.0) * s, 30.0 * s, 30.0 * s, 10.0 * s, p.colors.card()); }
        if base == PIN && o.pinned { p.colors.accent } else if hot { if base == BIN { red } else { p.colors.text } } else { p.colors.dim }
    };
    let g = crate::glyphs::icon(name).to_string();
    let px = if plate { 16.0 } else { 17.0 };
    let gw = p.width_k(&g, px * s, 1);
    p.text_k(pm, &g, (x + 15.0) * s - gw / 2.0, mid * s, px * s, ink, 1);
    // (before the entry's own: the first box under the pointer counts)
    let (from, to) = ((mid - 16.0).max(o.cut.0), (mid + 16.0).min(o.cut.1));
    if to > from + 4.0 { hits.push((x - 1.0, from, 32.0, to - from, base + o.at)); }
}
/// as much of `t` as fits
fn cut(p: &mut Painter, t: &str, px: f32, room: f32) -> String { p.fit(t, px, 0, room) }

/// a row of text: its icon (a colour: its swatch), its first words, what it is
fn words(p: &mut Painter, pm: &mut PixmapMut, e: &Entry, (x, y, w, h): (f32, f32, f32, f32), s: f32, o: &Own, hits: &mut Hits) {
    let mid = y + h / 2.0;
    let (text, dim) = (p.colors.text, p.colors.dim);
    Painter::pill(pm, (x + 10.0) * s, (mid - 17.0) * s, 34.0 * s, 34.0 * s, 12.0 * s, p.colors.soft);
    if let Some(c) = e.icon.strip_prefix("swatch:#").and_then(|h| u32::from_str_radix(h, 16).ok()) {
        // (the screen's pixels are blue-green-red: the code's colour turned round to them)
        let col = Color::from_rgba8((c & 0xff) as u8, (c >> 8 & 0xff) as u8, (c >> 16) as u8, 255);
        Painter::pill(pm, (x + 16.0) * s, (mid - 11.0) * s, 22.0 * s, 22.0 * s, 11.0 * s, col);
    } else if let Some((g, k)) = &e.glyph { p.text_k(pm, g, (x + 16.0) * s, mid * s, 20.0 * s, text, *k); }
    let mut end = x + w - 10.0;
    if o.near { end -= 30.0; button(p, pm, "delete", BIN, o, (end, mid), false, s, hits); end -= 4.0; }
    if o.near || o.pinned { end -= 30.0; button(p, pm, "push_pin", PIN, o, (end, mid), false, s, hits); }
    let room = (end - 8.0 - x - 56.0) * s;
    let n = cut(p, &e.name, 14.0 * s, room);
    p.text(pm, &n, (x + 56.0) * s, (mid - if e.sub.is_empty() { 0.0 } else { 8.0 }) * s, 14.0 * s, text, false);
    let t = cut(p, &e.sub, 12.0 * s, room);
    p.text(pm, &t, (x + 56.0) * s, (mid + 10.0) * s, 12.0 * s, dim, false);
}

/// a picture, its name under it, an X on its corner (and a pin under the pointer)
#[allow(clippy::too_many_arguments)]
fn picture(p: &mut Painter, pm: &mut PixmapMut, e: &Entry, id: &str, (x, y, w, h): (f32, f32, f32, f32), s: f32, query: &str, o: &Own, hits: &mut Hits) {
    let (px, py) = (((x + IN) * s).round(), ((y + IN) * s).round());
    let (pw, ph) = (((w - 2.0 * IN) * s).round().max(1.0), ((h - IN - NAME) * s).round().max(1.0));
    let r = crate::draw::corner_now(11.0 * s, pw, ph);
    READ.with(|m| {
        let mut m = m.borrow_mut();
        let got = m.0.get_mut(id);
        let a = got.as_ref().map_or(0.0, |r| if crate::draw::animations_on() { (r.came.elapsed().as_secs_f32() / 0.22).min(1.0) } else { 1.0 });
        // (while it's read: its room, quiet)
        if a < 1.0 { Painter::pill_plain(pm, px, py, pw, ph, r, p.colors.soft); }
        let Some(got) = got else { return };
        if a < 1.0 { MOVES.set(true); }
        let Some(pic) = &got.pic else {
            let g = crate::glyphs::icon("image").to_string();
            let gw = p.width_k(&g, 30.0 * s, 1);
            Painter::pill_plain(pm, px, py, pw, ph, r, p.colors.soft);
            p.text_k(pm, &g, px + (pw - gw) / 2.0, py + ph / 2.0, 30.0 * s, p.colors.dim, 1);
            return;
        };
        // (kept as it's drawn: scrolling only moves it)
        if got.drawn.as_ref().is_none_or(|d| (d.width(), d.height()) != (pw as u32, ph as u32)) { got.drawn = framed(pic, pw as u32, ph as u32, r, s, p.colors.soft); }
        if let Some(d) = &got.drawn { pm.draw_pixmap(px as i32, py as i32, d.as_ref(), &tiny_skia::PixmapPaint { opacity: a, ..Default::default() }, tiny_skia::Transform::identity(), None); }
    });
    // (at its top right, over it: always there, brighter under the pointer)
    let bm = y + IN + 19.0;
    let mut end = x + w - IN - 34.0;
    button(p, pm, "close", BIN, o, (end, bm), true, s, hits);
    end -= 30.0;
    if (o.near || o.pinned) && end > x + 2.0 { button(p, pm, "push_pin", PIN, o, (end, bm), true, s, hits); }
    // (found by the words on it: those say so)
    let found = if query.trim().is_empty() { None } else { clipkeep::words(&e.id).and_then(|t| clipkeep::around(&t, query)) };
    let room = (w - 2.0 * IN - 6.0) * s;
    let base = y + h - NAME;
    let (text, dim) = (p.colors.text, p.colors.dim);
    // (a narrow one: only its size, whole, instead of "Picture · 400 ×…")
    fn short<'a>(p: &mut Painter, t: &'a str, px: f32, room: f32) -> &'a str { if p.width(t, px) <= room { t } else { t.rsplit(" · ").next().unwrap_or(t) } }
    let name = short(p, &e.name, 12.5 * s, room);
    let n = cut(p, name, 12.5 * s, room);
    p.text(pm, &n, (x + IN + 3.0) * s, (base + 12.5) * s, 12.5 * s, text, false);
    let sub = match &found { Some(f) => &f[..], None => short(p, &e.sub, 11.0 * s, room) };
    let t = cut(p, sub, 11.0 * s, room);
    p.text(pm, &t, (x + IN + 3.0) * s, (base + 28.0) * s, 11.0 * s, dim, false);
}
/// a picture in a box `w` by `h` with round corners: it fills it when it's near its shape, else it
/// stands whole in it; a small one isn't blown up past its own size
fn framed(pic: &Pixmap, w: u32, h: u32, r: f32, s: f32, back: Color) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let (fw, fh) = (w as f32 / pic.width() as f32, h as f32 / pic.height() as f32);
    let k = if fw.max(fh) / fw.min(fh) < 1.12 { fw.max(fh) } else { fw.min(fh) }.min(s.max(1.0) * if pic.width() < 40 && pic.height() < 40 { 2.0 } else { 1.0 });
    let (dx, dy) = (((w as f32 - pic.width() as f32 * k) / 2.0).round(), ((h as f32 - pic.height() as f32 * k) / 2.0).round());
    out.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, dx, dy), None);
    // (round where the picture ends, also when it's narrower or lower than its box)
    let (x0, y0) = (dx.max(0.0), dy.max(0.0));
    let (pw, ph) = (w as f32 - 2.0 * x0, h as f32 - 2.0 * y0);
    let mut m = Pixmap::new(w, h)?;
    Painter::pill_plain(&mut m.as_mut(), x0, y0, pw, ph, r.min(pw / 2.0).min(ph / 2.0), Color::WHITE);
    for (d, a) in out.data_mut().chunks_exact_mut(4).zip(m.data().chunks_exact(4)) { if a[3] < 255 { for b in d { *b = (*b as u32 * a[3] as u32 / 255) as u8; } } }
    if x0 < 1.0 && y0 < 1.0 && pic.data().chunks_exact(4).all(|p| p[3] == 255) { return Some(out); }
    // (its box behind it, seen round it and through a see-through one)
    let mut under = Pixmap::new(w, h)?;
    Painter::pill_plain(&mut under.as_mut(), 0.0, 0.0, w as f32, h as f32, r, back);
    under.draw_pixmap(0, 0, out.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    Some(under)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_rows_and_pictures_fill_their_lines() {
        // (a picture, a row of text, then six pictures, as on the owner's screen)
        let l = lay(&[Some(4.1), None, Some(1.0), Some(1.59), Some(2.7), Some(2.15), Some(1.97), Some(3.7)], 536.0);
        assert_eq!(l.len(), 8);
        assert!(!l[1].pic && l[1].w == 536.0 && l[1].h == ROW - 4.0);
        // (none over another, none outside the list, in the order they were copied)
        for (i, a) in l.iter().enumerate() {
            assert!(a.x >= 0.0 && a.x + a.w <= 536.5 && a.w > 80.0, "{i}: {a:?}");
            for b in &l[i + 1..] { assert!(b.y >= a.y + a.h || b.y == a.y && b.x >= a.x + a.w, "{a:?} {b:?}"); }
        }
        // (a full line goes from one side to the other)
        let y = l[2].y;
        let end = l.iter().filter(|t| t.y == y).map(|t| t.x + t.w).fold(0.0, f32::max);
        assert!((end - 536.0).abs() < 1.0, "{end}");
    }
    #[test]
    fn odd_shapes_stay_in_the_list() {
        for a in [0.01, 0.4, 1.0, 9.0, 400.0] { for n in 1..9 { for t in lay(&vec![Some(a); n], 536.0) { assert!(t.w >= 80.0 && t.x + t.w <= 537.0 && t.h > 80.0 && t.h < 260.0, "{a} {n} {t:?}"); } } }
    }
    #[test]
    fn the_arrows_go_where_they_point() {
        let l = lay(&[None, Some(1.5), Some(1.5), Some(1.5), None], 536.0);
        assert_eq!(Grid::go(&l, 0, 0, 1), 1);
        assert_eq!(Grid::go(&l, 1, 1, 0), 2);
        assert_eq!((Grid::go(&l, 1, 0, -1), Grid::go(&l, 0, 0, -1)), (0, 0));
        assert_eq!(Grid::go(&l, 4, 0, 1), 4);
        let down = Grid::go(&l, 2, 0, 1);
        assert!(l[down].y > l[2].y);
        let g = Grid { room: 300.0, w: 560.0, armed: None };
        assert_eq!(g.show(&l, 0, 80.0), 0.0);
        assert_eq!(g.show(&l, 4, 0.0), g.end(&l));
    }
    #[test]
    fn the_history_is_cleared_on_the_second_press() {
        let mut g = Grid::new((2560.0, 1440.0));
        assert_eq!((g.size().0, g.room), (800, 440.0));
        assert!(!g.sure() && g.sure() && !g.sure());
        g.calm();
        assert!(!g.sure());
        g.armed = Instant::now().checked_sub(std::time::Duration::from_secs(4));
        assert!(!g.sure());
        assert!(Grid::new((400.0, 500.0)).size().0 <= 420);
    }
    #[test]
    fn a_pictures_shape_is_read() {
        let e = |icon: &str, id: &str| Entry { cats: String::new(), id: id.into(), name: String::new(), sub: String::new(), keywords: String::new(), icon: icon.into(), glyph: None, act: Do::Nothing };
        assert_eq!(shape(&e("clip:4", "4\t[[ binary data 239 KiB png 1000x500 ]]")), Some(2.0));
        assert_eq!(shape(&e("clip:4", "4\t[[ binary data 239 KiB png ]]")), Some(1.5));
        assert_eq!(shape(&e("", "5\thello 100x200 ]]")), None);
    }
}
