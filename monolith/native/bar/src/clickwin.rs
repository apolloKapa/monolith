//! Chisel, the autoclicker: its window (`monolith clicker`; clicker.rs clicks): a panel drawn as the
//! rest of the shell is, in whatever style, colours and roundness are set, that floats over
//! everything. From top to bottom: the time between two clicks in four boxes, the button and how
//! often it clicks, where it clicks, Start and Stop, and its key. It has the keyboard only while a
//! number is typed or its key is being set. Held by anything that isn't a control it moves. While it
//! clicks only its Stop button takes the mouse: the clicks go through the rest of it to what's under
//! it. Started from here, clicking where the pointer is, it counts down first; the key (`monolith
//! clicker toggle`) starts and stops it with the window shut too. A place to click is picked on the
//! screen itself (clickpick.rs). With a taskbar or a dock there it's on it as an app is, and can be
//! minimised to it.
//!
//! Its key can be a single one (Z), which other shortcuts can't: the desktop takes it from every app,
//! so it's one only while Chisel is open, minimised or clicking (`clicker.key`; clk_alone_sync).

use super::*;
use crate::clicker::{self, Conf, Kind, Msg, Pace, Why};
use crate::draw::{Motion, Painter, OUT_CUBIC};
use crate::stir;
use smithay_client_toolkit::seat::pointer::PointerEventKind as P;
use std::sync::atomic::Ordering;
use tiny_skia::{Color, PixmapMut};

/// its name on the taskbar: the launcher's entry's (install/modules/deploy.sh)
pub const ID: &str = "monolith-clicker";
pub const W: u32 = 580;
pub const H: u32 = 504;
const PAD: f32 = 16.0;
/// a box's own room at its sides; how high a number's box, a list's button is
const IN: f32 = 14.0;
const FH: f32 = 34.0;
/// the headings' middles, and the boxes under them (top, height)
const A: (f32, f32, f32) = (74.0, 88.0, 58.0);
const B: (f32, f32, f32) = (164.0, 178.0, 96.0);
const C: (f32, f32, f32) = (292.0, 306.0, 58.0);
const GO: (f32, f32) = (378.0, 48.0);
const KEYS: (f32, f32) = (438.0, 48.0);

/// a number that can be typed
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field { Hours, Mins, Secs, Ms, Times, X, Y }
const FIELDS: [Field; 7] = [Field::Hours, Field::Mins, Field::Secs, Field::Ms, Field::Times, Field::X, Field::Y];
impl Field {
    fn digits(self) -> usize { match self { Field::Hours | Field::Mins | Field::Secs => 2, Field::Ms => 3, Field::Times => 6, _ => 5 } }
    /// what it says now
    fn of(self, c: &Conf) -> u64 {
        let p = c.parts();
        match self { Field::Hours => p[0], Field::Mins => p[1], Field::Secs => p[2], Field::Ms => p[3], Field::Times => c.times, Field::X => c.at.0.max(0) as u64, Field::Y => c.at.1.max(0) as u64 }
    }
}

/// a list that drops down
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drop { Button, Each, Delay }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit { Close, Mini, Start, Stop, Num(Field), Uneven, Open(Drop), Button(u32), Each(Kind), Delay(u32), Until, Here, There, Pick, Keys, Shut }

