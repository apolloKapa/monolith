//! Writing in a note, in Quick access and on the Tools page alike: a click puts the caret where it
//! was pressed, a drag, Shift or a double click selects, Ctrl+A/C/X/V/Z, words and lines, the wheel.
//! `Pen` is where you are in the text; how it was last laid out is kept here (`Laid`), so a press
//! finds its letter and up and down their line.

use crate::draw::Painter;
use smithay_client_toolkit::seat::keyboard::Keysym as K;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use tiny_skia::*;

/// letters a note takes at most
const MOST: usize = 20000;
const UNDOS: usize = 100;
/// letters a title takes
const TITLE: usize = 200;

/// where you are in a note (letters from its start): the caret, and where what's selected begins
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pen { pub cur: usize, pub anchor: usize,
    /// the button is held: moving selects
    pub held: bool,
    /// turned to by the wheel: the caret isn't followed until you write or move it
    free: bool,
    /// up and down keep to where they began along the line
    goal: Option<f32>,
    undo: Vec<(String, usize)>, redo: Vec<(String, usize)>, last: Option<(Instant, u8)>,
    press: Option<(Instant, usize, u8)> }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Out { None, Moved, Changed }

/// how a note was last drawn: `who` draws it, its words' box (from the corner of the box that's
/// pressed), the lines (where each starts), the first
/// one shown and how many fit
struct Laid { who: &'static str, at: (f32, f32, f32, f32), lines: Vec<(usize, String)>, top: usize, fit: usize, lh: f32, px: f32 }
thread_local! { static LAID: RefCell<Vec<Laid>> = const { RefCell::new(Vec::new()) }; }
fn laid<T>(who: &str, f: impl FnOnce(&mut Laid) -> T) -> Option<T> { LAID.with(|l| l.borrow_mut().iter_mut().find(|x| x.who == who).map(f)) }

/// another note is opened: from its start, or (`end`) at its end
pub fn open(who: &str, text: &str, end: bool) -> Pen {
    laid(who, |l| l.top = 0);
    LIVE.with(|l| l.borrow_mut().retain(|x| x.0 != who));
    let n = if end { text.chars().count() } else { 0 };
    Pen { cur: n, anchor: n, ..Default::default() }
}

/// a line's part before its `k`th letter
fn head(l: &str, k: usize) -> &str { &l[..l.char_indices().nth(k).map_or(l.len(), |c| c.0)] }
fn count(t: &str) -> usize { t.chars().count() }
/// the line the caret is on
fn line_of(lines: &[(usize, String)], cur: usize) -> usize { lines.iter().rposition(|l| cur >= l.0).unwrap_or(0) }
/// line `i` goes on in the next one (no line end typed there)
fn wraps(lines: &[(usize, String)], i: usize) -> bool { lines.get(i + 1).is_some_and(|b| b.0 == lines[i].0 + count(&lines[i].1)) }
/// something of line `i` is selected from `a` to `b`: from where a wrapped line goes on, nothing of the one above
fn marked(lines: &[(usize, String)], i: usize, a: usize, b: usize) -> bool {
    let (start, len) = (lines[i].0, count(&lines[i].1));
    b > a && b > start && (a < start + len || a == start + len && !wraps(lines, i))
}
/// the letters of line `i` the caret can stand before: the end of a wrapped line is the next one's start
fn room(lines: &[(usize, String)], i: usize) -> usize {
    let n = count(&lines[i].1);
    if wraps(lines, i) { n.saturating_sub(1) } else { n }
}
/// the letter of line `i` nearest to `x` along it
fn nearest(lines: &[(usize, String)], i: usize, x: f32, w: &mut dyn FnMut(&str) -> f32) -> usize {
    let (l, n) = (&lines[i].1, room(lines, i));
    let (mut a, mut b) = (0, n);
    while a < b { let m = (a + b + 1) / 2; if w(head(l, m)) <= x { a = m } else { b = m - 1 } }
    if a < n && x - w(head(l, a)) > w(head(l, a + 1)) - x { a += 1; }
    lines[i].0 + a
}

/// a note's letters on their way, as it's typed in (as in a field: typed.rs): its text as last drawn,
/// which letters came and when, the ones that went (where they were in its box, and when), and the caret
struct Live { text: String, fresh: Vec<(usize, Instant)>, gone: Vec<(char, f32, f32, Instant)>, caret: Option<(crate::draw::Tween, crate::draw::Tween)> }
thread_local! { static LIVE: RefCell<Vec<(&'static str, Live)>> = const { RefCell::new(Vec::new()) }; }
/// letters that move at once at most: more (something pasted) are simply there
const AT_ONCE: usize = 48;
const COMES: f32 = 260.0;
const GOES: f32 = 170.0;

/// what differs between two texts: letters the same at their start, and at their end
fn differ(a: &[char], b: &[char]) -> (usize, usize) {
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let q = a[p..].iter().rev().zip(b[p..].iter().rev()).take_while(|(x, y)| x == y).count();
    (p, q)
}

/// `who`'s letters as they are now: what was typed since the last drawing arrives, what was taken
/// out leaves from where it stood
fn live(p: &mut Painter, who: &'static str, text: &str, px: f32, k: u8, s: f32) -> Live {
    let mut v = LIVE.with(|l| { let mut l = l.borrow_mut(); l.iter().position(|x| x.0 == who).map(|i| l.remove(i).1) }).unwrap_or_else(|| Live { text: text.to_string(), fresh: Vec::new(), gone: Vec::new(), caret: None });
    let (comes, goes) = (crate::draw::ms(COMES), crate::draw::ms(GOES));
    if comes <= 0.0 { v.fresh.clear(); v.gone.clear(); v.text = text.to_string(); return v; }
    let now = Instant::now();
    v.fresh.retain(|f| now.saturating_duration_since(f.1).as_secs_f32() < comes);
    v.gone.retain(|g| g.3.elapsed().as_secs_f32() < goes);
    if v.text != text {
        let (a, b): (Vec<char>, Vec<char>) = (v.text.chars().collect(), text.chars().collect());
        let (f, e) = differ(&a, &b);
        let (out, new) = (a.len() - f - e, b.len() - f - e);
        if out <= AT_ONCE {
            // (where they stood: by the lines as they were laid out)
            let was: Vec<(char, f32, f32)> = laid(who, |l| (f..f + out).filter_map(|i| {
                let n = line_of(&l.lines, i);
                (n >= l.top && n < l.top + l.fit && i >= l.lines[n].0 && a[i] != '\n').then(|| (a[i], p.width_k(head(&l.lines[n].1, i - l.lines[n].0), px * s, k) / s, (n - l.top) as f32 * l.lh + l.lh / 2.0))
            }).collect()).unwrap_or_default();
            for w in was { v.gone.push((w.0, w.1, w.2, now)); }
            let n = v.gone.len();
            if n > AT_ONCE { v.gone.drain(..n - AT_ONCE); }
        }
        v.fresh = v.fresh.iter().filter_map(|&(i, t)| if i < f { Some((i, t)) } else if i >= a.len() - e { Some((i + b.len() - a.len(), t)) } else { None }).collect();
        if new <= AT_ONCE { for i in 0..new { v.fresh.push((f + i, now + Duration::from_secs_f32((i as f32 * 0.012).min(0.2)))); } }
        v.text = text.to_string();
    }
    v
}

/// one line of it, the letters on their way by themselves and the rest as text is drawn (`start`:
/// the line's first letter; `x`, `mid` in the picture's pixels)
#[allow(clippy::too_many_arguments)]
fn line(p: &mut Painter, pm: &mut PixmapMut, v: &Live, start: usize, l: &str, x: f32, mid: f32, px: f32, ink: Color, k: u8) {
    let n = count(l);
    if !v.fresh.iter().any(|f| f.0 >= start && f.0 < start + n) { p.text_k(pm, l, x, mid, px, ink, k); return; }
    let (now, comes) = (Instant::now(), crate::draw::ms(COMES).max(1e-3));
    let mut run = String::new();
    let mut from = 0;
    let mut busy = 0f32;
    for (i, c) in l.chars().enumerate() {
        match v.fresh.iter().find(|f| f.0 == start + i) {
            None => { if run.is_empty() { from = i; } run.push(c); }
            Some(f) => {
                if !run.is_empty() { let rx = p.width_k(head(l, from), px, k); p.text_k(pm, &run, x + rx, mid, px, ink, k); run.clear(); }
                let left = f.1.saturating_duration_since(now).as_secs_f32();
                let t = now.saturating_duration_since(f.1).as_secs_f32() / comes;
                if left <= 0.0 {
                    let e = crate::draw::curve(crate::draw::OUT_BACK, t);
                    let gx = p.width_k(head(l, i), px, k);
                    p.glyph_moved(pm, c, x + gx, mid, px, ink, k, 0.5 + 0.5 * e, px * 0.6 * (1.0 - e), (t * 2.6).min(1.0));
                }
                busy = busy.max(left + comes * (1.0 - t.min(1.0)));
            }
        }
    }
    if !run.is_empty() { let rx = p.width_k(head(l, from), px, k); p.text_k(pm, &run, x + rx, mid, px, ink, k); }
    if busy > 0.0 { crate::typed::busy_for(busy + 0.04); }
}

/// the letters taken out, lifting off and fading; `x`, `y`: the corner of the text (logical)
#[allow(clippy::too_many_arguments)]
fn leaving(p: &mut Painter, pm: &mut PixmapMut, v: &Live, x: f32, y: f32, px: f32, ink: Color, k: u8, s: f32) {
    let goes = crate::draw::ms(GOES).max(1e-3);
    for &(c, gx, gy, at) in &v.gone {
        let t = (at.elapsed().as_secs_f32() / goes).min(1.0);
        p.glyph_moved(pm, c, (x + gx) * s, (y + gy) * s, px * s, ink, k, 1.0 - 0.4 * t * t, -px * s * 0.45 * t * t, (1.0 - t) * (1.0 - t));
        crate::typed::busy_for(goes * (1.0 - t) + 0.04);
    }
}

/// where the caret is on its way to `to` (from the text's corner, logical)
fn glide(v: &mut Live, to: (f32, f32)) -> (f32, f32) {
    let secs = crate::draw::ms(110.0);
    let c = v.caret.get_or_insert_with(|| (crate::draw::Tween::at(to.0), crate::draw::Tween::at(to.1)));
    c.0.go(to.0, secs, crate::draw::OUT_CUBIC);
    c.1.go(to.1, secs, crate::draw::OUT_CUBIC);
    if c.0.moving() || c.1.moving() { crate::typed::busy_for(0.05); }
    (c.0.now(), c.1.now())
}
fn keep(who: &'static str, v: Live) { LIVE.with(|l| { let mut l = l.borrow_mut(); l.retain(|x| x.0 != who); l.push((who, v)); }); }

/// the note's words in the box `at` (its text's: left, top, width, height), what's selected, and the
/// caret while `writing`. `from`: the corner of the box that's pressed. `px` and `lh`: the letters' size and a line's height
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, pm: &mut PixmapMut, who: &'static str, text: &str, pen: &Pen, at: (f32, f32, f32, f32), from: (f32, f32), px: f32, lh: f32, s: f32, ink: Color, mark: Color, caret: Color, writing: bool) {
    let (x, y, w, h) = at;
    let lines = crate::quicktools::note_lines(text, &mut |t| p.width_k(t, px * s, 0) / s <= w);
    let fit = ((h / lh).floor() as usize).max(1);
    let n = count(text);
    let (cur, anchor) = (pen.cur.min(n), pen.anchor.min(n));
    let on = line_of(&lines, cur);
    let mut top = laid(who, |l| l.top).unwrap_or(0);
    if writing && !pen.free { top = top.min(on).max((on + 1).saturating_sub(fit)); }
    top = top.min(lines.len().saturating_sub(fit));
    let (a, b) = (cur.min(anchor), cur.max(anchor));
    let mut v = live(p, who, text, px, 0, s);
    let mut caret_at = None;
    for (k, (start, words)) in lines.iter().enumerate().skip(top).take(fit) {
        let ly = y + (k - top) as f32 * lh;
        let len = count(words);
        if marked(&lines, k, a, b) {
            let x0 = p.width_k(head(words, a.saturating_sub(*start)), px * s, 0) / s;
            let x1 = p.width_k(head(words, (b - start).min(len)), px * s, 0) / s;
            // (a line's end selected with it: a little more, so an empty line shows too)
            let more = if b > start + len { 5.0 } else { 0.0 };
            if x1 + more > x0 { Painter::pill_plain(pm, (x + x0) * s, ly * s, (x1 - x0 + more).min(w - x0 + 5.0) * s, lh * s, 3.0 * s, mark); }
        }
        line(p, pm, &v, *start, words, x * s, (ly + lh / 2.0) * s, px * s, ink, 0);
        if writing && k == on { caret_at = Some((p.width_k(head(words, cur - start), px * s, 0) / s, ly - y)); }
    }
    leaving(p, pm, &v, x, y, px, ink, 0, s);
    match caret_at {
        Some(to) => { let (cx, cy) = glide(&mut v, to); Painter::pill_plain(pm, (x + cx) * s, (y + cy + 2.0) * s, (1.5 * s).max(1.0), (lh - 4.0) * s, 0.0, caret); }
        None => v.caret = None,
    }
    keep(who, v);
    LAID.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|z| z.who != who);
        l.push(Laid { who, at: (x - from.0, y - from.1, w, h), lines, top, fit, lh, px });
    });
}

