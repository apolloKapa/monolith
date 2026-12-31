//! The side panel (Mod+V, `monolith msg toggle sidebar`): a tall card in from the screen's right
//! edge with the time and date, the weather, this month, the song playing (while there is one)
//! and the notifications (notelist.rs, the bell's list drawn without its own card: the same
//! cards, swipes, Do not disturb and Clear). The weather, the calendar, the song and the usage
//! are the desktop widgets' own faces (widgets.rs), drawn here in its card.
//!
//! Which parts show and in what order is the owner's (`sidebar.parts`): the gear at its top
//! right slides a sheet out of its other side (sideedit.rs) with a switch for each part and rows
//! to drag. The parts glide to their new places (frame: eased here, a frame at a time). Parts
//! after the notifications sit at the bottom, the list takes the room between.
//!
//! main.rs keeps its window (the bell list's window, `side` set) and draws it: the top part is
//! made once and kept until something on it changes (the minute, the song, the weather, a part
//! moving).

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::notelist::Hit;

/// as wide as the bell's list, so its cards are the same
pub const W: u32 = crate::notelist::W;
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(radii(SHAPE_NOW.with(|x| x.get())).0, 2000.0, 2000.0, 12.0) }
const GAP: f32 = 10.0;
const HEAD: f32 = 58.0;
const WEATHER_H: f32 = 132.0;
const CAL_H: f32 = 226.0;
const SONG_H: f32 = 132.0;

// ── its size and shape (sidebar.scale, sidebar.shape): picked in the sheet and in Settings ──

/// how big its parts are (0.8 … 1.3; 1: as it came). Everything on it is drawn this much bigger:
/// its width, the words, the icons, the cards, the buttons
pub fn scale() -> f32 {
    if let Some(z) = just_saved(|j| j.scale) { return z; }
    snap_scale(crate::settings::current()["sidebar"]["scale"].as_f64().unwrap_or(1.0) as f32)
}
/// a size as one of the steps (5 % apart, 80 … 130 %)
pub fn snap_scale(v: f32) -> f32 { ((v.clamp(0.8, 1.3) * 20.0).round() / 20.0).clamp(0.8, 1.3) }
/// its shapes: what's saved, and the name shown
pub const SHAPES: [(&str, &str); 3] = [("rounded", "Rounded"), ("square", "Square"), ("round", "Pill")];
pub fn shape() -> u8 {
    if let Some(x) = just_saved(|j| j.shape) { return x; }
    let v = crate::settings::current();
    SHAPES.iter().position(|x| Some(x.0) == v["sidebar"]["shape"].as_str()).unwrap_or(0) as u8
}
/// the corners for a shape: the panel's, its cards', its buttons' (as the button allows: the
/// round shape's buttons are pills)
pub fn radii(shape: u8) -> (f32, f32, f32) { match shape { 1 => (6.0, 4.0, 4.0), 2 => (36.0, 28.0, 40.0), _ => (24.0, 16.0, 12.0) } }


const USAGE_H: f32 = 140.0;
const POWER_H: f32 = 66.0;
/// the gear's box, and the row it takes when the clock isn't first
const GEAR: f32 = 36.0;
const GEAR_ROW: f32 = 44.0;

// ── its parts (sidebar.parts): which show and in what order ──

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part { Clock, Weather, Calendar, Player, Usage, Notes, Power }

impl Part {
    /// every part, in the order a new panel has them
    pub const ALL: [Part; 7] = [Part::Clock, Part::Weather, Part::Calendar, Part::Player, Part::Usage, Part::Notes, Part::Power];
    pub fn id(self) -> &'static str {
        match self { Part::Clock => "clock", Part::Weather => "weather", Part::Calendar => "calendar", Part::Player => "player", Part::Usage => "usage", Part::Notes => "notifications", Part::Power => "power" }
    }
    pub fn of(id: &str) -> Option<Part> { Part::ALL.into_iter().find(|p| p.id() == id) }
    /// its name in the sheet (English: drawn through i18n)
    pub fn name(self) -> &'static str {
        match self { Part::Clock => "Clock and date", Part::Weather => "Weather", Part::Calendar => "Calendar", Part::Player => "Player", Part::Usage => "System usage", Part::Notes => "Notifications", Part::Power => "Power buttons" }
    }
    pub fn icon(self) -> &'static str {
        match self { Part::Clock => "schedule", Part::Weather => "partly_cloudy_day", Part::Calendar => "calendar_month", Part::Player => "music_note", Part::Usage => "monitoring", Part::Notes => "notifications", Part::Power => "power_settings_new" }
    }
    /// shown on a panel nobody arranged (what it always had: the usage and the power row are new)
    fn at_first(self) -> bool { !matches!(self, Part::Usage | Part::Power) }
    pub fn idx(self) -> usize { Part::ALL.iter().position(|p| *p == self).unwrap_or(0) }
    /// how tall it is (the notifications: what's left)
    fn height(self) -> f32 {
        match self { Part::Clock => HEAD, Part::Weather => WEATHER_H, Part::Calendar => CAL_H, Part::Player => SONG_H, Part::Usage => USAGE_H, Part::Power => POWER_H, Part::Notes => 0.0 }
    }
}

