//! The boot animation made for each logo: thirty scripts of their own (boot/own/*.script) and one
//! engine (boot/own.script). A script begins with its recipe, lines that start with `#:`, which says
//! what pictures it needs; this file makes them. Measures are 900ths of the screen's height: x from
//! the middle, y from the top. The logo is 370 across, its middle at 0, 400; places in it are shares
//! of that square.
//!
//!   sky TOP BOTTOM                  the ground of it all        +glow x y rx ry COLOR a   +stars n a
//!   pic NAME w h [x y]              a drawing: SVG lines follow (W: as wide as the screen)
//!   pics NAME n w h [x y]           n of them: {from:to} goes from one to the other
//!   glow NAME r ry COLOR a          dots NAME COLOR r…          text NAME size COLOR words
//!   apart NAME                      the logo's pieces, biggest first     only NAME 0,2   its own parts
//!   cut NAME FROM x,y…              the part in a shape (each one more of NAME)
//!   join NAME FROM 0,1   turn NAME FROM 3,4 (with room to be turned)   tint NAME FROM COLOR k
//!   band NAME FROM n up|down|right [slant]   along A,B FROM n,m x,y… | x,y…
//!   fan NAME FROM n x,y a           round NAME FROM n x,y [waves]        shade NAME FROM n x,y,r x,y,r
//!   turns NAME FROM x,y scale a b n          fold NAME FROM.i x,y angle n     hoop NAME FROM
//! FROM is a name, or one of it: `a.2`. A name with a _ in front is only for the recipe.

use super::*;

const OWN: &[(&str, &str)] = &[
    ("monolith", include_str!("boot/own/monolith.script")), ("bedrock", include_str!("boot/own/bedrock.script")),
    ("niri", include_str!("boot/own/niri.script")), ("hyprland", include_str!("boot/own/hyprland.script")), ("sway", include_str!("boot/own/sway.script")),
    ("mango", include_str!("boot/own/mango.script")), ("driftwm", include_str!("boot/own/driftwm.script")), ("umbriel", include_str!("boot/own/umbriel.script")),
    ("archlinux", include_str!("boot/own/archlinux.script")), ("cachyos", include_str!("boot/own/cachyos.script")), ("gentoo", include_str!("boot/own/gentoo.script")),
    ("debian", include_str!("boot/own/debian.script")), ("ubuntu", include_str!("boot/own/ubuntu.script")), ("fedora", include_str!("boot/own/fedora.script")),
    ("opensuse", include_str!("boot/own/opensuse.script")), ("nixos", include_str!("boot/own/nixos.script")), ("alpinelinux", include_str!("boot/own/alpinelinux.script")),
    ("voidlinux", include_str!("boot/own/voidlinux.script")), ("artixlinux", include_str!("boot/own/artixlinux.script")), ("endeavouros", include_str!("boot/own/endeavouros.script")),
    ("manjaro", include_str!("boot/own/manjaro.script")), ("linuxmint", include_str!("boot/own/linuxmint.script")), ("popos", include_str!("boot/own/popos.script")),
    ("nobaralinux", include_str!("boot/own/nobaralinux.script")), ("garudalinux", include_str!("boot/own/garudalinux.script")), ("zorin", include_str!("boot/own/zorin.script")),
    ("chimera", include_str!("boot/own/chimera.script")), ("linux", include_str!("boot/own/linux.script")), ("freebsd", include_str!("boot/own/freebsd.script")),
    ("openbsd", include_str!("boot/own/openbsd.script")),
];
const ENGINE: &str = include_str!("boot/own.script");
/// how long it takes, with everything there
pub const RUN: f64 = 2.6;

/// a logo's script without its recipe (modOS has blocks of its own: boot/modos.script)
pub fn script(l: &Logo) -> String {
    let s = OWN.iter().find(|o| o.0 == l.id).map_or(include_str!("boot/modos.script"), |o| o.1);
    let s: String = s.lines().filter(|l| !l.starts_with("#:")).flat_map(|l| [l, "\n"]).collect();
    if l.id == "modos" { s } else { format!("{ENGINE}\n{s}") }
}

/// a picture and where its middle belongs
#[derive(Clone)]
struct Pc { p: Pixmap, x: f32, y: f32 }
const SZ: f32 = 370.0;
const TOP: f32 = 215.0;
type P2 = (f32, f32);
/// a place in the logo, as a measure of the stage
fn at(s: P2) -> P2 { ((s.0 - 0.5) * SZ, TOP + s.1 * SZ) }

struct Own<'a> { l: &'a Logo, u: f32, wide: f32, sets: Vec<(String, Vec<Pc>)>, know: String, spans: String }

