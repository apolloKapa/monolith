//! A tray app's menu, as a panel under the bar: its entries (dimmed when they can't be picked,
//! a check for the ones that toggle, a submenu's entries indented), lines between groups.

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
