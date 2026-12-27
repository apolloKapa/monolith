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
/// The whiteboard (board.rs) draws more: "text" (`text`, its letters `s` tall, `pts` its box, as a
/// picture's) and "step" (a numbered mark: `text` its number, `s` across, `pts` its middle); a shape
/// can be filled (1 softly, 2 solid; a text: on a plate of its colour), have round corners, and be
/// dashed (1) or dotted (2)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Line { pub t: String, pub c: String, pub s: f32, pub pts: Vec<f32>, pub text: String, pub fill: u8, pub round: f32, pub dash: u8 }

#[path = "quickedit.rs"]
mod edit;
pub use edit::{Grip, Held, WKey};

pub struct Sketch {
    pub lines: Vec<Line>,
    /// the view: the drawing's point at the pad's top left, and the zoom
    pub ox: f32, pub oy: f32, pub z: f32,
    past: Vec<Vec<Line>>, future: Vec<Vec<Line>>,
    loaded: bool,
    /// its file couldn't be read, or the drawing couldn't be written: tried again (`again`), when last
    tried: Option<Instant>,
    /// what's drawn isn't in the file yet (shown on the board)
    pub unsaved: bool,
    told: bool,
    /// another file than your drawing's (the tests)
    at: Option<String>,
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
    /// the whiteboard's: a colour of your own (ink = INKS.len()), what shapes are drawn with, the
    /// size letters and numbers come in, how much a pen line is smoothed (0..2)
    pub own: String, pub fill: u8, pub round: f32, pub dash: u8, pub tsize: f32, pub smooth: u8,
    /// what's selected (places in `lines`), what's held of it, and the box being dragged round more
    pub sel: Vec<usize>, pub held: Option<Held>, pub lasso: Option<[f32; 4]>,
    /// the text being written: its place in `lines`, the caret (letters), the drawing before it
    pub typing: Option<(usize, usize, Vec<Line>)>,
    /// drawn over the screen: never kept in a file
    pub loose: bool,
}

impl Default for Sketch {
    fn default() -> Sketch { Sketch { lines: Vec::new(), ox: 0.0, oy: 0.0, z: 1.0, past: Vec::new(), future: Vec::new(), loaded: false, tried: None, unsaved: false, told: false, at: None, tool: "pen", ink: 0, size: 4.0, cur: None, pan: None, erasing: None, sliding: false, grab: None, clear_armed: None, grid: "dots".into(), snap: false, dirty_view: false,
        own: "#7c5cff".into(), fill: 0, round: 0.0, dash: 0, tsize: 24.0, smooth: 1, sel: Vec::new(), held: None, lasso: None, typing: None, loose: false } }
}

/// where pasted pictures are kept (as the shell had it)
pub fn pics_dir() -> String { format!("{}/monolith/quick-draw", std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()))) }

/// a picture read from its file: as it is (R, G, B, for the saved picture), and for the screen's
/// canvases (blue first) at its own size, half, a quarter… down to 32 px. The pad draws the
/// smallest that's still as big as it's shown: zoomed out, a 2400 px photo is drawn from a copy
/// near its size (smooth, no shimmer, and quick) instead of the whole of it every frame
struct Pic { rgb: Pixmap, levels: Vec<Pixmap> }

/// (shared by the threads that paint the pad's bands)
static PICS: std::sync::Mutex<Option<std::collections::HashMap<String, (Option<std::sync::Arc<Pic>>, Instant)>>> = std::sync::Mutex::new(None);

/// half as wide and tall: each pixel the mean of four (the colours are premultiplied: a plain mean)
fn halve(p: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (p.width(), p.height());
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Pixmap::new(nw, nh)?;
    let src = p.data();
    let dst = out.data_mut();
    for y in 0..nh {
        let (y0, y1) = ((2 * y).min(h - 1), (2 * y + 1).min(h - 1));
        for x in 0..nw {
            let (x0, x1) = ((2 * x).min(w - 1), (2 * x + 1).min(w - 1));
            let at = |xx: u32, yy: u32| ((yy * w + xx) * 4) as usize;
            let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
            let o = ((y * nw + x) * 4) as usize;
            for k in 0..4 {
                dst[o + k] = ((src[a + k] as u32 + src[b + k] as u32 + src[c + k] as u32 + src[d + k] as u32 + 2) / 4) as u8;
            }
        }
    }
    Some(out)
}

/// a picture's file read (once): at most 2400 px on its longer side
fn pic(path: &str) -> Option<std::sync::Arc<Pic>> {
    {
        let mut c = PICS.lock().unwrap_or_else(|e| e.into_inner());
        let c = c.get_or_insert_with(Default::default);
        if !c.contains_key(path) {
            let made = crate::wall::decode(&std::path::PathBuf::from(path)).and_then(|p| {
                let k = 2400.0 / p.width().max(p.height()) as f32;
                let p = if k < 1.0 {
                    let mut small = Pixmap::new(((p.width() as f32 * k) as u32).max(1), ((p.height() as f32 * k) as u32).max(1))?;
                    small.draw_pixmap(0, 0, p.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(k, k), None);
                    small
                } else { p };
                let mut sw = p.clone();
                for q in sw.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
                let mut levels = vec![sw];
                while levels.last().is_some_and(|l| l.width().max(l.height()) > 32) {
                    let Some(next) = halve(levels.last()?) else { break };
                    levels.push(next);
                }
                Some(std::sync::Arc::new(Pic { rgb: p, levels }))
            });
            // (many of them: only those not drawn for a while go. All of them went, so a drawing with
            // more than these read every one again at each repaint)
            if c.len() > 24 { c.retain(|_, x| x.1.elapsed().as_secs() < 20); }
            c.insert(path.to_string(), (made, Instant::now()));
        }
        c.get_mut(path).and_then(|x| { x.1 = Instant::now(); x.0.clone() })
    }
}
/// whether a file is a picture this can read: its bytes only looked at, nothing kept (for a thread)
pub fn pic_readable(path: &str) -> bool { crate::wall::decode(&std::path::PathBuf::from(path)).is_some() }
/// a picture file's size in pixels (None: not a picture this can read)
pub fn pic_size(path: &str) -> Option<(u32, u32)> { pic(path).map(|p| (p.rgb.width(), p.rgb.height())) }

/// a stroke as the file has it, and back
pub fn read_line(s: &Value) -> Option<Line> {
    let t = s["t"].as_str()?;
    if t == "img" {
        let f = s["f"].as_str()?;
        if !std::path::Path::new(f).is_file() { return None; }
        let n = |k: &str| s[k].as_f64().map(|v| v as f32);
        return Some(Line { t: "img".into(), c: f.to_string(), pts: vec![n("x")?, n("y")?, n("w")?.max(1.0), n("h")?.max(1.0)], ..Default::default() });
    }
    let n = |k: &str| s[k].as_f64().unwrap_or(0.0);
    let l = Line { t: t.to_string(), c: s["c"].as_str().unwrap_or("#ffffff").to_string(), s: s["s"].as_f64().unwrap_or(4.0) as f32, pts: s["pts"].as_array()?.iter().filter_map(|x| x.as_f64().map(|f| f as f32)).collect(),
        text: s["text"].as_str().unwrap_or("").chars().take(4000).collect(), fill: n("fill").clamp(0.0, 2.0) as u8, round: n("round").max(0.0) as f32, dash: n("dash").clamp(0.0, 2.0) as u8 };
    // (a text with no box or no letters, a mark with no place: nothing to draw)
    if (l.t == "text" && (l.pts.len() < 4 || l.text.is_empty())) || (l.t == "step" && l.pts.len() < 2) || !l.s.is_finite() || l.pts.iter().any(|v| !v.is_finite()) { return None; }
    Some(l)
}
pub fn write_line(l: &Line) -> Value {
    if l.t == "img" && l.pts.len() >= 4 { return json!({ "t": "img", "f": l.c, "x": l.pts[0], "y": l.pts[1], "w": l.pts[2], "h": l.pts[3] }); }
    let mut v = json!({ "t": l.t, "c": l.c, "s": l.s, "pts": l.pts });
    // (only what a stroke has: an older Monolith reads the rest as it always did)
    if !l.text.is_empty() { v["text"] = json!(l.text); }
    if l.fill > 0 { v["fill"] = json!(l.fill); }
    if l.round > 0.0 { v["round"] = json!(l.round); }
    if l.dash > 0 { v["dash"] = json!(l.dash); }
    v
}

