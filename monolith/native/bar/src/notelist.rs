//! The bell's list (status/NotifDrop.qml): a card over the bell with how many are waiting, Do not
//! disturb and Clear, then the notifications themselves (newest first), or "You're all caught up".

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::glyphs::icon;
use crate::notify::Note;

pub const W: u32 = 420;
/// under a short bar it's as wide as the bar: never narrower than this (its head and a card's
/// buttons still fit), and a bar longer than MATCH has it at its own width again
pub const MIN_W: u32 = 300;
pub const MATCH: f32 = 520.0;
thread_local! { static WIDE: std::cell::Cell<u32> = const { std::cell::Cell::new(W) }; }
/// how wide the list is now (logical): W, or its bar's width (`fit`)
pub fn w() -> u32 { WIDE.with(|c| c.get()) }
pub fn set_w(w: u32) { WIDE.with(|c| c.set(w)); }
/// the width under a bar whose body is that long (None: no bar along the top or bottom to match)
pub fn fit(body: Option<f32>) -> u32 {
    match body { Some(len) if len <= MATCH => (len.round() as u32).max(MIN_W), _ => W }
}
/// where a menu `w` wide that would start at `left` goes under a bar whose body runs from `b0`,
/// `len` long, on a screen `sw` wide: inside the bar's ends when it fits there, else centred on it
pub fn under(left: i32, w: i32, (b0, len): (f32, f32), sw: i32) -> i32 {
    let (lo, hi) = (b0.round() as i32, (b0 + len).round() as i32 - w);
    let x = if hi >= lo { left.clamp(lo, hi) } else { (b0 + len / 2.0 - w as f32 / 2.0).round() as i32 };
    // (and on the screen, a little in from its sides, as any of them)
    let m = 12.min((sw - w).max(0) / 2);
    x.clamp(m, (sw - w - m).max(m))
}
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const HEAD: f32 = 40.0;
const MAX_LIST: f32 = 520.0;
const EMPTY: f32 = 170.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Hit { Dnd, Clear, Card(u32), Close(u32), Action(u32, String),
    /// an app's notifications: opened or closed, all of them dismissed; the app silenced or heard again
    Group(String), CloseGroup(String), Mute(String),
    /// the side panel's song: back, play or pause, next (faces::PREV, PLAY, NEXT)
    Media(u8),
    /// the side panel's gear (its sheet of parts, sideedit.rs) and its power buttons (lock, sleep,
    /// log out, restart, shut down)
    Gear, Power(u8) }

// ── the list's motion, as the shell's NotifDrop.qml: a card dismissed shrinks a little and fades
// (180 ms) while the others glide up to close the gap, a new one grows in (320 ms), and the card
// they're on eases to its new height. A card being swiped is hidden here (its copy is held on the
// throw layer, thrown.rs); one thrown away leaves no ghost behind. ──
use std::cell::RefCell;
use std::collections::HashSet;
use std::time::Instant;

struct Row { id: u32, y: f32, born: Option<Instant>, gone: Option<Instant>, held: bool, item: Item, h: f32 }

// ── by app (#90, Alexbyxd's design; Notifications → Grouped by app): two or more of one app stand
// under its name, the newest few in a line each; opened, every one whole ──

/// what the list is made of, one under the other
#[derive(Clone)]
enum Item {
    /// an app's name over its notifications: its icon, how many, open or not, when the newest came
    Head { app: String, icon: String, n: usize, open: bool, at: std::time::SystemTime },
    Full(Note),
    /// one line of it (the group is closed)
    Line(Note),
    /// how many more there are
    More(String, usize),
}
impl Item { fn kind(&self) -> u8 { match self { Item::Head { .. } => 0, Item::Full(_) => 1, Item::Line(_) => 2, Item::More(..) => 3 } } }
const HEAD_H: f32 = 34.0;
const LINE_H: f32 = 38.0;
const MORE_H: f32 = 26.0;
thread_local! {
    static OPEN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// how tall each whole card is (worked out once while the list is open: a hundred of them,
    /// their words laid out several times a frame)
    static TALL: RefCell<std::collections::HashMap<(u32, usize, u32), (Instant, f32)>> = RefCell::new(Default::default());
}
/// an app's notifications opened, or closed again
pub fn toggle_group(app: &str) { OPEN.with(|o| { let mut o = o.borrow_mut(); if !o.remove(app) { o.insert(app.to_string()); } }); }
/// an id for a line that isn't a notification (theirs count up from 1)
fn own_id(app: &str, what: u8) -> u32 { use std::hash::{Hash, Hasher}; let mut h = std::collections::hash_map::DefaultHasher::new(); (app, what).hash(&mut h); 0xC000_0000 | (h.finish() as u32 & 0x1FFF_FFFF) }

