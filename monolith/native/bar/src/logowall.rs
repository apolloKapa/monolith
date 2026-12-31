//! Wallpapers with your system's logo, made on your own computer: `monolith wallpaper logo` (and
//! the installer) puts one of each look in the wallpapers folder, in the logo's own colours. The
//! logos are the start animations' (bootart.rs).

use crate::bootart::{logo_of, trimmed, Logo};
use std::path::{Path, PathBuf};

type C = [f32; 3];
pub const LOOKS: &[&str] = &["Glow", "Horizon", "Waves", "Close up", "Paper"];

fn mix(a: C, b: C, t: f32) -> C { let t = t.clamp(0.0, 1.0); std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t) }
fn mul(a: C, k: f32) -> C { a.map(|v| v * k) }
fn add(a: C, b: C) -> C { std::array::from_fn(|k| a[k] + b[k]) }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn hash(x: u32, y: u32) -> f32 { let mut h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77); h ^= h >> 15; h = h.wrapping_mul(0x2c1b_3c6d); h ^= h >> 12; h = h.wrapping_mul(0x297a_2d39); h ^= h >> 15; (h >> 8) as f32 / 16_777_216.0 }
/// the same colour, brighter or darker, as strong as it was: its own tone at a lightness
fn tone(c: C, light: f32) -> C {
    let l = 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
    let c = c.map(|v| v / l.max(0.02) * light);
    // (what doesn't fit goes over to white)
    let most = c.iter().fold(0.0f32, |a, b| a.max(*b));
    if most > 1.0 { let k = (1.0 - light) / (most - light).max(1e-4); c.map(|v| light + (v - light) * k.clamp(0.0, 1.0)) } else { c }
}

/// a logo laid on the picture: its colours and shape, `soft` pictures of its shape on the way out
/// `shades`: it's drawn in light and dark parts, from this to that (modOS's lines, Bedrock's
/// layers): in one ink it's laid by how light each part is, else it would be a plain blot
struct Mark { x: f32, y: f32, w: usize, h: usize, px: Vec<[u8; 4]>, soft: Vec<Soft>, shades: Option<(f32, f32)> }
/// its shape through a soft lens, small (one of its pixels is `k` of the picture's)
struct Soft { x: f32, y: f32, w: usize, h: usize, k: f32, v: Vec<f32> }
impl Mark {
    /// `high` tall about the middle (cx, cy); soft ones this far out, in pixels
    fn new(l: &Logo, cx: f32, cy: f32, high: f32, wide: f32, outs: &[f32]) -> Option<Mark> {
        let p = trimmed(l, high, wide)?;
        let (w, h) = (p.width() as usize, p.height() as usize);
        let px: Vec<[u8; 4]> = p.data().chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        drop(p);
        let (x, y) = ((cx - w as f32 / 2.0).round(), (cy - h as f32 / 2.0).round());
        let soft = outs.iter().map(|out| {
            let k = (out / 6.0).max(1.0);
            let room = out * 3.0;
            let (sw, sh) = (((w as f32 + 2.0 * room) / k).ceil() as usize + 1, ((h as f32 + 2.0 * room) / k).ceil() as usize + 1);
            let mut v = vec![0.0f32; sw * sh];
            for (i, q) in px.iter().enumerate() {
                if q[3] == 0 { continue; }
                let (sx, sy) = ((((i % w) as f32 + room) / k) as usize, (((i / w) as f32 + room) / k) as usize);
                v[sy * sw + sx] += q[3] as f32 / 255.0 / (k * k);
            }
            crate::bootart::blur(&mut v, sw, sh, (out / k / 1.7).round().max(1.0) as usize);
            Soft { x: x - room, y: y - room, w: sw, h: sh, k, v }
        }).collect();
        let (mut lo, mut hi, mut n, mut s, mut s2) = (1.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for q in px.iter().filter(|q| q[3] > 230) { let l = light(&unit(q)); lo = lo.min(l); hi = hi.max(l); n += 1.0; s += l; s2 += l * l; }
        let far = (s2 / n.max(1.0) - (s / n.max(1.0)).powi(2)).max(0.0).sqrt();
        Some(Mark { x, y, w, h, px, soft, shades: (far > 0.14).then_some((lo, hi)) })
    }
    /// how much ink of one colour is there
    fn ink(&self, x: f32, y: f32) -> f32 {
        let q = self.at(x, y);
        match self.shades { Some((lo, hi)) if q[3] > 0.0 => q[3] * ((light(&q) / q[3] - lo * 0.8) / (hi - lo * 0.8)).clamp(0.0, 1.0), _ => q[3] }
    }
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let (i, j) = ((x - self.x) as isize, (y - self.y) as isize);
        if x < self.x || y < self.y || i >= self.w as isize || j >= self.h as isize { return [0.0; 4]; }
        unit(&self.px[j as usize * self.w + i as usize])
    }
    fn soft(&self, n: usize, x: f32, y: f32) -> f32 {
        let s = &self.soft[n];
        let (u, v) = ((x - s.x) / s.k - 0.5, (y - s.y) / s.k - 0.5);
        let (iu, iv) = (u.floor(), v.floor());
        let (fu, fv) = (u - iu, v - iv);
        let g = |i: isize, j: isize| if i < 0 || j < 0 || i >= s.w as isize || j >= s.h as isize { 0.0 } else { s.v[j as usize * s.w + i as usize] };
        let (i, j) = (iu as isize, iv as isize);
        (g(i, j) * (1.0 - fu) + g(i + 1, j) * fu) * (1.0 - fv) + (g(i, j + 1) * (1.0 - fu) + g(i + 1, j + 1) * fu) * fv
    }
}
fn unit(q: &[u8; 4]) -> [f32; 4] { q.map(|v| v as f32 / 255.0) }
fn light(q: &[f32; 4]) -> f32 { 0.3 * q[0] + 0.55 * q[1] + 0.15 * q[2] }
fn over(under: C, m: [f32; 4], tint: Option<C>) -> C {
    let k = 1.0 - m[3];
    let ink = tint.map_or([m[0], m[1], m[2]], |c| mul(c, m[3]));
    add(mul(under, k), ink)
}

