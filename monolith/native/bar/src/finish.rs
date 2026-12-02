//! The panels' finishes (Settings → Effects), as the shell's ui/MaterialPane + shaders/material.frag
//! and ui/PanelFx + shaders/panelfx.frag drew them, here in software: a material (concrete, paper,
//! brushed steel, black lacquer) in place of a flat fill, film grain over it, and a light along its
//! top edge. Laid on a panel after its fill and before what's in it.
//!
//! The material's noise is costly, so it's worked out once per panel size (at half size, softened
//! back up) as how much lighter or darker each pixel is, and kept; drawing it then is one pass.

use std::cell::RefCell;
use std::collections::HashMap;

use tiny_skia::{Color, PixmapMut};

thread_local! {
    /// each size's material: (kind, w, h) → per pixel, how much the fill is multiplied by and added to
    static TONES: RefCell<HashMap<(u8, u32, u32), std::rc::Rc<Vec<(f32, f32)>>>> = RefCell::new(HashMap::new());
    /// panels finished lately: what they were asked for, what was under them, and what they became.
    /// A panel's fill is the same frame after frame (a menu's animation, a list scrolling), and
    /// working the finish out again each time cost a whole frame at 240 Hz: the same fill under the
    /// same finish is the kept result, copied back
    static DONE: RefCell<Vec<(String, Vec<u8>, Vec<u8>)>> = const { RefCell::new(Vec::new()) };
}

fn h21(x: f32, y: f32, seed: f32) -> f32 {
    let (mut px, mut py) = ((x * 123.34 + seed * 0.137).fract(), (y * 456.21 + seed * 0.137).fract());
    let d = px * (px + 45.32) + py * (py + 45.32);
    px += d; py += d;
    (px * py).fract().abs()
}
fn vnoise(x: f32, y: f32, seed: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = h21(ix, iy, seed); let b = h21(ix + 1.0, iy, seed);
    let c = h21(ix, iy + 1.0, seed); let d = h21(ix + 1.0, iy + 1.0, seed);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}
fn fbm(mut x: f32, mut y: f32, seed: f32, oct: u32) -> f32 {
    let (mut v, mut a) = (0.0, 0.5);
    for _ in 0..oct { v += a * vnoise(x, y, seed); x = x * 2.03 + 17.1; y = y * 2.03 + 17.1; a *= 0.5; }
    v
}

/// the material's noise at (x, y) (logical px): (times, plus) before the panel's shape is taken
/// into account. It doesn't depend on the panel's size, so it's worked out once for all of them
fn noise(kind: u8, x: f32, y: f32) -> (f32, f32) {
    let seed = 41.0;
    match kind {
        // concrete: the pour's cloudy patches and stains, the board form's grain, sand, specks
        0 => {
            let wx = fbm(x / 160.0 + 3.1, y / 160.0 + 3.1, seed, 4);
            let wy = fbm(x / 160.0 + 8.7, y / 160.0 + 8.7, seed, 4);
            let pour = fbm(x / 120.0 + wx * 1.6, y / 120.0 + wy * 1.6, seed, 4);
            let stain = smooth(0.58, 0.78, fbm(x / 260.0 + 21.0, y / 260.0 + 21.0, seed, 3));
            let grain = vnoise(x / 90.0, y / 2.2 + fbm(x / 70.0, y / 70.0, seed, 3) * 3.0, seed);
            let sand = vnoise(x / 1.1, y / 1.1, seed) * 0.55 + vnoise(x / 2.7, y / 2.7, seed) * 0.45;
            let mut t = 0.9 + 0.26 * (pour - 0.5) - 0.09 * stain + 0.03 * (grain - 0.5) + 0.08 * (sand - 0.5);
            let (cx, cy) = ((x / 5.0).floor(), (y / 5.0).floor());
            let pick = h21(cx + 7.3, cy + 7.3, seed);
            if pick > 0.92 {
                let (ox, oy) = ((cx + 0.2 + 0.6 * h21(cx + 1.7, cy + 1.7, seed)) * 5.0, (cy + 0.2 + 0.6 * h21(cx + 4.1, cy + 4.1, seed)) * 5.0);
                let rad = 0.5 + 1.3 * h21(cx + 6.6, cy + 6.6, seed);
                let m = smooth(rad + 0.6, rad - 0.3, ((x - ox).powi(2) + (y - oy).powi(2)).sqrt());
                t *= 1.0 + if pick > 0.965 { 0.13 } else { -0.15 } * m;
            }
            (t, 0.0)
        }
        // paper: fibres running mostly one way, a fine tooth
        1 => { let fibres = fbm(x / 60.0, y / 5.0, seed, 4); let tooth = vnoise(x / 1.3, y / 1.3, seed); (0.985 + 0.035 * (fibres - 0.5) + 0.02 * (tooth - 0.5), 0.0) }
        // brushed steel: long streaks along, finer ones on top
        2 => { let streaks = fbm(x / 260.0, y / 1.2, seed, 4); let fine = vnoise(x / 40.0, y / 0.7, seed); (0.88 + 0.2 * streaks + 0.06 * (fine - 0.5), 0.0) }
        // black lacquer: a faint tooth only (the rest is its shape)
        _ => (1.0, (vnoise(x / 1.3, y / 1.3, seed) - 0.5) * 0.012),
    }
}

