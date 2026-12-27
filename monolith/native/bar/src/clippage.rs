//! The Clips window as it's drawn (`monolith clips`): the clips you saved, and one of them open: it
//! plays, its two handles say which part is meant, and that part is kept alone or cut out. What a
//! press does is clipwin.rs's.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use tiny_skia::{Color, FilterQuality, Mask, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::clips::{self, Clip, Cut};
use crate::draw::Painter;

pub const W: u32 = 1080;
pub const H: u32 = 740;
const COLS: usize = 4;
const GAP: f32 = 14.0;
/// the timeline's height
const TL: f32 = 50.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Close, Back, Folder, Prefs, On, Card(usize), Title, Play, Mute, Line, From, To, Cut(Cut), File, Link, Show, Delete, Last(usize), Go, No, Again, Browse, Sheet, Fix,
    /// the list: which are shown, how, found by words; one starred, chosen; what's done with the chosen
    Tab(usize), Order, Find, StarOf(usize), Choose(usize), Join, Bin, Unchoose,
    /// one open: starred, the one beside it, how fast it plays, a moment gone to, a picture taken of it
    Star, Prev, Next, Speed, Mark(usize), Grab,
    /// a version of it: its box, and what's chosen there
    Version, Shape(u8), Fits(u8), Slow(u8), Heard(u8), Words, Top, Make, Anew }

/// what's asked about, or came of it
#[derive(Clone, PartialEq, Debug)]
pub enum Sheet { None, Ask, Done(String), Version }

/// a picture of a clip, and it as last drawn: its size and corners in pixels
struct Pic { src: Pixmap, cut: Option<((u32, u32, u32), Pixmap)>, bit: Option<((u32, u32, u32, u32), Pixmap)> }

pub const SHAPES: [(clips::Shape, &str); 4] = [(clips::Shape::Same, "As it is"), (clips::Shape::Tall, "Tall"), (clips::Shape::TallWhole, "Tall, all of it"), (clips::Shape::Square, "Square")];
pub const FITS: [(clips::Fit, &str); 5] = [(clips::Fit::Full, "Full quality"), (clips::Fit::Mb(10), "10 MB"), (clips::Fit::Mb(25), "25 MB"), (clips::Fit::Mb(50), "50 MB"), (clips::Fit::Gif, "GIF")];
pub const SLOWS: [(f64, &str); 5] = [(0.25, "0.25×"), (0.5, "0.5×"), (1.0, "1×"), (1.5, "1.5×"), (2.0, "2×")];
pub const HEARDS: [(clips::Heard, &str); 3] = [(clips::Heard::All, "All of it"), (clips::Heard::NoMic, "Without your voice"), (clips::Heard::Off, "None")];

