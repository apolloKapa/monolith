//! More of the styles' own effects for menus (see fx.rs), each from its shader in the shell's
//! ui/shaders: Industrial's shutter, Luxe's sweep of light, Concrete's slam and crumble,
//! Cyberpunk's glitch and Blackwall, Doodle's pencil and eraser.
//! A picture's bytes are blue, green, red, alpha (premultiplied), and so are the colours here.

use crate::fx::{colors, hash, mul, row_mul, smooth, vnoise};

fn tick() -> i32 { (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0) / 33) as i32 }

/// Industrial (fx_industrial.frag): a shutter of pressed steel rolls up off the menu, a hazard
/// stripe along its bottom edge; going, it rolls back down and the lot fades
pub fn industrial(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = colors();
    let e = if going { p * p * (3.0 - 2.0 * p) } else { 1.0 - (1.0 - p).powi(3) };
    let bottom = if going { h as f32 * e } else { h as f32 * (1.0 - e) };
    let fade = if going { 1.0 - smooth(0.78, 1.0, p) } else { 1.0 };
    let ak = if going { 1.0 } else { smooth(0.0, 0.1, p) } * fade;
    let steel = [0, 1, 2].map(|c| col.panel[c] + (col.text[c] - col.panel[c]) * 0.22);
    let row = w * 4;
    // (the steel's grain: long streaks, worked out along a row from a few numbers)
    let cells = (w as f32 / (90.0 * s)) as usize + 3;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let sr = &src[y * row..(y + 1) * row];
        let yf = y as f32 + 0.5;
        if yf >= bottom { row_mul(d, sr, (fade * 256.0) as u32); continue; }
        let slat = (yf / s % 18.0) / 18.0;
        let shade = 0.36 + 0.16 * (slat * std::f32::consts::PI).sin() - if slat >= 0.9 { 0.08 } else { 0.0 };
        let gy = yf / s / 1.5;
        let (iy, fy) = (gy.floor() as i32, gy - gy.floor());
        let uy = fy * fy * (3.0 - 2.0 * fy);
        let grain: Vec<f32> = (0..cells as i32).map(|ix| { let (a, b) = (hash(ix, iy, 5), hash(ix, iy + 1, 5)); a + (b - a) * uy }).collect();
        let bar = bottom - yf < 10.0 * s;
        for x in 0..w {
            let i = x * 4;
            let a = sr[i + 3] as f32 * ak;
            if a < 0.5 { d[i..i + 4].fill(0); continue; }
            let c = if bar {
                // (the bar at its bottom edge: hazard stripes in the accent)
                if (((x + y) as f32 / s) / 16.0).fract() >= 0.5 { col.accent } else { [col.panel[0] * 0.45, col.panel[1] * 0.45, col.panel[2] * 0.45] }
            } else {
                let gx = x as f32 / s / 90.0;
                let (ix, fx) = (gx as usize, gx.fract());
                let ux = fx * fx * (3.0 - 2.0 * fx);
                let g = (grain[ix] + (grain[ix + 1] - grain[ix]) * ux - 0.5) * 0.05;
                let k = (shade + g) / 0.44;
                [steel[0] * k, steel[1] * k, steel[2] * k]
            };
            for ch in 0..3 { d[i + ch] = (c[ch] * a).clamp(0.0, 255.0) as u8; }
            d[i + 3] = a as u8;
        }
    }
}

