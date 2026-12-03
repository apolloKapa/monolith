//! A tray app's menu, as a panel under the bar: its entries (dimmed when they can't be picked,
//! a check for the ones that toggle, a submenu's entries indented), lines between groups.
//! And the desktop's own (a right click on the wallpaper): its quick switches as a row of tiles,
//! an icon and a word each, over the places it opens, each with its icon.

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::tray::Entry;

pub const W: u32 = 280;
const ROW: f32 = 32.0;
const SEP: f32 = 11.0;
const PAD: f32 = 8.0;

pub fn height(entries: &[Entry]) -> u32 {
    (PAD * 2.0 + entries.iter().map(|e| if e.separator { SEP } else { ROW }).sum::<f32>()).ceil().max(40.0) as u32
}

/// the menu at `progress` (fading in); returns each pickable row's box (logical) and its entry
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, entries: &[Entry], hover: Option<usize>) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 16.0 * s, crate::draw::rim(p.colors.edge, p.colors.panel));
    Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 15.0 * s, p.colors.panel);
    let mut rows = Vec::new();
    let mut y = PAD * s;
    for (i, e) in entries.iter().enumerate() {
        if e.separator {
            Painter::pill(&mut pm, 14.0 * s, y + SEP * s / 2.0 - 0.5 * s, wf - 28.0 * s, 1.0 * s, 0.5 * s, p.colors.soft);
            y += SEP * s;
            continue;
        }
        let rh = ROW * s;
        if hover == Some(i) && e.enabled { Painter::pill(&mut pm, 6.0 * s, y, wf - 12.0 * s, rh, 10.0 * s, p.colors.softer); }
        let mut x = (16.0 + e.depth.saturating_sub(0) as f32 * 14.0) * s;
        if let Some(on) = e.toggle {
            if on { p.text(&mut pm, "\u{e5ca}", x - 4.0 * s, y + rh / 2.0, 18.0 * s, p.colors.accent, true); }
            x += 20.0 * s;
        }
        let col = if e.enabled { p.colors.text } else { p.colors.faint };
        let mut label = e.label.clone();
        while p.width(&label, 13.5 * s) > wf - x - 14.0 * s && label.chars().count() > 2 { label.pop(); label.pop(); label.push('…'); }
        p.text(&mut pm, &label, x, y + rh / 2.0, 13.5 * s, col, false);
        if e.enabled { rows.push((6.0, y / s, (wf - 12.0 * s) / s, ROW, i)); }
        y += rh;
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

// ── the desktop's menu ──

pub const NIGHT: i32 = 4;
pub const AWAKE: i32 = 5;
pub const LOCK: i32 = 8;
pub const RESTART: i32 = 9;
const TILE: f32 = 60.0;
const TILE_GAP: f32 = 6.0;
const DESK_ROW: f32 = 36.0;

/// an entry that's a tile in the top row: its icon and its word
fn tile(id: i32) -> Option<(&'static str, &'static str)> {
    Some(match id { NIGHT => ("nightlight", "Night"), AWAKE => ("coffee", "Awake"), LOCK => ("lock", "Lock"), RESTART => ("restart_alt", "Restart"), _ => return None })
}
/// a widget's own menu (a right click on it): its name over its looks, then what to do with it
pub const W_HEAD: i32 = 100;
pub const W_LABEL: i32 = 101;
pub const W_MOVE: i32 = 20;
pub const W_ADD: i32 = 21;
pub const W_REMOVE: i32 = 22;
/// a look's row: W_LOOK and its place in the kind's list
pub const W_LOOK: i32 = 200;

/// a row's icon
fn row_icon(id: i32) -> &'static str {
    match id { 1 => "wallpaper", 3 => "widgets", 10 => "desktop_windows", 6 => "palette", 7 => "settings", W_MOVE => "open_with", W_ADD => "add", W_REMOVE => "delete", _ => "chevron_right" }
}
/// a row's height: the widget's name stands taller, a small heading and a look's row lower
fn row_h(e: &Entry) -> f32 {
    if e.separator { SEP } else if e.id == W_HEAD { 48.0 } else if e.id == W_LABEL { 24.0 } else if e.id >= W_LOOK { 32.0 } else { DESK_ROW }
}

pub fn desk_height(entries: &[Entry]) -> u32 {
    let tiles = entries.iter().any(|e| tile(e.id).is_some());
    let rows: f32 = entries.iter().filter(|e| tile(e.id).is_none()).map(row_h).sum();
    (PAD * 2.0 + if tiles { TILE } else { 0.0 } + rows).ceil() as u32
}

