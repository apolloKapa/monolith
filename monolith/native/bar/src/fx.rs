//! A style's own way of drawing menus in and taking them out (the shell's ui/CyberFx.qml and its
//! ui/shaders/fx_<kind>.frag, styles.js `fx`): where a style has one, menus skip the usual fade and
//! zoom and the effect draws them, on its own timing. Worked out here on the finished picture of
//! the menu (draw::Still), a frame at a time.
//!
//! Fjord: frost. Coming in, the menu clears out of a crust of ice: crystals melt back from the
//! middle outwards, glinting at their edge; going, it frosts over and fades.

use std::cell::RefCell;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Fjord, Paper, Terminal, Liquid, Industrial, Luxe, Concrete, Cyber, Doodle, Fluid, Christmas, Aero, Manga }

/// the style's effect, when it has one drawn here and animations are on
pub fn kind() -> Option<Kind> {
    // (Reduce motion: a plain fade instead of the style's moving effect)
    if !crate::draw::animations_on() || crate::draw::reduced_motion() { return None; }
    match crate::draw::look().fx { "fjord" => Some(Kind::Fjord), "paper" => Some(Kind::Paper), "terminal" => Some(Kind::Terminal), "liquid" => Some(Kind::Liquid),
        "industrial" => Some(Kind::Industrial), "luxe" => Some(Kind::Luxe), "concrete" => Some(Kind::Concrete), "cyber" => Some(Kind::Cyber), "doodle" => Some(Kind::Doodle),
        "fluid" => Some(Kind::Fluid), "christmas" => Some(Kind::Christmas), "aero" => Some(Kind::Aero), "manga" => Some(Kind::Manga), _ => None }
}

/// when the blur behind a menu comes on as it arrives (how far along), and until when it stays as
/// it goes, as the shell timed each effect: the ones that cover the whole card from their first
/// frame have it from the start, the ones that bring it in a piece at a time wait
pub fn blur_moments(k: Kind) -> (f32, f32) {
    match k { Kind::Cyber => (0.7, 0.75), Kind::Fjord => (0.16, 0.25), Kind::Industrial => (0.1, 0.3), Kind::Doodle => (0.15, 0.5), Kind::Liquid => (0.45, 0.55),
        Kind::Paper => (0.5, 0.55), Kind::Terminal => (0.55, 0.7), Kind::Concrete => (0.55, 0.6), Kind::Luxe => (0.5, 0.55),
        Kind::Fluid => (0.45, 0.9), Kind::Christmas => (0.55, 0.45), Kind::Aero => (0.55, 0.5), Kind::Manga => (0.55, 0.5) }
}

/// the colours an effect draws with (canvas order, 0..1): the panels' own, the accent; and how
/// solid panels are (Theme.see)
#[derive(Clone, Copy)]
pub struct Colors { pub panel: [f32; 3], pub accent: [f32; 3], pub text: [f32; 3], pub danger: [f32; 3], pub see: f32 }

thread_local! {
    static COLORS: RefCell<Colors> = const { RefCell::new(Colors { panel: [0.1, 0.1, 0.1], accent: [0.6, 0.7, 0.9], text: [0.9, 0.9, 0.9], danger: [0.3, 0.3, 1.0], see: 1.0 }) };
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
}

pub fn set_colors(c: Colors) { COLORS.with(|x| *x.borrow_mut() = c); }

/// what's worked out once for a menu's picture: it frosted over whole, and the frost's pattern
struct Cache { key: (usize, usize, usize, u64), frosted: Vec<u8>, n: Vec<u8>, hw: usize, hh: usize }

pub fn colors() -> Colors { COLORS.with(|c| *c.borrow()) }

pub fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// a quick hash to 0..1 (the shader's sin hash: any even noise does)
/// `f` for each row of a picture (its number, its bytes): a big menu's on up to four cores at once
pub fn rows(dst: &mut [u8], row: usize, h: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let dst = &mut dst[..h * row];
    let n = if dst.len() < 1_600_000 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) };
    if n < 2 { for (y, d) in dst.chunks_exact_mut(row).enumerate() { f(y, d); } return; }
    let each = h.div_ceil(n);
    std::thread::scope(|s| {
        let mut parts = dst.chunks_mut(each * row).enumerate();
        let mine = parts.next();
        let f = &f;
        for (i, part) in parts { s.spawn(move || for (y, d) in part.chunks_exact_mut(row).enumerate() { f(i * each + y, d); }); }
        if let Some((_, part)) = mine { for (y, d) in part.chunks_exact_mut(row).enumerate() { f(y, d); } }
    });
}
pub fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85EB_CA6B) ^ (y as u32).wrapping_mul(0xC2B2_AE35) ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15; h = h.wrapping_mul(0x2C1B_3C6D); h ^= h >> 12; h = h.wrapping_mul(0x297A_2D39); h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}
pub fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (ix, iy) = (ix as i32, iy as i32);
    let (a, b, c, d) = (hash(ix, iy, seed), hash(ix + 1, iy, seed), hash(ix, iy + 1, seed), hash(ix + 1, iy + 1, seed));
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