/// the letters of a line `w` wide that are shown: from the `from`th (where it was, moved only as
/// far as the caret at `cur` needs), and how many
fn part(text: &str, from: usize, cur: usize, w: f32, wide: &mut dyn FnMut(&str) -> f32) -> (usize, usize) {
    let n = count(text);
    let slice = |a: usize, b: usize| &head(text, b)[head(text, a).len()..];
    let mut a = from.min(cur);
    while a < cur && wide(slice(a, cur)) > w { a += 1; }
    // (room left at its end: it goes back, so nothing's hidden that would fit)
    while a > 0 && wide(slice(a - 1, n)) <= w { a -= 1; }
    let mut b = n;
    while b > a && wide(slice(a, b)) > w { b -= 1; }
    (a, b - a)
}

/// a note's title: one line that goes along sideways as you write past its end. As `draw`, for
/// `key`, `press` and `drag` alike; `k`: how thick its letters are. Not `writing`: only where its
/// letters are is kept, for the press that begins it (it's shown cut short, with …)
#[allow(clippy::too_many_arguments)]
pub fn draw_line(p: &mut Painter, pm: &mut PixmapMut, who: &'static str, text: &str, pen: &Pen, at: (f32, f32, f32, f32), from: (f32, f32), px: f32, k: u8, s: f32, ink: Color, mark: Color, caret: Color, writing: bool) {
    let (x, y, w, h) = at;
    let n = count(text);
    let (cur, anchor) = if writing { (pen.cur.min(n), pen.anchor.min(n)) } else { (0, 0) };
    let was = laid(who, |l| l.lines.first().map_or(0, |l| l.0)).unwrap_or(0);
    let (first, len) = part(text, was, cur, w - 2.0, &mut |t| p.width_k(t, px * s, k) / s);
    let shown: String = text.chars().skip(first).take(len).collect();
    let mut v = live(p, who, text, px, k, s);
    let mut to = |i: usize| p.width_k(head(&shown, i.clamp(first, first + len) - first), px * s, k) / s;
    let (x0, x1, cx) = (to(cur.min(anchor)), to(cur.max(anchor)), to(cur));
    if writing {
        if x1 > x0 { Painter::pill_plain(pm, (x + x0) * s, y * s, (x1 - x0) * s, h * s, 3.0 * s, mark); }
        line(p, pm, &v, first, &shown, x * s, (y + h / 2.0) * s, px * s, ink, k);
        leaving(p, pm, &v, x, y, px, ink, k, s);
        let (cx, _) = glide(&mut v, (cx, 0.0));
        Painter::pill_plain(pm, (x + cx) * s, (y + 1.0) * s, (1.5 * s).max(1.0), (h - 2.0) * s, 0.0, caret);
    } else { v.caret = None; }
    keep(who, v);
    LAID.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|z| z.who != who);
        l.push(Laid { who, at: (x - from.0, y - from.1, w, h), lines: vec![(first, shown)], top: 0, fit: 1, lh: h, px });
    });
}

