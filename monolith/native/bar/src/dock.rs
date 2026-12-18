//! The dock when Desktop mode is off (the shell's dock/Dock.qml): your pinned apps and the open
//! ones on a capsule of their own along the bottom (dock.*: its cells' size and spacing, the
//! capsule's opacity and edge, the dots under open apps), centred.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::desk::{App, Hit};
use crate::draw::Painter;

#[derive(Clone, PartialEq, Debug)]
pub struct Spec { pub enabled: bool, pub cell: f32, pub spacing: f32, pub opacity: f32, pub border: bool, pub dots: bool, pub margin: u32, pub radius: f32, pub running: bool, pub hidden: Vec<String>, pub exclusive: bool,
    /// when it shows ("always", "dodge", "empty", "edge"), how long it stays once the pointer's gone (ms)
    pub show: String, pub hide_delay: u64,
    /// over fullscreen apps too; along the top instead of the bottom
    pub on_top: bool, pub top: bool,
    /// the screen edge it sits along: "bottom", "top", "left" or "right" (dock.position)
    pub edge: String,
    /// which open apps it lists beside the pinned ones ("all", "workspace", "screen"), only those on
    /// its own screen, and how many at most (0: all)
    pub scope: String, pub own_screen: bool, pub max_apps: usize,
    /// the icons' look ("normal", "tinted", "clear", "dark") and the tint (None: the accent);
    /// liquid glass of its own (Dock → Glass)
    pub icon_look: String, pub icon_tint: Option<(u8, u8, u8)>, pub glass: bool,
    /// Desktop mode's start button first in the dock (Dock → Start button): None off, Some(grid)
    /// the app grid instead of the distribution's logo
    pub start: Option<bool>,
    /// one piece with the Frame style's border (set by the shell, not a setting): it comes out of
    /// the frame's inside edge, in the frame's colour, square where it meets it
    pub joined: bool }

impl Spec {
    pub fn load() -> Spec {
        let v = crate::prefs::load();
        let d = &v["dock"];
        let n = |k: &str, def: f64| d[k].as_f64().unwrap_or(def);
        Spec {
            enabled: d["enabled"].as_bool() != Some(false),
            joined: false,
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
            show: d["show"].as_str().filter(|x| ["always", "dodge", "empty", "edge"].contains(x)).map(String::from).unwrap_or_else(|| if d["onEmpty"].as_bool() != Some(false) { "empty".into() } else { "edge".into() }),
            hide_delay: n("hideDelay", 400.0).clamp(0.0, 10000.0) as u64,
            on_top: d["onTop"].as_bool() == Some(true),
            top: d["position"].as_str() == Some("top"),
            edge: d["position"].as_str().filter(|x| ["bottom", "top", "left", "right"].contains(x)).unwrap_or("bottom").to_string(),
            scope: d["runningScope"].as_str().unwrap_or("all").to_string(),
            own_screen: d["ownScreen"].as_bool() == Some(true),
            max_apps: n("maxApps", 0.0).max(0.0) as usize,
            icon_look: d["iconStyle"].as_str().filter(|x| ["tinted", "clear", "dark"].contains(x)).unwrap_or("normal").to_string(),
            icon_tint: d["iconTint"].as_str().and_then(|t| {
                let t = t.strip_prefix('#')?;
                if t.len() != 6 || !t.is_ascii() { return None; }
                Some((u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?))
            }),
            glass: d["glass"].as_str() == Some("liquid") && !crate::draw::look().liquid,
            start: match d["start"].as_str() { Some("distro") => Some(false), Some("grid") => Some(true), _ => None },
        }
    }
    /// where a dragged app lands (arranging): its slot, dragged `d` px from slot `f`
    pub fn drop_index(&self, f: usize, d: f32, pinned_n: usize) -> usize {
        ((f as f32 + d / (self.cell + self.spacing)).round().max(0.0) as usize).min(pinned_n.saturating_sub(1))
    }
    /// along the left or right edge: the apps one under another
    pub fn vert(&self) -> bool { self.edge == "left" || self.edge == "right" }
    /// the capsule's size for this many apps (logical): along its edge, then across
    pub fn size(&self, n: usize) -> (u32, u32) {
        let n = (n + self.start.is_some() as usize).max(1) as f32;
        ((n * self.cell + (n - 1.0) * self.spacing + 16.0).ceil() as u32, (self.cell + 16.0).ceil() as u32)
    }
}