/// the panel's shape on the material at (x, y) of a `w` × `h` panel: the noise's (times, plus) made
/// the tone (the edges a touch darker, a sheen or gloss towards the top, …)
fn shaped(kind: u8, n: (f32, f32), x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    let (u, v) = (x / w, y / h);
    let edge_d = x.min(w - x).min(y).min(h - y);
    match kind {
        0 => (n.0 * (1.03 - 0.06 * v) * (0.94 + 0.06 * smooth(0.0, 18.0, edge_d)), 0.0),
        1 => (n.0 * (1.0 - 0.04 * smooth(26.0, 0.0, edge_d)), 0.0),
        2 => { let sheen = (-((u - v * 0.6 - 0.25) * 2.4).powi(2)).exp(); (n.0, 0.09 * sheen * (1.0 - v * 0.6) + 0.03 * (1.0 - v)) }
        _ => {
            let lift = 1.0 + 0.10 * (-((u - 0.5) * 1.6).powi(2) - ((v - 0.45) * 1.4).powi(2)).exp();
            let gloss = (-(v * 5.0).powi(2)).exp() * (0.6 + 0.4 * (-((u - 0.35) * 2.2).powi(2)).exp());
            (lift, 0.055 * gloss + n.1)
        }
    }
}
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

thread_local! {
    /// each material's noise, worked out at half size and filled in between, over the biggest panel
    /// asked for so far (bigger asked: worked out again that big)
    static NOISE: RefCell<HashMap<u8, std::rc::Rc<(u32, u32, Vec<(f32, f32)>)>>> = RefCell::new(HashMap::new());
}

/// a material's noise covering at least `w` × `h` (logical px)
fn noise_map(kind: u8, w: u32, h: u32) -> std::rc::Rc<(u32, u32, Vec<(f32, f32)>)> {
    if let Some(m) = NOISE.with(|n| n.borrow().get(&kind).cloned()) { if m.0 >= w && m.1 >= h { return m; } }
    // (a little bigger than asked: a menu growing doesn't make it again each step)
    let (w, h) = ((w + 128).max(1200), (h + 128).max(800));
    let (hw, hh) = (w.div_ceil(2) + 1, h.div_ceil(2) + 1);
    let mut half = vec![(1.0f32, 0.0f32); (hw * hh) as usize];
    for j in 0..hh { for i in 0..hw { half[(j * hw + i) as usize] = noise(kind, i as f32 * 2.0, j as f32 * 2.0); } }
    let mut out = vec![(1.0f32, 0.0f32); (w * h) as usize];
    for y in 0..h {
        let (fy, j) = ((y % 2) as f32 * 0.5, (y / 2).min(hh - 2));
        for x in 0..w {
            let (fx, i) = ((x % 2) as f32 * 0.5, (x / 2).min(hw - 2));
            let at = |a: u32, b: u32| half[(b * hw + a) as usize];
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
            let l = |p: f32, q: f32, t: f32| p + (q - p) * t;
            out[(y * w + x) as usize] = (l(l(a.0, b.0, fx), l(c.0, d.0, fx), fy), l(l(a.1, b.1, fx), l(c.1, d.1, fx), fy));
        }
    }
    let rc = std::rc::Rc::new((w, h, out));
    NOISE.with(|n| { n.borrow_mut().insert(kind, rc.clone()); });
    rc
}

