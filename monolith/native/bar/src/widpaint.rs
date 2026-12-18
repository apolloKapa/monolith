//! The widget editor drawn (widedit.rs is what it knows and does): a screen's widgets where they
//! sit (turned ones turned), their frames and handles, the lines a moving one catches on, the
//! chosen one's little bar and settings, the toolbar, the strips to add from, an open list.

use serde_json::Value;
use tiny_skia::{Color, FilterQuality, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::{lerp, mid, Motion, Painter, ENTER, EXIT, OUT_CUBIC, STANDARD};
use crate::widedit::{geo, spec_of, Drag, DropWhat, Edit, FieldKind, Geo, Hit, Zone, PW};
use crate::wspec::{self, Ctl, Opt};

#[derive(Clone, Copy)]
struct Pal { accent: Color, on_accent: Color, text: Color, sub: Color, frame: Color, high: Color, control: Color, danger: Color, hair: Color, cont: Color, on_cont: Color }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a name for what's pressed there (its moving values are kept under it)
fn hid(h: &Hit) -> usize { use std::hash::{Hash, Hasher}; let mut s = std::collections::hash_map::DefaultHasher::new(); h.hash(&mut s); s.finish() as usize }

/// a box whose outline waves (the shell's WavyFrame): whole waves along each side, so they meet
/// at the corners
fn wavy_box(x: f32, y: f32, w: f32, h: f32, amp: f32, wl: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let side = |pb: &mut PathBuilder, x0: f32, y0: f32, dx: f32, dy: f32, len: f32, first: bool| {
        let waves = (len / wl).round().max(1.0);
        let n = (len / 3.0).ceil().max(2.0) as usize;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let off = (t * waves * std::f32::consts::TAU).sin() * amp.min(len / 10.0);
            let (px, py) = (x0 + dx * len * t - dy * off, y0 + dy * len * t + dx * off);
            if first && i == 0 { pb.move_to(px, py); } else { pb.line_to(px, py); }
        }
    };
    side(&mut pb, x, y, 1.0, 0.0, w, true);
    side(&mut pb, x + w, y, 0.0, 1.0, h, false);
    side(&mut pb, x + w, y + h, -1.0, 0.0, w, false);
    side(&mut pb, x, y + h, 0.0, -1.0, h, false);
    pb.close();
    pb.finish()
}

/// drawing in logical px on a pixmap whose top-left is (ox, oy) of the screen. `m`: what's on its
/// way somewhere (a hover's tint, a switch's knob); `salt`: whose they are (the chosen widget)
/// `back`: a panel's own box with its shadow, kept from the last time it was drawn (five big boxes
/// blended were most of a wide strip's drawing)
struct Ui<'a, 'b> { p: &'a mut Painter, pm: PixmapMut<'b>, s: f32, ox: f32, oy: f32, c: Pal, m: &'a mut Motion, salt: usize, back: Option<&'a mut Back> }
type Back = Option<([u32; 5], Vec<u8>)>;