/// the parts as saved: ids in order, a hidden one with "-" before it ("-power"). Unknown ids are
/// left out, each part comes once, and one the list lacks comes after, as a new panel has it
pub fn parse(v: &serde_json::Value) -> Vec<(Part, bool)> {
    let mut out: Vec<(Part, bool)> = Vec::new();
    for id in v.as_array().map(|a| a.as_slice()).unwrap_or(&[]).iter().filter_map(|x| x.as_str()) {
        let (id, on) = match id.strip_prefix('-') { Some(rest) => (rest, false), None => (id, true) };
        if let Some(p) = Part::of(id) { if !out.iter().any(|o| o.0 == p) { out.push((p, on)); } }
    }
    let fresh = out.is_empty();
    for p in Part::ALL { if !out.iter().any(|o| o.0 == p) { out.push((p, fresh && p.at_first())); } }
    out
}
pub fn to_json(list: &[(Part, bool)]) -> serde_json::Value {
    serde_json::Value::Array(list.iter().map(|(p, on)| serde_json::Value::String(if *on { p.id().to_string() } else { format!("-{}", p.id()) })).collect())
}
/// `list` with the one at `from` put at `to`, the others closing up round it
pub fn moved(list: &[(Part, bool)], from: usize, to: usize) -> Vec<(Part, bool)> {
    let mut l = list.to_vec();
    if from >= l.len() { return l; }
    let x = l.remove(from);
    l.insert(to.min(l.len()), x);
    l
}