/// a size's tones (for the tests: the noise shaped to the panel)
#[cfg(test)]
fn tones(kind: u8, w: u32, h: u32) -> Vec<(f32, f32)> {
    let m = noise_map(kind, w, h);
    (0..h).flat_map(|y| { let m = m.clone(); (0..w).map(move |x| shaped(kind, m.2[(y * m.0 + x) as usize], x as f32, y as f32, w as f32, h as f32)) }).collect()
}

/// the corner a pixel is inside of (the panel's rounded shape, with Roundness and the style)
fn inside(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    let (cx, cy) = ((px - (x + w / 2.0)).abs() - (w / 2.0 - r), (py - (y + h / 2.0)).abs() - (h / 2.0 - r));
    let (ox, oy) = (cx.max(0.0), cy.max(0.0));
    (ox * ox + oy * oy).sqrt() + cx.max(cy).min(0.0) - r <= -0.5
}

/// the finishes on a panel at (x, y), `w` × `h` pixels, its corner `r` (as passed to Painter::pill),
/// at scale `s`; `accent` for the edge light. Only on what's already drawn there (its fill).
#[allow(clippy::too_many_arguments)]
pub fn panel(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, accent: Color) {
    let lk = crate::draw::look();
    if lk.material.is_empty() && !lk.grain && !lk.edge_light { return; }
    let r = crate::draw::corner_now(r, w, h);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw), ((y + h).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    let kind = match lk.material { "concrete" => Some(0u8), "paper" => Some(1), "steel" => Some(2), "lacquer" => Some(3), _ => None };
    // (finished before with the same under it: that result)
    let key = format!("{x0} {y0} {x1} {y1} {cw} {} {} {} {:?} {} {} {} {:?}", x.to_bits(), y.to_bits(), r.to_bits(), kind, lk.mat_strength.to_bits(), lk.grain, lk.edge_light, (accent.red(), accent.green(), accent.blue(), accent.alpha()));
    let row = |py: i32| ((py * cw + x0) * 4) as usize..((py * cw + x1) * 4) as usize;
    let hit = DONE.with(|d| {
        let d = d.borrow();
        let Some((_, under, out)) = d.iter().find(|e| e.0 == key) else { return false };
        let data = pm.data_mut();
        let rw = ((x1 - x0) * 4) as usize;
        if !(y0..y1).enumerate().all(|(j, py)| data[row(py)] == under[j * rw..(j + 1) * rw]) { return false; }
        for (j, py) in (y0..y1).enumerate() { data[row(py)].copy_from_slice(&out[j * rw..(j + 1) * rw]); }
        true
    });
    if hit { return; }
    // (row by row, whole rows at a time: byte by byte this alone was most of a frame)
    let copy_rows = |data: &[u8]| { let mut v = Vec::with_capacity(((y1 - y0) * (x1 - x0) * 4) as usize); for py in y0..y1 { v.extend_from_slice(&data[row(py)]); } v };
    let under: Vec<u8> = copy_rows(pm.data_mut());
    let (lw, lh) = (((w / s).round() as u32).max(1), ((h / s).round() as u32).max(1));
    let tn = kind.map(|k| noise_map(k, lw, lh));
    let strength = lk.mat_strength;
    let grain = if lk.grain { 0.07 } else { 0.0 };
    let data = pm.data_mut();
    // (the grain's speckle worked out once, a 128 px tile: looked up per pixel, not hashed)
    static TILE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let tile = TILE.get_or_init(|| {
        let mut t = vec![0f32; 128 * 128];
        for gy in 0..128 { for gx in 0..128 {
            let (fx, fy) = (gx as f32 + 0.5, gy as f32 + 0.5);
            let (mut hx, mut hy) = ((fx * 443.897).fract(), (fy * 441.423).fract());
            let d = hx * (hy + 19.19) + hy * (hx + 19.19);
            hx += d; hy += d;
            t[gy * 128 + gx] = (((hx + hy) * hx).fract().abs() - 0.5) * 2.0;
        } }
        t
    });
    for py in y0..y1 {
        // (the row's part inside the rounded shape, worked out once a row: no test per pixel)
        let fy = py as f32 + 0.5;
        let d = if fy < y + r { (y + r) - fy } else if fy > y + h - r { fy - (y + h - r) } else { 0.0 };
        if d > r { continue; }
        let inset = if d > 0.0 { r - (r * r - d * d).max(0.0).sqrt() } else { 0.0 };
        let (xa, xb) = (((x + inset).ceil() as i32).max(x0), (((x + w - inset).floor()) as i32).min(x1));
        let _ = inside;
        let trow = (((py - y0) % 128) * 128) as usize;
        // (grain alone, no material: in whole numbers, a fraction of the time)
        if tn.is_none() && grain > 0.0 {
            let k = (grain * 0.55 * 256.0) as i32;
            for px in xa..xb {
                let i = ((py * cw + px) * 4) as usize;
                let a = data[i + 3] as i32;
                if a == 0 { continue; }
                let d = ((tile[trow + ((px - x0) % 128) as usize] * 256.0) as i32 * k >> 8) * a >> 8;
                for c in 0..3 { data[i + c] = (data[i + c] as i32 + d).clamp(0, a) as u8; }
            }
            continue;
        }
        for px in xa..xb {
            let fx = px as f32 + 0.5;
            let k = ((py * cw + px) * 4) as usize;
            let a = data[k + 3] as f32;
            if a < 1.0 { continue; }
            let mut c = [data[k] as f32, data[k + 1] as f32, data[k + 2] as f32];
            if let Some(t) = &tn {
                let (lx, ly) = ((((fx - x) / s) as u32).min(lw - 1), (((fy - y) / s) as u32).min(lh - 1));
                let k0 = kind.unwrap_or(1);
                let (m, add) = shaped(k0, t.2[(ly * t.0 + lx) as usize], lx as f32, ly as f32, lw as f32, lh as f32);
                // (as much of it as Texture says)
                let (m, add) = (1.0 + (m - 1.0) * strength, add * strength);
                for v in c.iter_mut() { *v = *v * m + add * a; }
            }
            if grain > 0.0 {
                // (a light grey speckle round the panel's own shade, not over it: lifting the
                // background, as a layer on top did, made it as light as the tiles drawn on it after)
                let g = tile[trow + ((px - x0) % 128) as usize];
                for v in c.iter_mut() { *v = (*v + g * grain * 0.55 * a).max(0.0); }
            }
            for (i, v) in c.iter().enumerate() { data[k + i] = v.round().clamp(0.0, a) as u8; }
        }
    }
    // the edge light: a thin line along the top, brightest in the middle, and its glow under it
    if lk.edge_light {
        let mut pmm = PixmapMut::from_bytes(data, cw as u32, ch as u32).expect("canvas");
        let line_y = y + 0.5 * s;
        let lx0 = x + r * 0.6;
        let lw2 = w - 2.0 * r * 0.6;
        let steps = 48;
        for i in 0..steps {
            let t = (i as f32 + 0.5) / steps as f32;
            let a = 0.85 * (1.0 - (t - 0.5).abs() * 2.0);
            let mut col = accent; col.set_alpha(col.alpha() * a);
            crate::draw::Painter::pill(&mut pmm, lx0 + lw2 * i as f32 / steps as f32, line_y, lw2 / steps as f32 + 0.5, s.max(1.0), 0.0, col);
        }
        let gh = (28.0 * s).min(h / 3.0).max(r);
        let rows = (gh / s).ceil() as i32;
        for j in 0..rows {
            let a = 0.10 * (1.0 - j as f32 / rows as f32);
            let mut col = accent; col.set_alpha(col.alpha() * a);
            let yy = y + s + j as f32 * s;
            // (as wide as the panel is at that height: inside its rounded top corners)
            let dy = (r - (yy - y)).max(0.0);
            let inset = if dy > 0.0 { r - (r * r - dy * dy).max(0.0).sqrt() } else { 0.0 };
            crate::draw::Painter::pill(&mut pmm, x + inset + s, yy, w - 2.0 * (inset + s), s, 0.0, col);
        }
    }
    // black lacquer: a gold hairline set in 7 px from the edge, on panels big enough to carry it
    // (the shell's material.frag: gold, 45 % over the panel, a pixel wide and soft)
    if kind == Some(3) && w / s > 260.0 && h / s > 160.0 {
        let ins = 7.0 * s;
        let rr = (r - ins).max(0.0);
        let (bx, by, bw, bh) = (x + ins, y + ins, w - 2.0 * ins, h - 2.0 * ins);
        if let (Some(mut pmm), Some(rect)) = (PixmapMut::from_bytes(pm.data_mut(), cw as u32, ch as u32), tiny_skia::Rect::from_xywh(bx, by, bw, bh)) {
            let mut pb = tiny_skia::PathBuilder::new();
            if rr > 0.5 {
                let k = 0.5523 * rr;
                pb.move_to(bx + rr, by);
                pb.line_to(bx + bw - rr, by); pb.cubic_to(bx + bw - rr + k, by, bx + bw, by + rr - k, bx + bw, by + rr);
                pb.line_to(bx + bw, by + bh - rr); pb.cubic_to(bx + bw, by + bh - rr + k, bx + bw - rr + k, by + bh, bx + bw - rr, by + bh);
                pb.line_to(bx + rr, by + bh); pb.cubic_to(bx + rr - k, by + bh, bx, by + bh - rr + k, bx, by + bh - rr);
                pb.line_to(bx, by + rr); pb.cubic_to(bx, by + rr - k, bx + rr - k, by, bx + rr, by);
                pb.close();
            } else { pb.push_rect(rect); }
            if let Some(path) = pb.finish() {
                let mut paint = tiny_skia::Paint::default();
                // (the canvas's colours go with R and B swapped: draw::c)
                paint.set_color(crate::draw::c(201, 168, 110, (255.0 * 0.45 * lk.mat_strength.clamp(0.0, 1.0)) as u8));
                paint.anti_alias = true;
                pmm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: s.max(1.0), ..Default::default() }, tiny_skia::Transform::identity(), None);
            }
        }
    }
    // (kept for next time: a few panels' worth)
    let data = pm.data_mut();
    let out: Vec<u8> = copy_rows(data);
    DONE.with(|d| { let mut d = d.borrow_mut(); d.retain(|e| e.0 != key); if d.len() >= 6 { d.remove(0); } d.push((key, under, out)); });
}