pub struct State {
    pub clips: Vec<Clip>, pub scroll: f32, pub max_scroll: f32, pub glide: crate::draw::Glide, pub hover: Option<Hit>,
    pics: HashMap<PathBuf, Pic>, strips: HashMap<PathBuf, Pic>,
    /// one open: which file, where it plays, from where to where
    pub open: Option<PathBuf>, pub t: f64, pub long: f64, pub paused: bool, pub muted: bool, pub from: f64, pub to: f64, pub broken: Option<String>,
    /// the handle or the playing place in hand
    pub held: Option<Hit>,
    /// a new name being written
    pub typing: Option<String>,
    /// something being made of it: what, how far; and what came of the last (said until something else is done)
    pub job: Option<(&'static str, f32)>, pub note: Option<(String, bool)>,
    /// the list as it's shown: which of `clips`, in which order; what it's narrowed to; those chosen
    pub shown: Vec<usize>, pub show: clips::Show, pub find: String, pub finding: bool, pub order: usize, pub chosen: Vec<PathBuf>, games: Vec<(String, usize)>,
    /// the pointer's place across the card it's on (0..STRIP): its picture there
    pub peek: Option<(usize, u32)>, recent: Vec<PathBuf>, pub cards: Vec<(f32, f32, usize)>,
    /// the version being thought of, its words being written; how fast it plays here
    pub make: clips::Make, pub wording: bool, pub speed: usize,
    /// the link in the box was only just made (and copied), not an older one
    pub linked: bool,
    pub sheet: Sheet, pub lasts: usize, pub sure: Option<Instant>,
    /// the line under the title of the list: keeping or why not; and whether it's a fault that can be put right
    pub status: String, pub on: bool, pub fix: bool,
    /// all of it but the video and the playing place, as last drawn: while it plays only those are new
    base: Option<Vec<u8>>, pub video: [f32; 4], line: [f32; 4],
}

impl State {
    pub fn new(l: Vec<Clip>) -> State {
        State { clips: l, scroll: 0.0, max_scroll: 0.0, glide: Default::default(), hover: None, pics: HashMap::new(), strips: HashMap::new(), open: None, t: 0.0, long: 0.0, paused: true, muted: false, from: 0.0, to: 0.0, broken: None,
            shown: Vec::new(), show: clips::Show::All, find: String::new(), finding: false, order: 0, chosen: Vec::new(), games: Vec::new(), peek: None, recent: Vec::new(), cards: Vec::new(), make: Default::default(), wording: false, speed: 2, linked: false,
            held: None, typing: None, job: None, note: None, sheet: Sheet::None, lasts: 3, sure: None, status: String::new(), on: false, fix: false, base: None, video: [0.0; 4], line: [0.0; 4] }
    }
    pub fn stale(&mut self) { self.base = None; }
    /// the list put in order again: after a clip came or went, or something else is looked for
    pub fn arrange(&mut self) {
        self.games = clips::games(&self.clips);
        if let clips::Show::Game(g) = &self.show { if !self.games.iter().any(|x| x.0 == *g) { self.show = clips::Show::All; } }
        self.shown = clips::pick(&self.clips, &self.show, &self.find, self.order);
        let there: std::collections::HashSet<&PathBuf> = self.clips.iter().map(|c| &c.path).collect();
        self.chosen.retain(|p| there.contains(p));
        self.peek = None;
        self.stale();
    }
    pub fn tabs(&self) -> Vec<(clips::Show, String)> {
        let mut l = vec![(clips::Show::All, crate::i18n::tr("All").to_string())];
        if self.show == clips::Show::Fav || self.clips.iter().any(|c| c.note.fav) { l.push((clips::Show::Fav, crate::i18n::tr("Favourites").to_string())); }
        l.extend(self.games.iter().map(|g| (clips::Show::Game(g.0.clone()), crate::i18n::theirs(&g.0))));
        l
    }
    /// the one before or after the open one, as the list has them
    pub fn beside(&self, on: bool) -> Option<PathBuf> {
        let o = self.open.as_ref()?;
        let n = self.shown.iter().position(|i| self.clips[*i].path == *o)?;
        let n = if on { n + 1 } else { n.checked_sub(1)? };
        self.shown.get(n).map(|i| self.clips[*i].path.clone())
    }
    pub fn has_strip(&self, p: &PathBuf) -> bool { self.strips.contains_key(p) }
    /// what's being written now, if anything is
    pub fn written(&mut self) -> Option<&mut String> {
        if self.typing.is_some() { self.typing.as_mut() } else if self.wording { Some(&mut self.make.text) } else if self.finding && self.open.is_none() { Some(&mut self.find) } else { None }
    }
    pub fn clip(&self) -> Option<&Clip> { let o = self.open.as_ref()?; self.clips.iter().find(|c| c.path == *o) }
    pub fn whole(&self) -> bool { self.from <= 0.02 && self.to >= self.long - 0.02 }
    pub fn has_pic(&self, p: &PathBuf) -> bool { self.pics.contains_key(p) }
    pub fn put_pic(&mut self, p: PathBuf, mut pic: Pixmap, strip: bool) {
        // (the menus' pixels are blue first)
        for q in pic.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
        if strip {
            // (the last few only: they're a megabyte and a half each)
            self.recent.retain(|q| *q != p);
            self.recent.push(p.clone());
            while self.recent.len() > 6 { let i = self.recent.iter().position(|q| self.open.as_ref() != Some(q)).unwrap_or(0); let q = self.recent.remove(i); self.strips.remove(&q); }
        }
        if strip { &mut self.strips } else { &mut self.pics }.insert(p, Pic { src: pic, cut: None, bit: None });
        self.stale();
    }
    /// pictures of clips that are gone let go of; the strip of the open one only
    pub fn tidy(&mut self) {
        let there: std::collections::HashSet<&PathBuf> = self.clips.iter().map(|c| &c.path).collect();
        self.pics.retain(|p, _| there.contains(p));
        self.strips.retain(|p, _| there.contains(p));
        self.recent.retain(|p| there.contains(p));
    }
    /// one renamed: its pictures go with it
    pub fn moved(&mut self, from: &std::path::Path, to: &std::path::Path) {
        if let Some(p) = self.pics.remove(from) { self.pics.insert(to.into(), p); }
        if let Some(p) = self.strips.remove(from) { self.strips.insert(to.into(), p); self.recent.retain(|q| q != from); self.recent.push(to.into()); }
    }
    /// how far along the timeline x is: seconds
    pub fn at_x(&self, x: f32) -> f64 { ((x - self.line[0]) / self.line[2].max(1.0)).clamp(0.0, 1.0) as f64 * self.long }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

impl Pic {
    /// it at `w`×`h` with round corners
    fn sized(&mut self, w: u32, h: u32, r: f32) -> Option<&Pixmap> {
        let key = (w, h, r.round() as u32);
        if self.cut.as_ref().is_none_or(|c| c.0 != key) {
            let mut out = Pixmap::new(w.max(1), h.max(1))?;
            let (sw, sh) = (self.src.width() as f32, self.src.height() as f32);
            out.draw_pixmap(0, 0, self.src.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(w as f32 / sw, h as f32 / sh), None);
            if r > 0.5 { let mut m = Mask::new(w.max(1), h.max(1))?; crate::faces::round_mask(&mut m, 0.0, 0.0, w as f32, h as f32, r); out.apply_mask(&m); }
            self.cut = Some((key, out));
        }
        self.cut.as_ref().map(|c| &c.1)
    }
    /// the strip's `n`th picture at that size
    fn part(&mut self, n: u32, w: u32, h: u32, r: f32) -> Option<&Pixmap> {
        let key = (n, w, h, r.round() as u32);
        if self.bit.as_ref().is_none_or(|c| c.0 != key) {
            let b = clips::strip_part(n);
            let mut out = Pixmap::new(w.max(1), h.max(1))?;
            let (kx, ky) = (w as f32 / b[2] as f32, h as f32 / b[3] as f32);
            out.draw_pixmap(0, 0, self.src.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(kx, ky).post_translate(-(b[0] as f32) * kx, 0.0), None);
            if r > 0.5 { let mut m = Mask::new(w.max(1), h.max(1))?; crate::faces::round_mask(&mut m, 0.0, 0.0, w as f32, h as f32, r); out.apply_mask(&m); }
            self.bit = Some((key, out));
        }
        self.bit.as_ref().map(|c| &c.1)
    }
}

/// "Today 19:30", "25 Dec 19:30"
pub fn when(at: u64) -> String {
    let (n, t) = unsafe {
        let mut a: libc::tm = std::mem::zeroed(); let mut b: libc::tm = std::mem::zeroed();
        let (now, then) = (libc::time(std::ptr::null_mut()), at as libc::time_t);
        libc::localtime_r(&now, &mut a); libc::localtime_r(&then, &mut b);
        (a, b)
    };
    let hm = format!("{:02}:{:02}", t.tm_hour, t.tm_min);
    if (n.tm_year, n.tm_yday) == (t.tm_year, t.tm_yday) { return format!("{} {hm}", crate::i18n::tr("Today")); }
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let d = format!("{} {}", t.tm_mday, crate::i18n::tr(M[t.tm_mon.clamp(0, 11) as usize]));
    if n.tm_year == t.tm_year { format!("{d} {hm}") } else { format!("{d} {}", t.tm_year + 1900) }
}
fn size(b: u64) -> String { if b >= 1 << 30 { format!("{:.1} GB", b as f64 / (1u64 << 30) as f64) } else { format!("{:.0} MB", (b as f64 / 1_048_576.0).max(1.0)) } }

struct Tones { text: Color, sub: Color, accent: Color, on: Color, low: Color, high: Color, highest: Color, danger: Color }
// (what the pointer is on, and the tracks: `high` with some of the text's colour. The theme's own "highest" is the window's colour in some light themes, so it looked like nothing was there)
impl Tones { fn of(p: &Painter) -> Tones { let c = &p.colors; let high = c.m("surface_container_high", (26, 26, 26), 1.0); Tones { text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), accent: c.accent, on: c.m("on_primary", (0, 0, 0), 1.0), low: c.m("surface_container", (5, 5, 5), 1.0),
        high, highest: crate::draw::lerp(high, c.text, 0.1), danger: c.m("error", (255, 180, 171), 1.0) } } }
type Hits = Vec<(f32, f32, f32, f32, Hit)>;

/// a button that's as wide as its words; where it ends
#[allow(clippy::too_many_arguments)]
fn button(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, hits: &mut Hits, hover: Option<Hit>, x: f32, y: f32, label: &str, icon: &str, hit: Hit, kind: u8, off: bool, s: f32) -> f32 {
    let lw = if label.is_empty() { 0.0 } else { p.width_k(label, 12.5 * s, 0) / s };
    let w = if label.is_empty() { 36.0 } else { lw + 28.0 + if icon.is_empty() { 0.0 } else { 22.0 } };
    let lit = hover == Some(hit) && !off;
    let (bg, fg) = match kind { 1 => (if lit { alpha(t.accent, 0.85) } else { t.accent }, t.on), 2 => (alpha(t.danger, if lit { 0.3 } else { 0.2 }), t.danger), 3 => (if lit { crate::draw::lerp(t.highest, t.text, 0.12) } else { t.highest }, t.text), _ => (if lit { t.highest } else { t.high }, t.text) };
    let dim = if off { 0.4 } else { 1.0 };
    crate::draw::capped(crate::draw::theme_corner(36.0, 8.0) * s, || Painter::pill(pm, x * s, y * s, w * s, 36.0 * s, 18.0 * s, alpha(bg, dim)));
    if label.is_empty() { glyph_f(p, pm, icon, x + 18.0, y + 18.0, 19.0, alpha(fg, dim), s, false); }
    else {
        let mut lx = x + 14.0;
        if !icon.is_empty() { glyph_f(p, pm, icon, lx + 8.0, y + 18.0, 18.0, alpha(fg, dim), s, false); lx += 22.0; }
        p.text_k(pm, label, lx * s, (y + 18.0) * s, 12.5 * s, alpha(fg, dim), 0);
    }
    if !off { hits.push((x, y, w, 36.0, hit)); }
    w
}

/// words over a picture (x, y, w, h in pixels), as they're shown and as they're put on a version:
/// white with a dark edge, on up to three lines
pub fn words(p: &mut Painter, pm: &mut PixmapMut, at: [f32; 4], text: &str, top: bool) { crate::i18n::as_it_is(|| words_on(p, pm, at, text, top)) }
fn words_on(p: &mut Painter, pm: &mut PixmapMut, at: [f32; 4], text: &str, top: bool) {
    let [x, y, w, h] = at;
    let px = (w.min(h) * 0.075).max(8.0);
    let mut lines: Vec<String> = vec![String::new()];
    for word in text.split_whitespace() {
        let l = lines.last().cloned().unwrap_or_default();
        let longer = if l.is_empty() { word.to_string() } else { format!("{l} {word}") };
        if l.is_empty() || p.width_k(&longer, px, 5) <= w * 0.9 { if let Some(q) = lines.last_mut() { *q = longer; } } else { lines.push(word.to_string()); }
    }
    lines.truncate(3);
    let lh = px * 1.25;
    let y0 = if top { y + h * 0.05 + lh / 2.0 } else { y + h * 0.95 - lh * (lines.len() as f32 - 0.5) };
    let e = (px * 0.055).max(1.0);
    for (i, l) in lines.iter().enumerate() {
        let l = p.fit(l, px, 5, w * 0.94);
        let (lx, ly) = (x + (w - p.width_k(&l, px, 5)) / 2.0, y0 + i as f32 * lh);
        for (dx, dy) in [(-1.0, -1.0), (0.0, -1.3), (1.0, -1.0), (-1.3, 0.0), (1.3, 0.0), (-1.0, 1.0), (0.0, 1.3), (1.0, 1.0), (0.0, 2.2)] { p.text_k(pm, &l, lx + dx * e, ly + dy * e, px, Color::from_rgba8(0, 0, 0, 235), 5); }
        p.text_k(pm, &l, lx, ly, px, Color::WHITE, 5);
    }
}

/// painted whole, or (`None` hits) only what moves while it plays
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State, video: Option<(&[u8], usize, usize)>) -> Option<Hits> {
    let hits = match st.base.as_ref().filter(|b| b.len() == canvas.len()) {
        Some(b) => { canvas.copy_from_slice(b); None }
        None => {
            let l = whole(p, canvas, w, h, s, st);
            if st.open.is_some() { st.base = Some(canvas.to_vec()); }
            Some(l)
        }
    };
    if st.open.is_some() { live(p, canvas, w, h, s, st, video); }
    hits
}

