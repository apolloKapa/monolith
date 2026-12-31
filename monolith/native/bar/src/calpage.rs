//! The Calendar page's month, in its two looks (#78): the grid, and Orbit: the month as a small solar
//! system, a ring for each week, a planet for each day, today the Sun, a moon round the days with events
//! (ics.rs), public holidays in a colour of their own (holidays.rs, #84). Which look, the month shown,
//! the day picked and everything that moves is kept in `Cal`;
//! the keys, the wheel and the Today button work in both. Lengths and curves as the proposal has them,
//! colours and corners the theme's.
//!
//! At rest only the Sun's glow, the moons and the ring round the picked day move: `live` paints them over
//! a kept picture of the page (`base`), some 30 times a second and only while the page shows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use tiny_skia::{Color, FillRule, GradientStop, LineCap, Paint, PathBuilder, PixmapMut, Point, SpreadMode, Stroke, Transform};

use crate::cc::Hit;
use crate::draw::{curve, lerp, lerp_f, mid as id, Painter, OUT_CUBIC, SPRINGY};
use crate::i18n::{tr, trf};
use crate::ics::{civil, day_of, iso_week, month_len, weekday, Day, Item};

const OUT_QUINT: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
const OUT_QUART: [f32; 4] = [0.25, 1.0, 0.5, 1.0];
const IN_SINE: [f32; 4] = [0.12, 0.0, 0.39, 0.0];

