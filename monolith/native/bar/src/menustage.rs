//! The preview on Settings → Look → Animations → Menu opening: a little menu that comes and goes
//! the way you've set it, out of a little bar, and turns into another one. What moves it is what
//! moves the real ones (draw::still_apply, draw::dyn_frame, flow.rs, morph.rs), so a style, a
//! speed or a turn picked here is seen as it will be.
//!
//! It plays what you change as you change it (and a style while you point at it in the list), all
//! of it while the pointer's on it, and rests with the menu open. Each time at your speed, then
//! once slowly: a quick menu's there in 130 ms, too soon to tell one style from another.

use crate::draw::{Anim, Painter};
use crate::prefs::{Hit, Prefs};
use std::cell::RefCell;
use std::time::Instant;
use tiny_skia::{Pixmap, PixmapMut};

const H: f32 = 212.0;
/// clear room round a menu's picture, for what moves it out of its place
const ROOM: f32 = 46.0;
const R: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step { Open, Close, Turn, Back, Here(f32), There(f32), Gone(f32) }
use Step::*;
const WAY: &[Step] = &[Here(180.0), Close, Gone(260.0), Open, Here(900.0)];
const TURN: &[Step] = &[Here(250.0), Turn, There(800.0), Back, Here(700.0)];
const ALL: &[Step] = &[Here(150.0), Close, Gone(300.0), Open, Here(800.0), Turn, There(800.0), Back, Here(700.0)];

/// how the menus are set, as far as it's seen here
#[derive(Clone, PartialEq, Debug)]
struct Set { way: String, turn: String, ms: (f32, f32), fast: (f32, f32) }

impl Set {
    fn dynamic(&self) -> bool { self.way == "dynamic" }
    fn anim(&self) -> Anim {
        if let Some(k) = crate::fx::kind() { return Anim::Fx(k); }
        if crate::draw::reduced_motion() { return Anim::Fade; }
        match self.way.as_str() { "pop" => Anim::Pop, "slide" => Anim::Slide, "drop" => Anim::Drop, "fade" => Anim::Fade, "unfold" => Anim::Unfold, _ => Anim::Zoom }
    }
    /// (Dynamic is a spring: until it rests)
    fn lasts(&self, s: Step) -> f32 {
        match s {
            Open => if self.dynamic() { 7400.0 / (DIN.1 * DIN.0 * self.fast.0) } else { self.ms.0 },
            Close => if self.dynamic() { back_in(self.fast.1) } else { self.ms.1 },
            Turn | Back => match self.turn.as_str() { "off" => self.lasts(Open).max(self.lasts(Close)), t => crate::draw::ms(if t == "glide" { 320.0 } else { 440.0 }) * 1000.0 },
            Here(t) | There(t) | Gone(t) => t,
        }
    }
    /// how many times as long it takes played slowly
    fn slower(&self, s: Step) -> f32 { match s { Here(_) | There(_) | Gone(_) => 1.0, _ => (900.0 / self.lasts(s).max(1.0)).clamp(1.0, 8.0) } }
    /// what's said of it: a spring's as good as there well before it rests
    fn says(&self, s: Step) -> i64 { (if s == Open && self.dynamic() { 4600.0 / (DIN.1 * DIN.0 * self.fast.0) } else { self.lasts(s) }).round() as i64 }
}

/// Dynamic's springs coming and going (dynmenu.rs): how stiff, how damped
const DIN: (f32, f32) = (22.0, 0.78);
const DOUT: (f32, f32) = (17.3, 0.8);
/// how long one going takes until it's in its module (ms): where the spring first crosses it
fn back_in(fast: f32) -> f32 { let (w, z) = (DOUT.0 * fast, DOUT.1); (std::f32::consts::PI - z.acos()) / (w * (1.0 - z * z).sqrt()) * 1000.0 }
/// such a spring `ms` after it's let go: 0 to 1
fn spring((w, z): (f32, f32), ms: f32) -> f32 {
    let (t, wd) = (ms / 1000.0, w * (1.0 - z * z).sqrt());
    1.0 - (-z * w * t).exp() * ((wd * t).cos() + z * w / wd * (wd * t).sin())
}

