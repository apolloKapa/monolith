//! Quick access (the shell's status/QuickAccess.qml): rest the pointer on a screen edge (Settings
//! → Desktop → Quick access picks which) and a mini bar of tools slides out of the edge right where
//! the pointer is, joined to it by soft curves. Drag it away from the edge (or click a tool) and it
//! opens into the tool; drag it back to fold it, and again to put it away. The wheel on the tools
//! (or Tab / the arrows) switches, the pin keeps it out, Escape folds and hides. It doesn't come
//! over a fullscreen window (unless allowed) or while Game mode is on.
//!
//! Here: its settings, where everything sits, and its picture. main.rs keeps its surfaces (a thin
//! strip along each edge, and while it's out one surface along the whole edge, the bar drawn in it).

use std::f32::consts::PI;

use tiny_skia::{Color, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const TAB: f32 = 44.0;
pub const RAIL: f32 = 60.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub enabled: bool,
    pub edges: Vec<String>,
    pub tools: Vec<String>,
    /// its slide (ms; scaled by the animation speed, never under 140), how long the pointer rests
    /// on the edge first and how long it stays once the pointer's gone (ms), the strip's thickness
    pub speed: f32, pub show_delay: u64, pub hide_delay: u64, pub hit: u32,
    /// touching the edge opens the tool straight away; it opens on the last tool used
    pub opens_full: bool, pub remember: bool,
    /// the open tool's size (Size when open), much bigger, or the whole screen
    pub size: String, pub big: bool, pub maxed: bool,
    pub off_in_game: bool, pub over_fullscreen: bool, pub empty_only: bool, pub in_desk: bool,
}

impl Spec {
    pub fn load() -> Spec {
        let v = crate::prefs::load();
        let q = &v["quick"];
        let n = |k: &str, d: f64| q[k].as_f64().unwrap_or(d);
        let edges: Vec<String> = match q["edges"].as_array() {
            Some(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).filter(|e| ["left", "right", "top", "bottom"].contains(&e.as_str())).collect(),
            None => vec![q["edge"].as_str().unwrap_or("right").to_string()],
        };
        let mut tools: Vec<String> = q["tools"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_else(|| ["calc", "convert", "notes", "timer", "draw", "usage"].iter().map(|s| s.to_string()).collect());
        if tools.is_empty() { tools.push("notes".into()); }
        Spec {
            enabled: q["enabled"].as_bool() != Some(false),
            edges, tools,
            speed: n("speed", 260.0) as f32,
            show_delay: n("delay", 250.0).max(0.0) as u64,
            hide_delay: n("hideDelay", 600.0).max(0.0) as u64,
            hit: n("edgeSize", 2.0).clamp(1.0, 12.0) as u32,
            opens_full: q["touch"].as_str() == Some("full"),
            remember: q["remember"].as_bool() != Some(false),
            size: q["size"].as_str().unwrap_or("normal").to_string(),
            big: q["big"].as_bool() == Some(true), maxed: q["max"].as_bool() == Some(true),
            off_in_game: q["offInGameMode"].as_bool() != Some(false),
            // (Disable during fullscreen applications; before it, the other way round: Over fullscreen windows)
            over_fullscreen: match q["offFullscreen"].as_bool() { Some(off) => !off, None => q["overFullscreen"].as_bool() == Some(true) },
            empty_only: q["emptyOnly"].as_bool() == Some(true),
            in_desk: q["inDesktop"].as_bool() == Some(true),
        }
    }
    /// the slide's length (s), as the shell timed it
    pub fn slide_s(&self) -> f32 { let sp = crate::draw::anim_speed(); if sp <= 0.0 { 0.0 } else { (self.speed / sp).max(140.0) / 1000.0 } }
}

pub fn icon_of(tool: &str) -> &'static str {
    match tool { "calc" => "calculate", "convert" => "swap_horiz", "notes" => "sticky_note_2", "timer" => "timer", "draw" => "draw", "usage" => "monitoring", _ => "help" }
}
pub fn name_of(tool: &str) -> &'static str {
    match tool { "calc" => "Calculator", "convert" => "Converter", "notes" => "Notes", "timer" => "Timer", "draw" => "Drawing pad", "usage" => "Usage", _ => "Tool" }
}