pub fn icon_by_id(id: &str, px: u32) -> Option<Pixmap> { crate::desk::icon_by_id(id, px) }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// arranging (an app held a second, or `monolith dock`): the pinned ones' count, the one dragged and how far
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edit { pub on: bool, pub pinned_n: usize, pub drag: Option<(usize, f32)> }

#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, apps: &[App], hover: Option<usize>, ed: Edit, zoom: &[f32], mo: &mut crate::draw::Motion, t: f32) -> Vec<(f32, f32, Hit)> {
    use crate::draw::{mid as id, OUT_BACK, OUT_CUBIC};
    let moving = crate::draw::anim_speed() > 0.0;
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    // (along a side: laid out the same way, along and across swapped)
    let vert = spec.vert();
    let at = |a: f32, c: f32| if vert { (c, a) } else { (a, c) };
    let sz = |a: f32, c: f32| if vert { (c, a) } else { (a, c) };
    let r = if spec.radius >= 0.0 { (spec.radius * s).min(wf.min(hf) / 2.0) } else { (wf.min(hf) / 2.0).min(22.0 * s) };
    // (the frame's own fill, as draw_frame has it: its colour as solid as said, whatever the style's panels are)
    let card = if spec.joined { let f = p.colors.frame(); Color::from_rgba(f.red(), f.green(), f.blue(), spec.opacity.clamp(0.98, 1.0)).unwrap_or(f) } else { alpha(p.colors.card(), spec.opacity) };
    let edge = p.colors.hair;
    // (one piece with the frame: the frame's colour, its edge side square, past the edge it meets)
    if spec.joined {
        let (x, y, w2, h2) = match spec.edge.as_str() { "top" => (0.0, 0.0, wf, hf / 2.0), "left" => (0.0, 0.0, wf / 2.0, hf), "right" => (wf / 2.0, 0.0, wf / 2.0, hf), _ => (0.0, hf / 2.0, wf, hf / 2.0) };
        Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, card);
        Painter::pill_plain(&mut pm, x, y, w2, h2, 0.0, card);
    }
    // (its own liquid glass, Dock → Glass: the capsule a pane of glass bending the wallpaper, the
    // style's fill a light tint on it)
    let own_glass = spec.glass && !spec.joined && {
        let tint = Color::from_rgba(card.red(), card.green(), card.blue(), card.alpha().min(0.22)).unwrap_or(card);
        crate::finish::glass_card(&mut pm, 0.0, 0.0, wf, hf, r, 1.0, Some(tint)).is_some()
    };
    if own_glass || spec.joined {
    } else if spec.border && spec.opacity > 0.02 {
        Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, edge);
        crate::notify::clear_inside(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s);
        Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s, card);
    } else if spec.opacity > 0.0 { Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, card); }
    if spec.opacity > 0.02 && !own_glass && !spec.joined { crate::finish::panel(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0), s, p.colors.accent); }
    // (part of the Frame's frame: no pane of its own, its rim ran along where they meet)
    if !spec.joined { crate::finish::glass_pane(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0)); }
    let cell = spec.cell * s;
    let hi = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let mut x = 8.0 * s;
    let y = 8.0 * s;
    let slot = cell + spec.spacing * s;
    let target = ed.drag.map(|(f, d)| spec.drop_index(f, d / s, ed.pinned_n));
    // (the start button, first: the distribution's logo or the app grid, in the accent; it opens
    // the launcher. Lit under the pointer like an app)
    if let Some(grid) = spec.start {
        if hover == Some(usize::MAX) && !ed.on { let (px, py) = at(x, y); Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), hi); }
        let (cx, cy) = at(x + cell / 2.0, y + cell / 2.0);
        let px = (spec.cell * 0.5).clamp(14.0, 64.0);
        if grid { crate::cc::glyph_f(p, &mut pm, "apps", cx / s, cy / s, px, p.colors.accent, s, true); }
        else {
            let g = crate::desk::distro_logo().to_string();
            let gw = p.width_k(&g, px * s, 4);
            p.text_k(&mut pm, &g, cx - gw / 2.0, cy, px * s, p.colors.accent, 4);
        }
        hits.push((x / s, (x + cell) / s, Hit::Start));
        x += slot;
    }
    let mut held: Option<(usize, f32, f32)> = None;
    for (i, a) in apps.iter().enumerate() {
        let x_slot = x;
        // (arranging: the dragged one under the pointer, the others making room)
        let shift = match (ed.drag, target) {
            (Some((f, d)), _) if f == i => d,
            (Some((f, _)), Some(t)) if i < ed.pinned_n && f < t && i > f && i <= t => -slot,
            (Some((f, _)), Some(t)) if i < ed.pinned_n && f > t && i >= t && i < f => slot,
            _ => 0.0,
        };
        // (each app's place eases there, kept by the app: the others slide aside as one's dragged
        // past them, and the one let go glides into its new place)
        let key = id(&format!("dkx {}", a.id), 0);
        let dragged = ed.drag.is_some_and(|(f, _)| f == i);
        let xs = if dragged { mo.set(key, (x_slot + shift) / s); x_slot + shift } else { mo.to(key, (x_slot + shift) / s, 220.0, OUT_CUBIC) * s };
        // (held: a little bigger; arranging: each wiggling, a little out of step with the others)
        let grow = mo.to(id(&format!("dkg {}", a.id), 0), if dragged { 1.12 } else { 1.0 }, 220.0, OUT_CUBIC);
        let wig = if ed.on && !dragged && moving { let ph = ((i * 53) % 140) as f32 / 1000.0; 2.4 * ((t + ph) / 0.52 * std::f32::consts::TAU).sin() } else { 0.0 };
        // (the focused app's tile in the selected colour, the one pointed at in the high container)
        let sel = p.colors.m("secondary_container", (79, 79, 79), 1.0);
        // (the one held: drawn last, over the others it passes)
        if dragged { held = Some((i, xs, grow)); hits.push((x_slot / s, (x_slot + cell) / s, Hit::App(i))); x = x_slot + slot; continue; }
        if a.focused && !ed.on && hover != Some(i) { let (px, py) = at(xs, y); Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), sel); }
        if hover == Some(i) || ed.drag.is_some_and(|(f, _)| f == i) { let (px, py) = at(xs, y); Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), if a.focused && !ed.on { sel } else { hi }); }
        // (it grows under the pointer and gives when pressed: `zoom`)
        { let (cx, cy) = at(xs + cell / 2.0, y + cell / 2.0); icon(p, &mut pm, spec, a, cx, cy, cell, zoom.get(i).copied().unwrap_or(1.0) * grow, wig); }
        if spec.dots && a.running && !ed.on {
            let dw = if a.focused { 10.0 } else { 5.0 } * s;
            // (on the screen's side of the icon)
            let c = if spec.edge == "left" || spec.edge == "top" { y + 3.0 * s } else { y + cell - 7.0 * s };
            let (px, py) = at(xs + (cell - dw) / 2.0, c);
            let (pw, ph) = sz(dw, 4.0 * s);
            Painter::pill(&mut pm, px, py, pw, ph, 2.0 * s, if a.focused { p.colors.accent } else { p.colors.dim });
        }
        // arranging: × takes a pinned one off, the pin keeps an open one (top right, 22 px)
        // (popping in as arranging starts)
        let bk = if ed.on && !dragged { mo.to(id(&format!("dkb {}", a.id), 0), 1.0, 260.0, OUT_BACK) } else { mo.set(id(&format!("dkb {}", a.id), 0), 0.0); 0.0 };
        if ed.on && ed.drag.is_none_or(|(f, _)| f != i) && bk > 0.02 {
            let pinned = i < ed.pinned_n;
            let d = 22.0 * s * bk;
            let (bx, by) = at(xs + cell - d + 4.0 * s, y - 4.0 * s);
            let (bx, by) = (bx.max(0.0), by);
            // (the × in the card's colour, solid: at the panel's opacity, a few per cent under Liquid
            // Glass, it was gone and the badge a plain red dot)
            let (bg, fg) = if pinned { (p.colors.m("error", (160, 160, 160), 1.0), { let mut c = p.colors.card(); c.set_alpha(1.0); c }) } else { (p.colors.accent, p.colors.m("on_primary", (0, 0, 0), 1.0)) };
            Painter::pill(&mut pm, bx, by.max(0.0), d, d, d / 2.0, bg);
            crate::cc::glyph_f(p, &mut pm, if pinned { "close" } else { "push_pin" }, (bx + d / 2.0) / s, (by.max(0.0) + d / 2.0) / s, 15.0 * bk, fg, s, true);
            hits.push(((x_slot + cell - d) / s - 2.0, (x_slot + cell) / s + 6.0, if pinned { Hit::Unpin(i) } else { Hit::Pin(i) }));
        }
        hits.push((x_slot / s, (x_slot + cell) / s, Hit::App(i)));
        x = x_slot + slot;
    }
    // arranging: add apps, and done
    if let Some((i, xs, grow)) = held {
        if let Some(a) = apps.get(i) {
            let (px, py) = at(xs, y);
            Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), hi);
            let (cx, cy) = at(xs + cell / 2.0, y + cell / 2.0);
            icon(p, &mut pm, spec, a, cx, cy, cell, zoom.get(i).copied().unwrap_or(1.0) * grow, 0.0);
        }
    }
    // (popping in as arranging starts)
    let tail = if ed.on { mo.to(id("dktail", 0), 1.0, 300.0, OUT_BACK) } else { mo.set(id("dktail", 0), 0.0); 0.0 };
    if ed.on {
        let text = p.colors.text;
        { let (cx, cy) = at(x + cell / 2.0, y + cell / 2.0); crate::cc::glyph_f(p, &mut pm, "add", cx / s, cy / s, 26.0 * tail, p.colors.accent, s, false); }
        let _ = text;
        hits.push((x / s, (x + cell) / s, Hit::Add));
        x += slot;
        let dc = cell * tail;
        { let (px, py) = at(x + (cell - dc) / 2.0, y + (cell - dc) / 2.0); Painter::pill(&mut pm, px, py, dc, dc, (dc / 2.0).min(14.0 * s), p.colors.accent); }
        let (cx, cy) = at(x + cell / 2.0, y + cell / 2.0);
        crate::cc::glyph_f(p, &mut pm, "check", cx / s, cy / s, 26.0 * tail, p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
        hits.push((x / s, (x + cell) / s, Hit::Done));
    }
    hits
}