fn file() -> String { format!("{}/monolith/quick-draw.json", std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{}/.local/state", std::env::var("HOME").unwrap_or_default()))) }

impl Sketch {
    fn file(&self) -> String { self.at.clone().unwrap_or_else(file) }
    /// the drawing as it was left (once). A file that can't be read now is left alone and tried
    /// again: taken as an empty drawing, the first stroke was saved over it (#858)
    pub fn load(&mut self) {
        if self.loaded { return; }
        if self.tried.is_none() {
            let v = crate::prefs::load();
            self.grid = v["quick"]["drawGrid"].as_str().unwrap_or("dots").to_string();
            self.snap = v["quick"]["drawSnap"].as_bool() == Some(true);
        } else if self.tried.is_some_and(|t| t.elapsed().as_millis() < 2000) { return; }
        self.read();
    }
    /// true: read, or there was none
    fn read(&mut self) -> bool {
        // (something in hand: its places in the drawing would move)
        if self.cur.is_some() || self.erasing.is_some() || self.grab.is_some() || self.held.is_some() || self.lasso.is_some() || self.typing.is_some() { return false; }
        self.tried = Some(Instant::now());
        let f = self.file();
        let read = match std::fs::read(&f) {
            Ok(t) => serde_json::from_slice::<Value>(&t).ok().filter(|v| v["strokes"].is_array()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => { self.loaded = true; return true; }
            Err(e) => {
                self.say("Your drawing couldn't be read", &crate::i18n::trf("{}. It's left as it is and tried again; what you draw now goes on top of it", &[&e]));
                return false;
            }
        };
        let Some(v) = read else {
            // (broken: put aside with its name, not written over)
            let aside = format!("{f}.broken-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
            if std::fs::rename(&f, &aside).is_err() { return false; }
            self.say("Your drawing's file is broken", &crate::i18n::trf("It's kept as {}; this is a new drawing", &[&aside]));
            self.loaded = true;
            return true;
        };
        let was: Vec<Line> = v["strokes"].as_array().into_iter().flatten().filter_map(read_line).collect();
        self.loaded = true;
        self.told = false;
        // (drawn on before it could be read: that stays, on top, in every step to undo too)
        let n = was.len();
        if self.lines.is_empty() && self.past.is_empty() {
            self.ox = v["ox"].as_f64().unwrap_or(0.0) as f32;
            self.oy = v["oy"].as_f64().unwrap_or(0.0) as f32;
            self.z = (v["z"].as_f64().unwrap_or(1.0) as f32).clamp(MIN_Z, MAX_Z);
        }
        for l in self.past.iter_mut().chain(self.future.iter_mut()).chain(std::iter::once(&mut self.lines)) { l.splice(0..0, was.iter().cloned()); }
        for i in &mut self.sel { *i += n; }
        true
    }
    fn say(&mut self, title: &str, body: &str) {
        if std::mem::replace(&mut self.told, true) || cfg!(test) { return; }
        crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-i", "dialog-warning", crate::i18n::tr(title), body]).spawn());
    }
    fn save(&mut self) {
        // (never from the tests: that's your drawing)
        if (cfg!(test) && self.at.is_none()) || self.loose { return; }
        // (not read yet: first that, or what's in the file would be lost)
        if !self.loaded && !self.read() { self.unsaved = true; return; }
        let strokes: Vec<Value> = self.lines.iter().map(write_line).collect();
        let f = self.file();
        if let Some(d) = std::path::Path::new(&f).parent() { let _ = std::fs::create_dir_all(d); }
        let tmp = format!("{f}.tmp");
        let wrote = std::fs::write(&tmp, json!({ "strokes": strokes, "ox": self.ox, "oy": self.oy, "z": self.z }).to_string()).and_then(|_| std::fs::rename(&tmp, &f));
        self.tried = Some(Instant::now());
        match wrote {
            Ok(()) => { if std::mem::replace(&mut self.unsaved, false) { self.told = false; } }
            // (no room, or the folder can't be written: said, shown on the board and tried again. It
            // was lost at the next start without a word (#859))
            Err(e) => {
                self.unsaved = true;
                let _ = std::fs::remove_file(&tmp);
                self.say("The drawing couldn't be saved", &crate::i18n::trf("{}. It's tried again; Save a picture of it to be sure", &[&e]));
            }
        }
    }
    /// what couldn't be read or written, tried again (once in a while); true: it went this time
    pub fn again(&mut self) -> bool {
        if self.loose || self.tried.is_none_or(|t| t.elapsed().as_secs() < 5) || (self.loaded && !self.unsaved) { return false; }
        if self.loaded || self.unsaved { self.save(); return !self.unsaved; }
        self.read()
    }
    /// a change (the old drawing goes on the undo list)
    fn commit(&mut self, next: Vec<Line>) {
        self.past.push(std::mem::replace(&mut self.lines, next));
        if self.past.len() > 200 { self.past.remove(0); }
        self.future.clear();
        self.save();
    }
    pub fn undo(&mut self) { if self.busy_hand() { return; } self.sel.clear(); if let Some(p) = self.past.pop() { self.future.push(std::mem::replace(&mut self.lines, p)); self.save(); } }
    pub fn redo(&mut self) { if self.busy_hand() { return; } self.sel.clear(); if let Some(f) = self.future.pop() { self.past.push(std::mem::replace(&mut self.lines, f)); self.save(); } }
    /// something of the drawing is being moved or erased: undone under it, the drag held another line
    fn busy_hand(&self) -> bool { self.grab.is_some() || self.erasing.is_some() || self.held.is_some() }
    pub fn can_undo(&self) -> bool { !self.past.is_empty() }
    pub fn can_redo(&self) -> bool { !self.future.is_empty() }
    pub fn clear(&mut self) { self.sel.clear(); if !self.lines.is_empty() { self.commit(Vec::new()); } }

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
            if l.t == "step" {
                let Some((x0, y0, x1, y1)) = line_box(l) else { continue };
                b = Some(match b { Some((a, c, d, e)) => (a.min(x0), c.min(y0), d.max(x1), e.max(y1)), None => (x0, y0, x1, y1) });
                continue;
            }
            if l.t == "img" || l.t == "text" {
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
        // (as thick as it's set on the screen, at any zoom: a pen of 4 drawn zoomed out to 15 % was
        // half a pixel wide)
        let size = self.size / self.z;
        let dash = if matches!(self.tool, "pen" | "hl") { 0 } else { self.dash };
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
            "pen" | "hl" => self.cur = Some(Line { t: self.tool.into(), c: ink.into(), s: size, pts: vec![w.0, w.1], ..Default::default() }),
            t => { let w = self.snapped(w, snap); self.cur = Some(Line { t: t.into(), c: ink.into(), s: size, pts: vec![w.0, w.1, w.0, w.1],
                fill: if matches!(t, "rect" | "ellipse") { self.fill } else { 0 }, round: if t == "rect" { self.round / self.z } else { 0.0 }, dash, ..Default::default() }); }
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
            if let Some(l) = self.lines.get_mut(i).filter(|l| l.t == "img" && l.pts.len() >= 4) {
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
        if let Some(mut c) = self.cur.take() {
            if matches!(c.t.as_str(), "pen" | "hl") { edit::smooth(&mut c.pts, self.smooth); }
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
        next.push(Line { t: "img".into(), c: file.to_string(), pts: vec![c.0 - w / 2.0 + off, c.1 - h / 2.0 + off, w, h], ..Default::default() });
        self.commit(next);
        self.tool = "hand";
    }
    /// the picture files the drawing no longer shows (nor can bring back with undo), removed
    /// (`other`: the drawing over the screen, which may show some too)
    pub fn tidy_pictures(&self, other: &Sketch) {
        // (nor while the drawing's file can't be read: it isn't known then which it shows)
        if cfg!(test) || !self.loaded { return; }
        let used: std::collections::HashSet<&str> = other.lines.iter().chain(other.past.iter().flatten()).chain(other.future.iter().flatten()).chain(self.lines.iter()).chain(self.past.iter().flatten()).chain(self.future.iter().flatten()).filter(|l| l.t == "img").map(|l| l.c.as_str()).collect();
        let Ok(rd) = std::fs::read_dir(pics_dir()) else { return };
        // (not one made in the last minute: another paste's, still on its way to the drawing. One
        // paste's tidy-up removed the next one's file and its picture never came (#68))
        let fresh = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|age| age < std::time::Duration::from_secs(60));
        for e in rd.flatten() { let p = e.path(); if p.is_file() && !used.contains(p.to_string_lossy().as_ref()) && !fresh(&p) { let _ = std::fs::remove_file(p); } }
    }
    /// something's in hand that only itself moves with the pointer: a stroke, things picked up, the
    /// box that picks things
    pub fn live(&self) -> bool { self.cur.is_some() || self.held.is_some() || self.lasso.is_some() }
    /// the place that takes, in the pad's points
    pub fn live_box(&self) -> Option<[f32; 4]> {
        let held: &[usize] = if self.held.is_some() { &self.sel } else { &[] };
        let b = held.iter().filter_map(|i| self.lines.get(*i)).chain(self.cur.as_ref()).filter_map(line_box).map(|b| [b.0, b.1, b.2, b.3])
            .chain(self.lasso.map(|b| [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])]))
            .reduce(|a, c| [a[0].min(c[0]), a[1].min(c[1]), a[2].max(c[2]), a[3].max(c[3])])?;
        Some([(b[0] - self.ox) * self.z, (b[1] - self.oy) * self.z, (b[2] - self.ox) * self.z, (b[3] - self.oy) * self.z])
    }
    pub fn panning(&self) -> bool { self.pan.is_some() }

    /// the size the drawing's saved at, its texts made ready for it (needed before `png`)
    pub fn png_ready(&self, p: &mut crate::draw::Painter, tones: Tones) {
        if let Some((x0, y0, x1, y1)) = self.bounds() { edit::ready(p, &self.lines, png_scale(x1 - x0, y1 - y0), tones, false); }
    }
    /// the whole drawing as a picture (PNG, its real colours), `bg` behind it; None when it's empty
    pub fn png(&self, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8), bg: Option<(u8, u8, u8)>) -> Option<Vec<u8>> {
        let (x0, y0, x1, y1) = self.bounds()?;
        let pad = 24.0;
        let k = png_scale(x1 - x0, y1 - y0);
        let (w, h) = (((x1 - x0 + 2.0 * pad) * k).ceil() as u32, ((y1 - y0 + 2.0 * pad) * k).ceil() as u32);
        let mut pic = Pixmap::new(w.max(1), h.max(1))?;
        if let Some((r, g, b)) = bg { pic.fill(Color::from_rgba8(r, g, b, 255)); }
        let col = |c: &str| real_colour(c, accent, text, danger);
        let t = Transform::from_translate(-(x0 - pad), -(y0 - pad)).post_scale(k, k);
        for l in &self.lines { draw_line(&mut pic.as_mut(), l, col(&l.c), t, k, false); }
        pic.encode_png().ok()
    }
}

/// the accent, the text's and the error colour, as the drawing has them
pub type Tones = ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8));
/// a saved drawing's pixels to each of its units: twice its size, the longer side at most 4000
fn png_scale(w: f32, h: f32) -> f32 { (2.0f32).min(4000.0 / (w.max(h) + 48.0)) }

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
        "step" => p.len() >= 2 && ((x - p[0]).powi(2) + (y - p[1]).powi(2)).sqrt() <= r + l.s / 2.0,
        // (a filled shape: anywhere in it)
        "rect" if p.len() >= 4 && l.fill > 0 && x >= p[0].min(p[2]) && x <= p[0].max(p[2]) && y >= p[1].min(p[3]) && y <= p[1].max(p[3]) => true,
        "ellipse" if p.len() >= 4 && l.fill > 0 && {
            let (ax, ay) = (((p[2] - p[0]).abs() / 2.0).max(0.1), ((p[3] - p[1]).abs() / 2.0).max(0.1));
            ((x - (p[0] + p[2]) / 2.0) / ax).powi(2) + ((y - (p[1] + p[3]) / 2.0) / ay).powi(2) <= 1.0
        } => true,
        "img" | "text" => p.len() >= 4 && x >= p[0] - r && x <= p[0] + p[2] + r && y >= p[1] - r && y <= p[1] + p[3] + r,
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
    let Some(p) = pic(&l.c) else { return };
    // (the copy nearest its size on the screen, not smaller: then a smooth scale down of under 2×)
    let shown = l.pts[2] * t.sx.abs().max(1e-6);
    let src = if swapped {
        p.levels.iter().rev().find(|lv| lv.width() as f32 >= shown).unwrap_or(&p.levels[0])
    } else { &p.rgb };
    let (sx, sy) = (l.pts[2] / src.width() as f32, l.pts[3] / src.height() as f32);
    let tr = Transform::from_scale(sx, sy).post_translate(l.pts[0], l.pts[1]).post_concat(t);
    // (made bigger than its own pixels (zoomed in): Bicubic keeps edges soft, not blocky)
    let q = if shown > src.width() as f32 * 1.05 { tiny_skia::FilterQuality::Bicubic } else { tiny_skia::FilterQuality::Bilinear };
    pm.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: q, ..Default::default() }, tr, None);
}

