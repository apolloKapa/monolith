//! The wallpaper picker's Gallery and Classic views (#76), after the "Galería" proposal: one card
//! large in the middle with its neighbours turned or leaning beside it, a strip of all of them
//! under it, what's known of the one in the middle in a rail on the left, and over them the
//! filters (all, favourites, history, video, a colour, a name). A part of wallpick.rs.
//!
//! The cards are drawn here, not by tiny-skia: a card turned, leaning, dimmed and half faded in
//! is one pass over its pixels, its rounded edge and ring worked out only where they are.

use crate::i18n::Caps as _;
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
pub enum Filter { All, Favs, History, Video, Engine }
const FILTERS: [(Filter, &str, &str); 5] = [(Filter::All, "All", "apps"), (Filter::Favs, "Favourites", "star"), (Filter::History, "History", "history"), (Filter::Video, "Video", "movie"), (Filter::Engine, "Wallpaper Engine", "deployed_code")];
/// the filters there are: Wallpaper Engine's only where its tab is (`engine`)
fn filters_of(engine: bool) -> &'static [(Filter, &'static str, &'static str)] { if engine { &FILTERS } else { &FILTERS[..4] } }

/// the pointer holding the cards or the strip: where it was pressed, how far it's gone
pub struct Grab { film: bool, x0: f32, x: f32, from: f32, sum: f32, v: f32, at: Instant, moved: bool, hit: Option<Hit>, pitch: f32 }


/// the rail's words: whose they are now, and whose they're turning into
#[derive(Default)]
struct Rail { of: Option<PathBuf>, to: Option<PathBuf>, at: Option<Instant>, quick: bool }

/// the cards on their way from one view, tab or filter to another: where each was and what it wore,
/// and the panes and the strip as they were
pub(super) struct Switch { from: std::collections::HashMap<usize, (Geo, f32, f32)>, worn: std::collections::HashMap<usize, Worn>, strip: Option<Strip>, was: View, at: Instant, begun: bool, pub(super) panes: Option<Rc<Sparse>> }
/// what a card has besides its picture: how dark its shadow is, its ring, its badges. Without it,
/// they were gone in one picture as the cards set off
#[derive(Clone)]
pub(super) struct Worn { shade: f32, ring: (f32, Color), badges: Vec<Badge> }
/// a badge: which, from which of the card's corners (-1, 1) and how far, how solid
#[derive(Clone)]
struct Badge { key: String, side: (f32, f32), off: (f32, f32), op: f32 }
/// the strip under the cards as it was last drawn, its pane with it (canvas px: x, y, w, h)
pub(super) struct Strip { at: [i32; 4], px: Vec<u8> }
impl Strip {
    fn of(pm: &mut PixmapMut, at: [i32; 4], old: Option<Strip>) -> Option<Strip> {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let (x0, y0, x1, y1) = (at[0].clamp(0, w), at[1].clamp(0, h), (at[0] + at[2]).clamp(0, w), (at[1] + at[3]).clamp(0, h));
        if x1 <= x0 || y1 <= y0 { return None; }
        let mut px = old.map(|o| o.px).unwrap_or_default();
        px.clear();
        for y in y0..y1 { let i = (y * w) as usize * 4; px.extend_from_slice(&pm.data_mut()[i + x0 as usize * 4..i + x1 as usize * 4]); }
        Some(Strip { at: [x0, y0, x1 - x0, y1 - y0], px })
    }
    /// it laid back where it was, so solid (`k`), what's there now under it
    fn lay(&self, pm: &mut PixmapMut, k: f32) {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let [x, y, sw, sh] = self.at;
        let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
        if k == 0 || x + sw > w || y + sh > h { return; }
        for (j, row) in self.px.chunks_exact(sw as usize * 4).enumerate() {
            let i = ((y + j as i32) * w + x) as usize * 4;
            for (o, p) in pm.data_mut()[i..i + sw as usize * 4].chunks_exact_mut(4).zip(row.chunks_exact(4)) { o.copy_from_slice(&lerp2(u32::from_le_bytes([o[0], o[1], o[2], o[3]]), u32::from_le_bytes([p[0], p[1], p[2], p[3]]), k).to_le_bytes()); }
        }
    }
}
/// how long that takes (ms), and how: off gently, then into place
const SWITCH: f32 = 460.0;
const GLIDE: [f32; 4] = [0.32, 0.0, 0.12, 1.0];
impl Switch {
    pub(super) fn k(&self) -> f32 { if self.begun { part(self.at, 0.0, SWITCH, GLIDE) } else { 0.0 } }
    fn over(&self) -> bool { self.begun && over(self.at, 0.0, SWITCH) }
    /// drawn once more. It sets off after its first picture, which takes the longest (the grid's
    /// cards are made in it): the way was well begun by then
    fn drawn(mut self, st: &mut State) -> Option<Switch> {
        if self.over() { return None; }
        if !self.begun {
            (self.begun, self.at) = (true, Instant::now());
            st.tab_k = Tween::at(0.0);
            st.tab_k.go(1.0, draw::ms(SWITCH), draw::OUT_CUBIC);
        }
        Some(self)
    }
    pub(super) fn has(&self, idx: usize) -> bool { self.from.contains_key(&idx) }
    pub(super) fn cards(&self) -> impl Iterator<Item = usize> + '_ { self.from.keys().copied() }
}
/// where the cards are (each one's shape and its middle) and what they wear
pub(super) type Places = (std::collections::HashMap<usize, (Geo, f32, f32)>, std::collections::HashMap<usize, Worn>);
/// a card so far along from `a` to `b`
fn between(a: &Geo, b: &Geo, k: f32) -> Geo {
    let m = |a: f32, b: f32| mix(a, b, k);
    Geo { w: m(a.w, b.w), h: m(a.h, b.h), rot: m(a.rot, b.rot), lean: m(a.lean, b.lean), sy: m(a.sy, b.sy), dim: m(a.dim, b.dim), op: m(a.op, b.op), r: m(a.r, b.r) }
}

pub struct Gal {
    /// with the grid's rows on surfaces of their own (wallrows.rs): what the menu's own picture was
    /// drawn from (nothing of it moving), and whether the last one was such a one, with its panes
    pub main_is: Option<(String, String)>, pub own_at: Option<(bool, Vec<[f32; 4]>)>,
    pub view: View,
    pub filter: Filter,
    /// Wallpaper Engine's button is there, as its tab is
    pub engine: bool,
    pub hue: Option<usize>,
    /// the search open with what's in it; `typing`: the keys go to it
    pub search: Option<String>,
    pub typing: bool,
    /// the one in the middle shown on the desktop too (wallpaper.browsePreview)
    pub desk: bool,
    /// what's shown now (places in the whole list), and what it was worked out from
    pub shown: Rc<Vec<usize>>,
    made_of: Option<(usize, Filter, Option<usize>, Option<String>, u64, u64, bool)>,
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
    toast: Option<(String, Instant)>,
    /// the folder being read again (the ring pressed)
    refresh: Option<Instant>,
    sprites: std::collections::HashMap<String, Pixmap>,
    /// another way of showing them was picked: each card on its way from where it was
    pub(super) switch: Option<Switch>,
    /// the parts of the picker that are new in this picture (canvas px: x, y, w, h); None: all of it
    pub fresh: Option<Vec<[i32; 4]>>,
    /// nothing but the cards, their strip and the rail was drawn anew the last time
    pub(super) calm: bool,
    /// how many cards from the middle still show (the row goes round when there are enough of them
    /// that none is on it twice)
    room: usize,
    /// where each card is on the picker now, for what grows out of it
    places: std::collections::HashMap<usize, (Geo, f32, f32)>,
    worn: std::collections::HashMap<usize, Worn>,
    strip: Option<Strip>,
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
    /// the panes as last drawn (logical): the blur behind them
    pub panes: Vec<[f32; 4]>,
    /// when it's drawn again by itself next
    look_at: Option<Instant>,
}

impl Gal {
    pub fn new(view: View, desk: bool) -> Gal {
        Gal { main_is: None, own_at: None, view, filter: Filter::All, engine: false, hue: None, search: None, typing: false, desk, shown: Rc::new(Vec::new()), made_of: None, stamp: 0, favs: Default::default(), past: Vec::new(),
            at: Tween::at(0.0), skew: Tween::at(0.0), grab: None, film: Tween::at(0.0), films: Default::default(), mc: Motion::default(), mr: Motion::default(), ms: Motion::default(), press: None,
            reveal: (Instant::now(), 0.0), came: Default::default(), leave: None, pop: None, worn: Default::default(), strip: None, rail: Rail::default(), toast: None, refresh: None, sprites: Default::default(), switch: None, fresh: None, calm: false, room: usize::MAX / 4, places: Default::default(),
            moving: false, again: None, cols: 5, tint: None, veil: None, play_asked: None, desk_asked: None, panes: Vec::new(), look_at: None }
    }
    /// the cards still coming in (the picker's opening is drawn frame by frame then)
    pub fn revealing(&self) -> bool { self.view != View::Grid && self.reveal.0.elapsed().as_secs_f32() < draw::ms(500.0) }
    /// a ring turns while what's asked for is still being read
    pub fn turning(&self) -> bool { self.refresh.is_some() || (self.hue.is_some() && crate::wallinfo::progress().is_some()) }
    /// the list is another one: what's kept by a place in it is let go
    pub(super) fn relisted(&mut self) { self.films.clear(); self.came.clear(); self.places.clear(); self.shown = Rc::new(Vec::new()); (self.leave, self.pop) = (None, None); self.switch = None; self.touch(); }
    pub(super) fn places_now(&self) -> Places { (self.places.clone(), self.worn.clone()) }
    pub(super) fn places_put(&mut self, p: &Places) { self.places.clone_from(&p.0); self.worn.clone_from(&p.1); }
    /// the cards on their way from another view (none: nothing is)
    pub(super) fn switch_cards(&self) -> impl Iterator<Item = usize> + '_ { self.switch.iter().flat_map(|w| w.cards()) }
    /// so many ms till it's to be drawn again by itself; None: nothing to wait for, or already waited for
    pub fn next_look(&mut self) -> Option<u64> {
        let ms = self.again?;
        let at = Instant::now() + std::time::Duration::from_millis(ms);
        if self.look_at.is_some_and(|t| t > Instant::now() && t <= at) { return None; }
        self.look_at = Some(at);
        Some(ms)
    }
    pub fn looked(&mut self) { self.look_at = None; }
    /// this one's small picture in the strip is of an older still
    pub(super) fn film_gone(&mut self, i: usize) { self.films.remove(&i); }
    /// how large the card at this place in the list is shown (logical)
    pub fn card_size(&self, i: usize) -> Option<(f32, f32)> { self.places.get(&i).map(|p| (p.0.w, p.0.h)) }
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

/// the places in `list` a tab, a filter, a colour and a search leave, in order. `apart`: Wallpaper
/// Engine's have their own tab, so they're not in Video too
#[allow(clippy::too_many_arguments)]
fn pick(list: &[PathBuf], tab: usize, filter: Filter, favs: &std::collections::HashSet<usize>, past: &[String], hue: Option<&std::collections::HashSet<usize>>, search: &str, apart: bool) -> Vec<usize> {
    let q = search.trim().to_lowercase();
    // (Wallpaper Engine's have a filter of their own: Video is your own videos then)
    let video = |p: &PathBuf| moving(p) && !(apart && crate::wengine::is_engine(p));
    let mut v: Vec<usize> = (0..list.len()).filter(|&k| match tab { 1 => video(&list[k]), 2 => favs.contains(&k), 3 => crate::wengine::is_engine(&list[k]), _ => !moving(&list[k]) })
        .filter(|&k| match filter { Filter::All | Filter::History => true, Filter::Favs => favs.contains(&k), Filter::Video => video(&list[k]), Filter::Engine => crate::wengine::is_engine(&list[k]) })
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
        let known = if self.gal.hue.is_some() { crate::wallinfo::colours() } else { 0 };
        let apart = self.engine_tab();
        let key = (self.tab, self.gal.filter, self.gal.hue, self.gal.search.clone(), self.gal.stamp, known, apart);
        if self.gal.made_of.as_ref() == Some(&key) { return self.gal.shown.clone(); }
        let same_view = self.gal.made_of.as_ref().is_some_and(|k| (k.0, k.1, k.2, &k.3) == (key.0, key.1, key.2, &key.3));
        let first = self.gal.made_of.is_none();
        if first || self.gal.made_of.as_ref().is_some_and(|k| k.4 != key.4) {
            let set: std::collections::HashSet<&str> = self.favs.iter().map(|x| x.as_str()).collect();
            self.gal.favs = self.list.iter().enumerate().filter(|(_, p)| set.contains(p.to_string_lossy().as_ref())).map(|(i, _)| i).collect();
        }
        let hue = self.gal.hue.map(|h| crate::wallinfo::with_hue(&self.list, h));
        let v = pick(&self.list, self.tab, self.gal.filter, &self.gal.favs, &self.gal.past, hue.as_ref(), self.gal.search.as_deref().unwrap_or(""), apart);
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
            if !first {
                // (another tab, filter or search: the ones in both go to their new places, the
                // rest leave where they were. All of them were gone at once)
                self.glide(self.gal.view);
                let long_ago = self.gal.switch.is_some().then(|| Instant::now().checked_sub(std::time::Duration::from_secs(60))).flatten();
                self.gal.reveal = (long_ago.unwrap_or_else(Instant::now), new as f32);
                if self.gal.switch.is_some() { self.tab_from = self.tab; self.tab_k = Tween::at(0.0); self.tab_k.go(1.0, draw::ms(SWITCH), draw::OUT_CUBIC); } self.scroll[tab] = 0.0; self.scroll_to[tab] = 0.0; if self.gal.view == View::Grid { self.keyed |= new > 0; } }
        }
        self.gal.shown = Rc::new(v);
        self.gal.made_of = Some(key);
        self.gal.shown.clone()
    }
    /// the wallpaper you're on (the middle one; in the grid, the one picked)
    pub fn focus(&self) -> Option<usize> { self.gal.shown.get(self.sel[self.tab]).copied() }
    pub fn staged(&self) -> bool { !self.online && self.gal.view != View::Grid }
    /// the row goes round: after the last card comes the first
    fn loops(&self) -> bool { self.staged() && self.gal.shown.len() > self.gal.room * 2 + 2 }
    /// the card `raw` places along from the first: past either end, the row turned by as many cards
    /// as it has (it looks the same), else as far as there are
    fn round_to(&mut self, raw: i64) -> usize {
        let n = self.gal.shown.len().max(1);
        if !self.loops() { return raw.clamp(0, n as i64 - 1) as usize; }
        let to = raw.rem_euclid(n as i64);
        if to != raw { self.gal.at = Tween::at(self.gal.at.now() + (to - raw) as f32); }
        to as usize
    }
    /// so many cards on (or back), round and round, or as far as there are; `glide`: over that long, evenly (an arrow held)
    pub fn step(&mut self, d: i64, glide: Option<f32>) {
        let n = self.sync().len();
        if n == 0 { return; }
        let to = self.round_to(self.sel[self.tab] as i64 + d);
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
    /// each card goes from where it is now to where it's shown next (view `was` was the one till now)
    fn glide(&mut self, was: View) {
        let g = &mut self.gal;
        g.switch = (draw::animations_on() && !draw::reduced_motion() && !self.online && !g.places.is_empty()).then(|| Switch { from: std::mem::take(&mut g.places), worn: std::mem::take(&mut g.worn), strip: g.strip.take(), was, at: Instant::now(), begun: false, panes: super::panes_now() });
    }
    /// another view, on the same wallpaper
    pub fn show_as(&mut self, v: View) {
        if v == self.gal.view { return; }
        let was = std::mem::replace(&mut self.gal.view, v);
        self.gal.grab = None;
        // (each card goes from where it is to where it's shown there, also when it was still on its way)
        self.glide(was);
        let at = self.sel[self.tab] as f32;
        self.gal.at = Tween::at(at);
        self.gal.film = Tween::at(f32::NAN);
        self.gal.reveal = (Instant::now(), at);
        if self.gal.switch.is_some() { if let Some(t) = Instant::now().checked_sub(std::time::Duration::from_secs(60)) { self.gal.reveal.0 = t; } }
        self.keyed = v == View::Grid;
        // (the grid comes in where it stands, not from a side)
        self.tab_from = self.tab;
        self.tab_k = Tween::at(0.0);
        self.tab_k.go(1.0, draw::ms(if self.gal.switch.is_some() { SWITCH } else { 250.0 }), draw::OUT_CUBIC);
    }
    /// the tab of what's installed from Wallpaper Engine is there: some is, and it isn't turned off
    pub fn engine_tab(&self) -> bool { self.list.iter().any(|p| crate::wengine::is_engine(p)) && crate::settings::current()["wallpaper"]["engineTab"].as_bool() != Some(false) }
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
    /// the one `by` places on from the one you're on, a picture (what's likely tried next)
    pub fn desk_ahead(&self, by: i64) -> Option<PathBuf> {
        if !self.gal.desk || self.online { return None; }
        let at = usize::try_from(self.sel[self.tab] as i64 + by).ok()?;
        self.gal.shown.get(at).and_then(|i| self.list.get(*i)).filter(|p| !moving(p)).cloned()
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
        let round = n > self.gal.room * 2 + 2;
        g.v = 0.72 * g.v + 0.28 * (-dx / g.pitch / dt);
        let p = g.from - (x - g.x0) / g.pitch;
        let p = if round { p } else { rubber(p, end) };
        let v = g.v;
        self.gal.at = Tween::at(p);
        self.sel[self.tab] = if round { p.round().rem_euclid(n as f32) as usize } else { p.round().clamp(0.0, end) as usize };
        self.gal.skew = Tween::at(if draw::reduced_motion() || draw::anim_speed() <= 0.0 { 0.0 } else { (v * 2600.0 / 15.0).clamp(-1.0, 1.0) });
        true
    }
    /// let go: thrown on to where it was heading, or (not moved) the click it was
    pub fn drop_grab(&mut self) -> Option<Hit> {
        let g = self.gal.grab.take()?;
        let n = self.gal.shown.len();
        if !g.moved { let at = self.gal.at.now(); let to = self.sel[self.tab] as f32; let at = if self.loops() { nearest(at, to, n) } else { at }; self.gal.at = Tween::at(at); self.gal.at.go(to, draw::ms(320.0), draw::OUT_CUBIC); return g.hit; }
        if g.film { return None; }
        // (held still a moment before it was let go: not thrown)
        let v = if since(g.at) > 0.08 || draw::reduced_motion() || draw::anim_speed() <= 0.0 { 0.0 } else { g.v };
        let to = if self.loops() { let raw = (self.gal.at.now() + v * 200.0).round() as i64; self.round_to(raw) } else { landing(self.gal.at.now(), v, n) };
        self.sel[self.tab] = to;
        let len = if self.gal.view == View::Classic { 400.0 } else { 320.0 };
        let far = (to as f32 - self.gal.at.now()).abs().sqrt().clamp(1.0, 1.8);
        self.gal.at.go(to as f32, draw::ms(len * far), draw::OUT_CUBIC);
        self.gal.skew.go(0.0, draw::ms(180.0), draw::OUT_CUBIC);
        None
    }
}

