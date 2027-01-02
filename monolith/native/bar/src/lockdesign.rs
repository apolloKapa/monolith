//! The lock screen's designs: whole looks to pick beside the free one (your widgets, the island and
//! the password box). Each is laid out as it was drawn at 1440 × 810 and scaled with the screen.
//! A design is made of pieces; a piece is drawn again only when what it shows changed, so a key
//! typed or a second gone by costs a small picture, never the screen.

use tiny_skia::{Color, FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;
use crate::lock::{GO, OFF, REBOOT, SLEEP};

/// the song's buttons
pub const PREV: u8 = 40;
pub const PLAY: u8 = 41;
pub const NEXT: u8 = 42;
/// the Rail's parts: TAB + 0 you, 1 what came, 2 the song, 3 today, 4 the weather
pub const TAB: u8 = 50;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Design { Tuner, Outline, Record, Rail, Dots, Porthole, Away, Slab, Dunes }

/// the choices (Settings → Lock & login → Lock screen): the setting's word and its name; "free" is
/// the lock screen as it always was
pub const DESIGNS: &[(&str, &str)] = &[("free", "Your own"), ("tuner", "Tuner"), ("outline", "Outline"), ("record", "Record"), ("rail", "Rail"), ("dots", "Dots"), ("porthole", "Porthole"), ("away", "While you were away"), ("slab", "Slab"), ("dunes", "Dunes")];

pub fn from_name(s: &str) -> Option<Design> {
    Some(match s { "tuner" => Design::Tuner, "outline" => Design::Outline, "record" => Design::Record, "rail" => Design::Rail, "dots" => Design::Dots, "porthole" => Design::Porthole, "away" => Design::Away, "slab" => Design::Slab, "dunes" => Design::Dunes, _ => return None })
}
/// drawn on the graphics card where there is one (slab.rs)
pub fn on_card(d: Design) -> bool { matches!(d, Design::Slab | Design::Dunes) }
/// its word in the settings
pub fn word(d: Design) -> &'static str { match d { Design::Tuner => "tuner", Design::Outline => "outline", Design::Record => "record", Design::Rail => "rail", Design::Dots => "dots", Design::Porthole => "porthole", Design::Away => "away", Design::Slab => "slab", Design::Dunes => "dunes" } }
/// the one picked (None: your own widgets, as before)
pub fn picked() -> Option<Design> { from_name(crate::settings::get("lock.design").as_str().unwrap_or("free")) }
/// the one to show now: the Record is a song's, so without one (or with "Media on the lock
/// screen" off) it's your own lock screen
pub fn shown() -> Option<Design> { picked() }

/// the parts that can be left out, a switch each in Settings (`lock.part.<word>`), and the designs
/// that have it
pub const PARTS: &[(&str, &str)] = &[
    ("time", "tuner outline record rail dots porthole away slab dunes"), ("date", "tuner outline record rail dots porthole away slab dunes"), ("weather", "tuner rail dots"),
    ("events", "tuner rail"), ("power", "tuner outline record rail dots porthole away slab dunes"), ("status", "tuner porthole"), ("face", "tuner record rail porthole away slab dunes"),
    ("name", "outline record rail porthole away slab dunes"), ("arrow", "tuner outline record rail away slab dunes"), ("lyrics", "record"), ("buttons", "record"), ("song", "rail away"),
    ("came", "rail"), ("finger", "rail"), ("seconds", "dots"), ("tiles", "slab"), ("dust", "slab"), ("sunset", "slab dunes"), ("grains", "dunes"), ("wind", "dunes"), ("stars", "dunes"), ("logo", "dunes"),
];
/// the parts shown now, a bit each in PARTS' order
pub fn parts() -> u32 { let v = crate::settings::get("lock.part"); PARTS.iter().enumerate().fold(0, |m, (i, (k, _))| if v[k].as_bool() == Some(false) { m } else { m | 1 << i }) | if slab_in_sand() { 0 } else { NUMBERS } }
/// (among those: what stands in the Dunes is the time in numbers, not the slab)
const NUMBERS: u32 = 1 << 31;
/// the slab stands in the Dunes (Settings → In the sand)
pub fn slab_in_sand() -> bool { crate::settings::get("lock.dunes").as_str() == Some("monolith") }
fn mono(v: &View) -> bool { v.parts & NUMBERS == 0 }
/// the design picked has this part (Settings shows its switch then)
pub fn design_has(v: &serde_json::Value, part: &str) -> bool {
    let d = v["lock"]["design"].as_str().unwrap_or("free");
    PARTS.iter().any(|p| p.0 == part && p.1.split(' ').any(|w| w == d))
}
fn has(v: &View, part: &str) -> bool { PARTS.iter().position(|p| p.0 == part).is_none_or(|i| v.parts >> i & 1 == 1) }
/// how big a design is drawn and where its middle is moved to (Settings): its size (1: as drawn),
/// and how far across and down, in screens
pub fn fit() -> (f32, f32, f32) {
    let v = crate::settings::get("lock");
    let n = |k: &str, d: f64, lo: f64, hi: f64| v[k].as_f64().unwrap_or(d).clamp(lo, hi) as f32 / 100.0;
    (n("designSize", 100.0, 60.0, 130.0), n("designAcross", 0.0, -40.0, 40.0), n("designDown", 0.0, -40.0, 40.0))
}

/// a part of a design that's moved and sized as one (Arrange the lock screen)
pub struct Group {
    /// its word in the settings (`lock.place.<design>.<word>`), its name and icon in the editor
    pub id: &'static str, pub name: &'static str, pub icon: &'static str,
    /// the pieces it's made of
    pieces: &'static [u8],
    /// the switches (`PARTS`) that show it: all of them off, it isn't there. None: it's taken away by itself
    pub needs: &'static [&'static str],
    /// the other switches of what's in it
    pub more: &'static [&'static str],
    /// it can't be taken away (the password, what holds it)
    pub stays: bool,
    /// always the size the design has (it stands on the grid of dots)
    pub fixed: bool,
}
const fn gp(id: &'static str, name: &'static str, icon: &'static str, pieces: &'static [u8], needs: &'static [&'static str], more: &'static [&'static str]) -> Group { Group { id, name, icon, pieces, needs, more, stays: false, fixed: false } }
impl Group {
    const fn stays(mut self) -> Group { self.stays = true; self }
    const fn fixed(mut self) -> Group { self.fixed = true; self }
}
const POWERS: &str = "Power buttons";
const CLOCK: &str = "Time and date";
/// the most parts a design has
pub const MOST: usize = 8;
pub fn groups(d: Design) -> &'static [Group] {
    const TUNER: &[Group] = &[gp("time", "The time", "schedule", &[1], &["time"], &[]), gp("dial", "Dial", "straighten", &[2, 3], &[], &["events"]), gp("box", "Password", "lock", &[4], &[], &["face", "arrow"]).stays(),
        gp("line", "Date and weather", "calendar_today", &[5], &["date", "weather"], &[]), gp("power", POWERS, "power_settings_new", &[6], &["power"], &[]), gp("status", "Battery and network", "battery_full", &[7], &["status"], &[])];
    const OUTLINE: &[Group] = &[gp("time", "The time", "schedule", &[1], &["time"], &[]), gp("date", "The date", "calendar_today", &[2], &["date"], &[]), gp("box", "Password", "lock", &[3], &[], &["arrow"]).stays(),
        gp("power", POWERS, "power_settings_new", &[4], &["power", "name"], &[])];
    const RECORD: &[Group] = &[gp("disc", "The record", "album", &[1, 2, 3], &[], &[]), gp("clock", CLOCK, "schedule", &[4], &["time", "date"], &[]), gp("words", "Song and lyrics", "lyrics", &[5], &[], &["lyrics"]),
        gp("line", "Song's progress", "graphic_eq", &[6], &[], &[]), gp("buttons", "The song's buttons", "skip_next", &[7], &["buttons"], &[]), gp("box", "Password", "lock", &[8], &[], &["face", "name", "arrow"]).stays(), gp("power", POWERS, "power_settings_new", &[9], &["power"], &[])];
    const RAIL: &[Group] = &[gp("clock", CLOCK, "schedule", &[9], &["time", "date"], &[]), gp("rail", "Rail", "side_navigation", &[1], &[], &["came", "song", "events", "weather", "power"]).stays(),
        gp("panel", "Panel and password", "lock", &[2, 3], &[], &["face", "name", "arrow", "finger"]).stays()];
    const DOTS: &[Group] = &[gp("head", "Date and weather", "calendar_today", &[1], &["date", "weather"], &[]).fixed(), gp("time", "The time", "schedule", &[2], &["time"], &[]).fixed(), gp("seconds", "The seconds", "timer", &[5], &["seconds"], &[]).fixed(),
        gp("box", "Password", "lock", &[3, 4], &[], &[]).stays().fixed(), gp("power", POWERS, "power_settings_new", &[6], &["power"], &[])];
    const PORTHOLE: &[Group] = &[gp("window", "Round window", "circle", &[1], &[], &[]).stays(), gp("clock", CLOCK, "schedule", &[2], &["time", "date"], &[]), gp("box", "Password", "lock", &[3], &[], &["face", "name"]).stays(),
        gp("power", POWERS, "power_settings_new", &[4], &["power"], &[]), gp("status", "Battery", "battery_full", &[5], &["status"], &[])];
    const AWAY: &[Group] = &[gp("clock", CLOCK, "schedule", &[1], &["time", "date"], &[]), gp("box", "Password", "lock", &[2], &[], &["face", "name", "arrow"]).stays(), gp("power", POWERS, "power_settings_new", &[3], &["power"], &[]),
        gp("came", "What came", "notifications", &[4], &[], &[]), gp("song", "The song", "music_note", &[5, 7], &["song"], &[])];
    const SLAB: &[Group] = &[gp("slab", "The slab and password", "lock", &[1], &[], &["time", "date", "tiles", "dust", "sunset"]).stays().fixed(), gp("you", "You", "person", &[2], &["face", "name"], &[]), gp("power", POWERS, "power_settings_new", &[3], &["power"], &[]), gp("arrow", "Arrow button", "arrow_forward", &[4, 5], &[], &["arrow"]).stays()];
    const DUNES: &[Group] = &[gp("dunes", "The time and password", "lock", &[1, SLAB_MARKS], &[], &["time", "date", "grains", "wind", "stars", "logo", "sunset"]).stays().fixed(), gp("you", "You", "person", &[2], &["face", "name"], &[]), gp("power", POWERS, "power_settings_new", &[3], &["power"], &[]), gp("arrow", "Arrow button", "arrow_forward", &[4, 5], &[], &["arrow"]).stays()];
    match d { Design::Tuner => TUNER, Design::Outline => OUTLINE, Design::Record => RECORD, Design::Rail => RAIL, Design::Dots => DOTS, Design::Porthole => PORTHOLE, Design::Away => AWAY, Design::Slab => SLAB, Design::Dunes => DUNES }
}
/// the part a button of the lock screen is on
fn group_of(d: Design, hit: u8) -> &'static str {
    match (d, hit) {
        (Design::Rail, SLEEP | REBOOT | OFF) => "rail",
        (Design::Rail, h) if h >= TAB => "rail",
        (Design::Rail, _) => "panel",
        (_, SLEEP | REBOOT | OFF) => "power",
        (Design::Record, PREV..=NEXT) => "buttons",
        (_, PREV..=NEXT) => "song",
        (Design::Slab | Design::Dunes, GO) => "arrow",
        _ => "box",
    }
}
/// where a part was put: how far its middle is from where the design has it (in screens), how big,
/// and taken away
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Put { pub x: f32, pub y: f32, pub k: f32, pub off: bool }
impl Put { pub const HOME: Put = Put { x: 0.0, y: 0.0, k: 1.0, off: false }; }
/// each part's, in the order of its design's `groups`
pub type Places = [Put; MOST];
pub const HOME: Places = [Put::HOME; MOST];
/// the smallest and the biggest a part is made
pub const SIZES: (f32, f32) = (0.4, 2.0);

pub fn places_in(lock: &serde_json::Value, d: Design) -> Places {
    let v = &lock["place"][word(d)];
    let mut out = HOME;
    for (g, put) in groups(d).iter().zip(&mut out) {
        let n = |k: &str, d: f64, lo: f64, hi: f64| v[g.id][k].as_f64().unwrap_or(d).clamp(lo, hi) as f32;
        *put = Put { x: n("x", 0.0, -1.5, 1.5), y: n("y", 0.0, -1.5, 1.5), k: if g.fixed { 1.0 } else { n("k", 1.0, SIZES.0 as f64, SIZES.1 as f64) }, off: !g.stays && v[g.id]["off"].as_bool() == Some(true) };
    }
    out
}
/// where the parts of a design were put (the settings')
pub fn places(d: Design) -> Places { places_in(&crate::settings::get("lock"), d) }
/// the same as the settings keep it: only what isn't where the design has it
pub fn places_kept(d: Design, l: &Places) -> serde_json::Value {
    let round = |v: f32| (v as f64 * 100_000.0).round() / 100_000.0;
    groups(d).iter().zip(l).filter(|(_, p)| **p != Put::HOME).map(|(g, p)| {
        let mut o = serde_json::Map::new();
        if p.x != 0.0 { o.insert("x".into(), round(p.x).into()); }
        if p.y != 0.0 { o.insert("y".into(), round(p.y).into()); }
        if p.k != 1.0 { o.insert("k".into(), round(p.k).into()); }
        if p.off { o.insert("off".into(), true.into()); }
        (g.id.to_string(), serde_json::Value::Object(o))
    }).collect::<serde_json::Map<_, _>>().into()
}
/// a part's box put where it belongs: its new top-left and size. Never further off the screen than
/// the design itself has it, never bigger than the screen
fn put_box(b: [f32; 4], put: Put, lw: f32, lh: f32) -> ([f32; 2], f32) {
    let most = (lw.max(b[2]) / b[2].max(1.0)).min(lh.max(b[3]) / b[3].max(1.0));
    let k = put.k.min(most);
    let (w, h) = (b[2] * k, b[3] * k);
    let keep = |v: f32, at: f32, size: f32, now: f32, room: f32| { let lo = at.min(0.0); v.clamp(lo, (room - now).max(at + size - now).max(lo)) };
    ([keep(b[0] + b[2] / 2.0 + put.x * lw - w / 2.0, b[0], b[2], w, lw), keep(b[1] + b[3] / 2.0 + put.y * lh - h / 2.0, b[1], b[3], h, lh)], k)
}

/// the colours a backdrop is made of (it's made on a thread of its own: no painter there), and
/// where the Porthole's window was put
#[derive(Clone, Copy)]
pub struct Tones { pub frame: (u8, u8, u8), pub text: (u8, u8, u8), pub fit: (f32, f32, f32), pub win: Put, pub accent: (u8, u8, u8), pub sunset: bool, pub stars: bool, pub logo: bool }
impl Tones {
    pub fn of(p: &Painter) -> Tones {
        // (a colour here keeps blue where tiny-skia says red: draw::c)
        let t = p.colors.text.to_color_u8();
        let a = p.colors.accent.to_color_u8();
        let on = |part: &str| crate::settings::get(&format!("lock.part.{part}")).as_bool() != Some(false);
        Tones { frame: p.colors.frame, text: (t.blue(), t.green(), t.red()), fit: fit(), win: places(Design::Porthole)[0], accent: (a.blue(), a.green(), a.red()), sunset: on("sunset"), stars: on("stars"), logo: on("logo") && !slab_in_sand() }
    }
}

/// what came while it was locked, an app at a time: only whose, how many and when (never what)
#[derive(Clone, Debug, PartialEq)]
pub struct Came { pub app: String, pub n: usize, pub when: String }

/// everything a design shows
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub lw: f32,
    pub lh: f32,
    pub s: f32,
    /// a screen the password isn't on: the look alone
    pub quiet: bool,
    pub typed: usize,
    pub message: &'a str,
    pub checking: bool,
    pub wrong: bool,
    pub caps: bool,
    pub user: &'a str,
    pub avatar: Option<&'a Pixmap>,
    pub hover: Option<u8>,
    /// the button held: which, how far open (0..1), how full (0..1)
    pub hold: Option<(u8, f32, f32)>,
    pub fp: crate::widgets::Fp,
    pub hms: (u32, u32, u32),
    pub weather: Option<&'a crate::desk::Weather>,
    pub media: &'a crate::widgets::Media,
    pub art: Option<&'a Pixmap>,
    pub lyrics: &'a [(f32, String)],
    pub line: Option<usize>,
    pub came: &'a [Came],
    /// locked for this many minutes
    pub mins: u64,
    pub tab: u8,
    /// the network's icon
    pub net: &'a str,
    /// a little picture of it (Settings): nothing in it moves
    pub still: bool,
    /// the parts shown (`parts`), and its size and place (`fit`)
    pub parts: u32,
    pub fit: (f32, f32, f32),
    /// where its parts were put
    pub places: Places,
}

pub struct Piece {
    pub id: u8,
    pub key: String,
    /// where it is (logical: x, y, w, h)
    pub at: [f32; 4],
    /// it moves by itself: drawn again this often (ms)
    pub live: Option<u64>,
    /// it shows what's typed or a button held: drawn with every frame while that moves
    pub typing: bool,
    /// it shakes at a wrong password
    pub shakes: bool,
    /// it's on its way somewhere: frames wanted, the same picture
    pub moves: bool,
    /// how big it's drawn (1: as the design has it)
    pub k: f32,
    /// what it's about: something else, and the old picture fades into the new one
    pub turn: Option<String>,
}
fn pc(id: u8, key: impl Into<String>, at: [f32; 4]) -> Piece { Piece { id, key: key.into(), at, live: None, typing: false, shakes: false, moves: false, k: 1.0, turn: None } }
impl Piece {
    fn live(mut self, ms: u64, on: bool) -> Self { if on { self.live = Some(ms); } self }
    fn typing(mut self) -> Self { self.typing = true; self }
    fn shakes(mut self) -> Self { self.shakes = true; self }
    /// it fades from one picture to the next whenever what it shows changes
    fn turns(mut self) -> Self { self.turn = Some(self.key.clone()); self }
    /// the same, only when this changes
    fn turn(mut self, by: String) -> Self { self.turn = Some(by); self }
    fn moves(mut self, on: bool) -> Self { self.moves = on; self }
}

pub type Hit = (f32, f32, f32, f32, u8);

/// one run through a design: laying it out (which pieces, where, the buttons), or drawing one piece
struct Pass<'a, 'b> { s: f32, k: f32, want: Option<u8>, pm: Option<&'a mut PixmapMut<'b>>, pieces: Vec<Piece>, hits: Vec<Hit> }
impl<'b> Pass<'_, 'b> {
    /// a piece: noted while laying out; the one being drawn gets its canvas
    fn piece(&mut self, mut pc: Piece) -> Option<G<'_, 'b>> {
        let s = self.s;
        // (on whole pixels, and a pixel to spare past its right and foot)
        pc.at[0] = (pc.at[0] * s).floor() / s;
        pc.at[1] = (pc.at[1] * s).floor() / s;
        pc.at[2] = pc.at[2].max(1.0) + 1.0 / s;
        pc.at[3] = pc.at[3].max(1.0) + 1.0 / s;
        if self.want.is_none() { self.pieces.push(pc); return None; }
        if self.want != Some(pc.id) { return None; }
        let pm = self.pm.as_deref_mut()?;
        Some(G { pm, ox: pc.at[0], oy: pc.at[1], s: s * self.k })
    }
    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, id: u8) { if self.want.is_none() { self.hits.push((x, y, w, h, id)); } }
}

/// a piece's canvas: drawn on in the screen's own places (logical)
struct G<'g, 'b> { pm: &'g mut PixmapMut<'b>, ox: f32, oy: f32, s: f32 }
impl G<'_, '_> {
    fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) { Painter::pill(self.pm, (x - self.ox) * self.s, (y - self.oy) * self.s, w * self.s, h * self.s, r * self.s, col); }
    /// as given, whatever the style (a dot, a ring, a record)
    fn plain(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) { Painter::pill_plain(self.pm, (x - self.ox) * self.s, (y - self.oy) * self.s, w * self.s, h * self.s, r * self.s, col); }
    fn ring(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, col: Color) { Painter::ring_plain(self.pm, (x - self.ox) * self.s, (y - self.oy) * self.s, w * self.s, h * self.s, r * self.s, width * self.s, col); }
    /// text from `x`, its middle at `mid`; where it ends
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, p: &mut Painter, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 { p.text_k(self.pm, t, (x - self.ox) * self.s, (mid - self.oy) * self.s, px * self.s, col, k) / self.s + self.ox }
    /// text with its middle at `cx`
    #[allow(clippy::too_many_arguments)]
    fn mid(&mut self, p: &mut Painter, t: &str, cx: f32, mid: f32, px: f32, col: Color, k: u8) { let w = tw(p, t, px, k, self.s); self.text(p, t, cx - w / 2.0, mid, px, col, k); }
    /// text ending at `x`
    #[allow(clippy::too_many_arguments)]
    fn right(&mut self, p: &mut Painter, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) { let w = tw(p, t, px, k, self.s); self.text(p, t, x - w, mid, px, col, k); }
    fn icon(&mut self, p: &mut Painter, name: &str, cx: f32, cy: f32, px: f32, col: Color) {
        let g = crate::glyphs::icon(name).to_string();
        let w = tw(p, &g, px, 1, self.s);
        self.text(p, &g, cx - w / 2.0, cy, px, col, 1);
    }
    /// a picture filling the box (cut to fill), its corners rounded by `r`
    fn pic(&mut self, pic: &Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, turn: f32) {
        let s = self.s;
        let (x, y, w, h) = ((x - self.ox) * s, (y - self.oy) * s, w * s, h * s);
        let k = (w / pic.width() as f32).max(h / pic.height() as f32);
        let (dx, dy) = (x + (w - pic.width() as f32 * k) / 2.0, y + (h - pic.height() as f32 * k) / 2.0);
        let mut mask = tiny_skia::Mask::new(self.pm.width(), self.pm.height());
        if let Some(m) = &mut mask {
            // (round: a circle whatever the style; else the style's own corners)
            if r * s * 2.0 >= w.min(h) - 0.5 { if let Some(c) = tiny_skia::PathBuilder::from_circle(x + w / 2.0, y + h / 2.0, w.min(h) / 2.0) { m.fill_path(&c, tiny_skia::FillRule::Winding, true, Transform::identity()); } }
            else { crate::draw::box_mask(m, x, y, w, h, r * s); }
        }
        let t = Transform::from_row(k, 0.0, 0.0, k, dx, dy).post_rotate_at(turn, x + w / 2.0, y + h / 2.0);
        self.pm.draw_pixmap(0, 0, pic.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, t, mask.as_ref());
    }
}
fn tw(p: &mut Painter, t: &str, px: f32, k: u8, s: f32) -> f32 { p.width_k(t, px * s, k) / s }
fn fade(mut c: Color, k: f32) -> Color { c.set_alpha((c.alpha() * k).clamp(0.0, 1.0)); c }

