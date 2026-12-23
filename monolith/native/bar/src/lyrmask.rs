//! Lyrics, the Mask look (#79): the line being sung large, the ones before and after it small and
//! soft; each word rises out of a mask as it's sung, a line leaves up through it and the next comes
//! in from below, the stack gliding after; a translation under each line when it's asked for. On the
//! Media page's Lyrics tab and in the Simple lyrics widget. Also the tab's other look, List, whose
//! lines glide to the next instead of jumping there.
//!
//! What's written is kept as pictures of its coverage (a line, a word, its glow), made when the line
//! comes and laid down in its colour each frame: moving a word is copying it, not writing it again.

use std::collections::HashMap;
use std::time::Instant;

use tiny_skia::{Color, PixmapMut};

use crate::draw::{Painter, OUT_CUBIC, Tween, curve, lerp_f, ms};
use crate::lyrics::{Lyrics, Word};
use crate::rtl;

/// the mockup's curves: a line going, a line (a word) coming, the stack gliding, the glow
const GO: [f32; 4] = [0.4, 0.0, 1.0, 1.0];
const COME: [f32; 4] = [0.42, 0.0, 0.16, 1.0];
const GLIDE: [f32; 4] = [0.5, 0.45, 0.0, 1.0];
const GLOW: [f32; 4] = [0.34, 0.8, 0.34, 1.0];
/// a word's spring: 55 ms to a word, critically damped (1000 / 55 a second)
const OMEGA: f32 = 1000.0 / 55.0;
/// a line's height, by its letters'
const ROW: f32 = 1.26;
/// a word is there for good after this long (its colour, its size, the spring), seconds
const SETTLED: f32 = 0.46;
/// a jump of this many lines goes there at once
const FAR: i32 = 4;

// ── when each word comes ──

/// When each word of line `i` rises, seconds. Known times as they are, 40 ms apart at least; times
/// only worked out: spread evenly over the same stretch. A line too short for its words comes whole.
/// None waits past the moment the next line takes its place
pub fn times(l: &Lyrics, i: usize) -> Vec<f32> {
    let Some((at, text)) = l.lines.get(i) else { return Vec::new() };
    if text.trim().is_empty() { return (0..3).map(|k| at + 0.07 * k as f32).collect(); }
    let w = crate::lyrics::words_of(l, i);
    let n = w.len();
    if n == 0 { return Vec::new(); }
    let next = l.lines[i + 1..].iter().map(|x| x.0).find(|t| *t > at + 0.05).unwrap_or(f32::MAX);
    let last = (next - 0.25 - 0.15).max(*at);
    let guessed = l.guessed.get(i).copied().unwrap_or(false);
    let mut out: Vec<f32> = if guessed && n > 1 {
        let step = (w[n - 1].t.min(last) - at) / (n - 1) as f32;
        if step < 0.08 { return vec![*at; n]; }
        (0..n).map(|k| at + step * k as f32).collect()
    } else {
        let mut before = f32::MIN;
        let t: Vec<f32> = w.iter().map(|w| { before = w.t.max(before + 0.04); before }).collect();
        // (crammed so close that 40 ms each falls far behind the singer)
        if t.iter().zip(&w).any(|(t, w)| t - w.t > 0.25) { return vec![w[0].t.min(last); n]; }
        t
    };
    for t in &mut out { *t = t.min(last); }
    out
}
/// how many of a line's words have come by `pos`
pub fn due(l: &Lyrics, i: usize, pos: f64) -> usize { times(l, i).iter().filter(|t| **t as f64 <= pos).count() }
/// when the next line or word comes after `pos`
pub fn next_after(l: &Lyrics, i: Option<usize>, pos: f64) -> Option<f64> {
    let line = l.lines.iter().map(|x| x.0 as f64 - 0.25).find(|t| *t > pos);
    let word = i.and_then(|i| times(l, i).into_iter().map(|t| t as f64).find(|t| *t > pos));
    match (line, word) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) }
}

/// how far a word has risen (0..1), `t` seconds after its moment
fn rise(t: f32) -> f32 { if t <= 0.0 { 0.0 } else { 1.0 - (1.0 + OMEGA * t) * (-OMEGA * t).exp() } }

// ── pictures of what's written ──

/// how much of each spot is covered; (x, y): its corner from the text's own, px. `cell`: how many
/// px a spot is (a blur is kept coarser: nothing is lost by it)
struct Pic { w: usize, h: usize, x: f32, y: f32, cell: f32, a: Vec<u8> }

/// blurred by `sigma` px
fn blurred(p: &Pic, sigma: f32) -> Pic {
    let n = ((sigma / 2.4).floor() as usize).clamp(1, 8);
    let sg = (sigma / n as f32).max(0.3);
    let r = (sg * 3.0).ceil() as usize;
    let (w, h) = (p.w.div_ceil(n) + 2 * r, p.h.div_ceil(n) + 2 * r);
    let mut a = vec![0f32; w * h];
    let part = 1.0 / (n * n) as f32;
    for y in 0..p.h { let (src, row) = (&p.a[y * p.w..(y + 1) * p.w], (y / n + r) * w + r); for (x, v) in src.iter().enumerate() { if *v > 0 { a[row + x / n] += *v as f32 * part; } } }
    let k: Vec<f32> = { let k: Vec<f32> = (0..=r).map(|i| (-((i * i) as f32) / (2.0 * sg * sg)).exp()).collect(); let all = k[0] + 2.0 * k[1..].iter().sum::<f32>(); k.into_iter().map(|v| v / all).collect() };
    let mut b = vec![0f32; w * h];
    for y in 0..h {
        let row = &a[y * w..(y + 1) * w];
        if row.iter().all(|v| *v == 0.0) { continue; }
        for x in 0..w { let mut s = row[x] * k[0]; for i in 1..=r { if x >= i { s += row[x - i] * k[i]; } if x + i < w { s += row[x + i] * k[i]; } } b[y * w + x] = s; }
    }
    let mut out = vec![0u8; w * h];
    let mut line = vec![0f32; w];
    for y in 0..h {
        line.fill(0.0);
        for i in -(r as i32)..=r as i32 { let yy = y as i32 + i; if yy < 0 || yy >= h as i32 { continue; } let f = k[i.unsigned_abs() as usize]; for (o, v) in line.iter_mut().zip(&b[yy as usize * w..]) { *o += v * f; } }
        for (o, v) in out[y * w..(y + 1) * w].iter_mut().zip(&line) { *o = (v + 0.5).min(255.0) as u8; }
    }
    Pic { w, h, x: p.x - (r * n) as f32, y: p.y - (r * n) as f32, cell: n as f32, a: out }
}

/// a coarse picture at the screen's own px (laid down many times over: stretched once, here)
fn fine(p: Pic) -> Pic {
    let n = p.cell as usize;
    if n < 2 { return p; }
    let (w, h) = (p.w * n, p.h * n);
    let at = |i: usize, most: usize| { let v = (i as f32 + 0.5) / n as f32 - 0.5; let f = v.floor(); ((f as i32).clamp(0, most as i32 - 1) as usize, (f as i32 + 1).clamp(0, most as i32 - 1) as usize, ((v - f) * 256.0) as u32) };
    let cols: Vec<_> = (0..w).map(|x| at(x, p.w)).collect();
    let mut a = vec![0u8; w * h];
    let mut line = vec![0u32; p.w];
    for y in 0..h {
        let (j, k, t) = at(y, p.h);
        for (o, (u, v)) in line.iter_mut().zip(p.a[j * p.w..].iter().zip(&p.a[k * p.w..])) { *o = *u as u32 * (256 - t) + *v as u32 * t; }
        for (o, (i, j, t)) in a[y * w..(y + 1) * w].iter_mut().zip(&cols) { *o = ((line[*i] * (256 - t) + line[*j] * t) >> 16) as u8; }
    }
    Pic { w, h, x: p.x, y: p.y, cell: 1.0, a }
}

/// soft edges at the top and the bottom of the part it's in: from, to, how far they fade
#[derive(Clone, Copy)]
struct Fade { y0: f32, y1: f32, len: f32 }