/// what it last did, for the line under its name
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Note { #[default] None, Stopped(u64), Done(u64), Failed(Why), KeyTaken, NeedsKey, NoScreen, /** a single key was set: when it works */ Alone }

/// the key that starts and stops it: not looked up yet, none, or its name and how it's written
#[derive(Clone, Debug, PartialEq, Default)]
pub enum KeyIs { #[default] Unknown, None, Some(String, String) }
static KEY_IS: std::sync::Mutex<KeyIs> = std::sync::Mutex::new(KeyIs::Unknown);
/// setting the key: what came of it (Err: why not, in words), until it's looked at
static KEY_SET: std::sync::Mutex<Option<Result<(), String>>> = std::sync::Mutex::new(None);
/// its single key should be a shortcut now; and one change of the shortcuts at a time
static ALONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static KEYS_AT: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Win {
    layer: shadow::Placed, shadow: Option<shadow::Shadow>, blur: BarBlur, out: wl_output::WlOutput, pool: Option<SlotPool>, scale: i32, configured: bool,
    /// since when it's there (its first drawing), or on its way out
    opened: Option<Instant>, closing: bool, at: (i32, i32), screen: (i32, i32),
    hits: Vec<(f32, f32, f32, f32, Hit)>, hover: Option<Hit>, mo: Motion,
    /// held by anything that isn't a control, and moved
    held: bool, moved: (f64, f64),
    /// only the button takes the mouse (it's clicking)
    narrow: bool,
    /// the number being typed (None typed yet: the old one's still there, the first digit replaces it)
    typing: Option<(Field, Option<String>)>, open: Option<Drop>,
    /// waiting for its key
    keying: bool,
    /// as it was last drawn, what it showed then, and the picture it's fading from
    last: Vec<u8>, said: String, from: Option<(Vec<u8>, Instant)>,
}

impl Win {
    /// how far along its way in or out it is by the clock, how much of it is there, how solid that is.
    /// As the menus come and go (Settings → Menus → How menus open; a style with its own way has
    /// that), but evenly: the menus' own curve is nearly there in the first instant, and a window
    /// this size only seemed to appear
    fn way(&self, anim: draw::Anim) -> (f32, f32, f32) {
        let (i, o) = draw::menu_timing();
        let ms = if self.closing { o } else { i };
        let t = match self.opened { Some(at) if ms > 0.0 => (at.elapsed().as_secs_f32() * 1000.0 / ms).min(1.0), Some(_) => 1.0, None => 0.0 };
        let fx = matches!(anim, draw::Anim::Fx(_));
        // (a pop eases itself)
        if self.closing { (t, if t >= 1.0 { 0.0 } else { 1.0 - t * t * (3.0 - 2.0 * t) }, if fx { -t.max(0.0001) } else { 1.0 - t * t }) }
        else { (t, if t >= 1.0 { 1.0 } else if anim == draw::Anim::Pop { t } else { draw::curve(OUT_CUBIC, t) }, if fx { t } else { 1.0 - (1.0 - t).powi(3) }) }
    }
}

/// how it opens: as the menus do; where they only zoom a little, it pops
fn way_in() -> draw::Anim { match draw::menu_anim() { draw::Anim::Zoom => draw::Anim::Pop, a => a } }

#[derive(Default)]
pub struct Clicker { win: Option<Win>, /** minimised to the taskbar */ mini: bool, run: Option<clicker::Run>, conf: Conf, note: Note, /** why the key wasn't taken */ why: String, pub pick: Vec<crate::clickpick::Pick> }

/// what the window shows
pub struct View<'a> { pub conf: &'a Conf, /** there's a taskbar to go to */ pub mini: bool, pub state: u8, pub left: u32, pub count: u64, pub note: Note, pub why: &'a str, pub key: &'a KeyIs, pub hover: Option<Hit>, pub way: u8, pub typing: Option<(Field, &'a str)>, pub fresh: bool, pub open: Option<Drop>, pub keying: bool }

fn num(n: f64) -> String { if (n - n.round()).abs() < 0.05 { format!("{}", n.round() as i64) } else { format!("{n:.1}") } }
/// "10 a second", "every 2 s"
pub fn pace_words(every: f64) -> String {
    match clicker::pace(every) {
        Pace::ASecond(n) => i18n::trf("{} a second", &[&num(n)]),
        Pace::Secs(n) => i18n::trf("every {} s", &[&num(n)]),
        Pace::Mins(n) if n == 1.0 => i18n::tr("every minute").to_string(),
        Pace::Mins(n) => i18n::trf("every {} min", &[&num(n)]),
        Pace::Hours(n) => i18n::trf("every {} h", &[&num(n)]),
    }
}
fn clicks_words(n: u64) -> String { if n == 1 { i18n::tr("1 click").to_string() } else { i18n::trf("{} clicks", &[&n]) } }
fn button_word(b: u32) -> &'static str { match b { 0x111 => "Right", 0x112 => "Middle", _ => "Left" } }
fn each_word(k: Kind) -> &'static str { match k { Kind::Double => "Double", Kind::Hold => "Hold", Kind::Single => "Click" } }

/// Start's box and Stop's (logical), the same whatever they say
fn go_box(stop: bool) -> (f32, f32, f32, f32) { let w = (W as f32 - 2.0 * PAD - 12.0) / 2.0; (if stop { PAD + w + 12.0 } else { PAD }, GO.0, w, GO.1) }

struct Whole { x: f32, y: f32, w: f32, h: f32 }
/// drawn; where its parts are
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, v: &View, mo: &mut Motion) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    mo.begin();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    pm.fill(Color::TRANSPARENT);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent, frame, hair) = (c.text, c.accent, c.frame(), c.hair);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let ink = c.m("on_primary", (0, 0, 0), 1.0);
    let (bad, on_bad) = (c.m("error", (242, 184, 181), 1.0), c.m("on_error", (96, 20, 16), 1.0));
    // (the boxes and what's in them: the panel's own colour, a little and a little more towards its text)
    // (glass has next to no colour of its own: there it's a thin coat of the text's)
    let coat = |k: f32| if frame.alpha() < 0.35 { let mut x = text; x.set_alpha(text.alpha() * k); x } else { draw::lerp(frame, text, k) };
    let (card, field) = (coat(0.055), coat(0.15));
    let r = draw::theme_corner(80.0, 12.0);
    let (ow, oc) = draw::outline(text, accent);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, wl, hl, r, frame, ow.max(1.0), draw::rim(if ow > 0.0 { oc } else { hair }, frame), s);
    crate::finish::panel(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s);
    // (how much further in what's by a corner sits: as far as Roundness cuts in)
    let e = (draw::pad_in(r, wl, hl, 14.0) - 14.0).max(0.0).min(20.0);
    let going = v.state != 0;
    let fade = |col: Color, a: f32| { let mut x = col; x.set_alpha(x.alpha() * a); x };
    let soft = |h: f32| draw::theme_corner(h, 0.0).min(12.0);
    // (what's pressed gives a little: x, y, width and height as they're drawn)
    let give = |h: Hit, b: (f32, f32, f32, f32)| { let g = if v.hover == Some(h) { stir::give() } else { 1.0 }; (b.0 + b.2 * (1.0 - g) / 2.0, b.1 + b.3 * (1.0 - g) / 2.0, b.2 * g, b.3 * g) };
    let hov = |mo: &mut Motion, h: Hit, i: usize| mo.to(draw::mid("clk", i), (v.hover == Some(h)) as u8 as f32, 150.0, OUT_CUBIC);
    // (words no wider than `room`: a little smaller before they're cut)
    let words = |p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, y: f32, px: f32, k: u8, room: f32, align: f32, col: Color| -> f32 {
        let mut px = px;
        while px > 10.0 && p.width_k(t, px * s, k) > room * s { px -= 0.5; }
        let t = p.fit(t, px * s, k, room.max(1.0) * s);
        let tw = p.width_k(&t, px * s, k) / s;
        p.text_k(pm, &t, (x - tw * align) * s, y * s, px * s, col, k);
        tw
    };

    // its name in the middle, what it's doing or last did under it, and the way out
    // (its logo before it)
    let (nw, lp) = (p.width_k("Chisel", 16.0 * s, 5) / s, 28.0);
    let nx = (wl - nw - lp - 6.0) / 2.0;
    if let Some(pic) = crate::pages::logo_pic("chisel", (lp * s).round() as u32) { draw::blit_over(&mut pm, &pic.as_ref(), (nx * s).round() as i32, ((23.0 + e * 0.2 - lp / 2.0) * s).round() as i32, None); }
    words(p, &mut pm, "Chisel", nx + lp + 6.0, 23.0 + e * 0.2, 16.0, 5, wl - 140.0, 0.0, text);
    let spot = |t: &str| i18n::trf(t, &[&v.conf.at.0, &v.conf.at.1]);
    let (line, tone) = match (v.state, v.note) {
        (1, _) if v.conf.fixed => (i18n::trf("Starts in {}", &[&v.left]), text),
        (1, _) => (i18n::trf("Starts in {}: point where it should click", &[&v.left]), text),
        (2, _) if v.conf.kind == Kind::Hold => (i18n::tr("Holding the button down").to_string(), text),
        (2, _) => (clicks_words(v.count), text),
        (_, Note::Failed(Why::NoWay)) | (0, Note::None) if v.way == 3 => (i18n::tr("This desktop doesn't let programs click").to_string(), bad),
        (_, Note::Failed(Why::NoAim)) => (i18n::tr("The pointer can't be put at a place here: use the current location").to_string(), bad),
        (_, Note::Failed(_)) => (i18n::tr("The clicks stopped going out").to_string(), bad),
        (_, Note::KeyTaken) => (v.why.to_string(), bad),
        (_, Note::NeedsKey) => (i18n::tr("Set a hotkey first: it's how you stop it once the pointer is held there").to_string(), bad),
        (_, Note::Alone) => (match v.key { KeyIs::Some(k, _) => i18n::trf("{} starts and stops it while Chisel is open. Other apps don't get that key then", &[k]), _ => String::new() }, sub),
        (_, Note::NoScreen) => (i18n::tr("That screen isn't there: pick the location again").to_string(), bad),
        (_, Note::Stopped(n)) => (i18n::trf("Stopped after {}", &[&clicks_words(n)]), sub),
        (_, Note::Done(n)) => (i18n::trf("Done: {}", &[&clicks_words(n)]), sub),
        _ if v.conf.fixed => (spot("Clicks at {}, {}"), sub),
        _ => (i18n::tr("Clicks where the pointer is").to_string(), sub),
    };
    // (it turns into the next one; the clicks as they're counted are too many for that)
    if v.state == 2 { words(p, &mut pm, &line, wl / 2.0, 49.0, 11.5, 0, wl - 2.0 * PAD - 8.0, 0.5, tone); stir::say("clkline", &line); }
    else {
        let room = wl - 2.0 * PAD - 8.0;
        let mut px = 11.5;
        while px > 10.0 && p.width_k(&line, px * s, 0) > room * s { px -= 0.5; }
        let t = p.fit(&line, px * s, 0, room * s);
        stir::words(p, &mut pm, "clkline", &t, wl / 2.0, 49.0, px, tone, 0, 0.5, v.state == 1 && !v.conf.fixed, s);
    }
    if !going {
        let k = hov(mo, Hit::Close, 0);
        let (cx, cy) = (wl - 30.0 - e * 0.5, 25.0 + e * 0.2);
        Painter::pill(&mut pm, (cx - 14.0) * s, (cy - 14.0) * s, 28.0 * s, 28.0 * s, draw::theme_corner(28.0, 2.0) * s, draw::lerp(field, text, 0.12 * k));
        crate::cc::glyph_f(p, &mut pm, "close", cx, cy, 17.0, text, s, false);
        hits.push((cx - 17.0, cy - 17.0, 34.0, 34.0, Hit::Close));
        if v.mini {
            let k = hov(mo, Hit::Mini, 10);
            let cx = cx - 34.0;
            Painter::pill(&mut pm, (cx - 14.0) * s, (cy - 14.0) * s, 28.0 * s, 28.0 * s, draw::theme_corner(28.0, 2.0) * s, draw::lerp(field, text, 0.12 * k));
            crate::cc::glyph_f(p, &mut pm, "remove", cx, cy, 17.0, text, s, false);
            hits.push((cx - 17.0, cy - 17.0, 34.0, 34.0, Hit::Mini));
        }
    }

    // (what can't be changed now: paler, and nothing to press. Under an open list too)
    let held = v.conf.kind == Kind::Hold;
    let live = |own: bool| if going || !own { 0.42 } else { 1.0 };
    let head = |p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, y: f32, room: f32| { words(p, pm, i18n::tr(t), x + e * 0.3, y, 13.5, 5, room, 0.0, text); };
    let boxy = |pm: &mut PixmapMut, x: f32, at: (f32, f32, f32), w: f32| Painter::pill(pm, x * s, at.1 * s, w * s, at.2 * s, soft(at.2) * s, card);
    // a number's box
    let number = |p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, f: Field, x: f32, y: f32, w: f32, a: f32| {
        let i = 20 + f as usize;
        let k = if a >= 1.0 { hov(mo, Hit::Num(f), i) } else { 0.0 };
        let on = v.typing.filter(|t| t.0 == f);
        let fill = fade(draw::lerp(field, text, 0.08 * k), a);
        let rr = draw::theme_corner(FH, 0.0).min(9.0);
        if on.is_some() { crate::prefs::boxed(pm, x, y - FH / 2.0, w, FH, rr, fill, 2.0, accent, s); } else { Painter::pill(pm, x * s, (y - FH / 2.0) * s, w * s, FH * s, rr * s, fill); }
        let said = match on { Some((_, t)) => t.to_string(), None => f.of(v.conf).to_string() };
        // (the old number, marked: the first digit takes its place)
        if on.is_some() && v.fresh {
            let tw = p.width_k(&said, 14.0 * s, 0) / s;
            Painter::pill_plain(pm, (x + w - 12.0 - tw - 3.0) * s, (y - 10.0) * s, (tw + 6.0) * s, 20.0 * s, 4.0 * s, fade(accent, 0.35));
        }
        // (its digits roll as they change)
        let fits = p.width_k(&said, 14.0 * s, 0) / s <= w - 16.0;
        if fits { stir::words(p, pm, &format!("clknum{i}"), &said, x + w - 12.0, y, 14.0, fade(text, a), 0, 1.0, true, s); } else { words(p, pm, &said, x + w - 12.0, y, 14.0, 0, w - 16.0, 1.0, fade(text, a)); }
        if on.is_some() && !v.fresh { Painter::pill_plain(pm, (x + w - 10.0) * s, (y - 9.0) * s, 1.5 * s, 18.0 * s, 0.0, accent); }
        if a >= 1.0 { hits.push((x, y - FH / 2.0, w, FH, Hit::Num(f))); }
    };
    // a list's button: what's picked, and an arrow
    let mut drops: Vec<(Drop, f32, f32, f32)> = Vec::new();
    let mut list = |p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, d: Drop, t: &str, right: f32, y: f32, (w, fh): (f32, f32), a: f32| {
        let k = if a >= 1.0 { hov(mo, Hit::Open(d), 30 + d as usize) } else { 0.0 };
        Painter::pill(pm, (right - w) * s, (y - fh / 2.0) * s, w * s, fh * s, draw::theme_corner(fh, 0.0).min(9.0) * s, fade(draw::lerp(field, text, 0.08 * k), a));
        words(p, pm, t, right - w + 12.0, y, 13.0, 5, w - 38.0, 0.0, fade(text, a));
        let turn = stir::to(&format!("clkdrop{}", d as usize), (v.open == Some(d)) as u8 as f32, 200.0, OUT_CUBIC);
        crate::prefs::glyph_turn(p, pm, "expand_more", right - 16.0, y, 18.0, fade(text, a), s, false, 180.0 * turn, 1.0);
        if a >= 1.0 { hits.push((right - w, y - fh / 2.0, w, fh, Hit::Open(d))); }
        drops.push((d, right - w, y + fh / 2.0 + 4.0, w));
    };
    // a box to tick
    let tick = |p: &mut Painter, pm: &mut PixmapMut, mo: &mut Motion, on: bool, h: Hit, i: usize, x: f32, y: f32, a: f32| {
        let k = if a >= 1.0 { hov(mo, h, i) } else { 0.0 };
        let q = mo.to(draw::mid("clktick", i), on as u8 as f32, 150.0, OUT_CUBIC);
        let rr = draw::theme_corner(20.0, 0.0).min(6.0);
        if q < 0.99 { crate::prefs::boxed(pm, x, y - 10.0, 20.0, 20.0, rr, fade(field, a), 1.5, fade(draw::lerp(sub, text, k), 0.6 * a), s); }
        if q > 0.01 {
            Painter::pill(pm, x * s, (y - 10.0) * s, 20.0 * s, 20.0 * s, rr * s, fade(draw::lerp(accent, ink, 0.10 * k), a * q));
            crate::cc::glyph_f(p, pm, "check", x + 10.0, y, 16.0, fade(ink, a * q), s, true);
        }
    };
    // one of two
    let round = |pm: &mut PixmapMut, mo: &mut Motion, on: bool, h: Hit, i: usize, x: f32, y: f32, a: f32| {
        let k = if a >= 1.0 { hov(mo, h, i) } else { 0.0 };
        let q = mo.to(draw::mid("clktick", i), on as u8 as f32, 150.0, OUT_CUBIC);
        let rr = if draw::look().square { 0.0 } else { 10.0 };
        crate::prefs::boxed(pm, x, y - 10.0, 20.0, 20.0, rr, fade(draw::lerp(field, accent, q), a), 1.5, fade(draw::lerp(draw::lerp(sub, text, k), accent, q), a * (0.6 + 0.4 * q)), s);
        if q > 0.01 { let d = 8.0 * q; Painter::pill(pm, (x + 10.0 - d / 2.0) * s, (y - d / 2.0) * s, d * s, d * s, rr.min(d / 2.0) * s, fade(ink, a)); }
    };

    // the time between two clicks
    let full = wl - 2.0 * PAD;
    let a = live(!held);
    {
        // (a little uneven: at the heading's end)
        let t = i18n::tr("Uneven timing");
        let tw = (p.width_k(t, 12.5 * s, 0) / s).min(200.0);
        let x = wl - PAD - e * 0.3 - tw;
        words(p, &mut pm, t, x, A.0, 12.5, 0, 200.0, 0.0, fade(text, a));
        tick(p, &mut pm, mo, v.conf.uneven, Hit::Uneven, 1, x - 27.0, A.0, a);
        if a >= 1.0 { hits.push((x - 31.0, A.0 - 13.0, tw + 35.0, 26.0, Hit::Uneven)); }
        head(p, &mut pm, "Click interval", PAD, A.0, x - 40.0 - PAD);
    }
    boxy(&mut pm, PAD, A, full);
    {
        let names = ["hours", "mins", "secs", "milliseconds"].map(i18n::tr);
        let room = full - 2.0 * IN;
        // (the names as wide as they are, the boxes share what's left)
        let mut px = 13.5;
        let mut wide = |p: &mut Painter, px: f32| names.iter().map(|t| p.width_k(t, px * s, 0) / s).sum::<f32>();
        while px > 10.0 && wide(p, px) + 4.0 * (50.0 + 8.0) + 3.0 * 12.0 > room { px -= 0.5; }
        let bw = ((room - wide(p, px) - 4.0 * 8.0 - 3.0 * 12.0) / 4.0).clamp(44.0, 68.0);
        let gap = ((room - wide(p, px) - 4.0 * (bw + 8.0)) / 3.0).max(4.0);
        let (mut x, y) = (PAD + IN, A.1 + A.2 / 2.0);
        for (f, t) in FIELDS.into_iter().zip(names) {
            number(p, &mut pm, mo, &mut hits, f, x, y, bw, a);
            x += bw + 8.0;
            p.text_k(&mut pm, t, x * s, y * s, px * s, fade(text, a), 0);
            x += p.width_k(t, px * s, 0) / s + gap;
        }
    }

    // the button and what it does with it; how many times
    let half = (full - 12.0) / 2.0;
    let (x2, y1, y2) = (PAD + half + 12.0, B.1 + 27.0, B.1 + 69.0);
    head(p, &mut pm, "Click options", PAD, B.0, half);
    head(p, &mut pm, "Click repeat", x2, B.0, half);
    boxy(&mut pm, PAD, B, half);
    boxy(&mut pm, x2, B, half);
    let a = live(true);
    let lw = 112.0;
    for (t, y, d, now) in [("Mouse button", y1, Drop::Button, button_word(v.conf.button)), ("Each time", y2, Drop::Each, each_word(v.conf.kind))] {
        words(p, &mut pm, i18n::tr(t), PAD + IN, y, 13.5, 0, half - 2.0 * IN - lw - 8.0, 0.0, fade(text, a));
        list(p, &mut pm, mo, &mut hits, d, i18n::tr(now), PAD + half - IN, y, (lw, FH), a);
    }
    let a = live(!held);
    let until = v.conf.after == 0;
    tick(p, &mut pm, mo, until, Hit::Until, 2, x2 + IN, y1, a);
    let tw = words(p, &mut pm, i18n::tr("Repeat until stopped"), x2 + IN + 28.0, y1, 13.5, 0, half - 2.0 * IN - 28.0, 0.0, fade(text, a));
    if a >= 1.0 { hits.push((x2 + IN - 4.0, y1 - 15.0, tw + 36.0, 30.0, Hit::Until)); }
    // (not counted: its number is there, paler, and typing one turns it on)
    let q = if until && v.typing.is_none_or(|t| t.0 != Field::Times) { 0.5 } else { 1.0 };
    let clicks = i18n::tr("clicks");
    let cw = (p.width_k(clicks, 13.5 * s, 0) / s).min(70.0);
    let tw = words(p, &mut pm, i18n::tr("Stop after"), x2 + IN, y2, 13.5, 0, half - 2.0 * IN - cw - 8.0 - 64.0 - 8.0, 0.0, fade(text, a * q));
    let nw = (half - 2.0 * IN - cw - 8.0 - tw - 10.0).clamp(56.0, 74.0);
    number(p, &mut pm, mo, &mut hits, Field::Times, x2 + IN + tw + 10.0, y2, nw, a);
    words(p, &mut pm, clicks, x2 + IN + tw + 10.0 + nw + 8.0, y2, 13.5, 0, cw + 4.0, 0.0, fade(text, a * q));

    // where: the pointer's place, or one that's picked
    let a = live(true);
    {
        let dw = 84.0;
        list(p, &mut pm, mo, &mut hits, Drop::Delay, &i18n::trf("{} s", &[&v.conf.delay]), wl - PAD, C.0 - 2.0, (dw, 26.0), a);
        let t = i18n::tr("Start after");
        let tw = words(p, &mut pm, t, wl - PAD - dw - 8.0, C.0 - 2.0, 12.5, 0, 160.0, 1.0, fade(text, a));
        head(p, &mut pm, "Cursor position", PAD, C.0, full - dw - tw - 24.0);
    }
    boxy(&mut pm, PAD, C, full);
    {
        let y = C.1 + C.2 / 2.0;
        // (from the right: Y, X, the button that picks, its ring; the rest is the first one's)
        let aim = if v.way == 2 { 0.42 } else { a };
        let mut x = wl - PAD - IN - 62.0;
        number(p, &mut pm, mo, &mut hits, Field::Y, x, y, 62.0, aim);
        x -= 18.0; p.text_k(&mut pm, "Y", x * s, y * s, 13.5 * s, fade(text, aim), 0);
        x -= 12.0 + 62.0;
        number(p, &mut pm, mo, &mut hits, Field::X, x, y, 62.0, aim);
        x -= 18.0; p.text_k(&mut pm, "X", x * s, y * s, 13.5 * s, fade(text, aim), 0);
        let label = i18n::tr("Pick location");
        let bw = (p.width_k(label, 13.0 * s, 5) / s + 24.0).clamp(84.0, 146.0);
        x -= 12.0 + bw;
        let k = if aim >= 1.0 { hov(mo, Hit::Pick, 6) } else { 0.0 };
        let q = give(Hit::Pick, (x, y - FH / 2.0, bw, FH));
        Painter::pill(&mut pm, q.0 * s, q.1 * s, q.2 * s, q.3 * s, draw::theme_corner(FH, 0.0).min(9.0) * s, fade(draw::lerp(field, text, 0.08 * k), aim));
        words(p, &mut pm, label, x + bw / 2.0, y, 13.0, 5, bw - 14.0, 0.5, fade(text, aim));
        if aim >= 1.0 { hits.push((x, y - FH / 2.0, bw, FH, Hit::Pick)); }
        x -= 30.0;
        round(&mut pm, mo, v.conf.fixed, Hit::There, 4, x, y, aim);
        if aim >= 1.0 { hits.push((x - 4.0, y - 15.0, 28.0, 30.0, Hit::There)); }
        round(&mut pm, mo, !v.conf.fixed, Hit::Here, 5, PAD + IN, y, a);
        let tw = words(p, &mut pm, i18n::tr("Current location"), PAD + IN + 28.0, y, 13.5, 0, x - 12.0 - PAD - IN - 28.0, 0.0, fade(text, a));
        if a >= 1.0 { hits.push((PAD + IN - 4.0, y - 15.0, tw + 36.0, 30.0, Hit::Here)); }
    }

    // Start and Stop, each with the key
    let key = match v.key { KeyIs::Some(k, _) => format!(" ({k})"), _ => String::new() };
    let big = |p: &mut Painter, pm: &mut PixmapMut, b: (f32, f32, f32, f32), t: &str, fill: Color, on: Color| {
        Painter::pill(pm, b.0 * s, b.1 * s, b.2 * s, b.3 * s, soft(b.3) * s, fill);
        words(p, pm, t, b.0 + b.2 / 2.0, b.1 + b.3 / 2.0, 14.5, 5, b.2 - 24.0, 0.5, on);
    };
    let b = go_box(false);
    if going { big(p, &mut pm, b, &format!("{}{key}", i18n::tr("Start")), draw::lerp(card, accent, 0.12), fade(text, 0.45)); }
    else { let k = hov(mo, Hit::Start, 7); big(p, &mut pm, give(Hit::Start, b), &format!("{}{key}", i18n::tr("Start")), draw::lerp(accent, ink, 0.10 * k), ink); hits.push((b.0, b.1, b.2, b.3, Hit::Start)); }
    let b = go_box(true);
    if going { let k = hov(mo, Hit::Stop, 8); big(p, &mut pm, give(Hit::Stop, b), &format!("{}{key}", i18n::tr(if v.state == 1 { "Cancel" } else { "Stop" })), draw::lerp(bad, on_bad, 0.10 * k), on_bad); hits.push((b.0, b.1, b.2, b.3, Hit::Stop)); }
    else { big(p, &mut pm, b, &format!("{}{key}", i18n::tr("Stop")), draw::lerp(card, bad, 0.09), fade(bad, 0.55)); }

    // its key
    let b = (PAD, KEYS.0, full, KEYS.1);
    let k = if a >= 1.0 { hov(mo, Hit::Keys, 9) } else { 0.0 };
    let (fill, t) = if v.keying { (draw::lerp(field, accent, 0.25), i18n::tr("Press a key, or keys together… (Esc: never mind)")) } else { (fade(draw::lerp(draw::lerp(card, field, 0.6), text, 0.06 * k), a), i18n::tr("Hotkey setting")) };
    big(p, &mut pm, give(Hit::Keys, b), t, fill, fade(text, a));
    if a >= 1.0 { hits.push((b.0, b.1, b.2, b.3, Hit::Keys)); }

    // an open list, over the rest: a press anywhere else shuts it
    if let Some((d, x, y, w)) = v.open.filter(|_| !going).and_then(|o| drops.iter().find(|d| d.0 == o).copied()) {
        hits.clear();
        let items: Vec<(String, bool, Hit)> = match d {
            Drop::Button => [0x110, 0x112, 0x111].map(|b| (i18n::tr(button_word(b)).to_string(), v.conf.button == b, Hit::Button(b))).to_vec(),
            Drop::Each => [Kind::Single, Kind::Double, Kind::Hold].map(|k| (i18n::tr(each_word(k)).to_string(), v.conf.kind == k, Hit::Each(k))).to_vec(),
            Drop::Delay => clicker::DELAYS.map(|n| (i18n::trf("{} s", &[&n]), v.conf.delay == n, Hit::Delay(n))).to_vec(),
        };
        let lh = 32.0;
        let tall = items.len() as f32 * lh + 8.0;
        // (it comes down out of its button, from nothing to its height)
        let k = stir::to("clklist", 1.0, 220.0, draw::ENTER);
        let whole = Whole { x, y, w, h: tall };
        let under = (k < 0.999).then(|| pm.as_ref().to_owned());
        let mut solid = draw::lerp(frame, text, 0.10);
        solid.set_alpha(1.0);
        crate::prefs::boxed(&mut pm, x, y, w, tall, draw::theme_corner(tall, 0.0).min(12.0), solid, 1.0, fade(text, 0.22), s);
        for (i, (t, on, h)) in items.iter().enumerate() {
            let iy = y + 4.0 + i as f32 * lh;
            let k = hov(mo, *h, 50 + i);
            if *on || k > 0.01 { Painter::pill(&mut pm, (x + 4.0) * s, iy * s, (w - 8.0) * s, lh * s, draw::theme_corner(lh, 0.0).min(8.0) * s, if *on { accent } else { fade(text, 0.10 * k) }); }
            words(p, &mut pm, t, x + 14.0, iy + lh / 2.0, 13.0, if *on { 5 } else { 0 }, w - 24.0, 0.0, if *on { ink } else { text });
            hits.push((x + 4.0, iy, w - 8.0, lh, *h));
        }
        hits.push((0.0, 0.0, wl, hl, Hit::Shut));
        // (what isn't down yet is as it was under it; the rest a little less solid until it is)
        if let Some(u) = under {
            let (x0, x1) = (((whole.x - 2.0) * s).max(0.0) as usize, (((whole.x + whole.w + 2.0) * s) as usize).min(w as usize));
            let (y0, y1, cut) = (((whole.y - 2.0) * s).max(0.0) as usize, (((whole.y + whole.h + 2.0) * s) as usize).min(h as usize), ((whole.y + whole.h * k) * s) as usize);
            let (from, to) = (u.data(), pm.data_mut());
            let a = (k * 256.0) as u32;
            for row in y0..y1 { for i in (row * w as usize + x0) * 4..(row * w as usize + x1) * 4 { to[i] = if row >= cut { from[i] } else { ((to[i] as u32 * a + from[i] as u32 * (256 - a)) >> 8) as u8 }; } }
        }
    } else { stir::set("clklist", 0.0); }
    hits
}

