//! The widget editor drawn (widedit.rs is what it knows and does): a screen's widgets where they
//! sit (turned ones turned), their frames and handles, the lines a moving one catches on, the
//! chosen one's little bar and settings, the toolbar, the strips to add from, an open list.

use serde_json::Value;
use tiny_skia::{Color, FilterQuality, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;
use crate::widedit::{geo, spec_of, Drag, DropWhat, Edit, FieldKind, Geo, Hit, Zone, PW};
use crate::wspec::{self, Ctl, Opt};

#[derive(Clone, Copy)]
struct Pal { accent: Color, on_accent: Color, text: Color, sub: Color, frame: Color, high: Color, control: Color, danger: Color, hair: Color, cont: Color, on_cont: Color }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// drawing in logical px on a pixmap whose top-left is (ox, oy) of the screen
struct Ui<'a, 'b> { p: &'a mut Painter, pm: PixmapMut<'b>, s: f32, ox: f32, oy: f32, c: Pal }

impl Ui<'_, '_> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        if w <= 0.0 || h <= 0.0 { return; }
        Painter::pill(&mut self.pm, (x - self.ox) * self.s, (y - self.oy) * self.s, w * self.s, h * self.s, r * self.s, col);
    }
    /// a panel of the editor: the shell's frame colour with a thin edge
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let s = self.s;
        // (a soft shadow under it: it lies over the wallpaper and the widgets)
        for (k, a) in [(6.0, 0.05), (3.0, 0.08), (1.0, 0.1)] { Painter::pill(&mut self.pm, (x - self.ox - k) * s, (y - self.oy - k + 3.0) * s, (w + 2.0 * k) * s, (h + 2.0 * k) * s, (r + k) * s, crate::draw::c(0, 0, 0, (a * 255.0) as u8)); }
        Painter::pill(&mut self.pm, (x - self.ox) * s, (y - self.oy) * s, w * s, h * s, r * s, self.c.hair);
        Painter::clear_box(&mut self.pm, (x - self.ox) * s + s, (y - self.oy) * s + s, w * s - 2.0 * s, h * s - 2.0 * s, (r * s - s).max(0.0));
        Painter::pill(&mut self.pm, (x - self.ox) * s + s, (y - self.oy) * s + s, w * s - 2.0 * s, h * s - 2.0 * s, (r * s - s).max(0.0), self.c.frame);
    }
    fn w(&mut self, t: &str, px: f32, k: u8) -> f32 { self.p.width_k(t, px * self.s, k) / self.s }
    fn text(&mut self, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) {
        self.p.text_k(&mut self.pm, t, (x - self.ox) * self.s, (mid - self.oy) * self.s, px * self.s, col, k);
    }
    /// centred on cx
    fn text_c(&mut self, t: &str, cx: f32, mid: f32, px: f32, col: Color, k: u8) { let w = self.w(t, px, k); self.text(t, cx - w / 2.0, mid, px, col, k); }
    fn icon(&mut self, name: &str, cx: f32, cy: f32, px: f32, col: Color, filled: bool) {
        crate::cc::glyph_f(self.p, &mut self.pm, name, cx - self.ox, cy - self.oy, px, col, self.s, filled);
    }
    /// cut to fit `room`, with an ellipsis
    fn fit(&mut self, t: &str, px: f32, k: u8, room: f32) -> String {
        if self.w(t, px, k) <= room { return t.to_string(); }
        let mut out: String = t.to_string();
        while !out.is_empty() && self.w(&format!("{out}…"), px, k) > room { out.pop(); }
        format!("{out}…")
    }
    /// a part that's cut to a window (a list that scrolls): drawn on its own picture, laid in
    fn sub(&mut self, win: [f32; 4], zones: &mut Vec<Zone>, f: impl FnOnce(&mut Ui<'_, '_>, &mut Vec<Zone>)) {
        let (pw, ph) = ((win[2] * self.s).round() as u32, (win[3] * self.s).round() as u32);
        if pw == 0 || ph == 0 { return; }
        let Some(mut px) = Pixmap::new(pw, ph) else { return };
        let mut local = Vec::new();
        {
            let mut u = Ui { p: &mut *self.p, pm: px.as_mut(), s: self.s, ox: win[0], oy: win[1], c: self.c };
            f(&mut u, &mut local);
        }
        crate::draw::blit_over(&mut self.pm, &px, ((win[0] - self.ox) * self.s).round() as i32, ((win[1] - self.oy) * self.s).round() as i32, None);
        for mut z in local {
            let (x0, y0) = (z.r[0].max(win[0]), z.r[1].max(win[1]));
            let (x1, y1) = ((z.r[0] + z.r[2]).min(win[0] + win[2]), (z.r[1] + z.r[3]).min(win[1] + win[3]));
            // (a slider's zone keeps its whole length: the press reads the track from it)
            if x1 > x0 && y1 > y0 { if !matches!(z.hit, Hit::Slide(_)) { z.r[0] = x0; z.r[2] = x1 - x0; } z.r[1] = y0; z.r[3] = y1 - y0; zones.push(z); }
        }
    }
    /// a box's outline, turned with its widget
    fn outline(&mut self, own: [f32; 4], turn: Option<(f32, f32, f32)>, col: Color, width: f32) {
        let s = self.s;
        let Some(rect) = tiny_skia::Rect::from_xywh((own[0] - self.ox) * s, (own[1] - self.oy) * s, (own[2] * s).max(1.0), (own[3] * s).max(1.0)) else { return };
        let path = PathBuilder::from_rect(rect);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col); paint.anti_alias = true;
        let t = match turn { Some((cx, cy, a)) => Transform::from_rotate_at(a, (cx - self.ox) * s, (cy - self.oy) * s), None => Transform::identity() };
        self.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: width * s, ..Default::default() }, t, None);
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), col: Color, width: f32) {
        let s = self.s;
        let mut pb = PathBuilder::new();
        pb.move_to((a.0 - self.ox) * s, (a.1 - self.oy) * s); pb.line_to((b.0 - self.ox) * s, (b.1 - self.oy) * s);
        let Some(path) = pb.finish() else { return };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col); paint.anti_alias = true;
        self.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: width * s, ..Default::default() }, Transform::identity(), None);
    }
    /// a button of the toolbar's kind; returns its width
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, zones: &mut Vec<Zone>, x: f32, y: f32, h: f32, label: &str, icon: &str, primary: bool, hover: bool, hit: Hit) -> f32 {
        let tw = if label.is_empty() { 0.0 } else { self.w(label, 12.5, 5) };
        let w = 12.0 + if icon.is_empty() { 0.0 } else { 18.0 + if label.is_empty() { 0.0 } else { 6.0 } } + tw + 12.0;
        let c = self.c;
        self.rect(x, y, w, h, 10.0, if primary { c.accent } else if hover { c.control } else { c.high });
        let ink = if primary { c.on_accent } else { c.text };
        let mut tx = x + 12.0;
        if !icon.is_empty() { self.icon(icon, tx + 9.0, y + h / 2.0, 18.0, ink, primary); tx += 24.0; }
        if !label.is_empty() { self.text(label, tx, y + h / 2.0, 12.5, ink, 5); }
        zones.push(Zone { r: [x, y, w, h], turn: None, hit });
        w
    }
    /// a few choices side by side
    #[allow(clippy::too_many_arguments)]
    fn segmented(&mut self, zones: &mut Vec<Zone>, x: f32, y: f32, w: f32, h: f32, names: &[String], on: Option<usize>, hover: impl Fn(usize) -> bool, hit: impl Fn(usize) -> Hit) {
        let c = self.c;
        self.rect(x, y, w, h, 10.0, c.high);
        let n = names.len().max(1) as f32;
        let cw = (w - 6.0) / n;
        for (j, name) in names.iter().enumerate() {
            let cx = x + 3.0 + j as f32 * cw;
            let sel = on == Some(j);
            if sel { self.rect(cx, y + 3.0, cw, h - 6.0, 8.0, c.accent); } else if hover(j) { self.rect(cx, y + 3.0, cw, h - 6.0, 8.0, c.control); }
            let t = self.fit(name, 12.0, if sel { 5 } else { 0 }, cw - 8.0);
            self.text_c(&t, cx + cw / 2.0, y + h / 2.0, 12.0, if sel { c.on_accent } else { c.text }, if sel { 5 } else { 0 });
            zones.push(Zone { r: [cx, y, cw, h], turn: None, hit: hit(j) });
        }
    }
    /// a box to type in (or one that shows what's set)
    #[allow(clippy::too_many_arguments)]
    fn field(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, hint: &str, active: bool) {
        let c = self.c;
        if active { self.rect(x, y, w, h, 9.0, c.accent); self.rect(x + 1.5, y + 1.5, w - 3.0, h - 3.0, 7.5, c.high); } else { self.rect(x, y, w, h, 9.0, c.high); }
        let shown = if active { format!("{text}|") } else { text.to_string() };
        if shown.is_empty() { let t = self.fit(hint, 12.0, 0, w - 20.0); self.text(&t, x + 10.0, y + h / 2.0, 12.0, alpha(c.sub, 0.8), 0); }
        else {
            // (too long: its end shows, where you're typing)
            let mut t = shown;
            while t.chars().count() > 1 && self.w(&t, 12.0, 0) > w - 20.0 { t.remove(0); }
            self.text(&t, x + 10.0, y + h / 2.0, 12.0, c.text, 0);
        }
    }
}