/// Luxe (fx_luxe.frag): a band of warm light sweeps across on a slant, the menu rising into place
/// where it has passed; going, the light comes back the other way and takes it
pub fn luxe(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = colors();
    let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    let soft = 0.16f32;
    let front = if going { 1.0 + soft + (-soft - 1.0 - soft) * ease(p) } else { -soft + (1.0 + 2.0 * soft) * ease(p) };
    let strength = if going { 1.0 - smooth(0.8, 1.0, p) } else { 1.0 - smooth(0.75, 1.0, p) };
    // (warm gold: the accent towards a pale gold; here blue, green, red)
    let gold = [0.72f32, 0.92, 1.0];
    let gold = [0, 1, 2].map(|c| (col.accent[c] + (gold[c] - col.accent[c]) * 0.45) * 255.0);
    // by how far along the slant a pixel is from the light: how much of it shows, how far it has
    // still to rise, and how bright the light is there
    const N: usize = 1024;
    let lut: Vec<(u32, f32, f32)> = (0..N).map(|i| {
        let d = i as f32 / N as f32 * 2.8 - 1.4;
        let shown = 1.0 - smooth(-soft, 0.0, d);
        let light = 0.35 * (-(d / (soft * 0.55)).powi(2)).exp() + 0.55 * (-(d / (soft * 0.12)).powi(2)).exp();
        ((shown * 256.0) as u32, (1.0 - shown) * 10.0 * s, light * strength)
    }).collect();
    let denom = w as f32 + h as f32 * 0.55;
    let row = w * 4;
    // (the light is a band: before it the menu is whole, a stretch copied; after it there's nothing)
    let lo = lut.iter().position(|l| l.0 < 256 || l.2 >= 0.004).unwrap_or(N) as f32;
    let hi = lut.iter().rposition(|l| l.0 > 0 || l.2 >= 0.004).map_or(0, |i| i + 1) as f32;
    let at = |i: f32, y: usize| -> usize { (((i / N as f32 * 2.8 - 1.4 + front) * denom - y as f32 * 0.55).ceil().max(0.0) as usize).min(w) };
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let (x0, x1) = (at(lo, y), at(hi, y));
        d[..x0 * 4].copy_from_slice(&src[y * row..y * row + x0 * 4]);
        d[x1.max(x0) * 4..].fill(0);
        for x in x0..x1.max(x0) {
            let slant = (x as f32 + y as f32 * 0.55) / denom;
            let (shown, rise, light) = lut[(((slant - front + 1.4) / 2.8 * N as f32) as usize).min(N - 1)];
            let o = &mut d[x * 4..x * 4 + 4];
            let own = src[y * row + x * 4 + 3] as f32 / 255.0;
            if shown == 0 && light < 0.004 { o.fill(0); continue; }
            let sy = ((y as f32 + rise) as usize).min(h - 1);
            let i = sy * row + x * 4;
            let v = if shown >= 256 { u32::from_ne_bytes([src[i], src[i + 1], src[i + 2], src[i + 3]]) } else { mul(u32::from_ne_bytes([src[i], src[i + 1], src[i + 2], src[i + 3]]), shown) };
            if light < 0.004 { o.copy_from_slice(&v.to_ne_bytes()); continue; }
            // (light only where the panel is)
            let l = light * own;
            let b = v.to_ne_bytes();
            for ch in 0..3 { o[ch] = (b[ch] as f32 + gold[ch] * l).min(255.0) as u8; }
            o[3] = (b[3] as f32).max(l * 0.6 * 255.0).min(255.0) as u8;
        }
    }
}