/// keys.py asked, its answer read
fn keys_py(args: &[&str]) -> Option<serde_json::Value> {
    let out = std::process::Command::new("python3").arg(crate::makepal::shell_dir()?.join("scripts/keys.py")).args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}
/// the key `monolith clicker toggle` has (keys.py's list), looked up off the main thread
fn key_lookup(tell: channel::Sender<Msg>) {
    std::thread::spawn(move || {
        let found = alone().or_else(|| keys_py(&["list"]).map(|v| key_of(&v)));
        if let Ok(mut x) = KEY_IS.lock() { if let Some(k) = found { *x = k; } else if *x == KeyIs::Unknown { *x = KeyIs::None; } }
        let _ = tell.send(Msg::Changed);
    });
}
/// in keys.py's list: the shortcut that runs `monolith clicker toggle`
pub fn key_of(list: &serde_json::Value) -> KeyIs {
    let hit = list["items"].as_array().into_iter().flatten().find(|it| {
        let a = it["action"].as_str().unwrap_or("").replace('"', "");
        it["off"].as_bool() != Some(true) && a.split_whitespace().rev().take(2).collect::<Vec<_>>() == ["toggle", "clicker"] && a.contains("monolith")
    });
    match hit { Some(it) => { let k = it["key"].as_str().unwrap_or("").to_string(); KeyIs::Some(it["label"].as_str().map_or(k.clone(), str::to_string), k) } None => KeyIs::None }
}
/// the single key set for it, which is a shortcut only while it's open
fn alone() -> Option<KeyIs> { settings::raw()["clicker"]["key"].as_str().filter(|k| !k.is_empty()).map(|k| KeyIs::Some(k.replace('+', " + "), k.to_string())) }
/// the shortcuts changed: Settings' list looks again; Bedrock's own copy of the keys is made again
/// and read, or the key worked only after the next login
fn keys_turned() {
    crate::keyspage::touched();
    if crate::umbriel::bedrock() { crate::profiles::bedrock_rekey(); }
}
/// that single key made a shortcut or taken back, as ALONE says when it's this one's turn. Err: why
/// it can't be one
fn alone_turn(key: &str) -> Result<(), String> {
    let _one = KEYS_AT.lock().unwrap_or_else(|e| e.into_inner());
    let want = ALONE.load(Ordering::Relaxed);
    let Some(list) = keys_py(&["list"]) else { return Err(String::new()) };
    // (only ever its own: a shortcut of yours on that key stays. Another single key it still has, the
    // settings having changed meanwhile (another profile), goes too)
    let mine: Vec<&str> = list["items"].as_array().into_iter().flatten().filter(|it| matches!(key_of(&serde_json::json!({ "items": [it] })), KeyIs::Some(..))).filter_map(|it| it["key"].as_str()).collect();
    let mut gone = false;
    for k in mine.iter().filter(|k| **k != key && prefs::typing_key(k)) { gone |= keys_py(&["remove", k]).is_some(); }
    if mine.contains(&key) == want { if gone { keys_turned(); } return Ok(()); }
    let v = if want { keys_py(&["add", key, r#"{"type": "monolith", "sub": "clicker toggle"}"#, "--alone"]) } else { keys_py(&["remove", key]) };
    match v {
        Some(v) if v["ok"].as_bool() == Some(true) => { keys_turned(); Ok(()) }
        Some(v) => Err(v["error"].as_str().unwrap_or("").to_string()),
        None => Err(String::new()),
    }
}
/// these keys given to it (instead of the ones it has), if nothing else has them. `single`: one key
/// used for typing
fn key_take(keys: String, single: bool, tell: channel::Sender<Msg>) {
    let was = KEY_IS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    std::thread::spawn(move || {
        // (the single one it had goes back to the apps first)
        let old = settings::raw()["clicker"]["key"].as_str().unwrap_or("").to_string();
        let was = if old.is_empty() { was } else {
            if old == keys { if let Ok(mut x) = KEY_SET.lock() { *x = Some(Ok(())); } let _ = tell.send(Msg::Changed); return; }
            let on = ALONE.swap(false, Ordering::Relaxed);
            let _ = alone_turn(&old);
            ALONE.store(on, Ordering::Relaxed);
            KeyIs::None
        };
        if single {
            ALONE.store(true, Ordering::Relaxed);
            let said = alone_turn(&keys);
            if said.is_ok() {
                if let KeyIs::Some(_, k) = &was { let _one = KEYS_AT.lock(); keys_py(&["remove", k]); keys_turned(); }
                settings::write("clicker.key", keys.clone().into());
                if let Ok(mut x) = KEY_IS.lock() { *x = KeyIs::Some(keys.replace('+', " + "), keys.clone()); }
            } else if !old.is_empty() { let _ = alone_turn(&old); }
            if let Ok(mut x) = KEY_SET.lock() { *x = Some(said); }
            let _ = tell.send(Msg::Changed);
            return;
        }
        let v = match &was { KeyIs::Some(_, old) => keys_py(&["change", old, &keys]), _ => keys_py(&["add", &keys, r#"{"type": "monolith", "sub": "clicker toggle"}"#]) };
        let said = match v {
            Some(v) if v["ok"].as_bool() == Some(true) => {
                if !old.is_empty() { settings::write("clicker.key", "".into()); }
                keys_turned();
                if let Some(l) = keys_py(&["list"]) { if let Ok(mut x) = KEY_IS.lock() { *x = key_of(&l); } }
                Ok(())
            }
            v => { if !old.is_empty() { let _ = alone_turn(&old); } Err(v.as_ref().and_then(|v| v["error"].as_str()).unwrap_or("").to_string()) }
        };
        if let Ok(mut x) = KEY_SET.lock() { *x = Some(said); }
        let _ = tell.send(Msg::Changed);
    });
}

/// taken out (Settings → Apps → Extras: Remove): in no menu and no launcher, and nothing starts it.
/// It's a part of the shell, so it isn't deleted: Install has it back at once
pub fn removed(v: &serde_json::Value) -> bool { v["clicker"]["removed"].as_bool() == Some(true) }
/// its desktop file for other launchers, shown or not
fn file_as(text: &str, gone: bool) -> String {
    let mut t: String = text.lines().filter(|l| !l.starts_with("NoDisplay=")).map(|l| format!("{l}\n")).collect();
    if gone { t += "NoDisplay=true\n"; }
    t
}
/// that file as the setting says (looked at when the shell starts too: an update writes it anew)
pub fn file_sync() {
    let gone = removed(&settings::raw());
    std::thread::spawn(move || {
        let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share")));
        let Some(f) = data.map(|d| d.join("applications/monolith-clicker.desktop")) else { return };
        let Ok(old) = std::fs::read_to_string(&f) else { return };
        let new = file_as(&old, gone);
        if new == old { return; }
        // (whole or not at all)
        let part = f.with_extension("new");
        if std::fs::write(&part, new).is_err() || std::fs::rename(&part, &f).is_err() { let _ = std::fs::remove_file(&part); }
    });
}
/// its shortcuts taken away and kept in mind (`clicker.had`), or given back where nothing else has them
fn keys_gone(gone: bool) {
    std::thread::spawn(move || {
        {
            let _one = KEYS_AT.lock().unwrap_or_else(|e| e.into_inner());
            if gone {
                let single = settings::raw()["clicker"]["key"].as_str().unwrap_or("").to_string();
                let Some(list) = keys_py(&["list"]) else { return };
                let mine: Vec<String> = list["items"].as_array().into_iter().flatten().filter(|it| matches!(key_of(&serde_json::json!({ "items": [it] })), KeyIs::Some(..))).filter_map(|it| it["key"].as_str()).filter(|k| *k != single).map(String::from).collect();
                if mine.is_empty() { return; }
                let went: Vec<String> = mine.into_iter().filter(|k| keys_py(&["remove", k]).is_some_and(|v| v["ok"].as_bool() == Some(true))).collect();
                settings::write("clicker.had", serde_json::json!(went));
            } else {
                let had: Vec<String> = settings::raw()["clicker"]["had"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).map(String::from).collect();
                if had.is_empty() { return; }
                for k in &had { keys_py(&["add", k, r#"{"type": "monolith", "sub": "clicker toggle"}"#]); }
                settings::write("clicker.had", serde_json::json!([]));
            }
        }
        if let Ok(mut x) = KEY_IS.lock() { *x = KeyIs::Unknown; }
        keys_turned();
    });
}

/// its logo as a file, for the taskbar (which has icons by name or by path); else the launcher's name
pub fn icon() -> String {
    static AT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    AT.get_or_init(|| {
        let dir = std::env::var_os("XDG_CACHE_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join(".cache")));
        let Some(p) = dir.map(|d| d.join("monolith/chisel.svg")) else { return ID.into() };
        let logo: &[u8] = include_bytes!("../logos/chisel.svg");
        let there = std::fs::read(&p).is_ok_and(|b| b == logo) || (p.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&p, logo).is_ok());
        if there { p.to_string_lossy().into_owned() } else { ID.into() }
    }).clone()
}

fn osd_level() -> osd::Level { osd::Level { volume: 1.0, muted: false, brightness: false, mic: false, quiet: false } }

impl App {
    pub fn clk_is(&self, s: &wl_surface::WlSurface) -> bool { self.clk.win.as_ref().is_some_and(|w| w.layer.wl_surface() == s) }
    pub fn clk_carried(&self) -> bool { self.clk.win.as_ref().is_some_and(|w| w.held) }
    /// open or minimised: it's on the taskbar
    pub fn clk_there(&self) -> bool { self.clk_open() || self.clk.mini }
    /// there's somewhere to minimise it to: the taskbar, or a dock that shows what's open
    fn clk_can_mini(&self) -> bool { self.desk() || (self.dock_spec.running && self.bars.iter().any(|b| b.dock.is_some())) }
    fn clk_mini(&mut self) { self.clk_hide(); self.clk.mini = true; self.clk_alone_sync(); self.redraw_bars(); }
    /// its button on the taskbar: brought back, or minimised
    pub fn clk_task(&mut self) { if self.clk_open() { self.clk_mini(); } else { self.clk_show(); } }
    /// its single key is a shortcut while it's open, minimised or clicking, and the apps' otherwise
    pub fn clk_alone_sync(&mut self) {
        let want = self.clk_there() || self.clk.run.is_some();
        if ALONE.swap(want, Ordering::Relaxed) == want { return; }
        let Some(KeyIs::Some(_, key)) = alone() else { return };
        let tell = self.clk_tx.clone();
        std::thread::spawn(move || { if let Err(why) = alone_turn(&key) { if ALONE.load(Ordering::Relaxed) { if let Ok(mut x) = KEY_SET.lock() { *x = Some(Err(why)); } let _ = tell.send(Msg::Changed); } } });
    }
    /// the shell has started: a single key left a shortcut by one that ended with Chisel open is the
    /// apps' again
    pub fn clk_alone_begin() { if let Some(KeyIs::Some(_, key)) = alone() { std::thread::spawn(move || { let _ = alone_turn(&key); }); } }
    pub fn clk_open(&self) -> bool { self.clk.win.as_ref().is_some_and(|w| !w.closing) }
    pub fn clk_going(&self) -> bool { self.clk.run.is_some() }

    /// `monolith clicker [toggle | start | stop | show | hide | remove | install]`
    pub fn clk_cmd(&mut self, what: &str) {
        let gone = removed(&settings::raw());
        match what {
            "remove" | "install" => {
                if gone == (what == "remove") { return; }
                self.clk_stop();
                self.clk_cmd("hide");
                settings::write("clicker.removed", (!gone).into());
                file_sync();
                keys_gone(!gone);
                return;
            }
            // (opened though it's taken out: to where it can be had again)
            "" | "show" if gone => { if let Some(o) = self.focused_output() { self.open_settings(&o, "ownapps"); } return; }
            "toggle" | "start" if gone => { self.flash_osd_as("clicker", osd_level(), Some(i18n::tr("Chisel isn't installed").to_string()), Some("mouse")); return; }
            _ => {}
        }
        match what {
            "" => if self.clk_open() { self.clk_hide(); self.clk_alone_sync(); } else { self.clk_show(); },
            "show" => if !self.clk_open() { self.clk_show(); },
            "hide" => { self.clk_hide(); self.clk.mini = false; self.clk_alone_sync(); self.redraw_bars(); }
            "toggle" => if self.clk_going() { self.clk_stop(); } else { self.clk_start(false); },
            "start" => if !self.clk_going() { self.clk_start(false); },
            "stop" => self.clk_stop(),
            _ => {}
        }
    }

    /// clicking from now (from its window: after a countdown, the pointer is on its button)
    fn clk_start(&mut self, window: bool) {
        if self.lock.is_some() || self.clk.run.is_some() { return; }
        let v = settings::raw();
        let mut c = Conf::of(&v);
        self.clk.conf = c;
        // (at a picked place there's nothing to point at, so nothing to wait for)
        if window && !c.fixed { c.delay = c.delay.max(clicker::WINDOW_DELAY); }
        if clicker::way() == 3 {
            self.clk.note = Note::Failed(Why::NoWay);
            if !self.clk_open() { self.flash_osd_as("clicker", osd_level(), Some(i18n::tr("This desktop doesn't let programs click").to_string()), Some("mouse")); }
            self.draw_clk();
            return;
        }
        let mut spot = None;
        if c.fixed {
            // (the pointer is put back there with each click: its Stop button can't be reached, the key can)
            if window && *KEY_IS.lock().unwrap_or_else(|e| e.into_inner()) == KeyIs::None { self.clk.note = Note::NeedsKey; self.clk_keying(true); return; }
            let name = v["clicker"]["place"]["screen"].as_str().unwrap_or("");
            let Some(b) = self.bars.iter().find(|b| b.name == name) else {
                self.clk.note = Note::NoScreen;
                if !self.clk_open() { self.flash_osd_as("clicker", osd_level(), Some(i18n::tr("That screen isn't there: pick the location again").to_string()), Some("mouse")); }
                self.draw_clk();
                return;
            };
            spot = Some(clicker::Spot { screen: b.name.clone(), size: (b.wall.size.0 as i32, b.wall.size.1 as i32), at: c.at });
        }
        self.clk_quiet();
        self.clk.note = Note::None;
        self.clk.run = Some(clicker::start(c, spot, self.clk_tx.clone()));
        self.clk_alone_sync();
        sounds::play("click");
        if !self.clk_open() {
            let words = if c.kind == Kind::Hold { i18n::tr("Chisel on").to_string() } else { format!("{} · {}", i18n::tr("Chisel on"), pace_words(c.every)) };
            self.flash_osd_as("clicker", osd_level(), Some(words), Some("mouse"));
        }
        self.clk_narrow();
        self.draw_clk();
    }

    /// stopped by you
    pub fn clk_stop(&mut self) {
        if self.clk.run.take().is_none() { return; }
        self.clk_alone_sync();
        let n = clicker::COUNT.load(Ordering::Relaxed);
        self.clk.note = Note::Stopped(n);
        sounds::play("click");
        if !self.clk_open() { self.flash_osd_as("clicker", osd_level(), Some(format!("{} · {}", i18n::tr("Chisel off"), clicks_words(n))), Some("mouse")); }
        self.clk_narrow();
        self.draw_clk();
    }

    /// the screen locks, the shell goes: nothing clicks on
    pub fn clk_end(&mut self) { self.clk.pick.clear(); self.clk_done(false); if self.clk.run.take().is_some() { self.clk.note = Note::None; self.clk_narrow(); self.draw_clk(); } }

    /// its thread says something changed
    pub fn clk_msg(&mut self, m: Msg) {
        if let Msg::Ended(why) = m {
            // (from one before: another is going already, or was stopped by you)
            if clicker::STATE.load(Ordering::Relaxed) != 0 || self.clk.run.take().is_none() { return; }
            self.clk_alone_sync();
            let n = clicker::COUNT.load(Ordering::Relaxed);
            self.clk.note = match why { None => Note::Done(n), Some(w) => Note::Failed(w) };
            if !self.clk_open() {
                let words = match why { Some(Why::NoAim) => i18n::tr("The pointer can't be put at a place here: use the current location").to_string(), None => format!("{} · {}", i18n::tr("Chisel off"), clicks_words(n)), Some(Why::NoWay) => i18n::tr("This desktop doesn't let programs click").to_string(), Some(Why::Lost) => i18n::tr("The clicks stopped going out").to_string() };
                self.flash_osd_as("clicker", osd_level(), Some(words), Some("mouse"));
            }
            self.clk_narrow();
            }
        // (the keys it was given: its own now, or another shortcut's: others can be pressed at once)
        match KEY_SET.lock().ok().and_then(|mut k| k.take()) {
            Some(Ok(())) => { if alone().is_some() { self.clk.note = Note::Alone; } else if matches!(self.clk.note, Note::KeyTaken | Note::NeedsKey | Note::Alone) { self.clk.note = Note::None; } self.clk_keying(false); }
            Some(Err(why)) => { self.clk.note = Note::KeyTaken; self.clk.why = if why.is_empty() { i18n::tr("That didn't work").to_string() } else { why }; self.clk_keying(true); }
            None => {}
        }
        self.draw_clk();
    }

    /// while it clicks only its button takes the mouse: the clicks go through the rest
    fn clk_narrow(&mut self) {
        let going = self.clk.run.is_some();
        let Some(w) = &mut self.clk.win else { return };
        if w.narrow == going || w.closing { return; }
        w.narrow = going;
        (w.held, w.hover) = (false, None);
        if going {
            if let Ok(r) = Region::new(&self.compositor) { let b = go_box(true); r.add(b.0 as i32, b.1 as i32, b.2 as i32, b.3 as i32); w.layer.wl_surface().set_input_region(Some(r.wl_region())); }
        } else { w.layer.wl_surface().set_input_region(None); }
        w.layer.commit();
        self.rel_sync();
    }

    fn clk_show(&mut self) {
        if self.lock.is_some() { return; }
        let Some(out) = self.focused_output() else { return };
        let Some(b) = self.bars.iter().find(|b| b.output == out) else { return };
        let (screen, scale) = ((b.wall.size.0 as i32, b.wall.size.1 as i32), b.scale);
        if screen.0 <= 0 { return; }
        self.clk.win = None;
        let v = settings::raw();
        self.clk.conf = Conf::of(&v);
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.make_layer(surface, Layer::Overlay, "monolith-native-clicker", &out);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(W, H);
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        // (kept as how far along the screen it is: another screen, another resolution. At first: by the right edge)
        let room = ((screen.0 - W as i32).max(0), (screen.1 - H as i32).max(0));
        let part = |k: usize, d: f64| v["clicker"]["at"][k].as_f64().unwrap_or(d).clamp(0.0, 1.0);
        let at = ((part(0, 0.94) * room.0 as f64).round() as i32, (part(1, 0.3) * room.1 as f64).round() as i32);
        layer.set_margin(at.1, 0, 0, at.0);
        layer.commit();
        let shadow = self.make_shadow(&layer);
        self.clk.win = Some(Win { shadow, blur: BarBlur::new(self.blur.as_ref(), &layer, &self.qh), layer, out, pool: None, scale, configured: false, opened: None, closing: false, at, screen,
            hits: Vec::new(), hover: None, mo: Motion::default(), held: false, moved: (0.0, 0.0), narrow: false, typing: None, open: None, keying: false, last: Vec::new(), said: String::new(), from: None });
        self.clk_narrow();
        self.clk.mini = false;
        self.clk_alone_sync();
        if self.clk_can_mini() { self.redraw_bars(); }
        sounds::play("open");
        // (looked up at each opening: it may have been changed in Settings since)
        key_lookup(self.clk_tx.clone());
        // (whether clicks can go out here: looked at once, off the first drawing's way)
        let tx = self.clk_tx.clone();
        std::thread::spawn(move || { clicker::way(); let _ = tx.send(Msg::Changed); });
    }

    /// the settings, the colours, the style or the language changed: drawn anew
    pub fn clk_changed(&mut self) {
        if self.clk.win.as_ref().is_none_or(|w| w.closing) { return; }
        self.clk.conf = Conf::of(&settings::raw());
        self.draw_clk();
    }

    fn clk_hide(&mut self) {
        let Some(w) = self.clk.win.as_mut().filter(|w| !w.closing) else { return };
        w.held = false;
        (w.typing, w.open, w.keying) = (None, None, false);
        w.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        self.clk.pick.clear();
        self.keys_inhibit_sync();
        let Some(w) = self.clk.win.as_mut() else { return };
        // (shut while it was still opening: it goes from as far as it had come)
        let anim = way_in();
        let there = w.way(anim).0;
        let back = Duration::from_secs_f32(draw::menu_timing().1 / 1000.0 * (1.0 - there).clamp(0.0, 1.0));
        w.opened = Some(Instant::now().checked_sub(back).unwrap_or_else(Instant::now));
        w.closing = true;
        self.redraw_bars();
        let Some(w) = self.clk.win.as_mut() else { return };
        if let Ok(r) = Region::new(&self.compositor) { w.layer.wl_surface().set_input_region(Some(r.wl_region())); }
        sounds::play("close");
        self.rel_sync();
        self.draw_clk();
        // (a screen that shows no frames: gone anyway)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(900) + Duration::from_secs_f32(draw::menu_timing().1 / 1000.0)), |_, _, app: &mut App| { if app.clk.win.as_ref().is_some_and(|w| w.closing) { app.clk.win = None; } TimeoutAction::Drop });
    }

    pub fn clk_configured(&mut self, layer: &LayerSurface) -> bool {
        let Some(w) = self.clk.win.as_mut().filter(|w| &*w.layer == layer) else { return false };
        w.configured = true;
        self.draw_clk();
        true
    }
    pub fn clk_closed(&mut self, layer: &LayerSurface) { if self.clk.win.as_ref().is_some_and(|w| &*w.layer == layer) { self.clk.win = None; } }
    pub fn clk_output_gone(&mut self, o: &wl_output::WlOutput) { if self.clk.win.as_ref().is_some_and(|w| &w.out == o) { self.clk.win = None; } }
    pub fn clk_scaled(&mut self, s: &wl_surface::WlSurface, scale: i32) {
        let Some(w) = self.clk.win.as_mut().filter(|w| w.layer.wl_surface() == s) else { return };
        if w.scale != scale.max(1) { w.scale = scale.max(1); self.draw_clk(); }
    }

    pub fn draw_clk(&mut self) {
        let _prof = prof::Span::new("draw_clk");
        let Some(sf) = self.clk.win.as_ref().filter(|w| w.configured).map(|w| w.layer.wl_surface().clone()) else { return };
        if self.hold(&sf) { return; }
        let _glass = match &self.clk.win { Some(w) => self.glass_for_h(Some(w.layer.wl_surface()), &w.out, Some(w.at), W as f32, H), None => finish::GlassCtx };
        let blur_on = self.bar_blur;
        let key = KEY_IS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mini = self.clk_can_mini();
        let (conf, note, why) = (self.clk.conf, self.clk.note, self.clk.why.clone());
        let Some(wd) = &mut self.clk.win else { return };
        let anim = way_in();
        // (from its first picture on: counted from when it was asked for, it was half over by then)
        if wd.opened.is_none() { wd.opened = Some(Instant::now()); }
        let (gone, there, solid) = wd.way(anim);
        if wd.closing && gone >= 1.0 { self.clk.win = None; return; }
        let sc = wd.scale;
        let (w, h) = (W as i32 * sc, H as i32 * sc);
        let need = (w * h * 4) as usize;
        if wd.pool.as_ref().is_none_or(|p| p.len() < need) { wd.pool = SlotPool::new(need * 2, &self.shm).ok(); }
        let Some(pool) = &mut wd.pool else { return };
        let Ok((buffer, canvas)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let typed = wd.typing.as_ref().map(|t| t.1.clone().unwrap_or_else(|| t.0.of(&conf).to_string())).unwrap_or_default();
        let view = View { conf: &conf, mini, state: clicker::STATE.load(Ordering::Relaxed), left: clicker::LEFT.load(Ordering::Relaxed), count: clicker::COUNT.load(Ordering::Relaxed), note, why: &why, key: &key, hover: wd.hover, way: clicker::WAY.load(Ordering::Relaxed),
            typing: wd.typing.as_ref().map(|t| (t.0, typed.as_str())), fresh: wd.typing.as_ref().is_some_and(|t| t.1.is_none()), open: wd.open, keying: wd.keying };
        stir::begin();
        wd.hits = paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, &view, &mut wd.mo);
        let stirs = stir::wants().0;
        // (what it can do changed (started, stopped, another button, its key asked for): the parts
        // that go pale or come back do it over a moment, all of them together)
        let said = format!("{} {:?} {} {} {} {:?} {:?}", view.state != 0, conf.kind, conf.fixed, conf.button, view.keying, view.key, wd.typing.as_ref().map(|t| t.0));
        if said != wd.said { if !wd.said.is_empty() && wd.last.len() == canvas.len() && draw::animations_on() { wd.from = Some((std::mem::take(&mut wd.last), Instant::now())); } wd.said = said; }
        if let Some((old, at)) = &wd.from {
            let t = at.elapsed().as_secs_f32() / draw::ms(200.0).max(1e-3);
            if t >= 1.0 || old.len() != canvas.len() { wd.from = None; } else {
                let a = (draw::curve(OUT_CUBIC, t) * 256.0) as u32;
                for (n, o) in canvas.iter_mut().zip(old) { *n = ((*n as u32 * a + *o as u32 * (256 - a)) >> 8) as u8; }
            }
        }
        wd.last.clear();
        wd.last.extend_from_slice(canvas);
        if gone < 1.0 { draw::still_apply(&wd.last, canvas, w as u32, h as u32, there, solid, anim, sc as f32); }
        let k = if gone >= 1.0 { 1.0 } else if solid < 0.0 { 1.0 + solid } else { solid };
        sf.set_buffer_scale(sc);
        sf.damage_buffer(0, 0, w, h);
        if gone < 1.0 || wd.from.is_some() || stirs || wd.mo.moving { sf.frame(&self.qh, FrameCallbackData(sf.clone())); }
        wd.blur.update(&self.compositor, blur_on && !wd.closing && k > draw::BLUR_FROM, canvas, w, sc);
        if let Some(sh) = &mut wd.shadow { shadow::frame(sh, (0.0, 0.0, W as f32, H as f32), draw::theme_corner(80.0, 12.0), k, shadow::look_in(&self.painter.colors)); }
        if buffer.attach_to(&sf).is_ok() { wd.layer.commit(); }
    }

    fn clk_hit(&self, x: f64, y: f64) -> Option<Hit> {
        let (x, y) = (x as f32, y as f32);
        self.clk.win.as_ref()?.hits.iter().find(|h| x >= h.0 && x <= h.0 + h.2 && y >= h.1 && y <= h.1 + h.3).map(|h| h.4)
    }

    /// a setting of its own changed: kept, and shown
    fn clk_set(&mut self, key: &str, val: serde_json::Value) {
        settings::write(&format!("clicker.{key}"), val);
        self.clk.conf = Conf::of(&settings::raw());
        self.draw_clk();
    }
    /// a number of its own set
    fn clk_num(&mut self, f: Field, n: u64) {
        let c = self.clk.conf;
        let mut p = c.parts();
        match f {
            Field::Times => {
                let n = n.clamp(1, clicker::MOST);
                settings::write("clicker.times", n.into());
                self.clk_set("after", n.into());
            }
            Field::X | Field::Y => {
                let at = if f == Field::X { (n as i32, c.at.1) } else { (c.at.0, n as i32) };
                self.clk_place(at, None);
            }
            _ => {
                let i = f as usize;
                if p[i] == n { return; }
                p[i] = n;
                self.clk_set("every", serde_json::json!(clicker::gap_of(p)));
            }
        }
    }
    /// a place to click at, on `screen` (none: the one it's on already, or this window's)
    pub fn clk_place(&mut self, at: (i32, i32), screen: Option<String>) {
        let v = settings::raw();
        let had = v["clicker"]["place"]["screen"].as_str().filter(|n| self.bars.iter().any(|b| b.name == *n)).map(str::to_string);
        let name = screen.or(had).or_else(|| { let o = self.clk.win.as_ref().map(|w| w.out.clone())?; self.bars.iter().find(|b| b.output == o).map(|b| b.name.clone()) }).unwrap_or_default();
        let size = self.bars.iter().find(|b| b.name == name).map_or((99_999, 99_999), |b| (b.wall.size.0 as i32, b.wall.size.1 as i32));
        let at = (at.0.clamp(0, (size.0 - 1).max(0)), at.1.clamp(0, (size.1 - 1).max(0)));
        if self.clk.note != Note::KeyTaken { self.clk.note = Note::None; }
        self.clk_set("place", serde_json::json!({ "on": true, "screen": name, "x": at.0, "y": at.1 }));
    }

    /// the keyboard, only while something's typed or its key is set
    fn clk_keys_sync(&mut self) {
        let Some(w) = self.clk.win.as_ref().filter(|w| !w.closing) else { return };
        w.layer.set_keyboard_interactivity(if w.typing.is_some() || w.keying { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None });
        w.layer.commit();
        self.keys_inhibit_sync();
    }
    /// waiting for its key, or not any more
    fn clk_keying(&mut self, on: bool) {
        let Some(w) = self.clk.win.as_mut().filter(|w| !w.closing) else { return };
        (w.typing, w.open) = (None, None);
        w.keying = on;
        self.clk_keys_sync();
        self.draw_clk();
    }
    /// what's being typed is kept (`keep`) or not, and everything open is shut
    fn clk_done(&mut self, keep: bool) {
        let Some(w) = self.clk.win.as_mut() else { return };
        let was = w.typing.take();
        let any = was.is_some() || w.open.take().is_some() | std::mem::take(&mut w.keying);
        if !any { return; }
        self.clk_keys_sync();
        if let (true, Some((f, Some(t)))) = (keep, was) { if let Ok(n) = t.parse::<u64>() { self.clk_num(f, n); } }
        self.draw_clk();
    }
    fn clk_quiet(&mut self) { self.clk_done(true); }
    fn clk_type(&mut self, f: Field) {
        self.clk_done(true);
        if let Some(w) = self.clk.win.as_mut() { w.typing = Some((f, None)); }
        self.clk_keys_sync();
        self.draw_clk();
    }
    /// a number being typed while its key is a single one: that key is let through too
    pub fn clk_typed_alone(&self) -> Option<wl_surface::WlSurface> { self.clk.win.as_ref().filter(|w| w.typing.is_some() && !w.closing && alone().is_some()).map(|w| w.layer.wl_surface().clone()) }
    /// whether its key is being set (main.rs: the desktop's own shortcuts let through to it)
    pub fn clk_recording(&self) -> Option<wl_surface::WlSurface> { self.clk.win.as_ref().filter(|w| w.keying && !w.closing).map(|w| w.layer.wl_surface().clone()) }

    /// a key pressed while it has the keyboard
    pub fn clk_key(&mut self, e: &KeyEvent) {
        let mods = self.mods4;
        let Some(w) = self.clk.win.as_mut().filter(|w| !w.closing) else { return };
        if w.keying {
            match prefs::keys_said(e.raw_code, e.keysym, mods) {
                prefs::RecKey::Wait => {}
                prefs::RecKey::Cancel | prefs::RecKey::Clear => { if matches!(self.clk.note, Note::KeyTaken | Note::NeedsKey) { self.clk.note = Note::None; } self.clk_keying(false); }
                prefs::RecKey::Keys(k) => { self.clk_keying(false); key_take(k, false, self.clk_tx.clone()); }
                prefs::RecKey::Bare(k) => { self.clk_keying(false); key_take(k, true, self.clk_tx.clone()); }
            }
            return;
        }
        let Some((f, t)) = &mut w.typing else { return };
        let f = *f;
        match e.keysym {
            Keysym::Escape => self.clk_done(false),
            Keysym::Return | Keysym::KP_Enter => self.clk_done(true),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let back = e.keysym == Keysym::ISO_Left_Tab || mods[3];
                let c = self.clk.conf;
                // (only those that can be typed in now)
                let can: Vec<Field> = FIELDS.into_iter().filter(|f| c.kind != Kind::Hold || matches!(f, Field::X | Field::Y)).filter(|f| clicker::way() != 2 || !matches!(f, Field::X | Field::Y)).collect();
                let at = can.iter().position(|x| *x == f).unwrap_or(0);
                if let Some(to) = can.get((at + if back { can.len().saturating_sub(1) } else { 1 }) % can.len().max(1)).copied() { self.clk_type(to); }
            }
            Keysym::Up | Keysym::Down => { let up = e.keysym == Keysym::Up; if let Some((_, Some(t))) = w.typing.take() { if let Ok(n) = t.parse() { self.clk_num(f, n); } } self.clk_step(f, if up { 1 } else { -1 }); if let Some(w) = self.clk.win.as_mut() { w.typing = Some((f, None)); } self.draw_clk(); }
            Keysym::BackSpace | Keysym::Delete => { match t { Some(t) => { t.pop(); } None => *t = Some(String::new()) } self.draw_clk(); }
            _ => {
                let Some(d) = e.utf8.as_deref().and_then(|u| u.chars().next()).filter(char::is_ascii_digit) else { return };
                let t = t.get_or_insert_with(String::new);
                if t == "0" { t.clear(); }
                if t.len() < f.digits() { t.push(d); }
                self.draw_clk();
            }
        }
    }
    /// one more or one less (the wheel, up and down)
    fn clk_step(&mut self, f: Field, by: i64) {
        let n = f.of(&self.clk.conf) as i64 + by;
        let top = 10i64.pow(f.digits() as u32) - 1;
        if (0..=top).contains(&n) { self.clk_num(f, n as u64); }
    }

    fn clk_press(&mut self, h: Hit) {
        let c = self.clk.conf;
        // (a press on anything keeps what was being typed; on a list's own button it's shut again)
        let was = self.clk.win.as_ref().and_then(|w| w.open);
        let keying = self.clk.win.as_ref().is_some_and(|w| w.keying);
        self.clk_done(true);
        match h {
            Hit::Close => { self.clk_hide(); self.clk_alone_sync(); }
            Hit::Mini => self.clk_mini(),
            Hit::Start => self.clk_start(true),
            Hit::Stop => self.clk_stop(),
            Hit::Num(f) => self.clk_type(f),
            Hit::Uneven => self.clk_set("uneven", (!c.uneven).into()),
            Hit::Open(d) => { if let Some(w) = self.clk.win.as_mut() { w.open = (was != Some(d)).then_some(d); } self.draw_clk(); }
            Hit::Shut => {}
            Hit::Button(b) => self.clk_set("button", match b { 0x111 => "right", 0x112 => "middle", _ => "left" }.into()),
            Hit::Each(k) => self.clk_set("kind", match k { Kind::Double => "double", Kind::Hold => "hold", Kind::Single => "single" }.into()),
            Hit::Delay(d) => self.clk_set("delay", d.into()),
            Hit::Until => { if c.after == 0 { self.clk_set("after", c.times.into()); } else { settings::write("clicker.times", c.after.into()); self.clk_set("after", 0.into()); } }
            Hit::Here => { let v = settings::raw(); let mut at = v["clicker"]["place"].clone(); if at.is_object() { at["on"] = false.into(); self.clk_set("place", at); } }
            // (the place that was picked before again; none yet: picked now)
            Hit::There => if settings::raw()["clicker"]["place"]["screen"].as_str().is_some_and(|n| !n.is_empty()) { self.clk_place(self.clk.conf.at, None); } else { self.clk_pick(); },
            Hit::Pick => self.clk_pick(),
            Hit::Keys => if keying { if matches!(self.clk.note, Note::KeyTaken | Note::NeedsKey) { self.clk.note = Note::None; } self.draw_clk(); } else { self.clk_keying(true); },
        }
    }

    pub fn clk_pointer(&mut self, e: &PointerEvent) {
        let (x, y) = e.position;
        match e.kind {
            P::Press { button: 0x110, .. } => {
                let h = self.clk_hit(x, y);
                let Some(w) = &mut self.clk.win else { return };
                if w.closing { return; }
                match h {
                    Some(h) => { sounds::play("click"); stir::pressed(); self.clk_press(h); }
                    // (by anything that isn't a control it's held, and moved)
                    None if !w.narrow => { self.clk_done(true); let Some(w) = &mut self.clk.win else { return }; w.held = true; w.moved = (w.at.0 as f64, w.at.1 as f64); self.rel_sync(); }
                    None => {}
                }
            }
            P::Release { button: 0x110, .. } => {
                let Some(w) = &mut self.clk.win else { return };
                if std::mem::take(&mut w.held) {
                    let part = |a: i32, whole: i32, own: u32| { let room = (whole - own as i32).max(1); (a as f64 / room as f64 * 10000.0).round() / 10000.0 };
                    let at = serde_json::json!([part(w.at.0, w.screen.0, W), part(w.at.1, w.screen.1, H)]);
                    settings::write("clicker.at", at);
                    self.rel_sync();
                }
            }
            P::Leave { .. } => {
                // (the pointer's gone elsewhere: so is what's typed, or the keyboard would stay here)
                if self.clk.win.as_ref().is_some_and(|w| w.typing.is_some()) { self.clk_done(true); }
                if let Some(w) = &mut self.clk.win { if w.hover.take().is_some() { self.draw_clk(); } }
            }
            P::Axis { vertical, .. } => {
                let (d, _) = draw::wheel_px(&vertical);
                if let (Some(Hit::Num(f)), true) = (self.clk_hit(x, y), d != 0.0) { self.clk_quiet(); self.clk_step(f, if d < 0.0 { 1 } else { -1 }); }
            }
            P::Enter { .. } | P::Motion { .. } => {
                let h = self.clk_hit(x, y);
                if let Some(w) = &mut self.clk.win { if !w.held && w.hover != h { w.hover = h; self.draw_clk(); } }
            }
            _ => {}
        }
    }

    /// the mouse moved this much with it held
    pub fn clk_move_by(&mut self, dx: f64, dy: f64) {
        let Some(w) = self.clk.win.as_mut().filter(|w| w.held) else { return };
        w.moved = (w.moved.0 + dx, w.moved.1 + dy);
        let room = ((w.screen.0 - W as i32).max(0), (w.screen.1 - H as i32).max(0));
        let to = ((w.moved.0.round() as i32).clamp(0, room.0), (w.moved.1.round() as i32).clamp(0, room.1));
        if to == w.at { return; }
        w.at = to;
        w.layer.set_margin(to.1, 0, 0, to.0);
        w.layer.commit();
    }

    /// over it: whether the pointer is on something that can be pressed (None: not its surface)
    pub fn clk_cursor(&self, id: &wayland_client::backend::ObjectId, x: f64, y: f64) -> Option<bool> {
        let w = self.clk.win.as_ref().filter(|w| w.layer.wl_surface().id() == *id)?;
        Some(w.hits.iter().any(|h| h.4 != Hit::Shut && (x as f32) >= h.0 && (x as f32) <= h.0 + h.2 && (y as f32) >= h.1 && (y as f32) <= h.1 + h.3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(v: &View, s: u32) -> (Vec<(f32, f32, f32, f32, Hit)>, Vec<u8>) {
        let mut p = Painter::new();
        let (w, h) = (W * s, H * s);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let hits = paint(&mut p, &mut px, w, h, s as f32, v, &mut Motion::default());
        (hits, px)
    }

    fn view<'a>(conf: &'a Conf, key: &'a KeyIs) -> View<'a> { View { conf, mini: false, state: 0, left: 0, count: 0, note: Note::None, why: "", key, hover: None, way: 1, typing: None, fresh: false, open: None, keying: false } }
    fn apart(hits: &[(f32, f32, f32, f32, Hit)]) {
        for b in hits { assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= W as f32 && b.1 + b.3 <= H as f32, "{b:?}"); }
        for (i, a) in hits.iter().enumerate() { for b in &hits[i + 1..] {
            let apart = a.0 + a.2 <= b.0 + 0.5 || b.0 + b.2 <= a.0 + 0.5 || a.1 + a.3 <= b.1 + 0.5 || b.1 + b.3 <= a.1 + 0.5;
            assert!(apart, "{a:?} lies on {b:?}");
        } }
    }

    /// every part is on the window, nothing lies on another, and what can't be changed can't be pressed
    #[test]
    fn taken_out_its_file_is_hidden_and_shown_again() {
        let f = "[Desktop Entry]\nName=Chisel\nExec=x\n";
        let g = super::file_as(f, true);
        assert_eq!(g, format!("{f}NoDisplay=true\n"));
        assert_eq!(super::file_as(&g, true), g);
        assert_eq!(super::file_as(&g, false), f);
        assert!(super::removed(&serde_json::json!({ "clicker": { "removed": true } })) && !super::removed(&serde_json::json!({})));
        let v = |gone: bool| serde_json::json!({ "clicker": { "removed": gone }, "desktop": { "menu": { "tiles": ["lock", "clicker"], "rows": ["settings"] } } });
        assert_eq!((crate::menu::desk_layout(&v(false)).0.len(), crate::menu::desk_layout(&v(true)).0.len()), (2, 1));
    }
    #[test]
    fn its_parts_fit_and_only_stop_is_live_while_it_clicks() {
        let key = KeyIs::None;
        let conf = Conf::default();
        for s in [1u32, 2] {
            let (hits, px) = shot(&view(&conf, &key), s);
            assert!(px.iter().any(|b| *b != 0));
            apart(&hits);
            for want in FIELDS.map(Hit::Num).into_iter().chain([Hit::Close, Hit::Start, Hit::Uneven, Hit::Open(Drop::Button), Hit::Open(Drop::Each), Hit::Open(Drop::Delay), Hit::Until, Hit::Here, Hit::There, Hit::Pick, Hit::Keys]) {
                assert!(hits.iter().any(|h| h.4 == want), "{want:?} is missing");
            }
            assert!(!hits.iter().any(|h| h.4 == Hit::Stop));
        }
        for state in [1u8, 2] {
            let (hits, _) = shot(&View { state, left: 3, count: 12, ..view(&conf, &key) }, 1);
            assert_eq!(hits.iter().map(|h| h.4).collect::<Vec<_>>(), vec![Hit::Stop], "state {state}");
            assert_eq!((hits[0].0, hits[0].1, hits[0].2, hits[0].3), go_box(true));
        }
        // held down: how often and how many times mean nothing
        let conf = Conf { kind: Kind::Hold, ..Conf::default() };
        let (hits, _) = shot(&view(&conf, &key), 1);
        for gone in [Hit::Num(Field::Ms), Hit::Num(Field::Times), Hit::Uneven, Hit::Until] { assert!(!hits.iter().any(|h| h.4 == gone), "{gone:?}"); }
        assert!(hits.iter().any(|h| h.4 == Hit::Open(Drop::Each)));
        // (the kernel's mouse can't be put anywhere)
        let (hits, _) = shot(&View { way: 2, ..view(&Conf::default(), &key) }, 1);
        assert!(!hits.iter().any(|h| matches!(h.4, Hit::Pick | Hit::There | Hit::Num(Field::X | Field::Y))) && hits.iter().any(|h| h.4 == Hit::Here));
    }

    /// an open list has the window to itself: its choices, and anywhere else shuts it
    #[test]
    fn an_open_list_is_whole_and_takes_every_press() {
        let (key, conf) = (KeyIs::None, Conf::default());
        for (d, n) in [(Drop::Button, 3), (Drop::Each, 3), (Drop::Delay, clicker::DELAYS.len())] {
            let (hits, _) = shot(&View { open: Some(d), ..view(&conf, &key) }, 1);
            assert_eq!((hits.len(), hits.last().unwrap().4), (n + 1, Hit::Shut), "{d:?}");
            apart(&hits[..n]);
        }
    }

    #[test]
    fn the_key_is_found_in_the_shortcut_list() {
        let list = serde_json::json!({ "items": [
            { "key": "Super+C", "label": "Super + C", "action": "spawn /home/someone/.local/bin/monolith terminal" },
            { "key": "F8", "label": "F8", "action": "spawn /home/someone/.local/bin/monolith clicker toggle", "off": true },
            { "key": "F6", "label": "F6", "action": "spawn \"/home/someone/.local/bin/monolith\" \"clicker\" \"toggle\"" },
            { "key": "F7", "label": "F7", "action": "spawn /home/someone/.local/bin/monolith clicker" },
        ] });
        assert_eq!(key_of(&list), KeyIs::Some("F6".into(), "F6".into()));
        assert_eq!(key_of(&serde_json::json!({ "items": [{ "key": "F7", "action": "spawn monolith clicker" }] })), KeyIs::None);
        assert_eq!(key_of(&serde_json::json!({})), KeyIs::None);
    }

    #[test]
    fn the_words_for_a_speed() {
        assert_eq!(pace_words(100.0), "10 a second");
        assert_eq!(pace_words(2000.0), "every 2 s");
        assert_eq!(pace_words(1500.0), "every 1.5 s");
        assert_eq!(pace_words(60000.0), "every minute");
        assert_eq!(pace_words(150_000.0), "every 2.5 min");
        assert_eq!(pace_words(7_200_000.0), "every 2 h");
        assert_eq!(pace_words(1.0), "1000 a second");
        assert_eq!(clicks_words(1), "1 click");
        assert_eq!(clicks_words(250), "250 clicks");
    }
}