/// a box blur both ways, twice (a soft, wide blur), on a premultiplied picture `w` × `h`
fn blur(px: &mut [u8], w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || r == 0 { return; }
    let mut tmp = vec![0u8; px.len()];
    for _ in 0..2 {
        // across
        for y in 0..h {
            let row = &px[y * w * 4..(y + 1) * w * 4];
            let out = &mut tmp[y * w * 4..(y + 1) * w * 4];
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for x in 0..r.min(w) { for c in 0..4 { sum[c] += row[x * 4 + c] as u32; } n += 1; }
            for x in 0..w {
                if x + r < w { for c in 0..4 { sum[c] += row[(x + r) * 4 + c] as u32; } n += 1; }
                if x > r { for c in 0..4 { sum[c] -= row[(x - r - 1) * 4 + c] as u32; } n -= 1; }
                let inv = 65536 / n.max(1);
                for c in 0..4 { out[x * 4 + c] = ((sum[c] * inv) >> 16) as u8; }
            }
        }
        // down
        let mut sum = vec![0u32; w * 4];
        let mut n = 0u32;
        for y in 0..r.min(h) { for (a, b) in sum.iter_mut().zip(&tmp[y * w * 4..(y + 1) * w * 4]) { *a += *b as u32; } n += 1; }
        for y in 0..h {
            if y + r < h { for (a, b) in sum.iter_mut().zip(&tmp[(y + r) * w * 4..(y + r + 1) * w * 4]) { *a += *b as u32; } n += 1; }
            if y > r { for (a, b) in sum.iter_mut().zip(&tmp[(y - r - 1) * w * 4..(y - r) * w * 4]) { *a -= *b as u32; } n -= 1; }
            let inv = 65536 / n.max(1);
            for (o, a) in px[y * w * 4..(y + 1) * w * 4].iter_mut().zip(&sum) { *o = ((*a * inv) >> 16) as u8; }
        }
    }
}

/// a picture `ch` bytes a pixel, `w` × `h`, made twice as big (to `ow` × `oh`), smoothly
fn twice(src: &[u8], w: usize, h: usize, ch: usize, ow: usize, oh: usize) -> Vec<u8> {
    let mut out = vec![0u8; ow * oh * ch];
    if w == 0 || h == 0 { return out; }
    // (each new pixel between the old ones: a quarter and three quarters of its neighbours)
    let at = |i: usize, n: usize| -> (usize, usize, u32) {
        let f = ((i as f32 + 0.5) / 2.0 - 0.5).max(0.0);
        let i0 = (f as usize).min(n - 1);
        (i0, (i0 + 1).min(n - 1), ((f - f.floor()) * 256.0) as u32)
    };
    let xs: Vec<(usize, usize, u32)> = (0..ow).map(|x| at(x, w)).collect();
    for y in 0..oh {
        let (y0, y1, ky) = at(y, h);
        let (r0, r1) = (&src[y0 * w * ch..(y0 + 1) * w * ch], &src[y1 * w * ch..(y1 + 1) * w * ch]);
        let o = &mut out[y * ow * ch..(y + 1) * ow * ch];
        for (x, &(x0, x1, kx)) in xs.iter().enumerate() {
            for c in 0..ch {
                let t = r0[x0 * ch + c] as u32 * (256 - kx) + r0[x1 * ch + c] as u32 * kx;
                let u = r1[x0 * ch + c] as u32 * (256 - kx) + r1[x1 * ch + c] as u32 * kx;
                o[x * ch + c] = ((t * (256 - ky) + u * ky) >> 16) as u8;
            }
        }
    }
    out
}

