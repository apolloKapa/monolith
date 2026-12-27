//! The carpet on Desktop mode's desktop (its weave and its cloth are carpet.rs): one surface over
//! the icons, under the windows. A click folds back the corner nearest it, and what's under it can
//! be reached; another lays it down again. Icons dragged over it: the corner opens for them, and
//! once they're let go it falls over them. A drag moves the carpet, a right click has its menu.
//! Nothing happens to the files: they're where they were, only covered.
//!
//! Surfaces of one layer lie in the order they came in: an icon that came after the carpet would
//! lie on it. So the carpet gets a new surface then (`fresh`), which takes over once it's drawn;
//! dragged, it's the same: the old one keeps the pointer, the new one follows it.

use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{FrameCallbackData, Region},
    reexports::client::{protocol::{wl_shm, wl_surface}, Proxy},
    seat::pointer::{PointerEvent, PointerEventKind},
    shell::{wlr_layer::Layer, WaylandSurface},
    shm::slot::SlotPool,
};
use tiny_skia::{Color, Pixmap};

use super::{own, IconSurf};
use crate::carpet::{self, Lie, Pattern, Wool};
use crate::{deskicons, draw, menu, settings, tray, App, ExactBuffer};

const EDGE: i32 = carpet::EDGE as i32;
/// how far a corner lifts when the pointer is at it
const PEEK: f32 = 0.15;
const OPEN_MS: f32 = 430.0;
const SHUT_MS: f32 = 300.0;
const WAVE_MS: f32 = 700.0;
const ROLL_MS: f32 = 850.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Size { Small, Medium, Large }

/// Settings → Desktop mode → the carpet's rows
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Opts { on: bool, pattern: Pattern, theme: bool, size: Size }
pub(super) fn opts(v: &serde_json::Value) -> Opts {
    let c = &v["desktop"]["carpet"];
    Opts {
        on: c["enabled"].as_bool() == Some(true),
        pattern: match c["pattern"].as_str() { Some("kilim") => Pattern::Kilim, Some("plain") => Pattern::Plain, _ => Pattern::Persian },
        theme: c["colours"].as_str() == Some("theme"),
        size: match c["size"].as_str() { Some("small") => Size::Small, Some("large") => Size::Large, _ => Size::Medium },
    }
}

/// where it lies: the room it may lie in (left, top, right, bottom), its corner, how big it is
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geo { room: (i32, i32, i32, i32), at: (i32, i32), size: (u32, u32) }
impl Geo {
    fn has(&self, x: f64, y: f64, out: f64) -> bool { x >= self.at.0 as f64 - out && y >= self.at.1 as f64 - out && x <= (self.at.0 + self.size.0 as i32) as f64 + out && y <= (self.at.1 + self.size.1 as i32) as f64 + out }
    fn kept(&self, at: (i32, i32)) -> (i32, i32) { let r = self.room; (at.0.clamp(r.0, (r.2 - self.size.0 as i32).max(r.0)), at.1.clamp(r.1, (r.3 - self.size.1 as i32).max(r.1))) }
    /// its place as shares of the room it has to move in
    fn share(&self) -> (f64, f64) {
        let r = self.room;
        let f = |a: i32, lo: i32, hi: i32| if hi > lo { (a - lo) as f64 / (hi - lo) as f64 } else { 0.5 };
        (f(self.at.0, r.0, r.2 - self.size.0 as i32), f(self.at.1, r.1, r.3 - self.size.1 as i32))
    }
    fn put(mut self, s: (f64, f64)) -> Geo {
        let r = self.room;
        let f = |s: f64, lo: i32, hi: i32| lo + (s.clamp(0.0, 1.0) * (hi - lo).max(0) as f64).round() as i32;
        self.at = (f(s.0, r.0, r.2 - self.size.0 as i32), f(s.1, r.1, r.3 - self.size.1 as i32));
        self
    }
}
/// how big it is in a room: three by two
fn measure(room: (i32, i32, i32, i32), size: Size) -> Geo {
    let (w, h) = ((room.2 - room.0).max(60) as f64, (room.3 - room.1).max(40) as f64);
    let tall = h * match size { Size::Small => 0.36, Size::Medium => 0.48, Size::Large => 0.62 };
    let wide = (tall * 1.5).min(w * 0.8);
    Geo { room, at: (room.0, room.1), size: (wide.round() as u32, (wide / 1.5).round() as u32) }
}

