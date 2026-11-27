//! The dock when Desktop mode is off (the shell's dock/Dock.qml): your pinned apps and the open
//! ones on a capsule of their own along the bottom (dock.*: its cells' size and spacing, the
//! capsule's opacity and edge, the dots under open apps), centred.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::desk::{App, Hit};
use crate::draw::Painter;

#[derive(Clone, PartialEq, Debug)]
pub struct Spec { pub enabled: bool, pub cell: f32, pub spacing: f32, pub opacity: f32, pub border: bool, pub dots: bool, pub margin: u32, pub radius: f32, pub running: bool, pub hidden: Vec<String>, pub exclusive: bool }

impl Spec {
    pub fn load() -> Spec {
        let v = crate::prefs::load();
        let d = &v["dock"];
        let n = |k: &str, def: f64| d[k].as_f64().unwrap_or(def);
        Spec {
            enabled: d["enabled"].as_bool() != Some(false),
            cell: n("size", 56.0).clamp(24.0, 128.0) as f32,
            spacing: n("spacing", 4.0).clamp(0.0, 40.0) as f32,
            opacity: n("opacity", 1.0).clamp(0.0, 1.0) as f32,
            border: d["border"].as_bool() != Some(false),
            dots: d["dots"].as_bool() != Some(false),
            margin: n("margin", 12.0).max(0.0) as u32,
            radius: n("radius", -1.0) as f32,
            running: d["running"].as_bool() != Some(false),
            hidden: d["hiddenScreens"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect(),
            exclusive: d["exclusive"].as_bool() == Some(true),
        }
    }
    /// the capsule's size for this many apps (logical)
    pub fn size(&self, n: usize) -> (u32, u32) {
        let n = n.max(1) as f32;
        ((n * self.cell + (n - 1.0) * self.spacing + 16.0).ceil() as u32, (self.cell + 16.0).ceil() as u32)
    }
}

pub fn icon_of(a: &App, px: u32) -> Option<Pixmap> { crate::desk::icon_of(a, px) }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, apps: &[App], hover: Option<usize>) -> Vec<(f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    let r = if spec.radius >= 0.0 { (spec.radius * s).min(wf.min(hf) / 2.0) } else { (hf / 2.0).min(22.0 * s) };
    let card = alpha(p.colors.card(), spec.opacity);
    let edge = if p.colors.roles.contains_key("outline_variant") { p.colors.m("outline_variant", (58, 58, 58), 0.55) } else { crate::draw::c(255, 255, 255, 20) };
    if spec.border && spec.opacity > 0.02 {
        Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, edge);
        crate::notify::clear_inside(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s);
        Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s, card);
    } else if spec.opacity > 0.0 { Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, card); }
    let cell = spec.cell * s;
    let hi = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let mut x = 8.0 * s;
    let y = 8.0 * s;
    for (i, a) in apps.iter().enumerate() {
        if hover == Some(i) { Painter::pill(&mut pm, x, y, cell, cell, (cell / 2.0).min(14.0 * s), hi); }
        let isz = (cell * 0.68).round();
        if let Some(ic) = icon_of(a, isz as u32) {
            pm.draw_pixmap((x + (cell - isz) / 2.0).round() as i32, (y + (cell - isz) / 2.0).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
        if spec.dots && a.running {
            let dw = if a.focused { 10.0 } else { 5.0 } * s;
            Painter::pill(&mut pm, x + (cell - dw) / 2.0, y + cell - 7.0 * s, dw, 4.0 * s, 2.0 * s, if a.focused { p.colors.accent } else { p.colors.dim });
        }
        hits.push((x / s, (x + cell) / s, Hit::App(i)));
        x += cell + spec.spacing * s;
    }
    hits
}
