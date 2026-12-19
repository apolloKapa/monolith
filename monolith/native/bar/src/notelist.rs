//! The bell's list (status/NotifDrop.qml): a card over the bell with how many are waiting, Do not
//! disturb and Clear, then the notifications themselves (newest first), or "You're all caught up".

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::glyphs::icon;
use crate::notify::Note;

pub const W: u32 = 420;
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const HEAD: f32 = 40.0;
const MAX_LIST: f32 = 520.0;
const EMPTY: f32 = 170.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Dnd, Clear, Card(u32), Close(u32), Action(u32, String),
    /// the side panel's song: back, play or pause, next (faces::PREV, PLAY, NEXT)
    Media(u8),
    /// the side panel's gear (its sheet of parts, sideedit.rs) and its power buttons (lock, sleep,
    /// log out, restart, shut down)
    Gear, Power(u8) }

// ── the list's motion, as the shell's NotifDrop.qml: a card dismissed shrinks a little and fades
// (180 ms) while the others glide up to close the gap, a new one grows in (320 ms), and the card
// they're on eases to its new height. A card being swiped is hidden here (its copy is held on the
// throw layer, thrown.rs); one thrown away leaves no ghost behind. ──
use std::cell::RefCell;
use std::collections::HashSet;
use std::time::Instant;

struct Row { id: u32, y: f32, born: Option<Instant>, gone: Option<Instant>, held: bool, note: Note, h: f32 }
#[derive(Default)]
struct Motion {
    rows: Vec<Row>,
    last: Option<Instant>, dt: f32,
    /// the card's height as shown, easing to what its notes need (0: not shown yet)
    h_now: f32,
    moving: bool,
    /// drawn once since it opened (the cards there at first don't grow in)
    opened: bool,
    /// thrown away: gone without a ghost
    taken: HashSet<u32>,
    /// where each card was last drawn (logical, in the list's card): id, x, y, w, h, how much of it shows
    rects: Vec<(u32, f32, f32, f32, f32, f32)>,
}
thread_local! { static MOTION: RefCell<Motion> = RefCell::new(Motion::default()); }
const POP_IN: f32 = 0.32;
const POP_OUT: f32 = 0.18;
const POP_SCALE: f32 = 0.94;

/// the list opened: nothing kept from the last time
pub fn reset() { MOTION.with(|m| *m.borrow_mut() = Motion::default()); }
/// a card thrown away (swiped off, or Clear): it goes without fading where it was
pub fn taken(id: u32) { MOTION.with(|m| { m.borrow_mut().taken.insert(id); }); }
/// a card being swiped: hidden here while its copy is held; back when it springs home
pub fn hold(id: u32, on: bool) { MOTION.with(|m| { if let Some(r) = m.borrow_mut().rows.iter_mut().find(|r| r.id == id) { r.held = on; } }); }
/// where a card is in the list's card (logical: x, y, w, h), when at least half of it shows
pub fn rect_of(id: u32) -> Option<(f32, f32, f32, f32)> { MOTION.with(|m| m.borrow().rects.iter().find(|r| r.0 == id && r.5 >= 0.5).map(|r| (r.1, r.2, r.3, r.4))) }
/// every card that shows (at least half of it): Clear throws these
pub fn shown() -> Vec<(u32, f32, f32, f32, f32)> { MOTION.with(|m| m.borrow().rects.iter().filter(|r| r.5 >= 0.5).map(|r| (r.0, r.1, r.2, r.3, r.4)).collect()) }
/// still moving (a frame more wanted)
pub fn moving() -> bool { MOTION.with(|m| m.borrow().moving) }
/// a frame on: the card's height as shown now (easing to `target`), and whether anything is still
/// on its way (cards came or went since the last frame, or are moving): the surface isn't made
/// shorter until it's all settled
pub fn tick(target: f32, notes: &[Note]) -> (f32, bool) {
    MOTION.with(|m| {
        let mut m = m.borrow_mut();
        let scale = crate::draw::anim_scale();
        m.dt = m.last.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.05);
        m.last = Some(Instant::now());
        if m.h_now <= 0.0 || scale <= 0.0 || !m.opened { m.h_now = target; }
        else {
            let k = 1.0 - (-m.dt / (0.085 * scale)).exp();
            m.h_now += (target - m.h_now) * k;
            if (target - m.h_now).abs() < 0.5 { m.h_now = target; }
        }
        let here: Vec<u32> = m.rows.iter().filter(|r| r.gone.is_none()).map(|r| r.id).collect();
        let changed = m.opened && (here.len() != notes.len() || here.iter().zip(notes).any(|(a, n)| *a != n.id));
        (m.h_now, m.moving || changed || m.h_now != target)
    })
}

