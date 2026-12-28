//! The lock screen's ways in and out (Settings → Lock screen → Animation).
//!
//! Security first, the looks second:
//! - Locking: the screen is pictured (grim, a few hundredths of a second), then the session is
//!   locked at once with ext-session-lock; the way in is played only on the lock surfaces, after
//!   the compositor has the lock. Nothing waits for an animation before locking, and the
//!   desktop's picture is let go of as soon as the way in is over (no copy of the desktop is
//!   kept in memory while it's locked).
//! - Unlocking: only once PAM (or the fingerprint reader) said yes. The session is unlocked, and
//!   the way out is played on ordinary overlay surfaces laid over the real desktop that take no
//!   input: a picture of the lock screen dissolving into what's under it. If anything about them
//!   fails, the session is unlocked anyway (it was the right password) and they're simply gone.
//!   A wrong password never starts any of it.
//!
//! Each transition is a per-pixel mix of "from" (the desktop picture going blurry on the way in;
//! the lock screen on the way out) and "to" (the lock's backdrop; or nothing, the desktop under
//! the overlay), by a mask that moves with `k` (0 → 1), with a little light where it's moving.

use crate::fx::{hash, smooth, vnoise};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trans { Blur, Fade, Zoom, Depth, Ripple, Sweep, Iris, Frost, Dissolve, Scan, Glitch, Glow, Bubbles, Tone, Instant }

/// the ones to pick from, with their names (Settings)
#[allow(dead_code)]
pub const ALL: &[(&str, &str)] = &[
    ("blur", "Smooth blur"), ("fade", "Cinematic fade"), ("zoom", "Soft zoom"), ("depth", "Depth"), ("ripple", "Water ripple"),
    ("sweep", "Light sweep"), ("iris", "Minimal reveal"), ("frost", "Frosted glass"), ("dissolve", "Particles"), ("scan", "Scanline"),
    ("glitch", "Glitch"), ("glow", "Warm glow"), ("bubbles", "Bubbles"), ("tone", "Screentone"), ("instant", "Instant"),
];

pub fn from_name(s: &str) -> Option<Trans> {
    Some(match s {
        "blur" => Trans::Blur, "fade" => Trans::Fade, "zoom" => Trans::Zoom, "depth" => Trans::Depth, "ripple" => Trans::Ripple,
        "sweep" => Trans::Sweep, "iris" => Trans::Iris, "frost" => Trans::Frost, "dissolve" => Trans::Dissolve, "scan" => Trans::Scan,
        "glitch" => Trans::Glitch, "glow" => Trans::Glow, "bubbles" => Trans::Bubbles, "tone" => Trans::Tone, "instant" => Trans::Instant,
        _ => return None,
    })
}

/// each style's own (its look's fx): drawn to fit it, not the same one in other colours
pub fn of_style(fx: &str) -> Trans {
    match fx {
        "liquid" => Trans::Ripple, "fjord" => Trans::Frost, "terminal" => Trans::Scan, "paper" => Trans::Sweep, "doodle" => Trans::Dissolve,
        "cyber" => Trans::Glitch, "concrete" => Trans::Depth, "industrial" => Trans::Iris, "luxe" => Trans::Fade, "fluid" => Trans::Zoom,
        "christmas" => Trans::Glow, "aero" => Trans::Bubbles, "manga" => Trans::Tone, _ => Trans::Blur,
    }
}

/// what the settings say for the way in (`out` false) or out: the style's own unless one is
/// picked; Reduce motion → a plain fade; animations off or Instant → None
pub fn pick(out: bool) -> Option<Trans> {
    let m = crate::draw::motion();
    if !m.on { return None; }
    let v = crate::settings::get("lock");
    let style = || of_style(crate::draw::look().fx);
    let name_in = v["animIn"].as_str().unwrap_or("theme");
    let t_in = from_name(name_in).unwrap_or_else(style);
    let t = if out {
        match v["animOut"].as_str().unwrap_or("same") {
            // (the Porthole: its window opens to the screen's edges, when no way out of your own is picked)
            "same" if name_in == "theme" && v["design"].as_str() == Some("porthole") => Trans::Iris,
            "same" => t_in, "theme" => style(), n => from_name(n).unwrap_or(t_in) }
    } else { t_in };
    if t == Trans::Instant { return None; }
    if m.reduced { return Some(Trans::Fade); }
    Some(t)
}