/// the list's parts: (its id, what it is, the room over it)
fn plan(notes: &[Note]) -> Vec<(u32, Item, f32)> {
    let grouped = crate::settings::get("notifications.group").as_bool() != Some(false);
    let few = crate::settings::get("notifications.preview").as_f64().unwrap_or(3.0).clamp(1.0, 5.0) as usize;
    OPEN.with(|o| plan_of(notes, grouped, few, &o.borrow()))
}
fn plan_of(notes: &[Note], grouped: bool, few: usize, open: &HashSet<String>) -> Vec<(u32, Item, f32)> {
    let mut out: Vec<(u32, Item, f32)> = Vec::new();
    let mut done: HashSet<&str> = HashSet::new();
    for n in notes {
        if grouped && !done.insert(n.app.as_str()) { continue; }
        let all: Vec<&Note> = if grouped { notes.iter().filter(|o| o.app == n.app).collect() } else { vec![n] };
        let over = if out.is_empty() { 0.0 } else { 8.0 };
        if all.len() < 2 { out.push((n.id, Item::Full(n.clone()), over)); continue; }
        let open = open.contains(&n.app);
        let icon = all.iter().map(|x| &x.icon).find(|i| !i.is_empty() && !i.starts_with('/')).cloned().unwrap_or_default();
        out.push((own_id(&n.app, 0), Item::Head { app: n.app.clone(), icon, n: all.len(), open, at: n.at }, over));
        if open { for x in &all { out.push((x.id, Item::Full((*x).clone()), 5.0)); } continue; }
        for (i, x) in all.iter().take(few).enumerate() { out.push((x.id, Item::Line((*x).clone()), if i == 0 { 4.0 } else { 3.0 })); }
        if all.len() > few { out.push((own_id(&n.app, 1), Item::More(n.app.clone(), all.len() - few), 2.0)); }
    }
    out
}
fn item_h(p: &mut Painter, i: &Item, w: f32) -> f32 {
    match i {
        Item::Head { .. } => HEAD_H, Item::Line(_) => LINE_H, Item::More(..) => MORE_H,
        Item::Full(n) => {
            let k = (n.id, n.actions.len() * 100_000 + n.body.len() + n.summary.len() * 7, w.to_bits());
            if let Some(h) = TALL.with(|t| t.borrow().get(&k).filter(|v| v.0 == n.born).map(|v| v.1)) { return h; }
            let h = crate::notify::card_height(p, n, w, false);
            TALL.with(|t| { let mut t = t.borrow_mut(); if t.len() > 400 { t.clear(); } t.insert(k, (n.born, h)); });
            h
        }
    }
}
/// a small round button in the list's own look, its icon in the middle
fn button(p: &mut Painter, pm: &mut PixmapMut, ic: &str, x: f32, cy: f32, hot: bool, col: tiny_skia::Color, s: f32) {
    if hot { Painter::pill(pm, x * s, (cy - 12.0) * s, 24.0 * s, 24.0 * s, 8.0 * s, alpha(p.colors.text, 0.08)); }
    crate::cc::glyph(p, pm, ic, x + 12.0, cy, 16.0, col, s);
}
/// one part at (x, y), `w` x `h`; returns its controls. `hover`: what the pointer is on
#[allow(clippy::too_many_arguments)]
fn draw_item(p: &mut Painter, pm: &mut PixmapMut, it: &Item, x: f32, y: f32, w: f32, h: f32, s: f32, hover: Option<&Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let ctl = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let cy = y + h / 2.0;
    let mine = |id: u32| matches!(hover, Some(Hit::Card(i) | Hit::Close(i)) if *i == id) || matches!(hover, Some(Hit::Action(i, _)) if *i == id);
    let mut out = Vec::new();
    match it {
        Item::Full(n) => {
            let b = crate::notify::draw_card(p, pm, n, x, y, w, h, s, false, hover == Some(&Hit::Close(n.id)));
            let mute = Hit::Mute(n.app.clone());
            // (pointed at: its app can be silenced from here, beside its ×)
            if let Some(c) = b.iter().find(|c| c.5 == Some(crate::notify::Tap::Close)).filter(|_| !n.app.is_empty() && (mine(n.id) || hover == Some(&mute))) {
                let bx = c.0 - 26.0;
                button(p, pm, if crate::notify::silenced(&n.app) { "notifications" } else { "notifications_off" }, bx, c.1 + 12.0, hover == Some(&mute), sub, s);
                out.push((bx, c.1, 24.0, 24.0, mute));
            }
            out.extend(b.into_iter().map(|(a, b, c, d, id, t)| (a, b, c, d, hit_of(id, t))));
        }
        Item::Head { app, icon: ic, n, open, at } => {
            // (no silence and × here: Do not disturb and Clear are right over it. The middle button clears
            // the app's, and one of its notifications has the silence)
            let group = Hit::Group(app.clone());
            if hover == Some(&group) { Painter::pill(pm, x * s, y * s, w * s, h * s, 10.0 * s, alpha(high, 0.8)); }
            let px = (18.0 * s).round() as u32;
            match crate::notify::app_icon(ic, px) {
                Some(g) => pm.draw_pixmap(((x + 8.0) * s).round() as i32, ((cy - 9.0) * s).round() as i32, g.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None),
                None => crate::cc::glyph(p, pm, "notifications", x + 17.0, cy, 18.0, text, s),
            }
            let mut r = x + w - 6.0;
            // (a chevron: down, or up once it's open; the icon font here has no way up)
            {
                let (cx, d) = (r - 10.0, if *open { -2.2 } else { 2.2 });
                let mut b = tiny_skia::PathBuilder::new();
                b.move_to((cx - 4.4) * s, (cy - d) * s); b.line_to(cx * s, (cy + d) * s); b.line_to((cx + 4.4) * s, (cy - d) * s);
                let mut q = tiny_skia::Paint { anti_alias: true, ..Default::default() };
                q.set_color(sub);
                if let Some(path) = b.finish() { pm.stroke_path(&path, &q, &tiny_skia::Stroke { width: 1.6 * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, tiny_skia::Transform::identity(), None); }
            }
            r -= 24.0;
            let when = { let t = crate::notify::ago(*at); if crate::notify::silenced(app) { format!("{} · {t}", crate::i18n::tr("Silenced")) } else { t } };
            crate::i18n::as_it_is(|| {
                let ww = p.width_k(&when, 11.0 * s, 0) / s;
                p.text_k(pm, &when, (r - ww) * s, cy * s, 11.0 * s, sub, 0);
                r -= ww + 10.0;
                let num = n.to_string();
                let nw = (p.width_k(&num, 11.0 * s, 5) / s + 14.0).max(22.0);
                let nx = x + 34.0;
                let name = if app.is_empty() { crate::i18n::tr("Notification").to_string() } else { app.clone() };
                let name = p.fit(&name, 12.5 * s, 5, (r - nx - nw - 8.0).max(20.0) * s);
                p.text_k(pm, &name, nx * s, cy * s, 12.5 * s, text, 5);
                let bx = nx + p.width_k(&name, 12.5 * s, 5) / s + 8.0;
                Painter::pill(pm, bx * s, (cy - 9.0) * s, nw * s, 18.0 * s, 9.0 * s, ctl);
                let tw = p.width_k(&num, 11.0 * s, 5) / s;
                p.text_k(pm, &num, (bx + (nw - tw) / 2.0) * s, cy * s, 11.0 * s, text, 5);
            });
            out.push((x, y, w, h, group));
        }
        Item::Line(n) => {
            let on = mine(n.id);
            let c = if on { ctl } else { high };
            if n.critical { Painter::outlined(pm, x * s, y * s, w * s, h * s, 12.0 * s, c, s, alpha(danger, 0.7)); } else { Painter::pill(pm, x * s, y * s, w * s, h * s, 12.0 * s, c); }
            let ip = crate::draw::pad_in(12.0, w, h, 12.0);
            let mut r = x + w - ip;
            crate::i18n::as_it_is(|| {
                // (pointed at: a × where the time stands)
                if on { button(p, pm, "close", r - 18.0, cy, hover == Some(&Hit::Close(n.id)), sub, s); r -= 26.0; } else {
                    let when = crate::notify::ago(n.at);
                    let ww = p.width_k(&when, 11.0 * s, 0) / s;
                    p.text_k(pm, &when, (r - ww) * s, cy * s, 11.0 * s, sub, 0);
                    r -= ww + 10.0;
                }
                let mut tx = x + ip;
                if n.critical { crate::cc::glyph(p, pm, "priority_high", tx + 7.0, cy, 15.0, danger, s); tx += 18.0; }
                let one = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
                let (t, b) = (one(&n.summary), one(&n.body));
                let room = (r - tx).max(20.0);
                let t = p.fit(&t, 12.5 * s, 5, if b.is_empty() { room } else { room * 0.62 } * s);
                p.text_k(pm, &t, tx * s, cy * s, 12.5 * s, text, 5);
                tx += p.width_k(&t, 12.5 * s, 5) / s + 8.0;
                if !b.is_empty() && r - tx > 30.0 { let b = p.fit(&b, 12.0 * s, 0, (r - tx) * s); p.text_k(pm, &b, tx * s, cy * s, 12.0 * s, sub, 0); }
            });
            if on { out.push((x + w - ip - 18.0, cy - 12.0, 24.0, 24.0, Hit::Close(n.id))); }
            out.push((x, y, w, h, Hit::Card(n.id)));
        }
        Item::More(app, n) => {
            let g = Hit::Group(app.clone());
            let t = crate::i18n::trf("{} more", &[n]);
            crate::i18n::as_it_is(|| p.text_k(pm, &t, (x + crate::draw::pad_in(12.0, w, LINE_H, 12.0)) * s, cy * s, 11.0 * s, if hover == Some(&g) { text } else { sub }, 0));
            out.push((x, y, w, h, g));
        }
    }
    out
}
/// a card as it stands in the list now, for the copy that's swiped away
pub fn draw_copy(p: &mut Painter, pm: &mut PixmapMut, id: u32, note: &Note, w: f32, h: f32, s: f32) {
    let line = MOTION.with(|m| m.borrow().rows.iter().any(|r| r.id == id && matches!(r.item, Item::Line(_))));
    draw_item(p, pm, &if line { Item::Line(note.clone()) } else { Item::Full(note.clone()) }, 0.0, 0.0, w, h, s, None);
}
#[derive(Default)]
struct Motion {
    rows: Vec<Row>,
    last: Option<Instant>, dt: f32,
    /// the card's height as shown, easing to what its notes need (0: not shown yet)
    h_now: f32,
    moving: bool,
    /// drawn once since it opened (the cards there at first don't grow in)
    opened: bool,
    /// thrown away: gone without a ghost
    taken: HashSet<u32>,
    /// where each card was last drawn (logical, in the list's card): id, x, y, w, h, how much of it shows
    rects: Vec<(u32, f32, f32, f32, f32, f32)>,
}
thread_local! { static MOTION: RefCell<Motion> = RefCell::new(Motion::default()); }
const POP_IN: f32 = 0.32;
const POP_OUT: f32 = 0.18;
const POP_SCALE: f32 = 0.94;

/// the list opened: nothing kept from the last time
pub fn reset() { MOTION.with(|m| *m.borrow_mut() = Motion::default()); OPEN.with(|o| o.borrow_mut().clear()); TALL.with(|t| t.borrow_mut().clear()); }
/// a card thrown away (swiped off, or Clear): it goes without fading where it was
pub fn taken(id: u32) { MOTION.with(|m| { m.borrow_mut().taken.insert(id); }); }
/// a card being swiped: hidden here while its copy is held; back when it springs home
pub fn hold(id: u32, on: bool) { MOTION.with(|m| { if let Some(r) = m.borrow_mut().rows.iter_mut().find(|r| r.id == id) { r.held = on; } }); }
/// where a card is in the list's card (logical: x, y, w, h), when at least half of it shows
pub fn rect_of(id: u32) -> Option<(f32, f32, f32, f32)> { MOTION.with(|m| m.borrow().rects.iter().find(|r| r.0 == id && r.5 >= 0.5).map(|r| (r.1, r.2, r.3, r.4))) }
/// every card that shows (at least half of it): Clear throws these
pub fn shown() -> Vec<(u32, f32, f32, f32, f32)> { MOTION.with(|m| m.borrow().rects.iter().filter(|r| r.5 >= 0.5).map(|r| (r.0, r.1, r.2, r.3, r.4)).collect()) }
/// still moving (a frame more wanted)
pub fn moving() -> bool { MOTION.with(|m| m.borrow().moving) }
/// a frame on: the card's height as shown now (easing to `target`), and whether anything is still
/// on its way (cards came or went since the last frame, or are moving): the surface isn't made
/// shorter until it's all settled
pub fn tick(target: f32, notes: &[Note]) -> (f32, bool) {
    MOTION.with(|m| {
        let mut m = m.borrow_mut();
        let scale = crate::draw::anim_scale();
        m.dt = m.last.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.05);
        m.last = Some(Instant::now());
        if m.h_now <= 0.0 || scale <= 0.0 || !m.opened { m.h_now = target; }
        else {
            let k = 1.0 - (-m.dt / (0.085 * scale)).exp();
            m.h_now += (target - m.h_now) * k;
            if (target - m.h_now).abs() < 0.5 { m.h_now = target; }
        }
        let here: Vec<u32> = m.rows.iter().filter(|r| r.gone.is_none()).map(|r| r.id).collect();
        let changed = m.opened && { let want = plan(notes); here.len() != want.len() || want.iter().any(|w| !here.contains(&w.0)) };
        (m.h_now, m.moving || changed || m.h_now != target)
    })
}