thread_local! {
    /// the order while a row is dragged in the sheet (the panel follows it before it's saved)
    static LIVE: std::cell::RefCell<Option<Vec<(Part, bool)>>> = const { std::cell::RefCell::new(None) };
    /// the sheet is open (the gear lit)
    static SHEET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn set_live(l: Option<Vec<(Part, bool)>>) { LIVE.with(|x| *x.borrow_mut() = l); }
pub fn set_sheet(open: bool) { SHEET.with(|x| x.set(open)); }
pub fn sheet_open() -> bool { SHEET.with(|x| x.get()) }
/// the parts now: being dragged about, or as saved
pub fn parts() -> Vec<(Part, bool)> {
    if let Some(l) = LIVE.with(|x| x.borrow().clone()) { return l; }
    if let Some(l) = just_saved(|j| j.parts.clone()) { return l; }
    parse(&crate::settings::current()["sidebar"]["parts"])
}
pub fn save(list: &[(Part, bool)]) -> bool { saved(|j| j.parts = Some(list.to_vec())); crate::settings::write("sidebar.parts", to_json(list)) }
/// its size saved (and shown at once)
pub fn save_scale(z: f32) -> bool { let z = snap_scale(z); saved(|j| j.scale = Some(z)); crate::settings::write("sidebar.scale", ((z * 100.0).round() / 100.0).into()) }
/// its shape saved (and shown at once)
pub fn save_shape(x: u8) -> bool { let x = x.min(SHAPES.len() as u8 - 1); saved(|j| j.shape = Some(x)); crate::settings::write("sidebar.shape", SHAPES[x as usize].0.into()) }

/// what was saved just now: the settings are read again at most every 50 ms, so for a moment
/// they still say what was there before (the panel would jump back for a frame)
#[derive(Default, Clone)]
struct JustSaved { at: Option<std::time::Instant>, parts: Option<Vec<(Part, bool)>>, scale: Option<f32>, shape: Option<u8> }
thread_local! { static JUST: std::cell::RefCell<JustSaved> = std::cell::RefCell::new(JustSaved::default()); }
fn saved(f: impl FnOnce(&mut JustSaved)) {
    JUST.with(|j| { let mut j = j.borrow_mut(); if j.at.is_none_or(|t| t.elapsed().as_millis() > 300) { *j = JustSaved::default(); } f(&mut j); j.at = Some(std::time::Instant::now()); });
}
fn just_saved<T>(f: impl FnOnce(&JustSaved) -> Option<T>) -> Option<T> {
    JUST.with(|j| { let j = j.borrow(); if j.at.is_some_and(|t| t.elapsed().as_millis() <= 300) { f(&j) } else { None } })
}

/// where its parts go (logical, in its card `h` tall): each shown part's (y, h), the
/// notifications' box (the list's own padding round it, so its edges are a margin beyond the
/// parts next to it), and the gear's box. `need`: how tall the card needs to be (all of `h` with
/// the notifications, else as tall as its parts: it fits them, no empty space under them)
pub struct Lay { pub items: Vec<(Part, f32, f32)>, pub gear: (f32, f32, f32, f32), pub need: f32 }

pub fn lay(parts: &[(Part, bool)], song: bool, h: f32) -> Lay {
    let pad = pad();
    let shown: Vec<Part> = parts.iter().filter(|(p, on)| *on && (*p != Part::Player || song)).map(|x| x.0).collect();
    let gear = (W as f32 - pad - GEAR, pad + 4.0, GEAR, GEAR);
    // (the gear beside the time when the clock is first; else a row of its own over the rest)
    let mut y = pad + if shown.first() == Some(&Part::Clock) { 0.0 } else { GEAR_ROW };
    let at = shown.iter().position(|p| *p == Part::Notes);
    let mut items = Vec::new();
    for &p in &shown[..at.unwrap_or(shown.len())] { let ph = p.height(); items.push((p, y, ph)); y += ph + GAP; }
    if let Some(i) = at {
        // (the ones after the notifications: at the bottom, the list between)
        let mut b = h - pad;
        let mut below = Vec::new();
        for &p in shown[i + 1..].iter().rev() { let ph = p.height(); b -= ph; below.push((p, b, ph)); b -= GAP; }
        items.push((Part::Notes, y - pad, (b + pad - (y - pad)).max(0.0)));
        items.extend(below.into_iter().rev());
        return Lay { items, gear, need: h };
    }
    let need = items.last().map_or(gear.1 + gear.3, |l| l.1 + l.2) + pad;
    Lay { items, gear, need }
}

/// the notifications' box as it will be (logical y, h), for how far they scroll
pub fn list_box(song: bool) -> Option<(f32, f32)> {
    let z = SLIDE.with(|s| s.borrow().z).max(0.5);
    lay(&parts(), song, FULL.with(|f| f.get()) / z).items.iter().find(|i| i.0 == Part::Notes).map(|i| (i.1, i.2))
}

/// the window it wants (logical): as wide as its size makes it; as tall as the room it has with
/// the notifications, as its parts without them
pub fn want(song: bool) -> (u32, u32) {
    SHAPE_NOW.with(|x| x.set(shape()));
    let (z, full) = (scale(), FULL.with(|f| f.get()));
    let l = lay(&parts(), song, full / z);
    ((W as f32 * z).ceil() as u32, (l.need * z).min(full).ceil().max(1.0) as u32)
}

// ── the parts on their way (a part switched, moved, the song started): each eased to its place
// a frame at a time, as the bell's list eases its cards; one coming in fades in where it goes,
// one going fades where it was ──

#[derive(Default)]
struct Slide { y: [f32; 7], h: [f32; 7], k: [f32; 7], gear_hover: f32, gear_open: f32, power: [f32; 5],
    /// its size, the card's height (in its own units: times `z` on the screen), its corners
    z: f32, ch: f32, r: [f32; 3],
    last: Option<std::time::Instant>, seen: bool }
thread_local! {
    static SLIDE: std::cell::RefCell<Slide> = std::cell::RefCell::new(Slide::default());
    /// the room it has on its screen (logical: the window's height with the notifications)
    static FULL: std::cell::Cell<f32> = const { std::cell::Cell::new(1000.0) };
    /// the shape it has now (its margins follow its corners)
    static SHAPE_NOW: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// the panel as it is this frame: each part (y, h, how much of it shows), the gear (its box, how
/// pointed at, how open its sheet is) and the power buttons pointed at, all in its own units.
/// `z`: its size now (its own units times this on the screen); `card_h`: its card's height now
/// (its own units); `want`: the window it's going to (logical); `radii`: its corners now (the
/// panel's, the cards', the buttons'). `dirty`: something moved since the last frame (the top
/// made again); `moving`: not settled yet (another frame wanted)
pub struct Frame { pub items: Vec<(Part, f32, f32, f32)>, pub gear: (f32, f32, f32, f32), pub gear_hover: f32, pub gear_open: f32, pub power: [f32; 5], pub dirty: bool, pub moving: bool,
    pub z: f32, pub card_h: f32, pub want: (u32, u32), pub radii: (f32, f32, f32) }

thread_local! { static CARD: std::cell::Cell<(f32, f32, f32)> = const { std::cell::Cell::new((0.0, 1.0, 0.0)) }; }
/// where its card was last drawn in its window (logical): its left, its size, its height
pub fn card_at(x: f32, z: f32, h: f32) { CARD.with(|c| c.set((x, z, h))); }
pub fn card_now() -> (f32, f32, f32) { CARD.with(|c| c.get()) }

/// it opened, with `full` (logical) of room down its screen: everything where it goes at once
pub fn reset(full: f32) { SLIDE.with(|s| *s.borrow_mut() = Slide::default()); FULL.with(|f| f.set(full.max(1.0))); }

pub fn frame(song: bool, hover: Option<&Hit>) -> Frame {
    let parts = parts();
    let want = want(song);
    let (zt, rt) = (scale(), radii(SHAPE_NOW.with(|x| x.get())));
    let full = FULL.with(|f| f.get());
    SLIDE.with(|s| {
        let mut s = s.borrow_mut();
        let dt = s.last.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.05);
        s.last = Some(std::time::Instant::now());
        let scale = crate::draw::anim_scale();
        let a = if scale <= 0.0 || !s.seen { 1.0 } else { 1.0 - (-dt / (0.085 * scale)).exp() };
        let (mut dirty, mut moving) = (!s.seen, false);
        let mut ease = |v: &mut f32, to: f32, snap: f32| {
            let was = *v;
            *v += (to - *v) * a;
            if (to - *v).abs() < snap { *v = to; }
            if *v != was { dirty = true; }
            if *v != to { moving = true; }
        };
        // (its size, then where everything goes at that size)
        let was_full = s.ch > 0.0 && (s.ch * s.z - full).abs() < 1.0;
        let mut z = if s.z <= 0.0 { zt } else { s.z };
        ease(&mut z, zt, 0.0005);
        s.z = z;
        let l = lay(&parts, song, full / z);
        let notes = l.items.iter().any(|i| i.0 == Part::Notes);
        // (with the notifications: down to the bottom, at every size; without: as tall as its
        // parts, easing there)
        let mut ch = if s.ch <= 0.0 { l.need } else { s.ch };
        if notes && (was_full || !s.seen) { ease(&mut ch, l.need, f32::MAX); } else { ease(&mut ch, l.need.min(full / z), 0.25); }
        s.ch = ch;
        let mut r = s.r;
        if !s.seen { r = [rt.0, rt.1, rt.2]; }
        ease(&mut r[0], rt.0, 0.05); ease(&mut r[1], rt.1, 0.05); ease(&mut r[2], rt.2, 0.05);
        s.r = r;
        let mut items = Vec::new();
        for p in Part::ALL {
            let i = p.idx();
            let goal = l.items.iter().find(|it| it.0 == p).map(|it| (it.1, it.2));
            if let Some((y, hh)) = goal {
                // (coming in: it fades in where it goes, it doesn't fly in from where it was)
                if s.k[i] < 0.01 { s.y[i] = y; s.h[i] = hh; }
            }
            let (ty, th, tk) = goal.map_or((s.y[i], s.h[i], 0.0), |(y, hh)| (y, hh, 1.0));
            ease(&mut s.y[i], ty, 0.25);
            ease(&mut s.h[i], th, 0.25);
            ease(&mut s.k[i], tk, 0.005);
            if s.k[i] > 0.0 { items.push((p, s.y[i], s.h[i], s.k[i])); }
        }
        let open = sheet_open();
        let (mut gh, mut go) = (s.gear_hover, s.gear_open);
        ease(&mut gh, (hover == Some(&Hit::Gear)) as u8 as f32, 0.005);
        ease(&mut go, open as u8 as f32, 0.005);
        let mut power = s.power;
        for (i, v) in power.iter_mut().enumerate() { ease(v, (hover == Some(&Hit::Power(i as u8))) as u8 as f32, 0.005); }
        s.gear_hover = gh; s.gear_open = go; s.power = power;
        s.seen = true;
        Frame { items, gear: l.gear, gear_hover: gh, gear_open: go, power, dirty, moving, z, card_h: ch, want, radii: (r[0], r[1], r[2]) }
    })
}

/// what the top part shows, to know when it must be made again
pub fn top_key(m: &crate::widgets::Media, art: Option<&tiny_skia::Pixmap>, weather: Option<&crate::desk::Weather>, hover: Option<&Hit>, s: f32, w: u32) -> String {
    let (hms, _, _) = crate::stats::clock_parts();
    let d = crate::wfaces::today();
    let wt = weather.map_or(String::new(), |w| format!("{}|{}|{}", w.temp, w.code, w.day));
    let song_at = if m.title.is_empty() { 0 } else { m.pos as i64 };
    let hv = match hover { Some(Hit::Media(b)) => *b as i32, _ => -1 };
    format!("{}:{}|{}.{}.{}|{}|{}|{}|{}|{}|{:?}|{wt}|{hv}|{s}|{w}|{}", hms.0, hms.1, d.mday, d.mon, d.year, m.title, m.artist, m.playing, song_at, m.len as i64,
        art.map(crate::draw::pic_key), crate::clockfmt::h12())
}

fn widget(kind: &str, face: &str, w: f32, h: f32) -> crate::widgets::Spec {
    crate::widgets::Spec { id: format!("side-{kind}"), kind: kind.into(), face: face.into(), screen: String::new(), x: 0.0, y: 0.0, w: w as u32, h: h as u32,
        opts: serde_json::json!({ "background": "clear", "showBars": false }), dh: 0.0 }
}

thread_local! {
    /// the faces as last made (what they showed, the picture, its buttons), by kind; and the
    /// card's own background (what it was made for, its bytes). Kept so the cards over them can
    /// be drawn again every frame: in Fluid they're jelly under the pointer
    static FACES: std::cell::RefCell<std::collections::HashMap<&'static str, (String, tiny_skia::Pixmap, Vec<(f32, f32, f32, f32, u8)>)>> = std::cell::RefCell::new(Default::default());
    static BACK: std::cell::RefCell<Option<(String, Vec<u8>)>> = const { std::cell::RefCell::new(None) };
}

fn fade(c: tiny_skia::Color, k: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * k).clamp(0.0, 1.0)); x }