/// `at` on a row of `n` that goes round, the way to it that's nearest `to`
fn nearest(at: f32, to: f32, n: usize) -> f32 { at + ((to - at) / n.max(1) as f32).round() * n as f32 }
/// a row pulled past its first or last card gives way less and less far
fn rubber(p: f32, end: f32) -> f32 { if p < 0.0 { p * 0.34 } else if p > end { end + (p - end) * 0.34 } else { p } }
/// the card a row let go at `at`, moving at `v` cards a ms, stops on
fn landing(at: f32, v: f32, n: usize) -> usize { (at + v * 200.0).round().clamp(0.0, n.saturating_sub(1) as f32) as usize }

// ── where the cards are ──

/// a card: how big, turned (radians), leaning (its tangent), stretched, how bright, how solid, its corner
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geo { w: f32, h: f32, rot: f32, lean: f32, sy: f32, dim: f32, op: f32, r: f32 }

fn smooth(k: f32) -> f32 { let k = k.clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) }

/// the middle card's height on a stage `w` x `h`: as large as leaves the ones beside it their room
/// (the classic row's is 864 on a 1440p screen: the size its pictures' copies have)
fn card_h(kind: View, w: f32, h: f32) -> f32 {
    let (tall, wide) = if kind == View::Classic { (0.88, 0.384) } else { (0.80, 0.60 * 9.0 / 16.0) };
    (h * tall).min(w * wide).min(1300.0)
}

/// the gallery's card `t` cards from the middle: how far across from it, and how it looks
fn gallery(t: f32, ch: f32) -> (f32, Geo) {
    let a = t.abs();
    let (cw, sw, sh) = (ch * 16.0 / 9.0, ch * 0.74, ch * 0.84);
    let (half, pitch) = (cw / 2.0 + sw * 0.34, sw);
    let x = if a <= 1.0 { a * half } else { half + (a - 1.0) * pitch };
    let e = smooth(a);
    (x * t.signum(), Geo { w: mix(cw, sw, e), h: mix(ch, sh, e), rot: t.clamp(-1.0, 1.0) * 15f32.to_radians(), lean: 0.0, sy: 1.0, dim: 1.0 - a.min(1.0) * 0.45, op: 1.0, r: 14.0 })
}
/// between two of the classic row's cards
const SPLIT: f32 = 12.0;
/// how much the classic row's cards lean (its tangent)
const LEAN: f32 = -0.35;
/// the classic row's: one beside the other from end to end, all as tall, leaning; the middle one
/// wide, the others slices of their pictures
fn classic(t: f32, ch: f32) -> (f32, Geo) {
    let (cw, sw) = (ch * 1.22, ch * 0.21);
    let wide = |a: f32| mix(cw, sw, smooth(a));
    let half = (cw + sw) / 2.0 + SPLIT;
    // (the gap stays the same while they grow and shrink: each is put beside the one before it)
    fn far(a: f32, half: f32, sw: f32, wide: &impl Fn(f32) -> f32) -> f32 {
        if a <= 1.0 { a * half } else if a <= 2.0 { (a - 1.0) * half + (wide(a - 1.0) + sw) / 2.0 + SPLIT } else { let n = (a - 1.0).floor(); far(a - n, half, sw, wide) + n * (sw + SPLIT) }
    }
    let a = t.abs();
    (far(a, half, sw, &wide) * t.signum(), Geo { w: wide(a), h: ch, rot: 0.0, lean: LEAN, sy: 1.0, dim: 1.0 - a.min(1.0) * 0.34 - (a - 1.0).clamp(0.0, 4.0) * 0.05, op: 1.0, r: 16.0 })
}
/// how many cards from the middle still show some of themselves on a stage that wide
fn in_view(kind: View, ch: f32, w: f32) -> f32 {
    let geo = |t: f32| if kind == View::Classic { classic(t, ch) } else { gallery(t, ch) };
    let mut n = 1.0;
    while n < 24.0 { let (x, g) = geo(n); if x - (g.w * g.rot.cos().abs() + g.h * (g.rot.sin().abs() + g.lean.abs())) / 2.0 > w / 2.0 { break; } n += 1.0; }
    n
}

// ── the cards' pixels ──

/// a whole kept picture copied onto the canvas
pub(super) fn copy_all(pm: &mut PixmapMut, from: &Sparse) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    if from.w != w as usize || from.rows.len() != h as usize { return; }
    let mut b = Batch::default();
    b.add(Some(Job { y0: 0, y1: h, wide: w, f: Box::new(move |y, out| from.lay(y, out)) }));
    b.draw(pm);
}

/// a whole screen's picture kept without what's clear in it: of each row, from its first drawn
/// pixel to its last. (The panes cover a third of the screen at most: kept whole, three of them
/// were 15 MB each on a 1440p one, and only getting that memory was 20 ms of the picker's first
/// picture)
pub(super) struct Sparse { w: usize, rows: Vec<(u32, u32, usize)>, px: Vec<u8> }
impl Sparse {
    /// kept, in the room of the one kept before it
    pub fn of(was: Option<Sparse>, from: &[u8], w: usize) -> Sparse {
        let (mut rows, mut px) = was.map_or((Vec::new(), Vec::new()), |s| (s.rows, s.px));
        rows.clear(); px.clear();
        // (looked at 64 bytes at a time: most of it is clear)
        const N: usize = 64;
        let some = |c: &[u8]| c.iter().fold(0u8, |a, b| a | b) != 0;
        for row in from.chunks_exact((w * 4).max(4)) {
            let whole = row.len() / N * N;
            let first = row[..whole].chunks_exact(N).position(some).map(|i| i * N).or_else(|| some(&row[whole..]).then_some(whole));
            let Some(a) = first else { rows.push((0, 0, px.len())); continue };
            let b = if some(&row[whole..]) { row.len() } else { row[..whole].chunks_exact(N).rposition(some).map_or(whole, |i| (i + 1) * N) };
            rows.push(((a / 4) as u32, (b / 4) as u32, px.len()));
            px.extend_from_slice(&row[a..b]);
        }
        Sparse { w, rows, px }
    }
    /// the bytes of the picture it's of
    pub fn len(&self) -> usize { self.w * 4 * self.rows.len() }
    /// what's drawn of a row: from which pixel, and those
    fn part(&self, y: usize) -> (usize, &[u8]) { let (a, b, at) = self.rows[y]; (a as usize, &self.px[at..at + (b - a) as usize * 4]) }
    fn lay(&self, y: usize, out: &mut [u8]) {
        let (a, px) = self.part(y);
        let b = a * 4 + px.len();
        out[..a * 4].fill(0); out[a * 4..b].copy_from_slice(px); out[b..].fill(0);
    }
}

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
/// `up`: its picture stays upright and as it is, whatever way the card leans (Some(true): on whole
/// pixels too, for one standing still)
pub(super) struct Look<'a> { pic: Option<&'a Pixmap>, under: Color, come: f32, dim: f32, op: f32, r: f32, cut: bool, ring: Option<(f32, Color)>, up: Option<bool> }

/// one part of a picture of the cards: the rows it's on, and what draws its pixels of one of them
struct Job<'a> { y0: i32, y1: i32, wide: i32, f: Box<dyn Fn(usize, &mut [u8]) + Send + Sync + 'a> }
/// the parts, in the order they're laid. Drawn together, a few rows at a time on several cores: each
/// card used to start threads of its own, ten times a picture
#[derive(Default)]
struct Batch<'a>(Vec<Job<'a>>);
impl<'a> Batch<'a> {
    fn add(&mut self, j: Option<Job<'a>>) { self.0.extend(j); }
    fn draw(&mut self, pm: &mut PixmapMut) {
        const BAND: usize = 8;
        let jobs = std::mem::take(&mut self.0);
        let (Some(y0), Some(y1)) = (jobs.iter().map(|j| j.y0).min(), jobs.iter().map(|j| j.y1).max()) else { return };
        let stride = pm.width() as usize * 4;
        let area: i64 = jobs.iter().map(|j| (j.y1 - j.y0) as i64 * j.wide as i64).sum();
        let bands = std::sync::Mutex::new(pm.data_mut()[y0 as usize * stride..y1 as usize * stride].chunks_mut(BAND * stride).enumerate());
        let work = || loop {
            let next = bands.lock().unwrap_or_else(|e| e.into_inner()).next();
            let Some((b, part)) = next else { return };
            for (i, row) in part.chunks_exact_mut(stride).enumerate() {
                let y = y0 + (b * BAND + i) as i32;
                for j in &jobs { if y >= j.y0 && y < j.y1 { (j.f)(y as usize, row); } }
            }
        };
        let more = if area < 200_000 { 0 } else { std::thread::available_parallelism().map_or(1, |n| n.get() / 2).clamp(1, 8) - 1 };
        std::thread::scope(|sc| { for _ in 0..more { sc.spawn(work); } work(); });
    }
}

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
    #[cfg(target_arch = "x86_64")]
    if out.len() >= 64 && pw < 1 << 14 && src.len() < 1 << 30 && std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: the processor has it; both ends of the run were just checked
        let done = unsafe { run8::<DIM, OVER>(out, src, pw, (sx, sy), (su, sv), dim, op) };
        let left = &mut out[done * 4..];
        if left.is_empty() { return; }
        (sx, sy) = (sx.wrapping_add(su.wrapping_mul(done as i32)), sy.wrapping_add(sv.wrapping_mul(done as i32)));
        return run1::<DIM, OVER>(left, src, pw, (sx, sy), (su, sv), dim, op);
    }
    run1::<DIM, OVER>(out, src, pw, (sx, sy), (su, sv), dim, op);
}
/// one pixel after another (its caller has made sure that they're all in `src`)
fn run1<const DIM: bool, const OVER: bool>(out: &mut [u8], src: &[u8], pw: usize, (mut sx, mut sy): (i32, i32), (su, sv): (i32, i32), dim: u32, op: u32) {
    // SAFETY: both ends of the run (a straight line) were checked by `run`, so all between them are in too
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

/// the same, eight pixels at a time and the very same colours; how many it did (the rest, less than
/// eight, are the caller's). Turned and scaled cards were most of a picture of the picker
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn run8<const DIM: bool, const OVER: bool>(out: &mut [u8], src: &[u8], pw: usize, (sx, sy): (i32, i32), (su, sv): (i32, i32), dim: u32, op: u32) -> usize {
    use std::arch::x86_64::*;
    let n = out.len() / 32;
    let lo = _mm256_set1_epi32(0x00ff_00ff);
    let steps = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
    let (mut x, mut y) = (_mm256_add_epi32(_mm256_set1_epi32(sx), _mm256_mullo_epi32(steps, _mm256_set1_epi32(su))), _mm256_add_epi32(_mm256_set1_epi32(sy), _mm256_mullo_epi32(steps, _mm256_set1_epi32(sv))));
    let (dx, dy) = (_mm256_set1_epi32(su.wrapping_mul(8)), _mm256_set1_epi32(sv.wrapping_mul(8)));
    let (wide, byte, whole) = (_mm256_set1_epi32(pw as i32), _mm256_set1_epi32(255), _mm256_set1_epi16(256));
    // (each channel in 16 bits: 255 * 256 is as large as it gets)
    let both = |k: __m256i| _mm256_or_si256(k, _mm256_slli_epi32::<16>(k));
    let mix = |a: __m256i, b: __m256i, k: __m256i| {
        let j = _mm256_sub_epi16(whole, k);
        let l = _mm256_srli_epi16::<8>(_mm256_add_epi16(_mm256_mullo_epi16(_mm256_and_si256(a, lo), j), _mm256_mullo_epi16(_mm256_and_si256(b, lo), k)));
        let h = _mm256_add_epi16(_mm256_mullo_epi16(_mm256_srli_epi16::<8>(a), j), _mm256_mullo_epi16(_mm256_srli_epi16::<8>(b), k));
        _mm256_or_si256(l, _mm256_andnot_si256(lo, h))
    };
    let (at, below) = (src.as_ptr() as *const i32, src.as_ptr().add(pw * 4) as *const i32);
    let (dimk, opk) = (_mm256_set1_epi16(dim as i16), _mm256_set1_epi16(op as i16));
    let (rgb, alpha) = (_mm256_set1_epi32(0x00ff_ffff), _mm256_set1_epi32(0xff00_0000u32 as i32));
    let one = _mm256_set1_epi32(1);
    for p in out.chunks_exact_mut(32) {
        let i = _mm256_add_epi32(_mm256_mullo_epi32(_mm256_srai_epi32::<16>(y), wide), _mm256_srai_epi32::<16>(x));
        let i1 = _mm256_add_epi32(i, one);
        let (kx, ky) = (both(_mm256_and_si256(_mm256_srli_epi32::<8>(x), byte)), both(_mm256_and_si256(_mm256_srli_epi32::<8>(y), byte)));
        let top = mix(_mm256_i32gather_epi32::<4>(at, i), _mm256_i32gather_epi32::<4>(at, i1), kx);
        let low = mix(_mm256_i32gather_epi32::<4>(below, i), _mm256_i32gather_epi32::<4>(below, i1), kx);
        let mut c = mix(top, low, ky);
        if DIM {
            let l = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(_mm256_and_si256(c, lo), dimk));
            let h = _mm256_andnot_si256(lo, _mm256_mullo_epi16(_mm256_srli_epi16::<8>(c), dimk));
            c = _mm256_or_si256(_mm256_and_si256(_mm256_or_si256(l, h), rgb), _mm256_and_si256(c, alpha));
        }
        if OVER { c = mix(_mm256_loadu_si256(p.as_ptr() as *const __m256i), c, opk); }
        _mm256_storeu_si256(p.as_mut_ptr() as *mut __m256i, c);
        x = _mm256_add_epi32(x, dx); y = _mm256_add_epi32(y, dy);
    }
    n * 8
}

/// a run of a picture that's upright and at its own size, `kx` 256ths of a pixel along: only its
/// neighbour on the row to look at (a row of these is what the compiler does several pixels of at once)
fn slide<const DIM: bool, const OVER: bool>(out: &mut [u8], src: &[u8], kx: u32, dim: u32, op: u32) {
    let n = out.len();
    let g = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    for ((p, a), b) in out.chunks_exact_mut(4).zip(src[..n].chunks_exact(4)).zip(src[4..n + 4].chunks_exact(4)) {
        let mut c = lerp2(g(a), g(b), kx);
        if DIM { c = scale3(c, dim); }
        if OVER { c = lerp2(g(p), c, op); }
        p.copy_from_slice(&c.to_le_bytes());
    }
}

