//! The launcher's Riel look (Settings → Menus & launcher → Launcher; the design is Alexbyxd's,
//! GitHub #95): one calm column of apps in a card as tall as what's in it, your favourites first,
//! then the ones you open most, and the search field as a pill along the bottom. The rows that stay
//! glide to their new place as you type, the others leave and come in; the light under the chosen
//! row travels to it; a press sends a ripple through its row. What can be typed is the same as in
//! the Classic look (launcher.rs query_apps). A ring of the apps you open most can stand beside
//! the list: the taller, the more often.
//!
//! The card is drawn in a surface as big as it can get (`Lay`), against the end of it that's nearer
//! the screen's edge, so the field stays put while the card grows and shrinks.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;
use tiny_skia::{Color, Pixmap, PixmapMut};
use crate::draw::{mid, ms, Motion, Painter, Tween, ENTER, SPRINGY, STANDARD};
use crate::launcher::{app_icon, cut_to, Entry, Lay, FAV_BASE};

/// a row, and from one to the next
const ROW: f32 = 57.0;
pub const STEP: f32 = 65.0;
/// the field along the bottom, and from the list to it
const FIELD: f32 = 48.0;
const GAP: f32 = 12.0;
/// "Nothing matches that"
const NONE_H: f32 = 128.0;
pub const ROUND: f32 = 28.0;
/// the ring's column, and how many apps stand on it
const RING_W: f32 = 250.0;
const RING_N: usize = 6;
/// the field's × (a hit, as launcher.rs CAT_BASE)
pub const CLEAR: usize = 3_000_000;
/// room round a picture kept apart: a card right to its picture's edges is taken for a menu's own
/// box by the styles that treat those differently (Painter::pill)
const MX: f32 = 6.0;
const MY: f32 = 24.0;

/// this look is picked
pub fn on(v: &serde_json::Value) -> bool { v["search"]["look"].as_str() == Some("riel") }
pub fn ring_on(v: &serde_json::Value) -> bool { on(v) && v["search"]["ring"].as_bool() == Some(true) }

fn pad() -> f32 { crate::draw::pad_in(ROUND, 2000.0, 2000.0, 16.0) }
fn list_h(n: usize, rows: usize) -> f32 { if n == 0 { NONE_H } else { n.min(rows) as f32 * STEP - (STEP - ROW) } }
/// the whole card's size: `width` across (the ring beside it on top), `rows` at most
pub fn size(width: f32, rows: usize, ring: bool) -> (u32, u32) {
    let rows = if ring { rows.max(5) } else { rows };
    ((width + if ring { RING_W + GAP } else { 0.0 }).round() as u32, (pad() * 2.0 + list_h(rows, rows).max(NONE_H) + GAP + FIELD).round() as u32)
}

/// a row drawn last time: whose, where (from the list's top) and how solid
struct Seen { key: u64, e: Entry, y: f32, a: f32 }
/// a row leaving
struct Gone { key: u64, e: Entry, y: f32, a: Tween }
/// a row on its way: its place in the list, how solid (it waits a moment for the others to leave)
struct Way { y: Tween, a: Tween, from: Instant }

pub struct Riel {
    /// against the bottom of its surface (the field stays put), or its top
    pub down: bool,
    /// the card as last drawn and the field's top and bottom in it (logical, on the surface)
    pub card: (f32, f32, f32, f32),
    pub field: (f32, f32),
    /// something on it is on its way: another frame
    pub moving: bool,
    /// how often each app was opened, by its id as the settings keep it; whether it's shown
    counts: HashMap<String, u32>,
    show: bool,
    /// the ring's apps (indexes into the apps, most opened first), and the turn it's at
    ring: Vec<(usize, u32)>,
    turn: Tween,
    sig: Option<u64>,
    seen: Vec<Seen>,
    ways: HashMap<u64, Way>,
    gone: Vec<Gone>,
    motion: Motion,
    tall: Tween,
    light: Tween,
    none: Tween,
    ripple: Option<(u64, f32, f32, Instant)>,
    pics: HashMap<u64, Rc<Pixmap>>,
    pics_for: u64,
}

fn hash(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts { for b in p.bytes().chain([0x1f]) { h = (h ^ b as u64).wrapping_mul(0x100000001b3); } }
    h
}
fn key(e: &Entry) -> u64 { hash(&[&e.id, &e.name, &e.sub, &e.icon]) }
fn faded(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
/// how long a ripple takes to cross its row and go, in seconds
fn ripple_s() -> (f32, f32) { (ms(450.0), ms(300.0)) }

impl Riel {
    pub fn new(apps: &[Entry], v: &serde_json::Value) -> Riel {
        let counts: HashMap<String, u32> = v["launches"].as_object().into_iter().flatten().filter_map(|(k, n)| Some((k.clone(), n.as_f64()?.clamp(0.0, 9_999_999.0) as u32))).filter(|x| x.1 > 0).collect();
        let mut ring: Vec<(usize, u32)> = if ring_on(v) { apps.iter().enumerate().filter_map(|(i, a)| Some((i, *counts.get(&a.id.replace('.', "_"))?))).collect() } else { Vec::new() };
        ring.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| apps[a.0].name.cmp(&apps[b.0].name)));
        ring.truncate(RING_N);
        Riel { down: true, card: (0.0, 0.0, 0.0, 0.0), field: (0.0, 0.0), moving: false, counts, show: v["search"]["counts"].as_bool() != Some(false), ring, turn: Tween::at(-150.0),
            sig: None, seen: Vec::new(), ways: HashMap::new(), gone: Vec::new(), motion: Motion::default(), tall: Tween::at(0.0), light: Tween::at(0.0), none: Tween::at(0.0), ripple: None,
            pics: HashMap::new(), pics_for: 0 }
    }
    /// the apps read again (one hidden, a favourite more): the counts and the ring anew, what's on it
    /// now going to its new place
    pub fn again(&mut self, apps: &[Entry], v: &serde_json::Value) {
        let n = Riel::new(apps, v);
        (self.counts, self.show, self.ring) = (n.counts, n.show, n.ring);
        self.pics.clear();
    }
    /// pressed at (x, y): a ripple from there, in that row. False: with no animations there's none
    pub fn press(&mut self, e: &Entry, x: f32, y: f32) -> bool {
        if !crate::draw::animations_on() || crate::draw::reduced_motion() { return false; }
        self.ripple = Some((key(e), x, y, Instant::now()));
        true
    }
    pub fn has_ring(&self) -> bool { self.ring.len() > 1 }
    /// the app beside `now` on the ring (its index into the apps); `now` not on it: the first
    pub fn beside(&self, now: Option<usize>, right: bool) -> Option<usize> {
        let n = self.ring.len();
        if n == 0 { return None; }
        let to = match self.ring.iter().position(|q| Some(q.0) == now) { Some(i) => if right { (i + 1) % n } else { (i + n - 1) % n }, None => 0 };
        Some(self.ring[to].0)
    }
    fn count(&self, e: &Entry) -> u32 { if self.show && !e.id.is_empty() { self.counts.get(&e.id.replace('.', "_")).copied().unwrap_or(0) } else { 0 } }

    /// the results changed: who stays glides to their new place, who's gone leaves, who's new comes in
    fn sync(&mut self, v: &View, top_i: usize) {
        let mut sig: u64 = v.results.len() as u64;
        for &i in v.results { sig = sig.rotate_left(5) ^ key(&v.apps[i]); }
        if self.sig == Some(sig) { return; }
        let first = self.sig.is_none();
        self.sig = Some(sig);
        self.ways.clear();
        let mut old = std::mem::take(&mut self.seen);
        if first || !crate::draw::animations_on() || v.still { self.gone.clear(); return; }
        for (i, &ai) in v.results.iter().enumerate().skip(top_i).take(v.lay.rows + 1) {
            let k = key(&v.apps[ai]);
            let to = i as f32 * STEP;
            let way = match old.iter().position(|o| o.key == k) {
                Some(at) => {
                    let o = old.swap_remove(at);
                    let (mut y, mut a) = (Tween::at(o.y + v.top_f * STEP), Tween::at(o.a));
                    y.go(to, ms(420.0), SPRINGY);
                    a.go(1.0, ms(140.0), STANDARD);
                    Way { y, a, from: Instant::now() }
                }
                None => Way { y: Tween::at(to), a: Tween::at(0.0), from: Instant::now() + std::time::Duration::from_secs_f32(ms(70.0)) },
            };
            self.ways.insert(k, way);
        }
        self.gone.retain(|g| !self.ways.contains_key(&g.key));
        for o in old { let mut a = Tween::at(o.a); a.go(0.0, ms(150.0), crate::draw::EXIT); self.gone.push(Gone { key: o.key, e: o.e, y: o.y, a }); }
        let n = self.gone.len();
        if n > 16 { self.gone.drain(..n - 16); }
    }
}

