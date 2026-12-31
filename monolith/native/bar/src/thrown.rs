//! Notifications swiped away (the shell's core/Throw.qml and status/Thrown.qml). As a swipe starts
//! the card's picture is handed to a full-screen, click-through layer, so nothing cuts it off at
//! the edge of the popups' own little surface. There it's held under the pointer, hanging off the
//! stack like card stock pulled off a ledge; let go:
//!   fall:  it falls down its screen like a ball, as fast sideways as it was flicked, tossed up a
//!          little, spinning, bouncing off the sides
//!   slide: it slides off the way it was flicked, fading
//!   theme: a style with an effect of its own takes it (it drifts on a little and goes); without
//!          one it slides off
//!   not far or fast enough: it springs back, and the real card takes over again
//! Island's newest card is joined to the bar: held, it stays joined and stretches after the hand,
//! never past the bar's end. Thrown, it tears off the bar first (the bit of bar it hung from
//! snaps back up, its top corners round off) and goes the way picked. "rip" (Rip off the bar):
//! pulled, it stretches like taffy, harder the further it goes, until it rips off in the hand; let
//! go, it flies on the way it was flung, fading

use std::f32::consts::PI;
use std::time::Instant;

use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase { Held, Back, Fall, Slide, Wall, Drop, Fly }

/// what a frame did to a card: still going, back home (the real card shows again), or gone
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step { Go, Home, Gone }

/// gravity, px/s²
const G: f32 = 3200.0;

pub struct Card {
    /// its notification
    pub id: u32,
    /// its picture, at the screen's scale
    pic: Pixmap,
    /// its size and where it was grabbed (logical, on its screen)
    pub w: f32, pub h: f32, home: (f32, f32),
    pub phase: Phase,
    /// how far it's pulled sideways
    dx: f32,
    // the flight: its place, its speed (px/s), its turn (degrees, degrees/s), how far it's gone
    px: f32, py: f32, vx: f32, vy: f32, spin: f32, rot: f32, travelled: f32,
    // the hang: its tilt (degrees, clockwise), how fast it turns (radians/s), the pointer's
    // smoothed speed and its change
    theta: f32, omega: f32, last_dx: f32, ptr_v: f32, ptr_a: f32,
    /// when its phase began (springing back, the style taking it, fading), where it sprang from
    since: Instant, back_from: f32,
    /// how see-through the style or a fade made it (1 solid)
    fade: f32,
    /// frames drawn (two on screen: the real card can hide)
    pub frames: u32,
    /// from the notifications' list (not a popup); thrown by Clear (the real card hides once this
    /// one is on screen, though it's flying already)
    pub from_list: bool, pub scattered: bool,
    /// held, it hangs off the stack and swings (Thrown away: Fall); else it slides flat with the hand
    pub dangle: bool,
    /// Island: a card joined to the bar (its colour, its ears' size, the bar's body from x to x):
    /// held and sliding off it stays joined, its top along the bar's edge, the top lagging the
    /// hand a little so it stretches as it's pulled and settles when the hand stops
    pub join: Option<(tiny_skia::Color, f32, f32, f32)>,
    /// the bar's line, carried round it while it's joined (its colour, its width)
    pub line: Option<(tiny_skia::Color, f32)>,
    /// where the bar's line is open for it, as last drawn (logical, on the screen)
    pub mouth: Option<(f32, f32, crate::joined::Bend)>,
    /// Bedrock's glass was laid behind it as last drawn
    pub glassy: bool,
    /// where its top is (logical x), following the card's place
    top_x: Option<f32>,
    /// joined: its picture as a card of its own (round all round), shown once it's torn off
    pub free_pic: Option<Pixmap>,
    /// Liquid glass: its picture for wherever it is (what's behind it there bent into it), and its
    /// own card's; how far from where it was picked up they're made for now
    pub glass: [Option<crate::finish::Recipe>; 2], glass_at: (i32, i32),
    /// Rip off the bar: held, it stretches and rips off in the hand
    pub rip: bool,
    /// seconds since it was let go, as its frames add up (a slide's fade)
    flown: f32,
    /// torn off the bar: when, where the hand had it then (the jump to the hand made up over a
    /// moment) and where along the bar it tore (the bit of bar snapping back: its middle, width)
    pub torn: Option<(Instant, f32, f32, f32)>,
}