/// the list's height (logical) for these
pub fn height(p: &mut Painter, notes: &[Note]) -> u32 {
    let _bubbly = crate::draw::bubbly();
    let list = if notes.is_empty() { EMPTY } else { content(p, notes).min(MAX_LIST) };
    (pad() + HEAD + 8.0 + list + pad()).ceil() as u32
}

fn content(p: &mut Painter, notes: &[Note]) -> f32 {
    // (measured as they're drawn: Fluid's cards keep their words further in, and measured without
    // it the last card was cut off at the bottom)
    let _bubbly = crate::draw::bubbly();
    let w = w() as f32 - 2.0 * pad();
    plan(notes).iter().map(|(_, i, over)| over + item_h(p, i, w)).sum::<f32>()
}

/// how far it can scroll (logical)
pub fn max_scroll(p: &mut Painter, notes: &[Note]) -> f32 { (content(p, notes) - MAX_LIST).max(0.0) }
/// the same for a list `h` tall in all (the side panel's: its head and list, as `paint` lays them)
pub fn max_scroll_in(p: &mut Painter, notes: &[Note], h: f32) -> f32 { let _bubbly = crate::draw::bubbly(); (content(p, notes) - (h - pad() - HEAD - 8.0 - pad())).max(0.0) }

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// what a click on one of a card's boxes is here
fn hit_of(id: u32, tap: Option<crate::notify::Tap>) -> Hit {
    match tap { Some(crate::notify::Tap::Close) => Hit::Close(id), Some(crate::notify::Tap::Action(a)) => Hit::Action(id, a), None => Hit::Card(id) }
}