/// where the drawing's places are on this screen: its size by the screen's height (by its width on
/// a tall one), corners kept to their corner and the middle to the middle
#[derive(Clone, Copy)]
struct U { z: f32, w: f32, h: f32, dx: f32, dy: f32 }
impl U {
    fn of(v: &View) -> U { U { z: ((v.lh / 810.0).min(v.lw / 1440.0) * v.fit.0).max(0.05), w: v.lw, h: v.lh, dx: v.fit.1 * v.lw, dy: v.fit.2 * v.lh } }
    fn l(&self, x: f32) -> f32 { x * self.z }
    fn r(&self, x: f32) -> f32 { self.w - (1440.0 - x) * self.z }
    fn c(&self, x: f32) -> f32 { self.w / 2.0 + self.dx + (x - 720.0) * self.z }
    fn t(&self, y: f32) -> f32 { y * self.z }
    fn b(&self, y: f32) -> f32 { self.h - (810.0 - y) * self.z }
    fn m(&self, y: f32) -> f32 { self.h / 2.0 + self.dy + (y - 405.0) * self.z }
}

/// the colours: the accent and its ink, text and dimmer text, panels (they follow Transparency,
/// never so far that what's on them can't be read), what stands on a panel, and its tiles
struct Ink { text: Color, sub: Color, accent: Color, on_accent: Color, danger: Color, on_danger: Color, panel: Color, raised: Color, card: Color, tile: Color, good: Color, ground: Color }
fn inks(p: &Painter) -> Ink {
    let f = p.colors.frame;
    let see = p.colors.see.clamp(0.5, 1.0);
    Ink {
        text: p.colors.text,
        sub: p.colors.m("on_surface_variant", (160, 160, 160), 1.0),
        accent: p.colors.accent,
        on_accent: p.colors.m("on_primary", (0, 0, 0), 1.0),
        danger: p.colors.m("error", (255, 180, 171), 1.0),
        on_danger: p.colors.m("on_error", (255, 255, 255), 1.0),
        panel: crate::draw::c(f.0, f.1, f.2, (see * 255.0).round() as u8),
        raised: p.colors.m("surface_container_high", (35, 35, 35), 1.0),
        card: p.colors.m("surface_container_high", (35, 35, 35), see),
        ground: crate::draw::c(f.0, f.1, f.2, 255),
        tile: p.colors.m("surface_container_highest", (53, 53, 53), 1.0),
        good: p.colors.m("tertiary", (160, 220, 170), 1.0),
    }
}

fn time(v: &View) -> String { crate::clockfmt::hm_as(crate::clockfmt::h12(), v.hms.0, v.hms.1) }
fn date() -> String { crate::stats::long_date() }
fn sky(v: &View) -> Option<String> { v.weather.map(|w| format!("{}{} {}", w.temp.round(), crate::desk::unit(), crate::i18n::tr(crate::desk::describe(w.code)).to_lowercase())) }

/// what there is to say just now, and how (0 plain, 1 something's wrong, 2 all is well): a wrong
/// password, the check running, a button being held, the finger, Caps Lock
fn status(v: &View) -> Option<(String, u8)> {
    use crate::i18n::tr;
    if !v.message.is_empty() { return Some((tr(v.message).to_string(), 1)); }
    if v.checking { return Some((tr("Checking…").to_string(), 0)); }
    if let Some((id, _, _)) = v.hold { return Some((tr(crate::power::word(match id { SLEEP => "Hold to sleep", REBOOT => "Hold to restart", _ => "Hold to power off" })).to_string(), 0)); }
    if v.fp.there {
        match v.fp.st { 2 if v.fp.t < 2.5 => return Some((tr("That finger isn't known").to_string(), 1)), 3 => return Some((tr("Welcome back").to_string(), 2)), _ => {} }
    }
    if v.caps { return Some((tr("Caps Lock is on").to_string(), 0)); }
    None
}
fn status_ink(ink: &Ink, how: u8) -> Color { match how { 1 => ink.danger, 2 => ink.good, _ => ink.sub } }

/// the dots typed and the caret from `x`; with nothing typed, what there is to say (or `hint`;
/// None: nothing, it's said elsewhere)
#[allow(clippy::too_many_arguments)]
fn typed(g: &mut G, p: &mut Painter, v: &View, ink: &Ink, x: f32, mid: f32, px: f32, room: f32, hint: Option<&str>) {
    let s = g.s;
    let one = tw(p, "●", px, 0, s).max(1.0);
    let n = v.typed.min(((room - 8.0) / one).max(1.0) as usize).min(32);
    let col = if v.checking { ink.sub } else { ink.text };
    // (a little picture in Settings: as it stands, nothing of the real box's motion touched)
    if v.still {
        let e = g.text(p, &"●".repeat(n), x, mid, px, col, 0);
        g.plain(e + 2.0, mid - px * 0.62, (px * 0.1).max(1.5), px * 1.24, 0.0, ink.accent);
        if let (Some(hint), 0) = (hint, v.typed) { let (t, how) = status(v).unwrap_or((hint.to_string(), 0)); g.text(p, &t, x + 6.0, mid, px * 0.94, status_ink(ink, how), 0); }
        return;
    }
    let id = crate::draw::mid("typed-lock", 0);
    let caret = p.typed(g.pm, id, &"●".repeat(n), (x - g.ox) * s, (mid - g.oy) * s, px * s, col, 0);
    if !v.checking { Painter::pill_plain(g.pm, caret + if n > 0 { 2.0 * s } else { 0.0 }, (mid - g.oy - px * 0.62) * s, (px * 0.1).max(1.5) * s, px * 1.24 * s, 0.0, ink.accent); }
    let Some(hint) = hint else { return };
    let a = crate::typed::hint(id, v.typed == 0);
    if a > 0.01 {
        let (t, how) = status(v).unwrap_or((hint.to_string(), 0));
        let t = p.fit(&t, px * 0.94 * s, 0, (room - 10.0) * s);
        crate::stir::words(p, g.pm, "lhint", &t, x + 6.0 - g.ox, mid - g.oy, px * 0.94, fade(status_ink(ink, how), a), 0, 0.0, false, s);
    }
}

/// how much of the light of being pointed at button `id` has (a little picture in Settings: at once)
fn lit(v: &View, id: u8) -> f32 { let on = v.hover == Some(id); if v.still { on as u8 as f32 } else { crate::stir::lit(&format!("lk{id}"), on) } }
/// button `id`'s box as it's drawn: pressed, it gives a little
fn give(v: &View, id: u8, x: f32, y: f32, d: f32) -> (f32, f32, f32) {
    let k = if v.still || v.hover != Some(id) { 1.0 } else { crate::stir::give() };
    (x + d * (1.0 - k) / 2.0, y + d * (1.0 - k) / 2.0, d * k)
}
/// button `id`'s icon: another one, and it turns into it
#[allow(clippy::too_many_arguments)]
fn icon_of(g: &mut G, p: &mut Painter, v: &View, id: u8, name: &str, cx: f32, cy: f32, px: f32, col: Color) {
    let kind = format!("li{id}");
    if v.still || crate::stir::turn(&kind, name, 260.0).0.is_none() { g.icon(p, name, cx, cy, px, col); return; }
    crate::stir::icon(p, g.pm, &kind, name, cx - g.ox, cy - g.oy, px, col, false, g.s);
}
/// one of the song's buttons: a disc with its icon
#[allow(clippy::too_many_arguments)]
fn song_button(g: &mut G, p: &mut Painter, v: &View, id: u8, name: &str, x: f32, y: f32, d: f32, px: f32, fill: Color, on: Color) {
    let k = lit(v, id);
    let (bx, by, bd) = give(v, id, x, y, d);
    g.plain(bx, by, bd, bd, bd / 2.0, fill);
    if k > 0.004 { g.plain(bx, by, bd, bd, bd / 2.0, fade(on, 0.12 * k)); }
    icon_of(g, p, v, id, name, x + d / 2.0, y + d / 2.0, px * bd / d, on);
}

/// the arrow that sends the password (the check running: an hourglass)
#[allow(clippy::too_many_arguments)]
fn go(g: &mut G, p: &mut Painter, v: &View, ink: &Ink, x: f32, y: f32, d: f32, r: f32, fill: Option<Color>, on: Color, ipx: f32) {
    if !has(v, "arrow") { return; }
    let k = lit(v, GO);
    let (cx, cy) = (x + d / 2.0, y + d / 2.0);
    let (x, y, bd) = give(v, GO, x, y, d);
    if let Some(f) = fill { g.pill(x, y, bd, bd, r, f); }
    if k > 0.004 { g.pill(x, y, bd, bd, r, fade(ink.text, 0.14 * k)); }
    icon_of(g, p, v, GO, if v.checking { "hourglass_top" } else { "arrow_forward" }, cx, cy, ipx * bd / d, on);
}

const POWER: [(&str, u8); 3] = [("bedtime", SLEEP), ("restart_alt", REBOOT), ("power_settings_new", OFF)];
/// where sleep, restart and power off are pressed. `step`: from one to the next
fn power_hits(ps: &mut Pass, v: &View, x: f32, y: f32, d: f32, step: (f32, f32)) { if !has(v, "power") { return; } for (i, (_, id)) in POWER.into_iter().enumerate() { ps.hit(x + step.0 * i as f32, y + step.1 * i as f32, d, d, id); } }
fn power_key(v: &View) -> String { format!("{}|{:?}|{:?}", v.parts, v.hover.filter(|h| matches!(*h, SLEEP | REBOOT | OFF)), v.hold.map(|h| h.0)) }
/// sleep, restart, power off: each held for a second to do; it fills from the left meanwhile.
/// `edge`: outlined only
#[allow(clippy::too_many_arguments)]
fn power(g: &mut G, p: &mut Painter, v: &View, ink: &Ink, x: f32, y: f32, d: f32, step: (f32, f32), r: f32, fill: Color, edge: Option<Color>, ipx: f32) {
    if !has(v, "power") { return; }
    for (i, (ic, id)) in POWER.into_iter().enumerate() {
        let (bx, by) = (x + step.0 * i as f32, y + step.1 * i as f32);
        let k = lit(v, id);
        let (qx, qy, qd) = give(v, id, bx, by, d);
        match edge { Some(e) => g.ring(qx, qy, qd, qd, qd / 2.0, (d / 22.0).max(1.0), e), None => g.pill(qx, qy, qd, qd, r, fill) }
        if k > 0.004 { g.pill(qx, qy, qd, qd, r, fade(ink.text, 0.1 * k)); }
        let level = match v.hold { Some((h, _, l)) if h == id => l.clamp(0.0, 1.0), _ => 0.0 };
        g.icon(p, ic, bx + d / 2.0, by + d / 2.0, ipx, ink.text);
        if level > 0.001 {
            // (drawn once more in red on the side: shown as far as it has filled)
            let s = g.s;
            let px = ((d * s).ceil() as u32).max(1);
            if let Some(mut red) = Pixmap::new(px, px) {
                {
                    let mut rm = red.as_mut();
                    let mut rg = G { pm: &mut rm, ox: 0.0, oy: 0.0, s };
                    rg.pill(0.0, 0.0, d, d, r, ink.danger);
                    rg.icon(p, ic, d / 2.0, d / 2.0, ipx, ink.on_danger);
                }
                let (rw, cut) = (px as usize, ((d * level) * s).round() as usize);
                for row in red.data_mut().chunks_exact_mut(rw * 4) { row[cut.min(rw) * 4..].fill(0); }
                crate::draw::blit_over(g.pm, &red, ((bx - g.ox) * s).round() as i32, ((by - g.oy) * s).round() as i32, None);
            }
        }
    }
}

/// your picture in a circle (none: a person)
fn face(g: &mut G, p: &mut Painter, v: &View, ink: &Ink, x: f32, y: f32, d: f32) {
    if !has(v, "face") { return; }
    match v.avatar {
        Some(a) => g.pic(a, x, y, d, d, d / 2.0, 0.0),
        None => { g.plain(x, y, d, d, d / 2.0, ink.tile); g.icon(p, "person", x + d / 2.0, y + d / 2.0, d * 0.5, ink.text); }
    }
}

/// the battery and the network, ending at `right`
#[allow(clippy::too_many_arguments)]
fn corner(g: &mut G, p: &mut Painter, v: &View, ink: &Ink, right: f32, mid: f32, z: f32, net: bool) {
    let mut x = right;
    if net && !v.net.is_empty() { g.icon(p, v.net, x - 10.0 * z, mid, 20.0 * z, ink.text); x -= 30.0 * z; }
    // (this computer's own battery: a mouse's or a controller's isn't the lock screen's business)
    let b = crate::wfaces::battery();
    if b.present && b.name == "Battery" {
        let t = format!("{}%", (b.level * 100.0).round() as u32);
        let w = tw(p, &t, 14.0 * z, 0, g.s);
        g.text(p, &t, x - w, mid, 14.0 * z, ink.text, 0);
        g.icon(p, if b.charging { "battery_charging_full" } else { "battery_full" }, x - w - 20.0 * z, mid, 20.0 * z, ink.text);
    }
}
fn corner_key(v: &View) -> String { let b = crate::wfaces::battery(); format!("{}|{}|{}|{}", v.net, b.present, (b.level * 100.0).round(), b.charging) }

/// today's events with a time, by the minute of the day: looked up again once a minute
fn events() -> Vec<(u32, String)> {
    use std::sync::Mutex;
    static KEPT: Mutex<Option<(String, Vec<(u32, String)>)>> = Mutex::new(None);
    let key = format!("{}|{}", crate::stats::long_date(), crate::stats::clock_parts().0.1);
    let mut g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, list)) = g.as_ref() { if *k == key { return list.clone(); } }
    let mut list = Vec::new();
    if let Some(book) = crate::ics::book() {
        let d = crate::wfaces::today();
        let day = crate::ics::day_of(d.year, d.mon as u32 + 1, d.mday);
        if let Some(items) = crate::ics::days(&book.events, day, day, &crate::ics::here).remove(&day) {
            for it in items { if let Some(sec) = it.sec { list.push((sec / 60, it.title)); } }
        }
    }
    *g = Some((key, list.clone()));
    list
}

fn run(d: Design, p: &mut Painter, v: &View, ps: &mut Pass) {
    match d {
        Design::Tuner => tuner(p, v, ps),
        Design::Outline => outline(p, v, ps),
        Design::Record => record(p, v, ps),
        Design::Rail => rail(p, v, ps),
        Design::Dots => dots(p, v, ps),
        Design::Porthole => porthole(p, v, ps),
        Design::Away => away(p, v, ps),
        Design::Slab => slab(p, v, ps, true),
        Design::Dunes => dunes(p, v, ps),
    }
}
/// its pieces, the first undermost, and its buttons: each part where it was put
pub fn layout(d: Design, p: &mut Painter, v: &View) -> (Vec<Piece>, Vec<Hit>) { let (a, b, _) = laid(d, p, v); (a, b) }

/// a part on a screen: which, its box (logical), how big it's drawn, and where that puts it
#[derive(Clone, Copy, Debug)]
pub struct Spot { pub g: usize, pub at: [f32; 4], pub put: Put }

fn laid(d: Design, p: &mut Painter, v: &View) -> (Vec<Piece>, Vec<Hit>, Vec<Spot>) {
    let mut ps = Pass { s: v.s, k: 1.0, want: None, pm: None, pieces: Vec::new(), hits: Vec::new() };
    run(d, p, v, &mut ps);
    let (mut pieces, mut hits, mut spots) = (ps.pieces, ps.hits, Vec::new());
    let (lw, lh) = (v.lw, v.lh);
    for (i, g) in groups(d).iter().enumerate() {
        let put = Put { k: if g.fixed { 1.0 } else { v.places[i].k }, ..v.places[i] };
        // (none of what it shows is switched on, or it was taken away: not there, nor its buttons)
        if put.off && !g.stays || !g.needs.is_empty() && !g.needs.iter().any(|w| has(v, w)) {
            pieces.retain(|q| !g.pieces.contains(&q.id));
            hits.retain(|h| group_of(d, h.4) != g.id);
            continue;
        }
        let Some(b) = pieces.iter().filter(|q| g.pieces.contains(&q.id)).map(|q| q.at).reduce(|a, b| { let (x, y) = (a[0].min(b[0]), a[1].min(b[1])); [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y] }) else { continue };
        // (the round window is a hole in the backdrop: it's laid out where it was put, the ring with it)
        let own = d == Design::Porthole && g.id == "window";
        if put == Put::HOME || own {
            let put = if own { let (x, y, r) = window(lw, lh, v.fit); let (nx, ny, nr, _) = window_put(lw, lh, v.fit, put); Put { x: (nx - x) / lw, y: (ny - y) / lh, k: nr / r, off: false } } else { put };
            spots.push(Spot { g: i, at: b, put });
            continue;
        }
        let ([mut x, mut y], k) = put_box(b, put, lw, lh);
        // (on the grid of dots: by whole dots)
        if d == Design::Dots && g.fixed {
            let q = pitch(v);
            // (never half a dot past an edge)
            let snap = |v: f32, home: f32, size: f32, room: f32| { let mut n = ((v - home) / q).round(); if n > 0.0 && home + n * q + size > room + 1.0 { n -= 1.0; } if n < 0.0 && home + n * q < -1.0 { n += 1.0; } home + n * q };
            (x, y) = (snap(x, b[0], b[2], lw), snap(y, b[1], b[3], lh));
        }
        let on = |n: f32| (n * v.s).round() / v.s;
        let (x, y) = (on(x), on(y));
        for q in pieces.iter_mut().filter(|q| g.pieces.contains(&q.id)) { q.at = [on(x + (q.at[0] - b[0]) * k), on(y + (q.at[1] - b[1]) * k), q.at[2] * k, q.at[3] * k]; q.k = k; }
        for h in hits.iter_mut().filter(|h| group_of(d, h.4) == g.id) { *h = (x + (h.0 - b[0]) * k, y + (h.1 - b[1]) * k, h.2 * k, h.3 * k, h.4); }
        let at = [x, y, b[2] * k, b[3] * k];
        spots.push(Spot { g: i, at, put: Put { x: (at[0] + at[2] / 2.0 - b[0] - b[2] / 2.0) / lw, y: (at[1] + at[3] / 2.0 - b[1] - b[3] / 2.0) / lh, k, off: false } });
    }
    (pieces, hits, spots)
}
/// how far apart the Dots' dots are (logical)
fn pitch(v: &View) -> f32 { grid((v.lw * v.s).round() as u32, (v.lh * v.s).round() as u32, v.fit.0).0 as f32 / v.s }
/// the same on a screen of that size (the editor's arrow keys; a pixel, where the design has no grid)
pub fn step(d: Option<Design>, lw: f32, lh: f32, s: f32) -> f32 { if d != Some(Design::Dots) { return 1.0; } grid((lw * s).round() as u32, (lh * s).round() as u32, fit().0).0 as f32 / s }
/// the piece `id` drawn on its own picture (its size: the piece's, times the scale), `k` times as big
pub fn paint(d: Design, id: u8, k: f32, p: &mut Painter, pm: &mut PixmapMut, v: &View) {
    let mut ps = Pass { s: v.s, k, want: Some(id), pm: Some(pm), pieces: Vec::new(), hits: Vec::new() };
    run(d, p, v, &mut ps);
}

// ── 2 Tuner: the time over a dial that slides under a needle ──

fn tuner(p: &mut Painter, v: &View, ps: &mut Pass) {
    let (u, ink) = (U::of(v), inks(p));
    let z = u.z;
    let cx = u.c(720.0);
    let t = time(v);
    let tpx = 136.0 * z;
    let w = tw(p, &t, tpx, 0, v.s);
    if has(v, "time") { if let Some(mut g) = ps.piece(pc(1, format!("t|{t}"), [cx - w / 2.0 - 8.0, u.m(74.0), w + 16.0, 140.0 * z]).turns()) { g.mid(p, &t, cx, u.m(74.0 + 70.0), tpx, ink.text, 0); } }
    // the dial, today's events hanging over it at their hour
    let evs = if has(v, "events") { events() } else { Vec::new() };
    let now = (v.hms.0 * 60 + v.hms.1) as f32;
    let hour = 132.0 * z;
    if let Some(mut g) = ps.piece(pc(2, format!("d|{now}|{evs:?}|{}", crate::clockfmt::h12()), [0.0, u.m(252.0), u.w, 146.0 * z]).turns()) {
        let ty = u.m(318.0);
        let reach = (u.w / 2.0 / hour * 6.0).ceil() as i32 + 1;
        let near = (now / 10.0).round() as i32;
        let h12 = crate::clockfmt::h12();
        for k in near - reach..=near + reach {
            let mins = (k * 10).rem_euclid(1440);
            let x = crate::wclocks::dial_x(cx, hour, now, mins as f32);
            if x < -hour || x > u.w + hour { continue; }
            if mins % 60 == 0 {
                g.plain(x - 1.5 * z, ty, 3.0 * z, 34.0 * z, 1.5 * z, ink.text);
                let hr = mins as u32 / 60;
                let label = if h12 { (if hr % 12 == 0 { 12 } else { hr % 12 }).to_string() } else { format!("{hr:02}") };
                g.mid(p, &label, x, ty + 66.0 * z, 19.0 * z, fade(ink.text, 0.88), 0);
            } else { g.plain(x - 0.75 * z, ty + 14.0 * z, (1.5 * z).max(1.0 / v.s), 14.0 * z, 0.75 * z, fade(ink.text, 0.55)); }
        }
        let mut last = f32::MIN;
        for (mins, title) in &evs {
            let x = crate::wclocks::dial_x(cx, hour, now, *mins as f32);
            let title = p.fit(title, 13.0 * z * v.s, 0, 150.0 * z * v.s);
            let lw = tw(p, &title, 13.0 * z, 0, v.s) + (14.0 * 2.0 + 16.0 + 8.0) * z;
            if x - lw / 2.0 < last + 8.0 * z || x < -lw || x > u.w + lw { continue; }
            last = x + lw / 2.0;
            let ly = u.m(252.0);
            g.pill(x - lw / 2.0, ly, lw, 34.0 * z, 17.0 * z, ink.panel);
            g.icon(p, "event", x - lw / 2.0 + 22.0 * z, ly + 17.0 * z, 16.0 * z, ink.text);
            g.text(p, &title, x - lw / 2.0 + 38.0 * z, ly + 17.0 * z, 13.0 * z, ink.text, 0);
            g.plain(x - z, ly + 34.0 * z, 2.0 * z, 22.0 * z, 0.0, fade(ink.text, 0.5));
        }
        // (its outer 14 % at each end: fading to nothing)
        let (pw, ph) = (g.pm.width() as usize, g.pm.height() as usize);
        let band = (pw as f32 * 0.14).max(1.0);
        let data = g.pm.data_mut();
        for x in 0..pw {
            let k = ((x as f32 + 0.5) / band).min((pw as f32 - x as f32 - 0.5) / band).clamp(0.0, 1.0);
            if k >= 1.0 { continue; }
            let k = (k * 256.0) as u32;
            for y in 0..ph { let i = (y * pw + x) * 4; for c in &mut data[i..i + 4] { *c = ((*c as u32 * k) >> 8) as u8; } }
        }
    }
    // the needle: it never moves, the time now is under it
    let foot = if v.quiet { 418.0 } else { 494.0 };
    if let Some(mut g) = ps.piece(pc(3, "n", [cx - 1.5 * z, u.m(226.0), 3.0 * z, (foot - 226.0) * z])) { g.plain(cx - 1.5 * z, u.m(226.0), 3.0 * z, (foot - 226.0) * z, 1.5 * z, ink.accent); }
    // (its boxes no wider than what's in them: they're what's held in the widget editor)
    let line_w = |p: &mut Painter, t: &str| tw(p, t, 15.0 * z, 0, v.s) + 12.0 * z;
    let under = [has(v, "date").then(date), sky(v).filter(|_| has(v, "weather"))].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
    let uw = line_w(p, &under);
    if v.quiet {
        if let Some(mut g) = ps.piece(pc(5, format!("u|{under}"), [cx - uw / 2.0, u.m(440.0), uw, 28.0 * z]).turns()) { g.mid(p, &under, cx, u.m(454.0), 15.0 * z, fade(ink.text, 0.88), 0); }
        return;
    }
    let (bx, by, bw, bh) = (u.c(500.0), u.m(494.0), 440.0 * z, 64.0 * z);
    let gx = bx + bw - 54.0 * z;
    ps.hit(gx, by + 10.0 * z, 44.0 * z, 44.0 * z, GO); if !has(v, "arrow") { ps.hits.retain(|h| h.4 != GO); }
    if let Some(mut g) = ps.piece(pc(4, box_key(v), [bx, by, bw, bh]).typing().shakes()) {
        g.pill(bx, by, bw, bh, bh / 2.0, ink.panel);
        face(&mut g, p, v, &ink, bx + 10.0 * z, by + 10.0 * z, 44.0 * z);
        let tx = if has(v, "face") { 72.0 } else { 26.0 } * z;
        typed(&mut g, p, v, &ink, bx + tx, by + bh / 2.0, 16.0 * z, gx - bx - tx - 8.0 * z, Some(&crate::i18n::trf("{}  ·  password", &[&v.user])));
        go(&mut g, p, v, &ink, gx, by + 10.0 * z, 44.0 * z, 22.0 * z, Some(ink.accent), ink.on_accent, 22.0 * z);
    }
    if let Some(mut g) = ps.piece(pc(5, format!("u|{under}"), [cx - uw / 2.0, u.m(562.0), uw, 28.0 * z]).turns()) { g.mid(p, &under, cx, u.m(576.0), 15.0 * z, fade(ink.text, 0.88), 0); }
    let (px, py, step) = (u.l(40.0), u.b(726.0), (52.0 * z, 0.0));
    power_hits(ps, v, px, py, 44.0 * z, step);
    if let Some(mut g) = ps.piece(pc(6, power_key(v), [px, py, 148.0 * z, 44.0 * z]).typing()) { power(&mut g, p, v, &ink, px, py, 44.0 * z, step, 22.0 * z, ink.panel, None, 19.0 * z); }
    if has(v, "status") { if let Some(mut g) = ps.piece(pc(7, corner_key(v), [u.r(1200.0), u.b(726.0), 200.0 * z, 44.0 * z]).turns()) { corner(&mut g, p, v, &ink, u.r(1400.0), u.b(748.0), z, true); } }
}
/// what a password box shows, as a word: the same word, the same picture
fn box_key(v: &View) -> String { format!("b|{}|{}|{:?}|{}|{}|{}", v.typed, v.checking, status(v), v.hover == Some(GO), v.avatar.is_some(), v.parts) }