pub struct View<'a> {
    pub apps: &'a [Entry],
    pub results: &'a [usize],
    pub query: &'a str,
    pub sel: usize,
    /// the first row as drawn, gliding
    pub top_f: f32,
    pub hover: Option<usize>,
    pub lay: &'a Lay,
    /// a picture for its opening, or a preview: everything where it's going at once
    pub still: bool,
}

/// a picture laid with its middle at (cx, cy), `k` times its size and `a` solid, inside `clip` (px)
fn lay_pic(pm: &mut PixmapMut, src: &Pixmap, cx: f32, cy: f32, k: f32, a: f32, clip: (f32, f32, f32, f32)) {
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let c = ((clip.0.round() as i32).max(0), (clip.1.round() as i32).max(0), (clip.2.round() as i32).min(pm.width() as i32), (clip.3.round() as i32).min(pm.height() as i32));
    if a <= 0.004 || k <= 0.01 { return; }
    if (k - 1.0).abs() < 0.002 && a > 0.996 {
        crate::draw::blit_over(pm, src, (cx - sw as f32 / 2.0).round() as i32, (cy - sh as f32 / 2.0).round() as i32, Some(c));
        return;
    }
    let (w, h) = (sw as f32 * k, sh as f32 * k);
    let (x0, y0) = (cx - w / 2.0, cy - h / 2.0);
    let (ax, ay, bx, by) = ((x0.floor() as i32).max(c.0), (y0.floor() as i32).max(c.1), ((x0 + w).ceil() as i32).min(c.2), ((y0 + h).ceil() as i32).min(c.3));
    if bx <= ax || by <= ay { return; }
    let al = (a.clamp(0.0, 1.0) * 256.0) as u32;
    let (dw, sd) = (pm.width() as usize, src.data());
    let dd = pm.data_mut();
    // (between the four pixels round each place, in 1/256ths)
    let at = |d: i32, o: f32, n: i32| -> (usize, usize, u32) {
        let f = ((((d as f32 + 0.5 - o) / k - 0.5) * 65536.0) as i64).clamp(0, ((n - 1) as i64) << 16);
        let i = (f >> 16) as usize;
        (i, (i + 1).min(n as usize - 1), ((f >> 8) & 255) as u32)
    };
    let cols: Vec<(usize, usize, u32)> = (ax..bx).map(|x| at(x, x0, sw)).collect();
    for y in ay..by {
        let (r0, r1, fy) = at(y, y0, sh);
        let (l0, l1) = (&sd[r0 * sw as usize * 4..][..sw as usize * 4], &sd[r1 * sw as usize * 4..][..sw as usize * 4]);
        let d = &mut dd[(y as usize * dw + ax as usize) * 4..][..cols.len() * 4];
        for (o, &(c0, c1, fx)) in d.chunks_exact_mut(4).zip(&cols) {
            let mix = |b: usize| {
                let t = l0[c0 * 4 + b] as u32 * (256 - fx) + l0[c1 * 4 + b] as u32 * fx;
                let u = l1[c0 * 4 + b] as u32 * (256 - fx) + l1[c1 * 4 + b] as u32 * fx;
                (((t * (256 - fy) + u * fy) >> 16) * al) >> 8
            };
            let sa = mix(3);
            if sa == 0 { continue; }
            for (b, v) in o.iter_mut().enumerate() { *v = (mix(b) + *v as u32 * (255 - sa) / 255).min(255) as u8; }
        }
    }
}

/// a rounded box as a picture of its own (`MX`, `MY` clear round it)
fn slab(w: f32, h: f32, r: f32, s: f32, fill: Color, line: Option<(Color, f32)>) -> Option<Pixmap> {
    let mut pic = Pixmap::new(((w + 2.0 * MX) * s).ceil() as u32, ((h + 2.0 * MY) * s).ceil() as u32)?;
    // (its middle on the picture's, so it lands where it's laid)
    let (x, y) = ((pic.width() as f32 - w * s) / 2.0, (pic.height() as f32 - h * s) / 2.0);
    let mut pm = pic.as_mut();
    match line { Some((c, lw)) if lw > 0.0 && c.alpha() > 0.003 => crate::prefs::boxed(&mut pm, x / s, y / s, w, h, r, fill, lw, c, s), _ => Painter::pill(&mut pm, x, y, w * s, h * s, r * s, fill) }
    Some(pic)
}