/// a key in a title: its one line's start and end are the title's own, and nothing breaks it
#[allow(clippy::too_many_arguments)]
pub fn key_line(who: &str, text: &mut String, pen: &mut Pen, sym: K, utf8: Option<&str>, ctrl: bool, shift: bool, w: &mut dyn FnMut(&str, f32) -> f32) -> Out {
    let (sym, ctrl) = match sym { K::Home | K::KP_Home | K::End | K::KP_End => (sym, true), _ => (sym, ctrl) };
    let out = key(who, text, pen, sym, utf8, ctrl, shift, w);
    if out == Out::Changed {
        if text.contains('\n') { *text = text.replace('\n', " "); }
        if count(text) > TITLE { *text = head(text, TITLE).to_string(); pen.cur = pen.cur.min(TITLE); pen.anchor = pen.anchor.min(TITLE); }
    }
    out
}

/// dragged along a title: past its ends the letters hidden there come
pub fn drag_line(who: &str, text: &str, pen: &mut Pen, x: f32, y: f32, w: &mut dyn FnMut(&str, f32) -> f32) -> bool {
    if !pen.held { return false; }
    let past = laid(who, |l| { let (a, t) = &l.lines[0]; if x < l.at.0 && *a > 0 { Some(a - 1) } else if x > l.at.0 + l.at.2 && a + count(t) < count(text) { Some(a + count(t) + 1) } else { None } }).flatten();
    match past { Some(i) => { let was = std::mem::replace(&mut pen.cur, i); was != i } None => drag(who, pen, x, y, w) }
}