/// Concrete (fx_concrete.frag): it slams down from above and shudders, dust puffing out along its
/// bottom; going, it breaks into blocks laid like bricks, each cracking free and falling, the
/// lower ones first
pub fn concrete(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = colors();
    let row = w * 4;
    if !going {
        let fall = smooth(0.0, 0.5, p);
        let dy = -(1.0 - fall * fall) * 70.0 * s;
        let after = ((p - 0.5) / 0.4).clamp(0.0, 1.0);
        let shake = if p > 0.5 { (after * 40.0).sin() * (1.0 - after) * 4.0 * s } else { 0.0 };
        let (ox, oy) = ((shake * 0.6).round() as i32, (dy + shake).round() as i32);
        let k = (smooth(0.0, 0.12, p) * 256.0) as u32;
        let dust_c = [0, 1, 2].map(|c| (col.panel[c] + (col.text[c] - col.panel[c]) * 0.45) * 255.0);
        for y in 0..h {
            let d = &mut dst[y * row..(y + 1) * row];
            let sy = y as i32 - oy;
            if sy < 0 || sy >= h as i32 { d.fill(0); continue; }
            let sr = &src[sy as usize * row..(sy as usize + 1) * row];
            if ox == 0 { row_mul(d, sr, k); }
            else {
                d.fill(0);
                let (a, b) = (ox.max(0) as usize, (w as i32 + ox.min(0)) as usize);
                if b > a { let from = (a as i32 - ox) as usize; row_mul(&mut d[a * 4..b * 4], &sr[from * 4..(from + b - a) * 4], k); }
            }
            // dust puffing out along the bottom after it lands
            let foot = (h - y) as f32 / s;
            if p > 0.5 && foot < 34.0 {
                let low = smooth(34.0, 0.0, foot) * (1.0 - after);
                for x in 0..w {
                    let i = x * 4;
                    let a = src[y * row + i + 3] as f32 / 255.0;
                    if a < 0.5 { continue; }
                    let dust = low * smooth(0.45, 0.8, vnoise(x as f32 / s * 0.09 + after * 6.0, y as f32 / s * 0.09 - after * 3.0, 11)) * 0.6;
                    if dust < 0.004 { continue; }
                    for ch in 0..3 { d[i + ch] = (d[i + ch] as f32 * (1.0 - dust) + dust_c[ch] * dust) as u8; }
                    d[i + 3] = (d[i + 3] as f32 * (1.0 - dust) + 255.0 * dust) as u8;
                }
            }
        }
        return;
    }
    dst[..h * row].fill(0);
    let (bw, bh) = (56.0 * s, 34.0 * s);
    let rows = (h as f32 / bh).ceil() as i32;
    // (from the top row down: a block falling from above goes under the one whose place it passes)
    for r in 0..rows {
        let off = (r % 2) as f32 * bw * 0.5;
        let lower = ((r + 1) as f32 * bh / h as f32).clamp(0.0, 1.0);
        let cols = ((w as f32 + off) / bw).ceil() as i32;
        for cx in 0..=cols {
            let ts = (1.0 - lower) * 0.42 + hash(cx, r, 21) * 0.16;
            let go = (p - ts).max(0.0);
            let fade = 1.0 - smooth(0.16, 0.32, go);
            if fade <= 0.0 { continue; }
            let drop = (go * go * 2600.0 * s).round() as i32;
            let dx = ((hash(cx + 3, r + 3, 22) - 0.5) * go * 90.0 * s).round() as i32;
            // a crack round it only just before it goes; falling, it darkens a little
            let crack = smooth(ts - 0.08, ts, p);
            let dark = 1.0 - 0.18 * smooth(0.0, 0.2, go);
            let (x0, y0) = ((cx as f32 * bw - off).floor() as i32, (r as f32 * bh).floor() as i32);
            let (x1, y1) = (((cx + 1) as f32 * bw - off).floor() as i32, ((r + 1) as f32 * bh).floor() as i32);
            for sy in y0.max(0)..y1.min(h as i32) {
                let ty = sy + drop;
                if ty >= h as i32 { break; }
                for sx in x0.max(0)..x1.min(w as i32) {
                    let tx = sx + dx;
                    if tx < 0 || tx >= w as i32 { continue; }
                    let i = sy as usize * row + sx as usize * 4;
                    if src[i + 3] == 0 { continue; }
                    let border = ((sx - x0).min(x1 - 1 - sx).min(sy - y0).min(y1 - 1 - sy)) as f32 / s;
                    let k = dark * (1.0 - 0.5 * (1.0 - smooth(0.5, 1.6, border)) * crack);
                    let (kc, ka) = ((k * fade * 256.0) as u32, (fade * 256.0) as u32);
                    let o = ty as usize * row + tx as usize * 4;
                    for ch in 0..3 { dst[o + ch] = (src[i + ch] as u32 * kc >> 8) as u8; }
                    dst[o + 3] = (src[i + 3] as u32 * ka >> 8) as u8;
                }
            }
        }
    }
}

/// Edgerunners' Sandevistan: images of it in the anime's colours shoot in from the side one after
/// another and hang there a moment, and the thing itself slams in over them
fn sandevistan(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32) {
    let row = w * 4;
    if p <= 0.0 { dst[..h * row].fill(0); return; }
    // (blue first, as the canvases; the first is the last to go: it's right behind the thing)
    const ECHO: [[u32; 3]; 4] = [[127, 42, 255], [255, 227, 25], [138, 224, 53], [255, 59, 138]];
    // (how far each still has to come: the furthest ahead started first)
    let left = |i: usize| { let k = 1.0 - ((p - (4 - i) as f32 * 0.085) / 0.62).clamp(0.0, 1.0); k * k * k * 0.6 * w as f32 };
    let full = ((p * 6.0).min(1.0) * 256.0) as u32;
    crate::fx::rows(dst, row, h, |y, d| {
        let sr = &src[y * row..(y + 1) * row];
        // (torn in bands while it moves: some a little ahead)
        let band = (((y / 22) as f32 * 12.9898).sin() * 43758.547).fract().abs();
        let off: [usize; 5] = std::array::from_fn(|i| (left(i) * (0.86 + 0.14 * band)) as usize);
        if off[1] == 0 && off[0] == 0 && full == 256 { d.copy_from_slice(sr); return; }
        for (x, o) in d.chunks_exact_mut(4).enumerate() {
            // (from the front to the back, until nothing more shows)
            let (mut sum, mut room) = ([0u32; 4], 256u32);
            for (i, from) in off.iter().enumerate() {
                if x < *from { continue; }
                if i > 0 && *from == off[i - 1] { continue; }
                let q = &sr[(x - from) * 4..(x - from) * 4 + 4];
                if q[3] == 0 { continue; }
                if i == 0 {
                    for c in 0..4 { sum[c] = (q[c] as u32 * full) >> 8; }
                    room = 256 - sum[3] * 256 / 255;
                } else {
                    let light = 80 + ((q[0] as u32 + q[1] as u32 * 2 + q[2] as u32) >> 2) * 175 / 255;
                    let a = (((q[3] as u32 * full) >> 8) * (215 - 25 * i as u32)) >> 8;
                    let a = (a * room) >> 8;
                    for c in 0..3 { sum[c] += ECHO[i - 1][c] * light * a / 65025; }
                    sum[3] += a;
                    room = 256 - (sum[3].min(255) * 256 / 255);
                }
                if room < 4 { break; }
            }
            sum[3] = sum[3].min(255);
            for c in 0..4 { o[c] = sum[c].min(sum[3]) as u8; }
        }
    });
}

