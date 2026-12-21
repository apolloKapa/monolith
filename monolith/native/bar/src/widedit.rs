//! Arranging the desktop's and the lock screen's widgets (`monolith widgets`, Settings → Desktop →
//! Desktop widgets, a widget's right-click menu), as the shell's wall/WidgetEditor.qml: every
//! widget drawn where it sits; drag one to move it (it catches on the screen's middle and thirds
//! and on the other widgets, Ctrl: freely), an edge or corner to resize it inside its look's
//! shape, the round handle off its corner to twist it. The chosen one has a little bar (its look,
//! a quarter turn, its settings, remove) and its settings beside it. The toolbar: Desktop / Lock
//! screen, Add widget (a strip of every kind, click or drag one out), Presets, Grid, Distances,
//! Reset, Done. What's changed is kept when the editor closes.
//! This file is what the editor knows and does; widpaint.rs draws it.

use serde_json::{json, Value};
use std::time::Instant;
use tiny_skia::Pixmap;

use crate::wspec::{self, Ctl, Opt};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hit {
    Item(usize),
    /// an edge or corner of a widget: which sides move (1 left, 2 top, 4 right, 8 bottom)
    Edge(usize, u8),
    Twist(usize),
    Password,
    // the chosen widget's little bar
    Bar, Look(usize), Picture(usize), Turn(usize), Tune, Remove(usize),
    // the look gallery on its settings: a look (its place in the kind's list), a group's tab
    Face(usize), Group(usize),
    // its settings (the option's place in the list)
    Panel, Toggle(usize), Slide(usize), Less(usize), More(usize), Drop(usize), Choice(usize, usize), Colour(usize, usize), Field(usize),
    // a colour setting's picker: its button (the option), a part of its card (1 square, 2 hue,
    // 4 code, 10 + n a colour of its row; 0 the card)
    CpOpen(usize), Cp(u8),
    FileChoose(usize), FileClear(usize), Recent(usize, usize),
    // an Apps list: app j moved up a place, taken out
    AppUp(usize, usize), AppDel(usize, usize),
    // an open list
    DropItem(usize), DropList,
    // a scroll bar held (the open list's, the settings'): the list follows the pointer
    DropBar, OptBar,
    // the toolbar
    Tool, Mode(bool), Screen, Add, Presets, Grid, GridSize, Distances, Reset, Done,
    // the strips at the bottom
    Strip, Cat(usize), Card(usize), Preset(usize),
}

/// somewhere to press: its box (turned about a point by so many degrees when the widget is)
#[derive(Clone, Copy, Debug)]
pub struct Zone { pub r: [f32; 4], pub turn: Option<(f32, f32, f32)>, pub hit: Hit }

/// what's under the pointer: the one drawn last is on top
pub fn hit_at(zones: &[Zone], x: f32, y: f32) -> Option<&Zone> {
    zones.iter().rev().find(|z| {
        let (px, py) = match z.turn { Some((cx, cy, a)) => unturn(x, y, cx, cy, a), None => (x, y) };
        px >= z.r[0] && px <= z.r[0] + z.r[2] && py >= z.r[1] && py <= z.r[1] + z.r[3]
    })
}
/// a point on screen as the turned widget sees it (turned back about its middle)
pub fn unturn(x: f32, y: f32, cx: f32, cy: f32, a: f32) -> (f32, f32) {
    let r = (-a).to_radians();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * r.cos() - dy * r.sin(), cy + dx * r.sin() + dy * r.cos())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag {
    Move { i: usize, dx: f32, dy: f32 },
    /// an edge held: the sides, where the pointer started, the box and the widget's own size and middle then
    Resize { i: usize, edges: u8, x0: f32, y0: f32, b0: [f32; 4], w0: f32, h0: f32, c0: (f32, f32) },
    Twist { i: usize, cx: f32, cy: f32 },
    Password(f32, f32),
    /// a setting's slider: the option, the track's start and length
    Slide { k: usize, x0: f32, len: f32 },
    /// a card of the add strip: its kind, where it was pressed, dragged out yet, the ghost's place
    Card { kind: &'static str, sx: f32, sy: f32, out: bool, x: f32, y: f32 },
    /// a scroll bar held: the list's (true) or the settings', where it was pressed, the scroll then,
    /// how far the list goes for a pixel the pointer goes
    Bar { list: bool, y0: f32, s0: f32, k: f32 },
    /// the colour picker's square or hue bar held
    Pick(u8),
}

#[derive(Clone, PartialEq, Debug)]
pub enum DropWhat { Look(usize), Opt(usize), Grid }
/// a list that's open: what for, the box it hangs from, on which screen, how far it's scrolled,
/// what's been typed to narrow it
pub struct DropList { pub what: DropWhat, pub at: [f32; 4], pub screen: String, pub scroll: f32, pub filter: String }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FieldKind { Text, Hex, Path }
/// a box being typed in: the option, what it takes, the text so far
pub struct Field { pub k: usize, pub kind: FieldKind, pub buf: String }

/// an equal gap, labelled: along x (h) or y, from, to, where across
#[derive(Clone, Copy, Debug)]
pub struct Measure { pub h: bool, pub from: f32, pub to: f32, pub cross: f32 }

/// what the shell is to do after a press or a key
#[derive(Clone, PartialEq, Debug)]
pub enum Act { None, Close, /// a picture to choose for this item's option
    Pick(String, String) }

/// the lock screen's password box (its size; lock.password is its middle, as shares of the screen)
pub const PW: (f32, f32) = (420.0, 122.0);
const CATCH: f32 = 12.0;

pub struct Edit {
    /// the lock screen's widgets (lock.items), not the desktop's
    pub lock: bool,
    /// the items as kept (all their fields), changed as you go
    pub items: Vec<Value>,
    pub profile: Value,
    /// each screen's name and logical size
    pub screens: Vec<(String, (f32, f32))>,
    pub drag: Option<Drag>,
    pub hover: Option<Hit>,
    /// the screen the toolbar and new widgets go on
    pub focused: String,
    pub selected: Option<usize>,
    /// the lock screen's password box: its screen ("": the first) and its middle (shares)
    pub pw: Option<(String, f32, f32)>,
    pub adding: bool,
    pub cat: usize,
    pub strip_scroll: f32,
    pub presets_open: bool,
    /// the chosen widget's settings shown, and how far they're scrolled
    pub opts_open: bool,
    /// the look gallery's group shown (for which widget)
    pub look_tab: Option<(usize, usize)>,
    pub opt_scroll: f32,
    /// how far they can scroll (set when drawn)
    pub opt_room: f32,
    pub drop: Option<DropList>,
    pub drop_room: f32,
    /// the scroll bars' tracks (top, length, thumb length): the open list's, the settings'
    pub drop_track: [f32; 3],
    /// a colour setting's picker open (its row the option's place), on which screen, inside what
    /// (that screen's box), its row of colours as codes (the accent's and the text's as they are)
    pub cpick: Option<crate::cpick::CPick>,
    pub cp_screen: String,
    pub cp_bounds: (f32, f32, f32, f32),
    pub cp_presets: Vec<String>,
    /// each colour setting's colour as its button shows it (the picker opens at that)
    pub cp_shown: std::collections::HashMap<usize, String>,
    pub opt_track: [f32; 3],
    pub field: Option<Field>,
    /// the lines a moving widget is lined up with (x, y, w, h), on the screen it's on
    pub guides: Vec<[f32; 4]>,
    pub measures: Vec<Measure>,
    pub guide_screen: String,
    /// Reset pressed once: again within a few seconds does it
    pub reset_armed: Option<Instant>,
    pub ctrl: bool,
    pub shift: bool,
    /// the last press (for a double click)
    last_press: Option<(Hit, Instant)>,
    /// each item's picture, at the size it was drawn
    pub cache: Vec<Option<(u32, u32, Pixmap)>>,
    /// the add strip's previews, by kind
    pub previews: std::collections::HashMap<String, Pixmap>,
    /// the font families (read once it's wanted)
    pub fonts: Option<Vec<String>>,
    /// the apps there are (an Apps widget's list to add from)
    pub apps: Option<Vec<crate::launcher::Entry>>,
    /// recent pictures (~/Pictures, newest first) and their small pictures
    pub recent: Option<Vec<String>>,
    pub thumbs: std::collections::HashMap<String, Option<Pixmap>>,
    /// something changed since it was kept
    pub changed: bool,
    /// more to read (small pictures): drawn again in a moment
    pub more: bool,
    /// counted up when a drag is let go: every screen draws its whole scene again once, so
    /// nothing of where a widget was (an outline, a piece of its picture) stays behind
    pub settled: u64,
    /// nothing playing: a music widget draws nothing then, its name said in its outline instead
    pub quiet: bool,
}

/// pictures chosen in a file dialog (on its own thread): the item, the option, the file
pub static PICKED: std::sync::Mutex<Vec<(String, String, String)>> = std::sync::Mutex::new(Vec::new());

impl Edit {
    /// the widgets being arranged are live where they sit, on widget surfaces of their own (the
    /// desktop's own widgets, or the lock screen's shown as the desktop's while they're arranged),
    /// moved and redrawn as they're arranged: the editor draws only what goes over them
    pub fn hosted(&self) -> bool { true }
}


/// a widget on its screen: its box's top-left and size (turned), its own size and angle, the
/// scale its size is shown at (a layout made on a taller screen)
#[derive(Clone, Copy, Debug)]
pub struct Geo { pub x: f32, pub y: f32, pub bw: f32, pub bh: f32, pub w: f32, pub h: f32, pub a: f32, pub k: f32 }
impl Geo {
    pub fn mid(&self) -> (f32, f32) { (self.x + self.bw / 2.0, self.y + self.bh / 2.0) }
    /// its own (unturned) box about its middle
    pub fn own(&self) -> [f32; 4] { let (cx, cy) = self.mid(); [cx - self.w / 2.0, cy - self.h / 2.0, self.w, self.h] }
    pub fn turn(&self) -> Option<(f32, f32, f32)> { (self.a != 0.0).then(|| { let (cx, cy) = self.mid(); (cx, cy, self.a) }) }
}
pub fn geo(it: &Value, sw: f32, sh: f32) -> Geo {
    let dh = it["dh"].as_f64().unwrap_or(0.0) as f32;
    let k = if dh > 0.0 { (sh / dh).min(1.0) } else { 1.0 };
    let (w0, h0) = wspec::size(it);
    let (w, h) = ((w0 * k).round().max(1.0), (h0 * k).round().max(1.0));
    let a = wspec::rot(&it["opts"]);
    let (bw, bh) = wspec::turned_box(w, h, a);
    let x = (it["x"].as_f64().unwrap_or(0.0) as f32 * sw).clamp(0.0, (sw - bw).max(0.0));
    let y = (it["y"].as_f64().unwrap_or(0.0) as f32 * sh).clamp(0.0, (sh - bh).max(0.0));
    Geo { x, y, bw, bh, w, h, a, k }
}

pub fn spec_of(it: &Value, w: f32, h: f32) -> Option<crate::widgets::Spec> {
    let kind = it["type"].as_str()?.to_string();
    let face = wspec::face_id(&kind, it["face"].as_str().unwrap_or("")).to_string();
    Some(crate::widgets::Spec { id: it["id"].as_str().unwrap_or("").into(), kind, face, screen: it["screen"].as_str().unwrap_or("").into(),
        x: 0.0, y: 0.0, w: w.round().max(1.0) as u32, h: h.round().max(1.0) as u32, opts: it["opts"].clone(), dh: 0.0 })
}

/// a number picked from a list, as the settings keep it: a whole one as 120, not 120.0 (what reads
/// minutes took that for nothing (#795)). None: not a number
fn number(s: &str) -> Option<Value> {
    let n = s.parse::<f64>().ok().filter(|n| n.is_finite())?;
    Some(if n.fract() == 0.0 && n.abs() < 1e15 { json!(n as i64) } else { json!(n) })
}

fn new_id(kind: &str, n: usize) -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{}{ms:x}{n}", kind.chars().next().unwrap_or('w'))
}