/// a picture laid over at whole pixels, as solid as `k` (a part on its way in or out)
fn blit_k(pm: &mut PixmapMut, src: &tiny_skia::Pixmap, x: i32, y: i32, k: f32) {
    if k >= 0.999 { crate::draw::blit_over(pm, src, x, y, None); return; }
    let a = (k.clamp(0.0, 1.0) * 256.0) as u32;
    if a == 0 { return; }
    let (dw, dh, sw, sh) = (pm.width() as i32, pm.height() as i32, src.width() as i32, src.height() as i32);
    let (sd, dd) = (src.data(), pm.data_mut());
    for row in 0..sh {
        let dy = y + row;
        if dy < 0 || dy >= dh { continue; }
        let (c0, c1) = ((-x).max(0), sw.min(dw - x));
        for c in c0..c1 {
            let (si, di) = (((row * sw + c) * 4) as usize, ((dy * dw + x + c) * 4) as usize);
            let sa = sd[si + 3] as u32 * a >> 8;
            if sa == 0 { continue; }
            for j in 0..4 { dd[di + j] = ((sd[si + j] as u32 * a >> 8) + dd[di + j] as u32 * (255 - sa) / 255).min(255) as u8; }
        }
    }
}

/// what the usage part shows, for its key (nothing while it's hidden: the rest isn't made again
/// every second for it)
pub fn usage_key(sys: &crate::widgets::Sys) -> String {
    if !parts().iter().any(|p| p.0 == Part::Usage && p.1) { return String::new(); }
    format!("|u{:.0} {:.0} {:.0} {:.0}", sys.cpu * 100.0, sys.mem * 100.0, sys.gpu * 100.0, sys.temp)
}