impl Ui<'_, '_> {
    /// how much the pointer's on something (0..1), on its way there
    fn hov(&mut self, hit: Hit, on: bool) -> f32 { self.m.to(mid("hov", hid(&hit) ^ self.salt.wrapping_mul(0x9E37)), on as u8 as f32, 160.0, OUT_CUBIC) }
    /// a value of this panel's on its way to `goal`
    fn tw(&mut self, kind: &str, i: usize, goal: f32, ms: f32, curve: [f32; 4]) -> f32 { self.m.to(mid(kind, i ^ self.salt.wrapping_mul(0x9E37)), goal, ms, curve) }
    /// an icon turned about its middle (a list's arrow turning over)
    #[allow(clippy::too_many_arguments)]
    fn icon_turn(&mut self, name: &str, cx: f32, cy: f32, px: f32, col: Color, deg: f32) {
        crate::prefs::glyph_turn(self.p, &mut self.pm, name, cx - self.ox, cy - self.oy, px, col, self.s, false, deg, 1.0);
    }
    /// a box that opens a list: what's chosen and an arrow that turns over while it's open
    #[allow(clippy::too_many_arguments)]
    fn drop_field(&mut self, zones: &mut Vec<Zone>, x: f32, y: f32, w: f32, h: f32, r: f32, label: &str, open: bool, hover: bool, hit: Hit) {
        let c = self.c;
        let k = self.hov(hit, open || hover);
        self.rect(x, y, w, h, r, lerp(c.high, c.control, k));
        let t = self.fit(label, 12.5, 0, w - 44.0);
        self.text(&t, x + 12.0, y + h / 2.0, 12.5, c.text, 0);
        let rot = self.tw("arrow", hid(&hit), if open { 180.0 } else { 0.0 }, 160.0, OUT_CUBIC);
        self.icon_turn("expand_more", x + w - 18.0, y + h / 2.0, 18.0, c.sub, rot);
        zones.push(Zone { r: [x, y, w, h], turn: None, hit });
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        if w <= 0.0 || h <= 0.0 { return; }
        Painter::pill(&mut self.pm, (x - self.ox) * self.s, (y - self.oy) * self.s, w * self.s, h * self.s, r * self.s, col);
    }
    /// a panel of the editor: the shell's frame colour with a thin edge
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let s = self.s;
        // (the first thing on a panel's picture: as it was drawn before, when it's the same box)
        let key = [(x - self.ox).to_bits(), (y - self.oy).to_bits(), w.to_bits(), h.to_bits(), r.to_bits()];
        if let Some(Some((k, px))) = self.back.as_deref() { if *k == key && px.len() == self.pm.data_mut().len() { self.pm.data_mut().copy_from_slice(px); return; } }
        // (a soft shadow under it: it lies over the wallpaper and the widgets)
        for (k, a) in [(6.0, 0.05), (3.0, 0.08), (1.0, 0.1)] { Painter::pill(&mut self.pm, (x - self.ox - k) * s, (y - self.oy - k + 3.0) * s, (w + 2.0 * k) * s, (h + 2.0 * k) * s, (r + k) * s, crate::draw::c(0, 0, 0, (a * 255.0) as u8)); }
        Painter::pill(&mut self.pm, (x - self.ox) * s, (y - self.oy) * s, w * s, h * s, r * s, self.c.hair);
        Painter::clear_box(&mut self.pm, (x - self.ox) * s + s, (y - self.oy) * s + s, w * s - 2.0 * s, h * s - 2.0 * s, (r * s - s).max(0.0));
        Painter::pill(&mut self.pm, (x - self.ox) * s + s, (y - self.oy) * s + s, w * s - 2.0 * s, h * s - 2.0 * s, (r * s - s).max(0.0), self.c.frame);
        if let Some(b) = self.back.as_deref_mut() { *b = Some((key, self.pm.data_mut().to_vec())); }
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
            let mut u = Ui { p: &mut *self.p, pm: px.as_mut(), s: self.s, ox: win[0], oy: win[1], c: self.c, m: &mut *self.m, salt: self.salt, back: None };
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
        let (x, y, w, h) = ((own[0] - self.ox) * s, (own[1] - self.oy) * s, (own[2] * s).max(1.0), (own[3] * s).max(1.0));
        // (wavy lines on: a widget's border waves, as the frames you drag do)
        let path = if crate::draw::look().wavy && own[2] >= 40.0 && own[3] >= 40.0 { wavy_box(x, y, w, h, 2.5 * s, 22.0 * s) } else { tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect) };
        let Some(path) = path else { return };
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col); paint.anti_alias = true;
        let t = match turn { Some((cx, cy, a)) => Transform::from_rotate_at(a, (cx - self.ox) * s, (cy - self.oy) * s), None => Transform::identity() };
        self.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: width * s, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, t, None);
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
        let k = self.hov(hit, hover);
        self.rect(x, y, w, h, 10.0, if primary { lerp(c.accent, c.on_accent, 0.12 * k) } else { lerp(c.high, c.control, k) });
        let ink = if primary { c.on_accent } else { c.text };
        let mut tx = x + 12.0;
        if !icon.is_empty() { self.icon(icon, tx + 9.0, y + h / 2.0, 18.0, ink, primary); tx += 24.0; }
        if !label.is_empty() { self.text(label, tx, y + h / 2.0, 12.5, ink, 5); }
        zones.push(Zone { r: [x, y, w, h], turn: None, hit });
        w
    }
    /// a few choices side by side
    #[allow(clippy::too_many_arguments)]
    fn segmented(&mut self, zones: &mut Vec<Zone>, id: usize, x: f32, y: f32, w: f32, h: f32, names: &[String], on: Option<usize>, hover: impl Fn(usize) -> bool, hit: impl Fn(usize) -> Hit) {
        let c = self.c;
        self.rect(x, y, w, h, 10.0, c.high);
        let n = names.len().max(1) as f32;
        let cw = (w - 6.0) / n;
        // (the chosen one's pill glides to where it's put)
        let at = on.map(|j| self.tw("seg", id, j as f32, 260.0, STANDARD));
        for j in 0..names.len() { let k = self.hov(hit(j), hover(j) && on != Some(j)); if k > 0.01 { self.rect(x + 3.0 + j as f32 * cw, y + 3.0, cw, h - 6.0, 8.0, alpha(c.control, k)); } }
        if let Some(at) = at { self.rect(x + 3.0 + at * cw, y + 3.0, cw, h - 6.0, 8.0, c.accent); }
        for (j, name) in names.iter().enumerate() {
            let cx = x + 3.0 + j as f32 * cw;
            let sel = at.is_some_and(|a| (a - j as f32).abs() < 0.5);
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
pub(crate) fn val_str(v: &Value) -> String {
    match v { Value::String(s) => s.clone(), Value::Number(n) => { let f = n.as_f64().unwrap_or(0.0); if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f}") } } Value::Bool(b) => b.to_string(), _ => String::new() }
}

/// a kind's picture at its starting size, fitted into max_w × max_h (the add strip's cards), or
/// whole and see-through (the one being dragged out)
fn preview(p: &mut Painter, kind: &str, s: f32, ctx: &crate::widgets::Ctx, fit: Option<(f32, f32)>) -> Option<Pixmap> { preview_face(p, kind, "", s, ctx, fit) }
/// a look of a kind's picture (as `preview`)
fn preview_face(p: &mut Painter, kind: &str, face: &str, s: f32, ctx: &crate::widgets::Ctx, fit: Option<(f32, f32)>) -> Option<Pixmap> {
    let face = wspec::face_id(kind, face);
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

fn widgets(ui: &mut Ui, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, zones: &mut Vec<Zone>) {
    let (s, c) = (ui.s, ui.c);
    let hover_i = match e.hover { Some(Hit::Item(i)) | Some(Hit::Edge(i, _)) | Some(Hit::Twist(i)) => Some(i), _ => None };
    let held = match e.drag { Some(Drag::Move { i, .. }) | Some(Drag::Resize { i, .. }) | Some(Drag::Twist { i, .. }) => Some(i), _ => None };
    let mut top: Option<(usize, Geo)> = None;
    let hosted = e.hosted();
    for (i, g) in e.on(name) {
        let (pw, ph) = ((g.w * s).round().max(1.0) as u32, (g.h * s).round().max(1.0) as u32);
        // (the desktop's own widget is there, live, under the editor: nothing drawn of it here)
        if !hosted && e.cache.get(i).and_then(|c| c.as_ref()).is_none_or(|c| c.0 != pw || c.1 != ph) {
            if let (Some(spec), Some(mut px)) = (spec_of(&e.items[i], g.w, g.h), Pixmap::new(pw, ph)) {
                crate::widgets::paint(ui.p, px.data_mut(), pw, ph, s, &spec, ctx);
                // (with its shadow or glow, as it'll be on the desktop)
                let px = crate::widgets::with_shadow(ui.p, &px, &spec, s).map_or(px, |b| b.0);
                if let Some(slot) = e.cache.get_mut(i) { *slot = Some((pw, ph, px)); }
            }
        }
        let own = g.own();
        // (a part of the scene drawn again: a widget nowhere near it isn't drawn, only told where it is)
        let near = { let (vx, vy, vw, vh) = (ui.ox, ui.oy, ui.pm.width() as f32 / s, ui.pm.height() as f32 / s);
            let (x0, y0, x1, y1) = (g.x.min(own[0]) - 64.0, g.y.min(own[1]) - 64.0, (g.x + g.bw).max(own[0] + own[2]) + 64.0, (g.y + g.bh).max(own[1] + own[3]) + 64.0);
            x0 < vx + vw && x1 > vx && y0 < vy + vh && y1 > vy };
        if !near {
            zones.push(Zone { r: own, turn: g.turn(), hit: Hit::Item(i) });
            edge_zones(zones, i, &g);
            if e.selected == Some(i) { top = Some((i, g)); }
            continue;
        }
        if let Some(Some((fw, _, px))) = e.cache.get(i).filter(|_| !hosted) {
            // (how far its shadow reaches past it)
            let room = (px.width() as i32 - *fw as i32) / 2;
            let own = [own[0] - room as f32 / s, own[1] - room as f32 / s, own[2], own[3]];
            match g.turn() {
                // (laid over with the shell's own blend: tiny-skia's draw_pixmap took most of a frame)
                None => crate::draw::blit_over(&mut ui.pm, px, ((own[0] - ui.ox) * s).round() as i32, ((own[1] - ui.oy) * s).round() as i32, None),
                Some((cx, cy, a)) => ui.pm.draw_pixmap(((own[0] - ui.ox) * s).round() as i32, ((own[1] - ui.oy) * s).round() as i32, px.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_rotate_at(a, (cx - ui.ox) * s, (cy - ui.oy) * s), None),
            }
        }
        let sel = e.selected == Some(i);
        let hot = sel || hover_i == Some(i) || held == Some(i);
        ui.outline(own, g.turn(), if hot { c.accent } else { alpha(c.text, 0.3) }, if sel { 2.0 } else { 1.5 });
        // (a music widget with nothing playing is empty: a bare outline nobody could place)
        if e.quiet && g.turn().is_none() && e.items[i]["type"].as_str() == Some("media") && own[2] > 120.0 && own[3] > 40.0 {
            let t = ui.fit("Music · when something plays", 13.0, 0, own[2] - 24.0);
            ui.text_c(&t, own[0] + own[2] / 2.0, own[1] + own[3] / 2.0, 13.0, alpha(c.text, 0.55), 0);
        }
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
        // (a row each, then the box to add one)
        Ctl::Apps => 20.0 + v.as_array().map_or(0, |l| l.len()) as f32 * 32.0 + 34.0,
        Ctl::Colour => 20.0 + 30.0,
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
            // (its knob slides across, its colours turning with it)
            let kn = ui.tw("knob", k, on as u8 as f32, 260.0, STANDARD);
            ui.rect(tx, ty, 44.0, 24.0, 12.0, lerp(c.control, c.accent, kn));
            ui.rect(tx + 3.0 + 20.0 * kn, ty + 3.0, 18.0, 18.0, 9.0, lerp(c.sub, c.on_accent, kn));
            zones.push(Zone { r: [x, y, cw, 28.0], turn: None, hit: Hit::Toggle(k) });
            return;
        }
        Ctl::Header => { ui.text(&o.label, x, y + 16.0, 12.5, c.accent, 5); return; }
        _ => {}
    }
    let t = ui.fit(&o.label, 11.0, 0, if o.ctl == Ctl::Colour { cw - 70.0 } else { cw });
    ui.text(&t, x, y + 8.0, 11.0, c.sub, 0);
    let y = y + 20.0;
    match &o.ctl {
        Ctl::Dropdown(_, list) => {
            let cur = val_str(v);
            let label = list.iter().find(|(a, _)| *a == cur).map(|(_, b)| b.clone()).unwrap_or(cur);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            ui.drop_field(zones, x, y, cw, 34.0, 9.0, &label, open, hov == Some(Hit::Drop(k)), Hit::Drop(k));
        }
        Ctl::Font => {
            let cur = val_str(v);
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            ui.drop_field(zones, x, y, cw, 34.0, 9.0, if cur.is_empty() { "The look's own" } else { &cur }, open, hov == Some(Hit::Drop(k)), Hit::Drop(k));
        }
        Ctl::Choice(_, list) => {
            let cur = val_str(v);
            let names: Vec<String> = list.iter().map(|(_, b)| b.clone()).collect();
            ui.segmented(zones, 100 + k, x, y, cw, 34.0, &names, list.iter().position(|(a, _)| *a == cur), |j| hov == Some(Hit::Choice(k, j)), |j| Hit::Choice(k, j));
        }
        Ctl::Slider { from, to, .. } => {
            let val = num(v);
            for (bx, ic, hit) in [(x, "remove", Hit::Less(k)), (x + cw - 58.0 - 26.0, "add", Hit::More(k))] {
                let hk = ui.hov(hit, hov == Some(hit));
                ui.rect(bx, y + 2.0, 26.0, 26.0, 13.0, lerp(c.high, c.control, hk));
                ui.icon(ic, bx + 13.0, y + 15.0, 15.0, c.text, false);
                zones.push(Zone { r: [bx, y + 2.0, 26.0, 26.0], turn: None, hit });
            }
            let (tx, tl) = (x + 26.0 + 14.0, cw - 58.0 - 26.0 - 14.0 - 26.0 - 14.0);
            let f = (((val.max(*from)) - from) / (to - from).max(1e-9)).clamp(0.0, 1.0) as f32;
            let held = matches!(e.drag, Some(Drag::Slide { k: kk, .. }) if kk == k) || hov == Some(Hit::Slide(k));
            let grow = ui.hov(Hit::Slide(k), held);
            // (wavy lines on: the shell's wavy level, its handle a little taller under the pointer)
            if crate::draw::look().wavy {
                crate::cc::wavy(&mut ui.pm, tx - ui.ox, y + 15.0 - ui.oy, tl, f, ui.s, c.accent, c.control);
                if grow > 0.01 { ui.rect(tx + tl * f - 3.0, y + 15.0 - 12.0 - 2.0 * grow, 6.0, 24.0 + 4.0 * grow, 3.0, c.accent); }
            } else {
                ui.rect(tx, y + 13.0, tl, 4.0, 2.0, c.control);
                ui.rect(tx, y + 13.0, tl * f, 4.0, 2.0, c.accent);
                let r = 7.0 + 2.0 * grow;
                ui.rect(tx + tl * f - r, y + 15.0 - r, 2.0 * r, 2.0 * r, r, c.accent);
            }
            zones.push(Zone { r: [tx, y, tl, 30.0], turn: None, hit: Hit::Slide(k) });
            let t = slider_text(&o.key, val);
            let tw = ui.w(&t, 12.0, 3);
            ui.text(&t, x + cw - tw, y + 15.0, 12.0, c.text, 3);
        }
        Ctl::Colour => {
            let cur = val_str(v);
            let mine = cur.starts_with('#');
            let open = e.cpick.as_ref().is_some_and(|p| p.row == k);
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
            // (any colour at all: the last swatch, one's own colour in it once there is one, opens
            // a picker: a square and a hue bar to drag, the code to type, a row of colours)
            let code = match (&typing, e.cpick.as_ref().filter(|p| p.row == k)) {
                (Some((FieldKind::Hex, b)), _) if b.len() == 7 => b.clone(),
                (_, Some(p)) => p.code(),
                _ if mine => cur.clone(),
                _ => { let col = if cur.is_empty() { c.accent } else { crate::faces::opt_col(ui.p, &serde_json::json!({ "c": cur }), "c", c.text) }; format!("#{:02x}{:02x}{:02x}", (col.blue() * 255.0) as u8, (col.green() * 255.0) as u8, (col.red() * 255.0) as u8) }
            };
            e.cp_shown.insert(k, code.clone());
            let sx = x + wspec::COLOURS.len() as f32 * 36.0;
            let hk = ui.hov(Hit::CpOpen(k), hov == Some(Hit::CpOpen(k)));
            let ring = if mine || open { c.accent } else { lerp(c.hair, c.sub, hk) };
            ui.rect(sx, y, 30.0, 30.0, 15.0, ring);
            let inset = if mine || open { 3.0 } else { 1.0 };
            if mine || open {
                let own = crate::faces::opt_col(ui.p, &serde_json::json!({ "c": code }), "c", c.text);
                ui.rect(sx + inset, y + inset, 30.0 - 2.0 * inset, 30.0 - 2.0 * inset, 15.0 - inset, own);
            } else {
                ui.rect(sx + inset, y + inset, 30.0 - 2.0 * inset, 30.0 - 2.0 * inset, 15.0 - inset, lerp(c.high, c.control, hk));
                ui.icon("palette", sx + 15.0, y + 15.0, 16.0, c.text, false);
            }
            zones.push(Zone { r: [sx, y, 30.0, 30.0], turn: None, hit: Hit::CpOpen(k) });
            // (its code on the name's line, at the right)
            if mine || open { let cw2 = ui.w(&code.to_uppercase(), 11.0, 3); ui.text(&code.to_uppercase(), x + cw - cw2, y - 12.0, 11.0, c.sub, 3); }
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
        Ctl::Apps => {
            let list: Vec<crate::wapps::App> = crate::wapps::chosen(&serde_json::json!({ "apps": v.clone() }));
            let mut yy = y;
            for (j, a) in list.iter().enumerate() {
                ui.rect(x, yy, cw, 28.0, 9.0, c.high);
                // (its own icon, as the widget shows it)
                let ip = (18.0 * ui.s).round() as u32;
                if let Some(pic) = crate::widgets::app_icon(&a.icon, ip) {
                    let (dx, dy) = (((x + 6.0 - ui.ox) * ui.s).round() as i32, ((yy + 5.0 - ui.oy) * ui.s).round() as i32);
                    crate::draw::blit_over(&mut ui.pm, &pic, dx, dy, None);
                } else { ui.icon("apps", x + 15.0, yy + 14.0, 15.0, c.sub, false); }
                let nm = ui.fit(&a.name, 12.0, 0, cw - 32.0 - 60.0);
                ui.text(&nm, x + 32.0, yy + 14.0, 12.0, c.text, 0);
                for (bx, ic, hit) in [(x + cw - 56.0, "arrow_upward", Hit::AppUp(k, j)), (x + cw - 28.0, "close", Hit::AppDel(k, j))] {
                    if ic == "arrow_upward" && j == 0 { continue; }
                    let hk = ui.hov(hit, hov == Some(hit));
                    ui.rect(bx, yy + 2.0, 24.0, 24.0, 12.0, lerp(c.high, c.control, hk));
                    ui.icon(ic, bx + 12.0, yy + 14.0, 14.0, c.text, false);
                    zones.push(Zone { r: [bx, yy + 2.0, 24.0, 24.0], turn: None, hit });
                }
                yy += 32.0;
            }
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Opt(k));
            // (as many as it shows: no Add past them (#632))
            if list.len() >= crate::wapps::MAX { ui.text(&crate::i18n::trf("That's the most it shows ({})", &[&crate::wapps::MAX]), x + 4.0, yy + 17.0, 12.0, c.sub, 0); }
            else { ui.drop_field(zones, x, yy, cw, 34.0, 9.0, if list.is_empty() { "Add an app (type to find one)" } else { "Add another app" }, open, hov == Some(Hit::Drop(k)), Hit::Drop(k)); }
        }
        Ctl::Toggle(_) | Ctl::Header => {}
    }
}


/// the chosen widget's panel, at the side of the screen away from it: a head (its kind, its look,
/// a quarter turn, remove) and under it its settings, which scroll: its looks as little pictures
/// (a clock's in groups: Digital, Analog, …), then its settings in sections
struct Chosen { i: usize, kind: String, bar: [f32; 4], panel: Option<[f32; 4]>, dock: char, rows: Vec<(Opt, Value, f32)>, content: f32, cw: f32, gal: Gallery }

/// the looks on the panel: the groups' names (none: one group), the one shown, its looks (their
/// place in the kind's list, id, name), how tall it is with its heading
struct Gallery { tabs: Vec<String>, tab: usize, tiles: Vec<(usize, &'static str, &'static str)>, h: f32, cols: usize, tw: f32, th: f32 }

const PANEL_W: f32 = 380.0;
const HEAD_H: f32 = 60.0;

fn gallery(e: &Edit, i: usize, kind: &str, cw: f32) -> Gallery {
    let all = wspec::faces(kind);
    let none = Gallery { tabs: Vec::new(), tab: 0, tiles: Vec::new(), h: 0.0, cols: 3, tw: 0.0, th: 0.0 };
    if all.len() < 2 { return none; }
    let groups = wspec::face_groups(kind);
    let cur = wspec::face_id(kind, e.items[i]["face"].as_str().unwrap_or(""));
    // (the group shown: the one picked on its tabs, else the one its look is in)
    let tab = e.look_tab.filter(|t| t.0 == i).map(|t| t.1).filter(|t| *t < groups.len())
        .or_else(|| groups.iter().position(|g| g.1.iter().any(|f| f.0 == cur))).unwrap_or(0);
    let tabs: Vec<String> = if groups.len() > 1 { groups.iter().map(|g| g.0.to_string()).collect() } else { Vec::new() };
    let tiles = groups[tab].1.iter().map(|f| (all.iter().position(|a| a.0 == f.0).unwrap_or(0), f.0, f.1)).collect::<Vec<_>>();
    let cols = 3;
    let tw = (cw - 8.0 * (cols - 1) as f32) / cols as f32;
    let th = (tw * 0.62).round() + 26.0;
    let rows = tiles.len().div_ceil(cols) as f32;
    let h = 26.0 + if tabs.is_empty() { 0.0 } else { 34.0 + 10.0 } + rows * (th + 8.0) - 8.0 + 18.0;
    Gallery { tabs, tab, tiles, h, cols, tw, th }
}

fn chosen_lay(_p: &mut Painter, _s: f32, e: &mut Edit, name: &str, lw: f32, lh: f32) -> Option<Chosen> {
    let i = e.selected?;
    if i >= e.items.len() || !matches!(e.drag, None | Some(Drag::Slide { .. })) || e.screen_of(i) != name { return None; }
    let g = geo(&e.items[i], lw, lh);
    let kind = e.items[i]["type"].as_str().unwrap_or("").to_string();
    let panel_w = PANEL_W.min(lw - 32.0);
    let cw = panel_w - 28.0;
    let gal = gallery(e, i, &kind, cw);
    let opts = e.options(i);
    let rows: Vec<(Opt, Value, f32)> = opts.into_iter().map(|o| { let v = e.value(i, &o); let h = opt_height(e, &o, &v, cw); (o, v, h) }).collect();
    let content: f32 = gal.h + rows.iter().map(|r| r.2).sum::<f32>() + 10.0 * rows.len().saturating_sub(1) as f32;
    // (on the side away from it: the widget stays in sight)
    let dock = if g.x + g.bw / 2.0 > lw / 2.0 { 'l' } else { 'r' };
    let x = if dock == 'l' { 16.0 } else { lw - 16.0 - panel_w };
    let top = 112.0;
    // (clear of the strip along the bottom while it's open)
    let bottom = if e.adding { add_box(e, lw, lh)[1] } else if e.presets_open { preset_box(e, lw, lh).map_or(lh, |b| b[1]) } else { lh } - 16.0;
    let want = content + 2.0 * crate::draw::pad_v(16.0, panel_w, 2000.0, 14.0, 14.0);
    let py = top + HEAD_H + 8.0;
    let panel_h = want.min((bottom - py).max(120.0));
    let shown = !rows.is_empty() || gal.h > 0.0;
    let whole = |b: [f32; 4]| [b[0].round(), b[1].round(), b[2], b[3]];
    Some(Chosen { i, kind, bar: whole([x, top, panel_w, HEAD_H]), panel: shown.then(|| whole([x, py, panel_w, panel_h])), dock, rows, content, cw, gal })
}

/// the panel's head: the kind's icon and name, the look it has, a quarter turn, remove
fn bar(ui: &mut Ui, e: &mut Edit, l: &Chosen, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let i = l.i;
    let [x0, y0, w, h] = l.bar;
    let (tname, ticon) = wspec::type_name(&l.kind);
    let face = wspec::face_id(&l.kind, e.items[i]["face"].as_str().unwrap_or(""));
    let looks = wspec::faces(&l.kind);
    ui.panel(x0, y0, w, h, 16.0);
    zones.push(Zone { r: [x0, y0, w, h], turn: None, hit: Hit::Bar });
    let mid_y = y0 + h / 2.0;
    let hp = crate::draw::pad_in(16.0, w, h, 12.0);
    ui.rect(x0 + hp, mid_y - 18.0, 36.0, 36.0, 18.0, c.cont);
    ui.icon(ticon, x0 + hp + 18.0, mid_y, 20.0, c.on_cont, false);
    // (the buttons from the right: remove, a quarter turn, a picture for the Picture widget)
    let mut bx = x0 + w - hp - 32.0;
    let mut btns: Vec<(&str, Hit, bool)> = vec![("delete", Hit::Remove(i), true), ("rotate_right", Hit::Turn(i), false)];
    if l.kind == "image" { btns.push(("add_photo_alternate", Hit::Picture(i), false)); }
    for (n, (ic, hit, danger)) in btns.iter().enumerate() {
        let k = ui.hov(*hit, e.hover == Some(*hit));
        if *danger { if k > 0.01 { ui.rect(bx, mid_y - 16.0, 32.0, 32.0, 10.0, alpha(c.danger, 0.2 * k)); } }
        else { ui.rect(bx, mid_y - 16.0, 32.0, 32.0, 10.0, lerp(c.high, c.control, k)); }
        ui.icon(ic, bx + 16.0, mid_y, 19.0, if *danger { c.danger } else { c.text }, false);
        zones.push(Zone { r: [bx, mid_y - 16.0, 32.0, 32.0], turn: None, hit: *hit });
        if n == 0 { ui.rect(bx - 6.0, mid_y - 11.0, 1.0, 22.0, 0.0, c.hair); bx -= 12.0; }
        bx -= 38.0;
    }
    let tx = x0 + hp + 48.0;
    let room = bx + 32.0 - 8.0 - tx;
    let t = ui.fit(tname, 14.0, 5, room);
    if looks.len() > 1 {
        let ln = looks.iter().find(|k| k.0 == face).map_or("", |k| k.1);
        ui.text(&t, tx, mid_y - 8.0, 14.0, c.text, 5);
        let sub = ui.fit(&crate::i18n::trf("{} look", &[&crate::i18n::tr(ln)]), 11.5, 0, room);
        ui.text(&sub, tx, mid_y + 10.0, 11.5, c.sub, 0);
    } else { ui.text(&t, tx, mid_y, 14.0, c.text, 5); }
}

/// the looks as little pictures, a group at a time
fn gallery_draw(ui: &mut Ui, e: &mut Edit, l: &Chosen, ctx: &crate::widgets::Ctx, x: f32, y: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let gl = &l.gal;
    let hov = e.hover;
    let cur = wspec::face_id(&l.kind, e.items[l.i]["face"].as_str().unwrap_or(""));
    ui.text("Look", x, y + 16.0, 12.5, c.accent, 5);
    let mut y = y + 26.0;
    if !gl.tabs.is_empty() {
        ui.segmented(zones, 90, x, y, l.cw, 34.0, &gl.tabs, Some(gl.tab), |j| hov == Some(Hit::Group(j)), Hit::Group);
        y += 44.0;
    }
    let ph = gl.th - 26.0;
    let mut made = 0;
    for (n, (j, id, name)) in gl.tiles.iter().enumerate() {
        let (tx, ty) = (x + (n % gl.cols) as f32 * (gl.tw + 8.0), y + (n / gl.cols) as f32 * (gl.th + 8.0));
        let on = *id == cur;
        let k = ui.hov(Hit::Face(*j), hov == Some(Hit::Face(*j)) && !on);
        if on { ui.rect(tx, ty, gl.tw, gl.th, 12.0, c.accent); ui.rect(tx + 2.0, ty + 2.0, gl.tw - 4.0, gl.th - 4.0, 10.0, c.cont); }
        else { ui.rect(tx, ty, gl.tw, gl.th, 12.0, lerp(c.high, c.control, k)); }
        // (each look's own little picture, made a few at a time: many at once held the editor up)
        let key = format!("look:{}:{id}", l.kind);
        if !e.previews.contains_key(&key) {
            if made < 3 { made += 1; if let Some(px) = preview_face(ui.p, &l.kind, id, ui.s, ctx, Some((gl.tw - 14.0, ph - 8.0))) { e.previews.insert(key.clone(), px); } }
            else { e.more = true; }
        }
        if let Some(px) = e.previews.get(&key) {
            let (pw, pph) = (px.width() as f32 / ui.s, px.height() as f32 / ui.s);
            let (px0, py0) = (tx + (gl.tw - pw) / 2.0, ty + 6.0 + (ph - 4.0 - pph) / 2.0);
            crate::draw::blit_over(&mut ui.pm, px, ((px0 - ui.ox) * ui.s).round() as i32, ((py0 - ui.oy) * ui.s).round() as i32, None);
        }
        let t = ui.fit(&crate::i18n::tr(name), 11.5, if on { 5 } else { 0 }, gl.tw - 10.0);
        ui.text_c(&t, tx + gl.tw / 2.0, ty + gl.th - 14.0, 11.5, if on { c.on_cont } else { c.text }, if on { 5 } else { 0 });
        zones.push(Zone { r: [tx, ty, gl.tw, gl.th], turn: None, hit: Hit::Face(*j) });
    }
}

/// the chosen widget's settings, under its head
fn opts(ui: &mut Ui, e: &mut Edit, l: &Chosen, ctx: &crate::widgets::Ctx, zones: &mut Vec<Zone>) {
    let Some([panel_x, panel_y, panel_w, panel_h]) = l.panel else { return };
    let c = ui.c;
    let (cw, content) = (l.cw, l.content);
    ui.panel(panel_x, panel_y, panel_w, panel_h, 16.0);
    zones.push(Zone { r: [panel_x, panel_y, panel_w, panel_h], turn: None, hit: Hit::Panel });
    let vp = crate::draw::pad_v(16.0, panel_w, panel_h, 14.0, 14.0);
    let win = [panel_x + 14.0, panel_y + vp, cw, panel_h - 2.0 * vp];
    e.opt_room = (content - win[3]).max(0.0);
    e.opt_scroll = e.opt_scroll.clamp(0.0, e.opt_room);
    let scroll = e.opt_scroll;
    let rows = &l.rows;
    ui.sub(win, zones, |u, z| {
        let mut y = win[1] - scroll;
        if l.gal.h > 0.0 {
            if y + l.gal.h >= win[1] { gallery_draw(u, e, l, ctx, win[0], y, z); }
            y += l.gal.h;
        }
        for (k, (o, v, h)) in rows.iter().enumerate() {
            // (a section's heading: a thin line over it, but the first)
            if o.ctl == Ctl::Header && (k > 0 || l.gal.h > 0.0) { u.rect(win[0], y - 4.0, cw, 1.0, 0.0, c.hair); }
            if y + h >= win[1] && y <= win[1] + win[3] { opt_row(u, e, k, o, v, win[0], y, cw, z); }
            y += h + 10.0;
        }
    });
    // (more than fits: a thin bar says where you are)
    if e.opt_room > 0.0 {
        let th = (win[3] * win[3] / content).max(24.0);
        let ty = win[1] + (win[3] - th) * scroll / e.opt_room;
        e.opt_track = [win[1], win[3], th];
        // (held, or the pointer on it: wider and brighter, to be taken and dragged)
        let held = matches!(e.drag, Some(crate::widedit::Drag::Bar { list: false, .. }));
        let on = held || e.hover == Some(Hit::OptBar);
        let bw = if on { 6.0 } else { 3.0 };
        ui.rect(panel_x + panel_w - 5.5 - bw / 2.0, ty, bw, th, bw / 2.0, alpha(c.text, if held { 0.6 } else if on { 0.45 } else { 0.25 }));
        zones.push(Zone { r: [panel_x + panel_w - 14.0, win[1], 14.0, win[3]], turn: None, hit: Hit::OptBar });
    }
}

/// the bar at the top: Desktop / Lock screen, the screen, Add widget, Presets, Grid, Distances, Reset, Done
struct Tool { parts: Vec<(String, &'static str, bool, Hit)>, short: bool, total: f32, bx: f32, by: f32, lead: f32, hint: &'static str, hw: f32 }

fn tool_lay(p: &mut Painter, s: f32, e: &mut Edit, name: &str, lw: f32) -> Tool {
    let tw = |p: &mut Painter, t: &str, px: f32, k: u8| p.width_k(t, px * s, k) / s;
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
    let lead = 22.0 + 8.0 + tw(p, "Editing", 13.0, 5) + 12.0;
    // (too wide for a narrow screen: the buttons keep only their icons)
    let width = |p: &mut Painter, short: bool| -> f32 {
        let mut t = lead;
        for (label, icon, _, _h) in &parts {
            if matches!(_h, Hit::Add | Hit::Grid | Hit::Reset) { t += 9.0; }
            t += 8.0 + if label.is_empty() { 240.0 } else if label == "#" { 104.0 } else if short && !icon.is_empty() && label != "Done" { 42.0 } else { 24.0 + if icon.is_empty() { 0.0 } else { 24.0 } + tw(p, label, 12.5, 5) };
        }
        t + 16.0
    };
    let short = width(p, false) > lw - 32.0;
    let total = width(p, short);
    // what to do, under it
    let none = e.on(name).is_empty();
    // (what to do next: nothing chosen, pick one; one chosen, how to move it)
    let hint = if none { "Nothing here yet: Add widget" } else if e.selected.is_none() { "Click a widget to change its look and settings  ·  drag one to move it" }
        else if lw < 1500.0 { "Drag to move  ·  pull an edge to resize  ·  the round handle turns it" }
        else { "Drag to move (Ctrl: freely)  ·  pull an edge to resize  ·  the round handle turns it" };
    let hw = tw(p, hint, 11.5, 0);
    Tool { parts, short, total, bx: ((lw - total) / 2.0).round(), by: 18.0, lead, hint, hw }
}
/// the toolbar's box with the line under it
fn tool_box(t: &Tool, lw: f32) -> [f32; 4] {
    let x0 = t.bx.min((lw - t.hw) / 2.0 - 13.0).floor();
    let x1 = (t.bx + t.total).max((lw + t.hw) / 2.0 + 14.0).ceil();
    [x0, t.by, x1 - x0, 52.0 + 30.0]
}

fn toolbar(ui: &mut Ui, e: &mut Edit, t: &Tool, lw: f32, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let (bx, by, total, short) = (t.bx, t.by, t.total, t.short);
    ui.panel(bx, by, total, 52.0, 16.0);
    zones.push(Zone { r: [bx, by, total, 52.0], turn: None, hit: Hit::Tool });
    let mid_y = by + 26.0;
    ui.icon("dashboard_customize", bx + 8.0 + 11.0, mid_y, 22.0, c.accent, false);
    ui.text("Editing", bx + 8.0 + 30.0, mid_y, 13.0, c.text, 5);
    let mut x = bx + 8.0 + t.lead;
    for (label, icon, lit, hit) in &t.parts {
        // (a thin line between the groups: adding, the grid, starting over and done)
        if matches!(hit, Hit::Add | Hit::Grid | Hit::Reset) { ui.rect(x + 0.5, mid_y - 12.0, 1.0, 24.0, 0.0, c.hair); x += 9.0; }
        if label.is_empty() {
            ui.segmented(zones, 1, x, by + 7.0, 240.0, 38.0, &["Desktop".to_string(), "Lock screen".to_string()], Some(e.lock as usize), |j| hov == Some(Hit::Mode(j == 1)), |j| Hit::Mode(j == 1));
            x += 248.0;
        } else if label == "#" {
            let open = matches!(&e.drop, Some(d) if d.what == DropWhat::Grid);
            ui.drop_field(zones, x, by + 7.0, 104.0, 38.0, 10.0, &format!("{} px", e.grid() as i32), open, hov == Some(Hit::GridSize), Hit::GridSize);
            x += 112.0;
        } else {
            x += ui.button(zones, x, by + 7.0, 38.0, if short && label != "Done" { "" } else { label }, icon, *lit, hov == Some(*hit), *hit) + 8.0;
        }
    }
    // (the line on a pill of the frame's colour: bare, it ran into a widget's words under it, the
    // greeting's; and white text vanished on a light look)
    let (hx, hy) = (((lw - t.hw) / 2.0 - 12.0).floor(), by + 52.0 + 4.0);
    ui.rect(hx, hy, (t.hw + 24.0).ceil(), 24.0, 12.0, c.hair);
    ui.rect(hx + 1.0, hy + 1.0, (t.hw + 24.0).ceil() - 2.0, 22.0, 11.0, c.frame);
    ui.text(t.hint, (lw - t.hw) / 2.0, by + 52.0 + 16.0, 11.5, c.text, 0);
}

/// adding: every kind as a preview card along the bottom, by category. A click adds it near the
/// middle; dragged out onto the screen it lands where you let go.
fn add_box(e: &Edit, lw: f32, lh: f32) -> [f32; 4] {
    let cards_w = e.cards().len() as f32 * 158.0 - 8.0;
    let cats_w = (e.cats().len() as f32 * 104.0).min(620.0);
    let sw = (lw - 60.0).min(cats_w.max(cards_w) + 24.0);
    [((lw - sw) / 2.0).round(), lh - 28.0 - 214.0, sw, 214.0]
}
fn add_strip(ui: &mut Ui, e: &mut Edit, ctx: &crate::widgets::Ctx, bx: [f32; 4], zones: &mut Vec<Zone>) {
    let c = ui.c;
    let hov = e.hover;
    let cats = e.cats();
    let cards = e.cards();
    let cards_w = cards.len() as f32 * 158.0 - 8.0;
    let cats_w = (cats.len() as f32 * 104.0).min(620.0);
    let [sx, sy, sw, _] = bx;
    ui.panel(sx, sy, sw, 214.0, 18.0);
    zones.push(Zone { r: [sx, sy, sw, 214.0], turn: None, hit: Hit::Strip });
    let names: Vec<String> = cats.iter().map(|k| wspec::CATEGORIES[*k].1.to_string()).collect();
    ui.segmented(zones, 2, sx + 12.0, sy + 12.0, (sw - 24.0).min(cats_w), 34.0, &names, cats.iter().position(|k| *k == e.cat), |j| cats.get(j).is_some_and(|k| hov == Some(Hit::Cat(*k))), |j| Hit::Cat(cats.get(j).copied().unwrap_or(0)));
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
            // (keyed by the kind: the cards change with the category)
            let hk = u.tw("card", mid(k.id, 0) as usize, (hov == Some(Hit::Card(j)) || held == Some(k.id)) as u8 as f32, 160.0, OUT_CUBIC);
            u.rect(cx, win[1], 150.0, 146.0, 12.0, lerp(c.high, c.control, hk));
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
fn preset_box(e: &Edit, lw: f32, lh: f32) -> Option<[f32; 4]> {
    let n = e.presets().len();
    if n == 0 { return None; }
    let sw = n as f32 * 158.0 - 8.0 + 24.0;
    Some([((lw - sw) / 2.0).round(), lh - 28.0 - 132.0, sw, 132.0])
}
fn preset_strip(ui: &mut Ui, e: &mut Edit, bx: [f32; 4], zones: &mut Vec<Zone>) {
    let c = ui.c;
    let list = e.presets();
    let [sx, sy, sw, _] = bx;
    ui.panel(sx, sy, sw, 132.0, 18.0);
    zones.push(Zone { r: [sx, sy, sw, 132.0], turn: None, hit: Hit::Strip });
    for (j, pi) in list.iter().enumerate() {
        let (_, pname, icon, items) = wspec::PRESETS[*pi];
        let (cx, cy) = (sx + 12.0 + j as f32 * 158.0, sy + 12.0);
        let hk = ui.hov(Hit::Preset(*pi), e.hover == Some(Hit::Preset(*pi)));
        ui.rect(cx, cy, 150.0, 108.0, 12.0, lerp(c.high, c.control, hk));
        ui.rect(cx + 53.0, cy + 10.0, 44.0, 44.0, 22.0, c.cont);
        ui.icon(icon, cx + 75.0, cy + 32.0, 22.0, c.on_cont, false);
        ui.text_c(pname, cx + 75.0, cy + 70.0, 12.0, c.text, 5);
        ui.text_c(&format!("{} widgets", items.len()), cx + 75.0, cy + 88.0, 11.0, c.sub, 0);
        zones.push(Zone { r: [cx, cy, 150.0, 108.0], turn: None, hit: Hit::Preset(*pi) });
    }
}

/// an open list (a look, a setting's choices, the fonts, the grid's size): under what it hangs
/// from, or over it where there's no room; long ones scroll and narrow as you type
struct List { bx: [f32; 4], up: bool, items: Vec<(String, String)>, cur: String, filter: String, head: f32, rows: f32, tag: usize,
    /// a Font setting's: each name in its own font, rows `rh` high
    fonts: bool, rh: f32 }

fn list_lay(p: &mut Painter, s: f32, e: &mut Edit, name: &str, lw: f32, lh: f32) -> Option<List> {
    if e.drop.as_ref().is_none_or(|d| d.screen != name) { return None; }
    let items = e.drop_items();
    let d = e.drop.as_ref()?;
    let (at, filter, what) = (d.at, d.filter.clone(), d.what.clone());
    let (cur, tag) = match &what {
        DropWhat::Look(i) => (e.items.get(*i).map(|it| wspec::face_id(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or("")).to_string()).unwrap_or_default(), 1000 + *i),
        DropWhat::Grid => (format!("{}", e.grid() as i32), 1),
        DropWhat::Opt(k) => (e.selected.and_then(|i| e.options(i).get(*k).map(|o| val_str(&e.value(i, o)))).unwrap_or_default(), 2000 + *k),
    };
    let searching = items.len() > 12 || !filter.is_empty();
    let head = if searching { 34.0 } else { 0.0 };
    let (fonts, rh) = (e.drop_fonts(), e.drop_rh());
    // (as many rows as it has, up to its most, and no more than fit under its box or over it)
    let room = (lh - 8.0 - (at[1] + at[3] + 4.0)).max(at[1] - 4.0 - 8.0) - 12.0 - head;
    let rows = items.len().clamp(1, e.drop_most()).min(((room / rh).floor() as usize).max(3)) as f32;
    let hgt = 12.0 + head + rows * rh;
    let widest = if fonts { 440.0 } else if items.len() > 40 { 240.0 } else { items.iter().map(|(_, n)| p.width_k(n, 12.5 * s, 0) / s).fold(0.0, f32::max) + 60.0 };
    let w = at[2].max(widest).clamp(140.0, if fonts { 440.0 } else { 380.0 }).min(lw - 16.0);
    let x = at[0].clamp(8.0, (lw - w - 8.0).max(8.0));
    let mut y = at[1] + at[3] + 4.0;
    let up = y + hgt > lh - 8.0;
    if up { y = (at[1] - 4.0 - hgt).max(8.0); }
    Some(List { bx: [x.round(), y.round(), w, hgt], up, items, cur, filter, head, rows, tag, fonts, rh })
}

fn drop_list(ui: &mut Ui, e: &mut Edit, l: &List, zones: &mut Vec<Zone>) {
    let c = ui.c;
    let [x, y, w, hgt] = l.bx;
    let (items, filter, head) = (&l.items, &l.filter, l.head);
    ui.panel(x, y, w, hgt, 14.0);
    zones.push(Zone { r: [x, y, w, hgt], turn: None, hit: Hit::DropList });
    if head > 0.0 {
        ui.icon("search", x + 20.0, y + 6.0 + 17.0, 16.0, c.sub, false);
        if filter.is_empty() { ui.text("Type to search", x + 34.0, y + 6.0 + 17.0, 12.0, alpha(c.sub, 0.8), 0); } else { ui.text(&format!("{filter}|"), x + 34.0, y + 6.0 + 17.0, 12.0, c.text, 0); }
    }
    let rh = l.rh;
    let win = [x + 6.0, y + 6.0 + head, w - 12.0, l.rows * rh];
    e.drop_room = (items.len() as f32 * rh - win[3]).max(0.0);
    let room = e.drop_room;
    let scroll = match &mut e.drop { Some(d) => { d.scroll = d.scroll.clamp(0.0, room); d.scroll } None => 0.0 };
    if items.is_empty() { ui.text("Nothing by that name", win[0] + 10.0, win[1] + 17.0, 12.0, c.sub, 0); return; }
    let hov = e.hover;
    let cur = &l.cur;
    ui.sub(win, zones, |u, z| {
        for (j, (v, n)) in items.iter().enumerate() {
            let ry = win[1] - scroll + j as f32 * rh;
            if ry + rh < win[1] || ry > win[1] + win[3] { continue; }
            // (the one chosen in the accent's soft colour, ticked; the pointer's row lit on its way)
            let on = v == cur;
            let hk = u.hov(Hit::DropItem(j), hov == Some(Hit::DropItem(j)) && !on);
            if on { u.rect(win[0], ry + 1.0, win[2], rh - 2.0, 9.0, c.cont); } else if hk > 0.01 { u.rect(win[0], ry + 1.0, win[2], rh - 2.0, 9.0, alpha(c.high, hk)); }
            let ink = if on { c.on_cont } else { c.text };
            // (a font: its name in that font, once it's made; till then, or when the font can't
            // write it, in the shell's)
            let own = (l.fonts && !v.is_empty()).then(|| crate::draw::name_pic(v, 16.0 * u.s)).flatten().flatten();
            match own {
                Some(pic) => crate::draw::put_name(&mut u.pm, &pic, (win[0] + 12.0 - u.ox) * u.s, (ry + rh / 2.0 - u.oy) * u.s, ink, (win[2] - 44.0) * u.s),
                None => {
                    let px = if l.fonts { 14.0 } else { 12.5 };
                    let t = u.fit(n, px, if on { 5 } else { 0 }, win[2] - 44.0);
                    u.text(&t, win[0] + 12.0, ry + rh / 2.0, px, ink, if on { 5 } else { 0 });
                }
            }
            if on { u.icon("check", win[0] + win[2] - 16.0, ry + rh / 2.0, 16.0, c.on_cont, false); }
            z.push(Zone { r: [win[0], ry, win[2], rh], turn: None, hit: Hit::DropItem(j) });
        }
    });
    if room > 0.0 {
        let th = (win[3] * win[3] / (items.len() as f32 * rh)).max(20.0);
        e.drop_track = [win[1], win[3], th];
        let held = matches!(e.drag, Some(crate::widedit::Drag::Bar { list: true, .. }));
        let on = held || e.hover == Some(Hit::DropBar);
        let bw = if on { 6.0 } else { 3.0 };
        ui.rect(x + w - 3.5 - bw / 2.0, win[1] + (win[3] - th) * scroll / room, bw, th, bw / 2.0, alpha(c.text, if held { 0.6 } else if on { 0.45 } else { 0.25 }));
        zones.push(Zone { r: [x + w - 14.0, win[1], 14.0, win[3]], turn: None, hit: Hit::DropBar });
    }
}

/// a colour setting's picker card (cpick's, as Settings has it), drawn on its own sheet
fn pick_card(ui: &mut Ui, e: &mut Edit, c: &crate::cpick::CPick, typing: Option<String>, bounds: (f32, f32, f32, f32), zones: &mut Vec<Zone>) {
    let (ox, oy) = (ui.ox, ui.oy);
    // (drawn where the sheet is: everything moved by its corner, its parts moved back)
    let mut here = c.clone();
    here.at = (c.at.0 - ox, c.at.1 - oy, c.at.2, c.at.3);
    here.typing = typing;
    let b = (bounds.0 - ox, bounds.1 - oy, bounds.2 - ox, bounds.3 - oy);
    let (cx, cy, cw, ch) = c.card(bounds);
    // (a soft shadow under it: it lies over the panel and the widgets)
    for (k, a) in [(6.0, 0.05), (3.0, 0.08), (1.0, 0.1)] { Painter::pill(&mut ui.pm, (cx - ox - k) * ui.s, (cy - oy - k + 3.0) * ui.s, (cw + 2.0 * k) * ui.s, (ch + 2.0 * k) * ui.s, (16.0 + k) * ui.s, crate::draw::c(0, 0, 0, (a * 255.0) as u8)); }
    let parts = crate::cpick::card(ui.p, &mut ui.pm, &here, b, ui.s);
    e.cp_presets = (0..12).map(|n| crate::cpick::preset(ui.p, n)).collect();
    zones.push(Zone { r: [cx, cy, cw, ch], turn: None, hit: Hit::Cp(0) });
    for (x, y, w, h, part) in parts { zones.push(Zone { r: [x + ox, y + oy, w, h], turn: None, hit: Hit::Cp(part) }); }
}

// ── the editor's picture, kept between frames ──
//
// A screen's editor is one surface the size of the screen. Drawn whole for every frame it was 4 to
// 14 ms, more than a frame of a fast screen: nothing on it could move smoothly. So its picture is
// kept in parts: the scene (the dimmed screen, the grid, the widgets with their frames, the lines
// a moving one catches on), drawn again only where something on it changed, and each panel (the
// toolbar, the chosen widget's bar and settings, the strips, an open list) on a picture of its
// own, drawn again only when what's on it changes. A frame lays the scene's part and the panels
// over it into the screen's buffer, only where something changed: a panel popping in costs its own
// few hundred pixels across, whatever the screen's size.

/// room round a panel's box on its picture (its shadow)
const ROOM: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part { Opts, Bar, Tool, Add, Presets, Ghost, List, Pick }
/// bottom to top
const ORDER: [Part; 8] = [Part::Opts, Part::Bar, Part::Tool, Part::Add, Part::Presets, Part::Ghost, Part::List, Part::Pick];

/// how a panel is laid now: moved by so much (gliding to where it goes), its size, how solid
/// how dark the screen behind the widgets is made while they're arranged
pub const VEIL: f32 = 70.0 / 255.0;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Laid { dx: f32, dy: f32, sc: f32, a: f32 }

/// a panel on its own picture: its box, which one it is (another widget's bar is another panel),
/// where it grows from (shares of its box), what's on it to press
struct Sheet { uid: usize, tag: usize, key: u64, back: Back, px: Pixmap, org: (f32, f32), bx: [f32; 4], grow: (f32, f32), zones: Vec<Zone>, want: bool, inner: bool, fresh: bool, plain: bool, laid: Laid, rect: [i32; 4] }

pub struct Stage {
    scene: Option<Pixmap>,
    size: (u32, u32),
    s: f32,
    /// what the scene was drawn from, part by part (a key and its box): what differs is drawn again
    parts: Vec<(u64, [f32; 4])>,
    /// the editor's count of drags let go, as last drawn for (Edit::settled)
    settled: u64,
    /// each widget's picture counted: it changed when its number does
    gens: std::collections::HashMap<String, u64>,
    scene_zones: Vec<Zone>,
    sheets: [Option<Sheet>; 8],
    /// panels on their way out
    leaving: Vec<Sheet>,
    motion: Motion,
    pal: Option<Pal>,
    uid: usize,
    /// how solid the whole editor is (it fades in, and out when it's closed)
    veil: f32,
    pub zones: Vec<Zone>,
    /// something's still on its way: another frame wanted
    pub moving: bool,
    /// how many panels were drawn anew this time (the test session's log)
    pub drew: u32,
}

fn pal_of(p: &Painter) -> Pal {
    let c = &p.colors;
    Pal { accent: c.accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), frame: { let f = c.frame; crate::draw::c(f.0, f.1, f.2, 255) },
        high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0), danger: c.m("error", (255, 180, 171), 1.0),
        hair: alpha(c.text, 0.12), cont: c.m("primary_container", (60, 60, 60), 1.0), on_cont: c.m("on_primary_container", (230, 230, 230), 1.0) }
}

/// the scene on `ui` (the whole of it, or a part: what falls outside the picture isn't drawn)
fn scene(ui: &mut Ui, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, lw: f32, lh: f32, zones: &mut Vec<Zone>) {
    let s = ui.s;
    // (the desktop's own widgets arranged: the dimming is under them (the editor's veil surface);
    // the lock screen's drawn here: on a dimmed scene)
    if e.hosted() { ui.pm.fill(tiny_skia::Color::TRANSPARENT); } else { ui.pm.fill(crate::draw::c(0, 0, 0, (VEIL * 255.0) as u8)); }
    // (the grid: its lines are exactly where widgets snap)
    if e.snap() {
        let g = e.grid();
        let mut x = g; while x < lw { ui.rect(x, 0.0, 1.0 / s, lh, 0.0, crate::draw::c(255, 255, 255, 14)); x += g; }
        let mut y = g; while y < lh { ui.rect(0.0, y, lw, 1.0 / s, 0.0, crate::draw::c(255, 255, 255, 14)); y += g; }
    }
    widgets(ui, e, name, ctx, zones);
    password(ui, e, name, lw, lh, zones);
    guides(ui, e, name, lw, lh);
}

/// what the scene is made of now: a key for each thing on it and the box it's drawn in
fn scene_parts(e: &Edit, name: &str, lw: f32, lh: f32, gens: &mut std::collections::HashMap<String, u64>) -> Vec<(u64, [f32; 4])> {
    use std::hash::{Hash, Hasher};
    let key = |f: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| { let mut h = std::collections::hash_map::DefaultHasher::new(); f(&mut h); h.finish() };
    let bits = |h: &mut std::collections::hash_map::DefaultHasher, v: &[f32]| { for x in v { x.to_bits().hash(h); } };
    let mut out = Vec::new();
    out.push((key(&|h| { e.snap().hash(h); bits(h, &[e.grid(), lw, lh]); }), [0.0, 0.0, lw, lh]));
    let hover_i = match e.hover { Some(Hit::Item(i)) | Some(Hit::Edge(i, _)) | Some(Hit::Twist(i)) => Some(i), _ => None };
    let held = match e.drag { Some(Drag::Move { i, .. }) | Some(Drag::Resize { i, .. }) | Some(Drag::Twist { i, .. }) => Some(i), _ => None };
    let twisting = matches!(e.drag, Some(Drag::Twist { .. }));
    for (i, g) in e.on(name) {
        let id = e.items[i]["id"].as_str().unwrap_or("").to_string();
        // (its picture is to be drawn again: counted, so its part is)
        let n = gens.entry(id.clone()).or_insert(0);
        if !e.hosted() && e.cache.get(i).and_then(|c| c.as_ref()).is_none() { *n += 1; }
        let n = *n;
        let sel = e.selected == Some(i);
        let k = key(&|h| { i.hash(h); id.hash(h); n.hash(h); bits(h, &[g.x, g.y, g.bw, g.bh, g.w, g.h, g.a]); (sel, hover_i == Some(i), held == Some(i), sel && twisting, e.hover == Some(Hit::Twist(i))).hash(h); });
        let o = g.own();
        let (x0, y0) = (g.x.min(o[0]), g.y.min(o[1]));
        let (x1, y1) = ((g.x + g.bw).max(o[0] + o[2]), (g.y + g.bh).max(o[1] + o[3]));
        // (room for its shadow or glow round it too)
        out.push((k, [x0 - 64.0, y0 - 64.0, x1 - x0 + 128.0, y1 - y0 + 128.0]));
    }
    if e.pw_screen().as_deref() == Some(name) {
        if let Some((_, fx, fy)) = &e.pw {
            let on = matches!(e.drag, Some(Drag::Password(..))) || e.hover == Some(Hit::Password);
            out.push((key(&|h| { bits(h, &[*fx, *fy]); on.hash(h); }), [fx * lw - PW.0 / 2.0 - 4.0, fy * lh - PW.1 / 2.0 - 4.0, PW.0 + 8.0, PW.1 + 8.0]));
        }
    }
    let gap_box = |hz: bool, from: f32, to: f32, cross: f32| -> [f32; 4] {
        let (a, b) = (from.min(to), from.max(to));
        if hz { [a - 4.0, cross - 14.0, b - a + 8.0, 28.0] } else { [cross - 50.0, a - 4.0, 100.0, b - a + 8.0] }
    };
    if e.guide_screen == name {
        for g in &e.guides { let r = [g[0] - 1.0, g[1] - 1.0, g[2].max(1.0) + 2.0, g[3].max(1.0) + 2.0]; out.push((key(&|h| bits(h, &r)), r)); }
        for m in &e.measures { let r = gap_box(m.h, m.from, m.to, m.cross); out.push((key(&|h| { 7u8.hash(h); bits(h, &r); }), r)); }
    }
    if e.distances() {
        let r = match e.drag {
            Some(Drag::Move { i, .. }) if e.screen_of(i) == name => { let g = geo(&e.items[i], lw, lh); Some([g.x, g.y, g.bw, g.bh]) }
            Some(Drag::Card { kind, out: true, x, y, .. }) if e.guide_screen == name => { let (w, h) = wspec::default_size(kind, ""); Some([x, y, w, h]) }
            _ => None,
        };
        if let Some(r) = r {
            for b in [gap_box(true, 0.0, lw, r[1] + r[3] / 2.0), gap_box(false, 0.0, lh, r[0] + r[2] / 2.0)] { out.push((key(&|h| { 9u8.hash(h); bits(h, &r); }), b)); }
        }
    }
    out
}

/// boxes that overlap made one, till none do (a few boxes drawn again, not the screen)
pub fn merge(mut v: Vec<[i32; 4]>) -> Vec<[i32; 4]> {
    v.retain(|r| r[2] > 0 && r[3] > 0);
    loop {
        let mut hit = None;
        'find: for a in 0..v.len() { for b in a + 1..v.len() {
            let (p, q) = (v[a], v[b]);
            if !(p[0] <= q[0] + q[2] && q[0] <= p[0] + p[2] && p[1] <= q[1] + q[3] && q[1] <= p[1] + p[3]) { continue; }
            // (two that only touch at a corner stay two: one box round both would be mostly neither)
            let (x0, y0) = (p[0].min(q[0]), p[1].min(q[1]));
            let both = ((p[0] + p[2]).max(q[0] + q[2]) - x0) as i64 * ((p[1] + p[3]).max(q[1] + q[3]) - y0) as i64;
            if both * 2 <= (p[2] as i64 * p[3] as i64 + q[2] as i64 * q[3] as i64) * 3 { hit = Some((a, b)); break 'find; }
        } }
        let Some((a, b)) = hit else { break };
        let q = v.remove(b);
        let p = v[a];
        let (x0, y0) = (p[0].min(q[0]), p[1].min(q[1]));
        v[a] = [x0, y0, (p[0] + p[2]).max(q[0] + q[2]) - x0, (p[1] + p[3]).max(q[1] + q[3]) - y0];
    }
    v
}

/// a pixel (premultiplied) `k` of 256 as solid: its four bytes two by two in one multiply each
#[inline(always)]
fn fade(p: u32, k: u32) -> u32 { (((p & 0x00ff_00ff) * k >> 8) & 0x00ff_00ff) | ((((p >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00) }
/// one pixel over another (both premultiplied, alpha the top byte)
#[inline(always)]
fn over(s: u32, d: u32) -> u32 { let a = s >> 24; s.wrapping_add(fade(d, 256 - a - (a >> 7))) }

/// a picture laid over rows of `out` (`w` px wide, its first row the screen's `row0`), inside `clip`:
/// its top-left at (x0, y0) when whole, `sc` its size about (gx, gy), `a` solid
#[allow(clippy::too_many_arguments)]
fn lay(out: &mut [u8], w: i32, row0: i32, clip: [i32; 4], src: &Pixmap, x0: f32, y0: f32, gx: f32, gy: f32, sc: f32, a: f32) {
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let k = (a.clamp(0.0, 1.0) * 256.0) as u32;
    if k == 0 || sc <= 0.0 { return; }
    let whole = sc == 1.0;
    let (dx0, dy0) = if whole { (x0.round(), y0.round()) } else { (gx + (x0 - gx) * sc, gy + (y0 - gy) * sc) };
    let (ax, ay) = ((dx0.floor() as i32).max(clip[0]), (dy0.floor() as i32).max(clip[1]));
    let (bx, by) = (((dx0 + sw as f32 * sc).ceil() as i32).min(clip[0] + clip[2]), ((dy0 + sh as f32 * sc).ceil() as i32).min(clip[1] + clip[3]));
    if ax >= bx || ay >= by { return; }
    // (each pixel from the one it shows: the columns worked out once)
    let cols: Vec<u32> = if whole { Vec::new() } else { (ax..bx).map(|x| { let u = ((x as f32 + 0.5 - dx0) / sc).floor() as i32; if u < 0 || u >= sw { u32::MAX } else { u as u32 * 4 } }).collect() };
    let sd = src.data();
    let px = |b: &[u8]| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
    for y in ay..by {
        let v = if whole { y - dy0 as i32 } else { ((y as f32 + 0.5 - dy0) / sc).floor() as i32 };
        if v < 0 || v >= sh { continue; }
        let srow = &sd[(v * sw * 4) as usize..((v + 1) * sw * 4) as usize];
        let o = (((y - row0) * w + ax) * 4) as usize;
        let drow = &mut out[o..o + ((bx - ax) * 4) as usize];
        if whole {
            let u0 = ((ax - dx0 as i32) * 4) as usize;
            for (d, sp) in drow.chunks_exact_mut(4).zip(srow[u0..].chunks_exact(4)) {
                let mut p = px(sp);
                if p == 0 { continue; }
                if k < 256 { p = fade(p, k); }
                let v = if p >> 24 == 255 { p } else { over(p, px(d)) };
                d.copy_from_slice(&v.to_ne_bytes());
            }
        } else {
            for (d, &u) in drow.chunks_exact_mut(4).zip(&cols) {
                if u == u32::MAX { continue; }
                let mut p = px(&srow[u as usize..u as usize + 4]);
                if p == 0 { continue; }
                if k < 256 { p = fade(p, k); }
                let v = if p >> 24 == 255 { p } else { over(p, px(d)) };
                d.copy_from_slice(&v.to_ne_bytes());
            }
        }
    }
}

/// the panel something to press is on
fn part_of(h: &Hit) -> Option<Part> {
    Some(match h {
        Hit::Bar | Hit::Look(_) | Hit::Picture(_) | Hit::Turn(_) | Hit::Tune | Hit::Remove(_) => Part::Bar,
        Hit::Panel | Hit::Face(_) | Hit::Group(_) | Hit::Toggle(_) | Hit::Slide(_) | Hit::Less(_) | Hit::More(_) | Hit::Drop(_) | Hit::Choice(..) | Hit::Colour(..) | Hit::Field(_) | Hit::FileChoose(_) | Hit::FileClear(_) | Hit::Recent(..) | Hit::AppUp(..) | Hit::AppDel(..) => Part::Opts,
        Hit::DropItem(_) | Hit::DropList | Hit::DropBar => Part::List,
        Hit::CpOpen(_) => Part::Opts,
        Hit::Cp(_) => Part::Pick,
        Hit::OptBar => Part::Opts,
        Hit::Tool | Hit::Mode(_) | Hit::Screen | Hit::Add | Hit::Presets | Hit::Grid | Hit::GridSize | Hit::Distances | Hit::Reset | Hit::Done => Part::Tool,
        Hit::Strip | Hit::Cat(_) | Hit::Card(_) => Part::Add,
        Hit::Preset(_) => Part::Presets,
        _ => return None,
    })
}
/// a key for what a panel shows: it's drawn again when this differs
fn keyed(v: &dyn std::fmt::Debug) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{v:?}").hash(&mut h);
    h.finish() | 1
}

impl Sheet {
    /// where its picture lands on the screen (px), as it's laid now
    fn land(&self, s: f32) -> [i32; 4] {
        let l = self.laid;
        if l.a <= 0.003 { return [0, 0, 0, 0]; }
        let (x0, y0, gx, gy) = self.place(s);
        let (dx0, dy0) = (gx + (x0 - gx) * l.sc, gy + (y0 - gy) * l.sc);
        let (ax, ay) = (dx0.floor() as i32, dy0.floor() as i32);
        [ax, ay, (dx0 + self.px.width() as f32 * l.sc).ceil() as i32 - ax, (dy0 + self.px.height() as f32 * l.sc).ceil() as i32 - ay]
    }
    /// its picture's top-left and the point it grows from (px)
    fn place(&self, s: f32) -> (f32, f32, f32, f32) {
        let l = self.laid;
        let (dx, dy) = ((l.dx * s).round(), (l.dy * s).round());
        (self.org.0 * s + dx, self.org.1 * s + dy, (self.bx[0] + self.bx[2] * self.grow.0) * s + dx, (self.bx[1] + self.bx[3] * self.grow.1) * s + dy)
    }
}

impl Default for Stage { fn default() -> Stage { Stage::new() } }

impl Stage {
    pub fn new() -> Stage {
        Stage { scene: None, size: (0, 0), s: 1.0, parts: Vec::new(), settled: 0, gens: Default::default(), scene_zones: Vec::new(), sheets: Default::default(), leaving: Vec::new(), motion: Motion::default(), pal: None, uid: 0, veil: 0.0, zones: Vec::new(), moving: false, drew: 0 }
    }

    /// closed and faded away: nothing of it shows any more
    pub fn gone(&self) -> bool { self.veil <= 0.003 }
    /// how solid the editor is now (0..1: fading in or out)
    pub fn veil(&self) -> f32 { self.veil }

    /// a panel put, or, with no box, sent away. Drawn anew when what it shows (`key`) changed or
    /// something on it is still moving
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, part: Part, tag: usize, key: u64, bx: Option<[f32; 4]>, grow: (f32, f32), p: &mut Painter, s: f32, salt: usize, draw: impl FnOnce(&mut Ui, &mut Vec<Zone>)) {
        let at = part as usize;
        // (gone, or another one's now: the one there fades out where it is)
        if self.sheets[at].as_ref().is_some_and(|sh| bx.is_none() || sh.tag != tag) {
            if let Some(mut sh) = self.sheets[at].take() { sh.want = false; sh.zones.clear(); sh.back = None; if sh.plain { self.forget(&sh); } else { self.leaving.push(sh); } }
        }
        let Some(bx) = bx else { return };
        if self.sheets[at].as_ref().is_some_and(|sh| sh.key == key && !sh.inner) { return; }
        let org = ((bx[0] - ROOM).floor(), (bx[1] - ROOM).floor());
        let (pw, ph) = ((((bx[0] + bx[2] + ROOM - org.0) * s).ceil() as u32).max(1), (((bx[1] + bx[3] + ROOM - org.1) * s).ceil() as u32).max(1));
        let Some(mut px) = Pixmap::new(pw, ph) else { return };
        let mut zones = Vec::new();
        let Some(pal) = self.pal else { return };
        let mut back: Back = self.sheets[at].as_mut().and_then(|sh| sh.back.take());
        self.motion.moving = false;
        {
            let mut ui = Ui { p, pm: px.as_mut(), s, ox: org.0, oy: org.1, c: pal, m: &mut self.motion, salt, back: Some(&mut back) };
            draw(&mut ui, &mut zones);
        }
        let inner = self.motion.moving;
        self.drew += 1;
        match &mut self.sheets[at] {
            Some(sh) => { sh.px = px; sh.org = org; sh.bx = bx; sh.grow = grow; sh.zones = zones; sh.inner = inner; sh.fresh = true; sh.key = key; sh.back = back; }
            None => {
                self.uid += 1;
                let uid = self.uid;
                let plain = part == Part::Ghost;
                // (new: it pops in from nothing, where it goes)
                self.motion.set(mid("show", uid), 0.0); self.motion.set(mid("fade", uid), 0.0);
                self.motion.set(mid("gx", uid), bx[0]); self.motion.set(mid("gy", uid), bx[1]);
                self.sheets[at] = Some(Sheet { uid, tag, key, back, px, org, bx, grow, zones, want: true, inner, fresh: true, plain, laid: Laid { dx: 0.0, dy: 0.0, sc: 1.0, a: 0.0 }, rect: [0, 0, 0, 0] });
            }
        }
    }

    fn forget(&mut self, sh: &Sheet) { for k in ["show", "fade", "gx", "gy"] { self.motion.forget(mid(k, sh.uid)); } }

    /// brought up to date. `fresh`: something happened (the pointer, a key, what's edited), else
    /// only what's on its way moves on; `shut`: it's closing. Returns the boxes (px) that changed
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, p: &mut Painter, w: u32, h: u32, s: f32, e: &mut Edit, name: &str, ctx: &crate::widgets::Ctx, fresh: bool, shut: bool) -> Vec<[i32; 4]> {
        let (lw, lh) = (w as f32 / s, h as f32 / s);
        let full = [0, 0, w as i32, h as i32];
        let mut all = false;
        if self.scene.as_ref().is_none_or(|x| x.width() != w || x.height() != h) || self.s != s {
            self.scene = Pixmap::new(w, h);
            self.parts.clear();
            (self.size, self.s, all) = ((w, h), s, true);
        }
        if self.scene.is_none() { return Vec::new(); }
        // (a drag let go since the last frame: the whole scene once, from nothing)
        if self.settled != e.settled { self.settled = e.settled; self.parts.clear(); all = true; }
        let pal = pal_of(p);
        self.pal = Some(pal);
        let mut dirty: Vec<[i32; 4]> = Vec::new();
        let mut moving = false;
        // the whole of it fading in, or out
        self.motion.moving = false;
        let veil = if shut { self.motion.to(mid("veil", 0), 0.0, 180.0, OUT_CUBIC) } else { self.motion.arrive(mid("veil", 0), 0.0, 1.0, 0.0, 200.0, OUT_CUBIC) };
        moving |= self.motion.moving;
        // (every pixel changes with it, though nothing's drawn again for it)
        let veiled = (veil - self.veil).abs() > 0.0005;
        self.veil = veil;
        self.drew = 0;

        // the scene: only where it differs from what it was drawn from
        if fresh || all {
            let parts = scene_parts(e, name, lw, lh, &mut self.gens);
            let rects = if all || self.parts.is_empty() { vec![full] } else {
                let mut v: Vec<[f32; 4]> = Vec::new();
                for a in &self.parts { if !parts.contains(a) { v.push(a.1); } }
                for a in &parts { if !self.parts.contains(a) { v.push(a.1); } }
                let px: Vec<[i32; 4]> = v.iter().map(|r| {
                    let (x0, y0) = (((r[0] * s).floor() as i32).max(0), ((r[1] * s).floor() as i32).max(0));
                    let (x1, y1) = ((((r[0] + r[2]) * s).ceil() as i32).min(w as i32), (((r[1] + r[3]) * s).ceil() as i32).min(h as i32));
                    [x0, y0, x1 - x0, y1 - y0]
                }).collect();
                let m = merge(px);
                // (most of the screen anyway: all of it at once)
                if m.iter().map(|r| r[2] as i64 * r[3] as i64).sum::<i64>() * 2 > w as i64 * h as i64 { vec![full] } else { m }
            };
            self.parts = parts;
            for (n, r) in rects.iter().enumerate() {
                let mut zones = Vec::new();
                let Some(sc) = self.scene.as_mut() else { break };
                if *r == full {
                    let mut ui = Ui { p, pm: sc.as_mut(), s, ox: 0.0, oy: 0.0, c: pal, m: &mut self.motion, salt: 0, back: None };
                    scene(&mut ui, e, name, ctx, lw, lh, &mut zones);
                } else if let Some(mut px) = Pixmap::new(r[2] as u32, r[3] as u32) {
                    {
                        let mut ui = Ui { p, pm: px.as_mut(), s, ox: r[0] as f32 / s, oy: r[1] as f32 / s, c: pal, m: &mut self.motion, salt: 0, back: None };
                        scene(&mut ui, e, name, ctx, lw, lh, &mut zones);
                    }
                    let (row, sw) = ((r[2] * 4) as usize, w as usize * 4);
                    let dst = sc.data_mut();
                    for (y, line) in px.data().chunks_exact(row).enumerate() { let o = (r[1] as usize + y) * sw + r[0] as usize * 4; dst[o..o + row].copy_from_slice(line); }
                }
                if n == 0 { self.scene_zones = zones; }
            }
            dirty.extend(rects);
        }

        // the panels: each drawn anew only when what it shows changed (worked out when something
        // happened), or while something on it is still moving
        let inner = |st: &Stage, part: Part| st.sheets[part as usize].as_ref().is_some_and(|sh| sh.inner);
        let old = |st: &Stage, part: Part| st.sheets[part as usize].as_ref().map_or(0, |sh| sh.key);
        let here = name == e.focused && !shut;
        let hov = |part: Part| e.hover.filter(|h| part_of(h) == Some(part));
        let (hb, ho, ht, ha, hp, hl) = (hov(Part::Bar), hov(Part::Opts), hov(Part::Tool), hov(Part::Add), hov(Part::Presets), hov(Part::List));
        let drop_now = e.drop.as_ref().map(|d| d.what.clone());
        if fresh || inner(self, Part::Bar) || inner(self, Part::Opts) {
            let l = if shut { None } else { chosen_lay(p, s, e, name, lw, lh) };
            if l.as_ref().is_some_and(|l| l.panel.is_none()) { e.opt_room = 0.0; }
            let (tag, dock) = l.as_ref().map_or((0, 'u'), |l| (l.i, l.dock));
            let grow = if dock == 'r' { (1.0, 0.0) } else { (0.0, 0.0) };
            let (kb, ko) = if !fresh { (old(self, Part::Bar), old(self, Part::Opts)) } else { match &l {
                Some(l) => (
                    keyed(&(l.i, &l.kind, e.items[l.i]["face"].as_str(), l.bar, hb)),
                    keyed(&(l.i, l.panel, e.opt_scroll, ho, l.rows.iter().map(|r| (r.0.key.as_str(), r.1.to_string(), r.2)).collect::<Vec<_>>(), e.field.as_ref().map(|f| (f.k, f.kind as u8, f.buf.as_str())), &drop_now, format!("{:?}", e.drag), e.thumbs.len(), e.previews.len(), l.gal.tab, e.cpick.as_ref().map(|c| (c.row, c.code())))),
                ),
                None => (0, 0),
            } };
            self.put(Part::Opts, tag, ko, l.as_ref().and_then(|l| l.panel), grow, p, s, tag + 1, |ui, z| if let Some(l) = &l { opts(ui, e, l, ctx, z) });
            self.put(Part::Bar, tag, kb, l.as_ref().map(|l| l.bar), grow, p, s, tag + 1, |ui, z| if let Some(l) = &l { bar(ui, e, l, z) });
        }
        if fresh || inner(self, Part::Tool) {
            let t = here.then(|| tool_lay(p, s, e, name, lw));
            let k = if !fresh { old(self, Part::Tool) } else { t.as_ref().map_or(0, |t| keyed(&(format!("{:?}", t.parts), t.short, t.total, t.hint, e.lock, e.grid(), &drop_now, ht, lw))) };
            self.put(Part::Tool, 0, k, t.as_ref().map(|t| tool_box(t, lw)), (0.5, 0.0), p, s, 0, |ui, z| if let Some(t) = &t { toolbar(ui, e, t, lw, z) });
        }
        if fresh || inner(self, Part::Add) {
            let bx = (here && e.adding).then(|| add_box(e, lw, lh));
            let k = if !fresh { old(self, Part::Add) } else { keyed(&(bx, e.cat, e.strip_scroll, ha, format!("{:?}", e.drag.filter(|d| matches!(d, Drag::Card { .. })).map(|d| match d { Drag::Card { kind, .. } => kind, _ => "" })), e.previews.len())) };
            self.put(Part::Add, 0, k, bx, (0.5, 1.0), p, s, 0, |ui, z| if let Some(b) = bx { add_strip(ui, e, ctx, b, z) });
        }
        if fresh || inner(self, Part::Presets) {
            let bx = if here && e.presets_open { preset_box(e, lw, lh) } else { None };
            let k = if !fresh { old(self, Part::Presets) } else { keyed(&(bx, hp)) };
            self.put(Part::Presets, 0, k, bx, (0.5, 1.0), p, s, 0, |ui, z| if let Some(b) = bx { preset_strip(ui, e, b, z) });
        }
        if fresh {
            // (a card dragged out of the strip: the widget itself, see-through, where it will land)
            let ghost = match e.drag { Some(Drag::Card { kind, out: true, x, y, .. }) if e.guide_screen == name && !shut => Some((kind, x, y)), _ => None };
            if let Some((kind, _, _)) = ghost {
                let key = format!("ghost:{kind}");
                if !e.previews.contains_key(&key) { if let Some(px) = preview(p, kind, s, ctx, None) { e.previews.insert(key, px); } }
            }
            let bx = ghost.map(|(kind, x, y)| { let (gw, gh) = wspec::default_size(kind, ""); [x - 6.0, y - 6.0, gw + 12.0, gh + 12.0] });
            self.put(Part::Ghost, 0, keyed(&ghost), bx, (0.5, 0.5), p, s, 0, |ui, _| if let (Some((kind, x, y)), Some(b)) = (ghost, bx) {
                if let Some(px) = e.previews.get(&format!("ghost:{kind}")) { crate::draw::blit_over(&mut ui.pm, px, ((x - ui.ox) * ui.s).round() as i32, ((y - ui.oy) * ui.s).round() as i32, None); }
                let c = ui.c;
                ui.outline(b, None, c.accent, 2.0);
            });
        }
        if fresh || inner(self, Part::List) {
            let l = if shut { None } else { list_lay(p, s, e, name, lw, lh) };
            let (tag, up) = l.as_ref().map_or((0, false), |l| (l.tag, l.up));
            // (a font list: drawn again as the names in their own fonts come)
            let names = l.as_ref().is_some_and(|l| l.fonts).then(|| crate::draw::NAMES_GEN.load(std::sync::atomic::Ordering::SeqCst));
            let k = if !fresh { old(self, Part::List) } else { l.as_ref().map_or(0, |l| keyed(&(l.bx, l.items.len(), &l.cur, &l.filter, e.drop.as_ref().map(|d| d.scroll), hl, matches!(e.drag, Some(Drag::Bar { list: true, .. })), names))) };
            self.put(Part::List, tag, k, l.as_ref().map(|l| l.bx), (0.5, if up { 1.0 } else { 0.0 }), p, s, 0, |ui, z| if let Some(l) = &l { drop_list(ui, e, l, z) });
        }

        // a colour setting's picker: over everything, by its button
        if fresh || inner(self, Part::Pick) {
            let c = if shut || e.cp_screen != name { None } else { e.cpick.clone() };
            let bounds = (8.0, 8.0, lw - 8.0, lh - 8.0);
            let bx = c.as_ref().map(|c| { let b = c.card(bounds); [b.0, b.1, b.2, b.3] });
            let typing = e.field.as_ref().filter(|f| f.kind == FieldKind::Hex && c.as_ref().is_some_and(|c| c.row == f.k)).map(|f| f.buf.clone());
            let k = if !fresh { old(self, Part::Pick) } else { keyed(&(bx, c.as_ref().map(|c| (c.row, c.code(), c.h.to_bits())), &typing, e.hover.filter(|h| matches!(h, Hit::Cp(_))))) };
            let tag = c.as_ref().map_or(0, |c| c.row);
            self.put(Part::Pick, tag, k, bx, (0.5, 0.0), p, s, 0, |ui, z| if let Some(c) = &c { pick_card(ui, e, c, typing, bounds, z) });
        }

        // each panel where it is now on its way (in: from 94 % of its size; out the same way)
        let zoom = crate::fx::kind().is_none();
        self.motion.moving = false;
        let m = &mut self.motion;
        for sh in self.leaving.iter_mut().chain(self.sheets.iter_mut().flatten()) {
            let (k, ko) = if sh.plain { (1.0, 1.0) }
                else if sh.want { (m.to(mid("show", sh.uid), 1.0, 320.0, ENTER), m.to(mid("fade", sh.uid), 1.0, 320.0, OUT_CUBIC)) }
                else { (m.to(mid("show", sh.uid), 0.0, 180.0, EXIT), m.to(mid("fade", sh.uid), 0.0, 180.0, OUT_CUBIC)) };
            // (it glides to where it's moved while it's there)
            let (gx, gy) = if sh.want && !sh.plain { (m.to(mid("gx", sh.uid), sh.bx[0], 280.0, OUT_CUBIC), m.to(mid("gy", sh.uid), sh.bx[1], 280.0, OUT_CUBIC)) } else { (sh.bx[0] + sh.laid.dx, sh.bx[1] + sh.laid.dy) };
            let laid = Laid { dx: gx - sh.bx[0], dy: gy - sh.bx[1], sc: if zoom { 0.94 + 0.06 * k } else { 1.0 }, a: ko };
            if sh.fresh || laid != sh.laid {
                dirty.push(sh.rect);
                sh.laid = laid;
                sh.rect = sh.land(s);
                dirty.push(sh.rect);
            }
            sh.fresh = false;
        }
        moving |= self.motion.moving;
        // (faded right out: gone)
        let mut k = 0;
        while k < self.leaving.len() {
            if self.leaving[k].laid.a <= 0.003 { let sh = self.leaving.remove(k); self.forget(&sh); } else { k += 1; }
        }
        moving |= self.sheets.iter().flatten().any(|sh| sh.inner);

        self.zones.clear();
        self.zones.extend(self.scene_zones.iter().copied());
        for part in ORDER { if let Some(sh) = &self.sheets[part as usize] { if sh.want { self.zones.extend(sh.zones.iter().copied()); } } }
        self.moving = moving;
        if all || veiled { return vec![full]; }
        let clipped: Vec<[i32; 4]> = dirty.iter().map(|r| { let (x0, y0) = (r[0].max(0), r[1].max(0)); [x0, y0, (r[0] + r[2]).min(w as i32) - x0, (r[1] + r[3]).min(h as i32) - y0] }).collect();
        merge(clipped)
    }

    /// the picture's part `r` (px) laid into the screen's buffer
    pub fn compose(&self, out: &mut [u8], r: [i32; 4]) {
        let w = self.size.0 as i32;
        if r[2] <= 0 || r[3] <= 0 || out.len() < (self.size.0 * self.size.1 * 4) as usize { return; }
        let rows = &mut out[(r[1] * w * 4) as usize..((r[1] + r[3]) * w * 4) as usize];
        // (a big part, the whole screen fading: its rows shared out, each band on its own thread)
        let n = if r[2] as i64 * r[3] as i64 > 700_000 { 4 } else { 1 };
        if n == 1 { self.band(rows, r[1], r); return; }
        std::thread::scope(|sc| {
            let mut rest = rows;
            let mut y = r[1];
            for i in 0..n {
                let hh = if i == n - 1 { r[1] + r[3] - y } else { r[3] / n };
                let (a, b) = rest.split_at_mut((hh * w * 4) as usize);
                rest = b;
                let (yy, rr) = (y, [r[0], y, r[2], hh]);
                sc.spawn(move || self.band(a, yy, rr));
                y += hh;
            }
        });
    }

    /// rows of the picture: `out`'s first row is the screen's `row0`
    fn band(&self, out: &mut [u8], row0: i32, r: [i32; 4]) {
        let Some(scene) = &self.scene else { return };
        let w = self.size.0 as i32;
        let sd = scene.data();
        let len = (r[2] * 4) as usize;
        for y in r[1]..r[1] + r[3] {
            let (a, o) = (((y * w + r[0]) * 4) as usize, (((y - row0) * w + r[0]) * 4) as usize);
            out[o..o + len].copy_from_slice(&sd[a..a + len]);
        }
        for sh in self.leaving.iter().chain(ORDER.iter().filter_map(|p| self.sheets[*p as usize].as_ref())) {
            if sh.laid.a <= 0.003 { continue; }
            let (x0, y0, gx, gy) = sh.place(self.s);
            lay(out, w, row0, r, &sh.px, x0, y0, gx, gy, sh.laid.sc, sh.laid.a);
        }
        if self.veil < 0.999 {
            let k = (self.veil.clamp(0.0, 1.0) * 256.0) as u32;
            for y in r[1]..r[1] + r[3] {
                let o = (((y - row0) * w + r[0]) * 4) as usize;
                for px in out[o..o + len].chunks_exact_mut(4) {
                    let v = u32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
                    px.copy_from_slice(&fade(v, k).to_ne_bytes());
                }
            }
        }
    }
}