/// a stroke drawn with `t` (the drawing's units to pixels), its colour `col`; `k` the zoom
fn stroke_line(pm: &mut PixmapMut, l: &Line, col: Color, t: Transform, k: f32) {
    let p = &l.pts;
    if l.t == "img" { return; }
    let mut pb = PathBuilder::new();
    let mut tip = None;
    match l.t.as_str() {
        "pen" | "hl" => {
            if p.len() < 2 { return; }
            pb.move_to(p[0], p[1]);
            if p.len() == 2 { pb.line_to(p[0] + 0.01, p[1]); }
            // (through the middles, each point pulling the line its way: a curve, not corners)
            let n = p.len() / 2;
            for i in 1..n {
                let (a, b) = ((p[i * 2], p[i * 2 + 1]), p.get(i * 2 + 2).copied().zip(p.get(i * 2 + 3).copied()));
                match b { Some(b) => pb.quad_to(a.0, a.1, (a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), None => pb.line_to(a.0, a.1) }
            }
        }
        _ if p.len() < 4 => return,
        "rect" if l.round > 0.0 => {
            let (x0, y0, x1, y1) = (p[0].min(p[2]), p[1].min(p[3]), p[0].max(p[2]), p[1].max(p[3]));
            let r = l.round.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
            let k = r * 0.4477;
            pb.move_to(x0 + r, y0); pb.line_to(x1 - r, y0); pb.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + r);
            pb.line_to(x1, y1 - r); pb.cubic_to(x1, y1 - k, x1 - k, y1, x1 - r, y1);
            pb.line_to(x0 + r, y1); pb.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - r);
            pb.line_to(x0, y0 + r); pb.cubic_to(x0, y0 + k, x0 + k, y0, x0 + r, y0); pb.close();
        }
        "rect" => { let (x0, y0, x1, y1) = (p[0].min(p[2]), p[1].min(p[3]), p[0].max(p[2]), p[1].max(p[3])); pb.move_to(x0, y0); pb.line_to(x1, y0); pb.line_to(x1, y1); pb.line_to(x0, y1); pb.close(); }
        "ellipse" => { if let Some(r) = tiny_skia::Rect::from_ltrb(p[0].min(p[2]), p[1].min(p[3]), p[0].max(p[2]).max(p[0].min(p[2]) + 0.1), p[1].max(p[3]).max(p[1].min(p[3]) + 0.1)) { pb.push_oval(r); } }
        t => {
            pb.move_to(p[0], p[1]); pb.line_to(p[2], p[3]);
            if t == "arrow" {
                let a = (p[3] - p[1]).atan2(p[2] - p[0]);
                let h = (l.s * 3.5).max(10.0);
                let head = |pb: &mut PathBuilder| {
                    pb.move_to(p[2] - h * (a - 0.45).cos(), p[3] - h * (a - 0.45).sin()); pb.line_to(p[2], p[3]);
                    pb.line_to(p[2] - h * (a + 0.45).cos(), p[3] - h * (a + 0.45).sin());
                };
                // (a dashed arrow: its head whole)
                if l.dash > 0 { let mut hb = PathBuilder::new(); head(&mut hb); tip = hb.finish(); } else { head(&mut pb); }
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
    let mut st = Stroke { width: if hl { l.s * 3.0 } else { l.s }, line_cap: if hl { LineCap::Butt } else { LineCap::Round }, line_join: LineJoin::Round, ..Default::default() };
    let _ = k;
    if l.fill > 0 && matches!(l.t.as_str(), "rect" | "ellipse") {
        let mut inside = paint.clone();
        let mut c = col;
        if l.fill == 1 { c.set_alpha(0.22); }
        inside.set_color(c);
        pm.fill_path(&path, &inside, FillRule::Winding, t, None);
    }
    if let Some(tip) = &tip { pm.stroke_path(tip, &paint, &st, t, None); }
    if l.dash > 0 && !hl { st.dash = tiny_skia::StrokeDash::new(if l.dash == 1 { vec![l.s * 2.6 + 4.0, l.s * 2.2 + 3.0] } else { vec![0.01, l.s * 2.0 + 1.0] }, 0.0); }
    pm.stroke_path(&path, &paint, &st, t, None);
}

/// anything of a drawing: a stroke, a picture, a text or a numbered mark (made ready before:
/// edit::ready); `swapped` for the screen's canvases (`col` is then swapped already)
fn draw_line(pm: &mut PixmapMut, l: &Line, col: Color, t: Transform, k: f32, swapped: bool) {
    match l.t.as_str() { "img" => draw_img(pm, l, t, swapped), "text" | "step" => edit::draw_label(pm, l, col, t, None), _ => stroke_line(pm, l, col, t, k) }
}

/// a stroke drawn as stroke_line does, cut by `mask`
fn stroke_line_masked(pm: &mut PixmapMut, l: &Line, col: Color, t: Transform, mask: Option<&tiny_skia::Mask>) {
    if matches!(l.t.as_str(), "text" | "step") { return edit::draw_label(pm, l, col, t, mask); }
    if mask.is_none() { return draw_line(pm, l, col, t, 1.0, true); }
    // (into a picture of the stroke's own box, then onto the canvas through the mask)
    let Some((a, b, c, d)) = line_box(l) else { return };
    // (the pad's transforms only scale and move)
    let map = |x: f32, y: f32| (x * t.sx + t.tx, y * t.sy + t.ty);
    let (p0, p1) = (map(a, b), map(c, d));
    let (x0, y0) = (p0.0.min(p1.0).floor().max(0.0) as i32, p0.1.min(p1.1).floor().max(0.0) as i32);
    let (x1, y1) = (p0.0.max(p1.0).ceil().min(pm.width() as f32) as i32, p0.1.max(p1.1).ceil().min(pm.height() as f32) as i32);
    if x1 <= x0 || y1 <= y0 { return; }
    let Some(mut part) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
    draw_line(&mut part.as_mut(), l, col, t.post_translate(-x0 as f32, -y0 as f32), 1.0, true);
    pm.draw_pixmap(x0, y0, part.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), mask);
}

/// a stroke's or picture's box in the drawing's units, its ink's width round it
fn line_box(l: &Line) -> Option<(f32, f32, f32, f32)> {
    let p = &l.pts;
    if l.t == "img" {
        return (p.len() >= 4).then(|| (p[0], p[1], p[0] + p[2], p[1] + p[3]));
    }
    // (a text's plate and its letters' tails: a little past its box)
    if l.t == "text" { let m = l.s * 0.5; return (p.len() >= 4).then(|| (p[0] - m, p[1] - m, p[0] + p[2] + m, p[1] + p[3] + m)); }
    if l.t == "step" { let m = l.s / 2.0 + 1.0; return (p.len() >= 2).then(|| (p[0] - m, p[1] - m, p[0] + m, p[1] + m)); }
    if p.len() < 2 { return None; }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for q in p.chunks_exact(2) { x0 = x0.min(q[0]); y0 = y0.min(q[1]); x1 = x1.max(q[0]); y1 = y1.max(q[1]); }
    let m = l.s * if l.t == "hl" { 3.0 } else { 1.0 } + if l.t == "arrow" { (l.s * 3.5).max(10.0) } else { 0.0 } + 2.0;
    Some((x0 - m, y0 - m, x1 + m, y1 + m))
}

/// what a stroke is, in a number: the pad's picture of the drawing is kept while they're the same
fn line_sig(l: &Line) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    l.t.hash(&mut h); l.c.hash(&mut h); l.s.to_bits().hash(&mut h);
    l.text.hash(&mut h); l.fill.hash(&mut h); l.round.to_bits().hash(&mut h); l.dash.hash(&mut h);
    for v in &l.pts { v.to_bits().hash(&mut h); }
    h.finish()
}