/// the curves joining it to the edge (Theme.islandEar): none when square or cut
pub fn ear() -> f32 {
    let l = crate::draw::look();
    if l.square || l.chamfer { 0.0 } else { (crate::draw::radius() * 5.0 / 3.0).clamp(4.0, 20.0) }
}
/// its outer corners (Theme.islandRadius)
pub fn radius() -> f32 { let r = crate::draw::radius(); if crate::draw::look().square { 0.0 } else { r + r.min(12.0) } }

/// what's on it you can press
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Tool(usize), Big, Max, Pin, Rail, Body }

/// where it is and how far along each move: what the picture and the clicks go by
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    /// the screen and the surface along the edge (logical: its length along the edge, its depth)
    pub long_s: f32, pub deep: f32,
    /// the bar's middle along the edge, its length and depth now, how far it's out (>0 further)
    pub mid: f32, pub long: f32, pub thick: f32, pub out_by: f32,
    /// the open tool's size
    pub cw: f32, pub ch: f32,
    pub opening: f32,
    /// the Frame style's border along this edge (logical; 0 without one): the bar comes out of
    /// the frame's inside edge, not from under it at the screen's
    pub inset: f32,
    /// out of a Frame: the frame's line (colour, width) instead of the style's outline (width 0: none)
    pub line: Option<(Color, f32)>,
    /// out of a Frame: the stretch of the edge where the frame runs straight (between its corners
    /// and the bar's end), along the edge. The frame's strip and line are drawn only there
    pub span: (f32, f32),
}

/// the surface's depth while the bar's folded (the rail, its spring, room for the pull)
pub fn folded_deep() -> f32 { RAIL + 40.0 + 48.0 }

/// the tools' rail length (the tools, then bigger, maximize and the pin)
pub fn rail_long(n: usize) -> f32 { (n + 3) as f32 * (TAB + 6.0) + 24.0 }

/// the open tool's size for this screen
pub fn content_size(spec: &Spec, vertical: bool, screen: (f32, f32), top_room: f32, bottom_room: f32) -> (f32, f32) {
    let (w, h) = screen;
    let e = ear();
    let room_w = if spec.maxed { if vertical { w - RAIL - 40.0 } else { w - 2.0 * e - 48.0 } } else if vertical { w - RAIL - 120.0 } else { w - 160.0 };
    let room_h = if spec.maxed { if vertical { h - top_room - bottom_room - 2.0 * e - 48.0 } else { h - top_room - bottom_room - RAIL - 40.0 } } else if vertical { h - top_room - bottom_room - 60.0 } else { h - top_room - bottom_room - RAIL - 120.0 };
    let (nw, nh): (f32, f32) = match spec.size.as_str() { "small" => (380.0, 520.0), "large" => (540.0, 760.0), _ => (440.0, 620.0) };
    if spec.maxed { (room_w.max(300.0), room_h.max(300.0)) }
    else if spec.big { (room_w.clamp(400.0, 1100.0).max(400.0), room_h.clamp(500.0, 860.0).max(500.0)) }
    else { (nw.min(room_w.max(260.0)), nh.min(room_h.max(300.0))) }
}

/// the spring the shell's bar comes out on (a little past and back), and the curve it folds on
pub fn spring(t: f32) -> f32 { crate::draw::curve(crate::draw::SPRING, t.clamp(0.0, 1.0)) }
pub fn fold(t: f32) -> f32 { crate::draw::curve([0.3, 0.0, 0.1, 1.0], t.clamp(0.0, 1.0)) }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the bar's own box in the surface (logical: x, y, w, h), without the curves
pub fn body_box(edge: &str, g: &Geo) -> (f32, f32, f32, f32) {
    let t = g.thick + g.out_by.max(0.0);
    let off = g.out_by.min(0.0) + g.inset;
    match edge {
        "left" => (off, g.mid - g.long / 2.0, t, g.long),
        "right" => (g.deep - t - off, g.mid - g.long / 2.0, t, g.long),
        "top" => (g.mid - g.long / 2.0, off, g.long, t),
        _ => (g.mid - g.long / 2.0, g.deep - t - off, g.long, t),
    }
}

