//! The screenshot editor (the shell's capture/ShotEditor.qml; Settings → Screenshots → Editor:
//! Monolith's own): draw on a shot, then save, copy or pin it. Tools: pen, highlighter, line,
//! arrow, box, oval, text, numbered steps, pixelate (hides what's under it) and crop. Seven
//! colours and three widths; undo and redo.
//! The picture is edited at its own pixel size and shown scaled to fit; saving draws it at that
//! size, then crops it.

use tiny_skia::{Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Rect, Stroke, Transform};

use crate::cc::glyph_f;
use crate::draw::Painter;

pub const PALETTE: [(u8, u8, u8); 7] = [(0xff, 0x4d, 0x4f), (0xff, 0xb0, 0x20), (0x3d, 0xdc, 0x84), (0x3b, 0x82, 0xf6), (0xa8, 0x55, 0xf7), (0xff, 0xff, 0xff), (0x11, 0x11, 0x11)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool { Pen, Hl, Line, Arrow, Rect, Ellipse, Text, Step, Blur, Crop }

const TOOLS: [(Tool, &str); 10] = [(Tool::Pen, "draw"), (Tool::Hl, "ink_highlighter"), (Tool::Line, "horizontal_rule"), (Tool::Arrow, "arrow_outward"), (Tool::Rect, "crop_square"),
    (Tool::Ellipse, "circle"), (Tool::Text, "title"), (Tool::Step, "counter_1"), (Tool::Blur, "blur_on"), (Tool::Crop, "crop")];

/// something drawn: its points in the picture's pixels (a pen's all of them; two for the rest; a
/// text's or a step's place), its colour and width
#[derive(Clone, PartialEq, Debug)]
pub struct Shape { pub t: Tool, pub c: (u8, u8, u8), pub s: f32, pub pts: Vec<f32>, pub text: String, pub n: u32 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Tool(Tool), Colour(usize), Size(usize), Undo, Redo, Pin, Copy, Save, Close, Stage }

/// what a key or a click asks of the shell
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { None, Close, Save, Copy, Pin }

type Past = (Vec<Shape>, Option<[f32; 4]>);

pub struct Editor {
    pub file: String,
    /// where Save puts it
    pub out: String,
    /// the picture (red, green, blue: as its file has it)
    pub img: Pixmap,
    /// the picture as it's shown: fitted, in the buffers' order (made again when its size changes)
    shown: Option<Pixmap>,
    pub shapes: Vec<Shape>,
    past: Vec<Past>,
    future: Vec<Past>,
    /// the crop, in the picture's pixels (x, y, w, h)
    pub crop: Option<[f32; 4]>,
    pub tool: Tool,
    pub colour: usize,
    pub size: usize,
    /// the shape being drawn
    pub drawing: Option<Shape>,
    /// the text being typed (which shape)
    pub editing: Option<usize>,
    pub hover: Option<Hit>,
    pub busy: bool,
    /// which editor this is: a save's answer is for the one that asked (#842)
    pub id: u64,
    /// what the save on its way has (None: none is): drawn on since, it isn't all of it (#843)
    sent: Option<Past>,
    /// how the picture sits in the window: its scale, its top-left corner (logical)
    view: (f32, f32, f32),
}

/// a two-point shape's box (either way round)
fn norm(p: &[f32]) -> [f32; 4] {
    if p.len() < 4 { return [0.0; 4]; }
    [p[0].min(p[2]), p[1].min(p[3]), (p[2] - p[0]).abs(), (p[3] - p[1]).abs()]
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

impl Editor {
    pub fn new(file: &str, out: &str) -> Option<Editor> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let img = crate::wall::decode(&std::path::PathBuf::from(file))?;
        Some(Editor { file: file.to_string(), out: out.to_string(), img, shown: None, shapes: Vec::new(), past: Vec::new(), future: Vec::new(), crop: None, tool: Tool::Arrow, colour: 0, size: 1,
            drawing: None, editing: None, hover: None, busy: false, id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), sent: None, view: (1.0, 0.0, 0.0) })
    }

    /// anything drawn, cropped or undone since it opened (what Redo would bring back too, and a
    /// shape being drawn (#845)): work that would be lost
    pub fn changed(&self) -> bool { !self.shapes.is_empty() || self.crop.is_some() || !self.past.is_empty() || !self.future.is_empty() || self.drawing.is_some() }

    /// its picture on its way to the disk
    pub fn saving(&mut self) { self.busy = true; self.sent = Some((self.shapes.clone(), self.crop)); }
    /// the answer: saved there, or not. True: all of it is saved, it can close
    pub fn saved(&mut self, to: Option<&str>) -> bool {
        self.busy = false;
        let sent = self.sent.take();
        let Some(to) = to else { return false };
        // (its own file from now on: the next Save goes over that one)
        self.file = to.to_string();
        self.out = to.to_string();
        self.drawing.is_none() && self.editing.is_none() && sent.is_some_and(|(s, c)| s == self.shapes && c == self.crop)
    }
    /// Save goes over the picture it opened (a saved shot edited), not to a new file
    pub fn over(&self) -> bool { self.file == self.out }

    /// a picture wider than 1920 gets thicker lines and bigger text, so they look the same
    fn unit(&self) -> f32 { (self.img.width() as f32 / 1920.0).max(1.0) }
    fn line_w(&self) -> f32 { [3.0, 6.0, 12.0][self.size.min(2)] * self.unit() }
    fn text_s(&self) -> f32 { [7.0, 10.0, 15.0][self.size.min(2)] * self.unit() }

    fn commit(&mut self, next: Vec<Shape>) {
        self.past.push((std::mem::replace(&mut self.shapes, next), self.crop));
        if self.past.len() > 100 { self.past.remove(0); }
        self.future.clear();
    }
    pub fn undo(&mut self) {
        let Some(p) = self.past.pop() else { return };
        self.future.push((std::mem::replace(&mut self.shapes, p.0), self.crop));
        self.crop = p.1;
    }
    pub fn redo(&mut self) {
        let Some(f) = self.future.pop() else { return };
        self.past.push((std::mem::replace(&mut self.shapes, f.0), self.crop));
        self.crop = f.1;
    }

    /// the text being typed is kept (or dropped when it's empty)
    pub fn end_text(&mut self) {
        let Some(i) = self.editing.take() else { return };
        if self.shapes.get(i).is_some_and(|s| s.text.trim().is_empty()) {
            self.shapes.remove(i);
            // (nothing was written: nothing for Undo to take back either, or it did nothing the first time)
            if self.past.last().is_some_and(|(s, c)| *s == self.shapes && *c == self.crop) { self.past.pop(); }
        }
    }

    /// a point of the window in the picture's pixels (kept inside it)
    fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        let (k, vx, vy) = self.view;
        (((x - vx) / k).clamp(0.0, self.img.width() as f32), ((y - vy) / k).clamp(0.0, self.img.height() as f32))
    }

    /// `on_text`: the text the press was in, its caret put there (another one's than the one being
    /// typed, a press on it finishes that as anywhere else: it kept being typed, its caret gone)
    pub fn press(&mut self, hit: Hit, x: f32, y: f32, on_text: Option<&str>) -> Act {
        if hit == Hit::Stage && on_text.is_some_and(|t| self.editing.and_then(|i| self.shapes.get(i)).is_some_and(|s| s.text == t)) { return Act::None; }
        // (typing a text: a click anywhere else finishes it)
        if self.editing.is_some() { self.end_text(); if hit == Hit::Stage { return Act::None; } }
        match hit {
            Hit::Tool(t) => self.tool = t,
            Hit::Colour(i) => self.colour = i,
            Hit::Size(i) => self.size = i,
            Hit::Undo => self.undo(),
            Hit::Redo => self.redo(),
            Hit::Pin => return Act::Pin,
            Hit::Copy => return Act::Copy,
            Hit::Save => return Act::Save,
            Hit::Close => return Act::Close,
            Hit::Stage => {
                let (px, py) = self.pt(x, y);
                let c = PALETTE[self.colour.min(6)];
                match self.tool {
                    Tool::Text => {
                        let mut l = self.shapes.clone();
                        l.push(Shape { t: Tool::Text, c, s: self.text_s(), pts: vec![px, py - 20.0], text: String::new(), n: 0 });
                        self.editing = Some(l.len() - 1);
                        self.commit(l);
                    }
                    Tool::Step => {
                        let n = self.shapes.iter().filter(|s| s.t == Tool::Step).count() as u32 + 1;
                        let mut l = self.shapes.clone();
                        l.push(Shape { t: Tool::Step, c, s: self.text_s(), pts: vec![px, py], text: String::new(), n });
                        self.commit(l);
                    }
                    t => self.drawing = Some(Shape { t, c, s: if t == Tool::Hl { self.line_w() * 3.0 } else { self.line_w() }, pts: vec![px, py, px, py], text: String::new(), n: 0 }),
                }
            }
        }
        Act::None
    }

    pub fn drag(&mut self, x: f32, y: f32) -> bool {
        let (px, py) = self.pt(x, y);
        let Some(d) = &mut self.drawing else { return false };
        if matches!(d.t, Tool::Pen | Tool::Hl) { d.pts.push(px); d.pts.push(py); } else { d.pts.truncate(2); d.pts.push(px); d.pts.push(py); }
        true
    }

    pub fn release(&mut self) -> bool {
        let Some(d) = self.drawing.take() else { return false };
        let r = norm(&[d.pts[0], d.pts[1], d.pts[d.pts.len() - 2], d.pts[d.pts.len() - 1]]);
        if !matches!(d.t, Tool::Pen | Tool::Hl) && r[2] < 3.0 && r[3] < 3.0 { return true; }
        if d.t == Tool::Crop { let l = self.shapes.clone(); self.commit(l); self.crop = Some(r); return true; }
        let mut l = self.shapes.clone();
        l.push(d);
        self.commit(l);
        true
    }

    /// a key: a tool's letter, undo and redo, save and copy, Escape; typing while a text is open
    pub fn key(&mut self, sym: smithay_client_toolkit::seat::keyboard::Keysym, utf8: Option<&str>, ctrl: bool, shift: bool) -> Act {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        if let Some(i) = self.editing {
            // (Ctrl+S and Ctrl+C work while a text is typed: the text ends there and the picture
            // is saved or copied with it; they did nothing till Enter (#72))
            // (with some of it selected Ctrl+C copies that)
            let l = crate::typed::latin(sym);
            let picked = self.shapes.get(i).is_some_and(|s| crate::typed::selection(&s.text).is_some());
            if ctrl && (matches!(l, Keysym::s | Keysym::S) || !picked && matches!(l, Keysym::c | Keysym::C)) {
                self.end_text();
                return if matches!(l, Keysym::s | Keysym::S) { Act::Save } else { Act::Copy };
            }
            match sym {
                Keysym::Return | Keysym::KP_Enter | Keysym::Escape => self.end_text(),
                _ => if let Some(s) = self.shapes.get_mut(i) { crate::typed::edit(&mut s.text, sym, utf8, ctrl, shift, None, 400); },
            }
            return Act::None;
        }
        let letter = utf8.and_then(|t| t.chars().next()).map(|c| c.to_ascii_lowercase());
        match sym {
            Keysym::Escape => { if self.tool == Tool::Crop && self.crop.is_some() { let l = self.shapes.clone(); self.commit(l); self.crop = None; } else { return Act::Close; } }
            Keysym::z | Keysym::Z if ctrl => { if shift { self.redo() } else { self.undo() } }
            Keysym::y | Keysym::Y if ctrl => self.redo(),
            Keysym::c | Keysym::C if ctrl => return Act::Copy,
            Keysym::s | Keysym::S if ctrl => return Act::Save,
            _ if !ctrl => {
                self.tool = match letter { Some('p') => Tool::Pen, Some('h') => Tool::Hl, Some('l') => Tool::Line, Some('a') => Tool::Arrow, Some('r') => Tool::Rect, Some('o') => Tool::Ellipse,
                    Some('t') => Tool::Text, Some('n') => Tool::Step, Some('b') => Tool::Blur, Some('c') => Tool::Crop, _ => return Act::None };
            }
            _ => {}
        }
        Act::None
    }

    /// the picture with its drawing at full size, cropped: what's saved (red, green, blue)
    pub fn flatten(&mut self, p: &mut Painter) -> Option<Pixmap> {
        self.end_text();
        let mut doc = self.img.clone();
        {
            let mut pm = doc.as_mut();
            for s in self.shapes.iter().filter(|s| s.t == Tool::Blur) { let r = norm(&s.pts); pixelate(&mut pm, r[0], r[1], r[2], r[3], 14.0); }
            for s in &self.shapes { ink(&mut pm, s, Transform::identity(), false); }
            for s in &self.shapes { label(p, &mut pm, s, 1.0, 0.0, 0.0, false, false); }
        }
        let Some(c) = self.crop else { return Some(doc) };
        let (w, h) = ((c[2].round() as u32).clamp(1, doc.width()), (c[3].round() as u32).clamp(1, doc.height()));
        let mut out = Pixmap::new(w, h)?;
        crate::draw::blit_over(&mut out.as_mut(), &doc, -(c[0].round() as i32), -(c[1].round() as i32), None);
        Some(out)
    }

    /// the window; where its controls are (logical boxes)
    pub fn paint(&mut self, p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32) -> Vec<(f32, f32, f32, f32, Hit)> {
        let mut hits = Vec::new();
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
        let (wl, hl) = (w as f32 / s, h as f32 / s);
        let c = &p.colors;
        let (text, sub, accent) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent);
        let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
        let container = c.m("surface_container", (20, 20, 20), 1.0);
        let high = c.m("surface_container_high", (26, 26, 26), 1.0);
        let control = c.m("surface_container_highest", (42, 42, 42), 1.0);
        let selected = c.m("secondary_container", (79, 79, 79), 1.0);
        let surface = { let f = c.frame(); if c.roles.contains_key("surface") { c.m("surface", (16, 16, 16), 1.0) } else { Color::from_rgba(f.red(), f.green(), f.blue(), 1.0).unwrap_or(f) } };
        let (ow, oc) = crate::draw::outline(text, accent);
        pm.fill(surface);
        let edge = |pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color| {
            if ow > 0.0 { Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, oc); Painter::pill(pm, (x + ow) * s, (y + ow) * s, (w - 2.0 * ow) * s, (h - 2.0 * ow) * s, (r - ow).max(0.0) * s, fill); }
            else { Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, fill); }
        };
        // ── the toolbar ──
        let m = 12.0;
        edge(&mut pm, m, m, wl - 2.0 * m, 56.0, 16.0, container);
        let (mut x, y) = (m + 8.0, m + 8.0);
        for (t, icon) in TOOLS {
            let on = self.tool == t;
            let hit = Hit::Tool(t);
            if on { Painter::pill(&mut pm, x * s, y * s, 40.0 * s, 40.0 * s, 10.0 * s, accent); }
            else if self.hover == Some(hit) { Painter::pill(&mut pm, x * s, y * s, 40.0 * s, 40.0 * s, 10.0 * s, high); }
            glyph_f(p, &mut pm, icon, x + 20.0, y + 20.0, 20.0, if on { on_accent } else { text }, s, on);
            hits.push((x, y, 40.0, 40.0, hit));
            x += 44.0;
        }
        let sep = |pm: &mut PixmapMut, x: f32| Painter::pill(pm, (x + 4.0) * s, (y + 6.0) * s, 1.0 * s, 28.0 * s, 0.0, alpha(text, 0.14));
        sep(&mut pm, x); x += 13.0;
        for (i, col) in PALETTE.iter().enumerate() {
            let on = self.colour == i;
            let (bw, bc) = if on { (3.0, accent) } else { (1.0, alpha(text, 0.3)) };
            Painter::pill(&mut pm, x * s, (y + 6.0) * s, 28.0 * s, 28.0 * s, 14.0 * s, bc);
            Painter::pill(&mut pm, (x + bw) * s, (y + 6.0 + bw) * s, (28.0 - 2.0 * bw) * s, (28.0 - 2.0 * bw) * s, (14.0 - bw) * s, crate::draw::c(col.0, col.1, col.2, 255));
            hits.push((x, y + 6.0, 28.0, 28.0, Hit::Colour(i)));
            x += 32.0;
        }
        sep(&mut pm, x); x += 13.0;
        for (i, d) in [5.0f32, 9.0, 15.0].iter().enumerate() {
            let hit = Hit::Size(i);
            if self.size == i { Painter::pill(&mut pm, x * s, y * s, 36.0 * s, 40.0 * s, 10.0 * s, selected); }
            else if self.hover == Some(hit) { Painter::pill(&mut pm, x * s, y * s, 36.0 * s, 40.0 * s, 10.0 * s, high); }
            Painter::pill(&mut pm, (x + 18.0 - d / 2.0) * s, (y + 20.0 - d / 2.0) * s, d * s, d * s, d / 2.0 * s, text);
            hits.push((x, y, 36.0, 40.0, hit));
            x += 40.0;
        }
        // ── what to do with it, along the bottom ──
        let by = hl - m - 40.0;
        let icon_b = |p: &mut Painter, pm: &mut PixmapMut, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, x: f32, icon: &str, hit: Hit, on: bool, hov: bool| {
            if hov && on { Painter::pill(pm, x * s, by * s, 40.0 * s, 40.0 * s, 10.0 * s, high); }
            glyph_f(p, pm, icon, x + 20.0, by + 20.0, 20.0, alpha(text, if on { 1.0 } else { 0.4 }), s, false);
            hits.push((x, by, 40.0, 40.0, hit));
        };
        icon_b(p, &mut pm, &mut hits, m, "undo", Hit::Undo, !self.past.is_empty(), self.hover == Some(Hit::Undo));
        icon_b(p, &mut pm, &mut hits, m + 44.0, "redo", Hit::Redo, !self.future.is_empty(), self.hover == Some(Hit::Redo));
        let mut rx = wl - m - 40.0;
        icon_b(p, &mut pm, &mut hits, rx, "close", Hit::Close, true, self.hover == Some(Hit::Close));
        for (label, icon, hit, primary) in [(if self.busy { "Saving…" } else { "Save" }, "save", Hit::Save, true), ("Copy", "content_copy", Hit::Copy, false), ("Pin", "push_pin", Hit::Pin, false)] {
            let bw = (p.width_k(label, 13.0 * s, 5) / s + 24.0 + 32.0).max(96.0);
            rx -= bw + 4.0;
            let hov = self.hover == Some(hit);
            let fill = if primary { accent } else { control };
            let ink_c = if primary { on_accent } else { text };
            Painter::pill(&mut pm, rx * s, by * s, bw * s, 40.0 * s, 10.0 * s, if hov { crate::draw::lerp(fill, Color::from_rgba(ink_c.red(), ink_c.green(), ink_c.blue(), 1.0).unwrap_or(ink_c), 0.08) } else { fill });
            let tw = p.width_k(label, 13.0 * s, 5) / s;
            let tx = rx + (bw - tw - 24.0) / 2.0;
            glyph_f(p, &mut pm, icon, tx + 9.0, by + 20.0, 18.0, ink_c, s, false);
            p.text_k(&mut pm, label, (tx + 24.0) * s, (by + 20.0) * s, 13.0 * s, ink_c, 5);
            hits.push((rx, by, bw, 40.0, hit));
        }
        // (its size, and the keys)
        let (iw, ih) = (self.img.width() as f32, self.img.height() as f32);
        let size = match self.crop { Some(c) => format!("{} × {} (cropped)", c[2].round(), c[3].round()), None => format!("{iw} × {ih}") };
        let mut note = format!("{size}   ·   P pen · H highlight · L line · A arrow · R box · O oval · T text · N steps · B pixelate · C crop · Ctrl+Z undo · Ctrl+S save · Ctrl+C copy · Esc close");
        let room = (rx - 8.0 - (m + 96.0)) * s;
        note = p.fit(&note, 9.0 * s, 0, room);
        p.text_k(&mut pm, &note, (m + 96.0) * s, (by + 20.0) * s, 9.0 * s, sub, 0);
        // ── the picture ──
        let (sx, sy, sw, sh) = (m, m + 56.0 + 10.0, wl - 2.0 * m, by - 10.0 - (m + 56.0 + 10.0));
        Painter::pill(&mut pm, sx * s, sy * s, sw * s, sh * s, 16.0 * s, container);
        let k = ((sw - 32.0) / iw).min((sh - 32.0) / ih).min(1.0).max(0.01);
        let (vw, vh) = (iw * k, ih * k);
        let (vx, vy) = (sx + (sw - vw) / 2.0, sy + (sh - vh) / 2.0);
        self.view = (k, vx, vy);
        let (dw, dh) = (((vw * s).round() as u32).max(1), ((vh * s).round() as u32).max(1));
        if self.shown.as_ref().is_none_or(|v| v.width() != dw || v.height() != dh) {
            self.shown = Pixmap::new(dw, dh).map(|mut v| {
                v.draw_pixmap(0, 0, self.img.as_ref(), &PixmapPaint { quality: if k * s < 0.999 { FilterQuality::Bilinear } else { FilterQuality::Nearest }, ..Default::default() }, Transform::from_scale(dw as f32 / iw, dh as f32 / ih), None);
                for px in v.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
                v
            });
        }
        let (ox, oy) = ((vx * s).round(), (vy * s).round());
        if let Some(v) = &self.shown { crate::draw::blit_over(&mut pm, v, ox as i32, oy as i32, None); }
        let ks = dw as f32 / iw;
        // pixelated areas: the picture under them in big blocks
        for sh_ in self.shapes.iter().chain(self.drawing.iter()).filter(|x| x.t == Tool::Blur) {
            let r = norm(&sh_.pts);
            pixelate(&mut pm, ox + r[0] * ks, oy + r[1] * ks, r[2] * ks, r[3] * ks, 14.0 * ks);
        }
        let tr = Transform::from_scale(ks, ks).post_translate(ox, oy);
        for sh_ in self.shapes.iter().chain(self.drawing.iter()) { ink(&mut pm, sh_, tr, true); }
        for (i, sh_) in self.shapes.iter().enumerate() { label(p, &mut pm, sh_, ks, ox, oy, true, self.editing == Some(i)); }
        // the crop: everything outside it darkened (not part of the saved picture)
        let cropping = self.drawing.as_ref().filter(|d| d.t == Tool::Crop).map(|d| norm(&d.pts)).or(self.crop);
        if let Some(c) = cropping {
            let dim = Color::from_rgba8(0, 0, 0, 140);
            let (cx, cy, cw, ch) = (ox + c[0] * ks, oy + c[1] * ks, c[2] * ks, c[3] * ks);
            let (fw, fh) = (dw as f32, dh as f32);
            for (x, y, w, h) in [(ox, oy, fw, cy - oy), (ox, cy + ch, fw, oy + fh - cy - ch), (ox, cy, cx - ox, ch), (cx + cw, cy, ox + fw - cx - cw, ch)] {
                if let Some(r) = Rect::from_xywh(x, y, w.max(0.0), h.max(0.0)) { let mut paint = Paint::default(); paint.set_color(dim); pm.fill_rect(r, &paint, Transform::identity(), None); }
            }
            crate::draw::frame_line(&mut pm, cx, cy, cw, ch, 2.0 * s, s, accent);
        }
        hits.push((vx, vy, vw, vh, Hit::Stage));
        hits
    }
}