/// The cloth in time: what it's on its way to, and how it lies now
pub(super) struct Cloth {
    lie: Lie,
    /// where the corner goes (0 flat, PEEK, 1 open), from where, since when
    goal: f32,
    from: f32,
    at: Option<Instant>,
    /// another corner to fold once this one is down
    next: Option<((bool, bool), f32)>,
    wave: Option<Instant>,
    /// rolled out (true) or up, since when
    roll: Option<(bool, Instant)>,
}
impl Cloth {
    fn new(rolled: bool) -> Cloth { Cloth { lie: Lie { roll: if rolled { 0.0 } else { 1.0 }, ..Default::default() }, goal: 0.0, from: 0.0, at: None, next: None, wave: None, roll: rolled.then(|| (true, Instant::now())) } }
    /// what it comes to lie as
    fn end(&self) -> (f32, (bool, bool)) { self.next.map_or((self.goal, self.lie.corner), |n| (n.1, n.0)) }
    fn open(&self) -> bool { self.end().0 > PEEK }
    fn to(&mut self, corner: (bool, bool), goal: f32, now: Instant) {
        if self.end() == (goal, corner) || goal == 0.0 && self.end().0 == 0.0 { return; }
        self.next = None;
        let mut goal = goal;
        if goal > 0.0 && corner != self.lie.corner {
            if self.lie.fold > 0.004 { self.next = Some((corner, goal)); goal = 0.0; } else { self.lie.corner = corner; }
        }
        if goal == self.goal { return; }
        (self.from, self.goal, self.at) = (self.lie.fold, goal, Some(now));
    }
    fn moves(&self) -> bool { self.at.is_some() || self.wave.is_some() || self.roll.is_some() }
    /// on to `now`, `speed` the animations' own (0: off)
    fn step(&mut self, now: Instant, speed: f32) {
        let part = |t: Instant, ms: f32| if speed <= 0.0 { 1.0 } else { (now.saturating_duration_since(t).as_secs_f32() * 1000.0 * speed / ms).min(1.0) };
        let l = &mut self.lie;
        l.fat = 1.0;
        l.wave = (0.0, 0.0);
        if let Some((out, t0)) = self.roll {
            let t = part(t0, ROLL_MS);
            let e = t * t * (3.0 - 2.0 * t);
            l.roll = if out { e } else { 1.0 - e };
            if t >= 1.0 { self.roll = None; if out && speed > 0.0 { self.wave = Some(now); } }
        }
        if let Some(t0) = self.at {
            let shut = self.goal < self.from;
            let far = (self.goal - self.from).abs();
            let ms = if shut { SHUT_MS } else { OPEN_MS } * (0.45 + 0.55 * far.min(1.0));
            let t = part(t0, ms);
            // (folded back it slows down as it gets there; let go it falls, faster and faster)
            let e = if shut { t.powf(1.7) } else { 1.0 - (1.0 - t).powi(3) };
            l.fold = self.from + (self.goal - self.from) * e;
            let air = (std::f32::consts::PI * t).sin() * far;
            l.fat = if shut { 1.0 + 2.6 * air - 0.8 * t * far } else { 1.0 + 1.5 * air };
            if shut && far > 0.3 { l.wave = (l.fold, 0.75 * t); }
            if t >= 1.0 {
                l.fold = self.goal; l.fat = 1.0; self.at = None;
                if shut && far > 0.3 && speed > 0.0 { self.wave = Some(now); }
                if let Some((c, g)) = self.next.take() { l.corner = c; (self.from, self.goal, self.at) = (l.fold, g, Some(now)); }
            }
        }
        if let Some(t0) = self.wave {
            // (the air under it runs out to the other side)
            let t = part(t0, WAVE_MS);
            let e = 1.0 - (1.0 - t) * (1.0 - t);
            l.wave = (e * 2.6, (1.0 - t).powf(1.3));
            if t >= 1.0 { self.wave = None; l.wave = (0.0, 0.0); }
        }
    }
}

struct Press { from: (f64, f64), at: (f64, f64), moved: bool }

pub(super) struct Carpet {
    surf: IconSurf,
    /// the surface that takes over once it's drawn (dragged: once it's let go), and whether it's drawn
    fresh: Option<(IconSurf, bool)>,
    tex: Pixmap,
    made: String,
    opts: Opts,
    geo: Geo,
    cloth: Cloth,
    press: Option<Press>,
    /// opened for icons held over it; when it falls over them
    lent: bool,
    fall: Option<Instant>,
    leaving: bool,
}

