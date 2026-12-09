//! Quick access's drawing pad (the shell's status/quick/Draw.qml and core/Sketch.qml): a pad with no
//! edges. Draw anywhere; the wheel zooms (2 % to 5000 %) round the pointer, the right or middle
//! button (or the hand) moves around. Pen, highlighter, line, arrow, rectangle, ellipse and an
//! eraser that takes whole strokes; colours, a size, undo and redo, a grid (dots or lines) that
//! lines and shapes can snap to. The drawing stays (~/.local/state/monolith/quick-draw.json, as the
//! shell kept it). Save puts it in a picture in ~/Pictures/Drawings and copies it; Copy only copies.
//! Pictures go on it too: paste one (Ctrl+V or the Paste button: a picture copied anywhere, or
//! picture files copied in a file manager). With the hand, a picture is dragged to move it and
//! pulled by its bottom right corner to resize it; the eraser takes it away like any stroke.

use std::time::Instant;

use serde_json::{json, Value};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapMut, Stroke, Transform};

pub const MIN_Z: f32 = 0.02;
pub const MAX_Z: f32 = 50.0;
pub const TOOLS: &[(&str, &str, &str)] = &[("pen", "edit", "Pen"), ("hl", "ink_highlighter", "Highlighter"), ("line", "horizontal_rule", "Line"), ("arrow", "arrow_right_alt", "Arrow"),
    ("rect", "crop_square", "Rectangle"), ("ellipse", "circle", "Ellipse"), ("eraser", "ink_eraser", "Eraser"), ("hand", "pan_tool", "Move around")];
/// the colours (the first three: the accent, the text's and the error colour, filled in as drawn)
pub const INKS: &[&str] = &["accent", "text", "danger", "#ff8a3d", "#f2c230", "#3a9e3a", "#2fb5a8", "#2f6fdb", "#a855f7", "#ec4899", "#ffffff", "#000000"];

/// a stroke, as the shell kept them: its kind (pen, hl, line, arrow, rect, ellipse), colour
/// (#rrggbb), size, and its points (x, y, x, y, …; two for the shapes) in the drawing's units.
/// A picture is one too: kind "img", `c` its file (a copy kept in pics_dir), `pts` its box as
/// x, y, width, height (kept in the file as the shell did: { t: "img", f, x, y, w, h })
#[derive(Clone, Debug, PartialEq)]
pub struct Line { pub t: String, pub c: String, pub s: f32, pub pts: Vec<f32> }

pub struct Sketch {
    pub lines: Vec<Line>,
    /// the view: the drawing's point at the pad's top left, and the zoom
    pub ox: f32, pub oy: f32, pub z: f32,
    past: Vec<Vec<Line>>, future: Vec<Vec<Line>>,
    loaded: bool,
    // what you're doing: the tool, the colour (one of INKS), the size; the stroke being drawn,
    // moving around (from where), erasing (the lines before it, for undo), the size slider held
    pub tool: &'static str, pub ink: usize, pub size: f32,
    cur: Option<Line>, pan: Option<(f32, f32)>, erasing: Option<Vec<Line>>, pub sliding: bool,
    /// a picture held with the hand: which, resizing (else moving), where it was pressed (the
    /// drawing's units), its box then, and the drawing before (for undo)
    grab: Option<(usize, bool, (f32, f32), [f32; 4], Vec<Line>)>,
    /// Clear pressed once ("Clear?"), when
    pub clear_armed: Option<Instant>,
    /// the grid (off, dots, lines) and snapping to it: read once, written when they're changed here
    pub grid: String, pub snap: bool,
    dirty_view: bool,
}

impl Default for Sketch {
    fn default() -> Sketch { Sketch { lines: Vec::new(), ox: 0.0, oy: 0.0, z: 1.0, past: Vec::new(), future: Vec::new(), loaded: false, tool: "pen", ink: 0, size: 4.0, cur: None, pan: None, erasing: None, sliding: false, grab: None, clear_armed: None, grid: "dots".into(), snap: false, dirty_view: false } }
}

/// where pasted pictures are kept (as the shell had it)
pub fn pics_dir() -> String { format!("{}/monolith/quick-draw", std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()))) }

thread_local! {
    /// pictures read from their files: as they are (R, G, B) and as the screen's canvases take them (blue first)
    static PICS: std::cell::RefCell<std::collections::HashMap<String, Option<(Pixmap, Pixmap)>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}