struct Cols { text: Color, dim: Color, hi: Color, control: Color, accent: Color, hair: Color, sel: Color, acc_box: Color }
fn cols(p: &Painter) -> Cols {
    let c = &p.colors;
    Cols { text: c.text, dim: c.dim, hi: c.m("surface_container_high", (40, 40, 46), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0), accent: c.accent, hair: c.hair,
        sel: c.m("secondary_container", (79, 79, 79), 1.0), acc_box: crate::draw::lerp(c.m("surface_container_high", (40, 40, 46), 1.0), c.accent, 0.14) }
}

/// an app's row (its tile, name and what it is; "Favourite" and how often it was opened at its end)
fn row_pic(p: &mut Painter, icons: &mut crate::icons::Icons, e: &Entry, w: f32, s: f32, star: bool, count: u32) -> Option<Pixmap> {
    let c = cols(p);
    let mut pic = Pixmap::new((w * s).round().max(1.0) as u32, (ROW * s).round().max(1.0) as u32)?;
    let mut pm = pic.as_mut();
    let my = ROW * s / 2.0;
    let t = 45.0;
    Painter::pill(&mut pm, 12.0 * s, my - t * s / 2.0, t * s, t * s, 14.0 * s, c.control);
    // (an emoji and an app's own icon bigger than a line icon)
    let px = match &e.glyph { Some((_, 2)) => 31.0, Some(_) => 28.0, None => 32.0 };
    app_icon(p, icons, &mut pm, e, (12.0 + t / 2.0) * s, my, px * s, s);
    let mut end = w - 14.0;
    if count > 0 {
        let n = format!("{count}×");
        let nw = p.width(&n, 12.0 * s) / s;
        end -= nw;
        p.text(&mut pm, &n, end * s, my, 12.0 * s, c.dim, false);
        end -= 10.0;
    }
    if star {
        let word = crate::i18n::tr("Favourite").to_string();
        let ww = p.width_k(&word, 11.0 * s, 5) / s;
        let bw = ww + 34.0;
        // (little room: the star alone)
        let small = end - bw < w * 0.45;
        let bw = if small { 26.0 } else { bw };
        end -= bw;
        crate::prefs::boxed(&mut pm, end, my / s - 12.0, bw, 24.0, 9.0, c.acc_box, 1.0, faded(c.accent, 0.45), s);
        crate::cc::glyph_f(p, &mut pm, "star", end + 13.0, my / s, 14.0, c.accent, s, true);
        if !small { p.text_k(&mut pm, &word, (end + 24.0) * s, my, 11.0 * s, c.accent, 5); }
        end -= 10.0;
    }
    let tx = 70.0;
    let room = (end - tx - 4.0).max(20.0) * s;
    let name = cut_to(p, &e.name, 14.0 * s, room);
    if e.sub.is_empty() { p.text(&mut pm, &name, tx * s, my, 14.0 * s, c.text, false); }
    else {
        p.text(&mut pm, &name, tx * s, my - 9.0 * s, 14.0 * s, c.text, false);
        let sub = cut_to(p, &e.sub, 12.0 * s, room);
        p.text(&mut pm, &sub, tx * s, my + 10.0 * s, 12.0 * s, c.dim, false);
    }
    Some(pic)
}

/// "Nothing matches that", with what else can be typed
fn none_pic(p: &mut Painter, w: f32, s: f32) -> Option<Pixmap> {
    let c = cols(p);
    let mut pic = slab(w, NONE_H, 16.0, s, faded(c.hi, 0.0), Some((c.hair, 1.0)))?;
    let (ox, oy) = ((pic.width() as f32 / s - w) / 2.0, (pic.height() as f32 / s - NONE_H) / 2.0);
    let mut pm = pic.as_mut();
    let mx = ox + w / 2.0;
    crate::cc::glyph_f(p, &mut pm, "search", mx, oy + 30.0, 22.0, c.accent, s, false);
    let t = crate::i18n::tr("Nothing matches that").to_string();
    let tw = p.width_k(&t, 14.0 * s, 5);
    p.text_k(&mut pm, &t, mx * s - tw / 2.0, (oy + 56.0) * s, 14.0 * s, c.text, 5);
    let hint = crate::i18n::tr("Try an app's name, > for a command, : for an emoji, / for files, or a sum like 12*3").to_string();
    for (i, l) in crate::prefs::wrap(p, &hint, 12.0 * s, (w - 60.0).min(420.0) * s, 2).iter().enumerate() {
        let lw = p.width(l, 12.0 * s);
        p.text_k(&mut pm, l, mx * s - lw / 2.0, (oy + 80.0 + i as f32 * 17.0) * s, 12.0 * s, c.dim, 0);
    }
    Some(pic)
}

/// an app of the ring: a card as tall as it was opened often (`k`, 0 … 1), its icon and the number
fn stand_pic(p: &mut Painter, icons: &mut crate::icons::Icons, e: &Entry, n: u32, h: f32, lit: bool, s: f32) -> Option<Pixmap> {
    let c = cols(p);
    let mut pic = slab(STAND_W, h, 12.0, s, if lit { c.sel } else { c.control }, Some(if lit { (c.accent, 1.5) } else { (c.hair, 1.0) }))?;
    let (mx, bottom) = (pic.width() as f32 / 2.0, (pic.height() as f32 + h * s) / 2.0);
    let mut pm = pic.as_mut();
    app_icon(p, icons, &mut pm, e, mx, bottom - 40.0 * s, 30.0 * s, s);
    let t = n.to_string();
    let tw = p.width_k(&t, 12.0 * s, 5);
    p.text_k(&mut pm, &t, mx - tw / 2.0, bottom - 13.0 * s, 12.0 * s, c.text, 5);
    Some(pic)
}
const STAND_W: f32 = 58.0;

/// a kept picture, made the first time it's asked for
fn kept(pics: &mut HashMap<u64, Rc<Pixmap>>, k: u64, make: impl FnOnce() -> Option<Pixmap>) -> Option<Rc<Pixmap>> {
    if let Some(p) = pics.get(&k) { return Some(p.clone()); }
    if pics.len() > 160 { pics.clear(); }
    let p = Rc::new(make()?);
    pics.insert(k, p.clone());
    Some(p)
}