struct Best { pos: f32, diff: f32, line: f32, refs: Vec<Measure> }

impl Edit {
    pub fn new(screens: Vec<(String, (f32, f32))>, focused: String, lock: bool) -> Edit {
        let mut e = Edit { lock, profile: Value::Null, pw: None, items: Vec::new(), screens, drag: None, hover: None, focused, selected: None, adding: false, cat: 0, strip_scroll: 0.0, presets_open: false,
            opts_open: true, look_tab: None, opt_scroll: 0.0, opt_room: 0.0, drop: None, drop_room: 0.0, drop_track: [0.0; 3], cpick: None, cp_screen: String::new(), cp_bounds: (0.0, 0.0, 0.0, 0.0), cp_presets: Vec::new(), cp_shown: Default::default(), opt_track: [0.0; 3], field: None, guides: Vec::new(), measures: Vec::new(), guide_screen: String::new(), reset_armed: None,
            ctrl: false, shift: false, last_press: None, cache: Vec::new(), previews: Default::default(), fonts: None, apps: None, recent: None, thumbs: Default::default(), changed: false, more: false, settled: 0, quiet: false };
        e.load(lock);
        e
    }
    fn load(&mut self, lock: bool) {
        self.lock = lock;
        let v = crate::prefs::load();
        self.profile = v["profile"]["current"].clone();
        self.items = v[if lock { "lock" } else { "widgets" }]["items"].as_array().cloned().unwrap_or_default();
        // (what this shell can't show there stays kept but isn't arranged)
        self.cache = (0..self.items.len()).map(|_| None).collect();
        self.pw = lock.then(|| (v["lock"]["passwordScreen"].as_str().unwrap_or("").to_string(), v["lock"]["password"]["x"].as_f64().unwrap_or(0.5) as f32, v["lock"]["password"]["y"].as_f64().unwrap_or(0.86) as f32));
        self.selected = None; self.drop = None; self.field = None; self.adding = false; self.presets_open = false; self.changed = false;
        self.previews.clear();
    }
    /// Desktop ↔ Lock screen: this one kept, the other's shown
    pub fn switch(&mut self, lock: bool) { if lock != self.lock && self.save() { self.load(lock); } }

    pub fn snap(&self) -> bool { crate::settings::get("widgets.snap").as_bool() != Some(false) }
    pub fn grid(&self) -> f32 { crate::settings::get("widgets.gridSize").as_f64().filter(|g| *g >= 4.0).unwrap_or(40.0) as f32 }
    pub fn distances(&self) -> bool { crate::settings::get("widgets.distances").as_bool() == Some(true) }
    fn snap_to(&self, v: f32) -> f32 { if self.snap() { let g = self.grid(); (v / g).round() * g } else { v } }

    pub fn size_of(&self, screen: &str) -> (f32, f32) { self.screens.iter().find(|s| s.0 == screen).map(|s| s.1).or(self.screens.first().map(|s| s.1)).unwrap_or((1920.0, 1080.0)) }
    fn first(&self) -> String { self.screens.first().map(|s| s.0.clone()).unwrap_or_default() }
    /// whether this item shows in this mode at all (its kind, a look drawn here)
    pub fn shown(&self, it: &Value) -> bool {
        let t = it["type"].as_str().unwrap_or("");
        let face = wspec::face_id(t, it["face"].as_str().unwrap_or(""));
        crate::widgets::drawn(t, face) && if self.lock { crate::widgets::on_lock(t) } else { crate::widgets::on_desktop(t) }
    }
    /// the widgets of a screen (index, where)
    pub fn on(&self, screen: &str) -> Vec<(usize, Geo)> {
        let first = self.first();
        let (w, h) = self.size_of(screen);
        self.items.iter().enumerate().filter(|(_, it)| self.shown(it)).filter(|(_, it)| { let s = it["screen"].as_str().unwrap_or(""); s == screen || ((s.is_empty() || !self.screens.iter().any(|x| x.0 == s)) && screen == first) })
            .map(|(i, it)| (i, geo(it, w, h))).collect()
    }
    /// the screen an item is on
    pub fn screen_of(&self, i: usize) -> String {
        let s = self.items.get(i).and_then(|it| it["screen"].as_str()).unwrap_or("");
        if s.is_empty() || !self.screens.iter().any(|x| x.0 == s) { self.first() } else { s.to_string() }
    }
    /// the screen the password box is on
    pub fn pw_screen(&self) -> Option<String> {
        let (n, _, _) = self.pw.as_ref()?;
        Some(if self.screens.iter().any(|s| &s.0 == n) { n.clone() } else { self.first() })
    }
    pub fn touch(&mut self, i: usize) { if let Some(c) = self.cache.get_mut(i) { *c = None; } self.changed = true; }

    // ── lining up (as the shell's editor): a moving widget's left edge, middle or right edge
    // (top, middle, bottom) catches on a line within a few pixels: the screen's edges, thirds and
    // middle, every other widget's edges and middle; equal gaps too. With Grid on, one lined up
    // with nothing goes to the grid. ──