/// a picture's file read (once): at most 2400 px on its longer side
fn pic(path: &str, swapped: bool) -> Option<Pixmap> {
    PICS.with(|c| {
        let mut c = c.borrow_mut();
        if !c.contains_key(path) {
            let made = crate::wall::decode(&std::path::PathBuf::from(path)).and_then(|p| {
                let k = 2400.0 / p.width().max(p.height()) as f32;
                let p = if k < 1.0 {
                    let mut small = Pixmap::new(((p.width() as f32 * k) as u32).max(1), ((p.height() as f32 * k) as u32).max(1))?;
                    small.draw_pixmap(0, 0, p.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k), None);
                    small
                } else { p };
                let mut sw = p.clone();
                for q in sw.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
                Some((p, sw))
            });
            if c.len() > 24 { c.clear(); }
            c.insert(path.to_string(), made);
        }
        c.get(path).and_then(|x| x.as_ref()).map(|(a, b)| if swapped { b.clone() } else { a.clone() })
    })
}
/// whether a file is a picture this can read: its bytes only looked at, nothing kept (for a thread)
pub fn pic_readable(path: &str) -> bool { crate::wall::decode(&std::path::PathBuf::from(path)).is_some() }
/// a picture file's size in pixels (None: not a picture this can read)
pub fn pic_size(path: &str) -> Option<(u32, u32)> { pic(path, false).map(|p| (p.width(), p.height())) }

fn file() -> String { format!("{}/monolith/quick-draw.json", std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()))) }

impl Sketch {
    /// the drawing as it was left (once)
    pub fn load(&mut self) {
        if self.loaded { return; }
        self.loaded = true;
        let v = crate::prefs::load();
        self.grid = v["quick"]["drawGrid"].as_str().unwrap_or("dots").to_string();
        self.snap = v["quick"]["drawSnap"].as_bool() == Some(true);
        let Ok(t) = std::fs::read_to_string(file()) else { return };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { return };
        self.lines = v["strokes"].as_array().into_iter().flatten().filter_map(|s| {
            let t = s["t"].as_str()?;
            if t == "img" {
                let f = s["f"].as_str()?;
                if !std::path::Path::new(f).is_file() { return None; }
                let n = |k: &str| s[k].as_f64().map(|v| v as f32);
                return Some(Line { t: "img".into(), c: f.to_string(), s: 0.0, pts: vec![n("x")?, n("y")?, n("w")?.max(1.0), n("h")?.max(1.0)] });
            }
            Some(Line { t: t.to_string(), c: s["c"].as_str().unwrap_or("#ffffff").to_string(), s: s["s"].as_f64().unwrap_or(4.0) as f32, pts: s["pts"].as_array()?.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect() })
        }).collect();
        self.ox = v["ox"].as_f64().unwrap_or(0.0) as f32;
        self.oy = v["oy"].as_f64().unwrap_or(0.0) as f32;
        self.z = (v["z"].as_f64().unwrap_or(1.0) as f32).clamp(MIN_Z, MAX_Z);
    }
    fn save(&self) {
        // (never from the tests: that's your drawing)
        if cfg!(test) { return; }
        let strokes: Vec<Value> = self.lines.iter().map(|l| if l.t == "img" && l.pts.len() >= 4 { json!({ "t": "img", "f": l.c, "x": l.pts[0], "y": l.pts[1], "w": l.pts[2], "h": l.pts[3] }) }
            else { json!({ "t": l.t, "c": l.c, "s": l.s, "pts": l.pts }) }).collect();
        let f = file();
        if let Some(d) = std::path::Path::new(&f).parent() { let _ = std::fs::create_dir_all(d); }
        let tmp = format!("{f}.tmp");
        if std::fs::write(&tmp, json!({ "strokes": strokes, "ox": self.ox, "oy": self.oy, "z": self.z }).to_string()).is_ok() { let _ = std::fs::rename(&tmp, &f); }
    }
    /// a change (the old drawing goes on the undo list)
    fn commit(&mut self, next: Vec<Line>) {
        self.past.push(std::mem::replace(&mut self.lines, next));
        if self.past.len() > 200 { self.past.remove(0); }
        self.future.clear();
        self.save();
    }
    pub fn undo(&mut self) { if let Some(p) = self.past.pop() { self.future.push(std::mem::replace(&mut self.lines, p)); self.save(); } }
    pub fn redo(&mut self) { if let Some(f) = self.future.pop() { self.past.push(std::mem::replace(&mut self.lines, f)); self.save(); } }
    pub fn can_undo(&self) -> bool { !self.past.is_empty() }
    pub fn can_redo(&self) -> bool { !self.future.is_empty() }
    pub fn clear(&mut self) { if !self.lines.is_empty() { self.commit(Vec::new()); } }