/// one of the desktop widgets' faces, made at its size and laid on the panel at (x, y) (logical);
/// its buttons (logical, in the panel). Its card is the menu's own, drawn here as the
/// notifications' cards are (so it's the style's: Fluid's blob, Liquid glass's pane, a
/// material's grain), the face over it with no card of its own: a desktop widget's outlined
/// card looked the same in every style. The face is made again only when what it shows changed
/// (`key`); the card under it is drawn every time
#[allow(clippy::too_many_arguments)]
fn part(p: &mut Painter, pm: &mut PixmapMut, s: f32, kind: &'static str, face: &str, x: f32, y: f32, w: f32, h: f32, ctx: &crate::widgets::Ctx, key: &str, k: f32, r: f32) -> Vec<(f32, f32, f32, f32, u8)> {
    Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, fade(p.colors.m("surface_container_high", (26, 26, 26), 1.0), k));
    let (pw, ph) = ((w * s).round() as u32, (h * s).round() as u32);
    FACES.with(|f| {
        let mut f = f.borrow_mut();
        if f.get(kind).is_none_or(|e| e.0 != key || e.1.width() != pw.max(1) || e.1.height() != ph.max(1)) {
            let Some(mut pic) = tiny_skia::Pixmap::new(pw.max(1), ph.max(1)) else { return Vec::new() };
            let hits = crate::digitfade::scoped((kind == "clock").then(|| crate::digitfade::panel(0)), || crate::widgets::paint(p, pic.data_mut(), pw, ph, s, &widget(kind, face, w, h), ctx));
            f.insert(kind, (key.to_string(), pic, hits));
        }
        let Some((_, pic, hits)) = f.get(kind) else { return Vec::new() };
        blit_k(pm, pic, (x * s).round() as i32, (y * s).round() as i32, k);
        hits.iter().map(|&(bx, by, bw, bh, b)| (x + bx, y + by, bw, bh, b)).collect()
    })
}

/// the panel's kept back let go (every menu closed 75 seconds ago, when their glass goes too:
/// 1.6 MB stayed for the rest of the session after one look at the panel). Made again when it opens
pub fn rest() { BACK.with(|b| *b.borrow_mut() = None); }

