//! What moves in Quick access's tools (quicktools.rs), and in the lock screen's designs: words that
//! change into others, digits that roll, buttons that give under a press, a page that turns into
//! another. Each value is on its way to where it should be; whoever draws asks afterwards whether
//! something still moves (`wants`).

use crate::draw::{self, mid, Motion, Painter, OUT_CUBIC, SPRINGY};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tiny_skia::{Color, PixmapMut};

/// words that were there, the ones that took their place, and when
struct Words { old: String, now: String, at: Instant }

#[derive(Default)]
struct Inner {
    mo: Motion,
    words: HashMap<u64, Words>,
    /// something's still on its way; if not, when it wants to be drawn again by itself (s)
    moving: bool,
    due: Option<f32>,
    press: Option<Instant>,
    /// the note that was last kept, and when
    saved: Option<(String, Instant)>,
    /// the note that's open; the one just written in and shut, and when
    open: Option<String>,
    glow: Option<(String, Instant)>,
}
thread_local! { static IN: RefCell<Inner> = RefCell::new(Inner::default()); }
fn with<T>(f: impl FnOnce(&mut Inner) -> T) -> T { IN.with(|i| f(&mut i.borrow_mut())) }

/// before a drawing: nothing known to move yet
pub fn begin() { with(|i| { i.mo.begin(); i.moving = false; i.due = None; }); }
/// after it: something moves (another frame), or when it wants to be drawn again (s)
pub fn wants() -> (bool, Option<f32>) { with(|i| (i.moving || i.mo.moving || crate::typed::moving(), i.due)) }
/// whether something moved when it was last drawn, or is typed now
pub fn moving() -> bool { wants().0 }
/// everything where it is at once: what's drawn next was opened anew
pub fn forget() { with(|i| { let saved = i.saved.take(); *i = Inner { saved, ..Default::default() }; }); }
/// drawn again by itself in `secs` at the latest
pub fn again_in(secs: f32) { with(|i| i.due = Some(i.due.map_or(secs, |d| d.min(secs)))); }
/// it moves: drawn with the next frame too
pub fn keep_on() { with(|i| i.moving = true); }

thread_local! { static SCREEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
/// what's drawn from here on is screen `n`'s (0: nobody's): the same button on two screens is
/// pointed at on one of them only
pub fn on_screen(n: usize) { SCREEN.with(|s| s.set(n)); }
fn id(kind: &str, what: usize) -> u64 { mid(kind, what + 2 * SCREEN.with(|s| s.get())) }
/// something drawn since `begin` moves (what's typed not asked)
pub fn stirring() -> bool { with(|i| i.moving || i.mo.moving) }

/// the value `kind` on its way to `goal`
pub fn to(kind: &str, goal: f32, ms: f32, curve: [f32; 4]) -> f32 { with(|i| i.mo.to(id(kind, 0), goal, ms, curve)) }
/// put there at once
pub fn set(kind: &str, v: f32) { with(|i| i.mo.set(id(kind, 0), v)); }
/// pointed at or not
pub fn lit(kind: &str, on: bool) -> f32 { to(kind, on as u8 as f32, 140.0, OUT_CUBIC) }

/// a button was pressed: the one under the pointer gives and comes back
pub fn pressed() { with(|i| i.press = Some(Instant::now())); }
/// how big what's pointed at is drawn (1: as it is)
pub fn give() -> f32 {
    let secs = draw::ms(230.0);
    with(|i| {
        let Some(t) = i.press.filter(|_| secs > 0.0).map(|t| t.elapsed().as_secs_f32() / secs) else { return 1.0 };
        if t >= 1.0 { i.press = None; return 1.0; }
        i.moving = true;
        1.0 - 0.07 * (std::f32::consts::PI * t.powf(0.7)).sin()
    })
}

/// a note's words were kept
pub fn saved(id: &str) { with(|i| i.saved = Some((id.to_string(), Instant::now()))); }
/// note `id` is open (none: the list shows): one that was written in glows there once it's shut
pub fn note_open(id: Option<&str>) {
    with(|i| {
        if let (None, Some(was)) = (id, i.open.as_ref()) { if i.saved.as_ref().is_some_and(|s| s.0 == *was) { i.glow = Some((was.clone(), Instant::now())); i.saved = None; } }
        if i.open.as_deref() != id { i.open = id.map(str::to_string); }
    });
}
/// how much `id` glows (0: not at all)
pub fn glow(id: &str) -> f32 {
    if !draw::animations_on() { return 0.0; }
    let secs = draw::ms(1500.0);
    with(|i| {
        let Some(t) = i.glow.as_ref().filter(|g| g.0 == id).map(|g| g.1.elapsed().as_secs_f32() / secs.max(1e-3)) else { return 0.0 };
        if t >= 1.0 { i.glow = None; return 0.0; }
        i.moving = true;
        (t * 8.0).min(1.0) * (1.0 - t)
    })
}
/// how long ago note `id`'s were (s)
pub fn saved_ago(id: &str) -> Option<f32> { with(|i| i.saved.as_ref().filter(|s| s.0 == id).map(|s| s.1.elapsed().as_secs_f32())) }

/// what `kind` said before `now` (none: it has settled, or it's new), and how far it has changed (0..1)
pub fn turn(kind: &str, now: &str, ms: f32) -> (Option<String>, f32) {
    let secs = draw::ms(ms);
    with(|i| {
        let id = id(kind, 1);
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now);
        let w = i.words.entry(id).or_insert_with(|| Words { old: String::new(), now: now.to_string(), at: long_ago });
        if w.now != now { w.old = std::mem::replace(&mut w.now, now.to_string()); w.at = Instant::now(); }
        let t = if secs > 0.0 { w.at.elapsed().as_secs_f32() / secs } else { 1.0 };
        if t >= 1.0 { return (None, 1.0); }
        i.moving = true;
        (Some(w.old.clone()), draw::curve(OUT_CUBIC, t))
    })
}