/// Cyberpunk (cyber.frag): it glitches in, band by band, the colours split, blocks of it
/// corrupted; going, the Blackwall takes it: red shards eat across it from one side
pub fn cyber(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = colors();
    let tk = tick();
    let row = w * 4;
    let (red, cyan) = (col.danger, col.accent);
    if !going && crate::wcyber::scheme() == crate::wcyber::Scheme::Edge { return sandevistan(src, dst, w, h, p); }
    if !going {
        if p <= 0.0 { dst[..h * row].fill(0); return; }
        let k = 1.0 - p;
        let bands = 6.0 + (hash(tk, 3, 1) * 18.0).floor();
        let (cw, ch_) = ((28.0 * s).max(1.0), (7.0 * s).max(1.0));
        crate::fx::rows(dst, row, h, |y, d| {
            let bi = ((y as f32 / h as f32) * bands) as i32;
            let (r1, r2) = (hash(bi, tk, 2), hash(bi + 17, tk, 2));
            // (a band is there once p passes its number)
            if r1 > p * 1.3 { d.fill(0); return; }
            let jump = ((r2 - 0.5) * 0.2 * k * if hash(bi, tk + 3, 2) >= 0.5 { 1.0 } else { 0.0 } * w as f32) as i32;
            let split = ((0.006 + if r2 >= 0.75 { 0.03 } else { 0.0 }) * k * w as f32) as i32;
            let dim = 1.0 + (0.55 + 0.45 * hash(bi, tk + 9, 2) - 1.0) * k;
            let line = if (y as f32 / s / 3.0).fract() >= 0.5 { 1.0 - 0.3 * k } else { 1.0 };
            let (kc, ka) = ((dim * line * 256.0) as u32, (dim * 256.0) as u32);
            let sr = &src[y * row..(y + 1) * row];
            let cy = (y as f32 / ch_) as i32;
            let at = |x: i32, c: usize| -> u32 { if x < 0 || x >= w as i32 { 0 } else { sr[x as usize * 4 + c] as u32 } };
            for x in 0..w {
                let q = x as i32 + jump;
                let o = &mut d[x * 4..x * 4 + 4];
                // red from one side, green and blue from the other: red and cyan fringes
                let (b, g, r) = (at(q - split, 0), at(q, 1), at(q + split, 2));
                let a = at(q - split, 3).max(at(q, 3)).max(at(q + split, 3));
                let cx = (x as f32 / cw) as i32;
                // blocks of corrupted colour, mostly at the start
                if k > 0.05 && hash(cx + tk.wrapping_mul(7), cy, 3) > 1.0 - 0.16 * k * k {
                    let t = if hash(cx * 2 + tk, cy * 2, 4) > 0.5 { cyan } else { red };
                    let m = (at(q, 3) as f32 / 255.0).max(0.7) * dim;
                    for ch in 0..3 { o[ch] = (t[ch] * m * 255.0 * line) as u8; }
                    o[3] = (m * 255.0) as u8;
                    continue;
                }
                o[0] = (b * kc >> 8) as u8; o[1] = (g * kc >> 8) as u8; o[2] = (r * kc >> 8) as u8; o[3] = (a * ka >> 8) as u8;
            }
        });
        return;
    }
    if p >= 1.0 { dst[..h * row].fill(0); return; }
    let t = tk as f32 / 30.0;
    let drain = smooth(0.0, 0.55, p);
    let red8 = [0, 1, 2].map(|c| red[c] * 255.0);
    // (the shards' pattern doesn't move: worked out once for this size, not every pixel every
    // frame; that was 13.6 ms of a big menu's frame)
    thread_local! { static SHARDS: std::cell::RefCell<(usize, usize, u32, Vec<f32>)> = const { std::cell::RefCell::new((0, 0, 0, Vec::new())) }; }
    SHARDS.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != w || c.1 != h || c.2 != s.to_bits() || c.3.len() != w * h {
            let mut v = Vec::with_capacity(w * h);
            for y in 0..h {
                let py = y as f32 / s;
                for x in 0..w {
                    let px = x as f32 / s;
                    let (gx, gy) = ((px + py * 0.55) / 22.0, py / 22.0);
                    let tri = if gx.fract() <= gy.fract() { 1 } else { 0 };
                    v.push(hash(gx.floor() as i32 * 2 + tri, gy.floor() as i32 * 2, 7) * 0.55 + hash((px / 96.0) as i32 + 41, (py / 64.0) as i32 + 41, 8) * 0.2 + (1.0 - x as f32 / w as f32) * 0.25);
                }
            }
            *c = (w, h, s.to_bits(), v);
        }
    });
    SHARDS.with(|c| { let c = c.borrow(); let shards = &c.3;
    crate::fx::rows(dst, row, h, |y, d| {
        let v = y as f32 / h as f32;
        // tearing: rows jump sideways, more as it goes
        let rw = (y as f32 / s / 5.0) as i32;
        let tear = if hash(rw + 5, tk, 6) >= 0.72 { ((hash(rw, tk, 6) - 0.5) * 0.16 * p * w as f32) as i32 } else { 0 };
        let wave = 0.04 * (v * 23.0 + t * 9.0).sin();
        let py = y as f32 / s;
        // (the static and the specks come in blocks of 2 and 3 px: each block's worked out once)
        let (cy2, cy3) = ((py / 2.0) as i32, (py / 3.0) as i32);
        let (mut ck, mut cv, mut sk, mut sv) = (i32::MIN, 0.0f32, i32::MIN, 0.0f32);
        for x in 0..w {
            let o = &mut d[x * 4..x * 4 + 4];
            let sx = x as i32 + tear;
            if sx < 0 || sx >= w as i32 { o.fill(0); continue; }
            let i = y * row + sx as usize * 4;
            let a = src[i + 3] as f32;
            if a < 0.5 { o.fill(0); continue; }
            // crystalline shards: a slanted grid cut into triangles, bigger patches, and a front
            // rolling in from one side
            let px = x as f32 / s;
            let n = shards[y * w + x] + wave;
            let dd = (p * 1.45 - 0.25) - n;
            if dd > 0.0 {
                // eaten: black, with red static crackling in it, then gone
                let fade = (1.0 - dd * 3.5).clamp(0.0, 1.0);
                if fade <= 0.0 { o.fill(0); continue; }
                let kx = (px / 2.0) as i32;
                if kx != ck { ck = kx; cv = if hash(kx + tk, cy2, 9) >= 0.9 { 1.0 } else { 0.0 }; }
                let crackle = cv;
                for ch in 0..3 { o[ch] = (red8[ch] * crackle * a / 255.0 * fade) as u8; }
                o[3] = (a * fade) as u8;
                continue;
            }
            // what's left drains to the wall's red; the shard edge just ahead of it, red-hot
            let lum = (src[i + 2] as f32 * 0.299 + src[i + 1] as f32 * 0.587 + src[i] as f32 * 0.114) / 255.0;
            let edge = smooth(-0.09, 0.0, dd);
            let kx = (px / 3.0) as i32;
            if kx != sk { sk = kx; sv = if hash(kx + tk.wrapping_mul(3), cy3, 10) >= 1.0 - 0.18 * p { 0.7 } else { 0.0 }; }
            let speck = sv;
            for ch in 0..3 {
                let c = src[i + ch] as f32 + (red8[ch] * (lum * 1.7 + 0.1 * a / 255.0) - src[i + ch] as f32) * drain;
                let c = c + ((red8[ch] + 30.0 * edge) * a / 255.0 - c) * edge;
                o[ch] = (c + red8[ch] * speck * a / 255.0).clamp(0.0, 255.0) as u8;
            }
            o[3] = a as u8;
        }
    });
    });
}