/// the dial, in its own units: 540 across, the first ring 116 from the middle, 25 between rings
const DIAL: f32 = 540.0;
const R0: f32 = 116.0;
const DR: f32 = 25.0;
/// how far along its ring a day's number is from its planet, and how many events there are from it
const NUM_T: f32 = 21.0;
const BADGE_T: f32 = 39.0;
const SUN_R: f32 = 13.0;

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// which look: calendar.look, switched on the page itself
pub fn orbit_on() -> bool { crate::settings::current()["calendar"]["look"].as_str() == Some("orbit") }
/// whether anything on Orbit moves when it's left alone
pub fn moves() -> bool { !calm() }
/// nothing moves: animations off, or Reduce motion
fn calm() -> bool { !crate::draw::animations_on() || crate::draw::reduced_motion() }
/// how long since, in ms at the animations' speed (nothing: long ago)
fn el(t: Option<Instant>) -> f32 { t.map_or(1e9, |t| t.elapsed().as_secs_f32() * 1000.0 * crate::draw::anim_speed()) }
fn now() -> Option<Instant> { Some(Instant::now()) }

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// today, and how far into it (0..1)
fn today() -> (Day, f32) {
    let ((h, m, s), _, _) = crate::stats::clock_parts();
    let d = crate::wfaces::today();
    (day_of(d.year, d.mon as u32 + 1, d.mday), (h * 3600 + m * 60 + s) as f32 / 86400.0)
}
/// the month `off` from this one, and its 42 days' first (the Monday on or before its 1st)
fn month_of(off: i32) -> (i32, u32) {
    let (y, m, _) = civil(today().0);
    let mi = y * 12 + m as i32 - 1 + off;
    (mi.div_euclid(12), mi.rem_euclid(12) as u32 + 1)
}
fn first_cell(off: i32) -> Day { let (y, m) = month_of(off); let d = day_of(y, m, 1); d - weekday(d) as i64 }
fn month_name(off: i32) -> String { let (y, m) = month_of(off); format!("{} {y}", tr(MONTHS[m as usize - 1])) }
/// "24 December 2026", as the page's own date
fn long(d: Day) -> String { let (y, m, dd) = civil(d); format!("{dd} {} {y}", tr(MONTHS[m as usize - 1])) }
/// today's weekday, and its date
pub fn today_words() -> (&'static str, String) { let t = today().0; (day_name(t), long(t)) }
fn day_name(d: Day) -> &'static str { tr(DAYS[weekday(d) as usize]) }
fn week_words(d: Day) -> String { trf("Week {}", &[&iso_week(d)]) }
fn count_words(n: usize) -> String { match n { 0 => tr("No events").into(), 1 => tr("1 event").into(), n => trf("{} events", &[&n]) } }
fn when_words(i: &Item) -> String { match i.sec { Some(s) => crate::clockfmt::hm(s / 3600, s / 60 % 60), None => tr("All day").into() } }

/// where a day is on the dial, `rot` degrees turned; the way its number lies from it
fn spot(i: usize, rot: f32) -> ((f32, f32), (f32, f32)) {
    let a = (-90.0 + (i % 7) as f32 * 360.0 / 7.0 + rot).to_radians();
    let r = R0 + (i / 7) as f32 * DR;
    ((DIAL / 2.0 + r * a.cos(), DIAL / 2.0 + r * a.sin()), (-a.sin(), a.cos()))
}
fn turned((x, y): (f32, f32), deg: f32) -> (f32, f32) {
    let (s, c) = deg.to_radians().sin_cos();
    let (dx, dy) = (x - DIAL / 2.0, y - DIAL / 2.0);
    (DIAL / 2.0 + dx * c - dy * s, DIAL / 2.0 + dx * s + dy * c)
}

/// the ring round the day the keys are on: a spring (200 stiff, 24 damped), in small steps
struct Ring { x: f32, y: f32, vx: f32, vy: f32, at: Option<Instant> }
impl Ring {
    fn put(&mut self, (x, y): (f32, f32)) { *self = Ring { x, y, vx: 0.0, vy: 0.0, at: None }; }
    /// a step towards `to`; whether it's still on its way
    fn step(&mut self, to: (f32, f32), secs: f32) -> bool {
        let n = (secs / 0.004).ceil().max(1.0);
        let h = secs / n;
        for _ in 0..n as usize {
            self.vx += (-200.0 * (self.x - to.0) - 24.0 * self.vx) * h; self.x += self.vx * h;
            self.vy += (-200.0 * (self.y - to.1) - 24.0 * self.vy) * h; self.y += self.vy * h;
        }
        let far = (self.x - to.0).abs().max((self.y - to.1).abs()).max(self.vx.abs()).max(self.vy.abs()) > 0.04;
        if !far { self.put(to); }
        far
    }
    fn follow(&mut self, to: (f32, f32)) -> bool {
        if calm() || (self.x, self.y) == to { self.put(to); return false; }
        let t = Instant::now();
        let dt = self.at.map_or(0.0, |a| (t - a).as_secs_f32()).min(0.064) * crate::draw::anim_speed();
        self.at = Some(t);
        self.step(to, dt)
    }
}

/// the month shown, on its way out: since when, and how turned and solid the dial was then
struct Out { at: Instant, rot: f32, a: f32 }

/// one look becoming the other, in ms: every day goes from its square to its planet, or back
const MORPH: f32 = 560.0;
/// since when, how far towards Orbit it was then (0 the grid, 1 Orbit), and the page that goes, as it was
struct Morph { at: Instant, from: f32, old: Option<tiny_skia::Pixmap> }

/// a tooltip going away: whose, since when, how solid it was
type TipWas = Option<(usize, Instant, f32)>;

#[derive(Clone, Copy, PartialEq)]
pub enum Bare { No, New, Old }

pub struct Cal {
    /// the month asked for and the one drawn (months from this one)
    month: i32,
    shown: i32,
    dir: f32,
    out: Option<Out>,
    /// since when the month drawn is in, with the page or by a change of month; `waiting`: the menu isn't there yet
    came: Option<Instant>,
    entrance: bool,
    waiting: bool,
    /// the name over it: since when it changes, the one it was, how solid that was
    title: Option<(Instant, i32, f32)>,
    /// the day picked, the one the card tells of, the one it told of before
    sel: Day,
    sel_at: Option<Instant>,
    picked: bool,
    told: Day,
    told_at: Option<Instant>,
    told_was: Option<Day>,
    /// the cell the keys are on; whether they were used
    focus: usize,
    keys: bool,
    ring: Ring,
    hover: Option<usize>,
    tip: Option<usize>,
    tip_at: Option<Instant>,
    tip_was: TipWas,
    /// the Sun flying home, from where; its beat as it's there; whether it's to fly with this change
    fly: Option<(Instant, (f32, f32))>,
    pulse: Option<Instant>,
    home: bool,
    /// the wheel, not a month's worth yet; when a touchpad last turned one
    wheel: f32,
    wheel_at: Option<Instant>,
    /// what's on the days shown (of which reading, which month)
    on: HashMap<Day, Vec<Item>>,
    on_of: Option<(u64, i32, Day)>,
    /// the public holidays on them (of which country, language and month)
    hol: HashMap<Day, String>,
    hol_of: Option<(String, Day)>,
    /// how big each planet is now, and where the dial is (its left top, its scale): for `live` and the pointer
    size: [f32; 42],
    place: Option<(f32, f32, f32)>,
    /// where its tooltip may be: beside the column
    room: (f32, f32, f32, f32),
    morph: Option<Morph>,
    /// drawn without its days (`days` draws them on their way): the page coming, or the one going
    bare: Bare,
    /// how much of `live` shows
    veil: f32,
    /// (set around a drawing whose moving parts are painted apart, by `live`)
    pub apart: bool,
    /// the page without what moves at rest
    pub base: Vec<u8>,
    /// goes up with each drawing of the page: a waiting frame of an older one does nothing
    pub turn: u32,
    feed: Arc<AtomicBool>,
}
impl Drop for Cal { fn drop(&mut self) { self.feed.store(false, Ordering::Relaxed); } }

impl Cal {
    /// the page not shown: nothing read
    pub fn off() -> Cal {
        let t = today().0;
        let focus = (t - first_cell(0)).clamp(0, 41) as usize;
        Cal { month: 0, shown: 0, dir: 1.0, out: None, came: None, entrance: true, waiting: true, title: None, sel: t, sel_at: None, picked: false, told: t, told_at: None, told_was: None,
            focus, keys: false, ring: Ring { x: 0.0, y: 0.0, vx: 0.0, vy: 0.0, at: None }, hover: None, tip: None, tip_at: None, tip_was: None, fly: None, pulse: None, home: false, wheel: 0.0, wheel_at: None,
            on: HashMap::new(), on_of: None, hol: HashMap::new(), hol_of: None, size: [1.0; 42], place: None, room: (0.0, 0.0, 0.0, 0.0), morph: None, bare: Bare::No, veil: 1.0, apart: false, base: Vec::new(), turn: 0, feed: Arc::new(AtomicBool::new(false)) }
    }
    /// the page coming up: the events' files looked at while it shows
    pub fn new() -> Cal {
        let mut c = Cal::off();
        c.ring.put(spot(c.focus, 0.0).0);
        c.feed = Arc::new(AtomicBool::new(true));
        crate::ics::watch(c.feed.clone());
        c
    }

    fn day(&self, i: usize) -> Day { first_cell(self.shown) + i as i64 }
    fn cell(&self, d: Day) -> Option<usize> { usize::try_from(d - first_cell(self.shown)).ok().filter(|i| *i < 42) }
    fn events(&self, d: Day) -> &[Item] { self.on.get(&d).map_or(&[], |l| l.as_slice()) }
    fn holiday(&self, d: Day) -> Option<&str> { self.hol.get(&d).map(|n| n.as_str()) }

    // ── what's asked of it ──

    /// `by` months on
    fn go(&mut self, by: i32) {
        let to = (self.month + by).clamp(-12_000, 12_000);
        if to == self.month { return; }
        let (said, _, a) = self.title_now();
        let dir = if to > self.month { 1.0 } else { -1.0 };
        // (the dial on its way out one way and asked for the other: from where it is, back)
        if dir != self.dir && orbit_on() && self.out.as_ref().is_some_and(|o| o.at <= Instant::now()) { let (rot, a) = self.turn_now(); self.out = Some(Out { at: Instant::now(), rot, a }); }
        self.dir = dir;
        // (the looks still changing: after that)
        let when = Instant::now() + self.morph_left();
        self.title = Some((when, said, a));
        // (the same day of it, or its last)
        let (y, m) = month_of(to);
        self.sel = day_of(y, m, civil(self.sel).2.min(month_len(y, m)));
        self.month = to;
        self.home = false;
        self.set_tip(None);
        if self.out.is_none() { let (rot, a) = if orbit_on() { self.turn_now() } else { (0.0, self.slide_now().1) }; self.out = Some(Out { at: when, rot, a }); }
    }
    /// back to today: the Sun flies there from another month
    pub fn to_today(&mut self) {
        let t = today().0;
        if self.month != 0 || self.shown != 0 {
            self.go(-self.month);
            self.sel = t;
            self.home = true;
            return;
        }
        if let Some(i) = self.cell(t) { self.focus = i; self.pick(i); }
        self.pulse = now();
    }
    /// a day picked: its ring, the card
    pub fn pick(&mut self, i: usize) {
        if self.out.is_some() { return; }
        self.focus = i.min(41);
        self.sel = self.day(self.focus);
        self.picked = true;
        self.sel_at = now();
        self.set_tip(Some(self.focus));
        self.tell(self.sel);
    }
    fn tell(&mut self, d: Day) { if d != self.told { self.told_was = Some(self.told); self.told = d; self.told_at = now(); } }
    pub fn step(&mut self, by: i32) { self.go(by); }

    /// a key of its own; whether it was one
    pub fn key(&mut self, k: smithay_client_toolkit::seat::keyboard::Keysym) -> bool {
        use smithay_client_toolkit::seat::keyboard::Keysym as K;
        let by = match k {
            K::Right | K::KP_Right => 1, K::Left | K::KP_Left => -1, K::Down | K::KP_Down => 7, K::Up | K::KP_Up => -7,
            K::Page_Up | K::KP_Page_Up => { self.go(-1); return true; }
            K::Page_Down | K::KP_Page_Down | K::n | K::N => { self.go(1); return true; }
            K::t | K::T => { self.to_today(); return true; }
            K::Return | K::KP_Enter => { self.keys = true; self.pick(self.focus); return true; }
            K::d | K::D => { self.keys = true; self.pick((self.focus + 1) % 42); return true; }
            _ => return false,
        };
        self.keys = true;
        if self.out.is_none() { self.focus = (self.focus as i32 + by).rem_euclid(42) as usize; self.set_tip(Some(self.focus)); }
        true
    }
    /// whether a key would be one of its own
    pub fn takes(k: smithay_client_toolkit::seat::keyboard::Keysym) -> bool {
        use smithay_client_toolkit::seat::keyboard::Keysym as K;
        matches!(k, K::Right | K::KP_Right | K::Left | K::KP_Left | K::Down | K::KP_Down | K::Up | K::KP_Up | K::Page_Up | K::KP_Page_Up | K::Page_Down | K::KP_Page_Down | K::n | K::N | K::t | K::T | K::Return | K::KP_Enter | K::d | K::D)
    }
    /// the wheel turned `n` notches, or a touchpad moved `px`: a month each notch, or each 60 pixels
    /// and not more than a few a second (a swipe went through a year)
    pub fn wheeled(&mut self, n: f32, px: f32) -> bool {
        let pad = n == 0.0;
        if pad && el(self.wheel_at) < 260.0 { return false; }
        let d = if pad { px / 60.0 } else { n };
        if d * self.wheel < 0.0 { self.wheel = 0.0; }
        self.wheel += d;
        if self.wheel.abs() < 0.99 { return false; }
        let by = self.wheel.signum() as i32;
        self.wheel = 0.0;
        if pad { self.wheel_at = now(); }
        self.go(by);
        true
    }
    // ── one look becoming the other ──

    /// how far towards Orbit it is now, while it changes. Turned back half-way, it goes back from there
    fn morph_q(&self) -> Option<f32> {
        let m = self.morph.as_ref()?;
        let t = el(Some(m.at)) / MORPH;
        let q = if orbit_on() { m.from + t } else { m.from - t };
        (0.0..=1.0).contains(&q).then_some(q)
    }
    fn morph_left(&self) -> std::time::Duration {
        let left = self.morph_q().map_or(0.0, |q| if orbit_on() { 1.0 - q } else { q });
        std::time::Duration::from_secs_f32(left * MORPH / 1000.0 / crate::draw::anim_speed().max(0.05))
    }
    /// before a drawing: how far it is, None when it's there. `not`: the menu itself is on its way, no change of looks
    pub fn morph_now(&mut self, not: bool) -> Option<f32> {
        let q = self.morph_q().filter(|_| !not && !calm());
        if q.is_none() { self.morph = None; self.bare = Bare::No; self.veil = 1.0; }
        q
    }
    /// the page that goes isn't drawn yet; it, drawn; and it taken for a drawing and put back
    pub fn wants_old(&self) -> bool { self.morph.as_ref().is_some_and(|m| m.old.is_none()) }
    pub fn old(&mut self) -> Option<&mut Option<tiny_skia::Pixmap>> { self.morph.as_mut().map(|m| &mut m.old) }
    pub fn set_bare(&mut self, b: Bare) { self.bare = b; }

    /// the look switched (the setting is already the new one): its days go to their places in it
    pub fn relook(&mut self) {
        // (on its way already: the setting says the other way now, so what it was is worked out so)
        let from = self.morph.take().map(|m| { let t = el(Some(m.at)) / MORPH; if orbit_on() { m.from - t } else { m.from + t } }.clamp(0.0, 1.0)).unwrap_or(if orbit_on() { 0.0 } else { 1.0 });
        self.morph = (!calm()).then(|| Morph { at: Instant::now(), from, old: None });
        self.shown = self.month;
        self.out = None;
        self.title = None;
        self.entrance = true;
        self.waiting = false;
        (self.came, self.pulse, self.sel_at) = (None, None, None);
        self.fly = None;
        self.place = None;
        self.set_tip(None);
        self.focus = self.cell(self.sel).unwrap_or(0);
        self.ring.put(spot(self.focus, 0.0).0);
        self.tell(self.sel);
        self.told_at = None;
        self.base = Vec::new();
    }
    /// the day under the pointer on the dial: the nearest, up to 19 from it
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        let (ox, oy, k) = self.place?;
        let (vx, vy) = ((x - ox) / k, (y - oy) / k);
        (0..42).map(|i| { let p = spot(i, 0.0).0; (i, (p.0 - vx).hypot(p.1 - vy)) }).filter(|d| d.1 <= 19.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|d| d.0)
    }

    fn tip_a(&self) -> f32 { if self.tip.is_some() { if calm() { 1.0 } else { curve(OUT_CUBIC, el(self.tip_at) / 140.0) } } else { 0.0 } }
    fn set_tip(&mut self, to: Option<usize>) {
        if to == self.tip { return; }
        if let Some(i) = self.tip { self.tip_was = Some((i, Instant::now(), self.tip_a())); }
        self.tip = to;
        self.tip_at = now();
    }

    // ── where everything is now ──

    /// before a drawing: what's due since the last one. `opening`: the menu itself is still coming in
    fn poll(&mut self, opening: bool, hover: Option<usize>) {
        if self.waiting && !opening {
            self.waiting = false;
            self.came = if orbit_on() { now() } else { None };
            self.pulse = self.came;
        }
        if calm() {
            if self.out.is_some() || self.shown != self.month { self.arrive(); }
            (self.came, self.title, self.sel_at, self.told_at, self.told_was, self.tip_was, self.fly, self.pulse) = (None, None, None, None, None, None, None, None);
            self.waiting = false;
        } else if self.out.as_ref().is_some_and(|o| el(Some(o.at)) >= 250.0) { self.arrive(); self.came = now(); }
        // (the days on their way: nothing said of the one under the pointer yet)
        if self.morph.is_some() { self.hover = None; }
        else if hover != self.hover { self.hover = hover; if self.out.is_none() { self.set_tip(hover); } }
        if self.fly.is_some_and(|f| el(Some(f.0)) >= 720.0) { self.fly = None; self.pulse = now(); }
        let of = (crate::ics::GEN.load(Ordering::Relaxed), self.shown, first_cell(self.shown));
        if self.on_of != Some(of) {
            self.on = crate::ics::book().map(|b| crate::ics::days(&b.events, of.2, of.2 + 41, &crate::ics::here)).unwrap_or_default();
            self.on_of = Some(of);
        }
        let of = (crate::holidays::stamp(), of.2);
        if self.hol_of.as_ref() != Some(&of) { self.hol = crate::holidays::days(of.1, of.1 + 41); self.hol_of = Some(of); }
    }
    /// the month asked for is the one drawn from here
    fn arrive(&mut self) {
        let was = self.sun_at(self.out.as_ref().map_or(0.0, |_| 50.0 * self.dir));
        self.out = None;
        self.shown = self.month;
        self.entrance = false;
        self.sel_at = None;
        self.focus = self.cell(self.sel).unwrap_or(0);
        self.ring.put(spot(self.focus, 0.0).0);
        self.tell(self.sel);
        self.fly = (self.home && !calm()).then(|| (Instant::now(), was));
        // (the pointer still over a day: nothing said of it until it goes to another, each month
        // the wheel went through put a tooltip up)
        self.set_tip(None);
    }
    /// the dial's turn (degrees) and how solid it is: on to the next month one way, back to the
    /// one before the other
    fn turn_now(&self) -> (f32, f32) {
        if self.waiting { return (-18.0, 0.0); }
        if let Some(o) = &self.out { let k = curve(IN_SINE, el(Some(o.at)) / 250.0); return (lerp_f(o.rot, 50.0 * self.dir, k), o.a * (1.0 - k)); }
        let t = el(self.came);
        if self.entrance { (-18.0 * (1.0 - curve(OUT_QUINT, t / 650.0)), curve(OUT_CUBIC, t / 320.0)) }
        else { (-50.0 * self.dir * (1.0 - curve(SPRINGY, t / 500.0)), curve(OUT_CUBIC, t / 260.0)) }
    }
    /// the grid's: how far aside, and how solid
    fn slide_now(&self) -> (f32, f32) {
        if let Some(o) = &self.out { let k = curve(IN_SINE, el(Some(o.at)) / 250.0); return (-20.0 * self.dir * k, o.a * (1.0 - k)); }
        if self.entrance { return (0.0, 1.0); }
        let k = curve(OUT_QUART, el(self.came) / 400.0);
        (20.0 * self.dir * (1.0 - k), k)
    }
    /// the month's name: which, how far aside, how solid
    fn title_now(&self) -> (i32, f32, f32) {
        let Some((at, was, a)) = self.title else { return (self.month, 0.0, 1.0) };
        let e = el(Some(at));
        if e < 180.0 { let k = curve(IN_SINE, e / 180.0); return (was, -20.0 * self.dir * k, a * (1.0 - k)); }
        let k = curve(OUT_QUART, (e - 180.0) / 400.0);
        (self.month, 20.0 * self.dir * (1.0 - k), k)
    }
    /// where the Sun rests (its day's planet, else the middle), the dial `rot` turned
    fn sun_at(&self, rot: f32) -> (f32, f32) { self.cell(today().0).map_or((DIAL / 2.0, DIAL / 2.0), |i| spot(i, rot).0) }
    fn sun_a(&self) -> f32 {
        if self.waiting { return 0.0; }
        if let Some(o) = &self.out { return if self.home { 1.0 } else { 1.0 - curve(IN_SINE, el(Some(o.at)) / 250.0) }; }
        if self.home { 1.0 } else { curve(OUT_CUBIC, el(self.came) / if self.entrance { 320.0 } else { 250.0 }) }
    }
    /// something on it is on its way: drawn every frame till it's there
    fn busy(&self) -> bool {
        let orbit = orbit_on();
        self.morph.is_some() || self.out.is_some() || el(self.came) < if orbit { 960.0 } else { 420.0 } || self.title.is_some_and(|t| el(Some(t.0)) < 600.0) || el(self.sel_at) < 260.0 || el(self.told_at) < 720.0
            || el(self.tip_at) < 190.0 || self.tip_was.is_some_and(|t| el(Some(t.1)) < 150.0) || (orbit && (self.fly.is_some() || el(self.pulse) < 620.0))
    }
}