/// a bar only partly out of a Frame: the shape of what's out, and how flat its curves are
struct Sink { base: f32, vis: f32, q: f32, body: Option<tiny_skia::Path> }

fn sinking(edge: &str, g: &Geo, b: (f32, f32, f32, f32)) -> Option<Sink> {
    if g.inset <= 0.0 { return None; }
    // (the frame's inside edge, from the screen's: its width, the line in it)
    let fw = g.inset + g.line.map_or(0.0, |l| l.1);
    let vis = match edge {
        "left" => b.0 + b.2 - fw,
        "right" => g.deep - fw - b.0,
        "top" => b.1 + b.3 - fw,
        _ => g.deep - fw - b.1,
    }.max(0.0);
    let (r, e) = (radius(), ear());
    // (out or on its way alike, so it never changes look on the way: whole curves while there's
    // room for them, flattening with it after. Switching to this only once it moved, its first
    // steps still had the old curves' line a pixel past the frame's)
    if r + e <= 0.0 { return None; }
    let base = match edge { "left" | "top" => fw, _ => g.deep - fw };
    Some(Sink { base, vis, q: (vis / (r + e)).min(1.0), body: None })
}

impl Sink {
    fn px(&self, edge: &str, b: (f32, f32, f32, f32), s: f32) -> (f32, f32, f32) {
        let vertical = edge == "left" || edge == "right";
        let (u0, u1) = if vertical { (b.1, b.1 + b.3) } else { (b.0, b.0 + b.2) };
        (self.base * s, u0 * s, u1 * s)
    }
    /// what's outside the shape let go (its buttons sank into the frame too), the frame's strip
    /// there, the curves into it and the frame's line round it all
    fn finish(self, pm: &mut PixmapMut, edge: &str, b: (f32, f32, f32, f32), g: &Geo, s: f32, fill: Color, outline: (Color, f32)) {
        let (base, u0, u1) = self.px(edge, b, s);
        let (r, e) = (radius() * s, ear() * s);
        let body = self.body;
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        let mut pb = tiny_skia::PathBuilder::new();
        if let Some(rr) = tiny_skia::Rect::from_xywh(b.0 * s, b.1 * s, b.2 * s, b.3 * s) { pb.push_rect(rr); }
        if let Some(bd) = &body { pb.push_path(bd); }
        if let Some(outside) = pb.finish() {
            paint.blend_mode = tiny_skia::BlendMode::Clear;
            pm.fill_path(&outside, &paint, tiny_skia::FillRule::EvenOdd, tiny_skia::Transform::identity(), None);
        }
        let (wf, hf) = (pm.width() as f32, pm.height() as f32);
        let depth = (g.deep * s - base).abs();
        let ev = e * self.q;
        match edge {
            "left" => {
                Painter::pill_plain(pm, 0.0, 0.0, base, hf, 0.0, fill);
                crate::island::ear_oval_px(pm, base, u0 - e, ev, e, true, false, fill);
                crate::island::ear_oval_px(pm, base, u1, ev, e, true, true, fill);
            }
            "right" => {
                Painter::pill_plain(pm, base, 0.0, depth, hf, 0.0, fill);
                crate::island::ear_oval_px(pm, base - ev, u0 - e, ev, e, false, false, fill);
                crate::island::ear_oval_px(pm, base - ev, u1, ev, e, false, true, fill);
            }
            "top" => {
                Painter::pill_plain(pm, 0.0, 0.0, wf, base, 0.0, fill);
                crate::island::ear_oval_px(pm, u0 - e, base, e, ev, false, true, fill);
                crate::island::ear_oval_px(pm, u1, base, e, ev, true, true, fill);
            }
            _ => {
                Painter::pill_plain(pm, 0.0, base, wf, depth, 0.0, fill);
                crate::island::ear_oval_px(pm, u0 - e, base - ev, e, ev, false, false, fill);
                crate::island::ear_oval_px(pm, u1, base - ev, e, ev, true, false, fill);
            }
        }
        let (lc, lw) = g.line.filter(|l| l.1 > 0.0).unwrap_or(outline);
        if lw > 0.0 { crate::island::joined_line(pm, edge, base, u0, u1, self.vis * s, r, e, self.q, lw * s, lc); }
        // (only along the frame's straight stretch. Its surface lies along the whole edge, and the
        // strip and the line were drawn the whole way: a line down through the bar's end and past
        // the frame's round corners for as long as it was out. Never into its own curves)
        let (a0, a1) = ((g.span.0 * s).min(u0 - e - 2.0).floor(), (g.span.1 * s).max(u1 + e + 2.0).ceil());
        let band = lw * s + 2.0;
        let mut clear = |x: f32, y: f32, w: f32, h: f32| {
            if w <= 0.0 || h <= 0.0 { return; }
            if let Some(rr) = tiny_skia::Rect::from_xywh(x, y, w, h) {
                let mut paint = tiny_skia::Paint::default();
                paint.blend_mode = tiny_skia::BlendMode::Clear;
                paint.anti_alias = false;
                pm.fill_rect(rr, &paint, tiny_skia::Transform::identity(), None);
            }
        };
        match edge {
            "left" => { clear(0.0, 0.0, base + band, a0); clear(0.0, a1, base + band, hf - a1); }
            "right" => { clear(base - band, 0.0, wf - base + band, a0); clear(base - band, a1, wf - base + band, hf - a1); }
            "top" => { clear(0.0, 0.0, a0, base + band); clear(a1, 0.0, wf - a1, base + band); }
            _ => { clear(0.0, base - band, a0, hf - base + band); clear(a1, base - band, wf - a1, hf - base + band); }
        }
    }
}