fn turn_pt(x: f32, y: f32, turn: Option<(f32, f32, f32)>) -> (f32, f32) {
    match turn { Some((cx, cy, a)) => { let r = a.to_radians(); let (dx, dy) = (x - cx, y - cy); (cx + dx * r.cos() - dy * r.sin(), cy + dx * r.sin() + dy * r.cos()) } None => (x, y) }
}
fn num(v: &Value) -> f64 { v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0) }
/// a value as the lists name it
fn val_str(v: &Value) -> String {
    match v { Value::String(s) => s.clone(), Value::Number(n) => { let f = n.as_f64().unwrap_or(0.0); if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f}") } } Value::Bool(b) => b.to_string(), _ => String::new() }
}

/// a kind's picture at its starting size, fitted into max_w × max_h (the add strip's cards), or
/// whole and see-through (the one being dragged out)
fn preview(p: &mut Painter, kind: &str, s: f32, ctx: &crate::widgets::Ctx, fit: Option<(f32, f32)>) -> Option<Pixmap> {
    let face = wspec::face_id(kind, "");
    let (w, h) = wspec::default_size(kind, face);
    let (pw, ph) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
    let spec = crate::widgets::Spec { id: String::new(), kind: kind.into(), face: face.into(), screen: String::new(), x: 0.0, y: 0.0, w: w as u32, h: h as u32, opts: Value::Null, dh: 0.0 };
    let mut full = Pixmap::new(pw, ph)?;
    crate::widgets::paint(p, full.data_mut(), pw, ph, s, &spec, ctx);
    match fit {
        Some((mw, mh)) => {
            let k = (mw / w).min(mh / h).min(1.0);
            let mut out = Pixmap::new(((w * k * s).round() as u32).max(1), ((h * k * s).round() as u32).max(1))?;
            out.draw_pixmap(0, 0, full.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k), None);
            Some(out)
        }
        None => { for b in full.data_mut().iter_mut() { *b = ((*b as u16 * 192) >> 8) as u8; } Some(full) }
    }
}

/// a screen's editor; returns where its things are to press
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx) -> Vec<Zone> {
    let mut zones = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return zones };
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    pm.fill(crate::draw::c(0, 0, 0, 70));
    let c = &p.colors;
    let pal = Pal { accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), frame: { let f = c.frame; crate::draw::c(f.0, f.1, f.2, 255) },
        high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0), danger: c.m("error", (255, 180, 171), 1.0),
        hair: alpha(c.text, 0.12), cont: c.m("primary_container", (60, 60, 60), 1.0), on_cont: c.m("on_primary_container", (230, 230, 230), 1.0) };
    let mut ui = Ui { p, pm, s, ox: 0.0, oy: 0.0, c: pal };
    // (the grid: its lines are exactly where widgets snap)
    if e.snap() {
        let g = e.grid();
        let mut x = g; while x < lw { ui.rect(x, 0.0, 1.0 / s, lh, 0.0, crate::draw::c(255, 255, 255, 14)); x += g; }
        let mut y = g; while y < lh { ui.rect(0.0, y, lw, 1.0 / s, 0.0, crate::draw::c(255, 255, 255, 14)); y += g; }
    }
    widgets(&mut ui, e, name, ctx, &mut zones);
    password(&mut ui, e, name, lw, lh, &mut zones);
    guides(&mut ui, e, name, lw, lh);
    chosen(&mut ui, e, name, lw, lh, &mut zones);
    if name == e.focused {
        toolbar(&mut ui, e, name, lw, &mut zones);
        if e.adding { add_strip(&mut ui, e, ctx, lw, lh, &mut zones); }
        if e.presets_open { preset_strip(&mut ui, e, lw, lh, &mut zones); }
    }
    // (a card dragged out of the strip: the widget itself, see-through, where it will land)
    if let Some(Drag::Card { kind, out: true, x, y, .. }) = e.drag {
        if e.guide_screen == name {
            let key = format!("ghost:{kind}");
            if !e.previews.contains_key(&key) { if let Some(px) = preview(ui.p, kind, s, ctx, None) { e.previews.insert(key.clone(), px); } }
            let (gw, gh) = wspec::default_size(kind, "");
            if let Some(px) = e.previews.get(&key) { crate::draw::blit_over(&mut ui.pm, px, (x * s).round() as i32, (y * s).round() as i32, None); }
            ui.outline([x - 6.0, y - 6.0, gw + 12.0, gh + 12.0], None, pal.accent, 2.0);
        }
    }
    drop_list(&mut ui, e, name, lw, lh, &mut zones);
    zones
}

