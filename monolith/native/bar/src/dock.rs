//! The dock when Desktop mode is off (the shell's dock/Dock.qml): your pinned apps and the open
//! ones on a capsule of their own along the bottom (dock.*: its cells' size and spacing, the
//! capsule's opacity and edge, the dots under open apps), centred.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::desk::{App, Hit};
use crate::draw::Painter;

#[derive(Clone, PartialEq, Debug)]
pub struct Spec { pub enabled: bool, pub cell: f32, pub spacing: f32, pub opacity: f32, pub border: bool, pub dots: bool, pub margin: u32, pub radius: f32, pub running: bool, pub hidden: Vec<String>, pub exclusive: bool,
    /// when it shows ("always", "dodge", "empty", "edge"), how long it stays once the pointer's gone (ms)
    pub show: String, pub hide_delay: u64,
    /// over fullscreen apps too; along the top instead of the bottom
    pub on_top: bool, pub top: bool,
    /// the screen edge it sits along: "bottom", "top", "left" or "right" (dock.position)
    pub edge: String,
    /// which open apps it lists beside the pinned ones ("all", "workspace", "screen"), only those on
    /// its own screen, and how many at most (0: all)
    pub scope: String, pub own_screen: bool, pub max_apps: usize,
    /// its own colour (Dock → Its own colour): None the theme's
    pub colour: Option<(u8, u8, u8)>,
    /// the outline's (Dock → Outline colour): None the theme's, or a shade of the dock's own colour
    pub line: Option<(u8, u8, u8)>,
    /// the icons' look ("normal", "tinted", "tintedopen" (tinted, the open apps in their own colours, #108),
    /// "clear", "dark") and the tint (None: the accent);
    /// liquid glass of its own (Dock → Glass)
    pub icon_look: String, pub icon_tint: Option<(u8, u8, u8)>, pub glass: bool,
    /// Desktop mode's start button first in the dock (Dock → Start button): None off, Some(grid)
    /// the app grid instead of the distribution's logo
    pub start: Option<bool>,
    /// one piece with the Frame style's border (set by the shell, not a setting): it comes out of
    /// the frame's inside edge, in the frame's colour, square where it meets it
    pub joined: bool,
    /// a music player after the apps (Dock → Player in the dock, #62): None off; Some("") whatever
    /// is playing, else that player's name (Dock → Which player)
    pub player: Option<String>,
    /// the bar's modules in the dock (dock.modules, Dock → Modules): the ones before the apps and
    /// the ones after them; how big they are (1: made for the dock's size)
    pub before: Vec<String>, pub after: Vec<String>, pub mod_size: f32,
    /// the apps grow under the pointer, their neighbours with them (Dock → Magnify on hover →
    /// "Its neighbours too"): None off
    pub mag: Option<Mag>,
    /// how many notifications each app has waiting, on its icon (Dock → Notification badges, off
    /// until switched on), the bubble's colour (None: the accent), the apps left out
    pub badges: bool, pub badge_colour: Option<(u8, u8, u8)>, pub badges_off: Vec<String> }

/// Dock → Magnify on hover, the neighbours too: how big the app under the pointer gets (1.6: 160 %),
/// how many apps either side of it grow with it, and how long it takes to come up (seconds)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mag { pub max: f32, pub reach: f32, pub secs: f32 }

/// The apps as they are under the pointer: each point along the dock is moved away from the
/// pointer by how much the apps between the two have grown, so what's under the pointer stays
/// under it and the rest makes room. `px`: the pointer; `lo..hi`: the apps, at rest; `r`: how far
/// either side it reaches; `a`: how much bigger the one under the pointer is (0.6: 160 %). All in
/// the picture's pixels. What's before or after the apps moves with their ends, its size its own
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lens { a: f32, r: f32, px: f32, lo: f32, hi: f32 }

impl Lens {
    fn g(&self, x: f32) -> f32 {
        let u = ((x.clamp(self.lo, self.hi) - self.px) / self.r).clamp(-1.0, 1.0);
        self.a * self.r * (u / 2.0 + (std::f32::consts::PI * u).sin() / std::f32::consts::TAU)
    }
    /// how far the point at `x` (at rest) is moved
    pub fn d(&self, x: f32) -> f32 { self.g(x) - self.g(self.px) }
    /// in whole pixels: how far before its place at rest the dock starts now (0 or less), and how
    /// much longer it is
    pub fn fit(&self) -> (i32, i32) {
        let (a, b) = (self.d(self.lo).floor(), self.d(self.hi).ceil());
        (a as i32, (b - a) as i32)
    }
    /// where the point at `x` (at rest) is in the dock's picture, which starts where the dock does now
    pub fn to(&self, x: f32) -> f32 { x + self.d(x) - self.d(self.lo).floor() }
}

/// an app drawn bigger than its cell (paint_big): which, its middle along the dock's picture, its
/// size, and its own zoom (pressed: a little smaller)
#[derive(Clone, Copy, Debug)]
pub struct Big { pub i: usize, pub mid: f32, pub size: f32, pub zoom: f32,
    /// its badge: the number, and how far in it is (0 … 1)
    pub badge: (u32, f32) }

/// a colour's code ("#rrggbb")
pub fn code(t: &str) -> Option<(u8, u8, u8)> {
    let t = t.strip_prefix('#')?;
    if t.len() != 6 || !t.is_ascii() { return None; }
    Some((u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?))
}
/// the dock's own colour in its settings (`d`: dock.*), None: the theme's
pub fn own_colour(d: &serde_json::Value) -> Option<(u8, u8, u8)> { d["colour"].as_str().and_then(code) }

/// the outline when none was picked for it, as it looks: on a dock with a colour of its own a shade
/// of that (the theme's line was left on it, faint grey), else the theme's line as it lies on the
/// dock. For Settings too: its swatch, and where the setting starts
pub fn line_now(c: &crate::palette::Colors, own: Option<(u8, u8, u8)>) -> (u8, u8, u8) {
    let mix = |a: (u8, u8, u8), b: (f32, f32, f32), k: f32| { let m = |x: u8, y: f32| (x as f32 + (y * 255.0 - x as f32) * k).round() as u8; (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2)) };
    match own {
        Some(o) => { let l = crate::finish::rel_lum(o.0 as f32 / 255.0, o.1 as f32 / 255.0, o.2 as f32 / 255.0); let ink = if l > 0.18 { 0.0 } else { 1.0 }; mix(o, (ink, ink, ink), 0.4) }
        // (a Color is made for the buffers: blue first)
        None => mix(c.card, (c.hair.blue(), c.hair.green(), c.hair.red()), c.hair.alpha()),
    }
}

/// the palette on a dock of this colour: its words, dots and lines dark on a light one and light
/// on a dark one (the theme's own where they can be read on it), what's lit on it a step from it
fn on_colour(c: &crate::palette::Colors, bg: (u8, u8, u8)) -> crate::palette::Colors {
    use crate::finish::{contrast, rel_lum};
    let f = |c: (u8, u8, u8)| (c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0);
    let (r, g, b) = f(bg);
    let bl = rel_lum(r, g, b);
    // (a Color is made for the buffers: blue first)
    let reads = |c: Color, least: f32| contrast(rel_lum(c.blue(), c.green(), c.red()), bl) >= least;
    let mut n = c.clone();
    let ink = if contrast(1.0, bl) >= contrast(0.0, bl) { (255u8, 255u8, 255u8) } else { (0, 0, 0) };
    let ink_a = |a: u8| crate::draw::c(ink.0, ink.1, ink.2, a);
    n.card = bg; n.frame = bg;
    if !reads(c.text, 4.5) { n.text = ink_a(255); }
    if !reads(c.dim, 3.0) { n.dim = ink_a(190); }
    if !reads(c.accent, 2.0) { n.accent = ink_a(255); n.ink = crate::draw::c(bg.0, bg.1, bg.2, 255); n.roles.insert("on_primary".into(), bg); }
    n.hair = ink_a(46);
    let step = |k: f32| { let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8; (m(bg.0, ink.0), m(bg.1, ink.1), m(bg.2, ink.2)) };
    n.roles.insert("surface_container_high".into(), step(0.12));
    n.roles.insert("secondary_container".into(), step(0.24));
    n
}