fn two(s: &str) -> Option<P2> { let (a, b) = s.split_once(',')?; Some((a.parse().ok()?, b.parse().ok()?)) }
fn color(s: &str) -> Option<C3> { u32::from_str_radix(s.strip_prefix('#')?, 16).ok().map(rgb) }
/// {from:to} at a share of the way
fn between(s: &str, k: f32) -> Option<String> {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('{') { let j = i + rest[i..].find('}')?; let (a, b) = rest[i + 1..j].split_once(':')?; out.push_str(&rest[..i]); out.push_str(&format!("{:.3}", mix(a.parse().ok()?, b.parse().ok()?, k))); rest = &rest[j + 1..]; }
    Some(out + rest)
}
/// how light falls off round a middle
fn falls(d: f32) -> f32 { const S: [P2; 6] = [(0.0, 1.0), (0.12, 0.74), (0.3, 0.36), (0.55, 0.11), (0.8, 0.02), (1.0, 0.0)]; S.windows(2).find(|w| d < w[1].0).map_or(0.0, |w| mix(w[0].1, w[1].1, (d - w[0].0) / (w[1].0 - w[0].0))) }
/// a line through points, smooth: its places, each with how far along it is (0 to 1)
fn track(pts: &[P2]) -> Vec<(f32, f32, f32)> {
    let mut o: Vec<P2> = Vec::new();
    for i in 0..pts.len().saturating_sub(1) {
        let (a, b, d, e) = (pts[i.saturating_sub(1)], pts[i], pts[i + 1], pts[(i + 2).min(pts.len() - 1)]);
        for s in 0..12 { let t = s as f32 / 12.0; let f = |p: f32, q: f32, r: f32, z: f32| 0.5 * (2.0 * q + (r - p) * t + (2.0 * p - 5.0 * q + 4.0 * r - z) * t * t + (3.0 * q - p - 3.0 * r + z) * t * t * t); o.push((f(a.0, b.0, d.0, e.0), f(a.1, b.1, d.1, e.1))); }
    }
    o.extend(pts.last());
    let mut long = 0.0;
    let mut v: Vec<(f32, f32, f32)> = o.iter().enumerate().map(|(i, p)| { if i > 0 { long += (p.0 - o[i - 1].0).hypot(p.1 - o[i - 1].1); } (p.0, p.1, long) }).collect();
    for q in &mut v { q.2 /= long.max(1e-6); }
    v
}