fn widgets(ui: &mut Ui, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, zones: &mut Vec<Zone>) {
    let (s, c) = (ui.s, ui.c);
    let hover_i = match e.hover { Some(Hit::Item(i)) | Some(Hit::Edge(i, _)) | Some(Hit::Twist(i)) => Some(i), _ => None };
    let held = match e.drag { Some(Drag::Move { i, .. }) | Some(Drag::Resize { i, .. }) | Some(Drag::Twist { i, .. }) => Some(i), _ => None };
    let mut top: Option<(usize, Geo)> = None;
    for (i, g) in e.on(name) {
        let (pw, ph) = ((g.w * s).round().max(1.0) as u32, (g.h * s).round().max(1.0) as u32);
        if e.cache.get(i).and_then(|c| c.as_ref()).is_none_or(|c| c.0 != pw || c.1 != ph) {
            if let (Some(spec), Some(mut px)) = (spec_of(&e.items[i], g.w, g.h), Pixmap::new(pw, ph)) {
                crate::widgets::paint(ui.p, px.data_mut(), pw, ph, s, &spec, ctx);
                if let Some(slot) = e.cache.get_mut(i) { *slot = Some((pw, ph, px)); }
            }
        }
        let own = g.own();
        if let Some(Some((_, _, px))) = e.cache.get(i) {
            match g.turn() {
                // (laid over with the shell's own blend: tiny-skia's draw_pixmap took most of a frame)
                None => crate::draw::blit_over(&mut ui.pm, px, (own[0] * s).round() as i32, (own[1] * s).round() as i32, None),
                Some((cx, cy, a)) => ui.pm.draw_pixmap((own[0] * s).round() as i32, (own[1] * s).round() as i32, px.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_rotate_at(a, cx * s, cy * s), None),
            }
        }
        let sel = e.selected == Some(i);
        let hot = sel || hover_i == Some(i) || held == Some(i);
        ui.outline(own, g.turn(), if hot { c.accent } else { alpha(c.text, 0.3) }, if sel { 2.0 } else { 1.5 });
        zones.push(Zone { r: own, turn: g.turn(), hit: Hit::Item(i) });
        edge_zones(zones, i, &g);
        if hot && !sel { corners(ui, &g); }
        if sel { top = Some((i, g)); }
    }
    // the chosen one's handles over everything: its corners, and the round one that twists it
    if let Some((i, g)) = top {
        let own = g.own();
        zones.push(Zone { r: own, turn: g.turn(), hit: Hit::Item(i) });
        edge_zones(zones, i, &g);
        corners(ui, &g);
        let corner = turn_pt(own[0] + own[2], own[1], g.turn());
        let knob = turn_pt(own[0] + own[2] + 18.0, own[1] - 18.0, g.turn());
        ui.line(corner, knob, alpha(c.accent, 0.8), 1.5);
        let hov = e.hover == Some(Hit::Twist(i)) || matches!(e.drag, Some(Drag::Twist { .. }));
        ui.rect(knob.0 - 12.0, knob.1 - 12.0, 24.0, 24.0, 12.0, if hov { c.text } else { c.accent });
        ui.icon("rotate_right", knob.0, knob.1, 15.0, if hov { c.frame } else { c.on_accent }, false);
        zones.push(Zone { r: [own[0] + own[2] + 18.0 - 13.0, own[1] - 18.0 - 13.0, 26.0, 26.0], turn: g.turn(), hit: Hit::Twist(i) });
        // (its angle, while it's being twisted: upright, over its middle)
        if matches!(e.drag, Some(Drag::Twist { .. })) {
            let (cx, cy) = g.mid();
            let t = format!("{:.0}°", g.a);
            let tw = ui.w(&t, 13.0, 5) + 20.0;
            ui.rect(cx - tw / 2.0, cy - 15.0, tw, 30.0, 15.0, c.accent);
            ui.text_c(&t, cx, cy, 13.0, c.on_accent, 5);
        }
    }
}

/// a widget's edges and corners to hold (over its own zone)
fn edge_zones(zones: &mut Vec<Zone>, i: usize, g: &Geo) {
    let o = g.own();
    let t = 10f32.min(o[2] / 4.0).min(o[3] / 4.0).max(4.0);
    let cs = 18f32.min(o[2] / 3.0).min(o[3] / 3.0).max(6.0);
    let turn = g.turn();
    let mut z = |r: [f32; 4], e: u8| zones.push(Zone { r, turn, hit: Hit::Edge(i, e) });
    z([o[0] - t / 2.0, o[1] + cs / 2.0, t, o[3] - cs], 1);
    z([o[0] + o[2] - t / 2.0, o[1] + cs / 2.0, t, o[3] - cs], 4);
    z([o[0] + cs / 2.0, o[1] - t / 2.0, o[2] - cs, t], 2);
    z([o[0] + cs / 2.0, o[1] + o[3] - t / 2.0, o[2] - cs, t], 8);
    z([o[0] - cs / 2.0, o[1] - cs / 2.0, cs, cs], 1 | 2);
    z([o[0] + o[2] - cs / 2.0, o[1] - cs / 2.0, cs, cs], 4 | 2);
    z([o[0] - cs / 2.0, o[1] + o[3] - cs / 2.0, cs, cs], 1 | 8);
    z([o[0] + o[2] - cs / 2.0, o[1] + o[3] - cs / 2.0, cs, cs], 4 | 8);
}
/// the dots at its corners and the middles of its sides: where it's held to resize
fn corners(ui: &mut Ui, g: &Geo) {
    let o = g.own();
    let c = ui.c;
    for (fx, fy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.0), (0.5, 1.0), (0.0, 0.5), (1.0, 0.5)] {
        let (x, y) = turn_pt(o[0] + o[2] * fx, o[1] + o[3] * fy, g.turn());
        let r = if fx == 0.5 || fy == 0.5 { 3.5 } else { 5.0 };
        ui.rect(x - r - 1.5, y - r - 1.5, 2.0 * r + 3.0, 2.0 * r + 3.0, r + 1.5, c.frame);
        ui.rect(x - r, y - r, 2.0 * r, 2.0 * r, r, c.accent);
    }
}

/// the lock screen's password box: drag it where it goes
fn password(ui: &mut Ui, e: &Edit, name: &str, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    if e.pw_screen().as_deref() != Some(name) { return; }
    let Some((_, fx, fy)) = &e.pw else { return };
    let c = ui.c;
    let (bx, by) = (fx * lw - PW.0 / 2.0, fy * lh - PW.1 / 2.0);
    let on = matches!(e.drag, Some(Drag::Password(..))) || e.hover == Some(Hit::Password);
    ui.rect(bx, by, PW.0, PW.1, 16.0, alpha(c.frame, 0.85));
    ui.rect(bx + PW.0 / 2.0 - 32.0, by + 4.0, 64.0, 64.0, 32.0, c.high);
    ui.icon("person", bx + PW.0 / 2.0, by + 36.0, 30.0, c.sub, true);
    ui.rect(bx + 20.0, by + 78.0, PW.0 - 40.0, 40.0, 12.0, c.high);
    ui.icon("lock", bx + 42.0, by + 98.0, 17.0, c.accent, true);
    ui.text("Password: drag to move", bx + 62.0, by + 98.0, 12.5, c.sub, 0);
    ui.outline([bx, by, PW.0, PW.1], None, if on { c.accent } else { alpha(c.text, 0.3) }, 1.5);
    zones.push(Zone { r: [bx, by, PW.0, PW.1], turn: None, hit: Hit::Password });
}

