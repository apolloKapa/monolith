//! The widgets' Manga looks: white paper with a wobbly inked edge and screentone, a hard shadow,
//! black words and buttons, whatever the theme's colours are (a night page in Manga's dark mode).

use crate::draw::{c, Painter};
use crate::faces::{alpha, fill, opt_num, opt_str, stroke, Buttons, Now};
use crate::wfaces::{elide, fit_px, icon, lh};
use std::cell::RefCell;
use tiny_skia::{Color, FillRule, Mask, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

/// a night page: the Manga style itself in dark mode, where every menu is white ink on black (the
/// widgets stayed white paper between them). With any other style they're paper as always
fn night() -> bool {
    let f = crate::fx::colors();
    crate::draw::look().manga && f.text[1] > f.panel[1]
}
/// a grey of the page (0…255), turned round on a night page
fn grey(v: u8) -> Color { let v = if night() { 255 - (v as f32 * 0.94) as u8 } else { v }; c(v, v, v, 255) }
fn ink() -> Color { grey(12) }
fn soft() -> Color { grey(70) }
fn paper() -> Color { grey(253) }

/// the pen's wobble: the same every time for the same drawing, so nothing jitters as it's redrawn
struct Pen(u32);
impl Pen {
    fn n(&mut self, lo: f32, hi: f32) -> f32 {
        self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5;
        lo + (hi - lo) * (self.0 % 10_000) as f32 / 10_000.0
    }
    /// a closed shape with hand-drawn sides
    fn rough(&mut self, pts: &[(f32, f32)], wob: f32, step: f32) -> Option<Path> {
        let mut pb = PathBuilder::new();
        for (i, a) in pts.iter().enumerate() {
            let b = pts[(i + 1) % pts.len()];
            let n = (((b.0 - a.0).hypot(b.1 - a.1) / step.max(1.0)) as usize).max(2);
            for j in 0..n {
                let t = j as f32 / n as f32;
                let (x, y) = (a.0 + (b.0 - a.0) * t + self.n(-wob, wob), a.1 + (b.1 - a.1) * t + self.n(-wob, wob));
                if i == 0 && j == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
            }
        }
        pb.close();
        pb.finish()
    }
    /// a box with round corners, its sides as wobbly as a square one's, its corners a little steadier
    fn round(&mut self, l: f32, t: f32, r: f32, b: f32, rad: f32, s: f32) -> Option<Path> { self.round_tail(l, t, r, b, rad, s, 0.0) }
    /// the same with a speech bubble's tail, `tail` long, under its left end
    #[allow(clippy::too_many_arguments)]
    fn round_tail(&mut self, l: f32, t: f32, r: f32, b: f32, rad: f32, s: f32, tail: f32) -> Option<Path> {
        let mut pts = Vec::new();
        let turns = ((rad * std::f32::consts::FRAC_PI_2 / (5.0 * s)) as usize).max(4);
        for (i, (cx, cy)) in [(r - rad, t + rad), (r - rad, b - rad), (l + rad, b - rad), (l + rad, t + rad)].into_iter().enumerate() {
            for j in 0..=turns {
                let a = (i as f32 - 1.0 + j as f32 / turns as f32) * std::f32::consts::FRAC_PI_2;
                let d = rad + self.n(-0.35 * s, 0.35 * s);
                pts.push((cx + d * a.cos(), cy + d * a.sin()));
            }
            // (the side on to the next corner)
            let (dx, dy, len) = [(0.0, 1.0, b - t), (-1.0, 0.0, r - l), (0.0, -1.0, b - t), (1.0, 0.0, r - l)][i];
            let from = *pts.last()?;
            let len = len - 2.0 * rad;
            if i == 1 && tail > 0.0 {
                let x = (l + rad).max(l + (r - l) * 0.16).min(r - rad - tail);
                pts.extend([(x + tail * 1.1, b), (x - tail * 0.2, b + tail), (x, b)]);
                continue;
            }
            let n = (len / (18.0 * s)) as usize;
            for j in 1..n { let k = len * j as f32 / n as f32; pts.push((from.0 + dx * k + self.n(-1.0, 1.0) * s, from.1 + dy * k + self.n(-1.0, 1.0) * s)); }
        }
        let mut pb = PathBuilder::new();
        for (i, q) in pts.iter().enumerate() { if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        pb.close();
        pb.finish()
    }
    /// a stroke of the pen: thin, thick, thin
    fn brush(&mut self, pm: &mut PixmapMut, a: (f32, f32), b: (f32, f32), w: f32, col: Color) {
        let len = (b.0 - a.0).hypot(b.1 - a.1).max(1.0);
        let n = ((len / 9.0) as usize).max(6);
        let (nx, ny) = (-(b.1 - a.1) / len, (b.0 - a.0) / len);
        let (mut up, mut dn) = (Vec::new(), Vec::new());
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let k = w / 2.0 * (std::f32::consts::PI * (t * 0.9 + 0.08).min(1.0)).sin().max(0.0).powf(0.6) * self.n(0.82, 1.1);
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            up.push((x + nx * k, y + ny * k)); dn.push((x - nx * k, y - ny * k));
        }
        let mut pb = PathBuilder::new();
        for (i, q) in up.iter().chain(dn.iter().rev()).enumerate() { if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        pb.close();
        if let Some(p) = pb.finish() { fill(pm, &p, col); }
    }
}

/// screentone: dots shrinking away from a corner (`cx`, `cy`), inside `clip`
#[allow(clippy::too_many_arguments)]
fn tone(pm: &mut PixmapMut, clip: &Path, w: f32, h: f32, cx: f32, cy: f32, reach: f32, s: f32, a: f32) {
    let Some(mut m) = Mask::new(pm.width(), pm.height()) else { return };
    m.fill_path(clip, FillRule::Winding, true, Transform::identity());
    let step = 6.0 * s;
    let mut pb = PathBuilder::new();
    for r in 0..(h / (step * 0.5)) as usize + 2 {
        for q in 0..(w / step) as usize + 2 {
            let (x, y) = (q as f32 * step + (r % 2) as f32 * step / 2.0, r as f32 * step * 0.5);
            let k = 1.0 - (x - cx).hypot(y - cy) / reach;
            if k > 0.12 { pb.push_circle(x, y, 2.0 * s * k); }
        }
    }
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(alpha(grey(150), a));
    if let Some(p) = pb.finish() { pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), Some(&m)); }
}

/// a picture kept by `still`: its name, the picture (None: asked for once, not kept yet), when it
/// was last asked for, the buttons on it
type Kept = (String, Option<Pixmap>, std::time::Instant, Buttons);
thread_local! { static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) }; }
/// kept no longer than this after the last drawing that used it: only what's drawn again and again
/// (a song playing, the sound's bars, a clock's seconds) is kept at all
const KEEP: std::time::Duration = std::time::Duration::from_millis(2500);
/// no more than this many bytes of them
const MOST: usize = 12 << 20;