/// a drawn line, arrow, box or oval (text, steps and pixelated areas are drawn by their own)
fn ink(pm: &mut PixmapMut, sh: &Shape, tr: Transform, swap: bool) {
    if matches!(sh.t, Tool::Blur | Tool::Text | Tool::Step | Tool::Crop) || sh.pts.len() < 4 { return; }
    let p = &sh.pts;
    let a = if sh.t == Tool::Hl { 97 } else { 255 };
    let col = if swap { Color::from_rgba8(sh.c.2, sh.c.1, sh.c.0, a) } else { Color::from_rgba8(sh.c.0, sh.c.1, sh.c.2, a) };
    let mut paint = Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    let stroke = Stroke { width: sh.s, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let mut pb = PathBuilder::new();
    match sh.t {
        Tool::Pen | Tool::Hl => {
            pb.move_to(p[0], p[1]);
            for q in p[2..].chunks_exact(2) { pb.line_to(q[0], q[1]); }
            // (a dot: a click that didn't move)
            if p.len() == 4 && p[0] == p[2] && p[1] == p[3] { pb.line_to(p[0] + 0.01, p[1]); }
        }
        Tool::Line | Tool::Arrow => { pb.move_to(p[0], p[1]); pb.line_to(p[2], p[3]); }
        Tool::Rect => { let r = norm(p); if let Some(rc) = Rect::from_xywh(r[0], r[1], r[2].max(0.01), r[3].max(0.01)) { pb.push_rect(rc); } }
        Tool::Ellipse => { let r = norm(p); if let Some(rc) = Rect::from_xywh(r[0], r[1], r[2].max(0.01), r[3].max(0.01)) { pb.push_oval(rc); } }
        _ => {}
    }
    if let Some(path) = pb.finish() { pm.stroke_path(&path, &paint, &stroke, tr, None); }
    if sh.t == Tool::Arrow {
        let ang = (p[3] - p[1]).atan2(p[2] - p[0]);
        let l = sh.s * 4.0;
        let mut pb = PathBuilder::new();
        pb.move_to(p[2], p[3]);
        pb.line_to(p[2] - l * (ang - 0.45).cos(), p[3] - l * (ang - 0.45).sin());
        pb.line_to(p[2] - l * (ang + 0.45).cos(), p[3] - l * (ang + 0.45).sin());
        pb.close();
        if let Some(path) = pb.finish() { pm.fill_path(&path, &paint, FillRule::Winding, tr, None); pm.stroke_path(&path, &paint, &Stroke { width: sh.s * 0.5, line_join: LineJoin::Round, ..Default::default() }, tr, None); }
    }
}

/// a text or a numbered step, at `k` times its size from (ox, oy)
#[allow(clippy::too_many_arguments)]
fn label(p: &mut Painter, pm: &mut PixmapMut, sh: &Shape, k: f32, ox: f32, oy: f32, swap: bool, caret: bool) {
    if sh.pts.len() < 2 { return; }
    let col = |c: (u8, u8, u8)| if swap { Color::from_rgba8(c.2, c.1, c.0, 255) } else { Color::from_rgba8(c.0, c.1, c.2, 255) };
    let (x, y) = (ox + sh.pts[0] * k, oy + sh.pts[1] * k);
    match sh.t {
        Tool::Text => {
            let px = sh.s * 4.0 * k;
            let end = if caret { p.typed_in(pm, crate::draw::mid("typed-shot", 0), &sh.text, x, y + px * 0.62, px, f32::MAX, col(sh.c), 3, true) } else { p.text_k(pm, &sh.text, x, y + px * 0.62, px, col(sh.c), 3) };
            if caret { Painter::pill(pm, end + px * 0.06, y + px * 0.12, (px * 0.07).max(1.5), px, 0.0, col(sh.c)); }
        }
        Tool::Step => {
            let d = sh.s * 5.0 * k;
            let b = (d / 14.0).max(2.0 * k);
            let disc = |pm: &mut PixmapMut, r: f32, c: Color| {
                let mut pb = PathBuilder::new();
                pb.push_circle(x, y, r);
                if let Some(path) = pb.finish() { let mut paint = Paint::default(); paint.set_color(c); paint.anti_alias = true; pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None); }
            };
            disc(pm, d / 2.0, Color::WHITE);
            disc(pm, d / 2.0 - b, col(sh.c));
            let t = sh.n.to_string();
            let px = d * 0.5;
            let tw = p.width_k(&t, px, 3);
            p.text_k(pm, &t, x - tw / 2.0, y, px, if sh.c == (255, 255, 255) { col((0x11, 0x11, 0x11)) } else { Color::WHITE }, 3);
        }
        _ => {}
    }
}

