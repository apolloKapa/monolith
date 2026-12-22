//! The wallpaper picker's Gallery and Classic views (#76), after the "Galería" proposal: one card
//! large in the middle with its neighbours turned or leaning beside it, a strip of all of them
//! under it, what's known of the one in the middle in a rail on the left, and over them the
//! filters (all, favourites, history, video, a colour, a name). A part of wallpick.rs.
//!
//! The cards are drawn here, not by tiny-skia: a card turned, leaning, dimmed and half faded in
//! is one pass over its pixels, its rounded edge and ring worked out only where they are.

use super::*;
use crate::draw::{self, Motion, Tween, mid};
use std::rc::Rc;
use std::time::Instant;

/// OutQuint as the proposal has it (tabs' line, the search opening, the strip following)
const QUINT: [f32; 4] = [0.23, 1.0, 0.32, 1.0];
/// hover and press ("effects")
const EFFECT: [f32; 4] = [0.34, 0.8, 0.34, 1.0];
/// something small popping (a star, the tick)
const POP: [f32; 4] = [0.2, 1.5, 0.3, 1.0];
/// one taken away
const IN_QUAD: [f32; 4] = [0.55, 0.085, 0.68, 0.53];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View { Gallery, Classic, Grid }
impl View {
    /// as kept in the settings (wallpaper.view); what was "flow" (the coverflow) is the gallery
    pub fn of(v: Option<&str>) -> View { match v { Some("grid") => View::Grid, Some("classic") => View::Classic, _ => View::Gallery } }
    pub fn name(self) -> &'static str { match self { View::Gallery => "gallery", View::Classic => "classic", View::Grid => "grid" } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Filter { All, Favs, History, Video }
const FILTERS: [(Filter, &str, &str); 4] = [(Filter::All, "All", "apps"), (Filter::Favs, "Favourites", "star"), (Filter::History, "History", "history"), (Filter::Video, "Video", "movie")];

/// the pointer holding the cards or the strip: where it was pressed, how far it's gone
pub struct Grab { film: bool, x0: f32, x: f32, from: f32, sum: f32, v: f32, at: Instant, moved: bool, hit: Option<Hit>, pitch: f32 }

/// one card growing over the whole picker as it's put on
struct Flip { idx: usize, from: Geo, cx: f32, cy: f32, at: Instant }

/// the rail's words: whose they are now, and whose they're turning into
#[derive(Default)]
struct Rail { of: Option<PathBuf>, to: Option<PathBuf>, at: Option<Instant>, quick: bool }

pub struct Gal {
    pub view: View,
    pub filter: Filter,
    pub hue: Option<usize>,
    /// the search open with what's in it; `typing`: the keys go to it
    pub search: Option<String>,
    pub typing: bool,
    /// the one in the middle shown on the desktop too (wallpaper.browsePreview)
    pub desk: bool,
    /// what's shown now (places in the whole list), and what it was worked out from
    pub shown: Rc<Vec<usize>>,
    made_of: Option<(usize, Filter, Option<usize>, Option<String>, u64, usize)>,
    stamp: u64,
    favs: std::collections::HashSet<usize>,
    /// History's order, as it was when it was picked (a wallpaper put on doesn't jump away)
    past: Vec<String>,
    /// where the row of cards is, in cards
    pub at: Tween,
    skew: Tween,
    pub grab: Option<Grab>,
    film: Tween,
    films: std::collections::HashMap<usize, (u64, Pixmap)>,
    /// the header's and the filters' moving parts, and the rail's
    mc: Motion,
    mr: Motion,
    ms: Motion,
    pub press: Option<Hit>,
    /// the cards coming in, from which one outwards
    reveal: (Instant, f32),
    came: std::collections::HashMap<usize, Instant>,
    /// one taken out of the list (a star taken off in Favourites): folding away where it was
    leave: Option<(usize, f32, Instant)>,
    pop: Option<(usize, bool, Instant)>,
    rail: Rail,
    flip: Option<Flip>,
    toast: Option<(String, Instant)>,
    /// the folder being read again (the ring pressed)
    refresh: Option<Instant>,
    sprites: std::collections::HashMap<String, Pixmap>,
    /// where each card is on the picker now, for what grows out of it
    places: std::collections::HashMap<usize, (Geo, f32, f32)>,
    /// something still moves; draw again after so many ms (a ring turning, a note going)
    pub moving: bool,
    pub again: Option<u64>,
    /// the grid's columns as last drawn (the arrows go by them)
    pub cols: usize,
    /// the colours the grid's cards were made in (another theme: made again)
    pub tint: Option<[tiny_skia::ColorU8; 2]>,
    /// a live card's preview: since when it plays (it fades in); the one asked to play
    veil: Option<(usize, Instant)>,
    pub play_asked: Option<usize>,
    /// what's asked for on the desktop while browsing: the screen, the wallpaper
    pub desk_asked: Option<(String, PathBuf)>,
    /// when it's drawn again by itself next
    look_at: Option<Instant>,
}

impl Gal {
    pub fn new(view: View, desk: bool) -> Gal {
        Gal { view, filter: Filter::All, hue: None, search: None, typing: false, desk, shown: Rc::new(Vec::new()), made_of: None, stamp: 0, favs: Default::default(), past: Vec::new(),
            at: Tween::at(0.0), skew: Tween::at(0.0), grab: None, film: Tween::at(0.0), films: Default::default(), mc: Motion::default(), mr: Motion::default(), ms: Motion::default(), press: None,
            reveal: (Instant::now(), 0.0), came: Default::default(), leave: None, pop: None, rail: Rail::default(), flip: None, toast: None, refresh: None, sprites: Default::default(), places: Default::default(),
            moving: false, again: None, cols: 5, tint: None, veil: None, play_asked: None, desk_asked: None, look_at: None }
    }
    /// the cards still coming in (the picker's opening is drawn frame by frame then)
    pub fn revealing(&self) -> bool { self.view != View::Grid && self.reveal.0.elapsed().as_secs_f32() < draw::ms(500.0) }
    /// a ring turns while what's asked for is still being read
    pub fn turning(&self) -> bool { self.refresh.is_some() || (self.hue.is_some() && crate::wallinfo::progress().is_some()) }
    /// the list is another one: what's kept by a place in it is let go
    pub(super) fn relisted(&mut self) { self.films.clear(); self.came.clear(); self.places.clear(); self.shown = Rc::new(Vec::new()); (self.leave, self.pop, self.flip) = (None, None, None); self.touch(); }
    /// so many ms till it's to be drawn again by itself; None: nothing to wait for, or already waited for
    pub fn next_look(&mut self) -> Option<u64> {
        let ms = self.again?;
        let at = Instant::now() + std::time::Duration::from_millis(ms);
        if self.look_at.is_some_and(|t| t > Instant::now() && t <= at) { return None; }
        self.look_at = Some(at);
        Some(ms)
    }
    pub fn looked(&mut self) { self.look_at = None; }
    /// the favourites or the list changed: what's shown is worked out again
    pub fn touch(&mut self) { self.stamp += 1; }
}

fn since(t: Instant) -> f32 { t.elapsed().as_secs_f32() }
/// how far `t` is through `len` ms after `delay` ms, on `c` (1 with animations off)
fn part(t: Instant, delay: f32, len: f32, c: [f32; 4]) -> f32 {
    let l = draw::ms(len);
    if l <= 0.0 { return 1.0; }
    draw::curve(c, ((since(t) - draw::ms(delay)) / l).clamp(0.0, 1.0))
}
fn over(t: Instant, delay: f32, len: f32) -> bool { since(t) >= draw::ms(delay + len) }
fn mix(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }

// ── what's shown ──

/// the places in `list` a tab, a filter, a colour and a search leave, in order
#[allow(clippy::too_many_arguments)]
fn pick(list: &[PathBuf], tab: usize, filter: Filter, favs: &std::collections::HashSet<usize>, past: &[String], hue: Option<&std::collections::HashSet<usize>>, search: &str) -> Vec<usize> {
    let q = search.trim().to_lowercase();
    let mut v: Vec<usize> = (0..list.len()).filter(|&k| match tab { 1 => moving(&list[k]), 2 => favs.contains(&k), _ => !moving(&list[k]) })
        .filter(|&k| match filter { Filter::All | Filter::History => true, Filter::Favs => favs.contains(&k), Filter::Video => moving(&list[k]) })
        .filter(|k| hue.is_none_or(|h| h.contains(k)))
        .filter(|&k| q.is_empty() || name_of(&list[k], false).to_lowercase().contains(&q)).collect();
    if filter == Filter::History {
        let at: std::collections::HashMap<&str, usize> = past.iter().enumerate().map(|(i, p)| (p.as_str(), i)).collect();
        v.retain(|&k| at.contains_key(list[k].to_string_lossy().as_ref()));
        v.sort_by_key(|&k| at.get(list[k].to_string_lossy().as_ref()).copied().unwrap_or(usize::MAX));
    }
    v
}

impl State {
    /// what's shown worked out again if anything it depends on changed; the one you're on stays
    /// the one you're on wherever it is now
    pub fn sync(&mut self) -> Rc<Vec<usize>> {
        let known = if self.gal.hue.is_some() { crate::wallinfo::count() } else { 0 };
        let key = (self.tab, self.gal.filter, self.gal.hue, self.gal.search.clone(), self.gal.stamp, known);
        if self.gal.made_of.as_ref() == Some(&key) { return self.gal.shown.clone(); }
        let same_view = self.gal.made_of.as_ref().is_some_and(|k| (k.0, k.1, k.2, &k.3) == (key.0, key.1, key.2, &key.3));
        let first = self.gal.made_of.is_none();
        if first || self.gal.made_of.as_ref().is_some_and(|k| k.4 != key.4) {
            let set: std::collections::HashSet<&str> = self.favs.iter().map(|x| x.as_str()).collect();
            self.gal.favs = self.list.iter().enumerate().filter(|(_, p)| set.contains(p.to_string_lossy().as_ref())).map(|(i, _)| i).collect();
        }
        let hue = self.gal.hue.map(|h| crate::wallinfo::with_hue(&self.list, h));
        let v = pick(&self.list, self.tab, self.gal.filter, &self.gal.favs, &self.gal.past, hue.as_ref(), self.gal.search.as_deref().unwrap_or(""));
        let (tab, was) = (self.tab, self.gal.shown.clone());
        let old = self.sel[tab];
        // (the one that was in the middle; coming to another tab, the one it was left on)
        let on = if same_view || self.gal.made_of.as_ref().is_some_and(|k| k.0 == tab) { was.get(old).copied().or(self.left[tab]) } else { self.left[tab] };
        let on = on.or_else(|| self.now_on.as_deref().and_then(|c| self.list.iter().position(|p| p.to_string_lossy() == c)));
        let new = on.and_then(|k| v.iter().position(|&x| x == k)).unwrap_or_else(|| if same_view { old.min(v.len().saturating_sub(1)) } else { 0 });
        self.sel[tab] = new;
        if same_view {
            // (one gone from the middle: the ones after it close in; else the row stays put under you)
            match self.gal.leave { Some((_, _, t)) if since(t) < 0.05 => { if new as f32 != self.gal.at.goal() { self.gal.at.go(new as f32, draw::ms(220.0), draw::OUT_CUBIC); } }
                _ => { let d = new as f32 - old as f32; if d != 0.0 { self.gal.at = Tween::at(self.gal.at.now() + d); self.gal.at.go(new as f32, draw::ms(320.0), draw::OUT_CUBIC); } } }
        } else {
            self.gal.at = Tween::at(new as f32);
            self.gal.film = Tween::at(f32::NAN);
            self.gal.leave = None;
            if !first { self.gal.reveal = (Instant::now(), new as f32); self.scroll[tab] = 0.0; self.scroll_to[tab] = 0.0; if self.gal.view == View::Grid { self.keyed |= new > 0; } }
        }
        self.gal.shown = Rc::new(v);
        self.gal.made_of = Some(key);
        self.gal.shown.clone()
    }
    /// the wallpaper you're on (the middle one; in the grid, the one picked)
    pub fn focus(&self) -> Option<usize> { self.gal.shown.get(self.sel[self.tab]).copied() }
    pub fn staged(&self) -> bool { !self.online && self.gal.view != View::Grid }
    /// so many cards on (or back), as far as there are; `glide`: over that long, evenly (an arrow held)
    pub fn step(&mut self, d: i64, glide: Option<f32>) {
        let n = self.sync().len();
        if n == 0 { return; }
        let to = (self.sel[self.tab] as i64 + d).clamp(0, n as i64 - 1) as usize;
        self.sel[self.tab] = to;
        let len = if self.gal.view == View::Classic { 400.0 } else { 320.0 };
        match glide { Some(secs) => self.gal.at.go(to as f32, secs, [0.0, 0.0, 1.0, 1.0]), None => {
            // (far away: a little longer, not a blur)
            let far = (to as f32 - self.gal.at.now()).abs().sqrt().clamp(1.0, 1.8);
            self.gal.at.go(to as f32, draw::ms(len * far), draw::OUT_CUBIC);
        } }
    }
    pub fn step_to(&mut self, i: usize) { let d = i as i64 - self.sel[self.tab] as i64; self.step(d, None); }

    pub fn is_fav(&self, i: usize) -> bool { self.gal.favs.contains(&i) }
    /// a star put on or taken off: it pops, and one gone from what's shown folds away
    pub fn starred(&mut self, i: usize, on: bool) {
        self.gal.pop = Some((i, false, Instant::now()));
        let at = self.gal.shown.iter().position(|&k| k == i);
        if !on && (self.tab == 2 || self.gal.filter == Filter::Favs) { if let Some(at) = at { self.gal.leave = Some((i, at as f32, Instant::now())); } }
        self.gal.touch();
        self.sync();
    }
    /// one put on: its card grows over the picker, and a note says where it went
    pub fn applied(&mut self, i: usize, note: String) {
        if draw::anim_speed() > 0.0 && !draw::reduced_motion() {
            if let Some((g, cx, cy)) = self.gal.places.get(&i).copied() { self.gal.flip = Some(Flip { idx: i, from: g, cx, cy, at: Instant::now() }); }
        }
        self.gal.pop = Some((i, true, Instant::now()));
        self.gal.toast = Some((note, Instant::now()));
    }
    /// a filter picked (picked again: back to all)
    pub fn filter(&mut self, f: Filter) {
        let f = if self.gal.filter == f { Filter::All } else { f };
        if f == Filter::History { self.gal.past = crate::wallinfo::history(); }
        self.gal.filter = f;
        self.sync();
    }
    /// another view, on the same wallpaper
    pub fn show_as(&mut self, v: View) {
        if v == self.gal.view { return; }
        self.gal.view = v;
        let at = self.sel[self.tab] as f32;
        self.gal.at = Tween::at(at);
        self.gal.film = Tween::at(f32::NAN);
        self.gal.reveal = (Instant::now(), at);
        self.keyed = v == View::Grid;
        // (the grid comes in where it stands, not from a side)
        self.tab_from = self.tab;
        self.tab_k = Tween::at(0.0);
        self.tab_k.go(1.0, draw::ms(250.0), draw::OUT_CUBIC);
    }
    /// the live wallpaper that plays in its card: the one pointed at, or the middle one once the
    /// cards are still (not with motion reduced: only when it's pointed at then)
    pub fn play_target(&self) -> Option<usize> {
        if self.online { return None; }
        let live = |i: usize| self.list.get(i).is_some_and(|p| moving(p)).then_some(i);
        if let Some(Hit::Card(i) | Hit::Star(i)) = self.hover { if let Some(i) = live(i) { return Some(i); } }
        if !self.staged() || self.gal.grab.is_some() || self.gal.at.moving() || draw::reduced_motion() || !draw::animations_on() { return None; }
        live(self.focus()?)
    }
    /// the wallpaper to try on the desktop: the one you're on, while that's on and it isn't what's set
    pub fn desk_target(&self) -> Option<PathBuf> {
        if !self.gal.desk || self.online || self.gal.grab.is_some() { return None; }
        let p = self.list.get(self.focus()?)?;
        (self.now_on.as_deref() != Some(p.to_string_lossy().as_ref())).then(|| p.clone())
    }
    pub fn refresh(&mut self) { self.gal.refresh = Some(Instant::now()); }

    // ── the pointer on the cards and the strip ──