/// what stands still on a widget: drawn the first time, kept from the second soon after (the song's
/// line moves 60 times a second; a calendar is drawn once a day, and keeps nothing)
fn still(pm: &mut PixmapMut, key: &str, draw: impl FnOnce(&mut PixmapMut, &mut Pen)) {
    fresh();
    let key = format!("{key}|{}x{}{}", pm.width(), pm.height(), if night() { "n" } else { "" });
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.retain(|x| x.2.elapsed() < KEEP);
        let at = k.iter().position(|x| x.0 == key);
        let mut x = at.map_or((key.clone(), None, std::time::Instant::now(), Buttons::new()), |i| k.remove(i));
        x.2 = std::time::Instant::now();
        if x.1.is_none() {
            let Some(mut pic) = Pixmap::new(pm.width(), pm.height()) else { return };
            draw(&mut pic.as_mut(), &mut Pen(key.bytes().fold(2_166_136_261, |a, b| (a ^ b as u32).wrapping_mul(16_777_619)) | 1));
            crate::draw::blit_over(pm, &pic, 0, 0, None);
            if at.is_some() { x.1 = Some(pic); }
        } else if let Some(pic) = &x.1 { crate::draw::blit_over(pm, &pic, 0, 0, None); }
        k.push(x);
        trim(&mut k);
    });
}
/// the same for another look's widgets (Cyberpunk's): kept with these, under one limit. `blank`:
/// nothing on `pm` yet, the picture's put there as it is, not blended over it
pub(crate) fn kept(pm: &mut PixmapMut, key: &str, blank: bool, draw: impl FnOnce(&mut PixmapMut)) {
    fresh();
    let name = format!("{key}|{}x{}", pm.width(), pm.height());
    let had = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let x = k.iter_mut().find(|x| x.0 == name)?;
        x.2 = std::time::Instant::now();
        let pic = x.1.as_ref()?;
        if blank { pm.data_mut().copy_from_slice(pic.data()); } else { crate::draw::blit_over(pm, &pic, 0, 0, None); }
        Some(())
    });
    if had.is_none() { still(pm, key, |pm, _| draw(pm)); }
}
/// the same for one box of a widget (whole pixels: its corner and size), drawn at (0, 0) of its own
pub(crate) fn kept_box(pm: &mut PixmapMut, key: &str, (x, y, w, h): (i32, i32, u32, u32), draw: impl FnOnce(&mut PixmapMut)) {
    fresh();
    let name = format!("{key}|{w}x{h}");
    let put = |pm: &mut PixmapMut, pic: &Pixmap| crate::draw::blit_over(pm, &pic, x, y, None);
    let mut known = false;
    let had = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.retain(|x| x.2.elapsed() < KEEP);
        let x = k.iter_mut().find(|x| x.0 == name)?;
        x.2 = std::time::Instant::now();
        known = true;
        put(pm, x.1.as_ref()?);
        Some(())
    });
    if had.is_some() { return; }
    let Some(mut pic) = Pixmap::new(w.max(1), h.max(1)) else { return };
    draw(&mut pic.as_mut());
    put(pm, &pic);
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        // (from the second time on, as the rest)
        if known { if let Some(x) = k.iter_mut().find(|x| x.0 == name) { x.1 = Some(pic); } } else { k.push((name, None, std::time::Instant::now(), Buttons::new())); }
        trim(&mut k);
    });
}
/// room made: past MOST what's not been drawn with for a moment goes, oldest first; past four times
/// that whatever it is. What's in use stayed out of it only by luck: two big widgets with a song
/// playing were over it together, and each was drawn whole again for every picture of the other
fn trim(k: &mut Vec<Kept>) {
    while k.len() > 1 && bytes(k) > MOST {
        let Some(i) = (0..k.len()).min_by_key(|i| k[*i].2).filter(|i| k[*i].2.elapsed().as_millis() > 1300 || bytes(k) > 4 * MOST) else { return };
        k.remove(i);
    }
}
static STALE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the words are in another font or language: all of them let go before the next is asked for (not
/// at once: it's a widget being drawn that finds out)
pub fn forget() { STALE.store(true, std::sync::atomic::Ordering::Relaxed); }
fn fresh() { if STALE.swap(false, std::sync::atomic::Ordering::Relaxed) { KEPT.with(|k| k.borrow_mut().clear()); } }
fn bytes(k: &[Kept]) -> usize { k.iter().filter_map(|x| x.1.as_ref()).map(|p| p.data().len()).sum() }
/// nothing of it drawn for a while: the kept pictures let go (the shell's quiet moments)
pub fn idle() {
    let gone = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let was = bytes(&k);
        k.retain(|x| x.2.elapsed() < KEEP);
        if k.is_empty() { k.shrink_to_fit(); }
        was - bytes(&k)
    });
    if gone > 1 << 20 {
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

/// a panel's corner (logical), `w` × `h` of it: the widget's own Rounding, else the shell's
/// Roundness as on the other cards (a speech bubble rounder); square in the square styles
pub fn corner(o: &serde_json::Value, w: f32, h: f32, speech: bool) -> f32 {
    let auto = crate::draw::theme_corner(80.0, 12.0);
    crate::faces::plate_r(o, if speech && auto > 0.0 { auto.max(40.0) } else { auto }, w, h)
}

/// the paper as the widget's settings have it: how solid it is and its edge (Background opacity:
/// the edge goes only when the paper's nearly gone, as the other cards'), its corners' radius (px)
fn sheet(o: &serde_json::Value, w: f32, h: f32, s: f32, speech: bool) -> (f32, f32, f32) {
    let a = if opt_str(o, "background", "") == "clear" { 0.0 } else { (opt_num(o, "bgOpacity", 1.0) as f32).clamp(0.0, 1.0) };
    (a, (a * 4.0).min(1.0), (corner(o, w / s, h / s, speech) * s).min(w.min(h) / 2.0 - 3.0 * s).max(0.0))
}
/// how solid the paper is
fn paper_alpha(o: &serde_json::Value) -> f32 { sheet(o, 100.0, 100.0, 1.0, false).0 }
/// the corner of a box on the panel (a button, a cover, a gauge): it follows the panel's
fn within(pm: &PixmapMut, s: f32, n: &Now) -> f32 { corner(n.o, pm.width() as f32 / s, pm.height() as f32 / s, false) * s * 0.5 }

/// how far the panel's own shadow falls, down and to the right (logical px)
const FALL: f32 = 4.0;

/// how a look's sheet is drawn
struct Sheet {
    /// room left over it (the notes' tape) and under it (a speech bubble's tail) (px)
    top: f32, foot: f32,
    /// the screentone's corner (0…1 across and down) and how far it reaches (a share of the width)
    at: (f32, f32), reach: f32,
    /// a speech bubble: rounder than a card
    speech: bool,
    /// focus lines running in from its edges
    lines: bool,
}
const SHEET: Sheet = Sheet { top: 0.0, foot: 0.0, at: (1.0, 1.0), reach: 0.3, speech: false, lines: false };

/// a panel: its hard shadow, the paper over it (nothing of the shadow shows through see-through
/// paper), its screentone or focus lines, the inked edge
fn panel(pm: &mut PixmapMut, pen: &mut Pen, look: (f32, f32, f32), s: f32, k: &Sheet) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (a, edge, rad) = look;
    if edge <= 0.001 { return; }
    let (l, t, r, b) = (3.0 * s, k.top + 3.0 * s, w - (3.0 + FALL) * s, h - k.foot - (3.0 + FALL) * s);
    let path = if k.foot > 0.0 { pen.round_tail(l, t, r, b, rad.max(3.0 * s), s, k.foot) }
        else if rad < 2.0 * s { pen.rough(&[(l, t + 1.5 * s), (r, t), (r - s, b), (l + s, b - s)], 1.1 * s, 18.0 * s) }
        else { pen.round(l, t, r, b, rad, s) };
    let Some(p) = path else { return };
    // (the same shape, pushed over in steps: solid from the edge out)
    for i in 1..=4 {
        let d = FALL * s * i as f32 / 4.0;
        if let Some(q) = p.clone().transform(Transform::from_translate(d, d)) { fill(pm, &q, ink()); stroke(pm, &q, ink(), 2.0 * s); }
    }
    let mut paint = tiny_skia::Paint { anti_alias: true, blend_mode: tiny_skia::BlendMode::Source, ..Default::default() };
    paint.set_color(alpha(paper(), a));
    pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    if k.reach > 0.0 { tone(pm, &p, w, h, l + (r - l) * k.at.0, t + (b - t) * k.at.1, w * k.reach, s, a); }
    if k.lines { focus(pm, pen, &p, (l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0, a); }
    stroke(pm, &p, alpha(ink(), edge), 3.0 * s);
    if edge < 0.999 { pm.apply_mask(&faded(pm.width(), pm.height(), edge)); }
}
/// focus lines: thin wedges from the edges toward the middle (`rx`, `ry`: half the sheet), inside `clip`
#[allow(clippy::too_many_arguments)]
fn focus(pm: &mut PixmapMut, pen: &mut Pen, clip: &Path, cx: f32, cy: f32, rx: f32, ry: f32, a: f32) {
    let Some(mut m) = Mask::new(pm.width(), pm.height()) else { return };
    m.fill_path(clip, FillRule::Winding, true, Transform::identity());
    let mut pb = PathBuilder::new();
    let count = 72;
    for i in 0..count {
        let t = (i as f32 + pen.n(-0.35, 0.35)) / count as f32 * std::f32::consts::TAU;
        let (far, near, half) = (1.5, pen.n(0.86, 1.12), pen.n(0.004, 0.017));
        let at = |t: f32, d: f32| (cx + rx * d * t.cos(), cy + ry * d * t.sin());
        let (p, q, tip) = (at(t - half, far), at(t + half, far), at(t, near));
        pb.move_to(p.0, p.1); pb.line_to(q.0, q.1); pb.line_to(tip.0, tip.1); pb.close();
    }
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(alpha(ink(), a));
    if let Some(q) = pb.finish() { pm.fill_path(&q, &paint, FillRule::Winding, Transform::identity(), Some(&m)); }
}
/// a mask of one strength all over
fn faded(w: u32, h: u32, a: f32) -> Mask { let mut m = Mask::new(w, h).unwrap(); m.data_mut().fill((a * 255.0) as u8); m }

/// a look on its sheet: the panel at full size, what's on it beside its shadow (told the room it
/// has), and moved in when the corners are so round that they'd cut into it
fn on_sheet(pm: &mut PixmapMut, s: f32, n: &Now, key: &str, k: &Sheet, draw: impl FnOnce(&mut PixmapMut, f32, f32) -> Buttons) -> Buttons {
    let (look, e, w, h) = room(pm, s, n, k);
    still(pm, &format!("{key}|{look:?}"), |pm, pen| panel(pm, pen, look, s, k));
    let Some(mut inner) = Pixmap::new(w, h) else { return Buttons::new() };
    let (iw, ih) = (inner.width() as f32, inner.height() as f32);
    let hits = draw(&mut inner.as_mut(), iw, ih);
    crate::draw::blit_over(pm, &inner, e as i32, e as i32, None);
    hits.into_iter().map(|(x, y, bw, bh, id)| (x + e / s, y + e / s, bw, bh, id)).collect()
}
/// how the panel looks (`sheet`), how far in what's on it starts, and the room it has (px)
fn room(pm: &PixmapMut, s: f32, n: &Now, k: &Sheet) -> ((f32, f32, f32), f32, u32, u32) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let look = sheet(n.o, w - FALL * s, h - FALL * s - k.top - k.foot, s, k.speech);
    let e = ((look.2 * 0.293 - 4.0 * s).max(0.0).min(w.min(h) / 4.0)).round();
    (look, e, (w - FALL * s - 2.0 * e).max(1.0) as u32, (h - FALL * s - k.foot - 2.0 * e).max(1.0) as u32)
}
/// a sheet with something moving on it: what stands still (`key`: all it depends on) is drawn as
/// `on_sheet` would, then kept whole while it's drawn again and again, buttons and all. What moves
/// goes straight on it after: told how far in it starts and its room. `pm`: nothing on it yet
fn moving_sheet(pm: &mut PixmapMut, s: f32, n: &Now, key: &str, k: &Sheet, draw: impl FnOnce(&mut PixmapMut, f32, f32) -> Buttons) -> (Buttons, f32, f32, f32) {
    let (look, e, w, h) = room(pm, s, n, k);
    let name = format!("whole|{key}|{look:?}|{}x{}{}", pm.width(), pm.height(), if night() { "n" } else { "" });
    let at = KEPT.with(|c| {
        let mut c = c.borrow_mut();
        let x = c.iter_mut().find(|x| x.0 == name)?;
        x.2 = std::time::Instant::now();
        if let Some(pic) = &x.1 { pm.data_mut().copy_from_slice(pic.data()); }
        Some((x.1.is_some(), x.3.clone()))
    });
    let hits = match at {
        Some((true, hits)) => hits,
        _ => {
            let hits = on_sheet(pm, s, n, key.split('|').next().unwrap_or(key), k, draw);
            let mut pic = at.and_then(|_| Pixmap::new(pm.width(), pm.height()));
            if let Some(pic) = &mut pic { pic.data_mut().copy_from_slice(pm.data_mut()); }
            KEPT.with(|c| {
                let mut c = c.borrow_mut();
                c.retain(|x| x.0 != name && x.2.elapsed() < KEEP);
                c.push((name, pic, std::time::Instant::now(), hits.clone()));
                while c.len() > 1 && bytes(&c) > MOST { c.remove(0); }
            });
            hits
        }
    };
    (hits, e, w as f32, h as f32)
}
fn boxed(x: f32, y: f32, w: f32, h: f32) -> [(f32, f32); 4] { [(x, y), (x + w, y), (x + w, y + h), (x, y + h)] }
/// a hand-drawn box, its corners of radius `r` (px); `z`: how big the pen draws it
#[allow(clippy::too_many_arguments)]
fn frame(pen: &mut Pen, x: f32, y: f32, w: f32, h: f32, r: f32, wob: f32, z: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r < 2.0 * z { pen.rough(&boxed(x, y, w, h), wob, 16.0 * z) } else { pen.round(x, y, x + w, y + h, r, z * 0.6) }
}
fn disc(pm: &mut PixmapMut, x: f32, y: f32, r: f32, col: Color) { if let Some(p) = PathBuilder::from_circle(x, y, r) { fill(pm, &p, col); } }