/// the launcher in this look; each thing's box (logical, on the surface) and what it is
pub fn paint(p: &mut Painter, icons: &mut crate::icons::Icons, canvas: &mut [u8], w: u32, h: u32, s: f32, r: &mut Riel, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let c = cols(p);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let pd = pad();
    let ring = v.lay.ring;
    let lw = wl - 2.0 * pd - if ring { RING_W + GAP } else { 0.0 };
    let n = v.results.len();
    r.motion.begin();
    r.motion.instant = v.still;
    r.moving = false;
    let top_f = v.top_f.max(0.0);
    let top_i = top_f.floor() as usize;
    r.sync(v, top_i);

    // the card, as tall as what's in it (with the ring beside the list: always whole)
    let most = hl - 2.0 * pd - GAP - FIELD;
    let want = if ring { most } else { list_h(n, v.lay.rows).min(most) };
    if v.still || r.tall.goal() <= 0.0 { r.tall = Tween::at(want); } else { r.tall.go(want, ms(380.0), ENTER); }
    let lh = r.tall.now().clamp(1.0, most);
    let gh = (((lh + 2.0 * pd + GAP + FIELD) * s).round() / s).min(hl);
    let y0 = if r.down { hl - gh } else { 0.0 };
    r.card = (0.0, y0, wl, gh);
    let edge = { let (ow, oc) = crate::draw::outline(c.text, c.accent); if ow > 0.0 { oc } else { c.hair } };
    // (Liquid glass is the whole of it: a fill under it would only tint it)
    if !crate::joined::lay(&mut pm) && !(gh < hl && crate::finish::glass_live()) { crate::cc::edged(&mut pm, 0.0, y0, wl, gh, ROUND, s, p.colors.card(), edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, y0 * s + s, wl * s - 2.0 * s, gh * s - 2.0 * s, (ROUND - 1.0) * s);
    let rr = (ROUND - 1.0) * s;
    crate::finish::panel(&mut pm, bx, by, bw, bh, rr, s, c.accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, rr);
    crate::finish::lava(&mut pm, bx, by, bw, bh, c.accent, crate::draw::clock_s());
    crate::finish::waves(&mut pm, bx, by, bw, bh, c.accent, crate::draw::clock_s(), 0.8);
    let mut hits = Vec::new();

    // (the pictures of the rows: made once, for these colours at this size)
    let stamp = hash(&[&format!("{:?}{:?}{:?}{:?}{lw}{s}", c.text, c.accent, c.control, c.dim), &format!("{:?}", crate::draw::look())]);
    if r.pics_for != stamp { r.pics.clear(); r.pics_for = stamp; }
    let (lx, ly) = (pd, y0 + pd);
    let clip = (lx * s, ly * s, (lx + lw) * s, (ly + lh) * s);
    let mx = (lx + lw / 2.0) * s;
    let midy = |y: f32| (ly + y + ROW / 2.0) * s;

    // the light under the chosen row, on its way to it
    if n > 0 {
        let to = v.sel as f32 * STEP;
        if v.still { r.light = Tween::at(to); } else { r.light.go(to, ms(360.0), SPRINGY); }
        if r.light.moving() { r.moving = true; }
        if let Some(pic) = kept(&mut r.pics, 1, || slab(lw, ROW, 16.0, s, c.hi, None)) { lay_pic(&mut pm, &pic, mx, midy(r.light.now() - top_f * STEP), 1.0, 1.0, clip); }
    }

    // the rows: those leaving under the ones that are there
    let favs: std::collections::HashSet<usize> = v.lay.favs.iter().copied().collect();
    let gone = std::mem::take(&mut r.gone);
    for g in &gone {
        let a = g.a.now();
        let count = r.count(&g.e);
        if let Some(pic) = r.pics.get(&hash(&["row", &g.key.to_string(), &count.to_string()])).cloned() { lay_pic(&mut pm, &pic, mx, midy(g.y), 0.9 + 0.1 * a, a, clip); }
    }
    r.gone = gone;
    r.gone.retain(|g| g.a.moving());
    if !r.gone.is_empty() { r.moving = true; }
    let mut seen = Vec::with_capacity(v.lay.rows + 1);
    for (i, &ai) in v.results.iter().enumerate().skip(top_i).take(v.lay.rows + 1) {
        let e = &v.apps[ai];
        let k = key(e);
        let (mut y, mut a) = (i as f32 * STEP, 1.0);
        if let Some(way) = r.ways.get_mut(&k) {
            if Instant::now() >= way.from { way.a.go(1.0, ms(200.0), STANDARD); }
            (y, a) = (way.y.now(), way.a.now());
            if way.y.moving() || way.a.moving() || a < 1.0 { r.moving = true; } else { r.ways.remove(&k); }
        }
        let y = y - top_f * STEP;
        let hov = r.motion.to(mid("riel hover", i), (v.hover == Some(i) && i != v.sel) as u8 as f32, 160.0, STANDARD);
        if hov > 0.004 { if let Some(pic) = kept(&mut r.pics, 2, || slab(lw, ROW, 16.0, s, crate::draw::lerp(p.colors.card(), c.hi, 0.6), None)) { lay_pic(&mut pm, &pic, mx, midy(y), 1.0, hov * a, clip); } }
        // (the ripple of a press, under what's written)
        if let Some((rk, px, py, at)) = r.ripple {
            if rk == k {
                let ((grow, go), t) = (ripple_s(), at.elapsed().as_secs_f32());
                if t >= grow + go { r.ripple = None; } else {
                    r.moving = true;
                    let far = lw.max(1.0) * 1.05 * s;
                    let rad = far * crate::draw::curve(STANDARD, (t / grow.max(0.001)).min(1.0));
                    let a = 0.22 * (1.0 - ((t - grow * 0.6) / go.max(0.001)).clamp(0.0, 1.0));
                    if let Some(mut pic) = slab(lw, ROW, 16.0, s, faded(c.accent, a), None) {
                        let (ox, oy) = (mx - pic.width() as f32 / 2.0, midy(y) - pic.height() as f32 / 2.0);
                        let (cx, cy, pw) = (px * s - ox, py * s - oy, pic.width() as usize);
                        for (q, b) in pic.data_mut().chunks_exact_mut(4).enumerate() {
                            if b[3] == 0 { continue; }
                            let d = ((q % pw) as f32 - cx).hypot((q / pw) as f32 - cy);
                            let f = ((rad - d) / (10.0 * s) + 0.5).clamp(0.0, 1.0);
                            if f < 1.0 { for x in b { *x = (*x as f32 * f) as u8; } }
                        }
                        lay_pic(&mut pm, &pic, mx, midy(y), 1.0, 1.0, clip);
                    }
                }
            }
        }
        let count = r.count(e);
        let star = ai < v.apps.len() && favs.contains(&ai);
        let pic = kept(&mut r.pics, hash(&["row", &k.to_string(), &count.to_string()]), || row_pic(p, icons, e, lw, s, star, count));
        if let Some(pic) = pic { lay_pic(&mut pm, &pic, mx, midy(y), 0.9 + 0.1 * a, a, clip); }
        // (only what shows can be pressed)
        let (v0, v1) = ((ly + y).max(ly), (ly + y + ROW).min(ly + lh));
        if v1 > v0 + 4.0 { hits.push((lx, v0, lw, v1 - v0, i)); }
        seen.push(Seen { key: k, e: e.clone(), y, a });
    }
    r.seen = seen;

    // nothing found: a card says so, growing in
    let some = (n == 0) as u8 as f32;
    if v.still { r.none = Tween::at(some); } else { r.none.go(some, ms(if some > 0.0 { 360.0 } else { 140.0 }), if some > 0.0 { SPRINGY } else { crate::draw::EXIT }); }
    if r.none.moving() { r.moving = true; }
    let k = r.none.now();
    if k > 0.004 { if let Some(pic) = kept(&mut r.pics, 3, || none_pic(p, lw, s)) { lay_pic(&mut pm, &pic, mx, (ly + if r.down && !ring { lh - NONE_H / 2.0 } else { NONE_H / 2.0 }) * s, 0.7 + 0.3 * k, k.min(1.0), clip); } }

    if ring { ring_at(p, icons, &mut pm, s, r, v, (lx + lw + GAP, ly, RING_W, lh), &c, &mut hits); }

    // the search field
    let (fx, fy, fw) = (pd, y0 + gh - pd - FIELD, wl - 2.0 * pd);
    r.field = (fy, fy + FIELD);
    let typed = !v.query.is_empty();
    let lit = r.motion.to(mid("riel field", 0), typed as u8 as f32, 200.0, STANDARD);
    crate::prefs::boxed(&mut pm, fx, fy, fw, FIELD, FIELD / 2.0, c.hi, 1.0 + 0.5 * lit, crate::draw::lerp(c.hair, c.accent, lit), s);
    let my = fy + FIELD / 2.0;
    crate::cc::glyph_f(p, &mut pm, "search", fx + 26.0, my, 20.0, c.accent, s, false);
    let tx = (fx + 46.0) * s;
    let id = mid("typed-launcher", 0);
    let shown = crate::typed::fit_end(p, v.query, 15.0 * s, (fx + fw - 48.0) * s - tx);
    let end = p.typed(&mut pm, id, &shown, tx, my * s, 15.0 * s, c.text, 0);
    let ha = crate::typed::hint(id, !typed);
    if ha > 0.01 {
        // (longer in another language than the field is wide)
        let t = p.fit(crate::i18n::tr("Search apps   ·   > run   ·   : emoji   ·   / files"), 15.0 * s, 0, (fx + fw - 26.0) * s - tx);
        p.text_k(&mut pm, &t, tx, my * s, 15.0 * s, crate::typed::faded(c.dim, ha), 0);
    }
    Painter::pill(&mut pm, end + (1.0 - 3.0 * ha) * s, (my - 10.0) * s, 2.0 * s, 20.0 * s, s, c.accent);
    if lit > 0.02 {
        let (cx, hov) = (fx + fw - 24.0, v.hover == Some(CLEAR));
        Painter::pill(&mut pm, (cx - 12.0) * s, (my - 12.0) * s, 24.0 * s, 24.0 * s, 12.0 * s, faded(if hov { c.sel } else { c.control }, lit));
        crate::cc::glyph_f(p, &mut pm, "close", cx, my, 14.0, faded(c.text, lit), s, false);
        if typed { hits.push((cx - 16.0, my - 16.0, 32.0, 32.0, CLEAR)); }
    }
    if r.tall.moving() || r.motion.moving { r.moving = true; }
    hits
}

/// the ring of the apps you open most, in the box (x, y, w, h): each stands on it where its share
/// puts it (opened more: taller, further out), the chosen one (else the first) turned to the front
#[allow(clippy::too_many_arguments)]
fn ring_at(p: &mut Painter, icons: &mut crate::icons::Icons, pm: &mut PixmapMut, s: f32, r: &mut Riel, v: &View, (x, y, w, h): (f32, f32, f32, f32), c: &Cols, hits: &mut Vec<(f32, f32, f32, f32, usize)>) {
    crate::prefs::boxed(pm, x, y, w, h, 16.0, crate::draw::lerp(p.colors.card(), c.hi, 0.6), 1.0, c.hair, s);
    let ix = crate::draw::pad_in(16.0, w, h, 14.0);
    let t = p.fit(crate::i18n::tr("Opened most"), 13.0 * s, 5, (w - 2.0 * ix) * s);
    p.text_k(pm, &t, (x + ix) * s, (y + ix.max(12.0) + 8.0) * s, 13.0 * s, c.text, 5);
    if r.ring.is_empty() {
        let t = crate::i18n::tr("The apps you open from here gather on this ring").to_string();
        for (i, l) in crate::prefs::wrap(p, &t, 12.0 * s, (w - 2.0 * ix) * s, 4).iter().enumerate() { p.text_k(pm, l, (x + ix) * s, (y + ix.max(12.0) + 32.0 + i as f32 * 17.0) * s, 12.0 * s, c.dim, 0); }
        return;
    }
    let n = r.ring.len();
    let chosen = v.results.get(v.sel).and_then(|&a| r.ring.iter().position(|q| q.0 == a)).unwrap_or(0);
    // (one round shared out; the chosen one at the front, the short way round)
    let slot = 360.0 / n as f32;
    let goal = { let g = 90.0 - chosen as f32 * slot; let now = r.turn.goal(); g + ((now - g) / 360.0).round() * 360.0 };
    if v.still && r.turn.goal() != -150.0 || crate::draw::reduced_motion() || !crate::draw::animations_on() { r.turn = Tween::at(goal); }
    else if !v.still { r.turn.go(goal, ms(900.0), ENTER); }
    if r.turn.moving() { r.moving = true; }
    let turn = r.turn.now();
    let (cx, cy) = (x + w / 2.0, y + 36.0 + (h - 36.0 - 58.0) * 0.64);
    let (rx, ry) = ((w - STAND_W) / 2.0 - 14.0, ((h - 36.0 - 58.0) * 0.3).min(110.0));
    let most = r.ring[0].1.max(1) as f32;
    // (the ring itself, dashed)
    for q in 0..60 {
        let a = (q as f32 * 6.0 + turn).to_radians();
        Painter::pill(pm, (cx + rx * a.cos() - 1.0) * s, (cy + ry * a.sin() - 1.0) * s, 2.0 * s, 2.0 * s, s, c.hair);
    }
    let mut order: Vec<(f32, f32, f32, usize)> = (0..n).map(|i| {
        let a = (turn + i as f32 * slot).to_radians();
        let out = 0.7 + 0.3 * (r.ring[i].1 as f32 / most).sqrt();
        (a.sin(), cx + rx * out * a.cos(), cy + ry * out * a.sin(), i)
    }).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let clip = (x * s, y * s, (x + w) * s, (y + h) * s);
    let mut stands = Vec::new();
    for (z, px, py, i) in order {
        let (ai, count) = r.ring[i];
        let Some(e) = v.apps.get(ai) else { continue };
        let tall = 62.0 + (h * 0.2).min(110.0) * (count as f32 / most).sqrt();
        let lit = i == chosen;
        let over = v.hover == Some(FAV_BASE + ai);
        let k = 0.8 + 0.2 * (z * 0.5 + 0.5) + 0.05 * r.motion.to(mid("riel stand", i), over as u8 as f32, 160.0, STANDARD);
        let far = 0.55 + 0.45 * (z * 0.5 + 0.5);
        let pic = kept(&mut r.pics, hash(&["stand", &key(e).to_string(), &count.to_string(), if lit { "1" } else { "0" }]), || stand_pic(p, icons, e, count, tall, lit, s));
        if let Some(pic) = pic { lay_pic(pm, &pic, px * s, (py - tall * k / 2.0) * s, k, if lit { 1.0 } else { far }, clip); }
        stands.push((px - STAND_W * k / 2.0, py - tall * k, STAND_W * k, tall * k, FAV_BASE + ai));
    }
    // (the nearest first: it lies over the others)
    hits.extend(stands.into_iter().rev());
    // which one it is, and how often: the one under the pointer, else the chosen one
    let at = r.ring.iter().position(|q| v.hover == Some(FAV_BASE + q.0)).unwrap_or(chosen);
    let (ai, count) = r.ring[at];
    let Some(e) = v.apps.get(ai) else { return };
    let by = y + h - 56.0;
    let name = p.fit(&e.name, 13.5 * s, 5, (w - 28.0) * s);
    let nw = p.width_k(&name, 13.5 * s, 5);
    p.text_k(pm, &name, cx * s - nw / 2.0, (by + 18.0) * s, 13.5 * s, c.text, 5);
    let said = if count == 1 { crate::i18n::tr("Opened once").to_string() } else { crate::i18n::trf("Opened {} times", &[&count.to_string()]) };
    let sw = p.width(&said, 12.0 * s);
    p.text_k(pm, &said, cx * s - sw / 2.0, (by + 37.0) * s, 12.0 * s, c.dim, 0);
}

// ── Settings → Menus & launcher → Launcher: the two looks to pick from ──

/// the pictures made, for what (a stamp of all they show), and the ones asked for
#[derive(Default)]
struct Shots { pics: [Option<(String, Rc<Pixmap>)>; 2], want: [Option<(String, (f32, f32, f32))>; 2], apps: Option<Vec<Entry>>, reading: bool }
thread_local! { static SHOTS: std::cell::RefCell<Shots> = std::cell::RefCell::new(Shots::default()); }
/// your apps, read on a thread for them
static READ: std::sync::Mutex<Option<Vec<Entry>>> = std::sync::Mutex::new(None);

/// the settings a card's picture is drawn with: yours, that look on, and few enough rows to make out
fn shot_settings(v: &serde_json::Value, riel: bool) -> serde_json::Value {
    let mut v = v.clone();
    if !v["search"].is_object() { v["search"] = serde_json::json!({}); }
    let se = &v["search"];
    let (rows, high) = (se["rows"].as_f64().unwrap_or(7.0), se["height"].as_f64().unwrap_or(0.0));
    let grid = !riel && se["grid"].as_bool() == Some(true);
    v["search"]["look"] = if riel { "riel" } else { "classic" }.into();
    v["search"]["rows"] = rows.min(if grid { 4.0 } else { 5.0 }).into();
    if riel { v["search"]["width"] = v["search"]["width"].as_f64().unwrap_or(640.0).min(600.0).into(); v["search"]["rows"] = rows.min(4.0).into(); }
    if high > 0.0 { v["search"]["height"] = high.min(380.0).into(); }
    v
}

/// the pictures asked for by the page, made (outside the page's own drawing: the launcher's card
/// has its glass, its bubbles and its joining to the frame to itself)
pub fn previews(p: &mut Painter) {
    SHOTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.want.iter().all(|w| w.is_none()) { return; }
        if let Some(a) = READ.lock().ok().and_then(|mut r| r.take()) { c.apps = Some(a); c.reading = false; }
        let Some(apps) = c.apps.take() else {
            if !c.reading {
                c.reading = true;
                std::thread::spawn(|| {
                    let mut a = crate::launcher::load(crate::launcher::Kind::Apps);
                    crate::launcher::rank_apps(&mut a);
                    if let Ok(mut r) = READ.lock() { *r = Some(a); }
                    crate::pages::redraw();
                });
            }
            return;
        };
        let _aside = crate::typed::aside();
        let v = crate::prefs::load();
        let mut icons = crate::icons::Icons::new(&p.colors.text_hex);
        for i in 0..2 {
            let Some((stamp, (w, h, s))) = c.want[i].take() else { continue };
            c.pics[i] = shot(p, &mut icons, &apps, &shot_settings(&v, i == 1), i == 1, w, h, s).map(|pic| (stamp, Rc::new(pic)));
        }
    });
}