/// one line of text at `x` (its left, its middle or its right by `align` 0, 0.5, 1) that turns into
/// the next one when it changes: the old goes up, the new comes from below. `roll`: only the
/// letters that differ do (a clock's digits). Everything in logical units
#[allow(clippy::too_many_arguments)]
pub fn words(p: &mut Painter, pm: &mut PixmapMut, kind: &str, t: &str, x: f32, y: f32, px: f32, col: Color, k: u8, align: f32, roll: bool, s: f32) {
    let t = crate::i18n::drawn(t).to_string();
    crate::i18n::as_it_is(|| {
        let w = p.width_k(&t, px * s, k);
        let x0 = x * s - w * align;
        let (old, e) = turn(kind, &t, if roll { 300.0 } else { 220.0 });
        let Some(old) = old else { p.text_k(pm, &t, x0, y * s, px * s, col, k); return };
        let lift = px * s * if roll { 0.75 } else { 0.55 };
        let ox0 = x * s - p.width_k(&old, px * s, k) * align;
        let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), t.chars().collect());
        let ends = |p: &mut Painter, t: &str| -> Vec<f32> { let mut at = 0.0; let mut v = vec![0.0]; for c in t.chars() { at += p.advance(c, px * s, k); v.push(at); } v };
        let (ea, eb) = (ends(p, &old), ends(p, &t));
        // (digits: set against each other from the right, as a time grows on its left)
        let same = |i: usize| -> Option<usize> { if !roll { return None; } let j = (i + a.len()).checked_sub(b.len())?; (a[j] == b[i]).then_some(j) };
        for (i, &c) in b.iter().enumerate() {
            match same(i) {
                Some(j) => { let (from, to) = (ox0 + ea[j], x0 + eb[i]); p.glyph_moved(pm, c, from + (to - from) * e, y * s, px * s, col, k, 1.0, 0.0, 1.0); }
                None => p.glyph_moved(pm, c, x0 + eb[i], y * s, px * s, col, k, 1.0, lift * (1.0 - e), e),
            }
        }
        let gone = |j: usize| -> bool { (j + b.len()).checked_sub(a.len()).is_none_or(|i| !roll || same(i).is_none()) };
        for (j, &c) in a.iter().enumerate() { if gone(j) { p.glyph_moved(pm, c, ox0 + ea[j], y * s, px * s, col, k, 1.0, -lift * e, (1.0 - e) * (1.0 - e)); } }
    });
}

/// `kind` says `t` now without anything moving (what's drawn elsewhere, or too often to turn)
pub fn say(kind: &str, t: &str) {
    with(|i| {
        let w = i.words.entry(id(kind, 1)).or_insert_with(|| Words { old: String::new(), now: String::new(), at: Instant::now() });
        if w.now != t { w.now = t.to_string(); }
        w.at = Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or(w.at);
    });
}