// ── drawing ──

fn paint_of(c: Color) -> Paint<'static> { let mut p = Paint::default(); p.set_color(c); p.anti_alias = true; p }
fn disc(pm: &mut PixmapMut, x: f32, y: f32, r: f32, c: Color) {
    if r <= 0.05 || c.alpha() <= 0.002 { return; }
    if let Some(path) = PathBuilder::from_circle(x, y, r) { pm.fill_path(&path, &paint_of(c), FillRule::Winding, Transform::identity(), None); }
}
fn hoop(pm: &mut PixmapMut, x: f32, y: f32, r: f32, w: f32, c: Color) {
    if r <= 0.05 || c.alpha() <= 0.002 { return; }
    if let Some(path) = PathBuilder::from_circle(x, y, r) { pm.stroke_path(&path, &paint_of(c), &Stroke { width: w, ..Default::default() }, Transform::identity(), None); }
}
/// words in the middle of a place (px as asked, to half a pixel: a number growing with its planet
/// asked for a new size of every digit each frame)
#[allow(clippy::too_many_arguments)]
fn mid_text(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, y: f32, px: f32, c: Color, k: u8) {
    let px = (px * 2.0).round() / 2.0;
    if px < 2.0 || c.alpha() <= 0.01 { return; }
    let w = p.width_k(t, px, k);
    p.text_k(pm, t, x - w / 2.0, y, px, c, k);
}

struct Inks { hol: Color, text: Color, sub: Color, accent: Color, on: Color, card: Color, high: Color, control: Color }
fn inks(p: &Painter) -> Inks {
    let c = &p.colors;
    Inks { hol: crate::holidays::ink(c), text: c.text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), accent: c.accent, on: c.m("on_primary", (0, 0, 0), 1.0), card: c.m("surface_container", (5, 5, 5), 1.0),
        high: c.m("surface_container_high", (26, 26, 26), 1.0), control: c.m("surface_container_highest", (42, 42, 42), 1.0) }
}

/// the two looks' switch, at the right of the page's title: the grid, the dial; before it the public
/// holidays' button (to their setting, its flag in their colour while they're shown). Its left edge
#[allow(clippy::too_many_arguments)]
pub fn switch(p: &mut Painter, pm: &mut PixmapMut, right: f32, mid: f32, s: f32, v: &crate::cc::View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    let c = inks(p);
    let orbit = orbit_on();
    let (w, h, seg) = (76.0, 34.0, 34.0);
    let (x, y) = (right - w, mid - h / 2.0);
    let mut mo = v.motion.borrow_mut();
    Painter::outlined(pm, x * s, y * s, w * s, h * s, 10.0 * s, c.high, s.max(1.0), p.colors.hair);
    let g = mo.to(id("callook", 0), orbit as u8 as f32, 260.0, OUT_CUBIC);
    let sx = |i: f32| x + 4.0 + i * seg;
    crate::draw::capped(crate::draw::theme_corner(h - 8.0, -2.0) * s, || Painter::pill(pm, sx(g) * s, (y + 4.0) * s, seg * s, (h - 8.0) * s, 8.0 * s, c.accent));
    for i in 0..2 {
        let on = lerp(c.sub, c.on, 1.0 - (g - i as f32).abs().min(1.0));
        let hk = mo.to(id("callookh", i), (v.hover == Some(Hit::CalLook(i == 1)) && orbit != (i == 1)) as u8 as f32, 150.0, OUT_CUBIC);
        let ink = lerp(on, c.text, hk);
        let cx = sx(i as f32) + seg / 2.0;
        if i == 0 { crate::cc::glyph_f(p, pm, "calendar_month", cx, mid, 17.0, ink, s, false); }
        else {
            // (a sun, a ring round it and a planet on that: no icon of the set says it)
            disc(pm, cx * s, mid * s, 2.6 * s, ink);
            hoop(pm, cx * s, mid * s, 7.0 * s, 1.4 * s, ink);
            disc(pm, (cx + 4.95) * s, (mid - 4.95) * s, 2.3 * s, ink);
        }
        hits.push((sx(i as f32), y, seg, h, Hit::CalLook(i == 1)));
    }
    let fx = x - 8.0 - h;
    let hk = mo.to(id("calflag", 0), (v.hover == Some(Hit::CalHolidays)) as u8 as f32, 150.0, OUT_CUBIC);
    Painter::outlined(pm, fx * s, y * s, h * s, h * s, 10.0 * s, lerp(c.high, c.control, hk), s.max(1.0), p.colors.hair);
    let on = crate::holidays::country(&crate::settings::current()).is_some();
    crate::cc::glyph_f(p, pm, "flag", fx + h / 2.0, mid, 18.0, lerp(if on { c.hol } else { c.sub }, c.text, hk * 0.5), s, on);
    hits.push((fx, y, h, h, Hit::CalHolidays));
    fx
}

/// the button back to today: there only while another month is shown
#[allow(clippy::too_many_arguments)]
fn today_chip(p: &mut Painter, pm: &mut PixmapMut, x: f32, mid: f32, from_right: bool, s: f32, cal: &Cal, v: &crate::cc::View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let on = cal.month != 0;
    let mut mo = v.motion.borrow_mut();
    let k = mo.to(id("caltoday", 0), on as u8 as f32, 250.0, OUT_CUBIC);
    if k <= 0.01 { return; }
    let c = inks(p);
    let t = tr("Today");
    let w = (p.width_k(t, 11.5 * s, 5) / s + 22.0).max(36.0);
    let x = if from_right { x - w } else { x };
    let y = mid - 14.0 - 2.0 * (1.0 - k);
    let hk = mo.to(id("caltoday", 1), (v.hover == Some(Hit::MonthToday)) as u8 as f32, 150.0, OUT_CUBIC);
    Painter::outlined(pm, x * s, y * s, w * s, 28.0 * s, 14.0 * s, alpha(lerp(c.high, c.accent, 0.22 + 0.12 * hk), k), s.max(1.0), alpha(c.accent, (0.6 + 0.4 * hk) * k));
    p.text_k(pm, t, (x + 11.0) * s, (y + 14.0) * s, 11.5 * s, alpha(c.text, k), 5);
    if on { hits.push((x, y, w, 28.0, Hit::MonthToday)); }
}

/// `edge`: a thin line round them (on the panel itself, whose colour is nearly theirs)
#[allow(clippy::too_many_arguments)]
fn chevrons(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, gap: f32, edge: bool, s: f32, v: &crate::cc::View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let c = inks(p);
    for (k, (ic, hit)) in [("chevron_left", Hit::MonthPrev), ("chevron_right", Hit::MonthNext)].into_iter().enumerate() {
        let bx = x + k as f32 * (34.0 + gap);
        let h = v.motion.borrow_mut().to(id("calchev", k), (v.hover == Some(hit)) as u8 as f32, 150.0, OUT_CUBIC);
        Painter::outlined(pm, bx * s, y * s, 34.0 * s, 34.0 * s, 10.0 * s, lerp(c.high, c.control, h), if edge { s.max(1.0) } else { 0.0 }, p.colors.hair);
        crate::cc::glyph(p, pm, ic, bx + 17.0, y + 17.0, 20.0, c.text, s);
        hits.push((bx, y, 34.0, 34.0, hit));
    }
}

/// how far the day and the year are, a bar each
#[allow(clippy::too_many_arguments)]
pub fn bars(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, a: f32) {
    let c = inks(p);
    let (t, f) = today();
    let y0 = civil(t).0;
    let (n, all) = (t - day_of(y0, 1, 1) + 1, day_of(y0 + 1, 1, 1) - day_of(y0, 1, 1));
    let mut by = y;
    for (label, val, note) in [("Day", f, format!("{}%", (f * 100.0).round())), ("Year", n as f32 / all as f32, format!("{n} / {all}"))] {
        by += 8.0;
        p.text_k(pm, label, x * s, (by + 7.0) * s, 11.0 * s, alpha(c.sub, a), 0);
        let nw = p.width_k(&note, 11.0 * s, 0) / s;
        p.text_k(pm, &note, (x + w - nw) * s, (by + 7.0) * s, 11.0 * s, alpha(c.sub, a), 0);
        by += 18.5;
        Painter::pill(pm, x * s, by * s, w * s, 6.0 * s, 3.0 * s, alpha(c.control, a));
        Painter::pill(pm, x * s, by * s, (w * val).max(1.0) * s, 6.0 * s, 3.0 * s, alpha(c.accent, a));
        by += 6.0;
    }
}

/// the big clock, as the bar's says it (12-hour: a small AM or PM low after it); `mid`: its digits' middle
pub fn clock(p: &mut Painter, pm: &mut PixmapMut, x: f32, mid: f32, s: f32, v: &crate::cc::View) {
    let c = inks(p);
    let ((h, m, _), _, _) = crate::stats::clock_parts();
    let h12 = crate::clockfmt::h12();
    let t = if h12 { format!("{}:{m:02}", crate::clockfmt::twelve(h)) } else { format!("{h:02}:{m:02}") };
    // (its digits fade as they change, the menu drawn each frame meanwhile)
    crate::digitfade::scoped(Some(crate::digitfade::HUB), || crate::digitfade::text_k(p, pm, !h12 as u32, &t, (x - 2.0) * s, mid * s, 64.0 * s, c.text, 0));
    if h12 {
        let tw = p.width_k(&t, 64.0 * s, 0) / s;
        p.text_k(pm, crate::clockfmt::ap(h), (x - 2.0 + tw + 8.0) * s, (mid + 16.0) * s, 20.0 * s, c.sub, 0);
    }
    if crate::digitfade::moving() { v.motion.borrow_mut().moving = true; }
}

// ── the grid ──