/// a picture drawn at another size (its pixels as the video's come: four bytes each)
struct Scaled<'a> { px: &'a [u8], w: usize, h: usize }
impl Scaled<'_> {
    /// its colour at a place (its middle ones mixed)
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let (x, y) = ((x - 0.5).clamp(0.0, (self.w - 1) as f32), (y - 0.5).clamp(0.0, (self.h - 1) as f32));
        let (a, b) = (x as usize, y as usize);
        let (fx, fy) = (((x - a as f32) * 256.0) as u32, ((y - b as f32) * 256.0) as u32);
        let (a1, b1) = ((a + 1).min(self.w - 1), (b + 1).min(self.h - 1));
        let q = |x: usize, y: usize| &self.px[(y * self.w + x) * 4..][..4];
        let (p, r, u, v) = (q(a, b), q(a1, b), q(a, b1), q(a1, b1));
        std::array::from_fn(|j| { let t = p[j] as u32 * (256 - fx) + r[j] as u32 * fx; let l = u[j] as u32 * (256 - fx) + v[j] as u32 * fx; ((t * (256 - fy) + l * fy) >> 16) as u8 })
    }
    /// its part `k` (of the whole, 0..1) put on `to` (its width and height), at `d`
    fn put(&self, to: &mut (&mut [u8], usize, usize), d: [f32; 4], k: [f32; 4]) {
        if self.px.len() < self.w * self.h * 4 || self.w == 0 || self.h == 0 { return; }
        let (x, y, w, h) = (d[0] as usize, d[1] as usize, d[2] as usize, d[3] as usize);
        if w == 0 || h == 0 || x + w > to.1 || y + h > to.2 { return; }
        let (kx, ky) = (k[2] * self.w as f32 / w as f32, k[3] * self.h as f32 / h as f32);
        for r in 0..h {
            let sy = k[1] * self.h as f32 + (r as f32 + 0.5) * ky;
            let row = &mut to.0[((y + r) * to.1 + x) * 4..][..w * 4];
            for (c, o) in row.chunks_exact_mut(4).enumerate() { let q = self.at(k[0] * self.w as f32 + (c as f32 + 0.5) * kx, sy); o.copy_from_slice(&[q[0], q[1], q[2], 255]); }
        }
    }
}