#[cfg(test)]
mod tests {
    #[test]
    fn tones_stay_near_the_fill() {
        for k in 0..4u8 {
            let t = super::tones(k, 120, 80);
            assert_eq!(t.len(), 120 * 80);
            assert!(t.iter().all(|(m, a)| *m > 0.6 && *m < 1.4 && a.abs() < 0.2), "kind {k}");
        }
    }
}


/// the lava lamp is on (Settings → Styles → Lava lamp)
pub fn lava_on() -> bool { crate::settings::current()["theme"]["lava"]["on"].as_bool() == Some(true) }

/// the lava's colours (R, G, B), as its setting says
fn lava_colours(l: &serde_json::Value, accent: Color) -> Vec<[f32; 3]> {
    let hex = |t: &str| -> Option<[f32; 3]> {
        let t = t.trim().strip_prefix('#')?;
        if t.len() != 6 { return None; }
        let n = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok().map(|v| v as f32);
        // (in the canvas's order: blue first)
        Some([n(4)?, n(2)?, n(0)?])
    };
    // (the canvas's colours go with red and blue swapped: draw::c)
    let acc = [accent.blue() * 255.0, accent.green() * 255.0, accent.red() * 255.0];
    let lift = |c: [f32; 3], k: f32| -> [f32; 3] { std::array::from_fn(|i| c[i] + (255.0 - c[i]) * k) };
    let list: Vec<[f32; 3]> = match l["colours"].as_str().unwrap_or("accent") {
        "sunset" => ["#ff5e3a", "#ff9a3c", "#ff3d7f"].iter().filter_map(|h| hex(h)).collect(),
        "ocean" => ["#1fa2ff", "#12d8fa", "#3a5bff"].iter().filter_map(|h| hex(h)).collect(),
        "aurora" => ["#3ef0a0", "#7b5cff", "#21c7d9"].iter().filter_map(|h| hex(h)).collect(),
        "candy" => ["#ff7ac6", "#a98bff", "#ffc36b"].iter().filter_map(|h| hex(h)).collect(),
        "custom" => l["custom"].as_str().unwrap_or("").split([' ', ',']).filter_map(hex).collect(),
        _ => vec![acc, lift(acc, 0.35), [acc[0] * 0.7 + 255.0 * 0.1, acc[1] * 0.55, acc[2] * 0.95]],
    };
    if list.is_empty() { vec![acc] } else { list }
}