    /// the other widgets' boxes on a screen (l, t, r, b), and the password box
    fn others(&self, screen: &str, skip: Option<usize>, pass: bool) -> Vec<[f32; 4]> {
        let mut out: Vec<[f32; 4]> = self.on(screen).into_iter().filter(|(i, _)| Some(*i) != skip).map(|(_, g)| [g.x, g.y, g.x + g.bw, g.y + g.bh]).collect();
        if pass && self.pw_screen().as_deref() == Some(screen) {
            if let Some((_, fx, fy)) = &self.pw { let (sw, sh) = self.size_of(screen); out.push([fx * sw - PW.0 / 2.0, fy * sh - PW.1 / 2.0, fx * sw + PW.0 / 2.0, fy * sh + PW.1 / 2.0]); }
        }
        out
    }
    fn lines(h: bool, ext: f32, others: &[[f32; 4]]) -> Vec<f32> {
        let mut l = vec![0.0, ext / 3.0, ext / 2.0, ext * 2.0 / 3.0, ext];
        for o in others { let (lo, hi) = if h { (o[0], o[2]) } else { (o[1], o[3]) }; l.extend([lo, (lo + hi) / 2.0, hi]); }
        l
    }
    fn catch_axis(raw: f32, size: f32, lines: &[f32]) -> Best {
        let mut best = Best { pos: raw, diff: CATCH, line: -1.0, refs: Vec::new() };
        for ln in lines { for k in [0.0, size / 2.0, size] {
            let d = (ln - k - raw).abs();
            if d < best.diff { best = Best { pos: ln - k, diff: d, line: *ln, refs: Vec::new() }; }
        } }
        best
    }
    /// the guide for a line: along the widgets lined up on it, else across the screen
    fn guide_for(h: bool, line: f32, bx: [f32; 4], others: &[[f32; 4]], ext: (f32, f32)) -> [f32; 4] {
        let on = |b: &[f32; 4]| { let (lo, hi) = if h { (b[0], b[2]) } else { (b[1], b[3]) }; (lo - line).abs() < 0.5 || ((lo + hi) / 2.0 - line).abs() < 0.5 || (hi - line).abs() < 0.5 };
        let (mut from, mut to, mut linked) = if h { (bx[1], bx[3], false) } else { (bx[0], bx[2], false) };
        for o in others { if on(o) { from = from.min(if h { o[1] } else { o[0] }); to = to.max(if h { o[3] } else { o[2] }); linked = true; } }
        if !linked { from = 0.0; to = if h { ext.1 } else { ext.0 }; }
        if h { [line - 0.5, from, 1.0, to - from] } else { [from, line - 0.5, to - from, 1.0] }
    }
    /// equal spacing along one axis: as far from a neighbour as two other widgets are from each
    /// other, as far from a screen edge as another widget is from its edge, or halfway between
    /// its two neighbours
    #[allow(clippy::too_many_arguments)]
    fn space_axis(h: bool, ext: (f32, f32), raw: f32, size: f32, c0: f32, c1: f32, others: &[[f32; 4]], mut best: Best) -> Best {
        let e = if h { ext.0 } else { ext.1 };
        let across = if h { ext.1 } else { ext.0 };
        let lo = |o: &[f32; 4]| if h { o[0] } else { o[1] };
        let hi = |o: &[f32; 4]| if h { o[2] } else { o[3] };
        let clo = |o: &[f32; 4]| if h { o[1] } else { o[0] };
        let chi = |o: &[f32; 4]| if h { o[3] } else { o[2] };
        let crosses = |a: &[f32; 4], b0: f32, b1: f32| clo(a) < b1 && chi(a) > b0;
        let seg = |from: f32, to: f32, a: f32, b: f32| Measure { h, from, to, cross: (a.max(0.0) + b.min(across)) / 2.0 };
        let row: Vec<&[f32; 4]> = others.iter().filter(|o| crosses(o, c0, c1)).collect();
        // the gaps already there between widgets that share a row (or column)
        let mut gaps: Vec<(f32, Measure)> = Vec::new();
        for (ia, a) in others.iter().enumerate() { for (ib, b) in others.iter().enumerate() {
            if ia == ib || !crosses(b, clo(a), chi(a)) || lo(b) < hi(a) { continue; }
            let between = others.iter().enumerate().any(|(ic, c)| ic != ia && ic != ib && lo(c) >= hi(a) && hi(c) <= lo(b) && crosses(c, clo(a), chi(a)));
            if !between && lo(b) - hi(a) >= 4.0 { gaps.push((lo(b) - hi(a), seg(hi(a), lo(b), clo(a).max(clo(b)), chi(a).min(chi(b))))); }
        } }
        let mut offer = |pos: f32, refs: Vec<Measure>| { let d = (pos - raw).abs(); if d < best.diff { best = Best { pos, diff: d, line: -1.0, refs }; } };
        for o in &row { for (v, s) in &gaps {
            offer(hi(o) + v, vec![*s, seg(hi(o), hi(o) + v, clo(o).max(c0), chi(o).min(c1))]);
            offer(lo(o) - v - size, vec![*s, seg(lo(o) - v, lo(o), clo(o).max(c0), chi(o).min(c1))]);
        } }
        // the same margin from a screen edge as another widget
        for o in others {
            let (m0, m1) = (lo(o), e - hi(o));
            if m0 >= 4.0 { offer(m0, vec![seg(0.0, m0, clo(o), chi(o)), seg(0.0, m0, c0, c1)]); }
            if m1 >= 4.0 { offer(e - m1 - size, vec![seg(hi(o), e, clo(o), chi(o)), seg(e - m1, e, c0, c1)]); }
        }
        // halfway between the nearest neighbours on each side
        let mid = raw + size / 2.0;
        let before = row.iter().filter(|o| hi(o) <= mid).max_by(|a, b| hi(a).total_cmp(&hi(b)));
        let after = row.iter().filter(|o| lo(o) >= mid).min_by(|a, b| lo(a).total_cmp(&lo(b)));
        if let (Some(b), Some(a)) = (before, after) {
            if lo(a) - hi(b) > size {
                let pos = (hi(b) + lo(a) - size) / 2.0;
                offer(pos, vec![seg(hi(b), pos, c0, c1), seg(pos + size, lo(a), c0, c1)]);
            }
        }
        best
    }
    /// where a moved box lands (and the guides for it)
    pub fn place(&mut self, screen: &str, skip: Option<usize>, pass: bool, w: f32, h: f32, rx: f32, ry: f32, free: bool) -> (f32, f32) {
        let ext = self.size_of(screen);
        let (mut x, mut y) = (rx, ry);
        let (mut g, mut ms) = (Vec::new(), Vec::new());
        if !free {
            let others = self.others(screen, skip, pass);
            let sx = Self::space_axis(true, ext, rx, w, ry, ry + h, &others, Self::catch_axis(rx, w, &Self::lines(true, ext.0, &others)));
            x = if sx.diff < CATCH { sx.pos } else { self.snap_to(rx) };
            let sy = Self::space_axis(false, ext, ry, h, x, x + w, &others, Self::catch_axis(ry, h, &Self::lines(false, ext.1, &others)));
            y = if sy.diff < CATCH { sy.pos } else { self.snap_to(ry) };
            let bx = [x, y, x + w, y + h];
            if sx.line >= 0.0 { g.push(Self::guide_for(true, sx.line, bx, &others, ext)); }
            if sy.line >= 0.0 { g.push(Self::guide_for(false, sy.line, bx, &others, ext)); }
            ms.extend(sx.refs); ms.extend(sy.refs);
        }
        self.guides = g; self.measures = ms; self.guide_screen = screen.to_string();
        (x.clamp(0.0, (ext.0 - w).max(0.0)), y.clamp(0.0, (ext.1 - h).max(0.0)))
    }
    fn edge_catch(h: bool, edge: f32, ext: (f32, f32), others: &[[f32; 4]]) -> Option<f32> {
        let mut best: (Option<f32>, f32) = (None, CATCH);
        for ln in Self::lines(h, if h { ext.0 } else { ext.1 }, others) { let d = (ln - edge).abs(); if d < best.1 { best = (Some(ln), d); } }
        best.0
    }
    /// an upright widget's new box while its edges are dragged: the moved edges catch on lines
    /// (else the grid), the size stays inside the look's limits and shape, the far side stays
    #[allow(clippy::too_many_arguments)]
    fn resize_box(&mut self, screen: &str, i: usize, b0: [f32; 4], edges: u8, dx: f32, dy: f32, free: bool) -> [f32; 4] {
        let ext = self.size_of(screen);
        let others = self.others(screen, Some(i), true);
        let (mut l, mut t, mut r, mut b) = (b0[0], b0[1], b0[2], b0[3]);
        let mut caught: Vec<(bool, f32)> = Vec::new();
        let mut pick = |h: bool, v: f32, me: &Edit| -> f32 {
            if free { return v; }
            match Self::edge_catch(h, v, ext, &others) { Some(ln) => { caught.push((h, ln)); ln } None => me.snap_to(v) }
        };
        if edges & 1 != 0 { l = pick(true, (b0[0] + dx).max(0.0), self); }
        if edges & 4 != 0 { r = pick(true, (b0[2] + dx).min(ext.0), self); }
        if edges & 2 != 0 { t = pick(false, (b0[1] + dy).max(0.0), self); }
        if edges & 8 != 0 { b = pick(false, (b0[3] + dy).min(ext.1), self); }
        let it = &self.items[i];
        let (kind, face) = (it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or(""));
        let (w, h) = wspec::clamp(kind, face, (r - l).max(1.0), (b - t).max(1.0));
        // (only one direction dragged: the other grows around the middle, for a shape that keeps its aspect)
        if edges & 1 != 0 && edges & 4 == 0 { l = r - w; } else if edges & 4 != 0 && edges & 1 == 0 { r = l + w; } else { let m = (l + r) / 2.0; l = m - w / 2.0; r = l + w; }
        if edges & 2 != 0 && edges & 8 == 0 { t = b - h; } else if edges & 8 != 0 && edges & 2 == 0 { b = t + h; } else { let m = (t + b) / 2.0; t = m - h / 2.0; b = t + h; }
        if l < 0.0 { r -= l; l = 0.0; } if r > ext.0 { l -= r - ext.0; r = ext.0; }
        if t < 0.0 { b -= t; t = 0.0; } if b > ext.1 { t -= b - ext.1; b = ext.1; }
        let bx = [l, t, r, b];
        self.guides = caught.iter().map(|(h, ln)| Self::guide_for(*h, *ln, bx, &others, ext)).collect();
        self.measures.clear(); self.guide_screen = screen.to_string();
        bx
    }