    fn world(&self, px: f32, py: f32) -> (f32, f32) { (self.ox + px / self.z, self.oy + py / self.z) }
    /// the grid's spacing at this zoom: 32 at 100 %, halved or doubled so its squares stay 16..64 px
    pub fn grid_step(&self) -> f32 { let mut st = 32.0; while st * self.z < 16.0 { st *= 2.0; } while st * self.z > 64.0 { st /= 2.0; } st }
    fn snapped(&self, w: (f32, f32), snap: bool) -> (f32, f32) { if !snap { return w; } let st = self.grid_step(); ((w.0 / st).round() * st, (w.1 / st).round() * st) }
    /// zoomed by `f` round the pad's point (px, py)
    pub fn zoom_at(&mut self, px: f32, py: f32, f: f32) {
        let w = self.world(px, py);
        let nz = (self.z * f).clamp(MIN_Z, MAX_Z);
        self.ox = w.0 - px / nz; self.oy = w.1 - py / nz; self.z = nz;
        self.dirty_view = true;
    }
    /// the view, saved (a while after the wheel stops: main.rs)
    pub fn save_view(&mut self) { if self.dirty_view { self.dirty_view = false; self.save(); } }
    /// everything in view (a pad `w` × `h` big)
    pub fn fit(&mut self, w: f32, h: f32) {
        let Some((x0, y0, x1, y1)) = self.bounds() else { self.ox = -w / 2.0; self.oy = -h / 2.0; self.z = 1.0; self.save(); return };
        let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let z = ((w - 48.0) / bw).min((h - 48.0) / bh).clamp(MIN_Z, MAX_Z);
        self.z = z;
        self.ox = (x0 + x1) / 2.0 - w / 2.0 / z;
        self.oy = (y0 + y1) / 2.0 - h / 2.0 / z;
        self.save();
    }
    fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut b: Option<(f32, f32, f32, f32)> = None;
        for l in &self.lines {
            if l.t == "img" {
                if l.pts.len() < 4 { continue; }
                let (x0, y0, x1, y1) = (l.pts[0], l.pts[1], l.pts[0] + l.pts[2], l.pts[1] + l.pts[3]);
                b = Some(match b { Some((a, c, d, e)) => (a.min(x0), c.min(y0), d.max(x1), e.max(y1)), None => (x0, y0, x1, y1) });
                continue;
            }
            let pad = if l.t == "hl" { l.s * 1.5 } else { l.s / 2.0 } + if l.t == "arrow" { (l.s * 3.5).max(10.0) } else { 0.0 };
            for p in l.pts.chunks_exact(2) {
                b = Some(match b { Some((a, c, d, e)) => (a.min(p[0] - pad), c.min(p[1] - pad), d.max(p[0] + pad), e.max(p[1] + pad)), None => (p[0] - pad, p[1] - pad, p[0] + pad, p[1] + pad) });
            }
        }
        b
    }

    /// the pointer pressed on the pad (at its point px, py): `button` 0 the left, 1 the right or middle
    pub fn press(&mut self, px: f32, py: f32, button: u8, ink: &str, snap: bool) {
        let w = self.world(px, py);
        if button == 0 && self.tool == "hand" {
            // (a picture under the hand is held: by its bottom right corner to resize it, else to move it; the topmost one)
            let grip = 14.0 / self.z;
            if let Some(i) = self.lines.iter().rposition(|l| l.t == "img" && l.pts.len() >= 4 && w.0 >= l.pts[0] && w.0 <= l.pts[0] + l.pts[2] + grip * 0.4 && w.1 >= l.pts[1] && w.1 <= l.pts[1] + l.pts[3] + grip * 0.4) {
                let p = &self.lines[i].pts;
                let corner = w.0 >= p[0] + p[2] - grip && w.1 >= p[1] + p[3] - grip;
                self.grab = Some((i, corner, w, [p[0], p[1], p[2], p[3]], self.lines.clone()));
                return;
            }
        }
        if button != 0 || self.tool == "hand" { self.pan = Some((px, py)); return; }
        match self.tool {
            "eraser" => { self.erasing = Some(self.lines.clone()); self.erase(w); }
            "pen" | "hl" => self.cur = Some(Line { t: self.tool.into(), c: ink.into(), s: self.size, pts: vec![w.0, w.1] }),
            t => { let w = self.snapped(w, snap); self.cur = Some(Line { t: t.into(), c: ink.into(), s: self.size, pts: vec![w.0, w.1, w.0, w.1] }); }
        }
    }
    /// moved while pressed: true when the picture changed
    pub fn motion(&mut self, px: f32, py: f32, snap: bool) -> bool {
        if let Some((lx, ly)) = self.pan { self.ox -= (px - lx) / self.z; self.oy -= (py - ly) / self.z; self.pan = Some((px, py)); return true; }
        if let Some((i, corner, from, was, _)) = &self.grab {
            let w = self.world(px, py);
            let (dx, dy) = (w.0 - from.0, w.1 - from.1);
            let (i, corner, was) = (*i, *corner, *was);
            let min = 12.0 / self.z;
            if let Some(l) = self.lines.get_mut(i) {
                if corner {
                    // (its shape kept: the bigger of the two pulls decides)
                    let k = ((was[2] + dx) / was[2]).max((was[3] + dy) / was[3]).max(min / was[2].min(was[3]));
                    l.pts[2] = was[2] * k; l.pts[3] = was[3] * k;
                } else { l.pts[0] = was[0] + dx; l.pts[1] = was[1] + dy; }
            }
            return true;
        }
        if self.erasing.is_some() { let w = self.world(px, py); return self.erase(w); }
        let w = self.world(px, py);
        let w2 = self.snapped(w, snap);
        let z = self.z;
        let Some(c) = &mut self.cur else { return false };
        if c.t == "pen" || c.t == "hl" {
            // (a point only once it's moved a little: fewer points, smoother lines)
            let n = c.pts.len();
            if ((w.0 - c.pts[n - 2]).powi(2) + (w.1 - c.pts[n - 1]).powi(2)).sqrt() * z < 1.5 { return false; }
            c.pts.push(w.0); c.pts.push(w.1);
        } else { c.pts[2] = w2.0; c.pts[3] = w2.1; }
        true
    }
    /// let go: the stroke goes into the drawing (or the move or erase ends)
    pub fn release(&mut self) {
        if self.pan.take().is_some() { self.save(); return; }
        if let Some((_, _, _, _, before)) = self.grab.take() {
            if before != self.lines { let now = std::mem::replace(&mut self.lines, before); self.commit(now); }
            return;
        }
        if self.sliding { return; }
        if let Some(before) = self.erasing.take() {
            if before != self.lines { let now = std::mem::replace(&mut self.lines, before); self.commit(now); }
            return;
        }
        if let Some(c) = self.cur.take() {
            // (a shape with no size isn't one)
            if c.pts.len() == 4 && c.t != "pen" && c.t != "hl" && (c.pts[0] - c.pts[2]).abs() < 0.5 && (c.pts[1] - c.pts[3]).abs() < 0.5 { return; }
            let mut next = self.lines.clone();
            next.push(c);
            self.commit(next);
        }
    }
    /// the strokes the eraser touches at `w` go (whole)
    fn erase(&mut self, w: (f32, f32)) -> bool {
        let r = (self.size + 6.0) / self.z;
        let before = self.lines.len();
        self.lines.retain(|l| !near(l, w.0, w.1, r));
        self.lines.len() != before
    }
    pub fn busy(&self) -> bool { self.cur.is_some() || self.pan.is_some() || self.erasing.is_some() || self.sliding || self.grab.is_some() }
    /// a picture (its file, its size in pixels) put in the middle of the pad (`pw` × `ph` big), at
    /// its own size or as big as fits in most of the pad
    pub fn add_picture(&mut self, file: &str, iw: u32, ih: u32, pw: f32, ph: f32) {
        if iw == 0 || ih == 0 { return; }
        let k = (1.0f32).min(pw * 0.7 / iw as f32).min(ph * 0.7 / ih as f32) / self.z;
        let (w, h) = (iw as f32 * k, ih as f32 * k);
        let c = self.world(pw / 2.0, ph / 2.0);
        // (the next one a little down and right of one already there, not hiding it)
        let n = self.lines.iter().filter(|l| l.t == "img" && (l.pts[0] - (c.0 - w / 2.0)).abs() < 1.0).count() as f32;
        let off = n * 18.0 / self.z;
        let mut next = self.lines.clone();
        next.push(Line { t: "img".into(), c: file.to_string(), s: 0.0, pts: vec![c.0 - w / 2.0 + off, c.1 - h / 2.0 + off, w, h] });
        self.commit(next);
        self.tool = "hand";
    }
    /// the picture files the drawing no longer shows (nor can bring back with undo), removed
    pub fn tidy_pictures(&self) {
        if cfg!(test) { return; }
        let used: std::collections::HashSet<&str> = self.lines.iter().chain(self.past.iter().flatten()).chain(self.future.iter().flatten()).filter(|l| l.t == "img").map(|l| l.c.as_str()).collect();
        let Ok(rd) = std::fs::read_dir(pics_dir()) else { return };
        for e in rd.flatten() { let p = e.path(); if p.is_file() && !used.contains(p.to_string_lossy().as_ref()) { let _ = std::fs::remove_file(p); } }
    }
    pub fn panning(&self) -> bool { self.pan.is_some() }

    /// the whole drawing as a picture (PNG, its real colours), `bg` behind it; None when it's empty
    pub fn png(&self, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8), bg: Option<(u8, u8, u8)>) -> Option<Vec<u8>> {
        let (x0, y0, x1, y1) = self.bounds()?;
        let pad = 24.0;
        let k = (2.0f32).min(4000.0 / (x1 - x0 + 2.0 * pad).max(y1 - y0 + 2.0 * pad));
        let (w, h) = (((x1 - x0 + 2.0 * pad) * k).ceil() as u32, ((y1 - y0 + 2.0 * pad) * k).ceil() as u32);
        let mut pic = Pixmap::new(w.max(1), h.max(1))?;
        if let Some((r, g, b)) = bg { pic.fill(Color::from_rgba8(r, g, b, 255)); }
        let col = |c: &str| real_colour(c, accent, text, danger);
        let t = Transform::from_translate(-(x0 - pad), -(y0 - pad)).post_scale(k, k);
        for l in &self.lines { if l.t == "img" { draw_img(&mut pic.as_mut(), l, t, false); } else { stroke_line(&mut pic.as_mut(), l, col(&l.c), t, k); } }
        pic.encode_png().ok()
    }
}