/// the grid and the strokes (`lines`) in the part (`rx`, `ry`, `rw`, `rh`, pad pixels) of a pad
/// whose view is (`ox`, `oy`) at zoom `z` (`sk` for the grid's spacing), into `pm` at its 0, 0
#[allow(clippy::too_many_arguments)]
fn paint_part(pm: &mut PixmapMut, sk: &Sketch, lines: &[Line], ox: f32, oy: f32, z: f32, (rx, ry, rw, rh): (i32, i32, i32, i32), s: f32, grid: &str, line_col: Color, tones: ((u8, u8, u8), (u8, u8, u8), (u8, u8, u8))) {
    let (fx, fy) = (rx as f32, ry as f32);
    if grid != "off" {
        let st = sk.grid_step();
        // (the grid's places as on the whole pad, then moved to this part: the same pixels as
        // the parts painted before)
        let (gx0, gy0) = (((ox + fx / z) / st).floor() as i64 - 1, ((oy + fy / z) / st).floor() as i64 - 1);
        let (nx, ny) = ((rw as f32 / (st * z)).ceil() as i64 + 3, (rh as f32 / (st * z)).ceil() as i64 + 3);
        let xs: Vec<(i64, f32)> = (0..nx).map(|i| { let g = gx0 + i; (g, ((g as f32 * st - ox) * z).round() - fx) }).collect();
        let ys: Vec<(i64, f32)> = (0..ny).map(|j| { let g = gy0 + j; (g, ((g as f32 * st - oy) * z).round() - fy) }).collect();
        if grid == "dots" {
            // (one dot of each kind made once, then stamped: a path filled per dot was most of
            // the grid's time)
            let stamp = |r: f32, a: f32| -> Option<Pixmap> {
                // (an even size: its middle on a pixel's corner, as the dot's place is, so a band
                // stamps it where the whole pad does)
                let d = 2 * r.ceil() as u32 + 2;
                let mut dot = Pixmap::new(d, d)?;
                let mut c = line_col; c.set_alpha(c.alpha() * a);
                let mut paint = Paint::default(); paint.set_color(c); paint.anti_alias = true;
                let path = PathBuilder::from_circle(d as f32 / 2.0, d as f32 / 2.0, r)?;
                dot.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                Some(dot)
            };
            if let (Some(weak), Some(strong)) = (stamp(1.0 * s, 0.7), stamp(1.6 * s, 1.0)) {
                for &(gx, px) in &xs {
                    for &(gy, py) in &ys {
                        let dot = if gx % 4 == 0 && gy % 4 == 0 { &strong } else { &weak };
                        let h = (dot.width() / 2) as i32;
                        crate::draw::blit_over(pm, &dot, px as i32 - h, py as i32 - h, None);
                    }
                }
            }
        } else if grid == "lines" {
            for &(gx, px) in &xs {
                let mut c = line_col; c.set_alpha(c.alpha() * if gx % 4 == 0 { 0.9 } else { 0.4 });
                crate::draw::Painter::pill(pm, px, 0.0, s.max(1.0), rh as f32, 0.0, c);
            }
            for &(gy, py) in &ys {
                let mut c = line_col; c.set_alpha(c.alpha() * if gy % 4 == 0 { 0.9 } else { 0.4 });
                crate::draw::Painter::pill(pm, 0.0, py, rw as f32, s.max(1.0), 0.0, c);
            }
        }
    }
    let t = Transform::from_translate(-ox, -oy).post_scale(z, z).post_translate(-fx, -fy);
    // (the screen's canvases are blue first: a colour goes on swapped)
    let swap = |c: Color| crate::draw::c((c.red() * 255.0) as u8, (c.green() * 255.0) as u8, (c.blue() * 255.0) as u8, (c.alpha() * 255.0) as u8);
    // (only what's in this part: the rest is skipped before its outline is worked out)
    let (wx0, wy0, wx1, wy1) = (ox + fx / z, oy + fy / z, ox + (fx + rw as f32) / z, oy + (fy + rh as f32) / z);
    for l in lines {
        if let Some((a, b, c, d)) = line_box(l) { if c < wx0 || a > wx1 || d < wy0 || b > wy1 { continue; } }
        draw_line(pm, l, swap(real_colour(&l.c, tones.0, tones.1, tones.2)), t, z, true);
    }
}