/// the bar's shape: its box, its outer corners round, and the curves where it meets the edge
fn shape(pm: &mut PixmapMut, edge: &str, b: (f32, f32, f32, f32), r: f32, e: f32, col: Color, s: f32) {
    let (x, y, w, h) = b;
    let vertical = edge == "left" || edge == "right";
    let r = r.min(if vertical { h / 2.0 } else { w / 2.0 }).min(if vertical { w } else { h }).max(0.0);
    // (its edge side square: the box drawn past the edge by r, so only the far corners round)
    let (bx, by, bw, bh) = match edge {
        "left" => (x - r, y, w + r, h),
        "right" => (x, y, w + r, h),
        "top" => (x, y - r, w, h + r),
        _ => (x, y, w, h + r),
    };
    crate::draw::capped(r * s, || Painter::pill(pm, bx * s, by * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s, col));
    // (Liquid glass: glass like the menus, frosted as Glass frost says. It had only its faint fill:
    // the wallpaper showed sharp behind the tools)
    if crate::finish::glass_live() { crate::draw::capped(r * s, || crate::finish::glass_pane(pm, bx * s, by * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s)); }
    // the curves: each a square at the edge, beside the box, less a quarter circle
    let e = e.min(if vertical { w } else { h } / 2.0).max(0.0);
    if e < 0.5 { return; }
    let cp = col.premultiply().to_color_u8();
    let src = [cp.red() as f32, cp.green() as f32, cp.blue() as f32, cp.alpha() as f32];
    let (cw, chh) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    // (the two squares, in the surface, and each one's circle middle: away from the box, out from the edge)
    let squares: [((f32, f32), (f32, f32)); 2] = match edge {
        "left" => [((x, y - e), (x + e, y - e)), ((x, y + h), (x + e, y + h + e))],
        "right" => [((x + w - e, y - e), (x + w - e, y - e)), ((x + w - e, y + h), (x + w - e, y + h + e))],
        "top" => [((x - e, y), (x - e, y + e)), ((x + w, y), (x + w + e, y + e))],
        _ => [((x - e, y + h - e), (x - e, y + h - e)), ((x + w, y + h - e), (x + w + e, y + h - e))],
    };
    for ((sx, sy), (mx, my)) in squares {
        let (x0, y0, x1, y1) = (((sx * s).floor() as i32).max(0), ((sy * s).floor() as i32).max(0), (((sx + e) * s).ceil() as i32).min(cw), (((sy + e) * s).ceil() as i32).min(chh));
        for py in y0..y1 {
            for px in x0..x1 {
                let (fx, fy) = ((px as f32 + 0.5) / s, (py as f32 + 0.5) / s);
                let d = ((fx - mx).powi(2) + (fy - my).powi(2)).sqrt() - e;
                let cov = (d * s + 0.5).clamp(0.0, 1.0);
                if cov <= 0.0 { continue; }
                let k = ((py * cw + px) * 4) as usize;
                let a = src[3] * cov / 255.0;
                for c in 0..4 { data[k + c] = (src[c] * cov + data[k + c] as f32 * (1.0 - a)).round().min(255.0) as u8; }
            }
        }
    }
}

