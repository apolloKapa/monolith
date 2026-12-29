//! Frutiger Aero's atmosphere: glass bubbles drifting up over the wallpaper, soft sunlight
//! slanting across it, and (Moving light) light rippling as on water. Each is its own setting
//! (Settings → Styles), all of it under the windows on a surface of its own per screen.
//!
//! Kept cheap: drawn at half the screen's size (the compositor scales it up: it's all soft light
//! and round bubbles), the light worked out at a quarter of it and only as often as it visibly
//! changes, and with only bubbles on just the boxes they move through are sent. Nothing is drawn at
//! all while a window covers the screen, while it's locked, in game mode, or with every effect off
//! (the surfaces go then).

use crate::fx::vnoise;
use std::time::Instant;
use tiny_skia::PixmapMut;

/// what's on, from the settings
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Want { pub bubbles: bool, pub rays: bool, pub shimmer: bool, pub fps: f32 }

pub fn want() -> Option<Want> {
    if !crate::draw::look().aero || crate::settings::lean() { return None; }
    let a = crate::aero::prefs();
    let (noir, dark) = (crate::draw::look().noir, crate::settings::current()["theme"]["darkaero"].clone());
    let w = Want {
        // (Aqua and Dark Aero: their own switches, off unless turned on)
        bubbles: if noir { dark["bubbles"].as_bool() == Some(true) } else if crate::draw::look().aqua { crate::settings::current()["theme"]["aqua"]["bubbles"].as_bool() == Some(true) } else { a["bubbles"].as_bool() != Some(false) },
        rays: if noir { dark["rays"].as_bool() == Some(true) } else { a["rays"].as_bool() != Some(false) },
        shimmer: a["shimmer"].as_bool() == Some(true),
        fps: a["fps"].as_f64().unwrap_or(30.0).clamp(5.0, 60.0) as f32,
    };
    (w.bubbles || w.rays || w.shimmer).then_some(w)
}

/// one screen's picture state (its surface is the App's)
pub struct Scene {
    /// half the screen, px
    pub size: (u32, u32),
    born: Instant,
    /// the light at a quarter of the screen (alpha 0..1), and when it was worked out
    light: Vec<f32>,
    lsize: (usize, usize),
    lit_at: Option<f32>,
    /// the boxes the bubbles were in last frame (to be cleared where they were)
    pub last: Vec<(i32, i32, i32, i32)>,
    /// what's on each picture's memory still: where that is, and the bubbles' boxes on it
    drawn: Vec<(usize, Vec<(i32, i32, i32, i32)>)>,
    /// drawn standing still (No animations) for this
    stood: Option<Want>,
}

impl Scene {
    pub fn new(size: (u32, u32)) -> Scene {
        // (the light at a third of this (a sixth of the screen): it's all soft)
        let lsize = ((size.0 as usize / 3).max(1), (size.1 as usize / 3).max(1));
        Scene { size, born: Instant::now(), light: vec![0.0; lsize.0 * lsize.1], lsize, lit_at: None, last: Vec::new(), drawn: Vec::new(), stood: None }
    }

    /// the light's own picture size (a sixth of the screen: the compositor scales it up, it's all soft)
    pub fn light_size(&self) -> (u32, u32) { (self.lsize.0 as u32, self.lsize.1 as u32) }

    /// the moment everything stands at with No animations
    const STILL: f32 = 24.0;
    /// how long it's been going, in seconds at the animations' speed
    fn clock(&self) -> f32 {
        if crate::draw::still() { return Self::STILL; }
        self.born.elapsed().as_secs_f32() * crate::draw::anim_speed().clamp(0.2, 2.0)
    }
    /// No animations, and it's been drawn: nothing more to do until something changes
    pub fn settled(&self, want: Want) -> bool { crate::draw::still() && self.stood == Some(want) }
    pub fn stood(&mut self, want: Want) { self.stood = crate::draw::still().then_some(want); }