    /// sized (or moved) on this screen: it's this screen's size it's kept at from now on
    fn fit_here(it: &mut Value, g: &Geo, sh: f32) {
        if g.k < 0.999 { it["w"] = (g.w.round() as u32).into(); it["h"] = (g.h.round() as u32).into(); }
        it["dh"] = sh.into();
    }
    /// turn a widget to `a` degrees about its middle (`c`, else where it is), its box kept on the screen
    pub fn angle_to(&mut self, i: usize, a: f32, c: Option<(f32, f32)>) {
        let screen = self.screen_of(i);
        let (sw, sh) = self.size_of(&screen);
        let Some(it) = self.items.get_mut(i) else { return };
        let g = geo(it, sw, sh);
        let c = c.unwrap_or(g.mid());
        let a = wspec::norm_angle(a);
        let (bw, bh) = wspec::turned_box(g.w, g.h, a);
        let (x, y) = ((c.0 - bw / 2.0).clamp(0.0, (sw - bw).max(0.0)), (c.1 - bh / 2.0).clamp(0.0, (sh - bh).max(0.0)));
        if !it["opts"].is_object() { it["opts"] = json!({}); }
        if a == 0.0 { if let Some(m) = it["opts"].as_object_mut() { m.remove("rotation"); } } else { it["opts"]["rotation"] = json!(a); }
        it["x"] = (x / sw).into(); it["y"] = (y / sh).into();
        Self::fit_here(it, &g, sh);
        self.touch(i);
    }

    // ── a widget's settings ──

    pub fn options(&self, i: usize) -> Vec<Opt> {
        let Some(it) = self.items.get(i) else { return Vec::new() };
        let mut v = wspec::options_for(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or(""), &it["opts"]);
        // (the compositor frosts as much as it frosts: no strength of its own per widget here)
        v.retain(|o| o.key != "blurStrength");
        v
    }
    /// a setting's value now (its own, the shell's for a "store:" one, else what it starts as)
    pub fn value(&self, i: usize, o: &Opt) -> Value {
        // (the Apps widget's list: its own, else the dock's it starts from)
        if o.ctl == Ctl::Apps { return Value::Array(self.items.get(i).map(|it| crate::wapps::chosen_raw(&it["opts"])).unwrap_or_default()); }
        let own = match o.key.strip_prefix("store:") { Some(k) => crate::settings::get(k), None => self.items.get(i).map(|it| it["opts"][&o.key].clone()).unwrap_or(Value::Null) };
        if !own.is_null() { return own; }
        match &o.ctl {
            Ctl::Toggle(d) => json!(d), Ctl::Slider { def, .. } => json!(def), Ctl::Dropdown(d, _) | Ctl::Choice(d, _) => json!(d), Ctl::Text(d) => json!(d),
            _ => json!(""),
        }
    }
    pub fn set_opt(&mut self, i: usize, key: &str, v: Value) {
        if let Some(k) = key.strip_prefix("store:") {
            // (numbers kept as numbers: the goal's minutes, cava's)
            let v = match v.as_str() { Some(s) if k != "cava.source" && !k.ends_with(".user") && !k.ends_with("method") && !k.ends_with("channels") && !k.ends_with("monoOption") => number(s).unwrap_or(v), _ => v };
            crate::settings::write(k, v);
            self.touch(i);
            return;
        }
        if key == "rotation" { self.angle_to(i, v.as_f64().unwrap_or(0.0) as f32, None); return; }
        let Some(it) = self.items.get_mut(i) else { return };
        if !it["opts"].is_object() { it["opts"] = json!({}); }
        // ("": the setting taken out, the widget's own again)
        if v.as_str() == Some("") { if let Some(m) = it["opts"].as_object_mut() { m.remove(key); } } else { it["opts"][key] = v; }
        self.touch(i);
    }
    /// a new look: its own size to start with when it has one, else the size kept inside its shape
    pub fn set_face(&mut self, i: usize, face: &str) {
        let screen = self.screen_of(i);
        let (sw, sh) = self.size_of(&screen);
        let Some(it) = self.items.get_mut(i) else { return };
        let kind = it["type"].as_str().unwrap_or("").to_string();
        let g = geo(it, sw, sh);
        let (w, h) = match wspec::face_of(&kind, face).and_then(|f| f.size) { Some(_) => wspec::default_size(&kind, face), None => wspec::clamp(&kind, face, g.w, g.h) };
        it["face"] = face.into(); it["w"] = (w as u32).into(); it["h"] = (h as u32).into(); it["dh"] = sh.into();
        // (kept on the screen at its new size)
        let g = geo(it, sw, sh);
        it["x"] = (g.x / sw).into(); it["y"] = (g.y / sh).into();
        self.opt_scroll = 0.0;
        self.touch(i);
    }
    /// the list a drop-down shows now: (value, name), narrowed by what's typed
    pub fn drop_items(&mut self) -> Vec<(String, String)> {
        let Some(d) = &self.drop else { return Vec::new() };
        let all: Vec<(String, String)> = match &d.what {
            DropWhat::Look(i) => self.items.get(*i).map(|it| wspec::faces(it["type"].as_str().unwrap_or("")).into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()).unwrap_or_default(),
            DropWhat::Grid => [20, 30, 40, 60, 80].iter().map(|g| (g.to_string(), format!("{g} px"))).collect(),
            DropWhat::Opt(k) => {
                let (k, i) = (*k, self.selected.unwrap_or(usize::MAX));
                match self.options(i).get(k).map(|o| o.ctl.clone()) {
                    Some(Ctl::Dropdown(_, l)) => l,
                    Some(Ctl::Font) => { let mut l = vec![(String::new(), "The look's own".to_string())]; l.extend(self.font_list().iter().filter(|f| crate::draw::family_usable(f) != Some(false)).map(|f| (f.clone(), f.clone()))); l }
                    // (every app not in the list yet, A to Z)
                    Some(Ctl::Apps) => {
                        // (by the id without ".desktop": an inherited "editor.desktop" and the list's
                        // "editor" are the same app, offered again before (#631))
                        let have: Vec<String> = self.items.get(i).map(|it| crate::wapps::chosen(&it["opts"]).into_iter().map(|a| a.id.trim_end_matches(".desktop").to_string()).collect()).unwrap_or_default();
                        self.app_list().iter().filter(|e| !have.contains(&e.id.trim_end_matches(".desktop").to_string())).map(|e| (e.id.clone(), e.name.clone())).collect()
                    }
                    _ => Vec::new(),
                }
            }
        };
        let f = self.drop.as_ref().map(|d| d.filter.to_lowercase()).unwrap_or_default();
        if f.is_empty() { all } else { all.into_iter().filter(|(_, n)| n.to_lowercase().contains(&f)).collect() }
    }
    /// the apps there are (read once it's wanted), A to Z
    pub fn app_list(&mut self) -> &Vec<crate::launcher::Entry> {
        self.apps.get_or_insert_with(|| {
            let mut l: Vec<crate::launcher::Entry> = crate::launcher::apps().into_iter().filter(|e| !e.id.is_empty()).collect();
            l.sort_by_key(|e| e.name.to_lowercase());
            l.dedup_by(|a, b| a.id == b.id);
            l
        })
    }
    /// the font families installed: one per family, no symbol fonts (as Settings → Appearance)
    pub fn font_list(&mut self) -> &Vec<String> {
        self.fonts.get_or_insert_with(|| {
            let out = std::process::Command::new("fc-list").args([":", "family"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
            let bad = ["Material Symbols", "Noto Color", "Emoji", "Awesome", "Symbol", "Dingbat", "D050000L", "Math", "Nerd Font Propo", "Nerd Font Mono"];
            let weight = [" Thin", " Light", " ExtraLight", " Medium", " SemiBold", " Bold", " ExtraBold", " Black", " Heavy", " Obl", " Italic", " NL"];
            let mut l: Vec<String> = out.lines().filter_map(|l| l.split(',').next().map(|s| s.trim().to_string())).filter(|n| !n.is_empty() && !bad.iter().any(|b| n.contains(b)) && !weight.iter().any(|w| n.ends_with(w) || n.contains(&format!("{w} ")))).collect();
            l.sort_by_key(|a| a.to_lowercase()); l.dedup();
            crate::draw::check_families(l.clone());
            l
        })
    }
    /// your newest pictures (~/Pictures and one folder down), for a picture widget
    pub fn recent_list(&mut self) -> &Vec<String> {
        self.recent.get_or_insert_with(|| {
            let home = std::env::var("HOME").unwrap_or_default();
            let mut found: Vec<(std::time::SystemTime, String)> = Vec::new();
            let is_pic = |p: &std::path::Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "webp", "bmp"].contains(&e.to_ascii_lowercase().as_str()));
            let scan = |dir: &std::path::Path, deep: bool, found: &mut Vec<(std::time::SystemTime, String)>| {
                let mut subs = Vec::new();
                for e in std::fs::read_dir(dir).into_iter().flatten().flatten().take(4000) {
                    let p = e.path();
                    if p.is_dir() { if deep { subs.push(p); } } else if is_pic(&p) { if let Ok(t) = e.metadata().and_then(|m| m.modified()) { found.push((t, p.to_string_lossy().to_string())); } }
                }
                subs
            };
            let top = std::path::PathBuf::from(format!("{home}/Pictures"));
            for sub in scan(&top, true, &mut found) { scan(&sub, false, &mut found); }
            found.sort_by(|a, b| b.0.cmp(&a.0));
            found.into_iter().take(12).map(|f| f.1).collect()
        })
    }

