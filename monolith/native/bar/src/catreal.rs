//! The real Bongo Cat, as the pictures of three free programs draw it (shell/assets/bongocat, where
//! CREDITS.md says whose they are): it follows the mouse, or sits at a full keyboard, at 4 keys or at
//! 7. On the bar (cat.rs) and over Keys on screen (gamehud.rs). A picture is read when it's first
//! needed and kept at the size it's drawn at. No pictures there: the cat drawn in cat.rs instead.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Stroke, Transform};

/// the pictures' own size, and where the cat's ears begin in them
const W: f32 = 612.0;
const H: f32 = 354.0;
const TOP: f32 = 16.0;
/// how tall it is, in its widths
pub const TALL: f32 = (H - TOP) / W;
/// a paw stays down this long at least: the shortest press can be seen
const LEAST: Duration = Duration::from_millis(75);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind { Mouse, Keyboard, Four, Seven }
impl Kind {
    /// what a setting says (None: the one drawn by Monolith)
    pub fn of(id: &str) -> Option<Kind> { Some(match id { "mouse" => Kind::Mouse, "keyboard" => Kind::Keyboard, "4k" => Kind::Four, "7k" => Kind::Seven, _ => return None }).filter(|_| there()) }
    fn scene(self) -> &'static str { match self { Kind::Mouse => "mouse", Kind::Keyboard => "keyboard", Kind::Four => "4k", Kind::Seven => "7k" } }
    /// how many keys it has of its own (0: a whole keyboard)
    fn slots(self) -> usize { match self { Kind::Four => 4, Kind::Seven => 7, _ => 0 } }
}