impl Spec {
    pub fn load() -> Spec {
        let v = crate::prefs::load();
        let d = &v["dock"];
        let n = |k: &str, def: f64| d[k].as_f64().unwrap_or(def);
        Spec {
            enabled: d["enabled"].as_bool() != Some(false),
            joined: false,
            cell: n("size", 56.0).clamp(24.0, 128.0) as f32,
            spacing: n("spacing", 4.0).clamp(0.0, 40.0) as f32,
            opacity: n("opacity", 1.0).clamp(0.0, 1.0) as f32,
            border: d["border"].as_bool() != Some(false),
            dots: d["dots"].as_bool() != Some(false),
            margin: n("margin", 12.0).clamp(0.0, 600.0) as u32,
            radius: n("radius", -1.0) as f32,
            running: d["running"].as_bool() != Some(false),
            hidden: d["hiddenScreens"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect(),
            exclusive: d["exclusive"].as_bool() == Some(true),
            show: d["show"].as_str().filter(|x| ["always", "dodge", "empty", "edge"].contains(x)).map(String::from).unwrap_or_else(|| if d["onEmpty"].as_bool() != Some(false) { "empty".into() } else { "edge".into() }),
            hide_delay: n("hideDelay", 400.0).clamp(0.0, 10000.0) as u64,
            on_top: d["onTop"].as_bool() == Some(true),
            top: d["position"].as_str() == Some("top"),
            edge: d["position"].as_str().filter(|x| ["bottom", "top", "left", "right"].contains(x)).unwrap_or("bottom").to_string(),
            scope: d["runningScope"].as_str().unwrap_or("all").to_string(),
            own_screen: d["ownScreen"].as_bool() == Some(true),
            max_apps: n("maxApps", 0.0).max(0.0) as usize,
            icon_look: d["iconStyle"].as_str().filter(|x| ["tinted", "tintedopen", "clear", "dark"].contains(x)).unwrap_or("normal").to_string(),
            icon_tint: d["iconTint"].as_str().and_then(code),
            colour: own_colour(d),
            line: d["outlineColour"].as_str().and_then(code),
            glass: d["glass"].as_str() == Some("liquid") && !crate::draw::look().liquid,
            start: match d["start"].as_str() { Some("distro") => Some(false), Some("grid") => Some(true), _ => None },
            player: (d["player"].as_bool() == Some(true)).then(|| crate::widgets::follow_of(&v)),
            before: crate::barpage::dock_zones(&v).swap_remove(0),
            after: crate::barpage::dock_zones(&v).swap_remove(1),
            mod_size: n("moduleSize", 1.0).clamp(0.6, 1.4) as f32,
            mag: (d["magnify"].as_bool() == Some(true) && d["magnifyKind"].as_str() == Some("wave")).then(|| Mag {
                max: n("magnifySize", 1.6).clamp(1.1, 2.5) as f32,
                reach: n("magnifyReach", 2.0).clamp(1.0, 5.0) as f32,
                secs: n("magnifySpeed", 0.15).clamp(0.0, 0.6) as f32,
            }),
            badges: d["badges"].as_bool() == Some(true),
            badge_colour: d["badgeColour"].as_str().and_then(code),
            badges_off: crate::badges::off_of(d),
        }
    }
    /// how much of an icon's cell its picture takes: the tile the tinted, clear and dark looks stand on is bigger
    fn icon_part(&self) -> f32 { if self.icon_look == "normal" { 0.68 } else { 0.78 } }
    /// the room magnifying needs (logical, whole): past each of the dock's two ends, and past its
    /// side away from the screen's edge, where the big icons stand out of it
    pub fn mag_room(&self) -> (u32, u32) {
        let Some(m) = self.mag else { return (0, 0) };
        let end = ((m.max - 1.0) * (self.cell + self.spacing) * m.reach / 2.0).ceil() as u32 + 1;
        let f = self.icon_part();
        (end, (self.cell * (f * m.max - 0.5 - f / 2.0) - 8.0).max(0.0).ceil() as u32 + 2)
    }
    /// the lens for `n` apps, `before` (logical) of modules before them, the pointer at `px` along
    /// the dock at rest (logical), `k` of the way up; in the picture's pixels (`s`: its scale).
    /// None: nothing grows
    pub fn lens(&self, n: usize, before: f32, px: f32, k: f32, s: f32) -> Option<Lens> {
        let m = self.mag?;
        if n == 0 || k <= 0.001 { return None; }
        let lo = (8.0 + before + if self.start.is_some() { self.cell + self.spacing } else { 0.0 }) * s;
        let hi = lo + (n as f32 * self.cell + (n as f32 - 1.0) * self.spacing) * s;
        let l = Lens { a: (m.max - 1.0) * k.min(1.0), r: (m.reach * (self.cell + self.spacing) * s).max(1.0), px: px * s, lo, hi };
        // (the pointer too far from the apps for any to grow)
        (l.d(lo) != 0.0 || l.d(hi) != 0.0).then_some(l)
    }
    /// where a dragged app lands (arranging): its slot, dragged `d` px from slot `f`
    pub fn drop_index(&self, f: usize, d: f32, pinned_n: usize) -> usize {
        ((f as f32 + d / (self.cell + self.spacing)).round().max(0.0) as usize).min(pinned_n.saturating_sub(1))
    }
    /// along the left or right edge: the apps one under another
    pub fn vert(&self) -> bool { self.edge == "left" || self.edge == "right" }
    /// the capsule's size for this many apps (logical): along its edge, then across
    pub fn size(&self, n: usize) -> (u32, u32) {
        let n = (n + self.start.is_some() as usize).max(1) as f32;
        ((n * self.cell + (n - 1.0) * self.spacing + 16.0).ceil() as u32, (self.cell + 16.0).ceil() as u32)
    }
    /// the player's buttons' size (logical, #62)
    fn btn(&self) -> f32 { (self.cell * 0.6).clamp(24.0, 44.0) }
    /// how long the player makes the dock (logical, #62): the gap with its line, then the cover,
    /// the song and the three buttons; down a side the cover and play/pause under it
    pub fn player_len(&self) -> f32 {
        let c = self.cell;
        if self.vert() { PL_GAP + c + 4.0 + self.btn() } else { PL_GAP + c + 10.0 + text_w(c) + 6.0 + 3.0 * self.btn() + 4.0 }
    }
    /// it has any of the bar's modules
    pub fn has_mods(&self) -> bool { !self.before.is_empty() || !self.after.is_empty() }
    /// one of these kinds is among them
    pub fn has_mod(&self, kinds: &[&str]) -> bool { self.before.iter().chain(&self.after).any(|m| kinds.contains(&crate::barpage::kind_of(m))) }
    /// how much bigger than on the bar its modules are drawn: a bar's icon is 18 px on 40, the
    /// dock's cell sets the size here
    pub fn mod_k(&self) -> f32 { (self.cell / 42.0 * self.mod_size).clamp(0.5, 3.0) }
    /// the bar's settings as its modules here are drawn with: as tall as a cell, whatever the bar's
    /// height (its options, the clock's theme and the rest, are the bar's)
    pub fn mod_spec(&self) -> crate::island::Spec {
        let mut sp = crate::island::Spec::load();
        sp.height = (self.cell / self.mod_k()).round() as u32 + 10;
        sp.bottom = self.edge == "bottom";
        sp.side = match self.edge.as_str() { "left" => 1, "right" => 2, _ => 0 };
        sp
    }
    /// the room its modules take before and after the apps (logical), `lens` how long each group is
    /// itself: a thin line in a gap between them and the apps; `cells`: there's something else on it
    pub fn mod_room(lens: (f32, f32), cells: bool) -> (f32, f32) {
        let (b, a) = lens;
        (if b > 0.0 { b + if cells || a > 0.0 { PL_GAP } else { 0.0 } } else { 0.0 }, if a > 0.0 { a + if cells { PL_GAP } else { 0.0 } } else { 0.0 })
    }
    /// the capsule's size with the player `k` of the way in and `mods` px of modules; `n` 0 with
    /// modules on it: no empty cell
    pub fn size_all(&self, n: usize, k: f32, mods: f32) -> (u32, u32) {
        if n == 0 && self.start.is_none() && mods > 0.0 {
            let pl = if k > 0.0 { self.player_len() * k.min(1.0) } else { 0.0 };
            return ((16.0 + mods + pl).ceil() as u32, (self.cell + 16.0).ceil() as u32);
        }
        let (a, c) = self.size_with(n, k);
        ((a as f32 + mods).ceil() as u32, c)
    }
    /// the capsule's size with the player `k` of the way in (0 none … 1 whole, as it slides open)
    pub fn size_with(&self, n: usize, k: f32) -> (u32, u32) {
        let (a, c) = self.size(n);
        if k <= 0.0 { return (a, c); }
        ((a as f32 + self.player_len() * k.min(1.0)).ceil() as u32, c)
    }
}

/// a player's name as shown (#62): playerctl's ("spotify", "firefox") with a capital
pub fn player_name(n: &str) -> String {
    let mut c = n.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// the gap between the apps and the player, a thin line in it (logical, #62)
const PL_GAP: f32 = 14.0;
/// the song's room beside the cover (logical, #62)
fn text_w(cell: f32) -> f32 { (cell * 2.4).clamp(96.0, 240.0) }

/// the dock's player as drawn (#62): the song, the cover, how far in (0..1, None: no length);
/// `there` false: the player picked isn't open (its name, "Not playing", no buttons); the part
/// under the pointer (0 previous, 1 play/pause, 2 next)
pub struct Player<'a> { pub title: String, pub artist: String, pub playing: bool, pub art: Option<&'a Pixmap>, pub frac: Option<f32>, pub there: bool, pub hover: Option<u8> }

/// the bar's modules as the dock draws them: the settings, what they show, the tray's icons, the
/// sound's levels; how much room there is for each group just now (on its way to `Spec::mod_room`)
pub struct Mods<'a> { pub spec: &'a crate::island::Spec, pub data: &'a crate::island::Data, pub tray: &'a [Option<&'a Pixmap>], pub levels: &'a [f32], pub room: (f32, f32), pub settled: bool }

/// how long each group of modules is (logical, 0: nothing of it to show)
pub fn mod_lens(p: &mut Painter, spec: &Spec, md: &crate::island::Spec, data: &crate::island::Data, tray: &[Option<&Pixmap>]) -> (f32, f32) {
    let k = spec.mod_k();
    let mut one = |l: &[String]| (crate::island::dock_zone(p, None, l, 0.0, 0.0, 1.0, spec.vert(), md, data, tray, &[], &mut Vec::new()) * k).ceil();
    (one(&spec.before), one(&spec.after))
}

pub fn icon_by_id(id: &str, px: u32) -> Option<Pixmap> { crate::desk::icon_by_id(id, px) }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// arranging (an app held half a second, or `monolith dock`): the pinned ones' count; the one dragged
/// (arranging or not) and how far
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edit { pub on: bool, pub pinned_n: usize, pub drag: Option<(usize, f32)>,
    /// magnifying: the apps as they are under the pointer now
    pub mag: Option<Lens> }

/// the dock's colour when it's part of the Frame's frame: the frame's, all but solid; see-through as the frame is
pub fn joined_card(c: &crate::palette::Colors, spec: &Spec) -> Color { let f = crate::island::bar_fill(c, &crate::island::Spec::of(&crate::prefs::load())); if f.alpha() < 0.995 { return f; } Color::from_rgba(f.red(), f.green(), f.blue(), spec.opacity.clamp(0.98, 1.0)).unwrap_or(f) }

/// the dock's picture (paint_in), in its own colour if it has one
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, apps: &[App], hover: Option<usize>, ed: Edit, zoom: &[f32], mo: &mut crate::draw::Motion, t: f32, pl: Option<(&Player, f32)>, md: Option<&Mods>, bigs: &mut Vec<Big>) -> Vec<(f32, f32, Hit)> {
    let Some(c) = spec.colour else { return paint_in(p, canvas, w, h, s, spec, apps, hover, ed, zoom, mo, t, pl, md, bigs) };
    let on = on_colour(&p.colors, c);
    let was = std::mem::replace(&mut p.colors, on);
    let hits = paint_in(p, canvas, w, h, s, spec, apps, hover, ed, zoom, mo, t, pl, md, bigs);
    p.colors = was;
    hits
}