/// a gap with end caps and its length
fn gap(ui: &mut Ui, h: bool, from: f32, to: f32, cross: f32) {
    let c = ui.c;
    let len = (to - from).abs();
    if len < 1.0 { return; }
    let (a, b) = (from.min(to), from.max(to));
    if h { ui.rect(a, cross - 1.0, len, 2.0, 0.0, c.accent); ui.rect(a, cross - 5.0, 2.0, 10.0, 0.0, c.accent); ui.rect(b - 2.0, cross - 5.0, 2.0, 10.0, 0.0, c.accent); }
    else { ui.rect(cross - 1.0, a, 2.0, len, 0.0, c.accent); ui.rect(cross - 5.0, a, 10.0, 2.0, 0.0, c.accent); ui.rect(cross - 5.0, b - 2.0, 10.0, 2.0, 0.0, c.accent); }
    if len > 30.0 {
        let t = format!("{} px", len.round());
        let tw = ui.w(&t, 11.0, 3) + 12.0;
        let (cx, cy) = if h { ((a + b) / 2.0, cross) } else { (cross, (a + b) / 2.0) };
        ui.rect(cx - tw / 2.0, cy - 11.0, tw, 22.0, 11.0, c.accent);
        ui.text_c(&t, cx, cy, 11.0, c.on_accent, 3);
    }
}

/// what a moving widget is lined up with, the equal gaps, and (Distances) how far it is from each edge
fn guides(ui: &mut Ui, e: &Edit, name: &str, lw: f32, lh: f32) {
    let c = ui.c;
    if e.guide_screen == name {
        for g in &e.guides { ui.rect(g[0], g[1], g[2].max(1.0), g[3].max(1.0), 0.0, c.accent); }
        for m in &e.measures { gap(ui, m.h, m.from, m.to, m.cross); }
    }
    if !e.distances() { return; }
    let r = match e.drag {
        Some(Drag::Move { i, .. }) if e.screen_of(i) == name => { let g = geo(&e.items[i], lw, lh); Some([g.x, g.y, g.bw, g.bh]) }
        Some(Drag::Card { kind, out: true, x, y, .. }) if e.guide_screen == name => { let (w, h) = wspec::default_size(kind, ""); Some([x, y, w, h]) }
        _ => None,
    };
    if let Some(r) = r {
        gap(ui, true, 0.0, r[0], r[1] + r[3] / 2.0);
        gap(ui, true, r[0] + r[2], lw, r[1] + r[3] / 2.0);
        gap(ui, false, 0.0, r[1], r[0] + r[2] / 2.0);
        gap(ui, false, r[1] + r[3], lh, r[0] + r[2] / 2.0);
    }
}

/// how tall a setting's row is
fn opt_height(e: &mut Edit, o: &Opt, v: &Value, cw: f32) -> f32 {
    match &o.ctl {
        Ctl::Toggle(_) => 28.0,
        Ctl::Header => 26.0,
        Ctl::Dropdown(..) | Ctl::Font | Ctl::Choice(..) | Ctl::Text(_) => 20.0 + 34.0,
        Ctl::Slider { .. } => 20.0 + 30.0,
        Ctl::Colour => 20.0 + 30.0 + 6.0 + 30.0,
        Ctl::File => {
            let n = e.recent_list().len();
            let th = (cw - 18.0) / 4.0 * 0.7;
            let _ = v;
            20.0 + 34.0 + 6.0 + 16.0 + if n > 0 { 6.0 + 16.0 + 6.0 + n.div_ceil(4) as f32 * (th + 6.0) } else { 6.0 } + 34.0
        }
    }
}

/// a setting's number as it's shown
fn slider_text(key: &str, v: f64) -> String {
    match key {
        "opacity" | "bgOpacity" | "blurStrength" => format!("{:.0} %", v * 100.0),
        "rotation" => format!("{v:.0}°"),
        "lyricsOffset" => format!("{v:+.1} s"),
        "radius" if v < 0.0 => "Auto".into(),
        "radius" | "lineThickness" | "shadowDistance" => format!("{v:.0} px"),
        _ => format!("{v:.0}"),
    }
}