    /// pressed on the cards or the strip: held from here. False: it wasn't on them
    pub fn grab(&mut self, hit: Hit, x: f32, film: bool) -> bool {
        if !self.staged() { return false; }
        let from = self.gal.at.now();
        self.gal.at = Tween::at(from);
        let pitch = self.pitch.max(1.0);
        self.gal.grab = Some(Grab { film, x0: x, x, from, sum: 0.0, v: 0.0, at: Instant::now(), moved: false, hit: Some(hit), pitch });
        true
    }
    /// the pointer moved while it holds them
    pub fn drag(&mut self, x: f32) -> bool {
        let n = self.gal.shown.len();
        let Some(g) = &mut self.gal.grab else { return false };
        let dx = x - g.x;
        g.x = x;
        if !g.moved && (x - g.x0).abs() <= 5.0 { return false; }
        g.moved = true;
        if g.film {
            // (the strip: a card for each 26 px)
            g.sum += dx;
            let k = (g.sum / 26.0).trunc();
            if k != 0.0 { g.sum -= k * 26.0; self.step(-(k as i64), None); }
            return true;
        }
        let dt = (since(g.at) * 1000.0).max(1.0);
        g.at = Instant::now();
        let end = n.saturating_sub(1) as f32;
        g.v = 0.72 * g.v + 0.28 * (-dx / g.pitch / dt);
        let p = rubber(g.from - (x - g.x0) / g.pitch, end);
        let v = g.v;
        self.gal.at = Tween::at(p);
        self.sel[self.tab] = p.round().clamp(0.0, end) as usize;
        self.gal.skew = Tween::at(if draw::reduced_motion() || draw::anim_speed() <= 0.0 { 0.0 } else { (v * 2600.0 / 15.0).clamp(-1.0, 1.0) });
        true
    }
    /// let go: thrown on to where it was heading, or (not moved) the click it was
    pub fn drop_grab(&mut self) -> Option<Hit> {
        let g = self.gal.grab.take()?;
        if !g.moved { let at = self.gal.at.now(); let to = self.sel[self.tab] as f32; self.gal.at = Tween::at(at); self.gal.at.go(to, draw::ms(320.0), draw::OUT_CUBIC); return g.hit; }
        if g.film { return None; }
        let n = self.gal.shown.len();
        // (held still a moment before it was let go: not thrown)
        let v = if since(g.at) > 0.08 || draw::reduced_motion() || draw::anim_speed() <= 0.0 { 0.0 } else { g.v };
        let to = landing(self.gal.at.now(), v, n);
        self.sel[self.tab] = to;
        let len = if self.gal.view == View::Classic { 400.0 } else { 320.0 };
        let far = (to as f32 - self.gal.at.now()).abs().sqrt().clamp(1.0, 1.8);
        self.gal.at.go(to as f32, draw::ms(len * far), draw::OUT_CUBIC);
        self.gal.skew.go(0.0, draw::ms(180.0), draw::OUT_CUBIC);
        None
    }
}

/// a row pulled past its first or last card gives way less and less far
fn rubber(p: f32, end: f32) -> f32 { if p < 0.0 { p * 0.34 } else if p > end { end + (p - end) * 0.34 } else { p } }
/// the card a row let go at `at`, moving at `v` cards a ms, stops on
fn landing(at: f32, v: f32, n: usize) -> usize { (at + v * 200.0).round().clamp(0.0, n.saturating_sub(1) as f32) as usize }

// ── where the cards are ──

/// a card: how big, turned (radians), leaning (its tangent), stretched, how bright, how solid, its corner
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geo { w: f32, h: f32, rot: f32, lean: f32, sy: f32, dim: f32, op: f32, r: f32 }

fn smooth(k: f32) -> f32 { let k = k.clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) }

/// the large card's height on a stage `w` x `h`
fn card_h(w: f32, h: f32) -> f32 { (h * 0.62).clamp(120.0, 420.0).max((h * 0.62).min(200.0)).min(w * 0.62 * 9.0 / 16.0) }

/// the gallery's card `t` cards from the middle: how far across from it, and how it looks
fn gallery(t: f32, ch: f32) -> (f32, Geo) {
    let a = t.abs();
    let (cw, sw, sh) = (ch * 16.0 / 9.0, ch * 0.74, ch * 0.84);
    let (half, pitch) = (cw / 2.0 + sw * 0.28, sw * 0.96);
    let x = if a <= 1.0 { a * half } else { half + (a - 1.0) * pitch * 0.96 };
    let e = smooth(a);
    (x * t.signum(), Geo { w: mix(cw, sw, e), h: mix(ch, sh, e), rot: t.clamp(-1.0, 1.0) * 15f32.to_radians(), lean: 0.0, sy: 1.0, dim: 1.0 - a.min(1.0) * 0.45, op: (1.35 - a * 0.5).clamp(0.0, 1.0), r: 14.0 })
}
/// the classic wheel's: all leaning, getting smaller as they go
fn classic(t: f32, ch: f32) -> (f32, Geo) {
    let a = t.abs();
    let item = ch * 0.84 * 0.74;
    let (cw, sw) = (item * 1.5, item * 0.48);
    let (half, pitch) = (cw / 2.0 + sw * 0.42, sw * 0.92);
    let x = if a <= 1.0 { a * half } else { half + (a - 1.0) * pitch };
    let e = smooth(a);
    let past = (a - 1.0).max(0.0);
    let (w, h) = (mix(cw, sw, e) * 0.88f32.powf(past).max(0.58), ch * if a <= 1.0 { mix(1.0, 0.96, e) } else { 0.96 * 0.90f32.powf(past).max(0.62) });
    (x * t.signum(), Geo { w, h, rot: 0.0, lean: -(19.29f32.to_radians().tan()), sy: 1.0, dim: 1.0 - a.min(1.0) * 0.45, op: (1.35 - a * 0.5).clamp(0.0, 1.0), r: (16.0 - 3.0 * a).max(6.0) })
}

// ── the cards' pixels ──

/// from a card's own measure (its middle 0, 0) to the canvas
#[derive(Clone, Copy, Debug)]
pub(super) struct Aff { x: f32, y: f32, a: f32, b: f32, c: f32, d: f32 }
impl Aff {
    /// turned, then leaning, then stretched (as CSS's rotate skewX scale)
    fn of(x: f32, y: f32, g: &Geo, k: f32) -> Aff {
        let (sn, cs) = g.rot.sin_cos();
        Aff { x, y, a: cs * k, b: sn * k, c: (cs * g.lean - sn) * k * g.sy, d: (sn * g.lean + cs) * k * g.sy }
    }
    fn at(&self, u: f32, v: f32) -> (f32, f32) { (self.x + self.a * u + self.c * v, self.y + self.b * u + self.d * v) }
    /// back: u = i0 x + i1 y, v = i2 x + i3 y (from its middle)
    fn back(&self) -> [f32; 4] { let q = self.a * self.d - self.b * self.c; let q = if q.abs() < 1e-6 { 1e-6 } else { q }; [self.d / q, -self.c / q, -self.b / q, self.a / q] }
    fn bounds(&self, hw: f32, hh: f32) -> (f32, f32, f32, f32) {
        let (ex, ey) = (self.a.abs() * hw + self.c.abs() * hh, self.b.abs() * hw + self.d.abs() * hh);
        (self.x - ex, self.y - ey, self.x + ex, self.y + ey)
    }
}

/// where along a row `c0 + d x` is within ±`lim`
fn within(c0: f32, d: f32, lim: f32) -> (f32, f32) {
    if d.abs() < 1e-6 { return if c0.abs() <= lim { (f32::MIN, f32::MAX) } else { (0.0, 0.0) }; }
    let (p, q) = ((-lim - c0) / d, (lim - c0) / d);
    (p.min(q), p.max(q))
}

/// how a card is laid: its picture (cut to fill), the colour under it and how much of the picture
/// has come, how bright, how solid, its corner (cut straight when `cut`), its ring (thick, its colour)
pub(super) struct Look<'a> { pic: Option<&'a Pixmap>, under: Color, come: f32, dim: f32, op: f32, r: f32, cut: bool, ring: Option<(f32, Color)> }

const LO: u32 = 0x00ff_00ff;
#[inline(always)]
fn lerp2(a: u32, b: u32, k: u32) -> u32 {
    let j = 256 - k;
    (((a & LO) * j + (b & LO) * k) >> 8 & LO) | (((a >> 8 & LO) * j + (b >> 8 & LO) * k) & !LO)
}
/// a colour's channels by `k` 256ths, its alpha kept
#[inline(always)]
fn scale3(a: u32, k: u32) -> u32 { (((a & LO) * k) >> 8 & LO) | (((a >> 8 & 0xff) * k) & 0xff00) | (a & 0xff00_0000) }

fn word(c: Color) -> u32 { let c = c.to_color_u8(); u32::from_le_bytes([c.red(), c.green(), c.blue(), 255]) }

/// a run of a card's pixels, each the middling of the four of its picture it falls between. The
/// caller has made sure that every one of them, and the ones right and below it, are in `src`
fn run<const DIM: bool, const OVER: bool>(out: &mut [u8], src: &[u8], pw: usize, (mut sx, mut sy): (i32, i32), (su, sv): (i32, i32), dim: u32, op: u32) {
    let last = (out.len() / 4).saturating_sub(1) as i64;
    let (ex, ey) = (sx as i64 + su as i64 * last, sy as i64 + sv as i64 * last);
    assert!(sx >= 0 && sy >= 0 && ex >= 0 && ey >= 0 && ((sx as i64).max(ex) >> 16) as usize + 1 < pw && (((sy as i64).max(ey) >> 16) as usize + 2) * pw * 4 <= src.len());
    // SAFETY: both ends of the run (a straight line) were just checked, so all between them are in too
    let g = |i: usize| unsafe { (src.as_ptr().add(i) as *const u32).read_unaligned() };
    let below = pw * 4;
    for p in out.chunks_exact_mut(4) {
        let i = ((sy >> 16) as usize * pw + (sx >> 16) as usize) * 4;
        let (kx, ky) = ((sx >> 8 & 255) as u32, (sy >> 8 & 255) as u32);
        let mut c = lerp2(lerp2(g(i), g(i + 4), kx), lerp2(g(i + below), g(i + below + 4), kx), ky);
        if DIM { c = scale3(c, dim); }
        if OVER { c = lerp2(u32::from_le_bytes([p[0], p[1], p[2], p[3]]), c, op); }
        p.copy_from_slice(&c.to_le_bytes());
        sx = sx.wrapping_add(su); sy = sy.wrapping_add(sv);
    }
}