/// the video's picture in its place, and where it plays
fn live(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &State, video: Option<(&[u8], usize, usize)>) {
    // (a version thought of: it's shown as it will be, beside its box)
    let beside = if st.sheet == Sheet::Version { st.clip().and_then(|c| c.info).and_then(|i| {
        let (_, lead, wide) = version_rows(p, s, st, &i);
        let room = st.video[2] - version_wide(lead, wide, 26.0, st.video[0] + st.video[2]) - 14.0;
        (room > 200.0).then_some((i, room))
    }) } else { None };
    if let (Some((px, vw, vh)), None) = (video, beside) {
        let b = st.video;
        let (bw, bh) = ((b[2] * s) as usize, (b[3] * s) as usize);
        let (x, y) = ((b[0] * s) as usize + bw.saturating_sub(vw) / 2, (b[1] * s) as usize + bh.saturating_sub(vh) / 2);
        if x + vw <= w as usize && y + vh <= h as usize {
            for r in 0..vh {
                let (to, from) = (((y + r) * w as usize + x) * 4, r * vw * 4);
                let row = &mut canvas[to..to + vw * 4];
                row.copy_from_slice(&px[from..from + vw * 4]);
                row.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            }
        }
    }
    let mut said = None;
    if let (Some((px, vw, vh)), Some((i, room))) = (video, beside) {
        let b = st.video;
        let (f, k) = (st.make.frame(&i), st.make.kept(&i).map(|v| v as f32));
        let (bw, bh) = ((room - 16.0) * s, (b[3] - 16.0) * s);
        let z = (bw / f.0 as f32).min(bh / f.1 as f32);
        let (fw, fh) = ((f.0 as f32 * z).floor(), (f.1 as f32 * z).floor());
        let (x, y) = (((b[0] + 8.0) * s + (bw - fw) / 2.0).floor(), ((b[1] + 8.0) * s + (bh - fh) / 2.0).floor());
        let from = Scaled { px, w: vw, h: vh };
        let mut to = (&mut *canvas, w as usize, h as usize);
        if st.make.shape == clips::Shape::TallWhole {
            // (the edges: its middle, small and drawn large, as the version blurs it)
            let kw = (fw / fh * vh as f32 / vw as f32).min(1.0);
            let (sw, sh) = (10usize, 18usize);
            let mut soft = vec![0u8; sw * sh * 4];
            for r in 0..sh { for c in 0..sw {
                let mut sum = [0u32; 3];
                for n in 0..64 { let q = from.at(((1.0 - kw) / 2.0 + kw * (c as f32 + (n % 8) as f32 / 8.0) / sw as f32) * vw as f32, (r as f32 + (n / 8) as f32 / 8.0) / sh as f32 * vh as f32); for j in 0..3 { sum[j] += q[j] as u32; } }
                for j in 0..3 { soft[(r * sw + c) * 4 + j] = (sum[j] / 64).saturating_sub(20) as u8; }
            } }
            Scaled { px: &soft, w: sw, h: sh }.put(&mut to, [x, y, fw, fh], [0.0, 0.0, 1.0, 1.0]);
            let ih = (fw * i.h as f32 / i.w.max(1) as f32).min(fh).floor();
            from.put(&mut to, [x, y + ((fh - ih) / 2.0).floor(), fw, ih], [0.0, 0.0, 1.0, 1.0]);
        } else { from.put(&mut to, [x, y, fw, fh], k); }
        said = Some([x, y, fw, fh]);
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    if let Some(at) = said.filter(|_| !st.make.text.trim().is_empty()) { words(p, &mut pm, at, &st.make.text, st.make.top); }
    let c = p.colors.clone();
    let l = st.line;
    if st.long > 0.0 {
        let x = l[0] + (st.t / st.long).clamp(0.0, 1.0) as f32 * l[2];
        for (g, a) in [(2.5, 0.35), (1.0, 1.0)] { crate::draw::exact(|| Painter::pill(&mut pm, (x - g) * s, (l[1] - 5.0) * s, 2.0 * g * s, (l[3] + 10.0) * s, g * s, if g > 2.0 { Color::from_rgba8(0, 0, 0, (a * 255.0) as u8) } else { Color::WHITE })); }
    }
    let t = format!("{} / {}", clips::clock(st.t, !st.whole()), clips::clock(st.long, false));
    p.text_k(&mut pm, &t, (l[0] + 88.0) * s, (l[1] + TL + 20.0 + 18.0 + 6.0) * s, 13.0 * s, c.text, 5);
    let tn = Tones::of(p);
    let (w, v) = (l[2], st.video);
    if let Some((n, bad)) = &st.note {
        let said = p.fit(n, 12.0 * s, 5, (w - 60.0) * s);
        let lw = p.width_k(&said, 12.0 * s, 5) / s;
        let (nx, ny) = (l[0] + (w - lw) / 2.0 - 14.0, v[1] + v[3] - 44.0);
        crate::draw::exact(|| Painter::pill(&mut pm, nx * s, ny * s, (lw + 28.0) * s, 30.0 * s, 15.0 * s, if *bad { tn.danger } else { Color::from_rgba8(0, 0, 0, 185) }));
        p.text_k(&mut pm, &said, (nx + 14.0) * s, (ny + 15.0) * s, 12.0 * s, if *bad { Color::from_rgba8(40, 0, 0, 255) } else { Color::WHITE }, 5);
    }
    // (over the video: painted again with each of its pictures)
    if st.sheet != Sheet::None { sheet(p, &mut pm, s, st, &tn, l[0] + l[2], l[1] + TL + 26.0 - 12.0, &mut Vec::new()); }
    if st.paused && st.broken.is_none() && video.is_some() && st.held.is_none() && st.sheet == Sheet::None {
        let (cx, cy) = (st.video[0] + st.video[2] / 2.0, st.video[1] + st.video[3] / 2.0);
        crate::draw::exact(|| Painter::pill(&mut pm, (cx - 34.0) * s, (cy - 34.0) * s, 68.0 * s, 68.0 * s, 34.0 * s, Color::from_rgba8(0, 0, 0, 140)));
        glyph_f(p, &mut pm, "play_arrow", cx, cy, 40.0, Color::WHITE, s, true);
    }
}

fn whole(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State) -> Hits {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = p.colors.clone();
    let t = Tones::of(p);
    let frame = c.m("surface", (19, 19, 24), 1.0);
    let mut hits: Hits = Vec::new();
    if !crate::joined::lay(pm) { Painter::outlined(pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, frame, s, crate::draw::rim(c.hair, frame)); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wl - 2.0) * s, (hl - 2.0) * s, 21.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 21.0 * s, s, t.accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 21.0 * s);
    let m = crate::draw::pad_in(22.0, wl, hl, 18.0);
    // the header: what it is, or the clip's name
    let open = st.clip().cloned();
    let back = open.is_some();
    Painter::pill(pm, m * s, m * s, 44.0 * s, 44.0 * s, 22.0 * s, if back { if st.hover == Some(Hit::Back) { t.highest } else { t.high } } else { t.accent });
    glyph_f(p, pm, if back { "arrow_back" } else { "movie" }, m + 22.0, m + 22.0, 24.0, if back { t.text } else { t.on }, s, true);
    if back { hits.push((m, m, 44.0, 44.0, Hit::Back)); }
    let mut rx = wl - m - 34.0;
    let icon = |p: &mut Painter, pm: &mut PixmapMut, x: f32, g: &str, hit: Hit, hits: &mut Hits| { glyph_f(p, pm, g, x + 17.0, m + 18.0, 21.0, if st.hover == Some(hit) { t.text } else { t.sub }, s, false); hits.push((x, m, 34.0, 36.0, hit)); };
    icon(p, pm, rx, "close", Hit::Close, &mut hits);
    rx -= 38.0;
    icon(p, pm, rx, "settings", Hit::Prefs, &mut hits);
    rx -= 38.0;
    icon(p, pm, rx, "folder_open", Hit::Folder, &mut hits);
    if let Some(cl) = &open {
        rx -= 38.0;
        let lit = st.hover == Some(Hit::Star);
        glyph_f(p, pm, "star", rx + 17.0, m + 18.0, 21.0, if cl.note.fav { t.accent } else if lit { t.text } else { alpha(t.sub, 0.55) }, s, cl.note.fav);
        hits.push((rx, m, 34.0, 36.0, Hit::Star));
        for (g, hit, there) in [("skip_next", Hit::Next, st.beside(true).is_some()), ("skip_previous", Hit::Prev, st.beside(false).is_some())] {
            rx -= 36.0;
            glyph_f(p, pm, g, rx + 17.0, m + 18.0, 21.0, if !there { alpha(t.sub, 0.35) } else if st.hover == Some(hit) { t.text } else { t.sub }, s, false);
            if there { hits.push((rx, m, 34.0, 36.0, hit)); }
        }
    } else {
        // (keeping, or not: its switch)
        rx -= 66.0;
        let on = st.on;
        Painter::pill(pm, rx * s, (m + 2.0) * s, 52.0 * s, 32.0 * s, 16.0 * s, if on { t.accent } else { t.highest });
        let d = if on { 24.0 } else { 16.0 };
        Painter::pill(pm, (rx + if on { 52.0 - d - 4.0 } else { 8.0 }) * s, (m + 18.0 - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if on { t.on } else { t.sub });
        hits.push((rx, m + 2.0, 52.0, 32.0, Hit::On));
    }
    let room = (rx - m - 72.0) * s;
    let tx = (m + 56.0) * s;
    match &open {
        None => {
            p.text_k(pm, "Clips", tx, (m + 12.0) * s, 20.0 * s, t.text, 5);
            let l = p.fit(&st.status, 11.5 * s, 0, room);
            p.text_k(pm, &l, tx, (m + 33.0) * s, 11.5 * s, if st.fix { t.danger } else { t.sub }, 0);
        }
        Some(cl) => {
            let shown = crate::i18n::theirs(&st.typing.clone().unwrap_or_else(|| cl.name.clone()));
            let l = p.fit(&shown, 17.0 * s, 5, room - 30.0 * s);
            let lw = p.width_k(&l, 17.0 * s, 5);
            if st.typing.is_some() { crate::draw::capped(8.0 * s, || Painter::pill(pm, tx - 8.0 * s, (m - 2.0) * s, (lw + 30.0 * s).max(200.0 * s), 28.0 * s, 8.0 * s, t.high)); Painter::pill(pm, tx + lw + 2.0 * s, (m + 3.0) * s, 1.5 * s, 18.0 * s, 0.0, t.accent); }
            p.text_k(pm, &l, tx, (m + 12.0) * s, 17.0 * s, t.text, 5);
            if st.typing.is_none() { glyph_f(p, pm, "edit", tx / s + lw / s + 16.0, m + 12.0, 16.0, if st.hover == Some(Hit::Title) { t.text } else { t.sub }, s, false); }
            hits.push((m + 52.0, m - 2.0, lw / s + 40.0, 28.0, Hit::Title));
            let mut what = vec![when(cl.at)];
            if let Some(i) = cl.info { what.push(clips::clock(i.secs, false)); what.push(format!("{}×{}", i.w, i.h)); }
            what.push(size(cl.bytes));
            if !cl.note.game.is_empty() && !cl.name.contains(&cl.note.game) { what.push(cl.note.game.clone()); }
            let l = if st.typing.is_some() { p.fit("Enter keeps the name, Esc leaves it as it was", 11.5 * s, 0, room) } else { what.join("  ·  ") };
            p.text_k(pm, &l, tx, (m + 34.0) * s, 11.5 * s, t.sub, 0);
        }
    }
    let top = m + 44.0 + 14.0;
    if open.is_some() { clip(p, pm, s, st, &t, m, top, wl, hl, &mut hits); } else { list(p, pm, s, st, &t, m, top, wl, hl, (w, h), &mut hits); }
    hits
}

#[allow(clippy::too_many_arguments)]
fn list(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &mut State, t: &Tones, m: f32, top: f32, wl: f32, hl: f32, px: (u32, u32), hits: &mut Hits) {
    let mut top = top;
    if st.fix { let w = button(p, pm, t, hits, st.hover, m, top, "How to put it right", "settings", Hit::Fix, 1, false, s); let _ = w; top += 48.0; }
    if st.clips.is_empty() {
        let (cx, cy) = (wl / 2.0, (top + hl) / 2.0 - 30.0);
        glyph_f(p, pm, "movie", cx, cy - 40.0, 64.0, t.sub, s, false);
        for (i, (l, px, col, k)) in [("No clips yet", 17.0, t.text, 5), (if st.on { "Something good just happened? Press your clip key and it's here" } else { "Switch it on up there, and the last minute of your screen is always ready to be saved" }, 12.5, t.sub, 0)].iter().enumerate() {
            let l = p.fit(l, px * s, *k, (wl - 2.0 * m) * s);
            let lw = p.width_k(&l, px * s, *k);
            p.text_k(pm, &l, cx * s - lw / 2.0, (cy + 14.0 + i as f32 * 24.0) * s, px * s, *col, *k);
        }
        let lw = p.width_k("Its settings and its key", 12.5 * s, 0) / s + 50.0;
        button(p, pm, t, hits, st.hover, cx - lw / 2.0, cy + 62.0, "Its settings and its key", "settings", Hit::Prefs, 0, false, s);
        st.max_scroll = 0.0;
        return;
    }
    let bottom = hl - m;
    top = bar(p, pm, s, st, t, m, top, wl, hits) + 12.0;
    if st.shown.is_empty() {
        let l = p.fit(crate::i18n::tr("No clip matches"), 14.0 * s, 5, (wl - 2.0 * m) * s);
        let lw = p.width_k(&l, 14.0 * s, 5);
        p.text_k(pm, &l, wl / 2.0 * s - lw / 2.0, (top + bottom) / 2.0 * s, 14.0 * s, t.sub, 5);
        (st.max_scroll, st.cards) = (0.0, Vec::new());
        return;
    }
    st.cards.clear();
    let cw = (wl - 2.0 * m - (COLS - 1) as f32 * GAP) / COLS as f32;
    let (ih, r) = (cw * 9.0 / 16.0, crate::draw::theme_corner(120.0, 2.0));
    let ch = ih + 50.0;
    // (fewer than before, some deleted: not left looking past their end)
    let end = (st.shown.len().div_ceil(COLS) as f32 * (ch + GAP) - GAP - (bottom - top)).max(0.0);
    if st.scroll > end { st.scroll = end; }
    if (st.glide.to - st.scroll).abs() > 0.01 { st.glide.go(st.scroll, false); }
    let at = st.glide.now();
    let Some(mut layer) = Pixmap::new(px.0, px.1) else { return };
    let mut lm = layer.as_mut();
    let choosing = !st.chosen.is_empty();
    for n in 0..st.shown.len() {
        let i = st.shown[n];
        let (x, y) = (m + (n % COLS) as f32 * (cw + GAP), top - at + (n / COLS) as f32 * (ch + GAP));
        if y + ch < top || y > bottom { continue; }
        let c = &st.clips[i];
        let lit = matches!(st.hover, Some(Hit::Card(k) | Hit::StarOf(k) | Hit::Choose(k)) if k == i);
        let picked = st.chosen.contains(&c.path);
        if picked { crate::draw::capped((r + 2.5) * s, || Painter::pill(&mut lm, (x - 2.5) * s, (y - 2.5) * s, (cw + 5.0) * s, (ch + 5.0) * s, (r + 2.5) * s, t.accent)); }
        st.cards.push((x, cw, i));
        crate::draw::capped(r * s, || Painter::pill(&mut lm, x * s, y * s, cw * s, ch * s, r * s, if lit { t.high } else { t.low }));
        let (gw, gh) = ((cw * s).round() as u32, (ih * s).round() as u32);
        let round = crate::draw::drawn_corner(r * s, gw as f32, gh as f32).min(r * s);
        // (under the pointer: the clip at that place across it)
        let peek = st.peek.filter(|q| q.0 == i && lit);
        let moment = match peek { Some(q) => st.strips.get_mut(&c.path).and_then(|z| z.part(q.1, gw, gh, round)), None => None };
        let peeked = moment.is_some();
        let pic = match moment { Some(q) => Some(q), None => st.pics.get_mut(&c.path).and_then(|q| q.sized(gw, gh, round)) };
        match pic {
            Some(q) => crate::draw::blit_over(&mut lm, q, (x * s).round() as i32, (y * s).round() as i32, None),
            None => { glyph_f(p, &mut lm, "movie", x + cw / 2.0, y + ih / 2.0, 34.0, t.sub, s, false); }
        }
        if let Some(i) = c.info {
            let l = clips::clock(i.secs, false);
            let lw = p.width_k(&l, 11.0 * s, 5) / s;
            crate::draw::exact(|| Painter::pill(&mut lm, (x + cw - lw - 20.0) * s, (y + ih - 27.0) * s, (lw + 12.0) * s, 19.0 * s, 6.0 * s, Color::from_rgba8(0, 0, 0, 170)));
            p.text_k(&mut lm, &l, (x + cw - lw - 14.0) * s, (y + ih - 17.5) * s, 11.0 * s, Color::WHITE, 5);
        }
        if let Some(q) = peek.filter(|_| peeked) { crate::draw::exact(|| Painter::pill(&mut lm, (x + 10.0 + (cw - 20.0) * q.1 as f32 / clips::STRIP as f32) * s, (y + ih - 5.0) * s, (cw - 20.0) / clips::STRIP as f32 * s, 3.0 * s, 1.5 * s, Color::WHITE)); }
        if lit && !choosing && !peeked && st.pics.contains_key(&c.path) {
            let (cx, cy) = (x + cw / 2.0, y + ih / 2.0);
            crate::draw::exact(|| Painter::pill(&mut lm, (cx - 21.0) * s, (cy - 21.0) * s, 42.0 * s, 42.0 * s, 21.0 * s, Color::from_rgba8(0, 0, 0, 150)));
            glyph_f(p, &mut lm, "play_arrow", cx, cy, 26.0, Color::WHITE, s, true);
        }
        let (y0, y1) = (y.max(top), (y + ch).min(bottom));
        // (its star, and the round place that chooses it: before the card, they're on it)
        if c.note.fav || lit {
            let bx = x + cw - 34.0;
            crate::draw::exact(|| Painter::pill(&mut lm, bx * s, (y + 8.0) * s, 26.0 * s, 26.0 * s, 13.0 * s, Color::from_rgba8(0, 0, 0, 150)));
            glyph_f(p, &mut lm, "star", bx + 13.0, y + 21.0, 17.0, if c.note.fav { t.accent } else { Color::from_rgba8(255, 255, 255, if st.hover == Some(Hit::StarOf(i)) { 255 } else { 150 }) }, s, c.note.fav);
            if y + 8.0 >= top && y + 34.0 <= bottom { hits.push((bx, y + 8.0, 26.0, 26.0, Hit::StarOf(i))); }
        }
        if picked || lit || choosing {
            crate::draw::exact(|| Painter::pill(&mut lm, (x + 8.0) * s, (y + 8.0) * s, 26.0 * s, 26.0 * s, 13.0 * s, if picked { t.accent } else { Color::from_rgba8(0, 0, 0, 150) }));
            glyph_f(p, &mut lm, "check", x + 21.0, y + 21.0, 17.0, if picked { t.on } else { Color::from_rgba8(255, 255, 255, if st.hover == Some(Hit::Choose(i)) { 255 } else { 130 }) }, s, false);
            if y + 8.0 >= top && y + 34.0 <= bottom { hits.push((x + 8.0, y + 8.0, 26.0, 26.0, Hit::Choose(i))); }
        }
        let l = p.fit(&crate::i18n::theirs(&c.name), 12.5 * s, 5, (cw - 24.0) * s);
        p.text_k(&mut lm, &l, (x + 12.0) * s, (y + ih + 17.0) * s, 12.5 * s, t.text, 5);
        let l = p.fit(&format!("{}  ·  {}", when(c.at), size(c.bytes)), 11.0 * s, 0, (cw - 24.0) * s);
        p.text_k(&mut lm, &l, (x + 12.0) * s, (y + ih + 35.0) * s, 11.0 * s, t.sub, 0);
        if y1 > y0 { hits.push((x, y0, cw, y1 - y0, Hit::Card(i))); }
    }
    crate::draw::blit_clip(pm, &layer, 0.0, top * s, px.0 as f32, (bottom - top) * s);
    let rows = st.shown.len().div_ceil(COLS) as f32;
    st.max_scroll = (rows * (ch + GAP) - GAP - (bottom - top)).max(0.0);
}

/// over the list: which are shown and a place to find one; with some chosen, what's done with them.
/// Where it ends
#[allow(clippy::too_many_arguments)]
fn bar(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &State, t: &Tones, m: f32, top: f32, wl: f32, hits: &mut Hits) -> f32 {
    let end = top + 36.0;
    if let Some((what, k)) = st.job {
        let l = format!("{} {:.0} %", crate::i18n::tr(what), k * 100.0);
        let lw = p.width_k(&l, 12.5 * s, 0) / s;
        p.text_k(pm, &l, m * s, (top + 18.0) * s, 12.5 * s, t.text, 0);
        let (x, w) = (m + lw + 16.0, wl - 2.0 * m - lw - 16.0);
        Painter::pill(pm, x * s, (top + 15.0) * s, w * s, 6.0 * s, 3.0 * s, t.highest);
        if k > 0.0 { Painter::pill(pm, x * s, (top + 15.0) * s, (w * k).max(6.0) * s, 6.0 * s, 3.0 * s, t.accent); }
        return end;
    }
    if !st.chosen.is_empty() {
        let n = st.chosen.len();
        let sure = st.sure.is_some_and(|t| t.elapsed().as_secs() < 4);
        let l = if n == 1 { crate::i18n::tr("1 chosen").to_string() } else { crate::i18n::trf("{} chosen", &[&n.to_string()]) };
        let lw = p.width_k(&l, 13.0 * s, 5) / s;
        p.text_k(pm, &l, (m + 4.0) * s, (top + 18.0) * s, 13.0 * s, t.text, 5);
        let mut x = m + lw + 20.0;
        x += button(p, pm, t, hits, st.hover, x, top, "Join them into one", "movie", Hit::Join, 1, n < 2, s) + 8.0;
        x += button(p, pm, t, hits, st.hover, x, top, if sure { "Delete them?" } else { "Delete" }, "delete", Hit::Bin, if sure { 2 } else { 0 }, false, s) + 8.0;
        button(p, pm, t, hits, st.hover, x, top, "Cancel", "", Hit::Unchoose, 0, false, s);
        return end;
    }
    // (from the right: the order, the finding)
    let label = clips::ORDERS[st.order.min(clips::ORDERS.len() - 1)];
    let ow = p.width_k(label, 12.5 * s, 0) / s + 50.0;
    let mut rx = wl - m - ow;
    button(p, pm, t, hits, st.hover, rx, top, label, "swap_vert", Hit::Order, 0, false, s);
    let fw = 210.0;
    rx -= fw + 8.0;
    crate::draw::capped(crate::draw::theme_corner(36.0, 8.0) * s, || Painter::pill(pm, rx * s, top * s, fw * s, 36.0 * s, 18.0 * s, if st.hover == Some(Hit::Find) && !st.finding { t.highest } else { t.high }));
    if st.finding { Painter::ring_plain(pm, rx * s, top * s, fw * s, 36.0 * s, crate::draw::theme_corner(36.0, 8.0) * s, 1.5 * s, t.accent); }
    glyph_f(p, pm, "search", rx + 19.0, top + 18.0, 18.0, t.sub, s, false);
    let (shown, col) = if st.find.is_empty() && !st.finding { (crate::i18n::tr("Find a clip").to_string(), t.sub) } else { (tail_fit(p, &st.find, 12.5 * s, (fw - 54.0) * s), t.text) };
    p.text_k(pm, &shown, (rx + 34.0) * s, (top + 18.0) * s, 12.5 * s, col, 0);
    if st.finding { let w = p.width_k(&shown, 12.5 * s, 0); Painter::pill(pm, (rx + 34.0) * s + w + 1.0 * s, (top + 10.0) * s, 1.5 * s, 16.0 * s, 0.0, t.accent); }
    hits.push((rx, top, fw, 36.0, Hit::Find));
    // (from the left: as many as there's room for, the one that's on always among them)
    let mut x = m;
    let tabs = st.tabs();
    let on = tabs.iter().position(|q| q.0 == st.show).unwrap_or(0);
    let wide: Vec<f32> = tabs.iter().map(|q| (p.width_k(&q.1, 12.5 * s, 0) / s + 28.0).min(200.0)).collect();
    if tabs.len() < 2 { return end; }
    for (i, q) in tabs.iter().enumerate() {
        let after = if i < on { wide[on] + 6.0 } else { 0.0 };
        if x + wide[i] + after > rx - 10.0 { continue; }
        let l = p.fit(&q.1, 12.5 * s, 0, (wide[i] - 26.0) * s);
        x += button(p, pm, t, hits, st.hover, x, top, &l, "", Hit::Tab(i), if i == on { 1 } else { 0 }, false, s) + 6.0;
    }
    end
}
/// the end of what's being written, when it's longer than its place
fn tail_fit(p: &mut Painter, t: &str, px: f32, room: f32) -> String {
    let mut l = t;
    while p.width_k(l, px, 0) > room { let Some(c) = l.chars().next() else { break }; l = &l[c.len_utf8()..]; }
    l.to_string()
}

#[allow(clippy::too_many_arguments)]
fn clip(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &mut State, t: &Tones, m: f32, top: f32, wl: f32, hl: f32, hits: &mut Hits) {
    let w = wl - 2.0 * m;
    let row = hl - m - 36.0;
    let ly = row - 6.0 - 20.0 - TL;
    st.video = [m, top, w, ly - 12.0 - top];
    st.line = [m, ly, w, TL];
    let v = st.video;
    let r = crate::draw::theme_corner(v[3], 2.0);
    crate::draw::capped(r * s, || Painter::pill(pm, v[0] * s, v[1] * s, v[2] * s, v[3] * s, r * s, Color::BLACK));
    hits.push((v[0], v[1], v[2], v[3], Hit::Play));
    if let Some(e) = &st.broken {
        let l = p.fit(e, 13.0 * s, 0, (w - 40.0) * s);
        let lw = p.width_k(&l, 13.0 * s, 0);
        p.text_k(pm, &l, (v[0] + v[2] / 2.0) * s - lw / 2.0, (v[1] + v[3] / 2.0) * s, 13.0 * s, Color::from_rgba8(230, 230, 230, 255), 0);
    }
    // the timeline: its pictures, what's outside the handles dimmed
    let lr = crate::draw::theme_corner(TL, 0.0).min(10.0);
    crate::draw::capped(lr * s, || Painter::pill(pm, m * s, ly * s, w * s, TL * s, lr * s, t.low));
    if let Some(q) = st.open.clone().and_then(|o| st.strips.get_mut(&o)).and_then(|q| q.sized((w * s).round() as u32, (TL * s).round() as u32, lr * s)) { crate::draw::blit_over(pm, q, (m * s).round() as i32, (ly * s).round() as i32, None); }
    hits.push((m, ly - 8.0, w, TL + 16.0, Hit::Line));
    if st.long > 0.0 {
        let x = |q: f64| m + (q / st.long).clamp(0.0, 1.0) as f32 * w;
        let (a, b) = (x(st.from), x(st.to));
        let shade = Color::from_rgba8(0, 0, 0, 165);
        for (x0, x1) in [(m, a), (b, m + w)] { if x1 - x0 > 0.5 { crate::draw::exact(|| Painter::pill(pm, x0 * s, ly * s, (x1 - x0) * s, TL * s, 0.0, shade)); } }
        for y in [ly, ly + TL - 2.5] { crate::draw::exact(|| Painter::pill(pm, a * s, y * s, (b - a) * s, 2.5 * s, 0.0, t.accent)); }
        for (hx, hit, dir) in [(a, Hit::From, 0.0), (b, Hit::To, -12.0)] {
            let lit = st.hover == Some(hit) || st.held == Some(hit);
            crate::draw::exact(|| Painter::pill(pm, (hx + dir) * s, ly * s, 12.0 * s, TL * s, 4.0 * s, if lit { crate::draw::lerp(t.accent, t.text, 0.3) } else { t.accent }));
            crate::draw::exact(|| Painter::pill(pm, (hx + dir + 5.0) * s, (ly + TL / 2.0 - 8.0) * s, 2.0 * s, 16.0 * s, s, t.on));
        }
        // (the handles before the line in the list: pressed where they are, they win)
        let n = hits.len();
        hits.push((a - 6.0, ly - 4.0, 22.0, TL + 8.0, Hit::From));
        hits.push((b - 16.0, ly - 4.0, 22.0, TL + 8.0, Hit::To));
        hits[n - 1..].rotate_left(1);
        // (moments marked while it was recorded: little flags over it, a press goes there)
        if let Some(c) = st.clip().cloned() {
            for (i, k) in c.note.marks.iter().enumerate().filter(|k| *k.1 <= st.long).take(60) {
                let lit = st.hover == Some(Hit::Mark(i));
                crate::draw::exact(|| Painter::pill(pm, (x(*k) - 1.0) * s, (ly - 6.0) * s, 2.0 * s, (TL + 6.0) * s, 0.0, Color::from_rgba8(255, 255, 255, if lit { 230 } else { 120 })));
                crate::draw::exact(|| Painter::pill(pm, (x(*k) - 5.0) * s, (ly - 11.0) * s, 10.0 * s, 10.0 * s, 5.0 * s, if lit { t.text } else { t.accent }));
                hits.insert(0, (x(*k) - 8.0, ly - 14.0, 16.0, 16.0, Hit::Mark(i)));
            }
        }
        if !st.whole() {
            let l = crate::i18n::trf("{} from {} to {}", &[&clips::clock(st.to - st.from, true), &clips::clock(st.from, true), &clips::clock(st.to, true)]);
            let lw = p.width_k(&l, 11.0 * s, 0) / s;
            p.text_k(pm, &l, ((a + b) / 2.0 - lw / 2.0).min(m + w - lw).max(m) * s, (ly + TL + 12.0) * s, 11.0 * s, t.sub, 0);
        }
    }
    // what's done with it
    Painter::pill(pm, m * s, row * s, 36.0 * s, 36.0 * s, 18.0 * s, t.accent);
    glyph_f(p, pm, if st.paused { "play_arrow" } else { "pause" }, m + 18.0, row + 18.0, 22.0, t.on, s, true);
    hits.push((m, row, 36.0, 36.0, Hit::Play));
    glyph_f(p, pm, if st.muted { "volume_off" } else { "volume_up" }, m + 60.0, row + 18.0, 20.0, if st.hover == Some(Hit::Mute) { t.text } else { t.sub }, s, false);
    hits.push((m + 43.0, row, 36.0, 36.0, Hit::Mute));
    // (after the time: how fast it plays, and a picture of this moment)
    let label = SLOWS[st.speed.min(4)].1;
    let lit = st.hover == Some(Hit::Speed);
    let lw = p.width_k(label, 12.5 * s, 5) / s;
    if lit { Painter::pill(pm, (m + 184.0) * s, (row + 4.0) * s, 48.0 * s, 28.0 * s, 14.0 * s, t.high); }
    p.text_k(pm, label, (m + 208.0 - lw / 2.0) * s, (row + 18.0) * s, 12.5 * s, if st.speed != 2 { t.accent } else if lit { t.text } else { t.sub }, 5);
    hits.push((m + 184.0, row, 48.0, 36.0, Hit::Speed));
    glyph_f(p, pm, "photo_camera", m + 250.0, row + 18.0, 20.0, if st.hover == Some(Hit::Grab) { t.text } else { t.sub }, s, false);
    hits.push((m + 233.0, row, 34.0, 36.0, Hit::Grab));
    let left = m + 276.0;
    if let Some((what, k)) = st.job {
        // (being made: how far, in place of the buttons)
        let l = format!("{} {:.0} %", crate::i18n::tr(what), k * 100.0);
        let lw = p.width_k(&l, 12.5 * s, 0) / s;
        p.text_k(pm, &l, left * s, (row + 18.0) * s, 12.5 * s, t.text, 0);
        let (x, bw) = (left + lw + 16.0, m + w - left - lw - 16.0);
        Painter::pill(pm, x * s, (row + 15.0) * s, bw * s, 6.0 * s, 3.0 * s, t.highest);
        if k > 0.0 { Painter::pill(pm, x * s, (row + 15.0) * s, (bw * k).max(6.0) * s, 6.0 * s, 3.0 * s, t.accent); }
        return;
    }
    let off = st.whole() || st.long <= 0.0;
    let sure = st.sure.is_some_and(|t| t.elapsed().as_secs() < 4);
    // (from the left; then from the right, the last one first)
    let mut l: Vec<(&str, &str, Hit, u8, bool)> = vec![
        ("Keep only this", "check", Hit::Cut(Cut::Keep), if off { 0 } else { 1 }, off), ("Cut this out", "close", Hit::Cut(Cut::Out), 0, off), ("Make a version", "auto_awesome", Hit::Version, 0, st.long <= 0.0),
        ("Copy", "content_copy", Hit::File, 0, false), ("Get a link", "link", Hit::Link, 0, false), ("", "folder_open", Hit::Show, 0, false), (if sure { "Delete it?" } else { "" }, "delete", Hit::Delete, if sure { 2 } else { 0 }, false)];
    let wide = |p: &mut Painter, l: &str| if l.is_empty() { 36.0 } else { p.width_k(l, 12.5 * s, 0) / s + 50.0 };
    // (no room for all the words, longer in some languages: the picture alone says it, the plainest first)
    for n in [3, 4, 2, 1, 0] {
        let all: f32 = l.iter().map(|b| wide(p, b.0) + 8.0).sum::<f32>() - 8.0;
        if all <= m + w - left { break; }
        l[n].0 = "";
    }
    let mut x = left;
    for b in &l[..3] { x += button(p, pm, t, hits, st.hover, x, row, b.0, b.1, b.2, b.3, b.4, s) + 8.0; }
    let mut rx = m + w;
    for b in l[3..].iter().rev() { rx -= wide(p, b.0); button(p, pm, t, hits, st.hover, rx, row, b.0, b.1, b.2, b.3, b.4, s); rx -= 8.0; }
    if st.sheet != Sheet::None { sheet(p, pm, s, st, t, m + w, row - 12.0, hits); }
}

/// the link: where it goes and for how long, asked before anything is sent; then the link
fn sheet(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &State, t: &Tones, right: f32, bottom: f32, hits: &mut Hits) {
    if st.sheet == Sheet::Version { version(p, pm, s, st, t, right, bottom, hits); return; }
    let h = if st.sheet == Sheet::Ask { 208.0 } else { 152.0 };
    // (as wide as its longest line, in any font and language)
    let to = crate::i18n::trf("This sends the clip to {}, a free public host.", &[&clips::HOST]);
    let ask: [&str; 3] = [&to, "Anyone with the link can watch it. It can't be taken back early:", "it's gone by itself after"];
    let wide = if st.sheet == Sheet::Ask { ask.iter().map(|l| p.width_k(l, 12.0 * s, 0) / s).fold(0.0, f32::max) } else { 0.0 };
    let w = (wide + 48.0).clamp(470.0, 860.0);
    let (x, y) = (right - w, bottom - h);
    let r = crate::draw::theme_corner(h, 4.0);
    plate(pm, s, t, [x, y, w, h], r);
    // (above everything under it: pressed on its empty parts, nothing under it is)
    let mut own: Hits = Vec::new();
    let g = crate::draw::pad_in(r, w, h, 18.0);
    let line = |p: &mut Painter, pm: &mut PixmapMut, l: &str, dy: f32, px: f32, col: Color, k: u8| { let l = p.fit(l, px * s, k, (w - 2.0 * g) * s); p.text_k(pm, &l, (x + g) * s, (y + dy) * s, px * s, col, k); };
    match &st.sheet {
        Sheet::Done(link) => {
            line(p, pm, if st.linked { "Your link is on the clipboard" } else { "This clip has a link" }, g + 8.0, 14.5, t.text, 5);
            line(p, pm, link, g + 32.0, 12.5, t.accent, 0);
            if let Some((_, until)) = st.clip().and_then(|c| c.note.link.clone()) { line(p, pm, &crate::i18n::trf("It works until {}", &[&when(until)]), g + 52.0, 12.0, t.sub, 0); }
            let mut bx = x + g;
            let by = y + h - g - 36.0;
            bx += button(p, pm, t, &mut own, st.hover, bx, by, "Copy it again", "content_copy", Hit::Again, 1, false, s) + 8.0;
            bx += button(p, pm, t, &mut own, st.hover, bx, by, "Open it", "language", Hit::Browse, 3, false, s) + 8.0;
            bx += button(p, pm, t, &mut own, st.hover, bx, by, "A new link", "link", Hit::Anew, 3, false, s) + 8.0;
            button(p, pm, t, &mut own, st.hover, bx, by, "Done", "", Hit::No, 3, false, s);
        }
        _ => {
            line(p, pm, "Get a link", g + 8.0, 14.5, t.text, 5);
            for (i, l) in ask.iter().enumerate() { line(p, pm, l, g + 32.0 + i as f32 * 18.0, 12.0, t.sub, 0); }
            let mut bx = x + g;
            for (i, l) in clips::LASTS.iter().enumerate() { bx += button(p, pm, t, &mut own, st.hover, bx, y + g + 84.0, l.1, "", Hit::Last(i), if st.lasts == i { 1 } else { 3 }, false, s) + 6.0; }
            let by = y + h - g - 36.0;
            let mut bx = x + g;
            bx += button(p, pm, t, &mut own, st.hover, bx, by, "Send it and get the link", "link", Hit::Go, 1, false, s) + 8.0;
            button(p, pm, t, &mut own, st.hover, bx, by, "Cancel", "", Hit::No, 3, false, s);
        }
    }
    own.push((x, y, w, h, Hit::Sheet));
    own.append(hits);
    *hits = own;
}

fn plate(pm: &mut PixmapMut, s: f32, t: &Tones, [x, y, w, h]: [f32; 4], r: f32) {
    for (g, a) in [(8.0, 0.06), (5.0, 0.08), (2.0, 0.12)] { crate::draw::capped((r + g) * s, || Painter::pill(pm, (x - g) * s, (y - g + 2.0) * s, (w + 2.0 * g) * s, (h + 2.0 * g) * s, (r + g) * s, Color::from_rgba8(0, 0, 0, (a * 255.0) as u8))); }
    crate::draw::capped(r * s, || Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, t.high));
}

