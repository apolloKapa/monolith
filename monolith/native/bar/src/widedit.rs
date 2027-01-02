//! Arranging the desktop's and the lock screen's widgets (`monolith widgets`, Settings → Desktop →
//! Desktop widgets, a widget's right-click menu), as the shell's wall/WidgetEditor.qml: every
//! widget drawn where it sits; drag one to move it (it catches on the screen's middle and thirds
//! and on the other widgets, Ctrl: freely), an edge or corner to resize it inside its look's
//! shape, the round handle off its corner to twist it. The chosen one has a little bar (its look,
//! a quarter turn, its settings, remove) and its settings beside it. The toolbar: Desktop / Lock
//! screen, Add widget (the desktop steps back onto a wall: every kind a card in your hand, its looks
//! pinned round the screen; widwall.rs), Presets, Grid, Distances,
//! Reset, Done. What's changed is kept when the editor closes.
//! This file is what the editor knows and does; widpaint.rs draws it.

use serde_json::{json, Value};
use std::time::Instant;
use tiny_skia::Pixmap;

use crate::lockdesign::{Design, Group, On, Places, Put, Sample, SIZES};
use crate::widgets::LOCK_PART;
use crate::wshape::{Map, Pose, Turn, P};
use crate::wspec::{self, Ctl, Opt};

#[path = "widbuild.rs"]
mod build;
pub use build::{Build, SIDE_W};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hit {
    // your own widget's workbench (widbuild.rs): onto it, the widget there and round it, a piece, its
    // sides, one to add, its row in the list, the chosen one copied or taken away
    Go(usize), Scrim, Bench, Piece(usize), PieceEdge(usize, u8), Pieces, AddPiece(usize), Row(usize), RowEye(usize), RowUp(usize), RowDown(usize), Dup, DelPiece, Undo, Redo, Start, BuildDone,
    // ...saved to add again, from a file, to one (this one; an item); a saved one's look on the wall: to a file, removed
    Save, Import, Give, Export(usize), PinOut(usize), PinDel(usize),
    Item(usize),
    /// an edge or corner of a widget: which sides move (1 left, 2 top, 4 right, 8 bottom)
    Edge(usize, u8),
    Twist(usize),
    Password,
    // the chosen widget's little bar
    Bar, Look(usize), Picture(usize), Turn(usize), Shape(usize), Tune, Remove(usize), Twin(usize),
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
    // the presets' strip
    Strip, Preset(usize),
    // adding (widwall.rs): a kind's group, a card in the hand, a pinned look, a widget on the small
    // screen, the screen itself, the deck, the looks' pages back and on, the wall
    Cat(usize), Card(usize), Pin(usize), Mini(usize), Small, Deck, Page(bool), Wall,
    // the style the looks are kept to
    Style,
}

/// somewhere to press: its box, and how it lies (turned, or laid down in 3D, as the widget is)
#[derive(Clone, Copy, Debug)]
pub struct Zone { pub r: [f32; 4], pub turn: Option<Turn>, pub hit: Hit }