/// the launcher with these settings, as big as fits `w` × `h` (logical) at `s`
#[allow(clippy::too_many_arguments)]
fn shot(p: &mut Painter, icons: &mut crate::icons::Icons, apps: &[Entry], v: &serde_json::Value, riel: bool, w: f32, h: f32, s: f32) -> Option<Pixmap> {
    let lay = Lay::of(v, apps);
    let k = (w / lay.w as f32).min(h / lay.h as f32) * s;
    let (pw, ph) = ((lay.w as f32 * k).round().max(1.0) as u32, (lay.h as f32 * k).round().max(1.0) as u32);
    let mut results: Vec<usize> = (0..apps.len()).collect();
    lay.in_cat(&mut results);
    let mut pic = Pixmap::new(pw, ph)?;
    if riel {
        let mut r = Riel::new(apps, v);
        let view = View { apps, results: &results, query: "", sel: 0, top_f: 0.0, hover: None, lay: &lay, still: true };
        paint(p, icons, pic.data_mut(), pw, ph, k, &mut r, &view);
    } else {
        let view = crate::launcher::AppsView { apps, results: &results, query: "", sel: 0, keyed: false, top: 0, top_f: 0.0, hover: None, lay: &lay, fav_y: 0.0 };
        crate::launcher::paint_apps(p, icons, pic.data_mut(), pw, ph, k, 1.0, &view);
    }
    Some(pic)
}