fn mix(a: Color, b: Color, t: f32) -> Color { let f = |x: f32, y: f32| (x + (y - x) * t).clamp(0.0, 1.0); Color::from_rgba(f(a.red(), b.red()), f(a.green(), b.green()), f(a.blue(), b.blue()), 1.0).unwrap_or(a) }
/// its colours: the old ones (madder, indigo, undyed wool), or made of the theme's own
fn wool(p: &draw::Painter, theme: bool) -> Wool {
    // (the shell's pictures are blue first)
    let c = |r: u8, g: u8, b: u8| Color::from_rgba8(b, g, r, 255);
    if !theme { return Wool { field: c(24, 33, 78), deep: c(13, 18, 44), border: c(201, 150, 138), light: c(236, 217, 192), gold: c(201, 151, 72), red: c(139, 38, 44), leaf: c(94, 116, 110), ink: c(58, 22, 30) }; }
    let col = &p.colors;
    let (a, b, d) = (mix(col.accent, col.accent, 0.0), col.m("secondary", (150, 150, 160), 1.0), col.m("tertiary", (180, 160, 140), 1.0));
    let (dark, white) = (Color::BLACK, Color::WHITE);
    Wool { field: mix(a, dark, 0.72), deep: mix(a, dark, 0.85), border: mix(b, dark, 0.22), light: mix(a, white, 0.80), gold: mix(d, white, 0.12), red: mix(d, dark, 0.52), leaf: mix(b, dark, 0.45), ink: mix(a, dark, 0.90) }
}

fn place_file() -> std::path::PathBuf {
    std::env::var("XDG_STATE_HOME").ok().filter(|x| !x.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/state")).join("monolith/desktop-carpet.json")
}
fn load_place() -> Option<(f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(place_file()).ok()?).ok()?;
    Some((v["x"].as_f64()?, v["y"].as_f64()?))
}
fn save_place(s: (f64, f64)) {
    let f = place_file();
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let tmp = f.with_extension("json.new");
    if std::fs::write(&tmp, serde_json::json!({ "x": s.0, "y": s.1 }).to_string()).is_ok() { let _ = std::fs::rename(&tmp, &f); }
}

impl Carpet {
    fn is(&self, id: &wayland_client::backend::ObjectId) -> bool { &self.surf.layer.wl_surface().id() == id }
    fn corner_near(&self, x: f64, y: f64) -> (bool, bool) { (x > self.geo.size.0 as f64 / 2.0, y > self.geo.size.1 as f64 / 2.0) }
    /// whether a place of the screen is under the cloth, as it comes to lie
    pub(super) fn covers(&self, x: f64, y: f64) -> bool {
        if self.leaving { return false; }
        let (fold, corner) = self.cloth.end();
        let l = Lie { fold: if fold > PEEK { fold } else { 0.0 }, corner, ..Default::default() };
        l.covers((x - self.geo.at.0 as f64) as f32, (y - self.geo.at.1 as f64) as f32, self.geo.size.0 as f32, self.geo.size.1 as f32)
    }
}

impl super::DeskIcons {
    /// an icon's middle on the screen
    fn mid(&self, cell: (u32, u32)) -> (f64, f64) { let (p, (cw, _)) = (self.pos(cell), deskicons::cell(self.size)); (p.0 as f64 + cw as f64 / 2.0, p.1 as f64 + 6.0 + self.size as f64 / 2.0) }
    /// whether the carpet lies over a cell's icon (it can't be seen: nothing may be done to it unseen)
    pub(super) fn hidden(&self, cell: (u32, u32)) -> bool { let m = self.mid(cell); self.carpet.as_ref().is_some_and(|c| c.covers(m.0, m.1)) }
    /// the cells it covers whole, the name under the icon too, when it's laid down
    pub(super) fn under(&self) -> std::collections::HashSet<(u32, u32)> {
        let Some(g) = self.carpet.as_ref().filter(|c| !c.leaving).map(|c| c.geo) else { return Default::default() };
        let (cw, ch) = deskicons::cell(self.size);
        (0..self.grid.0).flat_map(|c| (0..self.grid.1).map(move |r| (c, r))).filter(|c| {
            let p = self.pos(*c);
            g.has(p.0 as f64 + cw as f64 * 0.12, p.1 as f64 + 4.0, 0.0) && g.has(p.0 as f64 + cw as f64 * 0.88, (p.1 + ch as i32) as f64 - 6.0, 0.0)
        }).collect()
    }
    pub(super) fn on_carpet(&self, x: f64, y: f64) -> bool { self.carpet.as_ref().is_some_and(|c| !c.leaving && c.geo.has(x, y, 0.0)) }
}