/// what's under the pointer: the one drawn last is on top
pub fn hit_at(zones: &[Zone], x: f32, y: f32) -> Option<&Zone> {
    zones.iter().rev().find(|z| {
        let (px, py) = match z.turn { Some(t) => t.from(x, y), None => (x, y) };
        px >= z.r[0] && px <= z.r[0] + z.r[2] && py >= z.r[1] && py <= z.r[1] + z.r[3]
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag {
    Move { i: usize, dx: f32, dy: f32 },
    /// an edge held: the sides, where the pointer started, the box and the widget's own size then,
    /// how it lay, and the point across from it, which stays where it is
    Resize { i: usize, edges: u8, x0: f32, y0: f32, b0: [f32; 4], w0: f32, h0: f32, t0: Option<Turn>, pin: P },
    /// its corners pulled: which (as edges: a corner's two sides, or a side, which moves both of
    /// its), where the pointer started, how far each was then, where its middle is
    Shape { i: usize, edges: u8, x0: f32, y0: f32, was: [f32; 8], c: P },
    Twist { i: usize, cx: f32, cy: f32 },
    Password(f32, f32),
    /// a setting's slider: the option, the track's start and length
    Slide { k: usize, x0: f32, len: f32 },
    /// a card (or a pinned look) being played: its kind and look, where it was pressed, dragged yet,
    /// where the pointer is
    Card { kind: &'static str, face: &'static str, pin: bool, sx: f32, sy: f32, out: bool, x: f32, y: f32 },
    /// a scroll bar held: the list's (true) or the settings', where it was pressed, the scroll then,
    /// how far the list goes for a pixel the pointer goes
    Bar { list: bool, y0: f32, s0: f32, k: f32 },
    /// the colour picker's square or hue bar held
    Pick(u8),
    /// a piece of your own widget moved, or sized: where the pointer was, its box then (shares)
    Piece { j: usize, x0: f32, y0: f32, b0: [f32; 4] },
    PieceSize { j: usize, edges: u8, x0: f32, y0: f32, b0: [f32; 4] },
}

#[derive(Clone, PartialEq, Debug)]
pub enum DropWhat { Look(usize), Opt(usize), Grid, Style, Start, Menu(usize) }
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
    Pick(String, String), /// a widget of your own from a file, or to one
    Own(crate::ownlib::Ask) }

/// the lock screen's password box (its size; lock.password is its middle, as shares of the screen)
pub const PW: (f32, f32) = (420.0, 122.0);
const CATCH: f32 = 12.0;

pub struct Edit {
    /// the lock screen's widgets (lock.items), not the desktop's
    pub lock: bool,
    /// the items as kept (all their fields), changed as you go
    pub items: Vec<Value>,
    pub profile: Value,
    /// the workbench, while your own widget is on it; a piece copied there
    /// asked of the shell after this press; the saved widget to be removed, pressed once
    pub ask: Option<crate::ownlib::Ask>,
    pub gone_armed: Option<(&'static str, Instant)>,
    pub build: Option<Build>,
    /// this key is still held from before
    pub again: bool,
    clip: Option<Value>,
    /// each screen's name and logical size
    pub screens: Vec<(String, (f32, f32))>,
    pub drag: Option<Drag>,
    /// the widget held has really been moved (not only pressed): it's over the others from then on
    pub lifted: bool,
    pub hover: Option<Hit>,
    /// the screen the toolbar and new widgets go on
    pub focused: String,
    pub selected: Option<usize>,
    /// the lock screen's password box: its screen ("": the first) and its middle (shares)
    pub pw: Option<(String, f32, f32)>,
    /// each screen its own lock screen: the box's middle on each, where it has one of its own
    /// (lock.passwordAt; the lock screen reads that before the shared one (#1225))
    pub pw_at: Option<Vec<(String, f32, f32)>>,
    /// the screen the box held was taken on
    pw_from: String,
    pub adding: bool,
    pub cat: usize,
    /// the card in the middle of the hand; one more each time other cards are dealt
    pub hand: i32,
    pub deal: usize,
    /// the raised card's kind (its looks are pinned on the wall), which page of them
    pub picked: Option<&'static str>,
    pub look_page: usize,
    /// the style the cards and looks are kept to (wspec::STYLES)
    pub style: &'static str,
    /// what's typed to find a card
    pub find: String,
    /// since when the pointer has been where it is (none: the cards moved, not the pointer)
    pub over_at: Option<Instant>,
    /// where the pointer is on the wall, and where it was when the raised card rose (cards(): a
    /// card raised by its far edge stays the one till the pointer has been on it)
    pub ptr: (f32, f32),
    pub rose_at: Option<f32>,
    /// where a card held would land (its top-left on the desktop)
    pub land: Option<(f32, f32)>,
    /// one just put there: its id, where it was let go (on the wall), from a pin
    pub put: Option<(String, (f32, f32), bool)>,
    wheel_left: f32,
    /// the small screen pressed where
    pub down_at: Option<(f32, f32)>,
    pub presets_open: bool,
    /// the chosen widget's settings shown, and how far they're scrolled
    pub opts_open: bool,
    /// the look gallery's group shown (for which widget)
    pub look_tab: Option<(usize, usize)>,
    pub opt_scroll: f32,
    /// the settings and an open list gliding after a wheel's notch: the glide, and what it last put
    /// into `opt_scroll` (the list's `scroll`); set to something else since, the glide is over
    pub opt_glide: (crate::draw::Glide, f32),
    /// the settings as one long picture while they're scrolled (widpaint::opts): what it was drawn
    /// for, the picture, and its places to press as they are scrolled to the top
    pub opt_strip: Option<(u64, Pixmap, Vec<Zone>)>,
    /// all the settings show but how far they're scrolled (worked out when something happened),
    /// and what was drawn last: that, and how far scrolled
    pub opt_key: u64,
    pub opt_last: (u64, f32),
    pub drop_glide: (crate::draw::Glide, f32),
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
    /// the key itself, for the fields (typed::edit): what `Key` has no name for
    pub raw: Option<crate::Keysym>,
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
    /// the lock screen's design being arranged: its parts are the first of the items, moved and
    /// sized like widgets, kept as where each was put (None: the desktop, or your own lock screen)
    pub design: Option<Design>,
    pub places: Places,
    /// your own lock screen's widgets, when they aren't shown on the design: kept as they are
    aside: Vec<Value>,
    /// each screen's scale
    pub scales: std::collections::HashMap<String, i32>,
    /// a part moved or sized, to be put there; the parts to be laid out again
    wished: Option<usize>,
    due: bool,
    laid_for: String,
    /// how it all was before each change, to go back to (Ctrl+Z, the toolbar's Undo), and what was
    /// undone; how it was before what's being done now; that waits for a part to be put there
    pub undo: Vec<Step>, pub redo: Vec<Step>,
    /// the shared settings changed since it opened, for Undo
    stored: std::collections::BTreeSet<String>,
    mark: Option<Step>,
    mark_late: bool,
    /// the widget (its id) whose corners are pulled, each by itself, instead of sizing it
    pub shape: Option<String>,
    /// the lock screen with "Each screen its own" off: every widget is on every screen there, so it
    /// is here too (it showed on the one it was put on only: a clock on the lock screen that the
    /// editor didn't have)
    pub mirror: bool,
}
/// all that arranging changes, as it was at one moment (the workbench has its own, piece by piece: widbuild.rs)
#[derive(Clone, PartialEq, Debug)]
pub struct Step { items: Vec<Value>, places: Places, pw: Option<(String, f32, f32)>, pw_at: Option<Vec<(String, f32, f32)>>, words: Value,
    /// the settings that are every widget's ("store:…": the visualiser's, the goal) changed since the editor opened
    store: std::collections::BTreeMap<String, Value> }
/// the widgets put on a design are marked with it while they're arranged
const ON: &str = "_on";

/// pictures chosen in a file dialog (on its own thread): the item, the option, the file
pub static PICKED: std::sync::Mutex<Vec<(String, String, String)>> = std::sync::Mutex::new(Vec::new());

impl Edit {
    /// the widgets being arranged are live where they sit, on widget surfaces of their own (the
    /// desktop's own widgets, or the lock screen's shown as the desktop's while they're arranged),
    /// moved and redrawn as they're arranged: the editor draws only what goes over them
    pub fn hosted(&self) -> bool { true }
    /// an item is a part of the lock screen's design (which)
    pub fn part(&self, i: usize) -> Option<usize> { self.items.get(i).filter(|it| it["type"] == LOCK_PART).and_then(|it| it["opts"]["part"].as_u64()).map(|g| g as usize) }
    pub fn group(&self, i: usize) -> Option<&'static Group> { crate::lockdesign::groups(self.design?).get(self.part(i)?) }
    /// its size is its own: no edge of it to pull
    pub fn fixed(&self, i: usize) -> bool { self.group(i).is_some_and(|g| g.fixed) }
    /// the parts of the design, in the order of its groups, and whether each is there
    pub fn parts(&self) -> Vec<(&'static Group, bool)> {
        let Some(d) = self.design else { return Vec::new() };
        let v = crate::settings::get("lock.part");
        crate::lockdesign::groups(d).iter().zip(&self.places).map(|(g, p)| (g, !p.off && (g.needs.is_empty() || g.needs.iter().any(|w| v[*w].as_bool() != Some(false))))).collect()
    }
    fn parts_len(&self) -> usize { self.items.iter().take_while(|it| it["type"] == LOCK_PART).count() }
    /// the design's parts where they are now: one that was dragged or sized put there first, then
    /// all of them laid out again, on every screen
    pub fn settle(&mut self, p: &mut crate::draw::Painter, sm: &Sample) {
        let Some(d) = self.design else { return };
        let what = format!("{} {} {}", minute(), sm.media.title, sm.lyrics.len());
        if self.wished.is_none() && !self.due && what == self.laid_for { return; }
        self.laid_for = what; self.due = false;
        if let Some((i, g)) = self.wished.take().and_then(|i| Some((i, self.part(i)?))) {
            let it = &self.items[i];
            let n = |k: &str| it["was"][k].as_f64().unwrap_or(0.0) as f32;
            let (sw, sh) = self.size_of(&self.screen_of(i));
            let now = geo(it, sw, sh);
            let k = if self.fixed(i) { 1.0 } else { (n("k") * now.w / n("w").max(1.0)).clamp(SIZES.0, SIZES.1) };
            let k = if (k - 1.0).abs() < 0.004 { 1.0 } else { k };
            let (cx, cy) = now.mid();
            let at = |v: f32, room: f32| if v.abs() * room < 0.75 { 0.0 } else { v };
            self.places[g] = Put { x: at(n("x") + (cx - n("cx")) / sw, sw), y: at(n("y") + (cy - n("cy")) / sh, sh), k, off: false };
        }
        let mut parts: Vec<Value> = Vec::new();
        let pass = crate::settings::get("lock.passwordScreen").as_str().unwrap_or("").to_string();
        for (name, (lw, lh)) in &self.screens {
            let quiet = !pass.is_empty() && pass != *name && self.screens.iter().any(|s| s.0 == pass);
            let on = On { lw: *lw, lh: *lh, s: self.scales.get(name).copied().unwrap_or(1).max(1) as f32, quiet };
            for q in crate::lockdesign::spots(d, p, sm, on, &self.places) {
                // (on whole pixels: a surface's place and size)
                let (x, y) = (q.at[0].floor(), q.at[1].floor());
                let (w, h) = ((q.at[0] + q.at[2]).ceil() - x, (q.at[1] + q.at[3]).ceil() - y);
                let mut opts = crate::lockdesign::part_opts(q.g, on);
                opts["k"] = json!(q.put.k);
                parts.push(json!({ "id": format!("{LOCK_PART}:{name}:{}", q.g), "type": LOCK_PART, "face": "", "screen": name, "x": (x as f64 + 0.01) / *lw as f64, "y": (y as f64 + 0.01) / *lh as f64, "w": w, "h": h, "dh": lh, "opts": opts,
                    "was": { "x": q.put.x, "y": q.put.y, "k": q.put.k, "w": w, "cx": x + w / 2.0, "cy": y + h / 2.0 } }));
            }
        }
        let was = self.parts_len();
        let id = |i: Option<usize>, items: &[Value]| i.and_then(|i| items.get(i)).and_then(|it| it["id"].as_str()).map(str::to_string);
        let (sel, len) = (id(self.selected, &self.items), parts.len());
        self.items.splice(..was, parts);
        // (one gone or come back: what's after it has another number now)
        if was != len {
            self.selected = sel.and_then(|s| self.items.iter().position(|it| it["id"].as_str() == Some(s.as_str())));
            self.drag = None; self.hover = None; self.lifted = false; self.drop = None; self.field = None; self.cpick = None;
        }
        self.cache = (0..self.items.len()).map(|_| None).collect();
        crate::lockdesign::arrange(Some((d, self.places)));
        if self.mark_late { self.mark_all_done(); }
    }
    fn wish(&mut self, i: usize) { self.wished = Some(i); self.changed = true; }
    /// a part of the design taken away (its switches in Settings off, or by itself), or back
    pub fn part_show(&mut self, g: usize, on: bool) {
        let Some(group) = self.design.and_then(|d| crate::lockdesign::groups(d).get(g)).filter(|x| !x.stays) else { return };
        if on || group.needs.is_empty() { self.places[g].off = !on; self.changed = true; }
        if !group.needs.is_empty() { self.words(group.needs, on); }
        self.due = true;
    }
    fn words(&self, l: &[&str], on: bool) {
        let v = crate::settings::get("lock.part");
        let keys: Vec<String> = l.iter().filter(|w| (v[**w].as_bool() != Some(false)) != on).map(|w| format!("lock.part.{w}")).collect();
        if !keys.is_empty() { crate::settings::write_all(&keys.iter().map(|k| (k.as_str(), json!(on))).collect::<Vec<_>>()); }
    }
    /// a part of `n` hundredths of the design's own size, about its middle
    fn part_size(&mut self, i: usize, n: f64) {
        let Some(g) = self.part(i) else { return };
        self.places[g].k = (n / 100.0).clamp(SIZES.0 as f64, SIZES.1 as f64) as f32;
        self.due = true; self.changed = true;
    }
    fn part_options(&self, g: &Group) -> Vec<Opt> {
        let name = |w: &str| match w {
            "time" => "The time", "date" => "The date", "weather" => "The weather", "events" => "Today's events", "power" => "Sleep, restart and power off", "status" => "Battery and network", "face" => "Your picture",
            "name" => "Your name", "arrow" => "The arrow button", "lyrics" => "The lyrics", "buttons" => "The song's buttons", "song" => "The song", "came" => "What came while you were away", "finger" => "The fingerprint line", "tiles" => "Your desktop breaks up", "dust" => "Specks of light", "sunset" => "Sunset colours", "grains" => "Your desktop turns to sand", "wind" => "Sand in the wind", "stars" => "Falling stars", "logo" => "The Monolith logo", _ => "The seconds",
        };
        let mut v: Vec<Opt> = Vec::new();
        if !g.fixed { v.push(Opt { key: "size".into(), label: "Size".into(), ctl: Ctl::Slider { def: 100.0, from: SIZES.0 as f64 * 100.0, to: SIZES.1 as f64 * 100.0, step: 5.0 } }); }
        v.extend(g.needs.iter().chain(g.more).filter(|w| **w != "logo" || !crate::lockdesign::slab_in_sand()).map(|w| Opt { key: format!("store:lock.part.{w}"), label: name(w).into(), ctl: Ctl::Toggle(true) }));
        v
    }
}


/// a widget on its screen: its box's top-left and size (turned), its own size and angle, the
/// scale its size is shown at (a layout made on a taller screen)
#[derive(Clone, Copy, Debug)]
pub struct Geo { pub x: f32, pub y: f32, pub bw: f32, pub bh: f32, pub w: f32, pub h: f32, pub a: f32, pub k: f32,
    /// how it lies: that, its middle in its box, its own points in it
    pub pose: Pose, pub m: P, pub map: Option<Map> }
impl Geo {
    pub fn mid(&self) -> (f32, f32) { (self.x + self.m.0, self.y + self.m.1) }
    /// its own (unturned) box about its middle
    pub fn own(&self) -> [f32; 4] { let (cx, cy) = self.mid(); [cx - self.w / 2.0, cy - self.h / 2.0, self.w, self.h] }
    pub fn turn(&self) -> Option<Turn> {
        if let Some(m) = &self.map { let o = self.own(); return Some(Turn::Warp(m.placed(o[0], o[1], self.x, self.y))); }
        (self.a != 0.0).then(|| { let (cx, cy) = self.mid(); Turn::By(cx, cy, self.a) })
    }
}
/// a scrolled place moved by the wheel: a notch glides there (as every list of the shell's), a
/// touchpad's move is there at once. `now` is where it is; what comes back is where it's drawn now
fn glide_by(g: &mut (crate::draw::Glide, f32), now: f32, dy: f32, notch: bool, room: f32) -> f32 {
    // (not gliding, or put somewhere else since (its bar dragged, another widget picked): from where it is)
    if !g.0.moving() || g.1 != now { g.0.go(now, false); }
    g.0.by(dy, notch, 0.0, room);
    g.1 = g.0.now();
    g.1
}

pub fn geo(it: &Value, sw: f32, sh: f32) -> Geo {
    let dh = it["dh"].as_f64().unwrap_or(0.0) as f32;
    let k = if dh > 0.0 { (sh / dh).min(1.0) } else { 1.0 };
    let (w0, h0) = wspec::size(it);
    let (w, h) = ((w0 * k).round().max(1.0), (h0 * k).round().max(1.0));
    let pose = Pose::of(&it["opts"]);
    let l = pose.lay(w, h);
    let (bw, bh) = (l.bw, l.bh);
    let x = (it["x"].as_f64().unwrap_or(0.0) as f32 * sw).clamp(0.0, (sw - bw).max(0.0));
    let y = (it["y"].as_f64().unwrap_or(0.0) as f32 * sh).clamp(0.0, (sh - bh).max(0.0));
    Geo { x, y, bw, bh, w, h, a: pose.a, k, pose, m: l.mid, map: l.map }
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

/// a test session's log is told how long things take
pub fn told() -> bool { static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *T.get_or_init(|| std::env::var_os("MONOLITH_BAR_DEBUG").is_some()) }
/// the minute it is: a clock's small picture is made again when it changes
pub fn minute() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 60) }

/// a widget's menu, its rows by their icons
pub const M_TWIN: &str = "content_copy";
pub const M_BACK: &str = "layers";
pub const M_GONE: &str = "delete";

/// where a widget's copy goes: beside it, to its right, else under it, left of it or over it,
/// wherever there's room on the screen with nothing there. No room at all: a step down and right
/// of it (up or left where the screen ends), on from where a copy already sits
pub fn twin_place(g: &Geo, sw: f32, sh: f32, others: &[[f32; 4]]) -> (f32, f32) {
    const GAP: f32 = 16.0;
    let free = |x: f32, y: f32| x >= 0.0 && y >= 0.0 && x + g.bw <= sw && y + g.bh <= sh && others.iter().all(|o| x + g.bw <= o[0] || x >= o[2] || y + g.bh <= o[1] || y >= o[3]);
    if let Some(at) = [(g.x + g.bw + GAP, g.y), (g.x, g.y + g.bh + GAP), (g.x - g.bw - GAP, g.y), (g.x, g.y - g.bh - GAP)].into_iter().find(|(x, y)| free(*x, *y)) { return at; }
    const STEP: f32 = 24.0;
    let (dx, dy) = (if g.x + g.bw + STEP <= sw { STEP } else { -STEP }, if g.y + g.bh + STEP <= sh { STEP } else { -STEP });
    let fit = |k: f32| ((g.x + dx * k).clamp(0.0, (sw - g.bw).max(0.0)), (g.y + dy * k).clamp(0.0, (sh - g.bh).max(0.0)));
    (1..=12).map(|k| fit(k as f32)).find(|(x, y)| !others.iter().any(|o| (o[0] - x).abs() < 1.0 && (o[1] - y).abs() < 1.0)).unwrap_or_else(|| fit(1.0))
}

pub fn new_id(kind: &str, n: usize) -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{}{ms:x}{n}", kind.chars().next().unwrap_or('w'))
}

struct Best { pos: f32, diff: f32, line: f32, refs: Vec<Measure> }

impl Edit {
    pub fn new(screens: Vec<(String, (f32, f32))>, focused: String, lock: bool) -> Edit {
        let mut e = Edit { raw: None, build: None, ask: None, gone_armed: None, again: false, clip: None, lock, profile: Value::Null, pw: None, pw_at: None, pw_from: String::new(), items: Vec::new(), screens, drag: None, hover: None, focused, selected: None, adding: false, cat: 0, hand: 0, deal: 0, picked: None, look_page: 0, style: "", find: String::new(), over_at: None, ptr: (0.0, 0.0), rose_at: None, land: None, put: None, wheel_left: 0.0, down_at: None, presets_open: false,
            opts_open: true, look_tab: None, opt_scroll: 0.0, opt_glide: Default::default(), drop_glide: Default::default(), opt_strip: None, opt_key: 0, opt_last: (0, 0.0), opt_room: 0.0, drop: None, drop_room: 0.0, drop_track: [0.0; 3], cpick: None, cp_screen: String::new(), cp_bounds: (0.0, 0.0, 0.0, 0.0), cp_presets: Vec::new(), cp_shown: Default::default(), opt_track: [0.0; 3], field: None, guides: Vec::new(), measures: Vec::new(), guide_screen: String::new(), reset_armed: None,
            lifted: false, ctrl: false, shift: false, last_press: None, cache: Vec::new(), previews: Default::default(), fonts: None, apps: None, recent: None, thumbs: Default::default(), changed: false, more: false, settled: 0, quiet: false, design: None, places: crate::lockdesign::HOME, aside: Vec::new(), scales: Default::default(), wished: None, due: true, laid_for: String::new(), undo: Vec::new(), redo: Vec::new(), stored: Default::default(), mark: None, mark_late: false, shape: None, mirror: false };
        e.load(lock);
        e
    }
    fn load(&mut self, lock: bool) {
        self.lock = lock;
        let v = crate::prefs::load();
        self.style = wspec::STYLES.iter().find(|s| Some(s.0) == v["widgets"]["addStyle"].as_str()).map_or("", |s| s.0);
        self.profile = v["profile"]["current"].clone();
        self.items = v[if lock { "lock" } else { "widgets" }]["items"].as_array().cloned().unwrap_or_default();
        self.design = if lock { crate::lockdesign::picked() } else { None };
        self.mirror = lock && v["lock"]["perScreen"].as_bool() != Some(true);
        self.aside = Vec::new(); self.wished = None; self.due = true;
        if let Some(d) = self.design {
            self.places = crate::lockdesign::places(d);
            // (your own widgets only when they're shown over the design; those put on it always)
            if v["lock"]["designWidgets"].as_bool() != Some(true) { self.aside = std::mem::take(&mut self.items); }
            self.items.extend(v["lock"]["designItems"][crate::lockdesign::word(d)].as_array().into_iter().flatten().filter(|x| x.is_object()).map(|x| { let mut x = x.clone(); x[ON] = json!(true); x }));
        } else { crate::lockdesign::arrange(None); }
        // (what this shell can't show there stays kept but isn't arranged)
        self.cache = (0..self.items.len()).map(|_| None).collect();
        self.pw = lock.then(|| (v["lock"]["passwordScreen"].as_str().unwrap_or("").to_string(), v["lock"]["password"]["x"].as_f64().unwrap_or(0.5) as f32, v["lock"]["password"]["y"].as_f64().unwrap_or(0.86) as f32));
        self.pw_at = (lock && v["lock"]["perScreen"].as_bool() == Some(true)).then(|| self.screens.iter().filter_map(|(n, _)| {
            let at = &v["lock"]["passwordAt"][n.replace('.', "_").as_str()];
            Some((n.clone(), at["x"].as_f64()? as f32, at["y"].as_f64()? as f32))
        }).collect());
        // (a design has the password in it: a part of it like the others)
        if self.design.is_some() { self.pw = None; self.pw_at = None; }
        self.selected = None; self.drop = None; self.field = None; self.adding = false; self.presets_open = false; self.changed = false;
        self.undo.clear(); self.redo.clear(); self.mark = None; self.mark_late = false;
        self.previews.clear();
    }
    /// Desktop ↔ Lock screen: this one kept, the other's shown
    pub fn switch(&mut self, lock: bool) { if lock != self.lock && self.save() { self.load(lock); } }

    // ── undo ──

    fn step_now(&self) -> Step {
        // (a design's own parts are laid out from its places: those are what's kept of them)
        Step { items: self.items.iter().filter(|it| it["type"] != LOCK_PART).cloned().collect(), places: self.places, pw: self.pw.clone(), pw_at: self.pw_at.clone(),
            words: if self.design.is_some() { crate::settings::get("lock.part") } else { Value::Null },
            store: self.stored.iter().map(|k| (k.clone(), crate::settings::get(k))).collect() }
    }
    /// before anything's done: how it is now
    fn mark_all(&mut self) { if self.mark.is_none() { self.mark = Some(self.step_now()); } }
    /// after it: kept to go back to, if something changed. What's typed is one change once it's
    /// taken; all that's done on the workbench is one, once it's shut
    fn mark_all_done(&mut self) {
        if self.build.is_some() || self.field.is_some() || self.drag.is_some() { return; }
        if self.design.is_some() && (self.wished.is_some() || self.due) { self.mark_late = true; return; }
        self.mark_late = false;
        let Some(m) = self.mark.take() else { return };
        if m == self.step_now() { return; }
        self.undo.push(m);
        if self.undo.len() > 100 { self.undo.remove(0); }
        self.redo.clear();
    }
    /// the last change taken back, or done again
    pub fn step_back(&mut self, back: bool) {
        if self.drag.is_some() || self.build.is_some() { return; }
        self.mark = None; self.mark_late = false;
        let Some(to) = (if back { &mut self.undo } else { &mut self.redo }).pop() else { return };
        let now = self.step_now();
        (if back { &mut self.redo } else { &mut self.undo }).push(now);
        let sel = self.selected.and_then(|i| self.items.get(i)).and_then(|it| it["id"].as_str()).map(str::to_string);
        let parts = self.parts_len();
        self.items.truncate(parts);
        self.items.extend(to.items);
        self.places = to.places; self.pw = to.pw; self.pw_at = to.pw_at;
        if self.design.is_some() {
            let v = crate::settings::get("lock.part");
            let on = |v: &Value, k: &str| v[k].as_bool() != Some(false);
            let mut keys: Vec<String> = v.as_object().into_iter().chain(to.words.as_object()).flat_map(|m| m.keys().cloned()).filter(|k| on(&v, k) != on(&to.words, k)).collect();
            keys.sort(); keys.dedup();
            let rows: Vec<(String, Value)> = keys.iter().map(|k| (format!("lock.part.{k}"), json!(on(&to.words, k)))).collect();
            if !rows.is_empty() { crate::settings::write_all(&rows.iter().map(|(k, v)| (k.as_str(), v.clone())).collect::<Vec<_>>()); }
            self.wished = None; self.due = true;
        }
        // (every widget's settings with it: Undo passed over them and took back what was done before)
        for (k, v) in &to.store {
            if crate::settings::get(k) == *v { continue; }
            if v.is_null() { crate::settings::unset(k); } else { crate::settings::write(k, v.clone()); }
        }
        self.cache = (0..self.items.len()).map(|_| None).collect();
        // (the one chosen stays chosen, when it's still there)
        self.selected = sel.and_then(|s| self.items.iter().position(|it| it["id"].as_str() == Some(s.as_str())));
        self.drop = None; self.field = None; self.cpick = None; self.hover = None; self.lifted = false; self.reset_armed = None;
        self.guides.clear(); self.measures.clear();
        self.settled += 1; self.changed = true;
    }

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
        let names: Vec<&str> = self.screens.iter().map(|s| s.0.as_str()).collect();
        let used: Vec<&str> = self.items.iter().map(|it| it["screen"].as_str().unwrap_or("")).collect();
        let stand = crate::profiles::community::fit::stand_ins(&used, &names);
        self.items.iter().enumerate().filter(|(_, it)| self.shown(it)).filter(|(_, it)| { let s = it["screen"].as_str().unwrap_or(""); s == screen || self.mirror && it["type"] != LOCK_PART || s.is_empty() && screen == first || stand.iter().any(|x| x.0 == s && x.1 == screen) })
            .map(|(i, it)| (i, geo(it, w, h))).collect()
    }
    /// the screen an item is on
    pub fn screen_of(&self, i: usize) -> String {
        let s = self.items.get(i).and_then(|it| it["screen"].as_str()).unwrap_or("");
        if self.screens.iter().any(|x| x.0 == s) { return s.to_string(); }
        let names: Vec<&str> = self.screens.iter().map(|s| s.0.as_str()).collect();
        let used: Vec<&str> = self.items.iter().map(|it| it["screen"].as_str().unwrap_or("")).collect();
        crate::profiles::community::fit::stand_ins(&used, &names).into_iter().find(|x| x.0 == s).map_or_else(|| self.first(), |x| x.1)
    }
    /// the screen the password box is on
    pub fn pw_screen(&self) -> Option<String> {
        let (n, _, _) = self.pw.as_ref()?;
        Some(if self.screens.iter().any(|s| &s.0 == n) { n.clone() } else { self.first() })
    }
    /// where the password box is on a screen (its middle, as shares of it); None: it isn't on that one.
    /// Each screen its own lock screen: on every one, or the one picked for it, as the lock has it
    pub fn pw_on(&self, screen: &str) -> Option<(f32, f32)> {
        let (n, x, y) = self.pw.as_ref()?;
        match &self.pw_at {
            None => (self.pw_screen().as_deref() == Some(screen)).then_some((*x, *y)),
            Some(at) => {
                if !n.is_empty() && n != screen && self.screens.iter().any(|s| &s.0 == n) { return None; }
                Some(at.iter().find(|a| a.0 == screen).map_or((*x, *y), |a| (a.1, a.2)))
            }
        }
    }
    /// the box put there
    fn pw_put(&mut self, screen: &str, x: f32, y: f32) {
        match &mut self.pw_at {
            None => self.pw = Some((screen.to_string(), x, y)),
            Some(at) => {
                at.retain(|a| a.0 != screen);
                at.push((screen.to_string(), x, y));
                // (on one screen only: it's this one now)
                if let Some(p) = &mut self.pw { if !p.0.is_empty() { p.0 = screen.to_string(); } }
            }
        }
        self.changed = true;
    }
    /// what's written for it
    fn pw_kept(&self) -> Vec<(String, Value)> {
        let Some((screen, x, y)) = &self.pw else { return Vec::new() };
        let mut out = match &self.pw_at {
            None => vec![("lock.password".to_string(), json!({ "x": x, "y": y }))],
            Some(at) => at.iter().map(|(n, x, y)| (format!("lock.passwordAt.{}", n.replace('.', "_")), json!({ "x": x, "y": y }))).collect(),
        };
        // (none: on every screen. Left out, Reset showed it on all of them and it was back on the one after)
        // (a test has no settings of its own: it read the real ones, and failed on a PC whose lock
        // screen has its box on one screen)
        let one_kept = !cfg!(test) && crate::settings::get("lock.passwordScreen").as_str().is_some_and(|s| !s.is_empty());
        if !screen.is_empty() || one_kept { out.push(("lock.passwordScreen".into(), json!(screen))); }
        out
    }
    pub fn touch(&mut self, i: usize) { if let Some(c) = self.cache.get_mut(i) { *c = None; } self.changed = true; }

    // ── lining up (as the shell's editor): a moving widget's left edge, middle or right edge
    // (top, middle, bottom) catches on a line within a few pixels: the screen's edges, thirds and
    // middle, every other widget's edges and middle; equal gaps too. With Grid on, one lined up
    // with nothing goes to the grid. ──

    /// the other widgets' boxes on a screen (l, t, r, b), and the password box
    fn others(&self, screen: &str, skip: Option<usize>, pass: bool) -> Vec<[f32; 4]> {
        let mut out: Vec<[f32; 4]> = self.on(screen).into_iter().filter(|(i, _)| Some(*i) != skip).map(|(_, g)| [g.x, g.y, g.x + g.bw, g.y + g.bh]).collect();
        if pass {
            if let Some((fx, fy)) = self.pw_on(screen) { let (sw, sh) = self.size_of(screen); out.push([fx * sw - PW.0 / 2.0, fy * sh - PW.1 / 2.0, fx * sw + PW.0 / 2.0, fy * sh + PW.1 / 2.0]); }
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
        let (w, h) = if self.part(i).is_some() {
            // (a part of the design keeps its shape: as big as the side pulled says)
            let n = |k: &str| it["was"][k].as_f64().unwrap_or(1.0).max(0.01) as f32;
            let (w1, h1) = ((b0[2] - b0[0]).max(1.0), (b0[3] - b0[1]).max(1.0));
            let (kx, ky) = ((r - l) / w1, (b - t) / h1);
            let k = if edges & 5 == 0 { ky } else if edges & 10 == 0 { kx } else { kx.max(ky) };
            let one = w1 * n("k") / n("w");
            let k = k.clamp(SIZES.0 / one, SIZES.1 / one).min(ext.0.max(w1) / w1).min(ext.1.max(h1) / h1);
            (w1 * k, h1 * k)
        } else { wspec::clamp(kind, face, (r - l).max(1.0), (b - t).max(1.0)) };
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
        let a = wspec::norm_angle(a);
        self.lie(i, c, |m| { if a == 0.0 { m.remove("rotation"); } else { m.insert("rotation".into(), json!(a)); } });
    }
    /// flat again: not leaned, its corners back in their places (its angle stays)
    pub fn flatten(&mut self, i: usize) { self.lie(i, None, |m| for k in ["tiltX", "tiltY", "corners"] { m.remove(k); }); }
    /// its corners pulled now, by the button on its bar
    pub fn shaping(&self, i: usize) -> bool { self.shape.is_some() && self.shape.as_deref() == self.items.get(i).and_then(|it| it["id"].as_str()) }
    /// how a widget lies changed, its middle staying at `c` (else where it is), its box kept on the
    /// screen. One it can't lie in (a corner over another) isn't taken
    fn lie(&mut self, i: usize, c: Option<P>, f: impl FnOnce(&mut serde_json::Map<String, Value>)) {
        if self.part(i).is_some() { return; }
        let screen = self.screen_of(i);
        let (sw, sh) = self.size_of(&screen);
        let Some(it) = self.items.get_mut(i) else { return };
        let g = geo(it, sw, sh);
        let c = c.unwrap_or(g.mid());
        let mut opts = it["opts"].as_object().cloned().unwrap_or_default();
        f(&mut opts);
        let opts = Value::Object(opts);
        let pose = Pose::of(&opts);
        if !pose.fits(g.w, g.h) { return; }
        it["opts"] = opts;
        let l = pose.lay(g.w, g.h);
        let (x, y) = ((c.0 - l.mid.0).clamp(0.0, (sw - l.bw).max(0.0)), (c.1 - l.mid.1).clamp(0.0, (sh - l.bh).max(0.0)));
        it["x"] = (x / sw).into(); it["y"] = (y / sh).into();
        Self::fit_here(it, &g, sh);
        self.touch(i);
    }

    // ── a widget's settings ──

    pub fn options(&self, i: usize) -> Vec<Opt> {
        if let Some(g) = self.group(i) { return self.part_options(g); }
        if let Some(v) = self.build_options(i) { return v; }
        let Some(it) = self.items.get(i) else { return Vec::new() };
        let mut v = wspec::options_for(it["type"].as_str().unwrap_or(""), it["face"].as_str().unwrap_or(""), &it["opts"]);
        // (the compositor frosts as much as it frosts: no strength of its own per widget here)
        v.retain(|o| o.key != "blurStrength");
        v
    }
    /// a setting's value now (its own, the shell's for a "store:" one, else what it starts as)
    pub fn value(&self, i: usize, o: &Opt) -> Value {
        if o.key == "size" { if let Some(g) = self.part(i) { return json!((self.places[g].k as f64 * 100.0).round()); } }
        // (the Apps widget's list: its own, else the dock's it starts from)
        if o.ctl == Ctl::Apps { return Value::Array(self.items.get(i).map(|it| crate::wapps::chosen_raw(&it["opts"])).unwrap_or_default()); }
        let own = match o.key.strip_prefix("store:") { None if self.build_value(i, &o.key).is_some() => self.build_value(i, &o.key).unwrap_or(Value::Null), Some(k) => crate::settings::get(k), None => self.items.get(i).map(|it| it["opts"][&o.key].clone()).unwrap_or(Value::Null) };
        if !own.is_null() { return own; }
        match &o.ctl {
            Ctl::Toggle(d) => json!(d), Ctl::Slider { def, .. } => json!(def), Ctl::Dropdown(d, _) | Ctl::Choice(d, _) => json!(d), Ctl::Text(d) => json!(d),
            _ => json!(""),
        }
    }
    pub fn set_opt(&mut self, i: usize, key: &str, v: Value) {
        if self.part(i).is_some() {
            if key == "size" { self.part_size(i, v.as_f64().unwrap_or(100.0)); } else if let Some(k) = key.strip_prefix("store:") { crate::settings::write(k, v); self.due = true; }
            return;
        }
        if let Some(k) = key.strip_prefix("store:") {
            // (numbers kept as numbers: the goal's minutes, cava's)
            let v = match v.as_str() { Some(s) if k != "cava.source" && !k.ends_with(".user") && !k.ends_with("method") && !k.ends_with("channels") && !k.ends_with("monoOption") => number(s).unwrap_or(v), _ => v };
            // (how it was, for Undo)
            if self.stored.insert(k.to_string()) {
                let was = crate::settings::get(k);
                for s in self.mark.iter_mut().chain(self.undo.iter_mut()).chain(self.redo.iter_mut()) { s.store.insert(k.to_string(), was.clone()); }
            }
            crate::settings::write(k, v);
            self.touch(i);
            return;
        }
        if self.build_set(i, key, &v) { return; }
        if key == "rotation" { self.angle_to(i, v.as_f64().unwrap_or(0.0) as f32, None); return; }
        if matches!(key, "tiltX" | "tiltY") { let n = v.as_f64().unwrap_or(0.0); self.lie(i, None, |m| { if n == 0.0 { m.remove(key); } else { m.insert(key.into(), v); } }); return; }
        let Some(it) = self.items.get_mut(i) else { return };
        if !it["opts"].is_object() { it["opts"] = json!({}); }
        // ("": the setting taken out, the widget's own again)
        // (a Terminal's command typed here: it may run)
        if it["type"] == crate::wterm::KIND && key == "command" { crate::wterm::allow(v.as_str().unwrap_or("")); }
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
        let own = crate::ownlib::opts(face);
        it["face"] = if own.is_some() { "empty" } else { face }.into(); it["w"] = (w as u32).into(); it["h"] = (h as u32).into(); it["dh"] = sh.into();
        if let Some(o) = own { it["opts"] = o; }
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
            DropWhat::Start => wspec::faces(crate::wcustom::KIND).into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            DropWhat::Menu(i) => self.menu_rows(*i).into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            DropWhat::Style => wspec::STYLES.iter().map(|s| (s.0.to_string(), s.1.to_string())).collect(),
            DropWhat::Grid => [20, 30, 40, 60, 80].iter().map(|g| (g.to_string(), format!("{g} px"))).collect(),
            DropWhat::Opt(k) => {
                let (k, i) = (*k, self.selected.unwrap_or(usize::MAX));
                match self.options(i).get(k).map(|o| o.ctl.clone()) {
                    Some(Ctl::Dropdown(_, l)) => l,
                    Some(Ctl::Icon) => { let mut l = vec![(String::new(), "No icon".to_string())]; if self.piece().is_some_and(|p| p.1["t"] != "button") { l.clear(); } l.push(("play".into(), "Play or pause".into())); l.extend(crate::glyphs::names().iter().cloned()); l }
                    Some(Ctl::App) => self.app_list().iter().map(|e| (e.id.clone(), e.name.clone())).collect(),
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
            let top = crate::deskicons::user_dir("PICTURES", "Pictures");
            for sub in scan(&top, true, &mut found) { scan(&sub, false, &mut found); }
            found.sort_by(|a, b| b.0.cmp(&a.0));
            found.into_iter().take(12).map(|f| f.1).collect()
        })
    }

    // ── adding, presets, reset ──

    /// the kinds with a look of the style picked
    fn kinds(&self) -> Vec<&'static wspec::Kind> {
        wspec::kinds(self.lock).into_iter().filter(|k| self.style == "all" || k.faces.iter().any(|f| wspec::in_style(self.style, f.id) && crate::widgets::drawn(k.id, f.id))).collect()
    }
    /// the look a card shows and puts down: the style's own, or the kind's first
    pub fn card_face(&self, kind: &str) -> &'static str {
        if !matches!(self.style, "" | "all") { return wspec::face_id(kind, self.style); }
        // (your own: the one saved last)
        if kind == crate::wcustom::KIND { crate::ownlib::first().unwrap_or("") } else { "" }
    }
    /// the cards and looks kept to a style: dealt again, the raised one still up if it's there
    pub fn style_to(&mut self, style: &str) {
        let Some(s) = wspec::STYLES.iter().find(|s| s.0 == style) else { return };
        if s.0 == self.style { return; }
        self.style = s.0;
        if !self.cats().contains(&self.cat) { self.cat = 0; }
        let was = self.picked;
        self.deal_again();
        if let Some(j) = was.and_then(|w| self.cards().iter().position(|k| k.id == w)) {
            let (w, h) = self.size_of(&self.focused.clone());
            if self.cards().len() > crate::widpaint::Room::of(w, h).seats { self.hand = j as i32; }
            self.picked = was;
        }
    }
    /// the kinds the add strip shows now
    pub fn cards(&self) -> Vec<&'static wspec::Kind> {
        let (_, _, only) = wspec::CATEGORIES[self.cat.min(wspec::CATEGORIES.len() - 1)];
        let q = self.find.to_lowercase();
        self.kinds().into_iter().filter(|k| if q.is_empty() { only.is_empty() || only.contains(&k.id) } else { k.name.to_lowercase().contains(&q) || crate::i18n::tr(k.name).to_lowercase().contains(&q) }).collect()
    }
    /// other cards in the hand: the first one raised
    pub fn deal_again(&mut self) {
        self.deal += 1; self.hand = 0; self.look_page = 0; self.over_at = None;
        // (more than fit: they go round, the first in the middle; else the middle one)
        let cards = self.cards();
        let (w, h) = self.size_of(&self.focused.clone());
        let round = cards.len() > crate::widpaint::Room::of(w, h).seats;
        self.picked = cards.get(if round { 0 } else { cards.len().saturating_sub(1) / 2 }).map(|k| k.id);
    }
    /// the wall opened or left
    pub fn step(&mut self, back: bool) {
        if self.adding == back { return; }
        self.adding = back; self.presets_open = false; self.drop = None; self.field = None; self.cpick = None; self.land = None;
        self.guides.clear(); self.measures.clear();
        if back { self.find.clear(); self.deal_again(); }
    }
    /// a look on the wall that's one you saved
    pub fn saved_pin(&self, j: usize) -> Option<&'static str> {
        if self.picked != Some(crate::wcustom::KIND) { return None; }
        crate::widpaint::looks(crate::wcustom::KIND, self.style).get(j).map(|f| f.0).filter(|f| crate::ownlib::is(f))
    }
    /// a widget that came from a file: onto the workbench if that's where you are, else there to add
    pub fn own_in(&mut self, id: &'static str) {
        if self.building() {
            self.build_close();
            let s = self.focused.clone();
            self.add(crate::wcustom::KIND, id, &s, None);
            if let Some(i) = self.selected { self.build_open(i); }
            return;
        }
        self.step(true);
        if !matches!(self.style, "" | "all") { self.style_to(""); }
        self.cat = wspec::CATEGORIES.iter().position(|c| c.0 == "own").unwrap_or(0);
        self.find.clear();
        self.deal_again();
    }
    /// a card raised by its place in the hand
    pub fn raise(&mut self, j: usize) {
        if let Some(k) = self.cards().get(j) { if self.picked != Some(k.id) { self.picked = Some(k.id); self.look_page = 0; self.rose_at = Some(self.ptr.0); } }
    }
    /// a free place for one of this size, nearest the middle (none: the middle)
    pub fn free_place(&self, screen: &str, w: f32, h: f32) -> (f32, f32) {
        let (sw, sh) = self.size_of(screen);
        let (mx, my) = ((sw - w) / 2.0, (sh - h) / 2.0);
        let taken = self.others(screen, None, true);
        let mut best: Option<(f32, f32, f32)> = None;
        let (mut y, step) = (40.0, 20.0);
        while y + h <= sh - 40.0 {
            let mut x = 40.0;
            while x + w <= sw - 40.0 {
                let far = (x - mx).hypot(y - my);
                if best.is_none_or(|b| far < b.2) && taken.iter().all(|o| x + w + 16.0 <= o[0] || x >= o[2] + 16.0 || y + h + 16.0 <= o[1] || y >= o[3] + 16.0) { best = Some((x, y, far)); }
                x += step;
            }
            y += step;
        }
        best.map_or((mx.max(0.0), my.max(0.0)), |b| (b.0, b.1))
    }
    /// the categories that have something in them
    pub fn cats(&self) -> Vec<usize> {
        let kinds = self.kinds();
        (0..wspec::CATEGORIES.len()).filter(|c| { let only = wspec::CATEGORIES[*c].2; only.is_empty() || kinds.iter().any(|k| only.contains(&k.id)) }).collect()
    }
    pub fn presets(&self) -> Vec<usize> {
        // (a design: its parts, to take away and put back)
        if self.design.is_some() { return self.parts().iter().enumerate().filter(|(_, g)| !g.0.stays).map(|(i, _)| i).collect(); }
        (0..wspec::PRESETS.len()).filter(|p| wspec::preset_ready(wspec::PRESETS[*p].3) && wspec::PRESETS[*p].3.iter().all(|w| !self.lock || crate::widgets::on_lock(w.0))).collect()
    }
    /// a new widget on a screen, its top-left at (x, y) there (None: a free place near the middle)
    pub fn add(&mut self, kind: &str, face: &str, screen: &str, at: Option<(f32, f32)>) {
        let (sw, sh) = self.size_of(screen);
        let face = wspec::face_id(kind, face);
        let (w, h) = wspec::default_size(kind, face);
        let own = crate::ownlib::opts(face);
        let face = if own.is_some() { "empty" } else { face };
        let (x, y) = at.unwrap_or_else(|| self.free_place(screen, w, h));
        self.items.push(json!({ "id": new_id(kind, self.items.len()), "type": kind, "face": face, "x": (x.clamp(0.0, (sw - w).max(0.0)) / sw), "y": (y.clamp(0.0, (sh - h).max(0.0)) / sh), "w": w as u32, "h": h as u32, "screen": screen, "dh": sh }));
        // (a saved one of your own: a copy, all of it)
        if let (Some(o), Some(it)) = (own, self.items.last_mut()) { it["opts"] = o; }
        if self.design.is_some() { if let Some(it) = self.items.last_mut() { it[ON] = json!(true); } }
        self.cache.push(None);
        self.selected = Some(self.items.len() - 1);
        self.changed = true;
    }
    /// the widget held goes to the list's end: over the others; where it is in the list now
    fn to_front(&mut self, i: usize, dx: f32, dy: f32) -> usize {
        let last = self.items.len() - 1;
        if i == last { return i; }
        let it = self.items.remove(i); self.items.push(it);
        if i < self.cache.len() { let c = self.cache.remove(i); self.cache.push(c); }
        self.selected = Some(last); self.hover = None;
        self.drag = Some(Drag::Move { i: last, dx, dy });
        last
    }
    pub fn remove(&mut self, i: usize) {
        // (one still held by the pointer: let go of first. What came after it in the list was dragged on, or nothing
        // was, and the shell ended)
        self.drag = None; self.lifted = false; self.guides.clear(); self.measures.clear();
        if let Some(g) = self.part(i) { self.part_show(g, false); return; }
        if i < self.items.len() { self.items.remove(i); self.cache.remove(i); self.selected = None; self.drop = None; self.field = None; self.changed = true; }
    }
    /// what a right click on a widget offers here: a row's icon (what it does goes by it) and its name
    fn menu_rows(&self, i: usize) -> Vec<(&'static str, &'static str)> {
        if i >= self.items.len() { return Vec::new(); }
        // (a part of the lock screen's design: there's one of it, and what holds the password stays)
        if self.part(i).is_some() { return if self.group(i).is_some_and(|g| g.stays) { Vec::new() } else { vec![(M_GONE, "Remove this widget")] }; }
        let mut v = vec![(M_TWIN, "Duplicate")];
        // (only where there's one under it in the order)
        let screen = self.screen_of(i);
        if (0..i).any(|j| self.part(j).is_none() && self.shown(&self.items[j]) && (self.mirror || self.screen_of(j) == screen)) { v.push((M_BACK, "Put behind the others")); }
        v.push((M_GONE, "Remove this widget"));
        v
    }
    /// a right click: the widget under it chosen, and its menu at the pointer; anywhere else an open one shuts
    pub fn menu_at(&mut self, screen: &str, zone: Option<Zone>, x: f32, y: f32) {
        if self.drag.is_some() || self.adding || self.build.is_some() { return; }
        if self.field.is_some() { self.field_accept(); }
        self.cpick = None; self.drop = None;
        let Some(Hit::Item(i) | Hit::Edge(i, _) | Hit::Twist(i)) = zone.map(|z| z.hit) else { return };
        self.taken_on(i, screen);
        if self.menu_rows(i).is_empty() { return; }
        if self.selected != Some(i) { self.opt_scroll = 0.0; }
        self.selected = Some(i);
        // (the next left click is a first one, not this widget's second)
        self.last_press = None;
        self.drop = Some(DropList { what: DropWhat::Menu(i), at: [x, y, 0.0, 0.0], screen: screen.into(), scroll: 0.0, filter: String::new() });
    }
    /// behind all the others: first in the list
    fn to_back(&mut self, i: usize) {
        if i >= self.items.len() || self.part(i).is_some() { return; }
        let (it, pic) = (self.items.remove(i), self.cache.remove(i));
        self.items.insert(0, it); self.cache.insert(0, pic);
        self.selected = Some(0); self.changed = true;
    }
    /// a second one of a widget (the bar's button, Ctrl+D): all of it as the first has it, its look,
    /// size, turn and settings, a little down and right of it (up or left where the screen ends), and chosen
    pub fn twin(&mut self, i: usize) {
        if self.part(i).is_some() { return; }
        let Some(mut it) = self.items.get(i).cloned() else { return };
        self.drag = None; self.lifted = false; self.guides.clear(); self.measures.clear();
        let screen = self.screen_of(i);
        let (sw, sh) = self.size_of(&screen);
        let g = geo(&it, sw, sh);
        let (x, y) = twin_place(&g, sw, sh, &self.others(&screen, None, false));
        it["x"] = (x / sw).into(); it["y"] = (y / sh).into(); it["screen"] = screen.into();
        let kind = it["type"].as_str().unwrap_or("").to_string();
        let mut n = self.items.len();
        let id = loop { let id = new_id(&kind, n); if !self.items.iter().any(|o| o["id"].as_str() == Some(id.as_str())) { break id; } n += 1; };
        it["id"] = id.into();
        self.items.push(it);
        self.cache.push(None);
        self.selected = Some(self.items.len() - 1);
        self.drop = None; self.field = None; self.changed = true;
    }
    /// one that's on every screen, taken hold of on this one: what's done with it is done here
    /// (its bar of buttons and its settings too)
    fn taken_on(&mut self, i: usize, screen: &str) {
        if self.mirror && self.part(i).is_none() { if let Some(it) = self.items.get_mut(i) { if it["screen"].as_str() != Some(screen) { it["screen"] = screen.into(); } } }
    }
    // (A disconnected output's widgets are shown on the first screen.)
    fn clear_screen(&mut self, screen: &str) {
        self.items = self.items.iter().enumerate()
            .filter(|(i, it)| self.screen_of(*i) != screen && !(self.mirror && it["type"] != LOCK_PART))
            .map(|(_, it)| it.clone()).collect();
    }
    /// a ready-made arrangement in place of this screen's widgets
    fn apply_preset(&mut self, p: usize, screen: &str) {
        if self.design.is_some() { let on = self.parts().get(p).is_some_and(|g| g.1); self.part_show(p, !on); return; }
        let Some((_, _, _, list)) = wspec::PRESETS.get(p) else { return };
        let sh = self.size_of(screen).1;
        self.clear_screen(screen);
        for (n, (t, f, x, y, w, h)) in list.iter().enumerate() { self.items.push(json!({ "id": new_id(t, n), "type": t, "face": f, "x": x, "y": y, "w": w, "h": h, "screen": screen, "dh": sh })); }
        self.cache = (0..self.items.len()).map(|_| None).collect();
        self.selected = None; self.changed = true;
    }
    /// this screen back to what a new install has there
    fn reset(&mut self, screen: &str) {
        // (a design: every part back where it was drawn, all of them there; what was added on this screen gone)
        if let Some(d) = self.design {
            self.places = crate::lockdesign::HOME;
            for g in crate::lockdesign::groups(d) { self.words(g.needs, true); self.words(g.more, true); }
            self.items = self.items.iter().enumerate().filter(|(i, it)| it[ON].is_null() || self.screen_of(*i) != screen && !self.mirror).map(|(_, it)| it.clone()).collect();
            self.cache = (0..self.items.len()).map(|_| None).collect();
            self.selected = None; self.changed = true; self.due = true;
            return;
        }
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
        if self.lock { if self.pw_at.is_some() { if self.pw_on(screen).is_some() { self.pw_put(screen, 0.5, 0.86); } } else { self.pw = Some((String::new(), 0.5, 0.86)); } }
        self.cache = (0..self.items.len()).map(|_| None).collect();
        self.selected = None; self.changed = true;
    }

    // ── the pointer ──

    pub fn press(&mut self, screen: &str, zone: Option<Zone>, x: f32, y: f32) -> Act {
        // (what was being typed is a change of its own, taken before the press does anything: it was one
        // with whatever came next, and the Undo arrow took back the one before it as well)
        if self.field.is_some() && !matches!(zone.as_ref().map(|z| z.hit), Some(Hit::Field(_) | Hit::Cp(4))) { self.field_accept(); self.mark_all_done(); }
        if let Some(Hit::Item(i) | Hit::Edge(i, _) | Hit::Twist(i)) = zone.as_ref().map(|z| z.hit) { self.taken_on(i, screen); }
        self.mark_all(); self.mark();
        let a = self.press_on(screen, zone, x, y);
        self.ask.take().map_or(a, Act::Own)
    }
    fn press_on(&mut self, screen: &str, zone: Option<Zone>, x: f32, y: f32) -> Act {
        let hit = zone.map(|z| z.hit);
        if told() { eprintln!("wedit press {hit:?} at {x:.0} {y:.0}, hover {:?}", self.hover); }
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
        if !matches!(hit, Some(Hit::PinDel(_))) { self.gone_armed = None; }
        if hit == Some(Hit::OptBar) { self.bar_press(false, y); return Act::None; }
        // (your own widget twice: onto the workbench)
        if let (true, Some(Hit::Item(i))) = (double, hit) { if self.items[i]["type"] == crate::wcustom::KIND { self.build_open(i); return Act::None; } }
        if self.build_press(hit, zone, screen, x, y, double) { return Act::None; }
        let (sw, sh) = self.size_of(screen);
        match hit {
            Some(Hit::Item(i)) => {
                let g = geo(&self.items[i], sw, sh);
                if self.selected != Some(i) { self.opt_scroll = 0.0; }
                self.selected = Some(i);
                self.lifted = false;
                self.drag = Some(Drag::Move { i, dx: x - g.x, dy: y - g.y });
            }
            Some(Hit::Edge(i, edges)) => {
                let g = geo(&self.items[i], sw, sh);
                // (on the wall: of the one on the small screen, in the desktop's measure)
                let (x, y) = if self.adding { crate::widpaint::Room::of(sw, sh).desk(x, y) } else { (x, y) };
                self.selected = Some(i);
                if self.shaping(i) { self.drag = Some(Drag::Shape { i, edges, x0: x, y0: y, was: g.pose.corners, c: g.mid() }); return Act::None; }
                let (fx, fy) = (if edges & 4 != 0 { 0.0 } else if edges & 1 != 0 { 1.0 } else { 0.5 }, if edges & 8 != 0 { 0.0 } else if edges & 2 != 0 { 1.0 } else { 0.5 });
                let at = g.pose.lay(g.w, g.h).at(g.w, g.h, fx, fy);
                self.drag = Some(Drag::Resize { i, edges, x0: x, y0: y, b0: [g.x, g.y, g.x + g.bw, g.y + g.bh], w0: g.w, h0: g.h, t0: g.turn(), pin: (g.x + at.0, g.y + at.1) });
            }
            Some(Hit::Twist(i)) => {
                if double { self.angle_to(i, 0.0, None); }
                else { let g = geo(&self.items[i], sw, sh); let (cx, cy) = g.mid(); self.selected = Some(i); self.drag = Some(Drag::Twist { i, cx, cy }); }
            }
            Some(Hit::Password) => {
                if double { if self.pw_at.is_some() { self.pw_put(screen, 0.5, 0.86); } else { self.pw = Some((self.pw.as_ref().map(|p| p.0.clone()).unwrap_or_default(), 0.5, 0.86)); self.changed = true; } }
                else if let Some((fx, fy)) = self.pw_on(screen) { self.pw_from = screen.to_string(); self.drag = Some(Drag::Password(x - fx * sw, y - fy * sh)); self.selected = None; }
            }
            Some(Hit::Bar) | Some(Hit::Panel) | Some(Hit::Tool) | Some(Hit::Strip) | Some(Hit::DropList) | Some(Hit::DropItem(_)) | Some(Hit::DropBar) | Some(Hit::OptBar) => {}
            Some(Hit::Look(i)) => { if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Look(i), at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); self.drop_at_current(); } }
            Some(Hit::Picture(i)) => { if let Some(it) = self.items.get(i) { return Act::Pick(it["id"].as_str().unwrap_or("").into(), "imagePath".into()); } }
            // (a part of the design: back where it was drawn, at its own size)
            Some(Hit::Turn(i)) if self.part(i).is_some() => { if let Some(g) = self.part(i) { self.places[g] = Put::HOME; self.due = true; self.changed = true; } }
            Some(Hit::Turn(i)) => { let a = wspec::rot(&self.items[i]["opts"]); self.angle_to(i, (a / 90.0).round() * 90.0 + 90.0, None); }
            Some(Hit::Shape(i)) => { self.shape = if self.shaping(i) { None } else { self.items.get(i).and_then(|it| it["id"].as_str()).map(str::to_string) }; self.settled += 1; }
            Some(Hit::Tune) => { self.opts_open = !self.opts_open; self.opt_scroll = 0.0; }
            Some(Hit::Remove(i)) => self.remove(i),
            Some(Hit::Twin(i)) => self.twin(i),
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
            // (the workbench's own: above)
            Some(Hit::Go(_) | Hit::Scrim | Hit::Bench | Hit::Piece(_) | Hit::PieceEdge(..) | Hit::Pieces | Hit::AddPiece(_) | Hit::Row(_) | Hit::RowEye(_) | Hit::RowUp(_) | Hit::RowDown(_) | Hit::Dup | Hit::DelPiece | Hit::Start | Hit::BuildDone | Hit::Save | Hit::Import | Hit::Give | Hit::Export(_)) => {}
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
            Some(Hit::Add) => { let on = !self.adding; self.step(on); }
            Some(Hit::Presets) => { let on = !self.presets_open; self.step(false); self.presets_open = on; }
            Some(Hit::Grid) => { let on = self.snap(); crate::settings::write("widgets.snap", json!(!on)); }
            Some(Hit::Style) => { if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Style, at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); self.drop_at_current(); } }
            Some(Hit::GridSize) => { if let Some(z) = zone { self.drop = Some(DropList { what: DropWhat::Grid, at: z.r, screen: screen.into(), scroll: 0.0, filter: String::new() }); self.drop_at_current(); } }
            Some(Hit::Undo) => self.step_back(true),
            Some(Hit::Redo) => self.step_back(false),
            Some(Hit::Distances) => { let on = self.distances(); crate::settings::write("widgets.distances", json!(!on)); }
            Some(Hit::Reset) => {
                if self.reset_armed.is_some_and(|t| t.elapsed().as_secs() < 4) { let s = self.focused.clone(); self.reset(&s); self.reset_armed = None; }
                else { self.reset_armed = Some(Instant::now()); }
            }
            Some(Hit::Done) => return Act::Close,
            Some(Hit::Cat(c)) => { self.cat = c; self.find.clear(); self.deal_again(); }
            Some(Hit::Card(j)) => { self.raise(j); if let Some(k) = self.cards().get(j) { self.drag = Some(Drag::Card { kind: k.id, face: self.card_face(k.id), pin: false, sx: x, sy: y, out: false, x, y }); } }
            Some(Hit::Pin(j)) => { if let Some(kind) = self.picked { if let Some((face, _)) = crate::widpaint::looks(kind, self.style).get(j).copied() { self.drag = Some(Drag::Card { kind, face, pin: true, sx: x, sy: y, out: false, x, y }); } } }
            Some(Hit::PinOut(j)) => self.ask = self.saved_pin(j).and_then(crate::ownlib::item).map(crate::ownlib::Ask::Out),
            // (asked once: there's no getting it back)
            Some(Hit::PinDel(j)) => if let Some(id) = self.saved_pin(j) {
                if self.gone_armed.as_ref().is_some_and(|a| a.0 == id && a.1.elapsed().as_secs() < 4) { crate::ownlib::remove(id); self.gone_armed = None; self.hover = None; } else { self.gone_armed = Some((id, Instant::now())); }
            },
            Some(Hit::Mini(i)) => {
                if i >= self.items.len() { return Act::None; }
                let g = geo(&self.items[i], sw, sh);
                let (x, y) = crate::widpaint::Room::of(sw, sh).desk(x, y);
                self.selected = Some(i); self.lifted = false; self.opt_scroll = 0.0;
                self.drag = Some(Drag::Move { i, dx: x - g.x, dy: y - g.y });
            }
            Some(Hit::Small) => { self.selected = None; self.down_at = Some((x, y)); }
            Some(Hit::Deck) => { let n = crate::widpaint::Room::of(sw, sh).seats as i32; self.hand += n; self.raise_middle(); }
            Some(Hit::Page(on)) => self.look_page = if on { self.look_page + 1 } else { self.look_page.saturating_sub(1) },
            Some(Hit::Wall) => {}
            Some(Hit::Preset(p)) => { let s = self.focused.clone(); self.apply_preset(p, &s); self.presets_open = self.design.is_some(); }
            // (a press on nothing: nothing chosen, the strips away)
            None => { self.selected = None; self.step(false); self.presets_open = false; }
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
            DropWhat::Style => self.style.to_string(),
            DropWhat::Start | DropWhat::Menu(_) => return,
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
    /// the open list is of the shell's icons: each is drawn before its name
    pub fn drop_icons(&self) -> bool { self.drop.as_ref().is_some_and(|d| matches!(d.what, DropWhat::Menu(_))) || matches!(self.drop.as_ref().map(|d| &d.what), Some(DropWhat::Opt(k)) if self.selected.is_some_and(|i| self.options(i).get(*k).is_some_and(|o| o.ctl == Ctl::Icon))) }
    /// a key held does its thing again and again: letters where they're typed, else the arrows and
    /// undo. Never what takes a widget or a piece away
    pub fn held(&self, sym: Key, text: bool) -> bool {
        let typing = self.field.is_some() || self.drop.is_some() || self.adding;
        match sym { Key::Left | Key::Right | Key::Up | Key::Down | Key::Undo | Key::Redo => true, Key::Back => typing, Key::Other => typing && text, _ => false }
    }
    pub fn drop_rh(&self) -> f32 { if self.drop_fonts() { 44.0 } else { 34.0 } }
    pub fn drop_most(&self) -> usize { if self.drop_fonts() { 11 } else { 9 } }
    fn drop_pick(&mut self, j: usize) {
        let items = self.drop_items();
        let Some(d) = self.drop.take() else { return };
        let Some((v, _)) = items.get(j) else { return };
        match d.what {
            DropWhat::Look(i) => self.set_face(i, v),
            DropWhat::Start => self.build_start(v),
            DropWhat::Menu(i) => match v.as_str() { M_TWIN => self.twin(i), M_BACK => self.to_back(i), M_GONE => self.remove(i), _ => {} },
            DropWhat::Style => { crate::settings::write("widgets.addStyle", json!(v)); self.style_to(v); }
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
        if self.down_at.is_some_and(|d| (x - d.0).hypot(y - d.1) > 8.0) { self.down_at = None; }
        let (sw, sh) = self.size_of(screen);
        let free = self.ctrl;
        if let Some(Drag::Bar { list, y0, s0, k }) = self.drag {
            let v = s0 + (y - y0) * k;
            if list { let room = self.drop_room.max(0.0); if let Some(d) = &mut self.drop { d.scroll = v.clamp(0.0, room); } } else { self.opt_scroll = v.clamp(0.0, self.opt_room.max(0.0)); }
            return;
        }
        if self.build_motion(screen, x, y) { return; }
        // (on the wall the desktop is the small screen: the pointer in its measure)
        let (x, y) = if self.adding && matches!(self.drag, Some(Drag::Move { .. } | Drag::Resize { .. } | Drag::Twist { .. } | Drag::Shape { .. })) { crate::widpaint::Room::of(sw, sh).desk(x, y) } else { (x, y) };
        match self.drag {
            // (a part of the design is on every screen: it stays on the one it's held on)
            Some(Drag::Move { i, .. }) if self.part(i).is_some() && self.screen_of(i) != screen => { self.guides.clear(); self.measures.clear(); }
            Some(Drag::Move { i, dx, dy }) => {
                let Some(it) = self.items.get(i) else { return };
                let g = geo(it, sw, sh);
                let (nx, ny) = self.place(screen, Some(i), true, g.bw, g.bh, x - dx, y - dy, free);
                // (moved: over the others, and kept so: they're stacked in the list's order. Only the
                // screen showed it on top, and after a reload or with the theme put on again it was
                // back where it had been added. A press alone, for its settings, leaves the order)
                let far = (nx - g.x).abs() >= 1.0 || (ny - g.y).abs() >= 1.0 || self.screen_of(i) != screen;
                let i = if far && !self.lifted { self.lifted = true; if self.part(i).is_some() { i } else { self.to_front(i, dx, dy) } } else { i };
                let it = &mut self.items[i];
                // (onto this screen: dragged across, it's this screen's now)
                it["screen"] = screen.into();
                it["x"] = (nx / sw).into(); it["y"] = (ny / sh).into();
                Self::fit_here(it, &g, sh);
                self.changed = true;
                if self.part(i).is_some() { self.wish(i); }
            }
            Some(Drag::Resize { i, edges, x0, y0, b0, w0, h0, t0, pin }) => {
                let Some(it) = self.items.get(i) else { return };
                let pose = Pose::of(&it["opts"]);
                let (kind, face) = (it["type"].as_str().unwrap_or("").to_string(), it["face"].as_str().unwrap_or("").to_string());
                let (w, h, bx, by);
                if pose.flat() {
                    let b = self.resize_box(screen, i, b0, edges, x - x0, y - y0, free);
                    (w, h, bx, by) = (b[2] - b[0], b[3] - b[1], b[0], b[1]);
                } else {
                    // (turned or in 3D: the handle moves the widget's own sides, the opposite side stays put on screen)
                    let on = |x: f32, y: f32| t0.map_or((x, y), |t| t.from(x, y));
                    let (to, fro) = (on(x, y), on(x0, y0));
                    let (du, dv) = ((to.0 - fro.0).clamp(-sw, sw), (to.1 - fro.1).clamp(-sh, sh));
                    let nw = w0 + if edges & 4 != 0 { du } else { 0.0 } - if edges & 1 != 0 { du } else { 0.0 };
                    let nh = h0 + if edges & 8 != 0 { dv } else { 0.0 } - if edges & 2 != 0 { dv } else { 0.0 };
                    (w, h) = wspec::clamp(&kind, &face, nw.max(1.0), nh.max(1.0));
                    if !pose.fits(w, h) { return; }
                    let l = pose.lay(w, h);
                    let (fx, fy) = (if edges & 4 != 0 { 0.0 } else if edges & 1 != 0 { 1.0 } else { 0.5 }, if edges & 8 != 0 { 0.0 } else if edges & 2 != 0 { 1.0 } else { 0.5 });
                    let at = l.at(w, h, fx, fy);
                    (bx, by) = ((pin.0 - at.0).clamp(0.0, (sw - l.bw).max(0.0)), (pin.1 - at.1).clamp(0.0, (sh - l.bh).max(0.0)));
                    self.guides.clear(); self.measures.clear();
                }
                let it = &mut self.items[i];
                it["w"] = (w.round() as u32).into(); it["h"] = (h.round() as u32).into(); it["dh"] = sh.into();
                it["x"] = (bx / sw).into(); it["y"] = (by / sh).into();
                self.touch(i);
                if self.part(i).is_some() { self.wish(i); }
            }
            Some(Drag::Shape { i, edges, x0, y0, was, c }) => {
                let Some(it) = self.items.get(i) else { return };
                let g = geo(it, sw, sh);
                let (sa, ca) = g.a.to_radians().sin_cos();
                let (dx, dy) = (x - x0, y - y0);
                let (du, dv) = (dx * ca + dy * sa, -dx * sa + dy * ca);
                let mut now = was;
                for (n, sides) in [3u8, 6, 12, 9].into_iter().enumerate() {
                    if edges & sides != edges { continue; }
                    for (k, d, size) in [(2 * n, du, g.w), (2 * n + 1, dv, g.h)] {
                        let v = was[k] * size + d;
                        // (near its own place it catches on it; Ctrl: freely)
                        now[k] = if v.abs() < 7.0 && !free { 0.0 } else { (v / size.max(1.0) * 1e4).round() / 1e4 };
                    }
                }
                self.lie(i, Some(c), |m| { if now.iter().all(|v| *v == 0.0) { m.remove("corners"); } else { m.insert("corners".into(), json!(now.map(|v| (v as f64 * 1e4).round() / 1e4))); } });
            }
            Some(Drag::Twist { i, cx, cy }) => {
                let Some(it) = self.items.get(i) else { return };
                let g = geo(it, sw, sh);
                // (the handle sits off the top-right corner: where it points when upright)
                let l = Pose { a: 0.0, ..g.pose }.lay(g.w, g.h);
                let base = (l.quad[1].1 - l.mid.1).atan2(l.quad[1].0 - l.mid.0).to_degrees();
                let mut a = wspec::norm_angle((y - cy).atan2(x - cx).to_degrees() - base);
                if !self.ctrl {
                    if self.shift { a = (a / 15.0).round() * 15.0; }
                    else { for q in [0.0f32, 90.0, 180.0, 270.0, 360.0] { if (a - q).abs() < 6.0 { a = q; } } }
                }
                self.angle_to(i, a, Some((cx, cy)));
            }
            // (a box on every screen, each its own place: this one stays on the screen it's on)
            Some(Drag::Password(..)) if self.pw_at.is_some() && screen != self.pw_from && self.pw.as_ref().is_some_and(|p| p.0.is_empty() || !self.screens.iter().any(|s| s.0 == p.0)) => {}
            Some(Drag::Password(dx, dy)) => {
                // (it catches on the same lines as the widgets do; dragged across, it's on this screen now)
                let (nx, ny) = self.place(screen, None, false, PW.0, PW.1, x - dx - PW.0 / 2.0, y - dy - PW.1 / 2.0, free);
                self.pw_put(screen, (nx + PW.0 / 2.0) / sw, (ny + PW.1 / 2.0) / sh);
            }
            Some(Drag::Slide { k, x0, len }) => self.slide_to(k, x0, len, x),
            Some(Drag::Pick(part)) => { if let Some(c) = &mut self.cpick { c.drag(part, x, y, self.cp_bounds); } self.cp_apply(); }
            Some(Drag::Card { kind, face, pin, sx, sy, out, .. }) => {
                let out = out || (x - sx).hypot(y - sy) > 8.0;
                let room = crate::widpaint::Room::of(sw, sh);
                let (w, h) = wspec::default_size(kind, wspec::face_id(kind, face));
                self.land = if out && room.holds(x, y) { let (dx, dy) = room.desk(x, y); Some(self.place(screen, None, true, w, h, dx - w / 2.0, dy - h / 2.0, free)) } else { self.guides.clear(); self.measures.clear(); None };
                self.drag = Some(Drag::Card { kind, face, pin, sx, sy, out, x, y });
            }
            None | Some(Drag::Bar { .. } | Drag::Piece { .. } | Drag::PieceSize { .. }) => {}
        }
    }

    /// let go
    pub fn release(&mut self, screen: &str) {
        // (the small screen clicked: up to it; a widget there missed by a little isn't that)
        if self.adding && self.drag.is_none() && self.down_at.take().is_some() { self.step(false); }
        if let Some(Drag::Card { kind, face, pin, out, x, y, .. }) = self.drag {
            // (a click: a free place near the middle; let go over the wall: back where it was)
            let at = self.land.take();
            if !out || at.is_some() {
                self.add(kind, face, screen, at);
                self.put = self.items.last().and_then(|it| it["id"].as_str()).map(|id| (id.to_string(), (x, y), pin));
            }
        }
        // (a widget on the small screen only clicked: up to it, its settings open)
        if self.adding && !self.lifted && matches!(self.drag, Some(Drag::Move { .. })) { let i = self.selected; self.step(false); self.selected = i; }
        // (a widget moved, sized or turned: every picture made again at what it is now, the scene whole)
        if matches!(self.drag, Some(Drag::Move { .. } | Drag::Resize { .. } | Drag::Twist { .. } | Drag::Shape { .. })) {
            for c in &mut self.cache { *c = None; }
            self.settled += 1;
        }
        self.drag = None;
        self.guides.clear(); self.measures.clear();
        if let Some(b) = &mut self.build { b.guides.clear(); }
        self.mark_done();
        self.mark_all_done();
    }

    /// the card in the middle of the hand raised (all the cards there at once: they stay, the next one's raised)
    pub fn raise_middle(&mut self) {
        let n = self.cards().len();
        self.over_at = None;
        if n > 0 { self.raise(self.hand.rem_euclid(n as i32) as usize); }
    }
    /// the wheel over something that scrolls
    pub fn wheel(&mut self, hit: Option<Hit>, dy: f32, notch: bool) -> bool {
        match hit {
            Some(Hit::DropItem(_)) | Some(Hit::DropList) | Some(Hit::DropBar) => { self.drop_scroll(dy, notch); true }
            Some(Hit::Pieces | Hit::AddPiece(_) | Hit::Row(_) | Hit::RowEye(_) | Hit::RowUp(_) | Hit::RowDown(_)) => { if let Some(b) = &mut self.build { b.scroll = (b.scroll + dy).clamp(0.0, b.room.max(0.0)); } true }
            Some(Hit::Cp(_)) => true,
            Some(Hit::OptBar) => { self.opt_scroll = glide_by(&mut self.opt_glide, self.opt_scroll, dy, notch, self.opt_room.max(0.0)); true }
            // (over a slider the options scroll: the wheel never changes a value)
            Some(Hit::Panel | Hit::Go(_) | Hit::Face(_) | Hit::Group(_) | Hit::Slide(_) | Hit::Less(_) | Hit::More(_) | Hit::Toggle(_) | Hit::Drop(_) | Hit::Choice(..) | Hit::Colour(..) | Hit::Field(_) | Hit::FileChoose(_) | Hit::FileClear(_) | Hit::Recent(..) | Hit::AppUp(..) | Hit::AppDel(..)) if self.drop.is_none() => {
                self.opt_scroll = glide_by(&mut self.opt_glide, self.opt_scroll, dy, notch, self.opt_room.max(0.0)); true
            }
            // (over a pinned look or the wall: the looks' pages; over the hand: its cards, one by one)
            _ if self.adding && self.drag.is_none() => {
                // (a wheel's notch: one card; a touchpad: one for each 60 px)
                self.wheel_left += if notch { 60.0 * dy.signum() } else { dy };
                let n = (self.wheel_left / 60.0).trunc() as i32;
                if n == 0 { return false; }
                self.wheel_left -= n as f32 * 60.0;
                match hit { Some(Hit::Pin(_) | Hit::Page(_)) => self.look_page = (self.look_page as i32 + n.signum()).max(0) as usize, _ => { self.hand += n; self.raise_middle(); } }
                true
            }
            _ => false,
        }
    }
    fn drop_scroll(&mut self, dy: f32, notch: bool) { let room = self.drop_room.max(0.0); if let Some(d) = &mut self.drop { d.scroll = glide_by(&mut self.drop_glide, d.scroll, dy, notch, room); } }
    /// the scrolled places a step on in their glides (each picture while one goes); true: one moved
    pub fn glide_step(&mut self) -> (bool, bool) {
        let step = |g: &mut (crate::draw::Glide, f32), at: &mut f32| -> bool {
            if g.1 != *at || *at == g.0.to { return false; }
            let v = g.0.now();
            *at = v; g.1 = v;
            true
        };
        let a = step(&mut self.opt_glide, &mut self.opt_scroll);
        let b = match &mut self.drop { Some(d) => step(&mut self.drop_glide, &mut d.scroll), None => false };
        (a, b)
    }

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
        // (undone while something's held or typed: that first)
        if self.drag.is_some() && self.build.is_some() { return Act::None; }
        // (held: part of what its first press did, one step to undo)
        if std::mem::take(&mut self.again) { return self.key_in(sym, text); }
        self.mark_all();
        self.mark();
        let a = self.key_in(sym, text);
        self.mark_done();
        self.mark_all_done();
        a
    }
    fn key_in(&mut self, sym: Key, text: Option<&str>) -> Act {
        // (the keys of a text: selected, copied, pasted, gone through as anywhere)
        let (raw, ctrl, shift) = (self.raw.take(), self.ctrl, self.shift);
        let write = |t: &mut String, max: usize| {
            use crate::Keysym as K;
            if raw.is_none() && sym == Key::Paste { crate::typed::paste_ask(); return crate::typed::Edit::Handled; }
            let k = raw.unwrap_or(match sym { Key::Back => K::BackSpace, Key::Delete => K::Delete, Key::Left => K::Left, Key::Right => K::Right, Key::Copy => K::c, _ => K::NoSymbol });
            crate::typed::edit(t, k, text, ctrl || sym == Key::Copy, shift, None, max)
        };
        if let Some(f) = &mut self.field {
            match sym {
                Key::Esc => self.field = None,
                Key::Enter => self.field_accept(),
                _ => { write(&mut f.buf, 2000); }
            }
            if let Some(i) = self.selected { self.touch(i); }
            return Act::None;
        }
        if self.cpick.is_some() && sym == Key::Esc { self.cpick = None; return Act::None; }
        // (a widget's menu: Esc shuts it, any other key shuts it and does what it does)
        if self.drop.as_ref().is_some_and(|d| matches!(d.what, DropWhat::Menu(_))) { self.drop = None; if sym == Key::Esc { return Act::None; } }
        if self.drop.is_some() {
            match sym {
                Key::Esc => self.drop = None,
                Key::Enter => self.drop_pick(0),
                Key::Up => { let r = self.drop_rh(); self.drop_scroll(-r, true) }
                Key::Down => { let r = self.drop_rh(); self.drop_scroll(r, true) }
                _ => { if let Some(d) = &mut self.drop { if write(&mut d.filter, 100) == crate::typed::Edit::Changed { d.scroll = 0.0; } } }
            }
            return Act::None;
        }
        if self.build_key(sym) { return Act::None; }
        // on the wall: the arrows go along the hand and the looks' pages, Enter puts the raised one
        // down, letters find one
        if self.adding && self.drag.is_none() {
            // (what's looked for, as any text; the plain arrows are the hand's, and Delete is the
            // small screen's once there's nothing after the caret)
            let paste = sym == Key::Paste || raw == Some(crate::Keysym::XF86_Paste);
            let own = match sym {
                Key::Esc | Key::Enter | Key::Up | Key::Down => false,
                Key::Left | Key::Right => shift,
                Key::Delete => crate::typed::selection(&self.find).is_some() || crate::typed::caret(&self.find) < self.find.chars().count(),
                _ => true,
            };
            if paste || own && !self.find.is_empty() {
                match write(&mut self.find, 60) {
                    crate::typed::Edit::Changed => { self.deal_again(); return Act::None; }
                    crate::typed::Edit::Handled => return Act::None,
                    crate::typed::Edit::None => {}
                }
            }
            match sym {
                Key::Undo => self.step_back(true),
                Key::Redo => self.step_back(false),
                Key::Esc => { if self.find.is_empty() { self.step(false); } else { self.find.clear(); self.deal_again(); } }
                Key::Left | Key::Right => {
                    let cards = self.cards();
                    if let Some(at) = self.picked.and_then(|p| cards.iter().position(|k| k.id == p)) {
                        let to = (at as i32 + if sym == Key::Left { -1 } else { 1 }).rem_euclid(cards.len() as i32);
                        // (the short way round)
                        let n = cards.len() as i32;
                        let d = (to - self.hand).rem_euclid(n);
                        self.hand += if d > n / 2 { d - n } else { d };
                        self.raise(to as usize); self.over_at = None;
                    }
                }
                Key::Up => self.look_page = self.look_page.saturating_sub(1),
                Key::Down => self.look_page += 1,
                Key::Enter => if let Some(kind) = self.picked { let s = self.focused.clone(); let (w, h) = self.size_of(&s); self.add(kind, self.card_face(kind), &s, None); self.put = self.items.last().and_then(|it| it["id"].as_str()).map(|id| (id.to_string(), (w / 2.0, h), false)); },
                // (the one on the small screen under the pointer, taken away)
                Key::Delete => if let Some(Hit::Mini(i) | Hit::Edge(i, _) | Hit::Twist(i) | Hit::Remove(i)) = self.hover { self.remove(i); self.hover = None; },
                Key::Other => if let Some(x) = text.map(|x| x.chars().filter(|c| !c.is_control()).collect::<String>()).filter(|x| !x.is_empty() && !self.ctrl) { if !(self.find.is_empty() && x == " ") { crate::typed::insert(&mut self.find, &x, 60); self.deal_again(); } },
                _ => {}
            }
            return Act::None;
        }
        match sym {
            Key::Esc => {
                if self.presets_open { self.presets_open = false; } else if self.selected.is_some_and(|i| self.shaping(i)) { self.shape = None; self.settled += 1; } else if self.selected.is_some() { self.selected = None; } else { return Act::Close; }
            }
            Key::Delete | Key::Back => { if let Some(i) = self.selected { self.remove(i); } }
            Key::Undo => self.step_back(true),
            Key::Redo => self.step_back(false),
            Key::Dup => { if let Some(i) = self.selected { self.twin(i); } }
            // (the arrows: the chosen one a pixel at a time, Shift ten)
            Key::Left | Key::Right | Key::Up | Key::Down => {
                if let Some(i) = self.selected {
                    let screen = self.screen_of(i);
                    let (sw, sh) = self.size_of(&screen);
                    let g = geo(&self.items[i], sw, sh);
                    let d = if self.shift { 10.0 } else { 1.0 };
                    // (what stands on the grid of dots: by a dot)
                    let d = if self.fixed(i) { d * crate::lockdesign::step(self.design, sw, sh, self.scales.get(&screen).copied().unwrap_or(1).max(1) as f32) } else { d };
                    let (dx, dy) = match sym { Key::Left => (-d, 0.0), Key::Right => (d, 0.0), Key::Up => (0.0, -d), _ => (0.0, d) };
                    let it = &mut self.items[i];
                    it["x"] = ((g.x + dx).clamp(0.0, (sw - g.bw).max(0.0)) / sw).into();
                    it["y"] = ((g.y + dy).clamp(0.0, (sh - g.bh).max(0.0)) / sh).into();
                    Self::fit_here(it, &g, sh);
                    self.changed = true;
                    if self.part(i).is_some() { self.wish(i); }
                }
            }
            _ => {}
        }
        Act::None
    }

    /// a picture chosen in the file dialog for an item's option
    pub fn picked(&mut self, item: &str, key: &str, path: &str) {
        let Some(i) = self.items.iter().position(|it| it["id"].as_str() == Some(item)) else { return };
        self.recent = None;
        // (the piece it was asked for on the workbench)
        self.mark_all();
        self.mark();
        let mine = self.build_set(i, key, &json!(path));
        self.mark_done();
        if mine { return; }
        if !self.items[i]["opts"].is_object() { self.items[i]["opts"] = json!({}); }
        self.items[i]["opts"][key] = json!(path);
        self.touch(i);
        self.mark_all_done();
    }

    /// a screen that went while its widgets were arranged: the bar of buttons goes to another
    pub fn screen_gone(&mut self, name: &str) {
        self.screens.retain(|s| s.0 != name);
        if self.focused == name { self.focused = self.first(); self.drag = None; self.hover = None; }
    }

    /// kept: the items as they are now
    pub fn save(&mut self) -> bool {
        // (what's still being typed too: shut with its key, the words were gone)
        self.field_accept();
        if !self.changed { return true; }
        let mut more = self.pw_kept();
        let saved = if let Some(d) = self.design {
            // (your own as they were, or as they're arranged over the design; those put on it by themselves)
            let mut rows = std::mem::take(&mut self.aside);
            let kept = rows.len();
            rows.extend(self.items.iter().filter(|it| it["type"] != LOCK_PART && it[ON].is_null()).cloned());
            let on: Vec<Value> = self.items.iter().filter(|it| !it[ON].is_null()).map(|it| { let mut it = it.clone(); if let Some(m) = it.as_object_mut() { m.remove(ON); } it }).collect();
            let word = crate::lockdesign::word(d);
            more.push((format!("lock.place.{word}"), crate::lockdesign::places_kept(d, &self.places)));
            more.push((format!("lock.designItems.{word}"), Value::Array(on)));
            let ok = crate::profiles::save_layout(&self.profile, true, &rows, &more);
            rows.truncate(kept);
            self.aside = rows;
            ok
        } else { crate::profiles::save_layout(&self.profile, self.lock, &self.items, &more) };
        self.changed = !saved;
        saved
    }
}