/// a colour name as drawn: the theme's three, or the colour itself
fn real_colour(c: &str, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8)) -> Color {
    let (r, g, b) = match c {
        "accent" => accent, "text" => text, "danger" => danger,
        h => { let h = h.trim_start_matches('#'); let v = u32::from_str_radix(h, 16).unwrap_or(0xffffff); ((v >> 16) as u8, (v >> 8) as u8, v as u8) }
    };
    Color::from_rgba8(r, g, b, 255)
}

/// the stroke `l` touches the point within `r`
fn near(l: &Line, x: f32, y: f32, r: f32) -> bool {
    let seg = |ax: f32, ay: f32, bx: f32, by: f32| {
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        let t = if len > 0.0 { (((x - ax) * dx + (y - ay) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
        let (cx, cy) = (ax + t * dx, ay + t * dy);
        ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() <= r + l.s / 2.0
    };
    let p = &l.pts;
    match l.t.as_str() {
        "img" => p.len() >= 4 && x >= p[0] - r && x <= p[0] + p[2] + r && y >= p[1] - r && y <= p[1] + p[3] + r,
        "pen" | "hl" => { if p.len() == 2 { return seg(p[0], p[1], p[0], p[1]); } p.chunks_exact(2).collect::<Vec<_>>().windows(2).any(|w| seg(w[0][0], w[0][1], w[1][0], w[1][1])) }
        "rect" if p.len() >= 4 => { let (a, b, c, d) = (p[0], p[1], p[2], p[3]); seg(a, b, c, b) || seg(c, b, c, d) || seg(c, d, a, d) || seg(a, d, a, b) }
        "ellipse" if p.len() >= 4 => {
            let (cx, cy, ax, ay) = ((p[0] + p[2]) / 2.0, (p[1] + p[3]) / 2.0, (p[2] - p[0]).abs() / 2.0, (p[3] - p[1]).abs() / 2.0);
            (0..36).any(|i| { let (a0, a1) = (i as f32 / 36.0 * std::f32::consts::TAU, (i + 1) as f32 / 36.0 * std::f32::consts::TAU); seg(cx + ax * a0.cos(), cy + ay * a0.sin(), cx + ax * a1.cos(), cy + ay * a1.sin()) })
        }
        _ if p.len() >= 4 => seg(p[0], p[1], p[2], p[3]),
        _ => false,
    }
}

/// a picture drawn in its box with `t` (the drawing's units to pixels); `swapped` for the screen's
/// canvases (blue first)
fn draw_img(pm: &mut PixmapMut, l: &Line, t: Transform, swapped: bool) {
    if l.pts.len() < 4 { return; }
    let Some(src) = pic(&l.c, swapped) else { return };
    let (sx, sy) = (l.pts[2] / src.width() as f32, l.pts[3] / src.height() as f32);
    let tr = Transform::from_scale(sx, sy).post_translate(l.pts[0], l.pts[1]).post_concat(t);
    pm.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tr, None);
}

/// a stroke drawn with `t` (the drawing's units to pixels), its colour `col`; `k` the zoom
fn stroke_line(pm: &mut PixmapMut, l: &Line, col: Color, t: Transform, k: f32) {
    let p = &l.pts;
    if l.t == "img" { return; }
    let mut pb = PathBuilder::new();
    match l.t.as_str() {
        "pen" | "hl" => {
            if p.len() < 2 { return; }
            pb.move_to(p[0], p[1]);
            if p.len() == 2 { pb.line_to(p[0] + 0.01, p[1]); }
            for q in p[2..].chunks_exact(2) { pb.line_to(q[0], q[1]); }
        }
        _ if p.len() < 4 => return,
        "rect" => { let (x0, y0, x1, y1) = (p[0].min(p[2]), p[1].min(p[3]), p[0].max(p[2]), p[1].max(p[3])); pb.move_to(x0, y0); pb.line_to(x1, y0); pb.line_to(x1, y1); pb.line_to(x0, y1); pb.close(); }
        "ellipse" => { if let Some(r) = tiny_skia::Rect::from_ltrb(p[0].min(p[2]), p[1].min(p[3]), p[0].max(p[2]).max(p[0].min(p[2]) + 0.1), p[1].max(p[3]).max(p[1].min(p[3]) + 0.1)) { pb.push_oval(r); } }
        t => {
            pb.move_to(p[0], p[1]); pb.line_to(p[2], p[3]);
            if t == "arrow" {
                let a = (p[3] - p[1]).atan2(p[2] - p[0]);
                let h = (l.s * 3.5).max(10.0);
                pb.move_to(p[2], p[3]); pb.line_to(p[2] - h * (a - 0.45).cos(), p[3] - h * (a - 0.45).sin());
                pb.move_to(p[2], p[3]); pb.line_to(p[2] - h * (a + 0.45).cos(), p[3] - h * (a + 0.45).sin());
            }
        }
    }
    let Some(path) = pb.finish() else { return };
    let hl = l.t == "hl";
    let mut paint = Paint::default();
    let mut c = col;
    if hl { c.set_alpha(0.35); }
    paint.set_color(c);
    paint.anti_alias = true;
    let st = Stroke { width: if hl { l.s * 3.0 } else { l.s }, line_cap: if hl { LineCap::Butt } else { LineCap::Round }, line_join: LineJoin::Round, ..Default::default() };
    let _ = k;
    pm.stroke_path(&path, &paint, &st, t, None);
}

/// the pad: the grid (moving and scaling with the drawing) and every stroke, in a `w` × `h` pixel
/// picture at scale `s`; `grid` off, dots or lines; the colours as the screen's canvases take them
#[allow(clippy::too_many_arguments)]
pub fn paint_pad(sk: &Sketch, w: u32, h: u32, s: f32, grid: &str, line_col: Color, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8)) -> Option<Pixmap> {
    let mut pic = Pixmap::new(w.max(1), h.max(1))?;
    let z = sk.z * s;
    if grid != "off" {
        let st = sk.grid_step();
        let (x0, y0) = ((sk.ox / st).floor() as i64, (sk.oy / st).floor() as i64);
        let (nx, ny) = ((w as f32 / (st * z)).ceil() as i64 + 2, (h as f32 / (st * z)).ceil() as i64 + 2);
        let mut pm = pic.as_mut();
        for i in 0..nx {
            let gx = x0 + i;
            let px = ((gx as f32 * st - sk.ox) * z).round();
            for j in 0..ny {
                let gy = y0 + j;
                let py = ((gy as f32 * st - sk.oy) * z).round();
                if grid == "dots" {
                    let strong = gx % 4 == 0 && gy % 4 == 0;
                    let r = if strong { 1.6 } else { 1.0 } * s;
                    let mut c = line_col; c.set_alpha(c.alpha() * if strong { 1.0 } else { 0.7 });
                    if let Some(path) = PathBuilder::from_circle(px, py, r) { let mut paint = Paint::default(); paint.set_color(c); paint.anti_alias = true; pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None); }
                }
            }
            if grid == "lines" {
                let mut c = line_col; c.set_alpha(c.alpha() * if gx % 4 == 0 { 0.9 } else { 0.4 });
                crate::draw::Painter::pill(&mut pm, px, 0.0, s.max(1.0), h as f32, 0.0, c);
            }
        }
        if grid == "lines" {
            for j in 0..ny {
                let gy = y0 + j;
                let py = ((gy as f32 * st - sk.oy) * z).round();
                let mut c = line_col; c.set_alpha(c.alpha() * if gy % 4 == 0 { 0.9 } else { 0.4 });
                crate::draw::Painter::pill(&mut pm, 0.0, py, w as f32, s.max(1.0), 0.0, c);
            }
        }
    }
    let t = Transform::from_translate(-sk.ox, -sk.oy).post_scale(z, z);
    // (the screen's canvases are blue first: a colour goes on swapped)
    let swap = |c: Color| crate::draw::c((c.red() * 255.0) as u8, (c.green() * 255.0) as u8, (c.blue() * 255.0) as u8, (c.alpha() * 255.0) as u8);
    for l in sk.lines.iter().chain(sk.cur.iter()) {
        if l.t == "img" { draw_img(&mut pic.as_mut(), l, t, true); } else { stroke_line(&mut pic.as_mut(), l, swap(real_colour(&l.c, accent, text, danger)), t, z); }
    }
    // (with the hand: each picture's box and the corner it's resized by)
    if sk.tool == "hand" {
        let acc = crate::draw::c(accent.0, accent.1, accent.2, 255);
        let mut pm = pic.as_mut();
        for l in sk.lines.iter().filter(|l| l.t == "img" && l.pts.len() >= 4) {
            let (x0, y0) = ((l.pts[0] - sk.ox) * z, (l.pts[1] - sk.oy) * z);
            let (bw, bh) = (l.pts[2] * z, l.pts[3] * z);
            let mut soft = acc; soft.set_alpha(0.7);
            let th = (1.5 * s).max(1.0);
            crate::draw::Painter::pill(&mut pm, x0, y0, bw, th, 0.0, soft);
            crate::draw::Painter::pill(&mut pm, x0, y0 + bh - th, bw, th, 0.0, soft);
            crate::draw::Painter::pill(&mut pm, x0, y0, th, bh, 0.0, soft);
            crate::draw::Painter::pill(&mut pm, x0 + bw - th, y0, th, bh, 0.0, soft);
            let g = 12.0 * s;
            crate::draw::Painter::pill(&mut pm, x0 + bw - g * 0.6, y0 + bh - g * 0.6, g, g, g / 2.0, crate::draw::c(255, 255, 255, 255));
            crate::draw::Painter::pill(&mut pm, x0 + bw - g * 0.6 + 2.0 * s, y0 + bh - g * 0.6 + 2.0 * s, g - 4.0 * s, g - 4.0 * s, (g - 4.0 * s) / 2.0, acc);
        }
    }
    Some(pic)
}

