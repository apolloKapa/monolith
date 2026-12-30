//! The soft shadow under menus (Settings → Effects → Shadows), as the shell's Theme.shadow* and
//! its RectangularShadow drew it: a subsurface under the menu's own surface (so it moves with it,
//! in step, on the menu's own commits), drawn at a quarter of the size and stretched (a shadow is
//! soft: nothing is lost), the menu's rounded box blurred, in the shadow's colour, this far down
//! and across. A style with a hard shadow (Doodle, Concrete): a solid copy, in the ink colour (black on dark).
//! Only what's outside the box is drawn: under a see-through menu nothing darkens it.

/// what the settings say of shadows now (None: off)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub rgb: (u8, u8, u8), pub alpha: f32, pub blur: f32, pub dx: f32, pub dy: f32, pub hard: bool }

/// the shell's Theme.shadow*: on, strength, softness, distance, sideways, colour; a style's hard shadow
pub fn look(text: (u8, u8, u8), accent: (u8, u8, u8), dark: bool) -> Option<Look> {
    let v = crate::settings::current();
    let sh = &v["theme"]["shadow"];
    if sh["on"].as_bool() == Some(false) { return None; }
    let hard = crate::draw::look().hard_shadow;
    let n = |k: &str, d: f64| sh[k].as_f64().unwrap_or(d) as f32;
    let tint = sh["colour"].as_str().unwrap_or("black");
    let hex = |t: &str| -> Option<(u8, u8, u8)> {
        let t = t.strip_prefix('#')?;
        if t.len() != 6 || !t.is_ascii() { return None; }
        Some((u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?))
    };
    let rgb = match tint { "accent" => accent, "ink" => text, t => hex(t).unwrap_or((0, 0, 0)) };
    // (a style's hard shadow: in the colour picked. Black, as it comes: the ink on a light page, black
    // on a dark one. It was the ink on both, the text's colour: white along a dark window's edge)
    if hard > 0.0 { return Some(Look { rgb: if tint == "black" && !dark { text } else { rgb }, alpha: 1.0, blur: 0.0, dx: hard, dy: hard, hard: true }); }
    let alpha = ((if dark { 0.55 } else { 0.28 }) * n("strength", 1.0)).clamp(0.0, 1.0);
    Some(Look { rgb, alpha, blur: n("softness", 0.9).clamp(0.0, 2.0) * 22.0, dx: n("sideways", 0.0), dy: n("distance", 6.0), hard: false })
}

/// what a widget without a card draws (its text, its rings…), one alpha a logical pixel: the
/// shadow it casts is that shape's, not a box's
pub struct Mask { pub a: Vec<u8>, pub w: usize, pub h: usize, pub hash: u64 }

/// the mask of a picture `pw` × `ph` (premultiplied, alpha 4th) drawn `sc` times the logical size.
/// A widget that moves is asked for it with every frame: it reads the picture a row at a time
/// (each pixel looked up by itself, with a slow hash after, it took a millisecond a frame)
pub fn mask_of(pic: &[u8], pw: usize, ph: usize, sc: usize) -> Mask {
    let _t = crate::prof::Part::new(&crate::prof::SHADOW_NS);
    mask_make(pic, pw, ph, sc)
}
fn mask_make(pic: &[u8], pw: usize, ph: usize, sc: usize) -> Mask {
    let sc = sc.max(1);
    let (w, h) = ((pw / sc).max(1), (ph / sc).max(1));
    let mut a = vec![0u8; w * h];
    if pw >= w * sc && ph >= h * sc && pic.len() >= pw * ph * 4 {
        let mut acc = vec![0u32; w];
        let div = (sc * sc) as u32;
        for y in 0..h {
            let out = &mut a[y * w..(y + 1) * w];
            if sc == 1 {
                for (o, px) in out.iter_mut().zip(pic[y * pw * 4..(y * pw + w) * 4].chunks_exact(4)) { *o = px[3]; }
                continue;
            }
            acc.fill(0);
            for sy in 0..sc {
                let row = &pic[(y * sc + sy) * pw * 4..((y * sc + sy) * pw + w * sc) * 4];
                for (n, cell) in acc.iter_mut().zip(row.chunks_exact(sc * 4)) { for px in cell.chunks_exact(4) { *n += px[3] as u32; } }
            }
            for (o, n) in out.iter_mut().zip(&acc) { *o = (n / div) as u8; }
        }
    } else {
        // (a picture smaller than a logical pixel, or shorter than it says: pixel by pixel)
        for y in 0..h { for x in 0..w {
            let mut n = 0u32;
            for sy in 0..sc { for sx in 0..sc { n += pic.get(((y * sc + sy) * pw + x * sc + sx) * 4 + 3).copied().unwrap_or(0) as u32; } }
            a[y * w + x] = (n / (sc * sc) as u32) as u8;
        } }
    }
    Mask { hash: quick_hash(&a, w), a, w, h }
}

/// a number that changes when the bytes do (to tell a shape that moved from one that didn't; eight
/// bytes a step)
fn quick_hash(a: &[u8], w: usize) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h = (a.len() as u64 ^ ((w as u64) << 32)).wrapping_mul(K);
    let mut words = a.chunks_exact(8);
    for c in &mut words { h = (h.rotate_left(5) ^ u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]])).wrapping_mul(K); }
    for b in words.remainder() { h = (h.rotate_left(5) ^ *b as u64).wrapping_mul(K); }
    h
}

/// three box blurs one way then the other: as good as a gaussian of `sigma` cells, in time that
/// doesn't grow with how soft it is. Nothing past the picture's edges
fn soften(v: &mut [f32], w: usize, h: usize, sigma: f32) {
    // (the widths of three boxes that together blur as a gaussian does)
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let mut wl = ideal.floor() as i32; if wl % 2 == 0 { wl -= 1; }
    let wl = wl.max(1);
    let m = ((12.0 * sigma * sigma - 3.0 * (wl * wl) as f32 - 4.0 * 3.0 * wl as f32 - 3.0 * 3.0) / (-4.0 * wl as f32 - 4.0)).round() as i32;
    let mut tmp = vec![0.0f32; v.len()];
    for i in 0..3 {
        let r = (if i < m { wl } else { wl + 2 } - 1) / 2;
        if r <= 0 { continue; }
        let k = 1.0 / (2 * r + 1) as f32;
        for y in 0..h {
            let row = &v[y * w..(y + 1) * w];
            let mut acc: f32 = row.iter().take(r as usize).sum();
            for x in 0..w as i32 {
                if x + r < w as i32 { acc += row[(x + r) as usize]; }
                if x - r - 1 >= 0 { acc -= row[(x - r - 1) as usize]; }
                tmp[y * w + x as usize] = acc * k;
            }
        }
        for x in 0..w {
            let mut acc: f32 = (0..(r as usize).min(h)).map(|y| tmp[y * w + x]).sum();
            for y in 0..h as i32 {
                if y + r < h as i32 { acc += tmp[(y + r) as usize * w + x]; }
                if y - r - 1 >= 0 { acc -= tmp[(y - r - 1) as usize * w + x]; }
                v[y as usize * w + x] = acc * k;
            }
        }
    }
}

/// how much of each cell of a picture `gw` × `gh` (`k` logical px a cell) the shape covers, the
/// shape's mask at (p, p) in it: 0 to 1
fn cover(m: &Mask, gw: usize, gh: usize, k: f32, p: f32) -> Vec<f32> {
    let mut cov = vec![0.0f32; gw * gh];
    let (ki, pi) = (k.round().max(1.0) as usize, p.round().max(0.0) as usize);
    if (k - ki as f32).abs() < 0.001 && (p - pi as f32).abs() < 0.001 && p >= 0.0 {
        // (whole logical pixels a cell, as it always is: each cell the sum of the mask's pixels
        // in it, a row of the mask at a time)
        let mut sum = vec![0u32; gw];
        let scale = 1.0 / (ki * ki * 255) as f32;
        // (the mask's first pixels fill what's left of the cell the room before it ends in)
        let (c0, first) = (pi / ki, ((ki - pi % ki) % ki).min(m.w));
        for cy in 0..gh {
            // (the mask's rows in this row of cells)
            let (y0, y1) = ((cy * ki).saturating_sub(pi), ((cy + 1) * ki).saturating_sub(pi).min(m.h));
            if y0 >= y1 { continue; }
            sum.fill(0);
            for ly in y0..y1 {
                let row = &m.a[ly * m.w..(ly + 1) * m.w];
                let (head, rest) = row.split_at(first);
                let mut cx = c0;
                if first > 0 { if cx < gw { sum[cx] += head.iter().map(|v| *v as u32).sum::<u32>(); } cx += 1; }
                for cell in rest.chunks(ki) {
                    if cx >= gw { break; }
                    sum[cx] += cell.iter().map(|v| *v as u32).sum::<u32>();
                    cx += 1;
                }
            }
            for (o, n) in cov[cy * gw..(cy + 1) * gw].iter_mut().zip(&sum) { *o = *n as f32 * scale; }
        }
        return cov;
    }
    cover_slow(m, gw, gh, k, p)
}
/// the same a point at a time (cells that aren't whole logical pixels)
fn cover_slow(m: &Mask, gw: usize, gh: usize, k: f32, p: f32) -> Vec<f32> {
    let mut cov = vec![0.0f32; gw * gh];
    let at = |lx: f32, ly: f32| -> f32 {
        let (x, y) = (lx.floor(), ly.floor());
        if x < 0.0 || y < 0.0 || x >= m.w as f32 || y >= m.h as f32 { 0.0 } else { m.a[y as usize * m.w + x as usize] as f32 / 255.0 }
    };
    let n = (k.round() as usize).max(1);
    for y in 0..gh { for x in 0..gw {
        let mut c = 0.0;
        for sy in 0..n { for sx in 0..n {
            let (px, py) = (x as f32 * k + (sx as f32 + 0.5) * k / n as f32, y as f32 * k + (sy as f32 + 0.5) * k / n as f32);
            c += at(px - p, py - p);
        } }
        cov[y * gw + x] = c / (n * n) as f32;
    } }
    cov
}

/// a shape's shadow (its mask at (p, p) in the picture; `k` logical px a picture pixel): the shape
/// blurred, moved by the look's distance, in its colour; nothing under the shape itself
#[allow(clippy::too_many_arguments)]
pub fn paint_mask(out: &mut [u8], bw: u32, bh: u32, k: f32, p: f32, l: &Look, alpha: f32, m: &Mask) {
    let _t = crate::prof::Part::new(&crate::prof::SHADOW_NS);
    let (gw, gh) = (bw as usize, bh as usize);
    // (a hard shadow a logical px a pixel, all of it on whole pixels: the shape's own alpha moved,
    // less the shape over it, in whole numbers straight from the mask. Through the soft one's
    // coverage in floats it was half of a Lumen clock's frame in Doodle and Concrete, 60 a second)
    if l.hard && k == 1.0 && p.fract() == 0.0 && l.dx.fract() == 0.0 && l.dy.fract() == 0.0 && out.len() >= gw * gh * 4 {
        let a = ((l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0) * 255.0).round() as u32;
        let (pi, dx, dy) = (p as i64, l.dx as i64, l.dy as i64);
        let (b, g, r) = (l.rgb.2 as u32, l.rgb.1 as u32, l.rgb.0 as u32);
        let at = |x: i64, y: i64| -> u32 { if x < 0 || y < 0 || x >= m.w as i64 || y >= m.h as i64 { 0 } else { m.a[y as usize * m.w + x as usize] as u32 } };
        for y in 0..gh {
            let row = &mut out[y * gw * 4..(y + 1) * gw * 4];
            let (my, uy) = (y as i64 - pi, y as i64 - pi + dy);
            if my < 0 || my >= m.h as i64 { row.fill(0); continue; }
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let c = at(x as i64 - pi, my);
                if c == 0 { px.fill(0); continue; }
                let u = at(x as i64 - pi + dx, uy);
                let v = (c * (255 - u) / 255 * a + 127) / 255;
                px.copy_from_slice(&[(b * v / 255) as u8, (g * v / 255) as u8, (r * v / 255) as u8, v as u8]);
            }
        }
        return;
    }
    // (cells as big as the blur allows: four px under the usual softness, fewer under a sharper one,
    // none under a sharp one (blurred across under 2.4 cells it no longer looked the same))
    let cell = ((l.blur / 2.0 / 2.4).floor() as usize).clamp(1, 4);
    if !l.hard && k == 1.0 && cell > 1 && p.fract() == 0.0 && out.len() >= gw * gh * 4 { paint_mask_soft(out, gw, gh, cell, p, l, alpha, m); return; }
    paint_mask_fine(out, bw, bh, k, p, l, alpha, m);
}