impl App {
    /// The carpet as the settings have it, in the room the icons have: made, moved, woven anew,
    /// rolled out or up
    pub(super) fn sync_carpet(&mut self, v: &serde_json::Value, room: (i32, i32, i32, i32)) {
        let o = opts(v);
        let Some(out) = self.icons.out.clone() else { self.icons.carpet = None; return };
        let now = Instant::now();
        if !o.on {
            let Some(c) = &mut self.icons.carpet else { return };
            if !c.leaving { c.leaving = true; c.fall = None; c.cloth.to((false, false), 0.0, now); c.surf.drawn.clear(); self.draw_carpet(); }
            return;
        }
        let scale = self.icons.scale.max(1);
        let mut geo = measure(room, o.size);
        let made = format!("{:?} {} {:?} {scale} {}", o.pattern, o.theme, geo.size, if o.theme { format!("{:?}", wool(&self.painter, true)) } else { String::new() });
        geo = match load_place() { Some(s) => geo.put(s), None => { let g = self.carpet_spot(geo); save_place(g.share()); g } };
        if let Some(c) = &mut self.icons.carpet {
            if c.leaving { c.leaving = false; c.cloth.roll = Some((true, now)); c.surf.drawn.clear(); }
            c.opts = o.clone();
            if c.made == made && c.geo == geo { self.carpet_lumps(); self.draw_carpet(); return; }
            if c.press.is_some() { return; }
        }
        let same = self.icons.carpet.as_ref().is_some_and(|c| c.made == made);
        if !same {
            let sc = scale as u32;
            let Some(tex) = carpet::weave(geo.size.0 * sc, geo.size.1 * sc, o.pattern, &wool(&self.painter, o.theme)) else { return };
            match &mut self.icons.carpet {
                // (another pattern: shaken once, so that it's seen to be another)
                Some(c) => { c.tex = tex; c.made = made; c.surf.drawn.clear(); if draw::animations_on() { c.cloth.wave = Some(now); } }
                None => {
                    // (there as the desktop comes up; rolled out when it's turned on)
                    let rolled = draw::animations_on() && self.started.elapsed() > Duration::from_secs(8);
                    let layer = self.icon_layer_on(&out, (geo.at.0 - EDGE, geo.at.1 - EDGE), (geo.size.0 + 2 * EDGE as u32, geo.size.1 + 2 * EDGE as u32), false, Layer::Bottom);
                    layer.set_keyboard_interactivity(smithay_client_toolkit::shell::wlr_layer::KeyboardInteractivity::None);
                    let surf = IconSurf { key: String::new(), layer, pool: None, at: geo.at, configured: false, drawn: String::new() };
                    self.icons.carpet = Some(Carpet { surf, fresh: None, tex, made, opts: o, geo, cloth: Cloth::new(rolled), press: None, lent: false, fall: None, leaving: false });
                    self.carpet_input();
                }
            }
        }
        if let Some(c) = self.icons.carpet.as_mut().filter(|c| c.geo != geo) {
            // (another size: a surface of that size takes over)
            let sized = c.geo.size != geo.size;
            c.geo = geo;
            if sized { c.fresh = None; self.carpet_raise(); } else { c.surf.at = geo.at; c.surf.layer.set_margin(geo.at.1 - EDGE, 0, 0, geo.at.0 - EDGE); c.surf.layer.commit(); }
        }
        self.carpet_lumps();
        self.draw_carpet();
    }

    /// Where it lies the first time: where the fewest icons and widgets are
    fn carpet_spot(&self, geo: Geo) -> Geo {
        let ic = &self.icons;
        let widgets = ic.out.as_ref().map(|o| self.icon_cells_under_widgets(o, ic.origin, ic.grid, ic.size)).unwrap_or_default();
        let mut best: Option<(usize, Geo)> = None;
        for y in [0.5, 0.75, 0.25, 1.0, 0.0] { for x in [0.5, 0.65, 0.35, 0.85, 0.15, 1.0, 0.0] {
            let g = geo.put((x, y));
            let over = |c: &(u32, u32)| { let m = ic.mid(*c); g.has(m.0, m.1, 0.0) };
            let n = 3 * ic.items.iter().filter(|i| over(&i.cell)).count() + widgets.iter().filter(|c| over(c)).count();
            if best.as_ref().is_none_or(|b| n < b.0) { best = Some((n, g)); }
        } }
        best.map_or(geo, |b| b.1)
    }

    /// the cells it's going to lie on, before the icons are placed (new ones go round it)
    pub(super) fn carpet_cells(&self, v: &serde_json::Value, room: (i32, i32, i32, i32)) -> std::collections::HashSet<(u32, u32)> {
        let o = opts(v);
        let Some(s) = load_place().filter(|_| o.on) else { return Default::default() };
        let g = measure(room, o.size).put(s);
        let ic = &self.icons;
        (0..ic.grid.0).flat_map(|c| (0..ic.grid.1).map(move |r| (c, r))).filter(|c| { let m = ic.mid(*c); g.has(m.0, m.1, 0.0) }).collect()
    }