/// the pad's picture of the grid and the drawing, kept from one frame to the next: what it was
/// made for, the view its middle shows, how far it reaches past the pad on each side (`m`: moving
/// around shows another part of it, nothing painted till it runs out), each stroke in it, and the
/// view it was last shown at (a whole number of pixels from its own)
struct PadPic { key: (u32, u32, u32, u32, String, [u8; 4], [u8; 9]), ox: f32, oy: f32, m: i32, vx: f32, vy: f32, lines: Vec<u64>, pic: Pixmap }

thread_local! {
    static PAD: std::cell::RefCell<Option<PadPic>> = const { std::cell::RefCell::new(None) };
}

/// the pad: the grid (moving and scaling with the drawing) and every stroke, in a `w` × `h` pixel
/// picture at scale `s`; `grid` off, dots or lines; the colours as the screen's canvases take them
#[allow(clippy::too_many_arguments)]
pub fn paint_pad(sk: &Sketch, w: u32, h: u32, s: f32, grid: &str, line_col: Color, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8)) -> Option<Pixmap> {
    let mut pic = Pixmap::new(w.max(1), h.max(1))?;
    paint_pad_into(&mut pic.as_mut(), 0, 0, None, sk, w, h, s, grid, line_col, accent, text, danger, true);
    Some(pic)
}