/// one setting drawn at (x, y), cw wide
#[allow(clippy::too_many_arguments)]
fn opt_row(ui: &mut Ui, e: &mut Edit, k: usize, o: &Opt, v: &Value, x: f32, y: f32, cw: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let typing = e.field.as_ref().filter(|f| f.k == k).map(|f| (f.kind, f.buf.clone()));
    match &o.ctl {
        Ctl::Toggle(_) => {
            let on = v.as_bool().unwrap_or(false);
            let t = ui.fit(&o.label, 12.5, 0, cw - 56.0);
            ui.text(&t, x, y + 14.0, 12.5, c.text, 0);
            let (tx, ty) = (x + cw - 44.0, y + 2.0);
            ui.rect(tx, ty, 44.0, 24.0, 12.0, if on { c.accent } else { c.control });
            ui.rect(if on { tx + 23.0 } else { tx + 3.0 }, ty + 3.0, 18.0, 18.0, 9.0, if on { c.on_accent } else { c.sub });
            zones.push(Zone { r: [x, y, cw, 28.0], turn: None, hit: Hit::Toggle(k) });
            return;
        }
        Ctl::Header => { ui.text(&o.label, x, y + 16.0, 12.5, c.accent, 5); return; }
        _ => {}
    }
    let t = ui.fit(&o.label, 11.0, 0, cw);
    ui.text(&t, x, y + 8.0, 11.0, c.sub, 0);
    let y = y + 20.0;
    match &o.ctl {
        Ctl::Dropdown(_, list) => {
            let cur = val_str(v);
            let label = list.iter().find(|(a, _)| *a == cur).map(|(_, b)| b.clone()).unwrap_or(cur);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            ui.rect(x, y, cw, 34.0, 9.0, if open || hov == Some(Hit::Drop(k)) { c.control } else { c.high });
            let t = ui.fit(&label, 12.5, 0, cw - 44.0);
            ui.text(&t, x + 12.0, y + 17.0, 12.5, c.text, 0);
            ui.icon("expand_more", x + cw - 18.0, y + 17.0, 18.0, c.sub, false);
            zones.push(Zone { r: [x, y, cw, 34.0], turn: None, hit: Hit::Drop(k) });
        }
        Ctl::Font => {
            let cur = val_str(v);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            ui.rect(x, y, cw, 34.0, 9.0, if open || hov == Some(Hit::Drop(k)) { c.control } else { c.high });
            let t = ui.fit(if cur.is_empty() { "The look's own" } else { &cur }, 12.5, 0, cw - 44.0);
            ui.text(&t, x + 12.0, y + 17.0, 12.5, c.text, 0);
            ui.icon("expand_more", x + cw - 18.0, y + 17.0, 18.0, c.sub, false);
            zones.push(Zone { r: [x, y, cw, 34.0], turn: None, hit: Hit::Drop(k) });
        }
        Ctl::Choice(_, list) => {
            let cur = val_str(v);
            let names: Vec<String> = list.iter().map(|(_, b)| b.clone()).collect();
            ui.segmented(zones, x, y, cw, 34.0, &names, list.iter().position(|(a, _)| *a == cur), |j| hov == Some(Hit::Choice(k, j)), |j| Hit::Choice(k, j));
        }
        Ctl::Slider { from, to, .. } => {
            let val = num(v);
            for (bx, ic, hit) in [(x, "remove", Hit::Less(k)), (x + cw - 58.0 - 26.0, "add", Hit::More(k))] {
                ui.rect(bx, y + 2.0, 26.0, 26.0, 13.0, if hov == Some(hit) { c.control } else { c.high });
                ui.icon(ic, bx + 13.0, y + 15.0, 15.0, c.text, false);
                zones.push(Zone { r: [bx, y + 2.0, 26.0, 26.0], turn: None, hit });
            }
            let (tx, tl) = (x + 26.0 + 14.0, cw - 58.0 - 26.0 - 14.0 - 26.0 - 14.0);
            let f = (((val.max(*from)) - from) / (to - from).max(1e-9)).clamp(0.0, 1.0) as f32;
            ui.rect(tx, y + 13.0, tl, 4.0, 2.0, c.control);
            ui.rect(tx, y + 13.0, tl * f, 4.0, 2.0, c.accent);
            let held = matches!(e.drag, Some(Drag::Slide { k: kk, .. }) if kk == k) || hov == Some(Hit::Slide(k));
            let r = if held { 9.0 } else { 7.0 };
            ui.rect(tx + tl * f - r, y + 15.0 - r, 2.0 * r, 2.0 * r, r, c.accent);
            zones.push(Zone { r: [tx, y, tl, 30.0], turn: None, hit: Hit::Slide(k) });
            let t = slider_text(&o.key, val);
            let tw = ui.w(&t, 12.0, 3);
            ui.text(&t, x + cw - tw, y + 15.0, 12.0, c.text, 3);
        }
        Ctl::Colour => {
            let cur = val_str(v);
            for (j, (id, _)) in wspec::COLOURS.iter().enumerate() {
                let sx = x + j as f32 * 36.0;
                let on = cur == *id;
                let col = if id.is_empty() { c.high } else { crate::faces::opt_col(ui.p, &serde_json::json!({ "c": id }), "c", c.text) };
                ui.rect(sx, y, 30.0, 30.0, 15.0, if on { c.accent } else { c.hair });
                let inset = if on { 3.0 } else { 1.0 };
                ui.rect(sx + inset, y + inset, 30.0 - 2.0 * inset, 30.0 - 2.0 * inset, 15.0 - inset, col);
                if id.is_empty() { ui.icon("format_color_reset", sx + 15.0, y + 15.0, 16.0, c.sub, false); }
                zones.push(Zone { r: [sx, y, 30.0, 30.0], turn: None, hit: Hit::Colour(k, j) });
            }
            let fy = y + 36.0;
            let (active, text) = match &typing { Some((FieldKind::Hex, b)) => (true, b.clone()), _ => (false, if cur.starts_with('#') { cur.clone() } else { String::new() }) };
            ui.field(x, fy, 130.0, 30.0, &text, "#rrggbb", active);
            // (any colour typed in: shown beside the box)
            if cur.starts_with('#') { let col = crate::faces::opt_col(ui.p, &serde_json::json!({ "c": cur }), "c", c.text); ui.rect(x + 138.0, fy + 3.0, 24.0, 24.0, 12.0, c.hair); ui.rect(x + 139.0, fy + 4.0, 22.0, 22.0, 11.0, col); }
            zones.push(Zone { r: [x, fy, 130.0, 30.0], turn: None, hit: Hit::Field(k) });
        }
        Ctl::Text(_) => {
            let (active, text) = match &typing { Some((_, b)) => (true, b.clone()), None => (false, val_str(v)) };
            ui.field(x, y, cw, 34.0, &text, "Type, then Enter", active);
            zones.push(Zone { r: [x, y, cw, 34.0], turn: None, hit: Hit::Field(k) });
        }
        Ctl::File => {
            let cur = val_str(v);
            let bw = ui.button(zones, x, y, 34.0, "Choose…", "folder_open", true, false, Hit::FileChoose(k));
            if !cur.is_empty() { ui.button(zones, x + bw + 6.0, y, 34.0, "Clear", "", false, hov == Some(Hit::FileClear(k)), Hit::FileClear(k)); }
            let home = std::env::var("HOME").unwrap_or_default();
            let said = if cur.is_empty() { "No picture yet".to_string() } else { cur.replacen(&home, "~", 1) };
            let t = ui.fit(&said, 10.5, 0, cw);
            let mut yy = y + 34.0 + 6.0;
            ui.text(&t, x, yy + 8.0, 10.5, c.sub, 0);
            yy += 16.0 + 6.0;
            let recent = e.recent_list().clone();
            if !recent.is_empty() {
                ui.text("Recent pictures", x, yy + 8.0, 10.5, c.sub, 0);
                yy += 16.0 + 6.0;
                let tw = (cw - 18.0) / 4.0;
                let th = tw * 0.7;
                let (pw, ph) = ((tw * ui.s).round() as u32, (th * ui.s).round() as u32);
                let mut loaded = 0;
                for (j, f) in recent.iter().enumerate() {
                    let (tx, ty) = (x + (j % 4) as f32 * (tw + 6.0), yy + (j / 4) as f32 * (th + 6.0));
                    let on = cur == *f;
                    ui.rect(tx, ty, tw, th, 8.0, if on { c.accent } else { c.high });
                    // (a couple read each time it's drawn: twelve big pictures at once held the editor up)
                    if !e.thumbs.contains_key(f) {
                        if loaded < 2 { loaded += 1; let px = crate::wall::render(&std::path::PathBuf::from(f), pw, ph).and_then(|d| Pixmap::from_vec(d, tiny_skia::IntSize::from_wh(pw, ph)?)); e.thumbs.insert(f.clone(), px); }
                        else { e.more = true; }
                    }
                    if let Some(Some(px)) = e.thumbs.get(f) {
                        let inset = if on { 3.0 } else { 0.0 };
                        let (dx, dy) = (((tx - ui.ox) * ui.s).round() as i32, ((ty - ui.oy) * ui.s).round() as i32);
                        let k = (inset * ui.s).round() as i32;
                        crate::draw::blit_over(&mut ui.pm, px, dx, dy, Some((dx + k, dy + k, dx + pw as i32 - k, dy + ph as i32 - k)));
                    }
                    zones.push(Zone { r: [tx, ty, tw, th], turn: None, hit: Hit::Recent(k, j) });
                }
                yy += recent.len().div_ceil(4) as f32 * (th + 6.0);
            }
            let (active, text) = match &typing { Some((FieldKind::Path, b)) => (true, b.clone()), _ => (false, String::new()) };
            ui.field(x, yy, cw, 34.0, &text, "…or type a path, then Enter", active);
            zones.push(Zone { r: [x, yy, cw, 34.0], turn: None, hit: Hit::Field(k) });
        }
        Ctl::Toggle(_) | Ctl::Header => {}
    }
}