/// the card and its top part (the time, the weather, the calendar, the song) on a canvas `w` × `h`
/// px; the song's buttons (logical). `key`: what the faces show (top_key), to make them again
/// only when it changes
pub fn paint_top(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, ctx: &crate::widgets::Ctx, key: &str, f: &Frame) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    // the card: the island's fill, the style's edge (as the bell's list) and the style's own
    // background (Fluid's waves, the lava, a material): made once for a look, copied after
    let lk = crate::draw::look();
    let rp = f.radii.0;
    let back_key = format!("{rp} {w} {h} {s} {:?} {:?} {} {} {} {} {} {} {}", p.colors.accent, p.colors.drop_fill(), crate::draw::style_now()["id"].as_str().unwrap_or(""),
        crate::finish::glass_stamp(), crate::finish::waves_on(), crate::finish::knit_on(), crate::finish::menu_weather(), lk.material, crate::draw::radius()) + &crate::joined::stamp();
    let made = BACK.with(|b| { let b = b.borrow(); match b.as_ref() { Some((k, bytes)) if *k == back_key && bytes.len() == canvas.len() => { canvas.copy_from_slice(bytes); crate::finish::real_kept("side", &back_key); true } _ => false } });
    if !made {
        canvas.fill(0);
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
        let edge = { let mut c = p.colors.accent; c.set_alpha(c.alpha() * 0.5); c };
        // (out of the Frame's frame: in its colour, square and with no rim where they meet)
        if !crate::joined::lay(&mut pm) { Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, rp * s, p.colors.drop_fill(), s, crate::draw::rim(edge, p.colors.drop_fill())); }
        let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, (rp - 1.0).max(0.0) * s);
        crate::finish::panel(&mut pm, bx, by, bw, bh, (rp - 1.0).max(0.0) * s, s, p.colors.accent);
        crate::finish::glass_pane(&mut pm, bx, by, bw, bh, (rp - 1.0).max(0.0) * s);
        crate::finish::lava(&mut pm, bx, by, bw, bh, p.colors.accent, 0.0);
        crate::finish::waves(&mut pm, bx, by, bw, bh, p.colors.accent, 0.0, 0.8);
        crate::finish::real_keep("side", &back_key);
        BACK.with(|b| *b.borrow_mut() = Some((back_key, canvas.to_vec())));
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let cw = wf - 2.0 * pad();
    let mut hits = Vec::new();
    for &(part_, y, ph, k) in &f.items {
        if k <= 0.0 { continue; }
        match part_ {
            // the time and the date
            Part::Clock => {
                let ((hh, mm, _), _, _) = crate::stats::clock_parts();
                let time = crate::clockfmt::hm(hh, mm);
                let d = crate::wfaces::today();
                let date = format!("{}, {} {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon), d.year);
                p.text_k(&mut pm, &time, (pad() + 6.0) * s, (y + 18.0) * s, 30.0 * s, fade(text, k), 5);
                p.text_k(&mut pm, &date, (pad() + 7.0) * s, (y + 46.0) * s, 13.0 * s, fade(sub, k), 0);
            }
            Part::Weather => { part(p, &mut pm, s, "weather", "full", pad(), y, cw, ph, ctx, key, k, f.radii.1); }
            Part::Calendar => { part(p, &mut pm, s, "calendar", "month", pad(), y, cw, ph, ctx, key, k, f.radii.1); }
            Part::Usage => { let uk = format!("{key}{}", usage_key(&ctx.sys)); part(p, &mut pm, s, "usage", "bars", pad(), y, cw, ph, ctx, &uk, k, f.radii.1); }
            Part::Player => {
                for (bx, by, bw, bh, b) in part(p, &mut pm, s, "media", "card", pad(), y, cw, ph, ctx, key, k, f.radii.1) {
                    if k > 0.5 && matches!(b, crate::faces::PREV | crate::faces::PLAY | crate::faces::NEXT) { hits.push((bx, by, bw, bh, Hit::Media(b))); }
                }
            }
            Part::Power => hits.extend(power_row(p, &mut pm, s, pad(), y, cw, ph, k, &f.power, f.radii)),
            // (the list is drawn over this by main.rs)
            Part::Notes => {}
        }
    }
    // the gear: the sheet of parts (sideedit.rs). As the shell's other round buttons: a body
    // under the pointer, lit while its sheet is out
    let (gx, gy, gw, gh) = f.gear;
    let high = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let lit = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let body = f.gear_hover.max(f.gear_open);
    if body > 0.001 { Painter::pill(&mut pm, gx * s, gy * s, gw * s, gh * s, (f.radii.2 - 2.0).max(0.0).min(gh / 2.0) * s, fade(crate::draw::lerp(high, lit, f.gear_open), body)); }
    crate::cc::glyph_f(p, &mut pm, "settings", gx + gw / 2.0, gy + gh / 2.0, 20.0, crate::draw::lerp(sub, text, body), s, f.gear_open > 0.5);
    hits.push((gx, gy, gw, gh, Hit::Gear));
    hits
}