type Line = (&'static str, Vec<(&'static str, Hit, bool, bool)>);
/// what can be chosen for a version; how wide its names are, and its longest line
fn version_rows(p: &mut Painter, s: f32, st: &State, i: &clips::Info) -> (Vec<Line>, f32, f32) {
    let k = &st.make;
    let gif = k.fit == clips::Fit::Gif;
    let mut rows: Vec<Line> = vec![
        ("Shape", SHAPES.iter().enumerate().map(|(n, q)| (q.1, Hit::Shape(n as u8), k.shape == q.0, false)).collect()),
        ("File", FITS.iter().enumerate().map(|(n, q)| (q.1, Hit::Fits(n as u8), k.fit == q.0, false)).collect()),
        ("Speed", SLOWS.iter().enumerate().map(|(n, q)| (q.1, Hit::Slow(n as u8), k.speed == q.0, false)).collect()),
    ];
    // (your voice can only be left out where it was recorded beside the rest)
    if i.sound { rows.push(("Sound", HEARDS.iter().enumerate().filter(|q| q.1 .0 != clips::Heard::NoMic || i.tracks > 2).map(|(n, q)| (q.1, Hit::Heard(n as u8), if gif { q.0 == clips::Heard::Off } else { k.heard == q.0 }, gif && q.0 != clips::Heard::Off)).collect())); }
    let lead = rows.iter().map(|q| q.0).chain(["Words"]).map(|l| p.width_k(l, 12.5 * s, 0) / s).fold(0.0, f32::max) + 18.0;
    let wide = rows.iter().map(|q| q.1.iter().map(|b| p.width_k(b.0, 12.5 * s, 0) / s + 34.0).sum::<f32>()).fold(0.0, f32::max);
    (rows, lead, wide)
}
/// how wide its box is
fn version_wide(lead: f32, wide: f32, g: f32, right: f32) -> f32 { (lead + wide + 2.0 * g).clamp(520.0f32.min((right - 30.0).max(0.0)), (right - 30.0).max(0.0)) }