/// an icon that turns into the next one: the old shrinks away as the new one grows
#[allow(clippy::too_many_arguments)]
pub fn icon(p: &mut Painter, pm: &mut PixmapMut, kind: &str, name: &str, cx: f32, cy: f32, px: f32, col: Color, filled: bool, s: f32) {
    let (old, e) = turn(kind, name, 260.0);
    if let Some(o) = old.filter(|_| e < 0.99) { crate::prefs::glyph_turn(p, pm, &o, cx, cy, px, crate::typed::faded(col, 1.0 - e), s, filled, 40.0 * e, 1.0 - 0.5 * e); }
    if e > 0.01 { crate::prefs::glyph_turn(p, pm, name, cx, cy, px, crate::typed::faded(col, e), s, filled, -40.0 * (1.0 - e), 0.5 + 0.5 * e); }
}

/// how a page takes another's place: it slides in from a side (1: the right), out of the middle
/// (new), or the old one shrinks away (deleted)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way { Side(f32), In, Out }
/// a tool's page as drawn last, and the one it's turning from
struct Page { key: String, last: tiny_skia::Pixmap, from: Option<(tiny_skia::Pixmap, Way, Instant)> }
thread_local! { static PAGES: RefCell<HashMap<String, Page>> = RefCell::new(HashMap::new()); }
/// the pictures let go of (the bar is shut)
pub fn drop_pages() { PAGES.with(|p| p.borrow_mut().clear()); }

/// a tool's page `now` (`key`: which of its pages it is) laid on `pm` at `at` (pixels); another page
/// than last time: it turns into it, in the part `area` of it (x, y, w, h). `way`: how, by the key before
pub fn page(pm: &mut PixmapMut, tool: &str, key: &str, now: tiny_skia::Pixmap, at: (i32, i32), area: (i32, i32, i32, i32), way: impl Fn(&str) -> Way, s: f32) {
    let secs = draw::ms(300.0);
    let whole = (now.width() as i32, now.height() as i32);
    PAGES.with(|ps| {
        let mut ps = ps.borrow_mut();
        let old = ps.remove(tool).filter(|o| o.last.width() == now.width() && o.last.height() == now.height());
        let mut from = None;
        if let Some(o) = old {
            from = if o.key != key && secs > 0.0 { let w = way(&o.key); Some((o.last, w, Instant::now())) } else { o.from };
        }
        let t = from.as_ref().map_or(1.0, |f| f.2.elapsed().as_secs_f32() / secs.max(1e-3));
        if t >= 1.0 { from = None; }
        match &from {
            None => crate::quickdraw::over(pm, at, None, &now, (0, 0), whole),
            Some((was, way, _)) => {
                keep_on();
                let (ax, ay, aw, ah) = (area.0.max(0), area.1.max(0), area.2.min(whole.0 - area.0.max(0)), area.3.min(whole.1 - area.1.max(0)));
                // (what isn't part of it stands still)
                for r in [(0, 0, whole.0, ay), (0, ay + ah, whole.0, whole.1 - ay - ah), (0, ay, ax, ah), (ax + aw, ay, whole.0 - ax - aw, ah)] {
                    if r.2 > 0 && r.3 > 0 { crate::quickdraw::over(pm, (at.0 + r.0, at.1 + r.1), None, &now, (r.0, r.1), (r.2, r.3)); }
                }
                let cut = |p: &tiny_skia::Pixmap| tiny_skia::IntRect::from_xywh(ax, ay, aw.max(1) as u32, ah.max(1) as u32).and_then(|r| p.clone_rect(r));
                let e = draw::curve(OUT_CUBIC, t);
                let go = draw::travel(34.0) * s;
                // (the old one is gone by the middle, so two texts are hardly ever on each other)
                let (oa, na) = ((1.0 - t * 2.2).clamp(0.0, 1.0), ((t - 0.12) * 2.0).clamp(0.0, 1.0));
                let (cx, cy) = (aw as f32 / 2.0, ah as f32 / 2.0);
                let mut lay = |pic: Option<tiny_skia::Pixmap>, dx: f32, k: f32, a: f32| {
                    let Some(pic) = pic.filter(|_| a > 0.004) else { return };
                    let tr = tiny_skia::Transform::from_translate(-cx, -cy).post_scale(k, k).post_translate(cx + dx + (at.0 + ax) as f32, cy + (at.1 + ay) as f32);
                    let q = if (k - 1.0).abs() < 0.001 { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear };
                    pm.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { opacity: a, quality: q, ..Default::default() }, tr, None);
                };
                let (od, ok, nd, nk) = match way { Way::Side(d) => (-go * d * e, 1.0, go * d * (1.0 - e), 1.0), Way::In => (0.0, 1.0, 0.0, 0.93 + 0.07 * e), Way::Out => (0.0, 1.0 - 0.10 * e, 0.0, 1.0) };
                lay(cut(was), od.round(), ok, oa);
                lay(cut(&now), nd.round(), nk, na);
            }
        }
        ps.insert(tool.to_string(), Page { key: key.to_string(), last: now, from });
    });
}