/// a card laid onto the canvas, inside `clip` (x0, y0, x1, y1)
pub(super) fn lay_card(pm: &mut PixmapMut, clip: [i32; 4], m: &Aff, w: f32, h: f32, k: &Look) {
    let mut b = Batch::default();
    b.add(card_job((pm.width() as i32, pm.height() as i32), clip, m, w, h, k));
    b.draw(pm);
}
/// the same, to be drawn with others (on a canvas of `(cw, ch)`)
fn card_job<'a>((cw, ch): (i32, i32), clip: [i32; 4], m: &Aff, w: f32, h: f32, k: &Look<'a>) -> Option<Job<'a>> {
    if k.op <= 0.003 || w < 1.0 || h < 1.0 { return None; }
    let (m, cut, opf, up) = (*m, k.cut, k.op.clamp(0.0, 1.0), k.up);
    let (hw, hh) = (w / 2.0, h / 2.0);
    let (bx0, by0, bx1, by1) = m.bounds(hw + 1.0, hh + 1.0);
    let (x0, x1) = ((bx0.floor() as i32).max(clip[0]).max(0), (bx1.ceil() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((by0.floor() as i32).max(clip[1]).max(0), (by1.ceil() as i32).min(clip[3]).min(ch));
    if x1 <= x0 || y1 <= y0 { return None; }
    let inv = m.back();
    let r = k.r.min(hw).min(hh).max(0.0);
    let (rw, rc) = k.ring.map_or((0.0, [0.0f32; 4]), |(t, c)| (t, [c.red() * 255.0, c.green() * 255.0, c.blue() * 255.0, c.alpha()]));
    let under = word(k.under);
    let come = if k.pic.is_some() { (k.come.clamp(0.0, 1.0) * 256.0) as u32 } else { 0 };
    let dim = (k.dim.clamp(0.0, 1.0) * 256.0).round() as u32;
    let op = (k.op.clamp(0.0, 1.0) * 256.0).round() as u32;
    // (the picture cut to fill the card: its pixels a card's pixel is)
    let (src, pw, ph): (&'a [u8], i32, i32) = k.pic.map_or((&[][..], 1i32, 1i32), |p| (p.data(), p.width() as i32, p.height() as i32));
    // (an upright one covers all that its leaning card does)
    // (turned as the card is, never leaning)
    let flat = (m.a * m.a + m.b * m.b).max(1e-6);
    let (over, tall) = if up.is_some() { ((m.a * m.c + m.b * m.d).abs() / flat * h, (m.a * m.d - m.b * m.c).abs() / flat * h) } else { (0.0, h) };
    let q = 1.0 / ((w + over) / pw as f32).max(tall / ph as f32);
    let q = if (q - 1.0).abs() < 0.0015 { 1.0 } else { q };
    let fx = |f: f32| (f * 65536.0) as i32;
    let (su, sv) = if up.is_some() { (fx(m.a / flat * q), fx(-m.b / flat * q)) } else { (fx(inv[0] * q), fx(inv[2] * q)) };
    let (mx, my) = (((pw - 1) << 16) - 1, ((ph - 1) << 16) - 1);
    let sdf = move |u: f32, v: f32| -> f32 {
        let (qx, qy) = (u.abs() - hw, v.abs() - hh);
        if cut { return qx.max(qy).max((qx + qy + r) * std::f32::consts::FRAC_1_SQRT_2); }
        let (ax, ay) = (qx + r, qy + r);
        (ax.max(0.0).hypot(ay.max(0.0))) + ax.max(ay).min(0.0) - r
    };
    let texel = move |sx: i32, sy: i32| -> u32 {
        let (sx, sy) = (sx.clamp(0, mx.max(0)), sy.clamp(0, my.max(0)));
        let i = ((sy >> 16) * pw + (sx >> 16)) as usize * 4;
        let j = i + if ph > 1 { pw as usize * 4 } else { 0 };
        let e = if pw > 1 { 4 } else { 0 };
        let g = |i: usize| u32::from_le_bytes([src[i], src[i + 1], src[i + 2], src[i + 3]]);
        let (kx, ky) = ((sx >> 8 & 255) as u32, (sy >> 8 & 255) as u32);
        if kx == 0 && ky == 0 { return g(i); }
        lerp2(lerp2(g(i), g(i + e), kx), lerp2(g(j), g(j + e), kx), ky)
    };
    let body = move |sx: i32, sy: i32| -> u32 {
        let c = if come == 0 { under } else if come >= 256 { texel(sx, sy) } else { lerp2(under, texel(sx, sy), come) };
        if dim >= 256 { c } else { scale3(c, dim) }
    };
    Some(Job { y0, y1, wide: x1 - x0, f: Box::new(move |y, row| {
        let py = y as f32 + 0.5 - m.y;
        let (u0, v0) = ((0.5 - m.x) * inv[0] + py * inv[1], (0.5 - m.x) * inv[2] + py * inv[3]);
        let (a, b) = (within(u0, inv[0], hw + 0.5), within(v0, inv[2], hh + 0.5));
        let (l, e) = ((a.0.max(b.0).ceil().max(x0 as f32)) as i32, (a.1.min(b.1).floor().min(x1 as f32 - 1.0)) as i32 + 1);
        if e <= l { return; }
        let from = |x: i32| -> (f32, f32) { (u0 + inv[0] * x as f32, v0 + inv[2] * x as f32) };
        let tex = |x: i32, u: f32, v: f32| -> (i32, i32) {
            let Some(whole) = up else { return (fx(u * q + pw as f32 / 2.0 - 0.5), fx(v * q + ph as f32 / 2.0 - 0.5)) };
            let dx = x as f32 + 0.5 - m.x;
            let (sx, sy) = ((dx * m.a + py * m.b) / flat * q + pw as f32 / 2.0 - 0.5, (py * m.a - dx * m.b) / flat * q + ph as f32 / 2.0 - 0.5);
            let plain = su == 65536 && sv == 0;
            (fx(if whole && plain { sx.round() } else { sx }), fx(if plain { sy.round() } else { sy }))
        };
        // an edge's pixel: how much of it is the card, and how much of that its ring
        let edge = |x: i32, row: &mut [u8]| -> bool {
            let (u, v) = from(x);
            let d = sdf(u, v);
            if d < -(rw + 1.0) { return false; }
            let cov = (0.5 - d).clamp(0.0, 1.0) * opf;
            if cov > 0.0 {
                let (sx, sy) = tex(x, u, v);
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
        let (mut sx, mut sy) = tex(i, u, v);
        let out = &mut row[i as usize * 4..z as usize * 4];
        // (a run whose both ends are inside the picture is inside it all along: read without a
        // check for each pixel, which was half of a frame on a 4K screen)
        let last = z - i - 1;
        let (ex, ey) = (sx as i64 + su as i64 * last as i64, sy as i64 + sv as i64 * last as i64);
        let inside = |a: i64, b: i64, m: i32| a.min(b) >= 0 && a.max(b) < m as i64;
        let straight = su == 65536 && sv == 0 && sx & 0xffff == 0 && sy & 0xffff == 0;
        if come >= 256 && su == 65536 && sv == 0 && sy & 0xffff == 0 && sx >= 0 && ex < mx as i64 && sy >= 0 && sy >> 16 < ph && !(straight && dim >= 256 && op >= 256) {
            let s = &src[((sy >> 16) * pw + (sx >> 16)) as usize * 4..];
            let kx = (sx >> 8 & 255) as u32;
            match (dim >= 256, op >= 256) {
                (true, true) => slide::<false, false>(out, s, kx, 256, 256),
                (true, false) => slide::<false, true>(out, s, kx, 256, op),
                (false, true) => slide::<true, false>(out, s, kx, dim, 256),
                (false, false) => slide::<true, true>(out, s, kx, dim, op),
            }
            return;
        }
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
    }) })
}

/// a small picture with see-through parts (a badge) laid with a card, its middle at `u`, `v` of it, `z` times its size
#[allow(clippy::too_many_arguments)]
fn badge_job<'a>((cw, ch): (i32, i32), clip: [i32; 4], m: &Aff, (u, v): (f32, f32), z: f32, pic: &Pixmap, op: f32, dim: f32) -> Option<Job<'a>> {
    if op <= 0.003 || z <= 0.02 { return None; }
    let (cx, cy) = m.at(u, v);
    // (turned as its card is, not bent as a leaning one)
    let m = if m.b == 0.0 { Aff { x: cx, y: cy, a: m.a * z, b: 0.0, c: 0.0, d: m.a * z } } else { Aff { x: cx, y: cy, a: m.a * z, b: m.b * z, c: m.c * z, d: m.d * z } };
    let (pw, ph) = (pic.width() as i32, pic.height() as i32);
    let (bx0, by0, bx1, by1) = m.bounds(pw as f32 / 2.0, ph as f32 / 2.0);
    let (x0, x1) = ((bx0.floor() as i32).max(clip[0]).max(0), (bx1.ceil() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((by0.floor() as i32).max(clip[1]).max(0), (by1.ceil() as i32).min(clip[3]).min(ch));
    let inv = m.back();
    if x1 <= x0 || y1 <= y0 { return None; }
    let pic = pic.clone();
    Some(Job { y0, y1, wide: x1 - x0, f: Box::new(move |y, row| {
    let src = pic.data();
    let y = y as i32;
    let g = |x: i32, y: i32, c: usize| -> f32 { if x < 0 || y < 0 || x >= pw || y >= ph { 0.0 } else { src[((y * pw + x) as usize) * 4 + c] as f32 } };
    for x in x0..x1 {
        let (dx, dy) = (x as f32 + 0.5 - m.x, y as f32 + 0.5 - m.y);
        let (sx, sy) = (dx * inv[0] + dy * inv[1] + pw as f32 / 2.0 - 0.5, dx * inv[2] + dy * inv[3] + ph as f32 / 2.0 - 0.5);
        if sx <= -1.0 || sy <= -1.0 || sx >= pw as f32 || sy >= ph as f32 { continue; }
        let (ix, iy) = (sx.floor(), sy.floor());
        let (kx, ky) = (sx - ix, sy - iy);
        let (ix, iy) = (ix as i32, iy as i32);
        let s: [f32; 4] = std::array::from_fn(|c| mix(mix(g(ix, iy, c), g(ix + 1, iy, c), kx), mix(g(ix, iy + 1, c), g(ix + 1, iy + 1, c), kx), ky) * op);
        if s[3] < 0.5 { continue; }
        let p = &mut row[x as usize * 4..x as usize * 4 + 4];
        let left = 1.0 - s[3] / 255.0;
        for c in 0..3 { p[c] = (s[c] * dim + p[c] as f32 * left).round().min(255.0) as u8; }
        p[3] = (s[3] + p[3] as f32 * left).round().min(255.0) as u8;
    }
    }) })
}

/// what's written over a grid's card, laid on it `w` wide while it's upright: its nearest pixels,
/// what's clear passed over (it's as large as the card, and there are twenty of them)
fn over_job<'a>((cw, ch): (i32, i32), clip: [i32; 4], m: &Aff, w: f32, pic: &'a Pixmap, op: f32) -> Option<Job<'a>> {
    if op <= 0.003 || m.b != 0.0 || m.c != 0.0 { return None; }
    let (pw, ph) = (pic.width() as i32, pic.height() as i32);
    let z = m.a * w / pw as f32;
    let (left, top) = (m.x - pw as f32 * z / 2.0, m.y - ph as f32 * z / 2.0);
    let (x0, x1) = ((left.ceil() as i32).max(clip[0]).max(0), ((left + pw as f32 * z).floor() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((top.ceil() as i32).max(clip[1]).max(0), ((top + ph as f32 * z).floor() as i32).min(clip[3]).min(ch));
    if x1 <= x0 || y1 <= y0 || z <= 0.02 { return None; }
    let k = (op.clamp(0.0, 1.0) * 256.0) as u32;
    let by = (65536.0 / z) as i64;
    let from = ((x0 as f32 + 0.5 - left) / z * 65536.0) as i64;
    let src = pic.data();
    Some(Job { y0, y1, wide: x1 - x0, f: Box::new(move |y, row| {
        let sy = (((y as f32 + 0.5 - top) / z) as i32).clamp(0, ph - 1) as usize * pw as usize;
        let mut sx = from;
        for o in row[x0 as usize * 4..x1 as usize * 4].chunks_exact_mut(4) {
            let i = (sy + ((sx >> 16) as usize).min(pw as usize - 1)) * 4;
            sx += by;
            let p = &src[i..i + 4];
            if p[3] == 0 { continue; }
            let a = 256 - (p[3] as u32 * k + 127) / 255;
            for (o, p) in o.iter_mut().zip(p) { *o = ((*p as u32 * k + *o as u32 * a) >> 8).min(255) as u8; }
        }
    }) })
}

/// the soft shadow under a card, `down` px lower: how dark at each distance from the card's
/// middle is worked out once along each side, not for each pixel. Nothing under the card itself
/// when it covers it (`whole`: its corner; what's skipped stays inside that)
#[allow(clippy::too_many_arguments)]
fn shadow_job<'a>((cw, ch): (i32, i32), clip: [i32; 4], m: &Aff, w: f32, h: f32, soft: f32, down: f32, dark: f32, whole: Option<f32>) -> Option<Job<'a>> {
    if dark <= 0.004 { return None; }
    let m = *m;
    let (hw, hh) = (w / 2.0, h / 2.0);
    let sm = Aff { y: m.y + down, ..m };
    let reach = soft * 1.5;
    let (bx0, by0, bx1, by1) = sm.bounds(hw + reach, hh + reach);
    let (x0, x1) = ((bx0.floor() as i32).max(clip[0]).max(0), (bx1.ceil() as i32).min(clip[2]).min(cw));
    let (y0, y1) = ((by0.floor() as i32).max(clip[1]).max(0), (by1.ceil() as i32).min(clip[3]).min(ch));
    if x1 <= x0 || y1 <= y0 { return None; }
    // (a smooth step as wide as the shadow is soft: near enough a blurred edge)
    let table = |half: f32| -> Vec<u32> { (0..(half + reach) as usize + 2).map(|i| { let k = ((half + reach - i as f32) / (2.0 * reach)).clamp(0.0, 1.0); (k * k * k * (k * (k * 6.0 - 15.0) + 10.0) * 4096.0) as u32 }).collect() };
    let (tu, tv) = (table(hw), table(hh));
    let inv = m.back();
    Some(Job { y0, y1, wide: x1 - x0, f: Box::new(move |y, row| {
        let py = y as f32 + 0.5 - sm.y;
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
    }) })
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
    /// the header's top
    pub top: f32,
    pub bar_y: f32, pub row_y: f32, pub row_h: f32, pub labels: bool,
    pub y: f32, pub h: f32,
    pub rail: f32,
    /// the rail's own place: as tall as what it says, beside the middle card
    pub rail_y: f32, pub rail_h: f32,
    /// the filters and the views in one row
    pub one: bool,
    /// all of it in the header's own bar, and how it fits there; how tall the header is
    pub bar: Option<Pack>, pub head: f32,
    /// the grid's room, beside the rail, and how tall the cards and the strip under them are
    pub x: f32, pub w: f32, pub stage_h: f32, pub film_h: f32, pub thumb: (f32, f32),
    /// the cards' own room and the strip's: from side to side, their middle the screen's, so all of
    /// the picker is round one middle; the ones at the left go behind the rail
    pub sx: f32, pub sw: f32,
}
pub(super) const HEAD: f32 = 54.0;
const BAR: f32 = 48.0;
/// between one pane and the next
const GAP: f32 = 10.0;
/// what the rail needs to say all it has (a name over two lines, the colours); with screens to pick from
const RAIL_H: (f32, f32, f32) = (396.0, 430.0, 482.0);
/// where everything goes on a screen that size. `one`: the filters and the views fit in one row
/// (one_row); `screens`: how many there are to pick from
pub(super) fn lay(wl: f32, hl: f32, edge: f32, one: bool, bar: Option<Pack>, screens: usize) -> Lay {
    let small = hl < 560.0;
    let (one, bar) = ((one || bar.is_some()) && !small, bar.filter(|_| !small));
    let head = if bar.is_some() { 58.0 } else { HEAD };
    let (row_h, labels) = if small { (38.0, false) } else { (58.0, true) };
    let top = if small { 6.0 } else { edge };
    let gap = if small { 4.0 } else { GAP };
    let bar_y = if bar.is_some() { top } else { top + HEAD + gap };
    let row_y = if one { bar_y } else { bar_y + BAR + gap };
    let y = row_y + row_h + gap;
    let h = hl - if small { 6.0 } else { edge } - y;
    let rail = if wl >= 1180.0 { 268.0 } else if wl >= 900.0 { 228.0 } else { 200.0 };
    let x = edge + rail + 12.0;
    // (the strip's pane: what the keys do in a line above it, where there's room for one)
    let (film_h, thumb) = if h < 330.0 { (54.0, (64.0, 36.0)) } else { (94.0, (96.0, 54.0)) };
    let (w, stage_h) = (wl - edge - x, h - film_h);
    // (on a small screen the rail takes the whole height, the cards and the strip beside it: the
    // middle card would be behind it)
    let need = (if screens < 2 { RAIL_H.0 } else if screens < 3 { RAIL_H.1 } else { RAIL_H.2 }) + 2.0 * (edge - 12.0).clamp(0.0, 8.0);
    let round = wl >= 900.0 && stage_h - GAP >= 380.0;
    let (rail_y, rail_h) = if round { let h = need.min(stage_h - GAP); ((y + (stage_h - h) / 2.0).round(), h) } else { (y, h) };
    let (sx, sw) = if round { (edge, wl - 2.0 * edge) } else { (x, w) };
    Lay { edge, hx: edge + 16.0, top, bar_y, row_y, row_h, labels, y, h, rail, rail_y, rail_h, one, bar, head, x, w, stage_h, film_h, thumb, sx, sw }
}

/// a shop's room (Wallhaven, the Workshop): all of it under the header
pub(super) fn shop(l: &Lay, wl: f32, hl: f32) -> [f32; 4] { let y = l.top + l.head + GAP; [l.edge, y, wl - 2.0 * l.edge, hl - l.edge.min(l.top) - y] }

/// what lies on a pane, the picker being clear round it: the header, the filters, the row under
/// them (what's at its left end, and the views), the rail, the strip
pub(super) fn panes(p: &mut Painter, st: &mut State, l: &Lay, wl: f32, s: f32) -> Vec<[f32; 4]> {
    let mut v = vec![[l.edge, l.top, wl - 2.0 * l.edge, l.head]];
    if st.online { v.push(shop(l, wl, l.y + l.h + l.top)); st.gal.panes = v.clone(); return v; }
    let (fx, fw) = filters_at(p, st, l, wl, s);
    let r = row(p, st, l, wl, s);
    if l.bar.is_some() {} else if l.one { v.push([fx, l.bar_y, r.end + 14.0 - fx, l.row_h]); }
    else { v.push([fx, l.bar_y, fw, BAR]); v.push([r.x0 - 16.0, l.row_y, r.end - r.x0 + 32.0, l.row_h]); }
    // (with nothing to show there's no wallpaper for it to be about: it was an empty box)
    if !st.gal.shown.is_empty() { v.push([l.edge, l.rail_y, l.rail, l.rail_h]); }
    // (nothing to show: the words about it stand on one)
    if st.gal.shown.is_empty() { let (x, sw) = empty_room(l, st.staged()); let (w, h) = ((sw - 24.0).min(520.0), (l.h - 12.0).min(250.0)); v.push([x + (sw - w) / 2.0, l.y + l.h / 2.0 - h / 2.0 - 10.0, w, h]); }
    else if st.staged() { v.push([l.sx, l.y + l.stage_h, l.sw, l.film_h]); }
    v.retain(|b| b[2] > 20.0 && b[3] > 10.0);
    st.gal.panes = v.clone();
    // (what's behind the strip's pane is blurred from half way in, till half way out: the pane
    // hardly shows by then)
    if let Some(w) = st.gal.switch.as_ref().filter(|w| (w.was == View::Grid) != (st.gal.view == View::Grid)) {
        let strip = [l.sx, l.y + l.stage_h, l.sw, l.film_h];
        if w.k() < 0.5 { if st.staged() { st.gal.panes.retain(|b| *b != strip); } else { st.gal.panes.push(strip); } }
    }
    v
}

/// where it says that there's nothing to show: in the middle, clear of the rail
fn empty_room(l: &Lay, staged: bool) -> (f32, f32) {
    if staged && l.sx < l.x { let w = 2.0 * (l.sx + l.sw / 2.0 - l.x); (l.x, w) } else { (l.x, l.w) }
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
fn small_button(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, mo: &mut Motion, st_hover: Option<Hit>, press: Option<Hit>, x: f32, my: f32, icon: &str, label: &str, on: bool, hit: Hit, s: f32, hits: &mut Hits) -> f32 { small_turned(p, pm, t, mo, st_hover, press, x, my, icon, label, on, hit, s, hits, 0.0) }
/// the same, its icon turned by so many degrees
#[allow(clippy::too_many_arguments)]
fn small_turned(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, mo: &mut Motion, st_hover: Option<Hit>, press: Option<Hit>, x: f32, my: f32, icon: &str, label: &str, on: bool, hit: Hit, s: f32, hits: &mut Hits, deg: f32) -> f32 {
    let w = small_w(p, label, s);
    let hot = mo.to(hid("sb", hit), (st_hover == Some(hit)) as u8 as f32, 160.0, EFFECT);
    let on = mo.to(hid("so", hit), on as u8 as f32, 200.0, EFFECT);
    let z = 1.0 - 0.02 * mo.to(hid("sp", hit), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
    ground(pm, t, x + w * (1.0 - z) / 2.0, my - 15.0 * z, w * z, 30.0 * z, 15.0, on, hot, s);
    let ink = draw::lerp(t.text, t.accent, on);
    let cx = if label.is_empty() { x + w / 2.0 } else { x + 19.0 };
    if deg == 0.0 { crate::cc::glyph_f(p, pm, icon, cx, my, 15.0, ink, s, false); } else { crate::prefs::glyph_turn(p, pm, icon, cx, my, 15.0, ink, s, false, deg, 1.0); }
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
    let engine = st.engine_tab();
    let mo = &mut st.gal.mc;
    let my = l.top + l.head / 2.0;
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
    let mut tabs = vec![("Wallpapers", Hit::Tab(0)), ("Live", Hit::Tab(1)), ("Favourites", Hit::Tab(2)), ("Wallhaven", Hit::Wallhaven), ("Workshop", Hit::Workshop)];
    // (what Steam has downloaded of Wallpaper Engine's, alone; its switch is in Settings → Wallpaper)
    if engine { tabs.insert(3, ("Wallpaper Engine", Hit::Tab(3))); }
    let on = if st.online { tabs.len() - if st.ws { 1 } else { 2 } } else { st.tab.min(tabs.len() - 1) };
    let gaps = (tabs.len() - 1) as f32;
    let ws: Vec<f32> = tabs.iter().map(|x| p.width_k(x.0, 12.0 * s, 5) / s).collect();
    let aims = if st.online && cx.screens.len() > 1 { screens_of(cx) } else { Vec::new() };
    let aims_w = if aims.is_empty() { 0.0 } else { let m = p.mono_k().0; aims.iter().map(|a| p.width_k(&a.0, 10.5 * s, m) / s + 18.0).sum::<f32>() + 20.0 };
    let title = p.width_k("Wallpaper", 15.0 * s, 5) / s;
    let room = rx - 14.0 - l.hx - aims_w;
    let (mut gap, line) = (18.0f32, ws.iter().sum::<f32>());
    let named = l.bar.map_or(title + 18.0 + line + gap * gaps <= room, |b| b.title);
    let mut x = l.hx;
    if named { p.text_k(pm, "Wallpaper", x * s, my * s, 15.0 * s, t.text, 5); x += title + 18.0; }
    else if line + gap * gaps > room { gap = ((room - line) / gaps).max(6.0); }
    let x0 = x;
    let mut under = (0.0, 0.0);
    for (i, (name, hit)) in tabs.iter().enumerate() {
        let k = hot(mo, *hit).max(if i == on { 1.0 } else { 0.0 });
        p.text_k(pm, name, x * s, my * s, 12.0 * s, draw::lerp(t.sub, t.text, k), if i == on { 5 } else { 0 });
        if i == on { under = (x - x0 - 1.0, ws[i] + 2.0); }
        hits.push((x - gap / 2.0, l.top, ws[i] + gap, l.head, *hit));
        x += ws[i] + gap;
    }
    let (ux, uw) = (mo.to(mid("line", 0), under.0, 320.0, QUINT), mo.to(mid("line", 1), under.1, 320.0, QUINT));
    Painter::pill_plain(pm, (x0 + ux) * s, (my + 13.0) * s, uw * s, 2.0 * s, s, t.accent);
    // (in the shops the rail isn't there: where it goes on is picked here)
    // (a thin line between the tabs and the filters, and before dark or light: one bar, three parts)
    if let Some(b) = l.bar.filter(|_| !st.online) { for x in [b.x - 12.0, b.end + 13.0] { Painter::pill_plain(pm, x * s, (my - 12.0) * s, s.max(1.0), 24.0 * s, 0.0, fade(t.text, 0.12)); } }
    if !aims.is_empty() { choice(p, pm, t, mo, "aimh", (x + 10.0).min(rx - 14.0 - aims_w + 20.0), my - 14.0, 28.0, &aims, aim_at(cx), hov, 1.0, s, hits); }
}

/// the screens to put it on, then all of them (each one's place in the row is what's pressed)
fn screens_of(cx: &Ctx) -> Vec<(String, Hit)> { let mut v: Vec<(String, Hit)> = cx.screens.iter().enumerate().map(|(i, n)| (n.clone(), Hit::Aim(i + 1))).collect(); v.push((crate::i18n::tr("All").to_string(), Hit::Aim(0))); v }
fn aim_at(cx: &Ctx) -> usize { if cx.aim == 0 { cx.screens.len() } else { cx.aim - 1 } }

/// how everything fits in the header's bar: the name in front of the tabs, how tight the filters are,
/// the words on the desktop preview's and the live tab's buttons, how many there are, how wide the
/// views' buttons are; where the filters begin and where the views end
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pack { title: bool, fit: usize, desk: bool, live: bool, count: bool, tw: f32, x: f32, end: f32 }
/// what gives way as there's less room, the least missed first: the names of the live tab's buttons,
/// the filters' room, the name, the preview's words, how many there are, the filters' words, wide views
const PACKS: [(bool, usize, bool, bool, bool, f32); 9] = [(true, 0, true, true, true, 64.0), (true, 0, true, false, true, 64.0), (true, 1, true, false, true, 64.0), (false, 1, true, false, true, 64.0),
    (false, 1, false, false, true, 64.0), (false, 1, false, false, false, 64.0), (false, 2, false, false, true, 64.0), (false, 2, false, false, false, 64.0), (false, 2, false, false, false, 48.0)];
/// the header, the filters and the views all in one bar, where there's room for them (the live tab's
/// buttons counted in on any tab, so nothing moves from one to the next); None: not on this screen
pub(super) fn packed(p: &mut Painter, st: &State, wl: f32, edge: f32, s: f32) -> Option<Pack> {
    let hx = edge + 16.0;
    let mut tabs = vec!["Wallpapers", "Live", "Favourites", "Wallhaven", "Workshop"];
    if st.engine_tab() { tabs.push("Wallpaper Engine"); }
    let line = tabs.iter().map(|x| p.width_k(x, 12.0 * s, 5) / s).sum::<f32>() + 18.0 * (tabs.len() - 1) as f32;
    let title = p.width_k("Wallpaper", 15.0 * s, 5) / s + 18.0;
    let mode = (p.width_k("Light", 11.0 * s, 0)).max(p.width_k("Dark", 11.0 * s, 0)) / s + 26.0;
    let end = wl - hx - 32.0 - 14.0 - mode - 26.0;
    let names = filter_names(p, st.gal.engine, s);
    for (named, fit, desk, live, count, tw) in PACKS {
        let x = hx + if named { title } else { 0.0 } + line + 24.0;
        let r = row_parts(p, st.gal.shown.len(), st.list.len(), tw, s);
        let rest = if count { r.cw } else { 0.0 } + if desk { r.dw } else { small_w(p, "", s) } + 16.0 + 3.0 * tw + 16.0 + 8.0 + live_w(p, live, s);
        if x + filters_w(&names, &FITS[fit]) - 20.0 + APART + rest <= end { return Some(Pack { title: named, fit, desk, live, count, tw, x, end }); }
    }
    None
}
/// how the filters' row stands now: how tight it is, how far open its search and its ring are, where
/// it begins
struct FilterRow { names: Vec<f32>, fit: (f32, f32, f32, bool), open: bool, again: bool, hide: bool, sw: f32, pw: f32, sg: f32, pg: f32, x0: f32, base: f32, reading: Option<(usize, usize)> }
/// between the filters and what's after them in the one row
const APART: f32 = 14.0;
/// how the filters may stand: roomy, tighter, their words as icons
const FITS: [(f32, f32, f32, bool); 3] = [(30.0, 34.0, 8.0, false), (22.0, 26.0, 6.0, false), (22.0, 24.0, 5.0, true)];
fn filters_w(names: &[f32], f: &(f32, f32, f32, bool)) -> f32 { 20.0 + names.iter().map(|w| if f.3 { 34.0 } else { w + f.0 } + f.2).sum::<f32>() + 8.0 * (f.1 + f.2) + 34.0 + f.2 + 34.0 }
fn filter_names(p: &mut Painter, engine: bool, s: f32) -> Vec<f32> { filters_of(engine).iter().map(|f| p.width_k(f.1, 11.0 * s, 0) / s).collect() }
/// the filters and the views fit in one row, on any tab: with the live tab's buttons at its end,
/// and nothing before them moved for those
pub(super) fn one_row(p: &mut Painter, st: &State, wl: f32, edge: f32, s: f32) -> bool {
    let names = filter_names(p, st.gal.engine, s);
    let rest = row_parts(p, st.gal.shown.len(), st.list.len(), 64.0, s).all + 14.0;
    let bare = live_w(p, false, s) + 16.0;
    FITS[..2].iter().any(|f| { let w = filters_w(&names, f) + APART + rest; (wl + w) / 2.0 + bare <= wl - edge })
}
/// (its place on the picker, for its pane: x and width)
fn filters_at(p: &mut Painter, st: &mut State, l: &Lay, wl: f32, s: f32) -> (f32, f32) {
    let f = filter_row(p, st, l, wl, s);
    let colours = 8.0 * (f.fit.1 + f.fit.2) * if f.hide { 1.0 - f.sw } else { 1.0 };
    let names: f32 = f.names.iter().map(|w| if f.fit.3 { 34.0 } else { w + f.fit.0 } + f.fit.2).sum();
    (f.x0, 20.0 + names + colours + 34.0 + f.fit.2 + 34.0 + f.sg + f.pg)
}
fn filter_row(p: &mut Painter, st: &mut State, l: &Lay, wl: f32, s: f32) -> FilterRow {
    let names = filter_names(p, st.gal.engine, s);
    // (what's after them in the one row: always there, and the live tab's buttons)
    let after = if l.one { APART + row_parts(p, st.gal.shown.len(), st.list.len(), 64.0, s).all + 14.0 } else { 0.0 };
    let live = if l.one && st.tab == 1 { live_w(p, false, s) + 16.0 } else { 0.0 };
    // (in the header's bar: from the tabs to what's at its right end now)
    let bar = l.bar.map(|b| (b, row_in(p, st, &b, s).x0));
    let bare = if l.one { live_w(p, false, s) + 16.0 } else { 0.0 };
    let room = match bar { Some((b, to)) => to - APART - b.x + 20.0, None => wl - 2.0 * l.edge - after - live };
    let g = &mut st.gal;
    let mo = &mut g.mc;
    let reading = crate::wallinfo::progress();
    let again = g.refresh.is_some_and(|r| since(r) < 1.2);
    // (open while you wait for it: a colour picked before the folder's all read, or read again)
    let open = again || (g.refresh.is_some() && reading.is_some()) || (g.hue.is_some() && reading.is_some());
    let sw = mo.to(mid("search", 0), g.search.is_some() as u8 as f32, 320.0, QUINT);
    let pw = mo.to(mid("read", 0), open as u8 as f32, 280.0, QUINT);
    // how it fits: roomy, tighter, the words of the filters as icons (the same on every tab)
    let mut fit = FITS[bar.map_or(0, |b| b.0.fit)];
    if bar.is_none() { for f in FITS { fit = f; let w = filters_w(&names, &f); if if l.one { (wl + w + after) / 2.0 + bare <= wl - l.edge } else { w <= room } { break; } } }
    let base = filters_w(&names, &fit);
    // (too narrow for the search and the colours both: the colours make way)
    let hide = base + if bar.is_some() { 140.0 } else { 266.0 } > room + if bar.is_some() { 0.0 } else { 60.0 };
    let colours = 8.0 * (fit.1 + fit.2) * if hide { 1.0 - sw } else { 1.0 };
    let free = room - (base - 8.0 * (fit.1 + fit.2) + colours);
    let (sg, pg) = (sw * 266.0f32.min(free.max(90.0)), pw * 194.0f32.min((free - sw * 266.0).max(0.0)));
    let w = base - 8.0 * (fit.1 + fit.2) + colours + sg + pg;
    // (what opens grows to the right, so what's under the pointer stays there, while there's room)
    let x0 = if let Some((b, _)) = bar { b.x - 10.0 } else { ((wl - base - after) / 2.0).min(wl - l.edge - w - after - live).max(l.edge) };
    FilterRow { names, fit, open, again, hide, sw, pw, sg, pg, x0, base, reading }
}

/// the filters: all, favourites, history, video, the colours, the search, and how the reading goes
#[allow(clippy::too_many_arguments)]
pub(super) fn filters(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, wl: f32, s: f32, hits: &mut Hits) {
    let (hov, press, tab) = (st.hover, st.gal.press, st.tab);
    let FilterRow { names, fit, open, again, hide, sw, pw, sg, pg, x0, reading, .. } = filter_row(p, st, l, wl, s);
    let g = &mut st.gal;
    if g.refresh.is_some() && !again && reading.is_none() { g.refresh = None; }
    let mo = &mut g.mc;
    let my = l.bar_y + if l.one { l.row_h } else { BAR } / 2.0;
    let mut x = x0 + 10.0;
    let lit = match (g.filter, tab) { (Filter::All, 1) => Filter::Video, (Filter::All, 3) => Filter::Engine, (f, _) => f };
    for (i, (f, name, icon)) in filters_of(g.engine).iter().enumerate() {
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
            let end = if g.typing && a > 0.98 { p.typed_in(pm, tid, &text, tx * s, my * s, 12.0 * s, room * s, t.text, 0, false) } else { p.text_k(pm, &shown, tx * s, my * s, 12.0 * s, fade(t.text, a), 0) };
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
        // (the videos' tab has Refresh among its own buttons: nothing here till something's read. It's
        // the last in its row, so nothing moves for it)
        if tab == 1 && !open && reading.is_none() && pg < 1.0 { return; }
        ground(pm, t, x, my - 17.0, w, 34.0, 17.0, 0.0, hot, s);
        hits.push((x, my - 17.0, w, 34.0, Hit::Refresh));
        let (done, all) = reading.unwrap_or((st.list.len(), st.list.len()));
        let share = if all > 0 { done as f32 / all as f32 } else { 1.0 };
        // (at rest it says what it does)
        let rest = !open && reading.is_none() && pg < 1.0;
        if rest { crate::cc::glyph_f(p, pm, "refresh", x + 17.0, my, 16.0, draw::lerp(t.sub, t.text, hot), s, false); }
        else { ring(pm, x + 17.0, my, 14.0, 0.0, 360.0, fade(t.text, 0.14), s); }
        if rest {}
        else if open && draw::anim_speed() > 0.0 && !draw::reduced_motion() { ring(pm, x + 17.0, my, 14.0, (st.born.elapsed().as_secs_f32() / 0.9).fract() * 360.0, 260.0, t.accent, s); g.again = Some(g.again.unwrap_or(33).min(33)); }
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

/// the live tab's own buttons, and the desktop preview's
const LIVE_B: [(&str, &str, Hit); 4] = [("add", "Add video…", Hit::LiveAdd), ("folder_open", "Open folder", Hit::LiveOpen), ("refresh", "Refresh", Hit::Refresh), ("travel_explore", "Wallpaper Engine", Hit::LiveWe)];
const DESK: &str = "Preview on the desktop";
/// how the row under the filters stands: all of it together in the middle, under them (how many there
/// are, the live tab's buttons, the desktop preview and the views were at the two ends of the
/// screen, a long way from the filters and from each other). Where each part begins, and which
/// buttons have room for their names
struct Row { count: String, x0: f32, live: f32, desk: f32, left: f32, end: f32, named: bool, desk_named: bool }
/// that row in the header's bar, from its right end: the views, the preview, how many, and the live
/// tab's own before them. The views and the preview stay where they are on every tab
fn row_in(p: &mut Painter, st: &State, b: &Pack, s: f32) -> Row {
    let Parts { count, cw, dw, .. } = row_parts(p, st.gal.shown.len(), st.list.len(), b.tw, s);
    let left = b.end - 3.0 * b.tw - 16.0;
    let desk = left - 16.0 - if b.desk { dw } else { small_w(p, "", s) };
    let at = desk - if b.count { cw } else { 0.0 };
    let live = at - if b.count { 16.0 } else { 8.0 } - live_w(p, b.live, s);
    Row { count: if b.count { count } else { String::new() }, x0: if st.tab == 1 { live } else { at }, live, desk, left, end: b.end, named: b.live, desk_named: b.desk }
}
/// the count's room, the preview's button, and all of them with the views
struct Parts { count: String, cw: f32, dw: f32, all: f32 }
fn say_count(n: usize) -> String { if n == 1 { crate::i18n::tr("1 wallpaper").to_string() } else { crate::i18n::trf("{} wallpapers", &[&n]) } }
fn row_parts(p: &mut Painter, n: usize, most: usize, tw: f32, s: f32) -> Parts {
    let count = say_count(n);
    // (room for the most there can be: a filter with fewer moves nothing)
    let cw = (p.width_k(&count, 10.0 * s, 0) / s).max(p.width_k(&say_count(most.max(n)), 10.0 * s, 0) / s) + 16.0;
    let dw = small_w(p, DESK, s);
    Parts { count, cw, dw, all: cw + dw + 16.0 + 3.0 * tw + 16.0 }
}
/// the live tab's buttons, with their names or only their icons
fn live_w(p: &mut Painter, named: bool, s: f32) -> f32 { LIVE_B.iter().map(|b| small_w(p, if named { b.1 } else { "" }, s) + 8.0).sum::<f32>() + small_w(p, "", s) }
fn row(p: &mut Painter, st: &mut State, l: &Lay, wl: f32, s: f32) -> Row {
    if let Some(b) = &l.bar { return row_in(p, st, b, s); }
    let live = st.tab == 1;
    if !l.one { return row_of(p, st.gal.shown.len(), st.list.len(), live, l, wl, s); }
    // (after the filters: how many, the preview, the views, then the live tab's own, so nothing
    // else moves as that tab comes and goes)
    let f = filter_row(p, st, l, wl, s);
    let (x, _) = filters_at(p, st, l, wl, s);
    let wide = filters_at(p, st, l, wl, s).1;
    let Parts { count, cw, dw, all } = row_parts(p, st.gal.shown.len(), st.list.len(), 64.0, s);
    let x0 = x + wide - 10.0 + APART;
    let (desk, left) = (x0 + cw, x0 + cw + dw + 16.0);
    let views = x0 + all;
    // (their names where there's room for them while nothing up there is open: they stay as they are then)
    let rest = (wl + f.base + APART + all + 14.0) / 2.0;
    let named = rest + 16.0 + live_w(p, true, s) <= wl - l.edge && x + wide + APART + all + 30.0 + live_w(p, true, s) <= wl - l.edge;
    let end = if live { views + 16.0 + live_w(p, named, s) } else { views };
    Row { count, x0, live: views + 16.0, desk, left, end, named, desk_named: true }
}
fn row_of(p: &mut Painter, n: usize, most: usize, live: bool, l: &Lay, wl: f32, s: f32) -> Row {
    let tw = if l.labels { 64.0 } else { 48.0 };
    let Parts { count, cw, dw, .. } = row_parts(p, n, most, tw, s);
    let views = 3.0 * tw + 16.0;
    let small = small_w(p, "", s);
    let (full, bare) = (live_w(p, true, s), live_w(p, false, s));
    // (what's wide gives way as there's less room: the names of the live tab's buttons, then the preview's)
    let room = wl - 2.0 * l.hx;
    let all = |lw: f32, dw: f32| cw + if live { lw + 8.0 } else { 0.0 } + dw + 16.0 + views;
    let named = !live || all(full, dw) <= room;
    let lw = if named { full } else { bare };
    let desk_named = all(lw, dw) <= room;
    let dw = if desk_named { dw } else { small };
    let x0 = ((wl - all(lw, dw)) / 2.0).max(l.hx);
    let at = x0 + cw;
    let desk = at + if live { lw + 8.0 } else { 0.0 };
    let left = desk + dw + 16.0;
    Row { count, x0, live: at, desk, left, end: left + views, named, desk_named }
}

/// the live tab's gear: its middle
pub(super) fn gear_x(p: &mut Painter, st: &mut State, l: &Lay, wl: f32, s: f32) -> f32 { let r = row(p, st, l, wl, s); r.live + live_w(p, r.named, s) - small_w(p, "", s) / 2.0 }

/// under the filters: how many there are, the live tab's buttons, the desktop preview, the three views
#[allow(clippy::too_many_arguments)]
pub(super) fn views(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, wl: f32, s: f32, hits: &mut Hits) {
    let (hov, press) = (st.hover, st.gal.press);
    let r = row(p, st, l, wl, s);
    let (live, side) = (st.tab == 1, st.side_on(1));
    let g = &mut st.gal;
    let mo = &mut g.mc;
    let (tw, th) = if !l.labels { (48.0, 28.0) } else { (l.bar.map_or(64.0, |b| b.tw), 36.0) };
    let ty = l.row_y + if l.labels { 5.0 } else { 5.0 };
    let my = if l.one { l.row_y + l.row_h / 2.0 } else { ty + th / 2.0 };
    let mut x = r.left;
    let left = x;
    let at = mo.to(mid("vs", 0), match g.view { View::Classic => 0.0, View::Gallery => 1.0, View::Grid => 2.0 }, SWITCH * 0.8, GLIDE);
    for (i, (v, name)) in [(View::Classic, "Classic"), (View::Gallery, "Gallery"), (View::Grid, "Grid")].into_iter().enumerate() {
        let hit = Hit::View(v);
        let on = mo.to(mid("vo", i), (g.view == v) as u8 as f32, 200.0, EFFECT);
        let hot = mo.to(mid("vh", i), (hov == Some(hit)) as u8 as f32, 160.0, EFFECT);
        let z = 1.0 - 0.03 * mo.to(mid("vp", i), (press == Some(hit)) as u8 as f32, 120.0, EFFECT);
        let (bw, bh) = (tw * z, th * z);
        let (bx, by) = (x + (tw - bw) / 2.0, ty + (th - bh) / 2.0);
        Painter::outlined_plain(pm, bx * s, by * s, bw * s, bh * s, 12.0 * s, fade(t.text, 0.04 + 0.05 * hot), s, fade(t.text, 0.12 + 0.1 * hot));
        let (hi, lo) = (draw::lerp(fade(t.text, 0.55), t.accent, on), fade(t.text, 0.28));
        // (its little picture swells a bit as it's picked)
        let (cx, cy, u) = (x + tw / 2.0, ty + th / 2.0, th / 36.0 * (1.0 + 0.16 * (on * std::f32::consts::PI).sin()));
        match v {
            View::Classic => for (dx, w, h, c) in [(-14.0, 6.0, 16.0, lo), (0.0, 12.0, 22.0, hi), (14.0, 6.0, 16.0, lo)] { slab(pm, cx + dx * u, cy, w * u, h * u, 0.0, -0.35, c, s); },
            View::Gallery => for (dx, w, h, r, c) in [(-12.0, 12.0, 16.0, -12.0, lo), (12.0, 12.0, 16.0, 12.0, lo), (0.0, 16.0, 20.0, 0.0, hi)] { slab(pm, cx + dx * u, cy, w * u, h * u, r, 0.0, c, s); },
            View::Grid => for k in 0..16 { let (i, j) = (k % 4, k / 4); slab(pm, cx + (i as f32 - 1.5) * 10.5 * u, cy + (j as f32 - 1.5) * 7.0 * u, 7.5 * u, 4.6 * u, 0.0, 0.0, if k == 5 || k == 10 { hi } else { lo }, s); },
        }
        if l.labels { words(p, pm, name, x + tw / 2.0, ty + th + 8.0, tw + 6.0, 9.0, if on > 0.5 { 5 } else { 0 }, draw::lerp(t.sub, t.text, on.max(hot)), s); }
        hits.push((x, ty, tw, th + if l.labels { 14.0 } else { 0.0 }, hit));
        x += tw + 8.0;
    }
    Painter::outlined_plain(pm, (left + at * (tw + 8.0)) * s, ty * s, tw * s, th * s, 12.0 * s, fade(t.accent, 0.08), 2.0 * s, t.accent);
    // (from the left: how many, then the live tab's own)
    // (in the header's bar it stands before the preview, the live tab's own to its left)
    let at = if l.bar.is_some() { r.desk - p.width_k(&r.count, 10.0 * s, 0) / s - 14.0 } else { r.x0 };
    p.text_k(pm, &r.count, at * s, my * s, 10.0 * s, t.sub, 0);
    let mut x = r.live;
    let named = r.named;
    if live {
        for (icon, label, hit) in LIVE_B {
            // (Refresh turns while the folder's being read: whole turns, so it stops upright)
            let deg = g.refresh.filter(|_| hit == Hit::Refresh && !draw::reduced_motion() && draw::anim_speed() > 0.0).map_or(0.0, |r| (r.elapsed().as_secs_f32() / 0.6).fract() * 360.0);
            x += small_turned(p, pm, t, mo, hov, press, x, my, icon, if named { label } else { "" }, false, hit, s, hits, deg) + 8.0;
        }
        // (the gear: sound, pausing and this wallpaper's own frame rate, quality and the rest)
        small_button(p, pm, t, mo, hov, press, x, my, "settings", "", side, Hit::LiveTune, s, hits);
    }
    let label = if r.desk_named { DESK } else { "" };
    small_button(p, pm, t, mo, hov, press, r.desk, my, if g.desk { "visibility" } else { "visibility_off" }, label, g.desk, Hit::Desk, s, hits);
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
pub const TURNS: [(&str, &str); 15] = [("random", "Shuffled"), ("fade", "Fade"), ("slide", "Slide"), ("wipe", "Wipe"), ("grow", "Grow"), ("shuffle", "Tiles"), ("diagonal", "Diagonal"), ("curtain", "Curtain"), ("blinds", "Blinds"),
    ("slices", "Slices"), ("sweep", "Clock hand"), ("drops", "Drops"), ("waves", "Rising water"), ("dissolve", "Dissolve"), ("none", "None")];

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
    let (x0, y0, w, h) = (l.edge, l.rail_y, l.rail, l.rail_h);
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
    let scene = crate::wengine::scene_kind(&path);
    let kind = if let Some(k) = scene { k } else if !live { "Picture" } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) { "GIF" } else { "Video" };
    let mut meta = crate::i18n::tr(kind).to_string();
    let mut need = None;
    if scene.is_some() { if crate::wengine::player().is_none() { need = Some(crate::i18n::tr("needs linux-wallpaperengine to move")); } }
    else if let Some(i) = info { if i.w > 0 { meta += &format!(" · {}×{}", i.w, i.h); } if i.bytes > 0 { meta += &format!(" · {}", crate::wallinfo::weight(i.bytes)); } }
    let meta = p.fit(&meta, 11.0 * s, 0, iw * s);
    p.text_k(pm, &meta, x * s, (y + d + 1.0) * s, 11.0 * s, fade(t.sub, a), 0);
    y += 14.0;
    // (over two lines: cut off, it said that something is needed and not what)
    if let Some(n) = need { for l in two_lines(p, &n, 11.0 * s, 0, iw * s) { p.text_k(pm, &l, x * s, (y + d + 1.0) * s, 11.0 * s, fade(t.accent, a), 0); y += 14.0; } }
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
        p.text_k(pm, &crate::i18n::tr("Details").caps(), x * s, y * s, 9.5 * s, fade(t.sub, a), 5);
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
        let cur = v["wallpaper"]["transition"].as_str().unwrap_or("random");
        let i = TURNS.iter().position(|q| q.0 == cur).unwrap_or(0);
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
        p.text_k(pm, &crate::i18n::tr("Palette").caps(), x * s, y * s, 9.5 * s, fade(t.sub, a), 5);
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

/// the rail with the cards behind it: taken off the canvas before they're drawn and laid back over
/// them, nothing of them under it (what's behind the picker is, blurred, as under every pane)
#[derive(Default)]
pub(super) struct Over { at: [usize; 4], px: Vec<u8>, shape: Vec<u8>, of: String }
impl Over {
    pub(super) fn lift(&mut self, pm: &mut PixmapMut, at: [usize; 4], look: &str, pane: impl FnOnce(&mut PixmapMut)) {
        let (w, h) = (at[2] - at[0], at[3] - at[1]);
        let key = format!("{look}{at:?}");
        if self.of != key {
            // (how much of each pixel the pane covers: its corners as this style cuts them)
            let Some(mut m) = Pixmap::new(w.max(1) as u32, h.max(1) as u32) else { return };
            pane(&mut m.as_mut());
            self.shape = m.data().chunks_exact(4).map(|p| p[3]).collect();
            self.of = key;
        }
        self.at = at;
        self.px.clear();
        let row = pm.width() as usize * 4;
        for y in at[1]..at[3] { let r = &mut pm.data_mut()[y * row + at[0] * 4..y * row + at[2] * 4]; self.px.extend_from_slice(r); r.fill(0); }
    }
    pub(super) fn lay(&self, pm: &mut PixmapMut) {
        let (row, w) = (pm.width() as usize * 4, self.at[2] - self.at[0]);
        if w == 0 || self.shape.len() * 4 != self.px.len() { return; }
        for (i, y) in (self.at[1]..self.at[3]).enumerate() {
            let out = &mut pm.data_mut()[y * row + self.at[0] * 4..y * row + self.at[2] * 4];
            for ((o, p), c) in out.chunks_exact_mut(4).zip(self.px[i * w * 4..].chunks_exact(4)).zip(&self.shape[i * w..]) {
                if *c == 255 || o[3] == 0 { o.copy_from_slice(p); }
                else { let k = 255 - *c as u32; for j in 0..4 { o[j] = (p[j] as u32 + (o[j] as u32 * k + 127) / 255).min(255) as u8; } }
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

/// how far in from its pane's ends the strip stops
const STRIP_IN: f32 = 14.0;

/// the cards' room fading out at both ends (`d` px): they ran into a straight cut there, over the
/// desktop. Nothing else is drawn there yet
fn fade_ends(pm: &mut PixmapMut, clip: [i32; 4], d: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = (clip[0].clamp(0, w), clip[1].clamp(0, h), clip[2].clamp(0, w), clip[3].clamp(0, h));
    let n = (d as i32).min((x1 - x0) / 2).max(0);
    if n < 2 { return; }
    let by: Vec<u32> = (0..n).map(|i| (smooth((i as f32 + 0.5) / n as f32) * 256.0) as u32).collect();
    for row in pm.data_mut().chunks_exact_mut(w as usize * 4).take(y1 as usize).skip(y0 as usize) {
        for (i, k) in by.iter().enumerate() { for x in [x0 as usize + i, x1 as usize - 1 - i] {
            let c = &mut row[x * 4..x * 4 + 4];
            if c[3] != 0 { for v in c { *v = (*v as u32 * k >> 8) as u8; } }
        } }
    }
}

/// something over the picker is coming or going: a card growing out over it, or a note
pub(super) fn noted(st: &State) -> bool { st.gal.switch.is_some() || st.gal.toast.is_some() }
/// where the cards and the strip are drawn (canvas px: x, y, w, h), their shadows with them
pub(super) fn moving_parts(l: &Lay, st: &State, s: f32) -> [[i32; 4]; 2] {
    let (mid, half) = (l.y + l.stage_h / 2.0, (card_h(st.gal.view, l.w, l.stage_h) * 0.54 + 80.0).max(if l.sx < l.x { l.rail_h / 2.0 + 2.0 } else { 0.0 }));
    [(l.y.max(mid - half), (l.y + l.stage_h).min(mid + half)), (l.y + l.stage_h, l.y + l.h)].map(|(a, b)| {
        let (x, y) = (((l.sx - 3.0) * s).floor() as i32, (a * s).floor() as i32);
        [x, y, ((l.sx + l.sw + 3.0) * s).ceil() as i32 - x, (b * s).ceil() as i32 - y]
    })
}

/// what's new in a picture of a switch: the row with the views' buttons, and the cards' whole room
pub(super) fn switch_parts(l: &Lay, wl: f32, s: f32) -> [[i32; 4]; 2] {
    let px = |x: f32, y: f32, x1: f32, y1: f32| { let (a, b) = ((x * s).floor() as i32, (y * s).floor() as i32); [a, b, (x1 * s).ceil() as i32 - a, (y1 * s).ceil() as i32 - b] };
    [px(0.0, l.row_y - 8.0, wl, l.y.max(l.row_y + l.row_h + 4.0)), px(l.sx - 3.0, l.y - 2.0, l.sx + l.sw + 3.0, l.y + l.h + 2.0)]
}

/// the cards and the strip under them
#[allow(clippy::too_many_arguments)]
pub(super) fn stage(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, l: &Lay, s: f32, hits: &mut Hits, want: &mut Vec<usize>) {
    let shown = st.sync();
    let n = shown.len();
    st.gal.places.clear();
    st.gal.worn.clear();
    if n == 0 { let (x, w) = empty_room(l, true); nothing(p, pm, t, st, (x, l.y, w, l.h), s); fly(pm, t, st, l, s, cx.dark); if st.gal.switch.is_none() { st.thumbs.clear(); } st.gal.leave = None; return; }
    let (sx, sw, sh) = (l.sx, l.sw, l.stage_h);
    let kind = st.gal.view;
    // (on whole pixels: the classic row's pictures are copied, not worked out again)
    let ch = (card_h(kind, l.w, sh) * s).round() / s;
    let look = draw::look();
    let geo = |d: f32| if kind == View::Classic { classic(d, ch) } else { gallery(d, ch) };
    let limit = in_view(kind, ch, sw);
    st.gal.room = limit as usize + 1;
    let at = st.gal.at.now();
    let goal = st.sel[st.tab].min(n - 1);
    let round = st.loops();
    // (a card's place, wherever on the round it is; and the one it's going to, as far round as the row is)
    let place = |i: i64| -> Option<usize> { if round { Some(i.rem_euclid(n as i64) as usize) } else { (0..n as i64).contains(&i).then_some(i as usize) } };
    let aim = if round { goal as i64 - ((goal as f32 - at) / n as f32).round() as i64 * n as i64 } else { goal as i64 };
    let now_on = if round { at.round().rem_euclid(n as f32) as usize % n } else { at.round().clamp(0.0, n as f32 - 1.0) as usize };
    // (a pull moves the cards as far as the pointer went)
    st.pitch = geo(1.0).0;
    // (the pictures: the one it's going to first, its neighbours, the rest in view; large for the
    // ones near the middle, at the size they're shown)
    let cwpx = ((ch * 16.0 / 9.0 * s).round() as u32, (ch * s).round() as u32);
    big_size(cwpx);
    let mut keep: std::collections::HashSet<usize> = Default::default();
    let far = limit as i64 + 1;
    for d in std::iter::once(0).chain((1..=far).flat_map(|d| [d, -d])) {
        for from in [goal, now_on] {
            let Some(i) = place(from as i64 + d) else { continue };
            let k = shown[i];
            keep.insert(k);
            // (one of another view's size is made anew once they're there)
            if d.abs() < far && st.gal.switch.is_none() && st.thumbs.get(&(k | BIG_KEY)).and_then(Option::as_ref).is_some_and(|x| (x.width(), x.height()) != super::big_now()) && !want.contains(&(k | BIG_KEY)) { want.push(k | BIG_KEY); }
            if d.abs() < far { keep.insert(k | BIG_KEY); if (!st.thumbs.contains_key(&(k | BIG_KEY)) || st.old.contains(&(k | BIG_KEY))) && !want.contains(&(k | BIG_KEY)) { want.push(k | BIG_KEY); } }
        }
    }
    let clip = [((sx - 2.0) * s) as i32, (l.y * s) as i32, ((sx + sw + 2.0) * s).ceil() as i32, ((l.y + sh) * s).ceil() as i32];
    let (mx, my) = (sx + sw / 2.0, l.y + sh / 2.0);
    hits.push((sx, l.y, sw, sh, Hit::Stage));
    // one folding away: the ones after it wait where they were, and close in as it goes
    let gone = st.gal.leave.map(|(i, at, when)| (i, at, part(when, 0.0, 220.0, IN_QUAD), over(when, 0.0, 220.0)));
    if gone.is_some_and(|g| g.3) { st.gal.leave = None; }
    let gone = gone.filter(|g| !g.3);
    // (the farthest first, the middle one last, over them)
    let mut order: Vec<(f32, usize, f32)> = Vec::new();
    for i in (at - limit - 1.0).floor() as i64..=(at + limit + 1.0).ceil() as i64 { let Some(j) = place(i) else { continue }; let push = gone.map_or(0.0, |g| if i as f32 >= g.1 { 1.0 - g.2 } else { 0.0 }); order.push((i as f32 + push - at, shown[j], 1.0)); }
    if let Some((i, g, k, _)) = gone { order.push((g - at, i, 1.0 - k)); }
    order.retain(|o| o.0.abs() < limit);
    order.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let lean = st.gal.skew.now();
    let (from, first) = st.gal.reveal;
    let shadows = crate::settings::current()["theme"]["shadow"]["on"].as_bool() != Some(false);
    let play = st.preview.as_ref().map(|q| q.0);
    if st.gal.veil.map(|v| v.0) != play { st.gal.veil = play.map(|i| (i, Instant::now())); }
    let mut moves = st.gal.at.moving() || st.gal.skew.moving() || st.gal.leave.is_some();
    let switch = st.gal.switch.take();
    let sk = switch.as_ref().map_or(1.0, Switch::k);
    if let Some(w) = &switch { moves = true; for i in w.cards() { keep.insert(i); keep.insert(i | BIG_KEY); } }
    let still = !moves && st.gal.grab.is_none();
    let size = (pm.width() as i32, pm.height() as i32);
    let mut jobs = Batch::default();
    // (the ones that aren't shown here go where they were; from the grid, over the strip's room too)
    let from_grid = switch.as_ref().is_some_and(|w| w.was == View::Grid);
    let clip = if from_grid { [clip[0], clip[1], clip[2], ((l.y + l.h) * s).ceil() as i32] } else { clip };
    if let Some(w) = &switch {
        for (&i, (g, x, y)) in &w.from {
            if order.iter().any(|o| o.1 == i) { continue; }
            leaving(&mut jobs, size, clip, t, Left { pic: st.thumbs.get(&(i | BIG_KEY)).and_then(Option::as_ref).or_else(|| st.thumbs.get(&i).and_then(Option::as_ref)), worn: w.worn.get(&i), sprites: &st.gal.sprites, over: st.overlays.get(&i).map(|o| &o.1), dark: cx.dark }, g, (*x, *y), sk, s);
        }
    }
    for (d, idx, left) in order {
        let (gx, mut g) = geo(d);
        // (coming in one after another from the middle one)
        let delay = ((d + at - first).abs() * 30.0).min(240.0);
        let k = if draw::reduced_motion() { 1.0 } else { part(from, delay, 250.0, draw::OUT_CUBIC) };
        if k < 1.0 { moves = true; }
        let own = g.op;
        g.op *= k * left;
        if g.op <= 0.004 { continue; }
        // (the classic row's come in from a little further out: at another size they'd be worked out anew)
        let z = if left >= 1.0 && (k >= 1.0 || kind == View::Classic) { 1.0 } else { (0.97 + 0.03 * k) * (0.6 + 0.4 * left) };
        g.lean += (lean * 15f32).to_radians().tan();
        let up = if switch.is_some() { Some(false) } else { (kind == View::Classic).then_some(still) };
        if up.is_none() { g.sy = 1.0 + lean.abs() * 0.03; }
        // (on its way here from where the other view had it)
        let was = switch.as_ref().and_then(|w| w.from.get(&idx));
        if switch.is_some() { if let Some(w) = was { g = between(&w.0, &g, sk); } else { g.op *= sk; } }
        let (mut wpx, mut hpx) = (g.w * s, g.h * s);
        let gx = if k < 1.0 && kind == View::Classic { gx + d.signum() * (d.abs() > 0.01) as u8 as f32 * draw::travel(36.0) * (1.0 - k) } else { gx };
        let (mut x, mut y) = ((mx + gx) * s, my * s);
        if let Some(w) = was { (x, y) = (mix(w.1 * s, x, sk), mix(w.2 * s, y, sk)); }
        if switch.is_some() { } else if g.rot == 0.0 && g.lean == 0.0 && z == 1.0 && g.sy == 1.0 {
            // (straight: on whole pixels, its picture copied as it is)
            (wpx, hpx) = (wpx.round(), hpx.round());
            (x, y) = ((x - wpx / 2.0).round() + wpx / 2.0, (y - hpx / 2.0).round() + hpx / 2.0);
        } else if up.is_some() { y = (y - hpx / 2.0).round() + hpx / 2.0; }
        let m = Aff::of(x, y, &g, z);
        let near = 1.0 - smooth(d.abs());
        // its picture: the large one, or the strip's till that's there; it comes in softly
        let big = st.thumbs.get(&(idx | BIG_KEY)).and_then(Option::as_ref);
        let pic = big.or_else(|| st.thumbs.get(&idx).and_then(Option::as_ref));
        let come = match pic { Some(_) => { let t0 = *st.gal.came.entry(idx).or_insert_with(Instant::now); let k = part(t0, 0.0, 200.0, draw::OUT_CUBIC); if k < 1.0 { moves = true; } k } None => 0.0 };
        let current = cx.current == Some(st.list[idx].to_string_lossy().as_ref());
        let r = draw::corner_now(g.r * s, wpx, hpx);
        let (cut, r) = chamfer(&look, r, wpx, hpx, s);
        // (one beside the other: only the middle one is over the rest)
        let lift = |v: View| match v { View::Classic => near, View::Gallery => 1.0, View::Grid => 0.0 };
        let lift = if shadows && d.abs() < 1.7 { lift(kind) } else { 0.0 };
        let old = switch.as_ref().and_then(|w| w.worn.get(&idx));
        let lift = old.map_or(lift, |o| mix(o.shade, lift, sk));
        // (a solid card coming in: nothing under it, as once it's there. Worked out over all of the card
        // too, its shadow took as long as the card, at the very moment the menu opens)
        if lift > 0.0 { jobs.add(shadow_job(size, clip, &m, wpx, hpx, 40.0 * s, 16.0 * s, if cx.dark { 0.5 } else { 0.26 } * g.op * lift, (g.op > 0.995 || switch.is_some() || (k < 1.0 && own > 0.995)).then_some(r))); }
        let ring = draw::lerp(fade(t.text, 0.12), if current { t.accent } else { fade(t.accent, 0.6) }, near);
        let ring = if current && near < 1.0 { draw::lerp(fade(t.accent, 0.7), t.accent, near) } else { ring };
        let ring = ((1.5 + 0.5 * near) * s, ring);
        let ring = old.map_or(ring, |o| (mix(o.ring.0, ring.0, sk), draw::lerp(o.ring.1, ring.1, sk)));
        let mut worn = Worn { shade: lift, ring, badges: Vec::new() };
        jobs.add(card_job(size, clip, &m, wpx, hpx, &Look { pic, under: t.container, come, dim: g.dim, op: g.op, r, cut, ring: Some(ring), up }));
        // (from the grid: its badges come in as it grows)
        let badges = if from_grid { sk } else { 1.0 };
        // (its video playing in it, coming in over its still)
        if let Some((_, pv)) = st.preview.as_ref().filter(|q| q.0 == idx) {
            let k = st.gal.veil.map_or(1.0, |v| part(v.1, 0.0, 200.0, EFFECT));
            if k < 1.0 { moves = true; }
            jobs.add(card_job(size, clip, &m, wpx, hpx, &Look { pic: Some(pv), under: t.container, come: 1.0, dim: g.dim, op: g.op * k, r, cut, ring: Some(ring), up }));
        }
        let live = moving(&st.list[idx]);
        if pic.is_none() {
            // (nothing to show yet, or it can't be read: said in the middle one)
            let bad = st.thumbs.get(&(idx | BIG_KEY)).is_some_and(|q| q.is_none());
            let bad = bad && !live;
            if near > 0.6 { jobs.draw(pm); crate::cc::glyph_f(p, pm, if live { "movie" } else if bad { "broken_image" } else { "image" }, x / s, y / s - if bad { 10.0 } else { 0.0 }, 34.0, fade(t.faint, g.op), s, false);
                if bad { words(p, pm, "Can't show this picture", x / s, y / s + 22.0, g.w - 20.0, 11.0, 0, fade(t.faint, g.op), s); } }
        }
        let pop = st.gal.pop.filter(|q| q.0 == idx);
        let bounce = |badge: bool| pop.filter(|q| q.1 == badge && !over(q.2, 0.0, 360.0)).map_or(1.0, |q| { let k = (since(q.2) / draw::ms(360.0).max(0.001)).clamp(0.0, 1.0); if badge { draw::curve(POP, k) } else { 1.0 + 0.42 * (k * std::f32::consts::PI).sin() * (1.0 - k * 0.3) } });
        if pop.is_some_and(|q| !over(q.2, 0.0, 360.0)) { moves = true; }
        if current {
            let key = badge(p, t, &mut st.gal.sprites, "check", s);
            if let Some(b) = st.gal.sprites.get(&key) { let o = badge_at(11.0, r, cut, s); jobs.add(badge_job(size, clip, &m, (-wpx / 2.0 + o, -hpx / 2.0 + o), bounce(true), b, g.op * badges, g.dim)); worn.badges.push(Badge { key: key.clone(), side: (-1.0, -1.0), off: (o, o), op: badges }); }
        }
        if live {
            let gif = st.list[idx].extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
            let key = badge(p, t, &mut st.gal.sprites, if gif { "GIF" } else { "LIVE" }, s);
            if let Some(b) = st.gal.sprites.get(&key) { let (bw, bh) = (b.width() as f32 / 2.0, b.height() as f32 / 2.0); if wpx > bw * 3.0 { let o = badge_at(9.0, r, cut, s) - 9.0 * s; jobs.add(badge_job(size, clip, &m, (-wpx / 2.0 + o + bw, hpx / 2.0 - o - bh), 1.0, b, g.op * badges, g.dim)); worn.badges.push(Badge { key: key.clone(), side: (-1.0, 1.0), off: (o + bw, -o - bh), op: badges }); } }
        }
        let (bx, by, ex, ey) = m.bounds(wpx / 2.0, hpx / 2.0);
        let i = (d + at).round() as i64;
        if left >= 1.0 && k > 0.5 {
            let hit = if i == aim { Hit::Card(idx) } else { Hit::Step(i - aim) };
            // (a leaning one in steps down its side: its box reaches well over the ones beside it)
            let n = if up.is_some() { (hpx / s / 16.0).ceil().max(1.0) } else { 1.0 };
            for j in 0..n as usize {
                let (x0, x1) = if up.is_some() { let c = m.at(0.0, ((j as f32 + 0.5) / n - 0.5) * hpx).0; (c - wpx / 2.0, c + wpx / 2.0) } else { (bx, ex) };
                let (x0, x1) = ((x0 / s).max(sx), (x1 / s).min(sx + sw));
                if x1 > x0 { hits.push((x0, (by + (ey - by) * j as f32 / n) / s, x1 - x0, (ey - by) / n / s, hit)); }
            }
        }
        if near > 0.5 && left >= 1.0 {
            // (the star, on the middle one)
            let hot = st.gal.ms.to(mid("star", 0), (st.hover == Some(Hit::Star(idx))) as u8 as f32, 160.0, EFFECT);
            let down = st.gal.ms.to(mid("star", 1), (st.gal.press == Some(Hit::Star(idx))) as u8 as f32, 100.0, EFFECT);
            let key = badge(p, t, &mut st.gal.sprites, if st.gal.favs.contains(&idx) { "starred" } else { "star" }, s);
            let (u, v) = (wpx / 2.0 - badge_at(13.0, r, cut, s), -hpx / 2.0 + badge_at(13.0, r, cut, s));
            if let Some(b) = st.gal.sprites.get(&key) { jobs.add(badge_job(size, clip, &m, (u, v), (1.0 + 0.15 * hot) * (1.0 - 0.2 * down) * bounce(false), b, g.op * badges * ((near - 0.5) * 2.0), g.dim)); worn.badges.push(Badge { key: key.clone(), side: (1.0, -1.0), off: (-badge_at(13.0, r, cut, s), badge_at(13.0, r, cut, s)), op: badges * (near - 0.5) * 2.0 }); }
            let (q, w) = m.at(u, v);
            if i == aim { hits.push((q / s - 16.0, w / s - 16.0, 32.0, 32.0, Hit::Star(idx))); }
        }
        st.gal.places.insert(idx, (g, x / s, y / s));
        st.gal.worn.insert(idx, worn);
    }
    if st.gal.ms.moving { moves = true; }
    jobs.draw(pm);
    drop(jobs);
    fade_ends(pm, clip, 56.0 * s * if from_grid { sk } else { 1.0 });
    // (the strip comes in, or the one that was there turns into it)
    let strip = switch.as_ref().and_then(|w| w.strip.as_ref());
    let fresh = if from_grid && strip.is_none() { sk } else { 1.0 };
    // (what the keys and the pointer do here, on the strip's pane)
    if l.film_h > 80.0 {
        let tip = if st.gal.desk { "Browse to try them on the desktop · Enter or Apply keeps one" } else { "Drag, scroll or use the arrows · Enter or Apply puts it on" };
        words(p, pm, tip, mx, l.y + sh + 14.0, sw - 24.0, 10.0, 0, fade(t.sub, fresh), s);
    }

    // ── the strip ──
    let (tw, th) = l.thumb;
    let step = tw + 8.0;
    let all = n as f32 * step - 8.0;
    // (inside its pane, clear of the corners)
    let (lx, sw) = (sx + STRIP_IN, sw - 2.0 * STRIP_IN);
    let max = (all - sw).max(0.0);
    let to = if all <= sw { -(sw - all) / 2.0 } else { (goal as f32 * step + tw / 2.0 - sw / 2.0).clamp(0.0, max) };
    // (from one end to the other, or far along: only its last stretch is gone over)
    let away = st.gal.film.now() - to;
    if away.abs() > sw * 2.5 { st.gal.film = Tween::at(to + away.signum() * sw * 0.6); }
    if st.gal.film.goal().is_nan() { st.gal.film = Tween::at(to); } else { st.gal.film.go(to, draw::ms(420.0), QUINT); }
    if st.gal.film.moving() { moves = true; }
    let off = st.gal.film.now();
    let fy = l.y + sh + if l.film_h > 80.0 { l.film_h - th - 10.0 } else { (l.film_h - th) / 2.0 };
    let fclip = [(lx * s) as i32, ((l.y + sh) * s) as i32, ((lx + sw) * s).ceil() as i32, ((l.y + l.h) * s).ceil() as i32];
    let (a, b) = (((off / step).floor().max(0.0)) as usize, ((((off + sw) / step).ceil().max(0.0)) as usize).min(n));
    let (tpw, tph) = ((tw * s).round() as u32, (th * s).round() as u32);
    // (the ones by the middle first, then outwards: they're asked for in this order)
    let mut asks: Vec<usize> = (a.saturating_sub(3)..(b + 3).min(n)).collect();
    asks.sort_by_key(|i| i.abs_diff(goal));
    for i in asks { let k = shown[i]; keep.insert(k); let made = st.gal.films.get(&k).is_some_and(|f| f.0 >> 1 == tpw as u64 && f.0 & 1 == 1); if !made && !st.thumbs.contains_key(&k) || st.old.contains(&k) { want.push(k); } }
    if all > sw { hits.push((lx, l.y + sh, sw, l.film_h, Hit::FilmBar)); }
    for i in a..b {
        let idx = shown[i];
        let push = gone.map_or(0.0, |g| if i as f32 >= g.1 { 1.0 - g.2 } else { 0.0 });
        let x = lx + (i as f32 + push) * step - off;
        let near = (1.0 - (i as f32 - if round { nearest(at, i as f32, n) } else { at }).abs()).clamp(0.0, 1.0);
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
        lay_card(pm, fclip, &m, wpx, hpx, &Look { pic, under: t.container, come, dim: 0.86 + 0.14 * near.max(hot), op: k * fresh, r, cut, ring, up: None });
        if moving(&st.list[idx]) && k > 0.9 && fresh > 0.9 { crate::cc::glyph_f(p, pm, "movie", x + tw - 12.0, y + th - 11.0, 12.0, fade(Color::WHITE, 0.9), s, true); }
        let hx = x.max(lx);
        let hw = (x + tw).min(lx + sw) - hx;
        if hw > 2.0 { hits.push((hx, fy - 4.0, hw, th + 8.0, hit)); }
    }
    if let Some(o) = strip { o.lay(pm, 1.0 - sk); }
    let room = { let (x, y) = ((l.sx * s) as i32, ((l.y + sh) * s) as i32); [x, y, ((l.sx + l.sw) * s).ceil() as i32 - x, ((l.y + l.h) * s).ceil() as i32 - y] };
    st.gal.strip = Strip::of(pm, room, st.gal.strip.take());
    if st.gal.ms.moving { moves = true; }
    // (what's far from view let go)
    let lo = goal.min(now_on).saturating_sub(40);
    let hi = (goal.max(now_on) + 40).min(n);
    let mut near: std::collections::HashSet<usize> = shown[lo..hi].iter().copied().collect();
    near.extend(keep.iter().map(|k| k & !BIG_KEY));
    st.thumbs.retain(|k, v| if *k >= BIG_KEY { keep.contains(k) } else { v.is_none() || keep.contains(k) });
    st.gal.films.retain(|k, _| near.contains(k));
    st.gal.came.retain(|k, _| near.contains(k));
    st.tiles.clear();
    st.gal.switch = switch.and_then(|w| w.drawn(st));
    // (the names on the grid's cards leave with them)
    if st.gal.switch.is_none() { st.overlays.clear(); }
    st.gal.moving |= moves;
}

/// what's drawn of a card that leaves
struct Left<'a, 'b> { pic: Option<&'a Pixmap>, worn: Option<&'b Worn>, sprites: &'b std::collections::HashMap<String, Pixmap>, over: Option<&'a Pixmap>, dark: bool }
/// what a card wears, `k` of it: its badges, and what's written over it in the grid (`over`)
#[allow(clippy::too_many_arguments)]
fn wear<'a>(jobs: &mut Batch<'a>, size: (i32, i32), clip: [i32; 4], c: &Left<'a, '_>, m: &Aff, (w, h): (f32, f32), op: f32, dim: f32) {
    if let Some(o) = c.over { jobs.add(over_job(size, clip, m, w, o, op)); }
    for b in c.worn.iter().flat_map(|w| &w.badges) {
        if let Some(q) = c.sprites.get(&b.key) { jobs.add(badge_job(size, clip, m, (b.side.0 * w / 2.0 + b.off.0, b.side.1 * h / 2.0 + b.off.1), 1.0, q, op * b.op, dim)); }
    }
}
/// a card that isn't shown where the others go: it fades where it was, with all it had
#[allow(clippy::too_many_arguments)]
fn leaving<'a>(jobs: &mut Batch<'a>, size: (i32, i32), clip: [i32; 4], t: &Tones, c: Left<'a, '_>, g: &Geo, (x, y): (f32, f32), k: f32, s: f32) {
    let (w, h) = (g.w * s, g.h * s);
    let left = (1.0 - k) * (1.0 - k);
    if left <= 0.012 { return; }
    let m = Aff::of(x * s, y * s, g, 0.94 + 0.06 * left);
    let (cut, r) = chamfer(&draw::look(), draw::corner_now(g.r * s, w, h), w, h, s);
    if let Some(o) = c.worn.filter(|o| o.shade > 0.0) { jobs.add(shadow_job(size, clip, &m, w, h, 40.0 * s, 16.0 * s, if c.dark { 0.5 } else { 0.26 } * g.op * left * o.shade, Some(r))); }
    jobs.add(card_job(size, clip, &m, w, h, &Look { pic: c.pic, under: t.container, come: 1.0, dim: g.dim, op: g.op * left, r, cut, ring: c.worn.map(|o| o.ring), up: Some(false) }));
    wear(jobs, size, clip, &c, &m, (w, h), g.op * left, g.dim);
}
/// into the grid: the cards shown till now, on their way to their places in it (the grid itself
/// leaves them out till they're there), and the strip under them leaving
pub(super) fn fly(pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, s: f32, dark: bool) {
    let Some(w) = st.gal.switch.take() else { st.gal.strip = None; return };
    let k = w.k();
    let size = (pm.width() as i32, pm.height() as i32);
    let clip = [((l.sx - 2.0) * s) as i32, (l.y * s) as i32, ((l.sx + l.sw + 2.0) * s).ceil() as i32, ((l.y + l.h) * s).ceil() as i32];
    if let Some(o) = &w.strip { o.lay(pm, 1.0 - k); st.gal.strip = Strip::of(pm, o.at, st.gal.strip.take()); }
    let mut jobs = Batch::default();
    // (the large one last, over the others)
    let mut from: Vec<_> = w.from.iter().collect();
    from.sort_by(|a, b| a.1.0.w.total_cmp(&b.1.0.w).then(b.1.1.total_cmp(&a.1.1)).then(a.0.cmp(b.0)));
    for (&i, (g, x, y)) in from {
        let pic = st.thumbs.get(&(i | BIG_KEY)).and_then(Option::as_ref).or_else(|| st.thumbs.get(&i).and_then(Option::as_ref));
        let old = w.worn.get(&i);
        let c = Left { pic, worn: old, sprites: &st.gal.sprites, over: st.overlays.get(&i).map(|o| &o.1), dark };
        let Some(to) = st.gal.places.get_mut(&i) else { leaving(&mut jobs, size, clip, t, c, g, (*x, *y), k, s); continue };
        let now = (between(g, &to.0, k), mix(*x, to.1, k), mix(*y, to.2, k));
        *to = now;
        let (g, x, y) = now;
        let (wp, hp) = (g.w * s, g.h * s);
        let r = draw::corner_now(g.r * s, wp, hp);
        let (cut, r) = chamfer(&draw::look(), r, wp, hp, s);
        let m = Aff::of(x * s, y * s, &g, 1.0);
        // (its shadow goes, its ring turns into the one it has there)
        let shade = old.map_or(0.0, |o| o.shade * (1.0 - k));
        let end = st.gal.worn.get(&i).map_or((1.5 * s, fade(t.text, 0.12)), |o| o.ring);
        let ring = old.map_or(end, |o| (mix(o.ring.0, end.0, k), draw::lerp(o.ring.1, end.1, k)));
        if shade > 0.0 { jobs.add(shadow_job(size, clip, &m, wp, hp, 40.0 * s, 16.0 * s, if dark { 0.5 } else { 0.26 } * g.op * shade, Some(r))); }
        jobs.add(card_job(size, clip, &m, wp, hp, &Look { pic, under: t.container, come: 1.0, dim: g.dim, op: g.op, r, cut, ring: Some(ring), up: Some(false) }));
        wear(&mut jobs, size, clip, &c, &m, (wp, hp), g.op * (1.0 - k), g.dim);
        st.gal.worn.insert(i, Worn { shade, ring, badges: old.map_or_else(Vec::new, |o| o.badges.iter().map(|b| Badge { op: b.op * (1.0 - k), ..b.clone() }).collect()) });
    }
    jobs.draw(pm);
    drop(jobs);
    // (the row's soft ends draw in to the edges)
    if w.was != View::Grid { fade_ends(pm, [clip[0], clip[1], clip[2], ((l.y + l.stage_h) * s).ceil() as i32], 56.0 * s * (1.0 - k)); }
    st.gal.moving = true;
    st.gal.switch = w.drawn(st);
    if st.gal.switch.is_none() { st.gal.strip = None; }
}
/// where the grid's cards are, moved along (it was drawn on a picture of its own)
pub(super) fn places_from(st: &mut State, x: f32) { for p in st.gal.places.values_mut() { p.1 += x; } }
pub(super) fn places_clear(st: &mut State) { st.gal.places.clear(); st.gal.worn.clear(); }
/// a picture laid at (x, y), so solid, between the columns `clip`, on several cores
pub(super) fn lay_flat(pm: &mut PixmapMut, pic: &Pixmap, x: i32, y: i32, op: f32, clip: (i32, i32)) {
    let (w, h, pw) = (pm.width() as i32, pm.height() as i32, pic.width() as i32);
    let (c0, c1) = (clip.0.max(0).max(x), clip.1.min(w).min(x + pw));
    let (y0, y1) = (y.max(0), (y + pic.height() as i32).min(h));
    let k = (op.clamp(0.0, 1.0) * 256.0) as u32;
    if c1 <= c0 || y1 <= y0 || k == 0 { return; }
    let src = pic.data();
    let mut j = Batch::default();
    j.add(Some(Job { y0, y1, wide: c1 - c0, f: Box::new(move |row, out| {
        let from = ((row as i32 - y) * pw + c0 - x) as usize * 4;
        for (o, p) in out[c0 as usize * 4..c1 as usize * 4].chunks_exact_mut(4).zip(src[from..].chunks_exact(4)) {
            if p[3] == 0 { continue; }
            let a = 256 - (p[3] as u32 * k + 127) / 255;
            for (o, p) in o.iter_mut().zip(p) { *o = ((*p as u32 * k + *o as u32 * a) >> 8).min(255) as u8; }
        }
    }) }));
    j.draw(pm);
}
/// the panes on their way from the other view's to this one's
/// (on `rows`, the only ones they differ on: rows_apart)
pub(super) fn copy_between(pm: &mut PixmapMut, a: &Sparse, b: &Sparse, k: f32, rows: (i32, i32)) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    if a.len() != b.len() || b.w != w as usize || b.rows.len() != h as usize || rows.1 <= rows.0 { return; }
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    let mut j = Batch::default();
    j.add(Some(Job { y0: rows.0.max(0), y1: rows.1.min(h), wide: w, f: Box::new(move |y, out| {
        b.lay(y, out);
        let (a, b) = (a.part(y), b.part(y));
        if a == b { return; }
        let end = |r: (usize, &[u8])| r.0 + r.1.len() / 4;
        let (from, to) = if a.1.is_empty() { (b.0, end(b)) } else if b.1.is_empty() { (a.0, end(a)) } else { (a.0.min(b.0), end(a).max(end(b))) };
        for (x, o) in (from..to).zip(out[from * 4..to * 4].chunks_exact_mut(4)) {
            let was = match x.checked_sub(a.0).and_then(|i| a.1.get(i * 4..i * 4 + 4)) { Some(p) => u32::from_le_bytes([p[0], p[1], p[2], p[3]]), None => 0 };
            o.copy_from_slice(&lerp2(was, u32::from_le_bytes([o[0], o[1], o[2], o[3]]), k).to_le_bytes());
        }
    }) }));
    j.draw(pm);
}

/// from which row to which two pictures as large as each other differ (0, 0: nowhere)
pub(super) fn rows_apart(a: &Sparse, b: &Sparse) -> (i32, i32) {
    let off = |y: &usize| a.part(*y) != b.part(*y);
    let n = a.rows.len().min(b.rows.len());
    match ((0..n).find(off), (0..n).rev().find(off)) { (Some(i), Some(j)) => (i as i32, j as i32 + 1), _ => (0, 0) }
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
            (3, Filter::All) => ("animated_images", crate::i18n::tr("Nothing from Wallpaper Engine yet").to_string(), "The wallpapers you subscribe to in Steam's Workshop show up here once Steam has downloaded them."),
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

/// a grid's card's ring (px, its colour)
pub(super) fn ringed(st: &mut State, idx: usize, w: f32, c: Color) { st.gal.worn.insert(idx, Worn { shade: 0.0, ring: (w, c), badges: Vec::new() }); }

/// over everything: the card growing over the picker as it's put on, and the note of where it went
#[allow(clippy::too_many_arguments)]
pub(super) fn over_all(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, l: &Lay, wl: f32, hl: f32, s: f32) {
    let st_staged = st.staged();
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
        let (x, y) = ((if st_staged { l.sx + l.sw / 2.0 } else { l.x + l.w / 2.0 } - w / 2.0).clamp(12.0, (wl - w - 12.0).max(12.0)), if st_staged { l.y + l.stage_h } else { hl - l.edge } - h - 14.0 + dy);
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
pub(super) fn begin(st: &mut State) { let engine = st.engine_tab(); st.gal.engine = engine; let g = &mut st.gal; g.mc.begin(); g.mr.begin(); g.ms.begin(); g.moving = false; g.again = None; }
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
        let f = |tab, k, hue: Option<&std::collections::HashSet<usize>>, q| pick(&l, tab, k, &favs, &past, hue, q, true);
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
        // (Wallpaper Engine's only in their own tab, unless that's off: then with the videos)
        let e: Vec<PathBuf> = ["/w/Live/city.mp4", "/s/workshop/content/431960/7/a.mp4", "/s/workshop/content/431960/8/project.json"].iter().map(PathBuf::from).collect();
        let g = |tab, k, apart| pick(&e, tab, k, &set(&[0, 1]), &[], None, "", apart);
        assert_eq!((g(1, Filter::All, true), g(3, Filter::All, true)), (vec![0], vec![1, 2]));
        assert_eq!(g(1, Filter::All, false), [0, 1, 2]);
        assert_eq!((g(2, Filter::All, true), g(2, Filter::Video, true)), (vec![0, 1], vec![0]));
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
        }
        let g = gallery(1.0, 300.0).1;
        assert!((g.w - 222.0).abs() < 0.01 && (g.h - 252.0).abs() < 0.01 && (g.rot.to_degrees() - 15.0).abs() < 0.01 && (g.dim - 0.55).abs() < 0.01);
        assert!((gallery(0.0, 300.0).1.w - 533.33).abs() < 0.01);
    }

    /// the classic row's cards never lie over each other, and the space between them stays the same
    /// while they pass
    #[test]
    fn the_classic_row_has_no_gaps() {
        for f in 0..=20 {
            let f = f as f32 / 20.0;
            let v: Vec<_> = (-4..=4).map(|i| classic(i as f32 - f, 800.0)).collect();
            for p in v.windows(2) { let gap = (p[1].0 - p[1].1.w / 2.0) - (p[0].0 + p[0].1.w / 2.0); assert!((gap - SPLIT).abs() < 0.05, "{f}: {gap}"); }
        }
    }

    /// a leaning card's picture isn't bent, and the quick way over it is the careful one
    #[test]
    fn a_leaning_card_s_picture_stays_upright() {
        let mut pic = Pixmap::new(160, 60).unwrap();
        for (i, x) in pic.data_mut().chunks_exact_mut(4).enumerate() { x.copy_from_slice(&[(i % 160) as u8, (i / 160) as u8 * 4, 77, 255]); }
        let draw = |at: f32, dim: f32, still: bool| {
            let mut out = plain(200, 80, [0, 0, 0, 255]);
            let m = Aff { x: 100.0 + at, y: 40.0, a: 1.0, b: 0.0, c: -0.35, d: 1.0 };
            lay_card(&mut out.as_mut(), [0, 0, 200, 80], &m, 80.0, 60.0, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim, op: 1.0, r: 0.0, cut: false, ring: None, up: Some(still) });
            out
        };
        let whole = draw(0.0, 1.0, true);
        for y in [14usize, 39, 66] { for x in 85..115usize { let g = &whole.data()[(y * 200 + x) * 4..][..4]; assert_eq!(g, [x as u8 - 20, (y as u8 - 10) * 4, 77, 255], "{x},{y}"); } }
        // (half a pixel on: the middling of the two; dimmed: half as bright)
        let half = draw(0.5, 0.5, false);
        for x in 90..110usize { let g = half.data()[(40 * 200 + x) * 4]; assert!((g as f32 - (x as f32 - 20.5) / 2.0).abs() <= 1.0, "{x}: {g}"); }
        // (standing still it's on whole pixels wherever it is)
        let g = draw(0.5, 1.0, true); assert!((90..110usize).all(|x| { let v = g.data()[(40 * 200 + x) * 4]; v as usize == x - 20 || v as usize == x - 21 }));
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

    /// a picture laid over another: its own where it's solid, the one under it where it's clear
    #[test]
    fn a_flat_picture_covers_what_it_should() {
        let mut out = plain(40, 20, [10, 20, 30, 255]);
        let mut top = plain(20, 10, [200, 100, 50, 255]);
        for p in top.data_mut().chunks_exact_mut(4).take(40) { p.copy_from_slice(&[0, 0, 0, 0]); }
        lay_flat(&mut out.as_mut(), &top, 15, 5, 1.0, (0, 30));
        let px = |o: &Pixmap, x: usize, y: usize| o.data()[(y * 40 + x) * 4..][..4].to_vec();
        assert_eq!((px(&out, 16, 5), px(&out, 31, 9), px(&out, 14, 9), px(&out, 16, 15)), (vec![10, 20, 30, 255], vec![10, 20, 30, 255], vec![10, 20, 30, 255], vec![10, 20, 30, 255]));
        assert!(px(&out, 20, 9).iter().zip([200u8, 100, 50, 255]).all(|(a, b)| a.abs_diff(b) <= 1), "{:?}", px(&out, 20, 9));
        let mut half = plain(40, 20, [10, 20, 30, 255]);
        lay_flat(&mut half.as_mut(), &top, 15, 5, 0.5, (0, 40));
        assert!(px(&half, 20, 9).iter().zip([105u8, 60, 40, 255]).all(|(a, b)| a.abs_diff(b) <= 1), "{:?}", px(&half, 20, 9));
    }

    /// a card between two views is one of them at each end, and one turned and leaning still shows
    /// nothing but its picture
    #[test]
    fn a_card_goes_from_one_view_to_another() {
        let (a, b) = (classic(1.0, 300.0).1, gallery(1.0, 300.0).1);
        assert_eq!((between(&a, &b, 0.0), between(&a, &b, 1.0)), (a, b));
        let pic = plain(320, 180, [200, 100, 50, 255]);
        for k in [0.0f32, 0.3, 0.6, 1.0] {
            let g = between(&a, &b, k);
            let mut out = plain(500, 500, [0, 0, 0, 0]);
            lay_card(&mut out.as_mut(), [0, 0, 500, 500], &Aff::of(250.0, 250.0, &g, 1.0), g.w, g.h, &Look { pic: Some(&pic), under: Color::WHITE, come: 1.0, dim: 1.0, op: 1.0, r: 0.0, cut: false, ring: None, up: Some(false) });
            let whole = out.data().chunks_exact(4).filter(|p| p[3] == 255).inspect(|p| assert!(p[0].abs_diff(200) <= 1 && p[1].abs_diff(100) <= 1)).count() as f32;
            assert!((whole / (g.w * g.h) - 1.0).abs() < 0.03, "{k}: {whole} of {}", g.w * g.h);
        }
    }

    /// a card leaving, and the strip under the cards: in the first picture as they were, in the last gone
    #[test]
    fn what_leaves_starts_as_it_was_and_ends_as_nothing() {
        let mut out = plain(60, 40, [10, 20, 30, 255]);
        let kept = Strip::of(&mut out.as_mut(), [10, 20, 40, 15], None).unwrap();
        for (k, want) in [(1.0f32, 10u8), (0.0, 200), (0.5, 105)] {
            let mut now = plain(60, 40, [200, 200, 200, 255]);
            kept.lay(&mut now.as_mut(), k);
            let at = |x: usize, y: usize| now.data()[(y * 60 + x) * 4];
            assert_eq!((at(9, 25), at(50, 25), at(20, 19), at(20, 35)), (200, 200, 200, 200), "only its own room");
            assert!(at(10, 20).abs_diff(want) <= 1 && at(49, 34).abs_diff(want) <= 1, "{k}: {}", at(10, 20));
        }
        // (one that's nearly gone isn't drawn at all; one just setting off is all there)
        let (l, badge) = (Geo { w: 20.0, h: 20.0, rot: 0.0, lean: 0.0, sy: 1.0, dim: 1.0, op: 1.0, r: 0.0 }, std::collections::HashMap::new());
        let (pic, over) = (plain(20, 20, [200, 0, 0, 255]), plain(20, 20, [0, 90, 0, 255]));
        for (k, want) in [(0.0f32, [0u8, 90, 0, 255]), (0.95, [0, 0, 0, 0])] {
            let mut out = plain(40, 40, [0, 0, 0, 0]);
            let mut j = Batch::default();
            let t = super::super::tones(&crate::draw::Painter::new());
            leaving(&mut j, (40, 40), [0, 0, 40, 40], &t, Left { pic: Some(&pic), worn: None, sprites: &badge, over: Some(&over), dark: true }, &l, (20.0, 20.0), k, 1.0);
            j.draw(&mut out.as_mut());
            assert_eq!(out.data()[(20 * 40 + 20) * 4..][..4], want, "{k}");
        }
    }

    /// a row that goes round takes the short way
    #[test]
    fn a_round_row_takes_the_short_way() {
        assert_eq!((nearest(-0.3, 9.0, 10), nearest(9.4, 0.0, 10), nearest(4.0, 6.0, 10), nearest(23.0, 2.0, 10)), (9.7, -0.6000004, 4.0, 3.0));
    }

    #[test]
    fn everything_has_a_place_on_any_screen() {
        for (w, h) in [(600.0, 420.0), (720.0, 500.0), (944.0, 668.0), (1200.0, 620.0), (1286.0, 668.0), (1560.0, 860.0), (1280.0, 720.0), (1366.0, 768.0), (1707.0, 960.0), (1920.0, 1080.0), (1080.0, 1920.0), (2560.0, 1440.0), (3440.0, 1440.0), (3840.0, 2160.0)] {
            for (edge, one, screens) in [(12.0, false, 1), (24.0, false, 3), (12.0, true, 2), (24.0, true, 4)] {
                let l = lay(w, h, edge, one, None, screens);
                assert!(l.w > 300.0 && l.stage_h > 120.0 && l.h > 200.0, "{w}x{h}: {l:?}");
                assert!((l.x + l.w - (w - edge)).abs() < 0.01 && (l.y + l.h - (h - if h < 560.0 { 6.0 } else { edge })).abs() < 0.01);
                // (one under the other, nothing on top of anything)
                assert!(l.top + HEAD <= l.bar_y && (l.one || l.bar_y + BAR <= l.row_y) && l.row_y + l.row_h <= l.y && l.edge + l.rail < l.x, "{w}x{h}: {l:?}");
                assert!(l.stage_h + l.film_h <= l.h + 0.01 && l.thumb.1 + 8.0 <= l.film_h, "{w}x{h}: {l:?}");
                // (the rail beside the cards and over the strip; the cards' middle the screen's, where
                // they go behind it)
                let behind = l.sx < l.x;
                assert!(l.rail_y >= l.y && l.rail_y + l.rail_h <= l.y + if behind { l.stage_h - 4.0 } else { l.h + 0.01 }, "{w}x{h}: {l:?}");
                assert!(!behind || (l.sx + l.sw / 2.0 - w / 2.0).abs() < 0.01 && l.rail_h >= 370.0, "{w}x{h}: {l:?}");
                for kind in [View::Classic, View::Gallery] {
                    let ch = card_h(kind, l.w, l.stage_h);
                    assert!(ch > 90.0 && ch * 1.04 < l.stage_h && ch * 16.0 / 9.0 < l.w, "{w}x{h}: {ch} in {l:?}");
                    // (the middle one never behind the rail)
                    let g = if kind == View::Classic { classic(0.0, ch) } else { gallery(0.0, ch) }.1;
                    assert!(l.sx + l.sw / 2.0 - (g.w + g.h * g.lean.abs()) / 2.0 > l.edge + l.rail, "{w}x{h}: {g:?} in {l:?}");
                    // (from end to end: with the first card out of view past the room's side)
                    let n = in_view(kind, ch, l.sw);
                    assert!((2.0..24.0).contains(&n), "{w}x{h}: {n}");
                }
                let (x, wide) = empty_room(&l, true);
                assert!(x > l.edge + l.rail && wide > 280.0 && x + wide <= w, "{w}x{h}: {x} {wide} {l:?}");
            }
        }
    }

    /// all in one bar: the cards get the room the other bars had, still nothing on top of anything
    #[test]
    fn one_bar_leaves_the_cards_more_room() {
        for (w, h) in [(1366.0, 768.0), (1707.0, 960.0), (1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0)] {
            let bar = Pack { title: true, fit: 0, desk: true, live: true, count: true, tw: 64.0, x: 700.0, end: w - 160.0 };
            let (l, was) = (lay(w, h, 12.0, false, Some(bar), 2), lay(w, h, 12.0, false, None, 2));
            assert!(l.bar.is_some() && l.row_y == l.bar_y && l.top + l.head <= l.y && l.row_y + l.row_h <= l.y, "{w}x{h}: {l:?}");
            assert!(l.stage_h > was.stage_h + 60.0 && l.rail_y >= l.y && l.y + l.h <= h, "{w}x{h}: {l:?}");
        }
        assert!(lay(700.0, 500.0, 12.0, false, Some(Pack { title: true, fit: 0, desk: true, live: true, count: true, tw: 64.0, x: 0.0, end: 600.0 }), 1).bar.is_none(), "a small one keeps its own");
    }

    /// a card behind the rail: all of it gone under the rail, whole beside it, a corner's edge both
    #[test]
    fn the_rail_lies_over_the_cards() {
        let mut p = plain(40, 20, [0, 0, 0, 0]);
        for y in 4..16 { for x in 5..15 { p.data_mut()[(y * 40 + x) * 4..][..4].copy_from_slice(&[10, 20, 30, 128]); } }
        let was = p.data().to_vec();
        let mut o = Over::default();
        let pane = |m: &mut PixmapMut| for (i, q) in m.data_mut().chunks_exact_mut(4).enumerate() { q[3] = if i == 0 { 100 } else { 255 }; };
        o.lift(&mut p.as_mut(), [5, 4, 15, 16], "a", pane);
        assert!(p.data().iter().all(|v| *v == 0));
        o.lay(&mut p.as_mut());
        assert_eq!(p.data(), &was[..]);
        o.lift(&mut p.as_mut(), [5, 4, 15, 16], "a", pane);
        for q in p.data_mut().chunks_exact_mut(4) { q.copy_from_slice(&[200, 100, 50, 255]); }
        o.lay(&mut p.as_mut());
        let at = |x: usize, y: usize| { let i = (y * 40 + x) * 4; [p.data()[i], p.data()[i + 1], p.data()[i + 2], p.data()[i + 3]] };
        assert_eq!((at(4, 4), at(8, 8), at(14, 15)), ([200, 100, 50, 255], [10, 20, 30, 128], [10, 20, 30, 128]));
        assert_eq!(at(5, 4), [10 + 122, 20 + 61, 30 + 30, 255]);
    }

    #[test]
    fn views_are_kept_by_name() {
        for v in [View::Gallery, View::Classic, View::Grid] { assert_eq!(View::of(Some(v.name())), v); }
        // (the coverflow of before, or nothing set: the gallery)
        assert_eq!((View::of(Some("flow")), View::of(None)), (View::Gallery, View::Gallery));
    }

    /// the cards fade out at both ends of their room alone, evenly, and only there
    #[test]
    fn the_cards_room_fades_out_at_its_ends() {
        let mut p = plain(100, 20, [200, 100, 50, 255]);
        fade_ends(&mut p.as_mut(), [10, 5, 90, 15], 20.0);
        let a = |x: usize, y: usize| p.data()[(y * 100 + x) * 4 + 3];
        for y in [0, 4, 15, 19] { for x in 0..100 { assert_eq!(a(x, y), 255); } }
        assert!(a(10, 8) < 8 && a(89, 8) < 8 && a(9, 8) == 255 && a(90, 8) == 255);
        for i in 0..19 { assert!(a(10 + i, 8) <= a(11 + i, 8) && a(10 + i, 8) == a(89 - i, 8)); }
        assert!((30..70).all(|x| a(x, 8) == 255));
        // (no room at all, or some of it off the picture: nothing drawn past it)
        fade_ends(&mut p.as_mut(), [-20, -5, 140, 60], 20.0);
        fade_ends(&mut p.as_mut(), [50, 5, 50, 15], 20.0);
    }

    fn lay_shadow(pm: &mut PixmapMut, clip: [i32; 4], m: &Aff, w: f32, h: f32, (soft, down): (f32, f32), dark: f32, whole: Option<f32>) { let mut b = Batch::default(); b.add(shadow_job((pm.width() as i32, pm.height() as i32), clip, m, w, h, soft, down, dark, whole)); b.draw(pm); }
    fn plain(w: u32, h: u32, c: [u8; 4]) -> Pixmap { let mut p = Pixmap::new(w, h).unwrap(); for x in p.data_mut().chunks_exact_mut(4) { x.copy_from_slice(&c); } p }

    #[test]
    fn a_straight_card_is_its_picture_and_nothing_outside_it() {
        let mut pic = Pixmap::new(40, 20).unwrap();
        for (i, x) in pic.data_mut().chunks_exact_mut(4).enumerate() { x.copy_from_slice(&[(i % 40) as u8 * 5, (i / 40) as u8 * 9, 77, 255]); }
        let mut out = plain(60, 40, [1, 2, 3, 255]);
        let m = Aff { x: 30.0, y: 20.0, a: 1.0, b: 0.0, c: 0.0, d: 1.0 };
        lay_card(&mut out.as_mut(), [0, 0, 60, 40], &m, 40.0, 20.0, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: 1.0, op: 1.0, r: 0.0, cut: false, ring: None, up: None });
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
            lay_card(&mut out.as_mut(), [20, 0, 100, 90], &Aff::of(60.0, 45.0, &g, 1.0), 64.0, 36.0, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: 0.5, op, r: 8.0, cut: false, ring: None, up: None });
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
            if shadow { lay_shadow(&mut out.as_mut(), clip, &m, w, h, (80.0, 32.0), 0.5 * g.op, (g.op > 0.995).then_some(28.0)); }
            if card { lay_card(&mut out.as_mut(), clip, &m, w, h, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: g.dim, op: g.op, r: 28.0, cut: false, ring: Some((3.0, Color::WHITE)), up: None }); }
        };
        for (name, c, s) in [("cards", true, false), ("shadows", false, true), ("both", true, true)] {
            let mut v: Vec<f32> = (0..60).map(|_| { let t = Instant::now(); go(&mut out, c, s); since(t) * 1000.0 }).collect();
            v.sort_by(f32::total_cmp);
            println!("{name}: median {:.1} ms, worst {:.1}", v[30], v[59]);
        }
    }

    /// a whole picture's cards on a 1440p screen, moving and still, both ways of showing them
    #[test]
    #[ignore]
    fn stage_speed() {
        let mut out = plain(2560, 1440, [20, 20, 24, 255]);
        let clip = [290, 205, 2550, 1300];
        for kind in [View::Classic, View::Gallery] {
            let ch = card_h(kind, 2250.0, 1100.0).round();
            let pic = plain((ch * 16.0 / 9.0).round() as u32, ch as u32, [200, 100, 50, 255]);
            for (name, f) in [("still", 0.0f32), ("moving", 0.37)] {
                let mut v: Vec<f32> = (0..80).map(|_| {
                    let t = Instant::now();
                    let n = in_view(kind, ch, 2250.0) as i32;
                    let mut b = Batch::default();
                    let mut all: Vec<f32> = (-n..=n).map(|i| i as f32 - f).collect();
                    all.sort_by(|a, b| b.abs().total_cmp(&a.abs()));
                    for d in all {
                        let (x, g) = if kind == View::Classic { classic(d, ch) } else { gallery(d, ch) };
                        let m = Aff::of(1420.0 + x, 750.0, &g, 1.0);
                        let (size, up) = ((2560, 1440), (kind == View::Classic).then_some(f == 0.0));
                        if d.abs() < 1.7 { b.add(shadow_job(size, clip, &m, g.w, g.h, 40.0, 16.0, 0.5, Some(g.r))); }
                        b.add(card_job(size, clip, &m, g.w, g.h, &Look { pic: Some(&pic), under: Color::BLACK, come: 1.0, dim: g.dim, op: g.op, r: g.r, cut: false, ring: Some((1.5, Color::WHITE)), up }));
                    }
                    b.draw(&mut out.as_mut());
                    since(t) * 1000.0
                }).collect();
                v.sort_by(f32::total_cmp);
                println!("{} {name}: median {:.2} ms, worst {:.2}", kind.name(), v[40], v[79]);
            }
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
                lay_shadow(&mut o.as_mut(), [0, 0, 400, 300], &m, 240.0, 140.0, (40.0, 16.0), 0.5, whole);
                lay_card(&mut o.as_mut(), [0, 0, 400, 300], &m, 240.0, 140.0, &Look { pic: None, under: Color::BLACK, come: 0.0, dim: 1.0, op: 1.0, r, cut: false, ring: None, up: None });
                o
            };
            let (a, b) = (draw(Some(r)), draw(None));
            let off: Vec<(usize, usize, u8)> = a.data().iter().zip(b.data()).enumerate().filter(|(_, (x, y))| x.abs_diff(**y) > 2).map(|(i, (x, y))| (i / 4 % 400, i / 1600, x.abs_diff(*y))).collect();
            assert!(off.is_empty(), "{r} {rot}: {} off, {:?}", off.len(), &off[..off.len().min(6)]);
        } }
    }

    #[test]
    fn eight_at_a_time_is_the_same_as_one() {
        let (pw, ph) = (97usize, 61usize);
        let mut seed = 7u32;
        let mut next = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
        let src: Vec<u8> = (0..pw * ph * 4).map(|_| next() as u8).collect();
        for (n, at, step) in [(16usize, (0i32, 0i32), (65536i32, 0i32)), (57, (3000, 70000), (90123, 21001)), (83, (5 << 16, 40 << 16), (51234, -23456)), (64, (90 << 16, 3 << 16), (-65000, 33000))] {
            for (dim, op) in [(256u32, 256u32), (171, 256), (256, 90), (33, 201), (0, 1)] {
                let was: Vec<u8> = (0..n * 4).map(|_| next() as u8).collect();
                let (mut a, mut b) = (was.clone(), was);
                run::<true, true>(&mut a, &src, pw, at, step, dim, op); run1::<true, true>(&mut b, &src, pw, at, step, dim, op);
                assert_eq!(a, b, "{n} {at:?} {step:?} {dim} {op}");
                run::<false, false>(&mut a, &src, pw, at, step, dim, op); run1::<false, false>(&mut b, &src, pw, at, step, dim, op);
                assert_eq!(a, b);
            }
        }
    }

    #[test]
    fn rows_two_pictures_differ_on() {
        let a = vec![0u8; 80];
        let mut b = a.clone();
        let of = |v: &[u8]| Sparse::of(None, v, 2);
        assert_eq!(rows_apart(&of(&a), &of(&b)), (0, 0));
        (b[17], b[43]) = (1, 1);
        assert_eq!(rows_apart(&of(&a), &of(&b)), (2, 6));
    }

    /// kept without what's clear, it's laid back as it was, whatever it's laid over; and one
    /// going to another is each pixel on its way
    #[test]
    fn a_picture_kept_without_its_clear_parts_is_the_same() {
        let (w, h) = (75usize, 40usize);
        let mut n = 7u32;
        let mut next = || { n = n.wrapping_mul(1664525).wrapping_add(1013904223); n >> 8 };
        let mut pic = |boxes: &[[usize; 4]]| { let mut v = vec![0u8; w * h * 4]; for &[x, y, bw, bh] in boxes { for yy in y..y + bh { for xx in x..x + bw { v[(yy * w + xx) * 4..][..4].copy_from_slice(&(next() | 1).to_le_bytes()); } } } v };
        let a = pic(&[[0, 0, 75, 3], [2, 5, 9, 30], [74, 20, 1, 1], [73, 30, 2, 4]]);
        let b = pic(&[[10, 1, 20, 3], [2, 5, 9, 12], [40, 36, 30, 4]]);
        let (sa, sb) = (Sparse::of(None, &a, w), Sparse::of(None, &b, w));
        assert!(sa.px.len() < a.len() && sa.len() == a.len());
        let mut out = vec![9u8; a.len()];
        copy_all(&mut PixmapMut::from_bytes(&mut out, w as u32, h as u32).unwrap(), &sa);
        assert!(out == a);
        // (another in its room)
        let sa = Sparse::of(Some(sb), &a, w);
        let sb = Sparse::of(None, &b, w);
        for k in [0.0, 0.3, 1.0] {
            let mut out = vec![9u8; a.len()];
            copy_between(&mut PixmapMut::from_bytes(&mut out, w as u32, h as u32).unwrap(), &sa, &sb, k, (0, h as i32));
            let kk = (k * 256.0) as u32;
            for ((o, a), b) in out.chunks_exact(4).zip(a.chunks_exact(4)).zip(b.chunks_exact(4)) {
                let u = |p: &[u8]| u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                assert_eq!(u(o), if a == b { u(b) } else { lerp2(u(a), u(b), kk) });
            }
        }
    }

    #[test]
    fn a_small_picture_is_the_middling_of_the_large_one() {
        let s = shrink(&plain(384, 240, [10, 200, 30, 255]), 96, 54).unwrap();
        assert_eq!((s.width(), s.height()), (96, 54));
        assert!(s.data().chunks_exact(4).all(|p| p == [10, 200, 30, 255]));
    }
}