/// the chosen widget's little bar (its name, its look, a quarter turn, its settings, remove) and
/// its settings: together above it when they fit (clear of the toolbar), else under it, else
/// beside it, else on the roomier of above and under (the settings scroll). Kept on the screen.
fn chosen(ui: &mut Ui, e: &mut Edit, name: &str, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    let Some(i) = e.selected else { return };
    if !matches!(e.drag, None | Some(Drag::Slide { .. })) || e.screen_of(i) != name || i >= e.items.len() { return; }
    let c = ui.c;
    let g = geo(&e.items[i], lw, lh);
    let kind = e.items[i]["type"].as_str().unwrap_or("").to_string();
    let face = wspec::face_id(&kind, e.items[i]["face"].as_str().unwrap_or(""));
    let looks = wspec::faces(&kind);
    let tname = wspec::type_name(&kind).0;
    let name_w = ui.w(tname, 12.5, 5) + 16.0;
    let look_w = if looks.len() > 1 { 182.0 } else { 0.0 };
    let pic_w = if kind == "image" { ui.w("Picture…", 12.0, 5) + 16.0 + 24.0 + 2.0 } else { 0.0 };
    let bar_w = 6.0 + name_w + look_w + pic_w + 34.0 + 34.0 + 9.0 + 32.0 + 6.0;
    let bar_h = 40.0;
    // its settings: each one's height
    let opts = if e.opts_open { e.options(i) } else { Vec::new() };
    let panel_w = 360f32.min(lw - 24.0);
    let cw = panel_w - 24.0;
    let rows: Vec<(Opt, Value, f32)> = opts.into_iter().map(|o| { let v = e.value(i, &o); let h = opt_height(e, &o, &v, cw); (o, v, h) }).collect();
    let shown = e.opts_open && !rows.is_empty();
    let content: f32 = rows.iter().map(|r| r.2).sum::<f32>() + 10.0 * rows.len().saturating_sub(1) as f32;
    let want = content + 24.0;
    let (gap_, top_limit, bottom_limit) = (14.0, 104.0, lh - 20.0);
    let need = bar_h + if shown { 8.0 + want.min(240.0) } else { 0.0 };
    let full = bar_h + if shown { 8.0 + want } else { 0.0 };
    let (room_up, room_down) = (g.y - gap_ - top_limit, bottom_limit - (g.y + g.bh) - gap_);
    let side_w = bar_w.max(if shown { panel_w } else { 0.0 });
    let (room_right, room_left) = (lw - 12.0 - (g.x + g.bw) - gap_, g.x - gap_ - 12.0);
    let side_fits = bottom_limit - top_limit >= full;
    let dock = if room_up >= full { 'u' } else if room_down >= full { 'd' } else if side_fits && room_right >= side_w { 'r' } else if side_fits && room_left >= side_w { 'l' }
        else if room_up >= need { 'u' } else if room_down >= need { 'd' } else if room_right >= side_w { 'r' } else if room_left >= side_w { 'l' } else if room_up >= room_down { 'u' } else { 'd' };
    let room = match dock { 'u' => room_up, 'd' => room_down, _ => bottom_limit - top_limit };
    let panel_h = want.min(160.0).max(want.min(room - bar_h - 8.0));
    let clamp_x = |lx: f32, w: f32| (g.x + lx).clamp(12.0, (lw - 12.0 - w).max(12.0));
    let bar_x = match dock { 'r' => g.x + g.bw + gap_, 'l' => g.x - gap_ - bar_w, _ => clamp_x((g.bw - bar_w) / 2.0, bar_w) };
    let panel_x = match dock { 'r' => g.x + g.bw + gap_, 'l' => g.x - gap_ - panel_w, _ => clamp_x((g.bw - panel_w) / 2.0, panel_w) };
    // (above, the bar keeps clear of the twist handle off the top-right corner)
    let over_twist = bar_x + bar_w > g.x + g.bw / 2.0 + g.w / 2.0 - 10.0;
    let side_top = g.y.clamp(top_limit, (bottom_limit - bar_h - if shown { 8.0 + panel_h } else { 0.0 }).max(top_limit));
    let bar_y = match dock { 'u' => g.y - if over_twist { 40.0 } else { gap_ } - bar_h, 'd' => g.y + g.bh + gap_, _ => side_top };
    let panel_y = if dock == 'u' { bar_y - 8.0 - panel_h } else { bar_y + bar_h + 8.0 };

    // the bar
    ui.panel(bar_x, bar_y, bar_w, bar_h, 12.0);
    zones.push(Zone { r: [bar_x, bar_y, bar_w, bar_h], turn: None, hit: Hit::Bar });
    let mid = bar_y + bar_h / 2.0;
    let mut x = bar_x + 6.0;
    ui.text(tname, x + 10.0, mid, 12.5, c.text, 5);
    x += name_w;
    if looks.len() > 1 {
        let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Look(i));
        ui.rect(x, bar_y + 4.0, 180.0, 32.0, 9.0, if open || e.hover == Some(Hit::Look(i)) { c.control } else { c.high });
        let label = looks.iter().find(|l| l.0 == face).map_or("Default", |l| l.1);
        let t = ui.fit(label, 12.5, 0, 180.0 - 44.0);
        ui.text(&t, x + 12.0, mid, 12.5, c.text, 0);
        ui.icon("expand_more", x + 180.0 - 18.0, mid, 18.0, c.sub, false);
        zones.push(Zone { r: [x, bar_y + 4.0, 180.0, 32.0], turn: None, hit: Hit::Look(i) });
        x += 182.0;
    }
    if kind == "image" {
        let w = pic_w - 2.0;
        ui.rect(x, bar_y + 4.0, w, 32.0, 9.0, if e.hover == Some(Hit::Picture(i)) { c.control } else { c.cont });
        ui.icon("add_photo_alternate", x + 8.0 + 9.0, mid, 18.0, c.on_cont, false);
        ui.text("Picture…", x + 8.0 + 22.0, mid, 12.0, c.on_cont, 5);
        zones.push(Zone { r: [x, bar_y + 4.0, w, 32.0], turn: None, hit: Hit::Picture(i) });
        x += pic_w;
    }
    for (ic, hit, on) in [("rotate_right", Hit::Turn(i), false), ("tune", Hit::Tune, e.opts_open)] {
        if on { ui.rect(x, bar_y + 4.0, 32.0, 32.0, 9.0, c.cont); } else if e.hover == Some(hit) { ui.rect(x, bar_y + 4.0, 32.0, 32.0, 9.0, c.high); }
        ui.icon(ic, x + 16.0, mid, 19.0, if on { c.on_cont } else { c.text }, false);
        zones.push(Zone { r: [x, bar_y + 4.0, 32.0, 32.0], turn: None, hit });
        x += 34.0;
    }
    ui.rect(x + 3.0, mid - 11.0, 1.0, 22.0, 0.0, c.hair);
    x += 9.0;
    if e.hover == Some(Hit::Remove(i)) { ui.rect(x, bar_y + 4.0, 32.0, 32.0, 9.0, alpha(c.danger, 0.2)); }
    ui.icon("delete", x + 16.0, mid, 19.0, c.danger, false);
    zones.push(Zone { r: [x, bar_y + 4.0, 32.0, 32.0], turn: None, hit: Hit::Remove(i) });

    // its settings
    if !shown { e.opt_room = 0.0; return; }
    ui.panel(panel_x, panel_y, panel_w, panel_h, 16.0);
    zones.push(Zone { r: [panel_x, panel_y, panel_w, panel_h], turn: None, hit: Hit::Panel });
    let win = [panel_x + 12.0, panel_y + 12.0, cw, panel_h - 24.0];
    e.opt_room = (content - win[3]).max(0.0);
    e.opt_scroll = e.opt_scroll.clamp(0.0, e.opt_room);
    let scroll = e.opt_scroll;
    ui.sub(win, zones, |u, z| {
        let mut y = win[1] - scroll;
        for (k, (o, v, h)) in rows.iter().enumerate() {
            if y + h >= win[1] && y <= win[1] + win[3] { opt_row(u, e, k, o, v, win[0], y, cw, z); }
            y += h + 10.0;
        }
    });
    // (more than fits: a thin bar says where you are)
    if e.opt_room > 0.0 {
        let th = (win[3] * win[3] / content).max(24.0);
        let ty = win[1] + (win[3] - th) * scroll / e.opt_room;
        ui.rect(panel_x + panel_w - 7.0, ty, 3.0, th, 1.5, alpha(c.text, 0.25));
    }
}

