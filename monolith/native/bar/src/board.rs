//! The whiteboard (`monolith whiteboard`, Settings → Desktop → Whiteboard, the big button on Quick
//! access's Draw tool): the drawing pad's drawing with the whole screen for it. A bar of tools and,
//! beside it, what the tool in hand can be set to (its colour, thickness, filling, lines, corners).
//! On paper in the theme's colour, white or black, or on no paper at all: drawn over the apps that
//! are open, with a button to use them under the drawing. Things drawn can be picked up, moved,
//! resized, restyled, copied and stacked; texts are written in place and marks number themselves.
//! The drawing itself is quickdraw.rs's; this is the board round it: where things are, what's
//! pressed, and how it's painted.

use std::time::Instant;

use tiny_skia::{Color, Mask, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::cpick::{self, CPick};
use crate::draw::Painter;
use crate::quickdraw::{self as qd, Grip, Line, Sketch};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paper { Theme, White, Black, Glass }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side { Bottom, Top, Left, Right }

const PAPERS: [(Paper, &str, &str); 4] = [(Paper::Theme, "theme", "Theme"), (Paper::White, "white", "White"), (Paper::Black, "black", "Black"), (Paper::Glass, "glass", "Over your apps")];

/// the tools: id, icon, name, key
pub const TOOLS: &[(&str, &str, &str, &str)] = &[("select", "arrow_selector_tool", "Select", "V"), ("pen", "edit", "Pen", "P"), ("hl", "ink_highlighter", "Highlighter", "H"), ("line", "horizontal_rule", "Line", "L"),
    ("arrow", "arrow_outward", "Arrow", "A"), ("rect", "crop_square", "Rectangle", "R"), ("ellipse", "circle", "Ellipse", "O"), ("text", "title", "Text", "T"), ("step", "counter_1", "Numbers", "N"),
    ("eraser", "ink_eraser", "Eraser", "E"), ("hand", "pan_tool", "Move around", "M")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    /// the paper; the bars' own ground; round a small board
    Page, Ground, Out,
    Through, Tool(&'static str), Undo, Redo, Look, Paste, Clear, Copy, Save, Close,
    Ink(usize), Width, Letters, Corners, Fill(u8), Dash(u8), Plate, Double, Front, Back, Delete,
    Paper(Paper), Grid(&'static str), Snap,
    ZoomOut, Zoom100, ZoomIn, Fit, Big, Prefs,
    Pick(u8),
}

/// what a press or a key asks of the shell
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { None, Close, Save, Copy, CopyPicked, CutPicked, Paste, Prefs, Input }

pub type Box4 = (f32, f32, f32, f32);
fn within(b: &Box4, x: f32, y: f32) -> bool { x >= b.0 && x <= b.0 + b.2 && y >= b.1 && y <= b.1 + b.3 }

enum Drag { Page, Slider(Hit, Option<Vec<Line>>), Pick(u8), /** along the text being written: its letters */ Text(Vec<Vec<f32>>) }

pub struct Board {
    pub paper: Paper, pub full: bool, pub side: Side,
    tips: bool,
    /// the apps under the drawing are in use: the pointer goes to them
    pub through: bool,
    /// the Background button's choices are shown instead of the tool's
    look: bool,
    pub hits: Vec<(f32, f32, f32, f32, Hit)>,
    pub hover: Option<Hit>,
    hover_at: Instant,
    pub at: (f32, f32),
    drag: Option<Drag>,
    pub pick: Option<CPick>,
    /// only the drawing (a picture of the screen is being taken, or Tab)
    pub bare: bool,
    /// the lit button: from where, to where, since when
    lit: Option<((f32, f32), (f32, f32), Instant)>,
    /// the choices beside the bar: which they are, how wide the ones before were, since when
    strip: (String, f32, Instant),
    mask: Option<((u32, u32, [i32; 4], u32), Mask)>,
    /// more to draw: something's still on its way
    pub more: bool,
    /// the board without what's in hand, while a line's drawn or something's moved: each frame is
    /// this and the one thing (all of it again each time was too slow for a fast screen)
    still: Option<Still>,
    /// the only part that changed since the last frame, in pixels (None: all of it)
    pub dirty: Option<[i32; 4]>,
}

const NOWHERE: [i32; 4] = [i32::MAX, i32::MAX, 0, 0];
struct Still { px: Vec<u8>, size: (u32, u32), view: (f32, f32, f32), was: [i32; 4] }

/// the settings the board goes by
pub struct Opts { pub keep_ink: bool, pub folder: String, pub paper_saved: bool }
pub fn opts() -> Opts {
    let v = &crate::settings::current()["board"];
    let f = v["folder"].as_str().unwrap_or("").trim().to_string();
    let home = std::env::var("HOME").unwrap_or_default();
    let f = if f.is_empty() { crate::deskicons::user_dir("PICTURES", "Pictures").join("Drawings").to_string_lossy().to_string() } else if let Some(r) = f.strip_prefix("~/") { format!("{home}/{r}") } else { f };
    Opts { keep_ink: v["keepInk"].as_bool() == Some(true), folder: f, paper_saved: v["savePaper"].as_bool() != Some(false) }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }
/// the canvases' order (blue first) from a plain colour
fn cc(c: (u8, u8, u8)) -> Color { crate::draw::c(c.0, c.1, c.2, 255) }
fn ease(t: f32) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) }
/// how far something of `ms` since `at` is, eased (1 with animations off)
fn along(at: Instant, ms: f32) -> f32 { let d = crate::draw::ms(ms); if d <= 0.0 { 1.0 } else { ease(at.elapsed().as_secs_f32() / d) } }

/// the paper's colour (None: there's none), and the drawing's three named colours on it
pub fn paper_rgb(p: &Painter, k: Paper) -> Option<(u8, u8, u8)> {
    let r = |n: &str, d| p.colors.roles.get(n).copied().unwrap_or(d);
    match k { Paper::Theme => Some(r("surface", (18, 18, 22))), Paper::White => Some((0xfb, 0xfa, 0xf7)), Paper::Black => Some((0x17, 0x18, 0x1b)), Paper::Glass => None }
}
pub fn tones(p: &Painter, k: Paper) -> qd::Tones {
    let (accent, text, danger, _) = crate::quicktools::real_tones(p);
    let dark_theme = text.0 as u32 + text.1 as u32 + text.2 as u32 > 382;
    let other = p.colors.roles.get("inverse_primary").copied().unwrap_or(accent);
    match k {
        Paper::White => (if dark_theme { other } else { accent }, (0x1d, 0x1d, 0x20), if dark_theme { (0xba, 0x1a, 0x1a) } else { danger }),
        Paper::Black => (if dark_theme { accent } else { other }, (0xf2, 0xf1, 0xee), if dark_theme { danger } else { (0xff, 0xb4, 0xab) }),
        _ => (accent, text, danger),
    }
}

/// a filling or a line as it will be, small: the choices' own pictures
fn sample(pm: &mut PixmapMut, hit: Hit, cx: f32, mid: f32, s: f32, c: Color) {
    let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true; paint.set_color(c);
    let mut st = tiny_skia::Stroke { width: 2.0 * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
    match hit {
        Hit::Fill(n) => {
            let Some(r) = tiny_skia::Rect::from_xywh((cx - 7.0) * s, (mid - 7.0) * s, 14.0 * s, 14.0 * s) else { return };
            let path = PathBuilder::from_rect(r);
            if n > 0 { let mut i = paint.clone(); i.set_color(alpha(c, if n == 1 { 0.35 } else { 1.0 })); pm.fill_path(&path, &i, tiny_skia::FillRule::Winding, Transform::identity(), None); }
            pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
        }
        Hit::Dash(n) => {
            let mut b = PathBuilder::new(); b.move_to((cx - 9.0) * s, mid * s); b.line_to((cx + 9.0) * s, mid * s);
            let Some(path) = b.finish() else { return };
            st.width = 2.4 * s;
            st.dash = match n { 1 => tiny_skia::StrokeDash::new(vec![4.4 * s, 4.7 * s], 0.0), 2 => tiny_skia::StrokeDash::new(vec![0.01, 4.5 * s], 0.0), _ => None };
            pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
        }
        _ => {}
    }
}

/// what's set beside the bar
enum Part { Inks, Slider(Hit, &'static str, f32, f32, f32), Btn(Hit, &'static str, bool), Papers, Word(Hit, &'static str, &'static str, bool), Sep }

impl Board {
    pub fn new() -> Board {
        let mut b = Board { paper: Paper::Theme, full: true, side: Side::Bottom, tips: true, through: false, look: false, hits: Vec::new(), hover: None, hover_at: Instant::now(), at: (-100.0, -100.0), drag: None, pick: None,
            bare: false, lit: None, strip: (String::new(), 0.0, Instant::now()), mask: None, more: false, still: None, dirty: None };
        b.read();
        b
    }
    /// what Settings → Desktop → Whiteboard says
    pub fn read(&mut self) {
        let v = crate::settings::current()["board"].clone();
        self.paper = PAPERS.iter().find(|p| v["paper"].as_str() == Some(p.1)).map_or(Paper::Theme, |p| p.0);
        self.full = v["size"].as_str() != Some("card");
        self.side = match v["bar"].as_str() { Some("top") => Side::Top, Some("left") => Side::Left, Some("right") => Side::Right, _ => Side::Bottom };
        self.tips = v["tips"].as_bool() != Some(false);
        if self.paper != Paper::Glass { self.through = false; }
    }
    pub fn glass(&self) -> bool { self.paper == Paper::Glass }

    /// the drawing made ready to be drawn on: the tool and its settings as they were left
    pub fn take_up(&self, sk: &mut Sketch) {
        let v = crate::settings::current()["board"].clone();
        sk.smooth = match v["smooth"].as_str() { Some("off") => 0, Some("lots") => 2, _ => 1 };
        let w = &v["with"];
        let n = |k: &str, d: f64, a: f64, z: f64| w[k].as_f64().unwrap_or(d).clamp(a, z) as f32;
        let want = match v["start"].as_str() { Some("pen") => "pen", Some("select") => "select", _ => w["tool"].as_str().unwrap_or("pen") };
        sk.tool = TOOLS.iter().find(|t| t.0 == want).map_or("pen", |t| t.0);
        sk.ink = n("ink", sk.ink as f64, 0.0, qd::INKS.len() as f64) as usize;
        if let Some(c) = w["own"].as_str().filter(|c| cpick::parse(c).is_some()) { sk.own = c.to_string(); }
        sk.size = n("size", 4.0, 1.0, 40.0);
        sk.fill = n("fill", 0.0, 0.0, 2.0) as u8; sk.dash = n("dash", 0.0, 0.0, 2.0) as u8;
        sk.round = n("round", 8.0, 0.0, 60.0); sk.tsize = n("letters", 24.0, 10.0, 120.0);
        // (nothing on it yet: at its real size, not how far out it was zoomed last time)
        if sk.lines.is_empty() || self.glass() { sk.z = 1.0; }
        if self.glass() { sk.ox = 0.0; sk.oy = 0.0; sk.grid = "off".into(); if sk.tool == "hand" { sk.tool = "pen"; } }
    }
    /// what's being drawn with, remembered for the next time
    pub fn put_away(&self, sk: &mut Sketch) {
        sk.write_end();
        sk.sel.clear();
        crate::settings::write("board.with", serde_json::json!({ "tool": sk.tool, "ink": sk.ink, "own": sk.own, "size": sk.size, "fill": sk.fill, "dash": sk.dash, "round": sk.round, "letters": sk.tsize }));
    }

    /// the paper's place on a screen `w` × `h` big
    pub fn page(&self, w: f32, h: f32) -> Box4 {
        if self.full || self.glass() { return (0.0, 0.0, w, h); }
        let (pw, ph) = ((w * 0.82).min(1800.0).max(w.min(700.0)), (h * 0.82).min(1200.0).max(h.min(520.0)));
        (((w - pw) / 2.0).round(), ((h - ph) / 2.0).round(), pw.round(), ph.round())
    }

    // ── what's pressed ──

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> { self.hits.iter().rev().find(|h| within(&(h.0, h.1, h.2, h.3), x, y)).map(|h| h.4) }
    fn pad(&self) -> Option<Box4> { self.hits.iter().find(|h| h.4 == Hit::Page).map(|h| (h.0, h.1, h.2, h.3)) }
    fn snaps(sk: &Sketch) -> bool { sk.snap && sk.grid != "off" }

    /// the value a slider is at with the pointer on it, set (on the selection, or for what's next)
    fn slide(&self, sk: &mut Sketch, hit: Hit, x: f32, live: bool) {
        let Some(h) = self.hits.iter().find(|h| h.4 == hit) else { return };
        let k = ((x - h.0) / h.2).clamp(0.0, 1.0);
        let z = sk.z;
        let picked = sk.tool == "select" && !sk.sel.is_empty();
        match hit {
            Hit::Width => { let v = (1.0 + k * k * 39.0).round(); if picked { sk.restyle(live, |l| if !matches!(l.t.as_str(), "img" | "text" | "step") { l.s = v / z; }); } else { sk.size = v; } }
            Hit::Letters => {
                let v = (10.0 + k * k * 110.0).round();
                if picked {
                    sk.restyle(live, |l| if l.t == "text" { let f = v / z / l.s.max(0.001); l.s *= f; if l.pts.len() >= 4 { l.pts[2] *= f; l.pts[3] *= f; } } else if l.t == "step" { l.s = v * 1.5 / z; });
                } else { sk.tsize = v; }
            }
            Hit::Corners => { let v = (k * 60.0).round(); if picked { sk.restyle(live, |l| if l.t == "rect" { l.round = v / z; }); } else { sk.round = v; } }
            _ => {}
        }
    }

    fn set_own(&mut self, sk: &mut Sketch, code: &str) {
        // (a colour only: no see-through part)
        let c: String = code.chars().take(7).collect();
        sk.own = c.clone(); sk.ink = qd::INKS.len();
        if sk.tool == "select" { sk.restyle(true, |l| if l.t != "img" { l.c = c.clone(); }); }
        else if let Some((i, _, _)) = &sk.typing { let i = *i; if let Some(l) = sk.lines.get_mut(i) { l.c = c; } }
    }

    /// pressed at (x, y); `button` 0 the left, 1 the right or the middle
    pub fn press(&mut self, p: &mut Painter, sk: &mut Sketch, x: f32, y: f32, button: u8, shift: bool, screen: (f32, f32)) -> Act {
        self.at = (x, y);
        let Some(hit) = self.hit(x, y) else { return Act::None };
        // (the colour card is open: its own parts; anywhere else puts it away, and on the
        // paper the drawing goes on at once)
        if let Some(c) = &mut self.pick {
            if let Hit::Pick(part) = hit {
                let b = (0.0, 0.0, screen.0, screen.1);
                match part {
                    1..=3 => { c.typing = None; c.drag(part, x, y, b); let code = c.code(); self.drag = Some(Drag::Pick(part)); self.set_own(sk, &code); }
                    4 => { if c.typing.is_none() { c.typing = Some(c.code()); } }
                    n if n >= 10 => { let t = cpick::preset(p, n as usize - 10); c.typing = None; c.set_code(&t); self.set_own(sk, &t); }
                    _ => {}
                }
                return Act::None;
            }
            if hit != Hit::Ground { self.pick = None; if hit == Hit::Out { return Act::None; } }
        }
        if button != 0 && hit != Hit::Page { return Act::None; }
        let picked = sk.tool == "select" && !sk.sel.is_empty();
        if !matches!(hit, Hit::Page | Hit::Ground | Hit::Ink(_) | Hit::Width | Hit::Letters | Hit::Plate) { sk.write_end(); }
        match hit {
            Hit::Page => {
                self.look = false;
                let Some(b) = self.pad() else { return Act::None };
                let (px, py) = (x - b.0, y - b.1);
                if button != 0 { if !self.glass() { sk.press(px, py, 1, "", false); self.drag = Some(Drag::Page); } return Act::None; }
                // (in the text being written: its caret there, Shift or dragged selects, twice a word)
                if sk.typing.is_some() {
                    let rows = sk.letter_ends(p);
                    if let Some(n) = sk.letter_at(&rows, px, py, true) {
                        let text = sk.written().unwrap_or("").to_string();
                        match crate::typed::presses(&text, x + y, 6.0, shift) {
                            2 => { let (a, b) = crate::typed::word_at(&text, n); sk.caret_to(a, false); sk.caret_to(b, true); }
                            3 => { sk.caret_to(0, false); sk.caret_to(text.chars().count(), true); }
                            _ => { sk.caret_to(n, shift); self.drag = Some(Drag::Text(rows)); }
                        }
                        return Act::None;
                    }
                }
                // (a click while writing ends the text: it doesn't start another)
                if sk.write_end() && sk.tool == "text" { return Act::None; }
                match sk.tool {
                    "select" => sk.pick(px, py, shift),
                    "text" => { sk.write_at(px, py); return Act::None; }
                    "step" => { sk.mark_at(px, py); return Act::None; }
                    _ => { let (c, s) = (sk.colour(), Self::snaps(sk)); sk.press(px, py, 0, &c, s); }
                }
                self.drag = Some(Drag::Page);
            }
            Hit::Out => return Act::Close,
            Hit::Ground | Hit::Pick(_) => {}
            Hit::Through => { self.through = !self.through; self.look = false; sk.sel.clear(); return Act::Input; }
            Hit::Tool(t) => return self.tool(sk, t),
            Hit::Undo => sk.undo(),
            Hit::Redo => sk.redo(),
            Hit::Look => self.look = !self.look,
            Hit::Paste => return Act::Paste,
            Hit::Copy => return Act::Copy,
            Hit::Save => return Act::Save,
            Hit::Close => return Act::Close,
            Hit::Prefs => return Act::Prefs,
            Hit::Clear => {
                if sk.clear_armed.is_some_and(|t| t.elapsed().as_millis() < 2500) { sk.clear(); sk.clear_armed = None; } else if !sk.lines.is_empty() { sk.clear_armed = Some(Instant::now()); }
            }
            Hit::Ink(i) => {
                if i == qd::INKS.len() {
                    let at = self.hits.iter().find(|h| h.4 == hit).map_or((x, y, 24.0, 24.0), |h| (h.0, h.1 - 8.0, h.2, h.3 + 16.0));
                    let own = sk.own.clone();
                    self.pick = Some(CPick::new("board", 0, &own, false, at));
                }
                sk.ink = i;
                let c = sk.colour();
                if picked { sk.restyle(false, |l| if l.t != "img" { l.c = c.clone(); }); }
                if let Some((i, _, _)) = &sk.typing { let i = *i; if let Some(l) = sk.lines.get_mut(i) { l.c = c; } }
            }
            Hit::Width | Hit::Letters | Hit::Corners => {
                self.drag = Some(Drag::Slider(hit, picked.then(|| sk.lines.clone())));
                self.slide(sk, hit, x, true);
                self.letters_now(sk);
            }
            Hit::Fill(n) => if picked { sk.restyle(false, |l| if matches!(l.t.as_str(), "rect" | "ellipse") { l.fill = n; }) } else { sk.fill = n },
            Hit::Dash(n) => if picked { sk.restyle(false, |l| if matches!(l.t.as_str(), "line" | "arrow" | "rect" | "ellipse") { l.dash = n; }) } else { sk.dash = n },
            Hit::Plate => {
                if picked { let on = sk.picked().iter().any(|l| l.t == "text" && l.fill == 0); sk.restyle(false, |l| if l.t == "text" { l.fill = if on { 2 } else { 0 }; }); }
                else {
                    sk.fill = if sk.fill > 0 { 0 } else { 2 };
                    let f = sk.fill;
                    if let Some((i, _, _)) = &sk.typing { let i = *i; if let Some(l) = sk.lines.get_mut(i) { l.fill = f; } }
                }
            }
            Hit::Double => { let w = sk.picked(); sk.put(&w, None); }
            Hit::Front => sk.restack(true),
            Hit::Back => sk.restack(false),
            Hit::Delete => { sk.delete_sel(); }
            Hit::Paper(k) => { let id = PAPERS.iter().find(|p| p.0 == k).map_or("theme", |p| p.1); crate::settings::write("board.paper", id.into()); self.read(); return Act::Input; }
            Hit::Grid(g) => { sk.grid = g.into(); crate::settings::write("quick.drawGrid", g.into()); }
            Hit::Snap => { sk.snap = !sk.snap; crate::settings::write("quick.drawSnap", sk.snap.into()); }
            Hit::Big => { self.full = !self.full; crate::settings::write("board.size", if self.full { "full" } else { "card" }.into()); }
            Hit::ZoomOut | Hit::ZoomIn | Hit::Zoom100 | Hit::Fit => self.zoom(sk, hit),
        }
        Act::None
    }
    /// the text being written takes a new size at once
    fn letters_now(&self, sk: &mut Sketch) {
        let s = sk.tsize / sk.z;
        if let Some((i, _, _)) = &sk.typing { let i = *i; if let Some(l) = sk.lines.get_mut(i) { l.s = s; } }
    }
    fn zoom(&self, sk: &mut Sketch, hit: Hit) {
        if self.glass() { return; }
        let Some(b) = self.pad() else { return };
        let (cx, cy) = (b.2 / 2.0, b.3 / 2.0);
        match hit { Hit::ZoomOut => sk.zoom_at(cx, cy, 1.0 / 1.25), Hit::ZoomIn => sk.zoom_at(cx, cy, 1.25), Hit::Zoom100 => { let z = sk.z; sk.zoom_at(cx, cy, 1.0 / z) } _ => sk.fit(b.2, b.3) }
        sk.save_view();
    }
    fn tool(&mut self, sk: &mut Sketch, t: &'static str) -> Act {
        if t == "hand" && self.glass() { return Act::None; }
        sk.write_end();
        if t != "select" { sk.sel.clear(); }
        sk.tool = t;
        self.look = false; self.pick = None;
        // (a tool taken: the drawing is drawn on again)
        if std::mem::take(&mut self.through) { Act::Input } else { Act::None }
    }

    /// the pointer moved: true when there's something to draw
    pub fn motion(&mut self, sk: &mut Sketch, x: f32, y: f32, shift: bool, screen: (f32, f32)) -> bool {
        self.at = (x, y);
        match &self.drag {
            Some(Drag::Page) => {
                let Some(b) = self.pad() else { return false };
                let (px, py) = (x - b.0, y - b.1);
                let s = Self::snaps(sk);
                let ring = sk.tool == "eraser";
                return if sk.tool == "select" && !sk.panning() { sk.pick_motion(px, py, shift, s) } else { let m = sk.motion(px, py, s); if shift { sk.straighten(); } m || ring };
            }
            Some(Drag::Text(rows)) => {
                let Some(b) = self.pad() else { return false };
                if let Some(n) = sk.letter_at(rows, x - b.0, y - b.1, false) { sk.caret_to(n, true); }
                return true;
            }
            Some(Drag::Slider(h, before)) => { let (h, live) = (*h, before.is_some()); self.slide(sk, h, x, live); self.letters_now(sk); return true; }
            Some(Drag::Pick(part)) => {
                let part = *part;
                let Some(c) = &mut self.pick else { return false };
                c.drag(part, x, y, (0.0, 0.0, screen.0, screen.1));
                let code = c.code();
                self.set_own(sk, &code);
                return true;
            }
            None => {}
        }
        let h = self.hit(x, y).filter(|h| !matches!(h, Hit::Page | Hit::Ground | Hit::Out));
        // (the eraser's ring goes with the pointer)
        let ring = sk.tool == "eraser" && !self.through;
        if h != self.hover { self.hover = h; self.hover_at = Instant::now(); return true; }
        ring
    }
    pub fn leave(&mut self) -> bool { self.at = (-100.0, -100.0); self.hover.take().is_some() }
    pub fn release(&mut self, sk: &mut Sketch) -> bool {
        match self.drag.take() {
            Some(Drag::Page) => { if sk.tool == "select" && !sk.panning() { sk.pick_release(); } else { sk.release(); } }
            Some(Drag::Slider(_, Some(before))) => sk.restyled(before),
            Some(_) => {}
            None => return false,
        }
        true
    }
    pub fn wheel(&mut self, sk: &mut Sketch, x: f32, y: f32, dx: f32, dy: f32, shift: bool) -> bool {
        if self.glass() || self.hit(x, y) != Some(Hit::Page) { return false; }
        let Some(b) = self.pad() else { return false };
        if shift || dx != 0.0 { sk.slide_view(if dx != 0.0 { dx } else { dy } * 60.0, 0.0); } else { sk.zoom_at(x - b.0, y - b.1, 1.15f32.powf(-dy)); }
        true
    }

    /// a key
    #[allow(clippy::too_many_arguments)]
    pub fn key(&mut self, sk: &mut Sketch, sym: smithay_client_toolkit::seat::keyboard::Keysym, utf8: Option<&str>, ctrl: bool, shift: bool) -> Act {
        self.still = None;
        use smithay_client_toolkit::seat::keyboard::Keysym as K;
        let l = crate::typed::latin(sym);
        // the colour's code being typed
        if let Some(c) = &mut self.pick {
            if c.typing.is_some() {
                match sym {
                    K::Escape => c.typing = None,
                    // (one that isn't a code here stays to be put right, as in Settings: the card says why (#982))
                    K::Return | K::KP_Enter => { let t = c.typing.clone().unwrap_or_default(); if c.set_code(&t) { c.typing = None; let code = c.code(); self.set_own(sk, &code); } else { crate::sounds::play("error"); } }
                    _ => { if let Some(t) = &mut c.typing { crate::typed::edit(t, sym, utf8, ctrl, shift, None, 9); } }
                }
                return Act::None;
            }
            if sym == K::Escape { self.pick = None; return Act::None; }
        }
        if sk.typing.is_some() {
            match sym {
                K::Escape => { sk.write_end(); }
                K::Return | K::KP_Enter if !shift => { sk.write_end(); }
                K::Return | K::KP_Enter => sk.write("\n"),
                _ if ctrl && matches!(l, K::v | K::V) => return Act::Paste,
                _ if ctrl && matches!(l, K::s | K::S) => { sk.write_end(); return Act::Save; }
                _ => {
                    sk.write_edit(sym, utf8, ctrl, shift);
                }
            }
            return Act::None;
        }
        if ctrl {
            match l {
                K::z if !shift => sk.undo(),
                K::z | K::Z | K::y | K::Y => sk.redo(),
                K::a | K::A => { self.tool(sk, "select"); sk.select_all(); }
                K::d | K::D => { let w = sk.picked(); sk.put(&w, None); }
                K::c | K::C => return if sk.sel.is_empty() { Act::Copy } else { Act::CopyPicked },
                K::x | K::X if !sk.sel.is_empty() => return Act::CutPicked,
                K::v | K::V => return Act::Paste,
                K::s | K::S => return Act::Save,
                K::plus | K::equal | K::KP_Add => self.zoom(sk, Hit::ZoomIn),
                K::minus | K::KP_Subtract => self.zoom(sk, Hit::ZoomOut),
                K::_0 | K::KP_0 => self.zoom(sk, Hit::Zoom100),
                _ => {}
            }
            return Act::None;
        }
        let step = if shift { 10.0 } else { 1.0 };
        match sym {
            K::Escape => {
                if self.look { self.look = false; } else if !sk.sel.is_empty() { sk.sel.clear(); } else { return Act::Close; }
            }
            K::Delete | K::BackSpace => { sk.delete_sel(); }
            K::Left => { sk.nudge(-step, 0.0); } K::Right => { sk.nudge(step, 0.0); } K::Up => { sk.nudge(0.0, -step); } K::Down => { sk.nudge(0.0, step); }
            K::bracketright => sk.restack(true),
            K::bracketleft => sk.restack(false),
            K::Tab => self.bare = !self.bare,
            K::F11 => { self.full = !self.full; crate::settings::write("board.size", if self.full { "full" } else { "card" }.into()); }
            _ => {
                let c = l.key_char().map(|c| c.to_ascii_uppercase());
                // (1 to 9 and 0: the tools in their order, as well as their letters)
                let n = c.and_then(|c| c.to_digit(10)).map(|d| if d == 0 { 9 } else { d as usize - 1 });
                if let Some(t) = TOOLS.iter().enumerate().find(|(i, t)| n == Some(*i) || c.is_some_and(|c| t.3.starts_with(c))) { return self.tool(sk, t.1.0); }
                if c == Some('F') { self.zoom(sk, Hit::Fit); }
                if c == Some('B') { self.look = !self.look; }
            }
        }
        Act::None
    }

    // ── how it's painted ──

    /// what can be set now: what they are (a name that changes when they do), and they
    fn parts(&self, sk: &Sketch) -> (String, Vec<Part>) {
        use Part::*;
        if self.look {
            let mut v = vec![Papers];
            if !self.glass() {
                v.extend([Sep, Btn(Hit::Grid("off"), "grid_off", sk.grid == "off"), Btn(Hit::Grid("dots"), "blur_on", sk.grid == "dots"), Btn(Hit::Grid("lines"), "grid_on", sk.grid == "lines")]);
                if sk.grid != "off" { v.push(Word(Hit::Snap, "grid_guides", "Snap", sk.snap)); }
            }
            return (format!("look{}{}", self.glass(), sk.grid != "off"), v);
        }
        if self.through { return (String::new(), Vec::new()); }
        let fills = |n: u8| [Btn(Hit::Fill(0), "", n == 0), Btn(Hit::Fill(1), "", n == 1), Btn(Hit::Fill(2), "", n == 2)];
        let dashes = |n: u8| [Btn(Hit::Dash(0), "", n == 0), Btn(Hit::Dash(1), "", n == 1), Btn(Hit::Dash(2), "", n == 2)];
        let width = |v: f32| Slider(Hit::Width, "line_weight", v, 1.0, 40.0);
        let letters = |v: f32| Slider(Hit::Letters, "text_fields", v, 10.0, 120.0);
        let round = |v: f32| Slider(Hit::Corners, "rounded_corner", v, 0.0, 60.0);
        let mut v = Vec::new();
        match sk.tool {
            "select" => {
                let what = sk.picked();
                let Some(first) = what.first() else { return (String::new(), v) };
                let any = |t: &[&str]| what.iter().find(|l| t.contains(&l.t.as_str()));
                if what.iter().any(|l| l.t != "img") { v.push(Inks); }
                if let Some(l) = any(&["pen", "hl", "line", "arrow", "rect", "ellipse"]) { v.push(width(l.s * sk.z)); }
                if let Some(l) = any(&["text", "step"]) { v.push(letters(if l.t == "step" { l.s * sk.z / 1.5 } else { l.s * sk.z })); }
                if let Some(l) = any(&["rect", "ellipse"]) { v.push(Sep); v.extend(fills(l.fill)); }
                if let Some(l) = any(&["line", "arrow", "rect", "ellipse"]) { v.push(Sep); v.extend(dashes(l.dash)); }
                if let Some(l) = any(&["rect"]) { v.push(round(l.round * sk.z)); }
                if let Some(l) = any(&["text"]) { v.push(Btn(Hit::Plate, "format_color_fill", l.fill > 0)); }
                if !v.is_empty() { v.push(Sep); }
                v.extend([Btn(Hit::Double, "content_copy", false), Btn(Hit::Front, "arrow_upward", false), Btn(Hit::Back, "arrow_downward", false), Btn(Hit::Delete, "delete", false)]);
                let mut kinds: Vec<&str> = what.iter().map(|l| l.t.as_str()).collect(); kinds.sort_unstable(); kinds.dedup();
                let _ = first;
                return (format!("select {kinds:?}"), v);
            }
            "pen" | "hl" => v.extend([Inks, width(sk.size)]),
            "line" | "arrow" => { v.extend([Inks, width(sk.size), Sep]); v.extend(dashes(sk.dash)); }
            "rect" | "ellipse" => { v.extend([Inks, width(sk.size), Sep]); v.extend(fills(sk.fill)); v.push(Sep); v.extend(dashes(sk.dash)); if sk.tool == "rect" { v.push(round(sk.round)); } }
            "text" => v.extend([Inks, letters(sk.tsize), Btn(Hit::Plate, "format_color_fill", sk.fill > 0)]),
            "step" => v.extend([Inks, letters(sk.tsize)]),
            "eraser" => v.push(width(sk.size)),
            _ => {}
        }
        // (the same choices for a pen and a highlighter: nothing to change over)
        let name = match sk.tool { "hl" => "pen", "arrow" => "line", t => t };
        (name.to_string(), v)
    }

    /// the whole board drawn into `canvas`; `k` how far it has come in (1) or gone (0)
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&mut self, p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, sk: &mut Sketch, k: f32) {
        let (lw, lh) = (w as f32 / s, h as f32 / s);
        let pg = self.page(lw, lh);
        self.dirty = None;
        // (over the apps with one of their pictures held by the hand, or a card open: the long way)
        let live = k >= 1.0 && matches!(self.drag, Some(Drag::Page)) && sk.live() && self.pick.is_none();
        if live {
            if let Some(st) = self.still.take_if(|st| st.size == (w, h) && st.view == (sk.ox, sk.oy, sk.z)) {
                canvas.copy_from_slice(&st.px);
                self.in_hand(p, canvas, w, h, s, pg, sk, st, true);
                return;
            }
        }
        self.still = None;
        self.more = k < 1.0;
        self.hits.clear();
        let whole = pg.2 >= lw && pg.3 >= lh;
        let paper = paper_rgb(p, self.paper);
        // the paper
        let fill = |canvas: &mut [u8], c: [u8; 4]| canvas.chunks_exact_mut(4).for_each(|q| q.copy_from_slice(&c));
        match paper {
            Some(c) if whole => fill(canvas, [c.2, c.1, c.0, 255]),
            // (round a small board the desktop is dimmed)
            Some(_) => fill(canvas, [0, 0, 0, 110]),
            None => canvas.fill(0),
        }
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
        let (px, py, pw, ph) = ((pg.0 * s).round(), (pg.1 * s).round(), (pg.2 * s).round(), (pg.3 * s).round());
        if !whole {
            self.hits.push((0.0, 0.0, lw, lh, Hit::Out));
            let r = crate::draw::theme_corner(pg.3, 6.0) * s;
            if let Some(c) = paper { crate::draw::exact(|| Painter::pill(&mut pm, px, py, pw, ph, r, cc(c))); }
            let at = [px as i32, py as i32, pw as i32, ph as i32];
            if self.mask.as_ref().is_none_or(|m| m.0 != (w, h, at, r.to_bits())) {
                let mut m = Mask::new(w, h);
                if let Some(m) = &mut m { crate::faces::round_mask(m, px, py, pw, ph, crate::draw::exact(|| crate::draw::drawn_corner(r, pw, ph))); }
                self.mask = m.map(|m| ((w, h, at, r.to_bits()), m));
            }
        }
        let tn = tones(p, self.paper);
        sk.ready(p, s, tn);
        let grid = if self.glass() { "off".to_string() } else { sk.grid.clone() };
        let line = alpha(cc(tn.1), 0.2);
        qd::paint_pad_into(&mut pm, px as i32, py as i32, self.mask.as_ref().filter(|_| !whole).map(|m| &m.1), sk, pw as u32, ph as u32, s, &grid, line, tn.0, tn.1, tn.2, !live);
        self.hits.push((pg.0, pg.1, pg.2, pg.3, Hit::Page));
        let accent = p.colors.accent;
        if !live { self.marks(p, &mut pm, s, pg, sk, accent); }
        if sk.lines.is_empty() && !sk.busy() && sk.typing.is_none() && !self.glass() && !self.bare {
            let t = "Draw anywhere: the wheel zooms, the right button moves around";
            let tw = p.width_k(t, 13.0 * s, 0);
            p.text_k(&mut pm, t, px + (pw - tw) / 2.0, py + ph / 2.0, 13.0 * s, alpha(cc(tn.1), 0.55), 0);
        }
        // (it can't be saved: said as long as that's so)
        if sk.unsaved && !self.glass() {
            let t = crate::i18n::tr("Not saved yet: trying again");
            let tw = p.width_k(t, 12.0 * s, 5);
            let (bx, by, bw, bh) = (px + (pw - tw) / 2.0 - 14.0 * s, py + ph - 108.0 * s, tw + 28.0 * s, 28.0 * s);
            Painter::pill(&mut pm, bx, by, bw, bh, crate::draw::theme_corner(28.0, 14.0) * s, cc((0xc6, 0x3a, 0x3a)));
            p.text_k(&mut pm, t, bx + 14.0 * s, by + bh / 2.0, 12.0 * s, Color::WHITE, 5);
        }
        if !self.bare { self.bars(p, &mut pm, s, pg, sk, k); }
        if let Some(c) = self.pick.clone() {
            for h in cpick::card(p, &mut pm, &c, (8.0, 8.0, lw - 8.0, lh - 8.0), s) { self.hits.push((h.0, h.1, h.2, h.3, Hit::Pick(h.4))); }
        }
        if live {
            let st = Still { px: canvas.to_vec(), size: (w, h), view: (sk.ox, sk.oy, sk.z), was: NOWHERE };
            let again = !self.more;
            self.in_hand(p, canvas, w, h, s, pg, sk, st, again);
            self.dirty = None;
        }
        // coming in, or going: all of it at once
        if k < 1.0 {
            let a = (k * 256.0) as u16;
            canvas.iter_mut().for_each(|b| *b = ((*b as u16 * a) >> 8) as u8);
        }
    }

    /// what's in hand drawn on a canvas the rest is on already, under the bars (`again`: the rest
    /// stays as it is for the next frame)
    #[allow(clippy::too_many_arguments)]
    fn in_hand(&mut self, p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, pg: Box4, sk: &Sketch, mut st: Still, again: bool) {
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
        let whole = pg.2 >= w as f32 / s && pg.3 >= h as f32 / s;
        qd::paint_live(&mut pm, (pg.0 * s).round() as i32, (pg.1 * s).round() as i32, self.mask.as_ref().filter(|_| !whole).map(|m| &m.1), sk, s, tones(p, self.paper));
        self.marks(p, &mut pm, s, pg, sk, p.colors.accent);
        // (the bars lie over the drawing: put back row by row, their round corners left out. The line
        // shows over their faint shadow meanwhile)
        for g in self.hits.iter().filter(|q| q.4 == Hit::Ground) {
            let r = crate::draw::theme_corner(g.3.min(g.2), 6.0).min(g.2.min(g.3) / 2.0).max(0.0) * s;
            let (x0, y0, x1, y1) = (g.0 * s, g.1 * s, (g.0 + g.2) * s, (g.1 + g.3) * s);
            for y in (y0.ceil().max(0.0) as usize)..(y1.floor().clamp(0.0, h as f32) as usize) {
                let mid = y as f32 + 0.5;
                let d = (r - (mid - y0).min(y1 - mid)).clamp(0.0, r);
                let cut = r - (r * r - d * d).sqrt();
                let (a, b) = (((x0 + cut).ceil().clamp(0.0, w as f32)) as usize, ((x1 - cut).floor().clamp(0.0, w as f32)) as usize);
                if b > a { let row = y * w as usize; canvas[(row + a) * 4..(row + b) * 4].copy_from_slice(&st.px[(row + a) * 4..(row + b) * 4]); }
            }
        }
        // (where it is and where it was: the only places that changed)
        let now = sk.live_box().map_or(NOWHERE, |b| {
            let m = 16.0;
            [((pg.0 + b[0] - m) * s) as i32, ((pg.1 + b[1] - m) * s) as i32, ((pg.0 + b[2] + m) * s) as i32 + 1, ((pg.1 + b[3] + m) * s) as i32 + 1]
        });
        let now = [now[0].max(0), now[1].max(0), now[2].clamp(0, w as i32), now[3].clamp(0, h as i32)];
        let both = [now[0].min(st.was[0]), now[1].min(st.was[1]), now[2].max(st.was[2]), now[3].max(st.was[3])];
        self.dirty = Some(both);
        st.was = now;
        self.still = again.then_some(st);
    }

    /// on the drawing: what's selected, the box being dragged, the caret, the eraser's ring
    fn marks(&self, p: &mut Painter, pm: &mut PixmapMut, s: f32, pg: Box4, sk: &Sketch, accent: Color) {
        if self.bare { return; }
        let to = |b: [f32; 4], g: f32| [pg.0 + (b[0] - sk.ox) * sk.z - g, pg.1 + (b[1] - sk.oy) * sk.z - g, pg.0 + (b[2] - sk.ox) * sk.z + g, pg.1 + (b[3] - sk.oy) * sk.z + g];
        let frame = |pm: &mut PixmapMut, b: [f32; 4], dash: bool| {
            let Some(r) = tiny_skia::Rect::from_ltrb(b[0].min(b[2]) * s, b[1].min(b[3]) * s, b[0].max(b[2]) * s + 0.5, b[1].max(b[3]) * s + 0.5) else { return };
            let mut paint = tiny_skia::Paint::default(); paint.set_color(accent); paint.anti_alias = true;
            let st = tiny_skia::Stroke { width: 1.5 * s, dash: if dash { tiny_skia::StrokeDash::new(vec![6.0 * s, 5.0 * s], 0.0) } else { None }, ..Default::default() };
            pm.stroke_path(&PathBuilder::from_rect(r), &paint, &st, Transform::identity(), None);
        };
        if let Some(b) = sk.lasso {
            let q = to([b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])], 0.0);
            Painter::pill_plain(pm, q[0] * s, q[1] * s, (q[2] - q[0]) * s, (q[3] - q[1]) * s, 0.0, alpha(accent, 0.12));
            frame(pm, q, false);
        }
        if let Some(b) = sk.sel_box().filter(|_| sk.tool == "select") {
            let q = to(b, 6.0);
            frame(pm, q, true);
            for (x, y) in [(q[0], q[1]), (q[2], q[1]), (q[0], q[3]), (q[2], q[3])] {
                crate::draw::exact(|| {
                    Painter::pill_plain(pm, (x - 6.0) * s, (y - 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, accent);
                    Painter::pill_plain(pm, (x - 4.0) * s, (y - 4.0) * s, 8.0 * s, 8.0 * s, 4.0 * s, crate::draw::c(255, 255, 255, 255));
                });
            }
        }
        for b in sk.marked(p) { Painter::pill_plain(pm, (pg.0 + b[0]) * s, (pg.1 + b[1]) * s, b[2] * s, b[3] * s, 3.0 * s, alpha(accent, 0.3)); }
        if let Some((x, y, ht)) = sk.caret(p) { Painter::pill_plain(pm, (pg.0 + x) * s, (pg.1 + y) * s, (2.0 * s).max(1.0), ht * s, 0.0, accent); }
        if sk.tool == "eraser" && !self.through && within(&pg, self.at.0, self.at.1) && self.hover.is_none() {
            let r = (sk.size + 6.0) * s;
            if let Some(c) = PathBuilder::from_circle(self.at.0 * s, self.at.1 * s, r) {
                let mut paint = tiny_skia::Paint::default(); paint.anti_alias = true;
                paint.set_color(crate::draw::c(0, 0, 0, 120));
                pm.stroke_path(&c, &paint, &tiny_skia::Stroke { width: 3.0 * s, ..Default::default() }, Transform::identity(), None);
                paint.set_color(crate::draw::c(255, 255, 255, 230));
                pm.stroke_path(&c, &paint, &tiny_skia::Stroke { width: 1.4 * s, ..Default::default() }, Transform::identity(), None);
            }
        }
    }

    /// one bar's ground: the menus' colour, with the style's finish and a soft edge under it
    fn ground(&self, p: &Painter, pm: &mut PixmapMut, b: Box4, s: f32) {
        let (x, y, w, h) = b;
        let r = crate::draw::theme_corner(h.min(w), 6.0);
        let base = p.colors.m("surface_container_high", (36, 36, 40), 1.0);
        for (g, a) in [(5.0, 0.05), (3.0, 0.07), (1.0, 0.10)] { Painter::pill(pm, (x - g) * s, (y - g + 2.0) * s, (w + 2.0 * g) * s, (h + 2.0 * g) * s, (r + g) * s, crate::draw::c(0, 0, 0, (a * 255.0) as u8)); }
        // (over your apps: as see-through as the menus are; on paper there's nothing to see through to)
        let ground = if self.glass() && !crate::draw::look().liquid { p.colors.frame() } else { base };
        Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, ground);
        crate::finish::panel(pm, x * s, y * s, w * s, h * s, r * s, s, p.colors.accent);
    }

    fn bars(&mut self, p: &mut Painter, pm: &mut PixmapMut, s: f32, pg: Box4, sk: &Sketch, k: f32) {
        let (text, sub, accent) = (p.colors.text, p.colors.m("on_surface_variant", (160, 160, 160), 1.0), p.colors.accent);
        let high = p.colors.m("surface_container_highest", (52, 52, 58), 1.0);
        let (lit, on_lit) = (p.colors.m("primary", (200, 190, 255), 1.0), p.colors.m("on_primary", (20, 20, 30), 1.0));
        let upright = matches!(self.side, Side::Left | Side::Right);
        // the bar's buttons: what, icon, name, key, can be pressed (None: a gap)
        type Item = Option<(Hit, &'static str, &'static str, &'static str, bool)>;
        let mut items: Vec<Item> = Vec::new();
        if self.glass() { items.push(Some((Hit::Through, "ads_click", "Use the apps under it", "", true))); items.push(None); }
        items.extend(TOOLS.iter().filter(|t| !(self.glass() && t.0 == "hand")).map(|t| Some((Hit::Tool(t.0), t.1, t.2, t.3, true))));
        let has = !sk.lines.is_empty();
        let armed = sk.clear_armed.is_some_and(|t| t.elapsed().as_millis() < 2500);
        items.extend([None, Some((Hit::Undo, "undo", "Undo", "Ctrl+Z", sk.can_undo())), Some((Hit::Redo, "redo", "Redo", "Ctrl+Shift+Z", sk.can_redo())), None,
            Some((Hit::Look, "wallpaper", "Background and grid", "B", true)), Some((Hit::Paste, "content_paste", "Paste", "Ctrl+V", true)),
            Some((Hit::Clear, "delete", if armed { "Again to clear it all" } else { crate::i18n::clear() }, "", has)), None,
            Some((Hit::Copy, "content_copy", "Copy as a picture", "Ctrl+C", has)), Some((Hit::Save, "save", if self.glass() { "Save with what's under it" } else { "Save" }, "Ctrl+S", has || self.glass())),
            Some((Hit::Close, "close", "Close", "Esc", true))]);
        let (n, gaps) = (items.iter().flatten().count() as f32, items.iter().filter(|i| i.is_none()).count() as f32);
        let room = if upright { pg.3 } else { pg.2 } - 32.0;
        // (a narrow screen: smaller buttons, not some left out)
        let bs = (((room - 16.0 - gaps * 13.0) / n) - 4.0).clamp(22.0, 40.0);
        let len = 12.0 + n * (bs + 4.0) - 4.0 + gaps * 13.0;
        let thick = bs + 12.0;
        let off = (1.0 - k) * 26.0;
        let edge = 18.0;
        let bar: Box4 = match self.side {
            Side::Bottom => (pg.0 + (pg.2 - len) / 2.0, pg.1 + pg.3 - edge - thick + off, len, thick),
            Side::Top => (pg.0 + (pg.2 - len) / 2.0, pg.1 + edge - off, len, thick),
            Side::Left => (pg.0 + edge - off, pg.1 + (pg.3 - len) / 2.0, thick, len),
            Side::Right => (pg.0 + pg.2 - edge - thick + off, pg.1 + (pg.3 - len) / 2.0, thick, len),
        };
        self.ground(p, pm, bar, s);
        self.hits.push((bar.0, bar.1, bar.2, bar.3, Hit::Ground));
        // where each goes
        let mut at = if upright { bar.1 } else { bar.0 } + 6.0;
        let mut places: Vec<(Box4, usize)> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if it.is_none() {
                let c = alpha(text, 0.16);
                if upright { Painter::pill_plain(pm, (bar.0 + 12.0) * s, ((at + 4.0) * s).round(), (thick - 24.0) * s, s.max(1.0), 0.0, c); } else { Painter::pill_plain(pm, ((at + 4.0) * s).round(), (bar.1 + 12.0) * s, s.max(1.0), (thick - 24.0) * s, 0.0, c); }
                at += 13.0;
                continue;
            }
            places.push((if upright { (bar.0 + 6.0, at, bs, bs) } else { (at, bar.1 + 6.0, bs, bs) }, i));
            at += bs + 4.0;
        }
        let r = crate::draw::theme_corner(bs, 2.0);
        // the tool in hand: its lit ground glides from the one before
        let now = if self.through { Hit::Through } else { Hit::Tool(sk.tool) };
        let mut tool_at = None;
        if let Some((b, _)) = places.iter().find(|(_, i)| items[*i].is_some_and(|t| t.0 == now)) {
            // (kept from the bar's own corner: the bar moving isn't the button moving)
            let rel = (b.0 - bar.0, b.1 - bar.1);
            let (from, t0) = match self.lit { Some((f, to, t)) if to == rel => (f, t), Some((f, to, t)) => { let g = along(t, 190.0); ((f.0 + (to.0 - f.0) * g, f.1 + (to.1 - f.1) * g), Instant::now()) } None => (rel, Instant::now()) };
            self.lit = Some((from, rel, t0));
            let g = along(t0, 190.0);
            if g < 1.0 && from != rel { self.more = true; }
            let (x, y) = (bar.0 + from.0 + (rel.0 - from.0) * g, bar.1 + from.1 + (rel.1 - from.1) * g);
            Painter::pill(pm, x * s, y * s, bs * s, bs * s, r * s, lit);
            tool_at = Some(*b);
        }
        let mut tip: Option<(Box4, &str, &str)> = None;
        for (b, i) in &places {
            let Some((hit, icon, name, key, live)) = items[*i] else { continue };
            let sel = hit == now;
            let danger = hit == Hit::Clear && armed;
            if danger { Painter::pill(pm, b.0 * s, b.1 * s, bs * s, bs * s, r * s, p.colors.m("error", (255, 180, 171), 1.0)); }
            else if (self.hover == Some(hit) && live && !sel) || (hit == Hit::Look && self.look) { Painter::pill(pm, b.0 * s, b.1 * s, bs * s, bs * s, r * s, high); }
            let col = if sel { on_lit } else if danger { p.colors.m("on_error", (60, 0, 0), 1.0) } else if live { text } else { alpha(text, 0.35) };
            glyph_f(p, pm, icon, b.0 + bs / 2.0, b.1 + bs / 2.0, (bs * 0.55).round(), col, s, sel);
            if live { self.hits.push((b.0, b.1, bs, bs, hit)); }
            if self.hover == Some(hit) { tip = Some((*b, name, key)); }
        }

        // what the tool can be set to, beside the bar
        let (name, parts) = self.parts(sk);
        let mut strip: Option<Box4> = None;
        let small = pg.2 < 900.0;
        let inks = if small { 7 } else { qd::INKS.len() };
        let slide_w = if small { 84.0 } else { 118.0 };
        let word_w = |p: &mut Painter, t: &str| p.width_k(t, 12.0 * s, 0) / s;
        let wide = |p: &mut Painter, q: &Part| match q {
            Part::Inks => (inks + 1) as f32 * 27.0, Part::Slider(..) => 24.0 + slide_w + 34.0, Part::Btn(..) => 34.0, Part::Sep => 9.0,
            Part::Papers => PAPERS.iter().map(|x| word_w(p, x.2) + 44.0).sum::<f32>() - 4.0, Part::Word(_, _, t, _) => word_w(p, t) + 40.0,
        };
        // (in a row; beside an upright bar, or on a narrow screen, in as many rows as it takes: one
        // long row would lie across the drawing)
        let most = if upright { 400.0 } else { pg.2 - 44.0 };
        // (what belongs together stays in one row: a group ends at a line, and before a slider)
        let mut rows: Vec<(Vec<&Part>, f32)> = Vec::new();
        let mut i = 0;
        while i < parts.len() {
            let sep = matches!(parts[i], Part::Sep);
            let from = i + sep as usize;
            let mut to = from + 1;
            while to < parts.len() && !matches!(parts[to], Part::Sep | Part::Slider(..)) && !matches!(parts[to - 1], Part::Slider(..) | Part::Inks) { to += 1; }
            if from >= parts.len() { break; }
            let group: Vec<&Part> = parts[from..to.min(parts.len())].iter().collect();
            let w: f32 = group.iter().map(|q| wide(p, q) + 4.0).sum();
            match rows.last_mut() {
                Some(l) if l.1 + w + if sep { 13.0 } else { 0.0 } <= most => { if sep { l.0.push(&parts[i]); l.1 += 13.0; } l.0.extend(group); l.1 += w; }
                _ => rows.push((group, w)),
            }
            i = to;
        }
        let full_w = rows.iter().map(|l| l.1).fold(0.0, f32::max) - 4.0 + 20.0;
        if self.strip.0 != name {
            // (from as wide as it is this moment, not from the one before's full width)
            let was = if self.strip.0.is_empty() { 0.0 } else { self.strip.1 };
            self.strip = (name.clone(), was, Instant::now());
        }
        if !parts.is_empty() {
            let g = along(self.strip.2, 210.0);
            if g < 1.0 { self.more = true; }
            let from = if self.strip.1 > 0.0 { self.strip.1 } else { full_w * 0.86 };
            let sw = from + (full_w - from) * g;
            let sh = 46.0 + (rows.len() as f32 - 1.0) * 40.0;
            let rise = if self.strip.1 > 0.0 { 0.0 } else { (1.0 - g) * 12.0 };
            let keep = |v: f32, a: f32, z: f32| v.max(a).min(z.max(a));
            let b: Box4 = match self.side {
                Side::Bottom => (pg.0 + (pg.2 - sw) / 2.0, bar.1 - 10.0 - sh + rise, sw, sh),
                Side::Top => (pg.0 + (pg.2 - sw) / 2.0, bar.1 + thick + 10.0 - rise, sw, sh),
                side => {
                    let mid = if self.look { places.iter().find(|(_, i)| items[*i].is_some_and(|t| t.0 == Hit::Look)).map(|x| x.0) } else { tool_at }.map_or(bar.1 + bar.3 / 2.0, |b| b.1 + bs / 2.0);
                    let y = keep(mid - sh / 2.0, pg.1 + 10.0, pg.1 + pg.3 - sh - 10.0);
                    (if side == Side::Left { bar.0 + thick + 10.0 - rise } else { bar.0 - 10.0 - sw + rise }, y, sw, sh)
                }
            };
            self.ground(p, pm, b, s);
            self.hits.push((b.0, b.1, b.2, b.3, Hit::Ground));
            strip = Some(b);
            if g >= 1.0 { self.strip.1 = full_w; }
            // what's on it, coming in
            let (ox, oy) = ((b.0 * s).floor(), (b.1 * s).floor());
            let Some(mut lay) = Pixmap::new((b.2 * s).ceil() as u32 + 2, (b.3 * s).ceil() as u32 + 2) else { return };
            {
                let mut pl = lay.as_mut();
                let (zx, zy) = (ox / s, oy / s);
                let mut add: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
                for (n, (row, rw)) in rows.iter().enumerate() {
                let mid = b.1 - zy + 23.0 + n as f32 * 40.0;
                let mut x = b.0 - zx + (sw - full_w) / 2.0 + 10.0 + if upright { 0.0 } else { (full_w - 16.0 - rw) / 2.0 };
                for q in row {
                    let qw = wide(p, q);
                    match q {
                        Part::Sep => Painter::pill_plain(&mut pl, (x + 4.0) * s, (mid - 12.0) * s, s.max(1.0), 24.0 * s, 0.0, alpha(text, 0.16)),
                        Part::Inks => {
                            let tn = tones(p, self.paper);
                            // (the selection's own colour lit, not the pen's)
                            let mine = if sk.tool == "select" { sk.picked().iter().find(|l| l.t != "img").map(|l| l.c.clone()).unwrap_or_default() } else { sk.colour() };
                            let at_ink = qd::INKS.iter().position(|c| *c == mine);
                            for i in 0..=inks {
                                let own = i == inks;
                                let id = if own { qd::INKS.len() } else { i };
                                let rgb = if own { cpick::parse(&sk.own).map_or((120, 120, 120), |c| ((c.0 * 255.0) as u8, (c.1 * 255.0) as u8, (c.2 * 255.0) as u8)) } else { qd::ink_rgb(i, tn.0, tn.1, tn.2) };
                                let on = if own { at_ink.is_none() && !mine.is_empty() } else { at_ink == Some(i) };
                                let d = if on || self.hover == Some(Hit::Ink(id)) { 22.0 } else { 18.0 };
                                let cx = x + i as f32 * 27.0 + 13.5;
                                crate::draw::exact(|| {
                                    if on { Painter::pill_plain(&mut pl, (cx - 13.0) * s, (mid - 13.0) * s, 26.0 * s, 26.0 * s, 13.0 * s, accent); Painter::pill_plain(&mut pl, (cx - 11.0) * s, (mid - 11.0) * s, 22.0 * s, 22.0 * s, 11.0 * s, p.colors.m("surface_container_high", (36, 36, 40), 1.0)); }
                                    let d = if on { 18.0 } else { d };
                                    Painter::pill_plain(&mut pl, (cx - d / 2.0 - 0.75) * s, (mid - d / 2.0 - 0.75) * s, (d + 1.5) * s, (d + 1.5) * s, d * s, alpha(text, 0.28));
                                    Painter::pill_plain(&mut pl, (cx - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, cc(rgb));
                                });
                                if own { let dark = rgb.0 as f32 * 0.3 + rgb.1 as f32 * 0.59 + rgb.2 as f32 * 0.11 > 140.0; glyph_f(p, &mut pl, "palette", cx, mid, 11.0, if dark { crate::draw::c(0, 0, 0, 200) } else { crate::draw::c(255, 255, 255, 230) }, s, false); }
                                add.push((zx + cx - 13.5, zy + mid - 15.0, 27.0, 30.0, Hit::Ink(id)));
                            }
                        }
                        Part::Slider(hit, icon, v, a, z) => {
                            glyph_f(p, &mut pl, icon, x + 11.0, mid, 18.0, sub, s, false);
                            let (tx, tw) = (x + 26.0, slide_w);
                            // (thin ones apart from each other, thick ones closer: as the value is felt)
                            let f = ((v - a) / (z - a)).clamp(0.0, 1.0);
                            let f = if *hit == Hit::Corners { f } else { f.sqrt() };
                            Painter::pill(&mut pl, tx * s, (mid - 3.0) * s, tw * s, 6.0 * s, 3.0 * s, high);
                            Painter::pill(&mut pl, tx * s, (mid - 3.0) * s, (tw * f).max(6.0) * s, 6.0 * s, 3.0 * s, accent);
                            let d = if self.hover == Some(*hit) || matches!(&self.drag, Some(Drag::Slider(h, _)) if h == hit) { 18.0 } else { 14.0 };
                            Painter::pill(&mut pl, (tx + tw * f - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, accent);
                            p.text_k(&mut pl, &format!("{}", v.round()), (tx + tw + 11.0) * s, mid * s, 11.5 * s, text, 5);
                            add.push((zx + tx, zy + mid - 15.0, tw, 30.0, *hit));
                        }
                        Part::Btn(hit, icon, on) => {
                            let r = crate::draw::theme_corner(34.0, 0.0);
                            if *on { Painter::pill(&mut pl, x * s, (mid - 17.0) * s, 34.0 * s, 34.0 * s, r * s, lit); } else if self.hover == Some(*hit) { Painter::pill(&mut pl, x * s, (mid - 17.0) * s, 34.0 * s, 34.0 * s, r * s, high); }
                            let c = if *on { on_lit } else { text };
                            sample(&mut pl, *hit, x + 17.0, mid, s, c);
                            if !icon.is_empty() { glyph_f(p, &mut pl, icon, x + 17.0, mid, 19.0, c, s, false); }
                            add.push((zx + x, zy + mid - 17.0, 34.0, 34.0, *hit));
                        }
                        Part::Word(hit, icon, t, on) => {
                            let r = crate::draw::theme_corner(34.0, 0.0);
                            if *on { Painter::pill(&mut pl, x * s, (mid - 17.0) * s, qw * s, 34.0 * s, r * s, lit); } else if self.hover == Some(*hit) { Painter::pill(&mut pl, x * s, (mid - 17.0) * s, qw * s, 34.0 * s, r * s, high); }
                            let c = if *on { on_lit } else { text };
                            glyph_f(p, &mut pl, icon, x + 17.0, mid, 18.0, c, s, false);
                            p.text_k(&mut pl, t, (x + 30.0) * s, mid * s, 12.0 * s, c, 0);
                            add.push((zx + x, zy + mid - 17.0, qw, 34.0, *hit));
                        }
                        Part::Papers => {
                            let mut cx = x;
                            for (k2, _, t) in PAPERS {
                                let w2 = word_w(p, t) + 40.0;
                                let on = self.paper == k2;
                                let r = crate::draw::theme_corner(34.0, 0.0);
                                if on { Painter::pill(&mut pl, cx * s, (mid - 17.0) * s, w2 * s, 34.0 * s, r * s, lit); } else if self.hover == Some(Hit::Paper(k2)) { Painter::pill(&mut pl, cx * s, (mid - 17.0) * s, w2 * s, 34.0 * s, r * s, high); }
                                let c = if on { on_lit } else { text };
                                match paper_rgb(p, k2) {
                                    Some(rgb) => crate::draw::exact(|| { Painter::pill_plain(&mut pl, (cx + 9.0) * s, (mid - 8.0) * s, 16.0 * s, 16.0 * s, 5.0 * s, alpha(c, 0.5)); Painter::pill_plain(&mut pl, (cx + 10.0) * s, (mid - 7.0) * s, 14.0 * s, 14.0 * s, 4.0 * s, cc(rgb)); }),
                                    None => glyph_f(p, &mut pl, "layers", cx + 17.0, mid, 17.0, c, s, false),
                                }
                                p.text_k(&mut pl, t, (cx + 30.0) * s, mid * s, 12.0 * s, c, 0);
                                add.push((zx + cx, zy + mid - 17.0, w2, 34.0, Hit::Paper(k2)));
                                cx += w2 + 4.0;
                            }
                        }
                    }
                    x += qw + 4.0;
                }
                }
                self.hits.extend(add);
            }
            pm.draw_pixmap(ox as i32, oy as i32, lay.as_ref(), &PixmapPaint { opacity: g, ..Default::default() }, Transform::identity(), None);
        }

        // the corner: how near, the board's size, its settings
        let zl = format!("{} %", if sk.z >= 0.1 { (sk.z * 100.0).round() } else { (sk.z * 1000.0).round() / 10.0 });
        let mut corner: Vec<(Hit, &str, f32, &str, &str)> = Vec::new();
        if !self.glass() {
            corner.extend([(Hit::ZoomOut, "zoom_out", 30.0, "Zoom out", "Ctrl+-"), (Hit::Zoom100, "", 52.0, "Real size", "Ctrl+0"), (Hit::ZoomIn, "zoom_in", 30.0, "Zoom in", "Ctrl++"), (Hit::Fit, "fit_screen", 30.0, "Show all of it", "F"),
                (Hit::Big, if self.full { "close_fullscreen" } else { "open_in_full" }, 30.0, if self.full { "A smaller board" } else { "The whole screen" }, "F11")]);
        }
        corner.push((Hit::Prefs, "tune", 30.0, "Whiteboard settings", ""));
        let cw = corner.iter().map(|c| c.2 + 2.0).sum::<f32>() + 8.0;
        // (at the bottom right, unless the bar reaches it or is at that side)
        let fits = match self.side { Side::Bottom => pg.2 / 2.0 - len / 2.0 - edge > cw + 12.0, Side::Right => false, _ => true };
        let cx = match self.side { Side::Right => pg.0 + edge, _ => pg.0 + pg.2 - edge - cw };
        let cy = if fits || self.side == Side::Right { pg.1 + pg.3 - edge - 40.0 + off } else { pg.1 + edge - off };
        let cb: Box4 = (cx, cy, cw, 40.0);
        self.ground(p, pm, cb, s);
        self.hits.push((cb.0, cb.1, cb.2, cb.3, Hit::Ground));
        let mut x = cx + 5.0;
        for (hit, icon, w2, name, key) in corner {
            let r = crate::draw::theme_corner(30.0, 0.0);
            if self.hover == Some(hit) { Painter::pill(pm, x * s, (cy + 5.0) * s, w2 * s, 30.0 * s, r * s, high); tip = Some(((x, cy + 5.0, w2, 30.0), name, key)); }
            if icon.is_empty() { let tw = p.width_k(&zl, 11.5 * s, 5) / s; p.text_k(pm, &zl, (x + (w2 - tw) / 2.0) * s, (cy + 20.0) * s, 11.5 * s, text, 5); } else { glyph_f(p, pm, icon, x + w2 / 2.0, cy + 20.0, 18.0, text, s, false); }
            self.hits.push((x, cy + 5.0, w2, 30.0, hit));
            x += w2 + 2.0;
        }

        // the name of what's pointed at
        if tip.is_none() {
            if let Some(h) = self.hover {
                let n = match h {
                    Hit::Width => "Thickness", Hit::Letters => "Letter size", Hit::Corners => "Round corners", Hit::Fill(0) => "Not filled", Hit::Fill(1) => "Softly filled", Hit::Fill(_) => "Filled",
                    Hit::Dash(0) => "A whole line", Hit::Dash(1) => "Dashed", Hit::Dash(_) => "Dotted", Hit::Plate => "On a plate of its colour", Hit::Double => "Duplicate", Hit::Front => "To the front", Hit::Back => "To the back", Hit::Delete => "Delete",
                    Hit::Grid("off") => "No grid", Hit::Grid("dots") => "Dots", Hit::Grid(_) => "Grid", Hit::Ink(i) if i == qd::INKS.len() => "Your own colour", _ => "",
                };
                let key = match h { Hit::Double => "Ctrl+D", Hit::Front => "]", Hit::Back => "[", Hit::Delete => "Del", _ => "" };
                if let Some(b) = self.hits.iter().rev().find(|x| x.4 == h).map(|x| (x.0, x.1, x.2, x.3)).filter(|_| !n.is_empty()) { tip = Some((b, n, key)); }
            }
        }
        if let Some((b, name, key)) = tip.filter(|_| self.tips && self.drag.is_none() && self.pick.is_none()) {
            let a = along(self.hover_at, 140.0);
            if a < 1.0 { self.more = true; }
            let name = crate::i18n::tr(name);
            let nw = p.width_k(name, 12.0 * s, 0) / s;
            let kw = if key.is_empty() { 0.0 } else { p.width_k(key, 10.5 * s, 5) / s + 10.0 };
            let (tw, th) = (nw + 24.0 + kw, 30.0);
            // (out past the strip, where it hides nothing that can be pressed)
            let over = within(&cb, b.0 + 1.0, b.1 + 1.0);
            let (mut x, mut y) = match self.side {
                _ if over => (b.0 + b.2 / 2.0 - tw / 2.0, if cy > pg.1 + pg.3 / 2.0 { cy - 8.0 - th } else { cy + 48.0 }),
                Side::Bottom => (b.0 + b.2 / 2.0 - tw / 2.0, strip.map_or(bar.1, |t| t.1) - 8.0 - th),
                Side::Top => (b.0 + b.2 / 2.0 - tw / 2.0, strip.map_or(bar.1 + thick, |t| t.1 + t.3) + 8.0),
                Side::Left | Side::Right => {
                    let on_strip = strip.is_some_and(|t| within(&t, b.0 + 1.0, b.1 + 1.0));
                    let by = b.1 + b.3 / 2.0 - th / 2.0;
                    if on_strip { (b.0 + b.2 / 2.0 - tw / 2.0, strip.map_or(by, |t| t.1 + t.3 + 8.0)) }
                    else {
                        // (beside the button; where the strip is, under or over it)
                        let y = strip.filter(|t| by < t.1 + t.3 + 4.0 && by + th > t.1 - 4.0).map_or(by, |t| if b.1 + b.3 / 2.0 > t.1 + t.3 / 2.0 { t.1 + t.3 + 6.0 } else { t.1 - 6.0 - th });
                        (if self.side == Side::Left { bar.0 + thick + 10.0 } else { bar.0 - 10.0 - tw }, y)
                    }
                }
            };
            x = x.max(pg.0 + 8.0).min(pg.0 + pg.2 - 8.0 - tw); y = y.max(pg.1 + 4.0);
            let r = crate::draw::theme_corner(th, 0.0);
            let col = |c: Color| alpha(c, a);
            Painter::pill(pm, x * s, y * s, tw * s, th * s, r * s, col(p.colors.m("inverse_surface", (230, 225, 233), 1.0)));
            let ink = p.colors.m("inverse_on_surface", (49, 48, 56), 1.0);
            p.text_k(pm, name, (x + 12.0) * s, (y + 15.0) * s, 12.0 * s, col(ink), 0);
            if !key.is_empty() { p.text_k(pm, key, (x + 12.0 + nw + 10.0) * s, (y + 15.0) * s, 10.5 * s, col(alpha(ink, 0.62)), 5); }
        }
    }

    /// the bars' places: where the pointer is still the board's while the apps under it are used
    pub fn grounds(&self) -> Vec<Box4> { self.hits.iter().filter(|h| h.4 == Hit::Ground).map(|h| (h.0, h.1, h.2, h.3)).collect() }

    /// what the pointer looks like at (x, y)
    pub fn pointer(&self, sk: &Sketch, x: f32, y: f32) -> Cursor {
        if sk.panning() { return Cursor::Grabbing; }
        match self.hit(x, y) {
            Some(Hit::Page) => {
                let b = self.pad().unwrap_or((0.0, 0.0, 0.0, 0.0));
                let (px, py) = (x - b.0, y - b.1);
                match sk.tool {
                    "hand" => Cursor::Grab,
                    "text" => Cursor::Text,
                    "select" => match sk.grip_at(px, py) {
                        Some(Grip::TopLeft | Grip::BottomRight) => Cursor::Nwse,
                        Some(_) => Cursor::Nesw,
                        None => if sk.held.is_some() || sk.thing_at(px, py).is_some() { Cursor::Move } else { Cursor::Plain },
                    },
                    _ => Cursor::Cross,
                }
            }
            Some(Hit::Out | Hit::Ground) | None => Cursor::Plain,
            Some(Hit::Pick(4)) => Cursor::Text,
            Some(_) => Cursor::Hand,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor { Plain, Hand, Cross, Text, Grab, Grabbing, Move, Nwse, Nesw }

#[cfg(test)]
mod tests {
    use super::*;

    /// everything to press is on the screen and no two buttons lie over each other, on any screen,
    /// with any tool in hand and the bar on any side
    #[test]
    fn everything_fits_every_screen() {
        let mut p = Painter::new();
        for (w, h, s) in [(1280u32, 720u32, 1.0f32), (1366, 768, 1.0), (1920, 1080, 1.0), (3840, 2160, 2.0), (1080, 1920, 1.0), (800, 600, 1.0), (3440, 1440, 1.0)] {
            let mut canvas = vec![0u8; (w * h * 4) as usize];
            for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] { for full in [true, false] { for glass in [false, true] {
                if glass && !full { continue; }
                // (the tools with the most to set, and the paper's own choices)
                for tool in ["rect", "text", "select", "look"] {
                    let mut b = Board::new();
                    b.side = side; b.full = full; b.paper = if glass { Paper::Glass } else { Paper::Black };
                    let mut sk = Sketch::default();
                    sk.loose = true;
                    sk.tool = "rect"; sk.press(200.0, 200.0, 0, "#ff0000", false); sk.motion(300.0, 300.0, false); sk.release();
                    sk.tool = TOOLS.iter().find(|t| t.0 == tool).map_or("pen", |t| t.0);
                    b.look = tool == "look";
                    if tool == "select" { sk.select_all(); }
                    b.paint(&mut p, &mut canvas, w, h, s, &mut sk, 1.0);
                    b.strip.2 = Instant::now() - std::time::Duration::from_secs(2);
                    b.paint(&mut p, &mut canvas, w, h, s, &mut sk, 1.0);
                    let (lw, lh) = (w as f32 / s, h as f32 / s);
                    let buttons: Vec<_> = b.hits.iter().filter(|q| !matches!(q.4, Hit::Page | Hit::Ground | Hit::Out)).collect();
                    assert!(buttons.len() > 18);
                    for (i, a) in buttons.iter().enumerate() {
                        let what = format!("{w}x{h} at {s}, {side:?}, full {full}, glass {glass}, {tool}: {:?}", a.4);
                        assert!(a.0 >= 0.0 && a.1 >= 0.0 && a.0 + a.2 <= lw && a.1 + a.3 <= lh, "{what} is off the screen: {a:?}");
                        for q in &buttons[i + 1..] { assert!(a.0 + a.2 <= q.0 + 0.6 || q.0 + q.2 <= a.0 + 0.6 || a.1 + a.3 <= q.1 + 0.6 || q.1 + q.3 <= a.1 + 0.6, "{what} {a:?} lies over {:?} {q:?}", q.4); }
                    }
                }
            } } }
        }
    }

    /// a line being drawn over the kept picture looks as it does with all of it painted afresh,
    /// and nothing changes outside the part said to have changed
    #[test]
    fn the_short_way_looks_the_same() {
        let mut p = Painter::new();
        let (w, h) = (1280u32, 720u32);
        for (paper, full) in [(Paper::Black, true), (Paper::White, false), (Paper::Glass, true)] { for what in ["pen", "rect", "arrow", "select", "lasso"] {
            let mut b = Board::new(); b.paper = paper; b.full = full; b.side = Side::Bottom;
            let mut sk = Sketch::default(); sk.loose = true; sk.grid = "dots".into();
            for i in 0..4 { sk.tool = "rect"; let x = 150.0 + i as f32 * 120.0; sk.press(x, 150.0, 0, "#ff0000", false); sk.motion(x + 90.0, 260.0, false); sk.release(); }
            let mut canvas = vec![0u8; (w * h * 4) as usize];
            sk.tool = if matches!(what, "select" | "lasso") { "select" } else { what };
            b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0);
            b.strip.2 = Instant::now() - std::time::Duration::from_secs(5); if let Some(l) = &mut b.lit { l.2 = b.strip.2; }
            b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0);
            assert!(!b.more, "still on its way");
            match what { "select" => sk.pick(150.0, 200.0, false), "lasso" => sk.pick(60.0, 60.0, false), _ => sk.press(80.0, 80.0, 0, "#00aa00", false) }
            // (the choices for what's picked, come in)
            b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0);
            b.strip.2 = Instant::now() - std::time::Duration::from_secs(5);
            b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0);
            b.drag = Some(Drag::Page);
            // (over the other things, and down under the bars)
            for (n, (x, y)) in [(200.0, 120.0), (420.0, 300.0), (600.0, 560.0), (640.0, 690.0), (300.0, 200.0)].into_iter().enumerate() {
                if sk.tool == "select" { sk.pick_motion(x, y, false, false); } else { sk.motion(x, y, false); }
                let before = canvas.clone();
                b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0);
                assert_eq!(b.dirty.is_some(), n > 0, "{what}: the short way from the second frame on");
                if let Some(d) = b.dirty {
                    for y in 0..h as i32 { for x in 0..w as i32 {
                        let i = ((y * w as i32 + x) * 4) as usize;
                        if !(x >= d[0] && x < d[2] && y >= d[1] && y < d[3]) { assert_eq!(canvas[i..i + 4], before[i..i + 4], "{what} {paper:?} frame {n}: {x},{y} changed outside {d:?}"); }
                    } }
                }
                let mut whole = vec![0u8; canvas.len()];
                let still = b.still.take();
                b.paint(&mut p, &mut whole, w, h, 1.0, &mut sk, 1.0);
                b.still = still;
                let off = canvas.iter().zip(&whole).filter(|(a, b)| a.abs_diff(**b) > 2).count();
                assert!(off == 0, "{what} {paper:?} frame {n}: {off} bytes differ");
            }
        } }
    }

    /// how long a frame takes while a line's being drawn, on a 2560×1440 screen
    #[test]
    #[ignore]
    fn board_speed() {
        let mut p = Painter::new();
        let (w, h) = (2560u32, 1440u32);
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        for paper in [Paper::Theme, Paper::Glass] {
            let mut b = Board::new(); b.paper = paper; b.full = true;
            let mut sk = Sketch::default(); sk.loose = true; sk.grid = "dots".into();
            for i in 0..60 { sk.tool = "pen"; let y = 60.0 + i as f32 * 20.0; sk.press(100.0, y, 0, "#ff0000", false); for x in 0..80 { sk.motion(100.0 + x as f32 * 25.0, y + (x as f32 * 0.4).sin() * 30.0, false); } sk.release(); }
            b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0);
            sk.press(200.0, 200.0, 0, "#00ff00", false);
            b.drag = Some(Drag::Page);
            let t = Instant::now();
            for i in 0..60 { sk.motion(200.0 + i as f32 * 20.0, 300.0 + (i as f32).sin() * 80.0, false); b.paint(&mut p, &mut canvas, w, h, 1.0, &mut sk, 1.0); }
            eprintln!("BOARD {paper:?}: {:.1} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 60.0);
        }
    }
}