/// the list's height (logical) for these
pub fn height(p: &mut Painter, notes: &[Note]) -> u32 {
    let list = if notes.is_empty() { EMPTY } else { content(p, notes).min(MAX_LIST) };
    (pad() + HEAD + 8.0 + list + pad()).ceil() as u32
}

fn content(p: &mut Painter, notes: &[Note]) -> f32 {
    let w = W as f32 - 2.0 * pad();
    notes.iter().map(|n| crate::notify::card_height(p, n, w, false)).sum::<f32>() + 8.0 * notes.len().saturating_sub(1) as f32
}

/// how far it can scroll (logical)
pub fn max_scroll(p: &mut Painter, notes: &[Note]) -> f32 { (content(p, notes) - MAX_LIST).max(0.0) }
/// the same for a list `h` tall in all (the side panel's: its head and list, as `paint` lays them)
pub fn max_scroll_in(p: &mut Painter, notes: &[Note], h: f32) -> f32 { (content(p, notes) - (h - pad() - HEAD - 8.0 - pad())).max(0.0) }

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// what a click on one of a card's boxes is here
fn hit_of(id: u32, tap: Option<crate::notify::Tap>) -> Hit {
    match tap { Some(crate::notify::Tap::Close) => Hit::Close(id), Some(crate::notify::Tap::Action(a)) => Hit::Action(id, a), None => Hit::Card(id) }
}