/// a shape's soft shadow, a logical px a pixel (a widget's words, its digits): blurred `n` logical
/// px a cell and stretched (a blur loses nothing by it), then cut by the shape's own pixels one at
/// a time (no steps round it). Blurred a pixel a cell it took 13 ms a frame under a big lyrics
/// widget, every frame its words moved
#[allow(clippy::too_many_arguments)]
fn paint_mask_soft(out: &mut [u8], gw: usize, gh: usize, n: usize, p: f32, l: &Look, alpha: f32, m: &Mask) {
    let (cw, ch) = (gw.div_ceil(n) + 1, gh.div_ceil(n) + 1);
    let mut cov = cover(m, cw, ch, n as f32, p);
    soften(&mut cov, cw, ch, (l.blur / 2.0 / n as f32).max(0.3));
    let a = (l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // (strengths in 65535ths of `a`'s whole: the blur times GAIN, at most `a`)
    let (scale, cap) = (GAIN * a * 65535.0, (a * 65535.0) as u32);
    // (each pixel's middle between two cells' middles: which, and how far on, in 256ths)
    let between = |x: usize| { let c = ((x as f32 + 0.5) / n as f32 - 0.5).max(0.0); (c as usize, (c.fract() * 256.0) as u32) };
    let cols: Vec<(usize, u32)> = (0..gw).map(between).collect();
    let under_at = |n: usize, d: f32, len: usize| -> Vec<Option<usize>> {
        (0..n).map(|i| { let v = (i as f32 + 0.5 - p + d).floor(); (v >= 0.0 && v < len as f32).then_some(v as usize) }).collect()
    };
    let (ux, uy) = (under_at(gw, l.dx, m.w), under_at(gh, l.dy, m.h));
    let lut: Vec<[u8; 4]> = (0..256u32).map(|v| [(l.rgb.2 as u32 * v / 255) as u8, (l.rgb.1 as u32 * v / 255) as u8, (l.rgb.0 as u32 * v / 255) as u8, v as u8]).collect();
    let mut line = vec![0u32; cw];
    for y in 0..gh {
        let row = &mut out[y * gw * 4..(y + 1) * gw * 4];
        let (j0, ty) = between(y);
        let j0 = j0.min(ch - 1);
        let j1 = (j0 + 1).min(ch - 1);
        let (top, bot) = (&cov[j0 * cw..(j0 + 1) * cw], &cov[j1 * cw..(j1 + 1) * cw]);
        let ty = ty as f32 / 256.0;
        let mut any = false;
        for ((o, t), b) in line.iter_mut().zip(top).zip(bot) { *o = ((t + (b - t) * ty) * scale).max(0.0) as u32; any |= *o != 0; }
        // (most of a big widget's rows: far from any word, nothing)
        if !any { row.fill(0); continue; }
        let mrow = uy[y].map(|my| &m.a[my * m.w..(my + 1) * m.w]);
        for (x, px) in row.chunks_exact_mut(4).enumerate() {
            let (i, t) = cols[x];
            let (c0, c1) = (line[i.min(cw - 1)], line[(i + 1).min(cw - 1)]);
            let c = ((c0 * (256 - t) + c1 * t) >> 8).min(cap);
            let under = match (mrow, ux[x]) { (Some(r), Some(mx)) => r[mx] as u32, _ => 0 };
            px.copy_from_slice(&lut[((c * (255 - under) + 32767) / 65535) as usize]);
        }
    }
}

/// the same, the blur worked out a cell (`k` logical px) at a time
#[allow(clippy::too_many_arguments)]
fn paint_mask_fine(out: &mut [u8], bw: u32, bh: u32, k: f32, p: f32, l: &Look, alpha: f32, m: &Mask) {
    let (gw, gh) = (bw as usize, bh as usize);
    // (how much of each of its pixels the shape covers, where it casts: the look's distance on)
    let mut cov = cover(m, gw, gh, k, p);
    if !l.hard { soften(&mut cov, gw, gh, (l.blur / 2.0 / k).max(0.3)); }
    let a = (l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // (a thin line of text covers little of the blur round it: stronger, or it hardly shows)
    let gain = if l.hard { 1.0 } else { GAIN };
    // (the shape's own pixel under each cell's middle, if there is one: found once a column and
    // once a row)
    let under_at = |n: usize, d: f32, len: usize| -> Vec<Option<usize>> {
        (0..n).map(|i| { let v = ((i as f32 + 0.5) * k - p + d).floor(); (v >= 0.0 && v < len as f32).then_some(v as usize) }).collect()
    };
    let (ux, uy) = (under_at(gw, l.dx, m.w), under_at(gh, l.dy, m.h));
    let (b, g, r) = (l.rgb.2 as u32, l.rgb.1 as u32, l.rgb.0 as u32);
    for y in 0..gh {
        let mrow = uy[y].map(|my| &m.a[my * m.w..(my + 1) * m.w]);
        let crow = &cov[y * gw..(y + 1) * gw];
        for (x, px) in out[y * gw * 4..(y + 1) * gw * 4].chunks_exact_mut(4).enumerate() {
            let under = match (mrow, ux[x]) { (Some(row), Some(mx)) => row[mx] as f32 / 255.0, _ => 0.0 };
            let v = ((crow[x] * gain).min(1.0) * (1.0 - under) * a * 255.0).round() as u32;
            px.copy_from_slice(&[(b * v / 255) as u8, (g * v / 255) as u8, (r * v / 255) as u8, v as u8]);
        }
    }
}
/// how much stronger a soft shape's shadow is than its blur alone
const GAIN: f32 = 1.8;

/// A shape's soft shadow at its picture's own size (`s` pixels a logical px), for where the shadow
/// is drawn in one picture with what casts it (the lock screen, the widget editor). `out` (`ow` ×
/// `oh`, B, G, R, A premultiplied) gets all of it: the shape `face` (`fw` × `fh`, premultiplied)
/// lies at (`room`, `room`) in it. The blur is worked out four logical px a cell and stretched (a
/// blur loses nothing by it), then cut by the face's own pixels: nothing under the shape itself.
/// (It used to be blurred a logical pixel a cell and stretched by the picture library: 30 ms for a
/// clock whose hand moves every frame, so the lock screen crawled with a glow on)
#[allow(clippy::too_many_arguments)]
pub fn paint_under(out: &mut [u8], ow: usize, oh: usize, room: i32, face: &[u8], fw: usize, fh: usize, s: usize, l: &Look) {
    let _t = crate::prof::Part::new(&crate::prof::SHADOW_NS);
    if out.len() < ow * oh * 4 || face.len() < fw * fh * 4 || ow == 0 || oh == 0 { return; }
    let s = s.max(1);
    let m = mask_make(face, fw, fh, s);
    let p = pad(l);
    const K: usize = 4;
    let (gw, gh) = (((m.w as f32 + 2.0 * p) / K as f32).ceil() as usize + 1, ((m.h as f32 + 2.0 * p) / K as f32).ceil() as usize + 1);
    let mut cov = cover(&m, gw, gh, K as f32, p);
    soften(&mut cov, gw, gh, (l.blur / 2.0 / K as f32).max(0.3));
    let most = l.alpha.clamp(0.0, 1.0);
    let a = most * GAIN;
    // (a pixel of `out` in the blur's cells: the caster sits the look's distance from the face,
    // the blur's picture `p` logical px before the caster. `per` pixels a cell; cell 0's middle
    // is at pixel `-x0`)
    let per = s * K;
    let start = |d: f32| 0.5 - room as f32 + (p - d) * s as f32 - 0.5 * per as f32;
    // (across: every cell's pixels lie the same way between it and the next, so how far each is
    // on its way (in 256ths) is worked out once, for one cell)
    let x0 = start(l.dx);
    let first = (-x0).ceil() as i64;
    let ts: Vec<u32> = (0..per).map(|j| (((j as f32 + first as f32 + x0) / per as f32).clamp(0.0, 0.999) * 256.0) as u32).collect();
    let y0 = start(l.dy);
    // (the shadow's four bytes for each strength, in its colour)
    let lut: Vec<[u8; 4]> = (0..256u32).map(|v| [(l.rgb.2 as u32 * v / 255) as u8, (l.rgb.1 as u32 * v / 255) as u8, (l.rgb.0 as u32 * v / 255) as u8, v as u8]).collect();
    // (a row of cells as whole numbers, all of it 65535, a clear cell past its end; and the row
    // of pixels made from it)
    let mut line = vec![0u32; gw + 1];
    let mut cs = vec![0u32; ow];
    for y in 0..oh {
        let row = &mut out[y * ow * 4..(y + 1) * ow * 4];
        // (this row of pixels between two rows of cells; past the last: nothing)
        let cy = ((y as f32 + y0) / per as f32).max(0.0);
        let j0 = cy.floor() as usize;
        if j0 >= gh { row.fill(0); continue; }
        let ty = cy - j0 as f32;
        let top = &cov[j0 * gw..(j0 + 1) * gw];
        if j0 + 1 < gh { let bot = &cov[(j0 + 1) * gw..(j0 + 2) * gw]; for ((o, t), b) in line.iter_mut().zip(top).zip(bot) { *o = (((t + (b - t) * ty) * a).min(most) * 65535.0) as u32; } }
        else { for (o, t) in line.iter_mut().zip(top) { *o = ((t * (1.0 - ty) * a).min(most) * 65535.0) as u32; } }
        // (across: before the first cell's middle its own strength, then cell by cell)
        let lead = first.clamp(0, ow as i64) as usize;
        cs[..lead].fill(line[0]);
        let mut i = if first < 0 { (-first) as usize / per } else { 0 };
        let mut done = lead;
        while i < gw {
            let xa = first + (i * per) as i64;
            if xa >= ow as i64 { break; }
            let (from, to) = (xa.max(0) as usize, ((xa + per as i64).max(0) as usize).min(ow));
            let (c0, c1) = (line[i], line[i + 1]);
            for (o, t) in cs[from..to].iter_mut().zip(&ts[(from as i64 - xa) as usize..]) { *o = (c0 * (256 - t) + c1 * t) >> 8; }
            done = to;
            i += 1;
        }
        cs[done..].fill(0);
        // (the face's row here, if it reaches this far: its pixels cut the shadow under them)
        let fy = y as i32 - room;
        let frow = (fy >= 0 && (fy as usize) < fh).then(|| &face[fy as usize * fw * 4..(fy as usize + 1) * fw * 4]);
        let (f0, f1) = match frow { Some(_) => ((room.max(0) as usize).min(ow), (room.max(0) as usize + fw).min(ow)), None => (ow, ow) };
        for (px, c) in row[..f0 * 4].chunks_exact_mut(4).zip(&cs[..f0]) { px.copy_from_slice(&lut[((c * 255 + 32768) >> 16) as usize]); }
        if let Some(f) = frow {
            for ((px, c), fp) in row[f0 * 4..f1 * 4].chunks_exact_mut(4).zip(&cs[f0..f1]).zip(f.chunks_exact(4)) {
                px.copy_from_slice(&lut[((c * (255 - fp[3] as u32) + 32768) >> 16) as usize]);
            }
            for (px, c) in row[f1 * 4..].chunks_exact_mut(4).zip(&cs[f1..]) { px.copy_from_slice(&lut[((c * 255 + 32768) >> 16) as usize]); }
        }
    }
}

/// how far round the box the shadow reaches (logical px)
pub fn pad(l: &Look) -> f32 { (l.blur * 1.2 + l.dx.abs().max(l.dy.abs()) + 2.0).ceil() }

/// a menu's shadow: its surface and what it was last drawn for
pub struct Shadow {
    /// under its parent as a subsurface (None: a surface of its own, `own`)
    pub sub: Option<wayland_client::protocol::wl_subsurface::WlSubsurface>,
    pub surface: wayland_client::protocol::wl_surface::WlSurface,
    pub viewport: Option<wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport>,
    pub pool: smithay_client_toolkit::shm::slot::SlotPool,
    pub drawn: String,
    pub at: (i32, i32),
    /// how big its picture is shown (logical): stretched with the menu while that's drawn smaller
    pub dest: (i32, i32),
    /// a layer surface of its own, kept where its parent is (Hyprland)
    pub own: Option<std::rc::Rc<std::cell::RefCell<Link>>>,
}
impl Shadow {
    /// gone with its parent
    pub fn destroy(self) {
        if let Some(v) = self.viewport { v.destroy(); }
        if let Some(sub) = self.sub { sub.destroy(); self.surface.destroy(); }
    }
}

// ── a shadow on a layer surface of its own ──
//
// Hyprland draws a layer surface's subsurfaces no further than the surface's own right and bottom
// edges: one reaching past them is squeezed to end there (its SurfacePassElement, squishOversized).
// A shadow reaches past all four, so there it came out small, up and to the left of what cast it.
// On Hyprland the shadow is a layer surface of its own instead, made just before its parent (so it
// is right under it) and told to sit where the parent does: a layer surface's place follows from
// its anchors, size and margins alone, so the parent's are remembered (`Placed`) and the shadow's
// worked out from them.

use crate::ExactBuffer as _;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, Layer, LayerSurface};
use smithay_client_toolkit::shell::WaylandSurface;

/// shadows as layer surfaces of their own? (Hyprland; MONOLITH_SHADOW_LAYERS=1 or 0 to try either)
pub fn own_layers() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| match std::env::var("MONOLITH_SHADOW_LAYERS").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some(),
    })
}