/// a look's picture as a colour for each point of it (0 to 1)
fn scene(l: &Logo, look: usize, w: f32, h: f32) -> Option<Box<dyn Fn(f32, f32) -> C + Sync>> {
    let c: C = [(l.color >> 16 & 255) as f32 / 255.0, (l.color >> 8 & 255) as f32 / 255.0, (l.color & 255) as f32 / 255.0];
    let (cx, cy) = (w / 2.0, h / 2.0);
    // (a logo that's dark itself is shown in its colour's light tone on the dark ones)
    let dark_own = |m: &Mark| { let (mut s, mut n) = (0.0, 0.0f32); for p in &m.px { if p[3] > 128 { let p = unit(p); s += light(&p) / p[3]; n += 1.0; } } s / n.max(1.0) < 0.22 };
    Some(match look {
        // the logo lit up in the dark, its light all round it
        0 => {
            let m = Mark::new(l, cx, cy, h * 0.3, w * 0.36, &[h * 0.012, h * 0.05, h * 0.16])?;
            let tint = dark_own(&m).then(|| tone(c, 0.8));
            let (deep, lit) = (tone(c, 0.022), tone(c, 0.085));
            Box::new(move |x, y| {
                let d = ((x - cx) / (w * 0.62)).hypot((y - cy) / (h * 0.75));
                let base = mix(lit, deep, smooth(0.0, 1.0, d));
                let base = add(base, mul(c, 0.55 * m.soft(2, x, y) + 0.35 * m.soft(1, x, y) + 0.3 * m.soft(0, x, y)));
                over(base, m.at(x, y), tint)
            })
        }
        // standing on a still floor at dusk, with its reflection
        1 => {
            let line = (h * 0.665).round();
            let high = h * 0.33;
            let m = Mark::new(l, cx, line - high / 2.0 - h * 0.012, high, w * 0.34, &[h * 0.01, h * 0.09])?;
            // (one lower than that, a wide logo: down onto the floor)
            let drop = (line - h * 0.012) - (m.y + m.h as f32);
            let tint = dark_own(&m).then(|| tone(c, 0.8));
            let (top, low, glow, floor) = (tone(c, 0.028), tone(c, 0.16), tone(c, 0.62), tone(c, 0.02));
            Box::new(move |x, y| {
                let dx = ((x - cx) / (w * 0.42)).powi(2);
                if y < line {
                    let t = y / line;
                    let base = mix(top, low, t * t * t);
                    let base = add(base, mul(glow, 0.55 * (-dx * 1.3 - ((line - y) / (h * 0.16)).powi(2)).exp()));
                    let base = add(base, mul(c, 0.28 * m.soft(1, x, y - drop)));
                    over(base, m.at(x, y - drop), tint)
                } else {
                    let t = (y - line) / (h - line);
                    let up = 2.0 * line - y;
                    let wave = (y * 0.11).sin() * 2.2 * t + (y * 0.043 + x * 0.002).sin() * 5.0 * t;
                    let base = mix(mul(low, 0.8), floor, smooth(0.0, 0.75, t));
                    let base = add(base, mul(glow, 0.42 * (-dx * 1.3 - ((y - line) / (h * 0.09)).powi(2)).exp()));
                    let r = m.soft(0, x + wave * 2.0, up - drop);
                    let r = r * if m.shades.is_some() { 0.3 } else { 0.6 } + 0.4 * m.ink(x + wave, up - drop) * (1.0 - smooth(0.0, 0.4, t));
                    let base = mix(base, tint.unwrap_or_else(|| tone(c, 0.6)), r * 0.42 * (1.0 - smooth(0.0, 0.92, t)));
                    // (the edge of the floor, a thin line of light)
                    add(base, mul(glow, 0.7 * (-dx * 2.2).exp() * (1.0 - ((y - line) / (h * 0.0022)).min(1.0))))
                }
            })
        }
        // hills one behind the other in its colour, the logo in their sky
        2 => {
            let m = Mark::new(l, cx, h * 0.3, h * 0.2, w * 0.26, &[h * 0.09])?;
            let (sky, hazy) = (tone(c, 0.2), tone(c, 0.66));
            let white = mix([1.0; 3], tone(c, 0.92), 0.35);
            Box::new(move |x, y| {
                let mut col = mix(sky, hazy, smooth(0.0, 0.72, y / h));
                col = add(col, mul(hazy, 0.4 * m.soft(0, x, y)));
                col = mix(col, white, m.ink(x, y));
                for n in 0..6 {
                    let f = n as f32;
                    let u = x / w;
                    let up = 0.5 + 0.085 * f + (0.055 - 0.003 * f) * (u * (4.1 + 1.3 * f) + f * 2.3).sin() + 0.022 * (u * (9.7 + 2.1 * f) + f * 5.1).sin() + 0.007 * (u * 27.0 + f * 1.7).sin();
                    let d = y - up * h;
                    if d < -1.5 { continue; }
                    let ink = tone(c, 0.5 - 0.092 * f);
                    // (mist gathers at each one's foot)
                    let ink = mix(ink, tone(c, 0.56 - 0.085 * f), smooth(0.0, 0.2, d / h));
                    col = mix(col, ink, (d + 1.5) / 3.0);
                }
                col
            })
        }
        // so close that only a part of it fits, in two tones
        3 => {
            let m = Mark::new(l, w * 0.7, h * 0.54, h * 1.35, w * 0.85, &[h * 0.03])?;
            let (a, b, lit) = (tone(c, 0.045), tone(c, 0.075), tone(c, 0.2));
            Box::new(move |x, y| {
                let base = mix(a, b, (x / w * 0.6 + y / h * 0.4).clamp(0.0, 1.0));
                let shade = m.soft(0, x - h * 0.012, y - h * 0.02);
                let base = mul(base, 1.0 - 0.45 * shade * (1.0 - m.at(x, y)[3]));
                let ink = mix(mul(lit, 1.12), mul(lit, 0.42), (y / h * 0.75 + (1.0 - x / w) * 0.25).clamp(0.0, 1.0));
                mix(base, ink, m.ink(x, y))
            })
        }
        // pressed into light paper
        _ => {
            let m = Mark::new(l, cx, cy, h * 0.32, w * 0.36, &[h * 0.006, h * 0.022])?;
            let paper = mix([0.945, 0.94, 0.93], tone(c, 0.92), 0.28);
            let ink = tone(c, 0.52);
            Box::new(move |x, y| {
                let d = ((x - cx) / (w * 0.7)).hypot((y - h * 0.35) / (h * 0.9));
                let base = mix(add(paper, [0.022; 3]), mul(paper, 0.93), smooth(0.1, 1.1, d));
                let a = m.at(x, y)[3];
                let o = h * 0.004;
                // (its upper left edge is in the shade, light catches the lower right one)
                let hollow = (a - m.soft(0, x - o, y - o)).max(0.0);
                let out = (1.0 - a) * (m.soft(1, x - 2.0 * o, y - 2.0 * o) * 0.10 - 0.16 * m.soft(0, x + o, y + o) * (1.0 - m.soft(0, x - o, y - o)));
                let inside = mix(mul(ink, 1.04), mul(ink, 0.9), ((x - m.x) / m.w as f32 * 0.5 + (y - m.y) / m.h as f32 * 0.5).clamp(0.0, 1.0));
                let col = mul(base, 1.0 - out);
                // (light and dark parts: as it is)
                if m.shades.is_some() { return over(col, m.at(x, y), None); }
                mix(col, mul(inside, 1.0 - 0.38 * hollow), a)
            })
        }
    })
}