fn dir() -> Option<std::path::PathBuf> {
    // (tests: this checkout's, whatever is installed)
    if cfg!(test) { return Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shell/assets/bongocat").into()); }
    Some(crate::helper::shell_dir()?.join("assets/bongocat"))
}
fn there() -> bool {
    static THERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *THERE.get_or_init(|| dir().is_some_and(|d| ["keyboard", "keyboard-up", "mouse", "4k", "7k", "leftup"].iter().all(|f| d.join(format!("{f}.png")).is_file())))
}

/// the keys in the picture: the kernel's number, the picture. The ones most often pressed first: a
/// Bedrock from before 8.3.0 tells of 32 at most
const KEYS: &[(u32, &str)] = &[
    (57, "Space"), (28, "Enter"), (14, "Backspace"), (42, "ShiftLeft"), (29, "ControlLeft"),
    (30, "KeyA"), (48, "KeyB"), (46, "KeyC"), (32, "KeyD"), (18, "KeyE"), (33, "KeyF"), (34, "KeyG"), (35, "KeyH"), (23, "KeyI"), (36, "KeyJ"), (37, "KeyK"), (38, "KeyL"), (50, "KeyM"),
    (49, "KeyN"), (24, "KeyO"), (25, "KeyP"), (16, "KeyQ"), (19, "KeyR"), (31, "KeyS"), (20, "KeyT"), (22, "KeyU"), (47, "KeyV"), (17, "KeyW"), (45, "KeyX"), (21, "KeyY"), (44, "KeyZ"),
    (103, "UpArrow"), (105, "LeftArrow"), (106, "RightArrow"), (108, "DownArrow"),
    (2, "Num1"), (3, "Num2"), (4, "Num3"), (5, "Num4"), (6, "Num5"), (7, "Num6"), (8, "Num7"), (9, "Num8"), (10, "Num9"), (11, "Num0"),
    (1, "Escape"), (15, "Tab"), (58, "CapsLock"), (56, "AltLeft"), (100, "AltRight"), (54, "ShiftRight"), (97, "ControlRight"), (125, "Meta"), (41, "BackQuote"), (53, "Slash"), (111, "Delete"),
    // (not in the picture: the one nearest to where they are)
    (12, "Num0"), (13, "Backspace"), (26, "KeyP"), (27, "Delete"), (43, "Delete"), (39, "KeyL"), (40, "Enter"), (51, "KeyM"), (52, "Slash"), (86, "ShiftLeft"), (126, "ControlRight"),
    (59, "Num1"), (60, "Num2"), (61, "Num3"), (62, "Num4"), (63, "Num5"), (64, "Num6"), (65, "Num7"), (66, "Num8"), (67, "Num9"), (68, "Num0"), (87, "Backspace"), (88, "Backspace"),
];
/// its pictures' left mouse button and right
const LMB: u32 = 272;
const RMB: u32 = 273;
fn arrow(code: u32) -> bool { matches!(code, 103 | 105 | 106 | 108) }

/// the keys it's to be told of: `own` are the ones picked for Keys on screen, as they come from left
/// to right, which the ones with 4 and 7 keys share out among theirs
pub fn codes(kind: Kind, own: &[u32]) -> Vec<u32> {
    match kind {
        Kind::Four | Kind::Seven => shared(kind, own),
        Kind::Keyboard => KEYS.iter().map(|k| k.0).collect(),
        // (its arrows aren't in this picture. The buttons first, for the same reason)
        Kind::Mouse => [LMB, RMB].into_iter().chain(KEYS.iter().map(|k| k.0).filter(|k| !arrow(*k))).collect(),
    }
}
fn shared(kind: Kind, own: &[u32]) -> Vec<u32> {
    if !own.is_empty() { return own.to_vec(); }
    if kind == Kind::Seven { vec![31, 32, 33, 57, 36, 37, 38] } else { vec![32, 33, 36, 37] }
}
/// what a key is to it: one of its 4 or 7, or the key itself. None: not one of its keys
fn what(kind: Kind, own: &[u32], code: u32) -> Option<u32> {
    let n = kind.slots();
    if n == 0 { return codes(kind, own).contains(&code).then_some(code); }
    let l = shared(kind, own);
    let i = l.iter().position(|k| *k == code)?;
    Some((((i as f32 + 0.5) * n as f32 / l.len() as f32) as u32).min(n as u32 - 1))
}

/// where the mouse is on its screen, 0 to 1 each way (as bits; told by keyfeed::pointer)
static AT: [AtomicU32; 2] = [AtomicU32::new(0x3f00_0000), AtomicU32::new(0x3f00_0000)];
/// it's there now. false: where it was already
pub fn point(x: f32, y: f32) -> bool {
    let new = [x, y].map(|v| v.clamp(0.0, 1.0).to_bits());
    let old = [0, 1].map(|i| AT[i].swap(new[i], Relaxed));
    old != new
}
pub fn pointed() -> [f32; 2] { [0, 1].map(|i| f32::from_bits(AT[i].load(Relaxed))) }

#[derive(Clone, Copy, Debug)]
struct Down { what: u32, token: u32, hit: Instant, up: Option<Instant> }
impl Down { fn live(&self, now: Instant) -> bool { self.up.is_none_or(|u| now < u.max(self.hit + LEAST)) } }

/// one of them: what it holds down, and where its mouse is
#[derive(Clone, Default, Debug)]
pub struct Real { downs: Vec<Down>, turn: usize, hand: Option<([f32; 2], Instant)>, goes: bool,
    /// put together as it was drawn last, and what of: the trail of a key is drawn many times a second
    /// behind a cat that keeps still
    whole: Option<((Kind, u32, Vec<u32>, [u32; 2]), Pixmap)> }
impl Real {
    /// a key down or up (`own`: as in `codes`)
    pub fn key(&mut self, kind: Kind, own: &[u32], code: u32, down: bool, now: Instant) {
        if !down { self.release(Some(code), now); return; }
        if let Some(w) = what(kind, own, code) { self.press(w, code, now); }
    }
    fn press(&mut self, what: u32, token: u32, now: Instant) {
        self.downs.retain(|d| d.live(now) && d.what != what);
        self.downs.push(Down { what, token, hit: now, up: None });
        if self.downs.len() > 16 { self.downs.remove(0); }
    }
    pub fn release(&mut self, token: Option<u32>, now: Instant) { for d in &mut self.downs { if token.is_none_or(|t| t == d.token) { d.up.get_or_insert(now); } } }
    /// a key was pressed, and which isn't known: one of its keys after the other, its paws by turns
    pub fn some_key(&mut self, kind: Kind, token: u32, now: Instant) {
        self.release(None, now);
        let l: &[u32] = match kind { Kind::Four => &[0, 2, 1, 3], Kind::Seven => &[1, 4, 2, 5, 0, 6, 3], _ => &[33, 36, 31, 24, 47, 19, 35, 30, 49, 20] };
        self.press(l[self.turn % l.len()], token, now);
        self.turn += 1;
    }
    /// clicked: both its paws
    pub fn both(&mut self, kind: Kind, now: Instant) {
        self.release(None, now);
        for w in match kind { Kind::Four => [1, 2], Kind::Seven => [1, 5], Kind::Keyboard => [34, 103], Kind::Mouse => [34, LMB] } { self.press(w, u32::MAX, now); }
        self.release(Some(u32::MAX), now);
    }
    /// something of it changes by itself
    pub fn moving(&self, kind: Kind, now: Instant) -> bool { self.downs.iter().any(|d| d.up.is_some() && d.live(now)) || kind == Kind::Mouse && (self.goes || self.hand.is_none_or(|h| far(h.0, pointed()) > NEAR)) }
    /// where its mouse is now, on its way to where yours is
    fn hand(&mut self, now: Instant) -> [f32; 2] {
        let to = pointed();
        let at = match self.hand {
            Some((at, t)) if crate::draw::animations_on() => {
                // (after a rest it sets off from there: the time it rested isn't part of the way)
                let dt = now.saturating_duration_since(t).as_secs_f32().min(0.034);
                let k = 1.0 - (-dt / 0.045).exp();
                [at[0] + (to[0] - at[0]) * k, at[1] + (to[1] - at[1]) * k]
            }
            _ => to,
        };
        self.goes = far(at, to) > NEAR;
        let at = if self.goes { at } else { to };
        self.hand = Some((at, now));
        at
    }
    /// what's drawn of it, as a number (the same number, the same picture)
    pub fn stamp(&self, kind: Kind, now: Instant) -> u64 {
        let keys = self.downs.iter().filter(|d| d.live(now)).fold(kind as u64 + 1, |a, d| a.wrapping_mul(1021).wrapping_add(d.what as u64 + 1));
        if kind != Kind::Mouse { return keys; }
        let q = |v: f32| (v * 2000.0) as u64;
        let (h, to) = (self.hand.map_or([0.5; 2], |h| h.0), pointed());
        [h[0], h[1], to[0], to[1]].iter().fold(keys, |a, v| a.wrapping_mul(2003).wrapping_add(q(*v)))
    }
}
const NEAR: f32 = 0.0015;
fn far(a: [f32; 2], b: [f32; 2]) -> f32 { (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) }

// ── its pictures ──

struct Sprite { pic: Pixmap, x: i32, y: i32 }
thread_local! {
    /// (which, how wide the whole is) → what's to be seen of it. None: not there, or can't be read
    static KEPT: RefCell<HashMap<(String, u32), Option<Rc<Sprite>>>> = RefCell::new(HashMap::new());
}
/// none of them is shown any more: their memory given back
pub fn forget() { KEPT.with(|k| { let mut k = k.borrow_mut(); k.clear(); k.shrink_to_fit(); }); }

/// one picture with the whole `wide` pixels wide. `round`: the table's lower corners
fn sprite(name: &str, wide: u32) -> Option<Rc<Sprite>> {
    KEPT.with(|k| {
        let key = (name.to_string(), wide);
        if let Some(s) = k.borrow().get(&key) { return s.clone(); }
        let s = read(name, wide).map(Rc::new);
        let mut k = k.borrow_mut();
        // (two sizes at most of the whole set: the bar's and the screen's. More: sizes tried in Settings)
        if k.len() > 170 { k.clear(); }
        k.insert(key, s.clone());
        s
    })
}
fn read(name: &str, wide: u32) -> Option<Sprite> {
    let bytes = std::fs::read(dir()?.join(format!("{name}.png"))).ok()?;
    let src = Pixmap::decode_png(&bytes).ok()?;
    let k = wide as f32 / W;
    let (w, h) = (((src.width() as f32 * k).ceil() as u32).max(1), ((src.height() as f32 * k).ceil() as u32).max(1));
    let mut out = smaller(&src, w, h, 1.0 / k)?;
    for q in out.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
    if matches!(name, "keyboard" | "keyboard-up" | "mouse" | "4k" | "7k") { round(&mut out, (0.035 * wide as f32).max(2.0), H * k); }
    // (only what's to be seen of it is kept)
    let (iw, d) = (w as usize, out.data());
    let ink = |x: usize, y: usize| d[(y * iw + x) * 4 + 3] > 0;
    let rows: Vec<usize> = (0..h as usize).filter(|y| (0..iw).any(|x| ink(x, *y))).collect();
    let cols: Vec<usize> = (0..iw).filter(|x| (0..h as usize).any(|y| ink(*x, y))).collect();
    let (x0, x1, y0, y1) = (*cols.first()? as i32, *cols.last()? as i32, *rows.first()? as i32, *rows.last()? as i32);
    let pic = out.clone_rect(tiny_skia::IntRect::from_ltrb(x0, y0, x1 + 1, y1 + 1)?)?;
    Some(Sprite { pic, x: x0, y: y0 })
}
/// `src` drawn w × h, each pixel the mean of what it covers (`step` of the source's each way)
fn smaller(src: &Pixmap, w: u32, h: u32, step: f32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    if step < 1.0 {
        out.as_mut().draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(1.0 / step, 1.0 / step), None);
        return Some(out);
    }
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let part = |i: u32, most: usize| { let (a, b) = (i as f32 * step, (i + 1) as f32 * step); (a as usize..(b.ceil() as usize).min(most)).map(move |s| (s, (b.min(s as f32 + 1.0) - a.max(s as f32)).max(0.0))) };
    let cols: Vec<Vec<(usize, f32)>> = (0..w).map(|x| part(x, sw).collect()).collect();
    let d = src.data();
    let o = out.data_mut();
    for y in 0..h {
        let rows: Vec<(usize, f32)> = part(y, sh).collect();
        for (x, col) in cols.iter().enumerate() {
            let mut sum = [0.0f32; 4];
            for (sy, ky) in &rows { for (sx, kx) in col { let i = (sy * sw + sx) * 4; for c in 0..4 { sum[c] += d[i + c] as f32 * ky * kx; } } }
            let i = (y as usize * w as usize + x) * 4;
            for c in 0..4 { o[i + c] = (sum[c] / (step * step)).round().min(255.0) as u8; }
        }
    }
    Some(out)
}
/// the lower corners of the table cut round
fn round(pm: &mut Pixmap, r: f32, foot: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let d = pm.data_mut();
    for y in (foot - r).max(0.0) as usize..h { for x in 0..w {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let dx = if px < r { r - px } else { (px - (w as f32 - r)).max(0.0) };
        let k = (r - dx.hypot((py - (foot - r)).max(0.0)) + 0.5).clamp(0.0, 1.0);
        if k < 1.0 { for c in &mut d[(y * w + x) * 4..][..4] { *c = (*c as f32 * k) as u8; } }
    } }
}