#[allow(clippy::too_many_arguments)]
fn paint_in(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, spec: &Spec, apps: &[App], hover: Option<usize>, ed: Edit, zoom: &[f32], mo: &mut crate::draw::Motion, t: f32, pl: Option<(&Player, f32)>, md: Option<&Mods>, bigs: &mut Vec<Big>) -> Vec<(f32, f32, Hit)> {
    use crate::draw::{mid as id, OUT_BACK, OUT_CUBIC};
    let moving = crate::draw::anim_speed() > 0.0;
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32, h as f32);
    // (along a side: laid out the same way, along and across swapped)
    let vert = spec.vert();
    let at = |a: f32, c: f32| if vert { (c, a) } else { (a, c) };
    let sz = |a: f32, c: f32| if vert { (c, a) } else { (a, c) };
    let r = if spec.radius >= 0.0 { (spec.radius * s).min(wf.min(hf) / 2.0) } else { (wf.min(hf) / 2.0).min(22.0 * s) };
    // (the frame's own fill, as draw_frame has it: its colour as solid as said, whatever the style's panels are)
    let card = if spec.joined { joined_card(&p.colors, spec) } else { alpha(p.colors.card(), spec.opacity) };
    let picked = spec.line.map(|c| crate::draw::c(c.0, c.1, c.2, 255));
    let edge = picked.unwrap_or_else(|| if spec.colour.is_some() { let l = line_now(&p.colors, spec.colour); crate::draw::c(l.0, l.1, l.2, 255) } else { p.colors.hair });
    // (one piece with the frame: the frame's colour, its edge side square, past the edge it meets)
    if spec.joined {
        let (x, y, w2, h2) = match spec.edge.as_str() { "top" => (0.0, 0.0, wf, hf / 2.0), "left" => (0.0, 0.0, wf / 2.0, hf), "right" => (wf / 2.0, 0.0, wf / 2.0, hf), _ => (0.0, hf / 2.0, wf, hf / 2.0) };
        if card.alpha() < 0.98 {
            // (see-through: one shape, its corners at the edge past it. Two over each other were
            // darker where they met)
            use crate::finish::Flat::Box;
            crate::finish::flat(&mut pm, &[Box(0.0, 0.0, wf, hf, r), Box(x, y, w2, h2, 0.0)], 1.0);
            let m = 2.0 * r + 2.0;
            let (x, y, w2, h2) = match spec.edge.as_str() { "top" => (0.0, -m, wf, hf + m), "left" => (-m, 0.0, wf + m, hf), "right" => (0.0, 0.0, wf + m, hf), _ => (0.0, 0.0, wf, hf + m) };
            Painter::pill_plain(&mut pm, x, y, w2, h2, r, card);
        } else {
            Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, card);
            Painter::pill_plain(&mut pm, x, y, w2, h2, 0.0, card);
        }
    }
    // (its own liquid glass, Dock → Glass: the capsule a pane of glass bending the wallpaper, the
    // style's fill a light tint on it)
    let own_glass = spec.glass && !spec.joined && {
        let tint = Color::from_rgba(card.red(), card.green(), card.blue(), card.alpha().min(0.22)).unwrap_or(card);
        crate::finish::glass_card(&mut pm, 0.0, 0.0, wf, hf, r, 1.0, Some(tint)).is_some()
    };
    if own_glass || spec.joined {
    } else if spec.border && spec.opacity > 0.02 {
        Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, edge);
        crate::notify::clear_inside(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s);
        Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, r - s, card);
    } else if spec.opacity > 0.0 { Painter::pill(&mut pm, 0.0, 0.0, wf, hf, r, card); }
    if spec.opacity > 0.02 && !own_glass && !spec.joined { crate::finish::panel(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0), s, picked.unwrap_or(p.colors.accent)); }
    // (part of the Frame's frame: no pane of its own, its rim ran along where they meet)
    if !spec.joined { crate::finish::glass_pane(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0)); }
    // (a pane of glass has a rim, no line: one you picked goes on it all the same)
    if own_glass && spec.border && let Some(l) = picked { Painter::edge_only(&mut pm, 0.0, 0.0, wf, hf, r, s, l); }
    let cell = spec.cell * s;
    let hi = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    // (the modules before the apps take their room first)
    let mut x = 8.0 * s + md.map_or(0.0, |m| m.room.0) * s;
    let y = 8.0 * s;
    let slot = cell + spec.spacing * s;
    let reach = ed.drag.map_or(0, |(f, _)| crate::island::reach(f, ed.pinned_n, apps.len()));
    let target = ed.drag.map(|(f, d)| spec.drop_index(f, d / s, reach));
    // (magnifying: not while the apps are arranged or one is carried)
    let lens = ed.mag.filter(|_| !ed.on && ed.drag.is_none());
    // (the start button, first: the distribution's logo or the app grid, in the accent; it opens
    // the launcher. Lit under the pointer like an app)
    if let Some(grid) = spec.start {
        if hover == Some(usize::MAX) && !ed.on { let (px, py) = at(x, y); Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), hi); }
        let (cx, cy) = at(x + cell / 2.0, y + cell / 2.0);
        let px = (spec.cell * 0.5).clamp(14.0, 64.0);
        if grid { crate::cc::glyph_f(p, &mut pm, "apps", cx / s, cy / s, px, p.colors.accent, s, true); }
        else {
            let g = crate::desk::distro_logo().to_string();
            let gw = p.width_k(&g, px * s, 4);
            p.text_k(&mut pm, &g, cx - gw / 2.0, cy, px * s, p.colors.accent, 4);
        }
        hits.push((x / s, (x + cell) / s, Hit::Start));
        x += slot;
    }
    let mut held: Option<(usize, f32, f32)> = None;
    for (i, a) in apps.iter().enumerate() {
        let x_slot = x;
        // (arranging: the dragged one under the pointer, the others making room)
        let shift = match (ed.drag, target) {
            (Some((f, d)), _) if f == i => d,
            (Some((f, _)), Some(t)) if i < reach && f < t && i > f && i <= t => -slot,
            (Some((f, _)), Some(t)) if i < reach && f > t && i >= t && i < f => slot,
            _ => 0.0,
        };
        // (each app's place eases there, kept by the app: the others slide aside as one's dragged
        // past them, and the one let go glides into its new place)
        let key = id(&format!("dkx {}", a.id), 0);
        let dragged = ed.drag.is_some_and(|(f, _)| f == i);
        let xs = if dragged { mo.set(key, (x_slot + shift) / s); x_slot + shift } else { mo.to(key, (x_slot + shift) / s, 220.0, OUT_CUBIC) * s };
        // (held: a little bigger; arranging: each wiggling, a little out of step with the others)
        let grow = mo.to(id(&format!("dkg {}", a.id), 0), if dragged { 1.12 } else { 1.0 }, 220.0, OUT_CUBIC);
        let wig = if ed.on && !dragged && moving { let ph = ((i * 53) % 140) as f32 / 1000.0; 2.4 * ((t + ph) / 0.52 * std::f32::consts::TAU).sin() } else { 0.0 };
        // (the focused app's tile in the selected colour, the one pointed at in the high container)
        let sel = p.colors.m("secondary_container", (79, 79, 79), 1.0);
        // (the one held: drawn last, over the others it passes)
        if dragged { held = Some((i, xs, grow)); hits.push((x_slot / s, (x_slot + cell) / s, Hit::App(i))); x = x_slot + slot; continue; }
        // (magnified: where it starts now and how long it is; its tile and dots in its middle)
        let (xl, len) = match lens { Some(l) => { let a0 = l.to(xs); (a0, l.to(xs + cell) - a0) } None => (xs, cell) };
        let xs = if lens.is_some() { xl + (len - cell) / 2.0 } else { xs };
        if a.focused && !ed.on && hover != Some(i) { let (px, py) = at(xs, y); Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), sel); }
        if hover == Some(i) || ed.drag.is_some_and(|(f, _)| f == i) { let (px, py) = at(xs, y); Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), if a.focused && !ed.on { sel } else { hi }); }
        // (it grows under the pointer and gives when pressed: `zoom`. With its neighbours growing
        // too it's the lens that makes it bigger: only the press is left of its own)
        let z = zoom.get(i).copied().unwrap_or(1.0);
        let z = if spec.mag.is_some() && !ed.on { z.min(1.0) } else { z };
        // (its notifications' number: popping in, popping again as it goes up; the last one stays
        // on the bubble while that shrinks away)
        let bubble = if spec.badges {
            let (kk, kn) = (id(&format!("dkn {}", a.id), 0), id(&format!("dkn {}", a.id), 1));
            let was = mo.goal(kn).unwrap_or(0.0) as u32;
            let lively = crate::draw::intensity() > 0.0;
            if a.badge > was && was > 0 && lively && !ed.on && mo.goal(kk) == Some(1.0) { mo.set(kk, 0.7); }
            if a.badge > 0 { mo.set(kn, a.badge as f32); }
            let on = a.badge > 0 && !ed.on;
            let k = mo.to(kk, if on { 1.0 } else { 0.0 }, if on { 320.0 } else { 160.0 }, if on && lively { OUT_BACK } else { OUT_CUBIC });
            if k <= 0.0 && !on { mo.set(kn, 0.0); }
            (if a.badge > 0 { a.badge } else { was }, k)
        } else { (0, 0.0) };
        // (magnified: drawn once this picture is on the dock's surface, where it can stand out of
        // the dock: paint_big)
        if lens.is_some() { bigs.push(Big { i, mid: xl + len / 2.0, size: len, zoom: z * grow, badge: bubble }); }
        else { let (cx, cy) = at(xs + cell / 2.0, y + cell / 2.0); icon(p, &mut pm, spec, a, cx, cy, cell, z * grow, wig, 0); badge(p, &mut pm, spec, bubble, cx, cy, cell, z * grow, s); }
        if spec.dots && a.running && !ed.on {
            let dw = if a.focused { 10.0 } else { 5.0 } * s;
            // (on the screen's side of the icon)
            let c = if spec.edge == "left" || spec.edge == "top" { y + 3.0 * s } else { y + cell - 7.0 * s };
            let (px, py) = at(xs + (cell - dw) / 2.0, c);
            let (pw, ph) = sz(dw, 4.0 * s);
            Painter::pill(&mut pm, px, py, pw, ph, 2.0 * s, if a.focused { p.colors.accent } else { p.colors.dim });
        }
        // arranging: × takes a pinned one off, the pin keeps an open one (top right, 22 px)
        // (popping in as arranging starts)
        let bk = if ed.on && !dragged { mo.to(id(&format!("dkb {}", a.id), 0), 1.0, 260.0, OUT_BACK) } else { mo.set(id(&format!("dkb {}", a.id), 0), 0.0); 0.0 };
        if ed.on && ed.drag.is_none_or(|(f, _)| f != i) && bk > 0.02 {
            let pinned = i < ed.pinned_n;
            let d = 22.0 * s * bk;
            let (bx, by) = at(xs + cell - d + 4.0 * s, y - 4.0 * s);
            let (bx, by) = (bx.max(0.0), by);
            // (the × in the card's colour, solid: at the panel's opacity, a few per cent under Liquid
            // Glass, it was gone and the badge a plain red dot)
            let (bg, fg) = if pinned { (p.colors.m("error", (160, 160, 160), 1.0), { let mut c = p.colors.card(); c.set_alpha(1.0); c }) } else { (p.colors.accent, p.colors.m("on_primary", (0, 0, 0), 1.0)) };
            Painter::pill(&mut pm, bx, by.max(0.0), d, d, d / 2.0, bg);
            crate::cc::glyph_f(p, &mut pm, if pinned { "close" } else { "push_pin" }, (bx + d / 2.0) / s, (by.max(0.0) + d / 2.0) / s, 15.0 * bk, fg, s, true);
            hits.push(((x_slot + cell - d) / s - 2.0, (x_slot + cell) / s + 6.0, if pinned { Hit::Unpin(i) } else { Hit::Pin(i) }));
        }
        hits.push((x_slot / s, (x_slot + cell) / s, Hit::App(i)));
        x = x_slot + slot;
    }
    // (magnified: what comes after the apps is as much further on as they have grown)
    if let Some(l) = lens { x = l.to(x); }
    // (the player after the apps, sliding open with the dock: #62)
    if let Some((pv, k)) = pl.filter(|x| x.1 > 0.001 && !ed.on) {
        let x0 = x - spec.spacing * s;
        if k >= 0.999 { player(p, &mut pm, spec, pv, x0, y, s, &mut hits); }
        else if let Some(mut off) = Pixmap::new(w, h) {
            // (drawn whole on a sheet of its own, then put on as far in as it is, faint as it comes,
            // and none of it past the capsule's round end)
            let mut junk = Vec::new();
            player(p, &mut off.as_mut(), spec, pv, x0, y, s, &mut junk);
            let mut shape = Pixmap::new(w, h);
            if let Some(sh) = &mut shape { Painter::pill(&mut sh.as_mut(), s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0), Color::WHITE); }
            let mask = shape.map(|sh| tiny_skia::Mask::from_pixmap(sh.as_ref(), tiny_skia::MaskType::Alpha));
            pm.draw_pixmap(0, 0, off.as_ref(), &tiny_skia::PixmapPaint { opacity: k * k, ..Default::default() }, tiny_skia::Transform::identity(), mask.as_ref());
        }
    }
    // arranging: add apps, and done
    if let Some((i, xs, grow)) = held {
        if let Some(a) = apps.get(i) {
            let (px, py) = at(xs, y);
            Painter::pill(&mut pm, px, py, cell, cell, (cell / 2.0).min(14.0 * s), hi);
            let (cx, cy) = at(xs + cell / 2.0, y + cell / 2.0);
            icon(p, &mut pm, spec, a, cx, cy, cell, zoom.get(i).copied().unwrap_or(1.0) * grow, 0.0, 0);
        }
    }
    // (popping in as arranging starts)
    let tail = if ed.on { mo.to(id("dktail", 0), 1.0, 300.0, OUT_BACK) } else { mo.set(id("dktail", 0), 0.0); 0.0 };
    if ed.on {
        let text = p.colors.text;
        { let (cx, cy) = at(x + cell / 2.0, y + cell / 2.0); crate::cc::glyph_f(p, &mut pm, "add", cx / s, cy / s, 26.0 * tail, p.colors.accent, s, false); }
        let _ = text;
        hits.push((x / s, (x + cell) / s, Hit::Add));
        x += slot;
        let dc = cell * tail;
        { let (px, py) = at(x + (cell - dc) / 2.0, y + (cell - dc) / 2.0); Painter::pill(&mut pm, px, py, dc, dc, (dc / 2.0).min(14.0 * s), p.colors.accent); }
        let (cx, cy) = at(x + cell / 2.0, y + cell / 2.0);
        crate::cc::glyph_f(p, &mut pm, "check", cx / s, cy / s, 26.0 * tail, p.colors.m("on_primary", (0, 0, 0), 1.0), s, true);
        hits.push((x / s, (x + cell) / s, Hit::Done));
        x += slot;
    }
    // (the bar's modules either side: Dock → Modules. Not clicked while the apps are arranged)
    if let Some(m) = md {
        let cells = !apps.is_empty() || spec.start.is_some() || ed.on;
        let end = if cells { x - spec.spacing * s } else { x } + pl.filter(|_| !ed.on).map_or(0.0, |q| spec.player_len() * q.1.min(1.0)) * s;
        let mut found = Vec::new();
        modules(p, &mut pm, spec, m, end, cells || pl.is_some(), s, (wf, hf, r), &mut found);
        if !ed.on { hits.extend(found); }
    }
    hits
}