/// the keys the editor knows
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key { Esc, Enter, Back, Delete, Left, Right, Up, Down, Undo, Redo, Dup, Copy, Paste, Other }

#[cfg(test)]
mod edit_test {
    use super::*;

    /// the lock screen's widgets are on every screen unless each has its own: in the editor too, and
    /// the one pressed is then that screen's to change
    #[test]
    fn what_is_on_every_screen_is_in_the_editor_on_every_screen() {
        let mut e = Edit::new(vec![("A".into(), (1920.0, 1080.0)), ("B".into(), (1280.0, 800.0))], "A".into(), false);
        e.lock = true;
        e.items = vec![json!({ "id": "c", "type": "clock", "face": "lumen", "x": 0.3, "y": 0.2, "w": 200, "h": 200, "screen": "B" })];
        e.cache = vec![None];
        assert_eq!((e.on("A").len(), e.on("B").len()), (0, 1));
        e.mirror = true;
        assert_eq!((e.on("A").len(), e.on("B").len()), (1, 1));
        e.taken_on(0, "A");
        assert_eq!(e.screen_of(0), "A");
        e.clear_screen("B");
        assert!(e.items.is_empty());
    }

    /// a screen that goes takes only itself: the buttons and the keys are another's
    #[test]
    fn a_screen_that_goes() {
        let mut e = Edit::new(vec![("A".into(), (1920.0, 1080.0)), ("B".into(), (1280.0, 800.0))], "B".into(), false);
        e.screen_gone("B");
        assert!(e.focused == "A" && e.screens.len() == 1);
        e.screen_gone("A");
        assert!(e.screens.is_empty() && e.focused.is_empty());
    }

