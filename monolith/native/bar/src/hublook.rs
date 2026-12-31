//! The control center's two newer layouts (Settings → Menus & launcher → Control center, menus.hubLook), after
//! the design in #120: every page in one list, on top ("top") or down the side ("side"), with a
//! field that filters it as you type. Both have the same pages (hubpages.rs), made of cards, and
//! what moves on them is hubart.rs. The page you leave slides off and the new one slides in from
//! the side you go to, its cards one after another. "classic" is the layout from before (cc.rs
//! draws all of it).

use super::*;

#[path = "hubart.rs"]
pub mod art;
#[path = "hubnet.rs"]
pub mod net;
#[path = "hubpages.rs"]
pub mod pages;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look { Classic, Top, Side }

thread_local! {
    static LOOK: std::cell::Cell<Look> = const { std::cell::Cell::new(Look::Classic) };
    static NARROW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the list at the side: how wide (menus.hubList); from page to page they blend, not slide
    /// (menus.hubTurn); the scenes with depth (menus.hubChip, hubPillars, hubWaves)
    static SET: std::cell::Cell<Set> = const { std::cell::Cell::new(Set { list: 200.0, blend: false, chip: true, pillars: true, waves: true, swap: false }) };
    /// what's typed to filter the pages; the power buttons shown in place of the greeting
    static FIND: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static POWERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the page's blocks as it's drawn: each slides in by itself
    static BLOCKS: std::cell::RefCell<Vec<[f32; 4]>> = const { std::cell::RefCell::new(Vec::new()) };
}
#[derive(Clone, Copy)]
pub struct Set { list: f32, blend: bool, pub chip: bool, pub pillars: bool, pub waves: bool, /** Controls: the song at the left */ pub swap: bool }
pub fn set() -> Set { SET.get() }

/// the list: each page's icon and name, in the order of the pages' numbers (Tools is a menu of its own)
pub const PAGES: [(&str, &str); 8] = [("tune", "Controls"), ("dashboard", "Overview"), ("monitoring", "Monitor"), ("sports_esports", "Gaming"), ("calendar_month", "Calendar"),
    ("wifi", "Network"), ("music_note", "Media"), ("self_improvement", "Wellbeing")];

fn look_of(v: &serde_json::Value) -> Look { match v["menus"]["hubLook"].as_str() { Some("top") => Look::Top, Some("side") => Look::Side, _ => Look::Classic } }

/// the one picked, as the setting calls it
pub fn name(v: &serde_json::Value) -> &'static str { match look_of(v) { Look::Classic => "classic", Look::Top => "top", Look::Side => "side" } }

/// read as the menu opens, and kept while it's open: it never changes under the pointer.
/// `across`: how wide the screen is (on a narrow one the list at the side is icons alone)
pub fn settle(across: u32) {
    let v = crate::settings::current();
    LOOK.set(look_of(&v));
    let m = &v["menus"];
    let on = |k: &str| m[k].as_bool() != Some(false);
    let list = match m["hubList"].as_str() { Some("narrow") => 180.0, Some("wide") => 220.0, _ => 200.0 };
    SET.set(Set { list, blend: m["hubTurn"].as_str() == Some("blend"), chip: on("hubChip"), pillars: on("hubPillars"), waves: on("hubWaves"), swap: m["hubSong"].as_str() == Some("left") });
    NARROW.set(across > 0 && (across as f32) < 3.0 * P + list + 1040.0 + 40.0);
}
pub fn look() -> Look { LOOK.get() }
/// whether this page is in one of the newer layouts (Tools, Convert and Download are menus of their own)
pub fn on(tab: usize) -> bool { tab < PAGES.len() && look() != Look::Classic }
/// whether it's one of those drawn anew here (Gaming and Calendar are as they were, beside the list)
pub fn ours(tab: usize) -> bool { on(tab) && !matches!(tab, 3 | 4) }

// ── what the shell tells the pages besides the View ──