/// the bar's modules in the dock: one group ending where the apps start, the other from `end` on,
/// each with a thin line between it and the apps. On the way to another length (a module come or
/// gone) nothing of them goes past the capsule's round ends
#[allow(clippy::too_many_arguments)]
fn modules(p: &mut Painter, pm: &mut PixmapMut, spec: &Spec, m: &Mods, end: f32, cells: bool, s: f32, (wf, hf, r): (f32, f32, f32), hits: &mut Vec<(f32, f32, Hit)>) {
    let k = spec.mod_k();
    let vert = spec.vert();
    let lens = mod_lens(p, spec, m.spec, m.data, m.tray);
    let want = Spec::mod_room(lens, cells);
    let mid = 8.0 * s + spec.cell * s / 2.0;
    let mut sheet = if m.settled { None } else { Pixmap::new(pm.width(), pm.height()) };
    let hair = p.colors.hair;
    let mut draw = |pm: &mut PixmapMut| {
        let line = |pm: &mut PixmapMut, at: f32| {
            let (a, c, l, t) = (at - 0.5 * s, 8.0 * s + spec.cell * s * 0.22, s.max(1.0), spec.cell * s * 0.56);
            if vert { Painter::pill_plain(pm, c, a, t, l, 0.0, hair); } else { Painter::pill_plain(pm, a, c, l, t, 0.0, hair); }
        };
        for (list, len, at, gap) in [(&spec.before, lens.0, 8.0 * s + (m.room.0 - want.0) * s, want.0 - lens.0), (&spec.after, lens.1, end + (want.1 - lens.1) * s, want.1 - lens.1)] {
            if len <= 0.0 { continue; }
            let mut own = Vec::new();
            crate::island::dock_zone(p, Some(pm), list, at, mid, s * k, vert, m.spec, m.data, m.tray, m.levels, &mut own);
            hits.extend(own.into_iter().map(|(a, z, h)| (a * k, z * k, h)));
            if gap > 0.0 { line(pm, if std::ptr::eq(list, &spec.before) { at + (len + gap / 2.0) * s } else { at - gap / 2.0 * s }); }
        }
    };
    match &mut sheet {
        None => draw(pm),
        Some(off) => {
            draw(&mut off.as_mut());
            let mut shape = Pixmap::new(off.width(), off.height());
            if let Some(sh) = &mut shape { Painter::pill(&mut sh.as_mut(), s, s, wf - 2.0 * s, hf - 2.0 * s, (r - s).max(0.0), Color::WHITE); }
            let mask = shape.map(|sh| tiny_skia::Mask::from_pixmap(sh.as_ref(), tiny_skia::MaskType::Alpha));
            pm.draw_pixmap(0, 0, off.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), mask.as_ref());
        }
    }
}