    /// whether the light looks different by now (the rays sway a few px a second, soft: twice a
    /// second is plenty, and each time the compositor puts the whole screen together anew; the
    /// moving light at a third of the frame rate)
    pub fn light_due(&self, want: Want) -> bool {
        if !(want.rays || want.shimmer) { return false; }
        if crate::draw::still() { return !self.settled(want); }
        let t = self.born.elapsed().as_secs_f32();
        let every = if want.shimmer { 3.0 / want.fps } else { 0.5 };
        self.lit_at.is_none_or(|at| t - at >= every)
    }

    /// the light now into `canvas` (light_size, premultiplied, the buffer's order)
    pub fn light_frame(&mut self, canvas: &mut [u8], want: Want) {
        self.light_now(self.clock(), want);
        self.lit_at = Some(self.born.elapsed().as_secs_f32());
        let col = [0.86f32, 0.97, 1.0]; // a warm white, B, G, R
        for (o, a) in canvas.chunks_exact_mut(4).zip(self.light.iter()) {
            o[0] = (col[0] * a * 255.0) as u8; o[1] = (col[1] * a * 255.0) as u8; o[2] = (col[2] * a * 255.0) as u8; o[3] = (a * 255.0) as u8;
        }
    }

    /// the bubbles now into `canvas` (half the screen, premultiplied, cleared first); returns the
    /// boxes changed since the last frame
    pub fn bubbles_frame(&mut self, canvas: &mut [u8], want: Want) -> Vec<(i32, i32, i32, i32)> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if canvas.len() < w * h * 4 || w == 0 || h == 0 { return Vec::new(); }
        // (the pictures take turns in the same few places: where this one was drawn on before is all
        // that has to be cleared. The whole of it each time was most of what the bubbles took)
        let place = canvas.as_ptr() as usize;
        match self.drawn.iter().position(|d| d.0 == place).map(|i| self.drawn.swap_remove(i).1) {
            Some(boxes) => for (x, y, bw, bh) in boxes {
                let (xa, xb) = (x.clamp(0, w as i32) as usize, (x + bw).clamp(0, w as i32) as usize);
                for yy in y.clamp(0, h as i32)..(y + bh).clamp(0, h as i32) { let i = yy as usize * w * 4; canvas[i + xa * 4..i + xb * 4].fill(0); }
            },
            None => { if self.drawn.len() > 3 { self.drawn.clear(); } canvas[..w * h * 4].fill(0); }
        }
        let tt = self.clock();
        let mut now = Vec::new();
        if want.bubbles {
            if let Some(mut pm) = PixmapMut::from_bytes(&mut canvas[..w * h * 4], w as u32, h as u32) {
                let (wf, hf) = (w as f32, h as f32);
                let n = ((wf * hf) / 52_000.0).clamp(5.0, 16.0) as i32;
                for i in 0..n {
                    let (a, b, c) = (crate::fx::hash(i, 1, 900), crate::fx::hash(i, 2, 900), crate::fx::hash(i, 3, 900));
                    let r = (3.0 + c * c * 11.0) * (hf / 540.0);
                    let rise = (10.0 + 18.0 * (1.0 - c)) * (hf / 540.0);
                    let span = hf + 4.0 * r;
                    let y = hf + 2.0 * r - ((tt * rise + b * span) % span);
                    let x = a * wf + (tt * 0.5 + i as f32).sin() * 9.0 * (hf / 540.0);
                    // (fading in from the bottom and out near the top)
                    let vis = (smooth(hf + 2.0 * r, hf * 0.85, y) * smooth(-2.0 * r, hf * 0.2, y)) * 0.75;
                    crate::aero::bubble(&mut pm, x, y, r, vis, [0.95, 0.85, 0.4]);
                    now.push(((x - r - 2.0).floor() as i32, (y - r - 2.0).floor() as i32, (2.0 * r + 5.0) as i32, (2.0 * r + 5.0) as i32));
                }
            }
        }
        self.drawn.push((place, now.clone()));
        let mut changed = std::mem::take(&mut self.last);
        changed.extend(now.iter().copied());
        self.last = now;
        changed
    }

    /// the light at a quarter size: soft rays from a sun off the top right corner, swaying, and
    /// (Moving light) caustics drifting over the lower part
    fn light_now(&mut self, t: f32, want: Want) {
        let (lw, lh) = self.lsize;
        let (wf, hf) = (lw as f32, lh as f32);
        let (sx, sy) = (wf * 0.86, -hf * 0.25);
        let sway = (t * 0.07).sin() * 0.06;
        for y in 0..lh {
            for x in 0..lw {
                let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut a = 0.0f32;
                if want.rays {
                    let ang = (yf - sy).atan2(xf - sx);
                    let d = ((xf - sx).powi(2) + (yf - sy).powi(2)).sqrt() / hf;
                    let mut beams = 0.0;
                    for (k, (c, wd, s)) in [(2.05f32, 0.05f32, 1.0f32), (2.25, 0.035, 0.7), (2.45, 0.06, 0.8), (2.62, 0.03, 0.5)].iter().enumerate() {
                        let c = c + sway * (1.0 + k as f32 * 0.3);
                        beams += s * (-((ang - c) / wd).powi(2)).exp() * (0.7 + 0.3 * vnoise(d * 3.0 - t * 0.05, k as f32 * 5.0, 3));
                    }
                    a += beams * 0.11 * smooth(1.6, 0.2, d);
                }
                if want.shimmer {
                    let (u, v) = (xf / hf * 4.0, yf / hf * 7.0);
                    let n1 = vnoise(u + t * 0.11, v - t * 0.07, 11);
                    let n2 = vnoise(u * 1.3 - t * 0.09 + 3.1, v * 1.2 + t * 0.05, 23);
                    let caus = (1.0 - ((n1 - n2).abs() * 7.0).min(1.0)).powi(4);
                    a += caus * 0.09 * smooth(0.15, 0.6, yf / hf);
                }
                self.light[y * lw + x] = a.min(0.4);
            }
        }
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

#[cfg(test)]
mod test {
    use super::*;
    /// bubbles: only the boxes they move through are sent; the light stays premultiplied and draws
    #[test]
    fn damage_and_premultiplied() {
        let mut s = Scene::new((480, 270));
        let mut c = vec![0u8; 480 * 270 * 4];
        let w = Want { bubbles: true, rays: true, shimmer: false, fps: 30.0 };
        let _ = s.bubbles_frame(&mut c, w);
        let second = s.bubbles_frame(&mut c, w);
        assert!(!second.is_empty());
        let area: i32 = second.iter().map(|b| b.2 * b.3).sum();
        assert!(area < 480 * 270 / 3, "sent too much ({area})");
        // (pictures taking turns, each cleared only where it was drawn on: nothing left behind)
        let mut c2 = vec![9u8; 480 * 270 * 4];
        for i in 0..40 {
            let k = if i % 2 == 0 { &mut c2 } else { &mut c };
            let _ = s.bubbles_frame(k, w);
            let now = s.last.clone();
            for (j, p) in k.chunks_exact(4).enumerate().filter(|(_, p)| p[3] > 0) {
                let (x, y) = ((j % 480) as i32, (j / 480) as i32);
                assert!(now.iter().any(|b| x >= b.0 && y >= b.1 && x < b.0 + b.2 && y < b.1 + b.3), "left behind at {x},{y} ({p:?}), picture {i}");
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        assert!(s.light_due(w));
        let (lw, lh) = s.light_size();
        let mut l = vec![0u8; (lw * lh * 4) as usize];
        s.light_frame(&mut l, w);
        assert!(!s.light_due(w), "made again at once");
        assert!(l.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        assert!(l.chunks_exact(4).any(|p| p[3] > 5), "the rays drew nothing");
    }
}