/// a look as a JPEG file, whole or not at all
pub fn make(l: &Logo, look: usize, w: usize, h: usize, to: &Path) -> std::io::Result<()> {
    let f = scene(l, look, w as f32, h as f32).ok_or_else(|| std::io::Error::other("no logo"))?;
    let part = to.with_extension("part");
    let out = std::fs::File::create(&part)?;
    // (a strip of it at a time over a few threads, then written in order)
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
    let many = 8 * 16;
    let mut kept: Vec<u8> = Vec::new();
    let mut from = usize::MAX;
    let done = crate::jpegout::write(out, w, h, 93, |y, line| {
        if from == usize::MAX || y >= from + many {
            from = y;
            kept.resize(w * 3 * many, 0);
            let each = many / 8 / threads.min(many / 8) * 8;
            let each = each.max(8);
            std::thread::scope(|t| for (n, part) in kept.chunks_mut(w * 3 * each).enumerate() {
                let f = &f;
                t.spawn(move || for (j, row) in part.chunks_exact_mut(w * 3).enumerate() {
                    let y = y + n * each + j;
                    for (x, p) in row.chunks_exact_mut(3).enumerate() {
                        // (a grain too fine to see: no steps in the soft parts)
                        let g = hash(x as u32, y as u32) + hash(x as u32 + 7919, y as u32) - 1.0;
                        for (p, v) in p.iter_mut().zip(f(x as f32, y as f32)) { *p = (v.clamp(0.0, 1.0) * 255.0 + 0.5 + g * 1.1).clamp(0.0, 255.0) as u8; }
                    }
                });
            });
        }
        let at = (y - from) * w * 3;
        line.copy_from_slice(&kept[at..at + line.len()]);
    });
    if let Err(e) = done.and_then(|_| std::fs::rename(&part, to)) { let _ = std::fs::remove_file(&part); return Err(e); }
    Ok(())
}
/// one of each look in `dir`, those there already left as they are; the ones there now
pub fn all(l: &Logo, dir: &Path, w: usize, h: usize) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut v = Vec::new();
    for (n, look) in LOOKS.iter().enumerate() {
        let to = dir.join(format!("{} {}.jpg", l.name.replace(['/', '!'], ""), look));
        if !to.exists() { make(l, n, w, h, &to)?; }
        v.push(to);
    }
    Ok(v)
}
/// `monolith-bar logo-walls DIR [LOGO] [WxH]`: them made there, their names said
pub fn main(args: &[String]) -> i32 {
    let Some(dir) = args.first() else { eprintln!("which folder?"); return 2 };
    let l = logo_of(args.get(1).map_or("auto", String::as_str));
    let (w, h) = args.get(2).and_then(|s| s.split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).filter(|(w, h)| (64..=7680).contains(w) && (64..=4320).contains(h)).unwrap_or((3840, 2160));
    match all(l, Path::new(dir), w, h) { Ok(v) => { for f in v { println!("{}", f.display()); } 0 } Err(e) => { eprintln!("{e}"); 1 } }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// every system's in every look: none a plain field, none too bright to read on where it's dark
    #[test]
    fn every_logo_in_every_look() {
        for l in crate::bootart::LOGOS {
            for n in 0..LOOKS.len() {
                let f = scene(l, n, 320.0, 180.0).unwrap_or_else(|| panic!("{} {}", l.id, LOOKS[n]));
                let (mut lo, mut hi, mut sum) = (9.0f32, 0.0f32, 0.0);
                for y in 0..180 { for x in 0..320 { let c = f(x as f32, y as f32); let v = (c[0] + c[1] + c[2]) / 3.0; assert!(v.is_finite()); lo = lo.min(v); hi = hi.max(v); sum += v; } }
                let mean = sum / (320.0 * 180.0);
                assert!(hi - lo > 0.1, "{} {}: {lo} to {hi}", l.id, LOOKS[n]);
                assert!(if n == 4 { mean > 0.6 } else { mean < 0.5 }, "{} {}: {mean}", l.id, LOOKS[n]);
            }
        }
    }
    /// (MONO_WALLS_OUT=dir: a few to look at)
    #[test]
    fn they_are_written_once() {
        let d = std::env::temp_dir().join(format!("logowall-{}", std::process::id()));
        let l = crate::bootart::logo("gentoo");
        let a = all(l, &d, 320, 180).unwrap();
        assert_eq!(a.len(), LOOKS.len());
        std::fs::write(&a[0], b"mine").unwrap();
        all(l, &d, 320, 180).unwrap();
        assert_eq!(std::fs::read(&a[0]).unwrap(), b"mine");
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| e.path().extension().is_some_and(|x| x == "jpg")));
        let _ = std::fs::remove_dir_all(&d);
        if let Some(o) = std::env::var_os("MONO_WALLS_OUT") {
            for l in crate::bootart::LOGOS { if let Some(m) = Mark::new(l, 100.0, 100.0, 100.0, 100.0, &[]) { if m.shades.is_some() { eprintln!("shades: {}", l.id); } } }
            for id in ["cachyos", "manjaro", "chimera", "fedora", "gentoo", "modos", "archlinux", "ubuntu", "nixos", "linux", "bedrock", "debian"] { all(crate::bootart::logo(id), Path::new(&o), 960, 540).unwrap(); }
        }
    }
}