/// the list at `progress` (fading in), scrolled `scroll`; returns its controls (logical boxes)
#[allow(clippy::too_many_arguments)]
/// `bare`: no card of its own and nothing cleared (it's a part of the side panel, drawn on that)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, notes: &[Note], dnd: bool, hover: Option<&Hit>, scroll: f32, bare: bool) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    if !bare {
        crate::finish::glass_canvas(w, h);
        crate::draw::blob_canvas(w, h);
        canvas.fill(0);
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let edge = alpha(p.colors.accent, 0.5);
    let mut hits = Vec::new();
    // the card: the island's fill, the style's edge
    if !bare {
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(&mut pm) { Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, 24.0 * s, p.colors.drop_fill(), s, crate::draw::rim(edge, p.colors.drop_fill())); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, 23.0 * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, 23.0 * s, s, p.colors.accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, 23.0 * s);
    }
    // the head: how many, Do not disturb, Clear
    let mid = pad() + HEAD / 2.0;
    let title = if notes.is_empty() { "Notifications".to_string() } else { if notes.len() == 1 { crate::i18n::tr("1 notification").to_string() } else { crate::i18n::trf("{} notifications", &[&notes.len()]) } };
    p.text_k(&mut pm, &title, (pad() + 4.0) * s, mid * s, 13.0 * s, text, 5);
    let mut x = wf - pad();
    if !notes.is_empty() {
        let lw = p.width_k(crate::i18n::clear(), 11.0 * s, 0) / s;
        let bw = 18.0 + 6.0 + lw + 22.0;
        x -= bw;
        let ctl = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        Painter::pill(&mut pm, x * s, (mid - 17.0) * s, bw * s, 34.0 * s, 10.0 * s, if hover == Some(&Hit::Clear) { ctl } else { high });
        p.text_k(&mut pm, &icon("clear_all").to_string(), (x + 11.0) * s, mid * s, 18.0 * s, text, 1);
        p.text_k(&mut pm, crate::i18n::clear(), (x + 11.0 + 24.0) * s, mid * s, 11.0 * s, text, 0);
        hits.push((x, mid - 17.0, bw, 34.0, Hit::Clear));
        x -= 4.0;
    }
    x -= 34.0;
    Painter::pill(&mut pm, x * s, (mid - 17.0) * s, 34.0 * s, 34.0 * s, 10.0 * s, if dnd { selected } else { high });
    let g = icon(if dnd { "do_not_disturb_on" } else { "do_not_disturb_off" }).to_string();
    let gw = p.width_k(&g, 18.0 * s, if dnd { 6 } else { 1 });
    p.text_k(&mut pm, &g, (x + 17.0) * s - gw / 2.0, mid * s, 18.0 * s, text, if dnd { 6 } else { 1 });
    hits.push((x, mid - 17.0, 34.0, 34.0, Hit::Dnd));
    // the list, or nothing waiting
    let ly = pad() + HEAD + 8.0;
    let lh = hf - ly - pad();
    let lw = wf - 2.0 * pad();
    let items = plan(notes);
    let ghosts = MOTION.with(|m| { let m = m.borrow(); crate::draw::anim_scale() > 0.0 && m.opened && m.rows.iter().any(|r| !items.iter().any(|n| n.0 == r.id) && !m.taken.contains(&r.id) && !r.held) });
    if notes.is_empty() && !ghosts {
        MOTION.with(|m| { let mut m = m.borrow_mut(); m.rows.clear(); m.rects.clear(); m.taken.clear(); m.opened = true; m.moving = false; });
        let cy = ly + lh / 2.0;
        let (t1, t2) = if crate::draw::look().chamfer { ("All quiet on the street", if dnd { "Do not disturb is on. Let 'em wait." } else { "New pings wait here." }) } else { ("You're all caught up", if dnd { "Do not disturb is on." } else { "New notifications wait here." }) };
        // (the column: a 68 circle, a gap, the title, the line under; centred)
        let total = 68.0 + 8.0 + 2.0 + 8.0 + 21.0 + 8.0 + 17.0;
        // (too little room for it (the side panel on a short screen): the first line alone, or
        // nothing; the circle stood out over the heading and the card above)
        if lh < total {
            if lh >= 24.0 { let tw = p.width_k(t1, 13.0 * s, 5); p.text_k(&mut pm, t1, wf / 2.0 * s - tw / 2.0, cy * s, 13.0 * s, sub, 5); }
        } else {
        let top = cy - total / 2.0;
        Painter::pill(&mut pm, (wf / 2.0 - 34.0) * s, top * s, 68.0 * s, 68.0 * s, 34.0 * s, p.colors.m("surface_container", (5, 5, 5), 1.0));
        let g = icon(if dnd { "do_not_disturb_on" } else { "notifications_paused" }).to_string();
        let gw = p.width_k(&g, 32.0 * s, 1);
        p.text_k(&mut pm, &g, wf / 2.0 * s - gw / 2.0, (top + 34.0) * s, 32.0 * s, sub, 1);
        let y1 = top + 68.0 + 18.0 + 10.5;
        let tw = p.width_k(t1, 16.0 * s, 5);
        p.text_k(&mut pm, t1, wf / 2.0 * s - tw / 2.0, y1 * s, 16.0 * s, text, 5);
        let tw = p.width_k(t2, 13.0 * s, 0);
        p.text_k(&mut pm, t2, wf / 2.0 * s - tw / 2.0, (y1 + 10.5 + 8.0 + 8.5) * s, 13.0 * s, sub, 0);
        }
    } else if let Some(mut layer) = crate::draw::scratch(w, h) {
        // (the cards in a layer cut to the list, so one half scrolled away is cut cleanly)
        {
            let mut lm = layer.as_mut();
            MOTION.with(|m| {
                let mut m = m.borrow_mut();
                let m = &mut *m;
                let scale = crate::draw::anim_scale();
                let k = if scale > 0.0 { 1.0 - (-m.dt / (0.085 * scale)).exp() } else { 1.0 };
                // (the ones gone: a ghost fading where it was, unless thrown away or animations are off)
                let taken = std::mem::take(&mut m.taken);
                m.rows.retain_mut(|r| {
                    if items.iter().any(|n| n.0 == r.id) { r.gone = None; return true; }
                    if taken.contains(&r.id) || r.held || scale <= 0.0 { return false; }
                    let g = *r.gone.get_or_insert_with(Instant::now);
                    g.elapsed().as_secs_f32() < POP_OUT * scale
                });
                // (the ones here: each eased to its place; a new one grows in)
                let mut cy = 0.0;
                let mut moving = false;
                for (id, it, over) in &items {
                    cy += over;
                    let ch = item_h(p, it, lw);
                    match m.rows.iter_mut().find(|r| r.id == *id) {
                        Some(r) => { r.y += (cy - r.y) * k; if (cy - r.y).abs() < 0.3 { r.y = cy; } else { moving = true; }
                            // (a line that opened into the whole card, or the other way: it comes up anew)
                            if r.item.kind() != it.kind() && scale > 0.0 { r.born = Some(Instant::now()); }
                            r.item = it.clone(); r.h = ch; }
                        None => m.rows.push(Row { id: *id, y: cy, born: (m.opened && scale > 0.0).then(Instant::now), gone: None, held: false, item: it.clone(), h: ch }),
                    }
                    cy += ch;
                }
                m.opened = true;
                m.rects.clear();
                // (ghosts under the rest)
                let mut order: Vec<usize> = (0..m.rows.len()).collect();
                order.sort_by_key(|i| m.rows[*i].gone.is_none());
                for i in order {
                    let r = &m.rows[i];
                    let y = ly - scroll + r.y;
                    if r.held || y + r.h < ly || y > ly + lh { if !r.held && r.gone.is_none() { if matches!(r.item, Item::Full(_) | Item::Line(_)) { m.rects.push((r.id, pad(), y, lw, r.h, 0.0)); } } continue; }
                    // how it shows: growing in, fading out, or just there
                    let (a, sc) = if let Some(g) = r.gone {
                        let t = (g.elapsed().as_secs_f32() / (POP_OUT * scale).max(0.001)).clamp(0.0, 1.0);
                        moving = true;
                        (1.0 - (1.0 - (1.0 - t).powi(3)), 1.0 - (1.0 - POP_SCALE) * t)
                    } else if let Some(b) = r.born.filter(|b| b.elapsed().as_secs_f32() < POP_IN * scale) {
                        let t = (b.elapsed().as_secs_f32() / (POP_IN * scale).max(0.001)).clamp(0.0, 1.0);
                        let e = 1.0 - (1.0 - t).powi(3);
                        moving = true;
                        (e, POP_SCALE + (1.0 - POP_SCALE) * e)
                    } else { (1.0, 1.0) };
                    if a >= 0.999 && sc >= 0.999 {
                        for (bx, by, bw, bh, hit) in draw_item(p, &mut lm, &r.item, pad(), y, lw, r.h, s, hover) {
                            // (only what shows can be clicked)
                            let (top, bottom) = (by.max(ly), (by + bh).min(ly + lh));
                            if bottom <= top { continue; }
                            // (the shell's × by its kind, never by an app's word: a button of the
                            // app's own called "close" is the app's, #999)
                            hits.push((bx, top, bw, bottom - top, hit));
                        }
                    } else if let Some(mut one) = tiny_skia::Pixmap::new((lw * s).ceil() as u32, (r.h * s).ceil() as u32 + 2) {
                        // (on its own, then laid on smaller and fainter about its middle)
                        draw_item(p, &mut one.as_mut(), &r.item, 0.0, 0.0, lw, r.h, s, None);
                        let (cx, cyy) = ((pad() + lw / 2.0) * s, (y + r.h / 2.0) * s);
                        let t = tiny_skia::Transform::from_translate(-lw * s / 2.0, -r.h * s / 2.0).post_scale(sc, sc).post_translate(cx, cyy);
                        lm.draw_pixmap(0, 0, one.as_ref(), &tiny_skia::PixmapPaint { opacity: a.clamp(0.0, 1.0), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, t, None);
                    }
                    if r.gone.is_none() && matches!(r.item, Item::Full(_) | Item::Line(_)) {
                        let seen = ((y + r.h).min(ly + lh) - y.max(ly)).max(0.0) / r.h.max(1.0);
                        m.rects.push((r.id, pad(), y, lw, r.h, seen));
                    }
                }
                m.moving = moving;
            });
        }
        let mut mask = tiny_skia::Mask::new(w, h);
        if let (Some(m), Some(r)) = (&mut mask, tiny_skia::Rect::from_xywh(0.0, ly * s, w as f32, lh * s)) {
            m.fill_path(&tiny_skia::PathBuilder::from_rect(r), tiny_skia::FillRule::Winding, false, tiny_skia::Transform::identity());
        }
        pm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), mask.as_ref());
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

