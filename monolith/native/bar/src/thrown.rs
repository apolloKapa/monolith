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

use std::f32::consts::PI;
use std::time::Instant;

use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase { Held, Back, Fall, Slide, Wall, Drop }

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
}

impl Card {
    pub fn new(id: u32, pic: Pixmap, w: f32, h: f32, home: (f32, f32)) -> Card {
        Card { id, pic, w, h, home, phase: Phase::Held, dx: 0.0, px: home.0, py: home.1, vx: 0.0, vy: 0.0, spin: 0.0, rot: 0.0, travelled: 0.0,
            theta: 0.0, omega: 0.0, last_dx: 0.0, ptr_v: 0.0, ptr_a: 0.0, since: Instant::now(), back_from: 0.0, fade: 1.0, frames: 0, from_list: false, scattered: false }
    }
    /// held or springing back: hanging off the stack
    pub fn hanging(&self) -> bool { matches!(self.phase, Phase::Held | Phase::Back) }
    /// follows the pointer
    pub fn drag(&mut self, dx: f32) { if self.phase == Phase::Held { self.dx = dx; } }
    /// where it crosses the stack's side, along its top edge
    fn pivot_x(&self) -> f32 { if self.dx < 0.0 { self.w.min(-self.dx) } else { (self.w - self.dx).max(0.0) } }

    /// let go far or fast enough: thrown (`mode`: "fall", "slide" or "theme")
    pub fn let_go(&mut self, vx: f32, vy: f32, mode: &str) {
        // (the hang becomes the flight's own turn: the same angle about the middle, moved so the
        // card stays exactly where it hung)
        let a = self.theta * PI / 180.0;
        let (ox, oy) = (self.pivot_x() - self.w / 2.0, -self.h / 2.0);
        self.px = self.home.0 + self.dx + ox - (ox * a.cos() - oy * a.sin());
        self.py = self.home.1 + oy - (ox * a.sin() + oy * a.cos());
        self.rot = self.theta;
        let turning = self.omega * 180.0 / PI;
        self.travelled = 0.0;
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
            Phase::Fall | Phase::Slide => {
                let falls = self.phase == Phase::Fall;
                if falls { self.vy += G * dt; self.rot += self.spin * dt; }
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
                    // (sliding off, it fades as it goes, from where it was let go)
                    self.fade = (1.0 - self.travelled / (self.w * 1.1)).max(0.0);
                    if self.fade <= 0.01 || self.px > screen.0 || self.px + self.w < 0.0 { return Step::Gone; }
                }
                Step::Go
            }
        }
    }

    // A fast hand moves the card a long way between two frames: the frame's move is split into
    // small steps along the way (at most 12 px or 4 ms each) and the card swings through each.
    fn hang_step(&mut self, dt: f32) {
        let (from, to) = (self.last_dx, self.dx);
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
    pub fn draw(&self, pm: &mut PixmapMut, s: f32) -> (i32, i32, i32, i32) {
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