    /// what's typed is one change, what's pressed after it another
    #[test]
    fn a_word_typed_is_its_own_change() {
        let mut e = edit(vec![json!({ "id": "n", "type": "note", "face": "", "x": 0.1, "y": 0.1, "w": 300, "h": 160, "screen": "A", "opts": { "text": "a" } })]);
        e.selected = Some(0);
        e.mark_all();
        e.set_opt(0, "one", json!("1"));
        e.mark_all_done();
        assert_eq!(e.undo.len(), 1);
        e.press("A", None, 900.0, 900.0);
        e.release("A");
        e.step_back(true);
        assert!(e.items[0]["opts"]["one"].is_null() && e.items[0]["opts"]["text"] == "a", "{}", e.items[0]);
    }

    #[test]
    fn a_right_click_offers_a_copy() {
        let one = |id: &str, x: f32| json!({ "id": id, "type": "clock", "face": "", "x": x, "y": 0.1, "w": 300, "h": 160, "screen": "A" });
        let at = |hit| Some(Zone { r: [0.0; 4], turn: None, hit });
        let mut e = edit(vec![one("a", 0.1), one("b", 0.5)]);
        e.menu_at("A", at(Hit::Item(0)), 300.0, 200.0);
        assert_eq!(e.selected, Some(0));
        let names = |e: &mut Edit| e.drop_items().into_iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(names(&mut e), [M_TWIN, M_GONE], "nothing is under the first");
        e.press("A", at(Hit::DropItem(0)), 0.0, 0.0);
        assert!(e.drop.is_none() && e.items.len() == 3 && e.selected == Some(2));
        // (another one's menu over an open one; behind the others)
        e.menu_at("A", at(Hit::Item(0)), 0.0, 0.0);
        e.menu_at("A", at(Hit::Item(1)), 0.0, 0.0);
        assert_eq!(names(&mut e), [M_TWIN, M_BACK, M_GONE]);
        e.press("A", at(Hit::DropItem(1)), 0.0, 0.0);
        assert!(e.items[0]["id"] == "b" && e.items[1]["id"] == "a" && e.selected == Some(0) && e.cache.len() == e.items.len());
        e.menu_at("A", at(Hit::Item(0)), 0.0, 0.0);
        e.press("A", at(Hit::DropItem(1)), 0.0, 0.0);
        assert!(e.items.len() == 2 && e.items[0]["id"] == "a" && e.cache.len() == 2);
        // (Esc shuts it and nothing more; a click beside a widget has none; Ctrl+D still copies)
        e.menu_at("A", at(Hit::Item(0)), 0.0, 0.0);
        e.key(Key::Esc, None);
        assert!(e.drop.is_none() && e.selected == Some(0));
        e.menu_at("A", None, 0.0, 0.0);
        assert!(e.drop.is_none());
        e.menu_at("A", at(Hit::Item(0)), 0.0, 0.0);
        e.key(Key::Dup, None);
        assert!(e.drop.is_none() && e.items.len() == 3);
    }

