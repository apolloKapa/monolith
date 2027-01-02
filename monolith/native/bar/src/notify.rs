//! Notifications: the org.freedesktop.Notifications server (D-Bus, zbus) and the popups' picture.
//! Taken only when no one else has the name (a running notification daemon, Monolith's shell, is
//! left alone).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use calloop::channel::Sender;
use tiny_skia::PixmapMut;
use zbus::zvariant::OwnedValue;

use crate::draw::Painter;

pub const W: u32 = 390;
/// a card's margin: 12, more as Roundness makes its corners cut in (its picture and its words
/// stay clear of the curve)
fn pad() -> f32 { crate::draw::pad_in(16.0, 390.0, 2000.0, 12.0) }
const GAP: f32 = 8.0;
pub const IN_MS: f32 = 420.0;
/// how long a dismissed card takes to slide off (Notifs.leaveMs)
pub const LEAVE_MS: f32 = 240.0;
/// room over the cards for one dropping in from above (the surface starts that far up)
pub const HEAD: f32 = 40.0;
/// how far the cards stand in from the screen's side they're at
pub const EDGE: u32 = 12;

thread_local! {
    /// the side of the screen the popups are at: 1 the right, -1 the left, 0 the middle. A card
    /// dismissed slides off that way; it always went right, so anywhere but at the right it slid
    /// into the edge of the popups' own surface and was cut off there in the middle of the screen
    static SIDE: std::cell::Cell<i8> = const { std::cell::Cell::new(1) };
}
pub fn set_side(s: i8) { SIDE.with(|c| c.set(s.signum())); }
pub fn side() -> i8 { SIDE.with(|c| c.get()) }

