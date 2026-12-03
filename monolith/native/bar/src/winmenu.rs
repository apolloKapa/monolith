//! A window's menu (Desktop mode on Hyprland: a right click on its title bar, scripts/
//! desk-windows.lua; the shell's status/WindowMenu): minimise, maximise or restore, full screen,
//! tile to a side, on every workspace or not, to another workspace, close.

use tiny_skia::PixmapMut;

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const W: f32 = 260.0;
const ROW: f32 = 38.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Menu { pub addr: String, pub max: bool, pub pin: bool, pub title: String }

/// its rows: (icon, words, action, danger)
fn rows(m: &Menu) -> Vec<(&'static str, &'static str, &'static str, bool)> {
    vec![("minimize", "Minimise", "min", false), (if m.max { "close_fullscreen" } else { "crop_square" }, if m.max { "Restore" } else { "Maximise" }, "max", false), ("fullscreen", "Full screen", "full", false),
        ("vertical_split", "Tile to the left", "left", false), ("vertical_split", "Tile to the right", "right", false),
        ("push_pin", if m.pin { "Only on this workspace" } else { "On every workspace" }, "pin", false)]
}

pub fn height(m: &Menu) -> f32 { 12.0 + 34.0 + rows(m).len() as f32 * ROW + 44.0 + ROW + 12.0 }

/// its picture; its buttons (x, y, w, h, action, argument)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, m: &Menu, hover: Option<usize>) -> Vec<(f32, f32, f32, f32, &'static str, i64)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let c = &p.colors;
    let (text, sub) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0));
    let danger = c.m("error", (255, 180, 171), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let (accent, frame) = (c.accent, c.frame());
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, 16.0 * s, frame);
    let mut t = if m.title.is_empty() { "Window".to_string() } else { m.title.clone() };
    while p.width(&t, 11.5 * s) / s > W - 32.0 && t.chars().count() > 1 { t.pop(); }
    p.text_k(&mut pm, &t, 16.0 * s, 29.0 * s, 11.5 * s, sub, 5);
    let mut y = 46.0;
    let mut k = 0usize;
    let mut row = |p: &mut Painter, pm: &mut PixmapMut, y: f32, icon: &str, label: &str, act: &'static str, bad: bool, hits: &mut Vec<_>| {
        if hover == Some(k) { Painter::pill(pm, 6.0 * s, y * s, (W - 12.0) * s, ROW * s, 10.0 * s, high); }
        let col = if bad { danger } else { text };
        glyph_f(p, pm, icon, 26.0, y + ROW / 2.0, 18.0, col, s, false);
        p.text_k(pm, label, 46.0 * s, (y + ROW / 2.0) * s, 12.5 * s, col, 0);
        hits.push((6.0, y, W - 12.0, ROW, act, 0));
        k += 1;
    };
    for (ic, label, act, bad) in rows(m) { row(p, &mut pm, y, ic, label, act, bad, &mut hits); y += ROW; }
    // to another workspace
    p.text_k(&mut pm, "To workspace", 16.0 * s, (y + 22.0) * s, 11.0 * s, sub, 0);
    for n in 1..=5i64 {
        let x = 120.0 + (n - 1) as f32 * 26.0;
        let on = hover == Some(100 + n as usize);
        Painter::pill(&mut pm, x * s, (y + 9.0) * s, 22.0 * s, 26.0 * s, 8.0 * s, if on { accent } else { high });
        let tw = p.width(&n.to_string(), 11.5 * s) / s;
        p.text_k(&mut pm, &n.to_string(), (x + 11.0 - tw / 2.0) * s, (y + 22.0) * s, 11.5 * s, text, 0);
        hits.push((x, y + 9.0, 22.0, 26.0, "ws", n));
    }
    y += 44.0;
    row(p, &mut pm, y, "close", "Close", "close", true, &mut hits);
    hits
}