/// where a layer surface was told to be: its anchors, size (0: stretched), margins (top, right,
/// bottom, left) and exclusive zone
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place { pub anchor: Anchor, pub size: (u32, u32), pub margin: (i32, i32, i32, i32), pub zone: i32 }

/// where a layer surface told to be at `p` has its top left on a `screen` (logical px), as the
/// compositor places it: in the room other things keep clear (`kept`: top, right, bottom, left)
/// unless it asked to ignore that (zone -1); against an edge it's anchored to, else in the middle
pub fn origin(p: &Place, screen: (i32, i32), kept: (i32, i32, i32, i32)) -> (i32, i32) {
    let (x0, y0, bw, bh) = if p.zone == -1 { (0, 0, screen.0, screen.1) } else { (kept.3, kept.0, screen.0 - kept.3 - kept.1, screen.1 - kept.0 - kept.2) };
    let axis = |start: bool, end: bool, s: i32, m0: i32, m1: i32, b: i32| if s == 0 { m0 } else if start && !end { m0 } else if end && !start { b - s - m1 } else { b / 2 - s / 2 };
    let a = p.anchor;
    (x0 + axis(a.contains(Anchor::LEFT), a.contains(Anchor::RIGHT), p.size.0 as i32, p.margin.3, p.margin.1, bw),
     y0 + axis(a.contains(Anchor::TOP), a.contains(Anchor::BOTTOM), p.size.1 as i32, p.margin.0, p.margin.2, bh))
}

/// what a shadow's own surface is told so its picture lands `at` in its parent: anchors, size,
/// margins, and the clear room before the picture (logical; along an axis the parent is centred on,
/// a surface can only be centred too: it's made as much longer on the far side as its picture is
/// off the parent's middle)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout { pub anchor: Anchor, pub size: (u32, u32), pub margin: (i32, i32, i32, i32), pub pad: (i32, i32), pub zone: i32 }

/// one axis. The parent: anchored at its start and/or end, `s` long (0: stretched), margins `m0`
/// and `m1`. The picture: `d` long, starting `a` from the parent's start, room for it kept in
/// steps of `unit`. → (anchored at the start, at the end, margin at the start, at the end, clear
/// room before the picture, after it)
fn axis(start: bool, end: bool, s: i32, m0: i32, m1: i32, a: i32, d: i32, unit: i32) -> (bool, bool, i32, i32, i32, i32) {
    if s == 0 || (start && !end) { return (true, false, m0 + a, 0, 0, 0); }
    if end && !start { return (false, true, 0, m1 + s - a - d, 0, 0); }
    // (centred, as its parent: twice as far as its middle is off the parent's, added on the far side)
    let off = 2 * a + d - s;
    // (room in whole steps; half a step or less off the middle is left: a pixel at most)
    let room = ((off.abs() as f32 / unit.max(1) as f32 + 0.499).floor() as i32) * unit.max(1);
    if off > 0 { (false, false, 0, 0, room, 0) } else { (false, false, 0, 0, 0, room) }
}

/// the shadow's own surface for a picture `dest` big at `at` in a parent placed as `p`
pub fn layout(p: &Place, at: (i32, i32), dest: (i32, i32), unit: (i32, i32)) -> Layout {
    let (al, ar, ml, mr, px0, px1) = axis(p.anchor.contains(Anchor::LEFT), p.anchor.contains(Anchor::RIGHT), p.size.0 as i32, p.margin.3, p.margin.1, at.0, dest.0, unit.0);
    let (at_, ab, mt, mb, py0, py1) = axis(p.anchor.contains(Anchor::TOP), p.anchor.contains(Anchor::BOTTOM), p.size.1 as i32, p.margin.0, p.margin.2, at.1, dest.1, unit.1);
    let mut anchor = Anchor::empty();
    if al { anchor |= Anchor::LEFT; }
    if ar { anchor |= Anchor::RIGHT; }
    if at_ { anchor |= Anchor::TOP; }
    if ab { anchor |= Anchor::BOTTOM; }
    // (a parent that keeps room for itself sits against the screen's edge: the shadow measures
    // from the whole screen too, not from what's left once that room is taken)
    Layout { anchor, size: ((dest.0 + px0 + px1).max(1) as u32, (dest.1 + py0 + py1).max(1) as u32), margin: (mt, mr, mb, ml), pad: (px0, py0), zone: if p.zone == 0 { 0 } else { -1 } }
}

/// a shadow's own layer surface
pub struct Own {
    pub layer: LayerSurface,
    pub viewport: Option<wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport>,
    /// its first configure has come: a picture may be attached
    pub ready: bool,
    /// the picture's place in the parent and its size, and the room kept in steps of this
    rect: Option<((i32, i32), (i32, i32), (i32, i32))>,
    sent: Option<Layout>,
    /// drawn before the surface was ready: attached once it is
    waiting: Option<smithay_client_toolkit::shm::slot::Buffer>,
}
impl Own {
    pub fn new(layer: LayerSurface, viewport: Option<wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport>) -> Own { Own { layer, viewport, ready: false, rect: None, sent: None, waiting: None } }
}

/// a parent's place and its shadow's surface, shared by the two
pub struct Link { pub place: Place, pub own: Option<Own> }
impl Link {
    /// the shadow's surface told where to be (said with its next commit); the layout it has now
    fn tell(&mut self) -> Option<Layout> {
        let place = self.place;
        let own = self.own.as_mut()?;
        let (at, dest, unit) = own.rect?;
        let lay = layout(&place, at, dest, unit);
        if own.sent != Some(lay) {
            own.layer.set_anchor(lay.anchor);
            own.layer.set_size(lay.size.0, lay.size.1);
            own.layer.set_margin(lay.margin.0, lay.margin.1, lay.margin.2, lay.margin.3);
            own.layer.set_exclusive_zone(lay.zone);
            if let Some(v) = &own.viewport { v.set_destination(lay.size.0 as i32, lay.size.1 as i32); }
            own.sent = Some(lay);
        }
        Some(lay)
    }
    /// the parent was told to be somewhere else: its shadow goes with it, at once
    fn moved(&mut self) {
        let before = self.own.as_ref().and_then(|o| o.sent);
        if self.tell() != before { if let Some(o) = &self.own { o.layer.commit(); } }
    }
    /// the shadow's surface may be drawn on (its first configure): what was drawn meanwhile shows
    pub fn configured(&mut self) {
        let Some(own) = &mut self.own else { return };
        own.ready = true;
        if let Some(b) = own.waiting.take() {
            let s = own.layer.wl_surface();
            let _ = b.attach_to(s);
            s.damage_buffer(0, 0, i32::MAX, i32::MAX);
            own.layer.commit();
        }
    }
    pub fn is(&self, id: &wayland_client::backend::ObjectId) -> bool {
        use wayland_client::Proxy;
        self.own.as_ref().is_some_and(|o| &o.layer.wl_surface().id() == id)
    }
}

/// a layer surface that remembers where it was told to be, so its shadow can be told the same.
/// Used as the layer surface it holds; only what places it goes through here
pub struct Placed { inner: LayerSurface,
    /// a window of its own instead (Settings as an app: setapp.rs), which the desktop places; the layer is never shown then
    app: Option<smithay_client_toolkit::shell::xdg::window::Window>, pub link: std::rc::Rc<std::cell::RefCell<Link>>,
    /// shown smaller than it's drawn (a big menu on a small screen: fit_of): its size and place
    /// are given as drawn, and go to the screen this much smaller, its picture shrunk to that
    zoom: std::rc::Rc<std::cell::RefCell<(f32, Option<wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport>)>> }
impl Placed {
    pub fn new(inner: LayerSurface, own: Option<Own>) -> Placed { Placed::over(inner, None, own) }
    pub fn window(unused: LayerSurface, w: smithay_client_toolkit::shell::xdg::window::Window) -> Placed { Placed::over(unused, Some(w), None) }
    pub fn win(&self) -> Option<&smithay_client_toolkit::shell::xdg::window::Window> { self.app.as_ref() }
    pub fn wl_surface(&self) -> &wayland_client::protocol::wl_surface::WlSurface { match &self.app { Some(w) => w.wl_surface(), None => self.inner.wl_surface() } }
    pub fn commit(&self) { match &self.app { Some(w) => w.commit(), None => self.inner.commit() } }
    fn over(inner: LayerSurface, app: Option<smithay_client_toolkit::shell::xdg::window::Window>, own: Option<Own>) -> Placed {
        Placed { inner, app, link: std::rc::Rc::new(std::cell::RefCell::new(Link { place: Place { anchor: Anchor::empty(), size: (0, 0), margin: (0, 0, 0, 0), zone: 0 }, own })), zoom: std::rc::Rc::new(std::cell::RefCell::new((1.0, None))) }
    }
    /// shown `k` of its size from now on (through a viewport; without one it stays as it is)
    pub fn zoom(&self, k: f32, v: Option<wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport>) { if v.is_some() && k < 1.0 { *self.zoom.borrow_mut() = (k, v); } }
    fn k(&self) -> f32 { self.zoom.borrow().0 }
    fn placed(&self, f: impl FnOnce(&mut Place)) { let mut l = self.link.borrow_mut(); f(&mut l.place); l.moved(); }
    pub fn set_anchor(&self, a: Anchor) { self.inner.set_anchor(a); self.placed(|p| p.anchor = a); }
    pub fn set_size(&self, w: u32, h: u32) {
        let k = self.k();
        let (w, h) = if k < 1.0 {
            let (w, h) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
            if let Some(v) = &self.zoom.borrow().1 { v.set_destination(w as i32, h as i32); }
            (w, h)
        } else { (w, h) };
        self.inner.set_size(w, h); self.placed(|p| p.size = (w, h));
    }
    pub fn set_margin(&self, top: i32, right: i32, bottom: i32, left: i32) {
        let k = self.k();
        let z = |v: i32| if k < 1.0 { (v as f32 * k).round() as i32 } else { v };
        let (top, right, bottom, left) = (z(top), z(right), z(bottom), z(left));
        self.inner.set_margin(top, right, bottom, left); self.placed(|p| p.margin = (top, right, bottom, left));
    }
    pub fn set_exclusive_zone(&self, z: i32) { self.inner.set_exclusive_zone(z); self.placed(|p| p.zone = z); }
    /// to another layer: its shadow too
    pub fn set_layer(&self, l: Layer) {
        self.inner.set_layer(l);
        if let Some(o) = &self.link.borrow().own { o.layer.set_layer(l); o.layer.commit(); }
    }
}
impl std::ops::Deref for Placed { type Target = LayerSurface; fn deref(&self) -> &LayerSurface { &self.inner } }
impl Clone for Placed { fn clone(&self) -> Placed { Placed { inner: self.inner.clone(), app: self.app.clone(), link: self.link.clone(), zoom: self.zoom.clone() } } }
impl PartialEq<LayerSurface> for Placed { fn eq(&self, o: &LayerSurface) -> bool { &self.inner == o } }
impl PartialEq for Placed { fn eq(&self, o: &Placed) -> bool { self.inner == o.inner } }