/// the player (#62) from `x0` along (the end of the last app): a thin line in the gap, the cover
/// (a click opens the Media page), the song with a thin line of how far in, ⏮ ⏯ ⏭. Down a side:
/// the cover, play/pause under it
#[allow(clippy::too_many_arguments)]
fn player(p: &mut Painter, pm: &mut PixmapMut, spec: &Spec, pv: &Player, x0: f32, y: f32, s: f32, hits: &mut Vec<(f32, f32, Hit)>) {
    let vert = spec.vert();
    let at = |a: f32, c: f32| if vert { (c, a) } else { (a, c) };
    let sz = |a: f32, c: f32| if vert { (c, a) } else { (a, c) };
    let cell = spec.cell * s;
    let hi = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    // (the line between the apps and it: the outline's colour, across the middle half)
    { let (lx, ly) = at(x0 + PL_GAP * s / 2.0 - 0.5 * s, y + cell * 0.22); let (lw, lh) = sz(s.max(1.0), cell * 0.56); Painter::pill_plain(pm, lx, ly, lw, lh, 0.0, p.colors.hair); }
    let cx0 = x0 + PL_GAP * s;
    // (the cover: rounded as the dock's tiles, or a note on the tile's colour)
    let cr = (cell / 2.0).min(12.0 * s);
    let (ax, ay) = at(cx0, y);
    Painter::pill(pm, ax, ay, cell, cell, cr, hi);
    match pv.art {
        Some(a) if pv.there => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let Some(m) = &mut mask {
                if let Some(mut sh) = Pixmap::new(pm.width(), pm.height()) {
                    Painter::pill(&mut sh.as_mut(), ax, ay, cell, cell, cr, Color::WHITE);
                    *m = tiny_skia::Mask::from_pixmap(sh.as_ref(), tiny_skia::MaskType::Alpha);
                }
            }
            // (filling the square, cut to it, from the middle)
            let k = cell / a.width().min(a.height()).max(1) as f32;
            let (ox, oy) = ((cell - a.width() as f32 * k) / 2.0, (cell - a.height() as f32 * k) / 2.0);
            let tr = tiny_skia::Transform::from_row(k, 0.0, 0.0, k, ax + ox, ay + oy);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tr, mask.as_ref());
        }
        _ => crate::cc::glyph_f(p, pm, "music_note", (ax + cell / 2.0) / s, (ay + cell / 2.0) / s, (spec.cell * 0.42).clamp(12.0, 40.0), p.colors.dim, s, true),
    }
    let btn = spec.btn() * s;
    // (a round button: lit under the pointer; play/pause in the accent)
    // (the player picked not open: no buttons, they'd do nothing)
    let button = |p: &mut Painter, pm: &mut PixmapMut, a: f32, c: f32, which: u8, hits: &mut Vec<(f32, f32, Hit)>| {
        if !pv.there { return; }
        let (bx, by) = at(a, c);
        let main = which == 1;
        let d = if main { btn } else { btn * 0.86 };
        let (bx, by) = (bx + (btn - d) / 2.0, by + (btn - d) / 2.0);
        if main { Painter::pill(pm, bx, by, d, d, d / 2.0, p.colors.accent); }
        else if pv.hover == Some(which) { Painter::pill(pm, bx, by, d, d, d / 2.0, hi); }
        let ink = if main { p.colors.m("on_primary", (0, 0, 0), 1.0) } else { p.colors.text };
        let name = match which { 0 => "skip_previous", 2 => "skip_next", _ if pv.playing => "pause", _ => "play_arrow" };
        crate::cc::glyph_f(p, pm, name, (bx + d / 2.0) / s, (by + d / 2.0) / s, (d / s * 0.58).clamp(12.0, 26.0), ink, s, true);
        hits.push((a / s, (a + btn) / s, Hit::Player(which)));
    };
    if vert {
        hits.push((cx0 / s, (cx0 + cell) / s, Hit::Media));
        button(p, pm, cx0 + cell + 4.0 * s, y + (cell - btn) / 2.0, 1, hits);
        return;
    }
    // (the song: its title over its artist, cut to fit with an ellipsis, in the middle of the dock)
    let tx = cx0 + cell + 10.0 * s;
    let tw = text_w(spec.cell) * s;
    let big = (spec.cell * 0.24).clamp(11.0, 16.0);
    let small = (big - 1.5).max(10.0);
    let mid = y + cell / 2.0;
    // (fit and text put the shell's own words in the language picked)
    let title = if pv.title.is_empty() { "Nothing playing".to_string() } else { pv.title.clone() };
    let artist = if !pv.there { "Not playing".to_string() } else { pv.artist.clone() };
    let t = p.fit(&title, big * s, 0, tw);
    let a = p.fit(&artist, small * s, 0, tw);
    let gap = 2.0 * s;
    let (ty, ay2) = if a.is_empty() { (mid, mid) } else { (mid - (small * s + gap) / 2.0, mid + (big * s + gap) / 2.0) };
    p.text(pm, &t, tx, ty, big * s, p.colors.text, false);
    if !a.is_empty() { p.text(pm, &a, tx, ay2, small * s, p.colors.dim, false); }
    // (how far in: a thin line under the song, the part played in the accent)
    if let Some(f) = pv.frac.filter(|_| pv.there) {
        let ly = y + cell - 5.0 * s;
        let lh = (2.0 * s).max(1.0);
        Painter::pill(pm, tx, ly, tw, lh, lh / 2.0, alpha(p.colors.dim, 0.3));
        Painter::pill(pm, tx, ly, (tw * f.clamp(0.0, 1.0)).max(lh), lh, lh / 2.0, p.colors.accent);
    }
    hits.push((cx0 / s, (tx + tw) / s, Hit::Media));
    let bx0 = tx + tw + 6.0 * s;
    for k in 0..3u8 { button(p, pm, bx0 + k as f32 * btn, y + (cell - btn) / 2.0, k, hits); }
}