/// a version made to be shared: its shape, how big its file may be, how fast, what's heard, words on it
#[allow(clippy::too_many_arguments)]
fn version(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &State, t: &Tones, right: f32, bottom: f32, hits: &mut Hits) {
    let Some(i) = st.clip().and_then(|c| c.info) else { return };
    let k = &st.make;
    let (rows, lead, wide) = version_rows(p, s, st, &i);
    let h = 44.0 + rows.len() as f32 * 42.0 + 42.0 + 26.0 + 36.0 + 36.0;
    let r = crate::draw::theme_corner(200.0, 4.0);
    let g = crate::draw::pad_in(r, 520.0, h, 18.0);
    let w = version_wide(lead, wide, g, right);
    let h = h + 2.0 * (g - 18.0);
    let (x, y) = (right - w, bottom - h);
    plate(pm, s, t, [x, y, w, h], r);
    let mut own: Hits = Vec::new();
    let title = p.fit("Make a version", 14.5 * s, 5, (w - 2.0 * g) * s);
    p.text_k(pm, &title, (x + g) * s, (y + g + 8.0) * s, 14.5 * s, t.text, 5);
    let mut ly = y + g + 26.0;
    for (name, l) in &rows {
        p.text_k(pm, name, (x + g) * s, (ly + 18.0) * s, 12.5 * s, t.sub, 0);
        let mut bx = x + g + lead;
        for (label, hit, on, off) in l { bx += button(p, pm, t, &mut own, st.hover, bx, ly, label, "", *hit, if *on { 1 } else { 3 }, *off, s) + 6.0; }
        ly += 42.0;
    }
    p.text_k(pm, "Words", (x + g) * s, (ly + 18.0) * s, 12.5 * s, t.sub, 0);
    let label = if k.top { "At the top" } else { "At the bottom" };
    let bw = p.width_k(label, 12.5 * s, 0) / s + 28.0;
    let (fx, fw) = (x + g + lead, w - 2.0 * g - lead - bw - 8.0);
    crate::draw::capped(crate::draw::theme_corner(36.0, 8.0) * s, || Painter::pill(pm, fx * s, ly * s, fw * s, 36.0 * s, 18.0 * s, if st.hover == Some(Hit::Words) && !st.wording { crate::draw::lerp(t.highest, t.text, 0.1) } else { t.highest }));
    if st.wording { Painter::ring_plain(pm, fx * s, ly * s, fw * s, 36.0 * s, crate::draw::theme_corner(36.0, 8.0) * s, 1.5 * s, t.accent); }
    let (shown, col) = if k.text.is_empty() && !st.wording { (p.fit(crate::i18n::tr("Written on the picture, if you like"), 12.5 * s, 0, (fw - 30.0) * s), t.sub) } else { (tail_fit(p, &k.text, 12.5 * s, (fw - 34.0) * s), t.text) };
    p.text_k(pm, &shown, (fx + 15.0) * s, (ly + 18.0) * s, 12.5 * s, col, 0);
    if st.wording { let lw = p.width_k(&shown, 12.5 * s, 0); Painter::pill(pm, (fx + 15.0) * s + lw + s, (ly + 10.0) * s, 1.5 * s, 16.0 * s, 0.0, t.accent); }
    own.push((fx, ly, fw, 36.0, Hit::Words));
    button(p, pm, t, &mut own, st.hover, fx + fw + 8.0, ly, label, "", Hit::Top, 3, false, s);
    ly += 42.0;
    // (what comes of it, in numbers)
    let secs = (st.to - st.from).max(0.05) / k.speed;
    let (z, fps, _) = k.plan(&i, secs);
    let mut l = vec![format!("{}×{}", z.0, z.1), crate::i18n::trf("{} frames a second", &[&format!("{fps:.0}")]), clips::clock(secs, true)];
    if let clips::Fit::Mb(n) = k.fit { l.push(crate::i18n::trf("under {} MB", &[&n.to_string()])); }
    if !st.whole() { l.push(crate::i18n::tr("only the part chosen").to_string()); }
    let l = p.fit(&l.join("  ·  "), 12.0 * s, 0, (w - 2.0 * g) * s);
    p.text_k(pm, &l, (x + g) * s, (ly + 10.0) * s, 12.0 * s, t.sub, 0);
    let by = y + h - g - 36.0;
    let mut bx = x + g;
    bx += button(p, pm, t, &mut own, st.hover, bx, by, "Make it", "auto_awesome", Hit::Make, 1, false, s) + 8.0;
    button(p, pm, t, &mut own, st.hover, bx, by, "Cancel", "", Hit::No, 3, false, s);
    own.push((x, y, w, h, Hit::Sheet));
    own.append(hits);
    *hits = own;
}

/// the video's size in pixels within its box, as wide as it is tall (even numbers)
pub fn fitted(b: [f32; 4], s: f32, info: Option<clips::Info>) -> (usize, usize) {
    let (bw, bh) = ((b[2] * s) as f64, (b[3] * s) as f64);
    let r = info.filter(|i| i.w > 0 && i.h > 0).map_or(16.0 / 9.0, |i| i.w as f64 / i.h as f64);
    let (w, h) = if bw / bh > r { (bh * r, bh) } else { (bw, bw / r) };
    let k = (crate::clipplay::MOST.0 as f64 / w).min(crate::clipplay::MOST.1 as f64 / h).min(1.0);
    (((w * k) as usize) & !1, ((h * k) as usize) & !1)
}