/// A menu's picture on its way in or out: drawn `sx` by `sy` of its size about the middle of its
/// surface (`cx`, `cy`, logical) and moved `dy` down (draw::anim_box). Its shadow goes with it:
/// the same picture of the shadow, stretched and moved the same way (nothing drawn again), so it
/// stays under the menu instead of standing at its full size round a smaller one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move { pub sx: f32, pub sy: f32, pub dy: f32, pub cx: f32, pub cy: f32 }

/// `mv` for a box from `y`, `h` tall, in a surface `surf_h` tall: a menu sliding in is cut off at
/// its surface's edge, so its shadow stops there too (the box from where the menu shows to where
/// it's cut, not past the edge with a gap of bare screen in it)
pub fn clipped(mv: Move, (y, h): (f32, f32), surf_h: f32) -> Move {
    if h <= 0.0 { return mv; }
    let at = |v: f32| mv.cy + (v - mv.cy) * mv.sy + mv.dy;
    let (top, bot) = (at(y).max(0.0), at(y + h).min(surf_h));
    if bot <= top { return mv; }
    let sy = (bot - top) / h;
    Move { sy, dy: top - mv.cy - (y - mv.cy) * sy, ..mv }
}

/// where a shadow's picture goes and how big it's shown: its place and size under the box at
/// rest (`at`, `size`, logical), as `mv` has the menu now
pub fn moved(at: (f32, f32), size: (f32, f32), mv: Option<Move>) -> ((i32, i32), (i32, i32)) {
    let (a, d) = match mv {
        Some(m) => ((m.cx + (at.0 - m.cx) * m.sx, m.cy + (at.1 - m.cy) * m.sy + m.dy), (size.0 * m.sx, size.1 * m.sy)),
        None => (at, size),
    };
    ((a.0.round() as i32, a.1.round() as i32), ((d.0.round() as i32).max(1), (d.1.round() as i32).max(1)))
}

/// the normal distribution's share below `x` (sigmas): the blur's falloff, quickly
fn cdf(x: f32) -> f32 { 0.5 * (1.0 + (0.797_884_6 * (x + 0.044_715 * x * x * x)).tanh()) }

/// the shadow's picture: `bw` x `bh` pixels covering the box (`w` x `h`, corners `r`, logical) and
/// `p` round it, each pixel `k` logical px; B, G, R, A, premultiplied
#[allow(clippy::too_many_arguments)]
pub fn paint(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32) { paint_cut(out, bw, bh, k, w, h, r, p, l, alpha, None) }

/// the same, kept only below the line `cut.0` (in the picture, logical px) when `cut.1`, or above
/// it (faded over a few px): a bar at a screen's edge casts it away from the edge alone
#[allow(clippy::too_many_arguments)]
pub fn paint_cut(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32, cut: Option<(f32, bool)>) { paint_shape(out, bw, bh, k, w, h, r, p, l, alpha, cut, None) }

/// a bar grown out of a screen's edge (`bottom`: the bottom one): its body with round corners away
/// from the edge, and an ear each side `e` across curving its side into the edge (0: none)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge { pub e: f32, pub bottom: bool }

/// how far (x, y) is outside that bar (negative: inside), the bar `w` x `h` with its ears, corners
/// `r`; it goes on past the edge (nothing of that is on screen)
fn edge_sdf(x: f32, y: f32, w: f32, h: f32, r: f32, ed: Edge) -> f32 {
    let y = if ed.bottom { h - y } else { y };
    let e = ed.e.max(0.0);
    let far = 4.0 * (w + h);
    // the body: from far past the edge down to its round corners
    let (cx, cy, hx, hy) = (w / 2.0, (h - far) / 2.0, (w / 2.0 - e).max(1.0), (h + far) / 2.0);
    let r = r.min(hx).min(hy).max(0.0);
    let (qx, qy) = ((x - cx).abs() - (hx - r), (y - cy).abs() - (hy - r));
    let body = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    if e < 0.5 { return body; }
    // an ear: its corner square less the quarter circle hollowed out of it
    let ear = |x0: f32, mx: f32| {
        let (bx, by) = ((x - (x0 + e / 2.0)).abs() - e / 2.0, (y - e / 2.0).abs() - e / 2.0);
        let sq = (bx.max(0.0).powi(2) + by.max(0.0).powi(2)).sqrt() + bx.max(by).min(0.0);
        sq.max(e - ((x - mx).powi(2) + (y - e).powi(2)).sqrt())
    };
    body.min(ear(0.0, 0.0)).min(ear(w - e, w))
}

/// the bars' shadows as they were last worked out (how much of it is at each pixel), a few of them
type EdgeKey = (u32, u32, [u32; 9], bool);
thread_local! { static EDGES: std::cell::RefCell<Vec<(EdgeKey, Vec<f32>)>> = const { std::cell::RefCell::new(Vec::new()) }; }

/// that bar's shape blurred: `gw` x `gh` cells, each `k` logical px, the bar `p` in from the corner
#[allow(clippy::too_many_arguments)]
fn edge_blur(gw: usize, gh: usize, k: f32, w: f32, h: f32, r: f32, p: f32, sigma: f32, ed: Edge) -> Vec<f32> {
    let mut cov = vec![0.0f32; gw * gh];
    for y in 0..gh { for x in 0..gw {
        let mut n = 0u32;
        for sy in 0..3 { for sx in 0..3 {
            let (px, py) = ((x as f32 + (sx as f32 + 0.5) / 3.0) * k, (y as f32 + (sy as f32 + 0.5) / 3.0) * k);
            if edge_sdf(px - p, py - p, w, h, r, ed) < 0.0 { n += 1; }
        } }
        cov[y * gw + x] = n as f32 / 9.0;
    } }
    let sg = (sigma / k).max(0.3);
    let rad = (sg * 3.0).ceil() as i32;
    let kern: Vec<f32> = (-rad..=rad).map(|i| (-(i * i) as f32 / (2.0 * sg * sg)).exp()).collect();
    let sum: f32 = kern.iter().sum();
    let mut tmp = vec![0.0f32; gw * gh];
    // (across: nothing past the picture's sides)
    for y in 0..gh { for x in 0..gw as i32 {
        let mut a = 0.0;
        for (j, kv) in kern.iter().enumerate() { let xx = x + j as i32 - rad; if xx >= 0 && xx < gw as i32 { a += cov[y * gw + xx as usize] * kv; } }
        tmp[y * gw + x as usize] = a / sum;
    } }
    // (down: the picture's first and last rows go on past it, as the bar does past the edge)
    for y in 0..gh as i32 { for x in 0..gw {
        let mut a = 0.0;
        for (j, kv) in kern.iter().enumerate() { let yy = (y + j as i32 - rad).clamp(0, gh as i32 - 1); a += tmp[yy as usize * gw + x] * kv; }
        cov[y as usize * gw + x] = a / sum;
    } }
    cov
}