/// The magnified apps, over the dock's picture once it's on its surface (`x0`, `y0`: where that
/// picture starts there). Each stands where it rests on the screen edge's side and grows away
/// from the edge, out of the dock
pub fn paint_big(p: &mut Painter, pm: &mut PixmapMut, spec: &Spec, apps: &[App], bigs: &[Big], x0: f32, y0: f32, s: f32) {
    let Some(m) = spec.mag else { return };
    // (in the dock's own colours, as its picture is)
    let was = spec.colour.map(|c| { let on = on_colour(&p.colors, c); std::mem::replace(&mut p.colors, on) });
    let cell = spec.cell * s;
    let f = spec.icon_part();
    // (where its picture's edge nearest the screen's edge is at rest, across the dock)
    let (near, far) = (8.0 * s + cell * (0.5 - f / 2.0), 8.0 * s + cell * (0.5 + f / 2.0));
    // (the pictures they're made from: up to 130 % the two it has at rest; past that one in
    // between and the biggest. One for every size on the way would be dozens of each app)
    let rest = if f == 0.68 { (cell * 0.68).round() } else { ((cell * 0.78).round() * 0.7).round() };
    let top_px = (rest * m.max).ceil() as u32;
    let (low_px, mid_px) = (((rest * 1.3).ceil() as u32).min(top_px), ((rest * (1.3 * m.max).sqrt()).ceil() as u32).min(top_px));
    for b in bigs {
        let Some(a) = apps.get(b.i) else { continue };
        let half = f * b.size / 2.0;
        let (cx, cy) = match spec.edge.as_str() {
            "top" => (x0 + b.mid, y0 + near + half),
            "left" => (x0 + near + half, y0 + b.mid),
            "right" => (x0 + far - half, y0 + b.mid),
            _ => (x0 + b.mid, y0 + far - half),
        };
        let k = b.size / cell;
        // (as it rests, or, as the app ships it, up to 130 %: drawn the way it is under a pointer.
        // On a tile every size that way would be a picture recoloured)
        if k <= 1.001 || (f == 0.68 && k <= 1.3) { icon(p, pm, spec, a, cx, cy, cell, k * b.zoom, 0.0, 0); badge(p, pm, spec, b.badge, cx, cy, cell, k * b.zoom, s); continue; }
        let src = [low_px, mid_px, top_px].into_iter().find(|v| rest * k <= *v as f32).unwrap_or(top_px);
        icon(p, pm, spec, a, cx, cy, b.size, b.zoom, 0.0, src);
        badge(p, pm, spec, b.badge, cx, cy, b.size, b.zoom, s);
    }
    if let Some(w) = was { p.colors = w; }
}

/// the bubble with the number of an app's notifications, on its icon's top right corner (`cx`, `cy`,
/// `cell`, `zoom`: the icon's, as `icon` has them), `k` in (0 … 1, a little past it as it pops)
#[allow(clippy::too_many_arguments)]
fn badge(p: &mut Painter, pm: &mut PixmapMut, spec: &Spec, (n, k): (u32, f32), cx: f32, cy: f32, cell: f32, zoom: f32, s: f32) {
    if n == 0 || k <= 0.02 { return; }
    let half = cell * spec.icon_part() / 2.0 * zoom;
    // (a third of the cell, big enough to read on a small dock)
    let h = (cell * zoom * 0.33).max(14.0 * s) * k;
    let t = crate::badges::text(n);
    let px = h * 0.68;
    let tw = p.width_k(&t, px, 3);
    let w = (tw + h * 0.56).max(h);
    // (its middle on the icon's corner, a little in; a long number grows inwards, over its own
    // icon and not the next one's; all of it in the picture)
    let (bw, bh) = (pm.width() as f32, pm.height() as f32);
    let right = (cx + half + h * 0.36).min(bw - s);
    let (x, y) = ((right - w).max(0.0), (cy - half - h * 0.36).clamp(s, (bh - h - s).max(s)));
    let fill = match spec.badge_colour { Some(c) => crate::draw::c(c.0, c.1, c.2, 255), None => { let mut a = p.colors.accent; a.set_alpha(1.0); a } };
    // (the ink that reads on it: a Color is made for the buffers, blue first)
    let l = crate::finish::rel_lum(fill.blue(), fill.green(), fill.red());
    // (white wherever it reads, 3 to 1: on a red or a blue bubble that's what one looks for)
    let ink = if 1.05 / (l + 0.05) < 3.0 { crate::draw::c(12, 12, 14, 255) } else { Color::WHITE };
    // (a dark line around it: it stands off an icon of its own colour)
    let e = 1.5 * s * k.min(1.0);
    Painter::pill(pm, x - e, y - e, w + 2.0 * e, h + 2.0 * e, h / 2.0 + e, crate::draw::c(0, 0, 0, 90));
    Painter::pill(pm, x, y, w, h, h / 2.0, fill);
    p.text_k(pm, &t, x + (w - tw) / 2.0, y + h / 2.0, px, ink, 3);
}