    // ── adding, presets, reset ──

    /// the kinds the add strip shows now
    pub fn cards(&self) -> Vec<&'static wspec::Kind> {
        let (_, _, only) = wspec::CATEGORIES[self.cat.min(wspec::CATEGORIES.len() - 1)];
        wspec::kinds(self.lock).into_iter().filter(|k| only.is_empty() || only.contains(&k.id)).collect()
    }
    /// the categories that have something in them
    pub fn cats(&self) -> Vec<usize> {
        let kinds = wspec::kinds(self.lock);
        (0..wspec::CATEGORIES.len()).filter(|c| { let only = wspec::CATEGORIES[*c].2; only.is_empty() || kinds.iter().any(|k| only.contains(&k.id)) }).collect()
    }
    pub fn presets(&self) -> Vec<usize> {
        (0..wspec::PRESETS.len()).filter(|p| wspec::preset_ready(wspec::PRESETS[*p].3) && wspec::PRESETS[*p].3.iter().all(|w| !self.lock || crate::widgets::on_lock(w.0))).collect()
    }
    /// a new widget on a screen, its top-left at (x, y) there (None: near the middle)
    pub fn add(&mut self, kind: &str, screen: &str, at: Option<(f32, f32)>) {
        let (sw, sh) = self.size_of(screen);
        let face = wspec::face_id(kind, "");
        let (w, h) = wspec::default_size(kind, face);
        let (x, y) = at.unwrap_or((sw * 0.4, sh * 0.4));
        self.items.push(json!({ "id": new_id(kind, self.items.len()), "type": kind, "face": face, "x": (x.clamp(0.0, (sw - w).max(0.0)) / sw), "y": (y.clamp(0.0, (sh - h).max(0.0)) / sh), "w": w as u32, "h": h as u32, "screen": screen, "dh": sh }));
        self.cache.push(None);
        self.selected = Some(self.items.len() - 1);
        self.adding = false; self.changed = true;
    }
    pub fn remove(&mut self, i: usize) {
        if i < self.items.len() { self.items.remove(i); self.cache.remove(i); self.selected = None; self.drop = None; self.field = None; self.changed = true; }
    }
    // (A disconnected output's widgets are shown on the first screen.)
    fn clear_screen(&mut self, screen: &str) {
        self.items = self.items.iter().enumerate()
            .filter(|(i, _)| self.screen_of(*i) != screen)
            .map(|(_, it)| it.clone()).collect();
    }
    /// a ready-made arrangement in place of this screen's widgets
    fn apply_preset(&mut self, p: usize, screen: &str) {
        let Some((_, _, _, list)) = wspec::PRESETS.get(p) else { return };
        let sh = self.size_of(screen).1;
        self.clear_screen(screen);
        for (n, (t, f, x, y, w, h)) in list.iter().enumerate() { self.items.push(json!({ "id": new_id(t, n), "type": t, "face": f, "x": x, "y": y, "w": w, "h": h, "screen": screen, "dh": sh })); }
        self.cache = (0..self.items.len()).map(|_| None).collect();
        self.selected = None; self.changed = true;
    }
    /// this screen back to what a new install has there
    fn reset(&mut self, screen: &str) {
        let sh = self.size_of(screen).1;
        self.clear_screen(screen);
        let start: &[(&str, &str, f32, f32)] = if self.lock { &[("clock", "lockscreen", 0.36, 0.12), ("notifications", "list", 0.03, 0.72), ("media", "full", 0.72, 0.82)] }
            else { &[("clock", "", 0.05, 0.62), ("weather", "", 0.05, 0.84), ("media", "", 0.72, 0.84)] };
        for (n, (t, f, x, y)) in start.iter().enumerate() {
            let ok = if self.lock { crate::widgets::on_lock(t) } else { crate::widgets::on_desktop(t) };
            let face = wspec::face_id(t, f);
            if !ok || !crate::widgets::drawn(t, face) { continue; }
            let (w, h) = wspec::default_size(t, face);
            self.items.push(json!({ "id": new_id(t, n), "type": t, "face": face, "x": x, "y": y, "w": w as u32, "h": h as u32, "screen": screen, "dh": sh }));
        }
        if self.lock { self.pw = Some((String::new(), 0.5, 0.86)); }
        self.cache = (0..self.items.len()).map(|_| None).collect();
        self.selected = None; self.changed = true;
    }

    // ── the pointer ──

    pub fn press(&mut self, screen: &str, zone: Option<Zone>, x: f32, y: f32) -> Act {
        let hit = zone.map(|z| z.hit);
        let double = self.last_press.is_some_and(|(h, t)| Some(h) == hit && t.elapsed().as_millis() < 400);
        self.last_press = hit.map(|h| (h, Instant::now()));
        // (a box being typed in: a press elsewhere takes what's typed)
        if self.field.is_some() && !matches!(hit, Some(Hit::Field(_) | Hit::Cp(4))) { self.field_accept(); }
        // (a colour picker open: its parts change the colour at once; its button shuts it; a
        // press anywhere else shuts it and does what it does)
        if let Some(c) = &mut self.cpick {
            match hit {
                Some(Hit::Cp(part @ 1..=3)) => { c.typing = None; c.drag(part, x, y, self.cp_bounds); self.drag = Some(Drag::Pick(part)); self.cp_apply(); return Act::None; }
                // (a press in the box again keeps what's typed there (#981))
                Some(Hit::Cp(4)) => { let (k, code) = (c.row, c.code()); if !self.field.as_ref().is_some_and(|f| f.k == k && f.kind == FieldKind::Hex) { self.field = Some(Field { k, kind: FieldKind::Hex, buf: code }); } return Act::None; }
                Some(Hit::Cp(n)) if n >= 10 => {
                    if let Some(code) = self.cp_presets.get(n as usize - 10).cloned() { c.set_code(&code); self.field = None; self.cp_apply(); }
                    return Act::None;
                }
                Some(Hit::Cp(_)) => return Act::None,
                Some(Hit::CpOpen(k)) if c.row == k => { self.cpick = None; return Act::None; }
                _ => self.cpick = None,
            }
        }
        // (an open list: a press on a row picks it, anywhere else shuts it)
        if self.drop.is_some() {
            match hit {
                Some(Hit::DropItem(j)) => self.drop_pick(j),
                Some(Hit::DropBar) => self.bar_press(true, y),
                Some(Hit::DropList) => {}
                _ => self.drop = None,
            }
            return Act::None;
        }
        if !matches!(hit, Some(Hit::Reset)) { self.reset_armed = None; }
        if hit == Some(Hit::OptBar) { self.bar_press(false, y); return Act::None; }
        let (sw, sh) = self.size_of(screen);
        match hit {
            Some(Hit::Item(i)) => {
                let g = geo(&self.items[i], sw, sh);
                if self.selected != Some(i) { self.opt_scroll = 0.0; }
                self.selected = Some(i);
                self.drag = Some(Drag::Move { i, dx: x - g.x, dy: y - g.y });
            }
            Some(Hit::Edge(i, edges)) => {
                let g = geo(&self.items[i], sw, sh);
                self.selected = Some(i);
                self.drag = Some(Drag::Resize { i, edges, x0: x, y0: y, b0: [g.x, g.y, g.x + g.bw, g.y + g.bh], w0: g.w, h0: g.h, c0: g.mid() });
            }
            Some(Hit::Twist(i)) => {
                if double { self.angle_to(i, 0.0, None); }
                else { let g = geo(&self.items[i], sw, sh); let (cx, cy) = g.mid(); self.selected = Some(i); self.drag = Some(Drag::Twist { i, cx, cy }); }
            }
            Some(Hit::Password) => {
                if double { self.pw = Some((self.pw.as_ref().map(|p| p.0.clone()).unwrap_or_default(), 0.5, 0.86)); self.changed = true; }
                else if let Some((_, fx, fy)) = &self.pw { self.drag = Some(Drag::Password(x - fx * sw, y - fy * sh)); self.selected = None; }
            }
            Some(Hit::Bar) | Some(Hit::Panel) | Some(Hit::Tool) | Some(Hit::Strip) | Some(Hit::DropList) | Some(Hit::DropItem(_)) | Some(Hit::DropBar) | Some(Hit::OptBar) => {}
            Some(Hit::Look(i)) => { if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Look(i), at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); self.drop_at_current(); } }
            Some(Hit::Picture(i)) => { if let Some(it) = self.items.get(i) { return Act::Pick(it["id"].as_str().unwrap_or("").into(), "imagePath".into()); } }
            Some(Hit::Turn(i)) => { let a = wspec::rot(&self.items[i]["opts"]); self.angle_to(i, (a / 90.0).round() * 90.0 + 90.0, None); }
            Some(Hit::Tune) => { self.opts_open = !self.opts_open; self.opt_scroll = 0.0; }
            Some(Hit::Remove(i)) => self.remove(i),
            Some(Hit::Face(j)) => {
                if let Some(i) = self.selected { if let Some((id, _)) = wspec::faces(self.items[i]["type"].as_str().unwrap_or("")).get(j).copied() { self.set_face(i, id); } }
            }
            Some(Hit::Group(g)) => { if let Some(i) = self.selected { self.look_tab = Some((i, g)); } }
            Some(Hit::Toggle(k)) => { if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k) { let on = self.value(i, o).as_bool().unwrap_or(false); self.set_opt(i, &o.key.clone(), json!(!on)); } } }
            Some(Hit::Slide(k)) => { if let Some(z) = zone { self.drag = Some(Drag::Slide { k, x0: z.r[0], len: z.r[2] }); self.slide_to(k, z.r[0], z.r[2], x); } }
            Some(Hit::Less(k)) => self.slide_step(k, -1.0),
            Some(Hit::More(k)) => self.slide_step(k, 1.0),
            Some(Hit::Drop(k)) => { if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Opt(k), at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); self.drop_at_current(); } }
            Some(Hit::Choice(k, j)) => { if let Some(i) = self.selected { if let Some(Opt { key, ctl: Ctl::Choice(_, l), .. }) = self.options(i).get(k).cloned() { if let Some((v, _)) = l.get(j) { self.set_opt(i, &key, json!(v)); } } } }
            Some(Hit::Colour(k, j)) => { if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k).cloned() { if let Some((v, _)) = wspec::COLOURS.get(j) { self.set_opt(i, &o.key, json!(v)); } } } }
            // (the picker's card, after it was shut by this press: nothing more)
            Some(Hit::Cp(_)) => {}
            Some(Hit::CpOpen(k)) => {
                if let (Some(i), Some(z)) = (self.selected, zone) { if let Some(o) = self.options(i).get(k).cloned() {
                    let code = self.cp_shown.get(&k).cloned().unwrap_or_else(|| self.cp_code(i, &o));
                    // (its card under the swatch, hanging from its right edge: inside the panel)
                    let at = (z.r[0], z.r[1], z.r[2], z.r[3]);
                    self.cpick = Some(crate::cpick::CPick::new("widget", k, &code, false, at));
                    self.cp_screen = screen.to_string();
                    let (sw, sh) = self.size_of(screen);
                    self.cp_bounds = (8.0, 8.0, sw - 8.0, sh - 8.0);
                    self.drop = None;
                } }
            }
            Some(Hit::Field(k)) => {
                if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k).cloned() {
                    let cur = self.value(i, &o).as_str().unwrap_or("").to_string();
                    let (kind, buf) = match o.ctl { Ctl::Colour => (FieldKind::Hex, if cur.starts_with('#') { cur } else { String::new() }), Ctl::File => (FieldKind::Path, String::new()), _ => (FieldKind::Text, cur) };
                    if self.field.as_ref().is_none_or(|f| f.k != k) { self.field = Some(Field { k, kind, buf }); }
                } }
            }
            Some(Hit::FileChoose(k)) => { if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k) { return Act::Pick(self.items[i]["id"].as_str().unwrap_or("").into(), o.key.clone()); } } }
            Some(Hit::AppUp(k, j)) | Some(Hit::AppDel(k, j)) => {
                if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k).cloned() {
                    let mut l = crate::wapps::chosen_raw(&self.items[i]["opts"]);
                    if matches!(hit, Some(Hit::AppDel(..))) { if j < l.len() { l.remove(j); } } else if j > 0 && j < l.len() { l.swap(j, j - 1); }
                    self.set_opt(i, &o.key, Value::Array(l));
                } }
            }
            Some(Hit::FileClear(k)) => { if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k).cloned() { self.set_opt(i, &o.key, json!("")); } } }
            Some(Hit::Recent(k, j)) => { if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k).cloned() { if let Some(f) = self.recent_list().get(j).cloned() { self.set_opt(i, &o.key, json!(f)); } } } }
            Some(Hit::Mode(lock)) => self.switch(lock),
            Some(Hit::Screen) => {
                let at = self.screens.iter().position(|s| s.0 == self.focused).unwrap_or(0);
                if !self.screens.is_empty() { self.focused = self.screens[(at + 1) % self.screens.len()].0.clone(); }
                self.selected = None;
            }
            Some(Hit::Add) => { self.adding = !self.adding; self.presets_open = false; }
            Some(Hit::Presets) => { self.presets_open = !self.presets_open; self.adding = false; }
            Some(Hit::Grid) => { let on = self.snap(); crate::settings::write("widgets.snap", json!(!on)); }
            Some(Hit::GridSize) => { if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Grid, at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); self.drop_at_current(); } }
            Some(Hit::Distances) => { let on = self.distances(); crate::settings::write("widgets.distances", json!(!on)); }
            Some(Hit::Reset) => {
                if self.reset_armed.is_some_and(|t| t.elapsed().as_secs() < 4) { let s = self.focused.clone(); self.reset(&s); self.reset_armed = None; }
                else { self.reset_armed = Some(Instant::now()); }
            }
            Some(Hit::Done) => return Act::Close,
            Some(Hit::Cat(c)) => { self.cat = c; self.strip_scroll = 0.0; }
            Some(Hit::Card(j)) => { if let Some(k) = self.cards().get(j) { self.drag = Some(Drag::Card { kind: k.id, sx: x, sy: y, out: false, x, y }); } }
            Some(Hit::Preset(p)) => { let s = self.focused.clone(); self.apply_preset(p, &s); self.presets_open = false; }
            // (a press on nothing: nothing chosen, the strips away)
            None => { self.selected = None; self.adding = false; self.presets_open = false; }
        }
        Act::None
    }

    /// a drop-down just opened: scrolled to the choice it has now, in the middle of what shows
    /// (it opened at the top each time: a font picked far down the list was out of sight again)
    fn drop_at_current(&mut self) {
        let items = self.drop_items();
        let Some(what) = self.drop.as_ref().map(|d| d.what.clone()) else { return };
        let cur = match what {
            DropWhat::Look(i) => self.items.get(i).map(|it| wspec::face_id(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or("")).to_string()).unwrap_or_default(),
            DropWhat::Grid => format!("{}", self.grid() as i32),
            DropWhat::Opt(k) => self.selected.and_then(|i| self.options(i).get(k).map(|o| crate::widpaint::val_str(&self.value(i, o)))).unwrap_or_default(),
        };
        let Some(j) = items.iter().position(|x| x.0 == cur) else { return };
        let rows = items.len().clamp(1, self.drop_most()) as f32;
        // (a row as high as the list draws them; drawn, it's kept inside what the list can scroll)
        let top = (j as f32 - (rows - 1.0) / 2.0).max(0.0) * self.drop_rh();
        if let Some(d) = &mut self.drop { d.scroll = top; }
    }
    /// a colour setting's colour as a code: one typed or picked as it is, a theme colour's as it
    /// shows now (the picker opens at it)
    fn cp_code(&self, i: usize, o: &Opt) -> String {
        let cur = crate::widpaint::val_str(&self.value(i, o));
        if cur.starts_with('#') { return cur; }
        self.cp_presets.first().filter(|_| cur.is_empty() || cur == "accent" || cur == "primary").cloned()
            .or_else(|| (cur == "text").then(|| self.cp_presets.get(1).cloned()).flatten())
            .unwrap_or_else(|| match cur.as_str() { "black" => "#000000".into(), _ => "#ffffff".into() })
    }
    /// the picker's colour put on its setting (the widget follows as it's dragged)
    fn cp_apply(&mut self) {
        let (Some(i), Some(c)) = (self.selected, self.cpick.as_ref()) else { return };
        let (k, code) = (c.row, c.code());
        if let Some(o) = self.options(i).get(k).cloned() { self.set_opt(i, &o.key, json!(code)); }
    }
    /// the open list is a Font setting's: each font's name written in its own font, the rows
    /// taller and more of them
    pub fn drop_fonts(&self) -> bool {
        match self.drop.as_ref().map(|d| &d.what) {
            Some(DropWhat::Opt(k)) => self.selected.is_some_and(|i| self.options(i).get(*k).is_some_and(|o| o.ctl == Ctl::Font)),
            _ => false,
        }
    }
    /// how high the open list's rows are, how many show at most
    pub fn drop_rh(&self) -> f32 { if self.drop_fonts() { 44.0 } else { 34.0 } }
    pub fn drop_most(&self) -> usize { if self.drop_fonts() { 11 } else { 9 } }
    fn drop_pick(&mut self, j: usize) {
        let items = self.drop_items();
        let Some(d) = self.drop.take() else { return };
        let Some((v, _)) = items.get(j) else { return };
        match d.what {
            DropWhat::Look(i) => self.set_face(i, v),
            DropWhat::Grid => { crate::settings::write("widgets.gridSize", json!(v.parse::<f64>().unwrap_or(40.0))); }
            DropWhat::Opt(k) => { if let Some(i) = self.selected { if let Some(o) = self.options(i).get(k).cloned() {
                if o.ctl == Ctl::Apps {
                    // (added at the end, as the dock keeps one: its id, name and icon)
                    let mut l = crate::wapps::chosen_raw(&self.items[i]["opts"]);
                    // (no more than it shows (#632))
                    let bare = |x: &str| x.trim_end_matches(".desktop").to_string();
                    let there = l.iter().any(|x| x.as_str().or(x["id"].as_str()).is_some_and(|x| bare(x) == bare(v)));
                    if l.len() < crate::wapps::MAX && !there { if let Some(e) = self.app_list().iter().find(|e| e.id == *v) { l.push(json!({ "id": e.id, "name": e.name, "icon": e.icon })); } }
                    self.set_opt(i, &o.key, Value::Array(l));
                } else { self.set_opt(i, &o.key, json!(v)); }
            } } }
        }
    }
    fn slide_to(&mut self, k: usize, x0: f32, len: f32, x: f32) {
        let Some(i) = self.selected else { return };
        let Some(Opt { key, ctl: Ctl::Slider { from, to, step, .. }, .. }) = self.options(i).get(k).cloned() else { return };
        let v = from + ((x - x0) / len.max(1.0)).clamp(0.0, 1.0) as f64 * (to - from);
        let v = (((v / step).round() * step).clamp(from, to) * 1000.0).round() / 1000.0;
        self.set_opt(i, &key, json!(v));
    }
    pub fn slide_step(&mut self, k: usize, dir: f64) {
        let Some(i) = self.selected else { return };
        let Some(o) = self.options(i).get(k).cloned() else { return };
        let Ctl::Slider { from, to, step, .. } = o.ctl else { return };
        let mut cur = self.value(i, &o).as_f64().or_else(|| self.value(i, &o).as_str().and_then(|s| s.parse().ok())).unwrap_or(from);
        // (Rounding not set yet: from the look's own)
        if o.key == "radius" && cur < 0.0 { cur = 26.0; }
        let v = ((((cur + dir * step) / step).round() * step).clamp(from, to) * 1000.0).round() / 1000.0;
        self.set_opt(i, &o.key, json!(v));
    }

    /// a scroll bar pressed: on its thumb it's held where it was taken; on the track the thumb
    /// comes to the pointer first (its middle there), then follows it
    fn bar_press(&mut self, list: bool, y: f32) {
        let ([top, len, th], room, now) = if list { (self.drop_track, self.drop_room, self.drop.as_ref().map(|d| d.scroll).unwrap_or(0.0)) } else { (self.opt_track, self.opt_room, self.opt_scroll) };
        if room <= 0.0 || len - th <= 0.0 { return; }
        let k = room / (len - th);
        let ty = top + (len - th) * now / room;
        let s0 = if y >= ty && y <= ty + th { now } else { ((y - th / 2.0 - top) * k).clamp(0.0, room) };
        if list { if let Some(d) = &mut self.drop { d.scroll = s0; } } else { self.opt_scroll = s0; }
        self.drag = Some(Drag::Bar { list, y0: y, s0, k });
    }

    pub fn motion(&mut self, screen: &str, x: f32, y: f32) {
        let (sw, sh) = self.size_of(screen);
        let free = self.ctrl;
        if let Some(Drag::Bar { list, y0, s0, k }) = self.drag {
            let v = s0 + (y - y0) * k;
            if list { let room = self.drop_room.max(0.0); if let Some(d) = &mut self.drop { d.scroll = v.clamp(0.0, room); } } else { self.opt_scroll = v.clamp(0.0, self.opt_room.max(0.0)); }
            return;
        }
        match self.drag {
            Some(Drag::Move { i, dx, dy }) => {
                let Some(it) = self.items.get(i) else { return };
                let g = geo(it, sw, sh);
                let (nx, ny) = self.place(screen, Some(i), true, g.bw, g.bh, x - dx, y - dy, free);
                let it = &mut self.items[i];
                // (onto this screen: dragged across, it's this screen's now)
                it["screen"] = screen.into();
                it["x"] = (nx / sw).into(); it["y"] = (ny / sh).into();
                Self::fit_here(it, &g, sh);
                self.changed = true;
            }
            Some(Drag::Resize { i, edges, x0, y0, b0, w0, h0, c0 }) => {
                let Some(it) = self.items.get(i) else { return };
                let a = wspec::rot(&it["opts"]);
                let (kind, face) = (it["type"].as_str().unwrap_or("").to_string(), it["face"].as_str().unwrap_or("").to_string());
                let (w, h, bx, by);
                if a == 0.0 {
                    let b = self.resize_box(screen, i, b0, edges, x - x0, y - y0, free);
                    (w, h, bx, by) = (b[2] - b[0], b[3] - b[1], b[0], b[1]);
                } else {
                    // (turned: the handle moves the widget's own sides, the opposite side stays put on screen)
                    let r = a.to_radians();
                    let (co, si) = (r.cos(), r.sin());
                    let (dx, dy) = (x - x0, y - y0);
                    let (du, dv) = (dx * co + dy * si, -dx * si + dy * co);
                    let nw = w0 + if edges & 4 != 0 { du } else { 0.0 } - if edges & 1 != 0 { du } else { 0.0 };
                    let nh = h0 + if edges & 8 != 0 { dv } else { 0.0 } - if edges & 2 != 0 { dv } else { 0.0 };
                    (w, h) = wspec::clamp(&kind, &face, nw.max(1.0), nh.max(1.0));
                    let mu = if edges & 4 != 0 { (w - w0) / 2.0 } else if edges & 1 != 0 { -(w - w0) / 2.0 } else { 0.0 };
                    let mv = if edges & 8 != 0 { (h - h0) / 2.0 } else if edges & 2 != 0 { -(h - h0) / 2.0 } else { 0.0 };
                    let (cx, cy) = (c0.0 + mu * co - mv * si, c0.1 + mu * si + mv * co);
                    let (bw, bh) = wspec::turned_box(w, h, a);
                    (bx, by) = ((cx - bw / 2.0).clamp(0.0, (sw - bw).max(0.0)), (cy - bh / 2.0).clamp(0.0, (sh - bh).max(0.0)));
                    self.guides.clear(); self.measures.clear();
                }
                let it = &mut self.items[i];
                it["w"] = (w.round() as u32).into(); it["h"] = (h.round() as u32).into(); it["dh"] = sh.into();
                it["x"] = (bx / sw).into(); it["y"] = (by / sh).into();
                self.touch(i);
            }
            Some(Drag::Twist { i, cx, cy }) => {
                let Some(it) = self.items.get(i) else { return };
                let g = geo(it, sw, sh);
                // (the handle sits off the top-right corner: where it points when upright)
                let base = (-(g.h / 2.0)).atan2(g.w / 2.0).to_degrees();
                let mut a = wspec::norm_angle((y - cy).atan2(x - cx).to_degrees() - base);
                if !self.ctrl {
                    if self.shift { a = (a / 15.0).round() * 15.0; }
                    else { for q in [0.0f32, 90.0, 180.0, 270.0, 360.0] { if (a - q).abs() < 6.0 { a = q; } } }
                }
                self.angle_to(i, a, Some((cx, cy)));
            }
            Some(Drag::Password(dx, dy)) => {
                // (it catches on the same lines as the widgets do; dragged across, it's on this screen now)
                let (nx, ny) = self.place(screen, None, false, PW.0, PW.1, x - dx - PW.0 / 2.0, y - dy - PW.1 / 2.0, free);
                self.pw = Some((screen.to_string(), (nx + PW.0 / 2.0) / sw, (ny + PW.1 / 2.0) / sh));
                self.changed = true;
            }
            Some(Drag::Slide { k, x0, len }) => self.slide_to(k, x0, len, x),
            Some(Drag::Pick(part)) => { if let Some(c) = &mut self.cpick { c.drag(part, x, y, self.cp_bounds); } self.cp_apply(); }
            Some(Drag::Card { kind, sx, sy, out, .. }) => {
                let out = out || (x - sx).hypot(y - sy) > 8.0;
                let (w, h) = wspec::default_size(kind, "");
                let (gx, gy) = if out { self.place(screen, None, true, w, h, x - w / 2.0, y - h / 2.0, free) } else { (x, y) };
                self.drag = Some(Drag::Card { kind, sx, sy, out, x: gx, y: gy });
            }
            None | Some(Drag::Bar { .. }) => {}
        }
    }

    /// let go; `over_strip`: the pointer is over the add strip (a card dropped back on it: nothing)
    pub fn release(&mut self, screen: &str, over_strip: bool) {
        if let Some(Drag::Card { kind, out, x, y, .. }) = self.drag {
            if !out { let s = self.focused.clone(); self.add(kind, &s, None); }
            else if !over_strip { self.add(kind, screen, Some((x, y))); }
        }
        // (a widget moved, sized or turned: every picture made again at what it is now, the scene whole)
        if matches!(self.drag, Some(Drag::Move { .. } | Drag::Resize { .. } | Drag::Twist { .. })) {
            for c in &mut self.cache { *c = None; }
            self.settled += 1;
        }
        self.drag = None;
        self.guides.clear(); self.measures.clear();
    }

    /// the wheel over something that scrolls
    pub fn wheel(&mut self, hit: Option<Hit>, dy: f32) -> bool {
        match hit {
            Some(Hit::DropItem(_)) | Some(Hit::DropList) | Some(Hit::DropBar) => { self.drop_scroll(dy); true }
            Some(Hit::Cp(_)) => true,
            Some(Hit::OptBar) => { self.opt_scroll = (self.opt_scroll + dy).clamp(0.0, self.opt_room.max(0.0)); true }
            // (over a slider the options scroll: the wheel never changes a value)
            Some(Hit::Panel | Hit::Face(_) | Hit::Group(_) | Hit::Slide(_) | Hit::Less(_) | Hit::More(_) | Hit::Toggle(_) | Hit::Drop(_) | Hit::Choice(..) | Hit::Colour(..) | Hit::Field(_) | Hit::FileChoose(_) | Hit::FileClear(_) | Hit::Recent(..) | Hit::AppUp(..) | Hit::AppDel(..)) if self.drop.is_none() => {
                self.opt_scroll = (self.opt_scroll + dy).clamp(0.0, self.opt_room.max(0.0)); true
            }
            Some(Hit::Strip | Hit::Card(_) | Hit::Cat(_)) => { self.strip_scroll = (self.strip_scroll + dy).max(0.0); true }
            _ => false,
        }
    }
    fn drop_scroll(&mut self, dy: f32) { let room = self.drop_room.max(0.0); if let Some(d) = &mut self.drop { d.scroll = (d.scroll + dy).clamp(0.0, room); } }

    // ── keys ──

    fn field_accept(&mut self) {
        let Some(f) = self.field.take() else { return };
        let Some(i) = self.selected else { return };
        let Some(o) = self.options(i).get(f.k).cloned() else { return };
        let t = f.buf.trim().to_string();
        match f.kind {
            FieldKind::Text => self.set_opt(i, &o.key, json!(f.buf)),
            FieldKind::Hex => {
                let v = if t.starts_with('#') { t } else { format!("#{t}") };
                // (#abc is taken as the card's hint has it, written out as #aabbcc (#982))
                let v = if v.len() == 4 && v[1..].chars().all(|c| c.is_ascii_hexdigit()) { format!("#{}", v[1..].chars().flat_map(|c| [c, c]).collect::<String>()) } else { v };
                if v.len() == 7 && v[1..].chars().all(|c| c.is_ascii_hexdigit()) {
                    if let Some(c) = self.cpick.as_mut().filter(|c| c.row == f.k) { c.set_code(&v); }
                    self.set_opt(i, &o.key, json!(v));
                }
            }
            FieldKind::Path => { if !t.is_empty() { let home = std::env::var("HOME").unwrap_or_default(); self.set_opt(i, &o.key, json!(if let Some(r) = t.strip_prefix('~') { format!("{home}{r}") } else { t })); } }
        }
    }
    /// a key: Esc shuts what's open, one thing at a time, then leaves; Delete takes the chosen one away
    pub fn key(&mut self, sym: Key, text: Option<&str>) -> Act {
        if let Some(f) = &mut self.field {
            match sym {
                Key::Esc => self.field = None,
                Key::Enter => self.field_accept(),
                Key::Back => { f.buf.pop(); }
                _ => { if let Some(t) = text { f.buf.extend(t.chars().filter(|c| !c.is_control())); } }
            }
            if let Some(i) = self.selected { self.touch(i); }
            return Act::None;
        }
        if self.cpick.is_some() && sym == Key::Esc { self.cpick = None; return Act::None; }
        if self.drop.is_some() {
            match sym {
                Key::Esc => self.drop = None,
                Key::Enter => self.drop_pick(0),
                Key::Back => { if let Some(d) = &mut self.drop { d.filter.pop(); d.scroll = 0.0; } }
                Key::Up => { let r = self.drop_rh(); self.drop_scroll(-r) }
                Key::Down => { let r = self.drop_rh(); self.drop_scroll(r) }
                _ => { if let (Some(d), Some(t)) = (&mut self.drop, text) { d.filter.extend(t.chars().filter(|c| !c.is_control())); d.scroll = 0.0; } }
            }
            return Act::None;
        }
        match sym {
            Key::Esc => {
                if self.presets_open { self.presets_open = false; } else if self.adding { self.adding = false; } else if self.selected.is_some() { self.selected = None; } else { return Act::Close; }
            }
            Key::Delete | Key::Back => { if let Some(i) = self.selected { self.remove(i); } }
            // (the arrows: the chosen one a pixel at a time, Shift ten)
            Key::Left | Key::Right | Key::Up | Key::Down => {
                if let Some(i) = self.selected {
                    let screen = self.screen_of(i);
                    let (sw, sh) = self.size_of(&screen);
                    let g = geo(&self.items[i], sw, sh);
                    let d = if self.shift { 10.0 } else { 1.0 };
                    let (dx, dy) = match sym { Key::Left => (-d, 0.0), Key::Right => (d, 0.0), Key::Up => (0.0, -d), _ => (0.0, d) };
                    let it = &mut self.items[i];
                    it["x"] = ((g.x + dx).clamp(0.0, (sw - g.bw).max(0.0)) / sw).into();
                    it["y"] = ((g.y + dy).clamp(0.0, (sh - g.bh).max(0.0)) / sh).into();
                    Self::fit_here(it, &g, sh);
                    self.changed = true;
                }
            }
            _ => {}
        }
        Act::None
    }

    /// a picture chosen in the file dialog for an item's option
    pub fn picked(&mut self, item: &str, key: &str, path: &str) {
        let Some(i) = self.items.iter().position(|it| it["id"].as_str() == Some(item)) else { return };
        if !self.items[i]["opts"].is_object() { self.items[i]["opts"] = json!({}); }
        self.items[i]["opts"][key] = json!(path);
        self.recent = None;
        self.touch(i);
    }

    /// kept: the items as they are now
    pub fn save(&mut self) -> bool {
        if !self.changed { return true; }
        let saved = crate::profiles::save_layout(&self.profile, self.lock, &self.items, self.pw.as_ref());
        self.changed = !saved;
        saved
    }
}