/// a lava lamp behind a menu's page (x, y, w, h: its box, px; `k` px a logical px): blobs of
/// colour rising and sinking, melting together where they meet (a metaball field), drawn at a
/// quarter of the size and stretched, laid only over the panel (not past its rounded edge)
pub fn lava(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, accent: Color, t: f32) {
    if !lava_on() || w < 8.0 || h < 8.0 { return; }
    let v = crate::settings::current();
    let l = &v["theme"]["lava"];
    let n = |key: &str, d: f64| l[key].as_f64().unwrap_or(d) as f32;
    let count = n("count", 6.0).round().clamp(1.0, 14.0) as usize;
    let size = n("size", 1.0).clamp(0.3, 2.5);
    let speed = n("speed", 1.0).clamp(0.1, 4.0);
    let strength = n("strength", 0.35).clamp(0.05, 1.0);
    let soft = n("softness", 0.4).clamp(0.0, 1.0);
    let goo = n("goo", 1.0).clamp(0.0, 2.0);
    let cols = lava_colours(l, accent);
    let t = if crate::draw::animations_on() { t * speed } else { 0.0 };
    // the blobs: each its own lane across, rising and sinking slowly, swaying, breathing
    let base_r = w.min(h) * 0.16 * size;
    let blobs: Vec<(f32, f32, f32, [f32; 3])> = (0..count).map(|i| {
        let f = i as f32;
        let seed = |k: f32| ((f + 1.0) * k * 12.9898).sin().abs().fract();
        let lane = (f + 0.5) / count as f32;
        let period = 22.0 + 18.0 * seed(3.1);
        let ph = seed(7.7) * std::f32::consts::TAU;
        let rise = 0.5 - 0.5 * ((t / period) * std::f32::consts::TAU + ph).cos();
        let bx = x + w * (lane + 0.12 * ((t / (period * 0.7)) * std::f32::consts::TAU + ph * 1.3).sin() / count as f32 * 3.0).clamp(0.02, 0.98);
        let by = y + h * (1.05 - 1.1 * rise);
        let r = base_r * (0.7 + 0.6 * seed(5.3)) * (1.0 + 0.08 * ((t / 7.0) + ph).sin());
        (bx, by, r, cols[i % cols.len()])
    }).collect();
    // the field at a quarter of the size
    let q = 4.0f32;
    let (gw, gh) = (((w / q).ceil() as usize).max(2) + 1, ((h / q).ceil() as usize).max(2) + 1);
    let mut grid = vec![[0f32; 4]; gw * gh];
    // (sticky lava melts together sooner: the edge is where the field crosses a lower line, each
    // blob made smaller to match, so one on its own is as big as it was)
    let th = 1.0 / (1.0 + 0.9 * goo);
    let blobs: Vec<(f32, f32, f32, [f32; 3])> = blobs.into_iter().map(|(bx, by, r, c)| (bx, by, r * r * th, c)).collect();
    for gy in 0..gh { for gx in 0..gw {
        let (px, py) = (x + gx as f32 * q, y + gy as f32 * q);
        let mut f = 0.0; let mut c = [0f32; 3];
        for (bx, by, r2, col) in &blobs {
            let d2 = ((px - bx) * (px - bx) + (py - by) * (py - by)).max(1.0);
            let v = r2 / d2;
            f += v; for i in 0..3 { c[i] += col[i] * v; }
        }
        // (the edge where the field crosses 1: crisp to soft)
        let e = 0.04 + 0.9 * soft;
        let a = ((f / th - (1.0 - e)) / (2.0 * e)).clamp(0.0, 1.0);
        let a = a * a * (3.0 - 2.0 * a);
        let inv = if f > 0.0 { 1.0 / f } else { 0.0 };
        grid[gy * gw + gx] = [c[0] * inv, c[1] * inv, c[2] * inv, a * strength];
    } }
    // stretched over the box (smoothly), laid only where the panel is (source-atop): each row of
    // the field blended once, then across it in steps of 1/q with whole numbers
    let pre: Vec<[i32; 4]> = grid.iter().map(|g| {
        let a = g[3].clamp(0.0, 1.0);
        [(g[0] * a * 256.0) as i32, (g[1] * a * 256.0) as i32, (g[2] * a * 256.0) as i32, (a * 255.0 * 256.0) as i32]
    }).collect();
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
    let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
    let data = pm.data_mut();
    let mut row = vec![[0i32; 4]; gw];
    // (each column's place in the field, once)
    let cols: Vec<(usize, i32)> = (x0..x1).map(|px| {
        let fx = ((px as f32 - x) / q).clamp(0.0, (gw - 1) as f32 - 0.001);
        (fx as usize, (fx.fract() * 256.0) as i32)
    }).collect();
    // (x / 255, near enough, without dividing)
    #[inline(always)] fn d255(v: i32) -> i32 { (v + 1 + (v >> 8)) >> 8 }
    for py in y0..y1 {
        let fy = ((py as f32 - y) / q).clamp(0.0, (gh - 1) as f32 - 0.001);
        let (iy, ty) = (fy as usize, (fy.fract() * 256.0) as i32);
        let mut any = false;
        for gx in 0..gw {
            let (a, b) = (pre[iy * gw + gx], pre[(iy + 1) * gw + gx]);
            for c in 0..4 { row[gx][c] = a[c] + (((b[c] - a[c]) * ty) >> 8); }
            any |= row[gx][3] > 0;
        }
        if !any { continue; }
        let start = ((py * cw + x0) * 4) as usize;
        let line = &mut data[start..start + cols.len() * 4];
        for (px, &(ix, tx)) in line.chunks_exact_mut(4).zip(cols.iter()) {
            let (a, b) = (row[ix], row[ix + 1]);
            let al = (a[3] + (((b[3] - a[3]) * tx) >> 8)) >> 8;
            if al <= 0 { continue; }
            let da = px[3] as i32;
            if da == 0 { continue; }
            let keep = 255 - al;
            for c in 0..3 {
                let src = (a[c] + (((b[c] - a[c]) * tx) >> 8)) >> 8;
                px[c] = (d255(src * da) + d255(px[c] as i32 * keep)).clamp(0, da) as u8;
            }
        }
    }
}