#[cfg(test)]
mod tests {
    #[test]
    fn under_a_short_bar_it_is_as_wide_as_the_bar_and_inside_its_ends() {
        // (how wide: the bar's own width when that's near its own, never too narrow for its head)
        assert_eq!(fit(None), W);
        assert_eq!(fit(Some(326.0)), 326);
        assert_eq!(fit(Some(480.4)), 480);
        assert_eq!(fit(Some(240.0)), MIN_W);
        assert_eq!(fit(Some(MATCH + 1.0)), W);
        assert_eq!(fit(Some(1896.0)), W);
        // (where: as wide as the bar, it starts where the bar does, whichever button it's from)
        assert_eq!(under(900, 326, (797.0, 326.0), 1920), 797);
        assert_eq!(under(600, 326, (797.0, 326.0), 1920), 797);
        // (wider than the bar: centred on it)
        assert_eq!(under(900, 460, (797.0, 326.0), 1920), 730);
        // (a long bar that stops short of the screen's sides: under its button, but not out past the bar's end)
        assert_eq!(under(700, 420, (160.0, 1600.0), 1920), 700);
        assert_eq!(under(1480, 420, (160.0, 1600.0), 1920), 1340);
        assert_eq!(under(20, 420, (160.0, 1600.0), 1920), 160);
        // (a bar from side to side: as it was, a little in from the screen's sides)
        assert_eq!(under(1488, 420, (0.0, 1920.0), 1920), 1488);
        assert_eq!(under(1500, 420, (0.0, 1920.0), 1920), 1488);
        assert_eq!(under(0, 420, (0.0, 1920.0), 1920), 12);
        // (a screen narrower than the menu: at its left, not off it)
        assert_eq!(under(50, 420, (10.0, 380.0), 400), 0);
    }