/// a card laid onto the canvas, inside `clip` (x0, y0, x1, y1)
pub(super) fn lay_card(pm: &mut PixmapMut, clip: [i32; 4], m: &Aff, w: f32, h: f32, k: &Look) {
    if k.op <= 0.003 || w < 1.0 || h < 1.0 { return; }
    let (hw, hh) = (w / 2.0, h / 2.0);
    let (bx0, by0, bx1, by1) = m.bounds(hw + 1.0, hh + 1.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((bx0.floor() as i32).max(clip[0]).max(0), (bx1.ceil() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((by0.floor() as i32).max(clip[1]).max(0), (by1.ceil() as i32).min(clip[3]).min(ch));
    if x1 <= x0 || y1 <= y0 { return; }
    let inv = m.back();
    let r = k.r.min(hw).min(hh).max(0.0);
    let (rw, rc) = k.ring.map_or((0.0, [0.0f32; 4]), |(t, c)| (t, [c.red() * 255.0, c.green() * 255.0, c.blue() * 255.0, c.alpha()]));
    let under = word(k.under);
    let come = if k.pic.is_some() { (k.come.clamp(0.0, 1.0) * 256.0) as u32 } else { 0 };
    let dim = (k.dim.clamp(0.0, 1.0) * 256.0).round() as u32;
    let op = (k.op.clamp(0.0, 1.0) * 256.0).round() as u32;
    // (the picture cut to fill the card: its pixels a card's pixel is)
    let (src, pw, ph) = k.pic.map_or((&[][..], 1i32, 1i32), |p| (p.data(), p.width() as i32, p.height() as i32));
    let q = 1.0 / (w / pw as f32).max(h / ph as f32);
    let q = if (q - 1.0).abs() < 0.0015 { 1.0 } else { q };
    let fx = |f: f32| (f * 65536.0) as i32;
    let (su, sv) = (fx(inv[0] * q), fx(inv[2] * q));
    let (mx, my) = (((pw - 1) << 16) - 1, ((ph - 1) << 16) - 1);
    let sdf = |u: f32, v: f32| -> f32 {
        let (qx, qy) = (u.abs() - hw, v.abs() - hh);
        if k.cut { return qx.max(qy).max((qx + qy + r) * std::f32::consts::FRAC_1_SQRT_2); }
        let (ax, ay) = (qx + r, qy + r);
        (ax.max(0.0).hypot(ay.max(0.0))) + ax.max(ay).min(0.0) - r
    };
    let texel = |sx: i32, sy: i32| -> u32 {
        let (sx, sy) = (sx.clamp(0, mx.max(0)), sy.clamp(0, my.max(0)));
        let i = ((sy >> 16) * pw + (sx >> 16)) as usize * 4;
        let j = i + if ph > 1 { pw as usize * 4 } else { 0 };
        let e = if pw > 1 { 4 } else { 0 };
        let g = |i: usize| u32::from_le_bytes([src[i], src[i + 1], src[i + 2], src[i + 3]]);
        let (kx, ky) = ((sx >> 8 & 255) as u32, (sy >> 8 & 255) as u32);
        if kx == 0 && ky == 0 { return g(i); }
        lerp2(lerp2(g(i), g(i + e), kx), lerp2(g(j), g(j + e), kx), ky)
    };
    let body = |sx: i32, sy: i32| -> u32 {
        let c = if come == 0 { under } else if come >= 256 { texel(sx, sy) } else { lerp2(under, texel(sx, sy), come) };
        if dim >= 256 { c } else { scale3(c, dim) }
    };
    let stride = cw as usize * 4;
    let data = &mut pm.data_mut()[y0 as usize * stride..y1 as usize * stride];
    draw::rows(data, stride, |j, row| {
        let py = y0 as f32 + j as f32 + 0.5 - m.y;
        let (u0, v0) = ((0.5 - m.x) * inv[0] + py * inv[1], (0.5 - m.x) * inv[2] + py * inv[3]);
        let (a, b) = (within(u0, inv[0], hw + 0.5), within(v0, inv[2], hh + 0.5));
        let (l, e) = ((a.0.max(b.0).ceil().max(x0 as f32)) as i32, (a.1.min(b.1).floor().min(x1 as f32 - 1.0)) as i32 + 1);
        if e <= l { return; }
        let from = |x: i32| -> (f32, f32) { (u0 + inv[0] * x as f32, v0 + inv[2] * x as f32) };
        let tex = |u: f32, v: f32| -> (i32, i32) { (fx(u * q + pw as f32 / 2.0 - 0.5), fx(v * q + ph as f32 / 2.0 - 0.5)) };
        // an edge's pixel: how much of it is the card, and how much of that its ring
        let edge = |x: i32, row: &mut [u8]| -> bool {
            let (u, v) = from(x);
            let d = sdf(u, v);
            if d < -(rw + 1.0) { return false; }
            let cov = (0.5 - d).clamp(0.0, 1.0) * k.op.clamp(0.0, 1.0);
            if cov > 0.0 {
                let (sx, sy) = tex(u, v);
                let c = body(sx, sy).to_le_bytes();
                let g = if rw > 0.0 { (d + rw + 0.5).clamp(0.0, 1.0) * rc[3] } else { 0.0 };
                let p = &mut row[x as usize * 4..x as usize * 4 + 4];
                for i in 0..3 { let s = c[i] as f32 * (1.0 - g) + rc[i] * g; p[i] = (s * cov + p[i] as f32 * (1.0 - cov)).round() as u8; }
                p[3] = (255.0 * cov + p[3] as f32 * (1.0 - cov)).round() as u8;
            }
            true
        };
        let mut i = l;
        while i < e && edge(i, row) { i += 1; }
        let mut z = e;
        while z > i && edge(z - 1, row) { z -= 1; }
        if z <= i { return; }
        // the solid middle
        let (u, v) = from(i);
        let (mut sx, mut sy) = tex(u, v);
        let out = &mut row[i as usize * 4..z as usize * 4];
        // (a run whose both ends are inside the picture is inside it all along: read without a
        // check for each pixel, which was half of a frame on a 4K screen)
        let last = z - i - 1;
        let (ex, ey) = (sx as i64 + su as i64 * last as i64, sy as i64 + sv as i64 * last as i64);
        let inside = |a: i64, b: i64, m: i32| a.min(b) >= 0 && a.max(b) < m as i64;
        let straight = su == 65536 && sv == 0 && sx & 0xffff == 0 && sy & 0xffff == 0;
        if come >= 256 && pw > 1 && ph > 1 && !straight && inside(sx as i64, ex, mx) && inside(sy as i64, ey, my) {
            match (dim >= 256, op >= 256) {
                (true, true) => run::<false, false>(out, src, pw as usize, (sx, sy), (su, sv), 256, 256),
                (true, false) => run::<false, true>(out, src, pw as usize, (sx, sy), (su, sv), 256, op),
                (false, true) => run::<true, false>(out, src, pw as usize, (sx, sy), (su, sv), dim, 256),
                (false, false) => run::<true, true>(out, src, pw as usize, (sx, sy), (su, sv), dim, op),
            }
            return;
        }
        if op >= 256 {
            // (straight and at its own size: copied as it is)
            if come >= 256 && dim >= 256 && su == 65536 && sv == 0 && sx & 0xffff == 0 && sy & 0xffff == 0 && sx >= 0 && (sx >> 16) + (z - i) <= pw && sy >= 0 && sy >> 16 < ph {
                let s = ((sy >> 16) * pw + (sx >> 16)) as usize * 4;
                out.copy_from_slice(&src[s..s + (z - i) as usize * 4]);
                return;
            }
            for p in out.chunks_exact_mut(4) { p.copy_from_slice(&body(sx, sy).to_le_bytes()); sx = sx.wrapping_add(su); sy = sy.wrapping_add(sv); }
        } else {
            for p in out.chunks_exact_mut(4) {
                let was = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                p.copy_from_slice(&lerp2(was, body(sx, sy), op).to_le_bytes());
                sx = sx.wrapping_add(su); sy = sy.wrapping_add(sv);
            }
        }
    });
}

/// a small picture with see-through parts (a badge) laid with a card, its middle at `u`, `v` of it, `z` times its size
#[allow(clippy::too_many_arguments)]
fn lay_badge(pm: &mut PixmapMut, clip: [i32; 4], m: &Aff, u: f32, v: f32, z: f32, pic: &Pixmap, op: f32, dim: f32) {
    if op <= 0.003 || z <= 0.02 { return; }
    let (cx, cy) = m.at(u, v);
    let m = Aff { x: cx, y: cy, a: m.a * z, b: m.b * z, c: m.c * z, d: m.d * z };
    let (pw, ph) = (pic.width() as i32, pic.height() as i32);
    let (bx0, by0, bx1, by1) = m.bounds(pw as f32 / 2.0, ph as f32 / 2.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((bx0.floor() as i32).max(clip[0]).max(0), (bx1.ceil() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((by0.floor() as i32).max(clip[1]).max(0), (by1.ceil() as i32).min(clip[3]).min(ch));
    let inv = m.back();
    let src = pic.data();
    let g = |x: i32, y: i32, c: usize| -> f32 { if x < 0 || y < 0 || x >= pw || y >= ph { 0.0 } else { src[((y * pw + x) as usize) * 4 + c] as f32 } };
    let data = pm.data_mut();
    for y in y0..y1 { for x in x0..x1 {
        let (dx, dy) = (x as f32 + 0.5 - m.x, y as f32 + 0.5 - m.y);
        let (sx, sy) = (dx * inv[0] + dy * inv[1] + pw as f32 / 2.0 - 0.5, dx * inv[2] + dy * inv[3] + ph as f32 / 2.0 - 0.5);
        if sx <= -1.0 || sy <= -1.0 || sx >= pw as f32 || sy >= ph as f32 { continue; }
        let (ix, iy) = (sx.floor(), sy.floor());
        let (kx, ky) = (sx - ix, sy - iy);
        let (ix, iy) = (ix as i32, iy as i32);
        let s: [f32; 4] = std::array::from_fn(|c| mix(mix(g(ix, iy, c), g(ix + 1, iy, c), kx), mix(g(ix, iy + 1, c), g(ix + 1, iy + 1, c), kx), ky) * op);
        if s[3] < 0.5 { continue; }
        let p = &mut data[((y * cw + x) as usize) * 4..((y * cw + x) as usize) * 4 + 4];
        let left = 1.0 - s[3] / 255.0;
        for c in 0..3 { p[c] = (s[c] * dim + p[c] as f32 * left).round().min(255.0) as u8; }
        p[3] = (s[3] + p[3] as f32 * left).round().min(255.0) as u8;
    } }
}

/// the soft shadow under a card, `down` px lower: how dark at each distance from the card's
/// middle is worked out once along each side, not for each pixel. Nothing under the card itself
/// when it covers it (`whole`: its corner; what's skipped stays inside that)
#[allow(clippy::too_many_arguments)]
fn lay_shadow(pm: &mut PixmapMut, clip: [i32; 4], m: &Aff, w: f32, h: f32, soft: f32, down: f32, dark: f32, whole: Option<f32>) {
    if dark <= 0.004 { return; }
    let (hw, hh) = (w / 2.0, h / 2.0);
    let sm = Aff { y: m.y + down, ..*m };
    let reach = soft * 1.5;
    let (bx0, by0, bx1, by1) = sm.bounds(hw + reach, hh + reach);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((bx0.floor() as i32).max(clip[0]).max(0), (bx1.ceil() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((by0.floor() as i32).max(clip[1]).max(0), (by1.ceil() as i32).min(clip[3]).min(ch));
    if x1 <= x0 || y1 <= y0 { return; }
    // (a smooth step as wide as the shadow is soft: near enough a blurred edge)
    let table = |half: f32| -> Vec<u32> { (0..(half + reach) as usize + 2).map(|i| { let k = ((half + reach - i as f32) / (2.0 * reach)).clamp(0.0, 1.0); (k * k * k * (k * (k * 6.0 - 15.0) + 10.0) * 4096.0) as u32 }).collect() };
    let (tu, tv) = (table(hw), table(hh));
    let inv = m.back();
    let stride = cw as usize * 4;
    let data = &mut pm.data_mut()[y0 as usize * stride..y1 as usize * stride];
    draw::rows(data, stride, |j, row| {
        let py = y0 as f32 + j as f32 + 0.5 - sm.y;
        let (u0, v0) = ((0.5 - m.x) * inv[0] + py * inv[1], (0.5 - m.x) * inv[2] + py * inv[3]);
        // (the card's own middle on this row)
        let (cu, cv) = (u0 + down * inv[1], v0 + down * inv[3]);
        let skip = if let Some(r) = whole { let q = r * 0.5 + 2.0; let (a, b) = (within(cu, inv[0], (hw - q).max(0.0)), within(cv, inv[2], (hh - q).max(0.0))); (a.0.max(b.0), a.1.min(b.1)) } else { (1.0, 0.0) };
        // (only as far along as the shadow reaches on this row)
        let (a, b) = (within(u0, inv[0], hw + reach), within(v0, inv[2], hh + reach));
        let (l, e) = ((a.0.max(b.0).max(x0 as f32)).ceil() as i32, (a.1.min(b.1).min(x1 as f32 - 1.0)).floor() as i32 + 1);
        let (sl, se) = if skip.1 > skip.0 { ((skip.0.max(l as f32).ceil() as i32).min(e), (skip.1.min(e as f32).floor() as i32).max(l)) } else { (e, e) };
        let fx = |f: f32| (f * 65536.0) as i32;
        let (du, dv, dark) = (fx(inv[0]), fx(inv[2]), (dark * 256.0) as u32);
        for (l, e) in [(l, sl), (se.max(sl), e)] {
            if e <= l { continue; }
            let (mut u, mut v) = (fx(u0 + inv[0] * l as f32), fx(v0 + inv[2] * l as f32));
            for p in row[l as usize * 4..e as usize * 4].chunks_exact_mut(4) {
                let (i, j) = ((u.unsigned_abs() >> 16) as usize, (v.unsigned_abs() >> 16) as usize);
                u = u.wrapping_add(du); v = v.wrapping_add(dv);
                let a = if i < tu.len() && j < tv.len() { (tu[i] * tv[j] >> 12) * dark >> 12 } else { 0 };
                if a == 0 { continue; }
                // (black, as solid as that)
                let c = scale3(u32::from_le_bytes([p[0], p[1], p[2], 0]), 256 - a);
                let al = (255 * a + p[3] as u32 * (256 - a)).div_ceil(256).min(255);
                p.copy_from_slice(&(c | al << 24).to_le_bytes());
            }
        }
    });
}

/// a picture made smaller, cut to fill `w` x `h`: each pixel the middling of all it stands for
fn shrink(pic: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let (pw, ph) = (pic.width() as f32, pic.height() as f32);
    let q = (pw / w as f32).min(ph / h as f32);
    let (ox, oy) = ((pw - w as f32 * q) / 2.0, (ph - h as f32 * q) / 2.0);
    let mut out = Pixmap::new(w.max(1), h.max(1))?;
    let (src, sw) = (pic.data(), pic.width() as usize);
    for (i, p) in out.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        let (xa, ya) = ((ox + x * q) as usize, (oy + y * q) as usize);
        let (xb, yb) = (((ox + (x + 1.0) * q).ceil() as usize).min(pw as usize).max(xa + 1), ((oy + (y + 1.0) * q).ceil() as usize).min(ph as usize).max(ya + 1));
        let (mut c, mut n) = ([0u32; 4], 0);
        for sy in ya..yb { for s in src[(sy * sw + xa) * 4..(sy * sw + xb) * 4].chunks_exact(4) { for k in 0..4 { c[k] += s[k] as u32; } n += 1; } }
        for k in 0..4 { p[k] = (c[k] / n) as u8; }
    }
    Some(out)
}

// ── the picker round them ──

/// where the parts of the picker are (logical)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lay {
    pub edge: f32, pub hx: f32,
    pub bar_y: f32, pub row_y: f32, pub row_h: f32, pub labels: bool,
    pub y: f32, pub h: f32,
    pub rail: f32,
    /// the cards' room and the strip under it
    pub x: f32, pub w: f32, pub stage_h: f32, pub film_h: f32, pub thumb: (f32, f32),
}
pub(super) const HEAD: f32 = 54.0;
const BAR: f32 = 48.0;
pub(super) fn lay(wl: f32, hl: f32, edge: f32) -> Lay {
    let small = hl < 560.0;
    let (row_h, labels) = if small { (38.0, false) } else { (54.0, true) };
    let row_y = HEAD + BAR + if small { 0.0 } else { 2.0 };
    let y = row_y + row_h + 2.0;
    let h = hl - edge - y;
    let rail = if wl >= 1180.0 { 268.0 } else if wl >= 900.0 { 228.0 } else { 200.0 };
    let x = edge + rail + 12.0;
    let (film_h, thumb) = if h < 330.0 { (54.0, (64.0, 36.0)) } else { (78.0, (96.0, 54.0)) };
    Lay { edge, hx: edge + 6.0, bar_y: HEAD, row_y, row_h, labels, y, h, rail, x, w: wl - edge - x, stage_h: h - film_h, film_h, thumb }
}

type Hits = Vec<(f32, f32, f32, f32, Hit)>;

/// a button's ground: faint, lighter under the pointer (`hot`), in the accent when it's on (`on`)
#[allow(clippy::too_many_arguments)]
fn ground(pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, w: f32, h: f32, r: f32, on: f32, hot: f32, s: f32) {
    let fill = draw::lerp(fade(t.text, 0.05 + 0.07 * hot), fade(t.accent, 0.22 + 0.08 * hot), on);
    let line = draw::lerp(if t.ow > 0.0 { t.oc } else { fade(t.text, 0.10 + 0.08 * hot) }, fade(t.accent, 0.6), on);
    Painter::outlined_plain(pm, x * s, y * s, w * s, h * s, r * s, fill, (t.ow.max(1.0) * s).max(1.0), line);
}
/// words in the middle of a place, cut to it
#[allow(clippy::too_many_arguments)]
fn words(p: &mut Painter, pm: &mut PixmapMut, text: &str, cx: f32, my: f32, room: f32, px: f32, k: u8, col: Color, s: f32) {
    let text = p.fit(text, px * s, k, room * s);
    let w = p.width_k(&text, px * s, k) / s;
    p.text_k(pm, &text, (cx - w / 2.0) * s, my * s, px * s, col, k);
}
/// a choice in a row ("DP-1 | DP-2 | All"), each as wide as its words; where the row ends
#[allow(clippy::too_many_arguments)]
fn choice(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, mo: &mut Motion, id: &str, x: f32, y: f32, h: f32, opts: &[(String, Hit)], on: usize, hover: Option<Hit>, a: f32, s: f32, hits: &mut Hits) -> f32 {
    let mono = p.mono_k().0;
    let ws: Vec<f32> = opts.iter().map(|o| p.width_k(&o.0, 10.5 * s, mono) / s + 18.0).collect();
    let all: f32 = ws.iter().sum();
    Painter::outlined_plain(pm, x * s, y * s, all * s, h * s, 8.0 * s, fade(t.text, 0.05 * a), s.max(1.0), fade(if t.ow > 0.0 { t.oc } else { t.text }, 0.12 * a));
    let place = |i: usize| x + ws[..i].iter().sum::<f32>();
    let on = on.min(opts.len().saturating_sub(1));
    let (mx, mw) = (mo.to(mid(id, 0), place(on) - x, 280.0, draw::OUT_CUBIC), mo.to(mid(id, 1), ws[on], 280.0, draw::OUT_CUBIC));
    Painter::pill_plain(pm, (x + mx) * s, y * s, mw * s, h * s, 8.0 * s, fade(t.accent, 0.26 * a));
    for (i, (o, hit)) in opts.iter().enumerate() {
        let hot = mo.to(mid(id, 10 + i), (hover == Some(*hit)) as u8 as f32, 160.0, EFFECT);
        words(p, pm, o, place(i) + ws[i] / 2.0, y + h / 2.0, ws[i], 10.5, mono, fade(if i == on { t.text } else { draw::lerp(t.sub, t.text, hot) }, a), s);
        hits.push((place(i), y, ws[i], h, *hit));
    }
    x + all
}

/// a small text button (30 high): icon and words; its width
#[allow(clippy::too_many_arguments)]
fn small_button(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, mo: &mut Motion, st_hover: Option<Hit>, press: Option<Hit>, x: f32, my: f32, icon: &str, label: &str, on: bool, hit: Hit, s: f32, hits: &mut Hits) -> f32 {
    let w = small_w(p, label, s);
    let hot = mo.to(hid("sb", hit), (st_hover == Some(hit)) as u8 as f32, 160.0, EFFECT);
    let on = mo.to(hid("so", hit), on as u8 as f32, 200.0, EFFECT);
    let z = 1.0 - 0.02 * mo.to(hid("sp", hit), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
    ground(pm, t, x + w * (1.0 - z) / 2.0, my - 15.0 * z, w * z, 30.0 * z, 15.0, on, hot, s);
    let ink = draw::lerp(t.text, t.accent, on);
    crate::cc::glyph_f(p, pm, icon, if label.is_empty() { x + w / 2.0 } else { x + 19.0 }, my, 15.0, ink, s, false);
    if !label.is_empty() { p.text_k(pm, label, (x + 31.0) * s, my * s, 10.5 * s, t.text, 0); }
    hits.push((x, my - 15.0, w, 30.0, hit));
    w
}
fn small_w(p: &mut Painter, label: &str, s: f32) -> f32 { if label.is_empty() { 34.0 } else { p.width_k(label, 10.5 * s, 0) / s + 45.0 } }
fn hid(kind: &str, h: Hit) -> u64 { mid(&format!("{kind}{h:?}"), 0) }

/// the header: its name, the tabs with their line, dark or light, close
#[allow(clippy::too_many_arguments)]
pub(super) fn header(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, l: &Lay, wl: f32, s: f32, hits: &mut Hits) {
    let (hov, press) = (st.hover, st.gal.press);
    let mo = &mut st.gal.mc;
    let my = HEAD / 2.0;
    // (from the right: close, dark or light)
    let hot = |mo: &mut Motion, h: Hit| mo.to(hid("h", h), (hov == Some(h)) as u8 as f32, 160.0, EFFECT);
    let down = |mo: &mut Motion, h: Hit| 1.0 - 0.02 * mo.to(hid("p", h), (press == Some(h)) as u8 as f32, 120.0, EFFECT);
    let mut rx = wl - l.hx - 32.0;
    let (k, z) = (hot(mo, Hit::Close), down(mo, Hit::Close));
    ground(pm, t, rx + 16.0 * (1.0 - z), my - 16.0 * z, 32.0 * z, 32.0 * z, 16.0, 0.0, k, s);
    crate::cc::glyph_f(p, pm, "close", rx + 16.0, my, 16.0, t.text, s, false);
    hits.push((rx, my - 16.0, 32.0, 32.0, Hit::Close));
    let mode = Hit::Mode(!cx.dark);
    let label = if cx.dark { "Light" } else { "Dark" };
    let bw = p.width_k(label, 11.0 * s, 0) / s + 26.0;
    rx -= bw + 14.0;
    let (k, z) = (hot(mo, mode), down(mo, mode));
    ground(pm, t, rx + bw * (1.0 - z) / 2.0, my - 16.0 * z, bw * z, 32.0 * z, 16.0, 0.0, k, s);
    words(p, pm, label, rx + bw / 2.0, my, bw, 11.0, 0, t.text, s);
    hits.push((rx, my - 16.0, bw, 32.0, mode));
    // the tabs, the two shops after them
    let tabs = [("Pictures", Hit::Tab(0)), ("Live", Hit::Tab(1)), ("Favourites", Hit::Tab(2)), ("Wallhaven", Hit::Wallhaven), ("Workshop", Hit::Workshop)];
    let on = if st.online { if st.ws { 4 } else { 3 } } else { st.tab };
    let ws: Vec<f32> = tabs.iter().map(|x| p.width_k(x.0, 12.0 * s, 5) / s).collect();
    let aims = if st.online && cx.screens.len() > 1 { screens_of(cx) } else { Vec::new() };
    let aims_w = if aims.is_empty() { 0.0 } else { let m = p.mono_k().0; aims.iter().map(|a| p.width_k(&a.0, 10.5 * s, m) / s + 18.0).sum::<f32>() + 20.0 };
    let title = p.width_k("Wallpaper", 15.0 * s, 5) / s;
    let room = rx - 14.0 - l.hx - aims_w;
    let (mut gap, line) = (18.0f32, ws.iter().sum::<f32>());
    let named = title + 18.0 + line + gap * 4.0 <= room;
    let mut x = l.hx;
    if named { p.text_k(pm, "Wallpaper", x * s, my * s, 15.0 * s, t.text, 5); x += title + 18.0; }
    else if line + gap * 4.0 > room { gap = ((room - line) / 4.0).max(6.0); }
    let x0 = x;
    let mut under = (0.0, 0.0);
    for (i, (name, hit)) in tabs.iter().enumerate() {
        let k = hot(mo, *hit).max(if i == on { 1.0 } else { 0.0 });
        p.text_k(pm, name, x * s, my * s, 12.0 * s, draw::lerp(t.sub, t.text, k), if i == on { 5 } else { 0 });
        if i == on { under = (x - x0 - 1.0, ws[i] + 2.0); }
        hits.push((x - gap / 2.0, 0.0, ws[i] + gap, HEAD, *hit));
        x += ws[i] + gap;
    }
    let (ux, uw) = (mo.to(mid("line", 0), under.0, 320.0, QUINT), mo.to(mid("line", 1), under.1, 320.0, QUINT));
    Painter::pill_plain(pm, (x0 + ux) * s, (my + 13.0) * s, uw * s, 2.0 * s, s, t.accent);
    // (in the shops the rail isn't there: where it goes on is picked here)
    if !aims.is_empty() { choice(p, pm, t, mo, "aimh", (x + 10.0).min(rx - 14.0 - aims_w + 20.0), my - 14.0, 28.0, &aims, aim_at(cx), hov, 1.0, s, hits); }
}

/// the screens to put it on, then all of them (each one's place in the row is what's pressed)
fn screens_of(cx: &Ctx) -> Vec<(String, Hit)> { let mut v: Vec<(String, Hit)> = cx.screens.iter().enumerate().map(|(i, n)| (n.clone(), Hit::Aim(i + 1))).collect(); v.push((crate::i18n::tr("All").to_string(), Hit::Aim(0))); v }
fn aim_at(cx: &Ctx) -> usize { if cx.aim == 0 { cx.screens.len() } else { cx.aim - 1 } }

/// the filters: all, favourites, history, video, the colours, the search, and how the reading goes
#[allow(clippy::too_many_arguments)]
pub(super) fn filters(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, wl: f32, s: f32, hits: &mut Hits) {
    let (hov, press, tab) = (st.hover, st.gal.press, st.tab);
    let room = wl - 2.0 * l.edge;
    let g = &mut st.gal;
    let mo = &mut g.mc;
    let reading = crate::wallinfo::progress();
    let again = g.refresh.is_some_and(|r| since(r) < 1.2);
    if g.refresh.is_some() && !again && reading.is_none() { g.refresh = None; }
    // (open while you wait for it: a colour picked before the folder's all read, or read again)
    let open = again || g.refresh.is_some() || (g.hue.is_some() && reading.is_some());
    let sw = mo.to(mid("search", 0), g.search.is_some() as u8 as f32, 320.0, QUINT);
    let pw = mo.to(mid("read", 0), open as u8 as f32, 280.0, QUINT);
    // how it fits: roomy, tighter, the words of the filters as icons
    let names: Vec<f32> = FILTERS.iter().map(|f| p.width_k(f.1, 11.0 * s, 0) / s).collect();
    let mut fit = (30.0f32, 34.0f32, 8.0f32, false);
    let rest = |f: &(f32, f32, f32, bool)| 20.0 + names.iter().map(|w| if f.3 { 34.0 } else { w + f.0 } + f.2).sum::<f32>() + 8.0 * (f.1 + f.2) + 34.0 + f.2 + 34.0;
    for f in [(30.0, 34.0, 8.0, false), (22.0, 26.0, 6.0, false), (22.0, 24.0, 5.0, true)] { fit = f; if rest(&f) <= room { break; } }
    let base = rest(&fit);
    // (too narrow for the search and the colours both: the colours make way)
    let hide = base + 266.0 > room + 60.0;
    let colours = 8.0 * (fit.1 + fit.2) * if hide { 1.0 - sw } else { 1.0 };
    let free = room - (base - 8.0 * (fit.1 + fit.2) + colours);
    let (sg, pg) = (sw * 266.0f32.min(free.max(90.0)), pw * 194.0f32.min((free - sw * 266.0).max(0.0)));
    let w = base - 8.0 * (fit.1 + fit.2) + colours + sg + pg;
    // (what opens grows to the right, so what's under the pointer stays there, while there's room)
    let x0 = ((wl - base) / 2.0).min(wl - l.edge - w).max(l.edge);
    let (y0, my) = (l.bar_y, l.bar_y + BAR / 2.0);
    Painter::outlined_plain(pm, x0 * s, y0 * s, w * s, BAR * s, 14.0 * s, fade(t.text, 0.035), (t.ow.max(1.0) * s).max(1.0), if t.ow > 0.0 { t.oc } else { fade(t.text, 0.08) });
    let mut x = x0 + 10.0;
    let lit = if g.filter == Filter::All && tab == 1 { Filter::Video } else { g.filter };
    for (i, (f, name, icon)) in FILTERS.iter().enumerate() {
        let hit = Hit::Filter(*f);
        let w = if fit.3 { 34.0 } else { names[i] + fit.0 };
        let on = mo.to(mid("fo", i), (lit == *f) as u8 as f32, 200.0, EFFECT);
        let hot = mo.to(mid("fh", i), (hov == Some(hit)) as u8 as f32, 200.0, EFFECT);
        let down = mo.to(mid("fp", i), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
        let z = (1.0 + 0.05 * on + 0.03 * hot * (1.0 - on)) * (1.0 - 0.03 * down);
        ground(pm, t, x - w * (z - 1.0) / 2.0, my - 17.0 * z, w * z, 34.0 * z, 17.0 * z, on, hot, s);
        let ink = draw::lerp(draw::lerp(t.sub, t.text, hot), t.text, on);
        if fit.3 { crate::cc::glyph_f(p, pm, icon, x + 17.0, my, 16.0, ink, s, on > 0.5); }
        else { words(p, pm, name, x + w / 2.0, my, w, 11.0, if on > 0.5 { 5 } else { 0 }, ink, s); }
        hits.push((x, my - 17.0, w, 34.0, hit));
        x += w + fit.2;
    }
    let show = if hide { 1.0 - sw } else { 1.0 };
    for (i, (c, _)) in crate::wallinfo::HUES.iter().enumerate() {
        if show < 0.02 { break; }
        let hit = Hit::Hue(i);
        let on = mo.to(mid("co", i), (g.hue == Some(i)) as u8 as f32, 200.0, EFFECT);
        let hot = mo.to(mid("ch", i), (hov == Some(hit)) as u8 as f32, 200.0, EFFECT);
        let down = mo.to(mid("cp", i), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
        let z = (1.0 + 0.06 * hot.max(on)) * (1.0 - 0.06 * down);
        // (another one picked: the rest a little quieter)
        let quiet = if g.hue.is_some() { 1.0 - 0.45 * (1.0 - on.max(hot)) } else { 1.0 };
        let (d, cx) = (fit.1 * z, x + fit.1 * show / 2.0);
        let dw = d * show;
        Painter::pill_plain(pm, (cx - dw / 2.0) * s, (my - d / 2.0) * s, dw * s, d * s, 10.0 * s, draw::c(c[0], c[1], c[2], (255.0 * quiet * show) as u8));
        if on > 0.01 {
            Painter::outlined_plain(pm, (cx - dw / 2.0 - 3.0) * s, (my - d / 2.0 - 3.0) * s, (dw + 6.0) * s, (d + 6.0) * s, 13.0 * s, Color::TRANSPARENT, 1.5 * s, fade(t.text, on));
        }
        if show > 0.9 { hits.push((x, my - fit.1 / 2.0, fit.1, fit.1, hit)); }
        x += (fit.1 + fit.2) * show;
    }
    // the search: a round button that opens into a field
    {
        let w = 34.0 + sg;
        let hot = mo.to(mid("sh", 0), (hov == Some(Hit::Search)) as u8 as f32, 160.0, EFFECT);
        ground(pm, t, x, my - 17.0, w, 34.0, 17.0, if g.typing { 0.5 } else { 0.0 }, hot, s);
        hits.push((x, my - 17.0, w, 34.0, Hit::Search));
        crate::cc::glyph_f(p, pm, "search", x + 17.0, my, 16.0, t.text, s, false);
        if sw > 0.35 {
            let a = ((sw - 0.35) / 0.65).clamp(0.0, 1.0);
            let text = g.search.clone().unwrap_or_default();
            let (tx, room) = (x + 34.0, (w - 34.0 - 32.0).max(1.0));
            let tid = mid("typed-wallpapers", 0);
            let ha = if g.typing { crate::typed::hint(tid, text.is_empty()) } else { text.is_empty() as u8 as f32 };
            let shown = crate::typed::fit_end(p, &text, 12.0 * s, room * s).into_owned();
            let end = if g.typing && a > 0.98 { p.typed(pm, tid, &shown, tx * s, my * s, 12.0 * s, t.text, 0) } else { p.text_k(pm, &shown, tx * s, my * s, 12.0 * s, fade(t.text, a), 0) };
            if ha > 0.01 { let hint = p.fit("Search by name", 12.0 * s, 0, room * s); p.text_k(pm, &hint, (tx + 4.0) * s, my * s, 12.0 * s, crate::typed::faded(t.sub, ha * a), 0); }
            if g.typing { Painter::pill_plain(pm, end + s * (1.0 - ha), (my - 8.0) * s, (1.5 * s).max(1.0), 16.0 * s, 0.0, fade(t.accent, a)); }
            if g.typing && crate::typed::moving() { mo.moving = true; }
            crate::cc::glyph_f(p, pm, "close", x + w - 17.0, my, 14.0, fade(if hov == Some(Hit::SearchOff) { t.text } else { t.sub }, a), s, false);
            hits.push((x + w - 32.0, my - 17.0, 32.0, 34.0, Hit::SearchOff));
        }
        x += w + fit.2;
    }
    // how the reading of the folder goes: a ring, with words and a count while you wait for it
    {
        let w = 34.0 + pg;
        let hot = mo.to(mid("rh", 0), (hov == Some(Hit::Refresh)) as u8 as f32, 160.0, EFFECT);
        ground(pm, t, x, my - 17.0, w, 34.0, 17.0, 0.0, hot, s);
        hits.push((x, my - 17.0, w, 34.0, Hit::Refresh));
        let (done, all) = reading.unwrap_or((st.list.len(), st.list.len()));
        let share = if all > 0 { done as f32 / all as f32 } else { 1.0 };
        ring(pm, x + 17.0, my, 14.0, 0.0, 360.0, fade(t.text, 0.14), s);
        if open && draw::anim_speed() > 0.0 && !draw::reduced_motion() { ring(pm, x + 17.0, my, 14.0, (st.born.elapsed().as_secs_f32() / 0.9).fract() * 360.0, 260.0, t.accent, s); g.again = Some(g.again.unwrap_or(33).min(33)); }
        else if reading.is_some() { ring(pm, x + 17.0, my, 14.0, -90.0, 360.0 * share.max(0.03), t.accent, s); }
        else if hot > 0.01 { ring(pm, x + 17.0, my, 14.0, -90.0, 270.0, fade(t.accent, hot), s); }
        if pg > 60.0 {
            let a = ((pw - 0.3) / 0.7).clamp(0.0, 1.0);
            let mono = p.mono_k().0;
            let count = format!("{done} / {all}");
            let cw = p.width_k(&count, 10.0 * s, mono) / s;
            let label = p.fit(if g.refresh.is_some() { "Reading the folder…" } else { "Reading colours…" }, 10.5 * s, 0, (w - 34.0 - cw - 24.0) * s);
            p.text_k(pm, &label, (x + 34.0) * s, my * s, 10.5 * s, fade(t.text, a), 0);
            p.text_k(pm, &count, (x + w - 14.0 - cw) * s, my * s, 10.0 * s, fade(t.sub, a), mono);
            Painter::pill_plain(pm, (x + 17.0) * s, (my + 13.0) * s, ((w - 34.0) * (1.0 - share)).max(0.0) * s, 2.0 * s, s, fade(t.accent, a));
        }
    }
}

fn ring(pm: &mut PixmapMut, cx: f32, cy: f32, d: f32, from: f32, sweep: f32, c: Color, s: f32) {
    let mut pb = tiny_skia::PathBuilder::new();
    let n = (sweep / 8.0).ceil().max(2.0) as i32;
    for i in 0..=n {
        let a = (from + sweep * i as f32 / n as f32).to_radians();
        let (x, y) = ((cx + d / 2.0 * a.cos()) * s, (cy + d / 2.0 * a.sin()) * s);
        if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(c); paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 2.0 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
    }
}

/// under the filters: how many there are, the live tab's buttons, the desktop preview, the three views
#[allow(clippy::too_many_arguments)]
pub(super) fn views(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, wl: f32, s: f32, hits: &mut Hits) {
    let (hov, press) = (st.hover, st.gal.press);
    let n = st.gal.shown.len();
    let (live, side) = (st.tab == 1, st.side_on(1));
    let g = &mut st.gal;
    let mo = &mut g.mc;
    let (tw, th) = if l.labels { (64.0, 36.0) } else { (48.0, 28.0) };
    let ty = l.row_y + if l.labels { 2.0 } else { 5.0 };
    let my = ty + th / 2.0;
    let mut x = wl - l.hx - 3.0 * tw - 16.0;
    let left = x;
    for (i, (v, name)) in [(View::Classic, "Classic"), (View::Gallery, "Gallery"), (View::Grid, "Grid")].into_iter().enumerate() {
        let hit = Hit::View(v);
        let on = mo.to(mid("vo", i), (g.view == v) as u8 as f32, 200.0, EFFECT);
        let hot = mo.to(mid("vh", i), (hov == Some(hit)) as u8 as f32, 160.0, EFFECT);
        let z = 1.0 - 0.03 * mo.to(mid("vp", i), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
        let (bw, bh) = (tw * z, th * z);
        let (bx, by) = (x + (tw - bw) / 2.0, ty + (th - bh) / 2.0);
        Painter::outlined_plain(pm, bx * s, by * s, bw * s, bh * s, 12.0 * s, fade(t.text, 0.04 + 0.05 * hot), (1.0 + on) * s, draw::lerp(fade(t.text, 0.12 + 0.1 * hot), t.accent, on));
        let (hi, lo) = (draw::lerp(fade(t.text, 0.55), t.accent, on), fade(t.text, 0.28));
        let (cx, cy, u) = (x + tw / 2.0, ty + th / 2.0, th / 36.0);
        match v {
            View::Classic => for (dx, w, h, c) in [(-14.0, 6.0, 16.0, lo), (0.0, 12.0, 22.0, hi), (14.0, 6.0, 16.0, lo)] { slab(pm, cx + dx * u, cy, w * u, h * u, 0.0, -0.35, c, s); },
            View::Gallery => for (dx, w, h, r, c) in [(-12.0, 12.0, 16.0, -12.0, lo), (12.0, 12.0, 16.0, 12.0, lo), (0.0, 16.0, 20.0, 0.0, hi)] { slab(pm, cx + dx * u, cy, w * u, h * u, r, 0.0, c, s); },
            View::Grid => for k in 0..16 { let (i, j) = (k % 4, k / 4); slab(pm, cx + (i as f32 - 1.5) * 10.5 * u, cy + (j as f32 - 1.5) * 7.0 * u, 7.5 * u, 4.6 * u, 0.0, 0.0, if k == 5 || k == 10 { hi } else { lo }, s); },
        }
        if l.labels { words(p, pm, name, x + tw / 2.0, ty + th + 8.0, tw + 6.0, 9.0, if on > 0.5 { 5 } else { 0 }, draw::lerp(t.sub, t.text, on.max(hot)), s); }
        hits.push((x, ty, tw, th + if l.labels { 14.0 } else { 0.0 }, hit));
        x += tw + 8.0;
    }
    // (from the left: how many, then the live tab's own)
    let mut x = l.hx;
    let count = if n == 1 { crate::i18n::tr("1 wallpaper").to_string() } else { crate::i18n::trf("{} wallpapers", &[&n]) };
    x = p.text_k(pm, &count, x * s, my * s, 10.0 * s, t.sub, 0) / s + 16.0;
    let desk = "Preview on the desktop";
    let dw = small_w(p, desk, s);
    // (what's wide gives way as there's less room: the names of the live tab's buttons, then the preview's)
    let live_b = [("add", "Add video…", Hit::LiveAdd), ("folder_open", "Open folder", Hit::LiveOpen), ("travel_explore", "Wallpaper Engine", Hit::LiveWe)];
    let full: f32 = live_b.iter().map(|b| small_w(p, b.1, s) + 8.0).sum::<f32>() + 34.0;
    let named = !live || x + full + dw + 24.0 <= left;
    let desk_named = x + if live { if named { full } else { 4.0 * 42.0 } } else { 0.0 } + dw + 24.0 <= left;
    if live {
        for (icon, label, hit) in live_b { x += small_button(p, pm, t, mo, hov, press, x, my, icon, if named { label } else { "" }, false, hit, s, hits) + 8.0; }
        // (the gear: sound, pausing and this wallpaper's own frame rate, quality and the rest)
        small_button(p, pm, t, mo, hov, press, x, my, "settings", "", side, Hit::LiveTune, s, hits);
    }
    let label = if desk_named { desk } else { "" };
    let w = small_w(p, label, s);
    small_button(p, pm, t, mo, hov, press, left - 16.0 - w, my, if g.desk { "visibility" } else { "visibility_off" }, label, g.desk, Hit::Desk, s, hits);
}

/// a small slab of the views' pictures: turned or leaning
#[allow(clippy::too_many_arguments)]
fn slab(pm: &mut PixmapMut, cx: f32, cy: f32, w: f32, h: f32, turn: f32, lean: f32, c: Color, s: f32) {
    let Some(path) = round_rect(-w / 2.0, -h / 2.0, w, h, 2.0) else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(c); paint.anti_alias = true;
    let tr = Transform::from_row(1.0, 0.0, lean, 1.0, 0.0, 0.0).post_concat(Transform::from_rotate(turn)).post_scale(s, s).post_translate(cx * s, cy * s);
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tr, None);
}

/// a file's name over two lines at most: cut where it has a gap (a space, - _ .), else where it must
fn two_lines(p: &mut Painter, name: &str, px: f32, k: u8, room: f32) -> Vec<String> {
    let name = crate::i18n::as_it_is(|| name.to_string());
    let wide = |p: &mut Painter, t: &str| t.chars().map(|c| p.advance(c, px, k)).sum::<f32>();
    if wide(p, &name) <= room { return vec![name]; }
    let c: Vec<char> = name.chars().collect();
    let (mut sum, mut end) = (0.0, 0);
    while end < c.len() { let a = p.advance(c[end], px, k); if sum + a > room { break; } sum += a; end += 1; }
    let end = end.max(1);
    let cut = (1..=end).rev().find(|&i| matches!(c[i - 1], ' ' | '-' | '_' | '.')).filter(|&i| i * 5 > end * 2).unwrap_or(end);
    let a: String = c[..cut].iter().collect();
    let b: String = c[cut..].iter().collect();
    vec![a.trim_end().to_string(), crate::i18n::as_it_is(|| p.fit(b.trim_start(), px, k, room))]
}

/// how the playlist is set, in a few words
fn playlist_words() -> (bool, String) {
    let v = crate::settings::current();
    let pl = &v["wallpaper"]["playlist"];
    if pl["on"].as_bool() != Some(true) { return (false, crate::i18n::tr("Off").to_string()); }
    if pl["mode"].as_str() == Some("times") { return (true, crate::i18n::tr("Times of day").to_string()); }
    let m = pl["minutes"].as_u64().unwrap_or(30);
    (true, if m >= 60 && m % 60 == 0 { crate::i18n::trf("Every {} h", &[&(m / 60)]) } else { crate::i18n::trf("Every {} min", &[&m]) })
}
/// the changes from one wallpaper to the next, as Settings names them
pub const TURNS: [(&str, &str); 7] = [("none", "None"), ("fade", "Fade"), ("slide", "Slide"), ("wipe", "Wipe"), ("grow", "Grow"), ("shuffle", "Shuffle"), ("random", "Random")];

/// what the rail says depends on (nothing of it moving: it's kept as drawn)
pub(super) fn rail_key(st: &State, cx: &Ctx) -> String {
    let i = st.focus().and_then(|i| st.list.get(i));
    let v = crate::settings::current();
    let h = st.hover.filter(|h| matches!(h, Hit::Aim(_) | Hit::Apply | Hit::ApplyOn(_) | Hit::RailStar | Hit::Trans | Hit::Playlist | Hit::PlaylistSet));
    format!("{i:?} {h:?} {:?} {:?} {} {:?} {:?} {:?} {} {} {} {}", st.gal.press, cx.current, cx.aim, cx.screens, i.and_then(|p| crate::wallinfo::get(p)), st.focus().map(|i| st.is_fav(i)), st.gal.desk, v["wallpaper"]["playlist"], v["wallpaper"]["transition"], cx.dir)
}

/// the rail: the wallpaper in the middle, what's known of it, where it goes and the buttons
#[allow(clippy::too_many_arguments)]
pub(super) fn rail(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, l: &Lay, s: f32, hits: &mut Hits) {
    let (x0, y0, w, h) = (l.edge, l.y, l.rail, l.h);
    Painter::outlined_plain(pm, x0 * s, y0 * s, w * s, h * s, 16.0 * s, fade(t.text, 0.045), (t.ow.max(1.0) * s).max(1.0), if t.ow > 0.0 { t.oc } else { fade(t.text, 0.09) });
    let focus = st.focus();
    // whose words these are: they fade out, and the next ones come in one after another. Passed by
    // quickly (an arrow held), they're simply the next one's
    let to = focus.and_then(|i| st.list.get(i)).cloned();
    {
        let r = &mut st.gal.rail;
        if r.to != to {
            r.quick = r.at.is_some_and(|a| since(a) < 0.22) || draw::reduced_motion() || draw::anim_speed() <= 0.0;
            r.to = to.clone();
            // (its size and colours next, before the rest of the folder's)
            if let Some(p) = &r.to { crate::wallinfo::first(p); }
            if r.at.is_none() { r.of = to; r.quick = false; r.at = Some(Instant::now() - std::time::Duration::from_secs_f32(draw::ms(130.0))); }
            else { r.at = Some(Instant::now()); }
        }
        if r.quick || r.at.is_none_or(|a| over(a, 0.0, 130.0)) { r.of = r.to.clone(); }
    }
    let r = &st.gal.rail;
    let (at, quick, coming) = (r.at.unwrap_or_else(Instant::now), r.quick, r.of == r.to);
    let path = r.of.clone();
    if !quick && !over(at, 130.0 + 12.0 * 35.0, 250.0) { st.gal.mr.moving = true; }
    // (each line's own share of the way in, and how far under its place it still is)
    let mut line = 0;
    let mut next = || -> (f32, f32) {
        let k = if quick { 1.0 } else if coming { part(at, 130.0 + line as f32 * 35.0, 250.0, draw::OUT_CUBIC) } else { 1.0 - part(at, 0.0, 130.0, draw::OUT_CUBIC) };
        line += 1;
        (k, if coming { (1.0 - k) * draw::travel(6.0) } else { 0.0 })
    };
    let pad = draw::pad_in(16.0, w, h, 14.0);
    let (x, iw) = (x0 + pad, w - 2.0 * pad);
    let idx = path.as_ref().and_then(|p| st.list.iter().position(|q| q == p));
    let mono = p.mono_k().0;
    let info = path.as_ref().and_then(|p| crate::wallinfo::get(p));
    let many = cx.screens.len() > 1;
    // the buttons at the bottom
    let bottom = y0 + h - pad;
    let (hov, press) = (st.hover, st.gal.press);
    let button = |p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, hits: &mut Hits, x: f32, y: f32, w: f32, h: f32, icon: &str, label: &str, on: f32, bold: bool, ink: Color, hit: Hit| {
        let hot = mo.to(hid("rb", hit), (hov == Some(hit)) as u8 as f32, 160.0, EFFECT);
        let z = 1.0 - 0.02 * mo.to(hid("rp", hit), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
        ground(pm, t, x + w * (1.0 - z) / 2.0, y + h * (1.0 - z) / 2.0, w * z, h * z, h / 2.0, on, hot, s);
        let k = if bold { 5 } else { 0 };
        let px = if bold { 12.0 } else { 11.0 };
        let iw = if icon.is_empty() { 0.0 } else { 17.0 };
        // (with an icon and too little room for its word: the icon says it)
        let alone = !icon.is_empty() && p.width_k(label, px * s, k) / s > w - 16.0 - iw;
        let (text, iw) = if alone { (String::new(), 12.0) } else { (p.fit(label, px * s, k, (w - 20.0 - iw) * s), iw) };
        let tw = p.width_k(&text, px * s, k) / s;
        let tx = x + (w - tw - iw) / 2.0;
        if !icon.is_empty() { crate::cc::glyph_f(p, pm, icon, tx + 6.0, y + h / 2.0, 14.0, ink, s, on > 0.5); }
        p.text_k(pm, &text, (tx + iw) * s, (y + h / 2.0) * s, px * s, ink, k);
        hits.push((x, y, w, h, hit));
    };
    let fav = focus.is_some_and(|i| st.is_fav(i));
    if focus.is_some() {
        let mr = &mut st.gal.mr;
        let label = if !many { crate::i18n::tr("Apply").to_string() } else if cx.aim == 0 { crate::i18n::tr("Apply on every screen").to_string() } else { crate::i18n::trf("Apply on {}", &[&cx.screens[cx.aim - 1]]) };
        // (too long for a narrow rail: where it goes is said above it too)
        let label = if p.width_k(&label, 12.0 * s, 5) / s > iw - 20.0 { crate::i18n::tr("Apply").to_string() } else { label };
        button(p, pm, mr, hits, x, bottom - 32.0 - 6.0 - 36.0, iw, 36.0, "", &label, 1.0, true, t.text, Hit::Apply);
        // (the other place it can go, without changing where they go: the other screen of two; all
        // of them; or the screen this is on)
        let other = if !many { None } else if cx.aim == 0 { Some(cx.here + 1) } else if cx.screens.len() == 2 { Some(3 - cx.aim) } else { Some(0) };
        let star = mr.to(mid("rstar", 0), fav as u8 as f32, 200.0, EFFECT);
        let (sx, sw) = match other { Some(o) => {
            let half = (iw - 8.0) / 2.0;
            let name = if o == 0 { crate::i18n::tr("All").to_string() } else { cx.screens.get(o - 1).cloned().unwrap_or_default() };
            button(p, pm, mr, hits, x, bottom - 32.0, half, 32.0, "", &name, 0.0, false, t.text, Hit::ApplyOn(o));
            (x + half + 8.0, half)
        } None => (x, iw) };
        button(p, pm, mr, hits, sx, bottom - 32.0, sw, 32.0, "star", "Favourite", star, false, draw::lerp(t.text, t.accent, star), Hit::RailStar);
    }
    let floor = bottom - if focus.is_some() { 86.0 } else { 0.0 };
    let Some((path, idx)) = path.zip(idx) else { return };
    // the lines, as many as there's room for
    let mut y = y0 + pad + 6.0;
    let using = cx.current == Some(path.to_string_lossy().as_ref());
    let (a, d) = next();
    let chip = if using { "In use" } else if st.gal.desk { "Preview · not applied" } else { "Not applied" };
    let ink = if using { t.accent } else { t.sub };
    Painter::pill_plain(pm, x * s, (y + d - 2.5) * s, 5.0 * s, 5.0 * s, 2.5 * s, fade(ink, a));
    let chip = p.fit(chip, 10.0 * s, 5, (iw - 10.0) * s);
    p.text_k(pm, &chip, (x + 10.0) * s, (y + d) * s, 10.0 * s, fade(ink, a), 5);
    y += 20.0;
    let (a, d) = next();
    for n in two_lines(p, &name_of(&path, true), 15.0 * s, 5, iw * s) { crate::i18n::as_it_is(|| p.text_k(pm, &n, x * s, (y + d) * s, 15.0 * s, fade(t.text, a), 5)); y += 19.0; }
    let (a, d) = next();
    let live = moving(&path);
    let kind = if !live { "Picture" } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) { "GIF" } else { "Video" };
    let mut meta = crate::i18n::tr(kind).to_string();
    if let Some(i) = info { if i.w > 0 { meta += &format!(" · {}×{}", i.w, i.h); } if i.bytes > 0 { meta += &format!(" · {}", crate::wallinfo::weight(i.bytes)); } }
    let meta = p.fit(&meta, 11.0 * s, 0, iw * s);
    p.text_k(pm, &meta, x * s, (y + d + 1.0) * s, 11.0 * s, fade(t.sub, a), 0);
    y += 14.0;
    let rule = |pm: &mut PixmapMut, y: f32| Painter::pill_plain(pm, x * s, (y * s).round(), iw * s, s.max(1.0).round(), 0.0, fade(t.text, 0.09));
    // (where it goes is always there; the rest by what matters most while there's room)
    let aims = if many { screens_of(cx) } else { Vec::new() };
    let aims_w: f32 = aims.iter().map(|o| p.width_k(&o.0, 10.5 * s, mono) / s + 18.0).sum();
    let labels = ["Folder", "Ratio", "Transition", "Playlist", "Set on", "Favourite since"];
    let lw = labels.iter().take(if many { 5 } else { 4 }).map(|q| p.width_k(q, 10.5 * s, 0) / s).fold(0.0f32, f32::max).min(iw * 0.42) + 10.0;
    // (each screen beside its label, else under it, over as many rows as it takes)
    let beside = aims_w <= iw - lw;
    let mut aim_rows: Vec<Vec<(String, Hit)>> = Vec::new();
    if many {
        let mut wide = f32::MAX;
        for o in aims { let ow = p.width_k(&o.0, 10.5 * s, mono) / s + 18.0; if wide + ow > iw { aim_rows.push(Vec::new()); wide = 0.0; } wide += ow; if let Some(r) = aim_rows.last_mut() { r.push(o); } }
    }
    let aim_h = if !many { 0.0 } else if beside { 32.0 } else { 20.0 + aim_rows.len() as f32 * 30.0 };
    let room = floor - y;
    let head = 30.0;
    let wants = [(2usize, 19.0f32), (3, 19.0), (0, 19.0), (1, 19.0), (5, 19.0)];
    let mut left = room - head - aim_h;
    let mut show = [false; 6];
    for (k, need) in wants { if left >= need { show[k] = true; left -= need; } }
    let palette = left >= 66.0;
    if room >= head + aim_h {
        y += 8.0; rule(pm, y); y += 13.0;
        let (a, _) = next();
        p.text_k(pm, &crate::i18n::tr("Details").to_uppercase(), x * s, y * s, 9.5 * s, fade(t.sub, a), 5);
        y += 19.0;
    } else { y += 14.0; }
    let v = crate::settings::current();
    let (vx, vw) = (x + lw, iw - lw);
    let label = |p: &mut Painter, pm: &mut PixmapMut, text: &str, y: f32, a: f32| { let q = p.fit(text, 10.5 * s, 0, (lw - 6.0) * s); p.text_k(pm, &q, x * s, y * s, 10.5 * s, fade(t.sub, a), 0); };
    if show[0] {
        let (a, d) = next();
        label(p, pm, labels[0], y + d, a);
        let f = path.parent().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        let f = if !home.is_empty() && f.starts_with(&home) { format!("~{}", &f[home.len()..]) } else { f };
        // (its end is what tells folders apart)
        let mut c: Vec<char> = f.chars().collect();
        let adv = p.mono_k().1;
        let fits = ((vw * s) / (10.5 * s * adv).max(1.0)).floor().max(4.0) as usize;
        if c.len() > fits { c.drain(..c.len() - fits + 1); c.insert(0, '…'); }
        crate::i18n::as_it_is(|| p.text_k(pm, &c.iter().collect::<String>(), vx * s, (y + d) * s, 10.5 * s, fade(t.text, a), mono));
        y += 19.0;
    }
    if show[1] {
        let (a, d) = next();
        label(p, pm, labels[1], y + d, a);
        p.text_k(pm, &info.filter(|i| i.w > 0).map_or("—".to_string(), |i| crate::wallinfo::ratio(i.w, i.h)), vx * s, (y + d) * s, 10.5 * s, fade(t.text, a), mono);
        y += 19.0;
    }
    if show[2] {
        let (a, d) = next();
        label(p, pm, labels[2], y + d, a);
        let cur = v["wallpaper"]["transition"].as_str().unwrap_or("fade");
        let i = TURNS.iter().position(|q| q.0 == cur).unwrap_or(1);
        let hot = st.gal.mr.to(mid("rt", 0), (hov == Some(Hit::Trans)) as u8 as f32, 160.0, EFFECT);
        let name = p.fit(TURNS[i].1, 10.5 * s, mono, vw * s);
        let e = p.text_k(pm, &name, vx * s, (y + d) * s, 10.5 * s, fade(draw::lerp(t.text, t.accent, hot), a), mono) / s;
        // (what a click goes on to)
        let after: Vec<&str> = (1..4).map(|k| crate::i18n::tr(TURNS[(i + k) % TURNS.len()].1)).collect();
        let left = x + iw - e - 6.0;
        if left > 30.0 { let q = p.fit(&after.join(" · "), 9.0 * s, 0, left * s); p.text_k(pm, &q, (e + 6.0) * s, (y + d) * s, 9.0 * s, fade(t.sub, a), 0); }
        hits.push((vx - 4.0, y - 9.5, vw + 4.0, 19.0, Hit::Trans));
        y += 19.0;
    }
    if show[3] {
        let (a, d) = next();
        label(p, pm, labels[3], y + d, a);
        let (on, text) = playlist_words();
        let hot = st.gal.mr.to(mid("rl", 0), (hov == Some(Hit::Playlist)) as u8 as f32, 160.0, EFFECT);
        let ox = x + iw - 9.0;
        let q = p.fit(&text, 10.5 * s, mono, (vw - 26.0 - 22.0) * s);
        // (a small switch, then what it's set to; the gear: all of it, in Settings)
        let k = st.gal.mr.to(mid("rl", 1), on as u8 as f32, 200.0, EFFECT);
        Painter::pill_plain(pm, vx * s, (y + d - 6.0) * s, 20.0 * s, 12.0 * s, 6.0 * s, fade(draw::lerp(fade(t.text, 0.2 + 0.1 * hot), t.accent, k), a));
        Painter::pill_plain(pm, (vx + 2.0 + 8.0 * k) * s, (y + d - 4.0) * s, 8.0 * s, 8.0 * s, 4.0 * s, fade(draw::lerp(t.text, t.on_accent, k), a));
        p.text_k(pm, &q, (vx + 26.0) * s, (y + d) * s, 10.5 * s, fade(t.text, a), mono);
        crate::cc::glyph_f(p, pm, "settings", ox, y + d, 14.0, fade(if hov == Some(Hit::PlaylistSet) { t.text } else { t.sub }, a), s, false);
        hits.push((vx - 4.0, y - 9.5, vw - 20.0, 19.0, Hit::Playlist));
        hits.push((ox - 12.0, y - 11.0, 24.0, 22.0, Hit::PlaylistSet));
        y += 19.0;
    }
    if many {
        let (a, d) = next();
        let ay = y + if beside { 6.0 } else { 0.0 };
        label(p, pm, labels[4], ay + d, a);
        let on = aim_at(cx);
        if beside { choice(p, pm, t, &mut st.gal.mr, "aim", vx, ay - 13.0, 26.0, &aim_rows.concat(), on, hov, a, s, hits); }
        else {
            // (more than fit in a row: each on its own, wrapped)
            let (mut ry, mut k) = (y + 12.0, 0);
            for r in &aim_rows {
                let mut rx = x;
                for (name, hit) in r {
                    let ow = p.width_k(name, 10.5 * s, mono) / s + 14.0;
                    let hot = st.gal.mr.to(mid("ah", k), (hov == Some(*hit)) as u8 as f32, 160.0, EFFECT);
                    let sel = st.gal.mr.to(mid("as", k), (k == on) as u8 as f32, 200.0, EFFECT);
                    ground(pm, t, rx, ry, ow, 26.0, 8.0, sel, hot, s);
                    words(p, pm, name, rx + ow / 2.0, ry + 13.0, ow, 10.5, mono, fade(draw::lerp(t.sub, t.text, sel.max(hot)), a), s);
                    hits.push((rx, ry, ow, 26.0, *hit));
                    rx += ow + 4.0; k += 1;
                }
                ry += 30.0;
            }
        }
        y += aim_h;
    }
    if show[5] {
        let (a, d) = next();
        let since = if st.is_fav(idx) { crate::wallinfo::starred_since(&path.to_string_lossy()).map(crate::wallinfo::day) } else { None };
        let e = p.text_k(pm, labels[5], x * s, (y + d) * s, 10.5 * s, fade(t.sub, a), 0) / s;
        let fx = (e + 8.0).max(vx);
        let q = p.fit(&since.unwrap_or_else(|| "—".into()), 10.5 * s, mono, (x + iw - fx) * s);
        p.text_k(pm, &q, fx * s, (y + d) * s, 10.5 * s, fade(t.text, a), mono);
        y += 19.0;
    }
    if palette {
        y -= 3.0; rule(pm, y); y += 13.0;
        let (a, _) = next();
        p.text_k(pm, &crate::i18n::tr("Palette").to_uppercase(), x * s, y * s, 9.5 * s, fade(t.sub, a), 5);
        y += 19.0;
        let cell = iw / 4.0;
        for i in 0..4 {
            let (a, d) = next();
            let (cx, cy) = (x + i as f32 * cell, y + d);
            match info.map(|q| q.pal[i]) {
                Some(c) => {
                    Painter::outlined_plain(pm, cx * s, (cy - 7.0) * s, 14.0 * s, 14.0 * s, 7.0 * s, draw::c(c[0], c[1], c[2], (255.0 * a) as u8), s.max(1.0), fade(t.text, 0.18 * a));
                    let q = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                    let px = 9.5f32.min(9.5 * (cell - 5.0) / (p.width_k(&q, 9.5 * s, mono) / s).max(1.0));
                    p.text_k(pm, &q, cx * s, (cy + 15.0) * s, px * s, fade(t.text, a * 0.85), mono);
                }
                None => Painter::pill_plain(pm, cx * s, (cy - 7.0) * s, 14.0 * s, 14.0 * s, 7.0 * s, fade(t.text, 0.08 * a)),
            }
        }
    }
}

/// a card's corner in this style: cut straight (Cyberpunk) or round, and how far
fn chamfer(look: &draw::Look, r: f32, w: f32, h: f32, s: f32) -> (bool, f32) { if look.chamfer && r > 1.5 { (true, (w.min(h) * 0.24).clamp(4.0, 18.0 * s).min(r * 1.4)) } else { (false, r) } }
/// how far in from a card's two sides the middle of a round badge of `b` goes: 10 from them, or
/// further in where a very round corner would run through it
fn badge_at(b: f32, r: f32, cut: bool, s: f32) -> f32 { let r = r / s; let round = if cut { 0.0 } else { r - (r - 5.0 - b) * std::f32::consts::FRAC_1_SQRT_2 }; (b + 10.0).max(round) * s }

/// a badge's picture, made once: "check", "star", "starred", "LIVE", "GIF"
fn badge(p: &mut Painter, t: &Tones, kept: &mut std::collections::HashMap<String, Pixmap>, what: &str, s: f32) -> String {
    let key = format!("{what} {s} {} {:?} {:?}", p.colors.text_hex, t.accent.to_color_u8(), t.frame.to_color_u8());
    if kept.contains_key(&key) { return key; }
    if kept.len() > 24 { kept.clear(); }
    let label = matches!(what, "LIVE" | "GIF");
    let (w, h) = if label { (p.width_k(what, 9.0 * s, 5) / s + 24.0, 18.0) } else if what == "check" { (22.0, 22.0) } else { (26.0, 26.0) };
    if let Some(mut px) = Pixmap::new((w * s).ceil() as u32, (h * s).ceil() as u32) {
        let mut pm = px.as_mut();
        let solid = |c: Color| { let mut c = c; c.set_alpha(1.0); c };
        match what {
            "check" => { Painter::pill_plain(&mut pm, 0.0, 0.0, w * s, h * s, h / 2.0 * s, t.accent); crate::cc::glyph_f(p, &mut pm, "check", w / 2.0, h / 2.0, 14.0, t.on_accent, s, false); }
            "star" | "starred" => { Painter::pill_plain(&mut pm, 0.0, 0.0, w * s, h * s, h / 2.0 * s, fade(solid(t.frame), 0.8)); crate::cc::glyph_f(p, &mut pm, "star", w / 2.0, h / 2.0, 15.0, if what == "starred" { t.accent } else { t.text }, s, what == "starred"); }
            _ => {
                Painter::pill_plain(&mut pm, 0.0, 0.0, w * s, h * s, h / 2.0 * s, draw::c(0, 0, 0, 140));
                Painter::pill_plain(&mut pm, 8.0 * s, (h / 2.0 - 3.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, draw::c(0xff, 0x5a, 0x6e, 255));
                p.text_k(&mut pm, what, 17.0 * s, h / 2.0 * s, 9.0 * s, Color::WHITE, 5);
            }
        }
        kept.insert(key.clone(), px);
    }
    key
}

/// the cards and the strip under them
#[allow(clippy::too_many_arguments)]
pub(super) fn stage(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, l: &Lay, s: f32, hits: &mut Hits, want: &mut Vec<usize>) {
    let shown = st.sync();
    let n = shown.len();
    st.gal.places.clear();
    if n == 0 { nothing(p, pm, t, st, (l.x, l.y, l.w, l.h), s); st.thumbs.clear(); st.gal.leave = None; return; }
    let (sw, sh) = (l.w, l.stage_h);
    let ch = card_h(sw, sh);
    let look = draw::look();
    let kind = st.gal.view;
    let geo = |d: f32| if kind == View::Classic { classic(d, ch) } else { gallery(d, ch) };
    let limit = if kind == View::Classic { 3.2 } else { 2.6 };
    st.pitch = if kind == View::Classic { let i = ch * 0.84 * 0.74; i * 0.75 + i * 0.48 * 1.34 } else { ch * 0.74 * 1.96 + 40.0 };
    let at = st.gal.at.now();
    let now_on = at.round().clamp(0.0, n as f32 - 1.0) as usize;
    let goal = st.sel[st.tab].min(n - 1);
    // (the pictures: the one it's going to first, its neighbours, the rest in view; large for the
    // ones near the middle, at the size they're shown)
    let cwpx = ((ch * 16.0 / 9.0 * s).round() as u32, (ch * s).round() as u32);
    big_size(cwpx);
    let mut keep: std::collections::HashSet<usize> = Default::default();
    for d in [0i64, 1, -1, 2, -2, 3, -3] {
        for from in [goal, now_on] {
            let i = from as i64 + d;
            if i < 0 || i >= n as i64 { continue; }
            let k = shown[i as usize];
            keep.insert(k);
            if d.abs() <= 2 { keep.insert(k | BIG_KEY); if !st.thumbs.contains_key(&(k | BIG_KEY)) && !want.contains(&(k | BIG_KEY)) { want.push(k | BIG_KEY); } }
        }
    }
    let clip = [((l.x - 2.0) * s) as i32, (l.y * s) as i32, ((l.x + sw + 2.0) * s).ceil() as i32, ((l.y + sh) * s).ceil() as i32];
    let (mx, my) = (l.x + sw / 2.0, l.y + sh / 2.0);
    hits.push((l.x, l.y, sw, sh, Hit::Stage));
    // one folding away: the ones after it wait where they were, and close in as it goes
    let gone = st.gal.leave.map(|(i, at, when)| (i, at, part(when, 0.0, 220.0, IN_QUAD), over(when, 0.0, 220.0)));
    if gone.is_some_and(|g| g.3) { st.gal.leave = None; }
    let gone = gone.filter(|g| !g.3);
    // (the farthest first, the middle one last, over them)
    let mut order: Vec<(f32, usize, f32)> = Vec::new();
    let (a, b) = ((at - limit - 1.0).floor().max(0.0) as usize, ((at + limit + 1.0).ceil() as usize).min(n - 1));
    for i in a..=b { let push = gone.map_or(0.0, |g| if i as f32 >= g.1 { 1.0 - g.2 } else { 0.0 }); order.push((i as f32 + push - at, shown[i], 1.0)); }
    if let Some((i, g, k, _)) = gone { order.push((g - at, i, 1.0 - k)); }
    order.retain(|o| o.0.abs() < limit);
    order.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let lean = st.gal.skew.now();
    let (from, first) = st.gal.reveal;
    let shadows = crate::settings::current()["theme"]["shadow"]["on"].as_bool() != Some(false);
    let play = st.preview.as_ref().map(|q| q.0);
    if st.gal.veil.map(|v| v.0) != play { st.gal.veil = play.map(|i| (i, Instant::now())); }
    let mut moves = st.gal.at.moving() || st.gal.skew.moving() || st.gal.leave.is_some();
    for (d, idx, left) in order {
        let (gx, mut g) = geo(d);
        // (coming in one after another from the middle one)
        let delay = ((d + at - first).abs() * 30.0).min(240.0);
        let k = if draw::reduced_motion() { 1.0 } else { part(from, delay, 250.0, draw::OUT_CUBIC) };
        if k < 1.0 { moves = true; }
        g.op *= k * left;
        if g.op <= 0.004 { continue; }
        let z = (0.97 + 0.03 * k) * (0.6 + 0.4 * left);
        g.lean += (lean * 15f32).to_radians().tan();
        g.sy = 1.0 + lean.abs() * 0.03;
        let (mut wpx, mut hpx) = (g.w * s, g.h * s);
        let (mut x, mut y) = ((mx + gx) * s, my * s);
        if g.rot == 0.0 && g.lean == 0.0 && z == 1.0 && g.sy == 1.0 {
            // (straight: on whole pixels, its picture copied as it is)
            (wpx, hpx) = (wpx.round(), hpx.round());
            (x, y) = ((x - wpx / 2.0).round() + wpx / 2.0, (y - hpx / 2.0).round() + hpx / 2.0);
        }
        let m = Aff::of(x, y, &g, z);
        let near = 1.0 - smooth(d.abs());
        // its picture: the large one, or the strip's till that's there; it comes in softly
        let big = st.thumbs.get(&(idx | BIG_KEY)).and_then(Option::as_ref);
        let pic = big.or_else(|| st.thumbs.get(&idx).and_then(Option::as_ref));
        let come = match pic { Some(_) => { let t0 = *st.gal.came.entry(idx).or_insert_with(Instant::now); let k = part(t0, 0.0, 200.0, draw::OUT_CUBIC); if k < 1.0 { moves = true; } k } None => 0.0 };
        let current = cx.current == Some(st.list[idx].to_string_lossy().as_ref());
        let r = draw::corner_now(g.r * s, wpx, hpx);
        let (cut, r) = chamfer(&look, r, wpx, hpx, s);
        if shadows && d.abs() < 1.7 { lay_shadow(pm, clip, &m, wpx, hpx, 40.0 * s, 16.0 * s, if cx.dark { 0.5 } else { 0.26 } * g.op, (g.op > 0.995).then_some(r)); }
        let ring = draw::lerp(fade(t.text, 0.12), if current { t.accent } else { fade(t.accent, 0.6) }, near);
        let ring = if current && near < 1.0 { draw::lerp(fade(t.accent, 0.7), t.accent, near) } else { ring };
        lay_card(pm, clip, &m, wpx, hpx, &Look { pic, under: t.container, come, dim: g.dim, op: g.op, r, cut, ring: Some(((1.5 + 0.5 * near) * s, ring)) });
        // (its video playing in it, coming in over its still)
        if let Some((_, pv)) = st.preview.as_ref().filter(|q| q.0 == idx) {
            let k = st.gal.veil.map_or(1.0, |v| part(v.1, 0.0, 200.0, EFFECT));
            if k < 1.0 { moves = true; }
            lay_card(pm, clip, &m, wpx, hpx, &Look { pic: Some(pv), under: t.container, come: 1.0, dim: g.dim, op: g.op * k, r, cut, ring: Some(((1.5 + 0.5 * near) * s, ring)) });
        }
        let live = moving(&st.list[idx]);
        if pic.is_none() {
            // (nothing to show yet, or it can't be read: said in the middle one)
            let bad = st.thumbs.get(&(idx | BIG_KEY)).is_some_and(|q| q.is_none());
            // (a video has no still yet, or none can be made of it: only ffmpeg can (#77))
            let needs = bad && crate::ff::needed_for(&st.list[idx]);
            let bad = needs || (bad && !live);
            if near > 0.6 { crate::cc::glyph_f(p, pm, if live { "movie" } else if bad { "broken_image" } else { "image" }, x / s, y / s - if bad { 10.0 } else { 0.0 }, 34.0, fade(t.faint, g.op), s, false);
                if bad { let why = if needs { crate::i18n::trf("Needs {}", &[&"ffmpeg"]) } else { "Can't show this picture".to_string() }; words(p, pm, &why, x / s, y / s + 22.0, g.w - 20.0, 11.0, 0, fade(t.faint, g.op), s); } }
        }
        let pop = st.gal.pop.filter(|q| q.0 == idx);
        let bounce = |badge: bool| pop.filter(|q| q.1 == badge && !over(q.2, 0.0, 360.0)).map_or(1.0, |q| { let k = (since(q.2) / draw::ms(360.0).max(0.001)).clamp(0.0, 1.0); if badge { draw::curve(POP, k) } else { 1.0 + 0.42 * (k * std::f32::consts::PI).sin() * (1.0 - k * 0.3) } });
        if pop.is_some_and(|q| !over(q.2, 0.0, 360.0)) { moves = true; }
        if current {
            let key = badge(p, t, &mut st.gal.sprites, "check", s);
            if let Some(b) = st.gal.sprites.get(&key) { lay_badge(pm, clip, &m, -wpx / 2.0 + badge_at(11.0, r, cut, s), -hpx / 2.0 + badge_at(11.0, r, cut, s), bounce(true), b, g.op, g.dim); }
        }
        if live {
            let gif = st.list[idx].extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
            let key = badge(p, t, &mut st.gal.sprites, if gif { "GIF" } else { "LIVE" }, s);
            if let Some(b) = st.gal.sprites.get(&key) { let (bw, bh) = (b.width() as f32 / 2.0, b.height() as f32 / 2.0); if wpx > bw * 3.0 { lay_badge(pm, clip, &m, -wpx / 2.0 + badge_at(9.0, r, cut, s) - 9.0 * s + bw, hpx / 2.0 - badge_at(9.0, r, cut, s) + 9.0 * s - bh, 1.0, b, g.op, g.dim); } }
        }
        let (bx, by, ex, ey) = m.bounds(wpx / 2.0, hpx / 2.0);
        let i = (d + at).round() as i64;
        if left >= 1.0 && k > 0.5 { hits.push(((bx / s).max(l.x), by / s, (ex / s).min(l.x + sw) - (bx / s).max(l.x), (ey - by) / s, if i == goal as i64 { Hit::Card(idx) } else { Hit::Step(i - goal as i64) })); }
        if near > 0.5 && left >= 1.0 {
            // (the star, on the middle one)
            let hot = st.gal.ms.to(mid("star", 0), (st.hover == Some(Hit::Star(idx))) as u8 as f32, 160.0, EFFECT);
            let down = st.gal.ms.to(mid("star", 1), (st.gal.press == Some(Hit::Star(idx))) as u8 as f32, 100.0, EFFECT);
            let key = badge(p, t, &mut st.gal.sprites, if st.gal.favs.contains(&idx) { "starred" } else { "star" }, s);
            let (u, v) = (wpx / 2.0 - badge_at(13.0, r, cut, s), -hpx / 2.0 + badge_at(13.0, r, cut, s));
            if let Some(b) = st.gal.sprites.get(&key) { lay_badge(pm, clip, &m, u, v, (1.0 + 0.15 * hot) * (1.0 - 0.2 * down) * bounce(false), b, g.op * ((near - 0.5) * 2.0), g.dim); }
            let (q, w) = m.at(u, v);
            if i == goal as i64 { hits.push((q / s - 16.0, w / s - 16.0, 32.0, 32.0, Hit::Star(idx))); }
        }
        st.gal.places.insert(idx, (g, x / s, y / s));
    }
    if st.gal.ms.moving { moves = true; }
    // (what the keys and the pointer do here)
    if sh - ch > 60.0 && st.gal.toast.is_none() {
        let tip = if st.gal.desk { "Browse to try them on the desktop · Enter or Apply keeps one" } else { "Drag, scroll or use the arrows · Enter or Apply puts it on" };
        words(p, pm, tip, mx, l.y + sh - 16.0, sw - 24.0, 10.0, 0, fade(t.sub, 0.85), s);
    }

    // ── the strip ──
    let (tw, th) = l.thumb;
    let step = tw + 8.0;
    let all = n as f32 * step - 8.0;
    let max = (all - sw).max(0.0);
    let to = if all <= sw { -(sw - all) / 2.0 } else { (goal as f32 * step + tw / 2.0 - sw / 2.0).clamp(0.0, max) };
    if st.gal.film.goal().is_nan() { st.gal.film = Tween::at(to); } else { st.gal.film.go(to, draw::ms(420.0), QUINT); }
    if st.gal.film.moving() { moves = true; }
    let off = st.gal.film.now();
    let fy = l.y + sh + (l.film_h - th) - 6.0;
    let fclip = [(l.x * s) as i32, ((l.y + sh) * s) as i32, ((l.x + sw) * s).ceil() as i32, ((l.y + l.h) * s).ceil() as i32];
    let (a, b) = (((off / step).floor().max(0.0)) as usize, ((((off + sw) / step).ceil().max(0.0)) as usize).min(n));
    let (tpw, tph) = ((tw * s).round() as u32, (th * s).round() as u32);
    // (the ones by the middle first, then outwards: they're asked for in this order)
    let mut asks: Vec<usize> = (a.saturating_sub(3)..(b + 3).min(n)).collect();
    asks.sort_by_key(|i| i.abs_diff(goal));
    for i in asks { let k = shown[i]; keep.insert(k); let made = st.gal.films.get(&k).is_some_and(|f| f.0 >> 1 == tpw as u64 && f.0 & 1 == 1); if !made && !st.thumbs.contains_key(&k) { want.push(k); } }
    if all > sw { hits.push((l.x, l.y + sh, sw, l.film_h, Hit::FilmBar)); }
    for i in a..b {
        let idx = shown[i];
        let push = gone.map_or(0.0, |g| if i as f32 >= g.1 { 1.0 - g.2 } else { 0.0 });
        let x = l.x + (i as f32 + push) * step - off;
        let near = (1.0 - (i as f32 - at).abs()).clamp(0.0, 1.0);
        let hit = Hit::Film(i);
        let hot = if st.hover == Some(hit) || near < 1.0 { st.gal.ms.to(mid("film", i), (st.hover == Some(hit)) as u8 as f32, 160.0, EFFECT) } else { 0.0 };
        let y = fy - 3.0 * near - 2.0 * hot * (1.0 - near);
        let k = if draw::reduced_motion() { 1.0 } else { part(from, ((i as f32 - first).abs() * 30.0).min(240.0), 250.0, draw::OUT_CUBIC) };
        // (its small picture made once, the middling of the larger one; the middle card's own does too)
        let larger = [idx, idx | BIG_KEY].into_iter().find_map(|k| st.thumbs.get(&k).and_then(Option::as_ref));
        let has = larger.is_some();
        let stamp = (tpw as u64) << 1 | has as u64;
        if st.gal.films.get(&idx).is_none_or(|f| f.0 != stamp && has) { if let Some(px) = larger.and_then(|q| shrink(q, tpw, tph)) { st.gal.films.insert(idx, (stamp, px)); } }
        let pic = st.gal.films.get(&idx).map(|f| &f.1);
        let come = match pic { Some(_) => { let t0 = *st.gal.came.entry(idx).or_insert_with(Instant::now); let k = part(t0, 0.0, 200.0, draw::OUT_CUBIC); if k < 1.0 { moves = true; } k } None => 0.0 };
        let (wpx, hpx) = (tpw as f32, tph as f32);
        let (cx_, cy_) = ((x * s).round() + wpx / 2.0, (y * s).round() + hpx / 2.0);
        let m = Aff { x: cx_, y: cy_, a: 1.0, b: 0.0, c: 0.0, d: 1.0 };
        let (cut, r) = chamfer(&look, draw::corner_now(9.0 * s, wpx, hpx), wpx, hpx, s);
        let current = cx.current == Some(st.list[idx].to_string_lossy().as_ref());
        let ring = if near > 0.0 { Some((2.0 * s, fade(t.accent, near))) } else if current { Some((1.5 * s, fade(t.accent, 0.55))) } else { None };
        lay_card(pm, fclip, &m, wpx, hpx, &Look { pic, under: t.container, come, dim: 0.86 + 0.14 * near.max(hot), op: k, r, cut, ring });
        if moving(&st.list[idx]) && k > 0.9 { crate::cc::glyph_f(p, pm, "movie", x + tw - 12.0, y + th - 11.0, 12.0, fade(Color::WHITE, 0.9), s, true); }
        let hx = x.max(l.x);
        let hw = (x + tw).min(l.x + sw) - hx;
        if hw > 2.0 { hits.push((hx, fy - 4.0, hw, th + 8.0, hit)); }
    }
    if st.gal.ms.moving { moves = true; }
    // (what's far from view let go)
    let lo = goal.min(now_on).saturating_sub(40);
    let hi = (goal.max(now_on) + 40).min(n);
    let near: std::collections::HashSet<usize> = shown[lo..hi].iter().copied().collect();
    st.thumbs.retain(|k, v| if *k >= BIG_KEY { keep.contains(k) } else { v.is_none() || keep.contains(k) });
    st.gal.films.retain(|k, _| near.contains(k));
    st.gal.came.retain(|k, _| near.contains(k));
    st.tiles.clear(); st.overlays.clear();
    st.gal.moving |= moves;
}

/// nothing to show: why, and what to do about it
fn nothing(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &State, (x, y, w, h): (f32, f32, f32, f32), s: f32) {
    let g = &st.gal;
    let quiet = crate::wallinfo::progress().is_some();
    let (icon, title, sub) = if let Some(q) = g.search.as_ref().filter(|q| !q.trim().is_empty()) { ("search", crate::i18n::trf("Nothing called “{}”", &[&q.trim()]), "Try a shorter word, or another tab.") }
        else if g.hue.is_some() && quiet { ("palette", crate::i18n::tr("Looking for that colour…").to_string(), "Your wallpapers' colours are being read. They show up here as they're found.") }
        else if g.hue.is_some() { ("palette", crate::i18n::tr("None in that colour").to_string(), "Pick another colour, or the same one again to see them all.") }
        else if g.filter == Filter::History { ("history", crate::i18n::tr("Nothing here yet").to_string(), "Wallpapers you've had on show up here, the latest first.") }
        else { match (st.tab, g.filter) {
            (2, Filter::Video) => ("movie", crate::i18n::tr("No live favourites").to_string(), "Star a live wallpaper and it shows up here."),
            (1, Filter::All) => ("animated_images", crate::i18n::tr("No live wallpapers yet").to_string(), "Add a video (mp4, webm, mkv, mov) or a GIF and it plays behind your windows, or get some from Wallpaper Engine: the video wallpapers you subscribe to in Steam show up here by themselves."),
            (2, _) | (_, Filter::Favs) => ("star", crate::i18n::tr("No favourites yet").to_string(), "Star a wallpaper (the star in a card's corner, or S on the one you're on) and it shows up here. The playlist can play just your favourites too."),
            _ => ("wallpaper", crate::i18n::tr("No pictures yet").to_string(), "Put pictures in your wallpapers folder (Settings → Wallpaper) and they show up here."),
        } };
    let (cx, cy) = (x + w / 2.0, y + h / 2.0 - 40.0);
    crate::cc::glyph_f(p, pm, icon, cx, cy, 44.0, t.faint, s, false);
    words(p, pm, &title, cx, cy + 44.0, w - 24.0, 15.0, 5, t.text, s);
    let lines = crate::prefs::wrap(p, sub, 12.0 * s, (w - 40.0).min(460.0) * s, 5);
    for (k, q) in lines.iter().enumerate() { words(p, pm, q, cx, cy + 70.0 + k as f32 * 17.0, w, 12.0, 0, t.sub, s); }
}
/// the grid with nothing in it says the same
#[allow(clippy::too_many_arguments)]
pub(super) fn grid_empty(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &State, x: f32, w: f32, h: f32, s: f32) { nothing(p, pm, t, st, (x, 0.0, w, h), s); }

/// a grid's card noted where it is, for what grows out of it
pub(super) fn place(st: &mut State, idx: usize, x: f32, y: f32, w: f32, h: f32) { st.gal.places.insert(idx, (Geo { w, h, rot: 0.0, lean: 0.0, sy: 1.0, dim: 1.0, op: 1.0, r: 16.0 }, x + w / 2.0, y + h / 2.0)); }

/// over everything: the card growing over the picker as it's put on, and the note of where it went
#[allow(clippy::too_many_arguments)]
pub(super) fn over_all(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, wl: f32, hl: f32, s: f32) {
    if let Some(f) = &st.gal.flip {
        let pic = st.thumbs.get(&(f.idx | BIG_KEY)).and_then(Option::as_ref).or_else(|| st.thumbs.get(&f.idx).and_then(Option::as_ref));
        if over(f.at, 420.0, 240.0) || pic.is_none() { st.gal.flip = None; }
        else {
            let k = part(f.at, 0.0, 420.0, draw::SPRINGY);
            let out = part(f.at, 420.0, 240.0, draw::OUT_CUBIC) * over(f.at, 0.0, 420.0) as u8 as f32;
            let g = Geo { w: mix(f.from.w, wl, k).min(wl), h: mix(f.from.h, hl, k).min(hl), rot: f.from.rot * (1.0 - k), lean: f.from.lean * (1.0 - k), sy: 1.0, dim: 1.0, op: 1.0 - out, r: 0.0 };
            let (cx, cy) = (mix(f.cx, wl / 2.0, k.min(1.0)), mix(f.cy, hl / 2.0, k.min(1.0)));
            let (w, h) = (g.w * s, g.h * s);
            // (its corner on the way to the picker's own, which it never leaves)
            let end = draw::corner_now(24.0 * s, wl * s, hl * s);
            let r = mix(draw::corner_now(16.0 * s, f.from.w * s, f.from.h * s), end, k.clamp(0.0, 1.0));
            let m = Aff::of(cx * s, cy * s, &g, 1.0);
            lay_card(pm, [0, 0, i32::MAX, i32::MAX], &m, w, h, &Look { pic, under: t.container, come: 1.0, dim: 1.0, op: g.op, r, cut: draw::look().chamfer, ring: None });
            st.gal.moving = true;
        }
    }
    if let Some((text, when)) = &st.gal.toast {
        const STAY: f32 = 1.9;
        let e = since(*when);
        let (a_in, a_out) = (draw::ms(200.0), draw::ms(200.0));
        if e >= STAY { st.gal.toast = None; return; }
        let a = if a_in <= 0.0 { 1.0 } else { (e / a_in).min(1.0).min(((STAY - e) / a_out).clamp(0.0, 1.0)) };
        let dy = (1.0 - part(*when, 0.0, 240.0, draw::OUT_CUBIC)) * draw::travel(8.0);
        let text = p.fit(text, 11.0 * s, 0, (wl - 120.0) * s);
        let tw = p.width_k(&text, 11.0 * s, 0) / s;
        let (w, h) = (tw + 50.0, 34.0);
        let (x, y) = ((l.x + l.w / 2.0 - w / 2.0).clamp(12.0, (wl - w - 12.0).max(12.0)), hl - 70.0 - h - 34.0 + dy);
        let mut ground = t.high; ground.set_alpha(a);
        Painter::outlined_plain(pm, x * s, y * s, w * s, h * s, 12.0 * s, ground, s.max(1.0), fade(if t.ow > 0.0 { t.oc } else { t.text }, if t.ow > 0.0 { a } else { 0.14 * a }));
        crate::cc::glyph_f(p, pm, "check", x + 20.0, y + h / 2.0, 15.0, fade(t.accent, a), s, false);
        p.text_k(pm, &text, (x + 34.0) * s, (y + h / 2.0) * s, 11.0 * s, fade(t.text, a), 0);
        if a < 1.0 || dy > 0.05 { st.gal.moving = true; }
        // (then left alone till it's time for it to go)
        else { let ms = (((STAY - e) - a_out) * 1000.0).max(1.0) as u64; st.gal.again = Some(st.gal.again.unwrap_or(ms).min(ms)); }
    }
}

/// what moves in the header or the rail starts to be counted
pub(super) fn begin(st: &mut State) { let g = &mut st.gal; g.mc.begin(); g.mr.begin(); g.ms.begin(); g.moving = false; g.again = None; }
pub(super) fn chrome_moves(st: &State) -> bool { st.gal.mc.moving }
pub(super) fn rail_moves(st: &State) -> bool { st.gal.mr.moving }
/// the cards come in anew (the picker just opened)
pub fn enter(st: &mut State) { let at = st.gal.at.goal(); st.gal.reveal = (Instant::now(), at); }

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &[usize]) -> std::collections::HashSet<usize> { v.iter().copied().collect() }

    #[test]
    fn filters_go_together() {
        let l: Vec<PathBuf> = ["/w/Alps.jpg", "/w/beach.png", "/w/Live/city.mp4", "/w/Live/alpaca.gif", "/w/dunes.jpg"].iter().map(PathBuf::from).collect();
        let favs = set(&[1, 2, 4]);
        let past = vec!["/w/dunes.jpg".to_string(), "/w/Live/city.mp4".into(), "/w/Alps.jpg".into(), "/gone.jpg".into()];
        let f = |tab, k, hue: Option<&std::collections::HashSet<usize>>, q| pick(&l, tab, k, &favs, &past, hue, q);
        assert_eq!(f(0, Filter::All, None, ""), [0, 1, 4]);
        assert_eq!(f(1, Filter::All, None, ""), [2, 3]);
        assert_eq!(f(2, Filter::All, None, ""), [1, 2, 4]);
        assert_eq!(f(0, Filter::Favs, None, ""), [1, 4]);
        // (the latest first)
        assert_eq!(f(0, Filter::History, None, ""), [4, 0]);
        assert_eq!(f(2, Filter::History, None, ""), [4, 2]);
        assert_eq!(f(2, Filter::Video, None, ""), [2]);
        assert_eq!(f(0, Filter::All, Some(&set(&[0, 2])), ""), [0]);
        assert_eq!(f(0, Filter::All, None, " ALP "), [0]);
        assert_eq!(f(1, Filter::All, None, "alp"), [3]);
        assert!(f(0, Filter::All, None, "zzz").is_empty());
        // (its name, not what kind of file it is)
        assert!(f(0, Filter::All, None, "jpg").is_empty());
    }

    #[test]
    fn the_middle_card_is_whole_and_the_others_give_way() {
        for geo in [gallery, classic] {
            let (x, g) = geo(0.0, 300.0);
            assert_eq!((x, g.rot, g.dim, g.op), (0.0, 0.0, 1.0, 1.0));
            assert!((g.h - 300.0).abs() < 0.01);
            // (one after another outwards, the same on both sides)
            let mut last = 0.0;
            for i in 1..30 { let d = i as f32 / 10.0; let (r, a) = geo(d, 300.0); let (l, b) = geo(-d, 300.0); assert!(r > last && (r + l).abs() < 0.01 && a.w == b.w && a.rot == -b.rot, "{d}"); last = r; }
            assert!(geo(2.7, 300.0).1.op < 0.01);
        }
        let g = gallery(1.0, 300.0).1;
        assert!((g.w - 222.0).abs() < 0.01 && (g.h - 252.0).abs() < 0.01 && (g.rot.to_degrees() - 15.0).abs() < 0.01 && (g.dim - 0.55).abs() < 0.01);
        assert!((gallery(0.0, 300.0).1.w - 533.33).abs() < 0.01);
    }

    #[test]
    fn a_badge_stays_inside_its_card_s_corner() {
        assert_eq!(badge_at(13.0, 14.0, false, 1.0), 23.0);
        assert_eq!(badge_at(13.0, 30.0, true, 1.0), 23.0);
        for r in [30.0f32, 44.0, 60.0, 90.0] { let c = badge_at(13.0, r, false, 1.0); assert!((r - c).max(0.0) * 2f32.sqrt() + 13.0 <= r - 4.0, "{r}: {c}"); }
    }

    #[test]
    fn a_throw_lands_on_a_card_that_is_there() {
        assert_eq!(landing(3.2, 0.0, 10), 3);
        assert_eq!(landing(3.2, 0.005, 10), 4);
        assert_eq!(landing(3.2, -0.05, 10), 0);
        assert_eq!(landing(8.0, 0.5, 10), 9);
        assert_eq!(landing(0.0, 0.0, 0), 0);
        assert_eq!((rubber(-1.0, 9.0), rubber(4.5, 9.0)), (-0.34, 4.5));
        assert!((rubber(10.0, 9.0) - 9.34).abs() < 0.001);
    }

    #[test]
    fn everything_has_a_place_on_any_screen() {
        for (w, h) in [(600.0, 420.0), (720.0, 500.0), (944.0, 668.0), (1200.0, 620.0), (1286.0, 668.0), (1560.0, 860.0)] {
            for edge in [12.0, 24.0] {
                let l = lay(w, h, edge);
                assert!(l.w > 300.0 && l.stage_h > 120.0 && l.h > 200.0, "{w}x{h}: {l:?}");
                assert!((l.x + l.w - (w - edge)).abs() < 0.01 && (l.y + l.h - (h - edge)).abs() < 0.01);
                let ch = card_h(l.w, l.stage_h);
                assert!(ch * 1.04 < l.stage_h && ch * 16.0 / 9.0 < l.w, "{w}x{h}: {ch} in {l:?}");
            }
        }
    }

    #[test]
    fn views_are_kept_by_name() {
        for v in [View::Gallery, View::Classic, View::Grid] { assert_eq!(View::of(Some(v.name())), v); }
        // (the coverflow of before, or nothing set: the gallery)
        assert_eq!((View::of(Some("flow")), View::of(None)), (View::Gallery, View::Gallery));
    }

    fn plain(w: u32, h: u32, c: [u8; 4]) -> Pixmap { let mut p = Pixmap::new(w, h).unwrap(); for x in p.data_mut().chunks_exact_mut(4) { x.copy_from_slice(&c); } p }

    #[test]
    fn a_straight_card_is_its_picture_and_nothing_outside_it() {
        let mut pic = Pixmap::new(40, 20).unwrap();
        for (i, x) in pic.data_mut().chunks_exact_mut(4).enumerate() { x.copy_from_slice(&[(i % 40) as u8 * 5, (i / 40) as u8 * 9, 77, 255]); }
        let mut out = plain(60, 40, [1, 2, 3, 255]);
        let m = Aff { x: 30.0, y: 20.0, a: 1.0, b: 0.0, c: 0.0, d: 1.0 };
        lay_card(&mut out.as_mut(), [0, 0, 60, 40], &m, 40.0, 20.0, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: 1.0, op: 1.0, r: 0.0, cut: false, ring: None });
        for y in 0..40usize { for x in 0..60usize {
            let got = &out.data()[(y * 60 + x) * 4..][..4];
            if (10..50).contains(&x) && (10..30).contains(&y) { for c in 0..4 { assert!(got[c].abs_diff(pic.data()[((y - 10) * 40 + x - 10) * 4 + c]) <= 1, "{x},{y}"); } } else { assert_eq!(got, [1, 2, 3, 255], "{x},{y}"); }
        } }
    }

    #[test]
    fn a_turned_card_stays_in_its_clip_and_its_colour() {
        let pic = plain(64, 36, [200, 100, 50, 255]);
        for (rot, lean, op) in [(0.26f32, 0.0f32, 1.0f32), (-0.26, 0.0, 0.5), (0.0, -0.35, 1.0), (0.2, 0.3, 0.7)] {
            let mut out = plain(120, 90, [0, 0, 0, 255]);
            let g = Geo { w: 64.0, h: 36.0, rot, lean, sy: 1.02, dim: 0.5, op, r: 8.0 };
            lay_card(&mut out.as_mut(), [20, 0, 100, 90], &Aff::of(60.0, 45.0, &g, 1.0), 64.0, 36.0, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: 0.5, op, r: 8.0, cut: false, ring: None });
            let px = |x: usize, y: usize| out.data()[(y * 120 + x) * 4..][..4].to_vec();
            let want = [100.0 * op, 50.0 * op, 25.0 * op];
            for c in 0..3 { assert!((px(60, 45)[c] as f32 - want[c]).abs() <= 2.0, "{rot} {lean}: {:?}", px(60, 45)); }
            assert!(out.data().chunks_exact(4).all(|p| p[3] == 255));
            for y in 0..90 { for x in (0..20).chain(100..120) { assert_eq!(px(x, y), [0, 0, 0, 255]); } }
        }
    }

    #[test]
    fn the_quick_run_is_the_careful_one() {
        // (a card all of whose picture is in range, and the same drawn at the edge of what is)
        let mut pic = Pixmap::new(90, 60).unwrap();
        for (i, x) in pic.data_mut().chunks_exact_mut(4).enumerate() { x.copy_from_slice(&[(i * 7 % 251) as u8, (i * 3 % 241) as u8, (i % 90) as u8 * 2, 255]); }
        let mut row = vec![9u8; 40 * 4];
        let (s, d) = ((3 << 16 | 0x4000, 5 << 16 | 0x9000), (70000, 41000));
        run::<true, true>(&mut row, pic.data(), 90, s, d, 200, 150);
        for i in 0..40usize {
            let (sx, sy) = (s.0 + d.0 * i as i32, s.1 + d.1 * i as i32);
            let g = |x: i32, y: i32| { let k = ((y * 90 + x) * 4) as usize; u32::from_le_bytes(pic.data()[k..k + 4].try_into().unwrap()) };
            let (x, y, kx, ky) = (sx >> 16, sy >> 16, (sx >> 8 & 255) as u32, (sy >> 8 & 255) as u32);
            let c = lerp2(u32::from_le_bytes([9; 4]), scale3(lerp2(lerp2(g(x, y), g(x + 1, y), kx), lerp2(g(x, y + 1), g(x + 1, y + 1), kx), ky), 200), 150);
            assert_eq!(row[i * 4..i * 4 + 4], c.to_le_bytes(), "{i}");
        }
    }

    /// how long a 4K screen's cards take: cargo test --release -- --ignored --nocapture cards_speed
    #[test]
    #[ignore]
    fn cards_speed() {
        let mut out = plain(3080, 1720, [20, 20, 24, 255]);
        let pic = plain(1344, 756, [200, 100, 50, 255]);
        let clip = [540, 420, 3060, 1560];
        let go = |out: &mut Pixmap, card: bool, shadow: bool| for d in [-1.6f32, 1.4, -0.6, 0.4] {
            let (x, g) = gallery(d, 378.0);
            let m = Aff::of(1800.0 + x * 2.0, 950.0, &g, 1.0);
            let (w, h) = (g.w * 2.0, g.h * 2.0);
            if shadow { lay_shadow(&mut out.as_mut(), clip, &m, w, h, 80.0, 32.0, 0.5 * g.op, (g.op > 0.995).then_some(28.0)); }
            if card { lay_card(&mut out.as_mut(), clip, &m, w, h, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: g.dim, op: g.op, r: 28.0, cut: false, ring: Some((3.0, Color::WHITE)) }); }
        };
        for (name, c, s) in [("cards", true, false), ("shadows", false, true), ("both", true, true)] {
            let mut v: Vec<f32> = (0..60).map(|_| { let t = Instant::now(); go(&mut out, c, s); since(t) * 1000.0 }).collect();
            v.sort_by(f32::total_cmp);
            println!("{name}: median {:.1} ms, worst {:.1}", v[30], v[59]);
        }
    }

    #[test]
    fn a_shadow_leaves_no_gap_round_a_card() {
        // (what's left out is under the card alone: drawn whole or not, the same shows)
        for r in [0.0f32, 14.0, 60.0] { for rot in [0.0f32, 0.2] {
            let g = Geo { w: 240.0, h: 140.0, rot, lean: 0.0, sy: 1.0, dim: 1.0, op: 1.0, r };
            let m = Aff::of(200.0, 150.0, &g, 1.0);
            let draw = |whole| {
                let mut o = plain(400, 300, [200, 200, 200, 255]);
                lay_shadow(&mut o.as_mut(), [0, 0, 400, 300], &m, 240.0, 140.0, 40.0, 16.0, 0.5, whole);
                lay_card(&mut o.as_mut(), [0, 0, 400, 300], &m, 240.0, 140.0, &Look { pic: None, under: Color::BLACK, come: 0.0, dim: 1.0, op: 1.0, r, cut: false, ring: None });
                o
            };
            let (a, b) = (draw(Some(r)), draw(None));
            let off: Vec<(usize, usize, u8)> = a.data().iter().zip(b.data()).enumerate().filter(|(_, (x, y))| x.abs_diff(**y) > 2).map(|(i, (x, y))| (i / 4 % 400, i / 1600, x.abs_diff(*y))).collect();
            assert!(off.is_empty(), "{r} {rot}: {} off, {:?}", off.len(), &off[..off.len().min(6)]);
        } }
    }

    #[test]
    fn a_small_picture_is_the_middling_of_the_large_one() {
        let s = shrink(&plain(384, 240, [10, 200, 30, 255]), 96, 54).unwrap();
        assert_eq!((s.width(), s.height()), (96, 54));
        assert!(s.data().chunks_exact(4).all(|p| p == [10, 200, 30, 255]));
    }
}