/// Doodle (fx_doodle.frag): a pencil runs round its outline, then it's scribbled in along a
/// diagonal; going, an eraser rubs it out the same way, smudging just behind
pub fn doodle(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let col = colors();
    let ink = [0, 1, 2].map(|c| col.text[c] * 255.0);
    let row = w * 4;
    let (wf, hf) = (w as f32, h as f32);
    let denom = 0.8 * wf + hf;
    // (the diagonal the scribbling and the eraser follow, a little uneven: worked out along a row
    // from a coarse noise)
    let diag = |x: usize, y: usize| -> f32 { (x as f32 * 0.8 + y as f32) / denom + (vnoise(x as f32 / s * 0.035, y as f32 / s * 0.035, 31) - 0.5) * 0.1 };
    let step = 8usize;
    let field = |y: usize| -> Vec<f32> { (0..w / step + 2).map(|i| diag(i * step, y)).collect() };
    if going {
        let f = p * 1.2;
        crate::fx::rows(dst, row, h, |y, d| {
            let fl = field(y);
            for x in 0..w {
                let (i0, k) = (x / step, (x % step) as f32 / step as f32);
                let dv = fl[i0] + (fl[i0 + 1] - fl[i0]) * k;
                let keep = smooth(f - 0.01, f + 0.035, dv);
                let o = &mut d[x * 4..x * 4 + 4];
                if keep <= 0.0 { o.fill(0); continue; }
                let i = y * row + x * 4;
                if keep >= 1.0 && dv > f + 0.08 { o.copy_from_slice(&src[i..i + 4]); continue; }
                // smudged just behind the eraser
                let smudge = (1.0 - smooth(f, f + 0.08, dv)) * keep * 0.5;
                let a = src[i + 3] as f32 * keep;
                for ch in 0..3 { let c = src[i + ch] as f32 * keep; o[ch] = (c + (a * 0.75 - c) * smudge) as u8; }
                o[3] = a as u8;
            }
        });
        return;
    }
    let drawn = smooth(0.0, 0.5, p);
    let f = smooth(0.3, 1.0, p) * 1.2;
    let done = 1.0 - smooth(0.9, 1.0, p);
    let r = (16.0 * s).min(wf.min(hf) / 2.0);
    crate::fx::rows(dst, row, h, |y, d| {
        let fl = field(y);
        let near_y = (y as f32) < 7.0 * s || (hf - y as f32) < 7.0 * s;
        for x in 0..w {
            let (i0, k) = (x / step, (x % step) as f32 / step as f32);
            let dv = fl[i0] + (fl[i0 + 1] - fl[i0]) * k;
            let inside = 1.0 - smooth(f - 0.035, f, dv);
            let i = y * row + x * 4;
            let o = &mut d[x * 4..x * 4 + 4];
            let a = src[i + 3] as f32;
            let mut ink_k = 0.0f32;
            // the pencil's line round the edge, as far as it has got
            if done > 0.0 && (near_y || (x as f32) < 7.0 * s || (wf - x as f32) < 7.0 * s) {
                let (qx, qy) = (x as f32 + 0.5, y as f32 + 0.5);
                let (ax, ay) = ((qx - wf / 2.0).abs() - wf / 2.0 + r, (qy - hf / 2.0).abs() - hf / 2.0 + r);
                let e = -((ax.max(0.0).powi(2) + ay.max(0.0).powi(2)).sqrt() + ax.max(ay).min(0.0) - r) / s;
                let (dl, dr, dt, db) = (qx, wf - qx, qy, hf - qy);
                let eb = dl.min(dr).min(dt).min(db);
                let along = if eb == dt { qx } else if eb == dr { wf + qy } else if eb == db { wf + hf + (wf - qx) } else { 2.0 * wf + hf + (hf - qy) } / (2.0 * (wf + hf));
                if along <= drawn && e > -1.0 {
                    let wob = (vnoise(qx / s * 0.045, qy / s * 0.045, 33) - 0.5) * 3.0;
                    ink_k = (1.0 - smooth(0.7, 1.7, (e - 2.0 - wob).abs())) * done * 0.9;
                }
            }
            // the scribbling at the fill's front
            let front = smooth(f - 0.12, f - 0.04, dv) * (1.0 - smooth(f - 0.01, f + 0.02, dv));
            if front > 0.01 && done > 0.0 {
                let hatch = if ((x as f32 - y as f32) / s + vnoise(x as f32 / s * 0.2, y as f32 / s * 0.2, 34) * 2.0).rem_euclid(6.0) / 6.0 >= 0.55 { 1.0 } else { 0.0 };
                ink_k = ink_k.max(hatch * front * 0.55 * done);
            }
            if a < 0.5 && ink_k < 0.01 { o.fill(0); continue; }
            if ink_k < 0.01 {
                if inside >= 1.0 { o.copy_from_slice(&src[i..i + 4]); } else if inside <= 0.0 { o.fill(0); } else { o.copy_from_slice(&mul(u32::from_ne_bytes([src[i], src[i + 1], src[i + 2], src[i + 3]]), (inside * 256.0) as u32).to_ne_bytes()); }
                continue;
            }
            for ch in 0..3 { o[ch] = (src[i + ch] as f32 * inside * (1.0 - ink_k) + ink[ch] * ink_k).min(255.0) as u8; }
            o[3] = (a * inside * (1.0 - ink_k) + 255.0 * ink_k).min(255.0) as u8;
        }
    });
}