/// the desktop's menu at `progress`; each tile's and row's box (logical) and its entry
pub fn paint_desk(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, entries: &[Entry], hover: Option<usize>) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32, h as f32);
    let lw = wf / s;
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 18.0 * s, crate::draw::rim(p.colors.edge, p.colors.panel));
    Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 17.0 * s, p.colors.panel);
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let tint = |c: tiny_skia::Color, a: f32| { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x };
    let mut rows = Vec::new();
    // the tiles: side by side, the same width each; one that's on is lit in the accent
    let tiles: Vec<usize> = (0..entries.len()).filter(|i| tile(entries[*i].id).is_some()).collect();
    let mut y = PAD;
    if !tiles.is_empty() {
        let tw = (lw - 2.0 * PAD - TILE_GAP * (tiles.len() - 1) as f32) / tiles.len() as f32;
        for (k, i) in tiles.iter().enumerate() {
            let e = &entries[*i];
            let Some((icon, word)) = tile(e.id) else { continue };
            let x = PAD + k as f32 * (tw + TILE_GAP);
            let (on, hov) = (e.toggle == Some(true), hover == Some(*i));
            let body = if on { tint(accent, if hov { 0.30 } else { 0.22 }) } else if hov { p.colors.soft } else { p.colors.softer };
            Painter::pill(&mut pm, x * s, y * s, tw * s, TILE * s, 12.0 * s, body);
            crate::cc::glyph_f(p, &mut pm, icon, x + tw / 2.0, y + 23.0, 21.0, if on { accent } else { text }, s, on);
            let px = 10.5 * s;
            let ww = p.width_k(word, px, 5);
            p.text_k(&mut pm, word, (x + tw / 2.0) * s - ww / 2.0, (y + 45.0) * s, px, if on { text } else { dim }, 5);
            rows.push((x, y, tw, TILE, *i));
        }
        y += TILE;
    }
    for (i, e) in entries.iter().enumerate() {
        if tile(e.id).is_some() { continue; }
        if e.separator {
            Painter::pill(&mut pm, 14.0 * s, (y + SEP / 2.0 - 0.5) * s, wf - 28.0 * s, 1.0 * s, 0.5 * s, p.colors.soft);
            y += SEP;
            continue;
        }
        let rh = row_h(e);
        // (a widget's menu: its icon in a bubble and its name; "Style"; a look, ticked when it's the one)
        if e.id == W_HEAD {
            let (icon, name) = e.label.split_once('\u{1f}').unwrap_or(("widgets", &e.label));
            Painter::pill(&mut pm, 12.0 * s, (y + 6.0) * s, 34.0 * s, 34.0 * s, 17.0 * s, tint(accent, 0.2));
            crate::cc::glyph_f(p, &mut pm, icon, 29.0, y + 23.0, 19.0, accent, s, true);
            p.text_k(&mut pm, name, 56.0 * s, (y + 23.0) * s, 14.5 * s, text, 5);
            y += rh;
            continue;
        }
        if e.id == W_LABEL { p.text(&mut pm, &e.label, 16.0 * s, (y + rh / 2.0 + 2.0) * s, 11.5 * s, dim, false); y += rh; continue; }
        let hov = hover == Some(i);
        let danger = e.id == W_REMOVE;
        let red = p.colors.m("error", (255, 110, 110), 1.0);
        if hov { Painter::pill(&mut pm, 6.0 * s, y * s, wf - 12.0 * s, rh * s, 11.0 * s, if danger { tint(red, 0.16) } else { p.colors.softer }); }
        if e.id >= W_LOOK {
            let on = e.toggle == Some(true);
            Painter::pill(&mut pm, 22.0 * s, (y + rh / 2.0 - 3.0) * s, 6.0 * s, 6.0 * s, 3.0 * s, if on { accent } else { tint(dim, 0.5) });
            p.text_k(&mut pm, &e.label, 40.0 * s, (y + rh / 2.0) * s, 13.0 * s, if on { text } else { tint(text, 0.82) }, if on { 5 } else { 0 });
            if on { crate::cc::glyph(p, &mut pm, "check", lw - 26.0, y + rh / 2.0, 17.0, accent, s); }
        } else {
            crate::cc::glyph(p, &mut pm, row_icon(e.id), 26.0, y + rh / 2.0, 19.0, if danger { red } else if hov { accent } else { dim }, s);
            p.text(&mut pm, &e.label, 48.0 * s, (y + rh / 2.0) * s, 13.5 * s, if danger { red } else { text }, false);
        }
        rows.push((6.0, y, lw - 12.0, rh, i));
        y += rh;
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    rows
}

#[cfg(test)]
mod desk_test {
    use super::*;
    /// the desktop's menu is as tall as its tiles and its rows, whatever order they're listed in
    #[test]
    fn the_desktop_menu_fits_its_tiles_and_rows() {
        let e = |id: i32, sep: bool| Entry { id, label: String::new(), enabled: !sep, separator: sep, toggle: None, depth: 0 };
        let all = [e(NIGHT, false), e(AWAKE, false), e(LOCK, false), e(RESTART, false), e(0, true), e(1, false), e(3, false), e(0, true), e(10, false), e(6, false), e(7, false)];
        assert_eq!(desk_height(&all), (PAD * 2.0 + TILE + 2.0 * SEP + 5.0 * DESK_ROW).ceil() as u32);
        assert_eq!(desk_height(&all[5..7]), (PAD * 2.0 + 2.0 * DESK_ROW).ceil() as u32);
    }
}