thread_local! {
    /// icons recoloured for a look: (icon, px, look, tint) -> picture
    static LOOKED: std::cell::RefCell<Vec<((String, u32, u8, (u8, u8, u8)), tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// an app's icon in the dock's icon look (Dock → Icons), as the shell's dock/DockIcon: normal as
/// the app ships it; tinted, clear and dark on a rounded square tile, the icon recoloured (tinted:
/// shades of the tint by its brightness; clear: pale see-through greys on a sheet of glass; dark: a
/// touch dimmer, less saturated)
/// `src`: the size of the picture it's made from (0: its own size; magnified, one of a few, made
/// smaller to fit, its cell not rounded to whole pixels)
#[allow(clippy::too_many_arguments)]
fn icon(p: &Painter, pm: &mut PixmapMut, spec: &Spec, a: &crate::desk::App, cx: f32, cy: f32, cell: f32, zoom: f32, deg: f32, src: u32) {
    // (tinted, open apps in colour: an app with a window keeps its own picture, without the tile, and
    // stands out among the tinted ones (#108))
    if spec.icon_look == "normal" || (spec.icon_look == "tintedopen" && a.running) {
        if src > 0 { crate::desk::draw_app_icon_from(pm, a, cx, cy, cell * 0.68 * zoom, src); } else { crate::desk::draw_app_icon(pm, a, cx, cy, (cell * 0.68).round(), zoom, deg); }
        return;
    }
    let look = match spec.icon_look.as_str() { "tinted" | "tintedopen" => 1u8, "clear" => 2, _ => 3 };
    let acc = p.colors.accent;
    // (the canvas's colours go blue first: draw::c; the tint as R, G, B)
    let tint = spec.icon_tint.unwrap_or(((acc.blue() * 255.0) as u8, (acc.green() * 255.0) as u8, (acc.red() * 255.0) as u8));
    let tile = if src > 0 { cell * 0.78 * zoom } else { (cell * 0.78 * zoom).round() };
    let (tx, ty) = (cx - tile / 2.0, cy - tile / 2.0);
    let tr = if crate::draw::look().square || crate::draw::look().chamfer { 0.0 } else { tile * 0.24 };
    let rgb = |r: u8, g: u8, b: u8, al: f32| crate::draw::c(r, g, b, (al * 255.0) as u8);
    let (body, line) = match look {
        2 => (rgb(255, 255, 255, 0.12), rgb(255, 255, 255, 0.28)),
        1 => {
            let k = 0.16;
            let mix = |base: u8, t: u8| (base as f32 + (t as f32 - base as f32) * k) as u8;
            (rgb(mix(0x0e, tint.0), mix(0x0e, tint.1), mix(0x11, tint.2), 1.0), rgb(tint.0, tint.1, tint.2, 0.14))
        }
        _ => (rgb(23, 23, 26, 0.92), rgb(255, 255, 255, 0.14)),
    };
    // (rotated with the rest while arranging: the tile's wiggle is the icon's; drawn upright, it's small)
    // (open in colour: no tile at all, so an app opened loses only its tint (#108))
    let bare = spec.icon_look == "tintedopen";
    if !bare {
        Painter::pill(pm, tx, ty, tile, tile, tr, line);
        crate::notify::clear_inside(pm, tx + 1.0, ty + 1.0, tile - 2.0, tile - 2.0, (tr - 1.0).max(0.0));
        Painter::pill(pm, tx + 1.0, ty + 1.0, tile - 2.0, tile - 2.0, (tr - 1.0).max(0.0), body);
    }
    if look == 2 {
        // (a sheen across the top, as on glass: white fading out by the middle, inside the tile)
        let steps = 12;
        for k in 0..steps {
            let f = k as f32 / steps as f32;
            let yy = ty + 1.0 + f * (tile / 2.0);
            let dy = (tr - (yy - ty)).max(0.0);
            let inset = if dy > 0.0 { tr - (tr * tr - dy * dy).max(0.0).sqrt() } else { 0.0 };
            Painter::pill_plain(pm, tx + 1.0 + inset, yy, tile - 2.0 - 2.0 * inset, tile / 2.0 / steps as f32 + 0.5, 0.0, rgb(255, 255, 255, 0.16 * (1.0 - f)));
        }
    }
    // (without a tile as big as in full colour)
    let side = if !bare { tile * 0.7 } else if src > 0 { cell * 0.68 * zoom } else { (cell * 0.68).round() * zoom };
    let px = if src > 0 { src } else { side.round().max(8.0) as u32 };
    let key = (a.icon.clone(), px, look, tint);
    let pic = LOOKED.with(|c| c.borrow().iter().find(|e| e.0 == key).map(|e| e.1.clone()));
    let pic = match pic {
        Some(x) => x,
        None => {
            let Some(mut ic) = crate::desk::icon_of(a, px) else { return };
            let (tr_, tg, tb) = (tint.0 as f32 / 255.0, tint.1 as f32 / 255.0, tint.2 as f32 / 255.0);
            for q in ic.data_mut().chunks_exact_mut(4) {
                let al = q[3] as f32 / 255.0;
                if al <= 0.0 { continue; }
                // (premultiplied, blue first: the colour taken out, worked on, put back)
                let (b, g, r) = (q[0] as f32 / 255.0 / al, q[1] as f32 / 255.0 / al, q[2] as f32 / 255.0 / al);
                let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let (mut o, mut oa) = ([r, g, b], al);
                match look {
                    1 => {
                        let t = lum * lum * (3.0 - 2.0 * lum);
                        let deep = [tr_ * 0.32, tg * 0.32, tb * 0.32];
                        let pale = [tr_ + (1.0 - tr_) * 0.38, tg + (1.0 - tg) * 0.38, tb + (1.0 - tb) * 0.38];
                        for k in 0..3 { o[k] = deep[k] + (pale[k] - deep[k]) * t; }
                    }
                    2 => { let v = 0.62 + 0.38 * lum; o = [v, v, v]; oa = al * 0.86; }
                    _ => { for k in 0..3 { o[k] = (o[k] + (lum - o[k]) * 0.15) * 0.84; } }
                }
                q[0] = (o[2] * oa * 255.0).round().clamp(0.0, 255.0) as u8;
                q[1] = (o[1] * oa * 255.0).round().clamp(0.0, 255.0) as u8;
                q[2] = (o[0] * oa * 255.0).round().clamp(0.0, 255.0) as u8;
                q[3] = (oa * 255.0).round() as u8;
            }
            LOOKED.with(|c| { let mut c = c.borrow_mut(); if c.len() > 96 { c.remove(0); } c.push((key, ic.clone())); });
            ic
        }
    };
    let k = side / pic.width().max(1) as f32;
    let half = pic.width() as f32 * k / 2.0;
    let t = tiny_skia::Transform::from_scale(k, k).post_translate(cx - half, cy - half).post_rotate_at(deg, cx, cy);
    pm.draw_pixmap(0, 0, pic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(edge: &str, player: Option<&str>) -> Spec {
        Spec { badges: false, badge_colour: None, badges_off: Vec::new(), colour: None, line: None, enabled: true, cell: 56.0, spacing: 4.0, opacity: 1.0, border: true, dots: true, margin: 12, radius: -1.0, running: true, hidden: Vec::new(), exclusive: false,
            show: "always".into(), hide_delay: 400, on_top: false, top: false, edge: edge.into(), scope: "all".into(), own_screen: false, max_apps: 0,
            icon_look: "normal".into(), icon_tint: None, glass: false, start: None, joined: false, player: player.map(String::from), before: Vec::new(), after: Vec::new(), mod_size: 1.0, mag: None }
    }

    // (tinted has its tile, tinted with the open apps in colour has none: only the icon (#108))
    #[test]
    fn open_in_colour_has_no_tiles() {
        let p = Painter::new();
        let a = crate::desk::App { icon: "no-such-icon-anywhere".into(), ..Default::default() };
        let inked = |look: &str| {
            let mut sp = spec("bottom", None);
            sp.icon_look = look.into();
            let mut pm = tiny_skia::Pixmap::new(56, 56).unwrap();
            icon(&p, &mut pm.as_mut(), &sp, &a, 28.0, 28.0, 56.0, 1.0, 0.0, 0);
            // (just inside the tile's left edge, outside the icon)
            pm.pixel(8, 28).unwrap().alpha() > 0
        };
        assert!(inked("tinted"));
        assert!(!inked("tintedopen"));
    }

    // (magnifying: what's under the pointer stays under it, nothing is moved further than the room
    // kept for it, the apps never overlap, and the one under the pointer is the biggest)
    #[test]
    fn lens_keeps_the_pointer() {
        for (max, reach) in [(1.1, 1.0), (1.6, 2.0), (2.5, 5.0)] {
            let mut sp = spec("bottom", None);
            sp.mag = Some(Mag { max, reach, secs: 0.15 });
            let (end, _) = sp.mag_room();
            for n in [1usize, 2, 7, 20] {
                let (lo, hi) = (8.0, 8.0 + n as f32 * 56.0 + (n as f32 - 1.0) * 4.0);
                for px in [-40.0, 0.0, 8.0, 30.0, 36.0, 200.0, hi - 1.0, hi, hi + 30.0, hi + 500.0] {
                    for k in [0.2, 1.0] {
                        let Some(l) = sp.lens(n, 0.0, px, k, 1.0) else { continue };
                        assert!(l.d(px).abs() < 1e-3, "the pointer's point stays: {max} {n} {px}");
                        let (off, more) = l.fit();
                        assert!(off <= 0 && -off <= end as i32 && off + more <= end as i32 && more >= 0, "inside its room: {off} {more} {end}");
                        let mut last = f32::MIN;
                        let mut sizes = Vec::new();
                        for i in 0..n {
                            let a = lo + i as f32 * 60.0;
                            let (x0, x1) = (l.to(a), l.to(a + 56.0));
                            assert!(x0 >= last - 1e-3 && x1 - x0 >= 56.0 - 1e-3 && x1 - x0 <= 56.0 * max + 1e-2, "in order, no smaller, no bigger than said");
                            last = x1;
                            sizes.push((a, x1 - x0));
                        }
                        assert!(l.to(hi) <= hi + more as f32 + 1e-3);
                        if (lo..hi).contains(&px) && k == 1.0 {
                            let under = sizes.iter().find(|(a, _)| px >= *a && px < a + 60.0).unwrap().1;
                            assert!(sizes.iter().all(|(_, z)| *z <= under + 0.6 * 56.0 * (max - 1.0)), "the one under the pointer is about the biggest");
                        }
                    }
                }
            }
            // (far from the apps: nothing)
            assert!(sp.lens(5, 0.0, 8.0 + 5.0 * 60.0 + reach * 60.0 + 10.0, 1.0, 1.0).is_none());
            assert!(sp.lens(0, 0.0, 20.0, 1.0, 1.0).is_none());
        }
        // (off: no room, no lens)
        let sp = spec("bottom", None);
        assert_eq!(sp.mag_room(), (0, 0));
        assert!(sp.lens(5, 0.0, 40.0, 1.0, 1.0).is_none());
    }

    // (#62: the player adds its length as it opens, none when shut, and the dock is as it was then)
    #[test]
    fn player_widths() {
        let s = spec("bottom", Some(""));
        assert_eq!(s.size_with(5, 0.0), s.size(5));
        let whole = s.size_with(5, 1.0);
        assert_eq!(whole.1, s.size(5).1, "across: no taller");
        assert_eq!(whole.0 as f32, (s.size(5).0 as f32 + s.player_len()).ceil());
        // (growing all the way, never back)
        let mut was = 0;
        for k in 0..=20 { let w = s.size_with(5, k as f32 / 20.0).0; assert!(w >= was); was = w; }
        assert!(s.size_with(5, 7.0) == whole, "past 1: whole");
        // (down a side: a square for the cover, play/pause under it; much shorter)
        let v = spec("left", Some(""));
        assert!(v.player_len() < s.player_len() / 2.0);
        assert!(v.player_len() >= v.cell + PL_GAP);
        // (small and big docks: the song's room within its bounds)
        for c in [24.0, 56.0, 128.0] { let w = text_w(c); assert!((96.0..=240.0).contains(&w)); }
    }

    // (its modules: their own room and a gap to the apps, no gap with nothing to keep apart; without
    // any the dock is exactly as it was)
    #[test]
    fn module_room() {
        let mut s = spec("bottom", None);
        assert_eq!(s.size_all(5, 0.0, 0.0), s.size(5));
        assert_eq!(Spec::mod_room((0.0, 0.0), true), (0.0, 0.0));
        assert_eq!(Spec::mod_room((40.0, 0.0), true), (40.0 + PL_GAP, 0.0));
        assert_eq!(Spec::mod_room((40.0, 0.0), false), (40.0, 0.0));
        assert_eq!(Spec::mod_room((40.0, 30.0), false), (40.0 + PL_GAP, 30.0));
        let (w, h) = s.size_all(5, 0.0, 54.0);
        assert_eq!((w, h), (s.size(5).0 + 54, s.size(5).1));
        assert_eq!(s.size_all(0, 0.0, 60.0).0, 76, "modules alone: no empty cell");
        // (as tall as a cell whatever its size: the light under the pointer fills it)
        for c in [24.0, 40.0, 56.0, 96.0, 128.0] {
            s.cell = c;
            for z in [0.6, 1.0, 1.4] { s.mod_size = z; let k = s.mod_k(); assert!(k * 18.0 <= c, "an icon fits: {c} {z}"); }
        }
        assert!(!s.has_mods());
        s.after = vec!["power#2".into()];
        assert!(s.has_mods() && s.has_mod(&["power"]) && !s.has_mod(&["media"]));
    }

    // (a colour of its own: what's on it can be read, on a light one and on a dark one)
    #[test]
    fn own_colour_reads() {
        use crate::finish::{contrast, rel_lum};
        assert_eq!(own_colour(&serde_json::json!({ "colour": "#ff8000" })), Some((255, 128, 0)));
        for none in ["", "red", "#12", "#12345é"] { assert_eq!(own_colour(&serde_json::json!({ "colour": none })), None); }
        let c = crate::palette::load();
        for bg in [(255u8, 255u8, 255u8), (0, 0, 0), (255, 30, 60), (128, 128, 128), (240, 230, 120)] {
            let n = on_colour(&c, bg);
            let b = rel_lum(bg.0 as f32 / 255.0, bg.1 as f32 / 255.0, bg.2 as f32 / 255.0);
            let on = |c: Color| contrast(rel_lum(c.blue(), c.green(), c.red()), b);
            assert!(on(n.text) >= 4.49 && on(n.accent) >= 1.99, "{bg:?}: {} {}", on(n.text), on(n.accent));
        }
    }

    // (the outline: seen on any dock's own colour, and the one picked before all)
    #[test]
    fn the_outline_goes_along() {
        let c = crate::palette::load();
        for bg in [(255u8, 255u8, 255u8), (0, 0, 0), (255, 30, 60), (30, 60, 255), (128, 128, 128)] {
            let l = line_now(&c, Some(bg));
            assert!((l.0 as i32 - bg.0 as i32).abs() + (l.1 as i32 - bg.1 as i32).abs() + (l.2 as i32 - bg.2 as i32).abs() > 60, "{bg:?} {l:?}");
        }
        let mut p = Painter::new();
        let mut at = |colour, line| {
            let spec = Spec { colour, line, ..spec("bottom", None) };
            let (w, h) = (300u32, 72u32);
            let mut cv = vec![0u8; (w * h * 4) as usize];
            paint(&mut p, &mut cv, w, h, 1.0, &spec, &[], None, Edit { on: false, pinned_n: 0, drag: None, mag: None }, &[], &mut Default::default(), 0.0, None, None, &mut Vec::new());
            let i = (w / 2 * 4) as usize;
            (cv[i + 2], cv[i + 1], cv[i])
        };
        assert_eq!(at(Some((20, 40, 200)), None), line_now(&c, Some((20, 40, 200))));
        assert_eq!(at(Some((20, 40, 200)), Some((255, 200, 0))), (255, 200, 0));
        assert_eq!(at(None, Some((255, 200, 0))), (255, 200, 0));
    }

    #[test]
    fn names() {
        assert_eq!(player_name("spotify"), "Spotify");
        assert_eq!(player_name(""), "");
    }
}