    #[test]
    fn a_widget_is_duplicated_with_all_it_has() {
        let mut e = edit(vec![json!({ "id": "c1", "type": "clock", "face": "", "x": 0.1, "y": 0.1, "w": 300, "h": 160, "screen": "A", "opts": { "rot": 90.0, "seconds": true } })]);
        e.selected = Some(0);
        e.key(Key::Dup, None);
        assert_eq!(e.items.len(), 2);
        assert_eq!(e.selected, Some(1), "the copy is the chosen one");
        let (a, b) = (&e.items[0], &e.items[1]);
        assert_ne!(a["id"], b["id"]);
        for k in ["type", "face", "w", "h", "screen", "opts"] { assert_eq!(a[k], b[k], "{k}"); }
        let (sw, sh) = e.size_of("A");
        let (ga, gb) = (geo(a, sw, sh), geo(b, sw, sh));
        // (beside it, to the right)
        assert!((gb.x - ga.x - ga.bw - 16.0).abs() < 0.01 && (gb.y - ga.y).abs() < 0.01, "{} {} / {} {}", ga.x, ga.y, gb.x, gb.y);
        // (again from the first: the copy is there, so under it)
        e.twin(0);
        let gc = geo(&e.items[2], sw, sh);
        assert!((gc.x - ga.x).abs() < 0.01 && (gc.y - ga.y - ga.bh - 16.0).abs() < 0.01, "{} {}", gc.x, gc.y);
        assert_eq!(e.items.iter().map(|i| i["id"].as_str().unwrap()).collect::<std::collections::HashSet<_>>().len(), 3);
        assert!(e.changed);
        // (in the bottom right corner: up and left, still on the screen)
        let mut e = edit(vec![json!({ "id": "c1", "type": "clock", "face": "", "x": 0.99, "y": 0.99, "w": 300, "h": 160, "screen": "A" })]);
        e.twin(0);
        let (g0, g1) = (geo(&e.items[0], sw, sh), geo(&e.items[1], sw, sh));
        assert!((g0.x - g1.x - g0.bw - 16.0).abs() < 0.01 && (g0.y - g1.y).abs() < 0.01 && g1.x >= 0.0, "left of it: {} {}", g1.x, g1.y);
        // (no room beside it anywhere: a step off it, and the next a step further, all on the screen)
        let mut e = edit(vec![json!({ "id": "c1", "type": "clock", "face": "", "x": 0.0, "y": 0.0, "w": 1800, "h": 900, "screen": "A" })]);
        e.twin(0); e.twin(0);
        let g: Vec<Geo> = e.items.iter().map(|i| geo(i, sw, sh)).collect();
        assert!((g[1].x - g[0].x - 24.0).abs() < 0.01 && (g[1].y - g[0].y - 24.0).abs() < 0.01, "{} {}", g[1].x, g[1].y);
        assert!((g[2].x - g[0].x - 48.0).abs() < 0.01 && (g[2].y - g[0].y - 48.0).abs() < 0.01, "{} {}", g[2].x, g[2].y);
        assert!(g.iter().all(|g| g.x >= 0.0 && g.y >= 0.0 && g.x + g.bw <= sw + 0.01 && g.y + g.bh <= sh + 0.01));
    }