/// Frutiger Aero: the menu opens as a glass bubble blown out from the top middle (where it comes
/// out of the bar): a round lens of it that grows until it holds the whole menu, its rim glossy
/// with a thin film's colours (aqua, green, a touch of pink, as on a soap bubble) and bending what's
/// under it, little bubbles rising inside as it fills; going, the bubble draws back in and pops
pub fn aero(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let row = w * 4;
    if !going && p >= 1.0 { dst[..h * row].copy_from_slice(&src[..h * row]); return; }
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, -12.0 * s);
    let far = ((wf / 2.0).powi(2) + (hf - cy).powi(2)).sqrt() + 4.0 * s;
    // (in: quick, then easing to rest with a touch of overshoot at the intensity set; out: back in, faster at the end)
    let k = if going { 1.0 - p * p } else { crate::draw::out_back(p, 0.9).max(0.0) };
    let rad = k * far;
    let band = (26.0 * s).min(rad * 0.4).max(1.0);
    let fade = if going { 1.0 - smooth(0.82, 1.0, p) } else { 1.0 };
    let col = colors();
    // (the film's colours round the rim, canvas order B, G, R)
    let film = |ang: f32| -> [f32; 3] {
        let t = (ang * 1.5 + p * 2.0).sin() * 0.5 + 0.5;
        let aqua = [0.95f32, 0.85, 0.35];
        let green = [0.55f32, 0.95, 0.55];
        let pink = [0.85f32, 0.6, 1.0];
        let a = if t < 0.5 { (aqua, green, t * 2.0) } else { (green, pink, (t - 0.5) * 2.0) };
        [0, 1, 2].map(|c| a.0[c] + (a.1[c] - a.0[c]) * a.2)
    };
    let _ = col;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let dy = y as f32 + 0.5 - cy;
        if dy.abs() >= rad { d.fill(0); continue; }
        let half = (rad * rad - dy * dy).sqrt();
        let inner = (rad - band).max(0.0);
        let ih = if dy.abs() < inner { (inner * inner - dy * dy).sqrt() } else { 0.0 };
        let (ox0, ox1) = (((cx - half).floor().max(0.0)) as usize, ((cx + half).ceil().min(wf)) as usize);
        let (ix0, ix1) = (((cx - ih).ceil().max(0.0)) as usize, ((cx + ih).floor().min(wf)) as usize);
        d[..ox0 * 4].fill(0);
        d[ox1 * 4..].fill(0);
        // (the inside: the menu as it is)
        if ix1 > ix0 {
            if fade >= 0.999 { d[ix0 * 4..ix1 * 4].copy_from_slice(&src[y * row + ix0 * 4..y * row + ix1 * 4]); } else { row_mul(&mut d[ix0 * 4..ix1 * 4], &src[y * row + ix0 * 4..y * row + ix1 * 4], (fade * 256.0) as u32); }
        }
        // (the rim: bent, lit, coloured)
        for x in ox0..ox1 {
            if x >= ix0 && x < ix1 { continue; }
            let dx = x as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let o = &mut d[x * 4..x * 4 + 4];
            if dist > rad + 0.5 { o.fill(0); continue; }
            let cov = (rad + 0.5 - dist).clamp(0.0, 1.0);
            let t = ((rad - dist) / band).clamp(0.0, 1.0); // 0 at the rim, 1 inside
            // (a lens: the edge reads from further in)
            let pull = (1.0 - t).powi(2) * band * 0.8;
            let (sx, sy) = if dist > 0.5 { (x as f32 - dx / dist * pull, y as f32 - dy / dist * pull) } else { (x as f32, y as f32) };
            let (sx, sy) = ((sx.max(0.0) as usize).min(w - 1), (sy.max(0.0) as usize).min(h - 1));
            let i = sy * row + sx * 4;
            let own = src[i + 3] as f32 / 255.0;
            let ang = dy.atan2(dx);
            let f = film(ang);
            let shine = (1.0 - t).powi(3) * 0.8 + (-(((dist - (rad - band * 0.35)) / (band * 0.12)).powi(2))).exp() * 0.25;
            let a = (own.max(shine * 0.7) * cov * fade).min(1.0);
            for c in 0..3 {
                let base = src[i + c] as f32;
                o[c] = ((base + f[c] * 255.0 * shine * 0.8).min(255.0 * own.max(shine * 0.7)) * cov * fade).min(255.0 * a) as u8;
            }
            o[3] = (a * 255.0) as u8;
        }
    }
    // (bubbles rising inside as it fills; going, a ring as it pops)
    if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(&mut dst[..h * row], w as u32, h as u32) {
        let tint = [0.95, 0.85, 0.4];
        if !going {
            let vis = smooth(0.15, 0.35, p) * (1.0 - smooth(0.7, 1.0, p));
            for i in 0..9 {
                let (hx, hy, hr) = (hash(i, 1, 41), hash(i, 2, 41), hash(i, 3, 41));
                let bx = hx * wf;
                let by = hf * (1.05 - hy * 0.3) - p * hf * (0.6 + 0.4 * hr);
                let br = (4.0 + hr * 9.0) * s;
                if ((bx - cx).powi(2) + (by - cy).powi(2)).sqrt() < rad - br { crate::aero::bubble(&mut pm, bx, by, br, vis, tint); }
            }
        } else if p > 0.75 {
            let a = (1.0 - (p - 0.75) / 0.25).clamp(0.0, 1.0);
            let _ = vnoise(0.0, 0.0, 0);
            crate::aero::bubble(&mut pm, cx, (cy + rad * 0.5).max(10.0 * s), (rad * 0.5 + 20.0 * s * (p - 0.75) * 4.0).max(2.0), a * 0.8, tint);
        }
    }
    let _ = tick;
    let _ = mul;
}