/// the power row: lock, sleep, log out, restart and shut down, icon over word, as the control
/// center has them (a click each, as there); `hover`: how pointed at each is
#[allow(clippy::too_many_arguments)]
fn power_row(p: &mut Painter, pm: &mut PixmapMut, s: f32, x: f32, y: f32, w: f32, h: f32, k: f32, hover: &[f32; 5], (_, rc, rb): (f32, f32, f32)) -> Vec<(f32, f32, f32, f32, Hit)> {
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let (text, sub) = (p.colors.text, p.colors.m("on_surface_variant", (160, 160, 160), 1.0));
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    Painter::pill(pm, x * s, y * s, w * s, h * s, rc * s, fade(high, k));
    let inner = crate::draw::pad_in(rc, w, h, 6.0);
    let bw = (w - 2.0 * inner) / 5.0;
    let mut hits = Vec::new();
    for (i, (ic, label)) in [("lock", "Lock"), ("bedtime", "Sleep"), ("logout", "Log out"), ("restart_alt", "Restart"), ("power_settings_new", "Shut down")].iter().enumerate() {
        let bx = x + inner + i as f32 * bw;
        let hk = hover[i];
        if hk > 0.001 { Painter::pill(pm, (bx + 2.0) * s, (y + 6.0) * s, (bw - 4.0) * s, (h - 12.0) * s, rb.min((h - 12.0) / 2.0) * s, fade(highest, hk * k)); }
        let ink = if i == 4 { danger } else { crate::draw::lerp(sub, text, 0.6 + 0.4 * hk) };
        crate::cc::glyph_f(p, pm, ic, bx + bw / 2.0, y + h / 2.0 - 8.0, 20.0, fade(ink, k), s, hk > 0.5);
        // (smaller when the word is wider than the button: "Herunterfahren")
        let say = crate::i18n::tr(label);
        let fit = (10.5 * ((bw - 6.0) * s / p.width_k(say, 10.5 * s, 0).max(1.0)).min(1.0)).max(7.5);
        let tw = p.width_k(say, fit * s, 0);
        p.text_k(pm, say, (bx + bw / 2.0) * s - tw / 2.0, (y + h / 2.0 + 15.0) * s, fit * s, fade(if i == 4 { danger } else { sub }, k), 0);
        if k > 0.5 { hits.push((bx, y, bw, h, Hit::Power(i as u8))); }
    }
    hits
}

#[cfg(test)]
mod lay_test {
    use super::*;
    const H: f32 = 1000.0;
    fn def() -> Vec<(Part, bool)> { parse(&serde_json::Value::Null) }

    /// a panel nobody arranged is laid out as it always was: the time, the weather, the month,
    /// the song while one plays, the notifications under them
    #[test]
    fn the_list_starts_under_what_shows() {
        let (a, b) = (lay(&def(), false, H), lay(&def(), true, H));
        let get = |l: &Lay, p: Part| l.items.iter().find(|i| i.0 == p).map(|i| (i.1, i.2));
        let (w, c, n) = (get(&a, Part::Weather).unwrap(), get(&a, Part::Calendar).unwrap(), get(&a, Part::Notes).unwrap());
        assert_eq!(get(&a, Part::Clock), Some((pad(), HEAD)));
        assert_eq!(w.0, pad() + HEAD + GAP);
        assert!(c.0 > w.0 + w.1 && n.0 + pad() >= c.0 + c.1);
        assert!(get(&a, Part::Player).is_none() && get(&a, Part::Power).is_none() && get(&a, Part::Usage).is_none());
        let (s, nb) = (get(&b, Part::Player).unwrap(), get(&b, Part::Notes).unwrap());
        assert!(nb.0 > n.0 + 100.0 && nb.0 + pad() >= s.0 + s.1);
        // (the list to the bottom)
        assert!((n.0 + n.1 - H).abs() < 0.01 && (nb.0 + nb.1 - H).abs() < 0.01);
    }

    /// any set of parts in any order: none overlaps another, each is inside the card, parts after
    /// the notifications sit at the bottom, the gear never lies on a part
    #[test]
    fn any_order_lays_out_clean() {
        let all = Part::ALL;
        // (every order of the parts would be 5040: each rotation and its reverse, with every set switched on)
        for rot in 0..all.len() {
            for rev in [false, true] {
                let mut order: Vec<Part> = all.iter().cycle().skip(rot).take(all.len()).copied().collect();
                if rev { order.reverse(); }
                for mask in 0u32..(1 << all.len()) {
                    let list: Vec<(Part, bool)> = order.iter().enumerate().map(|(i, p)| (*p, mask & (1 << i) != 0)).collect();
                    for song in [false, true] {
                        let l = lay(&list, song, H);
                        let shown: Vec<Part> = list.iter().filter(|(p, on)| *on && (*p != Part::Player || song)).map(|x| x.0).collect();
                        assert_eq!(l.items.len(), shown.len(), "{list:?}");
                        // (in the order asked for)
                        assert!(l.items.iter().map(|i| i.0).eq(shown.iter().copied()), "{list:?}");
                        // (the drawn boxes: the list's without its own padding)
                        let boxes: Vec<(f32, f32)> = l.items.iter().map(|i| if i.0 == Part::Notes { (i.1 + pad(), i.1 + i.2 - pad()) } else { (i.1, i.1 + i.2) }).collect();
                        for w in boxes.windows(2) { assert!(w[1].0 >= w[0].1 + GAP - 0.01 || w[0].1 <= w[0].0, "{list:?} {song} {boxes:?}"); }
                        if let Some(f) = boxes.first() { assert!(f.0 >= pad() - 0.01); if l.items[0].0 != Part::Clock { assert!(f.0 >= l.gear.1 + l.gear.3); } }
                        if let Some(n) = l.items.iter().position(|i| i.0 == Part::Notes) {
                            // (the list reaches the parts after it, and they reach the bottom)
                            let last = boxes.last().unwrap();
                            assert!((last.1 - (H - pad())).abs() < 0.01 || n == l.items.len() - 1, "{list:?}");
                            assert!((l.items[n].1 + l.items[n].2 - H).abs() < 0.01 || n < l.items.len() - 1);
                        } else if let Some(last) = boxes.last() { assert!(last.1 <= H, "{list:?}"); }
                    }
                }
            }
        }
    }