/// the letter at (`x`, `y`) of the box that's pressed
fn letter(who: &str, x: f32, y: f32, w: &mut dyn FnMut(&str, f32) -> f32) -> Option<usize> {
    laid(who, |l| {
        let i = (l.top as f32 + ((y - l.at.1) / l.lh).floor()).clamp(0.0, (l.lines.len() - 1) as f32) as usize;
        let px = l.px;
        nearest(&l.lines, i, x - l.at.0, &mut |t| w(t, px))
    })
}

/// pressed at (`x`, `y`) of its box: the caret there. `shift`: selected up to there.
/// Twice: the word; three times: the line
pub fn press(who: &str, text: &str, pen: &mut Pen, x: f32, y: f32, shift: bool, w: &mut dyn FnMut(&str, f32) -> f32) {
    let Some(i) = letter(who, x, y, w) else { return };
    let c: Vec<char> = text.chars().collect();
    let i = i.min(c.len());
    let times = match pen.press { Some((t, at, n)) if t.elapsed() < Duration::from_millis(400) && at.abs_diff(i) <= 1 => n % 3 + 1, _ => 1 };
    pen.press = Some((Instant::now(), i, times));
    pen.goal = None; pen.last = None; pen.free = true;
    match times {
        2 => {
            let k = |x: char| if x.is_whitespace() { 0 } else if x.is_alphanumeric() || x == '_' { 1 } else { 2 };
            let at = i.min(c.len().saturating_sub(1));
            if c.is_empty() || c[at] == '\n' { (pen.anchor, pen.cur) = (i, i); return; }
            let (mut a, mut b) = (at, at);
            while a > 0 && c[a - 1] != '\n' && k(c[a - 1]) == k(c[at]) { a -= 1; }
            while b < c.len() && c[b] != '\n' && k(c[b]) == k(c[at]) { b += 1; }
            (pen.anchor, pen.cur) = (a, b);
        }
        3 => {
            let (mut a, mut b) = (i, i);
            while a > 0 && c[a - 1] != '\n' { a -= 1; }
            while b < c.len() && c[b] != '\n' { b += 1; }
            (pen.anchor, pen.cur) = (a, b);
        }
        _ => { pen.cur = i; if !shift { pen.anchor = i; } pen.held = true; }
    }
}