    fn edit(items: Vec<Value>) -> Edit {
        let mut e = Edit::new(vec![("A".into(), (1920.0, 1080.0))], "A".into(), false);
        e.cache = (0..items.len()).map(|_| None).collect();
        e.items = items;
        e
    }

    /// the lock screen's design in the editor: a part is dragged, sized, nudged, taken away and put
    /// back like a widget, and what's kept is where it was put
    #[test]
    fn the_parts_of_a_design_are_arranged() {
        use crate::lockdesign::{groups, HOME};
        let mut p = crate::draw::Painter::new();
        let media = crate::widgets::Media::default();
        let sm = Sample { media: &media, art: None, lyrics: &[], line: None, weather: None, avatar: None };
        for d in [Design::Tuner, Design::Outline, Design::Record, Design::Rail, Design::Dots, Design::Porthole, Design::Away, Design::Slab, Design::Dunes] {
            let mut e = Edit::new(vec![("A".into(), (1920.0, 1080.0)), ("B".into(), (1080.0, 1920.0))], "A".into(), true);
            e.design = Some(d); e.places = HOME; e.pw = None; e.pw_at = None;
            e.items = vec![json!({ "id": "w1", "type": "clock", "face": "digital", "screen": "A", "x": 0.1, "y": 0.1, "w": 300, "h": 100, "dh": 1080.0 })];
            e.settle(&mut p, &sm);
            let there = |e: &Edit, g: usize| (0..e.items.len()).find(|i| e.part(*i) == Some(g) && e.screen_of(*i) == "A");
            // (some may be switched off in the settings this runs with: not here)
            for g in 0..groups(d).len() {
                let Some(i) = there(&e, g) else { continue };
                let a = geo(&e.items[i], 1920.0, 1080.0);
                let (dx, dy) = (if a.x > 500.0 { -200.0 } else { 200.0 }, if a.y > 300.0 { -100.0 } else { 100.0 });
                e.ctrl = true;
                e.press("A", Some(Zone { r: [a.x, a.y, a.bw, a.bh], turn: None, hit: Hit::Item(i) }), a.x + 5.0, a.y + 5.0);
                for k in 1..=4 { e.motion("A", a.x + 5.0 + dx * k as f32 / 4.0, a.y + 5.0 + dy * k as f32 / 4.0); e.settle(&mut p, &sm); }
                e.release("A");
                assert_eq!(e.part(e.selected.unwrap()), Some(g));
                let b = geo(&e.items[i], 1920.0, 1080.0);
                let q = if d == Design::Dots { 25.0 } else { 2.0 };
                let room = (1920.0 - a.bw, 1080.0 - a.bh);
                let want = ((a.x + dx).clamp(0.0, room.0.max(0.0)), (a.y + dy).clamp(0.0, room.1.max(0.0)));
                assert!((b.x - want.0).abs() <= q && (b.y - want.1).abs() <= q, "{d:?} {}: {a:?} to {b:?}, wanted {want:?}", groups(d)[g].id);
                assert!((b.bw - a.bw).abs() <= 1.0, "{d:?} {} changed size", groups(d)[g].id);
                // (its corner pulled in: smaller, the far corner where it was)
                if !groups(d)[g].fixed {
                    let (x, y) = (b.x + b.bw, b.y + b.bh);
                    e.press("A", Some(Zone { r: [0.0; 4], turn: None, hit: Hit::Edge(i, 12) }), x, y);
                    e.motion("A", x - b.bw * 0.2, y - b.bh * 0.2); e.settle(&mut p, &sm);
                    e.motion("A", x - b.bw * 0.25, y - b.bh * 0.25); e.settle(&mut p, &sm);
                    e.release("A");
                    let c = geo(&e.items[i], 1920.0, 1080.0);
                    assert!((e.places[g].k - 0.75).abs() < 0.03, "{d:?} {} {:?}", groups(d)[g].id, e.places[g]);
                    assert!((c.x - b.x).abs() <= 2.5 && (c.y - b.y).abs() <= 2.5, "{d:?} {}: {b:?} {c:?}", groups(d)[g].id);
                }
                // (an arrow: a pixel, and back)
                let c = geo(&e.items[i], 1920.0, 1080.0);
                if a.bw < 1500.0 && c.x > 40.0 {
                    e.key(Key::Left, None); e.settle(&mut p, &sm);
                    let n = geo(&e.items[i], 1920.0, 1080.0);
                    assert!(c.x - n.x >= 0.9 && c.x - n.x < 26.0, "{d:?} {} nudged {} to {}", groups(d)[g].id, c.x, n.x);
                    e.key(Key::Right, None); e.settle(&mut p, &sm);
                    assert!((geo(&e.items[i], 1920.0, 1080.0).x - c.x).abs() <= 1.1);
                }
                // (back where it was drawn)
                e.press("A", Some(Zone { r: [0.0; 4], turn: None, hit: Hit::Turn(i) }), 0.0, 0.0); e.settle(&mut p, &sm);
                let c = geo(&e.items[i], 1920.0, 1080.0);
                assert!((c.x - a.x).abs() < 1.0 && (c.y - a.y).abs() < 1.0 && (c.bw - a.bw).abs() < 1.5, "{d:?} {} didn't go back: {a:?} {c:?}", groups(d)[g].id);
            }
            // (a part taken away by itself, and back; the widget put on the design is still there)
            for g in (0..groups(d).len()).filter(|g| groups(d)[*g].needs.is_empty() && !groups(d)[*g].stays) {
                let Some(i) = there(&e, g) else { continue };
                e.remove(i); e.settle(&mut p, &sm);
                assert!(there(&e, g).is_none() && e.places[g].off);
                e.part_show(g, true); e.settle(&mut p, &sm);
                assert!(there(&e, g).is_some());
            }
            assert_eq!(e.items.iter().filter(|it| it["id"] == "w1").count(), 1);
            let i = there(&e, groups(d).iter().position(|g| g.stays).unwrap()).unwrap();
            e.remove(i); e.settle(&mut p, &sm);
            assert!(there(&e, groups(d).iter().position(|g| g.stays).unwrap()).is_some(), "{d:?}: the password went away");
        }
    }