/// the pad drawn into `pm` at (`x`, `y`), cut by `mask` (`pm`'s size). Its grid and strokes are kept
/// as a picture: a stroke being drawn goes on over it, new strokes are added to it, moving
/// around shifts it and paints only the edge that came into view; only zooming, a change to
/// the strokes before (undo, the eraser, a picture moved) or another size paints it all again
#[allow(clippy::too_many_arguments)]
pub fn paint_pad_into(pm: &mut PixmapMut, x: i32, y: i32, mask: Option<&tiny_skia::Mask>, sk: &Sketch, w: u32, h: u32, s: f32, grid: &str, line_col: Color, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8), live: bool) {
    let (w, h) = (w.max(1), h.max(1));
    let z = sk.z * s;
    let tones = (accent, text, danger);
    let lc = line_col.to_color_u8();
    let key = (w, h, s.to_bits(), z.to_bits(), grid.to_string(), [lc.red(), lc.green(), lc.blue(), lc.alpha()], [accent.0, accent.1, accent.2, text.0, text.1, text.2, danger.0, danger.1, danger.2]);
    // (what's held or being written is left out of the kept picture and drawn over it: moving one
    // thing doesn't paint all the others again each frame)
    let up = sk.lifted();
    let kept: std::borrow::Cow<[Line]> = if up.is_empty() { (&sk.lines[..]).into() } else { sk.lines.iter().enumerate().filter(|(i, _)| !up.contains(i)).map(|(_, l)| l.clone()).collect::<Vec<_>>().into() };
    let lines: &[Line] = &kept;
    let sigs: Vec<u64> = lines.iter().map(line_sig).collect();
    PAD.with(|cell| {
        let mut cell = cell.borrow_mut();
        // (parts of it painted, each on a thread, with the strokes that cross it; `r` from the pad's
        // top left)
        let parts = |ox: f32, oy: f32, lines: &[Line], rects: &[(i32, i32, i32, i32)]| -> Vec<((i32, i32, i32, i32), Pixmap)> {
            let one = |r: (i32, i32, i32, i32)| -> Option<((i32, i32, i32, i32), Pixmap)> {
                let mut part = Pixmap::new(r.2.max(0) as u32, r.3.max(0) as u32)?;
                paint_part(&mut part.as_mut(), sk, lines, ox, oy, z, r, s, grid, line_col, tones);
                Some((r, part))
            };
            if rects.len() <= 1 { return rects.iter().filter_map(|r| one(*r)).collect(); }
            std::thread::scope(|sc| {
                let jobs: Vec<_> = rects.iter().map(|r| { let (one, r) = (&one, *r); sc.spawn(move || one(r)) }).collect();
                jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
            })
        };
        // (all of it painted: in bands)
        let fresh = |ox: f32, oy: f32| -> Option<Pixmap> {
            let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8).min((h / 64).max(1) as usize);
            let band = (h as usize).div_ceil(n) as i32;
            let rects: Vec<_> = (0..n as i32).map(|k| (0, k * band, w as i32, band.min(h as i32 - k * band))).filter(|r| r.3 > 0).collect();
            let mut p = Pixmap::new(w, h)?;
            for (r, part) in parts(ox, oy, lines, &rects) { put(&mut p, &part, r.0, r.1); }
            Some(p)
        };
        let mut made = false;
        if let Some(c) = cell.as_mut().filter(|c| c.key == key && sigs.len() >= c.lines.len() && sigs[..c.lines.len()] == c.lines[..]) {
            // (moved by whole pixels: the view kept a whisker off where it is, not blurred)
            let (dx, dy) = (((sk.ox - c.ox) * z).round(), ((sk.oy - c.oy) * z).round());
            let (vox, voy) = (c.ox + dx / z, c.oy + dy / z);
            if dx.abs() <= c.m as f32 && dy.abs() <= c.m as f32 {
                made = true;
            } else if dx.abs() < (w as i32 + c.m) as f32 && dy.abs() < (h as i32 + c.m) as f32 {
                // (run out of it: a new one round this view, what they share copied, the rest
                // painted. The strokes in it as they were then: the new ones go on below)
                let (dx, dy) = (dx as i32, dy as i32);
                let m = if sk.panning() { (w.max(h) as i32 / 8).clamp(32, 256) } else { 0 };
                let (nw, nh) = (w as i32 + 2 * m, h as i32 + 2 * m);
                let (ax, ay) = (m - c.m - dx, m - c.m - dy);
                let (x0, y0) = (ax.max(0), ay.max(0));
                let (x1, y1) = ((ax + c.pic.width() as i32).min(nw), (ay + c.pic.height() as i32).min(nh));
                if x1 > x0 && y1 > y0 {
                    if let Some(mut pic) = Pixmap::new(nw as u32, nh as u32) {
                        put(&mut pic, &c.pic, ax, ay);
                        let rects: Vec<_> = [(0, 0, nw, y0), (0, y1, nw, nh - y1), (0, y0, x0, y1 - y0), (x1, y0, nw - x1, y1 - y0)].into_iter().filter(|r| r.2 > 0 && r.3 > 0).map(|r| (r.0 - m, r.1 - m, r.2, r.3)).collect();
                        for (r, part) in parts(vox, voy, &lines[..c.lines.len()], &rects) { put(&mut pic, &part, r.0 + m, r.1 + m); }
                        (c.pic, c.ox, c.oy, c.m) = (pic, vox, voy, m);
                        made = true;
                    }
                }
            }
            if made {
                (c.vx, c.vy) = (vox, voy);
                // (strokes added since: on over it)
                if sigs.len() > c.lines.len() {
                    let n = c.lines.len();
                    let t = Transform::from_translate(-c.ox, -c.oy).post_scale(z, z).post_translate(c.m as f32, c.m as f32);
                    let swap = |c: Color| crate::draw::c((c.red() * 255.0) as u8, (c.green() * 255.0) as u8, (c.blue() * 255.0) as u8, (c.alpha() * 255.0) as u8);
                    for l in &lines[n..] {
                        draw_line(&mut c.pic.as_mut(), l, swap(real_colour(&l.c, accent, text, danger)), t, z, true);
                    }
                    c.lines = sigs.clone();
                }
            }
        }
        if !made {
            let Some(p) = fresh(sk.ox, sk.oy) else { return };
            *cell = Some(PadPic { key, ox: sk.ox, oy: sk.oy, m: 0, vx: sk.ox, vy: sk.oy, lines: sigs, pic: p });
        }
        crate::prof::mark("pad picture");
        let Some(c) = cell.as_ref() else { return };
        let from = (c.m + ((c.vx - c.ox) * z).round() as i32, c.m + ((c.vy - c.oy) * z).round() as i32);
        over(pm, (x, y), mask, &c.pic, from, (w as i32, h as i32));
        crate::prof::mark("pad laid on");
        if sk.tool == "hand" {
            // (with the hand: each picture's box and the corner it's resized by)
            let acc = crate::draw::c(accent.0, accent.1, accent.2, 255);
            let mut soft = acc; soft.set_alpha(0.7);
            let mut shape = |path: Option<tiny_skia::Path>, col: Color| if let Some(path) = path { let mut paint = Paint::default(); paint.set_color(col); paint.anti_alias = true; pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), mask); };
            let rect = |x: f32, y: f32, w: f32, h: f32| tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
            for l in sk.lines.iter().filter(|l| l.t == "img" && l.pts.len() >= 4) {
                let (x0, y0) = (x as f32 + (l.pts[0] - c.vx) * z, y as f32 + (l.pts[1] - c.vy) * z);
                let (bw, bh) = (l.pts[2] * z, l.pts[3] * z);
                let th = (1.5 * s).max(1.0);
                shape(rect(x0, y0, bw, th), soft);
                shape(rect(x0, y0 + bh - th, bw, th), soft);
                shape(rect(x0, y0, th, bh), soft);
                shape(rect(x0 + bw - th, y0, th, bh), soft);
                let g = 12.0 * s;
                let (gx, gy) = (x0 + bw - g * 0.1, y0 + bh - g * 0.1);
                shape(PathBuilder::from_circle(gx, gy, g / 2.0), crate::draw::c(255, 255, 255, 255));
                shape(PathBuilder::from_circle(gx, gy, g / 2.0 - 2.0 * s), acc);
            }
            return;
        }
        // (the stroke being drawn: straight onto the screen's canvas, over the kept picture)
        if live { live_lines(pm, x, y, mask, sk, (c.vx, c.vy), z, tones); }
    });
}

/// `part` written into `to` at (`x`, `y`), what's outside left out
fn put(to: &mut Pixmap, part: &Pixmap, x: i32, y: i32) {
    let (tw, th, w, h) = (to.width() as i32, to.height() as i32, part.width() as i32, part.height() as i32);
    let (x0, x1, y0, y1) = (x.max(0), (x + w).min(tw), y.max(0), (y + h).min(th));
    if x1 <= x0 || y1 <= y0 { return; }
    let src = part.data();
    let n = ((x1 - x0) * 4) as usize;
    crate::draw::rows(&mut to.data_mut()[(y0 * tw * 4) as usize..(y1 * tw * 4) as usize], (tw * 4) as usize, |k, row| {
        let (d, s) = ((x0 * 4) as usize, (((y0 + k as i32 - y) * w + x0 - x) * 4) as usize);
        row[d..d + n].copy_from_slice(&src[s..s + n]);
    });
}