/// the bar at the top: Desktop / Lock screen, the screen, Add widget, Presets, Grid, Distances, Reset, Done
fn toolbar(ui: &mut Ui, e: &mut Edit, name: &str, lw: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let snap = e.snap();
    let armed = e.reset_armed.is_some_and(|t| t.elapsed().as_secs() < 4);
    let has_presets = !e.presets().is_empty();
    // (name, icon, lit, hit); "": the two-way switch, "#": the grid's size
    let mut parts: Vec<(String, &str, bool, Hit)> = vec![(String::new(), "", false, Hit::Tool)];
    if e.screens.len() > 1 { parts.push((name.to_string(), "monitor", false, Hit::Screen)); }
    parts.push(("Add widget".into(), "add", e.adding, Hit::Add));
    if has_presets { parts.push(("Presets".into(), "auto_awesome_mosaic", e.presets_open, Hit::Presets)); }
    parts.push(("Grid".into(), if snap { "grid_on" } else { "grid_off" }, snap, Hit::Grid));
    if snap { parts.push(("#".into(), "", false, Hit::GridSize)); }
    parts.push(("Distances".into(), "straighten", e.distances(), Hit::Distances));
    parts.push((if armed { "Sure?" } else { "Reset" }.into(), "restart_alt", armed, Hit::Reset));
    parts.push(("Done".into(), "check", true, Hit::Done));
    let lead = 22.0 + 8.0 + ui.w("Editing", 13.0, 5) + 12.0;
    // (too wide for a narrow screen: the buttons keep only their icons)
    let width = |ui: &mut Ui, short: bool| -> f32 {
        let mut t = lead;
        for (label, icon, _, _) in &parts {
            t += 8.0 + if label.is_empty() { 240.0 } else if label == "#" { 104.0 } else if short && !icon.is_empty() && label != "Done" { 42.0 } else { 24.0 + if icon.is_empty() { 0.0 } else { 24.0 } + ui.w(label, 12.5, 5) };
        }
        t + 16.0
    };
    let short = width(ui, false) > lw - 32.0;
    let total = width(ui, short);
    let (bx, by) = ((lw - total) / 2.0, 18.0);
    ui.panel(bx, by, total, 52.0, 16.0);
    zones.push(Zone { r: [bx, by, total, 52.0], turn: None, hit: Hit::Tool });
    let mid = by + 26.0;
    ui.icon("dashboard_customize", bx + 8.0 + 11.0, mid, 22.0, c.accent, false);
    ui.text("Editing", bx + 8.0 + 30.0, mid, 13.0, c.text, 5);
    let mut x = bx + 8.0 + lead;
    for (label, icon, lit, hit) in &parts {
        if label.is_empty() {
            ui.segmented(zones, x, by + 7.0, 240.0, 38.0, &["Desktop".to_string(), "Lock screen".to_string()], Some(e.lock as usize), |j| hov == Some(Hit::Mode(j == 1)), |j| Hit::Mode(j == 1));
            x += 248.0;
        } else if label == "#" {
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Grid);
            ui.rect(x, by + 7.0, 104.0, 38.0, 10.0, if open || hov == Some(Hit::GridSize) { c.control } else { c.high });
            ui.text(&format!("{} px", e.grid() as i32), x + 12.0, mid, 12.5, c.text, 0);
            ui.icon("expand_more", x + 104.0 - 18.0, mid, 18.0, c.sub, false);
            zones.push(Zone { r: [x, by + 7.0, 104.0, 38.0], turn: None, hit: Hit::GridSize });
            x += 112.0;
        } else {
            x += ui.button(zones, x, by + 7.0, 38.0, if short && label != "Done" { "" } else { label }, icon, *lit, hov == Some(*hit), *hit) + 8.0;
        }
    }
    // what to do, under it
    let none = e.on(name).is_empty();
    let hint = if none { "Nothing here yet: Add widget" } else if lw < 1500.0 { "Drag to move  ·  an edge or corner to resize  ·  the round handle turns it  ·  Esc when done" }
        else { "Drag to move (it lines up with the middle and the other widgets; Ctrl: freely)  ·  an edge or corner to resize  ·  the round handle turns it  ·  Esc when done" };
    let hw = ui.w(hint, 11.5, 0);
    ui.text(hint, (lw - hw) / 2.0 + 1.0, by + 52.0 + 17.0, 11.5, crate::draw::c(0, 0, 0, 110), 0);
    ui.text(hint, (lw - hw) / 2.0, by + 52.0 + 16.0, 11.5, crate::draw::c(255, 255, 255, 255), 0);
}