/// how long it takes (ms), the way in or out: the lock's own length (Settings: ×0.5 … ×2) over the
/// shell's speed
pub fn length(out: bool) -> f32 {
    let v = crate::settings::get("lock");
    let len = v["animLength"].as_f64().unwrap_or(1.0).clamp(0.3, 3.0) as f32;
    // (draw::ms gives seconds)
    crate::draw::ms(if out { 680.0 } else { 1150.0 } * len) * 1000.0
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

/// one band of rows (`y0`.. of a `w` × `h` picture) of the transition at `k`, into `band`:
/// `sharp`/`soft` the "from" picture sharp and blurred (the same slice for both when there's no
/// blurred one), `to` the picture it turns into (empty: nothing, see-through). All premultiplied,
/// the buffer's byte order. `light`: the colour its moving edge glows with (canvas order 0..1)
#[allow(clippy::too_many_arguments)]
pub fn band(band: &mut [u8], w: usize, h: usize, y0: usize, sharp: &[u8], soft: &[u8], to: &[u8], k: f32, t: Trans, light: [f32; 3], intensity: f32) {
    let n = w * h * 4;
    if sharp.len() != n || soft.len() != n || (!to.is_empty() && to.len() != n) { return; }
    let k = k.clamp(0.0, 1.0);
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let diag = (cx * cx + cy * cy).sqrt();
    // (the "from" picture blurs as it goes: fully by halfway)
    let kb = (k * 1.8).min(1.0);
    let wa = 1.0 - kb;
    let rows = band.len() / (w * 4);
    let li = intensity.clamp(0.0, 1.5);
    // (zoom and depth: where a pixel's "from" comes from)
    let zoom = match t { Trans::Zoom => 1.0 + 0.12 * li.max(0.3) * smooth(0.0, 1.0, k), Trans::Depth => 1.0 - 0.1 * li.max(0.3) * smooth(0.0, 1.0, k), _ => 1.0 };
    let edge = |d: f32, at: f32, soft_px: f32| smooth(at + soft_px, at - soft_px, d);
    for r in 0..rows {
        let y = y0 + r;
        let yf = y as f32 + 0.5;
        // (glitch: rows shifted sideways in bands, a moment)
        let gshift = if t == Trans::Glitch {
            let b = (y / 14) as i32;
            let hh = hash(b, (k * 12.0) as i32, 7);
            if hh > 0.6 { ((hash(b, 3, 9) - 0.5) * 120.0 * (1.0 - (2.0 * k - 1.0).abs()) * li.max(0.3)) as i32 } else { 0 }
        } else { 0 };
        for x in 0..w {
            let xf = x as f32 + 0.5;
            let (dx, dy) = (xf - cx, yf - cy);
            let d = (dx * dx + dy * dy).sqrt();
            // where "from" is read
            let (mut sx, mut sy) = (x as i32, y as i32);
            if zoom != 1.0 { sx = (cx + dx / zoom) as i32; sy = (cy + dy / zoom) as i32; }
            let mut m; // how much of "to"
            let mut glow = 0.0f32; // light added at the moving edge
            let mut dark = 1.0f32; // "from" darkened
            match t {
                Trans::Blur | Trans::Instant => { m = smooth(0.25, 1.0, k); }
                Trans::Fade => {
                    // (through black: the desktop goes dark, then the lock comes up out of it)
                    dark = 1.0 - smooth(0.0, 0.5, k);
                    m = smooth(0.5, 1.0, k);
                }
                Trans::Zoom => { m = smooth(0.2, 0.9, k); }
                Trans::Depth => { m = smooth(0.35, 1.0, k); dark = 1.0 - 0.5 * smooth(0.0, 0.7, k); }
                Trans::Ripple => {
                    let rad = k * (diag + 80.0);
                    m = edge(d, rad - 30.0, 30.0);
                    let ring = (d - rad).abs();
                    if ring < 46.0 {
                        let a = 1.0 - ring / 46.0;
                        // (bent at the ring, like light through a wave)
                        let push = (a * std::f32::consts::PI).sin() * 18.0 * li.max(0.3) * smooth(0.0, 0.08, k);
                        if d > 1.0 { sx = (xf - dx / d * push) as i32; sy = (yf - dy / d * push) as i32; }
                        glow = a * a * 0.35 * smooth(0.0, 0.08, k);
                    }
                }
                Trans::Sweep => {
                    let u = (xf / wf * 0.65 + yf / hf * 0.35) * 1.0;
                    let at = k * 1.3 - 0.15;
                    m = smooth(at + 0.02, at - 0.02, u);
                    let band_d = (u - at).abs();
                    if band_d < 0.06 { glow = (1.0 - band_d / 0.06).powi(2) * 0.55; }
                }
                Trans::Iris => {
                    let rad = smooth(0.0, 1.0, k) * (diag + 4.0);
                    m = edge(d, rad, 1.5);
                    if (d - rad).abs() < 3.0 { glow = 0.25; }
                }
                Trans::Frost => {
                    let nz = vnoise(xf / 90.0, yf / 90.0, 11) * 0.65 + vnoise(xf / 14.0, yf / 14.0, 5) * 0.35;
                    let at = k * 1.25 - 0.1;
                    m = smooth(nz - 0.04, nz + 0.04, at);
                    let fr = (at - nz).abs();
                    if fr < 0.07 { glow = (1.0 - fr / 0.07) * 0.4; }
                }
                Trans::Dissolve => {
                    let hh = hash((x / 6) as i32, (y / 6) as i32, 3);
                    // (from the middle out, each speck its own moment)
                    let at = k * 1.5 - 0.4 * (d / diag);
                    m = smooth(hh, hh + 0.05, at);
                    if (at - hh).abs() < 0.04 { glow = 0.3; }
                }
                Trans::Scan => {
                    let line = k * (hf + 40.0) - 20.0;
                    m = smooth(yf - 1.5, yf + 1.5, line);
                    let dd = (yf - line).abs();
                    if dd < 18.0 { glow = (1.0 - dd / 18.0).powi(3) * 0.8; }
                    // (scanlines over what's still to come)
                    if yf > line && y % 3 == 0 { dark = 1.0 - 0.18 * smooth(0.0, 0.15, k); }
                }
                Trans::Glitch => {
                    sx += gshift;
                    let hh = hash((x / 48) as i32, (y / 14) as i32, 21);
                    m = smooth(hh - 0.02, hh + 0.02, k * 1.15 - 0.05);
                }
                Trans::Glow => {
                    // (warm light rising from the bottom, specks of it twinkling)
                    let u = 1.0 - yf / hf;
                    let at = k * 1.5 - 0.25;
                    m = smooth(at + 0.12, at - 0.12, u + 0.08 * vnoise(xf / 120.0, 0.5, 2));
                    let dd = (u - at).abs();
                    if dd < 0.18 { glow = (1.0 - dd / 0.18).powi(2) * 0.45; }
                    if hash(x as i32 / 3, y as i32 / 3, 17) > 0.996 && dd < 0.3 { glow += 0.8; }
                }
                Trans::Tone => {
                    // (screentone: dots of it growing from the top left until they meet)
                    let half = 13.0;
                    let u = (xf + yf * 0.8) / (wf + hf * 0.8);
                    let g = ((k * 1.45 - u) / 0.45).clamp(0.0, 1.0);
                    if g <= 0.0 || g >= 1.0 { m = g; } else {
                        // (the nearest dot of a grid turned 45°)
                        let (gx, gy) = ((xf / half).floor(), (yf / half).floor());
                        let mut near = f32::MAX;
                        for oy in 0..2 { for ox in 0..2 {
                            let (ix, iy) = (gx + ox as f32, gy + oy as f32);
                            if (ix + iy).rem_euclid(2.0) < 1.0 { near = near.min((xf - ix * half).hypot(yf - iy * half)); }
                        } }
                        m = (g * half * 1.1 + 0.5 - near).clamp(0.0, 1.0);
                    }
                }
                Trans::Bubbles => {
                    // (round bubbles of the lock rising and growing until they meet; each pixel
                    // looks at the bubbles of its cell and the ones round it, so they're whole)
                    let cell = 140.0;
                    let rise = k * hf * 0.35;
                    let (gx0, gy0) = ((xf / cell).floor() as i32, ((yf + rise) / cell).floor() as i32);
                    m = smooth(0.8, 1.0, k);
                    for gy in gy0 - 1..=gy0 + 1 {
                        for gx in gx0 - 1..=gx0 + 1 {
                            let (ox, oy) = (hash(gx, gy, 4), hash(gx, gy, 8));
                            let (bx, by) = ((gx as f32 + 0.2 + 0.6 * ox) * cell, (gy as f32 + 0.2 + 0.6 * oy) * cell - rise);
                            let bd = ((xf - bx).powi(2) + (yf - by).powi(2)).sqrt();
                            let start = hash(gx, gy, 12) * 0.45;
                            let rad = smooth(start, start + 0.5, k) * cell * 1.05;
                            if rad <= 0.5 { continue; }
                            m = m.max(edge(bd, rad, 2.0));
                            let rim = (bd - rad).abs();
                            if rim < 4.0 { glow = glow.max((1.0 - rim / 4.0) * 0.5); }
                            let (hx, hy) = (bx - rad * 0.35, by - rad * 0.35);
                            if rad > 6.0 && ((xf - hx).powi(2) + (yf - hy).powi(2)).sqrt() < rad * 0.16 { glow = glow.max(0.25 * (1.0 - smooth(0.85, 1.0, k))); }
                        }
                    }
                }
            }
            // (none left by the end: the last frame is exactly what it turns into)
            let glow = glow * li.clamp(0.25, 1.0) * (1.0 - smooth(0.9, 1.0, k));
            sx = sx.clamp(0, w as i32 - 1);
            sy = sy.clamp(0, h as i32 - 1);
            let fi = (sy as usize * w + sx as usize) * 4;
            let oi = r * w * 4 + x * 4;
            let ti = (y * w + x) * 4;
            for c in 0..4 {
                let from = (sharp[fi + c] as f32 * wa + soft[fi + c] as f32 * kb) * if c == 3 { 1.0 } else { dark };
                let tv = if to.is_empty() { 0.0 } else { to[ti + c] as f32 };
                let mut v = lerp(from, tv, m);
                if glow > 0.0 {
                    // (light over it: as see-through as what's there allows, else a soft glow of its own)
                    let l = if c == 3 { 255.0 } else { light[c] * 255.0 };
                    v += (l - v) * glow.min(1.0) * if c == 3 { 0.6 } else { 1.0 };
                }
                band[oi + c] = v.clamp(0.0, 255.0) as u8;
            }
            if !to.is_empty() || band[oi + 3] == 255 { continue; }
            // (premultiplied: no colour brighter than it is solid)
            let a = band[oi + 3];
            for c in 0..3 { band[oi + c] = band[oi + c].min(a); }
        }
    }
}

/// the whole picture at `k` (on as many threads as are worth it)
#[allow(clippy::too_many_arguments)]
pub fn frame(dst: &mut [u8], w: usize, h: usize, sharp: &[u8], soft: &[u8], to: &[u8], k: f32, t: Trans, light: [f32; 3], intensity: f32) {
    if w == 0 || h == 0 || dst.len() != w * h * 4 { return; }
    let hands = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let rows = h.div_ceil(hands);
    std::thread::scope(|sc| {
        let mut bands = dst.chunks_mut(rows * w * 4).enumerate().peekable();
        while let Some((i, b)) = bands.next() {
            if bands.peek().is_none() { band(b, w, h, i * rows, sharp, soft, to, k, t, light, intensity); } else { sc.spawn(move || band(b, w, h, i * rows, sharp, soft, to, k, t, light, intensity)); }
        }
    });
}

#[cfg(test)]
mod test {
    use super::*;

    fn pic(w: usize, h: usize, v: u8) -> Vec<u8> { let mut p = vec![v; w * h * 4]; for a in p.chunks_exact_mut(4) { a[3] = 255; } p }

    /// every transition starts as "from" and ends as "to" exactly: no frame of the desktop left at
    /// the end of the way in, no lock screen left over the desktop at the end of the way out
    #[test]
    fn ends_are_exact() {
        let (w, h) = (96, 64);
        let (a, b, c) = (pic(w, h, 200), pic(w, h, 200), pic(w, h, 30));
        for (name, _) in ALL {
            let t = from_name(name).unwrap();
            let mut d = vec![0u8; w * h * 4];
            frame(&mut d, w, h, &a, &b, &c, 1.0, t, [1.0, 1.0, 1.0], 1.0);
            assert!(d.chunks_exact(4).all(|p| p[0] == 30 && p[3] == 255), "{name}: the way in doesn't end on the lock");
            frame(&mut d, w, h, &a, &b, &[], 1.0, t, [1.0, 1.0, 1.0], 1.0);
            assert!(d.iter().all(|v| *v == 0), "{name}: the way out leaves something over the desktop");
            frame(&mut d, w, h, &a, &b, &c, 0.0, t, [1.0, 1.0, 1.0], 1.0);
            let first_ok = d.chunks_exact(4).filter(|p| p[0] >= 190).count();
            assert!(first_ok > w * h * 9 / 10, "{name}: the first frame isn't the picture it starts from ({first_ok})");
        }
    }

    /// the way out is see-through over the desktop correctly (premultiplied: no colour over alpha)
    #[test]
    fn premultiplied() {
        let (w, h) = (64, 48);
        let a = pic(w, h, 250);
        let mut d = vec![0u8; w * h * 4];
        for (name, _) in ALL {
            for k in [0.2f32, 0.5, 0.8] {
                frame(&mut d, w, h, &a, &a, &[], k, from_name(name).unwrap(), [1.0, 0.9, 0.8], 1.5);
                assert!(d.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "{name} at {k}");
            }
        }
    }
}

#[cfg(test)]
mod look {
    /// `LOCK_OUT=dir cargo test --release locktrans::look -- --ignored`: each transition halfway, to look at
    #[test]
    #[ignore]
    fn write_halfway() {
        let Some(dir) = std::env::var_os("LOCK_OUT") else { return };
        let (w, h) = (640usize, 360usize);
        let mut a = vec![0u8; w * h * 4];
        for (i, p) in a.chunks_exact_mut(4).enumerate() { let (x, y) = (i % w, i / w); p[0] = (x * 255 / w) as u8; p[1] = (y * 255 / h) as u8; p[2] = 160; p[3] = 255; }
        let c: Vec<u8> = (0..w * h).flat_map(|_| [60u8, 40, 30, 255]).collect();
        for (name, _) in super::ALL {
            let mut d = vec![0u8; w * h * 4];
            super::frame(&mut d, w, h, &a, &a, &c, 0.45, super::from_name(name).unwrap(), [1.0, 1.0, 1.0], 1.0);
            let mut px = tiny_skia::Pixmap::new(w as u32, h as u32).unwrap();
            px.data_mut().copy_from_slice(&d);
            // (BGRA → RGBA for the file)
            for p in px.data_mut().chunks_exact_mut(4) { p.swap(0, 2); }
            px.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
    }
}