/// Liquid glass's light on a pane (shaders/glass.frag's lighting, without the bending: the
/// compositor frosts what's behind): a hair-thin bright rim, strong on the edges facing the light
/// (top left) and a dim bounce opposite, a softer glow inside it, a sheen over the lit bezel, the
/// shaded side darker just inside the rim and a faint rainbow in the curve. Only the strip near
/// the edge is touched. `shine`: how strong (the shell's 0.5)
pub fn glass(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, shine: f32) {
    if w < 4.0 || h < 4.0 { return; }
    let r = crate::draw::corner_now(r, w, h).min(w / 2.0).min(h / 2.0).max(0.0);
    // (a px of the hairline: the canvas's own)
    let s = 1.0f32;
    let bz = (w.min(h) * 0.3).clamp(6.0, 28.0) * s;
    let reach = (bz + 2.0).ceil() as i32;
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw), ((y + h).ceil() as i32).min(ch));
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (mx, my) = (x + hx, y + hy);
    let light = (-0.6f32, -0.8f32);
    let data = pm.data_mut();
    for py in y0..y1 {
        let near_y = py - y0 < reach || y1 - py <= reach;
        let fy = py as f32 + 0.5 - my;
        let mut px = x0;
        while px < x1 {
            // (inside rows: only the strips at the sides)
            if !near_y && px - x0 >= reach && x1 - px > reach { px = x1 - reach; continue; }
            let fx = px as f32 + 0.5 - mx;
            // the rounded box's distance and the edge's outward direction
            let (qx, qy) = (fx.abs() - (hx - r), fy.abs() - (hy - r));
            let (d, nx, ny) = if qx > 0.0 && qy > 0.0 {
                let l = (qx * qx + qy * qy).sqrt().max(1e-4);
                (l - r, qx / l * fx.signum(), qy / l * fy.signum())
            } else if qx > qy { (qx - r, fx.signum(), 0.0) } else { (qy - r, 0.0, fy.signum()) };
            let i = ((py * cw + px) * 4) as usize;
            px += 1;
            if d >= 0.5 { continue; }
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let inset = (-d).max(0.0);
            if inset > bz + 1.0 { continue; }
            let facing = nx * light.0 + ny * light.1;
            let lit = facing.max(0.0).powf(1.4);
            let back = (-facing).max(0.0).powi(2);
            let hair = (-inset / s).exp();
            let glow = (-inset / (4.5 * s)).exp();
            let rim = (hair * (0.22 + 0.8 * lit + 0.35 * back) + glow * 0.12 * (0.3 + lit)) * shine;
            let sheen = (-inset / (bz * 0.5)).exp() * lit * lit * 0.18 * shine;
            let shade = 0.14 * (-inset / (bz * 0.5)).exp() * back;
            let band = (inset - bz * 0.45) / (bz * 0.2 + 1.0);
            let bw = (-band * band).exp() * (0.035 + 0.07 * lit) * shine;
            let hue = nx * 0.6 + ny * 0.4 + inset / (bz * 1.7);
            let tau = std::f32::consts::TAU;
            // (blue, green, red: the canvas's order)
            let rb = [((tau * (hue + 0.67)).cos() * 0.5) * bw, ((tau * (hue + 0.33)).cos() * 0.5) * bw, ((tau * hue).cos() * 0.5) * bw];
            let add = ((rim + sheen) * cover).clamp(0.0, 1.0);
            let dark = (shade * cover).clamp(0.0, 1.0);
            let a0 = data[i + 3] as f32;
            // shade: black over it; then the light: white over it (premultiplied)
            let mut a = a0 + (255.0 - a0) * dark;
            let mut c = [0f32; 3];
            for k in 0..3 { c[k] = data[i + k] as f32 * (1.0 - dark); }
            a += (255.0 - a) * add;
            for k in 0..3 { c[k] = c[k] * (1.0 - add) + 255.0 * add + rb[k] * 255.0 * cover; }
            data[i + 3] = a.round().clamp(0.0, 255.0) as u8;
            for k in 0..3 { data[i + k] = c[k].round().clamp(0.0, a.round().clamp(0.0, 255.0)) as u8; }
        }
    }
}

/// Liquid glass's light on a menu's own pane (nothing for other styles)
pub fn glass_pane(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if crate::draw::look().liquid { glass(pm, x, y, w, h, r, 0.5); }
}