/// adding: every kind as a preview card along the bottom, by category. A click adds it near the
/// middle; dragged out onto the screen it lands where you let go.
fn add_strip(ui: &mut Ui, e: &mut Edit, ctx: &crate::widgets::Ctx, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let cats = e.cats();
    let cards = e.cards();
    let cards_w = cards.len() as f32 * 158.0 - 8.0;
    let cats_w = (cats.len() as f32 * 104.0).min(620.0);
    let sw = (lw - 60.0).min(cats_w.max(cards_w) + 24.0);
    let (sx, sy) = ((lw - sw) / 2.0, lh - 28.0 - 214.0);
    ui.panel(sx, sy, sw, 214.0, 18.0);
    zones.push(Zone { r: [sx, sy, sw, 214.0], turn: None, hit: Hit::Strip });
    let names: Vec<String> = cats.iter().map(|k| wspec::CATEGORIES[*k].1.to_string()).collect();
    ui.segmented(zones, sx + 12.0, sy + 12.0, (sw - 24.0).min(cats_w), 34.0, &names, cats.iter().position(|k| *k == e.cat), |j| cats.get(j).is_some_and(|k| hov == Some(Hit::Cat(*k))), |j| Hit::Cat(cats.get(j).copied().unwrap_or(0)));
    let win = [sx + 12.0, sy + 56.0, sw - 24.0, 146.0];
    e.strip_scroll = e.strip_scroll.clamp(0.0, (cards_w - win[2]).max(0.0));
    let scroll = e.strip_scroll;
    let s = ui.s;
    for k in &cards { if !e.previews.contains_key(k.id) { if let Some(px) = preview(ui.p, k.id, s, ctx, Some((134.0, 100.0))) { e.previews.insert(k.id.to_string(), px); } } }
    let held = match e.drag { Some(Drag::Card { kind, .. }) => Some(kind), _ => None };
    ui.sub(win, zones, |u, z| {
        for (j, k) in cards.iter().enumerate() {
            let cx = win[0] - scroll + j as f32 * 158.0;
            if cx + 150.0 < win[0] || cx > win[0] + win[2] { continue; }
            u.rect(cx, win[1], 150.0, 146.0, 12.0, if hov == Some(Hit::Card(j)) || held == Some(k.id) { c.control } else { c.high });
            if let Some(px) = e.previews.get(k.id) {
                let (pw, ph) = (px.width() as f32 / u.s, px.height() as f32 / u.s);
                let (px0, py0) = (cx + 8.0 + (134.0 - pw) / 2.0, win[1] + 8.0 + (100.0 - ph) / 2.0);
                crate::draw::blit_over(&mut u.pm, px, ((px0 - u.ox) * u.s).round() as i32, ((py0 - u.oy) * u.s).round() as i32, None);
            }
            let nw = u.w(k.name, 12.0, 5);
            let x0 = cx + (150.0 - (22.0 + nw)) / 2.0;
            u.icon(k.icon, x0 + 8.0, win[1] + 146.0 - 18.0, 16.0, c.accent, false);
            u.text(k.name, x0 + 22.0, win[1] + 146.0 - 18.0, 12.0, c.text, 5);
            z.push(Zone { r: [cx, win[1], 150.0, 146.0], turn: None, hit: Hit::Card(j) });
        }
    });
}

/// presets: ready-made arrangements, in place of this screen's widgets
fn preset_strip(ui: &mut Ui, e: &mut Edit, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let list = e.presets();
    if list.is_empty() { return; }
    let sw = list.len() as f32 * 158.0 - 8.0 + 24.0;
    let (sx, sy) = ((lw - sw) / 2.0, lh - 28.0 - 132.0);
    ui.panel(sx, sy, sw, 132.0, 18.0);
    zones.push(Zone { r: [sx, sy, sw, 132.0], turn: None, hit: Hit::Strip });
    for (j, pi) in list.iter().enumerate() {
        let (_, pname, icon, items) = wspec::PRESETS[*pi];
        let (cx, cy) = (sx + 12.0 + j as f32 * 158.0, sy + 12.0);
        ui.rect(cx, cy, 150.0, 108.0, 12.0, if e.hover == Some(Hit::Preset(*pi)) { c.control } else { c.high });
        ui.rect(cx + 53.0, cy + 10.0, 44.0, 44.0, 22.0, c.cont);
        ui.icon(icon, cx + 75.0, cy + 32.0, 22.0, c.on_cont, false);
        ui.text_c(pname, cx + 75.0, cy + 70.0, 12.0, c.text, 5);
        ui.text_c(&format!("{} widgets", items.len()), cx + 75.0, cy + 88.0, 11.0, c.sub, 0);
        zones.push(Zone { r: [cx, cy, 150.0, 108.0], turn: None, hit: Hit::Preset(*pi) });
    }
}

/// an open list (a look, a setting's choices, the fonts, the grid's size): under what it hangs
/// from, or over it where there's no room; long ones scroll and narrow as you type
fn drop_list(ui: &mut Ui, e: &mut Edit, name: &str, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    if e.drop.as_ref().is_none_or(|d| d.screen != name) { return; }
    let c = ui.c;
    let items = e.drop_items();
    let Some(d) = &e.drop else { return };
    let (at, filter, what) = (d.at, d.filter.clone(), d.what.clone());
    let cur = match &what {
        DropWhat::Look(i) => e.items.get(*i).map(|it| wspec::face_id(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or("")).to_string()).unwrap_or_default(),
        DropWhat::Grid => format!("{}", e.grid() as i32),
        DropWhat::Opt(k) => e.selected.and_then(|i| e.options(i).get(*k).map(|o| val_str(&e.value(i, o)))).unwrap_or_default(),
    };
    let searching = items.len() > 12 || !filter.is_empty();
    let head = if searching { 34.0 } else { 0.0 };
    let rows = items.len().clamp(1, 9) as f32;
    let hgt = 12.0 + head + rows * 34.0;
    let widest = if items.len() > 40 { 240.0 } else { items.iter().map(|(_, n)| ui.w(n, 12.5, 0)).fold(0.0, f32::max) + 60.0 };
    let w = at[2].max(widest).clamp(140.0, 380.0);
    let x = at[0].clamp(8.0, (lw - w - 8.0).max(8.0));
    let mut y = at[1] + at[3] + 4.0;
    if y + hgt > lh - 8.0 { y = (at[1] - 4.0 - hgt).max(8.0); }
    ui.panel(x, y, w, hgt, 14.0);
    zones.push(Zone { r: [x, y, w, hgt], turn: None, hit: Hit::DropList });
    if searching {
        ui.icon("search", x + 20.0, y + 6.0 + 17.0, 16.0, c.sub, false);
        if filter.is_empty() { ui.text("Type to search", x + 34.0, y + 6.0 + 17.0, 12.0, alpha(c.sub, 0.8), 0); } else { ui.text(&format!("{filter}|"), x + 34.0, y + 6.0 + 17.0, 12.0, c.text, 0); }
    }
    let win = [x + 6.0, y + 6.0 + head, w - 12.0, rows * 34.0];
    e.drop_room = (items.len() as f32 * 34.0 - win[3]).max(0.0);
    let room = e.drop_room;
    let scroll = match &mut e.drop { Some(d) => { d.scroll = d.scroll.clamp(0.0, room); d.scroll } None => 0.0 };
    if items.is_empty() { ui.text("Nothing by that name", win[0] + 10.0, win[1] + 17.0, 12.0, c.sub, 0); return; }
    let hov = e.hover;
    ui.sub(win, zones, |u, z| {
        for (j, (v, n)) in items.iter().enumerate() {
            let ry = win[1] - scroll + j as f32 * 34.0;
            if ry + 34.0 < win[1] || ry > win[1] + win[3] { continue; }
            let on = *v == cur;
            if hov == Some(Hit::DropItem(j)) { u.rect(win[0], ry + 1.0, win[2], 32.0, 9.0, c.high); }
            let t = u.fit(n, 12.5, if on { 5 } else { 0 }, win[2] - 44.0);
            u.text(&t, win[0] + 10.0, ry + 17.0, 12.5, if on { c.accent } else { c.text }, if on { 5 } else { 0 });
            if on { u.icon("check", win[0] + win[2] - 16.0, ry + 17.0, 16.0, c.accent, false); }
            z.push(Zone { r: [win[0], ry, win[2], 34.0], turn: None, hit: Hit::DropItem(j) });
        }
    });
    if room > 0.0 {
        let th = (win[3] * win[3] / (items.len() as f32 * 34.0)).max(20.0);
        ui.rect(x + w - 5.0, win[1] + (win[3] - th) * scroll / room, 3.0, th, 1.5, alpha(c.text, 0.25));
    }
}