impl Card {
    pub fn new(id: u32, pic: Pixmap, w: f32, h: f32, home: (f32, f32)) -> Card {
        Card { id, pic, w, h, home, phase: Phase::Held, dx: 0.0, px: home.0, py: home.1, vx: 0.0, vy: 0.0, spin: 0.0, rot: 0.0, travelled: 0.0,
            theta: 0.0, omega: 0.0, last_dx: 0.0, ptr_v: 0.0, ptr_a: 0.0, since: Instant::now(), back_from: 0.0, fade: 1.0, frames: 0, from_list: false, scattered: false, dangle: true, join: None, line: None, mouth: None, glassy: false, glass: [None, None], glass_at: (0, 0), top_x: None, free_pic: None, rip: false, torn: None, flown: 0.0 }
    }
    /// its glass shows what's behind it where it is now (it kept the wallpaper from where it was
    /// picked up: carried a little to the side, half a cloud was in it that was nowhere near)
    fn look_through(&mut self) {
        let (x, y) = if self.hanging() || self.phase == Phase::Drop { (self.home.0 + self.dx, self.home.1) } else { (self.px, self.py) };
        let (x, y) = if self.join.is_some() { (self.at_x(), if self.hanging() { self.home.1 } else { self.py }) } else { (x, y) };
        let d = ((x - self.home.0).round() as i32, (y - self.home.1).round() as i32);
        if d == self.glass_at { return; }
        let mut any = false;
        for (r, p) in self.glass.iter().zip([Some(&mut self.pic), self.free_pic.as_mut()]) {
            let (Some(r), Some(p)) = (r, p) else { continue };
            if (r.w, r.h) == (p.width() as usize, p.height() as usize) { r.frame(p.data_mut(), d); any = true; }
        }
        if any { self.glass_at = d; }
    }
    /// held or springing back: hanging off the stack
    pub fn hanging(&self) -> bool { matches!(self.phase, Phase::Held | Phase::Back) }
    /// follows the pointer
    pub fn drag(&mut self, dx: f32) { if self.phase == Phase::Held { self.dx = dx; } }
    /// how far it's pulled before it rips off (Rip off the bar), as the hand moved
    fn rip_at(&self) -> f32 { self.w * 0.55 }
    /// joined and held: how far it's moved for the hand's `d` (Rip off: less and less the further
    /// it's pulled; else as far as the bar lets it, its ears under the bar)
    fn joined_off(&self, d: f32) -> f32 {
        let Some((_, ear, b0, b1)) = self.join else { return d };
        let d = if self.rip { let l = self.rip_at() * 0.9; d.signum() * l * (1.0 - (-d.abs() / l).exp()) } else { d };
        d.clamp(b0 + ear - self.home.0, (b1 - ear - self.w - self.home.0).max(b0 + ear - self.home.0))
    }
    /// pulled far enough to rip off (Rip off the bar)
    pub fn ripped(&self) -> bool { self.torn.is_some() }
    /// tears off the bar where it is now (the bit of bar it hung from snaps back)
    pub fn tear(&mut self) {
        if self.join.is_none() || self.torn.is_some() { return; }
        let x = self.at_x();
        let top = self.top_x.unwrap_or(x);
        let catch = x - (self.home.0 + self.dx);
        self.torn = Some((Instant::now(), catch, top + self.w / 2.0, self.w * 0.5));
    }
    /// where it crosses the stack's side, along its top edge
    fn pivot_x(&self) -> f32 { if self.dx < 0.0 { self.w.min(-self.dx) } else { (self.w - self.dx).max(0.0) } }