/// where a story is `ms` in: the step, how long it's been at it (in its own time), and whether
/// this is the slow time through
fn at(story: &[Step], set: &Set, ms: f32) -> (Step, f32, bool) {
    let mut t = ms;
    for slow in [false, true] { for s in story {
        let k = if slow { set.slower(*s) } else { 1.0 };
        let l = set.lasts(*s) * k;
        if t < l { return (*s, t / k, slow); }
        t -= l;
    } }
    (Here(0.0), 0.0, false)
}
/// at your speed, and slowly
fn whole(story: &[Step], set: &Set) -> f32 { story.iter().map(|s| set.lasts(*s) * (1.0 + set.slower(*s))).sum::<f32>().max(1.0) }

struct Play { set: Set, story: &'static [Step], since: Instant, times: u32, held: bool }
impl Play {
    /// what to show now: None at rest
    fn step(&mut self, set: &Set, held: bool, now: Instant) -> Option<(Step, f32, bool)> {
        if self.set != *set {
            let only_turn = self.set.turn != set.turn && Set { turn: set.turn.clone(), ..self.set.clone() } == *set;
            *self = Play { set: set.clone(), story: if only_turn { TURN } else { WAY }, since: now, times: 1, held };
        }
        let gone = (now - self.since).as_secs_f32() * 1000.0;
        let len = whole(self.story, set);
        let mut turns = (gone / len) as u32;
        if held && !self.held && turns >= self.times { self.story = ALL; self.since = now; self.times = 1; turns = 0; }
        // (let go of: it plays to its end, where the menu's there)
        if !held && self.held { self.times = self.times.max(turns + 1); }
        self.held = held;
        if !held && turns >= self.times { return None; }
        let (gone, len) = ((now - self.since).as_secs_f32() * 1000.0, whole(self.story, set));
        let step = at(self.story, set, gone % len);
        // (all of it is long: once the pointer's gone it rests as soon as the menu's there)
        if !held && self.story == ALL && matches!(step.0, Here(_)) { self.times = 0; return None; }
        Some(step)
    }
}

/// the option the pointer's on in the open list of the row `key`
pub fn pointed(st: &Prefs, key: &str) -> Option<usize> {
    if st.rows.get(st.popup?)?.key != key { return None; }
    match st.hover { Some(Hit::Pick(k)) => Some(k), _ => None }
}

/// one of the two little menus: where it is, and what it came from on the bar
struct Menu { at: [f32; 4], from: [f32; 4], pic: Pixmap }

/// a menu's picture, `room` clear round it
fn picture(which: usize, w: f32, h: f32, room: f32, s: f32) -> Pixmap {
    let mut pic = Pixmap::new(((w + 2.0 * room) * s).round().max(1.0) as u32, ((h + 2.0 * room) * s).round().max(1.0) as u32).expect("a size");
    let mut pm = pic.as_mut();
    let (light, quiet) = (if which == 0 { crate::dusk::rose() } else { crate::dusk::violet() }, crate::dusk::soft(crate::dusk::quiet(), 0.40));
    crate::prefs::boxed(&mut pm, room, room, w, h, R, fill(), 1.0, crate::dusk::soft(light, 0.55), s);
    let (x, iw) = (room + 15.0, w - 30.0);
    let mut bar = |x: f32, y: f32, w: f32, h: f32, r: f32, c| Painter::pill(&mut pm, x * s, y * s, w * s, h * s, r * s, c);
    if which == 0 {
        bar(x, room + 15.0, iw, 18.0, 9.0, crate::dusk::soft(crate::dusk::quiet(), 0.20));
        bar(x + 8.0, room + 21.0, iw * 0.34, 6.0, 3.0, light);
        for (i, k) in [0.62f32, 0.48, 0.70, 0.40].into_iter().enumerate() {
            let y = room + 45.0 + i as f32 * 21.0;
            bar(x, y, 13.0, 13.0, 4.0, crate::dusk::soft(if i % 2 == 0 { crate::dusk::violet() } else { crate::dusk::rose() }, 0.75));
            bar(x + 21.0, y + 3.5, (iw - 21.0) * k, 6.0, 3.0, quiet);
        }
    } else {
        let t = (iw - 8.0) / 2.0;
        for i in 0..4 { bar(x + (i % 2) as f32 * (t + 8.0), room + 15.0 + (i / 2) as f32 * 30.0, t, 22.0, 8.0, if i == 0 || i == 3 { crate::dusk::soft(light, 0.9) } else { crate::dusk::soft(crate::dusk::quiet(), 0.22) }); }
        for (i, k) in [0.72f32, 0.45].into_iter().enumerate() { let y = room + 82.0 + i as f32 * 18.0; bar(x, y, iw, 7.0, 3.5, crate::dusk::soft(crate::dusk::quiet(), 0.20)); bar(x, y, iw * k, 7.0, 3.5, crate::dusk::rose()); }
    }
    pic
}
fn fill() -> tiny_skia::Color { crate::draw::c(0x1d, 0x13, 0x48, 255) }
fn bytes(c: tiny_skia::Color) -> [u8; 4] { let c = c.premultiply().to_color_u8(); [c.red(), c.green(), c.blue(), c.alpha()] }

/// a menu on its way, drawn as a real one is: `ms` after it started, coming or going
fn moving(pm: &mut PixmapMut, set: &Set, m: &Menu, going: bool, ms: f32, s: f32) {
    if set.dynamic() {
        let k = if going { (1.0 - spring((DOUT.0 * set.fast.1, DOUT.1), ms)).max(0.0) } else { spring((DIN.0 * set.fast.0, DIN.1), ms) };
        if k <= 0.0 || going && ms >= set.lasts(Close) { return; }
        let (f, c, p) = (m.from, m.at, k.min(1.0));
        let (ow, oh) = ((c[2] - f[2]) * (k - p), (c[3] - f[3]) * (k - p));
        let (x, y) = (c[0] + (f[0] - c[0]) * (1.0 - p) - ow / 2.0, c[1] + (f[1] - c[1]) * (1.0 - p) - oh / 2.0);
        let (w, h) = ((f[2] + (c[2] - f[2]) * k).max(8.0), (f[3] + (c[3] - f[3]) * k).max(6.0));
        // (the picture without its room round it)
        let Some(pic) = m.pic.as_ref().clone_rect(tiny_skia::IntRect::from_xywh((ROOM * s).round() as i32, (ROOM * s).round() as i32, (c[2] * s).round() as u32, (c[3] * s).round() as u32).expect("a menu")) else { return };
        let (ax, ay) = ((x - 2.0).floor(), (y - 2.0).floor());
        let Some(mut lay) = Pixmap::new(((w + 5.0) * s).ceil() as u32, ((h + 5.0) * s).ceil() as u32) else { return };
        let (lw, lh) = (lay.width() as usize, lay.height() as usize);
        crate::draw::dyn_frame(lay.data_mut(), lw, lh, pic.data(), pic.width() as usize, pic.height() as usize, (x - ax) * s, (y - ay) * s, w * s, h * s, R.min(w / 2.0).min(h / 2.0) * s, bytes(fill()), (k / 0.14).clamp(0.0, 1.0), ((k - 0.2) / 0.45).clamp(0.0, 1.0));
        crate::draw::blit_over(pm, &lay, (ax * s).round() as i32, (ay * s).round() as i32, None);
        return;
    }
    let u = (ms / set.lasts(if going { Close } else { Open }).max(1.0)).clamp(0.0, 1.0);
    if going && u >= 1.0 { return; }
    let p = if going { 1.0 - crate::draw::curve(crate::draw::EXIT, u) } else { crate::draw::curve(crate::draw::ENTER, u) };
    let anim = set.anim();
    let a = match anim { Anim::Fx(_) => if going { -u.max(0.0001) } else { u }, _ => if going { 1.0 - u * u } else { 1.0 - (1.0 - u).powi(3) } };
    let Some(mut out) = Pixmap::new(m.pic.width(), m.pic.height()) else { return };
    crate::draw::still_apply(m.pic.data(), out.data_mut(), m.pic.width(), m.pic.height(), p, a, anim, s);
    crate::draw::blit_over(pm, &out, ((m.at[0] - ROOM) * s).round() as i32, ((m.at[1] - ROOM) * s).round() as i32, None);
}

fn there(pm: &mut PixmapMut, m: &Menu, s: f32) { crate::draw::blit_over(pm, &m.pic, ((m.at[0] - ROOM) * s).round() as i32, ((m.at[1] - ROOM) * s).round() as i32, None); }

/// one menu turning into the other, `t` of the way
fn turning(pm: &mut PixmapMut, set: &Set, a: &Menu, b: &Menu, t: f32, s: f32) {
    use crate::{flow, morph};
    let pic = |m: &Menu| -> Option<morph::Pic> {
        let p = m.pic.as_ref().clone_rect(tiny_skia::IntRect::from_xywh((ROOM * s).round() as i32, (ROOM * s).round() as i32, (m.at[2] * s).round() as u32, (m.at[3] * s).round() as u32)?)?;
        Some(morph::Pic { w: p.width() as usize, h: p.height() as usize, px: p.data().to_vec() })
    };
    let (Some(pa), Some(pb)) = (pic(a), pic(b)) else { return };
    let (sa, sb) = (morph::Skin::of(&pa, s), morph::Skin::of(&pb, s));
    let reach = 30.0;
    let (x0, y0) = ((a.at[0].min(b.at[0]) - reach).floor(), (a.at[1].min(b.at[1]) - reach).floor());
    let (x1, y1) = ((a.at[0] + a.at[2]).max(b.at[0] + b.at[2]) + reach, (a.at[1] + a.at[3]).max(b.at[1] + b.at[3]) + reach);
    let Some(mut lay) = Pixmap::new(((x1 - x0) * s).ceil() as u32, ((y1 - y0) * s).ceil() as u32) else { return };
    let (lw, lh) = (lay.width() as usize, lay.height() as usize);
    if set.turn == "glide" {
        let (b, _) = morph::shape(a.at, b.at, t);
        morph::carry(lay.data_mut(), lw, lh, (&pa, &sa), Some((&pb, &sb)), [(b[0] - x0) * s, (b[1] - y0) * s, b[2] * s, b[3] * s], t);
    } else {
        let end = |m: &Menu| flow::End { rect: m.at, r: R, sides: [false; 4], out_of: None };
        let (ea, eb) = (end(a), end(b));
        let look = flow::Look { ear: 0.0, fill: 0, line: None, soft: true, glass: false };
        flow::draw(lay.data_mut(), lw, lh, &flow::Side { pic: &pa, sk: &sa, end: &ea }, Some(&flow::Side { pic: &pb, sk: &sb, end: &eb }), &eb, t, s, (x0, y0), &look);
    }
    crate::draw::blit_over(pm, &lay, (x0 * s).round() as i32, (y0 * s).round() as i32, None);
}

#[allow(clippy::too_many_arguments)]
pub fn stage(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut Prefs, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) -> f32 {
    thread_local! { static PLAY: RefCell<Option<Play>> = const { RefCell::new(None) }; }
    if st.v["theme"]["animations"].as_bool() == Some(false) || crate::settings::is_still(&st.v) { return 0.0; }
    let hit = Hit::Set("noop", "menustage");
    let ways = crate::pages::menu_anims(&st.v).0;
    let look = pointed(st, "menu:anim").and_then(|k| ways.get(k)).map(|k| k.0.to_string());
    let hov = st.hover.as_ref() == Some(&hit);
    let way = look.clone().unwrap_or_else(|| st.v["theme"]["menuAnim"].as_str().unwrap_or("zoom").to_string());
    let set = Set { turn: st.v["menus"]["turn"].as_str().unwrap_or("liquid").to_string(), ms: crate::draw::menu_timing(), fast: crate::draw::dyn_fast(), way };
    let now = Instant::now();
    let step = PLAY.with(|c| {
        let mut c = c.borrow_mut();
        c.get_or_insert_with(|| Play { set: set.clone(), story: WAY, since: now, times: 0, held: false }).step(&set, hov || look.is_some(), now)
    });
    if step.is_some() { st.motion.moving = true; }
    hits.push((x, y, w, H, hit));
    let Some(pm) = pm else { return H };
    let Some(mut tmp) = Pixmap::new((w * s).round().max(1.0) as u32, (H * s).round().max(1.0) as u32) else { return H };
    let mut t = tmp.as_mut();
    let sky = crate::dusk::scene(t.width(), t.height(), crate::dusk::Hour::Dusk);
    t.draw_pixmap(0, 0, sky.as_ref().as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);

    // the bar with its two modules, and the menu of each by it
    let bottom = crate::pages::bar_edge(&st.v) == "bottom";
    let (bw, bh) = ((w * 0.46).clamp(240.0, 460.0).min(w - 24.0), 18.0);
    let (bx, by) = ((w - bw) / 2.0, if bottom { H - 12.0 - bh } else { 12.0 });
    Painter::pill(&mut t, bx * s, by * s, bw * s, bh * s, bh / 2.0 * s, fill());
    let menu = |i: usize| -> Menu {
        let (mw, mh) = if i == 0 { (262.0f32.min(w * 0.44), 138.0) } else { (212.0f32.min(w * 0.40), 120.0) };
        let (fw, mid) = if i == 0 { (64.0, w / 2.0) } else { (44.0, bx + bw - 34.0) };
        let at = [(mid - mw / 2.0).clamp(10.0, (w - mw - 10.0).max(10.0)).round(), if bottom { by - 9.0 - mh } else { by + bh + 9.0 }, mw.round(), mh];
        Menu { at, from: [mid - fw / 2.0, by + 5.0, fw, 8.0], pic: picture(i, at[2], mh, ROOM, s) }
    };
    for (i, (x, w)) in [(bx + 12.0, 34.0), (w / 2.0 - 32.0, 64.0), (bx + bw - 56.0, 44.0)].into_iter().enumerate() {
        Painter::pill(&mut t, x * s, (by + 5.0) * s, w * s, 8.0 * s, 4.0 * s, crate::dusk::soft([crate::dusk::quiet(), crate::dusk::rose(), crate::dusk::violet()][i], if i == 0 { 0.35 } else { 0.8 }));
    }
    let (kind, ms, slow) = step.unwrap_or((Here(0.0), 0.0, false));
    match kind {
        Here(_) => there(&mut t, &menu(0), s),
        There(_) => there(&mut t, &menu(1), s),
        Gone(_) => {}
        Open | Close => moving(&mut t, &set, &menu(0), kind == Close, ms, s),
        Turn | Back => {
            let (a, b) = if kind == Turn { (menu(0), menu(1)) } else { (menu(1), menu(0)) };
            // (off: the one goes and the other comes, each its own way)
            if set.turn == "off" { moving(&mut t, &set, &a, true, ms, s); moving(&mut t, &set, &b, false, ms, s); }
            else { turning(&mut t, &set, &a, &b, (ms / set.lasts(kind).max(1.0)).clamp(0.0, 1.0), s); }
        }
    }
    // what it is, and how long it takes
    let (name, what) = match kind {
        Turn | Back | There(_) => (crate::i18n::tr("One menu into another"), match set.turn.as_str() { "off" => crate::i18n::tr("Off").to_string(), k => format!("{}: {} ms", crate::i18n::tr(if k == "glide" { "Normal" } else { "Absorbed" }), set.says(Turn)) }),
        _ => (ways.iter().find(|k| k.0 == set.way).or(ways.first()).map_or("", |k| crate::i18n::tr(&k.1)), if kind == Close || matches!(kind, Gone(_)) { format!("{}: {} ms", crate::i18n::tr("Closing"), set.says(Close)) } else { format!("{}: {} ms", crate::i18n::tr("Opening"), set.says(Open)) }),
    };
    let what = if slow { format!("{}  ·  {what}", crate::i18n::tr("In slow motion")) } else { what };
    let ty = if bottom { 18.0 } else { H - 18.0 };
    p.text_k(&mut t, name, 16.0 * s, ty * s, 12.0 * s, crate::dusk::ink(), 5);
    let tw = p.width(&what, 11.0 * s) / s;
    p.text_k(&mut t, &what, (w - 16.0 - tw) * s, ty * s, 11.0 * s, crate::dusk::ink(), 0);
    crate::pages::blit_round(pm, &tmp, (x * s).round(), (y * s).round(), 20.0 * s);
    H
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn set(way: &str, turn: &str) -> Set { Set { way: way.into(), turn: turn.into(), ms: (320.0, 260.0), fast: (1.0, 1.0) } }

    /// a change plays by itself, what was changed; it ends with the menu there
    #[test]
    fn a_change_is_played() {
        let now = Instant::now();
        let after = |ms: u64| now + Duration::from_millis(ms);
        let mut p = Play { set: set("zoom", "glide"), story: WAY, since: now, times: 0, held: false };
        assert_eq!(p.step(&set("zoom", "glide"), false, after(5)), None, "nothing changed: at rest");
        let s = set("pop", "glide");
        assert_eq!(p.step(&s, false, after(10)).unwrap().0, Here(180.0));
        assert_eq!(p.step(&s, false, after(10 + 200)).unwrap().0, Close);
        assert_eq!(p.step(&s, false, after(10 + 180 + 260 + 260 + 50)).unwrap().0, Open);
        assert!(!p.step(&s, false, after(10 + 180 + 260 + 260 + 50)).unwrap().2);
        let (k, ms, slow) = p.step(&s, false, after(10 + 180 + 260 + 260 + 320 + 900 + 180 + 450)).unwrap();
        assert!(k == Close && slow && (ms - 130.0).abs() < 2.0, "the second time slowly, half way after half of 900 ms: {k:?} {ms} {slow}");
        assert_eq!(p.step(&s, false, after(10_000)), None, "and then it rests");
        let s = set("pop", "liquid");
        p.step(&s, false, after(10_000));
        assert_eq!(p.story, TURN);
        // the pointer on it: all of it, for as long as it's there; then to the end of it
        assert!(p.step(&s, true, after(60_000)).is_some());
        assert_eq!(p.story, ALL);
        assert!(p.step(&s, true, after(90_000)).is_some());
        // (let go of: on until the menu's there, and no further)
        let mut t = 90_001;
        while p.step(&s, false, after(t)).is_some() { t += 10; assert!(t < 95_000, "it rests soon"); }
        assert_eq!(p.step(&s, false, after(t + 10)), None);
    }

    /// every story starts and ends with the menu there, so it never jumps
    #[test]
    fn stories_begin_and_end_alike() {
        for s in [WAY, TURN, ALL] { assert!(matches!((s[0], s[s.len() - 1]), (Here(_), Here(_)))); }
        assert!((1.0 - spring((DOUT.0, DOUT.1), back_in(1.0))).abs() < 1e-3);
        assert!((spring(DIN, set("dynamic", "off").lasts(Open)) - 1.0).abs() < 2e-3);
    }

    /// each style looks like itself half way, and all end as the same menu
    #[test]
    fn each_style_is_its_own() {
        let m = || Menu { at: [60.0, 50.0, 262.0, 138.0], from: [160.0, 20.0, 64.0, 8.0], pic: picture(0, 262.0, 138.0, ROOM, 1.0) };
        let draw = |way: &str, ms: f32, going: bool| { let mut p = Pixmap::new(400, 250).unwrap(); moving(&mut p.as_mut(), &set(way, "off"), &m(), going, ms, 1.0); p };
        let ways = ["zoom", "pop", "slide", "drop", "fade", "unfold", "dynamic"];
        for (i, a) in ways.iter().enumerate() {
            for b in &ways[i + 1..] { assert!(draw(a, 30.0, false).data() != draw(b, 30.0, false).data(), "{a} {b} coming"); assert!(draw(a, 130.0, true).data() != draw(b, 130.0, true).data(), "{a} {b} going"); }
            assert!(draw(a, 5000.0, true).data().iter().all(|v| *v == 0), "{a} goes");
            assert!(draw(a, 5000.0, false).data()[(120 * 400 + 190) * 4 + 3] == 255, "{a} comes");
        }
        let (a, b) = (m(), Menu { at: [170.0, 50.0, 212.0, 120.0], from: [0.0; 4], pic: picture(1, 212.0, 120.0, ROOM, 1.0) });
        let turn = |k: &str| { let mut p = Pixmap::new(420, 250).unwrap(); turning(&mut p.as_mut(), &set("zoom", k), &a, &b, 0.2, 1.0); p };
        assert!(turn("glide").data() != turn("liquid").data() && turn("glide").data().iter().any(|v| *v > 0));
    }
}