thread_local! {
    /// Island under a bar along the top: the newest card is part of the bar, its colour and its
    /// ears' size (the curves joining it to the bar's underside). The surface's top is then
    /// HEAD over the bar's bottom edge, and nothing is drawn over that edge: a card comes down out
    /// of the bar and goes back up into it
    static JOIN: std::cell::Cell<Option<(tiny_skia::Color, f32)>> = const { std::cell::Cell::new(None) };
    /// the bar's line (its colour, its width), carried on round that card, as round a menu or the
    /// dock out of the Frame: it ran straight across the card's top, and a window's own edge behind
    /// it stopped at nothing
    static LINE: std::cell::Cell<Option<(tiny_skia::Color, f32)>> = const { std::cell::Cell::new(None) };
    /// where the bar's line is open for it now: from and to in the surface (logical), curves and all
    static MOUTH: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
    /// a menu is out of the bar where the cards come down: there's no edge of the bar's to be joined
    /// to, so they stand a little under it, cards of their own with the bar's line all round
    static OVER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// a card drawn without its own background (the joined one has the bar's shape under it)
    static BARE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn set_join(j: Option<(tiny_skia::Color, f32)>) { JOIN.with(|c| c.set(j)); }
pub fn joined() -> Option<(tiny_skia::Color, f32)> { JOIN.with(|c| c.get()) }
pub fn set_line(l: Option<(tiny_skia::Color, f32)>) { LINE.with(|c| c.set(l)); }
/// the light on a glass bar's edge, in steps from its outermost pixel in: how much each of them adds
/// to what's there (measured on the bar's own, the same at any opacity)
pub const GLOW: [u8; 5] = [60, 60, 15, 8, 3];
/// its width as a line: by it it's known from one that was picked (those are whole numbers)
pub const GLOW_W: f32 = GLOW.len() as f32 + 0.25;
fn glows(l: (tiny_skia::Color, f32), s: f32) -> bool { (l.1 - GLOW_W * s).abs() < 0.01 }
/// the bar's line round the joined card, if the bar has one
pub fn line() -> Option<(tiny_skia::Color, f32)> { LINE.with(|c| c.get()).filter(|_| joined().is_some()) }
pub fn set_over(o: bool) { OVER.with(|c| c.set(o)); }
pub fn over() -> bool { OVER.with(|c| c.get()) && joined().is_some() }
/// how far under the bar the first card stands (none, joined to it)
pub fn gap() -> f32 { if over() { joined().map_or(0.0, |j| j.1).clamp(10.0, 20.0).ceil() } else { 0.0 } }
pub fn mouth() -> Option<(f32, f32)> { MOUTH.with(|c| c.get()) }
fn ear_room() -> f32 { joined().map_or(0.0, |j| j.1.ceil()) }
/// the popups' surface: the cards and, at a side, the strip between them and the screen's edge
/// (a card sliding off goes out over it, off the screen itself); joined to the bar, room for the ears
pub fn width() -> u32 { W + if side() != 0 { EDGE + BLEED } else { 2 * BLEED } + 2 * ear_room() as u32 }
/// room round the cards inside their surface, at the sides that aren't the screen's edge and under
/// the last card: a style's way in or out may reach past a card's own place (Aero swells before it
/// pops), and was cut off at the surface's edges, on every side
pub const BLEED: u32 = 30;
pub const BLEED_B: u32 = 12;
/// where the cards start in that surface
pub fn x0() -> f32 { if side() < 0 { EDGE as f32 } else { BLEED as f32 + ear_room() } }

/// a card as the joined one is drawn: the bar's shape and colour under it (thrown.rs's copy)
pub fn draw_joined(p: &mut Painter, pm: &mut PixmapMut, n: &Note, w: f32, ch: f32, s: f32, col: tiny_skia::Color) {
    let r = 16.0 * s;
    // (the shell's own glass in it, as in its place under the bar; Bedrock's is told where it is as
    // it moves: thrown.rs)
    if crate::draw::look().liquid && col.alpha() < 0.995 && !crate::finish::real() { crate::finish::flat(pm, &[crate::finish::Flat::Hang(0.0, 0.0, w * s, ch * s, corner(w, ch) * s)], 1.0); }
    if line().is_some() { fill_out(pm, 0.0, 0.0, w * s, ch * s, corner(w, ch) * s, 1.0, col); }
    else { joined_body(pm, 0.0, 0.0, w * s, ch * s, r, col); }
    BARE.with(|b| b.set(true));
    draw_card(p, pm, n, 0.0, 0.0, w, ch, s, true, false);
    BARE.with(|b| b.set(false));
}
/// its far corners with the bar's line round it (logical)
pub fn corner(w: f32, h: f32) -> f32 { crate::draw::corner_now(16.0, w, h) }
/// its shape then, the very one the line goes round (island::joined_line)
#[allow(clippy::too_many_arguments)]
fn fill_out(pm: &mut PixmapMut, base: f32, x0: f32, x1: f32, depth: f32, r: f32, q: f32, col: tiny_skia::Color) {
    let Some(path) = crate::island::joined_body("top", base, x0, x1, depth, r, q) else { return };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(col);
    paint.anti_alias = true;
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}
/// the bar's line carried round it: the bar's own covered between the two curves (not a
/// see-through one's: the bar leaves it out itself, joined.rs), then curve, side, corners, side,
/// curve. `at`: its two sides, `top`: the bar's edge, `e`: how wide each curve is (all px)
#[allow(clippy::too_many_arguments)]
pub fn draw_line(pm: &mut PixmapMut, at: (f32, f32), top: f32, depth: f32, r: f32, e: (f32, f32), q: f32, (line, lw): (tiny_skia::Color, f32), s: f32, col: tiny_skia::Color) {
    let (a, b) = ((at.0 - e.0).round(), (at.1 + e.1).round());
    if col.alpha() > 0.995 { crate::draw::Painter::pill_plain(pm, a, top - lw, b - a, lw, 0.0, col); }
    if glows((line, lw), s) {
        // (each step as wide as it reaches in, with what it adds over the next one; then added to the
        // picture, its see-through parts as see-through as they were)
        if let Some(mut lit) = tiny_skia::Pixmap::new(pm.width(), pm.height()) {
            for (i, v) in GLOW.iter().enumerate().rev() {
                let more = v - GLOW.get(i + 1).copied().unwrap_or(0);
                if more == 0 { continue; }
                let mut one = lit.as_mut();
                crate::island::joined_line_of(&mut one, "top", top, at.0, at.1, depth, r, e, q, (i + 1) as f32 * s, tiny_skia::Color::from_rgba8(255, 255, 255, more));
            }
            for (d, l) in pm.data_mut().chunks_exact_mut(4).zip(lit.data().chunks_exact(4)) {
                if l[3] > 0 { for c in 0..3 { d[c] = d[c].saturating_add(l[3]); } }
            }
        }
    } else { crate::island::joined_line_of(pm, "top", top, at.0, at.1, depth, r, e, q, lw, line); }
    // (past the curves the line is the bar's own)
    let mut paint = tiny_skia::Paint::default();
    paint.blend_mode = tiny_skia::BlendMode::Clear;
    paint.anti_alias = false;
    let (y, h) = (top - lw.ceil() - 1.0, lw.ceil() + 2.0);
    for (x0, x1) in [(0.0, a), (b, pm.width() as f32)] {
        if let Some(r) = tiny_skia::Rect::from_ltrb(x0, y, x1.max(x0), y + h).filter(|r| r.width() > 0.0) { pm.fill_rect(r, &paint, tiny_skia::Transform::identity(), None); }
    }
}
/// the joined card's shape: square along the bar, its other corners the system's (Roundness,
/// square or cut, as every card's): a card reaching up past the picture's top, its top corners cut off
fn joined_body(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: tiny_skia::Color) {
    let up = h.max(r * 2.0) + 2.0;
    crate::draw::Painter::pill_plain(pm, x, y - up, w, h + up, r, col);
}

// ── the popups' motion, as the shell's Popups.qml: a card drops in from above with a little
// overshoot and fades in, a dismissed one slides off towards the screen's edge and fades, and the
// others glide to their new places ──
struct Motion { born: Instant, y: f32, gone: Option<Instant>, held: bool }
thread_local! {
    static MOTION: std::cell::RefCell<(HashMap<u32, Motion>, Option<Instant>)> = std::cell::RefCell::new((HashMap::new(), None));
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// a card dismissed: it slides off first (the note's kept until then). False when it was never
/// drawn (nothing to slide: the note goes at once)
pub fn leave(id: u32) -> bool {
    MOTION.with(|m| match m.borrow_mut().0.get_mut(&id) {
        Some(x) => { if x.gone.is_none() { x.gone = Some(Instant::now()); } true }
        None => false,
    })
}
/// a note let go of, or a new one under an id used before (apps reuse theirs): nothing kept of the
/// old card's motion, or the new one took over "already slid off" and never showed
pub fn forget(id: u32) { MOTION.with(|m| { m.borrow_mut().0.remove(&id); }); }
/// a card replaced by its app while it was sliding off: it stays after all
pub fn revive(id: u32) { MOTION.with(|m| { if let Some(x) = m.borrow_mut().0.get_mut(&id) { x.gone = None; } }); }
/// where a card is now in the stack (logical, from the first card's top), once it's been drawn
pub fn card_y(id: u32) -> Option<f32> { MOTION.with(|m| m.borrow().0.get(&id).map(|x| x.y)) }
/// a card being swiped: its copy is held under the pointer (thrown.rs), so it isn't drawn here
/// (its place is kept); back when it springs home
pub fn hold(id: u32, on: bool) { MOTION.with(|m| { if let Some(x) = m.borrow_mut().0.get_mut(&id) { x.held = on; } }); }
/// no popups left: nothing kept
pub fn reset() { MOTION.with(|m| { let mut m = m.borrow_mut(); m.0.clear(); m.1 = None; }); MOVING.with(|c| c.set(false)); }
/// where each card ends up (logical: x, y, w, h), the ones sliding off left out: what takes the pointer
/// (`pressed`: the card under a held button keeps the pointer while it's carried; given up as
/// soon as its copy took over, the pointer went to whatever was under the popups mid-swipe)
pub fn rests(notes: &[Note], hs: &[f32], pressed: Option<u32>) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    let mut y = gap();
    for (n, ch) in notes.iter().zip(hs) {
        if !leaving(n.id) && (pressed == Some(n.id) || !MOTION.with(|m| m.borrow().0.get(&n.id).is_some_and(|x| x.held))) { out.push((x0() as i32, (HEAD + y).floor() as i32, W as i32, ch.ceil() as i32)); }
        y += ch + GAP;
    }
    out
}
/// the notifications whose app gave the time they stay itself
/// the ones only for the moment (the transient hint: `notify-send -e`), by their ids
static PASSING: std::sync::Mutex<std::collections::BTreeSet<u32>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
pub fn passing(id: u32) -> bool { PASSING.lock().is_ok_and(|p| p.contains(&id)) }
static TIMED: std::sync::Mutex<std::collections::BTreeSet<u32>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
/// its popup's time is over: whether its app is to go on waiting for an answer, as its buttons are
/// in the bell's list still. (It was told "closed" then: the buttons there did nothing, a theme's
/// "Go back" and an update's too)
pub fn waits_on(list: &[Note], id: u32) -> bool {
    let timed = TIMED.lock().is_ok_and(|mut t| { while t.len() > 500 { t.pop_first(); } t.contains(&id) });
    !timed && list.iter().any(|n| n.id == id && !n.actions.is_empty())
}
pub fn leaving(id: u32) -> bool { MOTION.with(|m| m.borrow().0.get(&id).is_some_and(|x| x.gone.is_some())) }
/// the dismissed cards that have slid off by now (to let go of); a card never drawn goes at once
pub fn gone(notes: &[Note]) -> Vec<u32> {
    MOTION.with(|m| { let m = m.borrow(); notes.iter().filter(|n| m.0.get(&n.id).is_some_and(|x| x.gone.is_some_and(|g| g.elapsed().as_secs_f32() * 1000.0 >= LEAVE_MS * crate::draw::anim_scale()))).map(|n| n.id).collect() })
}
fn out_back(t: f32) -> f32 { crate::draw::out_back(t, 1.2) }

/// A notification's way in and out in a style's own manner (its look's fx): where its card (drawn
/// at 0,0 on its own layer) is laid, and how faint. `t` is how far in it is (0..1), `away` how far
/// gone (0..1), the card's place `x`,`y` and size `w`,`h` in points, `s` the scale. None: the
/// shell's usual drop (Material). Every one stays within the card's own place give or take a little
/// travel, so nothing is cut off at the screen's edge; overshoots and sways follow the intensity
fn style_motion(fx: &str, t: f32, away: f32, x: f32, y: f32, w: f32, h: f32, s: f32, side: f32) -> Option<(tiny_skia::Transform, f32)> {
    use std::f32::consts::{PI, TAU};
    use tiny_skia::Transform as T;
    let amp = crate::draw::intensity().min(1.5);
    let ease = |u: f32| 1.0 - (1.0 - u).powi(3);
    let smooth = |u: f32| u * u * (3.0 - 2.0 * u);
    // (scaled, turned or stretched about a point of the card: (px, py) as fractions of it)
    let about = |px: f32, py: f32, sx: f32, sy: f32, deg: f32, dx: f32, dy: f32| {
        let (cx, cy) = ((x + w * px) * s, (y + h * py) * s);
        T::from_translate((x + dx) * s, (y + dy) * s).post_translate(-cx, -cy).post_scale(sx, sy).post_rotate(deg).post_translate(cx, cy)
    };
    let out = away * away;
    let m = match fx {
        // Frutiger Aero: floats up into place like a bubble, swelling a touch past its size and
        // settling, a little sway; going, it swells and pops away
        "aero" => {
            let z = (0.82 + 0.18 * crate::draw::out_back(t, 1.6)) * (1.0 + 0.1 * away);
            // (going, it swells about a point nearer the screen's side it's at: no further that
            // way than the strip it stands in from the edge, the rest into the room on its other side)
            let px = if away > 0.0 { 0.5 + 0.2 * side } else { 0.5 };
            let up = (1.0 - ease(t)) * crate::draw::travel(h * 0.08).min(h * 0.08);
            let sway = (t * TAU).sin() * 4.0 * (1.0 - t) * amp.min(1.0);
            (about(px, 0.5, z, z, 0.0, sway, up), (t * 2.2).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Liquid glass: a drop landing, wobbling like jelly as it settles; drawn back in going
        "liquid" => {
            let z = 0.92 + 0.08 * ease(t) - 0.06 * away;
            let j = 0.05 * amp * (t * 2.5 * PI).sin() * (1.0 - t);
            (about(0.5, 0.5, z * (1.0 + j), z * (1.0 - j), 0.0, 0.0, 0.0), (t * 2.5).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Terminal: printed a line at a time from the top; going, the picture of an old screen
        // switching off (squeezed to a line, then to a dot)
        "terminal" => {
            let sy_in = ((t * 6.0).ceil() / 6.0).max(1.0 / 6.0);
            let (sy, sx) = if away > 0.0 { ((1.0 - away / 0.6).max(0.02), if away > 0.6 { (1.0 - (away - 0.6) / 0.4).max(0.0) } else { 1.0 }) } else { (sy_in, 1.0) };
            (about(0.5, if away > 0.0 { 0.5 } else { 0.0 }, sx, sy, 0.0, 0.0, 0.0), if away >= 1.0 { 0.0 } else { 1.0 })
        }
        // Paper: dropped onto the desk, turning flat as it lands; going, it slides off askew
        "paper" => {
            let u = ease(t);
            let deg = -5.0 * amp * (1.0 - u) + 7.0 * out;
            (about(0.0, 0.0, 1.0, 1.0, deg, 0.0, -(1.0 - u) * crate::draw::travel(18.0) + out * 30.0), (t * 2.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Fjord: frosts over, settling from a breath larger; going, it thaws away
        "fjord" => {
            let z = 1.0 + 0.04 * (1.0 - ease(t)) - 0.02 * away;
            (about(0.5, 0.5, z, z, 0.0, 0.0, 0.0), smooth(t) * (1.0 - away))
        }
        // Doodle: wobbles in like a sticker slapped on; going, it's flicked away
        "doodle" => {
            let deg = 5.0 * amp * (t * 3.0 * PI).sin() * (1.0 - t) - 8.0 * out;
            let z = (0.9 + 0.1 * crate::draw::out_back(t, 1.4)) * (1.0 - 0.15 * out);
            (about(0.5, 0.5, z, z, deg, 0.0, 0.0), (t * 3.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Manga: slams onto the page, big and askew, and sits there at once; going, it's torn off
        "manga" => {
            let u = 1.0 - (1.0 - (t * 1.6).min(1.0)).powi(4);
            let z = 1.0 + 0.16 * amp.max(0.3) * (1.0 - u) + 0.012 * (t * 5.0 * PI).sin() * (1.0 - t);
            (about(0.5, 0.5, z, z, -3.5 * amp * (1.0 - u) + 5.0 * out, side * out * 26.0, out * 10.0), (t * 6.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Cyberpunk: glitches into place, jumping sideways and flickering; the same going
        "cyber" => {
            let k = if away > 0.0 { away } else { (1.0 - t / 0.5).max(0.0) };
            let n = ((t + away) * 37.0).floor();
            let jit = ((n * 12.9898).sin() * 43758.547).fract() - 0.5;
            let flick = if k > 0.0 && (n as i32) % 3 == 0 { 0.35 } else { 1.0 };
            (about(0.5, 0.5, 1.0, 1.0 - 0.6 * out, 0.0, jit * 16.0 * k * amp.max(0.3), 0.0), (t * 4.0).clamp(0.0, 1.0) * flick * (1.0 - out))
        }
        // Concrete: comes down hard and lands with a small bounce; going, it drops
        "concrete" => {
            let fall = |u: f32| { let u = u.min(1.0); if u < 0.7 { (u / 0.7).powi(2) } else { let b = (u - 0.7) / 0.3; 1.0 - 0.06 * amp * (b * PI).sin() } };
            (about(0.5, 0.5, 1.0, 1.0, 0.0, 0.0, -(1.0 - fall(t)) * crate::draw::travel(h * 0.5 + 16.0) + out * 24.0), (t * 5.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Industrial: slides in on a rail from its side and stops dead; going, back the same way
        "industrial" => {
            let dir = if side == 0.0 { 0.0 } else { side };
            let off = (1.0 - smooth(t)) + smooth(away);
            let (dx, dy) = if dir == 0.0 { (0.0, -off * crate::draw::travel(h * 0.6)) } else { (dir * off * crate::draw::travel(w * 0.35), 0.0) };
            (about(0.5, 0.5, 1.0, 1.0, 0.0, dx, dy), (t * 3.0).clamp(0.0, 1.0) * (1.0 - away))
        }
        // Fluid: poured in, stretching down from its top and settling; drains up going
        "fluid" => {
            let sp = crate::draw::spring(t * 0.6, 2.2, 0.45);
            let sy = (0.35 + 0.65 * sp) * (1.0 - 0.7 * out);
            (about(0.5, 0.0, 1.0 + 0.04 * (1.0 - sp.min(1.0)), sy.max(0.05), 0.0, 0.0, 0.0), (t * 3.0).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Christmas: hung like an ornament, swinging from its top and coming to rest; it falls going
        "christmas" => {
            let deg = 7.0 * amp * (t * 3.0 * PI).cos() * (1.0 - t).powf(1.5) + 10.0 * out;
            (about(0.5, 0.0, 1.0, 1.0, deg, 0.0, -(1.0 - ease(t)) * crate::draw::travel(14.0) + out * 30.0), (t * 2.5).clamp(0.0, 1.0) * (1.0 - out))
        }
        // Luxe: a slow, even rise into place, no overshoot; going, it rises on and fades
        "luxe" => {
            let u = 1.0 - (1.0 - t).powi(5);
            (about(0.5, 0.5, 1.0, 1.0, 0.0, 0.0, (1.0 - u) * crate::draw::travel(12.0) - away * 10.0), smooth(t) * (1.0 - away))
        }
        _ => return None,
    };
    Some(m)
}

#[derive(Clone, Debug)]
pub struct Note {
    pub id: u32,
    pub app: String,
    /// its app's desktop file, when it says it (the desktop-entry hint)
    pub desktop: String,
    pub summary: String,
    pub body: String,
    /// (key, label); "default" is a click on the card
    pub actions: Vec<(String, String)>,
    pub critical: bool,
    /// the app asked for no sound (the suppress-sound hint)
    pub quiet: bool,
    /// its icon (the app's, a theme name or a file)
    pub icon: String,
    /// when it goes by itself (None: stays until closed)
    pub expires: Option<Instant>,
    pub born: Instant,
    /// when it came, by the clock (Instant stands still while the PC sleeps)
    pub at: std::time::SystemTime,
    /// the pointer rests on its popup since then: its time stands still
    pub paused: Option<Instant>,
}

/// how long ago, in a word: "now", "2 min", "1 h", "3 d"
pub fn ago(at: std::time::SystemTime) -> String {
    let m = at.elapsed().map_or(0, |d| d.as_secs()) / 60;
    if m < 1 { crate::i18n::tr("now").into() } else if m < 60 { crate::i18n::trf("{} min", &[&m]) } else if m < 1440 { crate::i18n::trf("{} h", &[&(m / 60)]) } else { crate::i18n::trf("{} d", &[&(m / 1440)]) }
}

/// the apps whose notifications don't pop up (Notifications → Silenced apps), and the ones that
/// have sent any since the shell started (to pick from there)
pub fn silenced(app: &str) -> bool { crate::settings::get("notifications.muted").as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(app))) }
static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
pub fn seen(app: &str) { if let Ok(mut s) = SEEN.lock() { if !app.is_empty() && !s.iter().any(|x| x == app) && s.len() < 60 { s.push(app.to_string()); } } }
/// the ones to pick from: those, and the ones silenced already
pub fn apps() -> Vec<String> {
    let mut v = SEEN.lock().map(|s| s.clone()).unwrap_or_default();
    for a in crate::settings::get("notifications.muted").as_array().into_iter().flatten().filter_map(|x| x.as_str()) { if !v.iter().any(|x| x == a) { v.push(a.into()); } }
    v.sort_by_key(|a| a.to_lowercase());
    v
}
pub fn silence(app: &str, on: bool) {
    let mut l: Vec<String> = crate::settings::get("notifications.muted").as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).filter(|x| x != app).collect();
    if on { l.push(app.into()); }
    crate::settings::write("notifications.muted", l.into());
}

impl Note {
    /// how much of its time is left (1 … 0); None: it stays until closed
    pub fn left(&self) -> Option<f32> {
        let e = self.expires?;
        let all = e.saturating_duration_since(self.born).as_secs_f32();
        (all > 0.0).then(|| (e.saturating_duration_since(self.paused.unwrap_or_else(Instant::now)).as_secs_f32() / all).clamp(0.0, 1.0))
    }
    /// the pointer on its popup, or gone again: its time stands still meanwhile
    pub fn pause(&mut self, on: bool) {
        match (on, self.paused) {
            (true, None) => self.paused = Some(Instant::now()),
            (false, Some(t)) => { self.expires = self.expires.map(|e| e + t.elapsed()); self.born += t.elapsed(); self.paused = None; }
            _ => {}
        }
    }
    /// the card while you're presenting (Notifications → Presenting): which app, nothing it says,
    /// no picture and no buttons. The whole of it waits in the list
    pub fn kept_private(&self) -> Note {
        // (a file as its icon is a picture: a screenshot, somebody's photo)
        let icon = if self.icon.contains('/') { String::new() } else { self.icon.clone() };
        Note { summary: crate::i18n::tr("New notification").to_string(), body: crate::i18n::tr("Hidden while you're presenting").to_string(), actions: self.actions.iter().filter(|a| a.0 == "default").cloned().collect(), icon, ..self.clone() }
    }
}

/// presenting (Notifications → Presenting): what's on the screen may be seen by others
pub fn presenting() -> bool { crate::settings::get("notifications.presenting").as_bool() == Some(true) }

pub enum Msg { New(Note), Close(u32),
    /// an app said its own number for the dock's badge (badges.rs): its desktop file, who said it on the bus, the number
    Says(String, String, u32),
    /// a program left the bus
    Left(String) }

/// where the numbers begin: the time, so none is given twice. From 1 again at each start, an app's old
/// number 3 was another's new one, and replaced or closed it
fn first_id() -> u32 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| (d.as_secs() as u32 & 0x7fff_ffff).max(1)) }
struct Server { tx: Sender<Msg>, next: Arc<AtomicU32> }

/// what a box on a card is: the shell's own × or one of the app's buttons, by its key. Two kinds,
/// not two words: an app may well call a button of its own "close" (#999)
#[derive(Clone, PartialEq, Debug)]
pub enum Tap { Close, Action(String) }

/// the tags taken out of a body: the notification spec's (b, i, u, a, img) and the HTML and Pango
/// ones apps send anyway. The first lot only bare ("<b>", "</b>", "<br/>"), the second with what
/// they carry too ("<a href=\"…\">")
const TAGS_BARE: [&str; 15] = ["b", "i", "u", "s", "tt", "br", "p", "em", "strong", "small", "big", "sub", "sup", "code", "pre"];
const TAGS_WITH: [&str; 4] = ["a", "img", "span", "font"];

/// a whole tag at the start of `s` (which starts with "<"): how many bytes it takes, and whether
/// a line ends there. Anything else that starts with "<" is words ("Battery < 10%", "a<b", an
/// e-mail address in angle brackets)
fn tag_at(s: &str) -> Option<(usize, bool)> {
    let mut quote: Option<char> = None;
    let mut end = None;
    for (i, ch) in s.char_indices().skip(1) {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(ch),
            (None, '>') => { end = Some(i); break; }
            (None, '<') => return None,
            _ => {}
        }
    }
    let end = end?;
    let inner = s[1..end].trim();
    let (closing, inner) = match inner.strip_prefix('/') { Some(r) => (true, r.trim()), None => (false, inner) };
    let inner = if closing { inner } else { inner.strip_suffix('/').unwrap_or(inner).trim_end() };
    let cut = inner.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(inner.len());
    let (name, rest) = (inner[..cut].to_ascii_lowercase(), &inner[cut..]);
    let known = if rest.is_empty() { TAGS_BARE.contains(&name.as_str()) || TAGS_WITH.contains(&name.as_str()) }
        else { !closing && rest.starts_with(char::is_whitespace) && rest.contains('=') && TAGS_WITH.contains(&name.as_str()) };
    known.then(|| (end + 1, name == "br" || (closing && name == "p")))
}

/// an entity at the start of `s` (which starts with "&"): how many bytes it takes, and its character
fn entity_at(s: &str) -> Option<(usize, char)> {
    for (word, ch) in [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&apos;", '\''), ("&nbsp;", ' ')] {
        if s.starts_with(word) { return Some((word.len(), ch)); }
    }
    let end = s.find(';').filter(|e| *e <= 10)?;
    let num = s[1..end].strip_prefix('#')?;
    let code = match num.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16).ok()?, None => num.parse::<u32>().ok()? };
    char::from_u32(code).filter(|c| !c.is_control()).map(|c| (end + 1, c))
}

/// markup out of a body ("<b>x</b>" → "x"), the common entities back. Only whole tags it knows
/// are taken out, and what's escaped is read once: every "<" started a tag and the rest of the
/// text went with it ("Battery < 10% remaining" was "Battery "), and "&amp;lt;" came out as "<" (#998)
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(ch) = s[i..].chars().next() {
        if ch == '<' { if let Some((n, line)) = tag_at(&s[i..]) { if line { out.push('\n'); } i += n; continue; } }
        if ch == '&' { if let Some((n, c)) = entity_at(&s[i..]) { out.push(c); i += n; continue; } }
        out.push(ch);
        i += ch.len_utf8();
    }
    crate::draw::tidy(&out)
}

/// an app's buttons, from the key and label pairs it sent: at most 8, a label cut at 64. A key is
/// what's said back to the app, so it's kept letter for letter, and one too long to keep is left
/// out with its button: cut short like a label it was a key the app never sent, and two could
/// come out the same (#1000)
fn actions_of(raw: &[String]) -> Vec<(String, String)> {
    raw.chunks(2).filter(|p| p.len() == 2 && p[0].len() <= 1024).take(8).map(|p| (p[0].clone(), crate::secure::cap(p[1].clone(), 64))).collect()
}

/// a file:// address as a path: what's written %20 read ("Album%20Art.png" is "Album Art.png")
fn uri_path(u: &str) -> Option<String> {
    let rest = u.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").filter(|r| r.starts_with('/')).unwrap_or(rest);
    Some(crate::lyrics::percent_decode(rest))
}

/// a notification's picture: the first of these (the image hint, the app's icon, its desktop
/// entry's) that can be used. A file by its address is read as a path first; a picture by path
/// only if it's an ordinary file of a sane size (/dev/zero never ends), else the next one is
/// tried: "Album%20Art.png" was looked for by that very name, not found, and the card had no
/// picture at all though the app's icon was there to fall back on (#1003)
fn icon_of(wanted: Vec<String>) -> String {
    for c in wanted {
        if c.is_empty() { continue; }
        // (the address read, then as it's written: a file may really be called "a%20b.png")
        let tries = match c.strip_prefix("file://") { Some(raw) => vec![uri_path(&c).unwrap_or_default(), raw.to_string()], None => vec![c] };
        for t in tries {
            if t.starts_with('/') { if t.chars().count() <= 512 && crate::secure::safe_image(&t) { return t; } }
            else if !t.is_empty() { return crate::secure::cap(t, 512); }
        }
    }
    String::new()
}

/// what a click on a popup's box says to its app: a button's own key, or "default" for the card
/// itself when the app has one; nothing for the shell's ×
pub fn key_said(tap: Option<&Tap>, has_default: bool) -> Option<String> {
    match tap { Some(Tap::Close) => None, Some(Tap::Action(k)) => Some(k.clone()), None => has_default.then(|| "default".to_string()) }
}

/// a notification taken back by its app, in the list: it stays to be read, its buttons don't (the
/// app isn't waiting for an answer any more). True when it had any
pub fn withdraw(list: &mut [Note], id: u32) -> bool {
    let mut any = false;
    for n in list.iter_mut().filter(|n| n.id == id && !n.actions.is_empty()) { n.actions.clear(); any = true; }
    any
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> { vec!["body".into(), "actions".into(), "persistence".into()] }

    #[zbus(out_args("name", "vendor", "version", "spec_version"))]
    fn get_server_information(&self) -> (String, String, String, String) {
        ("Monolith".into(), "Monolith".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: String, replaces_id: u32, app_icon: String, summary: String, body: String,
              actions: Vec<String>, hints: HashMap<String, OwnedValue>, expire_timeout: i32) -> u32 {
        let id = if replaces_id != 0 { replaces_id } else { self.next.fetch_add(1, Ordering::Relaxed) };
        let critical = hints.get("urgency").and_then(|v| u8::try_from(v).ok()) == Some(2);
        let quiet = hints.get("suppress-sound").and_then(|v| bool::try_from(v).ok()) == Some(true);
        // (an app that leaves it to the server: Notifications → How long they stay)
        let stay = crate::settings::get("notifications.timeout").as_f64().unwrap_or(6.0).clamp(1.0, 300.0);
        let ms = match expire_timeout { t if t < 0 => (stay * 1000.0) as u64, 0 => 0, t => t as u64 };
        // (the app set the time itself: it waits no longer than that for an answer)
        if let Ok(mut t) = TIMED.lock() { if expire_timeout > 0 { t.insert(id); } else { t.remove(&id); } }
        let expires = (!critical && ms > 0).then(|| Instant::now() + Duration::from_millis(ms));
        if let Ok(mut t) = PASSING.lock() { if hints.get("transient").is_some_and(|v| bool::try_from(v).ok() == Some(true) || u8::try_from(v).is_ok_and(|n| n != 0) || i32::try_from(v).is_ok_and(|n| n != 0)) { t.insert(id); } else { t.remove(&id); } while t.len() > 200 { t.pop_first(); } }
        // (sizes kept sensible: an app sending megabytes, or hundreds of buttons, can't swell the shell)
        let actions = actions_of(&actions);
        let (app_name, summary, body) = (crate::secure::cap(app_name, 80), crate::secure::cap(summary, 400), crate::secure::cap(body, 3000));
        // (its picture: the image hint, else the app's icon, else its desktop entry's)
        let hint = |k: &str| hints.get(k).and_then(|v| String::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
        // (Monolith's own are its words: looked up, whoever sent them in English)
        let own = app_name == "Monolith";
        let theirs = |t: String| if own { crate::i18n::tr(&t).to_string() } else { t };
        let actions: Vec<(String, String)> = actions.into_iter().map(|(k, l)| { let l = if own { theirs(l) } else { crate::i18n::theirs(&l) }; (k, l) }).collect();
        let icon = icon_of(vec![hint("image-path"), hint("image_path"), app_icon, hint("desktop-entry")]);
        let _ = self.tx.send(Msg::New(Note { id, app: app_name, summary: theirs(plain(&summary)), body: theirs(plain(&body)), actions, critical, quiet, icon, expires, at: std::time::SystemTime::now(), paused: None, desktop: crate::secure::cap(hint("desktop-entry"), 200), born: Instant::now() }));
        id
    }

    fn close_notification(&self, id: u32) { let _ = self.tx.send(Msg::Close(id)); }
}

pub const PATH: &str = "/org/freedesktop/Notifications";
pub const IFACE: &str = "org.freedesktop.Notifications";

/// the server, on the session bus. Its name is asked for in the queue, not given up on when
/// taken: a notification daemon that D-Bus started by itself in a moment no shell had it (mako
/// ships an activation file: an app notifying between a restart's stop and start, or before the
/// shell is up at login) is stopped and the name comes to the shell at once (see `guard`). One
/// started on purpose keeps it; the shell takes over whenever it leaves
pub fn serve(tx: Sender<Msg>) -> Option<zbus::blocking::Connection> {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};
    let server = Server { tx, next: Arc::new(AtomicU32::new(first_id())) };
    let conn = zbus::blocking::connection::Builder::session().ok()?
        .serve_at(PATH, server).ok()?
        .build().map_err(|e| eprintln!("notifications: no session bus ({e})")).ok()?;
    match conn.request_name_with_flags(IFACE, RequestNameFlags::ReplaceExisting.into()) {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        Ok(_) => eprintln!("notifications: {} has them; waiting for them", owner_name(&conn).unwrap_or_else(|| "something else".into())),
        Err(e) => { eprintln!("notifications: not taken ({e})"); return None; }
    }
    let c = conn.clone();
    let _ = std::thread::Builder::new().name("notify-guard".into()).spawn(move || guard(&c));
    Some(conn)
}

/// the name's owner while it isn't the shell: its pid, and whether D-Bus started it (activated
/// services are given DBUS_STARTER_BUS_TYPE; one started on purpose isn't)
fn other_owner(conn: &zbus::blocking::Connection) -> Option<(u32, bool)> {
    let dbus = zbus::blocking::fdo::DBusProxy::new(conn).ok()?;
    let owner = dbus.get_name_owner(IFACE.try_into().ok()?).ok()?;
    if conn.unique_name().is_some_and(|me| me.as_str() == owner.as_str()) { return None; }
    let pid = dbus.get_connection_unix_process_id(zbus::names::BusName::Unique(owner.into_inner())).ok()?;
    #[cfg(target_os = "linux")]
    let env = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    // (no /proc: ps -e shows a process's environment after its command line)
    #[cfg(not(target_os = "linux"))]
    let env: Vec<u8> = std::process::Command::new("ps").args(["-eww", "-o", "command=", "-p", &pid.to_string()]).output().map(|o| o.stdout.iter().map(|b| if *b == b' ' { 0 } else { *b }).collect()).unwrap_or_default();
    Some((pid, env.split(|b| *b == 0).any(|kv| kv.starts_with(b"DBUS_STARTER_BUS_TYPE="))))
}
/// a process's program name (/proc, else ps)
fn comm(pid: u32) -> Option<String> {
    if let Ok(c) = std::fs::read_to_string(format!("/proc/{pid}/comm")) { return Some(c.trim().to_string()); }
    let o = std::process::Command::new("ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|c| !c.is_empty())
}
fn owner_name(conn: &zbus::blocking::Connection) -> Option<String> {
    let (pid, _) = other_owner(conn)?;
    Some(comm(pid)?)
}

/// every few seconds: the name someone else's, by D-Bus's own doing, is taken back (the daemon
/// stopped; the shell, first in the queue, has it at once)
fn guard(conn: &zbus::blocking::Connection) {
    loop {
        if let Some((pid, true)) = other_owner(conn) {
            let name = comm(pid).unwrap_or_default();
            eprintln!("notifications: {} (pid {pid}) was started by D-Bus while the shell was away; stopped, the shell takes them", name.trim());
            unsafe { libc::kill(pid as i32, libc::SIGTERM); }
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

/// a closed notification said on the bus (reason: 1 expired, 2 dismissed, 3 closed by the app)
pub fn closed(conn: &zbus::blocking::Connection, id: u32, reason: u32) {
    let _ = conn.emit_signal(None::<&str>, PATH, IFACE, "NotificationClosed", &(id, reason));
}
pub fn invoked(conn: &zbus::blocking::Connection, id: u32, key: &str) {
    let _ = conn.emit_signal(None::<&str>, PATH, IFACE, "ActionInvoked", &(id, key));
}


const SUM_LINE: f32 = 17.0;
const BODY_LINE: f32 = 16.0;
/// the text column's width in a card `w` wide
fn col_w(w: f32) -> f32 { w - 2.0 * pad() - 52.0 }

/// up to `max` lines of `text` in `room`
fn wrap_n(p: &mut Painter, text: &str, px: f32, room: f32, max: usize, k: u8) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    // (a word wider than the line, a link or an app's id, broken where it fills the line: it ran
    // out past the card's edge)
    let mut words: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        let mut rest = w.to_string();
        while p.width_k(&rest, px, k) > room && rest.chars().count() > 1 {
            let mut head = String::new();
            for ch in rest.chars() { if !head.is_empty() && p.width_k(&format!("{head}{ch}"), px, k) > room { break; } head.push(ch); }
            rest = rest[head.len()..].to_string();
            words.push(head);
        }
        if !rest.is_empty() { words.push(rest); }
    }
    let mut i = 0;
    while i < words.len() {
        let next = if cur.is_empty() { words[i].clone() } else { format!("{cur} {}", words[i]) };
        if p.width_k(&next, px, k) <= room || cur.is_empty() { cur = next; i += 1; } else { lines.push(std::mem::take(&mut cur)); if lines.len() == max { break; } }
    }
    if !cur.is_empty() && lines.len() < max { lines.push(cur); }
    else if lines.len() == max && i < words.len() {
        let l = &mut lines[max - 1];
        while p.width_k(&format!("{l}…"), px, k) > room && l.chars().count() > 1 { l.pop(); }
        l.push('…');
    }
    lines
}

/// a card's height (logical px) `w` wide: its text column (or its icon) and the padding; a popup's
/// body is cut at 3 lines, the list's at 6
pub fn card_height(p: &mut Painter, n: &Note, w: f32, popup: bool) -> f32 {
    // (a name of nothing that shows: no empty line for it)
    let sum = crate::i18n::as_it_is(|| wrap_n(p, &n.summary, 13.0, col_w(w), 2, 5)).len().max(n.body.is_empty() as usize) as f32;
    let body = if n.body.is_empty() { 0.0 } else { 3.0 + crate::i18n::as_it_is(|| wrap_n(p, &n.body, 12.0, col_w(w), if popup { 3 } else { 6 }, 0)).len() as f32 * BODY_LINE };
    let acts = if n.actions.iter().any(|a| a.0 != "default") { 4.0 + 3.0 + 30.0 } else { 0.0 };
    (24.0 + 3.0 + sum * SUM_LINE + body + acts).max(40.0) + 2.0 * pad()
}

/// how tall each popup is
pub fn heights(p: &mut Painter, notes: &[Note]) -> Vec<f32> { notes.iter().map(|n| card_height(p, n, W as f32, true)).collect() }

pub fn total(h: &[f32]) -> u32 { (h.iter().sum::<f32>() + GAP * h.len().saturating_sub(1) as f32).ceil().max(1.0) as u32 }

thread_local! {
    static ICONS: std::cell::RefCell<Option<crate::icons::Icons>> = const { std::cell::RefCell::new(None) };
}

/// an app's icon by its name, `px` across
pub fn app_icon(name: &str, px: u32) -> Option<tiny_skia::Pixmap> {
    if name.is_empty() || name.starts_with('/') { return None; }
    ICONS.with(|c| { let mut c = c.borrow_mut(); if c.is_none() { *c = Some(crate::icons::Icons::new("#ffffff")); } c.as_mut()?.get(name, px).cloned() })
}

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// one card (the shell's NotificationCard) at (x, y), `w` x `ch` (logical): a popup is the
/// see-through card with a hairline, the list's sits on containerHigh; returns its boxes (logical:
/// x, y, w, h, id, what it is: its ×, a button, or (None) the card itself)
#[allow(clippy::too_many_arguments)]
pub fn draw_card(p: &mut Painter, pm: &mut PixmapMut, n: &Note, x: f32, y: f32, w: f32, ch: f32, s: f32, popup: bool, hover_close: bool)
    -> Vec<(f32, f32, f32, f32, u32, Option<Tap>)> {
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let mut boxes = Vec::new();
    if popup && BARE.with(|b| b.get()) {
        // (its shape is drawn already: the bar's, joined to it)
    } else if popup {
        // (the hairline edge, its inside cleared, then the card: one layer of see-through)
        let hair = p.colors.hair;
        // (Liquid glass: the card is a pane of it, the wallpaper behind it bent and kept dark (or
        // light) enough for its words, its colour a tint; else see-through with a hairline)
        let card = p.colors.card();
        let tint = tiny_skia::Color::from_rgba(card.red(), card.green(), card.blue(), 0.3).unwrap_or(card);
        let glass = crate::draw::look().liquid && crate::finish::glass_live() && crate::finish::glass_card(pm, x * s, y * s, w * s, ch * s, 16.0 * s, 1.0, Some(tint)).is_some();
        let (edge, lw) = match line().filter(|l| over() && !glows(*l, 1.0)) { Some((c, lw)) => (c, lw), None => (crate::draw::rim(hair, card), 1.0) };
        if !glass { Painter::outlined(pm, x * s, y * s, w * s, ch * s, 16.0 * s, card, lw * s, if n.critical { alpha(danger, 0.7) } else { edge }); }
    } else if n.critical {
        Painter::outlined(pm, x * s, y * s, w * s, ch * s, 16.0 * s, p.colors.m("surface_container_high", (26, 26, 26), 1.0), s, alpha(danger, 0.7));
    } else {
        Painter::pill(pm, x * s, y * s, w * s, ch * s, 16.0 * s, p.colors.m("surface_container_high", (26, 26, 26), 1.0));
    }
    let (bx, by) = (x + pad(), y + pad());
    // its picture: an image, the app's icon on a tile, or a bell
    Painter::pill(pm, bx * s, by * s, 40.0 * s, 40.0 * s, 14.0 * s, if n.critical { alpha(danger, 0.3) } else { control });
    let pic = (!n.icon.is_empty()).then(|| {
        let image = n.icon.starts_with('/');
        let px = ((if image { 40.0 } else { 24.0 }) * s).round() as u32;
        let got = if image { crate::wall::render(&std::path::PathBuf::from(&n.icon), px, px).and_then(|v| tiny_skia::Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(px, px)?)) }
                  else { ICONS.with(|c| { let mut c = c.borrow_mut(); if c.is_none() { *c = Some(crate::icons::Icons::new("#ffffff")); } c.as_mut()?.get(&n.icon, px).cloned() }) };
        got.map(|g| (g, image))
    }).flatten();
    match pic {
        Some((g, image)) => {
            let off = if image { 0.0 } else { 8.0 };
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if image { if let Some(m) = &mut mask { crate::draw::pill_mask(m, bx * s, by * s, 40.0 * s, 40.0 * s, 14.0 * s); } }
            pm.draw_pixmap(((bx + off) * s).round() as i32, ((by + off) * s).round() as i32, g.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), if image { mask.as_ref() } else { None });
        }
        None => {
            let g = crate::glyphs::icon(if n.critical { "priority_high" } else { "notifications" }).to_string();
            let gw = p.width_k(&g, 20.0 * s, 1);
            p.text_k(pm, &g, (bx + 20.0) * s - gw / 2.0, (by + 20.0) * s, 20.0 * s, text, 1);
        }
    }
    // the app's name and the ×
    let cx = x + pad() + 52.0;
    let cw = col_w(w);
    let app = if n.app.is_empty() { "Notification" } else { &n.app };
    // (up to the ×, cut with "…": a long one ran under it)
    // (and when it came beside it; an app silenced says so)
    let when = { let t = ago(n.at); if !popup && silenced(&n.app) { format!("{} · {t}", crate::i18n::tr("Silenced")) } else { t } };
    let when = format!(" · {when}");
    let ww = crate::i18n::as_it_is(|| p.width_k(&when, 11.0 * s, 0));
    let app = wrap_n(p, app, 11.0 * s, ((cw - if popup { 32.0 } else { 60.0 }) * s - ww).max(20.0 * s), 1, 0).into_iter().next().unwrap_or_default();
    p.text_k(pm, &app, cx * s, (by + 12.0) * s, 11.0 * s, sub, 0);
    let aw = p.width_k(&app, 11.0 * s, 0);
    crate::i18n::as_it_is(|| p.text_k(pm, &when, cx * s + aw, (by + 12.0) * s, 11.0 * s, sub, 0));
    let (xx, xy) = (cx + cw - 24.0, by);
    if hover_close { Painter::pill(pm, xx * s, xy * s, 24.0 * s, 24.0 * s, 8.0 * s, alpha(text, 0.08)); }
    let g = crate::glyphs::icon("close").to_string();
    let gw = p.width_k(&g, 16.0 * s, 1);
    p.text_k(pm, &g, (xx + 12.0) * s - gw / 2.0, (xy + 12.0) * s, 16.0 * s, sub, 1);
    // the summary, the body
    // (as the app said them: a line that was one of the shell's own words came out translated)
    let mut ty = by + 24.0 + 3.0;
    crate::i18n::as_it_is(|| {
    for line in wrap_n(p, &n.summary, 13.0 * s, cw * s, 2, 5) {
        p.text_k(pm, &line, cx * s, (ty + SUM_LINE / 2.0) * s, 13.0 * s, text, 5);
        ty += SUM_LINE;
    }
    if !n.body.is_empty() {
        ty += 3.0;
        for line in wrap_n(p, &n.body, 12.0 * s, cw * s, if popup { 3 } else { 6 }, 0) {
            p.text_k(pm, &line, cx * s, (ty + BODY_LINE / 2.0) * s, 12.0 * s, sub, 0);
            ty += BODY_LINE;
        }
    }
    });
    boxes.push((xx, xy, 24.0, 24.0, n.id, Some(Tap::Close)));
    // its buttons
    let mut ax = cx;
    let ay = ty + 3.0 + 4.0;
    // (kept in the card: too wide together, the widest share what's left and are cut with "…";
    // the last one ran out past the card's edge)
    let acts: Vec<&(String, String)> = n.actions.iter().filter(|a| a.0 != "default").take(3).collect();
    let mut widths: Vec<f32> = acts.iter().map(|a| p.width_k(&a.1, 11.0 * s, 0) / s + 24.0).collect();
    let room = (x + w - pad() - cx - 6.0 * (widths.len().max(1) - 1) as f32).max(0.0);
    if widths.iter().sum::<f32>() > room {
        let mut sorted = widths.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let (mut left, mut many, mut cap) = (room, sorted.len() as f32, room);
        for v in &sorted { let fair = left / many; if *v <= fair { left -= v; many -= 1.0; } else { cap = fair; break; } }
        for v in &mut widths { *v = v.min(cap).max(24.0); }
    }
    for ((key, label), bw) in acts.into_iter().map(|a| (&a.0, &a.1)).zip(widths) {
        let mut label = label.clone();
        if p.width_k(&label, 11.0 * s, 0) / s > bw - 24.0 {
            while label.chars().count() > 1 && p.width_k(&format!("{label}…"), 11.0 * s, 0) / s > bw - 24.0 { label.pop(); }
            label = format!("{}…", label.trim_end());
        }
        Painter::pill(pm, ax * s, ay * s, bw * s, 30.0 * s, 10.0 * s, selected);
        p.text_k(pm, &label, (ax + 12.0) * s, (ay + 15.0) * s, 11.0 * s, text, 0);
        boxes.push((ax, ay, bw, 30.0, n.id, Some(Tap::Action(key.clone()))));
        ax += bw + 6.0;
    }
    boxes.push((x, y, w, ch, n.id, None));
    boxes
}

/// the popups, newest first; returns each card's boxes (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, notes: &[Note], hs: &[f32], hover: Option<u32>)
    -> Vec<(f32, f32, f32, f32, u32, Option<Tap>)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let mut boxes = Vec::new();
    let scale = crate::draw::anim_scale();
    let (in_ms, out_ms) = (IN_MS * scale, LEAVE_MS * scale);
    MOTION.with(|m| {
        let mut m = m.borrow_mut();
        let (mo, last) = &mut *m;
        mo.retain(|id, _| notes.iter().any(|n| n.id == *id));
        // (the glide: each card eased towards its place, frame by frame)
        let dt = last.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.05);
        *last = Some(Instant::now());
        let k_glide = if scale > 0.0 { 1.0 - (-dt / (0.075 * scale)).exp() } else { 1.0 };
        let mut y = gap();
        let mut moving = false;
        let (join, line) = (joined(), line());
        MOUTH.with(|m| m.set(None));
        // (the joined card's bottom edge now: how far it's out of the bar, for the ears)
        let mut lead_out: Option<(f32, f32)> = None;
        for (i, (n, ch)) in notes.iter().zip(hs).enumerate() {
            let mut lead = join.is_some() && i == 0;
            let e = mo.entry(n.id).or_insert(Motion { born: Instant::now(), y, gone: None, held: false });
            e.y += (y - e.y) * k_glide;
            if (y - e.y).abs() < 0.3 { e.y = y; } else { moving = true; }
            // (with a line round it: one gliding up into the place is a card of its own until it's there)
            if (line.is_some() || over()) && e.y >= join.map_or(0.0, |j| j.1).max(4.0) { lead = false; }
            if e.gone.is_some() || e.born.elapsed().as_secs_f32() * 1000.0 < in_ms { moving = true; }
            // arriving: down from above, a little past and back, fading in
            let t = if in_ms > 0.0 { (e.born.elapsed().as_secs_f32() * 1000.0 / in_ms).clamp(0.0, 1.0) } else { 1.0 };
            let drop = out_back(t);
            let dy = -(1.0 - drop) * crate::draw::travel(ch * 0.6 + 24.0);
            // leaving: off towards the screen's edge (the right), fading
            let away = e.gone.map_or(0.0, |g| if out_ms > 0.0 { (g.elapsed().as_secs_f32() * 1000.0 / out_ms).clamp(0.0, 1.0) } else { 1.0 });
            let away = away * away * away;
            // (off the side they're at; in the middle of the screen: up a little, and gone)
            let side = side() as f32;
            let dx = x0() + away * W as f32 * 0.5 * side;
            let a = (drop * 1.6).clamp(0.0, 1.0) * (1.0 - away);
            let (mut cy, cw, chh) = (HEAD + e.y + dy - if side == 0.0 { away * 22.0 } else { 0.0 }, W as f32, *ch);
            let (mut dx, mut a) = (dx, a);
            if lead {
                // (joined to the bar: straight down out of it, slowing to a stop, and back up into
                // it when it goes; solid all the way, the bar's edge hides what's still inside)
                let t = if in_ms > 0.0 { (e.born.elapsed().as_secs_f32() * 1000.0 / in_ms).clamp(0.0, 1.0) } else { 1.0 };
                let out = 1.0 - (1.0 - t).powi(3);
                let back = e.gone.map_or(0.0, |g| if out_ms > 0.0 { (g.elapsed().as_secs_f32() * 1000.0 / out_ms).clamp(0.0, 1.0) } else { 1.0 });
                let back = back * back;
                cy = HEAD + e.y - (1.0 - out) * (chh + 2.0) - back * (chh + 2.0);
                dx = x0();
                a = 1.0;
                if !e.held { lead_out = Some((cy, cy + chh)); }
            }
            if std::env::var_os("MONOLITH_NOTE_DEBUG").is_some() { eprintln!("note {} y {:.1} (to {:.1}) dy {:.1} dx {:.1} a {:.2} drop {:.2} away {:.2}", n.id, e.y, y, dy, dx, a, drop, away); }
            // (drawn on its own, then laid on at its place, as faint as it is)
            let (lw, lh) = ((cw * s).ceil() as u32, (chh * s).ceil() as u32 + 2);
            if e.held { y += ch + GAP; continue; }
            if let Some(mut layer) = tiny_skia::Pixmap::new(lw.max(1), lh.max(1)) {
                if let (true, Some((col, _))) = (lead, join) {
                    let r = 16.0 * s;
                    // (the bar's glass goes on in it, curves and all, one piece with the bar's: it was a
                    // see-through card, and the bar's end showed as a line across it)
                    if crate::draw::look().liquid && col.alpha() < 0.995 {
                        let (x, depth, r, e, q) = out_now(cw, chh, cy, join.map_or(0.0, |j| j.1), s);
                        let (x1, top) = (x + (cw * s).round(), (HEAD * s).round());
                        if depth >= 1.0 {
                            use crate::finish::Flat;
                            let was = crate::finish::glass_canvas_now();
                            crate::finish::glass_canvas(pm.width(), pm.height());
                            let mut parts = vec![Flat::Hang(x, top, x1 - x, depth, r.min(depth))];
                            if e * q >= 1.0 { parts.push(Flat::Cut(x - e, top, e, e * q, 3)); parts.push(Flat::Cut(x1, top, e, e * q, 4)); }
                            crate::finish::flat(&mut pm, &parts, 1.0);
                            crate::finish::glass_canvas_back(was);
                        }
                    }
                    if line.is_some() {
                        // (as far out as it is, its corners flat while there's no room for them)
                        let (x, depth, r, _, q) = out_now(cw, chh, cy, join.map_or(0.0, |j| j.1), s);
                        fill_out(&mut pm, (HEAD * s).round(), x, x + (cw * s).round(), depth, r, q, col);
                    } else { joined_body(&mut layer.as_mut(), 0.0, 0.0, cw * s, chh * s, r, col); }
                    BARE.with(|b| b.set(true));
                }
                let real_from = crate::finish::real_mark();
                let mut b = { let _g = crate::finish::glass_sub(dx, cy, (lw.max(1), lh.max(1))); draw_card(p, &mut layer.as_mut(), n, 0.0, 0.0, cw, chh, s, true, hover == Some(n.id)) };
                BARE.with(|b| b.set(false));
                // (each style's own way in and out, Material's the drop above; see style_motion)
                let styled = if lead || crate::draw::reduced_motion() { None } else {
                    let t_in = if in_ms > 0.0 { (e.born.elapsed().as_secs_f32() * 1000.0 / in_ms).clamp(0.0, 1.0) } else { 1.0 };
                    let away = e.gone.map_or(0.0, |g| if out_ms > 0.0 { (g.elapsed().as_secs_f32() * 1000.0 / out_ms).clamp(0.0, 1.0) } else { 1.0 });
                    style_motion(crate::draw::look().fx, t_in, away, x0(), HEAD + e.y, cw, chh, s, side)
                };
                let aero = styled.is_some();
                let (tf, a) = styled.unwrap_or((tiny_skia::Transform::from_translate((dx * s).round(), (cy * s).round()), a));
                // (Bedrock's glass behind it: where the card is laid, as faint as it is)
                crate::finish::real_laid(real_from, (dx, cy), (tf.sx, tf.sy), (tf.tx / s, tf.ty / s), a);
                let paint = tiny_skia::PixmapPaint { opacity: a, quality: if aero { tiny_skia::FilterQuality::Bilinear } else { tiny_skia::FilterQuality::Nearest }, ..Default::default() };
                pm.draw_pixmap(0, 0, layer.as_ref(), &paint, tf, None);
                if e.gone.is_none() { for bx in &mut b { bx.0 += dx; bx.1 += cy; } boxes.extend(b); }
            }
            y += ch + GAP;
        }
        if let Some((col, ear)) = join {
            // (over the bar's edge: nothing; the bar is there, a card still inside it hidden)
            let cut = ((HEAD * s).round() as usize).min(h as usize) * w as usize * 4;
            pm.data_mut()[..cut].fill(0);
            // (and the ears, as far as the card is out)
            if let (Some((top_y, bottom)), Some((lc, lw))) = (lead_out, line) {
                let (x, depth, r, e, q) = out_now(W as f32, bottom - top_y, top_y, ear, s);
                let (x1, top) = (x + (W as f32 * s).round(), (HEAD * s).round());
                if depth > 0.0 {
                    crate::island::ear_oval_px(&mut pm, x - e, top, e, e * q, false, true, col);
                    crate::island::ear_oval_px(&mut pm, x1, top, e, e * q, true, true, col);
                    draw_line(&mut pm, (x, x1), top, depth, r, (e, e), q, (lc, lw * s), s, col);
                    MOUTH.with(|m| m.set(Some(((x - e) / s, (x1 + e) / s))));
                }
            } else if let Some((top_y, bottom)) = lead_out {
                // (a card gliding up into the joined place grows them as it reaches the bar)
                let e = ear.min(bottom - HEAD).min(ear - (top_y - HEAD)).max(0.0) * s;
                let (xl, xr, top) = (x0() * s, (x0() + W as f32) * s, (HEAD * s).round());
                crate::island::ear_px(&mut pm, xl - e, top, e, false, true, col);
                crate::island::ear_px(&mut pm, xr, top, e, true, true, col);
                // (with no line the bar opens there all the same: its glass's edge, its shadow)
                if bottom - HEAD > 0.0 { MOUTH.with(|m| m.set(Some(((xl - e) / s, (xr + e) / s)))); }
            }
        }
        MOVING.with(|c| c.set(moving));
    });
    boxes
}

/// a joined card with the bar's line round it, its top at `cy` (logical): its left side, how far
/// it's out of the bar, its corners, its curves (px), and how flat both are while it isn't out far
fn out_now(w: f32, h: f32, cy: f32, ear: f32, s: f32) -> (f32, f32, f32, f32, f32) {
    let depth = ((cy + h) * s).round() - (HEAD * s).round();
    let (r, e) = (corner(w, h) * s, (ear - (cy - HEAD).max(0.0)).max(0.0) * s);
    let q = if r + e > depth && r + e > 0.0 { (depth / (r + e)).max(0.0) } else { 1.0 };
    ((x0() * s).round(), depth.max(0.0), r, e, q)
}

/// how much of its time a popup has left, as a line round its icon that runs out (Notifications →
/// Time left). Laid over the picture by itself, many times a second; returns where (logical)
pub fn rings(p: &mut Painter, pm: &mut PixmapMut, notes: &[Note], s: f32) -> Vec<(f32, f32, f32, f32)> {
    if crate::settings::get("notifications.ring").as_bool() == Some(false) { return Vec::new(); }
    let in_ms = IN_MS * crate::draw::anim_scale();
    let mut out = Vec::new();
    MOTION.with(|m| for n in notes {
        let (Some(f), Some(e)) = (n.left(), m.borrow().0.get(&n.id).map(|e| (e.y, e.born, e.gone.is_some() || e.held))) else { continue };
        let age = e.1.elapsed().as_secs_f32() * 1000.0 - in_ms;
        if e.2 || age < 0.0 { continue; }
        // (it comes up softly once the card stands)
        let a = if in_ms > 0.0 { (age / 220.0).clamp(0.0, 1.0) } else { 1.0 };
        let (x, y) = (x0() + pad() - 3.5, HEAD + e.0 + pad() - 3.5);
        ring(p, pm, x, y, 47.0, f, a, s);
        out.push((x - 2.0, y - 2.0, 51.0, 51.0));
    });
    out
}
/// a line round the icon's tile, `d` across, `f` of the way round from the top's middle
fn ring(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, d: f32, f: f32, a: f32, s: f32) {
    let l = crate::draw::look();
    let r = (crate::draw::corner_now(14.0 * s, 40.0 * s, 40.0 * s) + if l.square { 0.0 } else { 3.5 * s }).min(d * s / 2.0);
    let (x0, y0, x1, y1) = (x * s, y * s, (x + d) * s, (y + d) * s);
    let mid = (x0 + x1) / 2.0;
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(mid, y0);
    // (its corners as the tile's: round, or cut)
    let k = if l.chamfer { 1.0 } else { 0.4477 };
    let mut long = 0.0;
    let mut at = (mid, y0);
    for (ax, ay, cx, cy, bx, by) in [(x1 - r, y0, x1, y0, x1, y0 + r), (x1, y1 - r, x1, y1, x1 - r, y1), (x0 + r, y1, x0, y1, x0, y1 - r), (x0, y0 + r, x0, y0, x0 + r, y0)] {
        b.line_to(ax, ay);
        long += (ax - at.0).abs() + (ay - at.1).abs();
        if r > 0.1 {
            if l.chamfer { b.line_to(bx, by); long += r * std::f32::consts::SQRT_2; }
            else { b.cubic_to(cx + (ax - cx) * k, cy + (ay - cy) * k, cx + (bx - cx) * k, cy + (by - cy) * k, bx, by); long += r * std::f32::consts::FRAC_PI_2; }
        }
        at = (bx, by);
    }
    b.close();
    long += (mid - at.0).abs();
    let Some(path) = b.finish() else { return };
    let mut q = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    let mut st = tiny_skia::Stroke { width: 2.0 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
    q.set_color(alpha(p.colors.text, 0.12 * a));
    pm.stroke_path(&path, &q, &st, tiny_skia::Transform::identity(), None);
    if f <= 0.004 { return; }
    q.set_color(alpha(p.colors.accent, a));
    if f < 0.999 { st.dash = tiny_skia::StrokeDash::new(vec![long * f, long * 2.0], 0.0); }
    pm.stroke_path(&path, &q, &st, tiny_skia::Transform::identity(), None);
}

/// any card still moving (arriving, leaving or gliding): the next frame wanted
pub fn arriving(notes: &[Note]) -> bool {
    MOVING.with(|c| c.get()) || MOTION.with(|m| { let m = m.borrow(); notes.iter().any(|n| !m.0.contains_key(&n.id)) })
}

/// the cards' frosted area: each card's rounded shape
pub fn blur_rects(hs: &[f32]) -> Vec<(i32, i32, i32, i32)> {
    let mut out = Vec::new();
    let mut y = gap();
    for h in hs {
        for (x, ry, w, rh) in crate::hub::blur_rects(W as i32, *h as i32, corner(W as f32, *h as f32).round() as i32) { out.push((x + x0() as i32, ry + y as i32, w, rh)); }
        y += h + GAP;
    }
    out
}

/// a rounded box cleared to nothing (an edge's inside, before the fill over it)
pub fn clear_inside(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    crate::draw::Painter::clear_box(pm, x, y, w, h, r);
}

#[cfg(test)]
mod tests {
    /// the bar's line goes round a card joined to it: not across its top, down its sides, along its
    /// bottom, and nothing of it past the two curves (there it's the bar's own)
    #[test]
    fn the_bars_line_goes_round_a_joined_card() {
        let (fill, white) = (tiny_skia::Color::from_rgba8(20, 20, 20, 255), tiny_skia::Color::WHITE);
        let mut pm = tiny_skia::Pixmap::new(300, 160).unwrap();
        super::fill_out(&mut pm.as_mut(), 40.0, 60.0, 240.0, 80.0, 16.0, 1.0, fill);
        super::draw_line(&mut pm.as_mut(), (60.0, 240.0), 40.0, 80.0, 16.0, (12.0, 12.0), 1.0, (white, 2.0), 1.0, fill);
        let at = |x: u32, y: u32| { let p = pm.pixel(x, y).unwrap(); (p.red(), p.alpha()) };
        assert_eq!((at(150, 38), at(150, 39)), ((20, 255), (20, 255)), "the bar's line is covered over it");
        assert_eq!((at(60, 80), at(61, 80), at(239, 80)), ((255, 255), (255, 255), (255, 255)), "its sides");
        assert_eq!((at(150, 119), at(150, 100)), ((255, 255), (20, 255)), "its bottom, and only its edge");
        assert_eq!((at(20, 39), at(280, 39), at(150, 130)), ((0, 0), (0, 0), (0, 0)), "nothing elsewhere");
        // (a see-through bar's isn't covered: the bar leaves it out itself)
        let mut pm = tiny_skia::Pixmap::new(300, 160).unwrap();
        super::draw_line(&mut pm.as_mut(), (60.0, 240.0), 40.0, 80.0, 16.0, (12.0, 12.0), 1.0, (white, 2.0), 1.0, tiny_skia::Color::from_rgba8(20, 20, 20, 120));
        assert_eq!(pm.pixel(150, 39).unwrap().alpha(), 0);
    }

    /// presenting: nothing a message says is on its card, nor a picture of it
    #[test]
    fn a_presented_card_says_only_the_app() {
        let n = super::Note { id: 4, app: "Chat".into(), summary: "Sam".into(), body: "the secret".into(), actions: vec![("default".into(), "Open".into()), ("r".into(), "Reply to Sam".into())], critical: true, quiet: false, icon: "/run/user/1000/photo.png".into(), expires: None, at: std::time::SystemTime::now(), paused: None, desktop: String::new(), born: std::time::Instant::now() };
        let p = n.kept_private();
        assert_eq!((p.id, p.critical, p.summary.as_str(), p.icon.as_str(), p.actions.len()), (4, true, "New notification", "", 1));
        assert!(p.app == "Chat" && !format!("{} {} {:?}", p.summary, p.body, p.actions).contains("Sam") && !p.body.contains("secret"));
    }

    /// its time stands still while the pointer's on it, and goes on from there
    #[test]
    fn a_popups_time_can_be_held() {
        let mut n = note(1, &[]);
        assert_eq!(n.left(), None);
        n.expires = Some(n.born + std::time::Duration::from_secs(100));
        let was = n.left().unwrap();
        assert!(was > 0.98);
        n.pause(true); n.pause(true);
        let held = n.left().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert_eq!(n.left().unwrap(), held);
        let e = n.expires.unwrap();
        n.pause(false);
        assert!(n.paused.is_none() && n.expires.unwrap() >= e + std::time::Duration::from_millis(60) && (n.left().unwrap() - held).abs() < 0.001);
    }
    #[test]
    fn how_long_ago_in_a_word() {
        let t = |s: u64| super::ago(std::time::SystemTime::now() - std::time::Duration::from_secs(s));
        assert_eq!((t(5), t(130), t(3700), t(200_000)), ("now".into(), "2 min".into(), "1 h".into(), "2 d".into()));
        // (the clock set back meanwhile)
        assert_eq!(super::ago(std::time::SystemTime::now() + std::time::Duration::from_secs(500)), "now");
    }

    fn note(id: u32, actions: &[(&str, &str)]) -> super::Note {
        super::Note { id, app: "App".into(), summary: "S".into(), body: "B".into(), actions: actions.iter().map(|a| (a.0.to_string(), a.1.to_string())).collect(), critical: false, quiet: false, icon: String::new(), expires: None, at: std::time::SystemTime::now(), paused: None, desktop: String::new(), born: std::time::Instant::now() }
    }

    /// (#998)
    #[test]
    fn a_less_than_sign_keeps_the_rest_of_the_text() {
        use super::plain;
        assert_eq!(plain("Battery < 10% remaining"), "Battery < 10% remaining");
        assert_eq!(plain("2 > 1 and a<b then c>d"), "2 > 1 and a<b then c>d");
        assert_eq!(plain("From Sam <sam@example.org>: hi"), "From Sam <sam@example.org>: hi");
        assert_eq!(plain("x <b"), "x <b");
    }

    /// (#998)
    #[test]
    fn known_whole_tags_are_taken_out_and_escapes_read_once() {
        use super::plain;
        assert_eq!(plain("<b>Bold</b> and <i>slanted</i> <u>under</u>"), "Bold and slanted under");
        assert_eq!(plain("See <a href=\"https://example.org/?a=1&amp;b=2\">the page</a>"), "See the page");
        assert_eq!(plain("a<img src=\"x.png\" alt=\"pic\"/>b<BR/>c<br>d"), "ab\nc\nd");
        assert_eq!(plain("Tom &amp; Jerry &lt;b&gt; &quot;hi&quot; &apos;x&apos; &#39;y&#x27;"), "Tom & Jerry <b> \"hi\" 'x' 'y'");
        // (read once: an escaped escape stays one, and is no tag afterwards)
        assert_eq!(plain("&amp;lt;b&amp;gt;"), "&lt;b&gt;");
        assert_eq!(plain("&lt;b&gt;x&lt;/b&gt;"), "<b>x</b>");
        assert_eq!(plain("AT&T & more &unknown; &#0; &#xZZ;"), "AT&T & more &unknown; &#0; &#xZZ;");
        assert_eq!(plain("naïve <b>café</b> ≤ 3"), "naïve café ≤ 3");
    }

    /// (#999)
    #[test]
    fn an_app_button_called_close_is_the_apps_not_the_shells() {
        use super::{key_said, Tap};
        assert_eq!(key_said(Some(&Tap::Action("close".into())), true), Some("close".to_string()));
        assert_eq!(key_said(Some(&Tap::Close), true), None);
        assert_eq!(key_said(None, true), Some("default".to_string()));
        assert_eq!(key_said(None, false), None);
        // (and as the card is drawn: the × is one kind of box, the app's "close" another)
        let n = note(7, &[("close", "Close"), ("default", "Open")]);
        let mut p = crate::draw::Painter::new();
        let mut pm = tiny_skia::Pixmap::new(super::W, 200).unwrap();
        let boxes = super::draw_card(&mut p, &mut pm.as_mut(), &n, 0.0, 0.0, super::W as f32, 200.0, 1.0, false, false);
        let kinds: Vec<Option<Tap>> = boxes.into_iter().map(|b| b.5).collect();
        assert_eq!(kinds, vec![Some(Tap::Close), Some(Tap::Action("close".into())), None]);
    }

    /// (#1000)
    #[test]
    fn a_long_action_key_is_kept_whole_or_left_out() {
        let long = "open-conversation-".repeat(6);
        let (a, b) = (format!("{long}a"), format!("{long}b"));
        let (huge, label) = ("k".repeat(5000), "L".repeat(100));
        let raw: Vec<String> = [a.as_str(), "First", b.as_str(), "Second", huge.as_str(), "Too long", "ok", label.as_str(), "odd"].iter().map(|s| s.to_string()).collect();
        let got = super::actions_of(&raw);
        assert_eq!(got.len(), 3);
        assert_eq!((got[0].0.as_str(), got[1].0.as_str(), got[2].0.as_str()), (a.as_str(), b.as_str(), "ok"));
        assert_ne!(got[0].0, got[1].0);
        // (the label is still cut)
        assert_eq!(got[2].1.chars().count(), 65);
        let many: Vec<String> = (0..40).map(|i| i.to_string()).collect();
        assert_eq!(super::actions_of(&many).len(), 8);
    }

    /// (#1002)
    #[test]
    fn a_withdrawn_notification_keeps_its_words_and_loses_its_buttons() {
        let mut list = vec![note(1, &[("default", "Open"), ("reply", "Reply")]), note(2, &[("yes", "Yes")])];
        assert!(super::withdraw(&mut list, 1));
        assert!(list[0].actions.is_empty() && list[0].summary == "S" && list[1].actions.len() == 1);
        assert!(!super::withdraw(&mut list, 1) && !super::withdraw(&mut list, 9));
    }

    /// (#1003)
    #[test]
    fn a_button_in_the_list_is_still_waited_for() {
        let l = [note(9_000_001, &[("go", "Go back")]), note(9_000_002, &[]), note(9_000_003, &[("x", "X")])];
        super::TIMED.lock().unwrap().insert(9_000_003);
        assert_eq!([1, 2, 3, 4].map(|i| super::waits_on(&l, 9_000_000 + i)), [true, false, false, false]);
    }
    #[test]
    fn an_icon_address_with_a_space_is_found_and_a_missing_one_falls_back() {
        let dir = std::env::temp_dir().join(format!("monolith-note-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (spaced, odd) = (dir.join("Album Art.png"), dir.join("a%20b.png"));
        std::fs::write(&spaced, b"png").unwrap();
        std::fs::write(&odd, b"png").unwrap();
        let d = dir.to_str().unwrap();
        let s = |v: &[String]| super::icon_of(v.to_vec());
        assert_eq!(s(&[format!("file://{d}/Album%20Art.png"), "player".into()]), spaced.to_str().unwrap());
        assert_eq!(s(&[format!("file://localhost{d}/Album%20Art.png")]), spaced.to_str().unwrap());
        // (a file really called that, its address not written as one)
        assert_eq!(s(&[format!("file://{d}/a%2520b.png")]), odd.to_str().unwrap());
        assert_eq!(s(&[format!("{d}/a%20b.png")]), odd.to_str().unwrap());
        // (not there, or not a picture to read: the next one)
        assert_eq!(s(&[format!("file://{d}/Gone%20Art.png"), String::new(), "player".into()]), "player");
        assert_eq!(s(&["/dev/zero".into(), "player".into()]), "player");
        assert_eq!(s(&[format!("{d}/none.png")]), "");
        assert_eq!(s(&[String::new(), "firefox".into()]), "firefox");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