    /// let go far or fast enough: thrown (`mode`: "fall", "slide" or "theme")
    pub fn let_go(&mut self, vx: f32, vy: f32, mode: &str) {
        if self.join.is_some() {
            // (joined: torn off first, it flies from where it is, flat)
            let (x, y) = (self.at_x(), self.at_y());
            self.tear();
            self.theta = 0.0;
            self.travelled = 0.0;
            self.flown = 0.0;
            self.vx = vx;
            self.since = Instant::now();
            self.px = x; self.py = y; self.rot = 0.0; self.spin = 0.0;
            match mode {
                "fall" => { self.vy = vy; self.spin = (vx * 0.25).clamp(-720.0, 720.0); self.phase = Phase::Fall; }
                "theme" => { self.vy = 0.0; self.phase = Phase::Wall; }
                "rip" => { self.vy = -80.0; self.spin = (vx * 0.012).clamp(-40.0, 40.0); self.phase = Phase::Fly; }
                _ => { self.vy = 0.0; self.phase = Phase::Slide; }
            }
            return;
        }
        // (the hang becomes the flight's own turn: the same angle about the middle, moved so the
        // card stays exactly where it hung)
        let a = self.theta * PI / 180.0;
        let (ox, oy) = (self.pivot_x() - self.w / 2.0, -self.h / 2.0);
        self.px = self.home.0 + self.dx + ox - (ox * a.cos() - oy * a.sin());
        self.py = self.home.1 + oy - (ox * a.sin() + oy * a.cos());
        self.rot = self.theta;
        let turning = self.omega * 180.0 / PI;
        self.travelled = 0.0;
        self.flown = 0.0;
        self.vx = vx;
        self.since = Instant::now();
        match mode {
            "fall" => {
                self.vy = vy;
                // (it keeps turning the way it was swinging, and a little by chance)
                let chance = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos()) % 1000) as f32 / 1000.0 - 0.5;
                self.spin = (turning + vx * 0.25 + chance * 90.0).clamp(-720.0, 720.0);
                self.phase = Phase::Fall;
            }
            "theme" => { self.vy = 0.0; self.rot = 0.0; self.spin = 0.0; self.phase = Phase::Wall; }
            // (Rip off the bar, a card not joined to it (cards at the side): flung off flat, as a
            // ripped one flies. It slid off before, gone before it was seen)
            "rip" => { self.vy = -80.0; self.rot = 0.0; self.spin = (vx * 0.012).clamp(-40.0, 40.0); self.phase = Phase::Fly; }
            _ => { self.vy = 0.0; self.spin = 0.0; self.phase = Phase::Slide; }
        }
    }
    /// let go too soon: back home, a little past it and back
    pub fn spring_back(&mut self) { self.phase = Phase::Back; self.back_from = self.dx; self.since = Instant::now(); }
    /// its notification went while it was held: it fades away where it is
    pub fn drop_now(&mut self) { if self.hanging() { self.phase = Phase::Drop; self.since = Instant::now(); } }

    /// a frame, `dt` seconds on, on a screen `screen` big; `scale` how much longer animations take
    /// (0: off), `fx_ms` how long the style's own way out takes
    pub fn step(&mut self, dt: f32, screen: (f32, f32), scale: f32, fx_ms: f32) -> Step {
        // (Rip off the bar: pulled past the point, it rips off in the hand)
        if self.rip && self.phase == Phase::Held && self.join.is_some() && self.torn.is_none() && self.dx.abs() > self.rip_at() { self.tear(); }
        let r = self.step_inner(dt, screen, scale, fx_ms);
        if self.attached() {
            // (its top follows where it is, a little behind: stretched while it moves, never
            // more than a third of its height askew)
            let dt = dt.clamp(0.001, 0.05);
            let x = self.at_x();
            let mut top = self.top_x.unwrap_or(x);
            top += (x - top) * if scale > 0.0 { 1.0 - (-dt / (0.06 * scale)).exp() } else { 1.0 };
            let most = self.h * 0.35;
            top = top.clamp(x - most, x + most);
            self.top_x = Some(top);
        }
        r
    }
    /// joined to the bar now: held, springing back or sliding off along it
    fn attached(&self) -> bool { self.join.is_some() && self.torn.is_none() && matches!(self.phase, Phase::Held | Phase::Back) }
    /// how far the jump to the hand at the tear is still to be made up (logical)
    fn catch(&self) -> f32 { self.torn.map_or(0.0, |(t, c, _, _)| c * (-t.elapsed().as_secs_f32() / 0.09).exp()) }
    /// where its body is (logical x)
    fn at_x(&self) -> f32 {
        if !self.hanging() { return self.px; }
        if self.join.is_some() && self.torn.is_none() { self.home.0 + self.joined_off(self.dx) } else { self.home.0 + self.dx + self.catch() }
    }
    /// and its top (torn off in the hand: it comes away from the bar a little)
    fn at_y(&self) -> f32 {
        if !self.hanging() { return self.py; }
        self.home.1 + self.torn.map_or(0.0, |(t, ..)| 10.0 * (1.0 - (-t.elapsed().as_secs_f32() / 0.08).exp()))
    }
    fn step_inner(&mut self, dt: f32, screen: (f32, f32), scale: f32, fx_ms: f32) -> Step {
        let dt = dt.clamp(0.001, 0.05);
        match self.phase {
            Phase::Held => { self.hang_step(dt); Step::Go }
            Phase::Back => {
                let t = if scale > 0.0 { (self.since.elapsed().as_secs_f32() / (0.32 * scale)).min(1.0) } else { 1.0 };
                // (OutBack, overshoot 1.4)
                let (c1, c3) = (1.4f32, 2.4f32);
                let k = 1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2);
                self.dx = self.back_from * (1.0 - k);
                self.hang_step(dt);
                if t >= 1.0 { Step::Home } else { Step::Go }
            }
            Phase::Drop => {
                let t = if scale > 0.0 { self.since.elapsed().as_secs_f32() / (0.18 * scale) } else { 1.0 };
                self.fade = (1.0 - t).clamp(0.0, 1.0);
                if t >= 1.0 { Step::Gone } else { Step::Go }
            }
            Phase::Wall => {
                // (taken by the style: a slow drift the way it was thrown, nothing else)
                self.px += self.vx * dt * 0.12;
                let t = if scale > 0.0 && fx_ms > 0.0 { self.since.elapsed().as_secs_f32() * 1000.0 / (fx_ms * scale) } else { 1.0 };
                self.fade = (1.0 - t).clamp(0.0, 1.0);
                if t >= 1.0 { Step::Gone } else { Step::Go }
            }
            Phase::Fly => {
                // (ripped off and flung: on the way it was going, dropping a little, turning a
                // little, fading as it goes)
                self.vy += G * 0.35 * dt;
                self.vx *= (-dt * 1.2).exp();
                self.px += self.vx * dt;
                self.py += self.vy * dt;
                self.rot += self.spin * dt;
                let t = if scale > 0.0 { self.since.elapsed().as_secs_f32() / (0.42 * scale) } else { 1.0 };
                self.fade = (1.0 - t * t).clamp(0.0, 1.0);
                if t >= 1.0 || self.px > screen.0 || self.px + self.w < 0.0 { Step::Gone } else { Step::Go }
            }
            Phase::Fall | Phase::Slide => {
                let falls = self.phase == Phase::Fall;
                // (animations off: gone, not falling)
                if scale <= 0.0 { self.fade = 0.0; return Step::Gone; }
                if falls { self.vy += G * dt; self.rot += self.spin * dt; }
                // (sliding: it slows as it goes, as something pushed along a table)
                if !falls { self.vx *= (-dt * 2.5).exp(); }
                self.px += self.vx * dt;
                self.py += self.vy * dt;
                self.travelled += (self.vx * dt).abs();
                if falls {
                    // (the screen's sides bounce it back, a bit slower each time; by the turned
                    // card's width: a wide card on its side is narrow)
                    let a = self.rot * PI / 180.0;
                    let half = ((self.w * a.cos()).abs() + (self.h * a.sin()).abs()) / 2.0;
                    let mid = self.px + self.w / 2.0;
                    if mid - half < 0.0 && self.vx < 0.0 { self.px = half - self.w / 2.0; self.vx = -self.vx * 0.6; self.spin = -self.spin * 0.7; }
                    if mid + half > screen.0 && self.vx > 0.0 { self.px = screen.0 - half - self.w / 2.0; self.vx = -self.vx * 0.6; self.spin = -self.spin * 0.7; }
                    if self.py > screen.1 + self.w.max(self.h) { return Step::Gone; }
                } else {
                    // (sliding off, it fades as it goes, over a set time: by the way it had come,
                    // a quick flick took it a card's width in a tenth of a second, gone unseen)
                    self.flown += dt;
                    let t = if scale > 0.0 { self.flown / (0.5 * scale) } else { 1.0 };
                    self.fade = (1.0 - t * t).clamp(0.0, 1.0);
                    if t >= 1.0 || self.px > screen.0 || self.px + self.w < 0.0 { return Step::Gone; }
                }
                Step::Go
            }
        }
    }

    // A fast hand moves the card a long way between two frames: the frame's move is split into
    // small steps along the way (at most 12 px or 4 ms each) and the card swings through each.
    fn hang_step(&mut self, dt: f32) {
        let (from, to) = (self.last_dx, self.dx);
        // (Slide off: it moves with the hand, flat. It swung off its corner as if it would fall
        // whatever was picked)
        if !self.dangle { self.theta = 0.0; self.omega = 0.0; self.last_dx = to; return; }
        let n = (dt / 0.004).max((to - from).abs() / 12.0).ceil().clamp(1.0, 32.0) as usize;
        let h = dt / n as f32;
        // (the pointer's speed and its change, smoothed over time: the same at 60 Hz and 240 Hz)
        let v = (to - from) / dt;
        let a = ((v - self.ptr_v) / dt).clamp(-20000.0, 20000.0);
        self.ptr_v += (v - self.ptr_v) * (1.0 - (-dt / 0.03).exp());
        self.ptr_a += (a - self.ptr_a) * (1.0 - (-dt / 0.06).exp());
        for i in 1..=n { self.hang_at(from + (to - from) * i as f32 / n as f32, h); }
        self.last_dx = to;
    }
    // one small step, with the card pulled out to d
    fn hang_at(&mut self, d: f32, h: f32) {
        let (w, hh) = (self.w, self.h);
        // (where it wants to hang: the part that's out droops, more the more is out, up to ~75°)
        let out = (d.abs() / w.max(1.0)).min(1.0);
        let e = ((out - 0.06) / 0.94).clamp(0.0, 1.0);
        let side = if d < 0.0 { -1.0 } else { 1.0 };
        let want = side * 75.0 * (e * e * (3.0 - 2.0 * e)).powf(1.15) * PI / 180.0;
        // (it gets there like something with weight: springy, a little past and back, and the
        // pointer speeding up or slowing down swings it)
        let pv = if d < 0.0 { w.min(-d) } else { (w - d).max(0.0) };
        let t = self.theta * PI / 180.0;
        let (rx, ry) = (w / 2.0 - pv, hh / 2.0);
        let ryr = rx * t.sin() + ry * t.cos();
        let inertia = rx * rx + ry * ry + (w * w + hh * hh) / 12.0;
        self.omega += (38.0 * (want - t) - 5.5 * self.omega + ryr * self.ptr_a / inertia) * h;
        let mut th = self.theta + self.omega * h * 180.0 / PI;
        // (the stack holds it up: it tips out over the edge, never in)
        if th * side < 0.0 { th = 0.0; if self.omega * side < 0.0 { self.omega = -self.omega * 0.2; } }
        // (and no further than what's out lets it; never past 100°)
        let lim = 100.0 * (out / 0.7).min(1.0);
        if th.abs() > lim { th = if th < 0.0 { -lim } else { lim }; if self.omega * th > 0.0 { self.omega = -self.omega * 0.2; } }
        self.theta = th;
    }

    /// drawn at the screen's scale `s`; returns the box it may touch (pixels: x, y, w, h)
    pub fn draw(&mut self, pm: &mut PixmapMut, s: f32) -> (i32, i32, i32, i32) {
        self.mouth = None;
        self.glassy = false;
        self.look_through();
        if let (true, Some((col, ear, b0, b1))) = (self.attached(), self.join) { return self.draw_joined(pm, s, col, ear, b0, b1); }
        if let (Some(_), Some(torn)) = (self.join, self.torn) { return self.draw_torn(pm, s, torn); }
        let (pos, angle, pivot) = if self.hanging() || self.phase == Phase::Drop {
            ((self.home.0 + self.dx, self.home.1), self.theta, (self.pivot_x(), 0.0))
        } else { ((self.px, self.py), self.rot, (self.w / 2.0, self.h / 2.0)) };
        let t = Transform::from_rotate_at(angle, pivot.0 * s, pivot.1 * s).post_translate(pos.0 * s, pos.1 * s);
        let paint = PixmapPaint { opacity: self.fade.clamp(0.0, 1.0), quality: if angle.abs() < 0.05 { FilterQuality::Nearest } else { FilterQuality::Bilinear }, ..Default::default() };
        if self.fade > 0.003 { pm.draw_pixmap(0, 0, self.pic.as_ref(), &paint, t, None); }
        // (anywhere it could reach turned about its pivot: its middle, half its diagonal and the
        // pivot's distance from the middle)
        let a = angle * PI / 180.0;
        let (mx, my) = (self.w / 2.0 - pivot.0, self.h / 2.0 - pivot.1);
        let (cx, cy) = (pos.0 + pivot.0 + mx * a.cos() - my * a.sin(), pos.1 + pivot.1 + mx * a.sin() + my * a.cos());
        let r = (self.w * self.w + self.h * self.h).sqrt() / 2.0 + 3.0;
        (((cx - r) * s).floor() as i32, ((cy - r) * s).floor() as i32, (2.0 * r * s).ceil() as i32, (2.0 * r * s).ceil() as i32)
    }
}