/// the song's line of lyrics now and its translation, the clipboard's first entries
#[derive(Default, Clone)]
pub struct Told { pub album: String, /** which line it is, and its words with their times */ pub at: usize, pub sung: Vec<crate::lyrics::Word>, pub line: Option<String>, pub tr: Option<String>, pub words: Words, pub lang: String, pub tr_on: bool, pub clips: Vec<crate::launcher::Clip>, pub clips_read: bool }
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Words { #[default] None, Looking, /** there, each line with its time */ Timed, /** there, with no times */ Plain, Off }
thread_local! { static TOLD: std::cell::RefCell<Told> = std::cell::RefCell::new(Told::default()); }
pub fn tell(f: impl FnOnce(&mut Told)) { TOLD.with(|t| f(&mut t.borrow_mut())); }
/// the clipboard's entries, read on a thread
static CLIPS: std::sync::Mutex<Option<Vec<crate::launcher::Clip>>> = std::sync::Mutex::new(None);
pub fn clips_in(l: Vec<crate::launcher::Clip>) { if let Ok(mut c) = CLIPS.lock() { *c = Some(l); } }
fn clips_now() { if let Some(l) = CLIPS.lock().ok().and_then(|mut c| c.take()) { tell(|t| { t.clips = l; t.clips_read = true; }); } }
pub fn clip(i: usize) -> Option<crate::launcher::Clip> { told(|t| t.clips.get(i).cloned()) }
fn told<R>(f: impl FnOnce(&Told) -> R) -> R { TOLD.with(|t| f(&t.borrow())) }

/// how long the weather's place is shown once asked for
pub const PLACE_S: f32 = 3.0;
thread_local! { static PLACE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }
/// since when it's shown (none: hidden)
pub fn place() -> Option<std::time::Instant> { PLACE.get().filter(|t| t.elapsed().as_secs_f32() < PLACE_S) }
/// shown from now, or hidden again
pub fn place_ask() { PLACE.set(if place().is_some() { None } else { Some(std::time::Instant::now()) }); }

/// what's typed to filter the pages
pub fn find() -> String { FIND.with(|f| f.borrow().clone()) }
fn clean(s: &str) -> String { s.to_lowercase().chars().map(|c| match c { 'á' | 'à' | 'ä' | 'â' | 'ã' => 'a', 'é' | 'è' | 'ë' | 'ê' => 'e', 'í' | 'ì' | 'ï' | 'î' => 'i', 'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o', 'ú' | 'ù' | 'ü' | 'û' => 'u', 'ç' => 'c', 'ñ' => 'n', c => c }).collect() }
/// the pages the filter leaves (its own language, or English)
pub fn found() -> Vec<usize> {
    let f = clean(find().trim());
    (0..PAGES.len()).filter(|i| f.is_empty() || clean(crate::i18n::tr(PAGES[*i].1)).contains(&f) || clean(PAGES[*i].1).contains(&f)).collect()
}
#[derive(PartialEq, Debug)]
pub enum Typed { No, /** the filter changed */ Drawn, To(usize) }
/// a key typed on the list: a letter filters it, a number goes to that page, Enter to the first
/// one left, Escape clears it
/// (selected, copied, pasted and moved about in as any field is)
pub fn typed(key: crate::Keysym, text: Option<&str>, ctrl: bool, shift: bool) -> Typed {
    use crate::Keysym;
    let full = !find().is_empty();
    match key {
        Keysym::Escape if full => { crate::typed::unselect(); FIND.with(|f| f.borrow_mut().clear()); Typed::Drawn }
        _ if full || key == Keysym::XF86_Paste || ctrl && matches!(crate::typed::latin(key), Keysym::v | Keysym::V) || shift && key == Keysym::Insert => {
            if matches!(key, Keysym::Return | Keysym::KP_Enter) { return match found().first() { Some(i) => { let i = *i; FIND.with(|f| f.borrow_mut().clear()); Typed::To(i) } None => Typed::Drawn }; }
            if FIND.with(|f| crate::typed::edit(&mut f.borrow_mut(), key, text, ctrl, shift, None, 24)) == crate::typed::Edit::None { Typed::No } else { Typed::Drawn }
        }
        _ => {
            let Some(t) = text.filter(|t| !ctrl && !t.trim().is_empty() && !t.chars().any(char::is_control)) else { return Typed::No };
            if let Ok(n) = t.parse::<usize>() { return if n < PAGES.len() { Typed::To(n) } else { Typed::No }; }
            FIND.with(|f| crate::typed::insert(&mut f.borrow_mut(), t, 24));
            Typed::Drawn
        }
    }
}
/// the power buttons shown, or put away (true: they were shown)
pub fn powers(on: bool) -> bool { POWERS.replace(on) }

// ── sizes ──

/// the menu's padding, and the gap between the list and the page
pub const P: f32 = 13.0;
const GAP: f32 = 10.0;
/// the list on top: how tall, a page's place in it, all of it with its filter
const TOP_H: f32 = 56.0;
const CELL: f32 = 74.0;
const TOP_W: f32 = 8.0 * CELL + 88.0;
const TOP_FROM: f32 = P + TOP_H + GAP;
/// a row of the list at the side, and where the first is
const ROW: f32 = 42.0;
const ROWS_Y: f32 = 68.0;

/// how much further in than its padding the list's ends start (Roundness)
fn ease() -> f32 { (crate::draw::pad_in(16.0, 654.0, 572.0, P) - P).clamp(0.0, 14.0) }
fn list_w() -> f32 { if NARROW.get() { 46.0 } else { set().list } }
/// how much further to the right a page is for the list at the side
fn rail() -> f32 { P + list_w() + P - PAD }
fn rail_h() -> f32 { 2.0 * P + 2.0 * ease() + 8.0 * ROW + if NARROW.get() { 8.0 } else { ROWS_Y + 62.0 } }

/// a page's own size
/// how tall a screen has to be for all of them, the bar's room and a little under them with it
pub fn need() -> f32 { if look() == Look::Top { (0..PAGES.len()).map(super::height).max().unwrap_or(0) as f32 + 60.0 } else { 0.0 } }
pub fn size(tab: usize) -> (f32, f32) { match tab { 2 => (1040.0, 530.0), 5 => (680.0, 600.0), 6 => (721.0, 624.0), 7 => (780.0, 610.0), _ => (1040.0, 590.0) } }

/// how far to the right a page is drawn from where it draws itself
pub fn off(tab: usize) -> f32 {
    if !on(tab) || look() != Look::Side || ours(tab) { return 0.0; }
    // (Gaming begins 22 in, the rest 11)
    rail() - if tab == 3 { LX - PAD } else { 0.0 }
}
/// how far down it is, for its first card to be under the list (or level with it)
fn down(tab: usize) -> f32 {
    let from = if look() == Look::Top { TOP_FROM } else { P };
    from - match tab { 3 => TOP_Y, 4 => 17.0, _ => 0.0 }
}
pub fn wide(tab: usize, classic: u32) -> u32 {
    if !on(tab) { return classic; }
    let c = classic as f32;
    (match (look(), tab) {
        (Look::Top, 3 | 4) => c.max(TOP_W + 2.0 * P),
        (Look::Top, _) => size(tab).0.max(TOP_W) + 2.0 * P,
        (_, 3) => rail() + c - 2.0 * (LX - PAD) + 2.0,
        (_, 4) => rail() + c + 2.0,
        _ => rail() + PAD + size(tab).0 + P,
    }).round() as u32
}
pub fn tall(tab: usize, classic: u32) -> u32 {
    if !on(tab) { return classic; }
    // (Gaming ends 18 over the panel's edge, the Calendar 10)
    let page = down(tab) + match tab { 3 => classic as f32 - 18.0, 4 => classic as f32 - 10.0, _ => size(tab).1 } + P;
    (if look() == Look::Side { page.max(rail_h()) } else { page }).ceil() as u32
}
// ── from page to page ──

const LINE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// how long a page takes to come in (ms): its slide and the last card's start; or the blend
const SLIDE: f32 = 300.0;
const AFTER: [f32; 4] = [0.0, 48.0, 96.0, 144.0];
pub fn turn() -> (f32, [f32; 4]) { if set().blend { (750.0, STANDARD_IN_OUT) } else { (SLIDE + AFTER[3], LINE) } }
const STANDARD_IN_OUT: [f32; 4] = [0.4, 0.0, 0.2, 1.0];

/// the menu going from one page's size to another's: slow off the mark, quick in the middle, long to rest
pub fn grow(x: f32) -> f32 {
    let bez = |p: [(f32, f32); 4], x: f32| {
        let at = |a: f32, b: f32, c: f32, d: f32, t: f32| { let u = 1.0 - t; u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d };
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..22 { let m = (lo + hi) / 2.0; if at(p[0].0, p[1].0, p[2].0, p[3].0, m) < x { lo = m; } else { hi = m; } }
        at(p[0].1, p[1].1, p[2].1, p[3].1, (lo + hi) / 2.0)
    };
    let x = x.clamp(0.0, 1.0);
    if x < 0.166 { bez([(0.0, 0.0), (0.05, 0.0), (0.133, 0.06), (0.166, 0.4)], x) } else { bez([(0.166, 0.4), (0.208, 0.82), (0.25, 1.0), (1.0, 1.0)], x) }
}

thread_local! {
    /// the page being left, as it was last shown (its picture, how wide and tall), and which it was
    static LEFT: std::cell::RefCell<Option<(Vec<u8>, usize, usize, usize)>> = const { std::cell::RefCell::new(None) };
    static WHEEL: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}
/// the menu goes to another page: what it shows now (none: it isn't open yet, or on its way somewhere)
pub fn leave(tab: usize, shown: Option<(&[u8], usize, usize)>) {
    let keep = shown.filter(|(b, w, h)| on(tab) && crate::draw::animations_on() && b.len() == w * h * 4);
    COMING.with(|c| *c.borrow_mut() = None);
    LEFT.with(|l| *l.borrow_mut() = keep.map(|(b, w, h)| (b.to_vec(), w, h, tab)));
    art::drop_base();
    powers(false);
}
pub fn forget() {
    leave(usize::MAX, None);
    WHEEL.with(|w| w.set(0.0));
    PLACE.set(None);
    crate::launcher::drop_shots();
    super::hold_song(None);
    net::forget();
    FIND.with(|f| f.borrow_mut().clear());
    TOLD.with(|t| { let mut t = t.borrow_mut(); t.clips.clear(); t.clips_read = false; });
    art::forget();
}
/// the wheel over the list (`n` notches, or `px` on a touchpad): the page it goes to
pub fn wheel(tab: usize, n: f32, px: f32) -> Option<usize> {
    let sum = WHEEL.with(|w| { let to = if n != 0.0 { n } else { (if w.get() * px < 0.0 { 0.0 } else { w.get() }) + px / 40.0 }; w.set(to); to });
    if sum.abs() < 0.99 { return None; }
    WHEEL.with(|w| w.set(0.0));
    let l = found();
    let to = if sum > 0.0 { l.iter().find(|i| **i > tab) } else { l.iter().rev().find(|i| **i < tab) };
    to.copied()
}
/// Tab and Shift+Tab: the next page or the one before, round and round
pub fn step(tab: usize, back: bool) -> usize {
    let l = found();
    let to = if back { l.iter().rev().find(|i| **i < tab).or(l.last()) } else { l.iter().find(|i| **i > tab).or(l.first()) };
    to.copied().unwrap_or(tab)
}

/// `b` over `a`, `k` of 256 of it: a pixel at once, two bytes a multiply
fn mix(a: u32, b: u32, k: u32) -> u32 {
    let i = 256 - k;
    let lo = (((a & 0x00ff_00ff) * i + (b & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff;
    lo | (((a >> 8) & 0x00ff_00ff) * i + ((b >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00
}
/// `n` (its colours times its alpha) laid over `a`, `k` of 256 as solid as it is
fn lay(a: u32, n: u32, k: u32) -> u32 {
    let n = mix(0, n, k);
    // (of 256, so under nothing it's just as it was)
    let i = 256 - (n >> 24) - (n >> 31);
    let lo = (((a & 0x00ff_00ff) * i + 0x0080_0080) >> 8) & 0x00ff_00ff;
    let hi = (((a >> 8) & 0x00ff_00ff) * i + 0x0080_0080) & 0xff00_ff00;
    // (never past full: rounding up in both would run into the byte beside it)
    (lo | hi).to_ne_bytes().into_iter().zip(n.to_ne_bytes()).enumerate().fold(0, |s, (c, (x, y))| s | (x.saturating_add(y) as u32) << (8 * c as u32))
}
fn at(b: &[u8], i: usize) -> u32 { u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]) }


/// the page picked, drawn once as the menu's on its way to it and kept till it's there: each frame
/// between is that picture a little further on. Drawn anew for each, the slower pages (Media) took
/// up to a third of a second a frame. With where its controls are, and its blocks
struct Coming { tab: usize, s: f32, pic: tiny_skia::Pixmap, hits: Vec<(f32, f32, f32, f32, Hit)>, blocks: Vec<[f32; 4]> }
thread_local! { static COMING: std::cell::RefCell<Option<Coming>> = const { std::cell::RefCell::new(None) }; }

/// a part of the page that comes in by itself
fn block(x: f32, y: f32, w: f32, h: f32) { BLOCKS.with(|b| b.borrow_mut().push([x, y, w, h])); }

/// the page coming in on `pm` (the panel and its list), `k` of the way: the page before goes off to
/// one side, a quarter of it still seen as it goes; the new one's cards follow from the other, one
/// after another. Or the one fades into the other
fn slide(pm: &mut PixmapMut, c: &Coming, k: f32, s: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let new = &c.pic;
    let side = look() == Look::Side;
    let (x0, y0) = if side { (((P + list_w() + 4.0) * s) as usize, 0) } else { (0, ((P + TOP_H + 3.0) * s) as usize) };
    let ease = |t: f32| crate::draw::curve(crate::draw::OUT_CUBIC, t.clamp(0.0, 1.0));
    let blend = set().blend;
    LEFT.with(|l| {
        let mut l = l.borrow_mut();
        let old = l.as_ref().filter(|o| o.3 != c.tab);
        let dir = if old.is_none_or(|o| o.3 < c.tab) { 1.0 } else { -1.0 };
        let ms = k * turn().0;
        // (by the page's own width: the menu may still be as narrow as the last page, and this one's
        // edge stuck out for a frame)
        let far = (size(c.tab).0 + P) * s;
        let rim = (4.0 * s) as usize;
        // (the page before without its panel's edge and round corners: they stayed in the taller or wider one)
        let off = (9.0 * s) as usize;
        let d = pm.data_mut();
        // (the panel as wide as it is on this row, for its round corners)
        let full: Vec<u8> = (0..h).map(|y| d[(y * w + w / 2) * 4 + 3].saturating_sub(3)).collect();
        if let Some(o) = old {
            let k = if blend { k } else { ease(ms / SLIDE) };
            let ia = ((1.0 - if blend { k } else { 0.75 * k }) * 256.0) as u32;
            let by = if blend { 0.0 } else { -dir * far * k }.round() as isize + if side { 0 } else { (w as isize - o.1 as isize) / 2 };
            if ia > 0 && (ms < SLIDE || blend) {
                for y in y0.max(rim)..h.saturating_sub(rim).min(o.2.saturating_sub(off)) {
                    let from = &o.0[y * o.1 * 4..(y + 1) * o.1 * 4];
                    let whole = from[(o.1 / 2) * 4 + 3].saturating_sub(3);
                    let row = &mut d[y * w * 4..(y + 1) * w * 4];
                    let (a, z) = ((x0.max(rim) as isize - by).max(if side { x0 } else { rim } as isize), ((w - rim) as isize - by).min(o.1 as isize - off as isize));
                    for f in a..z.max(a) {
                        let x = (f + by) as usize;
                        if row[x * 4 + 3] < full[y] || from[f as usize * 4 + 3] < whole { continue; }
                        let v = mix(at(row, x), at(from, f as usize), ia);
                        row[x * 4..x * 4 + 4].copy_from_slice(&v.to_le_bytes());
                    }
                }
            }
        }
        let (nw, nh) = (new.width() as usize, new.height() as usize);
        let mid = if side { 0 } else { (w as isize - nw as isize) / 2 };
        let whole = [[0.0, 0.0, nw as f32 / s, nh as f32 / s]];
        let blocks: &[[f32; 4]] = if c.blocks.is_empty() || blend { &whole } else { &c.blocks };
        for (i, b) in blocks.iter().enumerate() {
            let k = if blend { k } else { ease((ms - AFTER[i.min(3)]) / SLIDE) };
            let ib = ((if blend { k } else { 0.25 + 0.75 * k }) * 256.0) as u32;
            if k <= 0.0 { continue; }
            let by = mid + if blend { 0.0 } else { dir * far * (1.0 - k) }.round() as isize;
            // (a little over, for what a card has round it)
            let (bx0, by0) = (((b[0] - 2.0) * s).max(0.0) as usize, ((b[1] - 2.0) * s).max(0.0) as usize);
            let (bx1, by1) = ((((b[0] + b[2] + 2.0) * s).ceil() as usize).min(nw), (((b[1] + b[3] + 2.0) * s).ceil() as usize).min(nh));
            for y in by0.max(y0).max(rim)..by1.min(h.saturating_sub(rim)) {
                let from = &new.data()[y * nw * 4..(y + 1) * nw * 4];
                let row = &mut d[y * w * 4..(y + 1) * w * 4];
                let (a, z) = ((bx0 as isize).max(x0.max(rim) as isize - by), (bx1 as isize).min((w - rim) as isize - by));
                for f in a..z.max(a) {
                    let n = at(from, f as usize);
                    if n == 0 { continue; }
                    let x = (f + by) as usize;
                    if row[x * 4 + 3] < full[y] { continue; }
                    let v = lay(at(row, x), n, ib);
                    row[x * 4..x * 4 + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        if !blend && ms >= SLIDE { *l = None; }
    });
}

thread_local! { static APART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// the next picture's moving parts are laid over it by who asked for it (art::keep), not here
pub fn apart(on: bool) { APART.set(on); }
pub fn is_apart() -> bool { APART.get() }
/// (still so: the page was at rest)
pub fn was_apart() -> bool { APART.replace(false) }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    clips_now();
    canvas.fill(0);
    let _lined = super::lined();
    art::coming_in(progress < 0.999);
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    let (k, moving) = page_k(v);
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let dy = (1.0 - progress) * 14.0;
    let mut hits = Vec::new();
    {
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
        back(p, &mut pm, wf, hf, dy, s);
        let mo = &mut *v.motion.borrow_mut();
        if moving { mo.moving = true; }
        if look() == Look::Side { list_side(p, &mut pm, v, s, dy, hf, mo, &mut hits); } else { list_top(p, &mut pm, v, s, dy, wf, mo, &mut hits); }
    }
    if moving && progress >= 0.999 {
        APART.set(false);
        COMING.with(|c| {
            let mut c = c.borrow_mut();
            let fresh = c.is_none();
            if c.as_ref().is_none_or(|c| c.tab != v.tab || c.s != s) {
                *c = None;
                let (fw, fh) = ((width(v.tab) as f32 * s).round() as u32, ((height(v.tab) as f32 * s).round() as u32).max(h));
                if let Some(mut pic) = tiny_skia::Pixmap::new(fw.max(1), fh.max(1)) {
                    crate::finish::glass_canvas(fw, fh);
                    crate::draw::blob_canvas(fw, fh);
                    let was = std::mem::replace(&mut v.motion.borrow_mut().instant, true);
                    let mut theirs = Vec::new();
                    art::coming_in(true);
                    page(p, pic.data_mut(), fw, fh, s, 0.0, v, &mut theirs);
                    art::over(p, pic.data_mut(), fw, fh, s);
                    art::coming_in(false);
                    let blocks = BLOCKS.with(|b| std::mem::take(&mut *b.borrow_mut()));
                    // (it sets off once the picture is there: one that took long, a cover's first, would
                    // have been most of the way already)
                    { let mut mo = v.motion.borrow_mut(); mo.instant = was; mo.set(crate::draw::mid("ccpg", 0), 0.0); }
                    crate::finish::glass_canvas(w, h);
                    crate::draw::blob_canvas(w, h);
                    *c = Some(Coming { tab: v.tab, s, pic, hits: theirs, blocks });
                }
            }
            if let (Some(c), Some(mut pm)) = (c.as_ref(), PixmapMut::from_bytes(canvas, w, h)) {
                slide(&mut pm, c, if fresh { 0.0 } else { k }, s);
                hits.extend(c.hits.iter().copied());
            }
        });
        return hits;
    }
    COMING.with(|c| *c.borrow_mut() = None);
    LEFT.with(|l| *l.borrow_mut() = None);
    crate::prof::mark("list");
    page(p, canvas, w, h, s, dy, v, &mut hits);
    crate::prof::mark("page");
    if !APART.get() || progress < 0.999 { APART.set(false); art::over(p, canvas, w, h, s); }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in canvas.iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// the page alone, where it goes on the menu
#[allow(clippy::too_many_arguments)]
fn page(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, dy: f32, v: &View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let wf = w as f32 / s;
    let y0 = dy + down(v.tab);
    art::begin();
    art::page_is(v.tab);
    BLOCKS.with(|b| b.borrow_mut().clear());
    if ours(v.tab) {
        let cw = size(v.tab).0;
        let x = if look() == Look::Side { rail() + PAD } else { (wf - cw) / 2.0 };
        if let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) { pages::draw(p, &mut pm, v, (x, y0, cw, size(v.tab).1), s, hits); }
        return;
    }
    // (Gaming and Calendar as they draw themselves, further to the right: the canvas from there on.
    // What a page wider than the menu is now draws past its end comes out at the left of the next
    // line, under the list: the list is put back)
    let o = off(v.tab);
    let shift = (o * s).round() as usize;
    let row = w as usize * 4;
    let kept: Vec<u8> = if shift == 0 { Vec::new() } else { canvas.chunks_exact(row).flat_map(|r| r[..shift * 4].iter().copied()).collect() };
    let hf = y0 + match v.tab { 4 => cal_size(crate::calpage::orbit_on()).1 as f32, t => height0(t) as f32 };
    {
        let _ptr = crate::draw::pointer_in(o);
        crate::finish::glass_nudge(o, 0.0);
        let rows = if shift == 0 { h } else { h - 1 };
        // (its own canvas to the byte: what's laid over a page whole asks for just as much)
        let theirs = paint_page(p, &mut canvas[shift * 4..shift * 4 + row * rows as usize], w, rows, s, 1.0, v, Some((y0, wf - o, hf)));
        hits.extend(theirs.into_iter().map(|t| (t.0 + o, t.1, t.2, t.3, t.4)));
        crate::finish::glass_nudge(-o, 0.0);
        crate::finish::glass_canvas(w, h);
        crate::draw::blob_canvas(w, h);
    }
    if shift > 0 { for (r, k) in canvas.chunks_exact_mut(row).zip(kept.chunks_exact(shift * 4)) { r[..shift * 4].copy_from_slice(k); } }
    // (a page of Settings on the Gaming tab goes where it's told)
    if let (3, Some((st, at))) = (v.tab, v.guest.filter(|_| v.game_page > 0)) {
        let mut st = st.borrow_mut();
        let mut mo = v.motion.borrow_mut();
        st.guest = Some((LX + o, y0 + TOP_Y + GAME_TABS, 1018.0, hf - PAD));
        st.motion.instant = mo.instant;
        *at.borrow_mut() = crate::prefs::paint(p, canvas, w, h, s, 1.0, &mut st);
        st.motion.instant = false;
        if st.motion.moving { mo.moving = true; }
    }
}

// ── the list ──

struct Ink { text: Color, sub: Color, /* what's not picked: over glass the panel under it can be anything, so full ink */ quiet: Color, accent: Color, on_accent: Color, well: Color, high: Color, control: Color, line: Color }
fn inks(p: &Painter) -> Ink {
    let c = &p.colors;
    let (ow, oc) = crate::draw::outline(c.text, c.accent);
    let _ = ow;
    Ink { text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), quiet: if crate::draw::look().liquid { c.text } else { c.m("on_surface_variant", (160, 160, 160), 1.0) }, accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), well: c.m("surface_container", (5, 5, 5), 1.0),
        high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0), line: if crate::draw::look().outline > 0.0 { oc } else { card_edge(c.text, c.hair) } }
}
/// a card's line in a style with none of its own
pub fn card_edge(text: Color, hair: Color) -> Color { alpha(text, hair.alpha().max(0.16)) }
/// `body` a little towards `ink` (under the pointer, held)
fn tint(body: Color, ink: Color, k: f32) -> Color { crate::draw::lerp(body, Color::from_rgba(ink.red(), ink.green(), ink.blue(), 1.0).unwrap_or(ink), k) }
/// a filled box whose corners Roundness can't take past a pill
#[allow(clippy::too_many_arguments)]
fn fill(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, c: Color) { crate::draw::capped(crate::draw::theme_corner(h, 2.0) * s, || Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, c)); }
#[allow(clippy::too_many_arguments)]
fn card(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, k: &Ink) { crate::draw::capped(card_r(w, h) * s, || edged(pm, x, y, w, h, 18.0, s, k.well, k.line)); }

/// how round a card is: as Roundness says, in proportion to its size (turned up, a small card was
/// a blob its title and its rows stuck out of)
fn card_r(w: f32, h: f32) -> f32 { crate::draw::theme_corner(h, 8.0).min(crate::draw::card_corner(18.0, w, h)) }
/// how much further in than `base` a card's content keeps, for its corners (Roundness turned up)
fn into(w: f32, h: f32, base: f32) -> f32 { if !crate::draw::turned_up() { return (crate::draw::pad_in(18.0, w, h, base) - base).min(if base < 13.0 { 12.0 } else { 10.0 }); } (crate::draw::curve_in(card_r(w, h), w.min(h) / 2.0, 13.0) + 5.0 - base).ceil().clamp(0.0, 12.0) }

/// a card of the page, coming in by itself
#[allow(clippy::too_many_arguments)]
fn panel(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, k: &Ink) { block(x, y, w, h); card(pm, x, y, w, h, s, k); }

/// your picture, or a person
#[allow(clippy::too_many_arguments)]
fn face(p: &mut Painter, pm: &mut PixmapMut, v: &View, x: f32, y: f32, d: f32, s: f32, k: &Ink) {
    let r = crate::draw::theme_corner(d, 5.0);
    match v.avatar {
        Some(a) => {
            let Some(path) = rrect(x * s, y * s, d * s, d * s, r * s) else { return };
            let z = d * s / a.width().min(a.height()).max(1) as f32;
            let mut paint = Paint { anti_alias: true, ..Default::default() };
            paint.shader = tiny_skia::Pattern::new(a.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bilinear, 1.0, Transform::from_row(z, 0.0, 0.0, z, x * s, y * s));
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        }
        None => { Painter::pill(pm, x * s, y * s, d * s, d * s, r * s, k.control); glyph(p, pm, "person", x + d / 2.0, y + d / 2.0, d * 0.52, k.text, s); }
    }
}
fn greeting(v: &View) -> String {
    let hh = crate::stats::clock_parts().0.0;
    if crate::draw::look().chamfer { return crate::wcyber::hail(hh, v.user, 1); }
    let hello = if hh < 5 { "Good night" } else if hh < 12 { "Good morning" } else if hh < 18 { "Good afternoon" } else { "Good evening" };
    format!("{}, {}", crate::i18n::tr(hello), v.user)
}
fn up(v: &View) -> String { if v.uptime.is_empty() { String::new() } else { crate::i18n::trf("up {}", &[&v.uptime]) } }


pub const POWER: [(&str, &str); 5] = [("lock", "Lock"), ("bedtime", "Sleep"), ("logout", "Log out"), ("restart_alt", "Restart"), ("power_settings_new", "Shut down")];

/// the field that filters the pages (what's typed goes there by itself)
#[allow(clippy::too_many_arguments)]
fn filter(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), s: f32, k: &Ink) {
    let f = find();
    edged(pm, x, y, w, h, 10.0, s, k.control, if f.is_empty() { k.line } else { k.accent });
    let room = w - 22.0;
    if f.is_empty() {
        let px = fit_px(p, if w < 120.0 { "Filter…" } else { "Filter pages…" }, 12.0, room, s).max(9.0);
        let t = p.fit(if w < 120.0 { "Filter…" } else { "Filter pages…" }, px * s, 0, room * s);
        p.text_k(pm, &t, (x + 11.0) * s, (y + h / 2.0) * s, px * s, k.sub, 0);
        return;
    }
    let end = p.typed_in(pm, crate::draw::mid("typed-pages", 0), &f, (x + 11.0) * s, (y + h / 2.0) * s, 12.0 * s, (room - 2.0) * s, k.text, 0, false) / s;
    Painter::pill_plain(pm, (end + 1.0) * s, (y + h / 2.0 - 7.5) * s, 1.5 * s, 15.0 * s, 0.0, k.accent);
}

/// the list down the side: its name, the filter, the pages with their numbers, what the keys do
#[allow(clippy::too_many_arguments)]
fn list_side(p: &mut Painter, pm: &mut PixmapMut, v: &View, s: f32, dy: f32, hf: f32, mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{lerp, mid as id, OUT_CUBIC, STANDARD};
    let k = inks(p);
    let small = NARROW.get();
    let (x, w, e) = (P, list_w(), ease());
    let y = dy + P + e;
    let mut ly = y + 4.0;
    if !small {
        caps_px(p, pm, "Control center", x + 2.0 + e * 0.6, y + 10.0, w - 4.0 - e, 11.0, s, k.text);
        filter(p, pm, (x + 1.0, y + 25.0, w - 2.0, 32.0), s, &k);
        ly = y + ROWS_Y;
    }
    let l = found();
    // (the picked one's fill glides to where you pick; filtered away, it fades)
    let place = l.iter().position(|i| *i == v.tab);
    let at = mo.to(id("hltab", 0), place.unwrap_or(0) as f32, 280.0, STANDARD);
    let there = mo.to(id("hltaba", 0), place.is_some() as u8 as f32, 150.0, OUT_CUBIC);
    if there > 0.003 { fill(pm, x, ly + at * ROW, w, ROW - 2.0, 12.0, s, alpha(k.accent, there)); }
    for (n, i) in l.iter().enumerate() {
        let ((ic, name), i) = (PAGES[*i], *i);
        let (ry, on) = (ly + n as f32 * ROW, i == v.tab);
        let hk = mo.to(id("hltabh", i), (v.hover == Some(Hit::Tab(i)) && !on) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { fill(pm, x, ry, w, ROW - 2.0, 12.0, s, alpha(k.text, 0.07 * hk)); }
        // (its ink as much on the accent as the fill is under it)
        let ink = lerp(lerp(k.quiet, k.text, if small { hk } else { 1.0 }), k.on_accent, (1.0 - (at - n as f32).abs()).clamp(0.0, 1.0) * there);
        let mid = ry + (ROW - 2.0) / 2.0;
        glyph_f(p, pm, ic, if small { x + w / 2.0 } else { x + 18.0 }, mid, 18.0, ink, s, on);
        if !small {
            let room = w - 36.0 - 26.0;
            let px = fit_px_k(p, name, 13.0, room, s, 5).max(9.5);
            let t = p.fit(name, px * s, 5, room * s);
            p.text_k(pm, &t, (x + 36.0) * s, mid * s, px * s, ink, 5);
            let t = i.to_string();
            let tw = tnum_w(p, &t, 10.0 * s, 0) / s;
            tnum(p, pm, &t, (x + w - 10.0 - tw) * s, mid * s, 10.0 * s, alpha(ink, 0.75), 0);
        }
        hits.push((x, ry - 1.0, w, ROW, Hit::Tab(i)));
    }
    if small { return; }
    if l.is_empty() { let t = p.fit("No page is called that", 11.5 * s, 0, (w - 12.0) * s); p.text_k(pm, &t, (x + 6.0) * s, (ly + 18.0) * s, 11.5 * s, k.sub, 0); }
    // (at its foot: what the keys do, and how many are left)
    let hint = crate::i18n::trf("Tab and Shift+Tab go round, typing filters ({} of {})", &[&l.len(), &PAGES.len()]);
    let lines = crate::faces::wrap_pub(p, &hint, 10.5 * s, (w - 4.0 - e) * s, 0);
    let n = lines.len().min(4);
    let foot = dy + hf - P - e;
    let from = foot - n as f32 * 14.0;
    if from - 10.0 > ly + 8.0 * ROW - 6.0 {
        Painter::pill_plain(pm, x * s, (from - 9.0) * s, w * s, s.floor().max(1.0), 0.0, if k.line.alpha() > 0.05 { k.line } else { alpha(k.text, 0.12) });
        for (i, t) in lines.iter().take(n).enumerate() { p.text_k(pm, t, (x + 2.0 + e * 0.6) * s, (from + 7.0 + i as f32 * 14.0) * s, 10.5 * s, k.quiet, 0); }
    }
}

/// the list on top: each page an icon over its name, its number at the corner, the filter at the end
#[allow(clippy::too_many_arguments)]
fn list_top(p: &mut Painter, pm: &mut PixmapMut, v: &View, s: f32, dy: f32, wf: f32, mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{lerp, mid as id, OUT_CUBIC, STANDARD};
    let k = inks(p);
    let (w, y) = (TOP_W, dy + P);
    let x = (wf - w) / 2.0;
    crate::draw::capped(crate::draw::theme_corner(TOP_H, 4.0) * s, || edged(pm, x, y, w, TOP_H, 18.0, s, k.well, k.line));
    let l = found();
    let place = l.iter().position(|i| *i == v.tab);
    let at = mo.to(id("hltab", 0), place.unwrap_or(0) as f32, 280.0, STANDARD);
    let there = mo.to(id("hltaba", 0), place.is_some() as u8 as f32, 150.0, OUT_CUBIC);
    if there > 0.003 { fill(pm, x + 4.0 + at * CELL, y + 4.0, CELL - 8.0, TOP_H - 8.0, 14.0, s, alpha(k.accent, there)); }
    for (n, i) in l.iter().enumerate() {
        let ((ic, name), i) = (PAGES[*i], *i);
        let (cx, on) = (x + n as f32 * CELL, i == v.tab);
        let hk = mo.to(id("hltabh", i), (v.hover == Some(Hit::Tab(i)) && !on) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { fill(pm, cx + 4.0, y + 4.0, CELL - 8.0, TOP_H - 8.0, 14.0, s, alpha(k.text, 0.07 * hk)); }
        let ink = lerp(k.text, k.on_accent, (1.0 - (at - n as f32).abs()).clamp(0.0, 1.0) * there);
        glyph_f(p, pm, ic, cx + CELL / 2.0, y + 21.0, 20.0, ink, s, on);
        let room = CELL - 14.0;
        let px = fit_px_k(p, name, 10.5, room, s, 5).max(8.0);
        let t = p.fit(name, px * s, 5, room * s);
        centered(p, pm, &t, cx + CELL / 2.0, y + 41.0, px, ink, 5, s);
        tnum(p, pm, &i.to_string(), (cx + CELL - 17.0) * s, (y + 14.0) * s, 9.0 * s, alpha(ink, 0.7), 0);
        hits.push((cx, y, CELL, TOP_H, Hit::Tab(i)));
    }
    if l.is_empty() { p.text_k(pm, "No page is called that", (x + 20.0) * s, (y + TOP_H / 2.0) * s, 12.0 * s, k.sub, 0); }
    filter(p, pm, (x + w - 86.0, y + 13.0, 76.0, 30.0), s, &k);
}

/// a day's short name ("2026-12-29": Tue)
fn short_day(date: &str) -> &'static str {
    let n: Vec<i32> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    let [y, m, d] = n[..] else { return "" };
    let (y, m) = if m < 3 { (y - 1, m + 12) } else { (y, m) };
    ["Sat", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri"][((d + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400) % 7) as usize]
}

fn weather_glyph(n: &crate::desk::Weather) -> &'static str { crate::desk::weather_icon(n.code, n.day) }

#[cfg(test)]
mod tests {
    use super::*;
    fn all(mut f: impl FnMut(Look)) {
        for l in [Look::Top, Look::Side] { for small in [false, true] { LOOK.set(l); NARROW.set(small); f(l); } }
        LOOK.set(Look::Classic);
        NARROW.set(false);
    }

    #[test]
    fn the_newer_layouts() {
        // the setting: anything else is the one it came with
        for (s, n) in [("classic", "classic"), ("top", "top"), ("side", "side"), ("else", "classic"), ("", "classic")] { assert_eq!(name(&serde_json::json!({ "menus": { "hubLook": s } })), n); }
        assert_eq!(name(&serde_json::json!({})), "classic");
        // the classic one: every size and place its own
        for t in 0..11 { assert_eq!((wide(t, 700), tall(t, 500), off(t), on(t)), (700, 500, 0.0, false)); }
        all(|l| {
            for t in 0..PAGES.len() {
                assert!(on(t));
                let (w, h) = (super::super::width(t) as f32, super::super::height(t) as f32);
                if l == Look::Side { assert!(h >= rail_h(), "{t}: {h} high, the list {}", rail_h()); }
                // (a laptop's screen shows all of it: what doesn't fit is shown smaller, from 720 high)
                assert!(h <= 720.0, "{l:?} {t}: {h} high");
                assert!(w <= 1340.0);
            }
            // Controls is as wide as the pages after it: the menu keeps its size from one to the other
            assert_eq!(super::super::width(0), super::super::width(1));
            assert_eq!((super::super::width(1), super::super::height(0)), (super::super::width(2), super::super::height(1)));
            // Tools, Convert and Download stay menus of their own
            assert_eq!((on(8), on(9), on(10), off(8)), (false, false, false, 0.0));
        });
        // the wheel: a notch a page, no further than the ends; a touchpad's little steps add up
        WHEEL.with(|w| w.set(0.0));
        assert_eq!((wheel(0, 1.0, 15.0), wheel(3, -1.0, -15.0), wheel(7, 1.0, 15.0), wheel(0, -1.0, -15.0)), (Some(1), Some(2), None, None));
        assert_eq!((wheel(4, 0.0, 15.0), wheel(4, 0.0, 15.0), wheel(4, 0.0, 15.0)), (None, None, Some(5)));
        // (the other way: begun anew)
        assert_eq!((wheel(4, 0.0, 30.0), wheel(4, 0.0, -30.0), wheel(4, 0.0, -30.0)), (None, None, Some(3)));
        // Tab goes round and round
        assert_eq!((step(0, false), step(7, false), step(0, true), step(5, true)), (1, 0, 7, 4));
    }

    #[test]
    fn typing_filters_the_pages() {
        use crate::Keysym;
        FIND.with(|f| f.borrow_mut().clear());
        assert_eq!(found().len(), PAGES.len());
        // (a number goes there; one there's no page for does nothing)
        assert_eq!((typed(Keysym::_2, Some("2"), false, false), typed(Keysym::_9, Some("9"), false, false), typed(Keysym::Escape, None, false, false), typed(Keysym::space, Some(" "), false, false)), (Typed::To(2), Typed::No, Typed::No, Typed::No));
        assert_eq!((typed(Keysym::m, Some("m"), false, false), typed(Keysym::e, Some("e"), false, false)), (Typed::Drawn, Typed::Drawn));
        assert!(found().contains(&6), "{:?}", found());
        assert!(!found().contains(&5));
        typed(Keysym::d, Some("d"), false, false);
        assert_eq!((found(), step(0, false), typed(Keysym::Return, Some("\r"), false, false)), (vec![6], 6, Typed::To(6)));
        assert!(find().is_empty(), "gone there: the whole list again");
        for c in ["x", "q", "z"] { typed(Keysym::x, Some(c), false, false); }
        assert_eq!((found().len(), step(3, false), typed(Keysym::Return, None, false, false)), (0, 3, Typed::Drawn));
        assert_eq!((typed(Keysym::BackSpace, None, false, false), find().len(), typed(Keysym::Escape, Some("\u{1b}"), false, false), find().len()), (Typed::Drawn, 2, Typed::Drawn, 0));
        // (a field like any other: a word at a time, all of it selected and typed over)
        for c in ["n", "o", " ", "t"] { typed(Keysym::NoSymbol, Some(c), false, false); }
        typed(Keysym::BackSpace, None, true, false);
        assert_eq!(find(), "no ");
        typed(Keysym::a, None, true, false); typed(Keysym::m, Some("m"), false, false);
        assert_eq!((find().as_str(), typed(Keysym::Escape, None, false, false)), ("m", Typed::Drawn));
    }

    #[test]
    fn the_menu_grows_smoothly() {
        let l: Vec<f32> = (0..=100).map(|i| grow(i as f32 / 100.0)).collect();
        assert!(l[0].abs() < 0.001 && (l[100] - 1.0).abs() < 0.001 && l.windows(2).all(|w| w[1] >= w[0] - 0.0005), "{l:?}");
    }

    #[test]
    fn one_picture_over_another() {
        // (none of it, all of it; no colour runs into the one beside it)
        let (a, b) = (0xff10_80f0u32, 0xff00_ffffu32);
        assert_eq!((mix(a, b, 0), mix(a, b, 256)), (a, b));
        assert_eq!((lay(a, 0, 256), lay(a, b, 0)), (a, a));
        assert_eq!(lay(a, b, 256), b);
        for k in (0..=256).step_by(16) {
            for x in [0xffff_ffffu32, 0x8080_8080, 0xff00_0000, 0x0101_0101] {
                let m = lay(0xffff_ffff, x, k).to_le_bytes();
                assert!(m[3] >= 254, "{x:08x} at {k}: {m:?}");
            }
        }
    }
}