    // (the desktop stacks them in the list's order: the one moved last is on top, there and in the
    // list; one only pressed stays where it was)
    /// Add widget's style, top right: clear of the toolbar, its line and the looks' pages
    #[test]
    fn the_style_has_room() {
        for (w, h) in [(1280.0f32, 720.0f32), (1366.0, 768.0), (1536.0, 864.0), (1892.0, 1052.0), (1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0), (1080.0, 1920.0)] {
            crate::widpaint::style_clear(w, h);
            crate::widpaint::bench_bar_fits(w, h);
        }
    }
    #[test]
    fn a_widget_moved_is_kept_over_the_others() {
        let w = |id: &str, x: f64| json!({"id":id,"type":"clock","face":"digital","screen":"A","x":x,"y":0.3,"w":300,"h":120});
        let mut e = edit(vec![w("a", 0.1), w("b", 0.4), w("c", 0.7)]);
        let ids = |e: &Edit| e.items.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect::<String>();
        let zone = |i: usize| Some(Zone { r: [0.0, 0.0, 10.0, 10.0], turn: None, hit: Hit::Item(i) });
        e.press("A", zone(0), 200.0, 330.0); e.motion("A", 200.0, 330.0); e.release("A");
        assert_eq!((ids(&e).as_str(), e.lifted), ("abc", false));
        e.press("A", zone(0), 200.0, 330.0); e.motion("A", 400.0, 700.0);
        assert!(e.lifted && ids(&e) == "bca" && e.selected == Some(2) && matches!(e.drag, Some(Drag::Move { i: 2, .. })));
        let x = e.items[2]["x"].as_f64().unwrap();
        e.motion("A", 700.0, 700.0); e.release("A");
        assert!(ids(&e) == "bca" && e.items[2]["x"].as_f64().unwrap() > x && e.items[0]["x"] == 0.4 && e.items.len() == e.cache.len());
    }