/// the keys the editor knows
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key { Esc, Enter, Back, Delete, Left, Right, Up, Down, Other }

#[cfg(test)]
mod edit_test {
    use super::*;

    fn edit(items: Vec<Value>) -> Edit {
        let mut e = Edit::new(vec![("A".into(), (1920.0, 1080.0))], "A".into(), false);
        e.cache = (0..items.len()).map(|_| None).collect();
        e.items = items;
        e
    }

    #[test]
    fn presets_replace_the_widgets_visible_on_the_target_screen() {
        let mut e = edit(vec![
            json!({"id":"missing","type":"date","screen":"unplugged"}),
            json!({"id":"other","type":"clock","screen":"B"}),
        ]);
        e.screens.push(("B".into(), (1280., 720.)));
        let preset = e.presets()[0];
        e.apply_preset(preset, "A");
        assert_eq!(e.items.len(), wspec::PRESETS[preset].3.len() + 1);
        assert_eq!(e.items[0]["id"], "other");
        e.reset("A");
        assert_eq!(e.items.len(), 4);
        assert_eq!(e.items[0]["id"], "other");
    }

    #[test]
    fn a_moved_widget_catches_on_the_middle_and_on_its_neighbours() {
        let mut e = edit(vec![json!({ "id": "a", "type": "clock", "face": "lumen", "x": 0.1, "y": 0.1, "w": 200, "h": 200, "screen": "A" })]);
        // (5 px off the screen's middle: on it, with a guide across the screen)
        let (x, _) = e.place("A", None, false, 300.0, 100.0, 960.0 - 150.0 + 5.0, 700.0, false);
        assert_eq!(x, 810.0);
        assert!(!e.guides.is_empty());
        // (its left edge near the clock's left edge: lined up with it; Ctrl: where it's put)
        let (x, _) = e.place("A", None, false, 300.0, 100.0, 192.0 + 7.0, 703.0, false);
        assert_eq!(x, 192.0);
        let (x, y) = e.place("A", None, false, 300.0, 100.0, 199.0, 703.0, true);
        assert_eq!((x, y), (199.0, 703.0));
    }