/// the cat as it is now, `wide` pixels wide, from (x, y). `still`: a paw down, nothing moves (Settings)
pub fn draw(pm: &mut PixmapMut, kind: Kind, cat: &mut Real, (x, y): (f32, f32), wide: f32, now: Instant, still: bool) {
    let wide = (wide.round() as u32).max(8);
    let k = wide as f32 / W;
    let (x, y) = (x.round() as i32, (y - TOP * k).round() as i32);
    let live: Vec<u32> = if still { vec![match kind { Kind::Four | Kind::Seven => 2, _ => 34 }] } else { cat.downs.retain(|d| d.live(now)); cat.downs.iter().map(|d| d.what).collect() };
    let at = if still || kind != Kind::Mouse { [0.5; 2] } else { cat.hand(now) };
    let key = (kind, wide, live, at.map(f32::to_bits));
    if still || cat.whole.as_ref().is_none_or(|w| w.0 != key) {
        // (the same memory again where it fits)
        let (w, h) = (wide + 2 * PAD as u32, (H * k).ceil() as u32 + 2 * PAD as u32);
        let mut own = match cat.whole.take() { Some((_, o)) if (o.width(), o.height()) == (w, h) => { let mut o = o; o.fill(Color::TRANSPARENT); o } _ => match Pixmap::new(w, h) { Some(o) => o, None => return } };
        compose(&mut own.as_mut(), kind, &key.2, at, wide);
        if still { over(pm, own.as_ref(), x - PAD, y - PAD); return; }
        cat.whole = Some((key, own));
    }
    if let Some((_, w)) = &cat.whole { over(pm, w.as_ref(), x - PAD, y - PAD); }
}
/// room round it: the mouse's arm and its line go a little past its box
const PAD: i32 = 2;
/// `pic` over what's there, pixel for pixel (tiny-skia's own is made for turned and faded ones: many
/// times slower)
fn over(pm: &mut PixmapMut, pic: tiny_skia::PixmapRef, x: i32, y: i32) {
    let (dw, dh, w, h) = (pm.width() as i32, pm.height() as i32, pic.width() as i32, pic.height() as i32);
    let (x0, x1) = ((-x).max(0), (dw - x).min(w));
    if x1 <= x0 { return; }
    let (d, s) = (pm.data_mut(), pic.data());
    for row in (-y).max(0)..(dh - y).min(h) {
        let (a, b) = (((row * w + x0) * 4) as usize, (((row + y) * dw + x + x0) * 4) as usize);
        let n = ((x1 - x0) * 4) as usize;
        for (d, s) in d[b..b + n].chunks_exact_mut(4).zip(s[a..a + n].chunks_exact(4)) {
            match s[3] {
                255 => d.copy_from_slice(s),
                0 => {}
                k => { let no = 255 - k as u32; for c in 0..4 { let v = d[c] as u32 * no + 128; d[c] = s[c].saturating_add(((v + (v >> 8)) >> 8) as u8); } }
            }
        }
    }
}
/// it, put together in a picture of its own
fn compose(pm: &mut PixmapMut, kind: Kind, live: &[u32], at: [f32; 2], wide: u32) {
    let k = wide as f32 / W;
    let (x, y) = (PAD, PAD);
    let put = |pm: &mut PixmapMut, name: &str, dx: f32, dy: f32| if let Some(s) = sprite(name, wide) {
        over(pm, s.pic.as_ref(), x + s.x + (dx * k).round() as i32, y + s.y + (dy * k).round() as i32);
    };
    let n = kind.slots() as u32;
    if n > 0 {
        put(pm, kind.scene(), 0.0, 0.0);
        for w in live { put(pm, &format!("{}-{w}", kind.scene()), 0.0, 0.0); }
        // (each paw goes to the middle of what it holds: three places it can be. The middle one of
        // seven, the space bar, is the left's)
        let half = if n == 4 { 2 } else { 4 };
        for (side, from, to) in [("left", 0, half), ("right", half, n)] {
            let mine: Vec<f32> = live.iter().filter(|w| **w >= from && **w < to).map(|w| (*w - from) as f32).collect();
            if mine.is_empty() { put(pm, &format!("{side}up"), 0.0, 0.0); continue; }
            let part = mine.iter().sum::<f32>() / mine.len() as f32 / (to - from - 1) as f32;
            put(pm, &format!("{side}{}", if part < 0.3 { 0 } else if part <= 0.7 { 1 } else { 2 }), 0.0, 0.0);
        }
        return;
    }
    let key = live.iter().rev().find(|w| !arrow(**w) && **w < LMB).and_then(|w| KEYS.iter().find(|q| q.0 == *w)).map(|q| q.1);
    if kind == Kind::Mouse {
        put(pm, "mouse", 0.0, 0.0);
        let (arm, dev) = reach(at);
        put(pm, "device", dev[0], dev[1]);
        for (b, name) in [(LMB, "device-left"), (RMB, "device-right")] { if live.contains(&b) { put(pm, name, dev[0], dev[1]); } }
        limb(pm, &arm, (x as f32, y as f32), k);
    } else {
        // (its other paw is for the arrows)
        match live.iter().rev().find(|w| arrow(**w)).and_then(|w| KEYS.iter().find(|q| q.0 == *w)) {
            Some(q) => { put(pm, "keyboard", 0.0, 0.0); put(pm, &format!("keys/{}", q.1), 0.0, 0.0); }
            None => put(pm, "keyboard-up", 0.0, 0.0),
        }
    }
    match key { Some(q) => put(pm, &format!("keys/{q}"), 0.0, 0.0), None => put(pm, "leftup", 0.0, 0.0) }
}