thread_local! {
    /// icons recoloured for a look: (icon, px, look, tint) -> picture
    static LOOKED: std::cell::RefCell<Vec<((String, u32, u8, (u8, u8, u8)), tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// an app's icon in the dock's icon look (Dock → Icons), as the shell's dock/DockIcon: normal as
/// the app ships it; tinted, clear and dark on a rounded square tile, the icon recoloured (tinted:
/// shades of the tint by its brightness; clear: pale see-through greys on a sheet of glass; dark: a
/// touch dimmer, less saturated)
#[allow(clippy::too_many_arguments)]
fn icon(p: &Painter, pm: &mut PixmapMut, spec: &Spec, a: &crate::desk::App, cx: f32, cy: f32, cell: f32, zoom: f32, deg: f32) {
    if spec.icon_look == "normal" { crate::desk::draw_app_icon(pm, a, cx, cy, (cell * 0.68).round(), zoom, deg); return; }
    let look = match spec.icon_look.as_str() { "tinted" => 1u8, "clear" => 2, _ => 3 };
    let acc = p.colors.accent;
    // (the canvas's colours go blue first: draw::c; the tint as R, G, B)
    let tint = spec.icon_tint.unwrap_or(((acc.blue() * 255.0) as u8, (acc.green() * 255.0) as u8, (acc.red() * 255.0) as u8));
    let tile = (cell * 0.78 * zoom).round();
    let (tx, ty) = (cx - tile / 2.0, cy - tile / 2.0);
    let tr = if crate::draw::look().square || crate::draw::look().chamfer { 0.0 } else { tile * 0.24 };
    let rgb = |r: u8, g: u8, b: u8, al: f32| crate::draw::c(r, g, b, (al * 255.0) as u8);
    let (body, line) = match look {
        2 => (rgb(255, 255, 255, 0.12), rgb(255, 255, 255, 0.28)),
        1 => {
            let k = 0.16;
            let mix = |base: u8, t: u8| (base as f32 + (t as f32 - base as f32) * k) as u8;
            (rgb(mix(0x0e, tint.0), mix(0x0e, tint.1), mix(0x11, tint.2), 1.0), rgb(tint.0, tint.1, tint.2, 0.14))
        }
        _ => (rgb(23, 23, 26, 0.92), rgb(255, 255, 255, 0.14)),
    };
    // (rotated with the rest while arranging: the tile's wiggle is the icon's; drawn upright, it's small)
    Painter::pill(pm, tx, ty, tile, tile, tr, line);
    crate::notify::clear_inside(pm, tx + 1.0, ty + 1.0, tile - 2.0, tile - 2.0, (tr - 1.0).max(0.0));
    Painter::pill(pm, tx + 1.0, ty + 1.0, tile - 2.0, tile - 2.0, (tr - 1.0).max(0.0), body);
    if look == 2 {
        // (a sheen across the top, as on glass: white fading out by the middle, inside the tile)
        let steps = 12;
        for k in 0..steps {
            let f = k as f32 / steps as f32;
            let yy = ty + 1.0 + f * (tile / 2.0);
            let dy = (tr - (yy - ty)).max(0.0);
            let inset = if dy > 0.0 { tr - (tr * tr - dy * dy).max(0.0).sqrt() } else { 0.0 };
            Painter::pill_plain(pm, tx + 1.0 + inset, yy, tile - 2.0 - 2.0 * inset, tile / 2.0 / steps as f32 + 0.5, 0.0, rgb(255, 255, 255, 0.16 * (1.0 - f)));
        }
    }
    let px = (tile * 0.7).round().max(8.0) as u32;
    let key = (a.icon.clone(), px, look, tint);
    let pic = LOOKED.with(|c| c.borrow().iter().find(|e| e.0 == key).map(|e| e.1.clone()));
    let pic = match pic {
        Some(x) => x,
        None => {
            let Some(mut ic) = crate::desk::icon_of(a, px) else { return };
            let (tr_, tg, tb) = (tint.0 as f32 / 255.0, tint.1 as f32 / 255.0, tint.2 as f32 / 255.0);
            for q in ic.data_mut().chunks_exact_mut(4) {
                let al = q[3] as f32 / 255.0;
                if al <= 0.0 { continue; }
                // (premultiplied, blue first: the colour taken out, worked on, put back)
                let (b, g, r) = (q[0] as f32 / 255.0 / al, q[1] as f32 / 255.0 / al, q[2] as f32 / 255.0 / al);
                let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let (mut o, mut oa) = ([r, g, b], al);
                match look {
                    1 => {
                        let t = lum * lum * (3.0 - 2.0 * lum);
                        let deep = [tr_ * 0.32, tg * 0.32, tb * 0.32];
                        let pale = [tr_ + (1.0 - tr_) * 0.38, tg + (1.0 - tg) * 0.38, tb + (1.0 - tb) * 0.38];
                        for k in 0..3 { o[k] = deep[k] + (pale[k] - deep[k]) * t; }
                    }
                    2 => { let v = 0.62 + 0.38 * lum; o = [v, v, v]; oa = al * 0.86; }
                    _ => { for k in 0..3 { o[k] = (o[k] + (lum - o[k]) * 0.15) * 0.84; } }
                }
                q[0] = (o[2] * oa * 255.0).round().clamp(0.0, 255.0) as u8;
                q[1] = (o[1] * oa * 255.0).round().clamp(0.0, 255.0) as u8;
                q[2] = (o[0] * oa * 255.0).round().clamp(0.0, 255.0) as u8;
                q[3] = (oa * 255.0).round() as u8;
            }
            LOOKED.with(|c| { let mut c = c.borrow_mut(); if c.len() > 96 { c.remove(0); } c.push((key, ic.clone())); });
            ic
        }
    };
    let k = (tile * 0.7) / pic.width().max(1) as f32;
    let half = pic.width() as f32 * k / 2.0;
    let t = tiny_skia::Transform::from_scale(k, k).post_translate(cx - half, cy - half).post_rotate_at(deg, cx, cy);
    pm.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
}