fn build_fjord(src: &[u8], w: usize, h: usize, s: f32, seed: u32) -> Cache {
    let _prof = crate::prof::Span::new("fx_build");
    let col = COLORS.with(|c| *c.borrow());
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let (qw, qh) = (hw.div_ceil(2), hh.div_ceil(2));
    // the picture at a quarter of its size, blurred wide: what's under the ice
    let mut soft = vec![0u8; qw * qh * 4];
    for y in 0..qh {
        for x in 0..qw {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for (dx, dy) in [(0, 0), (2, 0), (0, 2), (2, 2)] {
                let (sx, sy) = (x * 4 + dx, y * 4 + dy);
                if sx < w && sy < h { let i = (sy * w + sx) * 4; for c in 0..4 { sum[c] += src[i + c] as u32; } n += 1; }
            }
            let o = (y * qw + x) * 4;
            for c in 0..4 { soft[o + c] = (sum[c] / n.max(1)) as u8; }
        }
    }
    blur(&mut soft, qw, qh, ((3.3 * s).round() as usize).max(1));
    // the frost's pattern: mostly from the middle out, fine crystals over broad drifts roughening its edge
    let mut nq = vec![0u8; qw * qh];
    for y in 0..qh {
        for x in 0..qw {
            let (px, py) = ((x * 4) as f32 / s, (y * 4) as f32 / s);
            let (u, v) = ((x as f32 + 0.5) / qw as f32 - 0.5, (y as f32 + 0.5) / qh as f32 - 0.5);
            let val = (u * u + v * v).sqrt() * 1.1 + vnoise(px / 15.0, py / 15.0, seed) * 0.1 + vnoise(px / 40.0, py / 40.0, seed ^ 0x9E37) * 0.16;
            nq[y * qw + x] = (val * 220.0).clamp(0.0, 255.0) as u8;
        }
    }
    let n = twice(&nq, qw, qh, 1, hw, hh);
    // the ice: one even sheet as solid as the panel is, what's under it only tinting it
    let bb = col.see.clamp(0.05, 1.0);
    let ice = [0, 1, 2].map(|c| { let p = col.panel[c] + (1.0 - col.panel[c]) * 0.62; p + (col.accent[c] - p) * 0.15 });
    let ice_k = 0.6 * bb.powi(3);
    let sheet = bb * 0.92;
    for px in soft.chunks_exact_mut(4) {
        let sa = px[3] as f32 / 255.0;
        for c in 0..3 {
            let under = if sa > 0.001 { (px[c] as f32 / 255.0 / sa).min(1.0) } else { 0.0 };
            px[c] = ((under + (ice[c] - under) * ice_k) * sheet * 255.0).clamp(0.0, 255.0) as u8;
        }
        px[3] = (sheet * 255.0) as u8;
    }
    let ice = twice(&soft, qw, qh, 4, hw, hh);
    // the menu frosted over whole: the sheet inside the panel's own shape (where it's about as
    // solid as a panel is; its shadow and what's outside stay as they are)
    let own: Vec<u32> = (0..256).map(|a| (smooth(0.5 * bb, 0.85 * bb, a as f32 / 255.0) * 256.0) as u32).collect();
    let mut frosted = vec![0u8; w * h * 4];
    for y in 0..h {
        let ir = &ice[(y / 2).min(hh - 1) * hw * 4..];
        let (sr, fr) = (&src[y * w * 4..(y + 1) * w * 4], &mut frosted[y * w * 4..(y + 1) * w * 4]);
        for (x, (o, i)) in fr.chunks_exact_mut(4).zip(sr.chunks_exact(4)).enumerate() {
            let k = own[i[3] as usize];
            if k == 0 { o.copy_from_slice(i); continue; }
            let j = (x / 2).min(hw - 1) * 4;
            if k >= 256 { o.copy_from_slice(&ir[j..j + 4]); continue; }
            for c in 0..4 { o[c] = ((i[c] as u32 * (256 - k) + ir[j + c] as u32 * k) >> 8) as u8; }
        }
    }
    Cache { key: (src.as_ptr() as usize, src.len(), w, 0), frosted, n, hw, hh }
}