// ── 3 Outline: the hours filled, the minutes only their outline, as big as the screen ──

/// text with `gap` after every letter; where it ends
#[allow(clippy::too_many_arguments)]
fn spaced(g: &mut G, p: &mut Painter, t: &str, mut x: f32, mid: f32, px: f32, col: Color, k: u8, gap: f32) -> f32 {
    for ch in t.chars() { let mut b = [0u8; 4]; x = g.text(p, ch.encode_utf8(&mut b), x, mid, px, col, k) + gap; }
    x
}
fn spaced_w(p: &mut Painter, t: &str, px: f32, k: u8, gap: f32, s: f32) -> f32 { t.chars().map(|c| { let mut b = [0u8; 4]; tw(p, c.encode_utf8(&mut b), px, k, s) + gap }).sum() }

/// what's drawn in `layer`: only its edge left, `t` pixels thick, nothing inside. (Each pixel
/// loses the least there is within `t` of it, across and then down: a clock face's own way looks
/// all round each pixel, too slow at this size)
pub fn hollow(layer: &mut Pixmap, t: f32) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let r = t.round().max(1.0) as usize;
    let a: Vec<u8> = layer.data().chunks_exact(4).map(|px| px[3]).collect();
    let mut across = vec![0u8; a.len()];
    for y in 0..h {
        let row = &a[y * w..(y + 1) * w];
        for x in 0..w {
            if row[x] == 0 { continue; }
            across[y * w + x] = if x < r || x + r >= w { 0 } else { *row[x - r..=x + r].iter().min().unwrap_or(&0) };
        }
    }
    for (i, px) in layer.data_mut().chunks_exact_mut(4).enumerate() {
        if a[i] == 0 { continue; }
        let (x, y) = (i % w, i / w);
        let inner = if y < r || y + r >= h { 0 } else { (y - r..=y + r).map(|k| across[k * w + x]).min().unwrap_or(0) };
        let keep = (a[i] - inner.min(a[i])) as u32;
        for c in px.iter_mut() { *c = (*c as u32 * keep / a[i] as u32) as u8; }
    }
}

fn outline(p: &mut Painter, v: &View, ps: &mut Pass) {
    let (u, ink) = (U::of(v), inks(p));
    let z = u.z;
    let hr = if crate::clockfmt::h12() { match v.hms.0 % 12 { 0 => 12, x => x } } else { v.hms.0 };
    let (hh, mm) = (format!("{hr:02}"), format!("{:02}", v.hms.1));
    let measure = |p: &mut Painter, px: f32| { let gap = -px * 34.0 / 520.0; (spaced_w(p, &hh, px, 3, gap, v.s), spaced_w(p, &mm, px, 3, gap, v.s), gap) };
    let mut px = 520.0 * z;
    let (mut wh, mut wm, mut gap) = measure(p, px);
    let sep = 70.0 * z;
    // (digits wider than the drawing's: smaller, so both pairs stay on the screen)
    if wh + sep + wm > u.w * 0.92 { px *= u.w * 0.92 / (wh + sep + wm); (wh, wm, gap) = measure(p, px); }
    let k = px / (520.0 * z);
    // (the digits stand closer than they're wide: the last one reaches past its own share)
    let total = wh + sep + wm;
    let (x0, top) = (u.w / 2.0 - total / 2.0, u.m(70.0 + 260.0 * (1.0 - k)));
    let (mid, high) = (top + px / 2.0, px);
    if let Some(mut g) = ps.piece(pc(1, format!("o|{hh}{mm}|{px}"), [x0 - 12.0, top, total + 24.0 - gap, high]).turns()).filter(|_| has(v, "time")) {
        spaced(&mut g, p, &hh, x0, mid, px, ink.text, 3, gap);
        // (the minutes drawn whole on the side, then all but their edge taken out)
        let s = g.s;
        if let Some(mut side) = Pixmap::new(((wm + 24.0 - gap) * s).ceil() as u32, (high * s).ceil() as u32) {
            { let mut sm = side.as_mut(); let mut sg = G { pm: &mut sm, ox: 0.0, oy: 0.0, s }; spaced(&mut sg, p, &mm, 12.0, high / 2.0, px, ink.text, 3, gap); }
            hollow(&mut side, (3.0 * z * s).max(1.5));
            crate::draw::blit_over(g.pm, &side, ((x0 + wh + sep - 12.0 - g.ox) * s).round() as i32, ((top - g.oy) * s).round() as i32, None);
        }
    }
    let left = x0 + 24.0 * z;
    let d = crate::wfaces::today();
    let (day, rest) = (crate::wfaces::day(d.wday).to_uppercase(), format!("{} {}", d.mday, crate::wfaces::month(d.mon)).to_uppercase());
    let dy = top + high + 14.0 * z;
    let dw = spaced_w(p, &day, 22.0 * z, 3, 12.0 * z, v.s) + 22.0 * z + spaced_w(p, &rest, 22.0 * z, 0, 12.0 * z, v.s);
    if let Some(mut g) = ps.piece(pc(2, format!("d|{day}|{rest}"), [left - 2.0, dy, dw + 4.0, 30.0 * z]).turns()).filter(|_| has(v, "date")) {
        let e = spaced(&mut g, p, &day, left, dy + 15.0 * z, 22.0 * z, ink.text, 3, 12.0 * z);
        spaced(&mut g, p, &rest, e + 22.0 * z, dy + 15.0 * z, 22.0 * z, ink.text, 0, 12.0 * z);
    }
    if v.quiet { return; }
    // the password is a line: the dots over it, the arrow at its end; what there is to say under it
    let (ly, lw) = (dy + 72.0 * z, 440.0 * z);
    ps.hit(left + lw - 56.0 * z, ly, 56.0 * z, 56.0 * z, GO); if !has(v, "arrow") { ps.hits.retain(|h| h.4 != GO); }
    if let Some(mut g) = ps.piece(pc(3, box_key(v), [left, ly, lw, 88.0 * z]).typing().shakes()) {
        let said = status(v);
        typed(&mut g, p, v, &ink, left, ly + 26.0 * z, 19.0 * z, lw - 72.0 * z, None);
        g.plain(left, ly + 53.0 * z, lw - 72.0 * z, 3.0 * z, 0.0, if v.wrong || !v.message.is_empty() { ink.danger } else { ink.text });
        go(&mut g, p, v, &ink, left + lw - 56.0 * z, ly, 56.0 * z, 28.0 * z, None, ink.text, 30.0 * z);
        if let Some((t, how)) = said { g.text(p, &t, left, ly + 74.0 * z, 14.0 * z, if how == 0 { ink.text } else { status_ink(&ink, how) }, 0); }
    }
    let right = x0 + total - 24.0 * z;
    let (pw, step) = (152.0 * z, (54.0 * z, 0.0));
    let who = if has(v, "name") { v.user } else { "" };
    let nw = tw(p, who, 16.0 * z, 0, v.s);
    power_hits(ps, v, right - pw, ly + 12.0 * z, 44.0 * z, step);
    if let Some(mut g) = ps.piece(pc(4, format!("p|{}|{who}", power_key(v)), [right - pw - 20.0 * z - nw - 4.0, ly + 12.0 * z, pw + 24.0 * z + nw, 44.0 * z]).typing()) {
        g.text(p, who, right - pw - 20.0 * z - nw, ly + 34.0 * z, 16.0 * z, ink.text, 0);
        power(&mut g, p, v, &ink, right - pw, ly + 12.0 * z, 44.0 * z, step, 22.0 * z, Color::TRANSPARENT, Some(fade(ink.text, 0.6)), 19.0 * z);
    }
}

// ── 4 Record: the playing song as the lock screen ──

fn clock_time(t: f64) -> String { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) }

fn record(p: &mut Painter, v: &View, ps: &mut Pass) {
    // (nothing playing, or not to be shown: the record stays in its sleeve and the time stands beside it)
    let idle = v.media.title.is_empty() || crate::settings::get("lock.media").as_bool() == Some(false);
    let none = crate::widgets::Media::default();
    let v = &if idle { View { media: &none, art: None, lyrics: &[], line: None, ..*v } } else { View { ..*v } };
    let (u, ink) = (U::of(v), inks(p));
    let z = u.z;
    let of = crate::songline::Of::Shell;
    let anim = crate::draw::animations_on() && !v.still;
    // the record, half out of its sleeve while it plays
    let out = if idle { 0.0 } else if v.still { 1.0 } else { crate::songline::out(of) };
    let (dx, dy, dd) = (u.c(300.0) - (1.0 - out) * 150.0 * z, u.m(130.0), 520.0 * z);
    let sliding = anim && crate::songline::sliding(of);
    if let Some(mut g) = ps.piece(pc(1, "disc", [dx, dy, dd, dd]).moves(sliding)) {
        let s = g.s;
        let f = p.colors.frame;
        let dark = crate::draw::c((f.0 as f32 * 0.5) as u8, (f.1 as f32 * 0.5) as u8, (f.2 as f32 * 0.5) as u8, 255);
        g.plain(dx, dy, dd, dd, dd / 2.0, fade(ink.text, 0.22));
        g.plain(dx + z, dy + z, dd - 2.0 * z, dd - 2.0 * z, dd / 2.0 - z, dark);
        let (cx, cy, k) = ((dd / 2.0) * s, (dd / 2.0) * s, dd / 200.0 * s);
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        // (the grooves, every third a little brighter)
        for r in (40..98).step_by(3) {
            let Some(c) = tiny_skia::PathBuilder::from_circle(cx, cy, r as f32 * k) else { continue };
            paint.set_color(fade(ink.text, if r % 9 == 0 { 0.14 } else { 0.05 }));
            g.pm.stroke_path(&c, &paint, &tiny_skia::Stroke { width: (0.8 * k).max(0.6), ..Default::default() }, Transform::identity(), None);
        }
        // (the light on it: it stays where it is while the record turns)
        for (a0, a1, al) in [(-128.0f32, -100.0f32, 0.1f32), (52.0, 80.0, 0.07)] {
            let mut pb = tiny_skia::PathBuilder::new();
            pb.move_to(cx, cy);
            let mut a = a0;
            while a <= a1 { pb.line_to(cx + 99.0 * k * a.to_radians().cos(), cy + 99.0 * k * a.to_radians().sin()); a += 2.0; }
            pb.close();
            if let Some(path) = pb.finish() { paint.set_color(fade(ink.text, al)); g.pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); }
        }
    }
    // its label: the cover again, turning with the song
    let (ld, lc) = (dd * 0.34, (dx + dd / 2.0, dy + dd / 2.0));
    let playing = v.media.playing && anim && !idle;
    if let Some(mut g) = ps.piece(pc(2, format!("label|{}|{}", v.media.title, v.art.is_some()), [lc.0 - ld / 2.0, lc.1 - ld / 2.0, ld, ld]).turns().live(33, playing).moves(sliding)) {
        let turn = if v.still { 20.0 } else { ((crate::songline::spun(of) * 45.0 - crate::songline::wound(of) * 360.0) % 360.0) as f32 };
        let (x, y) = (lc.0 - ld / 2.0, lc.1 - ld / 2.0);
        match v.art {
            Some(a) => g.pic(a, x, y, ld, ld, ld / 2.0, turn),
            None => {
                g.plain(x, y, ld, ld, ld / 2.0, fade(ink.text, 0.85));
                // (no cover: two marks that go round)
                let (c, r) = (turn.to_radians().cos(), turn.to_radians().sin());
                for sgn in [1.0, -1.0] { g.plain(lc.0 + sgn * c * ld * 0.4 - 3.0 * z, lc.1 + sgn * r * ld * 0.4 - 3.0 * z, 6.0 * z, 6.0 * z, 3.0 * z, ink.raised); }
            }
        }
        let (i, hole) = (ld * 21.0 / 34.0, ld * 4.0 / 34.0);
        g.plain(lc.0 - i / 2.0, lc.1 - i / 2.0, i, i, i / 2.0, ink.raised);
        g.plain(lc.0 - hole / 2.0, lc.1 - hole / 2.0, hole, hole, hole / 2.0, ink.ground);
    }
    let (cx0, cy0, cd) = (u.c(90.0), u.m(150.0), 480.0 * z);
    if let Some(mut g) = ps.piece(pc(3, format!("cover|{}|{}|{}", v.media.title, v.media.art.as_deref().unwrap_or(""), v.art.is_some()), [cx0, cy0, cd, cd]).turns()) {
        match v.art {
            Some(a) => g.pic(a, cx0, cy0, cd, cd, 20.0 * z, 0.0),
            None => { g.pill(cx0, cy0, cd, cd, 20.0 * z, ink.raised); g.icon(p, "album", cx0 + cd / 2.0, cy0 + cd / 2.0, 150.0 * z, ink.sub); }
        }
    }
    let t = time(v);
    let dt = date();
    if idle {
        let (x, w) = (u.c(690.0), 660.0 * z);
        let (big, px) = (p.fit(&dt, 30.0 * z * v.s, 0, w * v.s), 156.0 * z);
        let (on, day) = (has(v, "time"), has(v, "date"));
        // (one of them alone: in the middle beside the sleeve)
        let (ty, dy) = (if day { 360.0 } else { 390.0 }, if on { 476.0 } else { 390.0 });
        if (on || day) && let Some(mut g) = ps.piece(pc(4, format!("big|{t}|{big}|{on}|{day}"), [x, u.m(262.0), w, 256.0 * z]).turns()) {
            if on { g.text(p, &t, x, u.m(ty), px, ink.text, 3); }
            if day { g.text(p, &big, x + if on { 6.0 * z } else { 0.0 }, u.m(dy), 30.0 * z, ink.sub, 0); }
        }
    }
    let right = u.r(1360.0);
    let cw = tw(p, &t, 52.0 * z, 3, v.s).max(tw(p, &dt, 15.0 * z, 0, v.s)) + 8.0 * z;
    if !idle && let Some(mut g) = ps.piece(pc(4, format!("t|{t}|{dt}"), [right - cw, u.t(50.0), cw + 4.0, 96.0 * z]).turns()) {
        if has(v, "time") { g.right(p, &t, right, u.t(84.0), 52.0 * z, ink.text, 3); }
        if has(v, "date") { g.right(p, &dt, right, u.t(124.0), 15.0 * z, ink.sub, 0); }
    }
    // the song: its name, who by, the line being sung between the one before and the one after
    let (x, w) = (u.c(880.0), 480.0 * z);
    let top = u.m(226.0);
    let near: Vec<(String, bool)> = match (v.lyrics.is_empty() || !has(v, "lyrics"), v.line) {
        (true, _) => Vec::new(),
        (false, Some(i)) => [i.checked_sub(1), Some(i), Some(i + 1)].into_iter().flatten().filter_map(|k| v.lyrics.get(k).map(|l| (l.1.clone(), k == i))).collect(),
        (false, None) => v.lyrics.first().map(|l| (l.1.clone(), false)).into_iter().collect(),
    };
    let words_h = 65.0 * z + if near.is_empty() { 30.0 * z } else { 30.0 * z + near.iter().map(|l| if l.1 { 35.0 } else { 29.0 } * z).sum::<f32>() + 26.0 * z };
    if !idle && let Some(mut g) = ps.piece(pc(5, format!("w|{}|{}|{near:?}", v.media.title, v.media.artist), [x, top, w, words_h]).turns()) {
        let title = p.fit(&v.media.title, 34.0 * z * g.s, 3, w * g.s);
        g.text(p, &title, x, top + 21.0 * z, 34.0 * z, ink.text, 3);
        let artist = p.fit(&v.media.artist, 18.0 * z * g.s, 0, w * g.s);
        g.text(p, &artist, x, top + 54.0 * z, 18.0 * z, ink.sub, 0);
        let mut y = top + 95.0 * z;
        for (line, now) in &near {
            let (px, k, col, lh) = if *now { (21.0 * z, 3, ink.text, 35.0 * z) } else { (16.0 * z, 0, fade(ink.sub, 0.85), 29.0 * z) };
            let line = p.fit(line, px * g.s, k, w * g.s);
            g.text(p, &line, x, y + lh / 2.0 - 4.0 * z, px, col, k);
            y += lh;
        }
    }
    let ly = top + words_h;
    let frac = if v.media.len > 0.0 { (v.media.pos / v.media.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let waves = (playing && crate::songline::waves(of)) || (anim && crate::songline::going_back(of));
    if !idle && let Some(mut g) = ps.piece(pc(6, format!("l|{}|{}|{}", v.media.pos as i64, v.media.len as i64, v.media.playing), [x, ly, w, 54.0 * z]).live(33, waves)) {
        crate::songline::line(g.pm, of, x - g.ox, ly + 12.0 * z - g.oy, w, frac, 3.5 * z, g.s, ink.accent, fade(ink.text, 0.25));
        g.plain(x + (w * frac - 2.5 * z).clamp(0.0, w - 5.0 * z), ly, 5.0 * z, 24.0 * z, 2.5 * z, ink.accent);
        g.text(p, &clock_time(v.media.pos), x, ly + 40.0 * z, 13.0 * z, ink.sub, 0);
        if v.media.len > 0.0 { g.right(p, &clock_time(v.media.len), x + w, ly + 40.0 * z, 13.0 * z, ink.sub, 0); }
    }
    if v.quiet { return; }
    let by = ly + 68.0 * z;
    if has(v, "buttons") && !idle {
    let buttons = [(PREV, "skip_previous", x, by + 8.0 * z, 52.0 * z), (PLAY, if v.media.playing { "pause" } else { "play_arrow" }, x + 66.0 * z, by, 68.0 * z), (NEXT, "skip_next", x + 148.0 * z, by + 8.0 * z, 52.0 * z)];
    for b in &buttons { ps.hit(b.2, b.3, b.4, b.4, b.0); }
    if let Some(mut g) = ps.piece(pc(7, format!("c|{}|{:?}", v.media.playing, v.hover.filter(|h| (PREV..=NEXT).contains(h))), [x, by, 200.0 * z, 68.0 * z])) {
        for (id, ic, bx, yy, d) in buttons {
            let big = id == PLAY;
            song_button(&mut g, p, v, id, ic, bx, yy, d, if big { 30.0 } else { 26.0 } * z, if big { ink.accent } else { ink.tile }, if big { ink.on_accent } else { ink.text });
        }
    }
    }
    let (bx, bby, bw, bh) = (cx0, u.m(706.0), cd, 60.0 * z);
    let gx = bx + bw - 50.0 * z;
    ps.hit(gx, bby + 10.0 * z, 40.0 * z, 40.0 * z, GO); if !has(v, "arrow") { ps.hits.retain(|h| h.4 != GO); }
    if let Some(mut g) = ps.piece(pc(8, format!("{}|{}", box_key(v), v.user), [bx, bby, bw, bh]).typing().shakes()) {
        g.pill(bx, bby, bw, bh, 18.0 * z, ink.raised);
        face(&mut g, p, v, &ink, bx + 10.0 * z, bby + 10.0 * z, 40.0 * z);
        let nx = bx + if has(v, "face") { 62.0 } else { 22.0 } * z;
        let e = if has(v, "name") { g.text(p, v.user, nx, bby + bh / 2.0, 15.0 * z, ink.text, 0) } else { nx - 14.0 * z };
        typed(&mut g, p, v, &ink, e + 14.0 * z, bby + bh / 2.0, 15.0 * z, gx - e - 22.0 * z, Some(""));
        go(&mut g, p, v, &ink, gx, bby + 10.0 * z, 40.0 * z, 12.0 * z, Some(ink.tile), ink.text, 22.0 * z);
    }
    let (px, py, step) = (u.r(1212.0), u.b(714.0), (52.0 * z, 0.0));
    power_hits(ps, v, px, py, 44.0 * z, step);
    if let Some(mut g) = ps.piece(pc(9, power_key(v), [px, py, 148.0 * z, 44.0 * z]).typing()) { power(&mut g, p, v, &ink, px, py, 44.0 * z, step, 12.0 * z, ink.raised, None, 19.0 * z); }
}

// ── 5 Rail: a rail of parts at the left, the part picked in a panel beside it ──

fn locked_for(mins: u64) -> String {
    use crate::i18n::{tr, trf};
    match mins { 0 => tr("Locked just now").to_string(), 1 => tr("Locked for 1 minute").to_string(), 2..=119 => trf("Locked for {} minutes", &[&mins]), _ => trf("Locked for {} hours", &[&(mins / 60)]) }
}
/// an app's icon by its name, as far as it can be told
fn app_icon(app: &str) -> &'static str {
    let a = app.to_lowercase();
    if a.contains("mail") || a.contains("thunderbird") { "mail" } else if a.contains("download") || a.contains("transfer") { "download" } else if a.contains("update") { "restart_alt" } else if a.contains("calendar") { "event" } else if a.contains("music") || a.contains("spotify") { "music_note" } else { "notifications" }
}