    /// what lies under it, seen as small bumps
    pub(super) fn carpet_lumps(&mut self) {
        let ic = &self.icons;
        let Some(c) = &ic.carpet else { return };
        let g = c.geo;
        let lumps: Vec<(f32, f32)> = ic.items.iter().map(|i| ic.mid(i.cell)).filter(|m| g.has(m.0, m.1, -20.0)).take(80)
            .map(|m| (((m.0 - g.at.0 as f64) / g.size.0 as f64) as f32, ((m.1 - g.at.1 as f64) / g.size.1 as f64) as f32)).collect();
        if let Some(c) = &mut self.icons.carpet { if c.cloth.lie.lumps != lumps { c.cloth.lie.lumps = lumps; c.surf.drawn.clear(); } }
    }

    /// clicks are its own only where there's cloth: the bare corner's are the icons' and the wallpaper's
    fn carpet_input(&mut self) {
        let Some(c) = &self.icons.carpet else { return };
        let Ok(r) = Region::new(&self.compositor) else { return };
        if !c.leaving {
            let (fold, corner) = c.cloth.end();
            for (x, y, w, h) in (Lie { fold, corner, ..Default::default() }).boxes(c.geo.size.0 as f32, c.geo.size.1 as f32) { r.add(x + EDGE, y + EDGE, w, h); }
        }
        c.surf.layer.wl_surface().set_input_region(Some(r.wl_region()));
        c.surf.layer.commit();
    }

    /// a new surface for it, on top of the icons that came since
    pub(super) fn carpet_raise(&mut self) {
        let Some(out) = self.icons.out.clone() else { return };
        let Some((at, size)) = self.icons.carpet.as_ref().filter(|c| c.fresh.is_none()).map(|c| (c.geo.at, c.geo.size)) else { return };
        let layer = self.icon_layer_on(&out, (at.0 - EDGE, at.1 - EDGE), (size.0 + 2 * EDGE as u32, size.1 + 2 * EDGE as u32), true, Layer::Bottom);
        if let Some(c) = &mut self.icons.carpet { c.fresh = Some((IconSurf { key: String::new(), layer, pool: None, at, configured: false, drawn: String::new() }, false)); }
    }

    /// the new surface is the carpet from now on
    fn carpet_take_over(&mut self) {
        let Some(c) = &mut self.icons.carpet else { return };
        let Some((mut f, _)) = c.fresh.take() else { return };
        f.at = c.geo.at;
        f.layer.set_margin(f.at.1 - EDGE, 0, 0, f.at.0 - EDGE);
        c.surf = f;
        self.carpet_input();
        if let Some(c) = &mut self.icons.carpet { c.surf.drawn.clear(); }
        self.draw_carpet();
    }

    pub(crate) fn draw_carpet(&mut self) {
        if self.lock_covers() { return; }
        let Some(s) = self.icons.carpet.as_ref().filter(|c| c.surf.configured).map(|c| c.surf.layer.wl_surface().clone()) else { return };
        // (carried: the old surface shows nothing any more)
        if self.icons.carpet.as_ref().is_some_and(|c| c.press.as_ref().is_some_and(|p| p.moved)) { return; }
        if self.hold(&s) { return; }
        let speed = draw::anim_speed();
        let Some(c) = &mut self.icons.carpet else { return };
        c.cloth.step(Instant::now(), speed);
        if c.leaving && !c.cloth.moves() {
            if c.cloth.lie.roll <= 0.0 || speed <= 0.0 { self.icons.carpet = None; return; }
            c.cloth.roll = Some((false, Instant::now()));
        }
        let moves = c.cloth.moves();
        let want = if moves { String::new() } else { format!("{:?}", c.cloth.lie) };
        if !moves && c.surf.drawn == want { return; }
        let _prof = crate::prof::Span::new("draw_carpet");
        let sc = self.icons.scale.max(1);
        if !paint(&mut c.surf, &c.tex, c.geo.size, &c.cloth.lie, sc, &self.shm, moves.then_some(&self.qh)) { return; }
        c.surf.drawn = want;
    }

