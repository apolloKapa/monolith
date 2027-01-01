//! The scene the Animations pages play in: a sunset that isn't quite one. Dark blue overhead, violet
//! and plum under it, one thin ember at the edge of the sea, a banded sun and a small moon the wrong
//! colour. The previews were a flat black box with grey pills in it.
//!
//! Its colours are its own, not the theme's: it's a picture. Made once for a size and kept.

use std::cell::RefCell;
use std::rc::Rc;

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::Painter;

/// what's drawn on it: words, quiet words, the two colours of light, a window's body
pub fn ink() -> Color { crate::draw::c(0xef, 0xe6, 0xff, 255) }
pub fn quiet() -> Color { crate::draw::c(0xb4, 0xa6, 0xdc, 255) }
pub fn rose() -> Color { crate::draw::c(0xff, 0x8f, 0xb8, 255) }
pub fn violet() -> Color { crate::draw::c(0x9a, 0x6b, 0xff, 255) }
pub fn body() -> Color { crate::draw::c(0x10, 0x0d, 0x33, 186) }
pub fn edge() -> Color { crate::draw::c(0xc9, 0xb0, 0xff, 60) }
pub fn soft(c: Color, a: f32) -> Color { Color::from_rgba(c.red(), c.green(), c.blue(), (c.alpha() * a).clamp(0.0, 1.0)).unwrap_or(c) }

/// which hour: the sunset, or an hour later (the second workspace)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hour { Dusk, Night }