/// the days' squares on the month's card: where the inside begins, a square's size
struct Cells { ix: f32, iy: f32, iw: f32, gy: f32, cw: f32, rh: f32 }
const HEAD: f32 = 14.5;
impl Cells {
    fn of((mx, top, mw, mh): (f32, f32, f32, f32)) -> Cells {
        let mp = crate::draw::pad_in(20.0, mw, mh, 14.0);
        let iw = mw - 2.0 * mp;
        let gh = mh - 2.0 * mp - 34.0 - 6.0;
        Cells { ix: mx + mp, iy: top + mp, iw, gy: top + mp + 40.0, cw: (iw - 12.0) / 7.0, rh: (gh - HEAD - 6.0 * 2.0) / 6.0 }
    }
    fn at(&self, i: usize) -> (f32, f32) { (self.ix + (i % 7) as f32 * (self.cw + 2.0), self.gy + HEAD + 2.0 + (i / 7) as f32 * (self.rh + 2.0)) }
    fn r(&self) -> f32 { (self.rh / 2.0).min(12.0) }
}

fn smooth(x: f32) -> f32 { let t = x.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// how solid each look's page is that far towards Orbit
pub fn grid_a(q: f32) -> f32 { 1.0 - smooth(q / 0.68) }
pub fn orbit_a(q: f32) -> f32 { smooth((q - 0.2) / 0.65) }

/// the 42 days between the grid (`month`: its card) and Orbit (`page`: its page's size and top), `q`
/// of the way there: one a little after another, each on a bend round the dial's middle. What lives
/// on Orbit comes in at the end
pub fn days(p: &mut Painter, pm: &mut PixmapMut, month: (f32, f32, f32, f32), page: (f32, f32, f32), q: f32, s: f32, cal: &RefCell<Cal>) {
    let mut cal = cal.borrow_mut();
    let cal = &mut *cal;
    let c = inks(p);
    let g = Cells::of(month);
    let ((ox, oy, k), _) = dial_at(page);
    let u = k * s;
    let t = today().0;
    let this = month_of(cal.shown).1;
    let far = |i: usize| { let d = (i / 7) as f32 * 0.035 + (i % 7) as f32 * 0.012; curve([0.5, 0.0, 0.35, 1.0], (q - d) / 0.75) };
    // (today over the others)
    let order = (0..42).filter(|i| cal.day(*i) != t).chain(cal.cell(t));
    for i in order {
        let d = cal.day(i);
        let z = far(i);
        let (gx, gy) = { let (x, y) = g.at(i); ((x + g.cw / 2.0) * s, (y + g.rh / 2.0) * s) };
        let (at, way) = spot(i, -48.0 * (1.0 - z));
        let mix = |a: f32, b: f32| lerp_f(a, b, z);
        let (x, y) = (mix(gx, ox * s + at.0 * u), mix(gy, oy * s + at.1 * u));
        let sib = civil(d).1 != this;
        let hol = cal.holiday(d).is_some();
        let n = civil(d).2.to_string();
        let ev = cal.events(d).len();
        // (a square's box closing in on its planet)
        let bx = |r_to: f32, less: f32| { let (w, h) = (mix((g.cw - less) * s, 2.0 * r_to), mix((g.rh - less) * s, 2.0 * r_to)); (x - w / 2.0, y - h / 2.0, w, h, mix((g.r() - less / 2.0).max(2.0) * s, r_to)) };
        if d == t {
            if hol { let b = bx(SUN_R * u, 3.0); Painter::outlined(pm, b.0, b.1, b.2, b.3, b.4, alpha(lerp(c.high, c.hol, 0.2), 1.0 - z), 1.5 * s, alpha(c.hol, 1.0 - z)); }
            let b = bx(SUN_R * u, if hol { 9.0 } else { 0.0 });
            Painter::pill_plain(pm, b.0, b.1, b.2, b.3, b.4, c.accent);
            mid_text(p, pm, &n, x, y, mix(13.0 * s, 10.5 * u), c.on, 5);
        } else {
            let da = if sib { 0.45 } else { 1.0 };
            if hol { let b = bx(8.0 * u, 0.0); Painter::outlined(pm, b.0, b.1, b.2, b.3, b.4, alpha(lerp(c.high, c.hol, 0.2), da * (1.0 - z)), 1.5 * s, alpha(c.hol, 0.75 * da * (1.0 - z))); }
            if hol { disc(pm, x, y, 8.0 * u * z, alpha(c.hol, da)); } else if d < t { disc(pm, x, y, 7.0 * u * z, alpha(lerp(c.sub, c.text, 0.45), da * z)); } else { hoop(pm, x, y, 7.0 * u * z, 1.5 * u * z, alpha(c.sub, da * z)); }
            let ink = if hol { c.hol } else { c.text };
            mid_text(p, pm, &n, x + way.0 * NUM_T * u * z, y + way.1 * NUM_T * u * z, mix(13.0 * s, 11.0 * u), alpha(ink, if sib { mix(if hol { 0.6 } else { 0.45 }, 0.55) } else { 1.0 }), if hol || z > 0.5 { 5 } else { 0 });
        }
        // (its events: the square's dots, the planet's number)
        if ev > 0 {
            let da = if sib && d != t { 0.45 } else { 1.0 };
            let e = ev.min(3);
            for j in 0..e { disc(pm, x + (j as f32 - (e - 1) as f32 / 2.0) * 6.0 * s * (1.0 - z), y + (g.rh / 2.0 - 5.0) * s * (1.0 - z), 1.8 * s * (1.0 - z), alpha(if d == t { c.on } else { c.accent }, da * (1.0 - z))); }
            badge(p, pm, (x + way.0 * BADGE_T * u * z, y + way.1 * BADGE_T * u * z), u * z, ev, da * z, &c);
        }
    }
    // (the Sun's light, the moons, the ring round the day picked)
    cal.veil = smooth((q - 0.7) / 0.3);
    if cal.veil > 0.004 {
        let was = cal.place.replace((ox, oy, k));
        live(p, pm, s, cal);
        cal.place = was;
    }
}
/// how many events a planet has, beside it
fn badge(p: &mut Painter, pm: &mut PixmapMut, (x, y): (f32, f32), u: f32, n: usize, a: f32, c: &Inks) {
    disc(pm, x, y, 6.6 * u, alpha(c.card, a));
    hoop(pm, x, y, 6.6 * u, u, alpha(c.accent, 0.6 * a));
    mid_text(p, pm, &if n > 9 { "9+".to_string() } else { n.to_string() }, x, y, if n > 9 { 7.0 } else { 8.5 } * u, alpha(c.accent, a), 3);
}

/// the grid's card: the month's name, today and the chevrons, the 42 days
#[allow(clippy::too_many_arguments)]
pub fn grid(p: &mut Painter, pm: &mut PixmapMut, (mx, top, mw, mh): (f32, f32, f32, f32), s: f32, v: &crate::cc::View, opening: bool, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let mut cal = v.cal.borrow_mut();
    let cal = &mut *cal;
    let hover = match v.hover { Some(Hit::CalDay(i)) => Some(i), _ => None };
    cal.poll(opening, hover);
    cal.place = None;
    let c = inks(p);
    let faint = alpha(c.text, 0.45);
    crate::draw::capped(crate::draw::card_corner(20.0, mw, mh) * s, || Painter::pill(pm, mx * s, top * s, mw * s, mh * s, 20.0 * s, c.card));
    let g = Cells::of((mx, top, mw, mh));
    let Cells { ix, iy, iw, gy, cw, rh } = g;
    let (said, dx, a) = cal.title_now();
    p.text_k(pm, &month_name(said), (ix + 6.0 + dx) * s, (iy + 17.0) * s, 16.0 * s, alpha(c.text, a), 5);
    chevrons(p, pm, ix + iw - 72.0, iy, 4.0, false, s, v, hits);
    today_chip(p, pm, ix + iw - 72.0 - 8.0, iy + 17.0, true, s, cal, v, hits);
    for (i, l) in crate::cc::day_heads().iter().enumerate() {
        let px = crate::cc::fit_px(p, l, 11.0, cw - 2.0, s);
        let lw = p.width_k(l, px * s, 0) / s;
        p.text_k(pm, l, (ix + i as f32 * (cw + 2.0) + (cw - lw) / 2.0) * s, (gy + HEAD / 2.0) * s, px * s, c.sub, 0);
    }
    let (dx, a) = cal.slide_now();
    let t = today().0;
    let this = month_of(cal.shown).1;
    let r = g.r();
    let at = |i: usize| g.at(i);
    for i in 0..42 {
        let d = cal.day(i);
        let (x, y) = at(i);
        if cal.bare != Bare::No { hits.push((x, y, cw + 2.0, rh + 2.0, Hit::CalDay(i))); continue; }
        let x = x + dx;
        let is = d == t;
        // (another month's days are dim)
        let da = if civil(d).1 == this { a } else { a * 0.45 };
        let hol = cal.holiday(d).is_some();
        // (a holiday: its own colour round it and in it; today as well: the ring round today's own, in
        // a little so the picked day's fits round it)
        let o = if is { 1.5 } else { 0.0 };
        if hol { Painter::outlined(pm, (x + o) * s, (y + o) * s, (cw - 2.0 * o) * s, (rh - 2.0 * o) * s, (r - o).max(2.0) * s, alpha(lerp(c.high, c.hol, 0.2), da), 1.5 * s, alpha(c.hol, if is { da } else { 0.75 * da })); }
        if is { let k = if hol { 4.5 } else { 0.0 }; Painter::pill(pm, (x + k) * s, (y + k) * s, (cw - 2.0 * k) * s, (rh - 2.0 * k) * s, (r - k).max(2.0) * s, alpha(c.accent, a)); }
        let hk = v.motion.borrow_mut().to(id("calday", i), (cal.hover == Some(i) && !is) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.01 { Painter::pill(pm, x * s, y * s, cw * s, rh * s, r * s, if hol { alpha(c.hol, 0.18 * a * hk) } else { alpha(c.high, a * hk) }); }
        let n = civil(d);
        let col = if is { alpha(c.on, a) } else if hol { alpha(c.hol, if n.1 == this { a } else { a * 0.6 }) } else { alpha(if n.1 == this { c.text } else { faint }, a) };
        let k = if is || hol { 5 } else { 0 };
        let n = n.2.to_string();
        let tw = p.width_k(&n, 13.0 * s, k) / s;
        p.text_k(pm, &n, (x + (cw - tw) / 2.0) * s, (y + rh / 2.0) * s, 13.0 * s, col, k);
        // (a dot for each event, up to three)
        let ev = cal.events(d).len().min(3);
        for e in 0..ev { disc(pm, (x + cw / 2.0 + (e as f32 - (ev - 1) as f32 / 2.0) * 6.0) * s, (y + rh - 5.0) * s, 1.8 * s, alpha(if is { c.on } else { c.accent }, if d == t || month_of(cal.shown).1 == civil(d).1 { a } else { a * 0.45 })); }
        if cal.out.is_none() { hits.push((at(i).0, y, cw + 2.0, rh + 2.0, Hit::CalDay(i))); }
    }
    // (the day picked, and the one the keys are on, once they're used)
    if let Some(i) = cal.cell(cal.sel).filter(|_| cal.picked && cal.sel == cal.told && cal.out.is_none()) {
        let k = a * if calm() { 1.0 } else { curve(OUT_CUBIC, el(cal.sel_at) / 250.0) };
        let (x, y) = at(i);
        Painter::edge_only(pm, (x + dx - 1.0) * s, (y - 1.0) * s, (cw + 2.0) * s, (rh + 2.0) * s, (r + 1.0) * s, 2.0 * s, alpha(if cal.sel == t { c.text } else { c.accent }, k));
    }
    if cal.keys && cal.out.is_none() {
        let (x, y) = at(cal.focus);
        let mut mo = v.motion.borrow_mut();
        let (x, y) = (mo.to(id("calfocus", 0), x, 200.0, OUT_CUBIC), mo.to(id("calfocus", 1), y, 200.0, OUT_CUBIC));
        Painter::edge_only(pm, (x + dx - 3.0) * s, (y - 3.0) * s, (cw + 6.0) * s, (rh + 6.0) * s, (r + 3.0) * s, 1.5 * s, alpha(c.accent, 0.6 * a));
    }
    if cal.busy() { v.motion.borrow_mut().moving = true; }
}

/// the grid's tooltip, over everything: only a day that has something on it says it
pub fn grid_tip(p: &mut Painter, pm: &mut PixmapMut, page: (f32, f32, f32, f32), (mx, top, mw, mh): (f32, f32, f32, f32), s: f32, v: &crate::cc::View) {
    let cal = v.cal.borrow();
    if cal.bare != Bare::No { return; }
    let g = Cells::of((mx, top, mw, mh));
    let has = |i: &usize| { let d = cal.day(*i); !cal.events(d).is_empty() || cal.holiday(d).is_some() };
    tips(p, pm, s, &cal, page, &|i| { let (x, y) = g.at(i); (x + g.cw / 2.0, y + g.rh / 2.0, g.cw / 2.0 - 8.0, 8.0) }, &has);
}

// ── the tooltip ──

/// the tooltip there is and the one going, each beside its day: `at` gives the day's place and how far to keep off it
#[allow(clippy::too_many_arguments)]
fn tips(p: &mut Painter, pm: &mut PixmapMut, s: f32, cal: &Cal, room: (f32, f32, f32, f32), at: &dyn Fn(usize) -> (f32, f32, f32, f32), has: &dyn Fn(&usize) -> bool) {
    if let Some((i, t, a)) = cal.tip_was.filter(|w| has(&w.0) && cal.tip != Some(w.0)) {
        let k = a * (1.0 - curve(OUT_CUBIC, el(Some(t)) / 140.0));
        if k > 0.01 { tip(p, pm, s, cal, i, k, 3.0 * (1.0 - k), room, at(i)); }
    }
    if let Some(i) = cal.tip.filter(has) {
        let dy = if calm() { 0.0 } else { 3.0 * (1.0 - curve(OUT_CUBIC, el(cal.tip_at) / 180.0)) };
        tip(p, pm, s, cal, i, cal.tip_a(), dy, room, at(i));
    }
}

#[allow(clippy::too_many_arguments)]
fn tip(p: &mut Painter, pm: &mut PixmapMut, s: f32, cal: &Cal, i: usize, a: f32, dy: f32, (rx, ry, rw, rh): (f32, f32, f32, f32), (px, py, offx, offy): (f32, f32, f32, f32)) {
    let c = inks(p);
    let d = cal.day(i);
    let ev = cal.events(d);
    let date = format!("{} {}", day_name(d), long(d));
    let shown = ev.len().min(if ev.len() == 6 { 6 } else { 5 });
    let rows: Vec<(String, String)> = ev[..shown].iter().map(|e| (when_words(e), e.title.clone())).collect();
    let more = (ev.len() > shown).then(|| trf("{} more", &[&(ev.len() - shown)]));
    let tcol = rows.iter().map(|r| p.width_k(&r.0, 9.5 * s, 5) / s).fold(0.0, f32::max) + 7.0;
    let dw = p.width_k(&date, 11.5 * s, 5) / s;
    let widest = rows.iter().map(|r| tcol + p.width_k(&r.1, 10.5 * s, 0) / s).fold(dw, f32::max);
    let n = rows.len() as f32 + more.is_some() as u8 as f32;
    // (the holiday's name before what's on it)
    let hol = cal.holiday(d).map(String::from);
    let widest = hol.iter().map(|h| 13.0 + p.width_k(h, 11.0 * s, 5) / s).fold(widest, f32::max);
    let hh = if hol.is_some() { 18.0 } else { 0.0 };
    let h0 = 18.0 + 15.0 + 15.0 + hh + if n > 0.0 { 6.0 + n * 17.0 } else { 0.0 };
    let guess = widest.clamp(164.0, 240.0);
    let pad = crate::draw::pad_in(8.0, guess + 24.0, h0, 11.0);
    let (w, h) = (guess + 2.0 * pad, h0 - 18.0 + 2.0 * (pad - 2.0));
    // (right of the day and over it; on the other side where there's no room)
    let mut x = px + 18.0 + offx;
    let mut y = py - h - 8.0 - offy;
    if x + w > rx + rw - 6.0 { x = px - w - 18.0 - offx; }
    if y < ry + 6.0 { y = py + 12.0 + offy; }
    let x = x.clamp(rx + 6.0, (rx + rw - w - 6.0).max(rx + 6.0));
    let y = y.clamp(ry + 6.0, (ry + rh - h - 6.0).max(ry + 6.0)) + dy;
    // (solid, whatever the panels are: it lies over numbers)
    Painter::outlined(pm, x * s, y * s, w * s, h * s, 8.0 * s, alpha(c.high, a), s.max(1.0), alpha(p.colors.hair, a));
    let (tx, room) = (x + pad, w - 2.0 * pad);
    let mut ty = y + pad - 2.0 + 7.5;
    let t = p.fit(&date, 11.5 * s, 5, room * s);
    p.text_k(pm, &t, tx * s, ty * s, 11.5 * s, alpha(c.text, a), 5);
    ty += 15.0;
    let t = format!("{} · {}", week_words(d), count_words(ev.len()));
    let t = p.fit(&t, 10.0 * s, 0, room * s);
    p.text_k(pm, &t, tx * s, ty * s, 10.0 * s, alpha(c.sub, a), 0);
    if let Some(h) = &hol {
        ty += hh;
        disc(pm, (tx + 3.5) * s, ty * s, 3.5 * s, alpha(c.hol, a));
        let h = p.fit(h, 11.0 * s, 5, (room - 13.0) * s);
        p.text_k(pm, &h, (tx + 13.0) * s, ty * s, 11.0 * s, alpha(c.hol, a), 5);
    }
    ty += 6.0;
    for (when, what) in &rows {
        ty += 17.0;
        p.text_k(pm, when, tx * s, ty * s, 9.5 * s, alpha(c.accent, a), 5);
        let what = p.fit(what, 10.5 * s, 0, (room - tcol) * s);
        p.text_k(pm, &what, (tx + tcol) * s, ty * s, 10.5 * s, alpha(c.text, a), 0);
    }
    if let Some(m) = more { ty += 17.0; p.text_k(pm, &m, tx * s, ty * s, 10.5 * s, alpha(c.sub, a), 0); }
}

// ── Orbit ──

/// the page in Orbit's look: the month in the header, the dial, today and the day picked at the right.
/// `hx`: where the page's own title ends; `mid`: the header's middle; `left`: where the look's switch begins
#[allow(clippy::too_many_arguments)]
pub fn orbit(p: &mut Painter, pm: &mut PixmapMut, (wf, hf, top): (f32, f32, f32), hx: f32, mid: f32, left: f32, s: f32, v: &crate::cc::View, opening: bool, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let mut cal = v.cal.borrow_mut();
    let cal = &mut *cal;
    let hover = match v.hover { Some(Hit::CalDay(i)) => Some(i), _ => None };
    cal.poll(opening, hover);
    let c = inks(p);
    // the header: the month, the chevrons, back to today; the keys said small
    let (said, dx, a) = cal.title_now();
    let name = month_name(said);
    p.text_k(pm, &name, (hx + dx) * s, mid * s, 16.0 * s, alpha(c.text, a), 5);
    // (the chevrons where the longest of the two names ends: they glide there)
    let nw = p.width_k(&month_name(cal.month), 16.0 * s, 5) / s;
    let cx = v.motion.borrow_mut().to(id("calnav", 0), hx + nw + 16.0, 250.0, OUT_CUBIC);
    chevrons(p, pm, cx, mid - 17.0, 6.0, true, s, v, hits);
    today_chip(p, pm, cx + 80.0, mid, false, s, cal, v, hits);
    let keys = format!("← → ↑ ↓ · {} · T · {} · D · N · Esc", tr("Enter"), tr("PgUp / PgDn"));
    let kw = p.width_k(&keys, 10.0 * s, 0) / s;
    if cal.bare != Bare::Old && left - 14.0 - kw > cx + 80.0 + 110.0 { p.text_k(pm, &keys, (left - 14.0 - kw) * s, mid * s, 10.0 * s, alpha(c.sub, 0.85), 0); }

    // the dial, in what's left of the column at the right
    let ((ox, oy, k), (x0, x1, col, rw, rh)) = dial_at((wf, hf, top));
    cal.place = Some((ox, oy, k));
    cal.room = (x0 - 6.0, top, rw + 12.0, rh);
    dial(p, pm, (ox, oy, k), s, cal, v, &c);

    // the column: today, and the day picked
    side(p, pm, (x1 - col, top, col, rh - 8.0), s, cal, v, &c);

    // what moves by itself: painted here, or by the shell over the page kept without it (App::cal_tick)
    let ring = cal.ring.follow(spot(cal.focus, 0.0).0);
    if !cal.apart && cal.bare == Bare::No { live(p, pm, s, cal); }
    if ring || cal.busy() { v.motion.borrow_mut().moving = true; }
}

/// where the column at the right begins, on a page that wide
pub fn column_x(wf: f32) -> f32 { let (_, (_, x1, col, _, _)) = dial_at((wf, 636.0, 66.0)); x1 - col }
/// where the dial is on a page that wide and tall (its left top, its scale), and what's around it: the
/// page's two sides, the column's width, the room left of it
#[allow(clippy::type_complexity)]
fn dial_at((wf, hf, top): (f32, f32, f32)) -> ((f32, f32, f32), (f32, f32, f32, f32, f32)) {
    let (x0, x1) = (22.0, wf - 22.0);
    let col = 300.0f32.min((x1 - x0) * 0.45);
    let (rw, rh) = (x1 - x0 - col - 20.0, hf - top - 10.0);
    let k = rw.min(rh).min(DIAL).max(120.0) / DIAL;
    ((x0 + (rw - DIAL * k) / 2.0, top + (rh - DIAL * k) / 2.0, k), (x0, x1, col, rw, rh))
}

fn dial(p: &mut Painter, pm: &mut PixmapMut, (ox, oy, k): (f32, f32, f32), s: f32, cal: &mut Cal, v: &crate::cc::View, c: &Inks) {
    let (rot, a) = cal.turn_now();
    let u = k * s;
    let px = |(x, y): (f32, f32)| (ox * s + x * u, oy * s + y * u);
    let (mx, my) = px((DIAL / 2.0, DIAL / 2.0));
    let (t, frac) = today();
    for r in 0..6 { hoop(pm, mx, my, (R0 + r as f32 * DR) * u, s.max(1.0), alpha(c.text, 0.09 * a)); }
    for (i, d) in SHORT.iter().enumerate() {
        let an = (-90.0 + i as f32 * 360.0 / 7.0 + rot).to_radians();
        let (x, y) = px((DIAL / 2.0 + 86.0 * an.cos(), DIAL / 2.0 + 86.0 * an.sin()));
        mid_text(p, pm, tr(d), x, y, 10.0 * u.max(0.8 * s), alpha(c.sub, a), 5);
    }
    // (each ring's week, before its Monday; said whole on the ring the keys or the pointer are on)
    for r in 0..6 {
        let hot = cal.focus / 7 == r || cal.hover.is_some_and(|h| h / 7 == r);
        let hk = v.motion.borrow_mut().to(id("calweek", r), hot as u8 as f32, 150.0, OUT_CUBIC);
        let an = (-107.0 + rot).to_radians();
        let rr = R0 + r as f32 * DR + 12.5;
        let (x, y) = px((DIAL / 2.0 + rr * an.cos(), DIAL / 2.0 + rr * an.sin()));
        let d = cal.day(r * 7);
        let w = if hot { week_words(d) } else { iso_week(d).to_string() };
        let fpx = 10.0 * u.max(0.8 * s);
        let tw = p.width_k(&w, fpx, 5);
        p.text_k(pm, &w, x - tw, y, fpx, alpha(lerp(c.sub, c.text, hk), a), 5);
    }
    // (the week so far: from Monday to now, faint at its start)
    let since = el(cal.came);
    if let Some(i) = cal.cell(t).filter(|_| !cal.waiting) {
        let to = ((i % 7) as f32 + frac) * 360.0 / 7.0 * curve(OUT_CUBIC, since / 900.0);
        if to > 0.4 { arc(pm, mx, my, (R0 + (i / 7) as f32 * DR) * u, -90.0 + rot, to, 3.0 * u, c.accent, lerp(c.accent, Color::WHITE, 0.35), a); }
    }
    if cal.bare != Bare::No { cal.size = [1.0; 42]; return; }
    let this = month_of(cal.shown).1;
    for i in 0..42 {
        // (the planets grow in one after another; a hovered one is bigger)
        let grown = if cal.waiting { 0.0 } else { curve(OUT_QUINT, (since - ((i / 7) as f32 * 40.0 + (i % 7) as f32 * 12.0).min(400.0)) / 460.0) };
        // (a name of its own: with the squares' (0 at rest) every planet was gone the moment the
        // looks had changed, and grew in again; the squares all lit up)
        let hk = v.motion.borrow_mut().to(id("calplanet", i), if cal.hover == Some(i) { 1.35 } else { 1.0 }, 250.0, OUT_QUINT);
        let z = grown * hk;
        cal.size[i] = z;
        let d = cal.day(i);
        let (at, way) = spot(i, rot);
        let (x, y) = px(at);
        let sib = civil(d).1 != this;
        let da = a * if sib { 0.45 } else { 1.0 };
        if d != t {
            // (a holiday's in its own colour, full, past or not; its number too)
            let hol = cal.holiday(d).is_some();
            if hol { disc(pm, x, y, 8.0 * u * z, alpha(c.hol, da)); } else if d < t { disc(pm, x, y, 7.0 * u * z, alpha(lerp(c.sub, c.text, 0.45), da)); } else { hoop(pm, x, y, 7.0 * u * z, 1.5 * u * z, alpha(c.sub, da)); }
            mid_text(p, pm, &civil(d).2.to_string(), x + way.0 * NUM_T * u * z, y + way.1 * NUM_T * u * z, 11.0 * u * z, alpha(if hol { c.hol } else { c.text }, a * if sib { 0.55 } else { 1.0 }), 5);
        }
        let n = cal.events(d).len();
        if n > 0 {
            badge(p, pm, (x + way.0 * BADGE_T * u * z, y + way.1 * BADGE_T * u * z), u * z, n, da, c);
        }
    }
}

/// a stretch of a ring, from faint to solid along it
#[allow(clippy::too_many_arguments)]
fn arc(pm: &mut PixmapMut, x: f32, y: f32, r: f32, from: f32, by: f32, w: f32, c: Color, end: Color, a: f32) {
    let n = (by / 4.0).ceil().max(2.0) as usize;
    let mut pb = PathBuilder::new();
    for i in 0..=n { let an = (from + by * i as f32 / n as f32).to_radians(); let q = (x + r * an.cos(), y + r * an.sin()); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    let Some(path) = pb.finish() else { return };
    // (turned to its own start: a gradient round a circle can't begin past 0)
    let stops = vec![GradientStop::new(0.0, alpha(c, 0.18 * a)), GradientStop::new(by / 720.0, alpha(c, 0.62 * a)), GradientStop::new((by / 360.0).min(0.995), alpha(end, a)), GradientStop::new((by / 360.0 + 0.004).min(0.998), alpha(end, a)), GradientStop::new(1.0, alpha(c, 0.18 * a))];
    let Some(sh) = tiny_skia::SweepGradient::new(Point::from_xy(x, y), 0.0, 360.0, stops, SpreadMode::Pad, Transform::from_rotate_at(from, x, y)) else { return };
    let mut pt = Paint::default();
    pt.shader = sh;
    pt.anti_alias = true;
    pm.stroke_path(&path, &pt, &Stroke { width: w, line_cap: LineCap::Butt, ..Default::default() }, Transform::identity(), None);
    // (its round ends apart: the gradient turned over under the first one)
    let tail = from.to_radians();
    disc_half(pm, x + r * tail.cos(), y + r * tail.sin(), w / 2.0, from + 180.0, alpha(c, 0.18 * a));
    let tail = (from + by).to_radians();
    disc_half(pm, x + r * tail.cos(), y + r * tail.sin(), w / 2.0, from + by, alpha(end, a));
}
fn disc_half(pm: &mut PixmapMut, x: f32, y: f32, r: f32, from: f32, c: Color) {
    let mut pb = PathBuilder::new();
    for i in 0..=8 { let an = (from + 180.0 * i as f32 / 8.0).to_radians(); let q = (x + r * an.cos(), y + r * an.sin()); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    pb.close();
    if let Some(path) = pb.finish() { pm.fill_path(&path, &paint_of(c), FillRule::Winding, Transform::identity(), None); }
}

/// the column at the right: the date, the clock, the day and the year; then the day picked and what's on it
fn side(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), s: f32, cal: &Cal, v: &crate::cc::View, c: &Inks) {
    // (each part a little after the last)
    let t = if cal.waiting { 0.0 } else if cal.entrance { el(cal.came) } else { 1e9 };
    let part = |delay: f32| { let k = curve(OUT_QUINT, (t - delay) / 420.0); (k, 8.0 * (1.0 - k)) };
    let (day, _) = today();
    let pad = crate::draw::pad_in(20.0, w, 220.0, 16.0);
    let hh = 186.0 + 2.0 * pad;
    crate::draw::capped(crate::draw::card_corner(20.0, w, hh) * s, || Painter::pill(pm, x * s, y * s, w * s, hh * s, 20.0 * s, c.card));
    let (lx, iw) = (x + pad, w - 2.0 * pad);
    let (a, dy) = part(60.0);
    p.text_k(pm, day_name(day), lx * s, (y + pad + 8.0 + dy) * s, 13.0 * s, alpha(c.sub, a), 5);
    let date = p.fit(&long(day), 16.0 * s, 0, iw * s);
    p.text_k(pm, &date, lx * s, (y + pad + 28.0 + dy) * s, 16.0 * s, alpha(c.text, a), 0);
    // (the clock springs up to its size, from its left)
    let cm = y + pad + 48.0 + 34.0;
    let z = if t >= 520.0 { 1.0 } else { crate::draw::out_back(t / 520.0, 2.16) };
    if z == 1.0 { clock(p, pm, lx, cm, s, v); }
    else if let Some(mut lay) = tiny_skia::Pixmap::new((iw * s).ceil().max(1.0) as u32, (84.0 * s) as u32) {
        clock(p, &mut lay.as_mut(), 0.0, 42.0, s, v);
        let pt = tiny_skia::PixmapPaint { opacity: (t / 520.0 * 2.6).min(1.0), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        if z > 0.01 { pm.draw_pixmap(0, 0, lay.as_ref(), &pt, Transform::from_scale(z, z).post_translate(lx * s, cm * s - 42.0 * s * z), None); }
    }
    let (a, dy) = part(120.0);
    bars(p, pm, lx, y + hh - pad - 65.0 + dy, iw, s, a);

    // the day picked
    let (a, dy) = part(240.0);
    let (y, h) = (y + hh + 12.0, h - hh - 12.0);
    if h < 60.0 { return; }
    crate::draw::capped(crate::draw::card_corner(20.0, w, h) * s, || Painter::pill(pm, x * s, (y + dy) * s, w * s, h * s, 20.0 * s, alpha(c.card, a)));
    let pad = crate::draw::pad_in(20.0, w, h, 16.0);
    let (lx, iw, y) = (x + pad, w - 2.0 * pad, y + dy + pad - 2.0);
    crate::cc::caps(p, pm, "Selected day", lx, y + 6.0, iw, s, alpha(c.sub, a));
    let bottom = y + h - 2.0 * pad + 4.0;
    let since = el(cal.told_at);
    if let Some(d) = cal.told_was.filter(|_| since < 120.0) { let k = curve(OUT_CUBIC, since / 120.0); told(p, pm, (lx, y + 20.0 - 3.0 * k, iw, bottom), s, cal, d, None, a * (1.0 - k), c); }
    told(p, pm, (lx, y + 20.0, iw, bottom), s, cal, cal.told, Some(since), a, c);
}

/// a day on the card: its name and date, its week and how many events, the events; `since`: its rows come in one by one
#[allow(clippy::too_many_arguments)]
fn told(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, bottom): (f32, f32, f32, f32), s: f32, cal: &Cal, d: Day, since: Option<f32>, a: f32, c: &Inks) {
    let row = |i: usize| { let Some(t) = since else { return (a, 0.0) }; let t = t - i as f32 * 35.0; (a * curve(OUT_CUBIC, t / 220.0), 5.0 * (1.0 - curve(OUT_QUINT, t / 280.0))) };
    let ev = cal.events(d);
    let (k, dy) = row(0);
    p.text_k(pm, day_name(d), x * s, (y + 8.0 + dy) * s, 12.0 * s, alpha(c.sub, k), 5);
    let (k, dy) = row(1);
    let date = p.fit(&long(d), 16.0 * s, 0, w * s);
    p.text_k(pm, &date, x * s, (y + 27.0 + dy) * s, 16.0 * s, alpha(c.text, k), 0);
    let (k, dy) = row(2);
    let wk = week_words(d);
    let ww = p.width_k(&wk, 10.5 * s, 5) / s + 16.0;
    let my = y + 54.0 + dy;
    crate::draw::capped(crate::draw::theme_corner(20.0, 0.0) * s, || Painter::outlined(pm, x * s, (my - 10.0) * s, ww * s, 20.0 * s, 8.0 * s, alpha(lerp(c.card, c.accent, 0.22), k), s.max(1.0), alpha(c.accent, 0.6 * k)));
    p.text_k(pm, &wk, (x + 8.0) * s, my * s, 10.5 * s, alpha(c.text, k), 5);
    let n = p.fit(&count_words(ev.len()), 10.5 * s, 0, (w - ww - 8.0) * s);
    p.text_k(pm, &n, (x + ww + 8.0) * s, my * s, 10.5 * s, alpha(c.sub, k), 0);
    let mut ey = y + 74.0;
    // (a holiday: its name, before what's on it)
    if let Some(h) = cal.holiday(d) {
        let (k, dy) = row(3);
        let (ip, my) = (crate::draw::pad_in(10.0, w, 32.0, 10.0), ey + 16.0 + dy);
        Painter::outlined(pm, x * s, (ey + dy) * s, w * s, 32.0 * s, 10.0 * s, alpha(lerp(c.high, c.hol, 0.2), k), s.max(1.0), alpha(c.hol, 0.6 * k));
        crate::cc::glyph_f(p, pm, "flag", x + ip + 7.0, my, 16.0, alpha(c.hol, k), s, true);
        let px = crate::cc::fit_px(p, h, 12.5, w - 2.0 * ip - 21.0, s);
        let t = p.fit(h, px * s, 5, (w - 2.0 * ip - 21.0) * s);
        p.text_k(pm, &t, (x + ip + 21.0) * s, my * s, px * s, alpha(c.text, k), 5);
        ey += 38.0;
    }
    // (no files at all: where they'd go, on one line)
    if ev.is_empty() {
        if crate::ics::book().is_some_and(|b| b.files == 0) {
            let (k, dy) = row(3);
            let t = trf("Put .ics files in {}", &[&crate::ics::dir_words()]);
            let px = crate::cc::fit_px(p, &t, 11.0, w, s);
            let t = p.fit(&t, px * s, 0, w * s);
            p.text_k(pm, &t, x * s, (ey + 10.0 + dy) * s, px * s, alpha(c.sub, k), 0);
        }
        return;
    }
    let fits = (((bottom - ey + 6.0) / 38.0).floor() as usize).max(1);
    let shown = if ev.len() <= fits { ev.len() } else { ((bottom - ey - 16.0 + 6.0) / 38.0).floor().max(1.0) as usize };
    let tcol = ev[..shown].iter().map(|e| p.width_k(&when_words(e), 10.0 * s, 5) / s).fold(0.0, f32::max) + 9.0;
    for (i, e) in ev[..shown].iter().enumerate() {
        let (k, dy) = row(3 + i);
        Painter::outlined(pm, x * s, (ey + dy) * s, w * s, 32.0 * s, 10.0 * s, alpha(c.high, k), s.max(1.0), alpha(p.colors.hair, k));
        let ip = crate::draw::pad_in(10.0, w, 32.0, 10.0);
        p.text_k(pm, &when_words(e), (x + ip) * s, (ey + 16.0 + dy) * s, 10.0 * s, alpha(c.accent, k), 5);
        let t = p.fit(&e.title, 12.5 * s, 0, (w - 2.0 * ip - tcol) * s);
        p.text_k(pm, &t, (x + ip + tcol) * s, (ey + 16.0 + dy) * s, 12.5 * s, alpha(c.text, k), 0);
        ey += 38.0;
    }
    if ev.len() > shown { let (k, _) = row(3 + shown); p.text_k(pm, &trf("{} more", &[&(ev.len() - shown)]), (x + 2.0) * s, (ey + 6.0) * s, 11.0 * s, alpha(c.sub, k), 0); }
}

/// what moves by itself, over the page: the moons, the rings round the day picked and the one the
/// keys are on, the Sun, the tooltip. The boxes that changed (logical)
pub fn live(p: &mut Painter, pm: &mut PixmapMut, s: f32, cal: &Cal) -> Vec<(f32, f32, f32, f32)> {
    let Some((ox, oy, k)) = cal.place else { return Vec::new() };
    let mut boxes = Vec::new();
    let c = inks(p);
    let still = calm();
    let u = k * s;
    let px = |(x, y): (f32, f32)| (ox * s + x * u, oy * s + y * u);
    let mut touch = |(x, y): (f32, f32), r: f32| boxes.push((ox + (x - r) * k - 1.0, oy + (y - r) * k - 1.0, 2.0 * r * k + 2.0, 2.0 * r * k + 2.0));
    let (rot, a) = cal.turn_now();
    let a = a * cal.veil;
    let (t, _) = today();
    let clock = if still { 0.0 } else { crate::draw::clock_ms() as f32 % 1_800_000.0 };
    let sun_i = cal.cell(t);
    let this = month_of(cal.shown).1;
    // (a round of a moon: 4.6 s)
    let around = if still { -60.0 } else { clock / 4600.0 * 360.0 };
    for i in 0..42 {
        let d = cal.day(i);
        if cal.events(d).is_empty() { continue; }
        let at = spot(i, rot).0;
        let z = cal.size[i];
        let far = if sun_i == Some(i) { 19.0 } else { 12.0 } * z;
        let an = around.to_radians();
        let (x, y) = px((at.0 + far * an.cos(), at.1 + far * an.sin()));
        disc(pm, x, y, 2.2 * u * z, alpha(c.accent, a * if civil(d).1 != this { 0.45 } else { 1.0 }));
        touch(at, far + 3.5);
    }
    if let Some(i) = cal.cell(cal.sel).filter(|_| cal.out.is_none()) {
        let z = if still { 1.0 } else { curve(OUT_CUBIC, el(cal.sel_at) / 250.0) };
        let (x, y) = px(spot(i, rot).0);
        hoop(pm, x, y, 12.5 * u * z, 2.0 * u, alpha(c.accent, a));
    }
    // (a dashed ring, once round in 9 s)
    let at = turned((cal.ring.x, cal.ring.y), rot);
    let (x, y) = px(at);
    if let (Some(path), true) = (PathBuilder::from_circle(0.0, 0.0, 16.5 * u), a > 0.01) {
        let st = Stroke { width: 1.5 * u, dash: tiny_skia::StrokeDash::new(vec![3.0 * u, 4.0 * u], 0.0), ..Default::default() };
        pm.stroke_path(&path, &paint_of(alpha(c.accent, 0.6 * a)), &st, Transform::from_rotate(if still { 0.0 } else { clock / 9000.0 * 360.0 }).post_translate(x, y), None);
        touch(at, 18.5);
    }
    // the Sun: at its day, flying there, or resting in the middle
    let sa = cal.sun_a() * cal.veil;
    let mut at = cal.sun_at(rot);
    if let Some((since, from)) = cal.fly {
        let k = curve(OUT_QUINT, (el(Some(since)) - 120.0) / 600.0);
        let m = ((from.0 + at.0) / 2.0, (from.1 + at.1) / 2.0);
        let by = (DIAL / 2.0 + (m.0 - DIAL / 2.0) * 0.52, DIAL / 2.0 + (m.1 - DIAL / 2.0) * 0.52);
        let to = at;
        let on = |t: f32| { let w = 1.0 - t; (w * w * from.0 + 2.0 * w * t * by.0 + t * t * to.0, w * w * from.1 + 2.0 * w * t * by.1 + t * t * to.1) };
        let mut pb = PathBuilder::new();
        for i in 0..=18 { let q = px(on(k * i as f32 / 18.0)); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        if let (Some(path), true) = (pb.finish(), k > 0.02) {
            let st = Stroke { width: 1.5 * u, line_cap: LineCap::Round, dash: tiny_skia::StrokeDash::new(vec![2.0 * u, 5.0 * u], 0.0), ..Default::default() };
            pm.stroke_path(&path, &paint_of(alpha(c.accent, 0.5 * (1.0 - k * k * k))), &st, Transform::identity(), None);
        }
        at = on(k);
    }
    if sa > 0.01 {
        let z = if still { 1.0 } else { 1.0 + 0.02 * (1.0 - curve(OUT_QUINT, el(cal.pulse) / 600.0)) } * sun_i.map_or(1.0, |i| if cal.hover == Some(i) || cal.size[i] > 1.0 { cal.size[i].max(1.0) } else { 1.0 });
        // (today a holiday: its colour round the ball)
        let hol = cal.fly.is_none() && sun_i.is_some() && cal.holiday(t).is_some();
        sun(p, pm, px(at), u, z, sa, if still { 0.5 } else { 0.5 - 0.5 * (clock / 1300.0 * std::f32::consts::TAU).cos() }, &c, civil(t).2);
        if hol { let (x, y) = px(at); hoop(pm, x, y, (SUN_R + 2.6) * z * u, 2.2 * u, alpha(c.hol, sa)); }
        touch(at, SUN_R * 1.4 + 46.0);
    }
    tips(p, pm, s, cal, cal.room, &|i| { let q = spot(i, 0.0).0; (ox + q.0 * k, oy + q.1 * k, 8.0, 8.0) }, &|_| true);
    boxes
}

/// the Sun: its glow, breathing (`b` 0..1), the ball, the day's number
#[allow(clippy::too_many_arguments)]
fn sun(p: &mut Painter, pm: &mut PixmapMut, (x, y): (f32, f32), u: f32, z: f32, a: f32, b: f32, c: &Inks, n: u32) {
    let r = SUN_R * z;
    // (a soft edge as a blurred disc has it: half as solid at its rim, gone about a blur past it)
    let (blur, more, solid) = (lerp_f(16.2, 28.0, b) * z, lerp_f(4.3, 10.8, b) * z, lerp_f(0.55, 0.92, b));
    let far = r + more + blur;
    let stop = |d: f32| { let t = (d - (r + more)) / (blur / 2.0); let k = 1.0 / (1.0 + (1.7 * t).exp()); GradientStop::new((d / far).clamp(0.0, 1.0), alpha(c.accent, solid * k * a)) };
    let mut stops: Vec<GradientStop> = (0..8).map(|i| stop(r * 0.9 + (far - r * 0.9) * i as f32 / 8.0)).collect();
    stops.push(GradientStop::new(1.0, alpha(c.accent, 0.0)));
    if let (Some(sh), Some(path)) = (tiny_skia::RadialGradient::new(Point::from_xy(x, y), 0.0, Point::from_xy(x, y), far * u, stops, SpreadMode::Pad, Transform::identity()), PathBuilder::from_circle(x, y, far * u)) {
        let mut pt = Paint::default();
        pt.shader = sh;
        pt.anti_alias = true;
        pm.fill_path(&path, &pt, FillRule::Winding, Transform::identity(), None);
    }
    disc(pm, x, y, (r + lerp_f(4.0, 9.0, b) * z) * u, alpha(c.accent, lerp_f(0.16, 0.06, b) * a));
    // (the ball, lit from the upper left)
    let (lx, ly) = (x - 0.32 * r * u, y - 0.44 * r * u);
    let stops = vec![GradientStop::new(0.0, alpha(lerp(c.accent, Color::WHITE, 0.45), a)), GradientStop::new(0.6, alpha(c.accent, a)), GradientStop::new(1.0, alpha(lerp(c.accent, Color::BLACK, 0.16), a))];
    match (tiny_skia::RadialGradient::new(Point::from_xy(lx, ly), 0.0, Point::from_xy(lx, ly), r * 1.55 * u, stops, SpreadMode::Pad, Transform::identity()), PathBuilder::from_circle(x, y, r * u)) {
        (Some(sh), Some(path)) => { let mut pt = Paint::default(); pt.shader = sh; pt.anti_alias = true; pm.fill_path(&path, &pt, FillRule::Winding, Transform::identity(), None); }
        _ => disc(pm, x, y, r * u, alpha(c.accent, a)),
    }
    mid_text(p, pm, &n.to_string(), x, y, 10.5 * u * z, alpha(c.on, a), 3);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_and_their_days() {
        for off in -30..30 {
            let (y, m) = month_of(off);
            let f = first_cell(off);
            assert_eq!(weekday(f), 0);
            let first = day_of(y, m, 1);
            assert!(first - f < 7 && f + 41 >= first + month_len(y, m) as i64 - 1);
        }
    }

    #[test]
    fn a_change_of_month_keeps_the_day() {
        let mut c = Cal::off();
        let jan31 = { let (y, m) = month_of(0); (1 - m as i32 + 12, y + 1) };
        // (to a January's 31st, then on: the last of February, and the 28th or 29th of March)
        c.go(jan31.0);
        c.arrive();
        c.sel = day_of(jan31.1, 1, 31);
        c.go(1);
        assert_eq!(civil(c.sel), (jan31.1, 2, month_len(jan31.1, 2)));
        // (another month asked for on the way: the one drawn next is that one)
        c.go(1);
        c.go(1);
        assert_eq!((c.shown, c.month), (jan31.0, jan31.0 + 3));
        c.arrive();
        assert_eq!(c.shown, jan31.0 + 3);
        assert_eq!(c.day(c.focus), c.sel);
        c.to_today();
        c.arrive();
        assert_eq!((c.month, c.sel), (0, today().0));
        assert_eq!(c.day(c.focus), today().0);
    }

    /// back a month: the dial turns the other way, out and in
    #[test]
    fn the_dial_turns_back_for_the_month_before() {
        for (by, out) in [(1, 1.0), (-1, -1.0)] {
            let mut c = Cal::off();
            c.waiting = false;
            c.entrance = false;
            c.go(by);
            if let Some(o) = &mut c.out { o.rot = 0.0; o.at = Instant::now() - std::time::Duration::from_secs(5); }
            assert!(c.turn_now().0 * out > 49.0, "out {by}");
            c.arrive();
            c.came = now();
            assert!(c.turn_now().0 * out < -20.0, "in {by}");
        }
    }

    #[test]
    fn the_keys_go_round_the_42_days() {
        use smithay_client_toolkit::seat::keyboard::Keysym as K;
        let mut c = Cal::off();
        c.focus = 0;
        assert!(c.key(K::Left) && c.focus == 41);
        assert!(c.key(K::Right) && c.focus == 0);
        assert!(c.key(K::Up) && c.focus == 35);
        assert!(c.key(K::Down) && c.focus == 0);
        c.key(K::Return);
        assert_eq!(c.sel, c.day(0));
        c.key(K::d);
        assert_eq!((c.focus, c.sel), (1, c.day(1)));
        assert!(!c.key(K::x) && !Cal::takes(K::x) && !Cal::takes(K::Escape));
    }

    #[test]
    fn the_wheel_a_month_a_notch() {
        let mut c = Cal::off();
        assert!(c.wheeled(1.0, 15.0) && c.month == 1);
        assert!(c.wheeled(-1.0, -15.0) && c.month == 0);
        // (a fine wheel: eighths of a notch add up; a touchpad: 60 pixels, then a rest)
        for _ in 0..7 { assert!(!c.wheeled(0.125, 2.0)); }
        assert!(c.wheeled(0.125, 2.0) && c.month == 1);
        assert!(!c.wheeled(0.0, 40.0) && c.wheeled(0.0, 25.0) && c.month == 2);
        assert!(!c.wheeled(0.0, 400.0) || crate::draw::anim_speed() == 0.0);
    }

    #[test]
    fn the_day_under_the_pointer() {
        let mut c = Cal::off();
        assert_eq!(c.at(10.0, 10.0), None);
        c.place = Some((100.0, 50.0, 0.8));
        for i in 0..42 { let p = spot(i, 0.0).0; assert_eq!(c.at(100.0 + p.0 * 0.8 + 3.0, 50.0 + p.1 * 0.8 - 3.0), Some(i)); }
        assert_eq!(c.at(100.0 + 270.0 * 0.8, 50.0 + 270.0 * 0.8), None);
    }

    #[test]
    fn a_look_turned_back_goes_from_where_it_was() {
        // (the setting says which way: the grid, in a scratch HOME)
        if orbit_on() || calm() { return; }
        let mut c = Cal::off();
        c.relook();
        assert!(c.morph_now(false).is_some_and(|q| q > 0.9), "from Orbit to the grid it begins at Orbit");
        std::thread::sleep(std::time::Duration::from_millis(80));
        let q = c.morph_now(false).unwrap();
        assert!(q < 0.95);
        // (a month asked for meanwhile: once the days are in their places)
        c.go(1);
        c.poll(false, None);
        assert_eq!((c.shown, c.month), (0, 1));
        assert!(c.out.as_ref().unwrap().at > Instant::now());
        // (the menu closing: no change of looks any more)
        assert!(c.morph_now(true).is_none() && c.morph.is_none() && c.veil == 1.0);
    }

    /// what a square and what a planet keep of the pointer over them mean different things (0 and 1 at
    /// rest): under one name, each look began with the other's as they changed
    #[test]
    fn the_looks_keep_their_own_motions() {
        let code = include_str!("calpage.rs");
        let names = |from: &str, to: &str| -> Vec<String> {
            let a = code.find(from).unwrap();
            let part = &code[a..a + code[a..].find(to).unwrap()];
            part.split("id(\"").skip(1).map(|x| x[..x.find('"').unwrap()].to_string()).collect()
        };
        let (grid, dial) = (names("\npub fn grid(", "\npub fn grid_tip("), names("\nfn dial(", "\n/// a stretch of a ring"));
        assert!(!grid.is_empty() && !dial.is_empty());
        assert!(grid.iter().all(|n| !dial.contains(n)), "{grid:?} {dial:?}");
    }

    #[test]
    fn the_looks_cross_without_a_gap() {
        assert_eq!((grid_a(0.0), orbit_a(0.0), grid_a(1.0), orbit_a(1.0)), (1.0, 0.0, 0.0, 1.0));
        for i in 0..=100 { let q = i as f32 / 100.0; assert!(grid_a(q) + orbit_a(q) > 0.55, "{q}"); }
    }

    #[test]
    fn the_ring_gets_there() {
        let mut r = Ring { x: 0.0, y: 0.0, vx: 0.0, vy: 0.0, at: None };
        let mut n = 0;
        while r.step((100.0, -40.0), 0.016) { n += 1; assert!(n < 120); }
        assert_eq!((r.x, r.y), (100.0, -40.0));
        assert!(n > 15);
    }

    /// the page in its states: CC_PNG=folder cargo test calendar_pictures -- --ignored (a scratch HOME)
    #[test]
    #[ignore]
    fn calendar_pictures() {
        let Ok(dir) = std::env::var("CC_PNG") else { return };
        let s = std::env::var("CC_SCALE").ok().and_then(|x| x.parse::<f32>().ok()).unwrap_or(1.0);
        let mut p = Painter::new();
        let mut w = crate::desk::Weather { temp: 27.0, code: 2, day: true, city: "Valencia".into(), ..Default::default() };
        w.hours = (0..24).map(|i| (format!("{:02}:00", (13 + i) % 24), 27.0 - i as f32, 2)).collect();
        w.rain = (0..24).map(|i| i * 3).collect();
        w.days = (0..5).map(|i| (format!("2026-12-{:02}", 22 + i), 27.0 - i as f32, 18.0 - i as f32, [0, 2, 61, 3, 1][i])).collect();
        let data = crate::hub::Data::default();
        let gaming = crate::cc::Gaming::default();
        let motion = RefCell::new(crate::draw::Motion::default());
        let cal = RefCell::new(Cal::new());
        std::thread::sleep(std::time::Duration::from_millis(300));
        let (w_, h_) = ((crate::cc::width(4) as f32 * s) as u32, (crate::cc::height(4) as f32 * s) as u32);
        let mut shot = |name: &str, hover: Option<Hit>, wait: u64| {
            let extra = crate::cc::Extra { weather: Some(&w), clips: &[], info: &[], stats: None, disks: &[], pings: &[] };
            let v = crate::cc::View { motion: &motion, pressed: None, data: &data, dnd: false, hover, drag: None, brightness: 0.25, avatar: None, user: "user", date: "", uptime: "", layout: "", tab: 4, extra, gaming: &gaming, game_page: 0, guest: None, awake: true, night: false, recording: None, hold: None, hint: None, cal: &cal, media: None, tool: None, tools: None, well: None, net: None };
            let mut buf = vec![0u8; (w_ * h_ * 4) as usize];
            let end = Instant::now() + std::time::Duration::from_millis(wait);
            while Instant::now() < end { crate::cc::paint(&mut p, &mut buf, w_, h_, s, 1.0, &v); std::thread::sleep(std::time::Duration::from_millis(8)); }
            let t = Instant::now();
            crate::cc::paint(&mut p, &mut buf, w_, h_, s, 1.0, &v);
            eprintln!("{name}: {:.1} ms", t.elapsed().as_secs_f32() * 1000.0);
            for px in buf.chunks_exact_mut(4) { px.swap(0, 2); }
            let mut out = tiny_skia::Pixmap::new(w_, h_).unwrap();
            out.fill(Color::from_rgba8(30, 34, 44, 255));
            out.draw_pixmap(0, 0, tiny_skia::PixmapRef::from_bytes(&buf, w_, h_).unwrap(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
            out.save_png(format!("{dir}/cal-{name}.png")).unwrap();
        };
        shot("in-1", None, 60);
        shot("in-2", None, 150);
        shot("rest", None, 1200);
        let t = cal.borrow().cell(today().0).unwrap();
        shot("hover", Some(Hit::CalDay(t + 2)), 400);
        cal.borrow_mut().pick(t + 2);
        shot("picked", None, 900);
        cal.borrow_mut().step(1);
        shot("out-1", None, 60);
        shot("out-2", None, 100);
        shot("in-3", None, 160);
        shot("in-4", None, 120);
        shot("next", None, 1200);
        cal.borrow_mut().step(1);
        shot("far", None, 1400);
        cal.borrow_mut().to_today();
        shot("fly-1", None, 520);
        shot("fly-2", None, 80);
        shot("home", None, 1400);
        // (today a holiday as well, and one with events, #84)
        let (now, e) = (today().0, crate::ics::Item { sec: Some(36000), title: "Family lunch".into() });
        cal.borrow_mut().hol.insert(now, tr("Independence Day").into());
        for d in [now, now + 3] { cal.borrow_mut().on.insert(d, vec![e.clone()]); }
        cal.borrow_mut().pick(t);
        shot("holiday-today", Some(Hit::CalDay(t)), 1200);
        cal.borrow_mut().pick(t + 3);
        shot("holiday-events", Some(Hit::CalDay(t + 3)), 1200);
        // (what the parts that move at rest cost: one picture of them)
        let c = cal.borrow();
        if c.place.is_some() {
            let mut buf = vec![0u8; (w_ * h_ * 4) as usize];
            let base = buf.clone();
            let t = Instant::now();
            for _ in 0..100 { buf.copy_from_slice(&base); let mut pm = PixmapMut::from_bytes(&mut buf, w_, h_).unwrap(); live(&mut p, &mut pm, s, &c); }
            eprintln!("live: {:.2} ms", t.elapsed().as_secs_f32() * 10.0);
        }
    }
}
