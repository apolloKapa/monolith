//! The bell's list (status/NotifDrop.qml): a card over the bell with how many are waiting, Do not
//! disturb and Clear, then the notifications themselves (newest first), or "You're all caught up".

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::glyphs::icon;
use crate::notify::Note;

pub const W: u32 = 420;
const PAD: f32 = 12.0;
const HEAD: f32 = 40.0;
const MAX_LIST: f32 = 520.0;
const EMPTY: f32 = 170.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Dnd, Clear, Card(u32), Close(u32), Action(u32, String) }

/// the list's height (logical) for these
pub fn height(p: &mut Painter, notes: &[Note]) -> u32 {
    let list = if notes.is_empty() { EMPTY } else { content(p, notes).min(MAX_LIST) };
    (PAD + HEAD + 8.0 + list + PAD).ceil() as u32
}

fn content(p: &mut Painter, notes: &[Note]) -> f32 {
    let w = W as f32 - 2.0 * PAD;
    notes.iter().map(|n| crate::notify::card_height(p, n, w, false)).sum::<f32>() + 8.0 * notes.len().saturating_sub(1) as f32
}

/// how far it can scroll (logical)
pub fn max_scroll(p: &mut Painter, notes: &[Note]) -> f32 { (content(p, notes) - MAX_LIST).max(0.0) }

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the list at `progress` (fading in), scrolled `scroll`; returns its controls (logical boxes)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, notes: &[Note], dnd: bool, hover: Option<&Hit>, scroll: f32) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let edge = alpha(p.colors.accent, 0.5);
    let mut hits = Vec::new();
    // the card: the island's fill, the style's edge
    Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, 24.0 * s, edge);
    crate::notify::clear_inside(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    Painter::pill(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s, p.colors.frame());
    // the head: how many, Do not disturb, Clear
    let mid = PAD + HEAD / 2.0;
    let title = if notes.is_empty() { "Notifications".to_string() } else { format!("{} notification{}", notes.len(), if notes.len() == 1 { "" } else { "s" }) };
    p.text_k(&mut pm, &title, (PAD + 4.0) * s, mid * s, 13.0 * s, text, 5);
    let mut x = wf - PAD;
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
    let ly = PAD + HEAD + 8.0;
    let lh = hf - ly - PAD;
    let lw = wf - 2.0 * PAD;
    if notes.is_empty() {
        let cy = ly + lh / 2.0;
        let (t1, t2) = ("You're all caught up", if dnd { "Do not disturb is on." } else { "New notifications wait here." });
        // (the column: a 68 circle, a gap, the title, the line under; centred)
        let total = 68.0 + 8.0 + 2.0 + 8.0 + 21.0 + 8.0 + 17.0;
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
    } else if let Some(mut layer) = tiny_skia::Pixmap::new(w, h) {
        // (the cards in a layer cut to the list, so one half scrolled away is cut cleanly)
        let mut y = ly - scroll;
        {
            let mut lm = layer.as_mut();
            for n in notes {
                let ch = crate::notify::card_height(p, n, lw, false);
                if y + ch >= ly && y <= ly + lh {
                    let hc = hover == Some(&Hit::Close(n.id));
                    for (bx, by, bw, bh, id, act) in crate::notify::draw_card(p, &mut lm, n, PAD, y, lw, ch, s, false, hc) {
                        // (only what shows can be clicked)
                        let (top, bottom) = (by.max(ly), (by + bh).min(ly + lh));
                        if bottom <= top { continue; }
                        let hit = match act { Some(a) if a == "close" => Hit::Close(id), Some(a) => Hit::Action(id, a), None => Hit::Card(id) };
                        hits.push((bx, top, bw, bottom - top, hit));
                    }
                }
                y += ch + 8.0;
            }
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