/// a value that jumped (a timer started, five minutes added) glides from where it was to where it
/// is while that moves on by itself: `kind`, what it's of (another: it jumped), and it now
pub fn catch_up(kind: &str, of: &str, now: f32, ms: f32) -> f32 {
    thread_local! { static AT: RefCell<HashMap<u64, (String, f32, f32, Instant)>> = RefCell::new(HashMap::new()); }
    let secs = draw::ms(ms);
    AT.with(|a| {
        let mut a = a.borrow_mut();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now);
        let e = a.entry(mid(kind, 2)).or_insert_with(|| (of.to_string(), now, now, long_ago));
        if e.0 != of { *e = (of.to_string(), e.2, e.2, Instant::now()); }
        let t = if secs > 0.0 { e.3.elapsed().as_secs_f32() / secs } else { 1.0 };
        let v = if t >= 1.0 { now } else { keep_on(); e.1 + (now - e.1) * draw::curve(draw::AWAY, t) };
        e.2 = v;
        v
    })
}

/// something that comes and goes (a row of buttons): how much of it is there
pub fn there(kind: &str, on: bool) -> f32 { to(kind, on as u8 as f32, if on { 340.0 } else { 220.0 }, if on { SPRINGY } else { OUT_CUBIC }) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_settle_as_plain_text() {
        let mut p = Painter::new();
        let col = Color::from_rgba8(230, 230, 230, 255);
        let (mut a, mut b) = (tiny_skia::Pixmap::new(200, 40).unwrap(), tiny_skia::Pixmap::new(200, 40).unwrap());
        p.text_k(&mut a.as_mut(), "19:59", 10.0, 20.0, 20.0, col, 0);
        words(&mut p, &mut b.as_mut(), "test-settle", "19:59", 10.0, 20.0, 20.0, col, 0, 0.0, true, 1.0);
        assert!(a.data() == b.data() && a.data().iter().any(|v| *v != 0));
    }

    #[test]
    fn a_jump_glides_and_what_moves_by_itself_does_not() {
        if !draw::animations_on() { return; }
        assert_eq!(catch_up("test-ring", "a", 0.0, 400.0), 0.0);
        // (of the same timer: as it is)
        assert_eq!(catch_up("test-ring", "a", 0.4, 400.0), 0.4);
        // (another: from where it was)
        let v = catch_up("test-ring", "b", 1.0, 400.0);
        assert!((0.4..0.6).contains(&v), "{v}");
    }

    #[test]
    fn a_page_turns_only_into_another() {
        if !draw::animations_on() { return; }
        let pic = |c: u8| { let mut p = tiny_skia::Pixmap::new(20, 20).unwrap(); p.fill(Color::from_rgba8(c, c, c, 255)); p };
        let mut to = tiny_skia::Pixmap::new(20, 20).unwrap();
        begin();
        page(&mut to.as_mut(), "test-tool", "list", pic(10), (0, 0), (0, 0, 20, 20), |_| Way::Side(1.0), 1.0);
        page(&mut to.as_mut(), "test-tool", "list", pic(20), (0, 0), (0, 0, 20, 20), |_| Way::Side(1.0), 1.0);
        assert!(!with(|i| i.moving));
        assert_eq!(to.data()[0], 20);
        page(&mut to.as_mut(), "test-tool", "note", pic(200), (0, 0), (0, 0, 20, 20), |was| { assert_eq!(was, "list"); Way::Side(1.0) }, 1.0);
        assert!(with(|i| i.moving));
    }
}