/// the menu's picture `src` drawn `p` of its way (0..1 by the clock) into `dst`, coming or `going`
pub fn apply(kind: Kind, src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    if src.len() < w * h * 4 || dst.len() < w * h * 4 || w == 0 || h == 0 { return; }
    match kind {
        Kind::Fjord => {}
        Kind::Paper => return paper(src, dst, w, h, p.clamp(0.0, 1.0), going),
        Kind::Terminal => return terminal(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Liquid => return liquid(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Industrial => return crate::fx2::industrial(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Luxe => return crate::fx2::luxe(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Concrete => return crate::fx2::concrete(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Cyber => return crate::fx2::cyber(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Doodle => return crate::fx2::doodle(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Fluid => return fluid(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Christmas => return present(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Aero => return crate::fx2::aero(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
        Kind::Manga => return crate::manga::print(src, dst, w, h, p.clamp(0.0, 1.0), going, s),
    }
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        // (a new picture: its frost made once; a fresh pattern each time)
        let sum: u64 = src.iter().step_by(4099).fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(*b as u64));
        let key = (src.as_ptr() as usize, src.len(), w, sum);
        if cache.as_ref().is_none_or(|c| c.key != key) {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7);
            let mut c = build_fjord(src, w, h, s, seed);
            c.key = key;
            *cache = Some(c);
        }
        let Some(c) = cache.as_ref() else { return };
        let p = p.clamp(0.0, 1.0);
        let f = (if going { 1.0 - p } else { p }) * 1.25 - 0.08;
        // (fading in over the first part as the card grows in; fading away at the end)
        let fade = if going { 1.0 - smooth(0.72, 1.0, p) } else { smooth(0.0, 0.25, p) };
        // for each value of the pattern: how much of the menu itself shows there, how much of it
        // frosted, and the shine at the thawing edge
        let mut lut = [(0u32, 0u32, 0u32); 256];
        for (q, l) in lut.iter_mut().enumerate() {
            let n = q as f32 / 220.0;
            let clear = 1.0 - smooth(f - 0.14, f, n);
            let edge = smooth(f - 0.16, f - 0.07, n) * (1.0 - smooth(f - 0.05, f + 0.01, n));
            let kc = (clear * fade * 256.0).round() as u32;
            *l = (kc, ((fade * 256.0).round() as u32).saturating_sub(kc), (0.22 * edge * fade * 256.0) as u32);
        }
        // a whole pixel times k/256 (its four bytes two by two in one multiply)
        let mul = |v: u32, k: u32| -> u32 { (((v & 0x00ff_00ff) * k >> 8) & 0x00ff_00ff) | ((((v >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00) };
        let px = |b: &[u8], i: usize| u32::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        // (a card a little smaller at first, growing to its size over the first two fifths)
        // (not a very big one: every pixel of it moved cost more than a frame has at 240 Hz)
        let z = if going || w * h > 800_000 { 1.0 } else { let k = (p / 0.4).min(1.0); 0.94 + 0.06 * (1.0 - (1.0 - k).powi(3)) };
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let cols: Vec<i32> = if z >= 0.9999 { Vec::new() } else { (0..w).map(|x| { let fx = cx + (x as f32 + 0.5 - cx) / z; if fx < 0.0 || fx >= w as f32 { -1 } else { fx as i32 } }).collect() };
        for y in 0..h {
            let d = &mut dst[y * w * 4..(y + 1) * w * 4];
            let fy = cy + (y as f32 + 0.5 - cy) / z;
            if fy < 0.0 || fy >= h as f32 { d.fill(0); continue; }
            let sy = fy as usize;
            let (sr, fr) = (&src[sy * w * 4..(sy + 1) * w * 4], &c.frosted[sy * w * 4..(sy + 1) * w * 4]);
            let nr = &c.n[(sy / 2).min(c.hh - 1) * c.hw..];
            // one pixel: the menu as it is and frosted, each its share, and the shine
            let one = |sx: usize, l: (u32, u32, u32)| -> u32 {
                let (kc, kf, ks) = l;
                let i = sx * 4;
                let v = if kf == 0 { mul(px(sr, i), kc) } else if kc == 0 { mul(px(fr, i), kf) } else { mul(px(sr, i), kc).wrapping_add(mul(px(fr, i), kf)) };
                if ks == 0 { return v; }
                let shine = ks * sr[i + 3] as u32 >> 8;
                let mut o = v.to_ne_bytes();
                for ch in o.iter_mut().take(3) { *ch = (*ch as u32 + shine).min(255) as u8; }
                u32::from_ne_bytes(o)
            };
            if !cols.is_empty() {
                for (x, &v) in cols.iter().enumerate() {
                    if v < 0 { d[x * 4..x * 4 + 4].fill(0); continue; }
                    let sx = v as usize;
                    d[x * 4..x * 4 + 4].copy_from_slice(&one(sx, lut[nr[(sx / 2).min(c.hw - 1)] as usize]).to_ne_bytes());
                }
                continue;
            }
            // (at its own size: stretches that are all the menu, or all frost, go a row at a time)
            let mut e = 0;
            while e < c.hw && e * 2 < w {
                let l = lut[nr[e] as usize];
                let plain = l.2 == 0 && (l.1 == 0 || l.0 == 0);
                let mut end = e + 1;
                if plain { while end < c.hw && lut[nr[end] as usize] == l { end += 1; } }
                let (a, b) = (e * 2 * 4, (end * 2).min(w) * 4);
                if plain {
                    let (from, k) = if l.1 == 0 { (sr, l.0) } else { (fr, l.1) };
                    if k >= 256 { d[a..b].copy_from_slice(&from[a..b]); }
                    else if k == 0 { d[a..b].fill(0); }
                    else { for (o, i) in d[a..b].chunks_exact_mut(4).zip(from[a..b].chunks_exact(4)) { o.copy_from_slice(&mul(u32::from_ne_bytes([i[0], i[1], i[2], i[3]]), k).to_ne_bytes()); } }
                } else {
                    for sx in e * 2..(end * 2).min(w) { d[sx * 4..sx * 4 + 4].copy_from_slice(&one(sx, l).to_ne_bytes()); }
                }
                e = end;
            }
        }
    });
}

/// the picture's frost let go (the menu's gone)
pub fn forget() { CACHE.with(|c| *c.borrow_mut() = None); }

/// how long a style's effect takes to bring a menu in and take it out (ms), as Theme.menuInMs and
/// menuGoMs worked it out: the style's own lengths, never under 60 % of the animation speed, over
/// the effect's speed and the menu speeds; at least 130 and 100
pub fn timing(v: &serde_json::Value) -> Option<(f32, f32)> {
    kind()?;
    let l = crate::draw::look();
    let t = &v["theme"];
    let scale = (1.0 / t["animSpeed"].as_f64().unwrap_or(1.0).max(0.2) as f32).max(0.6);
    let fx_speed = t["fxSpeed"].as_f64().unwrap_or(1.0).clamp(0.25, 3.0) as f32;
    let (i, o) = (t["menuInSpeed"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0) as f32, t["menuOutSpeed"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0) as f32);
    Some((((l.fx_in * scale / fx_speed).round() / i).round().max(130.0), ((l.fx_out * scale / fx_speed).round() / o).round().max(100.0)))
}

/// a whole pixel times k/256 (its four bytes two by two in one multiply)
#[inline]
pub fn mul(v: u32, k: u32) -> u32 { (((v & 0x00ff_00ff) * k >> 8) & 0x00ff_00ff) | ((((v >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00) }
/// a row copied at k/256 of itself
pub fn row_mul(d: &mut [u8], s: &[u8], k: u32) {
    if k >= 256 { d.copy_from_slice(s); return; }
    if k == 0 { d.fill(0); return; }
    for (o, i) in d.chunks_exact_mut(4).zip(s.chunks_exact(4)) { o.copy_from_slice(&mul(u32::from_ne_bytes([i[0], i[1], i[2], i[3]]), k).to_ne_bytes()); }
}

/// Paper (fx_paper.frag): it unfolds downwards, the part not open yet folded under a crease and
/// turned away from the light; going, it folds back up and fades at the end
fn paper(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool) {
    let hf = h as f32;
    let e = if going { 1.0 - p * p * (3.0 - 2.0 * p) } else { 1.0 - (1.0 - p).powi(3) };
    let open = e * hf;
    let flap = (1.0 - e) * hf * 0.32;
    let fade = if going { 1.0 - smooth(0.85, 1.0, p) } else { 1.0 };
    let row = w * 4;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let yf = y as f32 + 0.5;
        // (the crease: a fine dark line, gone once it's flat)
        let crease = 1.0 - 0.35 * (1.0 - smooth(0.0, 2.0, (yf - open).abs())) * (1.0 - e);
        if yf <= open { row_mul(d, &src[y * row..(y + 1) * row], (crease * fade * 256.0) as u32); }
        else if yf <= open + flap {
            let k = (yf - open) / flap.max(0.001);
            let sy = ((open + k * (hf - open)) as usize).min(h - 1);
            let light = (0.55 + 0.4 * e + 0.15 * k).min(1.0) * crease;
            // (darker, as solid as it was: its colours alone)
            let (kc, ka) = ((light * fade * 256.0) as u32, (fade * 256.0) as u32);
            for (o, i) in d.chunks_exact_mut(4).zip(src[sy * row..(sy + 1) * row].chunks_exact(4)) {
                o[0] = (i[0] as u32 * kc >> 8) as u8; o[1] = (i[1] as u32 * kc >> 8) as u8; o[2] = (i[2] as u32 * kc >> 8) as u8; o[3] = (i[3] as u32 * ka >> 8) as u8;
            }
        } else { d.fill(0); }
    }
}

/// Terminal (fx_terminal.frag): typed in line by line behind a block cursor, faintly tinted and
/// scanlined until it settles; going, it collapses like an old CRT: squashed to a bright line,
/// then to a dot, then dark
fn terminal(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = COLORS.with(|c| *c.borrow());
    let ink = col.accent;
    let row = w * 4;
    if !going {
        let row_h = 16.0 * s;
        let rows = (h as f32 / row_h).ceil();
        let rp = p * (rows + 3.0);
        let settle = 1.0 - p;
        let tint = (0.3 * settle * 256.0) as u32;
        let ink8 = [0, 1, 2].map(|c| (ink[c] * 255.0) as u32);
        for y in 0..h {
            let d = &mut dst[y * row..(y + 1) * row];
            let r = (y as f32 / row_h).floor();
            if r > rp { d.fill(0); continue; }
            let k = (rp - r).clamp(0.0, 1.0);
            let end = ((k * w as f32) as usize).min(w);
            // (scanlines: every third line a little darker until it settles)
            let line = if (y as f32 / s / 3.0).fract() >= 0.5 { 1.0 - 0.18 * settle } else { 1.0 };
            let (keep, lk) = (256 - tint, (line * 256.0) as u32);
            let sr = &src[y * row..(y + 1) * row];
            for x in 0..end {
                let i = x * 4;
                let a = sr[i + 3] as u32;
                for c in 0..3 { d[i + c] = (((sr[i + c] as u32 * keep + (ink8[c] * a >> 8) * tint) >> 8) * lk >> 8) as u8; }
                d[i + 3] = a as u8;
            }
            d[end * 4..].fill(0);
            // the cursor at the typing head, on the line being typed
            if r == rp.floor() && k < 1.0 {
                for x in end..(end + (9.0 * s) as usize).min(w) {
                    if sr[x * 4 + 3] > 0 { let i = x * 4; for c in 0..3 { d[i + c] = (ink8[c] * 230 >> 8) as u8; } d[i + 3] = 230; }
                }
            }
        }
        return;
    }
    let sy = 1.0 + (0.006 - 1.0) * smooth(0.0, 0.55, p);
    let sx = (1.0 - smooth(0.55, 0.92, p)).max(0.002);
    let glow = smooth(0.1, 0.55, p) * 0.8;
    let fade = 1.0 - smooth(0.88, 1.0, p);
    // (brightening to the phosphor's white)
    let white = [0, 1, 2].map(|c| ((1.0 + (ink[c] - 1.0) * 0.35) * 255.0) as u32);
    let (gk, keep, fk) = ((glow * 256.0) as u32, ((1.0 - glow) * 256.0) as u32, (fade * 256.0) as u32);
    let cols: Vec<i32> = (0..w).map(|x| { let q = ((x as f32 + 0.5) / w as f32 - 0.5) / sx + 0.5; if !(0.0..1.0).contains(&q) { -1 } else { (q * w as f32) as i32 } }).collect();
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let q = ((y as f32 + 0.5) / h as f32 - 0.5) / sy + 0.5;
        if !(0.0..1.0).contains(&q) { d.fill(0); continue; }
        let sr = &src[(q * h as f32) as usize * row..];
        for (x, &cx) in cols.iter().enumerate() {
            let o = &mut d[x * 4..x * 4 + 4];
            if cx < 0 { o.fill(0); continue; }
            let i = cx as usize * 4;
            let a = sr[i + 3] as u32;
            for c in 0..3 { o[c] = (((sr[i + c] as u32 * keep + (white[c] * a >> 8) * gk) >> 8) * fk >> 8) as u8; }
            o[3] = (a * fk >> 8) as u8;
        }
    }
}

/// Liquid glass (fx_liquid.frag): a ripple. It spreads out from the middle, the menu bending at
/// the ring as it passes with a pale glint on it; going, the ring closes back in
fn liquid(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = COLORS.with(|c| *c.borrow());
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let max_r = (cx * cx + cy * cy).sqrt() + 24.0 * s;
    let e = if going { 1.0 - p * p } else { 1.0 - (1.0 - p).powi(3) };
    let r = e * max_r;
    let band = 42.0 * s;
    let strength = if going { p } else { 1.0 - p };
    let fade = if going { 1.0 - smooth(0.9, 1.0, p) } else { 1.0 };
    let fk = (fade * 256.0) as u32;
    let glint = [0, 1, 2].map(|c| (1.0 + (col.accent[c] - 1.0) * 0.35) * 0.18 * 255.0);
    let row = w * 4;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let vy = y as f32 + 0.5 - cy;
        // (inside the ring's inner edge the menu is as it is: that stretch is copied whole)
        let inner = r - band;
        let half = if inner > vy.abs() { (inner * inner - vy * vy).sqrt() } else { 0.0 };
        let (x0, x1) = (((cx - half).ceil().max(0.0) as usize).min(w), ((cx + half).floor().max(0.0) as usize).min(w));
        let plain = half > 0.0 && x1 > x0;
        for x in 0..w {
            if plain && x == x0 { row_mul(&mut d[x0 * 4..x1 * 4], &src[y * row + x0 * 4..y * row + x1 * 4], fk); }
            if plain && x >= x0 && x < x1 { continue; }
            let vx = x as f32 + 0.5 - cx;
            let dist = (vx * vx + vy * vy).sqrt();
            let o = &mut d[x * 4..x * 4 + 4];
            if dist > r + 2.0 * s { o.fill(0); continue; }
            let t = (dist - r) / band;
            let ring = (1.0 - smooth(0.0, 1.0, t.abs())) * strength;
            let bend = (t * std::f32::consts::PI).sin() * 14.0 * s * ring;
            let (sx, sy) = if dist > 0.5 { (x as f32 + 0.5 - vx / dist * bend, y as f32 + 0.5 - vy / dist * bend) } else { (x as f32, y as f32) };
            if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 { o.fill(0); continue; }
            let i = sy as usize * row + sx as usize * 4;
            let edge = (1.0 - smooth(r - 8.0 * s, r + 2.0 * s, dist)) * fade;
            let a = src[i + 3] as f32 * edge;
            let shine = ring * (1.0 - t.abs()).max(0.0) * a / 255.0;
            for c in 0..3 { o[c] = (src[i + c] as f32 * edge + glint[c] * shine).min(255.0) as u8; }
            o[3] = a as u8;
        }
    }
}

/// Fluid's liquid surface in a menu `w` × `h` (logical px) at `p` of its way, coming or `going`:
/// for each of `cols` columns across it, from how far down the menu is there whole (where the
/// blur behind it can be: a blur can only be on or off, so it rises and drains with the liquid
/// instead of going all at once while most of the menu is still there)
pub fn fluid_edges(w: f32, h: f32, p: f32, going: bool, cols: usize) -> Vec<f32> {
    let p = p.clamp(0.0, 1.0);
    let full = if going { (1.0 - p).powf(2.2) } else { 1.0 - (1.0 - p).powi(4) };
    let calm = if going { p } else { 1.0 - p };
    let amp = 5.0 + 26.0 * calm;
    let tall = 12.0 * 1.4;
    let level = h + amp + tall - full * (h + 2.0 * amp + 2.0 * tall);
    let ph = p * 9.0;
    let tau = std::f32::consts::TAU;
    let across = w / 300.0;
    (0..cols).map(|k| {
        let u = (k as f32 + 0.5) / cols as f32;
        level + amp * (0.6 * (tau * across * u + ph).sin() + 0.4 * (tau * across * 1.7 * u - ph * 1.3 + 1.0).sin()) + tall * 0.5
    }).collect()
}

/// Fluid: the menu fills up like liquid poured into its shape: the level rises from its bottom
/// to its top, the surface waving (high at first, calming as it settles) with a rim of the
/// accent along it; going, it drains away downwards. It moves from the first frame and most of
/// the way in the first third of its time, so a menu is there as soon as it's asked for.
/// Worked out a column at a time (where the surface is in it), so a frame is a copy of what's
/// under the surface, nothing over it and a narrow band blended between
fn fluid(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = COLORS.with(|c| *c.borrow());
    let hf = h as f32;
    // (how full: quick at first then easing to the brim; going, it drops away at once and eases out)
    let full = if going { (1.0 - p).powf(2.2) } else { 1.0 - (1.0 - p).powi(4) };
    let calm = if going { p } else { 1.0 - p };
    let amp = (5.0 + 26.0 * calm) * s;
    let soft = 12.0 * s;
    let tall = soft * 1.4;
    // (the level: from under the bottom to over the top, the waves' height past both)
    let level = hf + amp + tall - full * (hf + 2.0 * amp + 2.0 * tall);
    let ph = p * 9.0;
    let fade = if going { 1.0 - smooth(0.8, 1.0, p) } else { 1.0 };
    let fk = (fade * 256.0) as u32;
    let rim = [0, 1, 2].map(|c| ((col.accent[c] * 0.75 + 0.25) * 255.0) as u32);
    // each column: where the surface is in it, from where down it's the menu whole, to where up nothing
    let tau = std::f32::consts::TAU;
    let across = w as f32 / (300.0 * s);
    let mut edge_y = vec![0f32; w];
    let mut plain_from = vec![0i32; w];
    let mut zero_to = vec![0i32; w];
    let (mut all_plain, mut all_zero) = (i32::MIN, i32::MAX);
    for x in 0..w {
        let u = (x as f32 + 0.5) / w as f32;
        let ey = level + amp * (0.6 * (tau * across * u + ph).sin() + 0.4 * (tau * across * 1.7 * u - ph * 1.3 + 1.0).sin());
        edge_y[x] = ey;
        plain_from[x] = (ey + tall - 0.5).ceil() as i32;
        zero_to[x] = (ey - 0.5).floor() as i32;
        all_plain = all_plain.max(plain_from[x]);
        all_zero = all_zero.min(zero_to[x]);
    }
    let inv = 255.0 / tall;
    // through the band (0 at the surface … 255 where it's the menu whole): how much of the menu, how much rim
    let mut lut = [(0u32, 0u32); 256];
    for (q, l) in lut.iter_mut().enumerate() {
        let d = q as f32 / 255.0 * 1.4;
        let ek = smooth(0.0, 0.35, d);
        *l = ((ek * fade * 256.0) as u32, ((1.0 - smooth(0.1, 1.4, d)) * 0.7 * fade * ek * 256.0) as u32);
    }
    let row = w * 4;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let sr = &src[y * row..(y + 1) * row];
        let yi = y as i32;
        if yi >= all_plain { row_mul(d, sr, fk); continue; }
        if yi <= all_zero { d.fill(0); continue; }
        let yf = y as f32 + 0.5;
        let mut x = 0;
        while x < w {
            // (a stretch that's all the menu, or all nothing, goes at once)
            if yi >= plain_from[x] {
                let a = x;
                while x < w && yi >= plain_from[x] { x += 1; }
                row_mul(&mut d[a * 4..x * 4], &sr[a * 4..x * 4], fk);
                continue;
            }
            if yi <= zero_to[x] {
                let a = x;
                while x < w && yi <= zero_to[x] { x += 1; }
                d[a * 4..x * 4].fill(0);
                continue;
            }
            let (k, g) = lut[(((yf - edge_y[x]) * inv).max(0.0) as usize).min(255)];
            let i = x * 4;
            let sa = sr[i + 3] as u32;
            let glow = g * sa >> 8;
            for c in 0..3 { d[i + c] = ((sr[i + c] as u32 * k + rim[c] * glow) >> 8).min(255) as u8; }
            d[i + 3] = (sa * k >> 8) as u8;
            x += 1;
        }
    }
}

/// Christmas: the menu comes wrapped as a present (striped paper over its shape, a gold ribbon
/// across) and the paper parts from the middle to both sides; going, it's wrapped up again and
/// fades. The paper's colours are made once a frame (a line of stripes, each row a shift along
/// it), so a pixel of paper is a look-up times how solid the menu is there
fn present(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = COLORS.with(|c| *c.borrow());
    let e = if going { 1.0 - smooth(0.0, 0.7, p) } else { smooth(0.18, 1.0, p) };
    let e = if going { e } else { 1.0 - (1.0 - e).powi(2) };
    let cx = w as f32 / 2.0;
    let open = (e * (cx + 4.0 * s)).round() as usize;
    let fade = if going { 1.0 - smooth(0.75, 1.0, p) } else { smooth(0.0, 0.05, p) };
    let fk = (fade * 256.0) as u32;
    // (canvas order: blue, green, red)
    let bytes = |c: [f32; 3]| [0, 1, 2].map(|i| (c[i].clamp(0.0, 1.0) * 255.0) as u32);
    let red = bytes([0, 1, 2].map(|c| col.danger[c] * 0.55 + col.accent[c] * 0.45));
    let cream = bytes([0.86, 0.93, 0.97]);
    let gold = bytes([70.0 / 255.0, 200.0 / 255.0, 250.0 / 255.0]);
    let stripe = (13.0 * s).round().max(2.0) as usize;
    let ribbon = (9.0 * s).round() as usize;
    let mid = w / 2;
    // the stripes along a line (a row's are the same, shifted by its y); the ribbon down the
    // middle of the paper as it was before it parted
    let stripes: Vec<bool> = (0..w + h + 1).map(|i| (i / stripe) % 2 == 0).collect();
    let (ry0, ry1) = ((h / 2).saturating_sub(ribbon), h / 2 + ribbon);
    // (near the parting the paper's edge is a little darker)
    let lip = (10.0 * s).round().max(1.0) as usize;
    let shade: Vec<u32> = (0..lip).map(|i| ((0.7 + 0.3 * smooth(0.0, 1.0, i as f32 / lip as f32)) * 256.0) as u32).collect();
    // (each colour as a whole pixel at this frame's fade)
    let whole = [red, cream, gold].map(|c| [(c[0] * fk >> 8) as u8, (c[1] * fk >> 8) as u8, (c[2] * fk >> 8) as u8, (255 * fk >> 8) as u8]);
    let row = w * 4;
    let (left_end, right_start) = (mid.saturating_sub(open), (mid + open).min(w));
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let sr = &src[y * row..(y + 1) * row];
        // the menu, where the paper's gone
        if right_start > left_end { row_mul(&mut d[left_end * 4..right_start * 4], &sr[left_end * 4..right_start * 4], fk); }
        let across = y >= ry0 && y < ry1;
        // the paper each side: where it was before it moved aside (px), in the menu's own shape there
        let mut paper = |x: usize, px: usize, from_edge: usize| {
            let i = x * 4;
            let sa = sr[px.min(w - 1) * 4 + 3];
            if sa == 0 { d[i..i + 4].fill(0); return; }
            let which = if across || px.abs_diff(mid) < ribbon { 2 } else if stripes[px + y] { 0 } else { 1 };
            // (solid there and away from the parting, as most of it is: the colour as made)
            if sa == 255 && (open == 0 || from_edge >= lip) { d[i..i + 4].copy_from_slice(&whole[which]); return; }
            let a = sa as u32 * fk >> 8;
            let c3 = [red, cream, gold][which];
            let k = if open > 0 && from_edge < lip { a * shade[from_edge] >> 8 } else { a };
            for c in 0..3 { d[i + c] = (c3[c] * k >> 8) as u8; }
            d[i + 3] = a as u8;
        };
        for x in 0..left_end { paper(x, x + open, left_end - 1 - x); }
        for x in right_start..w { paper(x, x - open, x - right_start); }
    }
}

#[cfg(test)]
mod speed_test {
    use super::*;
    /// how long a frame of each effect takes on a Settings-sized menu (cargo test --release -- --ignored fx_speed --nocapture)
    #[test]
    #[ignore]
    fn fx_speed() {
        let (w, h) = (1200usize, 900usize);
        let src: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { (i % 251) as u8 }).collect();
        let mut dst = vec![0u8; w * h * 4];
        for kind in [Kind::Liquid, Kind::Fluid, Kind::Christmas] {
            for going in [false, true] {
                let mut worst = 0f32;
                let mut sum = 0f32;
                for i in 1..20 {
                    let t = std::time::Instant::now();
                    apply(kind, &src, &mut dst, w, h, i as f32 / 20.0, going, 1.0);
                    let ms = t.elapsed().as_secs_f32() * 1000.0;
                    worst = worst.max(ms); sum += ms;
                }
                println!("{kind:?} going {going}: {:.2} ms a frame, worst {:.2}", sum / 19.0, worst);
            }
        }
    }
}

#[cfg(test)]
mod fluid_edges_tests {
    use super::*;
    #[test]
    fn blur_follows_the_level() {
        // (whole at the start of going and the end of coming; gone at the end of going)
        assert!(fluid_edges(280.0, 300.0, 0.0, true, 10).iter().all(|&y| y <= 0.0));
        assert!(fluid_edges(280.0, 300.0, 1.0, false, 10).iter().all(|&y| y <= 0.0));
        assert!(fluid_edges(280.0, 300.0, 1.0, true, 10).iter().all(|&y| y >= 300.0));
        // (draining: lower as it goes)
        let mid = |p: f32| { let e = fluid_edges(280.0, 300.0, p, true, 10); e.iter().sum::<f32>() / e.len() as f32 };
        assert!(mid(0.2) < mid(0.5) && mid(0.5) < mid(0.8));
    }
}

#[cfg(test)]
mod rows_test {
    // (every row once, with its own number, on one core and on several; a last row too short for one is left)
    #[test]
    fn each_row_once() {
        for (w, h) in [(40usize, 7usize), (900, 701), (1500, 1050), (2000, 3)] {
            let mut d = vec![0u8; w * h * 4 + 5];
            super::rows(&mut d, w * 4, h, |y, r| { assert_eq!(r.len(), w * 4); for b in r.iter_mut() { *b += (y % 200) as u8 + 1; } });
            for y in 0..h { assert!(d[y * w * 4..(y + 1) * w * 4].iter().all(|b| *b == (y % 200) as u8 + 1), "{w}x{h} row {y}"); }
            assert!(d[w * h * 4..].iter().all(|b| *b == 0));
        }
    }
}