    /// the new surface, drawn once with the carpet as it lies
    fn draw_carpet_fresh(&mut self) {
        let sc = self.icons.scale.max(1);
        let Some(c) = &mut self.icons.carpet else { return };
        let carried = c.press.as_ref().is_some_and(|p| p.moved);
        let Some((f, done)) = &mut c.fresh else { return };
        if !paint(f, &c.tex, c.geo.size, &c.cloth.lie, sc, &self.shm, None) { return; }
        *done = true;
        if !carried { self.carpet_take_over(); return; }
        // (seen where it's carried now: no longer where it was)
        let (w, h) = ((c.geo.size.0 as i32 + 2 * EDGE) * sc, (c.geo.size.1 as i32 + 2 * EDGE) * sc);
        if let Some((b, canvas)) = c.surf.pool.as_mut().and_then(|p| p.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888).ok()) {
            canvas.fill(0);
            let s = c.surf.layer.wl_surface();
            s.damage_buffer(0, 0, w, h);
            if b.attach_to(s).is_ok() { c.surf.layer.commit(); }
        }
    }

    pub(super) fn carpet_configure(&mut self, layer: &smithay_client_toolkit::shell::wlr_layer::LayerSurface) -> bool {
        let Some(c) = &mut self.icons.carpet else { return false };
        if &c.surf.layer == layer { c.surf.configured = true; c.surf.drawn.clear(); self.draw_carpet(); return true; }
        if let Some((f, _)) = c.fresh.as_mut().filter(|(f, _)| &f.layer == layer) { f.configured = true; self.draw_carpet_fresh(); return true; }
        false
    }
    pub(super) fn carpet_closed(&mut self, layer: &smithay_client_toolkit::shell::wlr_layer::LayerSurface) {
        if self.icons.carpet.as_ref().is_some_and(|c| &c.surf.layer == layer || c.fresh.as_ref().is_some_and(|f| &f.0.layer == layer)) { self.icons.carpet = None; }
    }
    /// a frame of its own is on the screen: the next one, if this surface is its
    pub(crate) fn carpet_frame(&mut self, s: &wl_surface::WlSurface) -> bool {
        if !self.icons.carpet.as_ref().is_some_and(|c| c.is(&s.id())) { return false; }
        self.draw_carpet();
        true
    }

    /// a corner folded back, or down; what's covered by it isn't selected any longer
    fn carpet_to(&mut self, corner: (bool, bool), goal: f32) {
        let Some(c) = &mut self.icons.carpet else { return };
        if c.leaving || c.cloth.roll.is_some() { return; }
        let was = c.cloth.end();
        c.cloth.to(corner, goal, Instant::now());
        if c.cloth.end() == was { return; }
        c.fall = None;
        if goal <= PEEK { c.lent = false; }
        c.surf.drawn.clear();
        self.carpet_input();
        self.unselect_hidden();
        self.draw_carpet();
    }
    pub(super) fn unselect_hidden(&mut self) {
        let ic = &self.icons;
        let gone: Vec<String> = ic.items.iter().filter(|i| ic.sel.contains(&i.key) && ic.hidden(i.cell)).map(|i| i.key.clone()).collect();
        if gone.is_empty() || ic.press.is_some() { return; }
        for k in gone { self.icons.sel.remove(&k); }
        self.icon_keys_off();
        self.icons_draw_all();
    }

    /// icons held at (x, y) on the screen: the corner nearest them opens as they come over it
    pub(super) fn carpet_near(&mut self, x: f64, y: f64) {
        let Some(c) = &mut self.icons.carpet else { return };
        if c.leaving || c.press.is_some() { return; }
        if c.geo.has(x, y, 10.0) {
            c.fall = None;
            if !c.cloth.open() {
                c.lent = true;
                let corner = c.corner_near(x - c.geo.at.0 as f64, y - c.geo.at.1 as f64);
                self.carpet_to(corner, 1.0);
            }
        } else if c.lent && !c.geo.has(x, y, 50.0) { let k = c.cloth.end().1; self.carpet_to(k, 0.0); }
    }
    /// they were let go at (x, y): over the carpet, it falls over them in a moment
    pub(super) fn carpet_dropped(&mut self, x: f64, y: f64) {
        self.carpet_lumps();
        let Some(c) = &mut self.icons.carpet else { return };
        if !c.cloth.open() { return; }
        if !c.geo.has(x, y, 0.0) { if c.lent { let k = c.cloth.end().1; self.carpet_to(k, 0.0); } return; }
        let wait = Duration::from_millis(450);
        c.fall = Some(Instant::now() + wait);
        let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(wait + Duration::from_millis(5)), |_, _, app: &mut App| {
            if let Some(k) = app.icons.carpet.as_ref().filter(|c| c.fall.is_some_and(|t| t <= Instant::now())).map(|c| c.cloth.end().1) { app.carpet_to(k, 0.0); }
            calloop::timer::TimeoutAction::Drop
        });
    }

    /// a pointer event on it; whether it was its own
    pub(super) fn carpet_pointer(&mut self, e: &PointerEvent) -> bool {
        if !self.icons.carpet.as_ref().is_some_and(|c| c.is(&e.surface.id())) { return false; }
        if self.lock.is_some() { return true; }
        let (x, y) = (e.position.0 - EDGE as f64, e.position.1 - EDGE as f64);
        let hypr = crate::hypr::here();
        let Some(c) = &mut self.icons.carpet else { return true };
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if c.press.is_some() { if !hypr { self.carpet_drag_to(x, y); } return true; }
                if c.cloth.open() || self.icons.press.is_some() || self.icons.band.is_some() || !draw::animations_on() { return true; }
                // (at a corner: it lifts a little)
                let (w, h) = (c.geo.size.0 as f64, c.geo.size.1 as f64);
                let k = c.corner_near(x, y);
                let near = x.min(w - x) < w * 0.20 && y.min(h - y) < h * 0.30;
                self.carpet_to(k, if near { PEEK } else { 0.0 });
            }
            PointerEventKind::Leave { .. } => { if c.press.is_none() && !c.cloth.open() { let k = c.cloth.end().1; self.carpet_to(k, 0.0); } }
            PointerEventKind::Press { button: 0x110, .. } => {
                if c.press.as_ref().is_some_and(|p| p.moved) { self.carpet_up(); return true; }
                c.press = Some(Press { from: (x, y), at: (x, y), moved: false });
                self.icons_deselect();
                if hypr { self.icon_hold_watch(); }
            }
            PointerEventKind::Release { button: 0x110, .. } => {
                // (Hyprland says it came up as the pointer leaves the surface: the real one is icon_up)
                if hypr && c.press.as_ref().is_some_and(|p| p.moved) { return true; }
                if hypr { crate::hypr::eval("if MonolithDesk then MonolithDesk.iconHeld = nil end"); }
                if c.press.as_ref().is_some_and(|p| p.moved) { self.carpet_up(); return true; }
                if c.press.take().is_none() { return true; }
                if c.cloth.open() { let k = c.cloth.end().1; self.carpet_to(k, 0.0); } else { let k = c.corner_near(x, y); self.carpet_to(k, 1.0); }
            }
            PointerEventKind::Press { button: 0x111, .. } => { let at = c.geo.at; self.open_carpet_menu(at.0 as f64 + x, at.1 as f64 + y); }
            _ => {}
        }
        true
    }
    pub(super) fn carpet_held(&self) -> bool { self.icons.carpet.as_ref().is_some_and(|c| c.press.is_some()) }
    /// Hyprland: the pointer, asked of it, on the icons' screen
    pub(super) fn carpet_poll(&mut self, sx: f64, sy: f64) { if let Some(at) = self.icons.carpet.as_ref().map(|c| c.surf.at) { self.carpet_drag_to(sx - at.0 as f64, sy - at.1 as f64); } }

    /// the held carpet's pointer at (x, y) on it: past a few pixels it's carried
    fn carpet_drag_to(&mut self, x: f64, y: f64) {
        let Some(c) = &mut self.icons.carpet else { return };
        if c.leaving { return; }
        let Some(p) = &mut c.press else { return };
        p.at = (x, y);
        let (dx, dy) = (x - p.from.0, y - p.from.1);
        if !p.moved {
            if dx * dx + dy * dy <= 36.0 { return; }
            p.moved = true;
            // (it's carried as it lies: nothing on it moves meanwhile)
            c.cloth.wave = None;
            c.cloth.step(Instant::now(), 0.0);
            c.fall = None;
            c.fresh = None;
            self.carpet_raise();
        }
        let Some(c) = &mut self.icons.carpet else { return };
        let to = c.geo.kept((c.surf.at.0 + dx.round() as i32, c.surf.at.1 + dy.round() as i32));
        c.geo.at = to;
        if let Some((f, _)) = c.fresh.as_mut().filter(|(f, _)| f.at != to) { f.at = to; f.layer.set_margin(to.1 - EDGE, 0, 0, to.0 - EDGE); f.layer.commit(); }
    }
    /// let go: it lies there, a wave going through it as it comes down
    pub(super) fn carpet_up(&mut self) {
        let Some(c) = &mut self.icons.carpet else { return };
        if !c.press.take().is_some_and(|p| p.moved) { return; }
        save_place(c.geo.share());
        if draw::animations_on() { c.cloth.wave = Some(Instant::now()); }
        // (not drawn yet: it takes over when it is)
        if c.fresh.as_ref().is_some_and(|f| f.1) { self.carpet_take_over(); }
        self.unselect_hidden();
        self.carpet_lumps();
        self.draw_carpet();
    }

    fn open_carpet_menu(&mut self, x: f64, y: f64) {
        let Some(out) = self.icons.out.clone() else { return };
        let Some(c) = &self.icons.carpet else { return };
        let e = |id: i32, label: &str| tray::Entry { id, label: label.into(), enabled: true, separator: false, toggle: None, depth: 0 };
        let n = self.icons.items.iter().filter(|i| { let m = self.icons.mid(i.cell); c.geo.has(m.0, m.1, 0.0) && own(i) }).count();
        let mut v = Vec::new();
        if n > 0 { v.push(tray::Entry { id: menu::W_LABEL, label: if n == 1 { crate::i18n::tr("1 thing under it").to_string() } else { crate::i18n::trf("{} things under it", &[&n]) }, enabled: false, separator: false, toggle: None, depth: 0 }); }
        v.extend([e(menu::I_CARPET_FOLD, if c.cloth.open() { "Lay it down" } else { "Fold a corner back" }), e(menu::I_CARPET_NEXT, "Another pattern"), e(menu::I_CARPET, "Roll up the carpet")]);
        self.icons.menu_at = Some((x, y));
        self.open_rows_menu(&out, x, y, "icons:".into(), v);
    }
    pub(super) fn carpet_pick(&mut self, id: i32) {
        match id {
            menu::I_CARPET => {
                let on = opts(&crate::prefs::load()).on;
                settings::write("desktop.carpet.enabled", (!on).into());
                self.sync_icons();
            }
            menu::I_CARPET_NEXT => {
                let next = match self.icons.carpet.as_ref().map(|c| c.opts.pattern) { Some(Pattern::Persian) => "kilim", Some(Pattern::Kilim) => "plain", _ => "persian" };
                settings::write("desktop.carpet.pattern", next.into());
                self.sync_icons();
            }
            _ => {
                let Some((x, y)) = self.icons.menu_at else { return };
                let Some(c) = &self.icons.carpet else { return };
                let k = if c.cloth.open() { c.cloth.end().1 } else { c.corner_near(x - c.geo.at.0 as f64, y - c.geo.at.1 as f64) };
                let goal = if c.cloth.open() { 0.0 } else { 1.0 };
                self.carpet_to(k, goal);
            }
        }
    }
}