    /// Delete pressed while one is dragged: it goes, nothing is held any more, and the others stay where they are
    #[test]
    fn one_deleted_in_the_hand_takes_nothing_with_it() {
        let w = |id: &str, x: f64| json!({"id":id,"type":"clock","face":"digital","screen":"A","x":x,"y":0.3,"w":300,"h":120});
        let mut e = edit(vec![w("a", 0.1), w("b", 0.4)]);
        e.press("A", Some(Zone { r: [0.0, 0.0, 10.0, 10.0], turn: None, hit: Hit::Item(0) }), 200.0, 330.0);
        e.motion("A", 400.0, 700.0);
        let i = e.selected.unwrap();
        e.remove(i);
        assert!(e.drag.is_none() && !e.lifted && e.items.len() == 1);
        e.motion("A", 900.0, 900.0); e.release("A");
        assert_eq!((e.items[0]["id"].as_str(), e.items[0]["x"].as_f64()), (Some("b"), Some(0.4)));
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

    /// each screen its own lock screen: the box is moved on the screen it's on, and that place is
    /// the one written, where the lock screen looks first (#1225)
    #[test]
    fn a_password_box_of_its_own_on_each_screen() {
        let mut e = edit(Vec::new());
        e.screens.push(("HDMI-A.1".into(), (1280., 720.)));
        e.pw = Some((String::new(), 0.5, 0.86));
        // (one for all: on the first screen, written as the shared one)
        assert_eq!((e.pw_on("A"), e.pw_on("HDMI-A.1")), (Some((0.5, 0.86)), None));
        assert_eq!(e.pw_kept(), [("lock.password".to_string(), json!({ "x": 0.5f32, "y": 0.86f32 }))]);
        e.pw_at = Some(vec![("A".into(), 0.25, 0.5)]);
        assert_eq!((e.pw_on("A"), e.pw_on("HDMI-A.1")), (Some((0.25, 0.5)), Some((0.5, 0.86))));
        e.pw_put("HDMI-A.1", 0.75, 0.25);
        assert_eq!((e.pw_on("A"), e.pw_on("HDMI-A.1")), (Some((0.25, 0.5)), Some((0.75, 0.25))));
        assert_eq!(e.pw_kept(), [("lock.passwordAt.A".to_string(), json!({ "x": 0.25, "y": 0.5 })), ("lock.passwordAt.HDMI-A_1".to_string(), json!({ "x": 0.75, "y": 0.25 }))]);
        // (on one screen only: not on the other, and moved over to it)
        e.pw.as_mut().unwrap().0 = "A".into();
        assert_eq!(e.pw_on("HDMI-A.1"), None);
        e.pw_put("HDMI-A.1", 0.5, 0.5);
        assert_eq!((e.pw_on("A"), e.pw_on("HDMI-A.1")), (None, Some((0.5, 0.5))));
        assert!(e.pw_kept().contains(&("lock.passwordScreen".to_string(), json!("HDMI-A.1"))));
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
        let z = [Zone { r: [0.0, 80.0, 200.0, 40.0], turn: Some(Turn::By(100.0, 100.0, 90.0)), hit: Hit::Item(0) }];
        assert!(hit_at(&z, 100.0, 190.0).is_some());
        assert!(hit_at(&z, 190.0, 100.0).is_none());
    }

    // (adding, on the wall: a card dragged onto the small screen lands where it was let go, one let
    // go over the wall doesn't, a click finds it a free place; the wall stays for the next one)
    #[test]
    fn a_card_is_played_onto_the_screen() {
        let mut e = edit(vec![]);
        let zone = |h: Hit| Some(Zone { r: [0.0; 4], turn: None, hit: h });
        let room = crate::widpaint::Room::of(1920.0, 1080.0);
        e.step(true);
        assert!(e.adding && e.picked.is_some());
        let kind = e.cards()[2].id;
        // let go over the wall
        e.press("A", zone(Hit::Card(2)), 900.0, 1000.0);
        e.motion("A", 60.0, 500.0);
        assert!(e.land.is_none());
        e.release("A");
        assert!(e.items.is_empty() && e.picked == Some(kind));
        // onto the screen's middle: it catches there
        e.press("A", zone(Hit::Card(2)), 900.0, 1000.0);
        let mid = (room.small[0] + room.small[2] / 2.0 + 1.0, room.small[1] + room.small[3] / 2.0 + 1.0);
        e.motion("A", mid.0, mid.1);
        assert!(e.land.is_some());
        e.release("A");
        let g = geo(&e.items[0], 1920.0, 1080.0);
        assert!(((g.x + g.bw / 2.0) - 960.0).abs() < 1.0 && ((g.y + g.bh / 2.0) - 540.0).abs() < 1.0, "{} {}", g.x, g.y);
        assert!(e.adding && e.items[0]["type"] == kind && e.put.take().is_some());
        // a click: beside it, not on it
        e.press("A", zone(Hit::Card(2)), 900.0, 1000.0);
        e.release("A");
        let b = geo(&e.items[1], 1920.0, 1080.0);
        assert!(b.x >= g.x + g.bw || b.x + b.bw <= g.x || b.y >= g.y + g.bh || b.y + b.bh <= g.y, "on top of the first");
        // kept to a style: its look alone, and the card puts that one down
        assert!(e.style.is_empty() && crate::widpaint::looks("clock", e.style).iter().all(|f| !matches!(f.0, "dot" | "cyber" | "manga" | "aero" | "aqua" | "darkaero" | "paper")));
        assert!(e.cards().iter().all(|k| !crate::widpaint::looks(k.id, e.style).is_empty()));
        let plain = e.cards().len();
        e.picked = Some("clock");
        for style in ["cyber", "manga", "aero", "aqua", "darkaero", "paper", "dot"] {
            e.style_to(style);
            assert_eq!(e.picked, Some(if e.cards().iter().any(|k| k.id == "clock") { "clock" } else { "" }), "{style}");
            for k in e.cards() { assert_eq!((e.card_face(k.id), crate::widpaint::looks(k.id, style).len()), (style, 1), "{}", k.id); }
            assert!(e.cards().len() < plain, "{style}");
        }
        let n = e.items.len();
        e.style_to("cyber");
        let j = e.cards().iter().position(|k| k.id == "clock").unwrap();
        e.press("A", zone(Hit::Card(j)), 900.0, 1000.0);
        e.release("A");
        assert_eq!((e.items[n]["type"].as_str(), e.items[n]["face"].as_str()), (Some("clock"), Some("cyber")));
        e.items.pop(); e.cache.pop(); e.put = None;
        e.style_to("all");
        assert!(crate::widpaint::looks("clock", e.style).len() > crate::widpaint::looks("clock", "").len());
        e.style_to("");
        assert_eq!(e.cards().len(), plain);
        // a look: that look
        let (k, face) = e.cards().iter().find_map(|k| crate::widpaint::looks(k.id, e.style).get(1).map(|f| (k.id, f.0))).unwrap();
        e.picked = Some(k);
        e.press("A", zone(Hit::Pin(1)), 100.0, 300.0);
        e.release("A");
        assert_eq!((e.items[2]["type"].as_str(), e.items[2]["face"].as_str()), (Some(k), Some(face)));
        // one there is dragged, or clicked for its settings
        let at = room.small;
        let g = geo(&e.items[0], 1920.0, 1080.0);
        let p = (at[0] + (g.x + 5.0) * room.k, at[1] + (g.y + 5.0) * room.k);
        e.ctrl = true;
        e.press("A", zone(Hit::Mini(0)), p.0, p.1);
        e.motion("A", p.0 - 100.0 * room.k, p.1);
        e.release("A");
        let n = e.items.iter().position(|i| i["type"] == kind && (geo(i, 1920.0, 1080.0).x - g.x + 100.0).abs() < 2.0);
        assert!(e.adding && n.is_some(), "moved by a hundred px of the desktop's");
        // its right side pulled: wider by as much on the desktop, the left side where it was, and
        // the wall stays
        let n = n.unwrap();
        let g = geo(&e.items[n], 1920.0, 1080.0);
        let p = (at[0] + (g.x + g.bw) * room.k, at[1] + (g.y + g.bh / 2.0) * room.k);
        e.press("A", zone(Hit::Edge(n, 4)), p.0, p.1);
        e.motion("A", p.0 + 60.0 * room.k, p.1);
        e.release("A");
        let b = geo(&e.items[n], 1920.0, 1080.0);
        // (as far as this widget goes)
        let want = wspec::clamp(e.items[n]["type"].as_str().unwrap(), e.items[n]["face"].as_str().unwrap(), g.w + 60.0, g.h).0;
        assert!(e.adding && b.bw > g.bw + 5.0 && (b.bw - want).abs() < 2.0 && (b.x - g.x).abs() < 1.0, "{} to {}, not {want}", g.bw, b.bw);
        e.press("A", zone(Hit::Mini(1)), p.0, p.1);
        e.release("A");
        assert!(!e.adding && e.selected == Some(1));
    }
    // (its texts: a word at a time, all of it, part of it, whatever the field)
    #[test]
    fn its_texts_are_gone_through_as_any_field() {
        use crate::Keysym as K;
        let press = |e: &mut Edit, raw: K, text: Option<&str>, ctrl: bool, shift: bool| {
            (e.raw, e.ctrl, e.shift) = (Some(raw), ctrl, shift);
            e.key(match raw { K::BackSpace => Key::Back, K::Delete => Key::Delete, K::Left => Key::Left, K::Right => Key::Right, _ => Key::Other }, text);
        };
        let mut e = edit(vec![]);
        e.step(true);
        for c in ["c", "l", "o", " ", "k"] { press(&mut e, K::NoSymbol, Some(c), false, false); }
        press(&mut e, K::BackSpace, None, true, false);
        assert_eq!(e.find, "clo ");
        press(&mut e, K::Left, None, false, true);
        press(&mut e, K::BackSpace, None, false, false);
        assert_eq!(e.find, "clo");
        press(&mut e, K::a, None, true, false);
        press(&mut e, K::NoSymbol, Some("w"), false, false);
        assert_eq!(e.find, "w");
        e.field = Some(Field { k: 0, kind: FieldKind::Text, buf: "good morning".into() });
        press(&mut e, K::BackSpace, None, true, false);
        press(&mut e, K::Home, None, false, false);
        press(&mut e, K::NoSymbol, Some("a "), false, false);
        assert_eq!(e.field.as_ref().unwrap().buf, "a good ");
    }
    // (typing finds a card, the arrows go along the hand, Enter puts it down, Esc steps in)
    #[test]
    fn the_hand_goes_by_keys() {
        let mut e = edit(vec![]);
        e.step(true);
        let first = e.picked;
        e.key(Key::Right, None);
        assert_ne!(e.picked, first);
        e.key(Key::Left, None);
        assert_eq!(e.picked, first);
        for c in ["c", "a", "l"] { e.key(Key::Other, Some(c)); }
        assert_eq!(e.picked, Some("calendar"));
        e.key(Key::Enter, None);
        assert_eq!(e.items[0]["type"], "calendar");
        e.key(Key::Other, Some("zzz"));
        assert!(e.cards().is_empty() && e.picked.is_none());
        e.key(Key::Enter, None);
        assert_eq!(e.items.len(), 1);
        e.key(Key::Esc, None);
        assert!(e.adding && e.find.is_empty() && e.picked.is_some());
        e.key(Key::Esc, None);
        assert!(!e.adding);
        // the wheel: a notch is a card, however far it scrolls elsewhere
        e.step(true);
        e.wheel(Some(Hit::Wall), 176.0, true);
        assert_eq!(e.picked, Some(e.cards()[1].id));
    }

    /// moved, turned, one gone: each taken back in turn, then done again; a new change ends "again"
    #[test]
    fn whats_done_is_undone_and_done_again() {
        let one = |id: &str, x: f32| json!({ "id": id, "type": "clock", "face": "", "x": x, "y": 0.1, "w": 300, "h": 160, "screen": "A" });
        let at = |hit| Some(Zone { r: [0.0; 4], turn: None, hit });
        let mut e = edit(vec![one("a", 0.1), one("b", 0.5)]);
        let first = e.items.clone();
        e.key(Key::Undo, None);
        assert!(e.items == first && e.undo.is_empty() && e.redo.is_empty());
        // a press that changes nothing isn't a change
        e.press("A", at(Hit::Item(0)), 250.0, 200.0); e.release("A");
        assert!(e.undo.is_empty());
        // dragged a long way: one change, however many steps the pointer made
        e.press("A", at(Hit::Item(0)), 250.0, 200.0);
        for k in 1..20 { e.motion("A", 250.0 + k as f32 * 10.0, 200.0 + k as f32 * 15.0); }
        e.release("A");
        let moved = e.items.clone();
        assert!(moved != first && !e.undo.is_empty());
        e.press("A", at(Hit::Turn(e.selected.unwrap())), 0.0, 0.0); e.release("A");
        let turned = e.items.clone();
        e.key(Key::Delete, None);
        assert_eq!(e.items.len(), 1);
        e.key(Key::Undo, None); assert_eq!(e.items, turned);
        e.press("A", at(Hit::Undo), 0.0, 0.0); e.release("A"); assert_eq!(e.items, moved);
        e.key(Key::Undo, None); assert!(e.items == first && e.undo.is_empty());
        e.key(Key::Redo, None); assert_eq!(e.items, moved);
        e.press("A", at(Hit::Redo), 0.0, 0.0); e.release("A"); assert_eq!(e.items, turned);
        assert!(e.cache.len() == e.items.len() && !e.redo.is_empty());
        e.selected = Some(0); e.key(Key::Dup, None);
        assert!(e.redo.is_empty() && e.items.len() == 3);
    }

    /// leaned and pulled by a corner: found where it's drawn, one corner alone moves, its middle
    /// stays, sizing keeps the point across; flat again it's as it was
    #[test]
    fn a_widget_in_3d_goes_where_its_pulled() {
        let at = |hit| Some(Zone { r: [0.0; 4], turn: None, hit });
        let mut e = edit(vec![json!({ "id": "a", "type": "clock", "face": "", "x": 0.3, "y": 0.3, "w": 400, "h": 200, "screen": "A" })]);
        let flat = geo(&e.items[0], 1920.0, 1080.0);
        e.set_opt(0, "tiltY", json!(40));
        let g = geo(&e.items[0], 1920.0, 1080.0);
        assert!(g.map.is_some() && g.bw < 400.0 && (g.mid().0 - flat.mid().0).abs() < 1.0);
        let (o, t) = (g.own(), g.turn().unwrap());
        let p = t.onto(o[0] + 30.0, o[1] + 170.0);
        let z = [Zone { r: o, turn: Some(t), hit: Hit::Item(0) }];
        assert_eq!(hit_at(&z, p.0, p.1).map(|z| z.hit), Some(Hit::Item(0)));
        assert!(hit_at(&z, g.x + g.bw - 2.0, g.y + 2.0).is_none(), "the far side is lower than the box");
        // (its right side pulled out: the left one stays where it was)
        let side = |g: &Geo, fx: f32| { let o = g.own(); g.turn().unwrap().onto(o[0] + o[2] * fx, o[1] + o[3] / 2.0) };
        let (l0, r0) = (side(&g, 0.0), side(&g, 1.0));
        e.press("A", at(Hit::Edge(0, 4)), r0.0, r0.1); e.motion("A", r0.0 + 60.0, r0.1); e.release("A");
        let g = geo(&e.items[0], 1920.0, 1080.0);
        assert!(g.w > 440.0, "{}", g.w);
        assert!((side(&g, 0.0).0 - l0.0).abs() < 2.0 && (side(&g, 0.0).1 - l0.1).abs() < 2.0, "{:?} {l0:?}", side(&g, 0.0));
        e.selected = Some(0);
        let k = e.options(0).iter().position(|o| o.key == "flat").expect("a way back");
        e.press("A", at(Hit::Go(k)), 0.0, 0.0); e.release("A");
        assert!(geo(&e.items[0], 1920.0, 1080.0).map.is_none() && !e.options(0).iter().any(|o| o.key == "flat"));
        // the corners button: its top right corner alone
        e.press("A", at(Hit::Shape(0)), 0.0, 0.0); e.release("A");
        assert!(e.shaping(0));
        let mid = geo(&e.items[0], 1920.0, 1080.0).mid();
        e.press("A", at(Hit::Edge(0, 6)), 500.0, 500.0); e.motion("A", 500.0, 440.0); e.release("A");
        let c: Vec<f64> = e.items[0]["opts"]["corners"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!(c[3] < -0.2 && c.iter().enumerate().all(|(n, v)| n == 3 || *v == 0.0), "{c:?}");
        let g = geo(&e.items[0], 1920.0, 1080.0);
        assert!((g.mid().0 - mid.0).abs() < 1.0 && (g.mid().1 - mid.1).abs() < 1.0);
        // (pulled over the one across from it: not taken)
        e.press("A", at(Hit::Edge(0, 6)), 500.0, 500.0); e.motion("A", 0.0, 1000.0); e.release("A");
        assert!(geo(&e.items[0], 1920.0, 1080.0).map.is_some());
        e.key(Key::Esc, None);
        assert!(!e.shaping(0) && e.selected == Some(0));
        e.key(Key::Undo, None); e.key(Key::Undo, None);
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