#[cfg(test)]
mod timing {
    /// Edgerunners' way in: nothing at the start, the picture itself at the end
    #[test]
    fn the_sandevistan_ends_on_the_picture() {
        let (w, h) = (120usize, 40usize);
        let src: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 }).collect();
        let mut dst = vec![9u8; w * h * 4];
        super::sandevistan(&src, &mut dst, w, h, 0.0);
        assert!(dst.iter().all(|b| *b == 0));
        super::sandevistan(&src, &mut dst, w, h, 1.0);
        assert!(src.iter().zip(&dst).all(|(a, b)| a.abs_diff(*b) <= 1));
        // (part way: its images behind it, never brighter than they're there)
        super::sandevistan(&src, &mut dst, w, h, 0.4);
        assert!(dst.chunks_exact(4).all(|q| q[0] <= q[3] && q[1] <= q[3] && q[2] <= q[3]));
    }

    /// (a look at it: $SANDE_IN's picture coming in, to $SANDE_OUT-N.png; and how long a frame takes)
    #[test]
    #[ignore]
    fn sandevistan_look() {
        let (Ok(a), Ok(b)) = (std::env::var("SANDE_IN"), std::env::var("SANDE_OUT")) else { return };
        let pm = tiny_skia::Pixmap::load_png(a).unwrap();
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        for i in [2, 4, 6, 8] {
            let mut out = tiny_skia::Pixmap::new(pm.width(), pm.height()).unwrap();
            let t = std::time::Instant::now();
            super::sandevistan(pm.data(), out.data_mut(), w, h, i as f32 / 10.0);
            eprintln!("{w}x{h} {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
            out.save_png(format!("{b}-{i}.png")).unwrap();
        }
    }

    /// each effect's frame at a big menu's size (1000×700), coming and going: `cargo test --release
    /// fx2_frame_times -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn fx2_frame_times() {
        let (w, h) = (1000usize, 700usize);
        let src: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 }).collect();
        let mut dst = vec![0u8; w * h * 4];
        let all: [(&str, fn(&[u8], &mut [u8], usize, usize, f32, bool, f32)); 6] = [("industrial", super::industrial), ("luxe", super::luxe), ("concrete", super::concrete), ("cyber", super::cyber), ("doodle", super::doodle), ("aero", super::aero)];
        for (name, f) in all {
            for going in [false, true] {
                // (one frame first: what's made once for a size isn't a frame's cost)
                f(&src, &mut dst, w, h, 0.5, going, 1.0);
                let t = std::time::Instant::now();
                for k in 0..10 { f(&src, &mut dst, w, h, 0.1 + 0.08 * k as f32, going, 1.0); }
                eprintln!("{name:>10} {}: {:.2} ms a frame", if going { "out" } else { "in " }, t.elapsed().as_secs_f64() * 100.0);
            }
        }
    }
}