/// the part of `pic` from `from`, `size` big, laid over `pm` at `at`, cut by `mask` (`pm`'s size).
/// Most of it is empty (a grid, some strokes): skipped eight pixels at a time, on several cores.
/// tiny-skia's own way, with a mask, took 20 ms for a pad as big as the screen
pub fn over(pm: &mut PixmapMut, at: (i32, i32), mask: Option<&tiny_skia::Mask>, pic: &Pixmap, from: (i32, i32), size: (i32, i32)) {
    let (tw, th, sw, sh) = (pm.width() as i32, pm.height() as i32, pic.width() as i32, pic.height() as i32);
    let (x0, y0) = (at.0.max(0).max(at.0 - from.0), at.1.max(0).max(at.1 - from.1));
    let (x1, y1) = ((at.0 + size.0).min(tw).min(at.0 - from.0 + sw), (at.1 + size.1).min(th).min(at.1 - from.1 + sh));
    if x1 <= x0 || y1 <= y0 { return; }
    let src = pic.data();
    let mask = mask.filter(|m| m.width() as i32 == tw && m.height() as i32 == th).map(|m| m.data());
    crate::draw::rows(&mut pm.data_mut()[(y0 * tw * 4) as usize..(y1 * tw * 4) as usize], (tw * 4) as usize, |k, row| {
        let y = y0 + k as i32;
        let sy = y - at.1 + from.1;
        let s = ((sy * sw + x0 - at.0 + from.0) * 4) as usize;
        let n = (x1 - x0) as usize;
        let srow = &src[s..s + n * 4];
        let drow = &mut row[(x0 * 4) as usize..(x1 * 4) as usize];
        let mrow = mask.map(|m| &m[(y * tw + x0) as usize..(y * tw + x1) as usize]);
        for (i, (d, q)) in drow.chunks_mut(32).zip(srow.chunks(32)).enumerate() {
            if q.iter().fold(0u8, |a, b| a | b) == 0 { continue; }
            for (j, (d, q)) in d.chunks_exact_mut(4).zip(q.chunks_exact(4)).enumerate() {
                if q[3] == 0 { continue; }
                let m = mrow.map_or(255, |m| m[i * 8 + j]) as u32;
                if m == 0 { continue; }
                if m == 255 && q[3] == 255 { d.copy_from_slice(q); continue; }
                let div = |v: u32| (v + 127) / 255;
                let a = 255 - div(q[3] as u32 * m);
                for c in 0..4 { d[c] = (div(q[c] as u32 * m) + div(d[c] as u32 * a)).min(255) as u8; }
            }
        }
    });
}

/// what's in hand, drawn over the kept picture: the stroke being made, the things being moved
fn live_lines(pm: &mut PixmapMut, x: i32, y: i32, mask: Option<&tiny_skia::Mask>, sk: &Sketch, from: (f32, f32), z: f32, (accent, text, danger): Tones) {
    let t = Transform::from_translate(-from.0, -from.1).post_scale(z, z).post_translate(x as f32, y as f32);
    let swap = |col: Color| crate::draw::c((col.red() * 255.0) as u8, (col.green() * 255.0) as u8, (col.blue() * 255.0) as u8, (col.alpha() * 255.0) as u8);
    for l in sk.lifted().iter().filter_map(|i| sk.lines.get(*i)).chain(sk.cur.as_ref()) {
        stroke_line_masked(pm, l, swap(real_colour(&l.c, accent, text, danger)), t, mask);
    }
}
/// the same alone, for a canvas the rest is on already (paint_pad_into's, without it)
pub fn paint_live(pm: &mut PixmapMut, x: i32, y: i32, mask: Option<&tiny_skia::Mask>, sk: &Sketch, s: f32, tones: Tones) {
    let Some(from) = PAD.with(|c| c.borrow().as_ref().map(|c| (c.vx, c.vy))) else { return };
    live_lines(pm, x, y, mask, sk, from, sk.z * s, tones);
}