/// the two looks as cards: each over your wallpaper as it really is, with your apps
#[allow(clippy::too_many_arguments)]
pub fn cards(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut crate::prefs::Prefs, hits: &mut Vec<(f32, f32, f32, f32, crate::prefs::Hit)>) -> f32 {
    use crate::prefs::Hit;
    crate::pages::rests(|| SHOTS.with(|c| if let Ok(mut c) = c.try_borrow_mut() { *c = Shots::default(); }));
    let cw = ((w - 10.0) / 2.0).floor();
    let pad = crate::draw::pad_in(18.0, cw, 260.0, 10.0);
    let (bw, bh) = (cw - 2.0 * pad, ((cw - 2.0 * pad) * 0.62).clamp(150.0, 300.0).round());
    let ch = pad + bh + 10.0 + 34.0 + pad.min(16.0);
    let now = on(&st.v) as usize;
    let mut pm = pm;
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let (acc_box, on_acc) = (p.colors.m("primary_container", (60, 60, 80), 1.0), p.colors.m("on_primary_container", (230, 230, 240), 1.0));
    for (i, (id, name, desc)) in [("classic", "Classic", "Favourites, tabs and a grid, the field on top"), ("riel", "Riel", "One calm column, the field at the bottom")].into_iter().enumerate() {
        let cx = x + i as f32 * (cw + 10.0);
        let (sel, hit) = (now == i, Hit::Set("search.look", id));
        if let Some(pm) = pm.as_deref_mut().filter(|pm| (y + ch) * s >= 0.0 && y * s <= pm.height() as f32) {
            let hov = st.hover.as_ref() == Some(&hit);
            crate::prefs::boxed(pm, cx, y, cw, ch, 18.0, if sel { acc_box } else if hov { highest } else { high }, if sel { 2.0 } else { 0.0 }, accent, s);
            let (bx, by) = (cx + pad, y + pad);
            Painter::pill_plain(pm, bx * s, by * s, bw * s, bh * s, 12.0 * s, p.colors.m("surface_container_low", (20, 20, 24), 1.0));
            crate::pages::wall_thumb(pm, &st.v, bx, by, bw, bh, crate::draw::corner_now(12.0, bw, bh), s);
            // (what the picture shows: made again when any of it is another)
            let v = shot_settings(&st.v, i == 1);
            let stamp = format!("{} {:?} {:?} {:?} {:?} {bw} {bh} {s} {} {}", v["search"], p.colors.accent, p.colors.text, p.colors.card(), crate::draw::look(), if i == 1 { v["launches"].to_string() } else { String::new() }, crate::i18n::tr("Search"));
            let (inw, inh) = (bw - 20.0, bh - 20.0);
            let pic = SHOTS.with(|c| {
                let mut c = c.borrow_mut();
                let fresh = c.pics[i].as_ref().is_some_and(|q| q.0 == stamp);
                if !fresh && c.want[i].as_ref().is_none_or(|q| q.0 != stamp) { c.want[i] = Some((stamp, (inw, inh, s))); crate::pages::redraw(); }
                c.pics[i].as_ref().map(|q| q.1.clone())
            });
            if let Some(pic) = pic { crate::draw::blit_over(pm, &pic, ((bx + bw / 2.0) * s - pic.width() as f32 / 2.0).round() as i32, ((by + bh / 2.0) * s - pic.height() as f32 / 2.0).round() as i32, None); }
            let ny = by + bh + 10.0 + 8.0;
            let room = bw - if sel { 26.0 } else { 0.0 };
            let ink = if sel { on_acc } else { text };
            p.text_k(pm, name, bx * s, ny * s, 13.0 * s, ink, 5);
            let d = p.fit(crate::i18n::tr(desc), 10.5 * s, 0, room * s);
            p.text_k(pm, &d, bx * s, (ny + 17.0) * s, 10.5 * s, if sel { faded(on_acc, 0.82) } else { sub }, 0);
            if sel { crate::cc::glyph_f(p, pm, "check_circle", bx + bw - 9.0, ny + 8.0, 19.0, accent, s, true); }
        }
        hits.push((cx, y, cw, ch, hit));
    }
    ch
}