impl Own<'_> {
    fn set(&mut self, n: &str) -> &mut Vec<Pc> { let i = self.sets.iter().position(|s| s.0 == n).unwrap_or_else(|| { self.sets.push((n.into(), Vec::new())); self.sets.len() - 1 }); &mut self.sets[i].1 }
    fn from(&self, n: &str) -> Option<Vec<Pc>> {
        let (n, i) = match n.split_once('.') { Some((n, i)) => (n, Some(i.parse::<usize>().ok()?)), None => (n, None) };
        let s = &self.sets.iter().find(|s| s.0 == n)?.1;
        match i { Some(i) => Some(vec![s.get(i)?.clone()]), None => Some(s.clone()) }
    }
    /// where a picture's own pixel is on the stage
    fn place(&self, q: &Pc, i: f32, j: f32) -> P2 { (q.x + (i - q.p.width() as f32 / 2.0) / self.u, q.y + (j - q.p.height() as f32 / 2.0) / self.u) }
    /// only the part that has something in it
    fn crop(&self, q: &Pc) -> Pc {
        let w = q.p.width() as usize;
        let (mut a, mut b, mut c, mut d) = (w, usize::MAX, 0, 0);
        for (i, v) in q.p.pixels().iter().enumerate() { if v.alpha() > 0 { let (x, y) = (i % w, i / w); a = a.min(x); b = b.min(y); c = c.max(x + 1); d = d.max(y + 1); } }
        if c <= a { return Pc { p: Pixmap::new(1, 1).unwrap(), x: q.x, y: q.y }; }
        let mut o = Pixmap::new((c - a) as u32, (d - b) as u32).unwrap();
        lay(&mut o, &q.p, -(a as i32), -(b as i32), 1.0);
        let (x, y) = self.place(q, (a + c) as f32 / 2.0, (b + d) as f32 / 2.0);
        Pc { p: o, x, y }
    }
    /// taken apart: every pixel goes to one of `n`, by where it is
    fn split(&self, q: &Pc, n: usize, f: impl Fn(f32, f32) -> usize) -> Vec<Pc> {
        let w = q.p.width() as usize;
        let to: Vec<usize> = q.p.pixels().iter().enumerate().map(|(i, v)| if v.alpha() == 0 { usize::MAX } else { let (x, y) = self.place(q, (i % w) as f32 + 0.5, (i / w) as f32 + 0.5); f(x, y).min(n - 1) }).collect();
        let mut b = vec![(w, usize::MAX, 0, 0); n];
        for (i, t) in to.iter().enumerate() { if let Some(b) = b.get_mut(*t) { let (x, y) = (i % w, i / w); *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1)); } }
        b.iter().enumerate().map(|(k, b)| {
            if b.2 <= b.0 { return Pc { p: Pixmap::new(1, 1).unwrap(), x: q.x, y: q.y }; }
            let mut o = Pixmap::new((b.2 - b.0) as u32, (b.3 - b.1) as u32).unwrap();
            let ow = b.2 - b.0;
            for y in b.1..b.3 { for x in b.0..b.2 { if to[y * w + x] == k { o.pixels_mut()[(y - b.1) * ow + x - b.0] = q.p.pixels()[y * w + x]; } } }
            let (x, y) = self.place(q, (b.0 + b.2) as f32 / 2.0, (b.1 + b.3) as f32 / 2.0);
            Pc { p: o, x, y }
        }).collect()
    }
    /// laid down another way: about a point, on a sheet with room for it
    fn moved(&self, q: &Pc, about: P2, t: Transform) -> Pc {
        let side = (SZ * 2.4 * self.u).ceil();
        let (hx, hy) = (side / 2.0 - about.0 * self.u, side / 2.0 - about.1 * self.u);
        let mut o = Pixmap::new(side as u32, side as u32).unwrap();
        let t = Transform::from_translate(q.x * self.u - q.p.width() as f32 / 2.0, q.y * self.u - q.p.height() as f32 / 2.0).post_translate(-about.0 * self.u, -about.1 * self.u).post_concat(t).post_translate(about.0 * self.u + hx, about.1 * self.u + hy);
        o.draw_pixmap(0, 0, q.p.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, t, None);
        self.crop(&Pc { p: o, x: about.0, y: about.1 })
    }
    /// the empty room at its edges taken off, as much on either side: its middle stays its middle
    fn trim(q: Pc) -> Pc {
        let (w, h) = (q.p.width() as usize, q.p.height() as usize);
        let (mut mx, mut my) = (w / 2, h / 2);
        for (i, v) in q.p.pixels().iter().enumerate() { if v.alpha() > 0 { let (x, y) = (i % w, i / w); mx = mx.min(x).min(w - 1 - x); my = my.min(y).min(h - 1 - y); } }
        if (mx == 0 && my == 0) || w <= 2 * mx || h <= 2 * my { return q; }
        let Some(mut o) = Pixmap::new((w - 2 * mx) as u32, (h - 2 * my) as u32) else { return q };
        lay(&mut o, &q.p, -(mx as i32), -(my as i32), 1.0);
        Pc { p: o, ..q }
    }
    /// SVG lines on a picture; `top`: its y at the upper edge
    fn draw(&self, p: &mut Pixmap, lines: &str, top: f32) -> Option<()> {
        let (w, h) = (p.width() as f32 / self.u, p.height() as f32 / self.u);
        let s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {top} {w} {h}\">{lines}</svg>", -w / 2.0);
        let tree = resvg::usvg::Tree::from_str(&s, &resvg::usvg::Options::default()).ok()?;
        resvg::render(&tree, Transform::from_scale(self.u, self.u), &mut p.as_mut());
        Some(())
    }
    fn logo(&self, data: &[u8]) -> Option<Pc> {
        let px = (SZ * self.u).round();
        // (its corner on a whole pixel of the screen: every part of it then is)
        let (x, y) = (((self.wide * self.u - px) / 2.0).round() + px / 2.0 - self.wide * self.u / 2.0, (TOP * self.u).round() + px / 2.0);
        Some(Pc { p: svg(data, px as u32, px as u32, Transform::from_scale(px / 768.0, px / 768.0))?, x: x / self.u, y: y / self.u })
    }
    /// the pieces that don't touch each other. (Looked for at one size, so they're the same ones on every screen)
    fn apart(&self) -> Option<Vec<Pc>> {
        const N: usize = 660;
        let p = svg(self.l.svg, N as u32, N as u32, Transform::from_scale(N as f32 / 768.0, N as f32 / 768.0))?;
        let on: Vec<bool> = p.pixels().iter().map(|v| v.alpha() >= 110).collect();
        let mut lab = vec![0usize; N * N];
        let mut all: Vec<(usize, usize, f32, f32)> = Vec::new();
        for i in 0..N * N {
            if lab[i] != 0 || !on[i] { continue; }
            let id = all.len() + 1;
            let (mut stack, mut m, mut sx, mut sy) = (vec![i], 0, 0.0, 0.0);
            lab[i] = id;
            while let Some(j) = stack.pop() {
                let (x, y) = (j % N, j / N);
                m += 1; sx += x as f32; sy += y as f32;
                for q in [(x > 0).then(|| j - 1), (x < N - 1).then_some(j + 1), (y > 0).then(|| j - N), (y < N - 1).then_some(j + N)].into_iter().flatten() { if lab[q] == 0 && on[q] { lab[q] = id; stack.push(q); } }
            }
            all.push((id, m, sx / m as f32, sy / m as f32));
        }
        let mut big: Vec<_> = all.iter().filter(|a| a.1 > 260).copied().collect();
        big.sort_by_key(|b| std::cmp::Reverse(b.1));
        let to: Vec<usize> = std::iter::once(0).chain(all.iter().map(|a| big.iter().position(|b| b.0 == a.0).or_else(|| (0..big.len()).min_by(|i, j| (big[*i].2 - a.2).hypot(big[*i].3 - a.3).total_cmp(&(big[*j].2 - a.2).hypot(big[*j].3 - a.3)))).map_or(0, |i| i + 1))).collect();
        for v in &mut lab { *v = to[*v]; }
        for _ in 0..4 { let o = lab.clone(); for i in N..N * N - N { if o[i] == 0 && i % N > 0 && i % N < N - 1 { lab[i] = [i - 1, i + 1, i - N, i + N].into_iter().map(|q| o[q]).find(|v| *v != 0).unwrap_or(0); } } }
        let q = self.logo(self.l.svg)?;
        Some(self.split(&q, big.len(), |x, y| { 
            // (a faint pixel at an edge that belongs to none: the nearest)
            let c = |v: f32| ((v * N as f32) as i32).clamp(0, N as i32 - 1);
            let (cx, cy) = (c(x / SZ + 0.5), c((y - TOP) / SZ));
            let at = |dx: i32, dy: i32| if (0..N as i32).contains(&(cx + dx)) && (0..N as i32).contains(&(cy + dy)) { lab[((cy + dy) * N as i32 + cx + dx) as usize] } else { 0 };
            (0..14).find_map(|r: i32| (-r..=r).flat_map(|d| [(d, -r), (d, r), (-r, d), (r, d)]).map(|(dx, dy)| at(dx, dy)).find(|v| *v != 0)).unwrap_or(1) - 1
        }))
    }

    fn step(&mut self, line: &str, more: &str, ink: &mut dyn Ink) -> Option<()> {
        let a: Vec<&str> = line.split_whitespace().collect();
        let f = |i: usize| a.get(i).and_then(|v| match *v { "W" => Some(self.wide), v => v.parse::<f32>().ok() });
        let n = |i: usize| a.get(i).and_then(|v| v.parse::<usize>().ok());
        let name = *a.get(1)?;
        let blank = |w: f32, h: f32| Pixmap::new(((w * self.u).round() as u32).max(1), ((h * self.u).round() as u32).max(1));
        let new: Vec<Pc> = match a[0] {
            "sky" => {
                let (top, low) = (color(name)?, color(a.get(2)?)?);
                let lights: Vec<(f32, f32, f32, f32, C3, f32)> = more.lines().filter_map(|l| { let v: Vec<&str> = l.strip_prefix("+glow ")?.split_whitespace().collect(); let g = |i: usize| v.get(i)?.parse::<f32>().ok(); Some((g(0)?, g(1)?, g(2)?, g(3)?, color(v.get(4)?)?, g(5)?)) }).collect();
                let (u, half) = (self.u, self.wide / 2.0);
                let mut p = paint(self.wide * u, 900.0 * u, |x, y| {
                    let mut c = mix3(top, low, y / u / 900.0);
                    for l in &lights { let v = falls(((x / u - half - l.0) / l.2).hypot((y / u - l.1) / l.3)) * l.5; if v > 0.0 { for (c, g) in c.iter_mut().zip(l.4) { *c += g * v; } } }
                    (dither(c, x, y), 1.0)
                });
                let mut lines: String = more.lines().filter(|l| l.starts_with('<')).collect();
                for l in more.lines().filter_map(|l| l.strip_prefix("+stars ")) {
                    let v: Vec<f32> = l.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                    for i in 0..*v.first()? as usize { let i = i as f32; lines.push_str(&format!("<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.2}\" fill=\"#fff\" opacity=\"{:.2}\"/>", (rnd(i + 7.0) - 0.5) * self.wide, rnd(i + 300.0) * 900.0, 0.7 + rnd(i + 600.0) * 1.3, v.get(1)? * (0.35 + 0.65 * rnd(i)))); }
                }
                self.draw(&mut p, &lines, 0.0)?;
                self.sets.push(("sky".into(), vec![Pc { p, x: 0.0, y: 450.0 }]));
                return Some(());
            }
            "pic" => { let mut p = blank(f(2)?, f(3)?)?; let h = p.height() as f32 / self.u; self.draw(&mut p, more, -h / 2.0)?; vec![Self::trim(Pc { p, x: f(4).unwrap_or(0.0), y: f(5).unwrap_or(400.0) })] }
            "pics" => { let c = n(2)?; (0..c).map(|i| { let mut p = blank(f(3)?, f(4)?)?; let h = p.height() as f32 / self.u; self.draw(&mut p, &between(more, i as f32 / (c.max(2) - 1) as f32)?, -h / 2.0)?; Some(Self::trim(Pc { p, x: f(5).unwrap_or(0.0), y: f(6).unwrap_or(400.0) })) }).collect::<Option<_>>()? }
            "glow" => { let (rx, ry, c, k) = (f(2)?, f(3)?, color(a.get(4)?)?, f(5)?); let u = self.u; vec![Pc { p: paint(rx * 2.0 * u, ry * 2.0 * u, |x, y| lit(c.map(|q| q * k * falls((x / u / rx - 1.0).hypot(y / u / ry - 1.0))), x, y)), x: 0.0, y: 400.0 }] }
            "dots" => { let c = color(a.get(2)?)?; let u = self.u; a[3..].iter().map(|r| { let r: f32 = r.parse().ok()?; let s = ((r * 2.0 * u).ceil() + 2.0).max(3.0); Some(Pc { p: paint(s, s, |x, y| (c, cl((r * u).max(0.6) + 0.5 - (x - s / 2.0).hypot(y - s / 2.0)))), x: 0.0, y: 400.0 }) }).collect::<Option<_>>()? }
            "text" => {
                let (size, c) = (f(2)? * self.u, color(a.get(3)?)?);
                let s = line.splitn(5, ' ').nth(4)?;
                let w = ink.width(s, size, true).ceil() + 4.0;
                let mut p = Pixmap::new(w as u32, ((size * 1.5) as u32).max(1))?;
                ink.text(&mut p.as_mut(), s, 2.0, size * 0.75, size, Color::from_rgba(c[0], c[1], c[2], 1.0)?, true);
                vec![Self::trim(Pc { p, x: 0.0, y: 400.0 })]
            }
            // a light that stands in one place, with the sky that's behind it: nothing see-through is left in
            // it, and what passes over it costs no more than the bare sky. x y, and how far down it's seen, and what else is behind it
            "stand" => {
                let mut q = self.from(a.get(2)?)?.pop()?;
                if let (Some(x), Some(y)) = (f(3), f(4)) { (q.x, q.y) = (x, y); }
                let sky = &self.sets.iter().find(|s| s.0 == "sky")?.1[0].p;
                let half = self.wide * self.u / 2.0;
                let (l, t) = ((half + q.x * self.u - q.p.width() as f32 / 2.0 + 0.5).floor() as i32, (q.y * self.u - q.p.height() as f32 / 2.0 + 0.5).floor() as i32);
                let low = f(5).map_or(sky.height() as i32, |v| (v * self.u) as i32).min(sky.height() as i32);
                let (x0, y0, x1, y1) = (l.max(0), t.max(0), (l + q.p.width() as i32).min(sky.width() as i32), (t + q.p.height() as i32).min(low));
                let mut o = Pixmap::new((x1 - x0).try_into().ok()?, (y1 - y0).try_into().ok()?)?;
                lay(&mut o, sky, -x0, -y0, 1.0);
                // (and another one that stands behind it)
                if let Some(b) = a.get(6) { let b = self.from(b)?.pop()?; lay(&mut o, &b.p, (half + b.x * self.u - b.p.width() as f32 / 2.0).round() as i32 - x0, (b.y * self.u - b.p.height() as f32 / 2.0).round() as i32 - y0, 1.0); }
                lay(&mut o, &q.p, l - x0, t - y0, 1.0);
                vec![Pc { p: o, x: ((x0 + x1) as f32 / 2.0 - half) / self.u, y: (y0 + y1) as f32 / 2.0 / self.u }]
            }
            "apart" => self.apart()?,
            "only" => {
                let keep: Vec<usize> = a.get(2)?.split(',').filter_map(|v| v.parse().ok()).collect();
                let s = std::str::from_utf8(self.l.svg).ok()?;
                let (mut out, mut rest, mut i) = (String::new(), s, 0);
                while let Some(b) = [rest.find("<path"), rest.find("<rect")].into_iter().flatten().min() { let e = b + rest[b..].find("/>")? + 2; out.push_str(&rest[..b]); if keep.contains(&i) { out.push_str(&rest[b..e]); } i += 1; rest = &rest[e..]; }
                out.push_str(rest);
                let q = self.logo(out.as_bytes())?;
                vec![self.crop(&q)]
            }
            "cut" => { let q = self.from(a.get(2)?)?.pop()?; let c: Vec<P2> = a[3..].iter().map(|v| two(v).map(at)).collect::<Option<_>>()?; let mut v = self.split(&q, 2, |x, y| { let (mut inn, mut j) = (false, c.len() - 1); for i in 0..c.len() { if (c[i].1 > y) != (c[j].1 > y) && x < (c[j].0 - c[i].0) * (y - c[i].1) / (c[j].1 - c[i].1) + c[i].0 { inn = !inn; } j = i; } !inn as usize }); v.truncate(1); v }
            "join" => {
                let v = self.from(a.get(2)?)?;
                let side = (SZ * 1.2 * self.u).ceil() as u32;
                let mut o = Pc { p: Pixmap::new(side, side)?, x: 0.0, y: TOP + SZ / 2.0 };
                // (so many whole pixels from the logo's own)
                let l = self.logo(self.l.svg)?;
                let off = |a: u32, b: u32| if a % 2 == b % 2 { 0.0 } else { 0.5 / self.u };
                (o.x, o.y) = (l.x + off(side, l.p.width()), l.y + off(side, l.p.height()));
                for i in a.get(3)?.split(',').filter_map(|v| v.parse::<usize>().ok()) { let q = v.get(i)?; let (x, y) = (((q.x - o.x) * self.u + (side as f32 - q.p.width() as f32) / 2.0).round(), ((q.y - o.y) * self.u + (side as f32 - q.p.height() as f32) / 2.0).round()); lay(&mut o.p, &q.p, x as i32, y as i32, 1.0); }
                vec![self.crop(&o)]
            }
            "turn" => { let v = self.from(a.get(2)?)?; let pick: Vec<usize> = match a.get(3) { Some(s) => s.split(',').filter_map(|v| v.parse().ok()).collect(), None => (0..v.len()).collect() }; pick.iter().map(|i| { let q = v.get(*i)?; let (w, h) = (q.p.width(), q.p.height()); let s = (w as f32).hypot(h as f32).ceil() as u32 + 2; let (sw, sh) = (s + (s + w) % 2, s + (s + h) % 2); let mut o = Pixmap::new(sw, sh)?; lay(&mut o, &q.p, ((sw - w) / 2) as i32, ((sh - h) / 2) as i32, 1.0); Some(Pc { p: o, ..*q }) }).collect::<Option<_>>()? }
            "tint" => { let (c, k) = (color(a.get(3)?)?, f(4)?); self.from(a.get(2)?)?.iter().map(|q| Pc { p: each(&q.p, |_, _, o, a| (mix3(o, c, k), a)), ..*q }).collect() }
            "band" => {
                let (q, c, way, slant) = (self.from(a.get(2)?)?.pop()?, n(3)?, *a.get(4)?, f(5).unwrap_or(0.0));
                let pos = move |x: f32, y: f32| match way { "up" => -y, "down" => y, _ => x + y * slant };
                let (w, h) = (q.p.width() as f32 / self.u / 2.0, q.p.height() as f32 / self.u / 2.0);
                let e = [pos(q.x - w, q.y - h), pos(q.x + w, q.y - h), pos(q.x - w, q.y + h), pos(q.x + w, q.y + h)];
                let (lo, hi) = (e.iter().copied().fold(f32::MAX, f32::min), e.iter().copied().fold(f32::MIN, f32::max));
                self.spans.push_str(&format!("LA[\"{name}\"] = {}; LB[\"{name}\"] = {};\n", neg(if way == "up" { -lo } else { lo }), neg(if way == "up" { -hi } else { hi })));
                self.split(&q, c, |x, y| ((pos(x, y) - lo) / (hi - lo) * c as f32).max(0.0) as usize)
            }
            "along" => {
                let q = self.from(a.get(2)?)?.pop()?;
                let names: Vec<&str> = name.split(',').collect();
                let counts: Vec<usize> = a.get(3)?.split(',').filter_map(|v| v.parse().ok()).collect();
                let tracks: Vec<Vec<(f32, f32, f32)>> = line.splitn(5, ' ').nth(4)?.split('|').map(|t| Some(track(&t.split_whitespace().map(|v| two(v).map(at)).collect::<Option<Vec<_>>>()?))).collect::<Option<_>>()?;
                if names.len() != counts.len() || names.len() != tracks.len() { return None; }
                let base: Vec<usize> = counts.iter().scan(0, |s, c| { let b = *s; *s += c; Some(b) }).collect();
                let flat: Vec<(f32, f32, usize)> = tracks.iter().enumerate().flat_map(|(t, v)| { let (b, c) = (base[t], counts[t]); v.iter().map(move |p| (p.0, p.1, b + ((p.2 * c as f32) as usize).min(c - 1))) }).collect();
                let mut v = self.split(&q, counts.iter().sum(), |x, y| { let mut best = (f32::MAX, 0); for p in &flat { let d = (p.0 - x) * (p.0 - x) + (p.1 - y) * (p.1 - y); if d < best.0 { best = (d, p.2); } } best.1 });
                for (t, nm) in names.iter().enumerate() {
                    // (and the way itself, for what runs along it: 41 places)
                    let tr = &tracks[t];
                    for i in 0..=40 { let g = i as f32 / 40.0; let j = tr.iter().position(|p| p.2 >= g).unwrap_or(tr.len() - 1).max(1); let (p, o) = (tr[j - 1], tr[j]); let k = cl((g - p.2) / (o.2 - p.2).max(1e-6)); self.know.push_str(&format!("WX[\"{nm}\"][{i}] = {}; WY[\"{nm}\"][{i}] = {};\n", neg(mix(p.0, o.0, k)), neg(mix(p.1, o.1, k)))); }
                    let part: Vec<Pc> = v.drain(..counts[t]).collect();
                    *self.set(nm) = part;
                }
                return Some(());
            }
            "fan" => { let (q, c, m, a0) = (self.from(a.get(2)?)?.pop()?, n(3)?, at(two(a.get(4)?)?), f(5)?); self.split(&q, c, |x, y| (((y - m.1).atan2(x - m.0) - a0).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * c as f32) as usize) }
            "round" => {
                let (q, c, m, waves) = (self.from(a.get(2)?)?.pop()?, n(3)?, at(two(a.get(4)?)?), f(5).unwrap_or(0.0));
                let far = |x: f32, y: f32| (x - m.0).hypot(y - m.1) / (1.0 + if waves > 0.0 { 0.2 * ((y - m.1).atan2(x - m.0) * waves).cos() } else { 0.0 });
                let w = q.p.width() as usize;
                let most = q.p.pixels().iter().enumerate().filter(|v| v.1.alpha() > 0).map(|(i, _)| { let (x, y) = self.place(&q, (i % w) as f32, (i / w) as f32); far(x, y) }).fold(1.0, f32::max);
                self.split(&q, c, |x, y| (far(x, y) / most * c as f32) as usize)
            }
            "shade" => {
                let (q, c) = (self.from(a.get(2)?)?.pop()?, n(3)?);
                let three = |i: usize| -> Option<[f32; 3]> { let v: Vec<f32> = a.get(i)?.split(',').filter_map(|v| v.parse().ok()).collect(); v.try_into().ok() };
                let (p, o) = (three(4)?, three(5)?);
                // (the last one is what stays in the light)
                self.split(&q, c + 1, |x, y| { let under = |k: f32| (x - mix(p[0], o[0], k)).hypot(y - mix(p[1], o[1], k)) < mix(p[2], o[2], k); if !under(1.0) { return c; } (0..c).rev().find(|i| !under(*i as f32 / c as f32)).unwrap_or(0) })
            }
            "turns" => { let (q, m, k, a0, a1, c) = (self.from(a.get(2)?)?.pop()?, at(two(a.get(3)?)?), f(4)?, f(5)?, f(6)?, n(7)?); (0..c).map(|i| self.moved(&q, m, Transform::from_scale(k, k).post_rotate(mix(a0, a1, i as f32 / (c.max(2) - 1) as f32).to_degrees()))).collect() }
            "fold" => {
                let (q, m, r, c) = (self.from(a.get(2)?)?.pop()?, at(two(a.get(3)?)?), f(4)?.to_degrees(), n(5)?);
                (0..c).map(|i| {
                    let e = i as f32 / (c - 1) as f32;
                    let k = ((1.0 - e) * std::f32::consts::PI * 0.98).cos();
                    let p = self.moved(&q, m, Transform::from_rotate(-r).post_scale(1.0, if k.abs() < 0.03 { 0.03f32.copysign(k) } else { k }).post_rotate(r));
                    let (c, s) = if k < 0.0 { (rgb(0x052633), 0.55) } else { ([0.87, 0.96, 1.0], (e * std::f32::consts::PI).sin() * (1.0 - e)) };
                    Pc { p: each(&p.p, |_, _, o, a| (mix3(o, c, s), a)), ..p }
                }).collect()
            }
            // the whole ring that some arcs are parts of
            "hoop" => {
                let v = self.from(a.get(2)?)?;
                let m = at((0.5, 0.5));
                // (as thick as most of them: their ends are cut round)
                let mut far = vec![0.0f32; 220];
                for i in a.get(3)?.split(',').filter_map(|v| v.parse::<usize>().ok()) { let q = v.get(i)?; let w = q.p.width() as usize; for (i, c) in q.p.pixels().iter().enumerate() { if c.alpha() > 200 { let (x, y) = self.place(q, (i % w) as f32 + 0.5, (i / w) as f32 + 0.5); let d = (x - m.0).hypot(y - m.1); far[(d as usize).min(219)] += 1.0 / d.max(1.0); } } }
                let most = far.iter().copied().fold(0.0, f32::max);
                let (lo, hi) = (far.iter().position(|v| *v > most * 0.45)? as f32, far.iter().rposition(|v| *v > most * 0.45)? as f32 + 1.0);
                let (c, u, s) = (rgb(self.l.color), self.u, SZ + 8.0);
                vec![Pc { p: paint(s * u, s * u, |x, y| { let d = (x / u - s / 2.0).hypot(y / u - s / 2.0); (c, cl((d - lo) * u + 0.5) * cl((hi - d) * u + 0.5)) }), x: m.0, y: m.1 }]
            }
            // the logo as a grid of places (for letters that become it), from the bottom up
            "cells" => {
                let c: usize = name.parse().ok()?;
                let q = self.logo(self.l.svg)?;
                let mut v: Vec<P2> = (0..c * c).filter_map(|i| { let (x, y) = (((i % c) as f32 + 0.5) / c as f32, ((i / c) as f32 + 0.5) / c as f32); (alpha(&q.p, (x * q.p.width() as f32) as i32, (y * q.p.height() as f32) as i32) > 0.5).then_some((x, y)) }).collect();
                v.sort_by(|a, b| (b.1 + rnd(b.0 * 99.0) * 0.12).total_cmp(&(a.1 + rnd(a.0 * 99.0) * 0.12)));
                for (i, p) in v.iter().enumerate() { let p = at(*p); self.know.push_str(&format!("GX[{i}] = {}; GY[{i}] = {};\n", neg(p.0), neg(p.1))); }
                self.know.push_str(&format!("GN = {};\n", v.len()));
                return Some(());
            }
            // mountains, snow on their tops: seed, foot, height, colour, how white
            "range" => {
                let (seed, base, high, col, snow) = (f(2)?, f(3)?, f(4)?, *a.get(5)?, f(6)?);
                let far = (self.wide / 2.0 / 147.0).ceil() as i32 + 1;
                let pt: Vec<P2> = (-far..=far).map(|i| { let g = (i + 40) as f32; (i as f32 * 147.0 + (rnd(seed + g) - 0.5) * 70.0, base - high * if i.rem_euclid(2) == 1 { 1.0 } else { 0.25 } * (0.6 + 0.5 * rnd(seed + g * 3.0))) }).collect();
                let line = |v: &[P2]| v.iter().map(|p| format!("{:.1},{:.1} ", p.0, p.1)).collect::<String>();
                let mut s = format!("<polygon fill=\"{col}\" points=\"{}{:.0},1300 -{:.0},1300\"/>", line(&pt), self.wide, self.wide);
                for w in pt.windows(3).filter(|w| w[1].1 < w[0].1 && w[1].1 < w[2].1) { let (a, m, b) = (w[0], w[1], w[2]); let l = |p: P2, q: P2, k: f32, j: f32| (mix(p.0, q.0, k), mix(p.1, q.1, j)); s.push_str(&format!("<polygon fill=\"#e9f3f8\" opacity=\"{snow}\" points=\"{}\"/>", line(&[m, l(m, b, 0.34, 0.34), l(m, b, 0.17, 0.29), (m.0 + 4.0, mix(m.1, b.1, 0.42)), l(m, a, 0.19, 0.27), l(m, a, 0.34, 0.34)]))); }
                let top = base - high * 1.12;
                let h = 1000.0 - top;
                let mut p = blank(self.wide, h)?;
                self.draw(&mut p, &s, top)?;
                // (from its foot down there's nothing but its colour: that part is a picture of its own, without
                // anything see-through)
                let cut = (((base - top) * self.u).ceil() as u32).clamp(1, p.height() - 1);
                let part = |y0: u32, y1: u32| { let mut o = Pixmap::new(p.width(), y1 - y0).unwrap(); lay(&mut o, &p, 0, -(y0 as i32), 1.0); Pc { p: o, x: 0.0, y: top + (y0 + y1) as f32 / 2.0 / self.u } };
                vec![part(0, cut), part(cut, p.height())]
            }
            // a wing of nine feathers; side: -1 or 1
            "wing" => {
                let side = f(2)?;
                let mut s = String::new();
                for i in 0..9 {
                    let i = i as f32;
                    let (a, long) = (-1.32 + i * 0.19, 640.0 - i * 44.0);
                    let (x0, y0) = (side * 130.0, 420.0 + i * 9.0);
                    let (x1, y1) = (x0 + side * (a * 0.62).cos() * long, y0 + a.sin() * long * 0.78);
                    let m = |k: f32, d: f32| format!("{:.1} {:.1}", mix(x0, x1, k), mix(y0, y1, k) + d);
                    s.push_str(&format!("<linearGradient id=\"g{i}\" gradientUnits=\"userSpaceOnUse\" x1=\"{x0}\" y1=\"{y0}\" x2=\"{x1:.1}\" y2=\"{y1:.1}\"><stop offset=\"0\" stop-color=\"#a468f5\" stop-opacity=\".05\"/><stop offset=\".55\" stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"#e6cdff\" stop-opacity=\".85\"/></linearGradient><path fill=\"url(#g{i})\" d=\"M{x0} {y0}Q{} {x1:.1} {y1:.1}Q{} {x0} {}\"/>", if i as i32 % 2 == 1 { "#a468f5\" stop-opacity=\".58" } else { "#5fcdff\" stop-opacity=\".42" }, m(0.55, -46.0), m(0.6, -8.0), y0 + 16.0));
                }
                let mut p = blank(1600.0, 620.0)?;
                self.draw(&mut p, &s, -60.0)?;
                vec![self.crop(&Pc { p, x: 0.0, y: 250.0 })]
            }
            _ => return None,
        };
        self.set(name).extend(new);
        Some(())
    }
}
/// (a minus is a sum in Plymouth's language)
fn neg(v: f32) -> String { if v < 0.0 { format!("0 - {}", num(-v)) } else { num(v) } }

/// everything a logo's own animation needs: pictures and what the script has to know
pub(super) fn make(k: &mut Kit, l: &Logo, u: f32, ink: &mut dyn Ink) -> Option<()> {
    let recipe = OWN.iter().find(|o| o.0 == l.id)?.1;
    let mut o = Own { l, u, wide: k.w as f32 / u, sets: Vec::new(), know: "FILL = 1;\n".into(), spans: String::new() };
    let whole = o.logo(l.svg)?;
    let trimmed = o.crop(&whole);
    let pad = (90.0 * u) as usize;
    o.sets.push(("white".into(), vec![Pc { p: each(&trimmed.p, |_, _, _, a| ([1.0; 3], a)), ..trimmed }]));
    // (fainter where it's all round it: the gaps in a logo stay gaps)
    let mark = Mark { w: trimmed.p.width() as f32, h: trimmed.p.height() as f32, col: trimmed.p.clone(), white: trimmed.p.clone(), color: rgb(l.color) };
    o.sets.push(("halo".into(), vec![Pc { p: each(&mark.halo(pad), |_, _, c, a| (c, a * (1.15 - 0.6 * a))), x: trimmed.x, y: trimmed.y }]));
    o.sets.push(("all".into(), vec![trimmed]));
    // (behind the box for a disk's password: what's asked reads on ice and on snowy mountains too)
    o.sets.push(("pw".into(), vec![Pc { p: paint(1240.0 * u, 300.0 * u, |x, y| ([0.0; 3], 0.52 * falls((x / u / 620.0 - 1.0).hypot(y / u / 150.0 - 1.0)))), x: 0.0, y: 796.0 }]));
    let lines: Vec<&str> = recipe.lines().filter_map(|l| l.strip_prefix("#:")).map(str::trim).collect();
    let mut i = 0;
    while i < lines.len() {
        let from = i;
        i += 1;
        while i < lines.len() && lines[i].starts_with(['+', '<']) { i += 1; }
        if o.step(lines[from], &lines[from + 1..i].join("\n"), ink).is_none() { eprintln!("boot animation of {}: {:?} doesn't work", l.id, lines[from]); return None; }
    }
    k.know.push_str(&o.know);
    k.know.push_str(&o.spans);
    for (n, v) in o.sets {
        if n.starts_with('_') { continue; }
        k.know.push_str(&format!("LN[\"{n}\"] = {};\n", v.len()));
        for (i, mut q) in v.into_iter().enumerate() {
            // (its corner on a whole pixel, decided here: at half a pixel the script's own rounding
            // would send pieces of one line to different sides)
            let (pw, ph) = (q.p.width() as f64 / 2.0, q.p.height() as f64 / 2.0);
            let whole = |v: f32, half: f64, mid: f64| (((mid + v as f64 * u as f64 - half + 0.487).floor() + half - mid) / u as f64) as f32;
            (q.x, q.y) = (whole(q.x, pw, k.w as f64 / 2.0), whole(q.y, ph, 0.0));
            k.know.push_str(&format!("LX[\"{n}\"][{i}] = {}; LY[\"{n}\"][{i}] = {};\n", neg(q.x), neg(q.y))); k.pic(&format!("o_{n}{i}"), q.p); }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_logo_has_an_animation_of_its_own() {
        for l in LOGOS { assert!(l.id == "modos" || OWN.iter().any(|o| o.0 == l.id), "{}", l.id); assert!(script(l).contains("fun Draw()"), "{}", l.id); assert!(!script(l).contains("#:"), "{}", l.id); }
        assert_eq!(OWN.len() + 1, LOGOS.len());
    }
}