/// the picture: the bar (and the open tool's room) where `g` says; returns what can be pressed
/// (logical boxes in the surface)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, s: f32, edge: &str, g: &Geo, spec: &Spec, tool: usize, sel_at: f32, expanded: bool, pinned: bool, hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    let vertical = edge == "left" || edge == "right";
    let c = p.colors.clone();
    let (text, accent) = (c.text, c.accent);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = c.m("surface_container_high", (40, 40, 46), 1.0);
    let acc_box = c.m("primary_container", (60, 60, 80), 1.0);
    let on_acc_box = c.m("on_primary_container", (230, 230, 240), 1.0);
    let on_acc = c.m("on_primary", (0, 0, 0), 1.0);
    let b = body_box(edge, g);
    // the outline (the style's), then the fill over it a line in
    let (ow, oc) = match g.line { Some((c, w)) => (w, c), None => crate::draw::outline(text, accent) };
    let fill = c.frame();
    // (out of a Frame and only partly out (sliding in or away): drawn as the dock draws its way out,
    // its far corners and the curves at its foot flattened together into the frame's edge. Its
    // own shape's curves sat at its outer side, inside the frame as it sank: cut there, a hook and
    // a gap in the frame's line)
    let mut sink = sinking(edge, g, b);
    if let Some(k) = &mut sink {
        let (base, u0, u1) = k.px(edge, b, s);
        k.body = crate::island::joined_body(edge, base, u0, u1, k.vis * s, radius() * s, k.q);
    }
    if let Some(k) = &sink {
        if let Some(body) = &k.body {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(fill);
            paint.anti_alias = true;
            pm.fill_path(body, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
    } else if ow > 0.0 {
        shape(pm, edge, b, radius(), ear(), oc, s);
        let inset = |b: (f32, f32, f32, f32)| match edge {
            "left" => (b.0, b.1 + ow, b.2 - ow, b.3 - 2.0 * ow),
            "right" => (b.0 + ow, b.1 + ow, b.2 - ow, b.3 - 2.0 * ow),
            "top" => (b.0 + ow, b.1, b.2 - 2.0 * ow, b.3 - ow),
            _ => (b.0 + ow, b.1 + ow, b.2 - 2.0 * ow, b.3 - ow),
        };
        let bi = inset(b);
        // (the inside cleared, then filled)
        clear_box_shape(pm, edge, bi, (radius() - ow).max(0.0), s);
        shape(pm, edge, bi, (radius() - ow).max(0.0), (ear() - ow).max(0.0), fill, s);
    } else {
        shape(pm, edge, b, radius(), ear(), fill, s);
    }
    // (out of a Frame: the frame's border behind it filled with the frame's colour, the frame's
    // line in it, along the bar and its curves: it comes out of the frame as one piece. Over its
    // outline, which ran on into the frame where its sides meet the edge)
    if g.inset > 0.0 && sink.is_none() {
        // (the curves' own line takes over from the frame's halfway along them: there it fades
        // out into the edge, the frame's line on under it)
        let e = ear() * 0.4;
        let band = match edge {
            "left" => (0.0, b.1 - e, g.inset, b.3 + 2.0 * e),
            "right" => (g.deep - g.inset, b.1 - e, g.inset, b.3 + 2.0 * e),
            "top" => (b.0 - e, 0.0, b.2 + 2.0 * e, g.inset),
            _ => (b.0 - e, g.deep - g.inset, b.2 + 2.0 * e, g.inset),
        };
        Painter::pill_plain(pm, band.0 * s, band.1 * s, band.2 * s, band.3 * s, 0.0, fill);
        // (and along the bar itself the frame's line's own width more, which it starts on: the
        // tips of its outline lie there)
        let d = g.inset + g.line.map_or(0.0, |l| l.1);
        let body = match edge {
            "left" => (0.0, b.1, d, b.3),
            "right" => (g.deep - d, b.1, d, b.3),
            "top" => (b.0, 0.0, b.2, d),
            _ => (b.0, g.deep - d, b.2, d),
        };
        Painter::pill_plain(pm, body.0 * s, body.1 * s, body.2 * s, body.3 * s, 0.0, fill);
    }
    hits.push((b.0, b.1, b.2, b.3, Hit::Body));

    // the rail: the tools, bigger, maximize and the pin, along the edge
    let (rx, ry, rw, rh) = match edge {
        "left" => (b.0, b.1, RAIL, b.3),
        "right" => (b.0 + b.2 - RAIL, b.1, RAIL, b.3),
        "top" => (b.0, b.1, b.2, RAIL),
        _ => (b.0, b.1 + b.3 - RAIL, b.2, RAIL),
    };
    hits.push((rx, ry, rw, rh, Hit::Rail));
    let n = spec.tools.len() + 3;
    let run = n as f32 * TAB + (n - 1) as f32 * 6.0;
    let (mut ax, mut ay) = if vertical { (rx + (rw - TAB) / 2.0, ry + (rh - run) / 2.0) } else { (rx + (rw - run) / 2.0, ry + (rh - TAB) / 2.0) };
    let r_tab = crate::draw::theme_corner(TAB, 0.0);
    // (the open tool's highlight: one pill gliding from the button it was on to the new one,
    // fading in as the bar opens)
    if g.opening > 0.01 {
        let step = TAB + 6.0;
        let (hx, hy) = if vertical { (ax, ay + step * sel_at) } else { (ax + step * sel_at, ay) };
        // (stretched a little along the way, as it travels)
        let stretch = (sel_at - sel_at.round()).abs() * 2.0 * 10.0;
        let (hw, hh) = if vertical { (TAB, TAB + stretch) } else { (TAB + stretch, TAB) };
        let (hx, hy) = if vertical { (hx, hy - stretch / 2.0) } else { (hx - stretch / 2.0, hy) };
        let col = alpha(acc_box, g.opening.min(1.0));
        crate::draw::capped(r_tab * s, || Painter::pill(pm, hx * s, hy * s, hw * s, hh * s, hw.min(hh) / 2.0 * s, col));
    }
    for k in 0..n {
        let hit = if k < spec.tools.len() { Hit::Tool(k) } else { [Hit::Big, Hit::Max, Hit::Pin][k - spec.tools.len()] };
        let (on, ic, filled) = match hit {
            Hit::Tool(i) => (i == tool && expanded, icon_of(&spec.tools[i]), i == tool && expanded),
            Hit::Big => (spec.big && !spec.maxed, if spec.big && !spec.maxed { "close_fullscreen" } else { "open_in_full" }, false),
            Hit::Max => (spec.maxed, if spec.maxed { "fullscreen_exit" } else { "fullscreen" }, false),
            _ => (pinned, "keep", pinned),
        };
        let lit = hover == Some(hit);
        let bg = match hit { Hit::Pin if pinned => Some(accent), Hit::Tool(_) if on => None, _ if on => Some(acc_box), _ if lit => Some(high), _ => None };
        if let Some(bg) = bg { crate::draw::capped(r_tab * s, || Painter::pill(pm, ax * s, ay * s, TAB * s, TAB * s, TAB / 2.0 * s, bg)); }
        let fg = match hit {
            Hit::Pin if pinned => on_acc,
            Hit::Tool(i) => if on { on_acc_box } else if i == tool { accent } else { text },
            _ => if on { on_acc_box } else { sub },
        };
        glyph_f(p, pm, ic, ax + TAB / 2.0, ay + TAB / 2.0, if matches!(hit, Hit::Big) { 19.0 } else { 21.0 }, fg, s, filled);
        hits.push((ax, ay, TAB, TAB, hit));
        if vertical { ay += TAB + 6.0; } else { ax += TAB + 6.0; }
    }
    // the grip: a little line on the outer side, says "pull me"
    if !expanded && g.opening < 0.05 {
        let track = alpha(text, 0.18);
        let (gx, gy, gw, gh) = match edge {
            "left" => (rx + rw - 9.0, ry + (rh - 36.0) / 2.0, 4.0, 36.0),
            "right" => (rx + 5.0, ry + (rh - 36.0) / 2.0, 4.0, 36.0),
            "top" => (rx + (rw - 36.0) / 2.0, ry + rh - 9.0, 36.0, 4.0),
            _ => (rx + (rw - 36.0) / 2.0, ry + 5.0, 36.0, 4.0),
        };
        Painter::pill(pm, gx * s, gy * s, gw * s, gh * s, 2.0 * s, track);
    }
    if let Some(k) = sink { k.finish(pm, edge, b, g, s, fill, (oc, ow)); }
    hits
}

/// the inside of the bar made see-through (before its fill goes on a line in from its outline)
fn clear_box_shape(pm: &mut PixmapMut, edge: &str, b: (f32, f32, f32, f32), r: f32, s: f32) {
    let (x, y, w, h) = b;
    let (bx, by, bw, bh) = match edge {
        "left" => (x - r, y, w + r, h),
        "right" => (x, y, w + r, h),
        "top" => (x, y - r, w, h + r),
        _ => (x, y, w, h + r),
    };
    crate::draw::capped(r * s, || Painter::clear_box(pm, bx * s, by * s, bw * s, bh * s, (bw.min(bh) / 2.0) * s));
}

/// where the open tool goes in the surface (logical: x, y, w, h), beside the rail
pub fn content_box(edge: &str, g: &Geo) -> (f32, f32, f32, f32) {
    let b = body_box(edge, g);
    let gap = 8.0;
    match edge {
        "left" => (b.0 + RAIL + gap, b.1 + (b.3 - g.ch) / 2.0, g.cw, g.ch),
        "right" => (b.0 + b.2 - RAIL - gap - g.cw, b.1 + (b.3 - g.ch) / 2.0, g.cw, g.ch),
        "top" => (b.0 + (b.2 - g.cw) / 2.0, b.1 + RAIL + gap, g.cw, g.ch),
        _ => (b.0 + (b.2 - g.cw) / 2.0, b.1 + b.3 - RAIL - gap - g.ch, g.cw, g.ch),
    }
}

/// until the tools are here: the tool's name and what it will do, in the open room
pub fn paint_placeholder(p: &mut Painter, pm: &mut PixmapMut, s: f32, cb: (f32, f32, f32, f32), tool: &str, a: f32) {
    let sub = alpha(p.colors.m("on_surface_variant", (160, 160, 160), 1.0), a);
    let text = alpha(p.colors.text, a);
    let (cx, cy) = (cb.0 + cb.2 / 2.0, cb.1 + cb.3 / 2.0);
    glyph_f(p, pm, icon_of(tool), cx, cy - 34.0, 40.0, alpha(p.colors.accent, a), s, true);
    let t = name_of(tool);
    let tw = p.width_k(t, 18.0 * s, 5) / s;
    p.text_k(pm, t, (cx - tw / 2.0) * s, (cy + 14.0) * s, 18.0 * s, text, 5);
    let d = "Coming in the next step";
    let dw = p.width_k(d, 12.0 * s, 0) / s;
    p.text_k(pm, d, (cx - dw / 2.0) * s, (cy + 40.0) * s, 12.0 * s, sub, 0);
    let _ = PI;
}