/// where a menu floats when nothing says (Settings → Where menus open): the middle, the Riel
/// launcher at the bottom
pub fn float_default(v: &serde_json::Value, page: &str) -> &'static str { if page == "search" && on(v) { "bottom" } else { "center" } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::Do;
    fn app(id: &str) -> Entry { Entry { id: id.into(), name: id.into(), sub: "An app".into(), keywords: String::new(), icon: String::new(), glyph: None, act: Do::Nothing, cats: String::new() } }
    fn set(more: serde_json::Value) -> serde_json::Value {
        let mut v = serde_json::json!({ "search": { "look": "riel", "favorites": ["c", "e.desktop"], "rows": 4, "width": 600 }, "launches": { "b": 7, "d": 20, "a_x": 2 } });
        for (k, x) in more.as_object().into_iter().flatten() { v["search"][k] = x.clone(); }
        v
    }
    struct Bench { p: Painter, icons: crate::icons::Icons, apps: Vec<Entry>, lay: Lay, r: Riel }
    impl Bench {
        fn new(v: &serde_json::Value) -> Bench {
            let apps: Vec<Entry> = ["a.x", "b", "c", "d", "e", "f", "g"].iter().map(|i| app(i)).collect();
            Bench { p: Painter::new(), icons: crate::icons::Icons::new("#ffffff"), lay: Lay::of(v, &apps), r: Riel::new(&apps, v), apps }
        }
        fn draw(&mut self, results: &[usize], still: bool) -> (Pixmap, Vec<(f32, f32, f32, f32, usize)>) {
            let mut pic = Pixmap::new(self.lay.w, self.lay.h).unwrap();
            let v = View { apps: &self.apps, results, query: "x", sel: 0, top_f: 0.0, hover: None, lay: &self.lay, still };
            let h = paint(&mut self.p, &mut self.icons, pic.data_mut(), self.lay.w, self.lay.h, 1.0, &mut self.r, &v);
            (pic, h)
        }
    }

    // (your favourites first, in your order; the rest as they were ranked)
    #[test]
    fn favourites_come_first() {
        let b = Bench::new(&set(serde_json::json!({})));
        let mut all: Vec<usize> = (0..7).collect();
        b.lay.in_cat(&mut all);
        assert_eq!(all, [2, 4, 0, 1, 3, 5, 6]);
        let mut off: Vec<usize> = (0..7).collect();
        Bench::new(&set(serde_json::json!({ "showFavorites": false }))).lay.in_cat(&mut off);
        assert_eq!(off, (0..7).collect::<Vec<_>>());
    }

    // (the card as tall as what's in it, its end with the field where it was; clear past it)
    #[test]
    fn the_card_hugs_its_rows() {
        let mut b = Bench::new(&set(serde_json::json!({})));
        let (_, hits) = b.draw(&[0, 1, 2, 3, 4, 5], true);
        assert_eq!(b.r.card.3, b.lay.h as f32);
        assert_eq!(hits.iter().filter(|h| h.4 < FAV_BASE).count(), 4);
        let field = b.r.field;
        let (pic, hits) = b.draw(&[1], true);
        assert!(b.r.card.3 < b.lay.h as f32 - 2.0 * STEP + 1.0, "{:?} {}", b.r.card, b.lay.h);
        assert_eq!((b.r.card.1 + b.r.card.3, b.r.field), (b.lay.h as f32, field));
        assert_eq!(pic.pixel(300, 10).unwrap().alpha(), 0);
        assert!(pic.pixel(300, b.lay.h - 60).unwrap().alpha() > 0);
        assert!(hits.iter().any(|h| h.4 == CLEAR));
        // (hanging from the top: it shrinks up)
        b.r.down = false;
        b.draw(&[1], true);
        assert_eq!(b.r.card.1, 0.0);
    }

    // (nothing found: said so, nothing to press but the ×)
    #[test]
    fn nothing_found() {
        let mut b = Bench::new(&set(serde_json::json!({})));
        let (_, hits) = b.draw(&[], true);
        assert_eq!(hits.iter().map(|h| h.4).collect::<Vec<_>>(), [CLEAR]);
        assert!(!b.r.moving);
    }

    // (typed: the ones that stay move, the others leave; at rest nothing asks for more frames)
    #[test]
    fn it_moves_and_then_rests() {
        let mut b = Bench::new(&set(serde_json::json!({})));
        b.draw(&[0, 1, 2, 3], true);
        b.draw(&[2, 5], false);
        if crate::draw::animations_on() { assert!(b.r.moving && b.r.gone.len() == 3, "{}", b.r.gone.len()); }
        for _ in 0..80 { std::thread::sleep(std::time::Duration::from_millis(25)); b.draw(&[2, 5], false); if !b.r.moving { break; } }
        assert!(!b.r.moving && b.r.gone.is_empty() && b.r.ways.is_empty());
    }

    // (the ring: the most opened first, turned by the arrows and round again; as many rows as five
    // beside it; none of it unless it's on)
    #[test]
    fn the_ring() {
        let v = set(serde_json::json!({ "ring": true, "rows": 2 }));
        let mut b = Bench::new(&v);
        assert_eq!(b.r.ring.iter().map(|q| q.0).collect::<Vec<_>>(), [3, 1, 0]);
        assert_eq!((b.r.beside(Some(3), true), b.r.beside(Some(3), false), b.r.beside(Some(6), true)), (Some(1), Some(0), Some(3)));
        assert_eq!((b.lay.rows, b.lay.w), (5, 600 + RING_W as u32 + GAP as u32));
        let (_, hits) = b.draw(&[0, 1, 2], true);
        assert_eq!(hits.iter().filter(|h| (FAV_BASE..FAV_BASE + 7).contains(&h.4)).count(), 3);
        assert_eq!(b.r.card.3, b.lay.h as f32);
        assert!(!Bench::new(&set(serde_json::json!({}))).r.has_ring());
        // (the classic look has none, whatever's set)
        let c = serde_json::json!({ "search": { "ring": true } });
        assert!(!ring_on(&c) && !Lay::of(&c, &[]).riel);
    }

    // (on a low screen: fewer rows, the field still on it)
    #[test]
    fn it_fits_the_screen() {
        let mut l = Lay::of(&set(serde_json::json!({ "rows": 30 })), &[]);
        l.fit(768);
        assert!(l.h + 48 <= 768 && l.rows >= 8, "{} {}", l.h, l.rows);
        assert_eq!(size(600.0, l.rows, false).1, l.h);
    }

    // (what was typed in the real one stays out of the previews, and is as it was after)
    #[test]
    fn previews_know_nothing_of_whats_typed() {
        let v = set(serde_json::json!({}));
        let mut b = Bench::new(&v);
        let clean = { let _a = crate::typed::aside(); let mut p = Painter::new(); shot(&mut p, &mut b.icons, &b.apps, &shot_settings(&v, true), true, 400.0, 300.0, 1.0).unwrap() };
        let mut pic = Pixmap::new(300, 40).unwrap();
        b.p.typed(&mut pic.as_mut(), mid("typed-launcher", 0), "stea", 0.0, 20.0, 15.0, Color::WHITE, 0);
        let after = { let _a = crate::typed::aside(); shot(&mut b.p, &mut b.icons, &b.apps, &shot_settings(&v, true), true, 400.0, 300.0, 1.0).unwrap() };
        assert!(clean.data() == after.data());
    }

    // (a picture for the settings doesn't change what's saved for the other look)
    #[test]
    fn previews_show_each_look() {
        let v = set(serde_json::json!({ "grid": true, "height": 900 }));
        assert!(on(&shot_settings(&v, true)) && !on(&shot_settings(&v, false)));
        assert_eq!(shot_settings(&v, false)["search"]["height"].as_f64(), Some(380.0));
        assert_eq!((float_default(&v, "search"), float_default(&v, "quick"), float_default(&serde_json::json!({}), "search")), ("bottom", "center", "center"));
    }
}