/// a curve through all of these as its handles, at `t`
fn curve(l: &[[f32; 2]], t: f32) -> [f32; 2] {
    let mut l = l.to_vec();
    while l.len() > 1 { for i in 0..l.len() - 1 { l[i] = [0, 1].map(|c| l[i][c] + (l[i + 1][c] - l[i][c]) * t); } l.pop(); }
    l[0]
}
/// the arm that reaches for the mouse, as bongocat-osu bends it (its osu.cpp, MIT): the line round it
/// from its shoulder and back to its side, and where the mouse's picture goes. `at`: 0 to 1 each way
fn reach(at: [f32; 2]) -> (Vec<[f32; 2]>, [f32; 2]) {
    let off = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]).max(0.001);
    let [fx, fy] = at;
    let p = [-97.0 * fx + 44.0 * fy + 184.0, -76.0 * fx - 40.0 * fy + 324.0];
    let (start, end) = ([211.0, 159.0], [258.0, 228.0]);
    let d = off(start, p);
    let c1 = [start[0] - 0.7237 * d / 2.0, start[1] + 0.69 * d / 2.0];
    let mut l = vec![start];
    for i in 1..6 { l.push(curve(&[start, c1, p], i as f32 / 6.0)); }
    l.push(p);
    // (across the paw, 60 wide)
    let (a, b) = (p[1] - c1[1], c1[0] - p[0]);
    let le = a.hypot(b).max(0.001);
    let q = [p[0] + a / le * 60.0, p[1] + b / le * 60.0];
    let d = off(end, q);
    let c2 = [end[0] - 0.6 * d / 2.0, end[1] + 0.8 * d / 2.0];
    let push = |to: [f32; 2], from: [f32; 2]| { let k = 20.0 / off(to, from); [to[0] + (to[0] - from[0]) * k, to[1] + (to[1] - from[1]) * k] };
    let (h1, h2) = (push(p, c1), push(q, c2));
    for i in 1..6 { l.push(curve(&[p, h1, h2, q], i as f32 / 6.0)); }
    l.push(q);
    for i in (1..6).rev() { l.push(curve(&[end, c2, q], i as f32 / 6.0)); }
    l.push(end);
    let arm = (0..=25).map(|i| { let v = curve(&l, i as f32 / 25.0); [v[0] - 38.0, v[1] - 50.0] }).collect();
    (arm, [(p[0] + q[0]) / 2.0 - 52.0 - 15.0 - 38.0, (p[1] + q[1]) / 2.0 - 34.0 + 5.0 - 50.0])
}
fn limb(pm: &mut PixmapMut, l: &[[f32; 2]], (x, y): (f32, f32), k: f32) {
    let mut pb = PathBuilder::new();
    for (i, q) in l.iter().enumerate() { let (a, b) = (x + q[0] * k, y + q[1] * k); if i == 0 { pb.move_to(a, b) } else { pb.line_to(a, b) } }
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(Color::WHITE);
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color(Color::BLACK);
    pm.stroke_path(&path, &paint, &Stroke { width: 5.6 * k, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(t: Instant, ms: u64) -> Instant { t + Duration::from_millis(ms) }

    #[test]
    fn every_picture_is_there() {
        let d = dir().unwrap();
        for (_, n) in KEYS { assert!(d.join(format!("keys/{n}.png")).is_file(), "{n}"); }
        for n in ["mouse", "device", "device-left", "device-right", "leftup", "rightup", "left0", "left1", "left2", "right0", "right1", "right2"] { assert!(sprite(n, 300).is_some(), "{n}"); }
        for (k, n) in [("4k", 4), ("7k", 7)] { for i in 0..n { assert!(sprite(&format!("{k}-{i}"), 60).is_some(), "{k}-{i}"); } }
        assert!(d.join("CREDITS.md").is_file());
        // (the first 32: the letters and the ones most pressed, for a Bedrock from before)
        assert!((16..=25).chain(30..=38).chain(44..=50).chain([57, 28, 14]).all(|c| KEYS[..32].iter().any(|k| k.0 == c)));
        assert_eq!(Kind::of("own"), None);
    }

    #[test]
    fn keys_are_shared_out() {
        let w = |k, own: &[u32], c| what(k, own, c);
        assert_eq!([32, 33, 36, 37].map(|c| w(Kind::Four, &[], c)), [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!([44, 45].map(|c| w(Kind::Four, &[44, 45], c)), [Some(1), Some(3)]);
        assert_eq!((0..7).map(|c| w(Kind::Seven, &[0, 1, 2, 3, 4, 5, 6], c).unwrap()).collect::<Vec<_>>(), (0..7).collect::<Vec<_>>());
        assert_eq!(w(Kind::Four, &[44, 45], 30), None);
        assert_eq!((w(Kind::Keyboard, &[44], 30), w(Kind::Keyboard, &[], LMB), w(Kind::Mouse, &[], LMB), w(Kind::Mouse, &[], 103)), (Some(30), None, Some(LMB), None));
    }

    #[test]
    fn a_short_press_is_seen_and_ends() {
        let (mut c, t) = (Real::default(), Instant::now());
        c.key(Kind::Four, &[], 32, true, t); c.key(Kind::Four, &[], 32, false, at(t, 2));
        let up = Real::default().stamp(Kind::Four, t);
        assert!(c.moving(Kind::Four, at(t, 40)) && c.stamp(Kind::Four, at(t, 40)) != up);
        assert!(!c.moving(Kind::Four, at(t, 90)) && c.stamp(Kind::Four, at(t, 90)) == up);
        // (which key isn't known: one at a time, the paws by turns)
        for (i, side) in [0, 1, 0, 1].into_iter().enumerate() { c.some_key(Kind::Four, 200, at(t, 1000 + i as u64 * 300)); let l: Vec<u32> = c.downs.iter().filter(|d| d.live(at(t, 1290 + i as u64 * 300))).map(|d| d.what / 2).collect(); assert_eq!(l, [side]); }
        c.release(None, at(t, 5000));
        assert!(!c.moving(Kind::Four, at(t, 5100)));
        // (its mouse comes to rest where yours is)
        c.hand(t);
        point(0.9, 0.1);
        assert!(c.moving(Kind::Mouse, t));
        for i in 0..80 { c.hand(at(t, i * 16)); }
        assert!(!c.moving(Kind::Mouse, at(t, 6000)) && c.hand.unwrap().0 == [0.9, 0.1]);
    }

    /// what they look like (MONOLITH_CATREAL_PIC=file), and nothing of them outside their box
    #[test]
    fn drawn_in_their_own_box() {
        let t = Instant::now();
        let mut all = Pixmap::new(1320, 1090).unwrap();
        all.fill(Color::from_rgba8(130, 90, 60, 255));
        for (r, (kind, keys)) in [(Kind::Mouse, [0u32, LMB, 30]), (Kind::Keyboard, [0, 19, 108]), (Kind::Four, [0, 32, 36]), (Kind::Seven, [0, 57, 38])].into_iter().enumerate() { for (i, key) in keys.into_iter().enumerate() {
            let mut c = Real::default();
            if key > 0 { c.key(kind, &[], key, true, t); }
            for (wide, bx) in [(400.0f32, i as f32 * 420.0 + 10.0), (59.0, 1258.0)] {
                let (w, h) = ((wide + 40.0) as u32, (wide * TALL) as u32 + 40);
                let mut pm = Pixmap::new(w, h).unwrap();
                c.hand = Some(([[0.5, 0.5], [0.0, 1.0], [1.0, 0.0]][i], t));
                c.goes = false;
                let q = c.hand.unwrap().0; point(q[0], q[1]);
                draw(&mut pm.as_mut(), kind, &mut c, (20.0, 20.0), wide, t, false);
                for y in 0..h { for x in 0..w { if x < 19 || x > w - 19 || y < 18 || y > h - 17 { assert_eq!(pm.pixel(x, y).unwrap().alpha(), 0, "{kind:?} {key} {wide}: ink at {x},{y} of {w}x{h}"); } } }
                all.draw_pixmap(bx as i32 - 20, (r as i32) * 260 + if wide > 100.0 { 0 } else { i as i32 * 60 }, pm.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
        } }
        // (a cat that keeps still is drawn once: the same picture again, and quickly)
        let mut pm = Pixmap::new(700, 400).unwrap();
        let mut c = Real::default();
        draw(&mut pm.as_mut(), Kind::Four, &mut c, (5.0, 5.0), 600.0, t, false);
        let (first, t0) = (pm.clone(), Instant::now());
        for _ in 0..100 { pm.fill(Color::TRANSPARENT); draw(&mut pm.as_mut(), Kind::Four, &mut c, (5.0, 5.0), 600.0, t, false); }
        assert!(pm == first);
        println!("again: {:.3} ms", t0.elapsed().as_secs_f32() * 10.0);
        if let Ok(f) = std::env::var("MONOLITH_CATREAL_PIC") { for q in all.data_mut().chunks_exact_mut(4) { q.swap(0, 2); } all.save_png(f).unwrap(); }
    }
}