type Rgb = [f32; 3];
fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb { let k = k.clamp(0.0, 1.0); [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k] }
fn hex(n: u32) -> Rgb { [((n >> 16) & 255) as f32 / 255.0, ((n >> 8) & 255) as f32 / 255.0, (n & 255) as f32 / 255.0] }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn hash(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393).wrapping_add((y as u32).wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

const SEA: f32 = 0.80;

/// the sky at `v` of the way down to the sea (0 to 1)
fn sky(hour: Hour, v: f32) -> Rgb {
    let stops: &[(f32, u32)] = match hour {
        Hour::Dusk => &[(0.0, 0x060a24), (0.26, 0x121445), (0.48, 0x2f1c6b), (0.66, 0x662a85), (0.82, 0xa63f82), (0.93, 0xd9647c), (1.0, 0xf09a78)],
        Hour::Night => &[(0.0, 0x03061a), (0.35, 0x0a0f38), (0.65, 0x1b1858), (0.86, 0x3b2272), (1.0, 0x6a3283)],
    };
    let i = stops.iter().position(|s| s.0 >= v).unwrap_or(stops.len() - 1).max(1);
    let (a, b) = (stops[i - 1], stops[i]);
    mix(hex(a.1), hex(b.1), smooth(a.0, b.0, v))
}

/// one point of it, `u` and `v` over the width and the height, `k` the width by the height
fn at(hour: Hour, u: f32, v: f32, k: f32) -> Rgb {
    // (the sea: the sky turned over, darker, in long bands)
    let wet = v > SEA;
    let deep = ((v - SEA) / (1.0 - SEA)).clamp(0.0, 1.0);
    let (uu, vv) = if wet {
        let band = ((v * 190.0).sin() * 0.6 + (v * 71.0 + u * 5.0).sin() * 0.4) * (0.004 + 0.018 * deep);
        (u + band, SEA - (v - SEA) * 1.9)
    } else { (u, v) };
    let y = (vv / SEA).clamp(0.0, 1.0);
    let mut c = sky(hour, y);
    // (long thin clouds: lit from under, the wrong side of the violet)
    let x = uu * k;
    let cloud = (x * 2.1 + (y * 9.0).sin() * 0.7).sin() * 0.5 + (x * 4.7 - y * 23.0).sin() * 0.3 + (x * 9.3 + y * 41.0).sin() * 0.2;
    let streak = smooth(0.18, 0.95, cloud) * smooth(0.30, 0.55, y) * (1.0 - smooth(0.86, 1.0, y));
    c = mix(c, if hour == Hour::Dusk { hex(0xff7fae) } else { hex(0x6b3fa8) }, streak * if hour == Hour::Dusk { 0.34 } else { 0.22 });
    let shade = smooth(0.25, 0.9, (x * 1.3 - y * 6.0 + 2.0).sin()) * smooth(0.2, 0.5, y) * (1.0 - smooth(0.75, 0.95, y));
    c = mix(c, hex(0x1a1450), shade * 0.30);
    if hour == Hour::Dusk {
        // (the sun, half down, cut in bands towards the sea)
        let (sx, sy, r) = (0.60 * k, SEA - 0.035, 0.20);
        let (dx, dy) = (x - sx, vv - sy);
        let d = (dx * dx + dy * dy).sqrt();
        c = mix(c, hex(0xff7aa8), 0.50 * (-(d / 0.30).powi(2)).exp());
        c = mix(c, hex(0x8a4bff), 0.30 * (-(d / 0.62).powi(2)).exp());
        let down = ((dy + r) / (2.0 * r)).clamp(0.0, 1.0);
        let cut = if down > 0.40 { smooth(0.10 + 0.55 * (down - 0.40), 0.16 + 0.55 * (down - 0.40), ((down - 0.40) * 13.0).fract()) } else { 1.0 };
        let disc = (1.0 - smooth(r - 0.006, r + 0.006, d)) * cut;
        c = mix(c, mix(hex(0xffd3c4), hex(0xd64fa0), smooth(0.05, 0.75, down)), disc * if wet { 0.55 } else { 0.96 });
    }
    // (the moon: a thin teal one, high on the other side)
    let (mx, my, r) = if hour == Hour::Dusk { (0.17 * k, 0.22, 0.036) } else { (0.72 * k, 0.26, 0.060) };
    let d = ((x - mx).powi(2) + (vv - my).powi(2)).sqrt();
    let bite = ((x - mx - r * 0.42).powi(2) + (vv - my + r * 0.22).powi(2)).sqrt();
    let teal = hex(0x9ff0e6);
    c = mix(c, teal, 0.16 * (-(d / (r * 2.6)).powi(2)).exp());
    c = mix(c, teal, (1.0 - smooth(r - 0.005, r + 0.005, d)) * smooth(r * 0.90, r * 1.02, bite) * if wet { 0.35 } else { 0.92 });
    if wet { c = mix(mix(c, hex(0x0a1238), 0.38 + 0.42 * deep), hex(0x050824), deep * 0.5); }
    else {
        // (far hills along the edge, a deeper blue)
        let hill = SEA - 0.028 - 0.030 * ((x * 3.1).sin() * 0.5 + (x * 7.3 + 1.0).sin() * 0.3 + 0.6).max(0.0);
        c = mix(c, if hour == Hour::Dusk { hex(0x2a1760) } else { hex(0x0c0d33) }, smooth(hill - 0.004, hill + 0.004, v) * 0.92);
    }
    c
}

/// the scene, `w` by `h` pixels (made once, kept)
pub fn scene(w: u32, h: u32, hour: Hour) -> Rc<Pixmap> {
    type Kept = Vec<((u32, u32, bool), Rc<Pixmap>)>;
    thread_local! { static KEPT: RefCell<Kept> = const { RefCell::new(Vec::new()) }; }
    let key = (w.clamp(1, 4096), h.clamp(1, 2048), hour == Hour::Night);
    if let Some(p) = KEPT.with(|k| k.borrow().iter().find(|x| x.0 == key).map(|x| x.1.clone())) { return p; }
    let (w, h) = (key.0, key.1);
    let mut pic = Pixmap::new(w, h).expect("a size");
    let k = w as f32 / h as f32;
    {
        let px = pic.pixels_mut();
        for y in 0..h {
            for x in 0..w {
                let mut c = at(hour, (x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32, k);
                // (a grain of noise under a level: no steps in the dark blues. Blue first, as the shell's pictures are)
                let n = (hash(x as i32, y as i32) - 0.5) / 255.0 * 1.4;
                for v in &mut c { *v = (*v + n).clamp(0.0, 1.0); }
                let b = |v: f32| (v * 255.0).round() as u8;
                px[(y * w + x) as usize] = tiny_skia::PremultipliedColorU8::from_rgba(b(c[2]), b(c[1]), b(c[0]), 255).unwrap();
            }
        }
    }
    // (stars where it's dark enough, a few with a glow)
    let s = (h as f32 / 170.0).max(0.5);
    let mut pm = pic.as_mut();
    let count = if hour == Hour::Night { 74 } else { 38 };
    for i in 0..count {
        let (a, b, c) = (hash(i, 11), hash(i, 47), hash(i, 83));
        let (x, y) = (a * w as f32, b * b * h as f32 * if hour == Hour::Night { 0.60 } else { 0.40 });
        let r = (0.55 + 0.75 * c * c) * s;
        let dim = 0.25 + 0.65 * c;
        if c > 0.88 { Painter::pill(&mut pm, x - r * 2.4, y - r * 2.4, r * 4.8, r * 4.8, r * 2.4, soft(ink(), 0.10)); }
        Painter::pill(&mut pm, x - r, y - r, r * 2.0, r * 2.0, r, soft(ink(), dim));
    }
    let pic = Rc::new(pic);
    KEPT.with(|k| { let mut k = k.borrow_mut(); if k.len() >= 4 { k.remove(0); } k.push((key, pic.clone())); });
    pic
}

/// a window of the scene, by itself (drawn in one go, to be laid grown, faded or moved)
pub fn window(w: f32, h: f32, s: f32, light: Color, lit: f32) -> Pixmap {
    let mut pic = Pixmap::new((w * s).ceil().max(1.0) as u32, (h * s).ceil().max(1.0) as u32).expect("a size");
    let mut pm = pic.as_mut();
    let line = crate::draw::lerp(edge(), light, lit);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, w, h, 9.0, body(), 1.0 + 0.6 * lit, line, s);
    for (i, c) in [rose(), violet(), crate::draw::c(0x9f, 0xf0, 0xe6, 255)].into_iter().enumerate() { Painter::pill(&mut pm, (10.0 + i as f32 * 9.0) * s, 9.0 * s, 5.0 * s, 5.0 * s, 2.5 * s, soft(c, 0.9)); }
    let inner = w - 24.0;
    let mut y = 25.0;
    for (i, k) in [0.44f32, 0.86, 0.70, 0.78, 0.50, 0.82, 0.62, 0.74].into_iter().enumerate() {
        if y + 5.0 > h - 9.0 { break; }
        Painter::pill(&mut pm, 12.0 * s, y * s, inner * k * s, 5.0 * s, 2.5 * s, if i == 0 { light } else { soft(quiet(), 0.30) });
        y += if i == 0 { 14.0 } else { 11.0 };
    }
    pic
}

/// `show` (0 to 1) of a picture's height uncovered from its middle, as Bedrock unrolls: what's in it
/// stays at its own size. `frame`: a window's, its border round what's shown
pub fn unrolled(pic: &Pixmap, show: f32, s: f32, frame: Option<(Color, f32)>) -> Pixmap {
    let mut out = Pixmap::new(pic.width(), pic.height()).expect("a size");
    let (w, h) = (pic.width() as usize, pic.height() as usize);
    let tall = (h as f32 * show.clamp(0.0, 1.0)).round() as usize;
    let top = (h - tall) / 2;
    if tall < 2 { return out; }
    let mut inset = 0;
    if let Some((light, lit)) = frame {
        crate::prefs::boxed(&mut out.as_mut(), 0.0, top as f32 / s, w as f32 / s, tall as f32 / s, 9.0f32.min(tall as f32 / s / 2.0), body(), 1.0 + 0.6 * lit, crate::draw::lerp(edge(), light, lit), s);
        inset = (4.0 * s).ceil() as usize;
    }
    for y in top + inset..(top + tall).saturating_sub(inset) {
        let (a, b) = ((y * w + inset) * 4, (y * w + w.saturating_sub(inset)) * 4);
        if a < b { out.data_mut()[a..b].copy_from_slice(&pic.data()[a..b]); }
    }
    out
}

/// `pic` laid on `pm` with its middle put at `mid` (px), scaled and faded
pub fn lay(pm: &mut PixmapMut, pic: &Pixmap, mid: (f32, f32), sx: f32, sy: f32, alpha: f32) {
    if alpha <= 0.004 || sx <= 0.004 || sy <= 0.004 { return; }
    let (w, h) = (pic.width() as f32, pic.height() as f32);
    let t = tiny_skia::Transform::from_row(sx, 0.0, 0.0, sy, mid.0 - w * sx / 2.0, mid.1 - h * sy / 2.0);
    let still = (sx - 1.0).abs() < 1e-3 && (sy - 1.0).abs() < 1e-3;
    let paint = tiny_skia::PixmapPaint { opacity: alpha.clamp(0.0, 1.0), blend_mode: tiny_skia::BlendMode::SourceOver, quality: if still { tiny_skia::FilterQuality::Nearest } else { tiny_skia::FilterQuality::Bilinear } };
    let t = if still { tiny_skia::Transform::from_translate((mid.0 - w / 2.0).round(), (mid.1 - h / 2.0).round()) } else { t };
    pm.draw_pixmap(0, 0, pic.as_ref(), &paint, t, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrolling_keeps_the_text_at_its_size() {
        let p = window(120.0, 90.0, 1.0, rose(), 0.0);
        let half = unrolled(&p, 0.5, 1.0, None);
        let row = |p: &Pixmap, y: usize| p.data()[y * 120 * 4..(y + 1) * 120 * 4].to_vec();
        assert!(row(&half, 10).iter().all(|v| *v == 0) && row(&half, 80).iter().all(|v| *v == 0));
        assert!((23..67).all(|y| row(&half, y) == row(&p, y)), "the shown rows as they were");
        // (a window's border goes round what's shown)
        let w = unrolled(&p, 0.5, 1.0, Some((rose(), 0.0)));
        assert!(row(&w, 45) != row(&unrolled(&p, 0.0, 1.0, Some((rose(), 0.0))), 45) && row(&w, 10).iter().all(|v| *v == 0));
    }

    #[test]
    fn the_scene_is_dark_blue_over_violet_over_an_ember() {
        let p = scene(320, 170, Hour::Dusk);
        let row = |y: u32| { let mut t = [0u32; 3]; for x in 0..320 { let c = p.pixel(x, y).unwrap(); t[0] += c.blue() as u32; t[1] += c.green() as u32; t[2] += c.red() as u32; } t.map(|v| v / 320) };
        let (top, mid, low) = (row(3), row(82), row(122));
        assert!(top[2] > top[0] && top[0] < 40, "{top:?}");
        assert!(mid[2] > mid[1] && mid[0] > mid[1], "{mid:?}");
        assert!(low[0] > low[2], "{low:?}");
        assert!(Rc::ptr_eq(&p, &scene(320, 170, Hour::Dusk)), "made once");
    }
}