/// an ink's colour as the screen shows it (for its swatch)
pub fn ink_rgb(i: usize, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8)) -> (u8, u8, u8) {
    let c = real_colour(INKS.get(i).copied().unwrap_or("#ffffff"), accent, text, danger);
    ((c.red() * 255.0) as u8, (c.green() * 255.0) as u8, (c.blue() * 255.0) as u8)
}
pub fn ink_name(i: usize) -> &'static str { INKS.get(i).copied().unwrap_or("#ffffff") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draws_erases_undoes() {
        let mut sk = Sketch { loaded: true, ..Default::default() };
        sk.press(10.0, 10.0, 0, "#ff0000", false);
        for i in 1..20 { sk.motion(10.0 + i as f32 * 5.0, 10.0, false); }
        sk.release();
        assert_eq!(sk.lines.len(), 1);
        sk.tool = "rect";
        sk.press(0.0, 50.0, 0, "accent", false); sk.motion(40.0, 90.0, false); sk.release();
        assert_eq!(sk.lines.len(), 2);
        sk.tool = "eraser";
        sk.press(50.0, 10.0, 0, "", false); sk.release();
        assert_eq!(sk.lines.len(), 1, "the pen line goes, whole");
        sk.undo();
        assert_eq!(sk.lines.len(), 2);
        sk.redo();
        assert_eq!(sk.lines.len(), 1);
        // (zooming keeps the point under the pointer where it is)
        let before = sk.world(100.0, 80.0);
        sk.zoom_at(100.0, 80.0, 3.0);
        let after = sk.world(100.0, 80.0);
        assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
        assert!(sk.png((1, 2, 3), (4, 5, 6), (7, 8, 9), None).is_some());
    }

    /// a picture goes in the middle of the pad at a size that fits, is drawn into the saved
    /// picture, moves and resizes with the hand (one undo each), and goes with the eraser
    #[test]
    fn pictures_go_in_move_resize_and_go() {
        let dir = std::env::temp_dir().join(format!("mono-draw-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("red.png");
        let mut p = Pixmap::new(200, 100).unwrap();
        p.fill(Color::from_rgba8(255, 0, 0, 255));
        p.save_png(&f).unwrap();
        let f = f.to_string_lossy().to_string();
        assert_eq!(pic_size(&f), Some((200, 100)));
        let mut sk = Sketch { loaded: true, ..Default::default() };
        sk.add_picture(&f, 200, 100, 800.0, 600.0);
        assert_eq!(sk.lines.len(), 1);
        assert_eq!(sk.lines[0].pts, vec![300.0, 250.0, 200.0, 100.0], "its own size, in the middle");
        assert_eq!(sk.tool, "hand");
        // (in the picture that's saved: red in the middle of it)
        let png = sk.png((1, 2, 3), (4, 5, 6), (7, 8, 9), None).unwrap();
        let out = Pixmap::decode_png(&png).unwrap();
        let mid = out.pixel(out.width() / 2, out.height() / 2).unwrap();
        assert!(mid.red() > 240 && mid.green() < 10 && mid.alpha() == 255);
        // (on the pad: blue first, so the red is in the third byte)
        let pad = paint_pad(&sk, 800, 600, 1.0, "off", Color::BLACK, (1, 2, 3), (4, 5, 6), (7, 8, 9)).unwrap();
        let q = pad.pixel(400, 300).unwrap();
        assert!(q.blue() > 240 && q.red() < 10, "{q:?}");
        // moved by the hand
        sk.press(400.0, 300.0, 0, "", false); sk.motion(450.0, 320.0, false); sk.release();
        assert_eq!(&sk.lines[0].pts[..2], &[350.0, 270.0]);
        // resized by its corner, its shape kept
        sk.press(548.0, 368.0, 0, "", false); sk.motion(648.0, 380.0, false); sk.release();
        assert!((sk.lines[0].pts[2] - 300.0).abs() < 0.5 && (sk.lines[0].pts[3] - 150.0).abs() < 0.5, "{:?}", sk.lines[0].pts);
        sk.undo();
        assert!((sk.lines[0].pts[2] - 200.0).abs() < 0.5);
        sk.undo();
        assert_eq!(&sk.lines[0].pts[..2], &[300.0, 250.0]);
        // a bigger one than the pad is made to fit
        sk.add_picture(&f, 4000, 2000, 800.0, 600.0);
        assert!((sk.lines[1].pts[2] - 560.0).abs() < 0.5);
        sk.undo();
        // the eraser takes it
        sk.tool = "eraser";
        sk.press(400.0, 300.0, 0, "", false); sk.release();
        assert!(sk.lines.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