/// drawn on a surface as it lies; whether it was
fn paint(sf: &mut IconSurf, tex: &Pixmap, size: (u32, u32), lie: &Lie, sc: i32, shm: &smithay_client_toolkit::shm::Shm, next: Option<&smithay_client_toolkit::reexports::client::QueueHandle<App>>) -> bool {
    if !sf.configured { return false; }
    let (w, h) = ((size.0 as i32 + 2 * EDGE) * sc, (size.1 as i32 + 2 * EDGE) * sc);
    let pool = match &mut sf.pool { Some(p) => p, None => { let Ok(p) = SlotPool::new((w * h * 4 * 2) as usize, shm) else { return false }; sf.pool.insert(p) } };
    let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return false };
    carpet::draw(canvas, w as usize, h as usize, tex, sc as f32, lie);
    let s = sf.layer.wl_surface();
    s.set_buffer_scale(sc);
    s.damage_buffer(0, 0, w, h);
    if let Some(q) = next { s.frame(q, FrameCallbackData(s.clone())); }
    if buffer.attach_to(s).is_err() { return false; }
    sf.layer.commit();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// it stays in its room, and comes back where it was put
    #[test]
    fn it_lies_where_it_was_put() {
        let room = (0, 48, 1920, 1080);
        for size in [Size::Small, Size::Medium, Size::Large] {
            let g = measure(room, size);
            assert!((g.size.0 as f64 / g.size.1 as f64 - 1.5).abs() < 0.01);
            let g = Geo { at: g.kept((-500, 5000)), ..g };
            assert_eq!(g.at, (0, 1080 - g.size.1 as i32));
            let g = Geo { at: g.kept((333, 200)), ..g };
            assert_eq!(measure(room, size).put(g.share()), g);
        }
        // (a tall screen: no wider than it)
        assert!(measure((0, 0, 1080, 1920), Size::Large).size.0 <= 864);
    }

    /// opened, shut, another corner asked for meanwhile: each comes to its end
    #[test]
    fn the_cloth_comes_to_rest() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut c = Cloth::new(false);
        c.to((true, false), 1.0, t0);
        assert!(c.open() && c.lie.corner == (true, false));
        c.step(at(200), 1.0);
        assert!(c.lie.fold > 0.5 && c.lie.fold < 1.0 && c.moves());
        // (the other corner: this one down first)
        c.to((false, true), 1.0, at(200));
        c.step(at(210), 1.0);
        assert_eq!(c.lie.corner, (true, false));
        for ms in (220..3000).step_by(8) { c.step(at(ms), 1.0); }
        assert_eq!((c.lie.corner, c.lie.fold, c.moves()), ((false, true), 1.0, false));
        c.to((false, true), 0.0, at(3000));
        assert!(!c.open());
        let mut waved = false;
        for ms in (3000..6000).step_by(8) { c.step(at(ms), 1.0); waved |= c.lie.wave.1 > 0.3 && c.lie.fold == 0.0; }
        assert!(waved && !c.moves() && c.lie.fold == 0.0 && c.lie.wave == (0.0, 0.0));
        // (animations off: there at once)
        c.to((false, false), 1.0, at(6000));
        c.step(at(6000), 0.0);
        assert!(c.lie.fold == 1.0 && !c.moves());
    }
}