/// the shape of a card hanging from the bar, leaned (px: its top's box, its far corners, the curves
/// at its top's two ends, how far across it goes for each px down), as panes of glass: straight, one
/// box and its two curves; leaned, rows of it, each no taller than it moves a pixel in
fn hung((x, y, w, h): (f32, f32, f32, f32), r: f32, (el, er): (f32, f32), lean: f32) -> Vec<crate::finish::Flat> {
    use crate::finish::Flat;
    let (x0, x1, y, h) = (x.round(), (x + w).round(), y.round(), h.round());
    let r = r.min(h / 2.0).min(w / 2.0).max(0.0);
    if lean.abs() * h < 0.75 {
        let mut v = vec![Flat::Hang(x0, y, x1 - x0, h, r)];
        if el >= 1.0 { v.push(Flat::Cut(x0 - el, y, el, el, 3)); }
        if er >= 1.0 { v.push(Flat::Cut(x1, y, er, er, 4)); }
        return v;
    }
    // (how far in a round corner is, `d` from its end)
    let round = |r: f32, d: f32| if d < r { r - (r * r - (r - d) * (r - d)).max(0.0).sqrt() } else { 0.0 };
    let tall = (1.0 / lean.abs()).floor().clamp(1.0, 8.0);
    let mut v = Vec::new();
    let mut at = 0.0;
    while at < h {
        let n = if at < el.max(er) || at + tall > h - r { tall.min(2.0) } else { tall }.min(h - at);
        let mid = at + n / 2.0;
        let (by, inside) = (lean * mid, round(r, h - mid));
        let (a, b) = (x + by + inside - round(el, mid), x + w + by - inside + round(er, mid));
        if b - a >= 1.0 { v.push(Flat::Box(a, y + at, b - a, n, 0.0)); }
        at += n;
    }
    v
}