fn rail(p: &mut Painter, v: &View, ps: &mut Pass) {
    use crate::i18n::tr;
    let (u, ink) = (U::of(v), inks(p));
    let z = u.z;
    // the time and the date, on the wallpaper
    let t = time(v);
    let dt = date();
    // (Design across moves the rail away from its edge, as far as there's room; once it's past the
    // middle the time changes sides. Design down moves the time)
    let shift = (v.fit.1 * u.w).clamp(0.0, (u.w - 504.0 * z).max(0.0));
    let flip = shift + 252.0 * z > u.w / 2.0;
    let down = (v.fit.2 * u.h).clamp(-u.b(540.0), 74.0 * z);
    let (right, left) = (u.r(1400.0), u.l(40.0));
    let cw = tw(p, &t, 150.0 * z, 3, v.s).max(tw(p, &dt, 20.0 * z, 0, v.s)) + 16.0 * z;
    if let Some(mut g) = ps.piece(pc(9, format!("t|{t}|{dt}"), [if flip { left - 8.0 * z } else { right - cw + 8.0 * z }, u.b(540.0) + down, cw, 196.0 * z]).turns()) {
        if has(v, "time") { if flip { g.text(p, &t, left, u.b(615.0) + down, 150.0 * z, ink.text, 3); } else { g.right(p, &t, right, u.b(615.0) + down, 150.0 * z, ink.text, 3); } }
        if has(v, "date") { if flip { g.text(p, &dt, left, u.b(712.0) + down, 20.0 * z, ink.text, 0); } else { g.right(p, &dt, right, u.b(712.0) + down, 20.0 * z, ink.text, 0); } }
    }
    if v.quiet { return; }
    let (rx, ry, rw, rh) = (u.l(24.0) + shift, u.t(24.0), 68.0 * z, u.h - 48.0 * z);
    // (its parts, each with its number; one switched off isn't on the rail)
    let tabs: Vec<(usize, &str)> = [("", "person"), ("came", "notifications"), ("song", "music_note"), ("events", "calendar_today"), ("weather", "cloud")].into_iter().enumerate().filter(|(_, (part, _))| part.is_empty() || has(v, part)).map(|(i, (_, ic))| (i, ic)).collect();
    let news: usize = v.came.iter().map(|c| c.n).sum();
    for (row, (i, _)) in tabs.iter().enumerate() { ps.hit(rx + 10.0 * z, ry + (12.0 + 50.0 * row as f32) * z, 48.0 * z, 44.0 * z, TAB + *i as u8); }
    let (px, py, step) = (rx + 12.0 * z, ry + rh - 156.0 * z, (0.0, 50.0 * z));
    power_hits(ps, v, px, py, 44.0 * z, step);
    if let Some(mut g) = ps.piece(pc(1, format!("r|{}|{news}|{:?}|{}", v.tab, v.hover, power_key(v)), [rx, ry, rw, rh]).typing()) {
        let _ = rw;
        g.pill(rx, ry, rw, rh, 22.0 * z, ink.panel);
        // (the picked one's patch glides from part to part)
        let at = tabs.iter().position(|(i, _)| *i == v.tab as usize);
        if let Some(at) = at {
            let row = if v.still { at as f32 } else { crate::stir::to("lktab", at as f32, 260.0, crate::draw::SPRINGY) };
            g.pill(rx + 10.0 * z, ry + (12.0 + 50.0 * row) * z, 48.0 * z, 44.0 * z, 12.0 * z, ink.accent);
        }
        for (row, (i, ic)) in tabs.iter().enumerate() {
            let (i, row) = (*i, row as f32);
            let (bx, by) = (rx + 10.0 * z, ry + (12.0 + 50.0 * row) * z);
            let on = v.tab as usize == i;
            let id = TAB + i as u8;
            let k = lit(v, id);
            if k > 0.004 && !on { g.pill(bx, by, 48.0 * z, 44.0 * z, 12.0 * z, fade(ink.text, 0.1 * k)); }
            let there = if v.still { on as u8 as f32 } else { crate::stir::to(&format!("lkon{i}"), on as u8 as f32, 200.0, crate::draw::OUT_CUBIC) };
            let gives = give(v, id, 0.0, 0.0, 1.0).2;
            g.icon(p, ic, bx + 24.0 * z, by + 22.0 * z, 20.0 * z * gives, crate::draw::lerp(ink.sub, ink.on_accent, there));
            if i == 1 && news > 0 {
                let n = if news > 9 { "9+".to_string() } else { news.to_string() };
                g.plain(bx + 27.0 * z, by + 3.0 * z, 16.0 * z, 16.0 * z, 8.0 * z, ink.accent);
                g.mid(p, &n, bx + 35.0 * z, by + 11.0 * z, 10.0 * z, ink.on_accent, 3);
            }
        }
        // (a little wave between the parts and the power buttons)
        let s = g.s;
        let mut pb = tiny_skia::PathBuilder::new();
        let (wx, wy) = ((rx + 20.0 * z - g.ox) * s, (py - 16.0 * z - g.oy) * s);
        pb.move_to(wx, wy);
        for i in 1..=28 { pb.line_to(wx + i as f32 * z * s, wy + (i as f32 / 28.0 * std::f32::consts::TAU * 2.0).sin() * 2.0 * z * s); }
        if let Some(path) = pb.finish() {
            let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            paint.set_color(fade(ink.text, 0.35));
            g.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: (1.8 * z * s).max(1.0), line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
        power(&mut g, p, v, &ink, px, py, 44.0 * z, step, 12.0 * z, Color::TRANSPARENT, None, 20.0 * z);
    }
    // the panel: you and the password, or the part picked
    let (x, y, w, h) = (u.l(108.0) + shift, u.t(24.0), 360.0 * z, u.h - 48.0 * z);
    let (cx, pad) = (x + w / 2.0, 28.0 * z);
    let inner = w - 2.0 * pad;
    let finger = v.fp.there && has(v, "finger");
    let h0 = (235.0 + 56.0 + if finger { 40.0 } else { 0.0 }) * z;
    let top = y + (h - h0) / 2.0;
    let key = match v.tab {
        0 => format!("0|{}|{}|{}|{}|{}", v.user, v.mins, v.avatar.is_some(), v.fp.st, finger),
        1 => format!("1|{:?}", v.came),
        2 => format!("2|{}|{}|{}|{}|{:?}|{}", v.media.title, v.media.artist, v.media.playing, v.media.pos as i64 / 2, v.hover.filter(|h| (PREV..=NEXT).contains(h)), v.art.is_some()),
        3 => format!("3|{}|{:?}", date(), events()),
        _ => format!("4|{:?}", v.weather.map(|w| (w.temp.round() as i32, w.code, w.day, w.city.clone(), w.hours.len()))),
    };
    // (the song's buttons, in its part)
    let song = v.tab == 2 && !v.media.title.is_empty();
    let sy = y + (h - 470.0 * z) / 2.0;
    let buttons = [(PREV, "skip_previous", cx - 86.0 * z, sy + 404.0 * z, 44.0 * z), (PLAY, if v.media.playing { "pause" } else { "play_arrow" }, cx - 28.0 * z, sy + 398.0 * z, 56.0 * z), (NEXT, "skip_next", cx + 42.0 * z, sy + 404.0 * z, 44.0 * z)];
    if song { for b in &buttons { ps.hit(b.2, b.3, b.4, b.4, b.0); } }
    if let Some(mut g) = ps.piece(pc(2, format!("p|{key}"), [x, y, w, h]).turn(if v.tab == 2 { format!("2|{}|{}|{}", v.media.title, v.media.artist, v.art.is_some()) } else { key.clone() })) {
        let s = g.s;
        let f = p.colors.frame;
        // (a shade darker than the rail, as drawn)
        g.pill(x, y, w, h, 22.0 * z, crate::draw::c((f.0 as f32 * 0.82) as u8, (f.1 as f32 * 0.82) as u8, (f.2 as f32 * 0.82) as u8, (ink.panel.alpha() * 255.0).round() as u8));
        // (another part picked: it comes from the side its button is on)
        if !v.still {
            let (old, e) = crate::stir::turn("lkpage", &v.tab.to_string(), 300.0);
            if let Some(old) = old.and_then(|o| o.parse::<u8>().ok()) { g.oy += (1.0 - e) * 22.0 * z * if old < v.tab { -1.0 } else { 1.0 }; }
        }
        let side = crate::draw::pad_in(22.0 * z, w, h, pad);
        let none = |g: &mut G, p: &mut Painter, t: &str| g.mid(p, tr(t), cx, y + h / 2.0, 15.0 * z, ink.sub, 0);
        match v.tab {
            0 => {
                face(&mut g, p, v, &ink, cx - 60.0 * z, top + 4.0 * z, 120.0 * z);
                if has(v, "face") { g.ring(cx - 64.0 * z, top, 128.0 * z, 128.0 * z, 64.0 * z, 2.0 * z, ink.tile); }
                let name = p.fit(v.user, 30.0 * z * s, 3, inner * s);
                if has(v, "name") { g.mid(p, &name, cx, top + 167.0 * z, 30.0 * z, ink.text, 3); }
                g.mid(p, &locked_for(v.mins), cx, top + 196.0 * z, 14.0 * z, ink.sub, 0);
                if finger {
                    let (t, col) = match v.fp.st { 2 if v.fp.t < 2.5 => ("That finger isn't known", ink.danger), 3 => ("Welcome back", ink.good), _ => ("Or touch the fingerprint reader", ink.sub) };
                    let fy = top + (235.0 + 56.0 + 16.0 + 12.0) * z;
                    g.icon(p, "fingerprint", x + side + 16.0 * z, fy, 24.0 * z, col);
                    let t = p.fit(tr(t), 13.0 * z * s, 0, (inner - 44.0 * z) * s);
                    g.text(p, &t, x + side + 40.0 * z, fy, 13.0 * z, col, 0);
                }
            }
            1 => {
                g.text(p, tr("While you were away"), x + side, y + 46.0 * z, 18.0 * z, ink.text, 3);
                if v.came.is_empty() { none(&mut g, p, "Nothing came"); }
                let mut ry = y + 76.0 * z;
                for c in v.came.iter().take(((h - 130.0 * z) / (68.0 * z)).max(1.0) as usize) {
                    g.pill(x + side, ry, w - 2.0 * side, 60.0 * z, 14.0 * z, ink.raised);
                    g.pill(x + side + 10.0 * z, ry + 10.0 * z, 40.0 * z, 40.0 * z, 12.0 * z, ink.tile);
                    g.icon(p, app_icon(&c.app), x + side + 30.0 * z, ry + 30.0 * z, 20.0 * z, ink.text);
                    let app = p.fit(&c.app, 15.0 * z * s, 3, (w - 2.0 * side - 120.0 * z) * s);
                    g.text(p, &app, x + side + 62.0 * z, ry + 21.0 * z, 15.0 * z, ink.text, 3);
                    g.text(p, &crate::i18n::trf("{} new", &[&c.n]), x + side + 62.0 * z, ry + 41.0 * z, 13.0 * z, ink.sub, 0);
                    g.right(p, &c.when, x + w - side - 12.0 * z, ry + 30.0 * z, 12.0 * z, ink.sub, 0);
                    ry += 68.0 * z;
                }
                if !v.came.is_empty() { g.text(p, tr("Shown once you unlock"), x + side, ry + 12.0 * z, 12.0 * z, ink.sub, 0); }
            }
            2 if song => {
                let cd = 230.0 * z;
                match v.art { Some(a) => g.pic(a, cx - cd / 2.0, sy, cd, cd, 16.0 * z, 0.0), None => { g.pill(cx - cd / 2.0, sy, cd, cd, 16.0 * z, ink.raised); g.icon(p, "album", cx, sy + cd / 2.0, 80.0 * z, ink.sub); } }
                let title = p.fit(&v.media.title, 18.0 * z * s, 3, inner * s);
                g.mid(p, &title, cx, sy + 268.0 * z, 18.0 * z, ink.text, 3);
                let artist = p.fit(&v.media.artist, 14.0 * z * s, 0, inner * s);
                g.mid(p, &artist, cx, sy + 294.0 * z, 14.0 * z, ink.sub, 0);
                let frac = if v.media.len > 0.0 { (v.media.pos / v.media.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
                g.plain(x + side, sy + 330.0 * z, w - 2.0 * side, 4.0 * z, 2.0 * z, fade(ink.text, 0.22));
                g.plain(x + side, sy + 330.0 * z, (w - 2.0 * side) * frac, 4.0 * z, 2.0 * z, ink.accent);
                g.text(p, &clock_time(v.media.pos), x + side, sy + 352.0 * z, 12.0 * z, ink.sub, 0);
                if v.media.len > 0.0 { g.right(p, &clock_time(v.media.len), x + w - side, sy + 352.0 * z, 12.0 * z, ink.sub, 0); }
                for (id, ic, bx, yy, d) in buttons {
                    let big = id == PLAY;
                    song_button(&mut g, p, v, id, ic, bx, yy, d, if big { 26.0 } else { 22.0 } * z, if big { ink.accent } else { ink.raised }, if big { ink.on_accent } else { ink.text });
                }
            }
            2 => none(&mut g, p, "Nothing is playing"),
            3 => {
                let d = crate::wfaces::today();
                g.mid(p, &d.mday.to_string(), cx, y + 100.0 * z, 72.0 * z, ink.text, 3);
                g.mid(p, &format!("{} · {}", crate::wfaces::day(d.wday), crate::wfaces::month(d.mon)), cx, y + 156.0 * z, 16.0 * z, ink.sub, 0);
                let evs = events();
                if evs.is_empty() { none(&mut g, p, "Nothing in your calendar today"); }
                let mut ey = y + 204.0 * z;
                for (mins, title) in evs.iter().take(((h - 240.0 * z) / (44.0 * z)).max(1.0) as usize) {
                    g.pill(x + side, ey, w - 2.0 * side, 38.0 * z, 12.0 * z, ink.raised);
                    let e = g.text(p, &crate::clockfmt::hm_as(crate::clockfmt::h12(), mins / 60, mins % 60), x + side + 12.0 * z, ey + 19.0 * z, 13.0 * z, ink.accent, 3);
                    let title = p.fit(title, 13.0 * z * s, 0, (x + w - side - 12.0 * z - e - 10.0 * z) * s);
                    g.text(p, &title, e + 10.0 * z, ey + 19.0 * z, 13.0 * z, ink.text, 0);
                    ey += 44.0 * z;
                }
            }
            _ => match v.weather {
                None => none(&mut g, p, "No weather yet"),
                Some(wt) => {
                    let wy = y + (h - 330.0 * z) / 2.0;
                    g.icon(p, crate::desk::weather_icon(wt.code, wt.day), cx, wy + 36.0 * z, 72.0 * z, ink.text);
                    g.mid(p, &format!("{}{}", wt.temp.round(), crate::desk::unit()), cx, wy + 116.0 * z, 52.0 * z, ink.text, 3);
                    g.mid(p, tr(crate::desk::describe(wt.code)), cx, wy + 162.0 * z, 16.0 * z, ink.sub, 0);
                    let city = p.fit(&wt.city, 13.0 * z * s, 0, inner * s);
                    g.mid(p, &city, cx, wy + 186.0 * z, 13.0 * z, ink.sub, 0);
                    let n = wt.hours.len().min(4);
                    for (i, (at, temp, code)) in wt.hours.iter().take(n).enumerate() {
                        let hx = x + side + (w - 2.0 * side) * (i as f32 + 0.5) / n as f32;
                        g.mid(p, at, hx, wy + 240.0 * z, 12.0 * z, ink.sub, 0);
                        g.icon(p, crate::desk::weather_icon(*code, true), hx, wy + 268.0 * z, 22.0 * z, ink.text);
                        g.mid(p, &format!("{}°", temp.round()), hx, wy + 298.0 * z, 14.0 * z, ink.text, 0);
                    }
                }
            },
        }
    }
    if v.tab != 0 { return; }
    let (bx, by, bw, bh) = (x + pad, top + 235.0 * z, inner, 56.0 * z);
    let gx = bx + bw - 50.0 * z;
    ps.hit(gx, by + 7.0 * z, 42.0 * z, 42.0 * z, GO); if !has(v, "arrow") { ps.hits.retain(|h| h.4 != GO); }
    if let Some(mut g) = ps.piece(pc(3, box_key(v), [bx, by, bw, bh]).typing().shakes()) {
        g.pill(bx, by, bw, bh, 16.0 * z, ink.tile);
        g.pill(bx + z, by + z, bw - 2.0 * z, bh - 2.0 * z, 15.0 * z, ink.raised);
        typed(&mut g, p, v, &ink, bx + 20.0 * z, by + bh / 2.0, 16.0 * z, gx - bx - 28.0 * z, Some(tr("Password")));
        go(&mut g, p, v, &ink, gx, by + 7.0 * z, 42.0 * z, 11.0 * z, Some(ink.accent), ink.on_accent, 22.0 * z);
    }
}

// ── 8 Dots: the whole screen one grid of dots ──

/// the grid on a screen of `w` × `h` pixels: how far apart the dots are, how many across and
/// down, and where the first one's cell begins
pub(crate) fn grid(w: u32, h: u32, size: f32) -> (i32, i32, i32, i32, i32) {
    // (never bigger than drawn: its forty-five rows fill the screen as it is)
    let z = (h as f32 / 810.0).min(w as f32 / 1440.0) * size.min(1.0);
    let pitch = ((18.0 * z).round() as i32).max(4);
    let (cols, rows) = (w as i32 / pitch, h as i32 / pitch);
    (pitch, cols, rows, (w as i32 - cols * pitch) / 2, (h as i32 - rows * pitch) / 2)
}
/// a digit in five by seven points
fn five(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        _ => [0; 7],
    }
}

fn dots(p: &mut Painter, v: &View, ps: &mut Pass) {
    let (u, ink) = (U::of(v), inks(p));
    let (z, s) = (u.z, v.s);
    let (pitch, cols, rows, ox, oy) = grid((v.lw * s).round() as u32, (v.lh * s).round() as u32, v.fit.0);
    // (moved across or down: by whole dots, and never off the grid)
    let (gx0, gy0) = (((cols - 60) / 2 + (v.fit.1 * cols as f32).round() as i32).clamp(0, (cols - 60).max(0)), ((rows - 45) / 2 + (v.fit.2 * rows as f32).round() as i32).clamp(0, (rows - 45).max(0)));
    let pt = pitch as f32 / s;
    // (a dot's cell, in the screen's places)
    let (lx, ly) = (|gx: i32| (ox + (gx0 + gx) * pitch) as f32 / s, |gy: i32| (oy + (gy0 + gy) * pitch) as f32 / s);
    let lit = |g: &mut G, gx: i32, gy: i32, r: f32, col: Color| g.plain(lx(gx) + pt / 2.0 - r, ly(gy) + pt / 2.0 - r, 2.0 * r, 2.0 * r, r, col);
    let (big, small) = (pt / 3.0, pt * 4.0 / 18.0);
    let wide = 60.min(cols) as f32 * pt;
    // the day and the weather, in capitals; the ground under them, so no dot shows through
    let d = crate::wfaces::today();
    let day = format!("{} {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon)).to_uppercase();
    let wx = v.weather.map(|w| format!("{}{} {}", w.temp.round(), crate::desk::unit(), crate::i18n::tr(crate::desk::describe(w.code)).to_uppercase()));
    let hy = ly(4) + pt * 0.9;
    let (day, wx) = (if has(v, "date") { day } else { String::new() }, wx.filter(|_| has(v, "weather")));
    if let Some(mut g) = ps.piece(pc(1, format!("h|{day}|{wx:?}"), [lx(0), hy - 18.0 * z, wide, 36.0 * z]).turns()) {
        let dw = if day.is_empty() { -12.0 * z } else { spaced_w(p, &day, 20.0 * z, 3, 3.0 * z, s) };
        g.plain(lx(0), hy - 18.0 * z, dw + 12.0 * z, 36.0 * z, 0.0, ink.ground);
        spaced(&mut g, p, &day, lx(0), hy, 20.0 * z, ink.text, 3, 3.0 * z);
        if let Some(wx) = &wx {
            let ww = spaced_w(p, wx, 20.0 * z, 0, 3.0 * z, s);
            g.plain(lx(0) + wide - ww - 12.0 * z, hy - 18.0 * z, ww + 12.0 * z, 36.0 * z, 0.0, ink.ground);
            spaced(&mut g, p, wx, lx(0) + wide - ww, hy, 20.0 * z, ink.text, 0, 3.0 * z);
        }
    }
    // the time: each point two dots by two
    let t = time(v);
    if let Some(mut g) = ps.piece(pc(2, format!("t|{t}"), [lx(0), ly(9), wide, 14.0 * pt]).turns()).filter(|_| has(v, "time")) {
        let mut gx = 0;
        for ch in t.chars() {
            if ch == ':' { for j in [2, 4] { for a in 0..2 { for b in 0..2 { lit(&mut g, gx + a, 9 + j * 2 + b, big, ink.accent); } } } gx += 4; continue; }
            let rows5 = five(ch);
            for (j, row) in rows5.iter().enumerate() { for i in 0..5 { if row >> (4 - i) & 1 == 1 { for a in 0..2 { for b in 0..2 { lit(&mut g, gx + i * 2 + a, 9 + j as i32 * 2 + b, big, ink.accent); } } } } }
            gx += 12;
        }
    }
    // the seconds along the foot, a dot each
    if let Some(mut g) = ps.piece(pc(5, format!("s|{}", v.hms.2), [lx(0), ly(40), wide, pt])).filter(|_| has(v, "seconds")) { for i in 0..(v.hms.2 as i32).min(cols) { lit(&mut g, i, 40, small, ink.accent); } }
    if v.quiet { return; }
    let said = status(v);
    let line = said.as_ref().map_or_else(|| crate::i18n::trf("{}, type your password", &[&v.user]), |s| s.0.clone());
    let py = ly(27) + pt / 2.0;
    if let Some(mut g) = ps.piece(pc(3, format!("p|{line}"), [lx(0), py - 16.0 * z, wide, 32.0 * z]).turns()) {
        let lw = tw(p, &line, 18.0 * z, 0, s);
        g.plain(lx(0), py - 16.0 * z, lw + 14.0 * z, 32.0 * z, 0.0, ink.ground);
        g.text(p, &line, lx(0), py, 18.0 * z, said.map_or(ink.text, |s| if s.1 == 0 { ink.text } else { status_ink(&ink, s.1) }), 0);
    }
    // each letter typed: two dots by two, a column apart; more than fit, and the row stays full
    let n = (v.typed as i32).min((60.min(cols) + 1) / 3);
    if let Some(mut g) = ps.piece(pc(4, format!("k|{n}|{}", v.checking), [lx(0), ly(30), wide, 2.0 * pt]).shakes()) {
        for i in 0..n { for a in 0..2 { for b in 0..2 { lit(&mut g, i * 3 + a, 30 + b, big, if v.checking { ink.sub } else { ink.accent }); } } }
    }
    let (px, pyy, step) = (lx(0) + wide - 148.0 * z, ly(31) - 22.0 * z, (52.0 * z, 0.0));
    power_hits(ps, v, px, pyy, 44.0 * z, step);
    if let Some(mut g) = ps.piece(pc(6, power_key(v), [px, pyy, 148.0 * z, 44.0 * z]).typing()) { power(&mut g, p, v, &ink, px, pyy, 44.0 * z, step, 22.0 * z, ink.raised, None, 19.0 * z); }
}

// ── 10 Porthole: a round window where the wallpaper is sharp, a ring of ticks round it ──

/// the window on a screen of `w` × `h`: its middle and how far across half of it is
pub(crate) fn window(w: f32, h: f32, fit: (f32, f32, f32)) -> (f32, f32, f32) { let z = (h / 810.0).min(w / 1440.0) * fit.0; (w / 2.0 + fit.1 * w, h / 2.0 + fit.2 * h + (372.0 - 405.0) * z, 262.0 * z) }
/// how far its ring reaches past it, for each pixel of its half
const RING: f32 = 42.0 / 262.0;
/// the same, put somewhere else and made bigger or smaller (the last: how much)
pub(crate) fn window_put(w: f32, h: f32, fit: (f32, f32, f32), put: Put) -> (f32, f32, f32, f32) {
    let (cx, cy, r) = window(w, h, fit);
    let all = r * (1.0 + RING);
    let ([x, y], k) = put_box([cx - all, cy - all, 2.0 * all, 2.0 * all], put, w, h);
    (x + all * k, y + all * k, r * k, k)
}

fn porthole(p: &mut Painter, v: &View, ps: &mut Pass) {
    use crate::i18n::{tr, trf};
    let (u, ink) = (U::of(v), inks(p));
    // (the time is inside the window: it goes with it, and is as big as it has room for)
    let (cx, cy, r, zk) = window_put(u.w, u.h, v.fit, v.places[0]);
    let z = u.z * zk;
    // six more ticks light with each letter, clockwise from the top; a wrong password: red, and empty
    let on = if v.wrong || v.quiet { 0 } else { (v.typed * 6).min(72) };
    let reach = r + 42.0 * z;
    if let Some(g) = ps.piece(pc(1, format!("r|{on}|{}", v.wrong), [cx - reach, cy - reach, 2.0 * reach, 2.0 * reach])) {
        let s = g.s;
        let (mx, my) = ((cx - g.ox) * s, (cy - g.oy) * s);
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        for lit in [false, true] {
            let mut pb = tiny_skia::PathBuilder::new();
            for i in 0..72 {
                if (i < on) != lit { continue; }
                let a = i as f32 / 72.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let (r1, r2) = ((r + 16.0 * z) * s, (r + if lit { 38.0 } else { 28.0 } * z) * s);
                pb.move_to(mx + r1 * a.cos(), my + r1 * a.sin());
                pb.line_to(mx + r2 * a.cos(), my + r2 * a.sin());
            }
            let Some(path) = pb.finish() else { continue };
            paint.set_color(if lit { ink.accent } else if v.wrong { ink.danger } else { fade(ink.text, 0.5) });
            g.pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: (if lit { 4.0 } else { 2.0 } * z * s).max(1.0), line_cap: tiny_skia::LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
    }
    let t = time(v);
    let dt = date();
    if let Some(mut g) = ps.piece(pc(2, format!("t|{t}|{dt}"), [cx - r + 16.0 * z, cy - 100.0 * z, 2.0 * r - 32.0 * z, 166.0 * z]).turns()) {
        let px = (132.0 * z).min((2.0 * r - 60.0 * z) / tw(p, &t, 132.0 * z, 3, v.s).max(1.0) * 132.0 * z);
        if has(v, "time") { g.mid(p, &t, cx, cy - 29.0 * z, px, ink.text, 3); }
        if has(v, "date") { g.mid(p, &dt, cx, cy + if has(v, "time") { 49.0 } else { 0.0 } * z, 17.0 * z, ink.text, 0); }
    }
    if v.quiet { return; }
    // under the ring: you, and how much is typed
    let (z, cx) = (u.z, window(u.w, u.h, v.fit).0);
    let said = status(v);
    let line = said.as_ref().map_or_else(|| if v.typed > 0 { trf("{} typed, Enter to open", &[&v.typed]) } else { tr("Type your password").to_string() }, |s| s.0.clone());
    let ry = u.m(708.0);
    if let Some(mut g) = ps.piece(pc(3, format!("u|{line}|{}|{}", v.user, v.avatar.is_some()), [cx - 380.0 * z, ry, 760.0 * z, 44.0 * z]).shakes()) {
        let who = if has(v, "name") { v.user } else { "" };
        let (fw, nw, lw) = (if has(v, "face") { 50.0 * z } else { 0.0 }, tw(p, who, 17.0 * z, 3, v.s) + if who.is_empty() { 0.0 } else { 14.0 * z }, tw(p, &line, 15.0 * z, 0, v.s));
        let x = cx - (fw + nw + lw) / 2.0;
        face(&mut g, p, v, &ink, x, ry + 4.0 * z, 36.0 * z);
        g.text(p, who, x + fw, ry + 22.0 * z, 17.0 * z, ink.text, 3);
        g.text(p, &line, x + fw + nw, ry + 22.0 * z, 15.0 * z, said.map_or(fade(ink.text, 0.82), |s| if s.1 == 0 { fade(ink.text, 0.82) } else { status_ink(&ink, s.1) }), 0);
    }
    let (px, py, step) = (u.l(40.0), u.b(726.0), (52.0 * z, 0.0));
    power_hits(ps, v, px, py, 44.0 * z, step);
    if let Some(mut g) = ps.piece(pc(4, power_key(v), [px, py, 148.0 * z, 44.0 * z]).typing()) { power(&mut g, p, v, &ink, px, py, 44.0 * z, step, 22.0 * z, ink.panel, None, 19.0 * z); }
    // (a computer without a battery: nothing to show there)
    let there = { let b = crate::wfaces::battery(); b.present && b.name == "Battery" };
    if has(v, "status") && there { if let Some(mut g) = ps.piece(pc(5, corner_key(v), [u.r(1240.0), u.b(726.0), 160.0 * z, 44.0 * z]).turns()) { corner(&mut g, p, v, &ink, u.r(1400.0), u.b(748.0), z, false); } }
}

// ── 12 While you were away: what came, an app at a time, its contents kept hidden ──

fn away(p: &mut Painter, v: &View, ps: &mut Pass) {
    use crate::i18n::{tr, trf};
    let (u, ink) = (U::of(v), inks(p));
    let z = u.z;
    let left = u.c(90.0);
    let t = time(v);
    let dt = date();
    let cw = tw(p, &t, 128.0 * z, 3, v.s).max(tw(p, &dt, 19.0 * z, 0, v.s)) + 8.0 * z;
    if let Some(mut g) = ps.piece(pc(1, format!("t|{t}|{dt}"), [left - 4.0, u.m(96.0), cw + 4.0, 170.0 * z]).turns()) {
        if has(v, "time") { g.text(p, &t, left, u.m(161.0), 128.0 * z, ink.text, 3); }
        if has(v, "date") { g.text(p, &dt, left, u.m(240.0), 19.0 * z, ink.text, 0); }
    }
    if v.quiet { return; }
    let (wy, ww) = (u.m(440.0), 440.0 * z);
    let gx = left + ww - 53.0 * z;
    ps.hit(gx, wy + 78.0 * z, 44.0 * z, 44.0 * z, GO); if !has(v, "arrow") { ps.hits.retain(|h| h.4 != GO); }
    if let Some(mut g) = ps.piece(pc(2, format!("{}|{}", box_key(v), v.user), [left, wy, ww, 130.0 * z]).typing().shakes()) {
        face(&mut g, p, v, &ink, left, wy, 52.0 * z);
        let name = p.fit(v.user, 22.0 * z * g.s, 3, (ww - 70.0 * z) * g.s);
        if has(v, "name") { g.text(p, &name, left + if has(v, "face") { 66.0 } else { 0.0 } * z, wy + 26.0 * z, 22.0 * z, ink.text, 3); }
        g.pill(left, wy + 70.0 * z, ww, 60.0 * z, 18.0 * z, ink.panel);
        typed(&mut g, p, v, &ink, left + 22.0 * z, wy + 100.0 * z, 16.0 * z, gx - left - 30.0 * z, Some(tr("Password")));
        go(&mut g, p, v, &ink, gx, wy + 78.0 * z, 44.0 * z, 12.0 * z, Some(ink.accent), ink.on_accent, 22.0 * z);
    }
    let (px, py, step) = (left, u.m(684.0), (54.0 * z, 0.0));
    power_hits(ps, v, px, py, 46.0 * z, step);
    if let Some(mut g) = ps.piece(pc(3, power_key(v), [px, py, 154.0 * z, 46.0 * z]).typing()) { power(&mut g, p, v, &ink, px, py, 46.0 * z, step, 14.0 * z, ink.panel, None, 20.0 * z); }
    // the column: a card an app, a stack behind it when there's more than one; the song last
    let song = !v.media.title.is_empty() && has(v, "song") && crate::settings::get("lock.media").as_bool() != Some(false);
    if v.came.is_empty() && !song { return; }
    let (x, w, top) = (u.c(730.0), 620.0 * z, u.m(96.0));
    let foot = u.h - 24.0 * z - if song { 94.0 * z } else { 0.0 };
    // (as many as fit; the oldest join into one line)
    let mut y = top + 46.0 * z;
    let mut shown = 0;
    for c in v.came {
        let need = (82.0 + 8.0 * (c.n.min(3) - 1) as f32 + 12.0) * z;
        if y + need + if shown + 1 < v.came.len() { 30.0 * z } else { 0.0 } > foot { break; }
        y += need;
        shown += 1;
    }
    let more: usize = v.came[shown..].iter().map(|c| c.n).sum();
    let col_h = y - top + if more > 0 { 30.0 * z } else { 0.0 };
    if let Some(mut g) = ps.piece(pc(4, format!("c|{:?}|{}|{shown}", v.came, v.mins), [x, top, w, col_h + 8.0 * z]).turns()) {
        let s = g.s;
        g.text(p, tr("While you were away"), x + 6.0 * z, top + 16.0 * z, 24.0 * z, ink.text, 3);
        let ago = match v.mins { 0 => tr("just now").to_string(), 1 => tr("1 minute").to_string(), n => trf("{} minutes", &[&n]) };
        g.right(p, &ago, x + w - 6.0 * z, top + 20.0 * z, 15.0 * z, ink.sub, 0);
        let mut y = top + 46.0 * z;
        for c in &v.came[..shown] {
            let extra = c.n.min(3) - 1;
            for k in (1..=extra).rev() { let kf = k as f32; g.pill(x + 12.0 * kf * z, y + (82.0 - 30.0 + 7.0 * kf) * z, w - 24.0 * kf * z, 30.0 * z, 16.0 * z, fade(ink.card, 1.0 - 0.3 * kf)); }
            g.pill(x, y, w, 82.0 * z, 18.0 * z, ink.card);
            g.pill(x + 20.0 * z, y + 18.0 * z, 46.0 * z, 46.0 * z, 13.0 * z, ink.tile);
            g.icon(p, app_icon(&c.app), x + 43.0 * z, y + 41.0 * z, 22.0 * z, ink.text);
            let side = crate::draw::pad_in(18.0 * z, w, 82.0 * z, 20.0 * z);
            let app = p.fit(&c.app, 16.0 * z * s, 3, (w - 190.0 * z) * s);
            g.text(p, &app, x + 82.0 * z, y + 30.0 * z, 16.0 * z, ink.text, 3);
            g.text(p, &trf("{} new, shown once you unlock", &[&c.n]), x + 82.0 * z, y + 52.0 * z, 14.0 * z, ink.sub, 0);
            g.right(p, &c.when, x + w - side, y + 41.0 * z, 13.0 * z, ink.sub, 0);
            y += (82.0 + 8.0 * extra as f32 + 12.0) * z;
        }
        if more > 0 { g.text(p, &trf("and {} more", &[&more]), x + 6.0 * z, y + 10.0 * z, 14.0 * z, ink.sub, 0); }
    }
    if !song { return; }
    let sy = if v.came.is_empty() { top } else { top + col_h + 12.0 * z };
    let of = crate::songline::Of::Shell;
    let live = !v.still && ((v.media.playing && crate::draw::animations_on() && crate::songline::waves(of)) || crate::songline::going_back(of));
    let bx = x + w - 64.0 * z;
    ps.hit(bx, sy + 18.0 * z, 46.0 * z, 46.0 * z, PLAY);
    // (the card stands still; only its line, a piece of its own, is drawn as the song goes)
    if let Some(mut g) = ps.piece(pc(5, format!("s|{}|{}|{}|{}", v.media.title, v.media.playing, v.hover == Some(PLAY), v.art.is_some()), [x, sy, w, 82.0 * z]).turn(format!("{}|{}", v.media.title, v.art.is_some()))) {
        g.pill(x, sy, w, 82.0 * z, 18.0 * z, ink.card);
        match v.art { Some(a) => g.pic(a, x + 18.0 * z, sy + 15.0 * z, 52.0 * z, 52.0 * z, 10.0 * z, 0.0), None => { g.pill(x + 18.0 * z, sy + 15.0 * z, 52.0 * z, 52.0 * z, 10.0 * z, ink.tile); g.icon(p, "music_note", x + 44.0 * z, sy + 41.0 * z, 24.0 * z, ink.text); } }
        let title = p.fit(&v.media.title, 15.0 * z * g.s, 3, (bx - x - 102.0 * z) * g.s);
        g.text(p, &title, x + 86.0 * z, sy + 28.0 * z, 15.0 * z, ink.text, 3);
        song_button(&mut g, p, v, PLAY, if v.media.playing { "pause" } else { "play_arrow" }, bx, sy + 18.0 * z, 46.0 * z, 24.0 * z, ink.accent, ink.on_accent);
    }
    let (lx, lw) = (x + 86.0 * z, bx - x - 102.0 * z);
    if let Some(g) = ps.piece(pc(7, format!("sl|{}|{}|{}", v.media.pos as i64, v.media.len as i64, v.media.playing), [lx - 4.0 * z, sy + 42.0 * z, lw + 8.0 * z, 24.0 * z]).live(33, live)) {
        let frac = if v.media.len > 0.0 { (v.media.pos / v.media.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
        crate::songline::line(g.pm, of, lx - g.ox, sy + 54.0 * z - g.oy, lw, frac, 3.0 * z, g.s, ink.text, fade(ink.text, 0.25));
    }
}

// ── the slab: drawn here where the graphics card can't (slab.rs draws it there), and in Settings ──

/// how big it's drawn: by the screen's height, on a narrow one as far as its light leaves it (the
/// graphics card's goes as far; so does the login screen's)
fn slab_k(v: &View) -> f32 { v.lh / 810.0 / (0.62 * v.lh / v.lw.max(1.0)).max(1.0) * v.fit.0.clamp(0.6, 1.15) }
/// what's carved into it, on a face of `w` × `w`·9/4 with its corner at (x, y): the numbers and the date
/// in `cut`, what's typed in `lit`, and the line that waits for it in `dim`. `tall`: the numbers as the
/// login screen stretches them
#[allow(clippy::too_many_arguments)]
fn carved(g: &mut G, p: &mut Painter, v: &View, x: f32, y: f32, w: f32, cut: Color, lit: Color, dim: Color, quiet: bool) {
    let k = w / 768.0;
    let (cx, at) = (x + w / 2.0, |n: f32| y + n * k);
    let h12 = crate::clockfmt::h12();
    if has(v, "time") {
        let h = if h12 { (v.hms.0 + 11) % 12 + 1 } else { v.hms.0 };
        // (as wide as the slab lets them be, whatever the font)
        let px = 440.0 * (620.0 / (tw(p, "00", 440.0 * k, 0, g.s) / k).max(1.0)).min(1.3);
        for (mid, t) in [(420.0, format!("{h:02}")), (900.0, format!("{:02}", v.hms.1))] {
            let (bw, bh) = ((700.0 * k * g.s).ceil() as u32, (520.0 * k * g.s).ceil() as u32);
            let big = px * 1.16 * k * g.s;
            let tw = p.width_k(&t, big, 0) / 1.16;
            // (taller than wide: drawn big, laid narrower)
            let Some(mut wide) = Pixmap::new(((tw * 1.16).ceil() as u32 + 4).max(1), bh.max(1)) else { continue };
            p.text_k(&mut wide.as_mut(), &t, 2.0, bh as f32 / 2.0, big, Color::WHITE, 0);
            let (ww, bx) = (wide.width(), ((cx - g.ox) * g.s - bw as f32 / 2.0).round() + (bw as f32 - tw) / 2.0);
            stretched(g.pm, &Shape { pix: wide, at: [0, 0, ww, bh] }, [bx, ((at(mid) - g.oy) * g.s - bh as f32 / 2.0).round(), ww as f32 / 1.16, bh as f32], cut);
        }
        if h12 { g.mid(p, if v.hms.0 >= 12 { "PM" } else { "AM" }, cx, at(1168.0), 34.0 * k, lit, 3); }
    }
    if has(v, "date") {
        // (the day over the date, where the language puts it first)
        let d = date();
        let (a, b) = match d.split_once(' ') { Some((a, b)) if !a.chars().any(|c| c.is_ascii_digit()) && b.chars().count() > 3 => (a.trim_end_matches(',').to_string(), b.to_string()), _ => (d, String::new()) };
        for (t, mid, px, kind) in [(a, if b.is_empty() { 1250.0 } else { 1228.0 }, 50.0, 5), (b, 1290.0, 42.0, 0)] { if !t.is_empty() { let t = p.fit(&t, px * k * g.s, kind, 660.0 * k * g.s); g.mid(p, &t, cx, at(mid), px * k, cut, kind); } }
    }
    strokes(g, v, x, y, w, lit, dim, quiet);
}
/// what's typed, on that face
#[allow(clippy::too_many_arguments)]
fn strokes(g: &mut G, v: &View, x: f32, y: f32, w: f32, lit: Color, dim: Color, quiet: bool) {
    if quiet { return; }
    let k = w / 768.0;
    let (cx, at) = (x + w / 2.0, |n: f32| y + n * k);
    let n = v.typed.min(16);
    let step = (600.0 / n.max(1) as f32).min(44.0);
    for i in 0..n { g.plain(cx + ((i as f32 - (n as f32 - 1.0) / 2.0) * step - 5.0) * k, at(1448.0), 10.0 * k, 76.0 * k, 5.0 * k, lit); }
    if n == 0 { g.plain(cx - 80.0 * k, at(1484.0), 160.0 * k, 5.0 * k, 2.5 * k, dim); }
}
/// the slab's face for the graphics card: carved is red there, what shines green
pub fn face_for_card(d: Design, p: &mut Painter, out: &mut [u8], v: &View, keep: bool) {
    let (w, h) = crate::slab::FACE;
    let Some(mut pm) = PixmapMut::from_bytes(out, w, h) else { return };
    // (only what's typed is new: the dunes' tall numbers and their date stay as they were drawn, a good
    // fifth of a second of work for every key)
    let sand = d == Design::Dunes && !mono(v);
    if keep {
        pm.data_mut()[(w * if sand { MARKS } else { STROKES } * 4) as usize..].chunks_exact_mut(4).for_each(|q| q.copy_from_slice(&[0, 0, 0, 255]));
        let g = &mut G { pm: &mut pm, ox: 0.0, oy: 0.0, s: 1.0 };
        crate::draw::exact(|| if sand { marks(g, v) } else { strokes(g, v, 0.0, 0.0, w as f32, crate::draw::c(0, 255, 0, 255), crate::draw::c(0, 96, 0, 255), v.quiet) });
        return;
    }
    pm.fill(Color::BLACK);
    let col = |r: u8, g: u8| crate::draw::c(r, g, 0, 255);
    if d == Design::Dunes && !mono(v) { crate::draw::exact(|| sanded(&mut G { pm: &mut pm, ox: 0.0, oy: 0.0, s: 1.0 }, p, v)); return; }
    crate::draw::exact(|| carved(&mut G { pm: &mut pm, ox: 0.0, oy: 0.0, s: 1.0 }, p, v, 0.0, 0.0, w as f32, col(255, 0), col(0, 255), col(0, 96), v.quiet));
}
/// the row of the dunes' face what's typed starts at: nothing of the date comes this far
const MARKS: u32 = 1540;
/// the same on the slab's
const STROKES: u32 = 1400;
/// all of it but what's typed
pub fn face_rest(v: &View) -> String { format!("{}|{}|{}|{}", time(v), date(), v.parts, crate::settings::get("appearance")) }
/// when that face has to be drawn again
pub fn face_key(v: &View) -> String { format!("{}|{}|{}|{}|{}|{}", time(v), date(), v.typed.min(16), v.parts, v.quiet, crate::settings::get("appearance")) }
/// where it was put, for the graphics card: its size, and how far across and down (in screens)
pub fn slab_at(d: Design, p: &mut Painter, v: &View) -> (f32, f32, f32) {
    let put = laid(d, p, v).2.iter().find(|s| s.g == 0).map_or(Put::HOME, |s| s.put);
    (v.fit.0.clamp(0.6, 1.15), v.fit.1 + put.x, v.fit.2 + put.y)
}
/// the same with the settings as they are, on a screen `lw` × `lh` at scale `s`
pub fn slab_now(d: Design, p: &mut Painter, lw: f32, lh: f32, s: f32) -> (f32, f32, f32) { made_up(lw, lh, s, |m| slab_at(d, p, &View { parts: parts(), fit: fit(), places: places(d), ..*m })) }
/// its face and what stands over it with made-up contents (Settings → Preview)
pub fn slab_sample(d: Design, p: &mut Painter, size: (u32, u32), s: f32, avatar: Option<&Pixmap>, over: &mut [u8], face: &mut [u8]) {
    made_up(size.0 as f32 / s, size.1 as f32 / s, s, |m| {
        let v = View { avatar, typed: 0, parts: parts(), fit: fit(), places: places(d), ..*m };
        face_for_card(d, p, face, &v, false);
        for pc in layout(d, p, &v).0.into_iter().filter(|q| !cards(q.id)) {
            let Some(mut pix) = Pixmap::new(((pc.at[2] * s).ceil() as u32).max(1), ((pc.at[3] * s).ceil() as u32).max(1)) else { continue };
            paint(d, pc.id, pc.k, p, &mut pix.as_mut(), &v);
            crate::lock::blit(over, size.0 as usize, size.1 as usize, &pix, (pc.at[0] * s).round() as i32, (pc.at[1] * s).round() as i32);
        }
    });
}
/// the piece the graphics card draws by itself
pub const SLAB_PIECE: u8 = 1;
/// what the dunes have under their time, a piece apart: the big numbers aren't drawn again for every key
const SLAB_MARKS: u8 = 60;
/// a piece the graphics card shows itself
pub fn cards(id: u8) -> bool { matches!(id, SLAB_PIECE | SLAB_MARKS) }
/// light's colour, as it's shown
fn shown_as(c: [f32; 3]) -> Color { let f = |v: f32| (v.max(0.0).powf(1.0 / 2.2) * 255.0).min(255.0) as u8; crate::draw::c(f(c[0]), f(c[1]), f(c[2]), 255) }

fn slab(p: &mut Painter, v: &View, ps: &mut Pass, water: bool) {
    let u = U::of(v);
    let t = Tones::of(p);
    let [c1, c2, _] = crate::slab::colours(t.sunset, t.accent).map(shown_as);
    let white = crate::draw::c(255, 255, 255, 255);
    let wrong = v.wrong && !v.message.is_empty();
    let hot = if wrong { crate::draw::c(255, 84, 70, 255) } else { c1 };
    let mixed = |a: Color, b: Color, k: f32| crate::draw::lerp(a, b, k);
    // the slab itself and its light on the water
    let k = slab_k(v);
    let (w, h) = (268.0 * k, 603.0 * k);
    let (x, y) = (u.c(720.0) - w / 2.0, u.m(405.0) - 330.0 * k);
    let (bx, bw) = (x - w * 0.5, w * 2.0);
    if let Some(mut g) = ps.piece(pc(SLAB_PIECE, format!("s|{}|{}|{}|{}|{}|{wrong}", time(v), date(), v.typed.min(16), v.checking, v.parts), [bx, y - 2.0, bw, h + 62.0 * k]).typing().shakes()) {
        if water { for i in 0..5 { let n = i as f32; let lw = w * (1.9 - 0.3 * n); g.plain(x + (w - lw) / 2.0, y + h + (46.0 - 11.0 * n) * k, lw, 3.0 * k, 1.5 * k, fade(hot, 0.30)); } }
        g.plain(x, y, w, h, 0.0, crate::draw::c(7, 6, 12, 255));
        let e = (1.6 * k).max(1.0 / v.s);
        for i in 0..=9 { g.plain(x, y + h * i as f32 / 9.0 - e / 2.0, w, e, 0.0, fade(hot, if v.checking { 0.9 } else { 0.6 })); }
        for ex in [x, x + w - e] { g.plain(ex, y, e, h, 0.0, fade(hot, 0.85)); }
        let lit = mixed(hot, white, 0.72);
        carved(&mut g, p, v, x, y, w, lit, mixed(mixed(hot, c2, 0.5), white, 0.7), fade(lit, 0.45), v.quiet);
    }
    foot(p, v, ps, &u, t.sunset, c1, false);
}
/// along the bottom of it: you, the arrow, the power buttons, and what there is to say
fn foot(p: &mut Painter, v: &View, ps: &mut Pass, u: &U, sunset: bool, c1: Color, under: bool) {
    let (white, mixed) = (crate::draw::c(255, 255, 255, 255), |a: Color, b: Color, k: f32| crate::draw::lerp(a, b, k));
    if v.quiet { return; }
    // you at the left, the power buttons at the right, the arrow under it, what there is to say over that
    let (ink, pad) = (crate::draw::c(240, 234, 255, 255), if sunset { crate::draw::c(15, 12, 44, 205) } else { crate::draw::c(13, 13, 15, 205) });
    let z = ((v.lh / 810.0).min(v.lw / 900.0) * v.fit.0).max(0.05);
    let d = 42.0 * z;
    let (x0, top) = (32.0 * z, v.lh - 72.0 * z);
    let name = p.fit(v.user, 15.0 * z * v.s, 5, 220.0 * z * v.s);
    let nw = if has(v, "name") { tw(p, &name, 15.0 * z, 5, v.s) } else { 0.0 };
    let face_w = if has(v, "face") { d + 11.0 * z } else { 0.0 };
    if let Some(mut g) = ps.piece(pc(2, format!("y|{}|{}|{}", v.user, v.avatar.is_some(), v.parts), [x0, top, (face_w + nw + 4.0 * z).max(d), d]).turns()) {
        if has(v, "face") {
            match v.avatar {
                Some(a) => g.pic(a, x0, top, d, d, d / 2.0, 0.0),
                None => { g.plain(x0, top, d, d, d / 2.0, mixed(c1, white, 0.4)); let l: String = v.user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(); g.mid(p, &l, x0 + d / 2.0, top + d / 2.0, 17.0 * z, crate::draw::c(22, 15, 56, 255), 3); }
            }
        }
        if has(v, "name") { g.text(p, &name, x0 + face_w, top + d / 2.0, 15.0 * z, ink, 5); }
    }
    let mut paper = inks(p);
    (paper.text, paper.sub, paper.accent) = (ink, ink, mixed(c1, white, 0.35));
    let step = (d + 8.0 * z, 0.0);
    let px = u.w - 32.0 * z - d - 2.0 * step.0;
    power_hits(ps, v, px, top, d, step);
    if let Some(mut g) = ps.piece(pc(3, power_key(v), [px, top, d + 2.0 * step.0, d]).typing()) { power(&mut g, p, v, &paper, px, top, d, step, d / 2.0, pad, None, 19.0 * z); }
    let gx = u.c(720.0) - d / 2.0;
    if has(v, "arrow") { ps.hit(gx, top, d, d, GO); }
    if has(v, "arrow") && let Some(mut g) = ps.piece(pc(4, format!("g|{}|{}|{}", v.checking, v.hover == Some(GO), v.typed > 0), [gx, top, d, d]).typing()) {
        go(&mut g, p, v, &paper, gx, top, d, d / 2.0, Some(pad), ink, 20.0 * z);
    }
    if let Some((t, how)) = status(v) {
        let t = p.fit(&t, 14.0 * z * v.s, 0, 520.0 * z * v.s);
        let w = tw(p, &t, 14.0 * z, 0, v.s) + 24.0 * z;
        let cx = u.c(720.0);
        let (y, h) = if under { (top + d + 4.0 * z, 22.0 * z) } else { (top - 34.0 * z, 26.0 * z) };
        if let Some(mut g) = ps.piece(pc(5, format!("n|{t}|{how}"), [cx - w / 2.0, y, w, h]).turns()) { g.pill(cx - w / 2.0, y, w, h, h / 2.0, pad); g.mid(p, &t, cx, y + h / 2.0, 14.0 * z, if how == 1 { crate::draw::c(255, 214, 207, 255) } else { ink }, 0); }
    }
}

// ── the dunes ──

/// a letter's or a number's own shape, and how high and wide it is for the rest of them
struct Shape { pix: Pixmap, at: [u32; 4] }
fn inked(p: &mut Painter, t: &str, px: f32, kind: u8) -> Option<Shape> {
    let (w, h) = ((px * 0.62 * t.chars().count().max(1) as f32 + px * 0.5).ceil() as u32, (px * 1.5).ceil() as u32);
    let mut pix = Pixmap::new(w, h)?;
    p.text_k(&mut pix.as_mut(), t, px * 0.2, h as f32 / 2.0, px, Color::WHITE, kind);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
    for (y, row) in pix.data().chunks_exact(w as usize * 4).enumerate() {
        let (Some(a), Some(b)) = (row.chunks_exact(4).position(|q| q[3] > 90), row.chunks_exact(4).rposition(|q| q[3] > 90)) else { continue };
        (x0, x1, y0, y1) = (x0.min(a as u32), x1.max(b as u32 + 1), y0.min(y as u32), y1.max(y as u32 + 1));
    }
    (x1 > x0 && y1 > y0).then_some(Shape { pix, at: [x0, y0, x1, y1] })
}
/// that shape in `col`, stretched so that its own box fills `to` (x, y, w, h: points of `pm`)
/// (tiny-skia's way takes a tenth of a second for a number this big, and everything waits for it)
fn stretched(pm: &mut PixmapMut, ink: &Shape, to: [f32; 4], col: Color) {
    let (sw, sh) = (ink.pix.width() as i32, ink.pix.height() as i32);
    let (kx, ky) = ((ink.at[2] - ink.at[0]) as f32 / to[2].max(0.1), (ink.at[3] - ink.at[1]) as f32 / to[3].max(0.1));
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let c = col.premultiply().to_color_u8();
    let c = [c.red() as u32, c.green() as u32, c.blue() as u32, c.alpha() as u32];
    let src = ink.pix.data();
    let (x0, x1) = (((to[0] - 1.0).floor() as i32).clamp(0, w), ((to[0] + to[2] + 1.0).ceil() as i32).clamp(0, w));
    let (y0, y1) = (((to[1] - 1.0).floor() as i32).clamp(0, h), ((to[1] + to[3] + 1.0).ceil() as i32).clamp(0, h));
    // (made smaller: as many points as go into one, so thin parts stay)
    let (nx, ny) = ((kx.ceil() as i32).clamp(1, 8), (ky.ceil() as i32).clamp(1, 8));
    // each column's points: where they are in the shape, and how much of the next one
    let cols: Vec<(i32, u32)> = (x0..x1).flat_map(|x| (0..nx).map(move |n| { let v = (x as f32 + (n as f32 + 0.5) / nx as f32 - to[0]) * kx + ink.at[0] as f32 - 0.5; (v.floor() as i32, (v.fract().rem_euclid(1.0) * 256.0) as u32) })).collect();
    let a = |x: i32, y: i32| if x < 0 || y < 0 || x >= sw || y >= sh { 0 } else { src[((y * sw + x) * 4 + 3) as usize] as u32 };
    let data = pm.data_mut();
    for y in y0..y1 {
        for (i, x) in (x0..x1).enumerate() {
            let mut sum = 0u32;
            for n in 0..ny {
                let v = (y as f32 + (n as f32 + 0.5) / ny as f32 - to[1]) * ky + ink.at[1] as f32 - 0.5;
                let (sy, fy) = (v.floor() as i32, (v.fract().rem_euclid(1.0) * 256.0) as u32);
                for &(sx, fx) in &cols[i * nx as usize..(i + 1) * nx as usize] {
                    sum += ((a(sx, sy) * (256 - fx) + a(sx + 1, sy) * fx) * (256 - fy) + (a(sx, sy + 1) * (256 - fx) + a(sx + 1, sy + 1) * fx) * fy) >> 16;
                }
            }
            let k = sum / (nx * ny) as u32;
            if k == 0 { continue; }
            let o = ((y * w + x) * 4) as usize;
            let under = 255 - c[3] * k / 255;
            for n in 0..4 { data[o + n] = (c[n] * k / 255 + data[o + n] as u32 * under / 255).min(255) as u8; }
        }
    }
}
/// one number as it fills its place on the face: `box_` (x, y, w, h), its own shape stretched to it, whatever the font
fn tall_digit(g: &mut G, p: &mut Painter, t: char, box_: [f32; 4], col: Color) {
    // (drawn about as big as it's shown: its edges stay sharp)
    let px = (box_[3] * g.s * 1.3).clamp(24.0, 760.0);
    // (how high and wide they are: measured small)
    let (few, up) = (px.min(200.0), px / px.min(200.0));
    let Some(all) = inked(p, "0", few, 3) else { return };
    let Some(b) = inked(p, &t.to_string(), px, 3) else { return };
    let (h0, w0) = ((all.at[3] - all.at[1]) as f32 * up, (all.at[2] - all.at[0]) as f32 * up);
    let (sy, sx) = (box_[3] / h0, (box_[3] / h0 * 1.06).min(box_[2] / w0));
    let (w, h) = ((b.at[2] - b.at[0]) as f32 * sx, (b.at[3] - b.at[1]) as f32 * sy);
    let (ox, oy) = ((box_[0] + (box_[2] - w) / 2.0 - g.ox) * g.s, (box_[1] - g.oy) * g.s);
    stretched(g.pm, &b, [ox, oy, w * g.s, h * g.s], col);
}
/// the time in numbers as tall as the dunes have them, a place each, for a sketch of them (loginart.rs)
pub fn tall_time(pm: &mut PixmapMut, p: &mut Painter, t: [char; 4], (cx, mid, k): (f32, f32, f32), small: bool, col: Color) {
    let (w, h, r) = (150.0 * k, 274.0 * k, if small { 0.74 } else { 1.0 });
    let mut g = G { pm, ox: 0.0, oy: 0.0, s: 1.0 };
    for (i, c) in t.into_iter().enumerate() {
        let x = cx + ((i as f32 - 1.5) * 170.0 + if i < 2 { -39.0 } else { 39.0 }) * k;
        tall_digit(&mut g, p, c, [x - w * r / 2.0, mid - h / 2.0 + h * (1.0 - r), w * r, h * r], col);
    }
}
/// the four numbers of the time
fn four(v: &View) -> [char; 4] {
    let h = if crate::clockfmt::h12() { (v.hms.0 + 11) % 12 + 1 } else { v.hms.0 };
    let d = |n: u32| char::from_digit(n, 10).unwrap_or('0');
    [d(h as u32 / 10), d(h as u32 % 10), d(v.hms.1 as u32 / 10), d(v.hms.1 as u32 % 10)]
}
/// what's written in the sand: the date, and which half of the day it is where the clock has twelve hours
fn in_sand(v: &View) -> String {
    let mut t = if has(v, "date") { date() } else { String::new() };
    if has(v, "time") && crate::clockfmt::h12() { if !t.is_empty() { t += "  ·  "; } t += if v.hms.0 >= 12 { "PM" } else { "AM" }; }
    t
}
/// the dunes' face for the graphics card: the numbers two by two over each other, a place each, then the strip of
/// sand before them, seen from above (the date, and what's typed), written long: it's looked at from low down
fn sanded(g: &mut G, p: &mut Painter, v: &View) {
    let cut = crate::draw::c(255, 0, 0, 255);
    if has(v, "time") { for (i, t) in four(v).into_iter().enumerate() { tall_digit(g, p, t, [(i % 2) as f32 * 384.0 + 24.0, (i / 2) as f32 * 640.0 + 20.0, 336.0, 600.0], cut); } }
    let t = in_sand(v);
    if !t.is_empty() {
        const LONG: f32 = 2.5;
        let px = 42.0 * (690.0 / tw(p, &t, 42.0, 5, 1.0).max(1.0)).min(1.0);
        let w = p.width_k(&t, px * LONG, 5);
        if let Some(mut b) = Pixmap::new((w.ceil() as u32 + 8).max(1), 190) {
            p.text_k(&mut b.as_mut(), &t, 4.0, 95.0, px * LONG, cut, 5);
            g.pm.draw_pixmap(0, 0, b.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(1.0 / LONG, 0.0, 0.0, 1.0, 384.0 - (w / 2.0 + 4.0) / LONG, 1392.0 - 95.0), None);
        }
    }
    marks(g, v);
}
/// what is typed, on that face
fn marks(g: &mut G, v: &View) {
    let (lit, dim) = (crate::draw::c(0, 255, 0, 255), crate::draw::c(0, 105, 0, 255));
    if v.quiet { return; }
    let n = v.typed.min(16);
    let step = (600.0 / n.max(1) as f32).min(44.0);
    for i in 0..n { g.plain(384.0 + (i as f32 - (n as f32 - 1.0) / 2.0) * step - 10.0, 1562.0, 20.0, 56.0, 10.0, lit); }
    if n == 0 { g.plain(304.0, 1584.0, 160.0, 12.0, 6.0, dim); }
}
/// a face with made-up contents (the picture test)
#[cfg(test)]
pub fn face_sample(p: &mut Painter, out: &mut [u8], slab: bool) { made_up(1600.0, 900.0, 1.0, |v| face_for_card(Design::Dunes, p, out, &View { parts: if slab { !NUMBERS } else { u32::MAX }, ..*v }, false)); }
/// how big the dunes' time is without the graphics card: as it's seen there
fn dunes_k(v: &View) -> f32 { v.lh / 810.0 / (1.42 * v.lh / v.lw.max(1.0)).max(1.0) * v.fit.0.clamp(0.6, 1.15) }
fn dunes(p: &mut Painter, v: &View, ps: &mut Pass) {
    if mono(v) { return slab(p, v, ps, false); }
    let u = U::of(v);
    let t = Tones::of(p);
    let [c1, c2, _] = crate::slab::colours(t.sunset, t.accent).map(shown_as);
    let (white, mixed) = (crate::draw::c(255, 255, 255, 255), |a: Color, b: Color, k: f32| crate::draw::lerp(a, b, k));
    let wrong = v.wrong && !v.message.is_empty();
    let hot = if wrong { crate::draw::c(255, 84, 70, 255) } else { c1 };
    let pale = mixed(hot, white, 0.72);
    let k = dunes_k(v);
    // (the middle of it all, and its foot in the sand)
    let (cx, mid) = (u.c(720.0), u.m(405.0) + 32.0 * k);
    let (dw, dh, w) = (166.0 * k, 274.0 * k, 760.0 * k);
    let top = mid - dh / 2.0;
    if let Some(mut g) = ps.piece(pc(SLAB_PIECE, format!("d|{}|{}|{}|{wrong}", time(v), v.checking, v.parts), [cx - w / 2.0, top - 4.0 * k, w, dh + 8.0 * k]).shakes()) {
        if has(v, "time") {
            let low = mixed(hot, c2, 0.35);
            for (i, t) in four(v).into_iter().enumerate() {
                let x = cx + ((i as f32 - 1.5) * 170.0 + if i < 2 { -39.0 } else { 39.0 }) * k - dw / 2.0;
                let at = [x + 8.0 * k, top, dw - 16.0 * k, dh];
                // (a rim of light, the glass in it, the sand in that)
                for (dx, dy) in [(-1.8, 0.0), (1.8, 0.0), (0.0, -1.8), (0.0, 1.8)] { tall_digit(&mut g, p, t, [at[0] + dx * k, at[1] + dy * k, at[2], at[3]], if v.checking { pale } else { hot }); }
                tall_digit(&mut g, p, t, at, mixed(pale, low, 0.25));
            }
            for y in [-44.0, 52.0] { g.plain(cx - 14.0 * k, mid + y * k - 14.0 * k, 28.0 * k, 28.0 * k, 14.0 * k, pale); }
        }
    }
    if let Some(mut g) = ps.piece(pc(SLAB_MARKS, format!("m|{}|{}|{}|{}|{wrong}", in_sand(v), v.typed.min(16), v.quiet, v.parts), [cx - w / 2.0, top + dh + 4.0 * k, w, 104.0 * k]).typing().shakes()) {
        let t = in_sand(v);
        if !t.is_empty() { let t = p.fit(&t, 21.0 * k * g.s, 5, w * g.s); g.mid(p, &t, cx, top + dh + 36.0 * k, 21.0 * k, pale, 5); }
        if !v.quiet {
            let n = v.typed.min(16);
            for i in 0..n { let e = 11.0 * k; g.plain(cx + (i as f32 - (n as f32 - 1.0) / 2.0) * 25.0 * k - e / 2.0, top + dh + 78.0 * k - e / 2.0, e, e, e / 2.0, mixed(pale, white, 0.5)); }
            if n == 0 { g.plain(cx - 48.0 * k, top + dh + 76.0 * k, 96.0 * k, 3.0 * k, 1.5 * k, fade(pale, 0.5)); }
        }
    }
    // (what is typed lies right over the arrow: what there is to say goes under it)
    foot(p, v, ps, &u, t.sunset, c1, true);
}
/// the desert behind it: the night, the last of the sunset, the ringed planet, the dunes one behind another
pub fn desert(data: &mut [u8], w: usize, h: usize, [c1, c2, c3]: [[f32; 3]; 3], stars: bool, logo: Option<f32>) {
    let (wf, hf) = (w as f32, h as f32);
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
    let times = |a: [f32; 3], k: f32| a.map(|v| v * k);
    let soft = |a: f32, b: f32, v: f32| { let t = ((v - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
    let shine = |v: f32| ((v * 1.5) * (2.51 * v * 1.5 + 0.03) / (v * 1.5 * (2.43 * v * 1.5 + 0.59) + 0.14)).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
    // (its colours have none: then nothing else here has either)
    let grey = c1.iter().fold(0.0f32, |a, b| a.max(*b)) - c1.iter().fold(1.0f32, |a, b| a.min(*b)) < 0.02;
    let (warm, low, black) = if grey { (c1, c1, [0.003; 3]) } else { (mix(c1, [1.0, 0.62, 0.42], 0.34), mix(c1, [1.0, 0.55, 0.35], 0.30), [0.002, 0.003, 0.009]) };
    let (line, asp) = (0.45f32, wf / hf);
    let sky = |f: f32| {
        let e = ((line - f) * 0.72).max(0.0);
        let k = soft(0.0, 0.34, e);
        let (a, b) = (times(mix(c3, c2, 0.25), 0.085), mix(black, times(c3, 0.05), 0.75));
        [0, 1, 2].map(|i| a[i] * (1.0 - k) + b[i] * k + low[i] * 0.16 * (-e * 19.0).exp() + c1[i] * 0.06 * (-e * 8.0).exp() + c2[i] * 0.075 * (-e * 4.6).exp())
    };
    // the dunes, one behind another: how low each lies, how high it swells, how many there are of it, where it begins
    let ridges = [(0.440f32, 0.045f32, 3.1f32, 0.4f32), (0.495, 0.060, 2.1, 2.1), (0.600, 0.100, 1.25, 4.35), (0.765, 0.125, 0.80, 1.30), (0.965, 0.13, 0.52, 3.35)];
    // (a long climb, a short fall)
    let edge = |i: usize, q: f32| {
        let (y, a, n, o) = ridges[i];
        let p = q * n + o + 0.22 * (q * n * 0.7 + o).sin();
        let u = p - p.floor();
        let t = if u < 0.64 { u / 0.64 } else { (1.0 - u) / 0.36 };
        let t = t * t * (3.0 - 2.0 * t) * 0.55 + t.powf(1.4) * 0.45;
        y + a * 0.4 - a * t * (0.70 + 0.30 * (p.floor() * 2.4 + o).sin())
    };
    let haze = mix(sky(line), times(warm, 0.16), 0.3);
    // (worked out once for each ridge, each row, each brightness: it's millions of points)
    let (from, step) = (-1.2f32, 1.0f32 / 700.0);
    let long = ((asp + 1.4) / step) as usize + 2;
    let lines: [Vec<f32>; 5] = std::array::from_fn(|i| (0..long).map(|k| edge(i, from + k as f32 * step)).collect());
    let at = |i: usize, q: f32| { let p = ((q - from) / step).clamp(0.0, (long - 2) as f32); let k = p as usize; let t = p - k as f32; lines[i][k] + (lines[i][k + 1] - lines[i][k]) * t };
    let tone: Vec<f32> = (0..2048).map(|k| shine((k as f32 / 2047.0).powi(2))).collect();
    let tops: Vec<[f32; 5]> = (0..w).map(|x| std::array::from_fn(|i| edge(i, x as f32 / wf * asp))).collect();
    let row = |y: usize, out: &mut [u8]| {
        let f = y as f32 / hf;
        let sk = sky(f);
        for (x, o) in out.chunks_exact_mut(4).enumerate() {
            let tp = &tops[x];
            let c = if let Some(i) = (0..5).rev().find(|i| f > tp[*i]) {
                let (q0, d, near) = (x as f32 / wf * asp, f - tp[i], i as f32 / 4.0);
                // (its crest runs on down it, to the right: one side in the light, the other in the dark)
                let q = q0 - d * (0.75 + 0.35 * (d * (11.0 - 6.0 * near) + i as f32 * 1.7).sin()) * (1.25 - 0.3 * near);
                let lit = soft(0.07, -0.07, (at(i, q + 0.006) - at(i, q - 0.006)) / 0.012);
                let fall = (d / (0.10 + 0.20 * near)).min(1.0);
                let dark = [0, 1, 2].map(|n| c3[n] * 0.040 + c2[n] * (0.006 + 0.014 * fall) + warm[n] * 0.010);
                let c = mix(dark, [0, 1, 2].map(|n| warm[n] * (0.115 + 0.03 * near) * (1.0 - 0.62 * fall) + c2[n] * 0.02), lit);
                // (ripples on the near ones; a rim of light along the top)
                let rip = if near > 0.3 { ((q0 * 0.5 + d * (4.2 - 2.2 * near)) * 105.0 * (1.0 - 0.5 * near) + 2.2 * (q0 * 5.0 + d * 8.0).sin()).sin() } else { 0.0 };
                let (r, rim) = (1.0 + rip * 0.13 * near * (d * 9.0).min(1.0), if d < 0.02 { 0.17 * (-d * 300.0).exp() * (0.2 + 0.8 * lit) } else { 0.0 });
                mix([0, 1, 2].map(|n| c[n] * r + warm[n] * rim), haze, HAZE[i])
            } else { sk };
            let n = grain(x, y);
            for i in 0..3 { o[2 - i] = (tone[(c[i].clamp(0.0, 1.0).sqrt() * 2047.0) as usize] + n).clamp(0.0, 255.0) as u8; }
            o[3] = 255;
        }
    };
    const HAZE: [f32; 5] = [0.60, 0.37, 0.19, 0.06, 0.0];
    let part = h.div_ceil(4).max(1);
    std::thread::scope(|t| for (k, rows) in data.chunks_mut(part * w * 4).enumerate() { let row = &row; t.spawn(move || for (y, out) in rows.chunks_exact_mut(w * 4).enumerate() { row(k * part + y, out); }); });
    // a great ringed planet
    {
        let (px, py, pr) = (wf * 0.79, hf * 0.19, hf * 0.088);
        let r = pr * 2.3;
        for y in ((py - r).max(0.0) as usize)..((py + r).max(0.0) as usize).min(h) { for x in ((px - r).max(0.0) as usize)..((px + r).max(0.0) as usize).min(w) {
            let (dx, dy) = (x as f32 - px, y as f32 - py);
            let (qx, qy) = (dx * 0.913 - dy * 0.407, (dx * 0.407 + dy * 0.913) * 3.9);
            let (r, rr) = ((dx * dx + dy * dy).sqrt() / pr, (qx * qx + qy * qy).sqrt() / pr);
            let lit = ((-dx * 0.72 + dy * 0.45) / pr * 0.6 + 0.4).clamp(0.02, 1.0);
            let (mut c, mut a) = ([0.0; 3], 0.0f32);
            if r < 1.0 { c = times(mix(c2, c1, 0.5 + 0.3 * (qy / pr * 2.1).sin()), 0.42 * lit); a = ((1.0 - r) * pr).min(1.0); }
            if rr > 1.40 && rr < 2.2 && !(r < 1.0 && qy < 0.0) { let g = ((rr - 1.40) * 14.0).min(1.0) * ((2.2 - rr) * 14.0).min(1.0) * if (rr - 1.86).abs() < 0.03 { 0.25 } else { 1.0 } * 0.6; c = mix(c, times(mix(c2, c1, 0.6), 0.26), if a > 0.0 { g } else { 1.0 }); a = a.max(g); }
            if a > 0.0 { let o = &mut data[(y * w + x) * 4..][..4]; for i in 0..3 { o[2 - i] = (o[2 - i] as f32 + (shine(c[i]) - o[2 - i] as f32) * a).clamp(0.0, 255.0) as u8; } }
        } }
    }
    let any = |q: f32| { let v = (q.sin() * 43758.547).abs(); v - v.floor() };
    let Some(mut pm) = PixmapMut::from_bytes(data, w as u32, h as u32) else { return };
    let light = |a: f32| crate::draw::c(240, 232, 255, a as u8);
    for i in 0..170 { let q = i as f32 + 0.5; let d = hf * (0.0011 + 0.0017 * any(q * 5.3)); Painter::pill_plain(&mut pm, wf * any(q * 12.9898), hf * 0.40 * any(q * 78.233), d, d, d / 2.0, light(50.0 + 170.0 * any(q * 3.71))); }
    // (and some that fall)
    if stars { for (x, y, l) in [(0.17, 0.10, 0.17), (0.36, 0.05, 0.11), (0.57, 0.14, 0.14), (0.93, 0.04, 0.09), (0.08, 0.27, 0.08)] {
        let mut b = tiny_skia::PathBuilder::new();
        let (x0, y0, d) = (wf * x, hf * y, hf * l);
        b.move_to(x0 - 0.83 * d, y0 + 0.56 * d); b.line_to(x0 + hf * 0.0006, y0 - hf * 0.0009); b.line_to(x0, y0); b.close();
        b.push_circle(x0 - 0.83 * d, y0 + 0.56 * d, hf * 0.0021);
        if let Some(q) = b.finish() { let mut pt = tiny_skia::Paint::default(); pt.set_color(light(215.0)); pt.anti_alias = true; pm.fill_path(&q, &pt, tiny_skia::FillRule::Winding, Transform::identity(), None); }
    } }
    // (Monolith's own mark, floating over it: `logo` says how far across)
    if let Some(at) = logo {
        let (lw, lh) = (hf * 0.109, hf * 0.24);
        let (lx, ly) = (wf * at - lw / 2.0, hf * 0.075);
        let glow = shown_as(c1);
        for i in 0..7 { let r = hf * 0.011 * (i + 1) as f32; Painter::pill_plain(&mut pm, lx - r, ly - r, lw + 2.0 * r, lh + 2.0 * r, r, fade(glow, 0.045)); }
        Painter::pill_plain(&mut pm, lx, ly, lw, lh, 0.0, crate::draw::c(226, 208, 205, 255));
        Painter::pill_plain(&mut pm, lx, ly, lw * 0.2, lh, 0.0, if grey { crate::draw::c(70, 70, 70, 255) } else { crate::draw::c(255, 122, 60, 255) });
    }
}
/// the night behind it: the sky over the sea, its light, the stars
fn night(data: &mut [u8], w: usize, h: usize, t: Tones) {
    let [c1, c2, c3] = crate::slab::colours(t.sunset, t.accent);
    let (wf, hf) = (w as f32, h as f32);
    let line = 0.645;
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
    let sky = |e: f32| {
        let k = (e / 0.5).clamp(0.0, 1.0); let k = k * k * (3.0 - 2.0 * k);
        let (a, b) = (mix(c3, c2, 0.35), mix([0.0025, 0.004, 0.008], c3.map(|v| v * 0.03), 0.6));
        let (hot, n, m) = (mix(c1, c2, 0.25), 0.13 * (-e * 26.0).exp(), 0.15 * (-e * 13.0).exp());
        [0, 1, 2].map(|i| (a[i] * 0.075) * (1.0 - k) + b[i] * k + hot[i] * n + c2[i] * m)
    };
    // (where its light stands: behind the slab, a little to the left)
    let unit = hf / (0.62 * hf / wf).max(1.0);
    let (lx, ly) = (wf * (0.5 + t.fit.1) - unit * 0.16, hf * (0.5 + t.fit.2) - unit * 0.23);
    let halo = mix(c1, [1.0; 3], 0.35);
    let shine = |v: f32| ((v * 1.5) * (2.51 * v * 1.5 + 0.03) / (v * 1.5 * (2.43 * v * 1.5 + 0.59) + 0.14)).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
    for (y, row) in data.chunks_exact_mut(w * 4).enumerate() {
        let f = y as f32 / hf;
        let sea = f > line;
        let e = if sea { (f - line) * 0.8 } else { (line - f) * 0.72 };
        let base = sky(e).map(|v| if sea { v * (0.25 + 0.75 * (-e * 9.0).exp()) } else { v });
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let d = ((x as f32 - lx).powi(2) + (y as f32 - ly).powi(2)) / (unit * unit);
            // (on the water: a column of it, broken by the waves)
            let wave = if sea { let q = (x as f32 - wf * (0.5 + t.fit.1)) / hf; (-q * q * 60.0).exp() * (0.5 + 0.5 * ((f * 260.0 / (0.3 + (f - line) * 4.0)).sin())) * 0.22 } else { 0.0 };
            let g = if sea { wave } else { 0.9 * (-d * 420.0).exp() + 0.16 * (-d * 26.0).exp() };
            let n = grain(x, y);
            for c in 0..3 { px[2 - c] = (shine(base[c] + halo[c] * g) + n).clamp(0.0, 255.0) as u8; }
            px[3] = 255;
        }
    }
    let any = |q: f32| { let v = (q.sin() * 43758.547).abs(); v - v.floor() };
    let Some(mut pm) = PixmapMut::from_bytes(data, w as u32, h as u32) else { return };
    for i in 0..150 { let q = i as f32; let d = hf * (0.0012 + 0.0018 * any(q * 5.3)); Painter::pill_plain(&mut pm, wf * any(q * 12.9898), hf * line * 0.9 * any(q * 78.233), d, d, d / 2.0, crate::draw::c(240, 232, 255, (60.0 + 170.0 * any(q * 3.71)) as u8)); }
}

// ── what's behind them ──

/// the wallpaper softened: made small, blurred, drawn back at full size
fn soften(sharp: &[u8], w: u32, h: u32) -> (Vec<[f32; 3]>, usize, usize) {
    let (wu, hu) = (w as usize, h as usize);
    let k = (w.min(h) as usize / 108).max(1);
    let (sw, sh) = ((wu / k).max(1), (hu / k).max(1));
    let mut small = vec![[0f32; 3]; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let mut sum = [0u32; 3];
            // (a few of its pixels each way are enough: it's blurred next)
            let step = (k / 3).max(1);
            let mut n = 0;
            let mut yy = y * k;
            while yy < ((y + 1) * k).min(hu) {
                let mut xx = x * k;
                while xx < ((x + 1) * k).min(wu) { let i = (yy * wu + xx) * 4; for c in 0..3 { sum[c] += sharp[i + c] as u32; } n += 1; xx += step; }
                yy += step;
            }
            for c in 0..3 { small[y * sw + x][c] = sum[c] as f32 / n.max(1) as f32; }
        }
    }
    // (blurred as numbers, not as bytes: a dark picture has few bytes to step through, and every step showed
    // as a stair along the small picture's squares)
    let mut other = small.clone();
    for _ in 0..2 {
        for y in 0..sh { for x in 0..sw {
            let mut sum = [0f32; 3];
            for d in 0..7usize { let xx = (x + d).saturating_sub(3).min(sw - 1); for c in 0..3 { sum[c] += small[y * sw + xx][c]; } }
            other[y * sw + x] = [sum[0] / 7.0, sum[1] / 7.0, sum[2] / 7.0];
        } }
        for y in 0..sh { for x in 0..sw {
            let mut sum = [0f32; 3];
            for d in 0..7usize { let yy = (y + d).saturating_sub(3).min(sh - 1); for c in 0..3 { sum[c] += other[yy * sw + x][c]; } }
            small[y * sw + x] = [sum[0] / 7.0, sum[1] / 7.0, sum[2] / 7.0];
        } }
    }
    (small, sw, sh)
}
/// where a place of the big picture falls among the small one's `n` places: the three it's mixed from, and
/// how much of each (a curve through three, not a line between two: lines showed as facets)
fn among(at: usize, big: usize, n: usize) -> ([usize; 3], [f32; 3]) {
    let t = (at as f32 + 0.5) * n as f32 / big as f32 - 0.5;
    let i = t.round();
    let d = t - i;
    let at = |k: f32| (i + k).clamp(0.0, n as f32 - 1.0) as usize;
    ([at(-1.0), at(0.0), at(1.0)], [0.5 * (0.5 - d) * (0.5 - d), 0.75 - d * d, 0.5 * (0.5 + d) * (0.5 + d)])
}
/// a grain of noise for a pixel, half a step either way: added before a slow slope is rounded, so it has no stripes
fn grain(x: usize, y: usize) -> f32 { ((x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA6B)).wrapping_mul(0xC2B2_AE35) >> 16 & 0xff) as f32 / 255.0 - 0.5 }

/// the Porthole's window in its soft backdrop: the picture as it is, shaded a little towards its
/// middle for the time
fn cut_window(data: &mut [u8], s: &[u8], w: u32, h: u32, t: Tones) {
    let (wu, hu) = (w as usize, h as usize);
    let f = [t.frame.2 as f32, t.frame.1 as f32, t.frame.0 as f32];
    let (cx, cy, r, _) = window_put(w as f32, h as f32, t.fit, t.win);
    let span = |c: f32, n: usize| ((c - r - 1.0).floor().max(0.0) as usize)..((c + r + 2.0).ceil().max(0.0) as usize).min(n);
    for y in span(cy, hu) { for x in span(cx, wu) {
        let dist = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
        let cover = (r - dist + 0.5).clamp(0.0, 1.0);
        if cover <= 0.0 { continue; }
        let i = (y * wu + x) * 4;
        let dark = 0.36 - 0.28 * (dist / (r * 0.7)).min(1.0);
        for c in 0..3 { let v = s[i + c] as f32 * (1.0 - dark) + f[c] * 0.2 * dark; data[i + c] = (data[i + c] as f32 * (1.0 - cover) + v * cover).round() as u8; }
    } }
}

/// a design's backdrop for a screen of `w` × `h` pixels. `sharp`: the wallpaper at that size (B, G,
/// R, A), where the design shows it
pub fn back_of(d: Design, sharp: Option<&[u8]>, w: u32, h: u32, t: Tones) -> Option<Pixmap> {
    let mut out = soft_back(d, sharp, w, h, t)?;
    if let Some(s) = sharp.filter(|s| d == Design::Porthole && s.len() == (w * h * 4) as usize) { cut_window(out.data_mut(), s, w, h, t); }
    Some(out)
}
/// the same without the Porthole's window
fn soft_back(d: Design, sharp: Option<&[u8]>, w: u32, h: u32, t: Tones) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let (wu, hu) = (w as usize, h as usize);
    let f = [t.frame.2 as f32, t.frame.1 as f32, t.frame.0 as f32];
    let sharp = sharp.filter(|s| s.len() == wu * hu * 4);
    // (towards the frame colour by `a`: what stands on the picture stays readable)
    let shade = |px: &mut [u8], a: f32| { for c in 0..3 { px[c] = (px[c] as f32 * (1.0 - a) + f[c] * a).round() as u8; } px[3] = 255; };
    match d {
        Design::Dots => {
            out.fill(crate::draw::c(t.frame.0, t.frame.1, t.frame.2, 255));
            let (pitch, cols, rows, ox, oy) = grid(w, h, t.fit.0);
            // (one unlit dot, laid in every cell)
            let Some(mut cell) = Pixmap::new(pitch as u32, pitch as u32) else { return Some(out) };
            cell.fill(crate::draw::c(t.frame.0, t.frame.1, t.frame.2, 255));
            let mix = |a: u8, b: u8| (a as f32 * 0.91 + b as f32 * 0.09).round() as u8;
            let r = pitch as f32 * 4.0 / 18.0;
            Painter::pill_plain(&mut cell.as_mut(), pitch as f32 / 2.0 - r, pitch as f32 / 2.0 - r, 2.0 * r, 2.0 * r, r, crate::draw::c(mix(t.frame.0, t.text.0), mix(t.frame.1, t.text.1), mix(t.frame.2, t.text.2), 255));
            let (pu, data) = (pitch as usize, out.data_mut());
            for gy in 0..rows as usize { for gx in 0..cols as usize { for row in 0..pu {
                let o = ((oy as usize + gy * pu + row) * wu + ox as usize + gx * pu) * 4;
                data[o..o + pu * 4].copy_from_slice(&cell.data()[row * pu * 4..(row + 1) * pu * 4]);
            } } }
        }
        Design::Record => {
            // (flat: lighter at the top left, darker towards the bottom right)
            let (a, b) = ([f[0] * 0.9 + t.text.2 as f32 * 0.1, f[1] * 0.9 + t.text.1 as f32 * 0.1, f[2] * 0.9 + t.text.0 as f32 * 0.1], [f[0] * 0.62, f[1] * 0.62, f[2] * 0.62]);
            let (dx, dy) = (0.906f32, 0.423f32);
            let span = wu as f32 * dx + hu as f32 * dy;
            let data = out.data_mut();
            for y in 0..hu { for x in 0..wu {
                let k = ((x as f32 * dx + y as f32 * dy) / span / 0.62).clamp(0.0, 1.0);
                let o = (y * wu + x) * 4;
                let n = grain(x, y);
                for c in 0..3 { data[o + c] = (a[c] + (b[c] - a[c]) * k + n).round().clamp(0.0, 255.0) as u8; }
                data[o + 3] = 255;
            } }
        }
        Design::Tuner | Design::Outline | Design::Rail => {
            match sharp { Some(s) => out.data_mut().copy_from_slice(s), None => out.fill(crate::draw::c(40, 40, 44, 255)) }
            let across: Vec<f32> = (0..wu).map(|x| { let k = x as f32 / wu as f32; if k < 0.55 { 0.45 - 0.3 * k / 0.55 } else { 0.15 + 0.3 * (k - 0.55) / 0.45 } }).collect();
            let data = out.data_mut();
            for y in 0..hu {
                let k = y as f32 / hu as f32;
                let down = match d { Design::Tuner => 0.4, Design::Outline => if k < 0.4 { 0.35 - 0.2 * k / 0.4 } else { 0.15 + 0.45 * (k - 0.4) / 0.6 }, _ => 0.0 };
                for (x, px) in data[y * wu * 4..(y + 1) * wu * 4].chunks_exact_mut(4).enumerate() { shade(px, if d == Design::Rail { across[x] } else { down }); }
            }
        }
        Design::Slab => night(out.data_mut(), wu, hu, t),
        Design::Dunes => desert(out.data_mut(), wu, hu, crate::slab::colours(t.sunset, t.accent), t.stars, t.logo.then_some(0.5 + t.fit.1)),
        Design::Porthole | Design::Away => {
            let a = if d == Design::Away { 0.5 } else { 0.55 };
            // (the soft picture spread over the screen: across first, a row of the small one at a time)
            let soft = sharp.map(|s| soften(s, w, h));
            let (sw, sh) = soft.as_ref().map_or((1, 1), |s| (s.1, s.2));
            let cols: Vec<([usize; 3], [f32; 3])> = (0..wu).map(|x| among(x, wu, sw)).collect();
            let wide: Vec<[f32; 3]> = soft.as_ref().map(|(small, ..)| (0..sh).flat_map(|y| { let row = &small[y * sw..(y + 1) * sw]; cols.iter().map(move |(i, k)| { let mut v = [0f32; 3]; for c in 0..3 { v[c] = row[i[0]][c] * k[0] + row[i[1]][c] * k[1] + row[i[2]][c] * k[2]; } v }) }).collect()).unwrap_or_default();
            let data = out.data_mut();
            for y in 0..hu {
                let (ri, rk) = among(y, hu, sh);
                for (x, px) in data[y * wu * 4..(y + 1) * wu * 4].chunks_exact_mut(4).enumerate() {
                    let n = grain(x, y);
                    for c in 0..3 {
                        let v = if wide.is_empty() { [44.0, 40.0, 40.0][c] } else { wide[ri[0] * wu + x][c] * rk[0] + wide[ri[1] * wu + x][c] * rk[1] + wide[ri[2] * wu + x][c] * rk[2] };
                        px[c] = (v * (1.0 - a) + f[c] * a + n).round().clamp(0.0, 255.0) as u8;
                    }
                    px[3] = 255;
                }
            }
        }
    }
    Some(out)
}
/// the same, the wallpaper read for it (only where the design shows it)
pub fn backdrop(d: Design, path: Option<&std::path::PathBuf>, w: u32, h: u32, t: Tones) -> Option<Pixmap> {
    let sharp = if matches!(d, Design::Dots | Design::Record | Design::Slab | Design::Dunes) { None } else { path.and_then(|p| crate::wall::render_big(p, w, h)) };
    back_of(d, sharp.as_deref(), w, h, t)
}

/// a design whole on one picture: its backdrop and every piece as `v` has them
fn whole(p: &mut Painter, d: Design, w: u32, h: u32, sharp: Option<&[u8]>, v: &View) -> Option<Pixmap> {
    let mut out = back_of(d, sharp, w, h, Tones { fit: v.fit, win: v.places[0], ..Tones::of(p) })?;
    let (pieces, _) = layout(d, p, v);
    for pc in pieces {
        let Some(mut pix) = Pixmap::new(((pc.at[2] * v.s).ceil() as u32).max(1), ((pc.at[3] * v.s).ceil() as u32).max(1)) else { continue };
        paint(d, pc.id, pc.k, p, &mut pix.as_mut(), v);
        crate::draw::blit_over(&mut out.as_mut(), &pix, (pc.at[0] * v.s).round() as i32, (pc.at[1] * v.s).round() as i32, None);
    }
    Some(out)
}
/// made-up contents to show a design with (the drawings' own), on a screen `lw` × `lh` at scale `s`
fn made_up<R>(lw: f32, lh: f32, s: f32, f: impl FnOnce(&View) -> R) -> R {
    let media = crate::widgets::Media { playing: true, title: "Low Tide, Slow Light".into(), artist: "Paper Harbour".into(), pos: 112.0, len: 220.0, ..Default::default() };
    let lyrics = [(0.0, "and the lamps went out by the pier".to_string()), (1.0, "we let the water keep the hour".to_string()), (2.0, "nobody rowing, nobody near".to_string())];
    let came = [Came { app: "Messages".into(), n: 3, when: "21:44".into() }, Came { app: "Mail".into(), n: 2, when: "21:41".into() }, Came { app: "Downloads".into(), n: 1, when: "21:39".into() }];
    let user = std::env::var("USER").unwrap_or_else(|_| "you".into());
    f(&View { lw, lh, s, quiet: false, typed: 5, message: "", checking: false, wrong: false, caps: false, user: &user, avatar: None, hover: None, hold: None, fp: Default::default(),
        hms: crate::stats::clock_parts().0, weather: None, media: &media, art: None, lyrics: &lyrics, line: Some(1), came: &came, mins: 12, tab: 0, net: "wifi", still: true, parts: parts(), fit: (1.0, 0.0, 0.0), places: HOME })
}
// ── in the widget editor ──

/// what there is to show a design with in the editor (nothing playing: a made-up song; what came
/// while you were away is always made up)
pub struct Sample<'a> { pub media: &'a crate::widgets::Media, pub art: Option<&'a Pixmap>, pub lyrics: &'a [(f32, String)], pub line: Option<usize>, pub weather: Option<&'a crate::desk::Weather>, pub avatar: Option<&'a Pixmap> }
impl<'a> Sample<'a> {
    pub fn of(c: &'a crate::widgets::Ctx) -> Sample<'a> { Sample { media: c.media, art: c.art, lyrics: c.lyrics.as_ref().map_or(&[], |l| &l.0.lines), line: c.lyrics.as_ref().and_then(|l| l.1), weather: c.weather, avatar: c.avatar } }
    fn view<R>(&self, lw: f32, lh: f32, s: f32, quiet: bool, places: Places, f: impl FnOnce(&View) -> R) -> R {
        made_up(lw, lh, s, |m| {
            let mut v = View { quiet, weather: self.weather, avatar: self.avatar, parts: parts(), fit: fit(), places, ..*m };
            // (a song that's playing: itself, always with a line before and after, so nothing jumps as it's sung)
            if !self.media.title.is_empty() {
                (v.media, v.art, v.lyrics) = (self.media, self.art, self.lyrics);
                v.line = (self.lyrics.len() > 2).then(|| self.line.unwrap_or(1).clamp(1, self.lyrics.len() - 2));
            }
            f(&v)
        })
    }
}
/// a screen the editor shows a design on: its size (logical), its scale, and whether the password
/// is on another one
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct On { pub lw: f32, pub lh: f32, pub s: f32, pub quiet: bool }
/// the design's parts on a screen, each with its box
pub fn spots(d: Design, p: &mut Painter, sm: &Sample, on: On, places: &Places) -> Vec<Spot> { sm.view(on.lw, on.lh, on.s, on.quiet, *places, |v| laid(d, p, v).2) }
/// the design being arranged and where its parts are this moment (what draws them asks here)
static ARRANGED: std::sync::Mutex<Option<(Design, Places)>> = std::sync::Mutex::new(None);
pub fn arrange(now: Option<(Design, Places)>) { *ARRANGED.lock().unwrap_or_else(|e| e.into_inner()) = now; if now.is_none() { BACKS.lock().unwrap_or_else(|e| e.into_inner()).clear(); } }
/// one of its parts on its own picture (`s`: the picture's scale), `opts` as `part_opts` has them
pub fn paint_part(p: &mut Painter, pm: &mut PixmapMut, s: f32, opts: &serde_json::Value, c: &crate::widgets::Ctx) {
    let Some((d, places)) = *ARRANGED.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let n = |k: &str| opts[k].as_f64().unwrap_or(0.0) as f32;
    let (g, on) = (n("part") as usize, On { lw: n("lw").max(1.0), lh: n("lh").max(1.0), s: n("s").max(0.5), quiet: opts["quiet"].as_bool() == Some(true) });
    Sample::of(c).view(on.lw, on.lh, on.s, on.quiet, places, |v| {
        let (pieces, _, spots) = laid(d, p, v);
        let Some(at) = spots.iter().find(|x| x.g == g).map(|x| [x.at[0].floor(), x.at[1].floor()]) else { return };
        for pc in pieces.iter().filter(|q| groups(d)[g].pieces.contains(&q.id)) {
            let Some(mut pix) = Pixmap::new(((pc.at[2] * s).ceil() as u32).max(1), ((pc.at[3] * s).ceil() as u32).max(1)) else { continue };
            paint(d, pc.id, pc.k * s / on.s, p, &mut pix.as_mut(), v);
            crate::draw::blit_over(pm, &pix, ((pc.at[0] - at[0]) * s).round() as i32, ((pc.at[1] - at[1]) * s).round() as i32, None);
        }
    });
}
/// what `paint_part` goes by; it changes when the part has to be drawn again
pub fn part_opts(g: usize, on: On) -> serde_json::Value { serde_json::json!({ "part": g, "lw": on.lw, "lh": on.lh, "s": on.s, "quiet": on.quiet, "bits": parts() }) }
/// the part shows something that goes by the second (the Dots' seconds, how far the song is)
pub fn by_second(d: Design, g: usize) -> bool { matches!((d, groups(d).get(g).map_or("", |g| g.id)), (Design::Dots, "seconds") | (Design::Record, "line") | (Design::Away, "song")) }

/// the backdrops made for the editor, let go of when it closes: the picture (the Porthole's without
/// its window), and the sharp wallpaper its window shows
struct Back { key: String, plain: Option<Pixmap>, sharp: Option<Vec<u8>> }
static BACKS: std::sync::Mutex<Vec<Back>> = std::sync::Mutex::new(Vec::new());
/// counted up when one is there
pub static BACK_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the arranged design's backdrop laid into `canvas` (`w` × `h`): nothing the first time, it's made
/// on a thread and the shell is told
pub fn paint_back(p: &Painter, canvas: &mut [u8], w: u32, h: u32, screen: &str) {
    let Some((d, places)) = *ARRANGED.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let path = crate::wall::path_for(screen).filter(|_| !matches!(d, Design::Dots | Design::Record | Design::Slab | Design::Dunes));
    let t = Tones { win: places[0], ..Tones::of(p) };
    let key = format!("{d:?} {path:?} {w}x{h} {:?} {:?} {:?} {:?} {} {} {}", t.frame, t.text, t.fit, t.accent, t.sunset, t.stars, t.logo);
    let mut l = BACKS.lock().unwrap_or_else(|e| e.into_inner());
    match l.iter().find(|b| b.key == key) {
        Some(Back { plain: Some(px), sharp, .. }) => {
            canvas.copy_from_slice(px.data());
            if let Some(s) = sharp { cut_window(canvas, s, w, h, t); }
        }
        // (on its way)
        Some(_) => {}
        None => {
            if l.len() > 11 { l.remove(0); }
            l.push(Back { key: key.clone(), plain: None, sharp: None });
            std::thread::spawn(move || {
                let sharp = path.and_then(|x| crate::wall::render_big(&x, w, h));
                // (the window is cut each time it's laid: it can be anywhere)
                let plain = soft_back(d, sharp.as_deref(), w, h, t);
                let mut l = BACKS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(b) = l.iter_mut().find(|b| b.key == key) { b.plain = plain; b.sharp = sharp.filter(|s| d == Design::Porthole && s.len() == (w * h * 4) as usize); }
                drop(l);
                BACK_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::pages::redraw();
            });
        }
    }
}

/// a design as a little picture (Settings): with made-up contents, its corners as drawn
pub fn thumb(p: &mut Painter, d: Design, w: u32, h: u32, sharp: Option<&[u8]>, places: Places) -> Option<Pixmap> {
    let s = w as f32 / 1440.0;
    made_up(1440.0, h as f32 / s, s, |v| crate::draw::exact(|| whole(p, d, w, h, sharp, &View { places, ..*v })))
}

/// the lock screen as it always was, sketched: the island, a clock and the password box
fn sketch_free(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32) {
    let k = w / 1440.0;
    let f = p.colors.frame;
    let (panel, text, accent) = (crate::draw::c(f.0, f.1, f.2, 235), p.colors.text, p.colors.accent);
    Painter::pill_plain(pm, w / 2.0 - 170.0 * k, 0.0, 340.0 * k, 44.0 * k, 20.0 * k, panel);
    let t = "12:00";
    let tw = p.width_k(t, 150.0 * k, 3);
    p.text_k(pm, t, (w - tw) / 2.0, h * 0.36, 150.0 * k, text, 3);
    Painter::pill_plain(pm, w / 2.0 - 210.0 * k, h * 0.86 - 61.0 * k, 420.0 * k, 64.0 * k, 32.0 * k, panel);
    Painter::pill_plain(pm, w / 2.0 - 202.0 * k, h * 0.86 - 53.0 * k, 48.0 * k, 48.0 * k, 24.0 * k, fade(text, 0.25));
    Painter::pill_plain(pm, w / 2.0 + 154.0 * k, h * 0.86 - 53.0 * k, 48.0 * k, 48.0 * k, 24.0 * k, accent);
    for i in 0..3 { Painter::pill_plain(pm, w / 2.0 - 76.0 * k + i as f32 * 54.0 * k, h * 0.86 + 17.0 * k, 44.0 * k, 44.0 * k, 22.0 * k, fade(panel, 0.75)); }
}

/// the choices as little lock screens; a press picks one. How tall it is
#[allow(clippy::too_many_arguments)]
pub fn gallery(p: &mut Painter, mut pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut crate::prefs::Prefs, hits: &mut Vec<(f32, f32, f32, f32, crate::prefs::Hit)>) -> f32 {
    use crate::prefs::Hit;
    // (three by three, as the login screen's; a row that isn't full sits in the middle)
    let cols = if w < 420.0 { 2 } else { 3 };
    let gap = 10.0;
    let tw_ = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
    let ph = (tw_ * 9.0 / 16.0).floor();
    let th = ph + 30.0;
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    let now = st.v["lock"]["design"].as_str().unwrap_or("free").to_string();
    let now = if DESIGNS.iter().any(|d| d.0 == now) { now } else { "free".into() };
    let wall = crate::wall::path_for("");
    let looks = format!("{} {:?}", crate::loginart::looks(p, &st.v), wall);
    // (the switches a design has: another one's don't have its card made again)
    let own = |k: &str| { let v = &st.v["lock"]; let mut o: String = PARTS.iter().filter(|q| q.1.split(' ').any(|w| w == k)).map(|q| if v["part"][q.0].as_bool() == Some(false) { '0' } else { '1' }).collect(); if k == "dunes" { o += v["dunes"].as_str().unwrap_or(""); } o };
    let put = |k: &str| st.v["lock"]["place"][k].to_string();
    // (the wallpaper at the pictures' size: read once, for all of them, when one has to be made)
    let mut small: Option<Option<Vec<u8>>> = None;
    let mut picked = None;
    for (i, (k, label)) in DESIGNS.iter().enumerate() {
        let (cx, cy) = (x + crate::pick::across(i, DESIGNS.len(), cols) * (tw_ + gap), y + (i / cols) as f32 * (th + gap));
        let hit = Hit::Set("lock.design", k);
        if now == *k { picked = Some((cx, cy, tw_, ph)); }
        if let Some(pm) = pm.as_deref_mut() {
            let t = crate::pick::tile("lock design", i, now == *k, st.hover.as_ref() == Some(&hit));
            t.draw(pm, (cx, cy, tw_, th), s, |pm| {
            crate::prefs::boxed(pm, cx, cy, tw_, ph, 12.0, t.fill(high, highest, high), 1.0, crate::draw::rim(fade(text, 0.12), high), s);
            let inset = 3.0;
            let (iw, ih) = (((tw_ - inset * 2.0) * s).ceil() as u32, ((ph - inset * 2.0) * s).ceil() as u32);
            crate::loginart::kept(pm, format!("lockdesign {k} {iw}x{ih} {looks} {} {}", put(k), own(k)), ((cx + inset) * s).round() as i32, ((cy + inset) * s).round() as i32, iw, ih, |q| {
                // (not for those that don't show it)
                let sharp = if matches!(from_name(k), None | Some(Design::Dots | Design::Record | Design::Slab | Design::Dunes)) { None } else { small.get_or_insert_with(|| wall.as_ref().and_then(|w| crate::wall::render_big(w, iw, ih))).as_deref() };
                let pic = match from_name(k) {
                    Some(d) => thumb(p, d, iw, ih, sharp, places_in(&st.v["lock"], d)),
                    None => crate::lock::backdrop(wall.as_ref(), iw, ih, p.colors.frame).map(|mut b| { sketch_free(p, &mut b.as_mut(), iw as f32, ih as f32); b }),
                };
                let Some(pic) = pic else { return };
                // (in the card's own corners)
                let mut mask = tiny_skia::Mask::new(iw, ih);
                if let Some(m) = &mut mask { crate::draw::box_mask(m, 0.0, 0.0, iw as f32, ih as f32, 9.0 * s); }
                q.draw_pixmap(0, 0, pic.as_ref(), &PixmapPaint::default(), Transform::identity(), mask.as_ref());
            });
            let px = 12.5 * s;
            let label = crate::i18n::tr(label);
            let lw = p.width_k(label, px, 5);
            p.text_k(pm, label, cx * s + (tw_ * s - lw) / 2.0, (cy + ph + 14.0) * s, px, crate::draw::lerp(sub, text, t.k), 5);
            });
        }
        hits.push((cx, cy, tw_, th, hit));
    }
    if let Some(pm) = pm { crate::pick::ring(pm, "lock design", picked, (x, y), 12.0, 2.5, accent, s); }
    DESIGNS.len().div_ceil(cols) as f32 * (th + gap)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a key typed on the dunes: the face drawn on from the last one is the one drawn whole
    #[test]
    fn a_key_on_the_dunes_leaves_the_numbers() {
        let mut p = Painter::new();
        let (w, h) = crate::slab::FACE;
        let blank = || vec![0u8; (w * h * 4) as usize];
        made_up(1600.0, 900.0, 1.0, |v| {
            let (mut on, mut anew) = (blank(), blank());
            for (typed, keep) in [(0, false), (3, true), (1, true), (0, true)] { face_for_card(Design::Dunes, &mut p, &mut on, &View { typed, quiet: false, ..*v }, keep); }
            face_for_card(Design::Dunes, &mut p, &mut anew, &View { typed: 0, quiet: false, ..*v }, false);
            assert!(on == anew);
            for (typed, keep) in [(0, false), (3, true), (1, true), (0, true)] { face_for_card(Design::Slab, &mut p, &mut on, &View { typed, quiet: false, ..*v }, keep); }
            face_for_card(Design::Slab, &mut p, &mut anew, &View { typed: 0, quiet: false, ..*v }, false);
            assert!(on == anew);
        });
    }

    #[test]
    fn every_choice_has_its_design_and_free_has_none() {
        assert_eq!(DESIGNS.len(), 10);
        assert_eq!(from_name("free"), None);
        for (word, _) in &DESIGNS[1..] { assert!(from_name(word).is_some(), "{word}"); }
        assert_eq!(from_name("something else"), None);
    }

    #[test]
    fn the_grid_is_the_drawing_s_on_a_screen_of_its_shape() {
        // (1440 × 810: dots 18 apart, 80 across and 45 down, nothing left over)
        assert_eq!(grid(1440, 810, 1.0), (18, 80, 45, 0, 0));
        // (what's left over is shared between the two sides)
        let (pitch, cols, rows, ox, oy) = grid(2560, 1440, 1.0);
        assert_eq!(pitch, 32);
        assert_eq!((cols * pitch + 2 * ox, rows * pitch + 2 * oy), (2560, 1440));
        // (a tall screen: by its width, so the sixty columns of the time and the seconds fit)
        assert!(grid(1080, 1920, 1.0).1 >= 60);
        // (smaller: more dots; bigger than drawn it isn't made)
        assert!(grid(1440, 810, 0.6).1 > 80);
        assert_eq!(grid(1440, 810, 1.3), grid(1440, 810, 1.0));
    }

    #[test]
    fn an_outline_is_the_edge_alone() {
        let mut pm = Pixmap::new(40, 40).unwrap();
        Painter::pill_plain(&mut pm.as_mut(), 5.0, 5.0, 30.0, 30.0, 0.0, Color::WHITE);
        hollow(&mut pm, 3.0);
        let a = |x: usize, y: usize| pm.data()[(y * 40 + x) * 4 + 3];
        assert_eq!(a(20, 20), 0, "the middle is empty");
        assert_eq!(a(6, 20), 255, "the edge stays");
        assert_eq!(a(20, 33), 255);
        assert_eq!(a(2, 2), 0, "nothing where nothing was");
    }

    /// every design on a picture: LD_PNG=folder [LD_WALL=picture] cargo test lock_design_pictures -- --ignored
    #[test]
    #[ignore]
    fn lock_design_pictures() {
        let Ok(dir) = std::env::var("LD_PNG") else { return };
        let wall = std::env::var("LD_WALL").ok().map(std::path::PathBuf::from);
        let mut p = Painter::new();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let weather = crate::desk::Weather { temp: 4.0, code: 0, day: false, city: "Valencia".into(), hours: (0..6).map(|i| (format!("{:02}:00", 22 + i), 4.0 - i as f32, 0)).collect(), ..Default::default() };
        let mut save = |p: &mut Painter, name: &str, d: Design, (w, h, s): (u32, u32, f32), tweak: &dyn Fn(&mut View)| {
            let sharp = wall.as_ref().and_then(|x| crate::wall::render_big(x, w, h));
            let t = std::time::Instant::now();
            let pic = made_up(w as f32 / s, h as f32 / s, s, |v| { let mut v = *v; v.weather = Some(&weather); tweak(&mut v); whole(p, d, w, h, sharp.as_deref(), &v) }).unwrap();
            eprintln!("{name}: {:.0} ms", t.elapsed().as_secs_f32() * 1000.0);
            let mut data = pic.data().to_vec();
            for px in data.chunks_exact_mut(4) { px.swap(0, 2); }
            tiny_skia::PixmapRef::from_bytes(&data, w, h).unwrap().to_owned().save_png(format!("{dir}/{name}.png")).unwrap();
        };
        let hd = (1920, 1080, 1.0);
        let only = std::env::var("LD_ONLY").ok();
        for (word, _) in DESIGNS[1..].iter().filter(|d| only.as_deref().is_none_or(|o| o == d.0)) {
            let d = from_name(word).unwrap();
            save(&mut p, word, d, hd, &|_| {});
            save(&mut p, &format!("{word}-wrong"), d, hd, &|v| { v.typed = 0; v.wrong = true; v.message = "That's not the password"; });
            save(&mut p, &format!("{word}-quiet"), d, hd, &|v| v.quiet = true);
            save(&mut p, &format!("{word}-hold"), d, hd, &|v| { v.hold = Some((OFF, 1.0, 0.6)); v.typed = 0; });
            save(&mut p, &format!("{word}-wide"), d, (3440, 1440, 1.0), &|_| {});
            save(&mut p, &format!("{word}-tall"), d, (1080, 1920, 1.0), &|_| {});
            save(&mut p, &format!("{word}-small"), d, (1366, 768, 1.0), &|v| v.typed = 30);
            save(&mut p, &format!("{word}-bare"), d, hd, &|v| { v.parts = 0; v.media = &NONE; v.came = &[]; });
            save(&mut p, &format!("{word}-moved"), d, hd, &|v| v.fit = (0.75, 0.12, -0.08));
        }
        if only.is_some() { return; }
        for tab in 1..5 { save(&mut p, &format!("rail-tab{tab}"), Design::Rail, hd, &|v| v.tab = tab); }
        save(&mut p, "rail-finger", Design::Rail, hd, &|v| v.fp = crate::widgets::Fp { st: 1, t: 1.0, there: true });
    }
    static NONE: std::sync::LazyLock<crate::widgets::Media> = std::sync::LazyLock::new(Default::default);

    const ALL: [Design; 9] = [Design::Tuner, Design::Outline, Design::Record, Design::Rail, Design::Dots, Design::Porthole, Design::Away, Design::Slab, Design::Dunes];
    fn at<R>(lw: f32, lh: f32, places: Places, f: impl FnOnce(&View) -> R) -> R { made_up(lw, lh, 1.0, |v| f(&View { places, parts: u32::MAX, ..*v })) }

    /// every piece of every design is in one part that can be moved, and no two parts share one
    #[test]
    fn every_piece_is_in_a_part() {
        let mut p = Painter::new();
        for d in ALL {
            assert!(groups(d).len() <= MOST);
            assert_eq!(from_name(word(d)), Some(d));
            let ids: Vec<u8> = at(1920.0, 1080.0, HOME, |v| layout(d, &mut p, v).0.iter().map(|q| q.id).collect());
            for id in &ids { assert_eq!(groups(d).iter().filter(|g| g.pieces.contains(id)).count(), 1, "{d:?} piece {id}"); }
            for g in groups(d) { for w in g.needs.iter().chain(g.more) { assert!(PARTS.iter().any(|x| x.0 == *w && x.1.split(' ').any(|n| n == word(d))), "{d:?} {w}"); } }
        }
    }

    /// a part put somewhere else goes there with its buttons, the others stay; and it never leaves the screen
    #[test]
    fn a_part_goes_where_it_is_put() {
        let mut p = Painter::new();
        for (lw, lh) in [(1920.0f32, 1080.0f32), (3440.0, 1440.0), (1080.0, 1920.0)] { for d in ALL {
            let home = at(lw, lh, HOME, |v| laid(d, &mut p, v));
            for (i, g) in groups(d).iter().enumerate() {
                let mut l = HOME;
                l[i] = Put { x: 0.05, y: -0.06, k: if g.fixed { 1.0 } else { 0.8 }, off: false };
                let now = at(lw, lh, l, |v| laid(d, &mut p, v));
                let of = |x: &(Vec<Piece>, Vec<Hit>, Vec<Spot>)| x.2.iter().find(|s| s.g == i).map(|s| s.at);
                // (this computer has no battery)
                if g.id == "status" && of(&home).is_none() { continue; }
                let (Some(a), Some(b)) = (of(&home), of(&now)) else { panic!("{d:?} {} isn't there", g.id) };
                assert!(a != b, "{d:?} {} stayed", g.id);
                assert!((b[2] / a[2] - if g.fixed { 1.0 } else { 0.8 }).abs() < 0.02, "{d:?} {}: {a:?} {b:?}", g.id);
                // (its buttons are where they were on it)
                for (h0, h1) in home.1.iter().zip(&now.1).filter(|(h, _)| group_of(d, h.4) == g.id) {
                    let k = b[2] / a[2];
                    assert!((h1.0 - b[0] - (h0.0 - a[0]) * k).abs() < 1.5 && (h1.1 - b[1] - (h0.1 - a[1]) * k).abs() < 1.5, "{d:?} {} button {}", g.id, h0.4);
                }
                for s in &now.2 { if s.g != i && !(d == Design::Porthole && g.id == "window") { let was = home.2.iter().find(|q| q.g == s.g).unwrap(); assert_eq!(was.at, s.at, "{d:?}: {} moved with {}", groups(d)[s.g].id, g.id); } }
                // (dragged far off: it stops at the edge)
                l[i] = Put { x: 1.5, y: 1.5, k: SIZES.1, off: false };
                let far = at(lw, lh, l, |v| laid(d, &mut p, v));
                let b = of(&far).unwrap();
                assert!(b[0] + b[2] <= lw.max(a[0] + a[2]) + 1.5 && b[1] + b[3] <= lh.max(a[1] + a[3]) + 1.5, "{d:?} {} at {lw}: {b:?}", g.id);
            }
        } }
    }
    /// taken away: neither its pieces nor its buttons; what holds the password stays whatever is kept
    #[test]
    fn a_part_can_be_taken_away() {
        let mut p = Painter::new();
        for d in ALL { for (i, g) in groups(d).iter().enumerate() {
            let v = serde_json::json!({ "place": { word(d): { g.id: { "off": true, "x": 0.1 } } } });
            let l = places_in(&v, d);
            let (pieces, hits, _) = at(1920.0, 1080.0, l, |v| laid(d, &mut p, v));
            let there = pieces.iter().any(|q| g.pieces.contains(&q.id));
            assert_eq!(there, g.stays, "{d:?} {}", g.id);
            if there { continue; }
            { assert!(!hits.iter().any(|h| group_of(d, h.4) == g.id), "{d:?} {}", g.id); }
        } }
    }
    /// what's kept is read back the same, and what's where it was drawn isn't kept
    #[test]
    fn the_places_are_kept() {
        let mut l = HOME;
        l[1] = Put { x: 0.125, y: -0.25, k: 1.5, off: false };
        l[3] = Put { off: true, ..Put::HOME };
        let kept = places_kept(Design::Tuner, &l);
        assert_eq!(kept.as_object().unwrap().len(), 2);
        assert_eq!(places_in(&serde_json::json!({ "place": { "tuner": kept } }), Design::Tuner), l);
        assert_eq!(places_in(&serde_json::Value::Null, Design::Rail), HOME);
        // (nonsense in the file: as drawn, or as far as it can go)
        assert_eq!(places_in(&serde_json::json!({ "place": { "rail": { "rail": { "x": "far", "k": 90 } } } }), Design::Rail)[1], Put { k: SIZES.1, ..Put::HOME });
    }

    #[test]
    fn the_places_keep_to_their_corner() {
        let v = |lw: f32, lh: f32| U { z: (lh / 810.0).min(lw / 1440.0), w: lw, h: lh, dx: 0.0, dy: 0.0 };
        // (the drawing's own size: every place where it was drawn)
        let u = v(1440.0, 810.0);
        assert_eq!((u.l(40.0), u.r(1400.0), u.c(720.0), u.t(24.0), u.b(726.0), u.m(405.0)), (40.0, 1400.0, 720.0, 24.0, 726.0, 405.0));
        // (a wide screen: the right things stay as far from the right edge, the middle in the middle)
        let u = v(3440.0, 1440.0);
        assert!((u.w - u.r(1400.0) - 40.0 * u.z).abs() < 0.01);
        assert_eq!(u.c(720.0), 1720.0);
    }
}