/// an ink's colour as the screen shows it (for its swatch)
pub fn ink_rgb(i: usize, accent: (u8, u8, u8), text: (u8, u8, u8), danger: (u8, u8, u8)) -> (u8, u8, u8) {
    let c = real_colour(INKS.get(i).copied().unwrap_or("#ffffff"), accent, text, danger);
    ((c.red() * 255.0) as u8, (c.green() * 255.0) as u8, (c.blue() * 255.0) as u8)
}
/// its texts and marks made ready for a pad at `s` pixels a point
pub fn ready_now(p: &mut crate::draw::Painter, sk: &Sketch, s: f32, tones: Tones) { edit::ready(p, &sk.lines, sk.z * s, tones, true); }
impl Sketch {
    /// the colour drawn with: one of INKS, or your own
    pub fn colour(&self) -> String { INKS.get(self.ink).map_or_else(|| self.own.clone(), |c| c.to_string()) }
}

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

    /// how long the pad takes to paint: a busy drawing with two big pictures, the dot grid, at
    /// 1.5× (`cargo test --release pad_speed -- --ignored --nocapture`)
    #[test]
    #[ignore]
    fn pad_speed() {
        let dir = std::env::temp_dir().join(format!("mono-draw-speed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("big.png");
        let mut p = Pixmap::new(3000, 2000).unwrap();
        for (i, q) in p.data_mut().chunks_exact_mut(4).enumerate() { q.copy_from_slice(&[(i % 251) as u8, (i % 97) as u8, 90, 255]); }
        p.save_png(&f).unwrap();
        let f = f.to_string_lossy().to_string();
        let mut sk = Sketch { loaded: true, ..Default::default() };
        sk.add_picture(&f, 3000, 2000, 800.0, 600.0);
        sk.add_picture(&f, 3000, 2000, 800.0, 600.0);
        for k in 0..300 {
            let mut pts = Vec::new();
            for j in 0..60 { pts.push((k * 3 + j * 4) as f32 % 900.0); pts.push((k * 2) as f32 % 600.0 + (j as f32 * 0.3).sin() * 20.0); }
            sk.lines.push(Line { t: "pen".into(), c: "#ffffff".into(), s: 4.0, pts, ..Default::default() });
        }
        let fresh = |sk: &Sketch, grid: &str| { PAD.with(|c| *c.borrow_mut() = None); paint_pad(sk, 1500, 1000, 1.5, grid, Color::WHITE, (1, 2, 3), (4, 5, 6), (7, 8, 9)).unwrap() };
        let _ = fresh(&sk, "dots");
        for grid in ["dots", "lines", "off"] {
            let t = std::time::Instant::now();
            for i in 0..10 { sk.ox = i as f32 * 3.0; let _ = fresh(&sk, grid); }
            eprintln!("PAD {grid}, all painted (zooming): {:.1} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 10.0);
            let t = std::time::Instant::now();
            for i in 0..60 { sk.ox = 30.0 + i as f32 * 2.3; sk.oy = i as f32 * 1.1; let _ = paint_pad(&sk, 1500, 1000, 1.5, grid, Color::WHITE, (1, 2, 3), (4, 5, 6), (7, 8, 9)); }
            eprintln!("PAD {grid}, moving around: {:.1} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 60.0);
        }
        sk.tool = "pen";
        sk.press(100.0, 100.0, 0, "", false);
        let t = std::time::Instant::now();
        let mut each = Vec::new();
        for i in 0..120 { let t1 = std::time::Instant::now(); sk.motion(100.0 + i as f32 * 3.0, 100.0 + (i as f32 * 0.2).sin() * 40.0, false); let _ = paint_pad(&sk, 1500, 1000, 1.5, "dots", Color::WHITE, (1, 2, 3), (4, 5, 6), (7, 8, 9)); each.push(t1.elapsed().as_secs_f64() * 1000.0); }
        eprintln!("PAD stroke frames: first {:.1}, then {:?}", each[0], each.iter().skip(1).step_by(20).map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
        eprintln!("PAD drawing a stroke: {:.1} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 120.0);
        sk.release();
        sk.tool = "hand";
        let b = sk.lines[0].pts.clone();
        let (cx, cy) = (((b[0] + b[2] / 2.0) - sk.ox) * sk.z, ((b[1] + b[3] / 2.0) - sk.oy) * sk.z);
        sk.press(cx, cy, 0, "", false);
        assert!(sk.grab.is_some(), "a picture held");
        let t = std::time::Instant::now();
        for i in 0..30 { sk.motion(cx + i as f32 * 4.0, cy + i as f32 * 2.0, false); let _ = paint_pad(&sk, 1500, 1000, 1.5, "dots", Color::WHITE, (1, 2, 3), (4, 5, 6), (7, 8, 9)); }
        eprintln!("PAD moving a picture: {:.1} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 30.0);
        sk.release();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// the pad's kept picture, moved round and added to, is the picture painted afresh (at the
    /// view it moved to): no seams where the edges came in, no stroke missing or twice
    #[test]
    fn the_kept_pad_is_the_pad() {
        let mut sk = Sketch { loaded: true, ..Default::default() };
        for k in 0..40 {
            let pts: Vec<f32> = (0..30).flat_map(|j| [(k * 17 + j * 9) as f32 % 700.0, (k * 13) as f32 % 500.0 + (j as f32 * 0.5).sin() * 30.0]).collect();
            sk.lines.push(Line { t: if k % 5 == 0 { "hl".into() } else { "pen".into() }, c: INKS[k % INKS.len()].into(), s: 3.0 + (k % 4) as f32, pts, ..Default::default() });
        }
        sk.lines.push(Line { t: "arrow".into(), c: "accent".into(), s: 4.0, pts: vec![10.0, 10.0, 300.0, 200.0], ..Default::default() });
        for grid in ["dots", "lines", "off"] {
            PAD.with(|c| *c.borrow_mut() = None);
            let paint = |sk: &Sketch| paint_pad(sk, 640, 420, 1.25, grid, Color::WHITE, (200, 100, 50), (240, 240, 240), (250, 60, 60)).unwrap();
            let _ = paint(&sk);
            for (i, (dx, dy)) in [(7.3, 0.0), (0.0, -11.6), (-23.4, 5.2), (101.0, 64.0), (-0.2, 0.1)].iter().enumerate() {
                sk.ox += dx; sk.oy += dy;
                if i == 2 { sk.lines.push(Line { t: "rect".into(), c: "#2fb5a8".into(), s: 5.0, pts: vec![50.0, 60.0, 400.0, 300.0], ..Default::default() }); }
                let kept = paint(&sk);
                let (vox, voy) = PAD.with(|c| c.borrow().as_ref().map(|p| (p.vx, p.vy)).unwrap());
                assert!(((vox - sk.ox) * sk.z * 1.25).abs() <= 0.501 && ((voy - sk.oy) * sk.z * 1.25).abs() <= 0.501, "within half a pixel");
                let mut again = Sketch { loaded: true, ox: vox, oy: voy, ..Default::default() };
                again.lines = sk.lines.clone();
                PAD.with(|c| *c.borrow_mut() = None);
                let whole = paint(&again);
                // (edges may land a quarter pixel's coverage apart (tiny-skia's steps; the view
                // moved by whole pixels is a hair off the one painted afresh): small. A stroke
                // missing or painted twice, a seam, is a big difference over many pixels)
                let diffs: Vec<i32> = kept.data().iter().zip(whole.data()).map(|(a, b)| (*a as i32 - *b as i32).abs()).collect();
                let big = diffs.iter().filter(|d| **d > 70).count();
                let mean = diffs.iter().map(|d| *d as f64).sum::<f64>() / diffs.len() as f64;
                // (curved strokes have soft edges all along them, so more bytes land a hair apart)
                assert!(big <= 4 && mean < 0.1, "{grid} step {i}: {big} bytes far off, {mean:.4} on average");
                // (and the kept picture goes on from the one just painted)
                let _ = paint(&sk);
            }
        }
        PAD.with(|c| *c.borrow_mut() = None);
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

    /// (#858, #859: a drawing that can't be read isn't written over, one that can't be written is
    /// tried again)
    #[test]
    fn a_drawing_is_never_lost_to_its_file() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("monolith-drawing-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("quick-draw.json");
        let line = |x: f32| Line { t: "line".into(), c: "accent".into(), s: 2.0, pts: vec![x, 0.0, x, 9.0], ..Default::default() };
        let new = || Sketch { at: Some(f.to_string_lossy().to_string()), ..Default::default() };
        let kept = || serde_json::from_str::<Value>(&std::fs::read_to_string(&f).unwrap()).unwrap()["strokes"].as_array().unwrap().len();
        let mut sk = new();
        sk.load();
        sk.commit(vec![line(1.0)]);
        assert_eq!(kept(), 1);
        // (a folder in its place can't be read as a file, as a drive with trouble can't)
        let aside = d.join("real");
        std::fs::rename(&f, &aside).unwrap();
        std::fs::create_dir(&f).unwrap();
        let mut sk = new();
        sk.load();
        sk.commit(vec![line(2.0)]);
        assert!(sk.unsaved);
        std::fs::remove_dir(&f).unwrap();
        std::fs::rename(&aside, &f).unwrap();
        sk.tried = Some(Instant::now() - std::time::Duration::from_secs(9));
        assert!(sk.again() && !sk.unsaved);
        assert_eq!((kept(), sk.lines[0].pts[0], sk.lines[1].pts[0]), (2, 1.0, 2.0));
        sk.undo();
        assert_eq!(sk.lines.len(), 1, "undo takes the new one off, not the old drawing");
        // (a folder that can't be written)
        let root = unsafe { libc::geteuid() } == 0;
        if !root {
            std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
            sk.commit(vec![line(1.0), line(3.0), line(4.0)]);
            assert!(sk.unsaved);
            std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
            sk.tried = Some(Instant::now() - std::time::Duration::from_secs(9));
            assert!(sk.again() && kept() == 3);
        }
        // (broken: put aside as it is)
        std::fs::write(&f, "{ \"strokes\": [").unwrap();
        let mut sk = new();
        sk.load();
        sk.commit(vec![line(5.0)]);
        let broken = std::fs::read_dir(&d).unwrap().flatten().find(|e| e.file_name().to_string_lossy().contains("broken")).unwrap();
        assert_eq!((std::fs::read_to_string(broken.path()).unwrap().as_str(), kept()), ("{ \"strokes\": [", 1));
        let _ = std::fs::remove_dir_all(&d);
    }
}