    /// what's saved reads back the same; unknown, repeated and missing ids are put right
    #[test]
    fn saved_order_reads_back() {
        let d = def();
        assert_eq!(d.len(), Part::ALL.len());
        assert_eq!(d.iter().filter(|p| p.1).map(|p| p.0).collect::<Vec<_>>(), vec![Part::Clock, Part::Weather, Part::Calendar, Part::Player, Part::Notes]);
        let mine = vec![(Part::Power, true), (Part::Notes, true), (Part::Clock, false), (Part::Usage, true), (Part::Weather, false), (Part::Calendar, true), (Part::Player, false)];
        assert_eq!(parse(&to_json(&mine)), mine);
        let v = serde_json::json!(["power", "nonsense", "power", "-clock", 5]);
        let l = parse(&v);
        assert_eq!(l.len(), Part::ALL.len());
        assert_eq!(&l[..2], &[(Part::Power, true), (Part::Clock, false)]);
        // (the rest after them, hidden: an arranged panel doesn't grow parts by itself)
        assert!(l[2..].iter().all(|p| !p.1));
    }

    /// moving one: it lands where it's put, the others close up round it in their order
    #[test]
    fn moving_a_part() {
        let d = def();
        for from in 0..d.len() {
            for to in 0..d.len() {
                let m = moved(&d, from, to);
                assert_eq!(m.len(), d.len());
                assert_eq!(m[to], d[from]);
                let rest: Vec<_> = m.iter().filter(|x| **x != d[from]).collect();
                let was: Vec<_> = d.iter().filter(|x| **x != d[from]).collect();
                assert_eq!(rest, was);
            }
        }
        assert_eq!(moved(&d, 99, 0), d);
    }

    /// the owner's panel (#145): the notifications off, so it's as tall as its parts and a margin,
    /// not the whole screen with an empty space under the power buttons; with them on, all of it
    #[test]
    fn without_the_notifications_it_fits_its_parts() {
        let theirs: serde_json::Value = ["clock", "weather", "calendar", "player", "usage", "-notifications", "power"].iter().map(|x| serde_json::json!(x)).collect::<Vec<_>>().into();
        let theirs = parse(&theirs);
        for song in [false, true] {
            let l = lay(&theirs, song, H);
            let last = l.items.last().unwrap();
            assert_eq!(last.0, Part::Power);
            assert_eq!(l.need, last.1 + last.2 + pad());
            assert!(l.need < H - 150.0, "{}", l.need);
            // (as tall at any height: it doesn't stretch)
            assert_eq!(lay(&theirs, song, 2000.0).need, l.need);
            assert!(l.items.iter().all(|i| i.1 >= pad() && i.1 + i.2 <= l.need - pad() + 0.01));
        }
        let mut on = theirs.clone();
        on.iter_mut().for_each(|x| x.1 = true);
        assert_eq!(lay(&on, false, H).need, H);
        // (nothing on: the gear and a margin)
        let none: Vec<(Part, bool)> = Part::ALL.iter().map(|p| (*p, false)).collect();
        let l = lay(&none, false, H);
        assert!(l.items.is_empty() && l.need == l.gear.1 + l.gear.3 + pad());
    }

    /// its size: everything laid out in its own units, so at 80 … 130 % it's that much wider and
    /// taller on the screen; with the notifications, still down to the bottom and no further
    #[test]
    fn its_size_scales_all_of_it() {
        let off: Vec<(Part, bool)> = def().into_iter().map(|(p, on)| (p, on && p != Part::Notes)).collect();
        let base = lay(&off, false, H).need;
        for step in 0..=10 {
            let z = 0.8 + step as f32 * 0.05;
            let l = lay(&off, false, H / z);
            assert_eq!(l.need, base);
            assert!((l.need * z - base * z).abs() < 0.01);
            let n = lay(&def(), false, H / z);
            assert!((n.need * z - H).abs() < 0.01);
            let list = n.items.iter().find(|i| i.0 == Part::Notes).unwrap();
            assert!(list.1 + list.2 <= H / z + 0.01 && list.2 > 0.0);
        }
        assert_eq!(snap_scale(0.83), 0.85);
        assert_eq!(snap_scale(2.0), 1.3);
        assert_eq!(snap_scale(0.1), 0.8);
        assert_eq!(snap_scale(1.0), 1.0);
    }

    /// its shapes: Rounded is the look it always had; Square squarer, Round rounder, everywhere
    #[test]
    fn its_shapes() {
        assert_eq!(radii(0), (24.0, 16.0, 12.0));
        let (sq, rd) = (radii(1), radii(2));
        assert!(sq.0 < 24.0 && sq.1 < 16.0 && sq.2 < 12.0);
        assert!(rd.0 > 24.0 && rd.1 > 16.0 && rd.2 > 12.0);
        assert_eq!(SHAPES[0].0, "rounded");
    }
}