    use super::*;
    fn note(id: u32, app: &str) -> Note { Note { id, app: app.into(), summary: "S".into(), body: String::new(), actions: vec![], critical: false, quiet: false, icon: String::new(), expires: None, at: std::time::SystemTime::now(), paused: None, desktop: String::new(), born: Instant::now() } }

    #[test]
    fn an_apps_notifications_stand_together() {
        let notes: Vec<Note> = [(9, "Chat"), (8, "Mail"), (7, "Chat"), (6, "Chat"), (5, "Chat"), (4, "Chat"), (3, "Clock")].iter().map(|x| note(x.0, x.1)).collect();
        let said = |v: &[(u32, Item, f32)]| v.iter().map(|x| match &x.1 { Item::Head { app, n, open, .. } => format!("{app} {n}{}", if *open { " open" } else { "" }), Item::Full(n) => format!("whole {}", n.id), Item::Line(n) => format!("line {}", n.id), Item::More(_, n) => format!("{n} more") }).collect::<Vec<_>>();
        let mut open = HashSet::new();
        // (closed: the newest three in a line each; one alone is a whole card; the newest app first)
        let a = plan_of(&notes, true, 3, &open);
        assert_eq!(said(&a), ["Chat 5", "line 9", "line 7", "line 6", "2 more", "whole 8", "whole 3"]);
        open.insert("Chat".to_string());
        assert_eq!(said(&plan_of(&notes, true, 3, &open)), ["Chat 5 open", "whole 9", "whole 7", "whole 6", "whole 5", "whole 4", "whole 8", "whole 3"]);
        assert_eq!(said(&plan_of(&notes, false, 3, &open)).len(), 7);
        // (every part has an id of its own, whatever the app is called)
        let ids: HashSet<u32> = a.iter().map(|x| x.0).collect();
        assert_eq!(ids.len(), a.len());
        assert!(own_id("Chat", 0) != own_id("Chat", 1) && own_id("", 0) >= 0xC000_0000 && own_id("Chat", 0) < u32::MAX - 5000);
    }
}