/// a colour at each strength (premultiplied)
type Ink = [[u8; 4]; 256];
fn ink(col: Color, a: f32) -> Ink {
    let c = col.premultiply();
    let a = a.clamp(0.0, 1.0);
    std::array::from_fn(|v| { let k = v as f32 * a; [(c.red() * k + 0.5) as u8, (c.green() * k + 0.5) as u8, (c.blue() * k + 0.5) as u8, (c.alpha() * k + 0.5) as u8] })
}
/// a glow with a dark shade under it
fn ink_lit(glow: Color, ga: f32, shade: f32) -> Ink {
    let g = glow.premultiply();
    std::array::from_fn(|v| {
        let v = v as f32 / 255.0;
        let (a, d) = ((v * ga).min(1.0), (v * shade).min(1.0));
        [(g.red() * a * 255.0 + 0.5) as u8, (g.green() * a * 255.0 + 0.5) as u8, (g.blue() * a * 255.0 + 0.5) as u8, ((a + d * (1.0 - a)) * 255.0 + 0.5) as u8]
    })
}

/// what's drawn on: a surface, or a picture of a part of it whose corner is at (x, y)
struct On<'a, 'b> { pm: &'a mut PixmapMut<'b>, x: i32, y: i32 }

/// one px (premultiplied) over another
#[inline(always)]
fn over(d: &mut [u8], s: [u8; 4]) {
    let v = u32::from_le_bytes([d[0], d[1], d[2], d[3]]);
    let inv = 255 - s[3] as u32;
    let a = (v & 0x00ff_00ff) * inv + 0x0080_0080;
    let b = ((v >> 8) & 0x00ff_00ff) * inv + 0x0080_0080;
    let a = ((a + ((a >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let b = (b + ((b >> 8) & 0x00ff_00ff)) & 0xff00_ff00;
    d.copy_from_slice(&(u32::from_le_bytes(s) + (a | b)).to_le_bytes());
}

/// a picture laid down in `ink` with its text's corner at (x, y), `k` times its size about `mid`;
/// only between the heights of `clip`
#[allow(clippy::too_many_arguments)]
fn lay(on: &mut On, p: &Pic, x: f32, y: f32, k: f32, mid: (f32, f32), ink: &Ink, clip: (f32, f32), fade: Fade) {
    if ink[255][3] == 0 || p.w == 0 || p.h == 0 { return; }
    let (pw, ph) = (on.pm.width() as i32, on.pm.height() as i32);
    let plain = p.cell == 1.0 && k == 1.0;
    let mut left = x + p.x;
    if plain { left = left.round(); }
    let (left, top) = (mid.0 + (left - mid.0) * k, mid.1 + (y + p.y - mid.1) * k);
    let step = p.cell * k;
    let (x0, x1) = ((left.floor() as i32).max(on.x), ((left + p.w as f32 * step).ceil() as i32).min(on.x + pw));
    let (y0, y1) = ((top.floor() as i32).max(clip.0.round() as i32).max(fade.y0.floor() as i32).max(on.y), ((top + p.h as f32 * step).ceil() as i32 + 1).min(clip.1.round() as i32).min(fade.y1.ceil() as i32).min(on.y + ph));
    if x0 >= x1 || y0 >= y1 { return; }
    // (each px between two spots: which, and how far on)
    let between = |v: f32| { let f = v.floor(); (f as i32, ((v - f) * 256.0) as u32) };
    let cols: Vec<(i32, u32)> = if plain { Vec::new() } else { (x0..x1).map(|c| between((c as f32 + 0.5 - left) / step - 0.5)).collect() };
    let mut line = vec![0u32; p.w];
    let (ox, oy) = (on.x, on.y);
    let data = on.pm.data_mut();
    for yy in y0..y1 {
        let f = (((yy as f32 + 0.5 - fade.y0).min(fade.y1 - yy as f32 - 0.5) / fade.len.max(0.5)).clamp(0.0, 1.0) * 256.0) as u32;
        if f == 0 { continue; }
        let (j, t) = between((yy as f32 + 0.5 - top) / step - 0.5);
        let row = |j: i32| (j >= 0 && (j as usize) < p.h).then(|| &p.a[j as usize * p.w..(j as usize + 1) * p.w]);
        match (row(j), row(j + 1)) {
            (None, None) => continue,
            (a, b) => {
                line.fill(0);
                if let Some(a) = a { for (o, v) in line.iter_mut().zip(a) { *o = *v as u32 * (256 - t); } }
                if let Some(b) = b.filter(|_| t > 0) { for (o, v) in line.iter_mut().zip(b) { *o += *v as u32 * t; } }
            }
        }
        let out = &mut data[(((yy - oy) * pw + x0 - ox) * 4) as usize..(((yy - oy) * pw + x1 - ox) * 4) as usize];
        let put = |d: &mut [u8], v: u32| {
            let s = ink[((v * f) >> 8).min(255) as usize];
            if s[3] != 0 { over(d, s); }
        };
        if plain {
            let from = (x0 - left as i32) as usize;
            for (d, v) in out.chunks_exact_mut(4).zip(&line[from.min(p.w)..]) { if *v > 255 { put(d, v >> 8); } }
        } else {
            let at = |i: i32| if i >= 0 && (i as usize) < p.w { line[i as usize] } else { 0 };
            for (d, (i, t)) in out.chunks_exact_mut(4).zip(&cols) { let v = (at(*i) * (256 - t) + at(i + 1) * t) >> 16; if v > 0 { put(d, v); } }
        }
    }
}

// ── writing ──

/// a word as it's written (its letters in the order they're drawn), or a part of one too long for a row
struct Piece { word: usize, text: String, rtl: Option<bool>, space: bool, w: f32 }

/// a text's width (never looked up in the shell's own words: "Home" in a song stays "Home")
fn wide(p: &mut Painter, t: &str, px: f32, k: u8) -> f32 { t.chars().map(|c| p.glyph_k(c, px, k).map_or(0.0, |(m, _)| m.advance_width)).sum() }

/// a word as it's drawn, Arabic's letters joined unless no font here has them so
fn shown(p: &Painter, t: &str) -> String {
    if !t.chars().any(rtl::is) { return t.to_string(); }
    let j = rtl::shown(t, true);
    if j.chars().any(|c| p.lacks(c)) { rtl::shown(t, false) } else { j }
}

fn pieces(p: &mut Painter, words: &[Word], px: f32, k: u8, room: f32) -> Vec<Piece> {
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let text = shown(p, &w.text);
        let ww = wide(p, &text, px, k);
        if ww <= room || w.text.chars().count() < 2 { out.push(Piece { word: i, text, rtl: rtl::word(&w.text), space: w.space, w: ww }); continue; }
        // (longer than a row, a script without spaces, a shout: cut where the row ends)
        let mut cur = String::new();
        for c in w.text.chars() {
            let mut next = cur.clone();
            next.push(c);
            if !cur.is_empty() && wide(p, &next, px, k) > room { let t = shown(p, &cur); let ww = wide(p, &t, px, k); out.push(Piece { word: i, text: t, rtl: rtl::word(&cur), space: false, w: ww }); cur = c.to_string(); } else { cur = next; }
        }
        let t = shown(p, &cur);
        let ww = wide(p, &t, px, k);
        out.push(Piece { word: i, text: t, rtl: rtl::word(&cur), space: w.space, w: ww });
    }
    out
}

/// the pieces in rows no wider than `room`: each row's first piece
fn rows(l: &[Piece], space: f32, room: f32) -> Vec<usize> {
    let mut out = vec![0];
    let mut x = 0.0;
    for (i, q) in l.iter().enumerate() {
        if i > *out.last().unwrap() && x + q.w > room + 0.5 { out.push(i); x = 0.0; }
        x += q.w + if q.space { space } else { 0.0 };
    }
    out
}
/// as few rows as that, evened out
fn even(l: &[Piece], space: f32, room: f32) -> Vec<usize> {
    let first = rows(l, space, room);
    if first.len() < 2 { return first; }
    let (mut lo, mut hi) = (room * 0.3, room);
    for _ in 0..12 { let mid = (lo + hi) / 2.0; if rows(l, space, mid).len() <= first.len() { hi = mid; } else { lo = mid; } }
    rows(l, space, hi)
}
/// a row's pieces from the left: (which, where), and how wide the row is
fn placed(l: &[Piece], space: f32, base: bool) -> (Vec<(usize, f32)>, f32) {
    let o = rtl::order(&l.iter().map(|q| q.rtl).collect::<Vec<_>>(), base);
    let (mut out, mut x) = (Vec::with_capacity(l.len()), 0.0);
    for (n, i) in o.iter().enumerate() {
        if n > 0 { let (a, b) = (o[n - 1].min(*i), o[n - 1].max(*i)); if b - a > 1 || l[a].space { x += space; } }
        out.push((*i, x));
        x += l[*i].w;
    }
    (out, x)
}

thread_local! { static RAW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// letters into a picture, the pen at (x, base)
#[allow(clippy::too_many_arguments)]
fn write(p: &mut Painter, a: &mut [u8], (w, h): (usize, usize), t: &str, x: f32, base: f32, px: f32, k: u8) {
    let mut x = x;
    // (as they're written: Arabic's joined shapes are other letters than the text's own)
    if p.waits_for(t) { RAW.with(|r| r.set(true)); }
    for c in t.chars() {
        let Some((m, bmp)) = p.glyph_k(c, px, k) else { continue };
        let (gx, gy) = ((x + m.xmin as f32).round() as i32, (base - m.height as f32 - m.ymin as f32).round() as i32);
        for r in 0..m.height as i32 {
            let y = gy + r;
            if y < 0 || y >= h as i32 { continue; }
            for q in 0..m.width as i32 {
                let xx = gx + q;
                if xx < 0 || xx >= w as i32 { continue; }
                let o = &mut a[y as usize * w + xx as usize];
                *o = (*o).max(bmp[r as usize * m.width + q as usize]);
            }
        }
        x += m.advance_width;
    }
}
/// a round spot
fn dot(a: &mut [u8], (w, h): (usize, usize), cx: f32, cy: f32, r: f32) {
    for y in ((cy - r).floor().max(0.0) as usize)..((cy + r).ceil() as usize + 1).min(h) { for x in ((cx - r).floor().max(0.0) as usize)..((cx + r).ceil() as usize + 1).min(w) {
        let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
        a[y * w + x] = a[y * w + x].max(((r + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8);
    } }
}

/// a word of the line being sung: which, its row's top and height, its middle, its picture and glow
struct Up { word: usize, y: f32, h: f32, mid: f32, pic: Pic, lit: Pic }
/// a line as it's written: how tall it is; whole, or word by word; what's softly round it; its
/// translation and how much taller that makes it
struct Block { h: f32, words: Vec<Up>, whole: Option<Pic>, lit: Option<Pic>, tr: Option<(Pic, Option<Pic>, f32)>, px: f32, rtl: bool,
    /// its widest row, px
    across: f32,
    /// letters still on their way (another script's font being read): made again next time
    raw: bool }

/// how a line is written
#[derive(Clone, Copy)]
struct Hand { px: f32, k: u8, room: f32, row: f32, most: usize, align: u8 }

/// where a row of `w` px starts in `room` (0 left, 1 the middle, 2 right; left is the side a line
/// begins at: right for Hebrew and Arabic)
fn start(align: u8, rtl: bool, room: f32, w: f32) -> f32 { match (align, rtl) { (1, _) => (room - w) / 2.0, (2, _) | (0, true) => room - w, _ => 0.0 } }

/// a text's rows in one picture: it, their height, the widest one's width
fn written(p: &mut Painter, words: &[Word], h: Hand, base: bool) -> (Pic, f32, f32) {
    let space = wide(p, " ", h.px, h.k);
    let mut l = pieces(p, words, h.px, h.k, h.room);
    let mut at = even(&l, space, h.room);
    // (more rows than there's room for: the last one ends in dots)
    if at.len() > h.most.max(1) {
        at = rows(&l, space, h.room);
        l.truncate(at[h.most.max(1)]);
        at.truncate(h.most.max(1));
        let dots = wide(p, "…", h.px, h.k);
        let last = *at.last().unwrap();
        while l.len() > last + 1 && placed(&l[last..], space, base).1 + dots > h.room { l.pop(); }
        if let Some(q) = l.last_mut() { q.text = if base { format!("…{}", q.text) } else { format!("{}…", q.text) }; q.w += dots; }
    }
    let row = h.px * h.row;
    let m = (h.px * 0.4).ceil();
    let (w, hh) = ((h.room + 2.0 * m).ceil() as usize, (at.len() as f32 * row + 2.0 * m).ceil() as usize);
    let mut a = vec![0u8; w * hh];
    let (asc, desc) = p.metrics(h.px, h.k);
    let mut across = 0f32;
    for (r, from) in at.iter().enumerate() {
        let part = &l[*from..at.get(r + 1).copied().unwrap_or(l.len())];
        let (pl, used) = placed(part, space, base);
        across = across.max(used);
        let x0 = m + start(h.align, base, h.room, used);
        for (i, x) in pl { write(p, &mut a, (w, hh), &part[i].text, x0 + x, m + r as f32 * row + (row - (asc - desc)) / 2.0 + asc, h.px, h.k); }
    }
    (Pic { w, h: hh, x: -m, y: -m, cell: 1.0, a }, at.len() as f32 * row, across)
}

/// how a look writes a line's translation
struct Under { px: f32, k: u8, gap: f32, dark: Option<f32> }

/// the words of a text that has no times (a translation)
fn split(t: &str) -> Vec<Word> { crate::i18n::units(t).iter().enumerate().fold(Vec::new(), |mut v: Vec<Word>, (i, (sp, w))| { if *sp && i > 0 { if let Some(l) = v.last_mut() { l.space = true; } } v.push(Word { t: 0.0, text: w.to_string(), space: false }); v }) }

fn under(p: &mut Painter, t: Option<&str>, h: Hand, u: &Under) -> Option<(Pic, Option<Pic>, f32)> {
    let t = t?;
    let (pic, th, _) = written(p, &split(t), Hand { px: u.px, k: u.k, row: 1.5, most: 3, ..h }, rtl::line(t));
    let lit = u.dark.map(|d| fine(blurred(&pic, d)));
    Some((pic, lit, th + u.gap))
}

/// a line written small, whole (a rest between lines: three dots). `soft`: blurred by so many px
fn small(p: &mut Painter, l: &Lyrics, i: usize, h: Hand, soft: f32, note: bool, tr: Option<&str>, u: &Under) -> Block {
    let text = &l.lines[i].1;
    let base = rtl::line(text);
    let (pic, hh, across) = if text.trim().is_empty() && !note {
        let (d, g) = (h.px * 0.34, h.px * 0.26);
        let used = 3.0 * d + 2.0 * g;
        let row = h.px * h.row;
        let m = 2.0;
        let (w, hh) = ((h.room + 2.0 * m).ceil() as usize, (row + 2.0 * m).ceil() as usize);
        let mut a = vec![0u8; w * hh];
        for k in 0..3 { dot(&mut a, (w, hh), m + start(h.align, base, h.room, used) + d / 2.0 + k as f32 * (d + g), m + row / 2.0, d / 2.0); }
        (Pic { w, h: hh, x: -m, y: -m, cell: 1.0, a }, row, used)
    } else {
        let words = if text.trim().is_empty() { vec![Word { t: 0.0, text: "\u{266a}".into(), space: false }] } else { crate::lyrics::words_of(l, i) };
        written(p, &words, h, base)
    };
    let lit = u.dark.map(|_| fine(blurred(&pic, h.px * 0.22)));
    let pic = if soft > 0.2 { fine(blurred(&pic, soft)) } else { pic };
    let tr = if text.trim().is_empty() { None } else { under(p, tr, h, u) };
    let raw = RAW.with(|r| r.replace(false));
    Block { h: hh, words: Vec::new(), whole: Some(pic), lit, tr, px: h.px, rtl: base, across, raw }
}

/// the line being sung, word by word, smaller when it wouldn't fit `tall` otherwise
fn big(p: &mut Painter, l: &Lyrics, i: Option<usize>, mut h: Hand, tall: f32, glow: f32, tr: Option<&str>, u: &Under) -> Block {
    let text = i.map(|i| l.lines[i].1.as_str()).unwrap_or("");
    let base = rtl::line(text);
    let mut words = Vec::new();
    if text.trim().is_empty() {
        // (a rest: three dots, each out of a mask of its own)
        let (d, g) = (h.px * 0.34, h.px * 0.26);
        let row = h.px * h.row;
        let x0 = start(h.align, base, h.room, 3.0 * d + 2.0 * g);
        for k in 0..3 {
            let n = d.ceil() as usize + 2;
            let mut a = vec![0u8; n * n];
            dot(&mut a, (n, n), 1.0 + d / 2.0, 1.0 + d / 2.0, d / 2.0);
            let pic = Pic { w: n, h: n, x: x0 + k as f32 * (d + g) - 1.0, y: (row - d) / 2.0 - 1.0, cell: 1.0, a };
            let lit = fine(blurred(&pic, glow));
            words.push(Up { word: k, y: (row - d) / 2.0 - 1.0, h: d + 2.0, mid: x0 + k as f32 * (d + g) + d / 2.0, pic, lit });
        }
        return Block { h: row, words, whole: None, lit: None, tr: None, px: h.px, rtl: base, across: 0.0, raw: false };
    }
    let i = i.unwrap_or(0);
    let list = crate::lyrics::words_of(l, i);
    let least = (h.px * 0.45).max(9.0);
    // (measured once: a smaller size is the same line in more room)
    let whole = pieces(p, &list, h.px, h.k, f32::MAX);
    let (sp, widest) = (wide(p, " ", h.px, h.k), whole.iter().map(|q| q.w).fold(0.0, f32::max));
    let mut f = 1.0f32;
    while h.px * f > least && (widest * f > h.room || rows(&whole, sp, h.room / f).len() as f32 * h.px * f * h.row > tall) { f *= 0.94; }
    h.px = (h.px * f).max(least.min(h.px));
    let space = wide(p, " ", h.px, h.k);
    let l_ = pieces(p, &list, h.px, h.k, h.room);
    let at = even(&l_, space, h.room);
    let row = h.px * h.row;
    let (asc, desc) = p.metrics(h.px, h.k);
    let m = (h.px * 0.4).ceil();
    for (r, from) in at.iter().enumerate() {
        let part = &l_[*from..at.get(r + 1).copied().unwrap_or(l_.len())];
        let (pl, used) = placed(part, space, base);
        let x0 = start(h.align, base, h.room, used);
        for (n, x) in pl {
            let q = &part[n];
            let (w, hh) = ((q.w + 2.0 * m).ceil() as usize, (row + 2.0 * m).ceil() as usize);
            let mut a = vec![0u8; w * hh];
            write(p, &mut a, (w, hh), &q.text, m, m + (row - (asc - desc)) / 2.0 + asc, h.px, h.k);
            // (on whole px across, as the letters were: words a hair apart otherwise)
            let pic = Pic { w, h: hh, x: (x0 + x).round() - m, y: r as f32 * row - m, cell: 1.0, a };
            let lit = fine(blurred(&pic, glow));
            words.push(Up { word: q.word, y: r as f32 * row, h: row, mid: x0 + x + q.w / 2.0, pic, lit });
        }
    }
    let tr = under(p, tr, h, u);
    let raw = RAW.with(|r| r.replace(false));
    Block { h: at.len() as f32 * row, words, whole: None, lit: None, tr, px: h.px, rtl: base, across: 0.0, raw }
}

// ── a place lyrics are shown ──

/// what one place shows and how it's moving there (the tab, each widget)
struct Place {
    song: String, used: Instant,
    /// the line shown (-1: none yet, the song's beginning), when it came (None: long since), the one before
    cur: i32, since: Option<Instant>, was: i32,
    /// the stack's way to its place: how far off it was when the line came, px
    off: f32,
    /// the song's time as last shown (never a touch back: a player's word may lag a moment); paused
    /// at, since when; and what a pause gave the words under way when it ended
    at: f32, paused: Option<(f32, Instant)>, credit: (f32, f32),
    /// where each line's middle was drawn last, the top of the one being sung, and where the one
    /// leaving stood when it began to
    last: HashMap<i32, f32>, top: f32, left: f32,
    /// the translations' way in and out, and the waiting dots'
    tr: Tween, wait: Tween,
    kept: HashMap<(i32, u8), Block>, made: String,
    /// the List's line, gliding: from, to, since
    list: Option<(f32, usize, Instant)>,
    shade: Option<(String, Pic)>,
    /// all that's at rest in one picture while single words come: what it's of, where it is, and
    /// where each of its rows begins and ends
    base: Option<(String, tiny_skia::Pixmap, (i32, i32), Vec<(usize, usize)>)>,
}
impl Place {
    fn new() -> Place {
        Place { song: String::new(), used: Instant::now(), cur: -1, since: None, was: -1, off: 0.0, at: 0.0, paused: None, credit: (0.0, 0.0), last: HashMap::new(), top: 0.0, left: 0.0,
            tr: Tween::at(0.0), wait: Tween::at(0.0), kept: HashMap::new(), made: String::new(), list: None, shade: None, base: None }
    }
    /// the song's time to show: as said, but not a touch back
    fn time(&mut self, at: f32, playing: bool) -> f32 {
        let now = Instant::now();
        let at = if playing && at < self.at && self.at - at < 0.6 { self.at } else { at };
        self.at = at;
        if !playing { self.paused = Some((at, self.paused.map_or(now, |p| p.1))); }
        else if let Some((p, t)) = self.paused.take() { self.credit = (p, t.elapsed().as_secs_f32().min(1.0)); }
        at
    }
    /// how long a word has been up: a pause doesn't stop one half way out of its mask
    fn age(&self, at: f32, due: f32) -> f32 {
        let e = at - due;
        if e < 0.0 { return e; }
        if let Some((_, t)) = self.paused { return e + t.elapsed().as_secs_f32(); }
        if due <= self.credit.0 { e + self.credit.1 } else { e }
    }
    fn tr_k(&mut self, on: bool, waiting: bool, fresh: bool) -> (f32, f32) {
        let d = if fresh { 0.0 } else { ms(350.0) };
        for (t, to) in [(&mut self.tr, on && !waiting), (&mut self.wait, on && waiting)] { let to = to as u8 as f32; if fresh { *t = Tween::at(to); } else { t.go(to, d, OUT_CUBIC); } }
        (self.tr.now(), self.wait.now())
    }
}

thread_local! { static PLACES: std::cell::RefCell<HashMap<u64, Place>> = std::cell::RefCell::new(HashMap::new()); static STILL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// while it lives, lyrics are drawn as they come to rest (the lock screen, which draws a song's
/// widgets twice a second)
pub struct Still(bool);
impl Drop for Still { fn drop(&mut self) { STILL.with(|s| s.set(self.0)); } }
pub fn still() -> Still { Still(STILL.with(|s| s.replace(true))) }

/// the Media page's pictures let go (the menu closed)
pub fn forget() { PLACES.with(|p| p.borrow_mut().remove(&TAB)); }
/// the tab's place
pub const TAB: u64 = 0;

fn with<R>(id: u64, f: impl FnOnce(&mut Place) -> R) -> R {
    PLACES.with(|p| {
        let mut p = p.borrow_mut();
        // (a widget gone, or another size now: its pictures let go. A long rest isn't that: it's
        // drawn again only when the next line comes)
        p.retain(|k, v| *k == id || v.used.elapsed().as_secs() < 600);
        while p.len() > 12 { let Some(old) = p.iter().filter(|x| *x.0 != id).min_by_key(|x| x.1.used).map(|x| *x.0) else { break }; p.remove(&old); }
        let pl = p.entry(id).or_insert_with(Place::new);
        pl.used = Instant::now();
        f(pl)
    })
}

/// how Mask is drawn somewhere. All lengths in px
pub struct Look {
    pub id: u64,
    pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub s: f32,
    /// the line being sung, its neighbours; how many of those either side; the gap between lines
    pub big: f32, pub near: f32, pub around: i32, pub gap: f32,
    pub align: u8, pub fade: f32,
    pub sung: Color, pub ink: Color,
    /// how strong the line before, the one after and those further off are; the translation of the one sung
    pub before: f32, pub after: f32, pub far: f32, pub tr_sung: f32,
    /// on the wallpaper: a dark shade round the words
    pub shade: bool,
    /// the line being sung stays put when translations fold out under it (else the two together are centred)
    pub steady: bool,
    pub vignette: bool,
}

/// the lyrics in the Mask look; true while something moves
pub fn mask(p: &mut Painter, pm: &mut PixmapMut, k: &Look, l: &Lyrics, at: f32, playing: bool, tr: Option<(&crate::lyrtrans::Set, bool)>) -> bool {
    let rest = STILL.with(|s| s.get());
    // (animations off, Reduce motion: everything in its place at once, the words there from the start and lit as they're sung)
    let calm = rest || !crate::draw::animations_on() || crate::draw::reduced_motion();
    with(k.id, |st| {
        let fresh = st.song != l.key;
        if fresh { *st = Place { song: l.key.clone(), ..Place::new() }; }
        let at = st.time(at, playing);
        let cur = crate::lyrics::index_at(&l.lines, at as f64).map_or(-1, |i| i as i32);
        let set = tr.map(|t| t.0);
        let have = set.is_some_and(|s| s.lines.iter().any(Option::is_some));
        let on = tr.is_some_and(|t| t.1);
        let (tk, wk) = st.tr_k(on && (have || set.is_some_and(|s| s.waiting)), set.is_some_and(|s| s.waiting), fresh || calm);
        // ── the pictures ──
        let made = format!("{} {} {} {} {} {} {} {} {} {:p} {:p} {}", k.w, k.big, k.near, k.align, k.s, k.shade, l.lines.len(), l.words.len(), k.h, l.lines.as_ptr(), set.map_or(std::ptr::null(), |s| s.lines.as_ptr()), p.font_stamp());
        if st.made != made { st.made = made; st.kept.clear(); }
        st.kept.retain(|_, b| !b.raw);
        let jumped = !fresh && cur != st.cur;
        if jumped { st.was = st.cur; st.left = st.top; st.since = Some(Instant::now()); st.cur = cur; } else if fresh { st.cur = cur; }
        if calm { st.since = None; }
        let far_jump = (cur - st.was).abs() >= FAR;
        let line_of = |i: i32| (i >= 0 && (i as usize) < l.lines.len()).then_some(i as usize);
        let words_under = |i: usize| set.and_then(|s| s.lines.get(i)).and_then(|t| t.as_deref());
        let least = 9.0 * k.s;
        let hand = |px: f32, w: u8, most: usize| Hand { px, k: w, room: k.w, row: ROW, most, align: k.align };
        let dark = |px: f32| k.shade.then_some((px * 0.3).max(1.0));
        let glow = k.big * 9.0 / 34.0;
        let make_big = |p: &mut Painter, st: &mut Place, i: i32| { st.kept.entry((i, 0)).or_insert_with(|| {
            let u = Under { px: (k.big * 0.5).max(least), k: 0, gap: 3.0 * k.s, dark: dark(k.big * 0.5) };
            big(p, l, line_of(i), hand(k.big, 3, 9), k.h * if on { 0.6 } else { 0.8 }, glow, line_of(i).and_then(words_under), &u)
        }); };
        let make_small = |p: &mut Painter, st: &mut Place, i: i32, far: bool| { if let Some(n) = line_of(i) { st.kept.entry((i, 1 + far as u8)).or_insert_with(|| {
            let u = Under { px: (k.near * 0.5).max(least), k: 0, gap: 3.0 * k.s, dark: dark(k.near * 0.5) };
            small(p, l, n, hand(k.near, 0, 2), k.near / 18.0 * if far { 1.8 } else { 1.2 } * if k.shade { 0.6 } else { 1.0 }, false, words_under(n), &u)
        }); } };
        make_big(p, st, cur);
        for d in 1..=k.around { for i in [cur - d, cur + d] { make_small(p, st, i, d > 1); } }
        // ── where each line goes ──
        let tall = |b: &Block, sung: bool| { let t = b.tr.as_ref().map_or(0.0, |t| t.2); let w = if sung && line_of(cur).is_some_and(|i| !l.lines[i].1.trim().is_empty()) { k.big * 0.5 * 1.5 + 3.0 * k.s } else { 0.0 }; b.h + (t * tk).max(w * wk) };
        let me = &st.kept[&(cur, 0)];
        let (bh, sung_h) = (me.h, tall(me, true));
        let mid = k.y + k.h / 2.0;
        let top = if k.steady { mid - bh / 2.0 } else { mid - sung_h / 2.0 };
        let mut rows: Vec<(i32, f32)> = Vec::new(); // (line, its top)
        let (mut up, mut down) = (top, top + sung_h);
        for d in 1..=k.around {
            if let Some(b) = st.kept.get(&(cur - d, 1 + (d > 1) as u8)) { up -= k.gap + tall(b, false); rows.push((cur - d, up)); }
            if let Some(b) = st.kept.get(&(cur + d, 1 + (d > 1) as u8)) { down += k.gap; rows.push((cur + d, down)); down += tall(b, false); }
        }
        // (the stack glides there from where this line stood, a small one further down)
        if jumped { st.off = if far_jump || calm { 0.0 } else { st.last.get(&cur).map_or(0.0, |y| y - (top + bh / 2.0)) }; }
        let since = |d: f32| st.since.map_or(1.0, |t| { let d = ms(d); if d <= 0.0 { 1.0 } else { (t.elapsed().as_secs_f32() / d).min(1.0) } });
        let off = st.off * (1.0 - curve(GLIDE, since(950.0)));
        let fade = Fade { y0: k.y, y1: k.y + k.h, len: k.fade };
        let all = (fade.y0, fade.y1);
        let come = curve(COME, since(420.0));
        let mut moving = since(420.0) < 1.0 || (off.abs() > 0.1 && since(950.0) < 1.0) || st.tr.moving() || st.wait.moving();
        // ── a soft shade behind them all (an option) ──
        if k.vignette {
            let key = format!("{} {} {}", k.w, k.h, k.s);
            if st.shade.as_ref().is_none_or(|x| x.0 != key) { st.shade = Some((key, vignette(k.w, k.h, 4.0 * k.s))); }
            if let Some((_, sh)) = &st.shade { lay(&mut On { pm, x: 0, y: 0 }, sh, k.x, k.y, 1.0, (0.0, 0.0), &ink(crate::draw::c(0, 0, 0, 255), 1.0), all, Fade { y0: k.y - 2.0, y1: k.y + k.h + 2.0, len: 1.0 }); }
        }
        let black = crate::draw::c(0, 0, 0, 255);
        let strength = |d: i32| match d { -1 => k.before, 1 => k.after, _ => k.far };
        let whole = |on: &mut On, b: &Block, y: f32, a: f32, tr_a: f32, tk: f32| {
            if a < 0.004 { return; }
            if let Some(d) = &b.lit { lay(on, d, k.x, y + k.s, 1.0, (0.0, 0.0), &ink(black, 0.7 * a), all, fade); }
            if let Some(w) = &b.whole { lay(on, w, k.x, y, 1.0, (0.0, 0.0), &ink(k.ink, a), all, fade); }
            under_line(on, b, k.x, y, a * tr_a, k.ink, tk, all, fade);
        };
        // ── the small lines: which, how high, how strong ──
        st.last.clear();
        rows.sort_by_key(|r| std::cmp::Reverse((r.0 - cur).abs()));
        let near: Vec<(i32, f32, f32)> = rows.iter().map(|(i, y)| {
            let d = i - cur;
            // (from as strong as it was: the line just sung comes up small as it leaves large)
            let was = if st.since.is_none() { strength(d) } else if *i == st.was || far_jump || (i - st.was).abs() > k.around { 0.0 } else { strength(i - st.was) };
            (*i, y + off, lerp_f(was, strength(d), come))
        }).collect();
        for (i, y, _) in &near { let h = st.kept[&(*i, 1 + ((i - cur).abs() > 1) as u8)].h; st.last.insert(*i, y + h / 2.0); }
        let small_ones = |on: &mut On| for (i, y, a) in &near { whole(on, &st.kept[&(*i, 1 + ((i - cur).abs() > 1) as u8)], *y, *a, 0.5, tk); };
        // ── the line being sung: how far each word has come ──
        let y = top + off;
        let b = &st.kept[&(cur, 0)];
        let speed = ms(1000.0);
        let due: Vec<f32> = match line_of(cur) { Some(i) => times(l, i), None => vec![f32::MIN; 3] };
        let dots = line_of(cur).is_none_or(|i| l.lines[i].1.trim().is_empty());
        let (dy, line_a) = ((1.0 - come) * 0.4 * b.h, 0.4 + 0.6 * come);
        let lit = curve(GLOW, since(if dots { 900.0 } else { 300.0 })) * 0.46;
        if since(if dots { 900.0 } else { 300.0 }) < 1.0 { moving = true; }
        let clip = (y - 0.04 * b.px, y + b.h + 0.16 * b.px);
        let mut state: Vec<(f32, f32, f32)> = Vec::with_capacity(b.words.len()); // (risen, coloured, size)
        for w in &b.words {
            let t = due.get(w.word).copied().unwrap_or(f32::MIN);
            // (the dots before the song's first line come with the place itself)
            let e = if rest { f32::MAX } else if t == f32::MIN { st.since.map_or(f32::MAX, |t| t.elapsed().as_secs_f32() - 0.07 * w.word as f32) } else { st.age(at, t) };
            if calm { state.push((1.0, (e >= 0.0) as u8 as f32, 1.0)); continue; }
            let e = if speed > 0.0 { e / speed } else if e >= 0.0 { f32::MAX } else { -1.0 };
            if e >= SETTLED { state.push((1.0, 1.0, 1.0)); continue; }
            if e > -0.05 { moving = true; }
            state.push((rise(e), (e / 0.18).clamp(0.0, 1.0), 1.0 + 0.06 * (1.0 - curve(COME, e / 0.4))));
        }
        let there = |s: &(f32, f32, f32)| *s == (1.0, 1.0, 1.0);
        // (`which`: the words at rest, or those under way)
        let glows = |on: &mut On, which: &dyn Fn(&(f32, f32, f32)) -> bool| for (w, s) in b.words.iter().zip(&state) {
            if s.0 <= 0.0 || s.1 <= 0.0 || !which(s) { continue; }
            let sh = if k.shade { 0.55 } else { 0.0 };
            lay(on, &w.lit, k.x, y + dy + (1.0 - s.0) * 1.05 * w.h, 1.0, (0.0, 0.0), &ink_lit(k.sung, lit * s.1 * line_a, sh * s.1 * line_a), all, fade);
        };
        let letters = |on: &mut On, which: &dyn Fn(&(f32, f32, f32)) -> bool| for (w, s) in b.words.iter().zip(&state) {
            if s.0 <= 0.0 || !which(s) { continue; }
            // (out of its own mask, whose foot leaves room for the tails of g and y)
            let own = (y + dy + w.y, y + dy + w.y + w.h + if dots { 0.0 } else { 0.16 * b.px });
            let clip = if calm { all } else { (own.0.max(clip.0), own.1.min(clip.1)) };
            let wy = y + dy + (1.0 - s.0) * 1.05 * w.h;
            let col = ink(crate::draw::lerp(k.ink, k.sung, s.1), lerp_f(0.45, 1.0, s.1) * line_a);
            lay(on, &w.pic, k.x, wy, s.2, (k.x + w.mid, wy + w.y + w.h / 2.0), &col, clip, fade);
        };
        let go = since(320.0);
        if st.since.is_none() && !st.tr.moving() && !calm {
            // ── only words come: all the rest is laid down as it was, in one picture ──
            let key = format!("{} {cur} {tk} {:?} {:?} {:?}", st.made, k.sung, k.ink, state.iter().map(&there).collect::<Vec<_>>());
            if st.base.as_ref().is_none_or(|b| b.0 != key) {
                let m = 2.0 * k.big;
                let (x0, y0) = (((k.x - m).floor() as i32).max(0), (k.y.floor() as i32).max(0));
                let (x1, y1) = (((k.x + k.w + m).ceil() as i32).min(pm.width() as i32), ((k.y + k.h).ceil() as i32).min(pm.height() as i32));
                st.base = tiny_skia::Pixmap::new((x1 - x0).max(1) as u32, (y1 - y0).max(1) as u32).map(|mut px| {
                    let mut on = On { pm: &mut px.as_mut(), x: x0, y: y0 };
                    small_ones(&mut on);
                    glows(&mut on, &there);
                    letters(&mut on, &there);
                    under_line(&mut on, b, k.x, y, k.tr_sung, k.sung, tk, all, fade);
                    let w = px.width() as usize;
                    let rows = px.pixels().chunks_exact(w).map(|r| { let a = r.iter().position(|c| c.alpha() > 0).unwrap_or(w); (a, r.iter().rposition(|c| c.alpha() > 0).map_or(a, |b| b + 1)) }).collect();
                    (key, px, (x0, y0), rows)
                });
            }
            glows(&mut On { pm, x: 0, y: 0 }, &|s| !there(s));
            if let Some((_, px, (x0, y0), rows)) = &st.base {
                let (w, pw) = (px.width() as usize, pm.width() as usize);
                for (n, (a, b)) in rows.iter().enumerate() {
                    if a >= b { continue; }
                    let to = (n + *y0 as usize) * pw + *x0 as usize;
                    for (d, s) in pm.data_mut()[(to + a) * 4..(to + b) * 4].chunks_exact_mut(4).zip(px.data()[(n * w + a) * 4..(n * w + b) * 4].chunks_exact(4)) { if s[3] != 0 { over(d, [s[0], s[1], s[2], s[3]]); } }
                }
            }
            letters(&mut On { pm, x: 0, y: 0 }, &|s| !there(s));
        } else {
            let on = &mut On { pm, x: 0, y: 0 };
            small_ones(on);
            // (the small one it was, gone as its words come up)
            if st.since.is_some() && !far_jump && since(200.0) < 1.0 && (cur - st.was).abs() <= k.around {
                if let Some(q) = st.kept.get(&(cur, 2)).or(st.kept.get(&(cur, 1))) { whole(on, q, y + (bh - q.h) / 2.0, strength(cur - st.was) * (1.0 - since(200.0)), 0.0, 0.0); }
            }
            // ── the line just sung, up through the mask ──
            if st.since.is_some() && go < 1.0 {
                moving = true;
                let e = curve(GO, go);
                if let Some(b) = st.kept.get(&(st.was, 0)) {
                    let (y, clip) = (st.left, (st.left - 0.04 * b.px, st.left + b.h + 0.16 * b.px));
                    let col = ink(k.sung, 1.0 - e);
                    let sh = ink_lit(k.sung, 0.0, 0.55 * (1.0 - e));
                    for w in &b.words {
                        if k.shade { lay(on, &w.lit, k.x, y - 0.4 * e * b.h, 1.0, (0.0, 0.0), &sh, all, fade); }
                        lay(on, &w.pic, k.x, y - 0.4 * e * b.h, 1.0, (0.0, 0.0), &col, clip, fade);
                    }
                    under_line(on, b, k.x, y - 6.0 * k.s * e, (1.0 - e) * k.tr_sung, k.sung, tk, all, fade);
                }
            }
            // (every glow under every word: the next word's lay over the end of this one)
            glows(on, &|_| true);
            letters(on, &|_| true);
            under_line(on, b, k.x, y, k.tr_sung * come, k.sung, tk, all, fade);
        }
        // ── a translation on its way: three dots breathing ──
        if wk > 0.01 && !dots {
            moving |= !calm && wk > 0.5;
            let d = 5.0 * k.s;
            let used = 3.0 * d + 8.0 * k.s;
            let x0 = k.x + start(k.align, b.rtl, k.w, used);
            let cy = y + b.h + 3.0 * k.s + k.big * 0.375;
            for n in 0..3 {
                let a = if calm { 0.6 } else { let t = (crate::draw::clock_s() * 1000.0 - 140.0 * n as f32) / 620.0; let f = t.rem_euclid(2.0); 0.25 + 0.75 * curve([0.4, 0.0, 0.2, 1.0], if f > 1.0 { 2.0 - f } else { f }) };
                let mut c = k.sung;
                c.set_alpha(c.alpha() * a * wk * come);
                Painter::pill_plain(pm, x0 + n as f32 * (d + 4.0 * k.s), cy - d / 2.0, d, d, d / 2.0, c);
            }
        }
        st.last.insert(cur, y + b.h / 2.0);
        st.top = y;
        // (what's no longer near isn't kept)
        let (was, leaving) = (st.was, st.since.is_some() && go < 1.0);
        st.kept.retain(|(i, kind), _| (i - cur).abs() <= k.around + 1 && (*kind > 0 || *i == cur) || leaving && *i == was);
        // (there: the way's last stretch is less than a tenth of a px)
        if st.since.is_some() && since(if dots { 900.0 } else { 420.0 }) >= 1.0 && off.abs() <= 0.1 { st.since = None; st.off = 0.0; }
        moving && !rest
    })
}
/// a line's translation under it, folding out: `k` of its height, as strong as that
#[allow(clippy::too_many_arguments)]
fn under_line(on: &mut On, b: &Block, x: f32, y: f32, a: f32, col: Color, k: f32, all: (f32, f32), fade: Fade) {
    let Some((pic, dark, h)) = b.tr.as_ref().filter(|_| k > 0.004 && a > 0.004) else { return };
    let top = y + b.h;
    let clip = if k >= 1.0 { all } else { (all.0.max(top), all.1.min(top + h * k)) };
    // (the gap above its first row)
    let y = top + h - pic_rows(pic);
    if let Some(d) = dark { lay(on, d, x, y, 1.0, (0.0, 0.0), &ink(crate::draw::c(0, 0, 0, 255), 0.7 * a * k), all, fade); }
    lay(on, pic, x, y, 1.0, (0.0, 0.0), &ink(col, a * k), clip, fade);
}
/// how tall a written picture's rows are (its margins off)
fn pic_rows(p: &Pic) -> f32 { p.h as f32 + 2.0 * p.y }

/// the shade behind the words: darkest in the middle, gone at the edges
fn vignette(w: f32, h: f32, cell: f32) -> Pic {
    let (cw, ch) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
    let mut a = vec![0u8; cw * ch];
    for y in 0..ch { for x in 0..cw {
        let (dx, dy) = (((x as f32 + 0.5) * cell / w - 0.5) / 0.74, ((y as f32 + 0.5) * cell / h - 0.54) / 0.66);
        let r = dx.hypot(dy);
        let v = if r < 0.62 { lerp_f(0.62, 0.40, r / 0.62) } else { 0.40 * (1.0 - ((r - 0.62) / 0.38).min(1.0)) };
        // (none of it at the box's own edges: no straight line there)
        let e = ((x as f32 + 0.5) * cell).min(w - (x as f32 + 0.5) * cell).min((y as f32 + 0.5) * cell).min(h - (y as f32 + 0.5) * cell) / (h * 0.16).max(1.0);
        a[y * cw + x] = (v * e.clamp(0.0, 1.0) * 255.0) as u8;
    } }
    Pic { w: cw, h: ch, x: 0.0, y: 0.0, cell, a }
}

/// The Lyrics tab's List: the line being sung at 44 % of the height, larger and in its colour, six
/// lines either side of it smaller and fainter, gliding to the next line. True while it moves
#[allow(clippy::too_many_arguments)]
pub fn list(p: &mut Painter, pm: &mut PixmapMut, area: (f32, f32, f32, f32), s: f32, l: &Lyrics, at: f32, playing: bool, tone: Color, text: Color, tr: Option<(&crate::lyrtrans::Set, bool)>) -> bool {
    let (x, y, w, h) = area;
    let calm = !crate::draw::animations_on();
    with(TAB, |st| {
        let fresh = st.song != l.key;
        if fresh { *st = Place { song: l.key.clone(), ..Place::new() }; }
        let at = st.time(at, playing);
        let cur = crate::lyrics::index_at(&l.lines, at as f64).unwrap_or(0);
        let set = tr.map(|t| t.0);
        let have = set.is_some_and(|s| s.lines.iter().any(Option::is_some));
        let (tk, _) = st.tr_k(tr.is_some_and(|t| t.1) && have, false, fresh || calm);
        let made = format!("list {w} {s} {:p} {:p} {}", l.lines.as_ptr(), set.map_or(std::ptr::null(), |s| s.lines.as_ptr()), p.font_stamp());
        if st.made != made { st.made = made; st.kept.clear(); st.cur = -1; st.since = None; st.last.clear(); }
        st.kept.retain(|_, b| !b.raw);
        // (where it is now, gliding to the line playing: 450 ms; a seek goes there at once)
        let dur = ms(450.0);
        let now = |g: Option<(f32, usize, Instant)>| g.map_or(cur as f32, |(from, to, t)| lerp_f(from, to as f32, if dur <= 0.0 { 1.0 } else { curve(OUT_CUBIC, t.elapsed().as_secs_f32() / dur) }));
        if st.list.is_none_or(|g| g.1 != cur) { let here = now(st.list); st.list = Some((if st.list.is_none() || (here - cur as f32).abs() >= FAR as f32 { cur as f32 } else { here }, cur, Instant::now())); }
        let pos = now(st.list);
        let moving = (pos - cur as f32).abs() > 0.001 || st.tr.moving();
        let (lo, hi) = ((pos.floor() as usize).min(cur).saturating_sub(6), ((pos.ceil() as usize).max(cur) + 7).min(l.lines.len()));
        let hand = |px: f32, k: u8| Hand { px: px * s, k, room: w, row: 1.34, most: 9, align: 1 };
        let mut rows: Vec<(usize, f32, f32)> = Vec::new(); // (line, how much it's the one, its height)
        for i in lo..hi {
            let on = (1.0 - (i as f32 - pos).abs()).clamp(0.0, 1.0);
            let t = set.and_then(|s| s.lines.get(i)).and_then(|t| t.as_deref());
            for (kind, px, k, want) in [(3u8, 15.0, 0u8, on < 1.0), (4, 22.0, 5, on > 0.0)] {
                if want { st.kept.entry((i as i32, kind)).or_insert_with(|| small(p, l, i, hand(px, k), 0.0, true, t, &Under { px: px * 0.72 * s, k: 0, gap: 0.0, dark: None })); }
            }
            let tall = |k: u8| st.kept.get(&(i as i32, k)).map(|b| b.h + b.tr.as_ref().map_or(0.0, |t| t.2) * tk);
            let hh = match (tall(3), tall(4)) { (Some(a), Some(b)) => lerp_f(a, b, on), (a, b) => a.or(b).unwrap_or(0.0) } + 12.0 * s;
            rows.push((i, on, hh));
        }
        // (the middle of the line it's at, or between two)
        let mid = |i: usize| rows.iter().take_while(|r| r.0 < i).map(|r| r.2).sum::<f32>() + rows.iter().find(|r| r.0 == i).map_or(0.0, |r| r.2 / 2.0);
        let f = pos.floor() as usize;
        let here = lerp_f(mid(f), mid((f + 1).min(hi.saturating_sub(1))), pos.fract());
        let mut yy = y + h * 0.44 - here;
        let fade = Fade { y0: y, y1: y + h, len: 40.0 * s };
        for (i, on, hh) in &rows {
            let d = (*i as f32 - pos).abs();
            let faint = if d <= 1.0 { 0.66 } else { lerp_f(0.66, 0.42, (d - 1.0).min(1.0)) };
            // (its small letters and its large ones as wide as each other all the way: one line growing,
            // not two. Broken into other rows at the other size: by their size only)
            let size = |k: u8| st.kept.get(&(*i as i32, k)).map(|b| (b.across, (b.h / b.px).round()));
            let grow = match (size(3), size(4)) { (Some(a), Some(b)) if a.1 == b.1 && a.0 > 1.0 => b.0 / a.0, _ => 22.0 / 15.0 };
            for (kind, a, k) in [(3u8, 1.0 - on, lerp_f(1.0, grow, *on)), (4, *on, lerp_f(1.0 / grow, 1.0, *on))] {
                let Some(b) = st.kept.get(&(*i as i32, kind)).filter(|_| a > 0.004) else { continue };
                let col = crate::draw::lerp(text, tone, *on);
                let a = a * lerp_f(faint, 1.0, *on);
                let th = b.tr.as_ref().map_or(0.0, |t| t.2) * tk;
                let (top, m) = (yy + (hh - b.h - th) / 2.0, (x + w / 2.0, yy + hh / 2.0));
                if let Some(q) = &b.whole { lay(&mut On { pm, x: 0, y: 0 }, q, x, top, k, m, &ink(col, a), (y, y + h), fade); }
                if let Some((q, _, _)) = b.tr.as_ref().filter(|_| tk > 0.004) { lay(&mut On { pm, x: 0, y: 0 }, q, x, top + b.h, k, m, &ink(col, a * 0.75 * tk), (y, y + h), fade); }
            }
            yy += hh;
        }
        st.kept.retain(|(i, _), _| *i + 1 >= lo as i32 && *i <= hi as i32);
        moving
    })
}

/// does this lyrics widget show the Mask look? (Simple lyrics and Karaoke can, #87)
pub fn picked(face: &str, o: &serde_json::Value) -> bool { matches!(face, "simpleLyrics" | "karaoke") && o["lyricsStyle"].as_str() == Some("mask") }

/// the same, for the desktop widget: sizes from its own, its settings (the Simple lyrics and Karaoke widgets)
#[allow(clippy::too_many_arguments)]
pub fn widget(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &crate::faces::Now, l: &Lyrics) -> bool {
    use crate::faces::{opt_col, opt_num, opt_on, opt_str};
    let around = opt_num(n.o, "lyricsLines", 1.0).clamp(0.0, 4.0) as i32;
    let want = crate::lyrtrans::widget(n.o);
    let set = want.as_ref().and_then(|w| l.tr.iter().find(|t| t.lang == *w));
    // (the mockup's 42 px on 574 × 276; lower ones as large as leaves its neighbours in sight)
    let big = ((h / s) * match (around, want.is_some()) { (0, false) => 0.42, (0, true) => 0.3, (_, false) => 0.235, _ => 0.19 }).min(w / s * 0.0735).max(14.0) * s;
    let align = match opt_str(n.o, "lyricsAlignment", "center") { "left" => 0, "right" => 2, _ => 1 };
    let (sx, sy) = ((w * 0.04).max(10.0 * s), if h < 90.0 * s { 0.0 } else { h * 0.04 });
    use std::hash::{Hash, Hasher};
    let mut id = std::collections::hash_map::DefaultHasher::new();
    (w as u32, h as u32, n.o.to_string()).hash(&mut id);
    let shade = !crate::draw::TEXT_SHADOW_OFF.with(|c| c.get());
    let k = Look { id: id.finish() | 1, x: sx, y: sy, w: w - 2.0 * sx, h: h - 2.0 * sy, s, big, near: (big * 20.0 / 42.0).max(10.0 * s), around, gap: big * 10.0 / 42.0, align, fade: (h * 0.08).min(22.0 * s),
        sung: opt_col(p, n.o, "lyricsSungColor", p.colors.accent), ink: opt_col(p, n.o, "lyricsColor", crate::draw::c(255, 255, 255, 255)),
        before: 0.24, after: 0.5, far: 0.16, tr_sung: 0.97, shade, steady: false, vignette: opt_on(n.o, "lyricsVignette", false) };
    let at = n.media.pos as f32 - opt_num(n.o, "lyricsOffset", 0.0) as f32;
    let _still = n.editing.then(still);
    mask(p, pm, &k, l, at, n.media.playing, set.map(|t| (t, want.is_some())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::State;

    fn song(l: &[(f32, &str)], guessed: bool) -> Lyrics {
        let mut o = Lyrics { state: State::Ok, key: "a\nb".into(), lines: l.iter().map(|(t, x)| (*t, x.to_string())).collect(), ..Lyrics::default() };
        o.words = vec![Vec::new(); o.lines.len()];
        o.guessed = vec![guessed; o.lines.len()];
        o
    }
    fn word(t: f32, x: &str) -> Word { Word { t, text: x.into(), space: true } }

    #[test]
    fn known_times_stay_and_guessed_ones_are_even() {
        let mut l = song(&[(10.0, "one two three"), (20.0, "x")], false);
        l.words[0] = vec![word(10.0, "one"), word(10.01, "two"), word(14.0, "three")];
        let t = times(&l, 0);
        assert!((t[0] - 10.0).abs() < 1e-4 && (t[1] - 10.04).abs() < 1e-3 && (t[2] - 14.0).abs() < 1e-4, "{t:?}");
        let l = song(&[(10.0, "a considerably longer line of words"), (16.0, "x")], true);
        let t = times(&l, 0);
        let step = t[1] - t[0];
        assert!(step > 0.08 && t.windows(2).all(|w| (w[1] - w[0] - step).abs() < 1e-3), "{t:?}");
        assert!(*t.last().unwrap() <= 15.61, "all up before the next line takes over");
    }
    #[test]
    fn a_line_too_short_comes_whole() {
        let l = song(&[(10.0, "so many words in here that nobody could sing"), (10.7, "x")], true);
        let t = times(&l, 0);
        assert!(t.iter().all(|x| *x == t[0]), "{t:?}");
        // known, but written far closer than they can be shown
        let mut l = song(&[(10.0, "a"), (20.0, "x")], false);
        l.words[0] = (0..12).map(|_| word(10.0, "la")).collect();
        let t = times(&l, 0);
        assert!(t.iter().all(|x| *x == t[0]), "{t:?}");
    }
    #[test]
    fn what_comes_next() {
        let l = song(&[(4.0, ""), (8.0, "x")], true);
        assert_eq!(times(&l, 0).len(), 3, "a rest is three dots");
        assert_eq!(next_after(&l, None, 0.0), Some(3.75));
        assert!((next_after(&l, Some(0), 4.01).unwrap() - 4.07).abs() < 1e-3);
        assert_eq!(due(&l, 0, 4.1), 2);
        assert_eq!(next_after(&l, Some(1), 100.0), None);
        assert!(times(&l, 9).is_empty());
    }
    #[test]
    fn a_word_rises_and_stays() {
        assert_eq!(rise(-1.0), 0.0);
        assert!(rise(0.055) > 0.2 && rise(0.055) < 0.35 && rise(SETTLED) > 0.99);
    }
    #[test]
    fn a_pause_finishes_what_was_under_way() {
        let mut s = Place::new();
        assert_eq!(s.time(5.0, true), 5.0);
        assert_eq!(s.time(4.8, true), 5.0, "a touch back is the player's word lagging");
        assert_eq!(s.time(2.0, true), 2.0, "a seek is a seek");
        s.time(2.0, false);
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(s.age(2.0, 1.99) >= 0.04 && s.age(2.0, 2.5) < 0.0);
        s.time(2.0, true);
        assert!(s.age(2.0, 1.99) >= 0.04 && (s.age(2.2, 2.1) - 0.1).abs() < 1e-3);
    }

    /// every place's edge, script and length drawn: nothing outside its box, nothing that panics
    fn look(w: f32, h: f32) -> Look {
        let c = crate::draw::c(255, 255, 255, 255);
        Look { id: 77, x: 20.0, y: 20.0, w, h, s: 1.0, big: 34.0, near: 18.0, around: 2, gap: 14.0, align: 0, fade: 20.0, sung: c, ink: c, before: 0.38, after: 0.38, far: 0.24, tr_sung: 0.84, shade: true, steady: true, vignette: true }
    }
    #[test]
    fn it_draws_inside_its_box() {
        let mut p = Painter::new();
        let long = "Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaft ".repeat(3);
        let l = song(&[(1.0, "Hello there world"), (4.0, &long), (8.0, ""), (12.0, "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{643}"), (16.0, "\u{541b}\u{306e}\u{540d}\u{306f}\u{3002}\u{541b}\u{306e}\u{540d}\u{306f}"), (20.0, "end")], true);
        for (w, h) in [(400.0, 200.0), (60.0, 30.0), (700.0, 234.0)] {
            let mut pm = tiny_skia::Pixmap::new(w as u32 + 40, h as u32 + 40).unwrap();
            for at in [0.0, 1.5, 1.6, 4.5, 8.1, 12.5, 16.5, 20.5, 1.5] {
                pm.fill(Color::TRANSPARENT);
                let set = crate::lyrtrans::Set { lang: "es".into(), waiting: false, lines: vec![Some("Hola a todos".into()); 6] };
                mask(&mut p, &mut pm.as_mut(), &look(w, h), &l, at, true, Some((&set, true)));
                let pw = pm.width() as usize;
                assert!(pm.pixels().iter().enumerate().all(|(i, c)| c.alpha() == 0 || ((19..=(h as usize + 21)).contains(&(i / pw)))), "{w}x{h} at {at}");
                // (as it comes to rest: a line's first moment may be under the box's foot)
                { let _s = still(); pm.fill(Color::TRANSPARENT); mask(&mut p, &mut pm.as_mut(), &look(w, h), &l, at, true, Some((&set, true))); }
                // (other scripts' letters come from fonts read by the shell's own loop: none here)
                if at > 1.0 && ![12.5, 16.5].contains(&at) { assert!(pm.pixels().iter().any(|c| c.red() > 40), "something's written: {w}x{h} at {at}"); }
                list(&mut p, &mut pm.as_mut(), (20.0, 20.0, w, h), 1.0, &l, at, true, look(w, h).sung, look(w, h).ink, None);
            }
        }
    }
    #[test]
    fn a_far_jump_is_at_once_and_a_near_one_glides() {
        let mut p = Painter::new();
        let all: Vec<(f32, String)> = (0..12).map(|i| (i as f32 * 5.0 + 1.0, format!("line number {i}"))).collect();
        let l = song(&all.iter().map(|x| (x.0, x.1.as_str())).collect::<Vec<_>>(), true);
        let mut pm = tiny_skia::Pixmap::new(740, 280).unwrap();
        let mut k = look(700.0, 240.0);
        k.id = 78;
        let mut go = |at: f32| { mask(&mut p, &mut pm.as_mut(), &k, &l, at, true, None); PLACES.with(|x| { let x = x.borrow(); (x[&78].cur, x[&78].off) }) };
        assert_eq!(go(3.0), (0, 0.0));
        let near = go(8.0);
        assert!(near.0 == 1 && (near.1 > 10.0 || ms(1.0) <= 0.0), "{near:?}");
        assert_eq!(go(40.0), (7, 0.0));
        let _ = still();
    }
}