/// the same again, or with `edge` the shadow of a bar at a screen's edge in its real shape (its
/// ears and all: the shadow goes round its corners and up its sides, nothing cut off)
#[allow(clippy::too_many_arguments)]
pub fn paint_shape(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32, cut: Option<(f32, bool)>, edge: Option<Edge>) {
    let _t = crate::prof::Part::new(&crate::prof::SHADOW_NS);
    let (hx, hy) = (w / 2.0, h / 2.0);
    // (the picture is already set this far down and across: the shadow's box sits in its middle,
    // the menu's own box back by as much)
    let (mx, my) = (p + hx, p + hy);
    // (a bar at an edge runs on past it: its corners as round as its whole height, not half, as
    // it's drawn. Half made the shadow's corners squarer than the bar's: a pale wedge between)
    let r = if edge.is_some() { r.min(hx).min(h) } else { r.min(hx).min(hy) }.max(0.0);
    let sigma = (l.blur / 2.0).max(0.5);
    let a = (l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // (the box the shadow is cast by, where the menu itself is: only outside it is drawn)
    let (ox, oy) = (p + hx - l.dx, p + hy - l.dy);
    // (a bar at an edge, soft: its shape really blurred. Measured from its outline alone, as a box's
    // is, the thin tips of its ears cast as much as its whole body: dark in the hollows under them)
    // (blurred at a quarter of the size, as it's soft, and read smoothly between: only its cut along
    // the bar is as fine as the picture. Kept with that cut, for the next step of a fade)
    if let Some(ed) = edge.filter(|_| !l.hard && cut.is_none()) {
        let key = (bw, bh, [k, w, h, r, p, sigma, l.dx, l.dy, ed.e].map(f32::to_bits), ed.bottom);
        let lay = |m: &[f32], out: &mut [u8]| for (o, c) in out.chunks_exact_mut(4).zip(m) {
            let v = (a * c * 255.0).round() as u32;
            o.copy_from_slice(&[(l.rgb.2 as u32 * v / 255) as u8, (l.rgb.1 as u32 * v / 255) as u8, (l.rgb.0 as u32 * v / 255) as u8, v as u8]);
        };
        if EDGES.with(|e| e.borrow().iter().find(|e| e.0 == key).map(|e| lay(&e.1, out)).is_some()) { return; }
        let g = (4.0 / k).max(1.0);
        let (gw, gh) = ((bw as f32 / g).ceil() as usize + 1, (bh as f32 / g).ceil() as usize + 1);
        let soft = edge_blur(gw, gh, k * g, w, h, r, p, sigma, ed);
        let at = |x: usize, y: usize| soft[y.min(gh - 1) * gw + x.min(gw - 1)];
        let mut m = vec![0.0f32; (bw * bh) as usize];
        for y in 0..bh as usize { for x in 0..bw as usize {
            let (px, py) = ((x as f32 + 0.5) * k, (y as f32 + 0.5) * k);
            let outside = (edge_sdf(px - (ox - hx), py - (oy - hy), w, h, r, ed) / k + 0.5).clamp(0.0, 1.0);
            if outside <= 0.0 { continue; }
            let (gx, gy) = (((x as f32 + 0.5) / g - 0.5).max(0.0), ((y as f32 + 0.5) / g - 0.5).max(0.0));
            let (ix, iy, fx, fy) = (gx as usize, gy as usize, gx.fract(), gy.fract());
            let c = (at(ix, iy) * (1.0 - fx) + at(ix + 1, iy) * fx) * (1.0 - fy) + (at(ix, iy + 1) * (1.0 - fx) + at(ix + 1, iy + 1) * fx) * fy;
            m[y * bw as usize + x] = c * outside;
        } }
        lay(&m, out);
        EDGES.with(|e| { let mut e = e.borrow_mut(); if e.len() >= 4 { e.remove(0); } e.push((key, m)); });
        return;
    }
    let blurred: Option<Vec<f32>> = edge.filter(|_| !l.hard).map(|ed| edge_blur(bw as usize, bh as usize, k, w, h, r, p, sigma, ed));
    let sdf = |px: f32, py: f32, cx: f32, cy: f32| {
        if let Some(ed) = edge { return edge_sdf(px - (cx - hx), py - (cy - hy), w, h, r, ed); }
        let (qx, qy) = ((px - cx).abs() - (hx - r), (py - cy).abs() - (hy - r));
        let (ax, ay) = (qx.max(0.0), qy.max(0.0));
        (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
    };
    for y in 0..bh {
        for x in 0..bw {
            let (px, py) = ((x as f32 + 0.5) * k, (y as f32 + 0.5) * k);
            // (the menu's own box: nothing under it; softly at its edge, at this size)
            let outside = (sdf(px, py, ox, oy) / k + 0.5).clamp(0.0, 1.0);
            let i = ((y * bw + x) * 4) as usize;
            // (under the box, most of the picture: clear, with none of the blur worked out for it)
            if outside <= 0.0 { out[i..i + 4].fill(0); continue; }
            let d = sdf(px, py, mx, my);
            let cover = if let Some(b) = &blurred { b[(y * bw + x) as usize] } else if l.hard { (0.5 - d / k).clamp(0.0, 1.0) } else { cdf(-d / sigma) };
            let keep = match cut { Some((line, below)) => { let d = if below { py - line } else { line - py }; (d / 6.0).clamp(0.0, 1.0) } None => 1.0 };
            let v = (a * cover * outside * keep * 255.0).round() as u32;
            out[i] = (l.rgb.2 as u32 * v / 255) as u8;
            out[i + 1] = (l.rgb.1 as u32 * v / 255) as u8;
            out[i + 2] = (l.rgb.0 as u32 * v / 255) as u8;
            out[i + 3] = v as u8;
        }
    }
}

/// A box's soft shadow a logical px a pixel, cut out exactly along the box as it's drawn (`sn`: its
/// corners eased into the sides, draw::smooth_corner; `chamfer`: the style cuts one corner, this big). At a
/// quarter of the size and stretched the hole ended two or three px off the box, and it was cut
/// round where the box's corners reach further: a pale line round every menu on a light
/// wallpaper, widest at its corners. Only the corners are worked out a pixel at a time: along
/// the sides every pixel is the one beside it
#[allow(clippy::too_many_arguments)]
fn paint_box(out: &mut [u8], bw: u32, bh: u32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32, chamfer: Option<f32>, sn: (f32, f32)) {
    let _t = crate::prof::Part::new(&crate::prof::SHADOW_NS);
    let (gw, gh) = (bw as usize, bh as usize);
    let (hx, hy) = (w / 2.0, h / 2.0);
    let r = r.min(hx).min(hy).max(0.0);
    let sigma = (l.blur / 2.0).max(0.5);
    let a = (l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let ((mx, my), (ox, oy)) = ((p + hx, p + hy), (p + hx - l.dx, p + hy - l.dy));
    let lut: Vec<[u8; 4]> = (0..256u32).map(|v| [(l.rgb.2 as u32 * v / 255) as u8, (l.rgb.1 as u32 * v / 255) as u8, (l.rgb.0 as u32 * v / 255) as u8, v as u8]).collect();
    let at = |x: usize, y: usize| -> [u8; 4] {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let outside = (crate::draw::box_sdf(px, py, ox, oy, hx, hy, chamfer.unwrap_or(r), chamfer.is_some(), sn) + 0.5).clamp(0.0, 1.0);
        if outside <= 0.0 { return [0; 4]; }
        let (qx, qy) = ((px - mx).abs() - (hx - r), (py - my).abs() - (hy - r));
        let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
        lut[(a * cdf(-d / sigma) * outside * 255.0).round() as usize]
    };
    // (where a side is straight for both boxes, the one that casts and the one cut out: from
    // `reach` past the corner. Nothing straight on a small box: all of it by the pixel)
    let straight = |n: usize, len: f32, off: f32| -> (usize, usize) {
        let reach = r.max(sn.0).max(chamfer.unwrap_or(0.0)) + off.abs() + 2.0;
        let (from, to) = ((p + reach).ceil() as usize, (p + len - reach).floor().max(0.0) as usize);
        if from < to.min(n) { (from, to.min(n)) } else { (n, n) }
    };
    let ((x0, x1), (y0, y1)) = (straight(gw, w, l.dx), straight(gh, h, l.dy));
    let row_at = |y: usize, row: &mut [u8]| {
        for x in (0..x0).chain(x1..gw) { row[x * 4..x * 4 + 4].copy_from_slice(&at(x, y)); }
        if x0 < x1 { let c = at(x0, y); for px in row[x0 * 4..x1 * 4].chunks_exact_mut(4) { px.copy_from_slice(&c); } }
    };
    let line = gw * 4;
    for y in (0..(y0 + 1).min(gh)).chain(y1.max(y0 + 1)..gh) { row_at(y, &mut out[y * line..(y + 1) * line]); }
    for y in y0 + 1..y1.max(y0 + 1).min(gh) { out.copy_within(y0 * line..(y0 + 1) * line, y * line); }
}

/// the four strips round what's always clear in a box's shadow (`reach`: how far its corners go along
/// the sides). None: the box is too small to leave any out
fn ring(bw: i32, bh: i32, p: f32, (w, h): (f32, f32), (dx, dy): (f32, f32), reach: f32) -> Option<[(i32, i32, i32, i32); 4]> {
    let (x0, x1) = ((p - dx + 1.0).ceil() as i32, (p - dx + w - 1.0).floor() as i32);
    let (y0, y1) = ((p - dy + reach + 1.0).ceil() as i32, (p - dy + h - reach - 1.0).floor() as i32);
    (x0 > 0 && y0 > 0 && x1 > x0 && y1 > y0 && x1 < bw && y1 < bh).then_some([(0, 0, bw, y0), (0, y1, bw, bh - y1), (0, y0, x0, y1 - y0), (x1, y0, bw - x1, y1 - y0)])
}

/// the look with the shell's colours (they're stored with red and blue swapped: draw::c)
pub fn look_in(colors: &crate::palette::Colors) -> Option<Look> {
    let un = |c: tiny_skia::Color| ((c.blue() * 255.0).round() as u8, (c.green() * 255.0).round() as u8, (c.red() * 255.0).round() as u8);
    let (text, accent) = (un(colors.text), un(colors.accent));
    let dark = (text.0 as u32 + text.1 as u32 + text.2 as u32) > 380;
    look(text, accent, dark)
}

/// a shadow for this frame (sent with its parent's next commit, as a subsurface's is): under the
/// box (`rect`, logical, in the parent; corners `r`), as solid as `alpha`, as `l` says (None: none).
/// Drawn again only when the box, the look or how solid it is changed
pub fn frame(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>) { frame_cut(sh, rect, r, alpha, l, None) }

/// a widget's shadow shaped as what it draws (`m`: its mask, `rect`'s size)
pub fn frame_mask(sh: &mut Shadow, rect: (f32, f32, f32, f32), alpha: f32, l: Option<Look>, m: &Mask) { frame_any(sh, rect, 0.0, alpha, l, None, None, None, Some(m)) }

/// the same under a menu on its way in or out (`mv`: how its picture is drawn now)
pub fn frame_moved(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, mv: Option<Move>) { frame_shape(sh, rect, r, alpha, l, None, None, mv) }

/// the same, kept only below (`cut.1`) or above a line (`cut.0`, logical, in the parent)
pub fn frame_cut(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, cut: Option<(f32, bool)>) { frame_shape(sh, rect, r, alpha, l, cut, None, None) }

/// a bar at a screen's edge (`rect`: all of it, its ears too): its shadow in its real shape
pub fn frame_edge(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, edge: Edge) { frame_shape(sh, rect, r, alpha, l, None, Some(edge), None) }

#[allow(clippy::too_many_arguments)]
fn frame_shape(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, cut: Option<(f32, bool)>, edge: Option<Edge>, mv: Option<Move>) { frame_any(sh, rect, r, alpha, l, cut, edge, mv, None) }
/// a picture of its own there instead of a shadow (what joins a menu to the frame, joined.rs): `at` in
/// the parent, `dest` big (logical), at the screen's scale `sc`, so it's as sharp as the menu. Drawn
/// again only when `key` changed
pub fn frame_skirt(sh: &mut Shadow, at: (i32, i32), dest: (i32, i32), sc: i32, key: String, paint: impl FnOnce(&mut [u8], u32, u32)) {
    let (bw, bh) = (dest.0.max(1) * sc, dest.1.max(1) * sc);
    let lay = sh.own.as_ref().and_then(|link| { let mut link = link.borrow_mut(); if let Some(o) = &mut link.own { o.rect = Some((at, dest, (1, 1))); } link.tell() });
    if sh.own.is_none() && at != sh.at { if let Some(sub) = &sh.sub { sub.set_position(at.0, at.1); } }
    let was = sh.at;
    sh.at = at;
    let pad = lay.map_or((0, 0), |l| l.pad);
    let full = lay.map_or((bw, bh), |l| (l.size.0 as i32 * sc, l.size.1 as i32 * sc));
    let key = format!("skirt {bw} {bh} {sc} {pad:?} {full:?} {key}");
    if key == sh.drawn {
        if let Some(link) = &sh.own { if at != was { link.borrow().own.as_ref().inspect(|o| o.layer.commit()); } }
        return;
    }
    let Ok((buffer, canvas)) = sh.pool.buffer_exact(full.0, full.1, full.0 * 4, smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888) else { return };
    if full == (bw, bh) { paint(canvas, bw as u32, bh as u32); }
    else {
        let mut pic = vec![0u8; (bw * bh * 4) as usize];
        paint(&mut pic, bw as u32, bh as u32);
        canvas.fill(0);
        let (ox, oy, row) = ((pad.0 * sc).max(0) as usize, (pad.1 * sc).max(0) as usize, bw as usize * 4);
        for y in 0..bh as usize {
            let to = ((oy + y) * full.0 as usize + ox) * 4;
            if to + row <= canvas.len() { canvas[to..to + row].copy_from_slice(&pic[y * row..(y + 1) * row]); }
        }
    }
    sh.dest = dest;
    sh.drawn = key;
    if let Some(link) = &sh.own {
        let mut link = link.borrow_mut();
        let Some(own) = &mut link.own else { return };
        if own.viewport.is_none() { sh.surface.set_buffer_scale(sc); }
        if !own.ready { own.waiting = Some(buffer); own.layer.commit(); return; }
        own.waiting = None;
        let _ = buffer.attach_to(&sh.surface);
        sh.surface.damage_buffer(0, 0, full.0, full.1);
        own.layer.commit();
        return;
    }
    match &sh.viewport { Some(v) => v.set_destination(dest.0, dest.1), None => sh.surface.set_buffer_scale(sc) }
    let _ = buffer.attach_to(&sh.surface);
    sh.surface.damage_buffer(0, 0, bw, bh);
    sh.surface.commit();
}

/// from and to along the edge, the curve's size at each end, and how far it leans for each step out
pub type LeftAt = (f32, f32, (f32, f32, f32));
thread_local! { static LEFT_OPEN: std::cell::RefCell<Vec<LeftAt>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// where the shadow drawn next is left out: from and to along what casts it (logical), each end a
/// curve this wide. Until the guard goes
pub fn left_open(o: Vec<LeftAt>) -> LeftOpen { LEFT_OPEN.with(|c| *c.borrow_mut() = o); LeftOpen }
pub struct LeftOpen;
impl Drop for LeftOpen { fn drop(&mut self) { LEFT_OPEN.with(|c| c.borrow_mut().clear()); } }
/// a picture of a shadow (`bw` cells wide, `k` logical px each, its corner at `at` from what casts
/// it) with those left out: past the edge at `y`, going down or up from it
fn leave_open(px: &mut [u8], bw: u32, bh: u32, k: f32, at: (f32, f32), y: f32, up: bool, open: &[LeftAt]) {
    for &(a, b, (el, er, lean)) in open {
        // (leaning, it reaches past its opening, further the deeper: as far as the picture goes)
        let far = lean * bh as f32 * k;
        let (x0, x1) = ((((a + far.min(0.0) - at.0) / k).floor().max(0.0)) as usize, (((b + far.max(0.0) - at.0) / k).ceil().clamp(0.0, bw as f32)) as usize);
        for r in 0..bh as usize {
            let v = (at.1 + (r as f32 + 0.5) * k - y) * if up { -1.0 } else { 1.0 };
            for c in x0..x1.max(x0) {
                let u = at.0 + (c as f32 + 0.5) * k - lean * v.max(0.0);
                // (in the curves: only beyond the circle that makes them)
                let (u, e) = if u - a < b - u { (u - a, el) } else { (b - u, er) };
                let cov = if u >= e { 1.0 } else if v >= e || u <= 0.0 { 0.0 } else { (((e - v.max(0.0)).powi(2) + u * u).sqrt() - e + 0.5).clamp(0.0, 1.0) };
                if cov <= 0.0 { continue; }
                let i = (r * bw as usize + c) * 4;
                for p in &mut px[i..i + 4] { *p = (*p as f32 * (1.0 - cov)) as u8; }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn frame_any(sh: &mut Shadow, (x, y, w, h): (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, cut: Option<(f32, bool)>, edge: Option<Edge>, mv: Option<Move>, mask: Option<&Mask>) {
    let alpha = alpha.clamp(0.0, 1.0);
    // (a skirt was here, at the screen's scale: a shadow's is 1)
    if sh.viewport.is_none() && sh.drawn.starts_with("skirt") { sh.surface.set_buffer_scale(1); }
    let stretches = sh.viewport.is_some() || sh.own.as_ref().is_some_and(|o| o.borrow().own.as_ref().is_some_and(|o| o.viewport.is_some()));
    let Some(l) = l.filter(|_| alpha > 0.01 && w > 2.0 && h > 2.0) else {
        if !sh.drawn.is_empty() {
            match &sh.own {
                // (a layer surface without a picture is taken off the screen and has to be set up
                // anew: it keeps a clear one instead)
                Some(link) => {
                    let mut link = link.borrow_mut();
                    if let Some(own) = &mut link.own {
                        own.waiting = None;
                        if own.ready { if let Ok((buffer, canvas)) = sh.pool.buffer_exact(1, 1, 4, smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888) {
                            canvas[..4].fill(0);
                            if own.viewport.is_none() { own.layer.set_size(1, 1); own.sent = None; }
                            let _ = buffer.attach_to(&sh.surface);
                            sh.surface.damage_buffer(0, 0, 1, 1);
                            own.layer.commit();
                        } }
                    }
                }
                None => { sh.surface.attach(None, 0, 0); sh.surface.commit(); }
            }
            sh.drawn.clear();
        }
        return;
    };
    let p = pad(&l);
    // (a quarter of the size, stretched: a shadow is soft; a hard one as it is, as is any where
    // nothing can stretch it)
    // (a shape's own (a widget's digits, its words): a logical pixel a cell. At a quarter the
    // shadow was cut out under the shape a 4 px block at a time, and showed steps all round it)
    // (nor a bar's at an edge: cut out in 4 px blocks and stretched, it began a pixel or two away from
    // the bar's outline, a pale line all along it on a light wallpaper)
    // (nor a box's, a menu's or a card's: paint_box)
    let boxed = !l.hard && mask.is_none() && edge.is_none() && cut.is_none();
    let k = if l.hard || !stretches || mask.is_some() || edge.is_some() || boxed { 1.0 } else { 4.0 };
    let (chamfer, sn) = if boxed { let lk = crate::draw::look(); ((lk.chamfer && r > 1.5).then(|| (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4)), crate::draw::smooth_corner(r.min(w / 2.0).min(h / 2.0), w.min(h) / 2.0, lk.smooth)) } else { (None, (0.0, 2.0)) };
    let (bw, bh) = ((((w + 2.0 * p) / k).ceil() as u32).max(1), (((h + 2.0 * p) / k).ceil() as u32).max(1));
    // (where its picture's top left is under the box at rest; and now, under a menu drawn smaller
    // or moved: only with a viewport to stretch it by)
    let rest = ((x - p + l.dx).round() as i32, (y - p + l.dy).round() as i32);
    let (at, dest) = moved((rest.0 as f32, rest.1 as f32), (bw as f32 * k, bh as f32 * k), mv.filter(|_| stretches));
    let a = (alpha * 40.0).round() / 40.0;
    // (on a surface of its own: that told where to be, and how much clear room its picture has
    // before it, in the picture's own pixels)
    let unit = ((dest.0 as f32 / bw as f32).round().max(1.0) as i32, (dest.1 as f32 / bh as f32).round().max(1.0) as i32);
    let lay = sh.own.as_ref().and_then(|link| { let mut link = link.borrow_mut(); if let Some(o) = &mut link.own { o.rect = Some((at, dest, unit)); } link.tell() });
    let room = lay.map_or((0, 0, 0, 0), |lay| (lay.pad.0 / unit.0, lay.pad.1 / unit.1, (lay.size.0 as i32 - dest.0) / unit.0, (lay.size.1 as i32 - dest.1) / unit.1));
    if sh.own.is_none() && at != sh.at { if let Some(sub) = &sh.sub { sub.set_position(at.0, at.1); } }
    let was = (sh.at, sh.dest);
    sh.at = at;
    let open = LEFT_OPEN.with(|c| c.borrow().clone());
    let key = format!("{bw} {bh} {w:.1} {h:.1} {r:.1} {a:.3} {l:?} {cut:?} {edge:?} {room:?} {:?} {chamfer:?} {sn:?} {open:?}", mask.map(|m| m.hash));
    if key == sh.drawn {
        match &sh.own {
            // (the same picture somewhere else or another size: its surface was told, and says so)
            Some(link) => { if (at, dest) != was { sh.dest = dest; link.borrow().own.as_ref().inspect(|o| o.layer.commit()); } }
            // (the same picture, shown another size: said on a commit of its own, taken with the menu's)
            None => if dest != sh.dest { if let Some(v) = &sh.viewport { v.set_destination(dest.0, dest.1); sh.dest = dest; sh.surface.commit(); } }
        }
        return;
    }
    let at = rest;
    let (fw, fh) = (bw + room.2.max(0) as u32, bh + room.3.max(0) as u32);
    let Ok((buffer, canvas)) = sh.pool.buffer_exact(fw as i32, fh as i32, fw as i32 * 4, smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888) else { return };
    let need = (bw * bh * 4) as usize;
    // (the line in the picture: the picture's top is at `at` in the parent)
    let cut = cut.map(|(line, below)| (line - at.1 as f32, below));
    let up = edge.as_ref().is_some_and(|e| e.bottom);
    let (over, line) = ((at.0 as f32, at.1 as f32), if up { y } else { y + h });
    if (fw, fh) == (bw, bh) { match mask { Some(m) => paint_mask(&mut canvas[..need], bw, bh, k, p, &l, a, m), None if boxed => paint_box(&mut canvas[..need], bw, bh, w, h, r, p, &l, a, chamfer, sn), None => paint_shape(&mut canvas[..need], bw, bh, k, w, h, r, p, &l, a, cut, edge) } leave_open(&mut canvas[..need], bw, bh, k, over, line, up, &open); }
    else {
        // (with clear room round it: drawn by itself, then set in its place)
        let mut pic = vec![0u8; need];
        match mask { Some(m) => paint_mask(&mut pic, bw, bh, k, p, &l, a, m), None if boxed => paint_box(&mut pic, bw, bh, w, h, r, p, &l, a, chamfer, sn), None => paint_shape(&mut pic, bw, bh, k, w, h, r, p, &l, a, cut, edge) }
        canvas[..(fw * fh * 4) as usize].fill(0);
        let (ox, oy) = (room.0.max(0) as usize, room.1.max(0) as usize);
        leave_open(&mut pic, bw, bh, k, over, line, up, &open);
        for row in 0..bh as usize {
            let to = ((oy + row) * fw as usize + ox) * 4;
            canvas[to..to + bw as usize * 4].copy_from_slice(&pic[row * bw as usize * 4..(row + 1) * bw as usize * 4]);
        }
    }
    sh.dest = dest;
    // (the same box only fainter or stronger, a menu's fade: nothing was under it and nothing is, so
    // the ring round it is all that's sent)
    let bare = |k: &str| k.split(' ').enumerate().filter(|(i, _)| *i != 5).map(|(_, v)| v.to_string()).collect::<Vec<_>>();
    let ring = (boxed && !sh.drawn.is_empty() && bare(&sh.drawn) == bare(&key)).then(|| ring(bw as i32, bh as i32, p, (w, h), (l.dx, l.dy), r.max(sn.0).max(chamfer.unwrap_or(0.0)))).flatten();
    sh.drawn = key;
    if let Some(link) = &sh.own {
        let mut link = link.borrow_mut();
        let Some(own) = &mut link.own else { return };
        // (not set up yet: kept, and attached when it is)
        if !own.ready { own.waiting = Some(buffer); own.layer.commit(); return; }
        own.waiting = None;
        let _ = buffer.attach_to(&sh.surface);
        sh.surface.damage_buffer(0, 0, fw as i32, fh as i32);
        own.layer.commit();
        return;
    }
    if let Some(v) = &sh.viewport { v.set_destination(dest.0, dest.1); }
    let _ = buffer.attach_to(&sh.surface);
    match ring {
        Some(r) => for (x, y, w, h) in r { sh.surface.damage_buffer(x, y, w, h); },
        None => sh.surface.damage_buffer(0, 0, bw as i32, bh as i32),
    }
    sh.surface.commit();
}

#[cfg(test)]
mod open_test {
    use super::*;
    /// the bar's shadow stops where a card hangs from it: none between the card's sides, all of it
    /// past its curves, and in a curve only what's outside the card
    #[test]
    fn none_under_a_card() {
        let mut px = vec![200u8; 60 * 30 * 4];
        leave_open(&mut px, 60, 30, 1.0, (0.0, 0.0), 10.0, false, &[(10.0, 50.0, (8.0, 8.0, 0.0))]);
        let at = |x: usize, y: usize| px[(y * 60 + x) * 4 + 3];
        assert!((0..30).all(|y| at(20, y) == 0 && at(40, y) == 0));
        assert!((0..30).all(|y| at(8, y) == 200 && at(52, y) == 200));
        assert_eq!((at(17, 10), at(42, 10)), (0, 0));
        assert_eq!((at(11, 16), at(48, 16), at(12, 25)), (200, 200, 200));
        // (dragged: it leans, and the shadow is left out where it is then)
        let mut px = vec![200u8; 60 * 30 * 4];
        leave_open(&mut px, 60, 30, 1.0, (0.0, 0.0), 10.0, false, &[(10.0, 50.0, (8.0, 12.0, -0.5))]);
        let at = |x: usize, y: usize| px[(y * 60 + x) * 4 + 3];
        assert_eq!((at(20, 10), at(12, 28), at(30, 28)), (0, 0, 200));
        assert_eq!((at(6, 28), at(52, 12)), (200, 200));
    }
}

#[cfg(test)]
mod place_test {
    use super::*;
    /// where Hyprland puts a layer surface along one axis (its arrangeLayerArray), in bounds from 0
    fn put(bounds: i32, start: bool, end: bool, s: i32, m0: i32, m1: i32) -> i32 {
        if s == 0 { return m0; }
        if start && end { return bounds / 2 - s / 2; }
        if start { return m0; }
        if end { return bounds - s - m1; }
        bounds / 2 - s / 2
    }
    /// a menu's own place, for the glass: where the compositor puts it
    #[test]
    fn a_layer_is_where_the_compositor_puts_it() {
        let at = |anchor, size, margin, zone| origin(&Place { anchor, size, margin, zone }, (1920, 1080), (45, 0, 0, 0));
        assert_eq!(at(Anchor::TOP | Anchor::LEFT, (300, 400), (120, 0, 0, 640), -1), (640, 120));
        assert_eq!(at(Anchor::empty(), (400, 300), (0, 0, 0, 0), -1), (760, 390));
        assert_eq!(at(Anchor::RIGHT, (400, 1000), (0, 10, 0, 0), -1), (1510, 40));
        assert_eq!(at(Anchor::BOTTOM | Anchor::LEFT, (300, 400), (0, 0, 20, 50), -1), (50, 660));
        // (keeping to the room the bar leaves: below it)
        assert_eq!(at(Anchor::TOP | Anchor::LEFT, (300, 400), (10, 0, 0, 20), 0), (20, 55));
        for (a, s, m) in [(Anchor::TOP | Anchor::LEFT, (300u32, 400u32), (120, 0, 0, 640)), (Anchor::empty(), (400, 300), (0, 0, 0, 0)), (Anchor::RIGHT, (400, 1000), (0, 10, 0, 0))] {
            let o = at(a, s, m, -1);
            assert_eq!(o.0, put(1920, a.contains(Anchor::LEFT), a.contains(Anchor::RIGHT), s.0 as i32, m.3, m.1));
            assert_eq!(o.1, put(1080, a.contains(Anchor::TOP), a.contains(Anchor::BOTTOM), s.1 as i32, m.0, m.2));
        }
    }
    /// however the parent is anchored, the shadow's picture lands where it should under it
    #[test]
    fn a_shadow_is_put_under_its_parent() {
        let bounds = 1920;
        for (start, end) in [(true, false), (false, true), (false, false), (true, true)] {
            for s in [0, 370, 371] { for (m0, m1) in [(0, 0), (12, 0), (0, 12), (30, 8)] { for a in [-32, -26, 10] { for d in [436, 135] {
                if s == 0 && !(start && end) { continue; }
                let parent = put(bounds, start, end, s, m0, m1);
                let (ss, se, sm0, sm1, before, after) = axis(start, end, s, m0, m1, a, d, 1);
                let own = put(bounds, ss, se, d + before + after, sm0, sm1) + before;
                assert!((own - (parent + a)).abs() <= 1, "anchors {start} {end}, {s} long, margins {m0} {m1}: the picture at {own}, wanted {}", parent + a);
            } } } }
        }
    }
    /// a dock along the bottom, centred: the shadow's surface centred as it is, sitting lower by
    /// what the shadow reaches under it
    #[test]
    fn a_bottom_docks_shadow() {
        let p = Place { anchor: Anchor::BOTTOM, size: (370, 84), margin: (0, 0, 0, 0), zone: -1 };
        let lay = layout(&p, (-32, -26), (436, 136), (4, 4));
        assert_eq!(lay.anchor, Anchor::BOTTOM);
        assert_eq!(lay.size, (436, 136));
        assert_eq!(lay.margin, (0, 0, 84 + 26 - 136, 0));
        assert_eq!(lay.pad, (0, 0));
    }
}

#[cfg(test)]
mod move_test {
    use super::*;
    /// a menu zooming in about its middle has its shadow the same part smaller about the same
    /// middle; one sliding has it moved as far; at rest it's where it always was
    #[test]
    fn a_shadow_is_under_the_menu_as_drawn() {
        // (a 400 by 300 menu, its shadow's picture 40 out all round)
        let (at, size) = ((-40.0, -40.0), (480.0, 380.0));
        assert_eq!(moved(at, size, None), ((-40, -40), (480, 380)));
        assert_eq!(moved(at, size, Some(Move { sx: 1.0, sy: 1.0, dy: 0.0, cx: 200.0, cy: 150.0 })), ((-40, -40), (480, 380)));
        // (half the size: the picture's edges half as far from the middle)
        assert_eq!(moved(at, size, Some(Move { sx: 0.5, sy: 0.5, dy: 0.0, cx: 200.0, cy: 150.0 })), ((80, 55), (240, 190)));
        // (40 down, as a menu sliding up into place starts)
        assert_eq!(moved(at, size, Some(Move { sx: 1.0, sy: 1.0, dy: 40.0, cx: 200.0, cy: 150.0 })), ((-40, 0), (480, 380)));
        // (sliding up into place, 40 down: cut at the surface's bottom edge, the shadow's box from
        // 40 to 300 there, not from 40 to 340)
        let m = clipped(Move { sx: 1.0, sy: 1.0, dy: 40.0, cx: 200.0, cy: 150.0 }, (0.0, 300.0), 300.0);
        let (top, bot) = (m.cy + (0.0 - m.cy) * m.sy + m.dy, m.cy + (300.0 - m.cy) * m.sy + m.dy);
        assert!((top - 40.0).abs() < 0.01 && (bot - 300.0).abs() < 0.01, "{top} {bot}");
        // (a zoom stays inside its surface: left as it is)
        let z = Move { sx: 0.94, sy: 0.94, dy: 0.0, cx: 200.0, cy: 150.0 };
        let c = clipped(z, (0.0, 300.0), 300.0);
        assert!((c.sy - z.sy).abs() < 1e-4 && c.dy.abs() < 0.01);
        // (unfolding from a line: never nothing)
        assert_eq!(moved(at, size, Some(Move { sx: 0.96, sy: 0.0, dy: 0.0, cx: 200.0, cy: 150.0 })).1 .1, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// an island's shadow on a grey desktop, the island over it (SHADOW_OUT: where the picture goes)
    #[test]
    #[ignore]
    fn island_shadow_picture() {
        let out = std::env::var("SHADOW_OUT").unwrap_or_else(|_| "/tmp/shadow.png".into());
        let l = Look { rgb: (0, 0, 0), alpha: 0.5, blur: 22.0, dx: 0.0, dy: 6.0, hard: false };
        let (w, h, r, e) = (300.0f32, 39.0f32, 19.5f32, 20.0f32);
        let p = pad(&l);
        let k = 1.0;
        let (bw, bh) = ((w + 2.0 * p).ceil() as u32, (h + 2.0 * p).ceil() as u32);
        let mut pic = vec![0u8; (bw * bh * 4) as usize];
        let ed = Edge { e, bottom: false };
        paint_shape(&mut pic, bw, bh, k, w, h, r, p, &l, 1.0, None, Some(ed));
        // (the screen: from the bar's top edge down; the shadow's picture set as the shell sets it)
        let (sw, sh) = (bw, (h + p) as u32 + 30);
        let mut pm = tiny_skia::Pixmap::new(sw, sh).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(150, 156, 152, 255));
        let (ax, ay) = (l.dx.round() as i32, (-p + l.dy).round() as i32);
        let data = pm.data_mut();
        for y in 0..sh as i32 { for x in 0..sw as i32 {
            let (sx, sy) = (x - ax, y - ay);
            let i = ((y as u32 * sw + x as u32) * 4) as usize;
            if sx >= 0 && sy >= 0 && (sx as u32) < bw && (sy as u32) < bh {
                let a = pic[((sy as u32 * bw + sx as u32) * 4 + 3) as usize] as u32;
                for c in 0..3 { data[i + c] = (data[i + c] as u32 * (255 - a) / 255) as u8; }
            }
            // (the bar itself)
            let d = edge_sdf(x as f32 + 0.5 - p, y as f32 + 0.5, w, h, r, ed);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let bar = [14u32, 12, 30];
            for c in 0..3 { data[i + c] = (bar[c] as f32 * cov + data[i + c] as f32 * (1.0 - cov)) as u8; }
        } }
        pm.save_png(&out).unwrap();
    }
    /// the shape: inside the body and the ears, outside in the hollow beside an ear and under the bar
    #[test]
    fn edge_shape() {
        let ed = Edge { e: 20.0, bottom: false };
        let (w, h, r) = (300.0, 40.0, 20.0);
        assert!(edge_sdf(150.0, 20.0, w, h, r, ed) < 0.0, "the middle");
        assert!(edge_sdf(15.0, 3.0, w, h, r, ed) < 0.0, "the left ear, by the body");
        assert!(edge_sdf(3.0, 15.0, w, h, r, ed) > 0.0, "the hollow under the left ear");
        assert!(edge_sdf(297.0, 15.0, w, h, r, ed) > 0.0, "and the right one");
        assert!(edge_sdf(21.0, 39.0, w, h, r, ed) > 0.0, "outside the round lower corner");
        assert!(edge_sdf(150.0, 45.0, w, h, r, ed) > 0.0, "under it");
        let b = Edge { e: 20.0, bottom: true };
        assert!(edge_sdf(15.0, 37.0, w, h, r, b) < 0.0, "a bottom bar has its ears at the bottom");
        assert!(edge_sdf(3.0, 25.0, w, h, r, b) > 0.0);
    }

    /// the shadow of a bar at a screen's edge begins at its outline, all along it: no pale gap, and
    /// nothing of it under the bar; the same again when it's painted a second time
    #[test]
    fn a_bars_shadow_begins_at_its_outline() {
        let (w, h, r, p) = (300.0f32, 40.0f32, 18.0f32, 30.0f32);
        let l = Look { dx: 0.0, dy: 4.0, blur: 24.0, rgb: (0, 0, 0), alpha: 0.6, hard: false };
        let (bw, bh) = ((w + 2.0 * p) as u32, (h + 2.0 * p) as u32);
        for bottom in [false, true] {
            let ed = Edge { e: 16.0, bottom };
            let paint = |a: f32| { let mut o = vec![0u8; (bw * bh * 4) as usize]; paint_shape(&mut o, bw, bh, 1.0, w, h, r, p, &l, a, None, Some(ed)); o };
            let out = paint(1.0);
            assert_eq!(out, paint(1.0));
            let half = paint(0.5);
            for y in 0..bh as usize { for x in 0..bw as usize {
                let d = edge_sdf(x as f32 + 0.5 - p, y as f32 + 0.5 - (p - 4.0), w, h, r, ed);
                let v = out[(y * bw as usize + x) * 4 + 3];
                if d <= -0.5 { assert_eq!(v, 0, "under the bar at {x},{y}"); }
                assert!(half[(y * bw as usize + x) * 4 + 3].abs_diff(v / 2) <= 1);
            } }
            // (straight out from the middle of its free side: strongest right beside it)
            let at = |i: usize| { let y = if bottom { (p - 4.0) as usize - 1 - i } else { (p - 4.0 + h) as usize + i }; out[(y * bw as usize + bw as usize / 2) * 4 + 3] };
            assert!(at(0) > 40, "{}", at(0));
            for i in 0..10 { assert!(at(i) >= at(i + 1), "{bottom} {i}: {} {}", at(i), at(i + 1)); }
        }
    }
}

#[cfg(test)]
mod paint_test {
    use super::*;

    /// a ring, a thin bar and a see-through disc, `s` pixels a logical px (premultiplied)
    fn picture(w: usize, h: usize, s: usize) -> Vec<u8> {
        let (pw, ph) = (w * s, h * s);
        let mut pic = vec![0u8; pw * ph * 4];
        for y in 0..ph { for x in 0..pw {
            let (lx, ly) = ((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32);
            let d = ((lx - w as f32 / 2.0).powi(2) + (ly - h as f32 / 2.0).powi(2)).sqrt();
            let ring = (d - h as f32 * 0.4).abs() < 3.0;
            let bar = (ly - h as f32 * 0.5).abs() < 1.0 && lx > 4.0 && lx < w as f32 - 9.0;
            let a = if ring || bar { 255 } else if d < h as f32 * 0.2 { 120 } else { 0 };
            pic[(y * pw + x) * 4..(y * pw + x) * 4 + 4].copy_from_slice(&[a / 2, a / 3, a, a]);
        } }
        pic
    }

    /// the mask read a row at a time is the one read a pixel at a time, and its number changes
    /// with any pixel of it
    #[test]
    fn the_quick_mask_is_the_slow_one() {
        for s in [1usize, 2, 3] {
            let (w, h) = (61, 47);
            let pic = picture(w, h, s);
            let m = mask_of(&pic, w * s, h * s, s);
            assert_eq!((m.w, m.h), (w, h));
            for y in 0..h { for x in 0..w {
                let mut n = 0u32;
                for sy in 0..s { for sx in 0..s { n += pic[((y * s + sy) * w * s + x * s + sx) * 4 + 3] as u32; } }
                assert_eq!(m.a[y * w + x], (n / (s * s) as u32) as u8, "at {x},{y}, {s} px a logical px");
            } }
            let mut other = pic.clone();
            let i = ((h / 2 * s) * w * s + 7 * s) * 4 + 3;
            other[i] = other[i].wrapping_add(90);
            for d in 1..s * s { other[i + d * 4 % (s * 4)] = other[i]; }
            let m2 = mask_of(&other, w * s, h * s, s);
            if m2.a != m.a { assert_ne!(m.hash, m2.hash); }
        }
        // (one changed alpha at a logical pixel a pixel: another number)
        let pic = picture(40, 30, 1);
        let mut other = pic.clone();
        other[(15 * 40 + 20) * 4 + 3] ^= 0x40;
        assert_ne!(mask_of(&pic, 40, 30, 1).hash, mask_of(&other, 40, 30, 1).hash);
    }

    /// the cover summed a row at a time is the one sampled a point at a time, whatever the room
    /// round the shape and the cell's size
    #[test]
    fn the_quick_cover_is_the_slow_one() {
        let (w, h) = (61, 47);
        let m = mask_of(&picture(w, h, 1), w, h, 1);
        for k in [1.0f32, 4.0] { for p in [0.0f32, 3.0, 26.0, 27.0, 29.0] {
            let (gw, gh) = (((w as f32 + 2.0 * p) / k).ceil() as usize, ((h as f32 + 2.0 * p) / k).ceil() as usize);
            let (quick, slow) = (cover(&m, gw, gh, k, p), cover_slow(&m, gw, gh, k, p));
            let worst = quick.iter().zip(&slow).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            assert!(worst < 1e-4, "cells of {k}, room {p}: {worst} apart");
            assert!(quick.iter().sum::<f32>() > 1.0);
        } }
    }

    /// the lock screen's quick shadow (blurred four logical px a cell, stretched, cut by the
    /// shape's own pixels) is the one made a logical pixel a cell: a blur loses nothing by it
    #[test]
    fn the_stretched_shadow_is_the_fine_one() {
        let (w, h) = (120usize, 90usize);
        for (dx, dy, s) in [(0.0f32, 0.0f32, 1usize), (3.0, 6.0, 1), (-4.0, 5.0, 1), (0.0, 0.0, 2)] {
            let l = Look { rgb: (200, 100, 50), alpha: 0.85, blur: 19.8, dx, dy, hard: false };
            let pic = picture(w, h, s);
            let p = pad(&l);
            let room = (p * s as f32).ceil() as i32;
            let (ow, oh) = (w * s + 2 * room as usize, h * s + 2 * room as usize);
            let mut quick = vec![7u8; ow * oh * 4];
            paint_under(&mut quick, ow, oh, room, &pic, w * s, h * s, s, &l);
            // (the fine one: a logical pixel a cell, the shape at (p, p))
            let m = mask_of(&pic, w * s, h * s, s);
            let (mw, mh) = (w + 2 * p as usize, h + 2 * p as usize);
            let mut fine = vec![0u8; mw * mh * 4];
            paint_mask(&mut fine, mw as u32, mh as u32, 1.0, p, &l, 1.0, &m);
            let (mut sum, mut worst, mut n, mut lit) = (0.0f64, 0i32, 0u32, 0u32);
            for y in 0..oh { for x in 0..ow {
                // (this pixel in the fine picture: that one lies the look's distance on)
                let (fx, fy) = (((x as f32 + 0.5) / s as f32 - dx).floor() as i32, ((y as f32 + 0.5) / s as f32 - dy).floor() as i32);
                if fx < 0 || fy < 0 || fx >= mw as i32 || fy >= mh as i32 { continue; }
                // (at the shape's own edge the fine one is cut a logical pixel at a time, the
                // quick one a pixel at a time: not compared where the shape is part there)
                let (lx, ly) = (((x as i32 - room) as f32 / s as f32).floor() as i32, ((y as i32 - room) as f32 / s as f32).floor() as i32);
                let part = lx >= 0 && ly >= 0 && (lx as usize) < w && (ly as usize) < h && !matches!(m.a[ly as usize * w + lx as usize], 0 | 255);
                if part && s > 1 { continue; }
                let (a, b) = (quick[(y * ow + x) * 4 + 3] as i32, fine[(fy as usize * mw + fx as usize) * 4 + 3] as i32);
                sum += (a - b).abs() as f64; worst = worst.max((a - b).abs()); n += 1;
                if a > 40 { lit += 1; }
            } }
            assert!(lit > 500, "a shadow is there ({lit} pixels of it)");
            assert!(sum / (n as f64) < 3.0 && worst < 48, "moved {dx},{dy}, {s} px a logical px: {:.2} apart a pixel, {worst} at most", sum / n as f64);
            // (premultiplied, in the look's colour, and nothing under the solid ring)
            let mid = ((room as usize + h * s / 2) * ow + room as usize + ((w as f32 / 2.0 + h as f32 * 0.4) * s as f32) as usize) * 4;
            assert_eq!(quick[mid + 3], 0, "nothing under the shape itself");
            for px in quick.chunks_exact(4) { assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]); }
        }
    }

    /// how long each step takes (cargo test --release shadow_times -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn shadow_times() {
        let (w, h) = (512usize, 512usize);
        let pic = picture(w, h, 1);
        let l = Look { rgb: (200, 100, 50), alpha: 0.85, blur: 19.8, dx: 0.0, dy: 0.0, hard: false };
        let p = pad(&l);
        let time = |name: &str, f: &mut dyn FnMut()| { let t = std::time::Instant::now(); for _ in 0..200 { f(); } eprintln!("{name}: {:.3} ms", t.elapsed().as_secs_f64() * 1000.0 / 200.0); };
        time("mask_of", &mut || { std::hint::black_box(mask_of(&pic, w, h, 1)); });
        let m = mask_of(&pic, w, h, 1);
        time("hash", &mut || { std::hint::black_box(quick_hash(&m.a, m.w)); });
        let (gw, gh) = (((w as f32 + 2.0 * p) / 4.0).ceil() as usize, ((h as f32 + 2.0 * p) / 4.0).ceil() as usize);
        time("cover", &mut || { std::hint::black_box(cover(&m, gw, gh, 4.0, p)); });
        let cov = cover(&m, gw, gh, 4.0, p);
        time("soften", &mut || { let mut c = cov.clone(); soften(&mut c, gw, gh, l.blur / 8.0); std::hint::black_box(c); });
        let mut out = vec![0u8; gw * gh * 4];
        time("paint_mask", &mut || { paint_mask(&mut out, gw as u32, gh as u32, 4.0, p, &l, 1.0, &m); });
        let room = p as i32;
        let (ow, oh) = (w + 2 * room as usize, h + 2 * room as usize);
        let mut big = vec![0u8; ow * oh * 4];
        time("paint_under", &mut || { paint_under(&mut big, ow, oh, room, &pic, w, h, 1, &l); });
        let mut boxed = vec![0u8; ow * oh * 4];
        let (sw, sh) = (1282.0f32, 843.0f32);
        let (sbw, sbh) = ((sw + 2.0 * p) as u32, (sh + 2.0 * p) as u32);
        let mut settings = vec![0u8; (sbw * sbh * 4) as usize];
        time("paint_box, as big as Settings", &mut || { paint_box(&mut settings, sbw, sbh, sw, sh, 24.0, p, &l, 1.0, None, crate::draw::smooth_corner(24.0, 400.0, 0.6)); });
        time("paint box, full size", &mut || { paint(&mut boxed, ow as u32, oh as u32, 1.0, w as f32, h as f32, 20.0, p, &l, 1.0); });
    }

    /// a box's own quick shadow is the one worked out a pixel at a time, and begins at the box's
    /// outline all round, its eased corners too (no pale gap between the two)
    #[test]
    fn a_boxs_shadow_begins_at_its_outline() {
        for (w, h, r, dx, dy, sm) in [(300.0f32, 200.0f32, 20.0f32, 0.0f32, 6.0f32, 0.0f32), (300.0, 200.0, 20.0, 0.0, 6.0, 0.6), (240.0, 90.0, 30.0, 5.0, -4.0, 0.49), (40.0, 30.0, 14.0, 0.0, 6.0, 0.6), (120.0, 60.0, 0.0, 0.0, 0.0, 0.6)] {
            let l = Look { rgb: (40, 20, 10), alpha: 0.55, blur: 19.8, dx, dy, hard: false };
            let p = pad(&l);
            let sn = crate::draw::smooth_corner(r, w.min(h) / 2.0, sm);
            let (bw, bh) = ((w + 2.0 * p).ceil() as u32, (h + 2.0 * p).ceil() as u32);
            let mut quick = vec![9u8; (bw * bh * 4) as usize];
            paint_box(&mut quick, bw, bh, w, h, r, p, &l, 1.0, None, sn);
            let (hx, hy) = (w / 2.0, h / 2.0);
            for y in 0..bh { for x in 0..bw {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let o = crate::draw::box_sdf(px, py, p + hx - dx, p + hy - dy, hx, hy, r, false, sn);
                let (qx, qy) = ((px - p - hx).abs() - (hx - r), (py - p - hy).abs() - (hy - r));
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let full = 0.55 * cdf(-d / 9.9) * 255.0;
                let got = quick[((y * bw + x) * 4 + 3) as usize] as f32;
                let want = full * (o + 0.5).clamp(0.0, 1.0);
                assert!((got - want).abs() <= 1.0, "{w}x{h} r {r} ease {sm} at {x},{y}: {got}, not {want}");
                if o >= 0.5 { assert!((got - full).abs() <= 1.0, "whole right outside the outline"); }
                if o <= -0.5 { assert_eq!(got, 0.0, "nothing under the box"); }
                // (left out of what a fade sends: clear)
                if let Some(s) = ring(bw as i32, bh as i32, p, (w, h), (dx, dy), r.max(sn.0)) {
                    let sent = s.iter().any(|(sx, sy, sw, sh)| (x as i32) >= *sx && (x as i32) < sx + sw && (y as i32) >= *sy && (y as i32) < sy + sh);
                    assert!(sent || got == 0.0, "{x},{y} changes with a fade and isn't sent");
                }
            } }
        }
    }

    /// a box's shadow: nothing under the box itself, all round it something
    #[test]
    fn a_box_casts_round_itself_only() {
        let l = Look { rgb: (0, 0, 0), alpha: 0.55, blur: 19.8, dx: 0.0, dy: 6.0, hard: false };
        let (w, h, p) = (200.0f32, 120.0f32, pad(&l));
        let (bw, bh) = ((w + 2.0 * p) as u32, (h + 2.0 * p) as u32);
        let mut out = vec![9u8; (bw * bh * 4) as usize];
        paint(&mut out, bw, bh, 1.0, w, h, 16.0, p, &l, 1.0);
        let a = |x: f32, y: f32| out[((y as u32 * bw + x as u32) * 4 + 3) as usize];
        // (the box itself lies the look's distance back in the picture)
        assert_eq!(a(p + w / 2.0, p - l.dy + h / 2.0), 0);
        assert_eq!(a(p + 20.0, p - l.dy + 20.0), 0);
        assert!(a(p + w / 2.0, p - l.dy + h + 4.0) > 40, "under its bottom edge: {}", a(p + w / 2.0, p - l.dy + h + 4.0));
        assert!(a(p - 3.0, p + h / 2.0) > 10);
    }
}

#[cfg(test)]
mod hard_fast_test {
    use super::*;
    /// the whole-pixel hard shadow gives what the general path's formula gives, within rounding
    #[test]
    fn hard_shadow_fast_path_matches() {
        let (w, h) = (90usize, 60usize);
        let pic: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); let a = if (x as i32 - 40).pow(2) + (y as i32 - 30).pow(2) < 500 || (x > 60 && y % 7 < 3) { 255u8 } else if x % 11 == 0 { 120 } else { 0 }; [a / 2, a / 3, a, a] }).collect();
        let m = mask_of(&pic, w, h, 1);
        for (dx, dy) in [(4.0, 4.0), (3.0, 6.0), (0.0, 5.0)] {
            let l = Look { rgb: (30, 20, 10), alpha: 1.0, blur: 0.0, dx, dy, hard: true };
            let p = pad(&l);
            let (bw, bh) = ((w as f32 + 2.0 * p) as u32, (h as f32 + 2.0 * p) as u32);
            let mut out = vec![0u8; (bw * bh * 4) as usize];
            paint_mask(&mut out, bw, bh, 1.0, p, &l, 0.8, &m);
            let cov = cover(&m, bw as usize, bh as usize, 1.0, p);
            for y in 0..bh as usize { for x in 0..bw as usize {
                let ux = x as f32 - p + dx; let uy = y as f32 - p + dy;
                let under = if ux >= 0.0 && uy >= 0.0 && (ux as usize) < m.w && (uy as usize) < m.h { m.a[uy as usize * m.w + ux as usize] as f32 / 255.0 } else { 0.0 };
                let want = (cov[y * bw as usize + x].min(1.0) * (1.0 - under) * 0.8 * 255.0).round() as i32;
                let got = out[(y * bw as usize + x) * 4 + 3] as i32;
                assert!((want - got).abs() <= 2, "({x},{y}) d=({dx},{dy}): want {want} got {got}");
            } }
        }
    }
}

#[cfg(test)]
mod soft_fast_test {
    use super::*;
    /// the soft shadow blurred four px a cell looks as the one blurred a px a cell did (8.0.6–8.0.9)
    #[test]
    fn soft_mask_shadow_matches_the_fine_one() {
        let (w, h) = (400usize, 120usize);
        // (a line of "words": blocks with gaps, and thin strokes)
        let pic: Vec<u8> = (0..w * h).flat_map(|i| { let (x, y) = (i % w, i / w); let a = if (40..80).contains(&y) && x % 37 < 24 && x > 20 && x < 380 { if x % 5 == 0 { 140u8 } else { 255 } } else if y == 90 && x > 100 { 255 } else { 0 }; [a, a, a, a] }).collect();
        let m = mask_of(&pic, w, h, 1);
        for (blur, dx, dy, strength) in [(0.9 * 22.0, 0.0, 6.0, 0.55), (2.0 * 22.0, 3.0, 9.0, 0.44), (0.5 * 22.0, 0.0, 4.0, 0.55), (0.3 * 22.0, 0.0, 2.0, 0.55)] {
            let l = Look { rgb: (0, 0, 0), alpha: strength, blur, dx, dy, hard: false };
            let p = pad(&l);
            let (bw, bh) = ((w as f32 + 2.0 * p) as u32, (h as f32 + 2.0 * p) as u32);
            let (mut fast, mut fine) = (vec![0u8; (bw * bh * 4) as usize], vec![0u8; (bw * bh * 4) as usize]);
            paint_mask(&mut fast, bw, bh, 1.0, p, &l, 1.0, &m);
            paint_mask_fine(&mut fine, bw, bh, 1.0, p, &l, 1.0, &m);
            let (mut worst, mut sum) = (0i32, 0i64);
            for (a, b) in fast.chunks_exact(4).zip(fine.chunks_exact(4)) { let d = (a[3] as i32 - b[3] as i32).abs(); worst = worst.max(d); sum += d as i64; }
            let mean = sum as f64 / (bw * bh) as f64;
            assert!(worst <= 12 && mean < 1.0, "blur {blur}: worst {worst}/255, mean {mean:.2}");
        }
    }
}