/// the list at `progress` (fading in), scrolled `scroll`; returns its controls (logical boxes)
#[allow(clippy::too_many_arguments)]
/// `bare`: no card of its own and nothing cleared (it's a part of the side panel, drawn on that)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, notes: &[Note], dnd: bool, hover: Option<&Hit>, scroll: f32, bare: bool) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    if !bare {
        crate::finish::glass_canvas(w, h);
        crate::draw::blob_canvas(w, h);
        canvas.fill(0);
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let edge = alpha(p.colors.accent, 0.5);
    let mut hits = Vec::new();
    // the card: the island's fill, the style's edge
    if !bare {
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(&mut pm) { Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, 24.0 * s, p.colors.drop_fill(), s, crate::draw::rim(edge, p.colors.drop_fill())); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, 23.0 * s, s, p.colors.accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, 23.0 * s);
    }
    // the head: how many, Do not disturb, Clear
    let mid = pad() + HEAD / 2.0;
    let title = if notes.is_empty() { "Notifications".to_string() } else { if notes.len() == 1 { crate::i18n::tr("1 notification").to_string() } else { crate::i18n::trf("{} notifications", &[&notes.len()]) } };
    p.text_k(&mut pm, &title, (pad() + 4.0) * s, mid * s, 13.0 * s, text, 5);
    let mut x = wf - pad();
    if !notes.is_empty() {
        let lw = p.width_k("Clear", 11.0 * s, 0) / s;
        let bw = 18.0 + 6.0 + lw + 22.0;
        x -= bw;
        let ctl = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        Painter::pill(&mut pm, x * s, (mid - 17.0) * s, bw * s, 34.0 * s, 10.0 * s, if hover == Some(&Hit::Clear) { ctl } else { high });
        p.text_k(&mut pm, &icon("clear_all").to_string(), (x + 11.0) * s, mid * s, 18.0 * s, text, 1);
        p.text_k(&mut pm, "Clear", (x + 11.0 + 24.0) * s, mid * s, 11.0 * s, text, 0);
        hits.push((x, mid - 17.0, bw, 34.0, Hit::Clear));
        x -= 4.0;
    }
    x -= 34.0;
    Painter::pill(&mut pm, x * s, (mid - 17.0) * s, 34.0 * s, 34.0 * s, 10.0 * s, if dnd { selected } else { high });
    let g = icon(if dnd { "do_not_disturb_on" } else { "do_not_disturb_off" }).to_string();
    let gw = p.width_k(&g, 18.0 * s, if dnd { 6 } else { 1 });
    p.text_k(&mut pm, &g, (x + 17.0) * s - gw / 2.0, mid * s, 18.0 * s, text, if dnd { 6 } else { 1 });
    hits.push((x, mid - 17.0, 34.0, 34.0, Hit::Dnd));
    // the list, or nothing waiting
    let ly = pad() + HEAD + 8.0;
    let lh = hf - ly - pad();
    let lw = wf - 2.0 * pad();
    let ghosts = MOTION.with(|m| { let m = m.borrow(); crate::draw::anim_scale() > 0.0 && m.opened && m.rows.iter().any(|r| !notes.iter().any(|n| n.id == r.id) && !m.taken.contains(&r.id) && !r.held) });
    if notes.is_empty() && !ghosts {
        MOTION.with(|m| { let mut m = m.borrow_mut(); m.rows.clear(); m.rects.clear(); m.taken.clear(); m.opened = true; m.moving = false; });
        let cy = ly + lh / 2.0;
        let (t1, t2) = ("You're all caught up", if dnd { "Do not disturb is on." } else { "New notifications wait here." });
        // (the column: a 68 circle, a gap, the title, the line under; centred)
        let total = 68.0 + 8.0 + 2.0 + 8.0 + 21.0 + 8.0 + 17.0;
        // (too little room for it (the side panel on a short screen): the first line alone, or
        // nothing; the circle stood out over the heading and the card above)
        if lh < total {
            if lh >= 24.0 { let tw = p.width_k(t1, 13.0 * s, 5); p.text_k(&mut pm, t1, wf / 2.0 * s - tw / 2.0, cy * s, 13.0 * s, sub, 5); }
        } else {
        let top = cy - total / 2.0;
        Painter::pill(&mut pm, (wf / 2.0 - 34.0) * s, top * s, 68.0 * s, 68.0 * s, 34.0 * s, p.colors.m("surface_container", (5, 5, 5), 1.0));
        let g = icon(if dnd { "do_not_disturb_on" } else { "notifications_paused" }).to_string();
        let gw = p.width_k(&g, 32.0 * s, 1);
        p.text_k(&mut pm, &g, wf / 2.0 * s - gw / 2.0, (top + 34.0) * s, 32.0 * s, sub, 1);
        let y1 = top + 68.0 + 18.0 + 10.5;
        let tw = p.width_k(t1, 16.0 * s, 5);
        p.text_k(&mut pm, t1, wf / 2.0 * s - tw / 2.0, y1 * s, 16.0 * s, text, 5);
        let tw = p.width_k(t2, 13.0 * s, 0);
        p.text_k(&mut pm, t2, wf / 2.0 * s - tw / 2.0, (y1 + 10.5 + 8.0 + 8.5) * s, 13.0 * s, sub, 0);
        }
    } else if let Some(mut layer) = crate::draw::scratch(w, h) {
        // (the cards in a layer cut to the list, so one half scrolled away is cut cleanly)
        {
            let mut lm = layer.as_mut();
            MOTION.with(|m| {
                let mut m = m.borrow_mut();
                let m = &mut *m;
                let scale = crate::draw::anim_scale();
                let k = if scale > 0.0 { 1.0 - (-m.dt / (0.085 * scale)).exp() } else { 1.0 };
                // (the ones gone: a ghost fading where it was, unless thrown away or animations are off)
                let taken = std::mem::take(&mut m.taken);
                m.rows.retain_mut(|r| {
                    if notes.iter().any(|n| n.id == r.id) { r.gone = None; return true; }
                    if taken.contains(&r.id) || r.held || scale <= 0.0 { return false; }
                    let g = *r.gone.get_or_insert_with(Instant::now);
                    g.elapsed().as_secs_f32() < POP_OUT * scale
                });
                // (the ones here: each eased to its place; a new one grows in)
                let mut cy = 0.0;
                let mut moving = false;
                for n in notes {
                    let ch = crate::notify::card_height(p, n, lw, false);
                    match m.rows.iter_mut().find(|r| r.id == n.id) {
                        Some(r) => { r.y += (cy - r.y) * k; if (cy - r.y).abs() < 0.3 { r.y = cy; } else { moving = true; } r.note = n.clone(); r.h = ch; }
                        None => m.rows.push(Row { id: n.id, y: cy, born: (m.opened && scale > 0.0).then(Instant::now), gone: None, held: false, note: n.clone(), h: ch }),
                    }
                    cy += ch + 8.0;
                }
                m.opened = true;
                m.rects.clear();
                // (ghosts under the rest)
                let mut order: Vec<usize> = (0..m.rows.len()).collect();
                order.sort_by_key(|i| m.rows[*i].gone.is_none());
                for i in order {
                    let r = &m.rows[i];
                    let y = ly - scroll + r.y;
                    if r.held || y + r.h < ly || y > ly + lh { if !r.held && r.gone.is_none() { m.rects.push((r.id, pad(), y, lw, r.h, 0.0)); } continue; }
                    // how it shows: growing in, fading out, or just there
                    let (a, sc) = if let Some(g) = r.gone {
                        let t = (g.elapsed().as_secs_f32() / (POP_OUT * scale).max(0.001)).clamp(0.0, 1.0);
                        moving = true;
                        (1.0 - (1.0 - (1.0 - t).powi(3)), 1.0 - (1.0 - POP_SCALE) * t)
                    } else if let Some(b) = r.born.filter(|b| b.elapsed().as_secs_f32() < POP_IN * scale) {
                        let t = (b.elapsed().as_secs_f32() / (POP_IN * scale).max(0.001)).clamp(0.0, 1.0);
                        let e = 1.0 - (1.0 - t).powi(3);
                        moving = true;
                        (e, POP_SCALE + (1.0 - POP_SCALE) * e)
                    } else { (1.0, 1.0) };
                    let hc = hover == Some(&Hit::Close(r.id));
                    if a >= 0.999 && sc >= 0.999 {
                        for (bx, by, bw, bh, id, act) in crate::notify::draw_card(p, &mut lm, &r.note, pad(), y, lw, r.h, s, false, hc) {
                            // (only what shows can be clicked)
                            let (top, bottom) = (by.max(ly), (by + bh).min(ly + lh));
                            if bottom <= top { continue; }
                            // (the shell's × by its kind, never by an app's word: a button of the
                            // app's own called "close" is the app's, #999)
                            let hit = hit_of(id, act);
                            hits.push((bx, top, bw, bottom - top, hit));
                        }
                    } else if let Some(mut one) = tiny_skia::Pixmap::new((lw * s).ceil() as u32, (r.h * s).ceil() as u32 + 2) {
                        // (on its own, then laid on smaller and fainter about its middle)
                        crate::notify::draw_card(p, &mut one.as_mut(), &r.note, 0.0, 0.0, lw, r.h, s, false, false);
                        let (cx, cyy) = ((pad() + lw / 2.0) * s, (y + r.h / 2.0) * s);
                        let t = tiny_skia::Transform::from_translate(-lw * s / 2.0, -r.h * s / 2.0).post_scale(sc, sc).post_translate(cx, cyy);
                        lm.draw_pixmap(0, 0, one.as_ref(), &tiny_skia::PixmapPaint { opacity: a.clamp(0.0, 1.0), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
                    }
                    if r.gone.is_none() {
                        let seen = ((y + r.h).min(ly + lh) - y.max(ly)).max(0.0) / r.h.max(1.0);
                        m.rects.push((r.id, pad(), y, lw, r.h, seen));
                    }
                }
                m.moving = moving;
            });
        }
        let mut mask = tiny_skia::Mask::new(w, h);
        if let (Some(m), Some(r)) = (&mut mask, tiny_skia::Rect::from_xywh(0.0, ly * s, w as f32, lh * s)) {
            m.fill_path(&tiny_skia::PathBuilder::from_rect(r), tiny_skia::FillRule::Winding, false, tiny_skia::Transform::identity());
        }
        pm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), mask.as_ref());
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}