impl Card {
    // torn off the bar: the card (its joined picture turning into its own, round all round) where
    // it is, and the bit of bar it hung from snapping back up
    fn draw_torn(&self, pm: &mut PixmapMut, s: f32, torn: (Instant, f32, f32, f32)) -> (i32, i32, i32, i32) {
        let (t0, _, nx, nw) = torn;
        let since = t0.elapsed().as_secs_f32();
        let (x, y) = (self.at_x(), self.at_y());
        let fade = self.fade.clamp(0.0, 1.0);
        let k = (since / 0.12).clamp(0.0, 1.0);
        let t = Transform::from_rotate_at(self.rot, self.w / 2.0 * s, self.h / 2.0 * s).post_translate(x * s, y * s);
        let q = if self.rot.abs() < 0.05 { FilterQuality::Nearest } else { FilterQuality::Bilinear };
        if fade > 0.003 {
            // (the card of its own, solid, and the joined one's square corners fading off it)
            if let Some(f) = &self.free_pic { pm.draw_pixmap(0, 0, f.as_ref(), &PixmapPaint { opacity: fade, quality: q, ..Default::default() }, t, None); }
            if k < 1.0 || self.free_pic.is_none() { pm.draw_pixmap(0, 0, self.pic.as_ref(), &PixmapPaint { opacity: fade * if self.free_pic.is_some() { 1.0 - k } else { 1.0 }, quality: q, ..Default::default() }, t, None); }
        }
        // (the bit of bar: a drop hanging from its edge, pulled up into it, quick then slow)
        let e = (since / 0.26).clamp(0.0, 1.0);
        let left = (1.0 - e).powi(3);
        if left > 0.01 {
            if let Some((col, ..)) = self.join {
                let (a, b) = (nw / 2.0 * (0.4 + 0.6 * left) * s, 16.0 * left * s);
                let (cx, y0) = (nx * s, self.home.1 * s);
                let k = 0.5523;
                let mut pb = tiny_skia::PathBuilder::new();
                pb.move_to(cx - a - b, y0);
                pb.quad_to(cx - a, y0, cx - a, y0 + b * 0.5);
                pb.cubic_to(cx - a, y0 + b * (0.5 + k * 0.5), cx - k * a, y0 + b, cx, y0 + b);
                pb.cubic_to(cx + k * a, y0 + b, cx + a, y0 + b * (0.5 + k * 0.5), cx + a, y0 + b * 0.5);
                pb.quad_to(cx + a, y0, cx + a + b, y0);
                pb.close();
                if let Some(path) = pb.finish() {
                    let mut paint = tiny_skia::Paint::default();
                    paint.set_color(col);
                    paint.anti_alias = true;
                    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        // (anywhere the card could reach turned, and the bit of bar)
        let r = (self.w * self.w + self.h * self.h).sqrt() / 2.0 + 3.0;
        let (cx, cy) = (x + self.w / 2.0, y + self.h / 2.0);
        let (bx0, bx1) = (nx - nw / 2.0 - 20.0, nx + nw / 2.0 + 20.0);
        let (x0, y0) = ((cx - r).min(bx0), (cy - r).min(self.home.1 - 1.0));
        let (x1, y1) = ((cx + r).max(bx1), (cy + r).max(self.home.1 + 20.0));
        (((x0) * s).floor() as i32, (y0 * s).floor() as i32, ((x1 - x0) * s).ceil() as i32, ((y1 - y0) * s).ceil() as i32)
    }
    // joined to the bar: its top on the bar's edge where the top is, its bottom where the card
    // is, and the ears at the top's two corners (the one it's pulled away from drawn out longer)
    fn draw_joined(&mut self, pm: &mut PixmapMut, s: f32, col: tiny_skia::Color, ear: f32, b0: f32, b1: f32) -> (i32, i32, i32, i32) {
        let x = self.at_x();
        let y = if self.hanging() { self.home.1 } else { self.py };
        let top = self.top_x.unwrap_or(x);
        // (at home until the real card hides: the two side by side showed double for a frame)
        let (x, top) = if self.frames < 2 && self.hanging() { (self.home.0, self.home.0) } else { (x, top) };
        let lean = (x - top) / self.h.max(1.0);
        let fade = self.fade.clamp(0.0, 1.0);
        if fade > 0.003 {
            let see = col.alpha() < 0.995 && crate::draw::look().liquid && crate::finish::real();
            let pull = (x - top).abs() * 0.6;
            let (el, er) = (ear + if x > top { pull } else { 0.0 }, ear + if x < top { pull } else { 0.0 });
            let el = el.min(top - b0).min(self.h / 2.0).max(0.0);
            let er = er.min(b1 - top - self.w).min(self.h / 2.0).max(0.0);
            // (Bedrock's glass behind it, as the card had in its place: without, it lost its frost
            // the moment it was picked up)
            if see {
                let r = crate::notify::corner(self.w, self.h) * s;
                self.glassy = true;
                crate::finish::flat(pm, &hung((top * s, y * s, self.w * s, self.h * s), r, (el * s, er * s), lean), fade);
            }
            // (the ears and the card one picture, leaned together: the ears' sides follow the card's)
            let m = (el.max(er) * s).ceil();
            // (and room over them for the bar's line, opened there and carried on round the card)
            let up = self.line.map_or(0.0, |l| (l.1 * s).ceil() + 1.0);
            if let Some(mut all) = Pixmap::new(self.pic.width() + 2 * m as u32, self.pic.height() + up as u32) {
                crate::draw::blit_over(&mut all.as_mut(), &self.pic, m as i32, up as i32, None);
                crate::island::ear_px(&mut all.as_mut(), m - el * s, up, el * s, false, true, col);
                crate::island::ear_px(&mut all.as_mut(), m + self.pic.width() as f32, up, er * s, true, true, col);
                if let Some((lc, lw)) = self.line {
                    let r = crate::notify::corner(self.w, self.h) * s;
                    crate::notify::draw_line(&mut all.as_mut(), (m, m + self.pic.width() as f32), up, self.h * s, r, (el * s, er * s), 1.0, (lc, lw * s), s, col);
                }
                self.mouth = Some((top - el, top + self.w + er, (el, er, lean)));
                let t = Transform::from_row(1.0, 0.0, lean, 1.0, top * s - m - lean * up, y * s - up);
                let paint = PixmapPaint { opacity: fade, quality: if lean.abs() < 0.001 { FilterQuality::Nearest } else { FilterQuality::Bilinear }, ..Default::default() };
                pm.draw_pixmap(0, 0, all.as_ref(), &paint, t, None);
            }
        }
        let reach = ear + self.h * 0.35 + 4.0;
        let over = self.line.map_or(0, |l| (l.1 * s).ceil() as i32 + 1);
        let x0 = x.min(top) - reach;
        (((x0) * s).floor() as i32, (y * s).floor() as i32 - 1 - over, ((x.max(top) - x0 + self.w + reach) * s).ceil() as i32, ((self.h + 4.0) * s).ceil() as i32 + over)
    }
}

#[cfg(test)]
mod hung_test {
    use super::hung;
    use crate::finish::Flat;
    /// the glass behind a card pulled along the bar is the card's own shape: whole when it's
    /// straight, rows of it when it leans, one under the other with nothing between
    #[test]
    fn follows_the_card() {
        let v = hung((100.0, 45.0, 388.0, 84.0), 12.0, (14.0, 14.0), 0.0);
        assert_eq!(v, vec![Flat::Hang(100.0, 45.0, 388.0, 84.0, 12.0), Flat::Cut(86.0, 45.0, 14.0, 14.0, 3), Flat::Cut(488.0, 45.0, 14.0, 14.0, 4)]);
        let v = hung((100.0, 45.0, 388.0, 84.0), 12.0, (14.0, 14.0), 0.5);
        let mut y = 45.0;
        for f in &v {
            let Flat::Box(x, y0, w, h, _) = *f else { panic!("{f:?}") };
            assert_eq!(y0, y);
            let mid = 100.0 + 0.5 * (y0 - 45.0 + h / 2.0) + 194.0;
            assert!((x + w / 2.0 - mid).abs() < 0.6 && w > 360.0 && w < 418.0, "{f:?}");
            y += h;
        }
        assert_eq!(y, 129.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Card { Card::new(1, Pixmap::new(390, 80).unwrap(), 390.0, 80.0, (1500.0, 16.0)) }

    #[test]
    fn a_fall_leaves_by_the_bottom_and_bounces_off_the_sides() {
        let mut c = card();
        c.drag(200.0);
        for _ in 0..30 { assert_eq!(c.step(1.0 / 120.0, (1920.0, 1080.0), 1.0, 500.0), Step::Go); }
        c.let_go(2600.0, -520.0, "fall");
        let (mut bounced, mut gone) = (false, false);
        for _ in 0..2000 {
            let before = c.vx;
            if c.step(1.0 / 120.0, (1920.0, 1080.0), 1.0, 500.0) == Step::Gone { gone = true; break; }
            if before > 0.0 && c.vx < 0.0 { bounced = true; }
        }
        assert!(bounced, "thrown right from the right side, it bounces off the screen's edge");
        assert!(gone && c.py > 1080.0);
    }

    #[test]
    fn a_slide_fades_out_and_a_weak_pull_comes_home() {
        let mut c = card();
        c.drag(150.0);
        c.step(1.0 / 120.0, (1920.0, 1080.0), 1.0, 500.0);
        c.let_go(-1100.0, 0.0, "slide");
        let mut n = 0;
        while c.step(1.0 / 120.0, (1920.0, 1080.0), 1.0, 500.0) == Step::Go { n += 1; assert!(n < 500); }
        assert!(c.fade <= 0.01);

        let mut c = card();
        c.drag(40.0);
        c.spring_back();
        std::thread::sleep(std::time::Duration::from_millis(340));
        assert_eq!(c.step(1.0 / 120.0, (1920.0, 1080.0), 1.0, 500.0), Step::Home);
        assert!(c.dx.abs() < 0.5);
    }

    #[test]
    fn it_hangs_out_over_the_edge_never_in() {
        let mut c = card();
        c.drag(300.0);
        for _ in 0..240 { c.step(1.0 / 240.0, (1920.0, 1080.0), 1.0, 500.0); }
        assert!(c.theta > 20.0 && c.theta <= 100.0, "pulled right it droops clockwise: {}", c.theta);
        c.drag(-300.0);
        for _ in 0..240 { c.step(1.0 / 240.0, (1920.0, 1080.0), 1.0, 500.0); }
        assert!(c.theta < -20.0 && c.theta >= -100.0, "pulled left, the other way: {}", c.theta);
    }
}