/// moved with the button held: selected up to there. Past its top or foot the note goes on
pub fn drag(who: &str, pen: &mut Pen, x: f32, y: f32, w: &mut dyn FnMut(&str, f32) -> f32) -> bool {
    if !pen.held { return false; }
    laid(who, |l| {
        if y < l.at.1 { l.top = l.top.saturating_sub(1); }
        else if y > l.at.1 + l.fit as f32 * l.lh { l.top = (l.top + 1).min(l.lines.len().saturating_sub(l.fit)); }
    });
    let y = laid(who, |l| y.clamp(l.at.1, l.at.1 + (l.fit as f32 - 0.5) * l.lh)).unwrap_or(y);
    let Some(i) = letter(who, x, y, w) else { return false };
    let was = std::mem::replace(&mut pen.cur, i);
    was != i
}

/// the wheel over it: `by` lines on
pub fn wheel(who: &str, pen: &mut Pen, by: i32) -> bool {
    let went = laid(who, |l| { let was = l.top; l.top = (l.top as i32 + by).clamp(0, l.lines.len().saturating_sub(l.fit) as i32) as usize; was != l.top }).unwrap_or(false);
    if went { pen.free = true; }
    went
}

/// a key while writing: what it did to the text. Out::None: not one of these
#[allow(clippy::too_many_arguments)]
pub fn key(who: &str, text: &mut String, pen: &mut Pen, sym: K, utf8: Option<&str>, ctrl: bool, shift: bool, w: &mut dyn FnMut(&str, f32) -> f32) -> Out {
    let mut c: Vec<char> = text.chars().collect();
    let n = c.len();
    pen.cur = pen.cur.min(n); pen.anchor = pen.anchor.min(n);
    let (a, b) = (pen.cur.min(pen.anchor), pen.cur.max(pen.anchor));
    let sel = a != b;
    let left = |i: usize| { let mut j = i; while j > 0 && c[j - 1].is_whitespace() { j -= 1; } while j > 0 && !c[j - 1].is_whitespace() { j -= 1; } j };
    let right = |i: usize| { let mut j = i; while j < n && c[j].is_whitespace() { j += 1; } while j < n && !c[j].is_whitespace() { j += 1; } j };
    let sym = if ctrl { crate::typed::latin(sym) } else { sym };
    let goal = pen.goal.take();
    pen.free = false;
    // (taken out `from`..`to`, `put` in its place; `kind`: letters typed one after another, or
    // taken one after another, are one step back)
    let edit = |pen: &mut Pen, c: &mut Vec<char>, from: usize, to: usize, put: &[char], kind: u8| -> Out {
        let put = &put[..put.len().min(MOST.saturating_sub(c.len() - (to - from)))];
        if from == to && put.is_empty() { return Out::Moved; }
        if !pen.last.is_some_and(|(t, k)| k == kind && kind != 0 && t.elapsed() < Duration::from_millis(1200)) {
            pen.undo.push((c.iter().collect(), pen.cur));
            if pen.undo.len() > UNDOS { pen.undo.remove(0); }
        }
        pen.redo.clear();
        pen.last = Some((Instant::now(), kind));
        c.splice(from..to, put.iter().copied());
        pen.cur = from + put.len(); pen.anchor = pen.cur;
        Out::Changed
    };
    let go = |pen: &mut Pen, to: usize| { pen.cur = to; if !shift { pen.anchor = to; } pen.last = None; Out::Moved };
    let out = match sym {
        K::a | K::A if ctrl => { pen.anchor = 0; pen.cur = n; pen.free = true; Out::Moved }
        // (with nothing selected: the line)
        K::c | K::C | K::x | K::X | K::Insert if ctrl => {
            let (f, t) = if sel { (a, b) } else { let (mut f, mut t) = (pen.cur, pen.cur); while f > 0 && c[f - 1] != '\n' { f -= 1; } while t < n && c[t] != '\n' { t += 1; } (f, t) };
            pen.free = true;
            let ok = crate::typed::copy(&c[f..t].iter().collect::<String>());
            // (taken out only once it's on the clipboard)
            if ok && matches!(sym, K::x | K::X) { pen.free = false; edit(pen, &mut c, f, t, &[], 0) } else { Out::Moved }
        }
        K::v | K::V if ctrl => { crate::typed::paste_ask(); Out::Moved }
        K::Insert if shift => { crate::typed::paste_ask(); Out::Moved }
        K::XF86_Paste => {
            let Some(t) = crate::typed::PASTED.lock().ok().and_then(|mut p| p.take()) else { return Out::Moved };
            let t: Vec<char> = t.replace("\r\n", "\n").chars().map(|x| if x == '\r' { '\n' } else if x == '\t' { ' ' } else { x }).filter(|x| *x == '\n' || !x.is_control()).collect();
            edit(pen, &mut c, a, b, &t, 0)
        }
        K::z | K::Z | K::y | K::Y if ctrl => {
            let back = matches!(sym, K::z | K::Z) && !shift && sym != K::Z;
            let Some((t, at)) = (if back { pen.undo.pop() } else { pen.redo.pop() }) else { return Out::Moved };
            let now = (c.iter().collect(), pen.cur);
            if back { pen.redo.push(now) } else { pen.undo.push(now) }
            c = t.chars().collect();
            pen.cur = at.min(c.len()); pen.anchor = pen.cur; pen.last = None;
            Out::Changed
        }
        K::BackSpace | K::Delete if sel => edit(pen, &mut c, a, b, &[], 0),
        K::BackSpace => { let f = if ctrl { left(pen.cur) } else { pen.cur.saturating_sub(1) }; let t = pen.cur; edit(pen, &mut c, f, t, &[], 2) }
        K::Delete => { let t = if ctrl { right(pen.cur) } else { (pen.cur + 1).min(n) }; let f = pen.cur; edit(pen, &mut c, f, t, &[], 3) }
        K::Return | K::KP_Enter => edit(pen, &mut c, a, b, &['\n'], 0),
        K::Left | K::KP_Left => { let to = if sel && !shift { a } else if ctrl { left(pen.cur) } else { pen.cur.saturating_sub(1) }; go(pen, to) }
        K::Right | K::KP_Right => { let to = if sel && !shift { b } else if ctrl { right(pen.cur) } else { (pen.cur + 1).min(n) }; go(pen, to) }
        K::Home | K::KP_Home if ctrl => go(pen, 0),
        K::End | K::KP_End if ctrl => go(pen, n),
        K::Home | K::KP_Home | K::End | K::KP_End | K::Up | K::KP_Up | K::Down | K::KP_Down | K::Page_Up | K::KP_Page_Up | K::Page_Down | K::KP_Page_Down => {
            let got = laid(who, |l| {
                let (i, px) = (line_of(&l.lines, pen.cur), l.px);
                match sym {
                    K::Home | K::KP_Home => (l.lines[i].0, None),
                    K::End | K::KP_End => (l.lines[i].0 + room(&l.lines, i), None),
                    _ => {
                        let by = match sym { K::Up | K::KP_Up => -1, K::Down | K::KP_Down => 1, K::Page_Up | K::KP_Page_Up => -(l.fit as i64), _ => l.fit as i64 };
                        let x = goal.unwrap_or_else(|| w(head(&l.lines[i].1, pen.cur - l.lines[i].0), px));
                        let to = i as i64 + by;
                        // (past the first or the last line: its very start, its very end)
                        if to < 0 && i == 0 { (0, Some(x)) } else if to >= l.lines.len() as i64 && i + 1 == l.lines.len() { (n, Some(x)) }
                        else { (nearest(&l.lines, to.clamp(0, l.lines.len() as i64 - 1) as usize, x, &mut |t| w(t, px)), Some(x)) }
                    }
                }
            });
            let Some((to, g)) = got else { return Out::Moved };
            pen.goal = g;
            go(pen, to)
        }
        _ if ctrl => return Out::None,
        _ => match utf8.filter(|t| !t.is_empty() && t.chars().all(|x| !x.is_control())) {
            Some(t) => { let t: Vec<char> = t.chars().collect(); edit(pen, &mut c, a, b, &t, if sel { 0 } else { 1 }) }
            None => return Out::None,
        },
    };
    if out == Out::Changed { *text = c.into_iter().collect(); }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn typing_moves_only_what_was_typed() {
        let c = |t: &str| t.chars().collect::<Vec<_>>();
        // (in the middle of a word: the end of it stands still)
        assert_eq!(super::differ(&c("helo"), &c("hello")), (3, 1));
        assert_eq!(super::differ(&c("aa"), &c("aaa")), (2, 0));
        assert_eq!(super::differ(&c("abc"), &c("ac")), (1, 1));
        assert_eq!(super::differ(&c("abc"), &c("abc")), (3, 0));
        if !crate::draw::animations_on() { return; }
        let mut p = super::Painter::new();
        let v = super::live(&mut p, "test-live", "helo", 13.0, 0, 1.0);
        assert!(v.fresh.is_empty() && v.gone.is_empty(), "a note that's opened stands still");
        super::keep("test-live", v);
        let v = super::live(&mut p, "test-live", "hello", 13.0, 0, 1.0);
        assert_eq!(v.fresh.iter().map(|f| f.0).collect::<Vec<_>>(), [3]);
        super::keep("test-live", v);
        // (typed before it: it moves on with the letter it is)
        let v = super::live(&mut p, "test-live", "Xhello", 13.0, 0, 1.0);
        assert_eq!(v.fresh.iter().map(|f| f.0).collect::<Vec<_>>(), [4, 0]);
        super::keep("test-live", v);
    }

    use super::*;

    /// a note laid out in lines of ten letters, each letter 10 wide and a line 20 high, at (0, 0)
    fn lay(text: &str, fit: usize) {
        let lines = crate::quicktools::note_lines(text, &mut |t| t.chars().count() <= 10);
        LAID.with(|l| { let mut l = l.borrow_mut(); let top = l.iter().find(|z| z.who == "t").map_or(0, |z| z.top); l.clear(); l.push(Laid { who: "t", at: (0.0, 0.0, 100.0, fit as f32 * 20.0), lines, top, fit, lh: 20.0, px: 10.0 }); });
    }
    fn w(t: &str, _: f32) -> f32 { t.chars().count() as f32 * 10.0 }
    fn k(t: &mut String, p: &mut Pen, sym: K, ctrl: bool, shift: bool) -> Out { lay(t, 4); let l = sym.key_char().map(|c| c.to_string()); key("t", t, p, sym, l.as_deref(), ctrl, shift, &mut w) }

    #[test]
    fn a_title_goes_along_with_the_caret() {
        let mut wide = |t: &str| t.chars().count() as f32 * 10.0;
        // (ten letters fit)
        assert_eq!(part("short", 0, 5, 100.0, &mut wide), (0, 5));
        assert_eq!(part("abcdefghijklmno", 0, 15, 100.0, &mut wide), (5, 10));
        assert_eq!(part("abcdefghijklmno", 5, 8, 100.0, &mut wide), (5, 10));
        assert_eq!(part("abcdefghijklmno", 5, 2, 100.0, &mut wide), (2, 10));
        // (letters taken away at the end: those hidden at the start come back)
        assert_eq!(part("abcdefghijkl", 5, 12, 100.0, &mut wide), (2, 10));
        assert_eq!(part("", 7, 0, 100.0, &mut wide), (0, 0));
    }

    #[test]
    fn a_click_puts_the_caret_where_it_was() {
        let t = "hello you\nsecond line here\n\nend";
        lay(t, 6);
        let mut p = Pen::default();
        let mut at = |x: f32, y: f32| { p.press = None; press("t", t, &mut p, x, y, false, &mut w); p.cur };
        assert_eq!(at(0.0, 5.0), 0);
        assert_eq!((at(24.0, 5.0), at(26.0, 5.0)), (2, 3));
        assert_eq!(at(500.0, 5.0), 9);
        // (a wrapped line's end stays on that line)
        assert_eq!(at(500.0, 25.0), 10 + "second ".len() - 1);
        assert_eq!(at(0.0, 45.0), 17);
        assert_eq!(at(40.0, 65.0), 27);
        assert_eq!(at(500.0, 900.0), t.chars().count());
    }

    #[test]
    fn a_drag_and_shift_select_and_a_double_click_takes_the_word() {
        let t = "one two-three four";
        lay(t, 6);
        let mut p = Pen::default();
        press("t", t, &mut p, 0.0, 5.0, false, &mut w);
        assert!(drag("t", &mut p, 30.0, 5.0, &mut w));
        assert_eq!((p.anchor, p.cur), (0, 3));
        p.held = false; p.press = None;
        press("t", t, &mut p, 30.0, 25.0, true, &mut w);
        assert_eq!((p.anchor, p.cur), (0, 7));
        p.press = None;
        press("t", t, &mut p, 11.0, 25.0, false, &mut w);
        press("t", t, &mut p, 11.0, 25.0, false, &mut w);
        assert_eq!((p.anchor, p.cur), (4, 7));
        press("t", t, &mut p, 11.0, 25.0, false, &mut w);
        assert_eq!((p.anchor, p.cur), (0, 18));
    }

    #[test]
    fn a_selection_from_a_wrapped_lines_start_leaves_the_line_above() {
        // ("one two" on two lines by its width, then a line end of its own)
        let l = [(0, "one ".to_string()), (4, "two".to_string()), (8, "end".to_string())];
        assert!(!marked(&l, 0, 4, 6) && marked(&l, 1, 4, 6) && !marked(&l, 2, 4, 6));
        assert!(marked(&l, 0, 3, 6) && marked(&l, 1, 7, 9), "a real line end selected still shows");
    }
    #[test]
    fn words_lines_and_steps_back() {
        let mut t = String::from("alpha beta gamma\nb");
        let mut p = open("t", &t, true);
        assert_eq!(k(&mut t, &mut p, K::Up, false, false), Out::Moved);
        // (its lines: "alpha ", "beta gamma", "b")
        assert_eq!(p.cur, "alpha ".len() + 1);
        k(&mut t, &mut p, K::End, false, false);
        assert_eq!(k(&mut t, &mut p, K::BackSpace, true, false), Out::Changed);
        assert_eq!(t, "alpha beta \nb");
        k(&mut t, &mut p, K::BackSpace, true, false);
        assert_eq!(t, "alpha \nb");
        for c in [K::x, K::y] { k(&mut t, &mut p, c, false, false); }
        assert_eq!(t, "alpha xy\nb");
        // (typed one after another: one step; the two words taken: another)
        k(&mut t, &mut p, K::z, true, false);
        assert_eq!(t, "alpha \nb");
        k(&mut t, &mut p, K::z, true, false);
        assert_eq!(t, "alpha beta gamma\nb");
        k(&mut t, &mut p, K::y, true, false);
        assert_eq!(t, "alpha \nb");
        // (all of it selected, a letter takes its place)
        k(&mut t, &mut p, K::a, true, false);
        k(&mut t, &mut p, K::q, false, false);
        assert_eq!((t.as_str(), p.cur), ("q", 1));
        // (Greek and emoji count as letters)
        let mut t = String::from("αβγ 😀 δ");
        let mut p = open("t", &t, true);
        k(&mut t, &mut p, K::Left, false, false); k(&mut t, &mut p, K::Left, false, false); k(&mut t, &mut p, K::BackSpace, false, false);
        assert_eq!(t, "αβγ  δ");
    }

    #[test]
    fn several_lines_are_pasted_as_they_are() {
        let mut t = String::from("ab");
        let mut p = Pen { cur: 1, anchor: 1, ..Default::default() };
        *crate::typed::PASTED.lock().unwrap() = Some("x\r\ny\tz".into());
        assert_eq!(k(&mut t, &mut p, K::XF86_Paste, false, false), Out::Changed);
        assert_eq!((t.as_str(), p.cur), ("ax\ny zb", 6));
        // (in a title: what's pasted stays on one line; Home and End go all the way)
        let (mut t, mut p) = (String::from("one"), open("t", "one", true));
        lay(&t, 1);
        *crate::typed::PASTED.lock().unwrap() = Some("\ntwo\nthree".into());
        assert_eq!(key_line("t", &mut t, &mut p, K::XF86_Paste, None, false, false, &mut w), Out::Changed);
        assert_eq!((t.as_str(), p.cur), ("one two three", 13));
        key_line("t", &mut t, &mut p, K::Home, None, false, false, &mut w);
        assert_eq!(p.cur, 0);
        key_line("t", &mut t, &mut p, K::End, None, false, true, &mut w);
        assert_eq!((p.anchor, p.cur), (0, 13));
    }

    /// drawn: the caret is always in sight while you write, and the wheel goes elsewhere
    #[test]
    fn the_caret_is_followed_and_the_wheel_leaves_it() {
        let mut p = Painter::new();
        let text = (0..40).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let mut pen = open("d", &text, true);
        let mut px = Pixmap::new(300, 100).unwrap();
        let mut go = |pen: &Pen| { draw(&mut p, &mut px.as_mut(), "d", &text, pen, (0.0, 0.0, 300.0, 100.0), (0.0, 0.0), 13.0, 20.0, 1.0, Color::WHITE, Color::BLACK, Color::WHITE, true); laid("d", |l| (l.top, l.fit)).unwrap() };
        assert_eq!(go(&pen), (35, 5));
        assert!(wheel("d", &mut pen, -10));
        assert_eq!(go(&pen).0, 25);
        pen.free = false;
        assert_eq!(go(&pen).0, 35);
        pen.cur = 0;
        assert_eq!(go(&pen).0, 0);
    }
}