pub fn music(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) -> Buttons {
    let m = n.media;
    // (the cover by a few of its dots: another song's may come at the same place)
    let art = n.art.map(|a| a.data().iter().step_by(a.data().len() / 97 + 1).fold(a.width(), |k, b| (k ^ *b as u32).wrapping_mul(16_777_619)));
    let key = format!("music|{}|{}|{}|{}|{:?}|{art:?}", m.title, m.artist, m.playing, m.len as u64, n.hover);
    let (hits, e, w, h) = moving_sheet(pm, s, n, &key, &Sheet { at: (1.0, 0.0), ..SHEET }, |pm, w, h| { music_on(p, pm, w, h, s, n) });
    // (what moves: the line, and how far the song's got)
    let z = song_scale(w, h);
    let (has, d, right) = (!m.title.is_empty(), e / z, w / z - 20.0);
    let frac = if has && m.len > 0.0 { (m.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    crate::songline::line(pm, crate::songline::Of::Shell, 18.0 + d, 128.0 + d, right - 18.0, frac, 5.0, z, ink(), grey(206));
    p.text_k(pm, &if has { stamp(m.pos) } else { "0:00".into() }, 18.0 * z + e, 147.0 * z + e, 11.0 * z, soft(), 0);
    hits
}
fn song_scale(w: f32, h: f32) -> f32 { (w / 397.0).min(h / 175.0).max(0.05) }
fn stamp(t: f64) -> String { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) }
fn music_on(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    use crate::faces::{NEXT, PLAY, PREV, SEEK};
    let z = song_scale(w, h);
    let (lw, m) = (w / z, n.media);
    let has = !m.title.is_empty();
    let (x, right) = (126.0, lw - 20.0);
    let (px, py, pr) = ((x + right) / 2.0, 89.0, 21.0);
    let mut out = Vec::new();
    let r = within(pm, s, n).min(47.0 * z);
    still(pm, &format!("music{r}"), |pm, pen| {
        if let Some(b) = frame(pen, 17.0 * z, 17.0 * z, 94.0 * z, 94.0 * z, r, 0.9 * z, z) { fill(pm, &b, ink()); }
        // (a burst round the play button)
        for i in 0..16 {
            let a = (i as f32 + 0.5) / 16.0 * std::f32::consts::TAU;
            let (r0, r1) = (pr + 4.0, pr + 8.0 + pen.n(0.0, 3.0));
            pen.brush(pm, ((px + r0 * a.cos()) * z, (py + r0 * a.sin()) * z), ((px + r1 * a.cos()) * z, (py + r1 * a.sin()) * z), 1.8 * z, ink());
        }
    });
    match n.art.filter(|_| has) {
        Some(a) => crate::wfaces::cover(pm, a, 20.0 * z, 20.0 * z, 88.0 * z, 88.0 * z, (r - 3.0 * z).max(0.0), 1.0),
        None => icon(p, pm, "music_note", 64.0 * z, 64.0 * z, 40.0 * z, paper(), true),
    }
    let t = elide(p, if has { &m.title } else { crate::i18n::tr("Nothing playing") }, 17.0 * z, 3, (right - x) * z);
    p.text_k(pm, &t, x * z, 28.0 * z, 17.0 * z, ink(), 3);
    let t = elide(p, &m.artist, 13.0 * z, 0, (right - x) * z);
    p.text_k(pm, &t, x * z, 48.0 * z, 13.0 * z, soft(), 0);
    for (glyph, id, cx) in [("skip_previous", PREV, px - 58.0), (if has && m.playing { "pause" } else { "play_arrow" }, PLAY, px), ("skip_next", NEXT, px + 58.0)] {
        let (main, hov) = (id == PLAY, n.hover == Some(id));
        if main {
            disc(pm, cx * z, py * z, pr * z, ink());
            if hov { disc(pm, cx * z, py * z, (pr - 2.5) * z, paper()); }
        } else if hov { disc(pm, cx * z, py * z, 17.0 * z, ink()); }
        icon(p, pm, glyph, cx * z, py * z, if main { 26.0 } else { 24.0 } * z, if main != hov { paper() } else { ink() }, true);
        out.push(((cx - pr) * z / s, (py - pr) * z / s, 2.0 * pr * z / s, 2.0 * pr * z / s, id));
    }
    if has && m.len > 0.0 { out.push((18.0 * z / s, 118.0 * z / s, (right - 18.0) * z / s, 20.0 * z / s, SEEK)); }
    let end = if has && m.len > 0.0 { stamp(m.len) } else if has { "--:--".into() } else { "0:00".into() };
    let ew = p.width_k(&end, 11.0 * z, 0);
    p.text_k(pm, &end, right * z - ew, 147.0 * z, 11.0 * z, soft(), 0);
    out
}

pub fn user(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) -> Buttons {
    on_sheet(pm, s, n, "user", &Sheet { at: (0.0, 1.0), reach: 0.45, ..SHEET }, |pm, w, h| { user_on(p, pm, w, h, s, n) })
}
fn user_on(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    use crate::faces::{LOCK, OFF, REBOOT, SETTINGS, SLEEP};
    let k = (w / 290.0).min(h / 150.0);
    let (iw, ih) = (w / k, h / k);
    let row = ih - 52.0;
    let mid = (12.0 + row) / 2.0;
    let (x, right) = (94.0, iw - 16.0);
    let room = right - 16.0 - 12.0;
    // (x, y, w, h, glyph, words, id)
    let mut b = vec![(x, mid - 33.0, right - x, 30.0, "person", n.user, SETTINGS), (x, mid + 3.0, right - x, 30.0, "lock", "Lock", LOCK)];
    let mut bx = 16.0;
    for (g, part, id) in [("bedtime", 1.0, SLEEP), ("restart_alt", 2.0, REBOOT), ("power_settings_new", 3.0, OFF)] { b.push((bx, row, room * part / 6.0, 34.0, g, "", id)); bx += room * part / 6.0 + 6.0; }
    let a = paper_alpha(n.o);
    let r = within(pm, s, n);
    still(pm, &format!("user|{a}|{r}"), |pm, pen| {
        disc(pm, 49.0 * k, mid * k, 34.5 * k, ink());
        for q in &b { if let Some(e) = frame(pen, q.0 * k, q.1 * k, q.2 * k, q.3 * k, r, 0.7 * k, k) { fill(pm, &e, alpha(paper(), a)); stroke(pm, &e, ink(), 2.0 * k); } }
    });
    match n.avatar {
        Some(a) => crate::wfaces::cover(pm, a, 17.5 * k, (mid - 31.5) * k, 63.0 * k, 63.0 * k, 31.5 * k, 1.0),
        None => icon(p, pm, "person", 49.0 * k, mid * k, 40.0 * k, paper(), true),
    }
    let mut out = Vec::new();
    for (bx, by, bw, bh, g, words, id) in b {
        let face = |p: &mut Painter, pm: &mut PixmapMut, col: Color| {
            if words.is_empty() { icon(p, pm, g, (bx + bw / 2.0) * k, (by + bh / 2.0) * k, 18.0 * k, col, true); return; }
            icon(p, pm, g, (bx + 17.0) * k, (by + bh / 2.0) * k, 16.0 * k, col, true);
            let t = elide(p, words, 13.0 * k, 3, (bw - 40.0) * k);
            p.text_k(pm, &t, (bx + 32.0) * k, (by + bh / 2.0) * k, 13.0 * k, col, 3);
        };
        // (held a second it happens: ink runs over it from the left, what's on it white where it's inked)
        let (level, flash) = n.hold.filter(|h| h.0 == id).map_or((0.0, 0.0), |h| (h.1, h.2));
        let holds = matches!(id, SLEEP | REBOOT | OFF);
        let full = n.hover == Some(id) && !holds;
        let shape = (n.hover == Some(id) || level > 0.001 || flash > 0.0).then(|| frame(&mut Pen(77), bx * k, by * k, bw * k, bh * k, r, 0.7 * k, k)).flatten();
        if let Some(e) = shape.as_ref().filter(|_| n.hover == Some(id)) { fill(pm, e, if full { ink() } else { grey(222) }); stroke(pm, e, ink(), 2.0 * k); }
        face(p, pm, if full { paper() } else { ink() });
        if level > 0.001 && let Some(mut layer) = Pixmap::new(pm.width(), pm.height()) {
            let mut lm = layer.as_mut();
            if let Some(e) = &shape { fill(&mut lm, e, ink()); }
            face(p, &mut lm, paper());
            crate::draw::blit_clip(pm, &layer, bx * k, by * k, (bw * level).max(0.5) * k, bh * k);
        }
        if let Some(e) = shape.as_ref().filter(|_| flash > 0.0) { fill(pm, e, alpha(paper(), 0.7 * flash)); }
        out.push((bx * k / s, by * k / s, bw * k / s, bh * k / s, id));
    }
    out
}

pub fn usage(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    on_sheet(pm, s, n, "usage", &SHEET, |pm, w, h| { usage_on(p, pm, w, h, s, n); Buttons::new() });
}
fn usage_on(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let y = &n.sys;
    let (iw, ih) = (w, h);
    let r = (ih * 0.35).min(iw / 6.0 * 0.8);
    let gb = y.mem_used as f64 / 1073741824.0;
    for (i, (name, v, val)) in [("CPU", y.cpu, format!("{}%", (y.cpu * 100.0).round())), ("Memory", y.mem, format!("{gb:.1}G")), ("Temp", (y.temp / 100.0).min(1.0), crate::stats::temp_text(y.temp, "°"))].into_iter().enumerate() {
        let (cx, cy) = (iw * (0.5 + (i as f32 - 1.0) * 0.3), ih / 2.0);
        disc(pm, cx, cy, r + 2.5 * s, alpha(paper(), paper_alpha(n.o)));
        if let Some(o) = PathBuilder::from_circle(cx, cy, r) { stroke(pm, &o, ink(), 1.4 * s); }
        // (how much: the pen gone round it, thicker as it goes)
        let steps = (v.clamp(0.0, 1.0) * 60.0).round().max(1.0) as usize;
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for j in 0..=steps {
            let t = (j as f32 / 60.0 * 360.0 - 90.0).to_radians();
            let k = (1.6 + 1.9 * (j as f32 / 8.0).min(1.0)) * s;
            a.push((cx + (r + k) * t.cos(), cy + (r + k) * t.sin())); b.push((cx + (r - k) * t.cos(), cy + (r - k) * t.sin()));
        }
        let mut pb = PathBuilder::new();
        for (j, q) in a.iter().chain(b.iter().rev()).enumerate() { if j == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        pb.close();
        if let Some(o) = pb.finish() { fill(pm, &o, ink()); }
        let (p1, p2) = (r * 0.47, r * 0.29);
        let tw = p.width_k(&val, p1, 3);
        p.text_k(pm, &val, cx - tw / 2.0, cy - r * 0.12, p1, ink(), 3);
        let tw = p.width_k(name, p2, 0);
        p.text_k(pm, name, cx - tw / 2.0, cy + r * 0.38, p2, soft(), 0);
    }
}

/// a sheet of ruled paper taped up
pub fn notes(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    on_sheet(pm, s, n, "notes", &Sheet { top: 6.0 * s, reach: 0.45, ..SHEET }, |pm, w, h| { notes_on(p, pm, w, h, s, n); Buttons::new() });
    // (the tape: on the sheet's own top edge, whatever its corners)
    still(pm, &format!("tape{}", sheet(n.o, w, h, s, false).1), |pm, pen| {
        if sheet(n.o, w, h, s, false).1 <= 0.001 { return; }
        let (cx, cy) = ((w - FALL * s) / 2.0, 10.0 * s);
        if let Some(e) = pen.rough(&[(cx - 34.0 * s, cy - 5.0 * s), (cx + 33.0 * s, cy - 8.0 * s), (cx + 34.0 * s, cy + 6.0 * s), (cx - 33.0 * s, cy + 9.0 * s)], 1.2 * s, 9.0 * s) { fill(pm, &e, grey(222)); stroke(pm, &e, ink(), 1.6 * s); }
    });
}
fn notes_on(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, _n: &Now) {
    let px = 13.0 * s;
    let line = lh(p, px, 0) + 2.0 * s;
    let top = 52.0 * s;
    still(pm, &format!("notes{line}"), |pm, pen| {
        let (l, r, b) = (3.0 * s, w - 3.0 * s, h - 3.0 * s);
        let mut y = top + line;
        while y < b - 12.0 * s { pen.brush(pm, (l + 11.0 * s, y), (r - 11.0 * s, y), 1.1 * s, grey(165)); y += line; }
        pen.brush(pm, (l + 9.0 * s, top - 5.0 * s), (r - 9.0 * s, top - 6.0 * s), 2.8 * s, ink());
    });
    icon(p, pm, "edit", 24.0 * s, 31.0 * s, 18.0 * s, ink(), true);
    p.text_k(pm, "Notes", 38.0 * s, 31.0 * s, 15.0 * s, ink(), 3);
    crate::wfaces::notes_board(p, pm, 15.0 * s, top, w - 30.0 * s, h - top - 14.0 * s, px, s, ink(), soft());
}

/// the day big in ink, straight on what's behind it, a stroke of the brush under it
pub fn date(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, _n: &Now) {
    let d = crate::wfaces::today();
    let (t1, t2) = (crate::wfaces::day(d.wday).to_string(), format!("{} {} {}", d.mday, crate::wfaces::month(d.mon), d.year));
    let e = 3.0 * s;
    let (p1, p2) = (fit_px(p, &t1, 3, w - 2.0 * e, h * 0.56), fit_px(p, &t2, 3, w - 2.0 * e, h * 0.27));
    for (t, px, mid, col) in [(&t1, p1, h * 0.31, ink()), (&t2, p2, h * 0.73, soft())] {
        // (a paper edge round the letters, so they read over lines too)
        for i in 0..12 { let a = i as f32 / 12.0 * std::f32::consts::TAU; p.text_k(pm, t, e + e * a.cos(), mid + e * a.sin(), px, paper(), 3); }
        p.text_k(pm, t, e, mid, px, col, 3);
    }
    still(pm, "date", |pm, pen| {
        // (thinner on a small one: it ran through the words)
        let s = s.min(h / 100.0);
        pen.brush(pm, (0.0, h - 8.0 * s), (w * 0.98, h - 10.0 * s), 6.0 * s, ink());
        pen.brush(pm, (w * 0.1, h - 2.0 * s), (w * 0.8, h - 4.0 * s), 2.4 * s, ink());
    });
}

// ── what the looks below share ──

/// how far in from the sheet's edge things sit
fn margin(w: f32, h: f32, s: f32) -> f32 { (w.min(h) * 0.1).clamp(9.0 * s, 20.0 * s) }

/// one line as big as its box allows (cut with … when it would get too small to read), its middle at
/// `mid`; `at`: 0 left, 0.5 centred, 1 right. Returns where it starts and ends
#[allow(clippy::too_many_arguments)]
fn fitted(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, w: f32, h: f32, s: f32, k: u8, col: Color, at: f32) -> (f32, f32) {
    if w < 2.0 || h < 2.0 || t.is_empty() { return (x, x); }
    let t = crate::i18n::tr(t);
    let least = (9.0 * s).min(h);
    let mut px = fit_px(p, t, k, w, h).max(least);
    // (letters are as wide as whole pixels at a size: a little over there, a little smaller)
    while px > least && p.width_k(t, px, k) > w { px = (px * 0.97).max(least); }
    let t = elide(p, t, px, k, w);
    let tw = p.width_k(&t, px, k);
    let x = x + (w - tw).max(0.0) * at;
    p.text_k(pm, &t, x, mid, px, col, k);
    (x, x + tw)
}

/// a comic burst: a star with uneven points
fn burst(pm: &mut PixmapMut, pen: &mut Pen, x: f32, y: f32, r: f32, col: Color) {
    let mut pb = PathBuilder::new();
    for i in 0..24 {
        let a = i as f32 / 24.0 * std::f32::consts::TAU;
        let d = r * if i % 2 == 0 { pen.n(0.9, 1.0) } else { pen.n(0.7, 0.76) };
        if i == 0 { pb.move_to(x + d * a.cos(), y + d * a.sin()) } else { pb.line_to(x + d * a.cos(), y + d * a.sin()) }
    }
    pb.close();
    if let Some(q) = pb.finish() { fill(pm, &q, col); }
}

/// how full something is: a hand-drawn box inked in from the left
#[allow(clippy::too_many_arguments)]
fn gauge(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, v: f32, s: f32) {
    let Some(edge) = frame(&mut Pen(77), x, y, w, h, r, 0.6 * s, s) else { return };
    fill(pm, &edge, paper());
    let v = v.clamp(0.0, 1.0);
    // (the box itself inked, as far as it's got: in a round one its end is round, however little)
    let e = 3.0 * s;
    if v > 0.0 && let Some(mut l) = Pixmap::new((w + 2.0 * e).ceil().max(1.0) as u32, (h + 2.0 * e).ceil().max(1.0) as u32) {
        let (ox, oy) = ((x - e).floor(), (y - e).floor());
        if let Some(q) = edge.clone().transform(Transform::from_translate(-ox, -oy)) { fill(&mut l.as_mut(), &q, ink()); }
        crate::draw::blit_over(pm, &l, ox as i32, oy as i32, Some((0, 0, (x + (w * v).max(2.0 * s)).round() as i32, i32::MAX)));
    }
    stroke(pm, &edge, ink(), 1.8 * s);
}

/// a heading: its icon, its words, a stroke of the brush under them. Returns where it ends
#[allow(clippy::too_many_arguments)]
fn heading(p: &mut Painter, pm: &mut PixmapMut, glyph: &str, t: &str, m: f32, w: f32, room: f32, px: f32, s: f32) -> f32 {
    let mid = m + px * 0.6;
    icon(p, pm, glyph, m + px * 0.6, mid, px * 1.2, ink(), true);
    fitted(p, pm, t, m + px * 1.5, mid, room - px * 1.5, px * 1.35, s, 3, ink(), 0.0);
    let y = m + px * 1.45;
    still(pm, &format!("heading{y}|{m}"), |pm, pen| pen.brush(pm, (m * 0.7, y), (w - m * 0.7, y - s), 2.6 * s, ink()));
    y + 4.0 * s
}

// ── the clock ──

/// the time in the middle of focus lines, the seconds in a burst beside it, the day under it
pub fn clock(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    let look = Sheet { lines: true, reach: 0.0, ..SHEET };
    let (_, e, w, h) = room(pm, s, n, &look);
    let (w, h) = (w as f32, h as f32);
    let m = margin(w, h, s);
    let secs = crate::faces::opt_on(n.o, "showSeconds", true);
    let r = if secs { (h * 0.17).min(w * 0.09) } else { 0.0 };
    let gap = if secs { r * 0.35 } else { 0.0 };
    // (the line under it: the day, AM or PM; neither, and the time has all the room)
    let mut line = Vec::new();
    if crate::faces::opt_on(n.o, "showDate", true) { let d = crate::wfaces::today(); line.push(format!("{} {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon))); }
    if crate::faces::hour12(n.o) { line.push(if crate::stats::clock_parts().0.0 < 12 { "AM" } else { "PM" }.into()); }
    let line = line.join(" · ");
    let foot = if line.is_empty() { 0.0 } else { h * 0.2 };
    let (wide, tall) = (w - 2.0 * m - 2.0 * r - gap, h - 2.0 * m - foot);
    let t = format!("{:02}:{:02}", n.hms.0, n.hms.1);
    // (its size by the widest digits: it stays put as the minutes go)
    let px = fit_px(p, "88:88", 3, wide, tall * 1.25);
    let tw = p.width_k(&t, px, 3);
    let (x, mid) = ((w - tw - 2.0 * r - gap) / 2.0, m + tall / 2.0);
    let (cx, cy) = (x + tw + gap + r, mid);
    moving_sheet(pm, s, n, &format!("clock|{t}|{line}|{secs}"), &look, |pm, _, _| {
        halo(p, pm, &t, x, mid, px, (px * 0.045).max(2.0 * s));
        if secs {
            burst(pm, &mut Pen(911), cx, cy, r + 2.0 * s, paper());
            burst(pm, &mut Pen(911), cx, cy, r, ink());
        }
        if !line.is_empty() {
            let px = fit_px(p, &line, 3, w - 2.0 * m, foot * 0.95);
            let lw = p.width_k(&line, px, 3);
            halo(p, pm, &line, (w - lw) / 2.0, h - m - foot / 2.0, px, (px * 0.12).max(2.5 * s));
            p.text_k(pm, &line, (w - lw) / 2.0, h - m - foot / 2.0, px, soft(), 3);
        }
        Buttons::new()
    });
    // (the digits: they fade from one to the next, as every clock's)
    crate::digitfade::text_k(p, pm, 0, &t, x + e, mid + e, px, ink(), 3);
    if secs {
        let px = fit_px(p, "88", 3, r * 1.1, r * 1.1);
        let sw = p.width_k("88", px, 3);
        crate::digitfade::text_k(p, pm, 1, &format!("{:02}", n.hms.2), cx + e - sw / 2.0, cy + e, px, paper(), 3);
    }
}
/// a paper edge round letters, so they read over lines
#[allow(clippy::too_many_arguments)]
fn halo(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, e: f32) {
    for i in 0..12 { let a = i as f32 / 12.0 * std::f32::consts::TAU; p.text_k(pm, t, x + e * a.cos(), mid + e * a.sin(), px, paper(), 3); }
}

// ── the weather, the calendar ──

pub fn weather(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    on_sheet(pm, s, n, "weather", &Sheet { at: (1.0, 0.0), reach: 0.55, ..SHEET }, |pm, w, h| {
        let m = margin(w, h, s);
        let (glyph, temp, words, city) = match n.weather {
            Some(t) => (crate::desk::weather_icon(t.code, t.day), format!("{}°", t.temp.round()), crate::desk::describe(t.code), t.city.as_str()),
            None => ("cloud", "--°".to_string(), "No weather yet", ""),
        };
        let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
        let side = (ih * 0.6).min(iw * 0.36);
        let (cx, cy) = (w - m - side / 2.0, m + side / 2.0);
        // (a white edge round the picture: it stands on the screentone)
        for i in 0..12 { let a = i as f32 / 12.0 * std::f32::consts::TAU; icon(p, pm, glyph, cx + 3.0 * s * a.cos(), cy + 3.0 * s * a.sin(), side, paper(), true); }
        icon(p, pm, glyph, cx, cy, side, ink(), true);
        fitted(p, pm, &temp, m, m + ih * 0.29, iw - side - 6.0 * s, ih * 0.66, s, 3, ink(), 0.0);
        let y = m + ih * 0.63;
        still(pm, "weather", |pm, pen| pen.brush(pm, (m, y), (w - m, y - s), 2.4 * s, ink()));
        fitted(p, pm, words, m, m + ih * 0.76, iw, ih * 0.2, s, 3, ink(), 0.0);
        fitted(p, pm, city, m, m + ih * 0.94, iw, ih * 0.16, s, 0, soft(), 0.0);
        Buttons::new()
    });
}

pub fn calendar(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    on_sheet(pm, s, n, "calendar", &Sheet { reach: 0.4, ..SHEET }, |pm, w, h| {
        let d = crate::wfaces::today();
        let m = margin(w, h, s);
        let top = heading(p, pm, "calendar_month", &format!("{} {}", crate::wfaces::month(d.mon), d.year), m, w, w - 2.0 * m, (h * 0.075).clamp(11.0 * s, 26.0 * s), s);
        // (the week starts on Monday: where the 1st falls)
        let first = ((d.wday + 7 - ((d.mday as usize - 1) % 7)) % 7 + 6) % 7;
        let days = crate::wfaces::month_days(d.year, d.mon) as usize;
        let rows = 1 + (first + days).div_ceil(7);
        let (cw, ch) = ((w - 2.0 * m) / 7.0, (h - top - m * 0.7) / rows as f32);
        let (px, r) = ((cw.min(ch) * 0.52).max(6.0 * s), cw.min(ch) * 0.46);
        let say = |p: &mut Painter, pm: &mut PixmapMut, t: &str, i: usize, row: usize, col: Color, k: u8| {
            let tw = p.width_k(t, px, k);
            p.text_k(pm, t, m + (i as f32 + 0.5) * cw - tw / 2.0, top + (row as f32 + 0.5) * ch, px, col, k);
        };
        // (longer names, three letters in some languages: small enough to stand apart)
        let heads = crate::cc::day_heads();
        let wide = heads.iter().map(|l| p.width_k(l, px, 3)).fold(1.0, f32::max);
        let hpx = px * (cw * 0.84 / wide).min(1.0);
        for (i, l) in heads.iter().enumerate() { let tw = p.width_k(l, hpx, 3); p.text_k(pm, l, m + (i as f32 + 0.5) * cw - tw / 2.0, top + 0.5 * ch, hpx, soft(), 3); }
        let off = crate::holidays::of_month(d.year, d.mon as u32 + 1);
        for day in 1..=days {
            let i = first + day - 1;
            let (cx, cy) = (m + ((i % 7) as f32 + 0.5) * cw, top + ((1 + i / 7) as f32 + 0.5) * ch);
            let (now, free) = (day == d.mday as usize, off >> day & 1 == 1);
            if now { burst(pm, &mut Pen(911), cx, cy, r * 1.3, ink()); }
            // (a public holiday: ringed by hand)
            if free && !now && let Some(q) = Pen(day as u32 * 97).round(cx - r, cy - r, cx + r, cy + r, r, s) { stroke(pm, &q, ink(), 1.4 * s); }
            say(p, pm, &day.to_string(), i % 7, 1 + i / 7, if now { paper() } else if i % 7 >= 5 && !free { grey(120) } else { ink() }, if now || free { 3 } else { 0 });
        }
        Buttons::new()
    });
}

// ── the computer ──

/// one reading: its name, the number big, a box inked in as far as it's got ("!" when nearly full)
pub fn metric(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, kind: &str) {
    on_sheet(pm, s, n, "metric", &Sheet { reach: 0.6, ..SHEET }, |pm, w, h| {
        let b = (kind == "battery").then(crate::wfaces::battery);
        let there = b.as_ref().is_none_or(|b| b.present);
        let (glyph, name, v) = match kind {
            "battery" => { let b = b.as_ref().unwrap(); (if b.charging { "bolt" } else { "battery_full" }, if !b.present { "No battery" } else if b.full { "Fully charged" } else if b.charging { "Charging" } else { "Battery" }, b.level) }
            "ram" => ("memory_alt", "Memory", n.sys.mem),
            "temp" => ("device_thermostat", "Temperature", (n.sys.temp / 100.0).min(1.0)),
            "disk" => { let (used, all) = crate::wfaces::disk(); ("hard_drive", "Disk", if all > 0 { used as f32 / all as f32 } else { 0.0 }) }
            _ => ("developer_board", "CPU", n.sys.cpu),
        };
        let number = if !there { "--".into() } else if kind == "temp" { crate::stats::temp_text(n.sys.temp, "°") } else { format!("{}%", (v * 100.0).round()) };
        let m = margin(w, h, s);
        let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
        let px = (ih * 0.15).clamp(8.0 * s, 24.0 * s);
        // (a battery worries when it's low, the rest when they're high)
        let loud = there && if kind == "battery" { v <= 0.15 } else { v >= 0.85 };
        let r = px * 0.95;
        icon(p, pm, glyph, m + px * 0.6, m + px * 0.6, px * 1.25, ink(), true);
        fitted(p, pm, name, m + px * 1.5, m + px * 0.6, iw - px * 1.5 - if loud { r * 2.2 } else { 0.0 }, px * 1.35, s, 3, soft(), 0.0);
        if loud {
            burst(pm, &mut Pen(911), w - m - r, m + r * 0.8, r, ink());
            fitted(p, pm, "!", w - m - r * 1.6, m + r * 0.8, r * 1.2, r * 1.3, s, 3, paper(), 0.5);
        }
        let gh = (ih * 0.14).clamp(6.0 * s, 26.0 * s);
        let (top, end) = (m + px * 1.4, h - m - gh - 3.0 * s);
        fitted(p, pm, &number, m, (top + end) / 2.0, iw, (end - top) * 1.15, s, 3, ink(), 0.5);
        let r = within(pm, s, n);
        gauge(pm, m, h - m - gh, iw, gh, r, if there { v } else { 0.0 }, s);
        Buttons::new()
    });
}

/// the year in little inked boxes: the more was done on a day, the more of its box is filled
pub fn github(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, seen: &crate::github::Seen) {
    on_sheet(pm, s, n, "github", &Sheet { at: (1.0, 0.0), reach: 0.3, ..SHEET }, |pm, w, h| {
        let m = margin(w, h, s);
        let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
        let shown = if seen.loaded { seen.total.to_string() } else if seen.failed && !seen.user.is_empty() { "--".into() } else { "…".into() };
        let head = ih * 0.3;
        let (_, x) = fitted(p, pm, &shown, m, m + head * 0.45, iw * 0.4, head * 1.15, s, 3, ink(), 0.0);
        let x = x + 10.0 * s;
        fitted(p, pm, if seen.user.is_empty() { "Set a GitHub username" } else { &seen.user }, x, m + head * 0.26, w - m - x, head * 0.46, s, 3, ink(), 0.0);
        fitted(p, pm, "contributions in the last year", x, m + head * 0.7, w - m - x, head * 0.4, s, 0, soft(), 0.0);
        let (top, tall) = (m + head + 6.0 * s, ih - head - 6.0 * s);
        let step = tall / 7.0;
        let cell = step * 0.8;
        let cols = crate::github::weeks(&seen.days);
        let fit = (((iw + step - cell) / step).floor() as usize).max(1);
        let cols = &cols[cols.len().saturating_sub(fit)..];
        let (mut full, mut edge) = (PathBuilder::new(), PathBuilder::new());
        let x0 = m + (iw - (cols.len() as f32 * step - (step - cell))).max(0.0) / 2.0;
        for (i, col) in cols.iter().enumerate() {
            for (j, d) in col.iter().enumerate() {
                let Some(d) = d else { continue };
                let (x, y) = (x0 + i as f32 * step, top + j as f32 * step);
                if let Some(r) = tiny_skia::Rect::from_xywh(x, y, cell, cell) { edge.push_rect(r); }
                let k = cell * [0.0, 0.4, 0.6, 0.8, 1.0][d.level.min(4) as usize];
                if let Some(r) = tiny_skia::Rect::from_xywh(x + (cell - k) / 2.0, y + (cell - k) / 2.0, k, k).filter(|_| k > 0.0) { full.push_rect(r); }
            }
        }
        if let Some(q) = edge.finish() { fill(pm, &q, paper()); stroke(pm, &q, grey(150), 0.8 * s); }
        if let Some(q) = full.finish() { fill(pm, &q, ink()); }
        Buttons::new()
    });
}

/// the sound's bars in ink (the visualiser's own settings, but for its colours and fading)
pub fn visualizer(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    let (_, e, w, h) = moving_sheet(pm, s, n, "visualizer", &Sheet { reach: 0.25, ..SHEET }, |_, _, _| Buttons::new());
    let m = margin(w, h, s);
    let mut v = crate::wfaces::vis_of(p, n.o, s, false);
    // (ink is ink: no fainter bars)
    (v.col, v.col2, v.fade, v.dynamic) = (ink(), ink(), false, false);
    crate::wfaces::cava_bars(pm, e + m, e + m, w - 2.0 * m, h - 2.0 * m, n.levels, n.editing, &v, 1.0, None);
}

// ── words ──

/// a speech bubble's sheet: round, a tail under it
fn bubble(h: f32, s: f32) -> Sheet { Sheet { foot: (h * 0.14).clamp(10.0 * s, 26.0 * s), reach: 0.35, speech: true, ..SHEET } }

/// your words in a speech bubble, over as many lines as makes them biggest
pub fn words(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    let look = bubble(pm.height() as f32, s);
    // (measured as drawn: your own words, not their translation's width)
    crate::i18n::as_it_is(|| on_sheet(pm, s, n, "words", &look, |pm, w, h| {
        let t = match opt_str(n.o, "textContent", "") { "" => crate::i18n::tr("Write something here!"), t => t };
        let m = margin(w, h, s);
        let (iw, ih) = (w - 2.6 * m, h - 1.6 * m);
        let mut px = ih.min(140.0 * s);
        let (lines, line) = loop {
            let l: Vec<String> = t.lines().flat_map(|l| crate::faces::wrap_pub(p, l, px, iw, 3)).collect();
            let line = lh(p, px, 3);
            if px <= 9.0 * s || (l.len() as f32 * line <= ih && l.iter().all(|x| p.width_k(x, px, 3) <= iw)) { break (l, line); }
            px *= 0.92;
        };
        let lines = &lines[..lines.len().min(((ih / line) as usize).max(1))];
        crate::i18n::as_it_is(|| for (i, l) in lines.iter().enumerate() {
            let l = elide(p, l, px, 3, iw);
            let tw = p.width_k(&l, px, 3);
            p.text_k(pm, &l, (w - tw) / 2.0, h / 2.0 + (i as f32 + 0.5 - lines.len() as f32 / 2.0) * line, px, ink(), 3);
        });
        Buttons::new()
    }));
}

pub fn greeting(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    let look = bubble(pm.height() as f32, s);
    on_sheet(pm, s, n, "greeting", &look, |pm, w, h| {
        let m = margin(w, h, s);
        let hr = n.hms.0;
        let part = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
        let (iw, ih) = (w - 3.0 * m, h - 2.0 * m);
        fitted(p, pm, &format!("{}, {}!", crate::i18n::tr(part), n.user), 1.5 * m, m + ih * 0.33, iw, ih * 0.66, s, 3, ink(), 0.5);
        let t = match n.notes { 0 => crate::i18n::tr("Nothing new for you").to_string(), 1 => crate::i18n::tr("1 notification waiting").to_string(), k => crate::i18n::trf("{} notifications waiting", &[&k]) };
        fitted(p, pm, &t, 1.5 * m, m + ih * 0.83, iw, ih * 0.3, s, 0, soft(), 0.5);
        Buttons::new()
    });
}

pub fn notifications(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    on_sheet(pm, s, n, "notifications", &Sheet { reach: 0.4, ..SHEET }, |pm, w, h| {
        let m = margin(w, h, s);
        let px = 15.0 * s;
        let top = heading(p, pm, "notifications", "Notifications", m, w, w - 2.0 * m - 30.0 * s, px, s);
        if n.feed.is_empty() {
            fitted(p, pm, "All quiet…", m, (top + h - m) / 2.0, w - 2.0 * m, 24.0 * s, s, 0, soft(), 0.5);
            return Buttons::new();
        }
        let r = 12.0 * s;
        burst(pm, &mut Pen(911), w - m - r, m + px * 0.55, r, ink());
        fitted(p, pm, &n.feed.len().min(99).to_string(), w - m - r * 1.6, m + px * 0.55, r * 1.2, r * 1.15, s, 3, paper(), 0.5);
        let (l1, l2) = (lh(p, 10.5 * s, 0), lh(p, 13.0 * s, 3));
        let row = l1 + l2 + 7.0 * s;
        let fit = (((h - m * 0.6 - top) / row).floor() as usize).max(1);
        for (i, note) in n.feed.iter().take(fit).enumerate() {
            let y = top + i as f32 * row + 2.0 * s;
            if i > 0 { Pen(i as u32 * 131).brush(pm, (m, y - 1.5 * s), (w - m, y - 1.5 * s), 1.1 * s, grey(165)); }
            let app = elide(p, &if note.app.is_empty() { "Notification".to_string() } else { crate::i18n::theirs(&note.app) }, 10.5 * s, 0, w - 2.0 * m);
            p.text_k(pm, &app, m, y + l1 / 2.0 + s, 10.5 * s, soft(), 0);
            let t = elide(p, &crate::i18n::theirs(&note.summary), 13.0 * s, 3, w - 2.0 * m);
            p.text_k(pm, &t, m, y + l1 + l2 / 2.0 + s, 13.0 * s, ink(), 3);
        }
        Buttons::new()
    });
}

/// today at the screen: how long, against the goal, and the busiest apps
pub fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, s: f32, d: &crate::faces::Well, n: &Now) {
    on_sheet(pm, s, n, "wellbeing", &Sheet { reach: 0.4, ..SHEET }, |pm, w, h| {
        let m = margin(w, h, s);
        let px = (h * 0.07).clamp(10.0 * s, 22.0 * s);
        let top = heading(p, pm, "self_improvement", "Screen time", m, w, w - 2.0 * m, px, s);
        let (iw, ih) = (w - 2.0 * m, h - m - top);
        let goal = if d.goal > 0 { d.goal } else { 8 * 3600 };
        fitted(p, pm, &crate::faces::fmt_short(d.total), m, top + ih * 0.18, iw, ih * 0.38, s, 3, ink(), 0.0);
        let gh = (ih * 0.09).clamp(6.0 * s, 20.0 * s);
        let r = within(pm, s, n);
        gauge(pm, m, top + ih * 0.39, iw, gh, r, d.total as f32 / goal as f32, s);
        let y0 = top + ih * 0.39 + gh + 6.0 * s;
        let row = ((h - m - y0) / 3.0).min(30.0 * s);
        if row < 11.0 * s { return Buttons::new(); }
        for (i, (name, _, secs)) in d.top.iter().take(3).enumerate() {
            let (mid, tall) = (y0 + (i as f32 + 0.5) * row, (row * 0.85).min(20.0 * s));
            let (x, _) = fitted(p, pm, &crate::faces::fmt_short(*secs), m + iw * 0.65, mid, iw * 0.35, tall, s, 3, ink(), 1.0);
            fitted(p, pm, name, m, mid, x - m - 8.0 * s, tall, s, 0, soft(), 0.0);
        }
        Buttons::new()
    });
}

// ── pictures ──

/// a photo in an inked frame; black and white, like the page it's on, unless that's off
pub fn picture(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    on_sheet(pm, s, n, "picture", &Sheet { reach: 0.0, ..SHEET }, |pm, w, h| {
        let m = (margin(w, h, s) * 0.8).round();
        let (iw, ih) = ((w - 2.0 * m).round(), (h - 2.0 * m).round());
        let own = opt_str(n.o, "imagePath", "");
        let path = if own.is_empty() { crate::settings::get("widgets.imagePath").as_str().unwrap_or("").to_string() } else { own.to_string() };
        match crate::wfaces::pic_for(path.trim_start_matches("file://"), true, 1, iw, ih) {
            Some(mut pic) => {
                let r = (within(pm, s, n) * 2.0 - m).max(within(pm, s, n)).min(iw / 2.0).min(ih / 2.0);
                if crate::faces::opt_on(n.o, "blackWhite", true) {
                    for q in pic.data_mut().chunks_exact_mut(4) { let v = ((q[0] as u32 * 54 + q[1] as u32 * 183 + q[2] as u32 * 19) >> 8) as u8; q[..3].fill(v); }
                }
                crate::wfaces::cover(pm, &pic, m, m, iw, ih, r, 1.0);
            }
            None => icon(p, pm, "image", w / 2.0, h / 2.0, iw.min(ih) * 0.4, soft(), false),
        }
        let r = (within(pm, s, n) * 2.0 - m).max(within(pm, s, n));
        still(pm, &format!("picture{r}"), |pm, pen| if let Some(q) = frame(pen, m, m, iw, ih, r, 0.8 * s, s) { stroke(pm, &q, ink(), 2.6 * s); });
        Buttons::new()
    });
}

/// the fingerprint reader's finger: the print in ink, a line over it while it waits, a tick in a
/// burst for the right one, a shake for a wrong one
pub fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now) {
    on_sheet(pm, s, n, "fingerprint", &Sheet { reach: 0.6, ..SHEET }, |pm, w, h| {
        let (ok, shake, breath, wrong) = crate::wfaces::fp_moves(n);
        let there = n.fp.there || n.fp.st != 0 || n.editing;
        let m = margin(w, h, s);
        let foot = (h * 0.16).min(30.0 * s);
        let side = (w - 2.0 * m).min(h - 2.0 * m - foot);
        let (cx, cy) = (w / 2.0 + shake * m * 0.8, m + (h - 2.0 * m - foot) / 2.0);
        if ok > 0.0 {
            burst(pm, &mut Pen(911), cx, cy, side * 0.5 * ok.min(1.0), ink());
            icon(p, pm, "check", cx, cy, side * 0.5 * ok.min(1.0), paper(), true);
        } else {
            icon(p, pm, "fingerprint", cx, cy, side * 0.92, if there { ink() } else { grey(165) }, false);
            if n.fp.st == 1 { let y = cy + (breath - 0.5) * side * 0.86; Pen(5).brush(pm, (cx - side * 0.5, y), (cx + side * 0.5, y), 4.0 * s, ink()); }
            if wrong { Pen(9).brush(pm, (cx - side * 0.4, cy - side * 0.4), (cx + side * 0.4, cy + side * 0.4), 7.0 * s, ink()); }
        }
        let t = if ok > 0.0 { "Welcome!" } else if wrong { "Not you!" } else if there { "Scan finger" } else { "No reader" };
        fitted(p, pm, t, m, h - m - foot * 0.4, w - 2.0 * m, foot * 0.8, s, 3, if there { ink() } else { soft() }, 0.5);
        Buttons::new()
    });
}

#[cfg(test)]
mod test {
    use crate::faces::Buttons;
    use tiny_skia::Pixmap;
    /// every kind with a Manga look, and the size it's shown at here
    const ALL: [(&str, u32, u32); 21] = [("clock", 330, 160), ("date", 310, 125), ("weather", 290, 150), ("media", 397, 184), ("visualizer", 600, 150), ("calendar", 270, 250), ("usage", 290, 90),
        ("cpu", 180, 130), ("ram", 180, 130), ("temp", 180, 130), ("disk", 180, 130), ("battery", 180, 130), ("github", 560, 180), ("notes", 240, 280), ("text", 320, 130), ("image", 300, 200),
        ("user", 290, 150), ("greeting", 400, 130), ("notifications", 360, 190), ("wellbeing", 300, 230), ("fingerprint", 180, 200)];

    /// one drawn with made-up things to show (but for the disk, the battery and the notes: this computer's)
    fn show(p: &mut crate::draw::Painter, kind: &str, w: u32, h: u32, s: u32, o: &serde_json::Value, hold: Option<(u8, f32, f32)>, st: u8) -> (Pixmap, Buttons) {
        let media = crate::widgets::Media { title: "A Song With a Name".into(), artist: "Some Artist".into(), playing: true, pos: 1285.0, len: 2219.0, ..Default::default() };
        let weather = crate::desk::Weather { temp: 7.0, code: 2, day: true, feels: 5.0, city: "Somewhere".into(), hours: vec![], rain: vec![], days: vec![], ..Default::default() };
        let feed: Vec<crate::notify::Note> = [("Discord", "New message in #general"), ("Steam", "A download has finished"), ("", "A very long notification that can't possibly fit on one line of this widget")].iter().enumerate()
            .map(|(i, x)| crate::notify::Note { id: i as u32, app: x.0.into(), summary: x.1.into(), body: String::new(), actions: vec![], critical: false, quiet: false, icon: String::new(), expires: None, at: std::time::SystemTime::now(), paused: None, desktop: String::new(), born: std::time::Instant::now() }).collect();
        let levels: Vec<f32> = (0..36).map(|i| ((i as f32 * 0.7).sin() * 0.4 + 0.5) * (1.0 - i as f32 / 60.0)).collect();
        let spec = crate::widgets::from_items(&serde_json::json!([{"type": kind, "face": "manga", "x": 0, "y": 0, "w": w, "h": h, "opts": o}]), kind == "fingerprint").remove(0);
        assert_eq!((spec.face.as_str(), spec.w, spec.h), ("manga", w, h), "{kind}: not at the size asked for");
        let ctx = crate::widgets::Ctx { sys: crate::widgets::Sys { cpu: 0.05, mem: 0.91, temp: 48.0, mem_used: 6 << 30, mem_total: 31 << 30, ..Default::default() }, weather: Some(&weather), feed: &feed, editing: false, frost: false, media: &media, art: None,
            hover: hold.map(|_| crate::faces::LOCK), notes: feed.len(), volume: 0.5, avatar: None, lyrics: None, levels: &levels, hold, fp: crate::widgets::Fp { st, t: 0.9, there: true } };
        assert!(crate::widgets::shadow_look(p, &spec).is_none());
        let mut pm = Pixmap::new(w * s, h * s).unwrap();
        let hits = match kind {
            // (these two read files of this computer's: given a year and a day of their own)
            "github" | "wellbeing" => {
                let now = crate::faces::Now { hms: (12, 0, 0), user: "You", notes: 0, media: &media, art: None, hover: None, avatar: None, volume: 0.5, levels: &[], hold: None, fp: Default::default(), o, frost: false, sys: ctx.sys, weather: None, feed: &[], editing: false };
                if kind == "github" {
                    let days = (0..364u64).map(|i| crate::github::Day { date: format!("{}-{:02}-{:02}", 2026, i / 31 + 1, i % 28 + 1), count: i % 7, level: ((i * i / 5 + i) % 5) as u8 }).collect();
                    super::github(p, &mut pm.as_mut(), s as f32, &now, &crate::github::Seen { days, total: 1204, failed: false, user: "someone".into(), loaded: true });
                } else {
                    let top = [("Firefox", 7300), ("A terminal", 4100), ("Some game with a long name", 2000)].iter().map(|a| (a.0.to_string(), String::new(), a.1)).collect();
                    super::wellbeing(p, &mut pm.as_mut(), s as f32, &crate::faces::Well { total: 15300, yesterday: 0, top, week: vec![], goal: 0 }, &now);
                }
                Buttons::new()
            }
            _ => crate::widgets::paint_as(p, pm.data_mut(), w * s, h * s, s as f32, &spec, &ctx, "You"),
        };
        for b in &hits { assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= w as f32 && b.1 + b.3 <= h as f32, "{kind} {b:?}"); }
        (pm, hits)
    }
    /// (MANGA_PNG=dir: the pictures kept there)
    fn keep(pm: &Pixmap, name: &str) { if let Ok(d) = std::env::var("MANGA_PNG") { pm.save_png(format!("{d}/{name}.png")).unwrap(); } }

    /// every Manga look at its usual size, on a screen twice as sharp, as small and as big as it
    /// goes: something drawn, its buttons inside it
    #[test]
    fn every_look_draws_inside_its_box() {
        let mut p = crate::draw::Painter::new();
        let none = serde_json::json!({});
        for (kind, w, h) in ALL {
            for (what, w, h, s) in [("usual", w, h, 1), ("sharp", w, h, 2), ("small", 1, 1, 1), ("big", 9999, 9999, 1)] {
                // (as small or big as the look's own limits let it)
                let (w, h) = if matches!(what, "small" | "big") { let (w, h) = crate::wspec::size(&serde_json::json!({"type": kind, "face": "manga", "w": w, "h": h})); (w as u32, h as u32) } else { (w, h) };
                let (pm, hits) = show(&mut p, kind, w, h, s, &none, None, 0);
                assert!(pm.data().iter().any(|b| *b > 0), "{kind} drew nothing");
                assert_eq!(hits.len(), match kind { "media" => 4, "user" => 5, _ => 0 });
                keep(&pm, &format!("{what}-{kind}"));
            }
        }
        // (a power button held, the reader's states)
        keep(&show(&mut p, "user", 290, 150, 1, &none, Some((crate::faces::OFF, 0.6, 0.0)), 0).0, "state-held");
        for st in 1..=3 { keep(&show(&mut p, "fingerprint", 180, 200, 1, &none, None, st).0, &format!("state-finger{st}")); }
    }

    /// Rounding, Background opacity and Opacity do what they say on every sheet; the shadow's
    /// settings nothing
    #[test]
    fn settings_show() {
        let mut p = crate::draw::Painter::new();
        let at = |pm: &Pixmap, x: u32, y: u32| pm.data()[((y * pm.width() + x) * 4 + 3) as usize];
        for (k, w, h) in ALL {
            if k == "date" { continue; }
            let mut run = |o: serde_json::Value| show(&mut p, k, w, h, 1, &o, None, 0).0;
            // (a speech bubble: round by itself, its tail under it)
            let speech = matches!(k, "text" | "greeting");
            let foot = if speech { (h as f32 * 0.14).clamp(10.0, 26.0).round() as u32 } else { 0 };
            let y0 = if k == "notes" { 12 } else { 6 };
            let sq = run(serde_json::json!({"radius": 0.0}));
            assert!(at(&sq, 7, y0 + 1) > 200, "{k}: square");
            // (solid from the paper out through the edge to the shadow's end: no seam)
            for y in h - foot - 14..h - foot - 4 { assert!(at(&sq, w / 2, y) > 235, "{k}: a seam at {y}"); }
            // (a clock's second may have changed between two pictures: its corner looked at instead)
            let cast = run(serde_json::json!({"radius": 0.0, "shadow": "strong", "shadowDistance": 20, "shadowColor": "#ff0000"}));
            if k == "clock" { assert_eq!(cast.pixel(w - 3, h - 3), sq.pixel(w - 3, h - 3)); } else { assert_eq!(sq.data(), cast.data(), "{k}: the shadow's settings left alone"); }
            let round = run(serde_json::json!({"radius": 40.0}));
            assert!(at(&round, 7, y0) == 0 && at(&round, w / 2, h - foot - 12) > 200, "{k}: its corner cut");
            let thin = run(serde_json::json!({"radius": 0.0, "bgOpacity": 0.5}));
            assert!((100..=195).contains(&at(&thin, w - 12, h - foot - 12)), "{k}: paper half there, no shadow through it: {}", at(&thin, w - 12, h - foot - 12));
            if !matches!(k, "github" | "wellbeing") { assert!(run(serde_json::json!({"opacity": 0.5, "radius": 100.0})).data().chunks_exact(4).all(|q| q[3] <= 128), "{k}: opacity"); }
            if std::env::var("MANGA_PNG").is_ok() { keep(&run(serde_json::json!({"radius": 45.0, "bgOpacity": 0.6})), &format!("set-{k}")); }
        }
    }

    /// the clock without its seconds, its day, or both: the time in the middle of what's left
    #[test]
    fn the_clock_leaves_out_what_is_off() {
        let mut p = crate::draw::Painter::new();
        // (ink in a strip across the middle of where the day stands, clear of the focus lines)
        let words = |pm: &Pixmap| (118..138).flat_map(|y| (110..200).map(move |x| (x, y))).filter(|q| pm.pixel(q.0, q.1).unwrap().red() < 128).count();
        for (name, o, day) in [("all", serde_json::json!({"hour12": false}), true), ("nodate", serde_json::json!({"hour12": false, "showDate": false}), false),
            ("time", serde_json::json!({"hour12": false, "showDate": false, "showSeconds": false}), false), ("pm", serde_json::json!({"hour12": true, "showDate": false}), true)] {
            let pm = show(&mut p, "clock", 310, 150, 1, &o, None, 0).0;
            keep(&pm, &format!("clock-{name}"));
            assert_eq!(words(&pm) > 0, day, "{name}");
        }
    }

    /// a photo is black and white on the page, in its own colours when that's off
    #[test]
    fn a_photo_goes_black_and_white() {
        let mut p = crate::draw::Painter::new();
        let file = std::env::temp_dir().join(format!("monolith-manga-{}.png", std::process::id()));
        let mut pic = Pixmap::new(300, 200).unwrap();
        for (i, q) in pic.data_mut().chunks_exact_mut(4).enumerate() { q.copy_from_slice(&[(i % 300 * 255 / 300) as u8, (i / 300 * 255 / 200) as u8, 120, 255]); }
        pic.save_png(&file).unwrap();
        let mut run = |o: serde_json::Value| show(&mut p, "image", 300, 200, 1, &o, None, 0).0;
        let grey = |pm: &Pixmap| pm.data().chunks_exact(4).all(|q| q[0].abs_diff(q[1]) < 3 && q[1].abs_diff(q[2]) < 3);
        let (bw, own) = (run(serde_json::json!({"imagePath": file.to_str()})), run(serde_json::json!({"imagePath": file.to_str(), "blackWhite": false})));
        std::fs::remove_file(&file).unwrap();
        keep(&bw, "photo-bw"); keep(&own, "photo-own");
        assert!(grey(&bw) && !grey(&own));
        assert_ne!(bw.pixel(60, 60), bw.pixel(200, 140), "a picture on it, not blank paper");
    }

    /// long words are wrapped and cut, none runs out of its bubble; empty ones are fine
    #[test]
    fn any_words_fit_the_bubble() {
        let mut p = crate::draw::Painter::new();
        for (i, t) in ["Hi!", "Two\nlines", "What should I do today? Maybe draw something, or just stay in bed and read manga until the evening…", "Donaudampfschifffahrtsgesellschaftskapitän", "\n\n", " "].iter().enumerate() {
            for (w, h) in [(320, 130), (120, 70), (600, 100)] {
                let (pm, _) = show(&mut p, "text", w, h, 1, &serde_json::json!({"textContent": t}), None, 0);
                // (past the shadow's reach at the sides there's nothing)
                assert!((0..h).all(|y| pm.pixel(0, y).unwrap().alpha() == 0), "{t}");
                if w == 320 { keep(&pm, &format!("words-{i}")); }
            }
        }
    }

    /// Roundness goes for these cards as for the others, a widget's own Rounding before it
    #[test]
    fn corners_follow_the_shell() {
        let auto = crate::draw::theme_corner(80.0, 12.0);
        assert_eq!(super::corner(&serde_json::json!({}), 400.0, 300.0, false), auto);
        assert_eq!(super::corner(&serde_json::json!({"radius": -1}), 400.0, 300.0, false), auto);
        assert_eq!(super::corner(&serde_json::json!({"radius": 0}), 400.0, 300.0, false), 0.0);
        assert_eq!(super::corner(&serde_json::json!({"radius": 100}), 400.0, 100.0, false), 50.0);
        assert!(super::corner(&serde_json::json!({}), 400.0, 300.0, true) >= auto.max(40.0) || auto == 0.0);
    }

    /// what's drawn once keeps no picture; what's drawn again at once does, for a moment
    #[test]
    fn little_is_kept() {
        let mut p = crate::draw::Painter::new();
        let none = serde_json::json!({});
        let held = || super::KEPT.with(|k| super::bytes(&k.borrow()));
        super::KEPT.with(|k| k.borrow_mut().clear());
        for (k, w, h) in ALL { show(&mut p, k, w, h, 2, &none, None, 0); }
        // (but the meters': five of one size, one sheet for all)
        assert_eq!(held(), 180 * 130 * 4 * 4, "each drawn once: nothing else kept");
        let first = show(&mut p, "media", 397, 184, 2, &none, None, 0).0;
        let a = show(&mut p, "media", 397, 184, 2, &none, None, 0).0;
        assert!((1 << 20..5 << 20).contains(&held()), "{}", held());
        let b = show(&mut p, "media", 397, 184, 2, &none, None, 0).0;
        assert!(first.data() == a.data() && a.data() == b.data(), "from the kept picture: the same");
        std::thread::sleep(super::KEEP);
        super::idle();
        assert_eq!(held(), 0, "let go");
    }
}