/// an area of a picture made into big blocks (each the colour of what was under it)
fn pixelate(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, block: f32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = ((x.round() as i32).clamp(0, cw), (y.round() as i32).clamp(0, ch));
    let (x1, y1) = (((x + w).round() as i32).clamp(0, cw), ((y + h).round() as i32).clamp(0, ch));
    let b = block.round().max(2.0) as i32;
    let d = pm.data_mut();
    let mut by = y0;
    while by < y1 {
        let mut bx = x0;
        let ey = (by + b).min(y1);
        while bx < x1 {
            let ex = (bx + b).min(x1);
            let (mut sum, mut n) = ([0u32; 4], 0u32);
            for yy in by..ey { for xx in bx..ex { let i = ((yy * cw + xx) * 4) as usize; for c in 0..4 { sum[c] += d[i + c] as u32; } n += 1; } }
            if n > 0 {
                let px = [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, (sum[3] / n) as u8];
                for yy in by..ey { for xx in bx..ex { let i = ((yy * cw + xx) * 4) as usize; d[i..i + 4].copy_from_slice(&px); } }
            }
            bx = ex;
        }
        by = ey;
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;
    fn open() -> Editor {
        let f = std::env::temp_dir().join(format!("monolith-editor-test-{}-{:?}.png", std::process::id(), std::thread::current().id()));
        Pixmap::new(200, 100).unwrap().save_png(&f).unwrap();
        let e = Editor::new(&f.to_string_lossy(), "/x/new.png").unwrap();
        let _ = std::fs::remove_file(&f);
        e
    }
    fn arrow(e: &mut Editor) { e.press(Hit::Stage, 10.0, 10.0, None); e.drag(90.0, 60.0); e.release(); }

    #[test]
    fn what_is_drawn_while_saving_is_not_lost() {
        let mut e = open();
        arrow(&mut e);
        e.saving();
        assert!(e.saved(Some("/x/new.png")), "nothing new: closes");
        arrow(&mut e);
        e.saving();
        arrow(&mut e);
        assert!(!e.saved(Some("/x/new (2).png")), "one arrow more: stays");
        assert!(!e.busy && e.over() && e.out == "/x/new (2).png");
        e.saving();
        assert!(!e.saved(None), "not saved: stays");
        assert_ne!(open().id, e.id);
    }

    #[test]
    fn a_text_ends_at_a_press_on_another_and_an_empty_one_leaves_nothing() {
        use smithay_client_toolkit::seat::keyboard::Keysym;
        let mut e = open();
        e.tool = Tool::Text;
        e.press(Hit::Stage, 10.0, 40.0, None);
        e.key(Keysym::a, Some("a"), false, false);
        e.press(Hit::Stage, 100.0, 80.0, None);
        assert!(e.editing.is_none());
        e.press(Hit::Stage, 100.0, 80.0, None);
        e.key(Keysym::b, Some("b"), false, false);
        e.press(Hit::Stage, 102.0, 80.0, Some("b"));
        assert!(e.editing.is_some(), "its own letters: only the caret");
        e.press(Hit::Stage, 12.0, 40.0, Some("a"));
        assert!(e.editing.is_none(), "the other one's");
        e.press(Hit::Stage, 150.0, 60.0, None);
        e.key(Keysym::Escape, None, false, false);
        assert_eq!(e.shapes.len(), 2);
        e.undo();
        assert_eq!(e.shapes.len(), 1, "Undo takes the last text back at once");
    }

    #[test]
    fn what_redo_brings_back_is_work_too() {
        let mut e = open();
        assert!(!e.changed());
        arrow(&mut e);
        e.undo();
        assert!(e.shapes.is_empty() && e.changed());
    }
}