    #[test]
    fn a_goal_picked_in_the_editor_is_a_goal() {
        // (2 hours, "120" in the list, was written as 120.0 and read as no goal (#795))
        use crate::settings::whole;
        assert_eq!(number("120").unwrap().to_string(), "120");
        assert_eq!(number("120").unwrap().as_u64(), Some(120));
        assert_eq!(number("1.5"), Some(json!(1.5)));
        assert_eq!((number("average"), number("nan")), (None, None));
        // (the ones written that way before are read too)
        assert_eq!([json!(120.0), json!(120), json!("120"), json!(0.0)].map(|v| whole(&v)), [Some(120), Some(120), Some(120), Some(0)]);
        assert_eq!([json!(null), json!(-5.0), json!("soon")].map(|v| whole(&v)), [None, None, None]);
    }

    #[test]
    fn a_turned_widget_is_found_where_it_is_drawn() {
        // (a 200 × 40 box turned a quarter about (100, 100): it now stands 40 wide, 200 tall)
        let z = [Zone { r: [0.0, 80.0, 200.0, 40.0], turn: Some((100.0, 100.0, 90.0)), hit: Hit::Item(0) }];
        assert!(hit_at(&z, 100.0, 190.0).is_some());
        assert!(hit_at(&z, 190.0, 100.0).is_none());
    }

    #[test]
    fn a_quarter_turn_keeps_the_middle() {
        let mut e = edit(vec![json!({ "id": "a", "type": "media", "face": "controls", "x": 0.4, "y": 0.4, "w": 400, "h": 110, "screen": "A" })]);
        let before = geo(&e.items[0], 1920.0, 1080.0).mid();
        e.angle_to(0, 90.0, None);
        let g = geo(&e.items[0], 1920.0, 1080.0);
        assert_eq!((g.bw.round(), g.bh.round()), (110.0, 400.0));
        assert!((g.mid().0 - before.0).abs() < 1.0 && (g.mid().1 - before.1).abs() < 1.0);
    }
}
