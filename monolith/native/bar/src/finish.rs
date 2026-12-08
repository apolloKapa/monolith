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
    let _part = crate::prof::Part::new(&crate::prof::BACK_NS);
    let lk = crate::draw::look();
    if lk.chamfer { cyber(pm, x, y, w, h, s, accent); }
    if lk.festive { knit(pm, x, y, w, h, s); festive(pm, x, y, w, h, s); }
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
                // (the texture's light and dark as strong on a dark panel as on a mid one: as a plain
                // multiply it scaled near-black by a few percent, a level or two, and a dark colour
                // theme showed no material at all; paper's fine fibres twice as strong there)
                let amp = if k0 == 1 { 2.0 } else { 1.0 };
                let floor = 0.42 * a;
                for v in c.iter_mut() { *v += (m - 1.0) * amp * v.max(floor) + add * a; }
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
    let _part = crate::prof::Part::new(&crate::prof::BACK_NS);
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
    let _part = crate::prof::Part::new(&crate::prof::BACK_NS);
    if !crate::draw::look().liquid { return; }
    if glass_card(pm, x, y, w, h, r, 1.0, None).is_some() { return; }
    // (no wallpaper to bend yet: the first moment after Liquid glass is picked, while its copy is
    // made. The pane's own fill is a film (8 %) meant to sit on the glass: alone, with no blur
    // behind it either (none was asked for under an opaque style), the menu was all but missing.
    // Frosted glass of its own colour till then)
    let shade = LOADING_SHADE.with(|c| c.get());
    crate::draw::Painter::pill_plain(pm, x, y, w, h, r, shade);
    glass(pm, x, y, w, h, r, 0.5);
}

thread_local! { static LOADING_SHADE: std::cell::Cell<Color> = std::cell::Cell::new(Color::from_rgba8(22, 22, 26, 235)); }
/// the colour a pane is while Liquid glass has no wallpaper to bend yet (the shell's frame colour, nearly solid)
pub fn loading_shade(frame: Color) { LOADING_SHADE.with(|c| c.set(Color::from_rgba(frame.red(), frame.green(), frame.blue(), 0.92).unwrap_or(frame))); }

/// the Fluid style's waves are on (Settings → Style & colours → Waves)
pub fn waves_on() -> bool { crate::draw::look().blobs && crate::settings::current()["theme"]["fluid"]["waves"].as_bool() != Some(false) }

/// the Fluid style's waves behind a menu's page (x, y, w, h: its box, px), as its concept: a big
/// wave of the accent flowing in from the top right, a lighter one over it, and one rising from the
/// bottom left; their edges slowly swaying (`t`, seconds). Laid only over the panel (not past its
/// rounded edge). `k`: how strong (1: as the concept; less where words lie straight on them)
#[allow(clippy::too_many_arguments)]
pub fn waves(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, accent: Color, t: f32, k: f32) {
    let _part = crate::prof::Part::new(&crate::prof::BACK_NS);
    if !waves_on() || w < 200.0 || h < 120.0 { return; }
    use tiny_skia::{GradientStop, LinearGradient, Paint, PathBuilder, Point, SpreadMode, Transform};
    let sw = |period: f32, ph: f32| (t * std::f32::consts::TAU / period + ph).sin();
    let a = |v: f32| Color::from_rgba(accent.red(), accent.green(), accent.blue(), v * k).unwrap_or(accent);
    // (a deeper tone of the accent for where a wave falls away)
    let deep = |v: f32| Color::from_rgba(accent.red() * 0.55, accent.green() * 0.42, accent.blue() * 0.62, v * k).unwrap_or(accent);
    let id = Transform::identity();
    let mut fill = |pb: PathBuilder, from: (f32, f32), to: (f32, f32), c0: Color, c1: Color| {
        let Some(path) = pb.finish() else { return };
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.blend_mode = tiny_skia::BlendMode::SourceAtop;
        match LinearGradient::new(Point::from_xy(from.0, from.1), Point::from_xy(to.0, to.1), vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)], SpreadMode::Pad, id) {
            Some(sh) => paint.shader = sh,
            None => paint.set_color(c0),
        }
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, id, None);
    };
    let (px, py) = (|f: f32| x + w * f, |f: f32| y + h * f);
    // the far wave, top right: wide and faint
    let mut pb = PathBuilder::new();
    pb.move_to(px(0.50 + 0.012 * sw(31.0, 0.0)), y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, py(0.58 + 0.02 * sw(27.0, 1.0)));
    pb.cubic_to(px(0.90), py(0.62 + 0.02 * sw(23.0, 2.0)), px(0.86), py(0.30), px(0.72 + 0.012 * sw(29.0, 0.5)), py(0.24));
    pb.cubic_to(px(0.62), py(0.20), px(0.56), py(0.08), px(0.50 + 0.012 * sw(31.0, 0.0)), y);
    pb.close();
    fill(pb, (px(1.0), py(0.0)), (px(0.62), py(0.45)), deep(0.55), deep(0.10));
    // the near wave over it: brighter, tighter to the corner
    let mut pb = PathBuilder::new();
    pb.move_to(px(0.70 + 0.012 * sw(25.0, 1.5)), y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, py(0.36 + 0.02 * sw(21.0, 0.3)));
    pb.cubic_to(px(0.955), py(0.40 + 0.02 * sw(19.0, 2.2)), px(0.93), py(0.17), px(0.86 + 0.01 * sw(26.0, 1.1)), py(0.12));
    pb.cubic_to(px(0.79), py(0.08), px(0.75), py(0.04), px(0.70 + 0.012 * sw(25.0, 1.5)), y);
    pb.close();
    fill(pb, (px(1.0), py(0.0)), (px(0.78), py(0.34)), a(0.62), a(0.14));
    // the wave from the bottom left
    let mut pb = PathBuilder::new();
    pb.move_to(x, py(0.70 + 0.015 * sw(28.0, 0.7)));
    pb.cubic_to(px(0.05), py(0.69), px(0.09), py(0.80 + 0.015 * sw(22.0, 1.9)), px(0.15 + 0.01 * sw(30.0, 0.2)), py(0.87));
    pb.cubic_to(px(0.20), py(0.92), px(0.22), py(0.97), px(0.27 + 0.012 * sw(24.0, 2.6)), y + h);
    pb.line_to(x, y + h);
    pb.close();
    fill(pb, (px(0.0), py(1.0)), (px(0.22), py(0.72)), a(0.50), deep(0.12));
}

// ── Liquid glass that bends what's behind it ────────────────────────────────────────────────
// After ybouane/liquidglass's glass shader (MIT): a rounded pane is a slab of glass with a pill
// bevel (a quarter circle seen side on, `zr` deep); light through the bevel bends by its slope, so
// near the rim what's behind is pulled in from further inside; the flat middle magnifies a touch;
// red and blue bend a little differently at the rim (a prism); the middle is frosted, the rim
// sharper; then specular lights (Blinn-Phong) on the rim, Fresnel and an inner stroke. What's behind
// is the screen's wallpaper (as the shell's glass.frag had it): a copy at the screen's size, tinted
// and frosted as much as Glass frost says, once, on a thread, read where the pane sits on the screen.
//
// Made to be drawn every frame: the lens (where each pixel looks, how it's lit) is worked out once
// a size (`Shape`: the flat middle as one span a row, only the bevel's pixels kept); a frame only
// looks pixels up through it. A pane that stays put is kept whole and copied.

use std::sync::atomic::{AtomicU64, Ordering as AtOrd};
use std::sync::Arc;

/// a screen's wallpaper for the glass: the screen's size (logical), B, G, R (3 bytes a px), already
/// made vivid and tinted as the glass tints it, and frosted as much as Glass frost says
pub struct Backdrop { pub w: usize, pub h: usize, pub px: Vec<u8> }

struct Kept { path: std::path::PathBuf, screen: (u32, u32), dark: bool, frost: u32, bd: Option<Arc<Backdrop>> }
/// Settings → Style & colours → Glass frost, in px of blur (0: clear glass)
fn frost_px() -> u32 { (crate::settings::current()["theme"]["glass"]["frost"].as_f64().unwrap_or(0.1).clamp(0.0, 1.0) * 14.0).round() as u32 }
static BACKDROPS: std::sync::Mutex<Option<HashMap<String, Kept>>> = std::sync::Mutex::new(None);
/// goes up when a wallpaper's copy is ready (or let go): what's drawn with glass is drawn again
static GLASS_GEN: AtomicU64 = AtomicU64::new(0);
pub fn glass_gen() -> u64 { GLASS_GEN.load(AtOrd::Relaxed) }

struct Ctx { bd: Arc<Backdrop>, ox: f32, oy: f32, s: f32, canvas: std::cell::Cell<Option<(u32, u32)>> }
type FinalKey = (usize, i32, i32, usize, u32);
thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
    static SHAPES: RefCell<Vec<((u32, u32, u32, u32), std::rc::Rc<Shape>)>> = const { RefCell::new(Vec::new()) };
    /// panes that stayed put, whole: (what for) -> pixels, least lately used first
    static FINALS: RefCell<Vec<(FinalKey, std::rc::Rc<Shape>, std::rc::Rc<Vec<u8>>)>> = const { RefCell::new(Vec::new()) };
    /// panes asked for once (kept whole the second time: one that moves every frame never is)
    static SEEN: RefCell<std::collections::VecDeque<FinalKey>> = const { RefCell::new(std::collections::VecDeque::new()) };
}

/// when a menu of glass was last moved (ms since the shell started; 0 never)
static MOVED_AT: AtomicU64 = AtomicU64::new(0);
pub fn glass_moved_now() { MOVED_AT.store((crate::draw::clock_s() * 1000.0) as u64 + 1, AtOrd::Relaxed); }
/// a menu of glass is being moved about: what's behind it changes every frame (no fading between)
pub fn glass_moving() -> bool { let t = MOVED_AT.load(AtOrd::Relaxed); t != 0 && ((crate::draw::clock_s() * 1000.0) as u64).saturating_sub(t) < 250 }

/// a wallpaper's copy is ready: Liquid glass's panes are glass edge to edge (nothing shows through
/// them for the compositor to blur)
pub fn glass_ready() -> bool { BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.values().any(|e| e.bd.is_some())) }

/// panes bend the wallpaper now (a glass_ctx is held, its wallpaper ready)
pub fn glass_live() -> bool { CTX.with(|c| c.borrow().is_some()) }
/// the surface's own canvas is this size (px): glass is drawn on it alone, not on a picture made
/// on the side and laid in later (its place there isn't its place on the screen)
pub fn glass_canvas(w: u32, h: u32) { CTX.with(|c| if let Some(c) = c.borrow().as_ref() { c.canvas.set(Some((w, h))); }) }

/// what the glass drawn now depends on besides the pane itself (for what keeps a drawing: "" none)
pub fn glass_stamp() -> String { CTX.with(|c| c.borrow().as_ref().map_or(String::new(), |c| format!("g{} {} {}", glass_gen(), c.ox, c.oy))) }
/// the wallpapers' copies and the panes kept, let go (the style isn't Liquid glass any more)
pub fn glass_free() {
    let had = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).take().is_some_and(|m| !m.is_empty());
    if had { GLASS_GEN.fetch_add(1, AtOrd::Relaxed); }
    SHAPES.with(|s| s.borrow_mut().clear()); FINALS.with(|s| s.borrow_mut().clear()); SEEN.with(|s| s.borrow_mut().clear());
}

/// while it's held, panes drawn bend the wallpaper behind them (see glass_ctx)
pub struct GlassCtx;
impl Drop for GlassCtx { fn drop(&mut self) { CTX.with(|c| *c.borrow_mut() = None); } }

fn box_blur(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut a = src.to_vec();
    let mut b = vec![0u8; a.len()];
    for _ in 0..3 {
        // across, then down
        for y in 0..h { for c in 0..3 {
            let mut acc: u32 = 0; let n = (2 * r + 1) as u32;
            for k in 0..=2 * r { let xx = k.saturating_sub(r).min(w - 1); acc += a[(y * w + xx) * 4 + c] as u32; }
            for x in 0..w {
                b[(y * w + x) * 4 + c] = (acc / n) as u8;
                let out = x.saturating_sub(r); let inn = (x + r + 1).min(w - 1);
                acc = acc + a[(y * w + inn) * 4 + c] as u32 - a[(y * w + out) * 4 + c] as u32;
            }
        } }
        for x in 0..w { for c in 0..3 {
            let mut acc: u32 = 0; let n = (2 * r + 1) as u32;
            for k in 0..=2 * r { let yy = k.saturating_sub(r).min(h - 1); acc += b[(yy * w + x) * 4 + c] as u32; }
            for y in 0..h {
                a[(y * w + x) * 4 + c] = (acc / n) as u8;
                let out = y.saturating_sub(r); let inn = (y + r + 1).min(h - 1);
                acc = acc + b[(inn * w + x) * 4 + c] as u32 - b[(out * w + x) * 4 + c] as u32;
            }
        } }
    }
    a
}

/// panes drawn while the returned value is held bend this screen's wallpaper (`name`, its
/// picture `path`, the screen's logical size); the canvas's top left is at `origin` on it (logical)
/// and a logical px is `scale` of the canvas's. The wallpaper's copy is made on a thread the first
/// time (until then panes are lit glass over the compositor's frost; glass_gen says when it's in)
pub fn glass_ctx(name: &str, path: Option<std::path::PathBuf>, screen: (u32, u32), origin: (i32, i32), scale: f32) -> GlassCtx {
    let Some(path) = path else { return GlassCtx };
    if screen.0 < 8 || screen.1 < 8 { return GlassCtx; }
    let dark = crate::settings::current()["theme"]["mode"].as_str() != Some("light");
    let mut g = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner());
    let shelf = g.get_or_insert_with(Default::default);
    let frost = frost_px();
    let fresh = shelf.get(name).is_some_and(|e| e.path == path && e.screen == screen && e.dark == dark && e.frost == frost);
    if !fresh {
        shelf.insert(name.to_string(), Kept { path: path.clone(), screen, dark, frost, bd: None });
        let name = name.to_string();
        std::thread::spawn(move || {
            let (w, h) = (screen.0.max(4), screen.1.max(4));
            let Some(mut px) = crate::wall::render(&path, w, h) else { return };
            let (w, h) = (w as usize, h as usize);
            if px.len() < w * h * 4 { return; }
            // a touch more vivid, then the glass's tint (so words on it read): once, here
            let tint = if dark { [20.0f32, 16.0, 16.0] } else { [255.0f32, 255.0, 255.0] };
            let mix = if dark { 0.34 } else { 0.26 };
            for p in px.chunks_exact_mut(4) {
                let lum = p[0] as f32 * 0.114 + p[1] as f32 * 0.587 + p[2] as f32 * 0.299;
                for i in 0..3 { let v = lum + (p[i] as f32 - lum) * 1.15; p[i] = (v + (tint[i] - v) * mix).clamp(0.0, 255.0) as u8; }
            }
            // (three passes of a box this wide come to about `frost` px of soft blur)
            if frost > 0 { px = box_blur(&px, w, h, (frost as usize).div_ceil(2).max(1)); }
            let mut packed = Vec::with_capacity(w * h * 3);
            for p in px.chunks_exact(4) { packed.extend_from_slice(&p[..3]); }
            drop(px);
            let bd = Arc::new(Backdrop { w, h, px: packed });
            let mut g = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(e) = g.get_or_insert_with(Default::default).get_mut(&name) {
                if e.path == path && e.screen == screen && e.dark == dark && e.frost == frost { e.bd = Some(bd); GLASS_GEN.fetch_add(1, AtOrd::Relaxed); }
            }
        });
        return GlassCtx;
    }
    let Some(bd) = shelf.get(name).and_then(|e| e.bd.clone()) else { return GlassCtx };
    CTX.with(|c| *c.borrow_mut() = Some(Ctx { bd, ox: origin.0 as f32, oy: origin.1 as f32, s: scale.max(0.5), canvas: std::cell::Cell::new(None) }));
    GlassCtx
}

/// a bevel pixel: how much of it is the pane, how it reads the copy (255: the nearest px; 1: smoothly;
/// 0: smoothly, red and blue apart), light added, Fresnel, where it
/// looks from its own place and the prism's split (both in 1/16 of the wallpaper copy's px)
#[derive(Clone, Copy)]
struct Bev { cover: u8, mix: u8, add: u8, fres: u8, dx: i16, dy: i16, cx: i8, cy: i8 }
/// a row of the pane: covered from `xs` to `xe`, flat from `xa` to `xb`; its bevel pixels start at `at`
#[derive(Clone, Copy)]
struct Row { xs: u16, xa: u16, xb: u16, xe: u16, at: u32 }
/// a pane's lens, for its size (px), corners and scale
struct Shape { w: usize, h: usize, rows: Vec<Row>, bev: Vec<Bev>, fxs: f32, fys: f32, add_flat: u8 }

/// the wallpaper copy's px to a logical px
const BK: f32 = 1.0;

fn make_shape(w: usize, h: usize, r: f32, s: f32) -> Shape {
    let (hx, hy) = (w as f32 / 2.0 / s, h as f32 / 2.0 / s);
    let r = (r / s).min(hx).min(hy).max(0.0);
    // (a wide bevel, bending hard, a clear prism and a bright rim: with a narrow, gentle one the
    // edges hardly showed it was glass)
    let zr = (hx.min(hy) * 0.8).clamp(8.0, 34.0);
    // (the bevel follows a box rounded at least as deep as it: round contours, no mitres)
    let rb = r.max(zr).min(hx).min(hy);
    let (refract, chroma) = (1.15f32, 0.55f32);
    let norm = |v: [f32; 3]| { let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); [v[0] / l, v[1] / l, v[2] / l] };
    // lights (y down): the main one up and to the left, a bounce from below right, one straight on
    let h1 = norm([-0.2, -0.35, 1.5]);
    let h2 = norm([0.15, 0.25, 1.5]);
    let l3 = norm([-0.1, -0.3, 1.0]);
    let h4 = norm([0.0, -0.45, 1.2]);
    let dot = |a: [f32; 3], b: [f32; 3]| (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).max(0.0);
    // (the light from straight above kept faint: stronger, it lay as a band under every top edge)
    let spec_of = |n: [f32; 3]| dot(n, h1).powi(90) + dot(n, h2).powi(50) * 0.3 + dot(n, l3).powi(6) * 0.1 + dot(n, h4).powi(120) * 0.12;
    let add_flat = 0u8;
    let maxd = hx.min(hy);
    let mut rows = Vec::with_capacity(h);
    let mut bev: Vec<Bev> = Vec::new();
    for yy in 0..h {
        let py = (yy as f32 + 0.5 - h as f32 / 2.0) / s;
        // the flat span, where the surface is level: inside the bevel's box by `zr` (a rounded box too)
        let (mut xa, mut xb) = (0usize, 0usize);
        if py.abs() < hy - zr - 0.5 {
            let ri = (rb - zr).max(0.0);
            let dy = py.abs() - (hy - rb);
            let xh = if dy > 0.0 { if dy < ri { (hx - rb) + (ri * ri - dy * dy).sqrt() } else { -1.0 } } else { hx - zr };
            let xh = xh - 0.75;
            if xh > 1.0 {
                xa = (((-xh) * s + w as f32 / 2.0).ceil().max(0.0) as usize).min(w);
                xb = ((xh * s + w as f32 / 2.0).floor().max(0.0) as usize).min(w);
                if xb <= xa { xa = 0; xb = 0; }
            }
        }
        let at = bev.len() as u32;
        let (mut xs, mut xe) = (usize::MAX, 0usize);
        let mut xx = 0usize;
        while xx < w {
            if xb > xa && xx == xa { xx = xb; continue; }
            let px = (xx as f32 + 0.5 - w as f32 / 2.0) / s;
            let (qx, qy) = (px.abs() - (hx - r), py.abs() - (hy - r));
            let sdf = if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() - r } else { qx.max(qy) - r };
            let cover = (0.5 - sdf * s).clamp(0.0, 1.0);
            if cover <= 0.0 { xx += 1; continue; }
            // (the bevel's distance and direction, from the rounder box)
            let (qx, qy) = (px.abs() - (hx - rb), py.abs() - (hy - rb));
            let (bsdf, nx, ny) = if qx > 0.0 && qy > 0.0 {
                let l = (qx * qx + qy * qy).sqrt().max(1e-4);
                (l - rb, qx / l * px.signum(), qy / l * py.signum())
            } else if qx > qy { (qx - rb, px.signum(), 0.0) } else { (qy - rb, 0.0, py.signum()) };
            let d = (-bsdf).max(0.0);
            let slope = if d < zr { let dd = d.max(0.35); ((zr - dd) / (dd * (2.0 * zr - dd)).sqrt()).min(3.0) } else { 0.0 };
            let depth = { let t = (d / zr).min(1.0); t * t * (3.0 - 2.0 * t) };
            let pull = 14.0 * refract * slope * (zr / 40.0);
            let (ofx, ofy) = (-nx * pull, -ny * pull);
            let nlen = (1.0 + slope * slope).sqrt();
            let n = [nx * slope / nlen, ny * slope / nlen, 1.0 / nlen];
            let (mix, cxy) = if slope <= 0.0 { (255u8, (0i8, 0i8)) } else {
                let edge = { let t = (1.0 - d / (maxd * 0.35)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
                let ca = chroma * 18.0 * (edge * 0.7 + 0.3) * BK * 16.0 * 0.5;
                let c = ((n[0] * ca).clamp(-127.0, 127.0) as i8, (n[1] * ca).clamp(-127.0, 127.0) as i8);
                (if c.0.abs() + c.1.abs() >= 3 { 0 } else { 1 }, c)
            };
            let fres = (1.0 - n[2]).powi(4);
            // the inner stroke, brighter towards the top
            let st = { let a = (sdf + 2.5).clamp(0.0, 1.0); let b = 1.0 - (sdf + 1.0).clamp(0.0, 1.0); a * b };
            let top_bias = 0.5 + 0.5 * (-py / hy).clamp(-1.0, 1.0);
            let stroke = st * (0.4 + 0.6 * top_bias) * 0.5;
            let glow = (1.0 - d / 5.0).clamp(0.0, 1.0) * 0.09;
            let env = (-ny * 0.5 + 0.5) * fres * 0.08;
            // (the lights only on the rim: further in, a light's glint lay as a line along every edge)
            let rim = (1.0 - depth) * (1.0 - depth);
            let spec = if rim > 0.004 { spec_of(n) * 0.32 * rim } else { 0.0 };
            let add = ((spec + stroke + glow + env) * 255.0).clamp(0.0, 255.0) as u8;
            bev.push(Bev { cover: (cover * 255.0) as u8, mix, add, fres: (fres * 0.2 * 255.0).clamp(0.0, 255.0) as u8,
                dx: (ofx * BK * 16.0).clamp(-32000.0, 32000.0) as i16, dy: (ofy * BK * 16.0).clamp(-32000.0, 32000.0) as i16, cx: cxy.0, cy: cxy.1 });
            if xs == usize::MAX { xs = xx; }
            xe = xx + 1;
            xx += 1;
        }
        if xs == usize::MAX { rows.push(Row { xs: 0, xa: 0, xb: 0, xe: 0, at }); continue; }
        // (no flat span: all of it counts as the bevel before it)
        if xb <= xa { xa = xe; xb = xe; }
        rows.push(Row { xs: xs.min(xa) as u16, xa: xa as u16, xb: xb as u16, xe: xe.max(xb) as u16, at });
    }
    Shape { w, h, rows, bev, fxs: 1.0, fys: 1.0, add_flat }
}

fn shape_for(w: usize, h: usize, r: f32, s: f32) -> std::rc::Rc<Shape> {
    let key = (w as u32, h as u32, r.to_bits(), s.to_bits());
    SHAPES.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(i) = c.iter().position(|e| e.0 == key) { let e = c.remove(i); let v = e.1.clone(); c.push(e); return v; }
        let v = std::rc::Rc::new(make_shape(w, h, r, s));
        // (a few MB of lenses at most)
        while c.len() > 96 || c.iter().map(|e| e.1.bev.len() * 10).sum::<usize>() > 12_000_000 { c.remove(0); }
        c.push((key, v.clone()));
        v
    })
}

#[inline(always)]
fn tex1(img: &[u8], w: usize, h: usize, x16: i32, y16: i32, c: usize) -> i32 {
    let x = x16.clamp(0, (w as i32 - 2) * 16);
    let y = y16.clamp(0, (h as i32 - 2) * 16);
    let (ix, iy, fx, fy) = ((x >> 4) as usize, (y >> 4) as usize, x & 15, y & 15);
    let i = (iy * w + ix) * 3 + c;
    let j = i + w * 3;
    let top = img[i] as i32 * (16 - fx) + img[i + 3] as i32 * fx;
    let bot = img[j] as i32 * (16 - fx) + img[j + 3] as i32 * fx;
    (top * (16 - fy) + bot * fy) >> 8
}

#[inline(always)]
fn tex3(img: &[u8], w: usize, h: usize, x16: i32, y16: i32) -> [i32; 3] {
    let x = x16.clamp(0, (w as i32 - 2) * 16);
    let y = y16.clamp(0, (h as i32 - 2) * 16);
    let (ix, iy, fx, fy) = ((x >> 4) as usize, (y >> 4) as usize, x & 15, y & 15);
    let i = (iy * w + ix) * 3;
    let (a, b) = (&img[i..i + 6], &img[i + w * 3..i + w * 3 + 6]);
    let (w00, w10, w01, w11) = ((16 - fx) * (16 - fy), fx * (16 - fy), (16 - fx) * fy, fx * fy);
    std::array::from_fn(|c| (a[c] as i32 * w00 + a[c + 3] as i32 * w10 + b[c] as i32 * w01 + b[c + 3] as i32 * w11) >> 8)
}

/// the pane's pixels through its lens, laid over `data` (a canvas `cw` x `ch`) with its top left at
/// (x0, y0); the canvas's own top left at (ox, oy) on the screen (logical); as solid as `op`.
/// `fast`: the bevel reads the nearest px (a pane on the move, drawn anew every frame); else smoothly.
/// `tint`: the card's own colour over the glass (its three bytes as the canvas has them, and how much of 256)
#[allow(clippy::too_many_arguments)]
fn lay(data: &mut [u8], cw: i32, ch: i32, x0: i32, y0: i32, sh: &Shape, bd: &Backdrop, ox: f32, oy: f32, s: f32, op: f32, fast: bool, tint: ([i32; 3], i32)) {
    let (bw, bh) = (bd.w as i32, bd.h as i32);
    let opq = (op.clamp(0.0, 1.0) * 256.0) as i32;
    let whole = opq >= 255;
    let (tc, ta) = tint;
    let mut lut = [[0u8; 256]; 3];
    for c in 0..3 { for (i, v) in lut[c].iter_mut().enumerate() { let b = (i as i32 + sh.add_flat as i32).min(255); *v = (b + (((tc[c] - b) * ta) >> 8)).clamp(0, 255) as u8; } }
    let plain = ta == 0 && sh.add_flat == 0;
    // (a canvas px's own place in the wallpaper's copy, in 1/16 px)
    let own = |v: i32, o: f32| ((o + (v as f32 + 0.5) / s) * BK * 16.0) as i32;
    for yy in 0..sh.h as i32 {
        let y = y0 + yy;
        if y < 0 || y >= ch { continue; }
        let row = sh.rows[yy as usize];
        if row.xe <= row.xs { continue; }
        let line = (y * cw) as usize * 4;
        // the flat middle: one row of the frosted copy, stepped along
        if row.xb > row.xa {
            let py = (yy as f32 + 0.5 - sh.h as f32 / 2.0) / s;
            let sy = (((oy + (y0 as f32 + sh.h as f32 / 2.0) / s + py * sh.fys) * BK) as i32).clamp(0, bh - 1);
            let src = &bd.px[(sy * bw) as usize * 3..(sy * bw + bw) as usize * 3];
            let (xa, xb) = ((x0 + row.xa as i32).max(0), (x0 + row.xb as i32).min(cw));
            if xb > xa {
                let cx = ox + (x0 as f32 + sh.w as f32 / 2.0) / s;
                let at = |x: i32| ((cx + ((x as f32 + 0.5 - x0 as f32 - sh.w as f32 / 2.0) / s) * sh.fxs) * BK * 65536.0) as i64;
                let (mut fp, step) = (at(xa), (sh.fxs / s * BK * 65536.0) as i64);
                let max = (bw as i64 - 1) << 16;
                let dst = &mut data[line + xa as usize * 4..line + xb as usize * 4];
                let first = fp >> 16;
                if whole && step == 65536 && first >= 0 && first + (xb - xa) as i64 <= bw as i64 {
                    // (a px for a px: straight across)
                    let from = &src[first as usize * 3..(first as usize + (xb - xa) as usize) * 3];
                    if plain { for (d, p) in dst.chunks_exact_mut(4).zip(from.chunks_exact(3)) { d[0] = p[0]; d[1] = p[1]; d[2] = p[2]; d[3] = 255; } }
                    else { for (d, p) in dst.chunks_exact_mut(4).zip(from.chunks_exact(3)) { d[0] = lut[0][p[0] as usize]; d[1] = lut[1][p[1] as usize]; d[2] = lut[2][p[2] as usize]; d[3] = 255; } }
                } else {
                for d in dst.chunks_exact_mut(4) {
                    let i = (fp.clamp(0, max) >> 16) as usize * 3;
                    fp += step;
                    if whole { d[0] = lut[0][src[i] as usize]; d[1] = lut[1][src[i + 1] as usize]; d[2] = lut[2][src[i + 2] as usize]; d[3] = 255; }
                    else {
                        let k = 256 - opq;
                        for c in 0..3 { d[c] = ((lut[c][src[i + c] as usize] as i32 * opq + d[c] as i32 * k) >> 8) as u8; }
                        d[3] = ((255 * opq + d[3] as i32 * k) >> 8) as u8;
                    }
                }
                }
            }
        }
        // the bevel: left of the flat span, then right of it
        let oy16 = own(y, oy);
        let mut bi = row.at as usize;
        for (a, b) in [(row.xs, row.xa), (row.xb, row.xe)] {
            for xx in a..b {
                let bv = sh.bev[bi];
                bi += 1;
                let x = x0 + xx as i32;
                if x < 0 || x >= cw { continue; }
                let (sx, sy) = (own(x, ox) + bv.dx as i32, oy16 + bv.dy as i32);
                let near = |x16: i32, y16: i32| (((y16 >> 4).clamp(0, bh - 1) * bw + (x16 >> 4).clamp(0, bw - 1)) * 3) as usize;
                let col = match bv.mix {
                    255 => { let ni = near(sx, sy); [bd.px[ni] as i32, bd.px[ni + 1] as i32, bd.px[ni + 2] as i32] }
                    1 if fast => { let ni = near(sx, sy); [bd.px[ni] as i32, bd.px[ni + 1] as i32, bd.px[ni + 2] as i32] }
                    1 => tex3(&bd.px, bd.w, bd.h, sx, sy),
                    _ if fast => { let (cx, cy) = (bv.cx as i32, bv.cy as i32); [bd.px[near(sx - cx, sy - cy)] as i32, bd.px[near(sx, sy) + 1] as i32, bd.px[near(sx + cx, sy + cy) + 2] as i32] }
                    // (the canvas's order: blue, green, red; each bent a little differently)
                    _ => { let (cx, cy) = (bv.cx as i32, bv.cy as i32); [tex1(&bd.px, bd.w, bd.h, sx - cx, sy - cy, 0), tex1(&bd.px, bd.w, bd.h, sx, sy, 1), tex1(&bd.px, bd.w, bd.h, sx + cx, sy + cy, 2)] }
                };
                let (add, fr) = (bv.add as i32, bv.fres as i32);
                let a = if whole { bv.cover as i32 } else { (bv.cover as i32 * opq) >> 8 };
                let d = &mut data[line + x as usize * 4..line + x as usize * 4 + 4];
                for c in 0..3 {
                    let v = (col[c] + add).min(255);
                    let v = v + (((255 - v) * fr) >> 8);
                    let v = v + (((tc[c] - v) * ta) >> 8);
                    d[c] = if a >= 255 { v as u8 } else { ((v * a + d[c] as i32 * (255 - a)) / 255) as u8 };
                }
                d[3] = if a >= 255 { 255 } else { ((255 * a + d[3] as i32 * (255 - a)) / 255) as u8 };
            }
        }
    }
}

/// the pane (x, y, w, h, corners r: canvas px) as glass bending the wallpaper behind it, as solid
/// as `op`; where it was drawn (at whole px: x, y, w, h), or None when there's no wallpaper to bend
/// here (none ready, or this isn't the surface's own canvas: a picture kept and moved about)
pub fn glass_card(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, op: f32, tint: Option<Color>) -> Option<(f32, f32, f32, f32)> {
    let (cw, ch) = (pm.width(), pm.height());
    let (bd, ox, oy, s) = CTX.with(|c| {
        let c = c.borrow();
        let c = c.as_ref()?;
        match c.canvas.get() { None => c.canvas.set(Some((cw, ch))), Some(k) if k != (cw, ch) => return None, _ => {} }
        Some((c.bd.clone(), c.ox, c.oy, c.s))
    })?;
    let (x0, y0, wi, hi) = (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    if wi < 4 || hi < 4 || wi > 16000 || hi > 16000 { return None; }
    let r = crate::draw::corner_now(r, wi as f32, hi as f32).min(wi as f32 / 2.0).min(hi as f32 / 2.0).max(0.0);
    let sh = shape_for(wi as usize, hi as usize, r, s);
    let done = Some((x0 as f32, y0 as f32, wi as f32, hi as f32));
    let (cw, ch) = (cw as i32, ch as i32);
    // (the card's colour over the glass, with it: its bytes as the canvas has them)
    let tn = tint.map_or(([0i32; 3], 0i32), |t| ([(t.red() * 255.0) as i32, (t.green() * 255.0) as i32, (t.blue() * 255.0) as i32], (t.alpha() * 256.0) as i32));
    let tkey = ((tn.0[0] as u32) << 24) | ((tn.0[1] as u32) << 16) | ((tn.0[2] as u32) << 8) | (tn.1.min(255) as u32);
    if op < 0.999 { lay(pm.data_mut(), cw, ch, x0, y0, &sh, &bd, ox, oy, s, op, true, tn); return done; }
    // (kept whole once it's asked for twice in the same place)
    let key: FinalKey = (std::rc::Rc::as_ptr(&sh) as usize, (ox * s).round() as i32 + x0, (oy * s).round() as i32 + y0, Arc::as_ptr(&bd) as usize, tkey);
    let kept = FINALS.with(|f| { let mut f = f.borrow_mut(); f.iter().position(|e| e.0 == key).map(|i| { let e = f.remove(i); let v = e.2.clone(); f.push(e); v }) });
    let pix = match kept {
        Some(v) => v,
        None => {
            let again = SEEN.with(|q| { let mut q = q.borrow_mut(); if q.contains(&key) { true } else { if q.len() >= 256 { q.pop_front(); } q.push_back(key); false } });
            if !again { lay(pm.data_mut(), cw, ch, x0, y0, &sh, &bd, ox, oy, s, 1.0, true, tn); return done; }
            let mut v = vec![0u8; sh.w * sh.h * 4];
            lay(&mut v, sh.w as i32, sh.h as i32, 0, 0, &sh, &bd, ox + x0 as f32 / s, oy + y0 as f32 / s, s, 1.0, false, tn);
            let v = std::rc::Rc::new(v);
            FINALS.with(|f| {
                let mut f = f.borrow_mut();
                while !f.is_empty() && f.iter().map(|e| e.2.len()).sum::<usize>() + v.len() > 12_000_000 { f.remove(0); }
                f.push((key, sh.clone(), v.clone()));
            });
            v
        }
    };
    // laid over what's there: the flat span copied, the bevel as much as it covers
    let data = pm.data_mut();
    for yy in 0..sh.h as i32 {
        let yc = y0 + yy;
        if yc < 0 || yc >= ch { continue; }
        let row = sh.rows[yy as usize];
        if row.xe <= row.xs { continue; }
        let (a, b) = ((x0 + row.xs as i32).max(0), (x0 + row.xe as i32).min(cw));
        if b <= a { continue; }
        let (fa, fb) = ((x0 + row.xa as i32).clamp(a, b), (x0 + row.xb as i32).clamp(a, b));
        let src = &pix[(yy as usize * sh.w + (a - x0) as usize) * 4..(yy as usize * sh.w + (b - x0) as usize) * 4];
        let dst = &mut data[(yc * cw + a) as usize * 4..(yc * cw + b) as usize * 4];
        let (la, lb) = ((fa - a) as usize * 4, (fb - a) as usize * 4);
        if lb > la { dst[la..lb].copy_from_slice(&src[la..lb]); }
        for (range_a, range_b) in [(0, la), (lb, dst.len())] {
            for (d, sp) in dst[range_a..range_b].chunks_exact_mut(4).zip(src[range_a..range_b].chunks_exact(4)) {
                let al = sp[3] as u32;
                if al == 255 { d.copy_from_slice(sp); continue; }
                if al == 0 { continue; }
                for c in 0..4 { d[c] = (sp[c] as u32 + d[c] as u32 * (255 - al) / 255).min(255) as u8; }
            }
        }
    }
    done
}

/// what's already drawn in a box of the canvas (px) turned to frosted glass, as solid as it was (a
/// shape that isn't a rounded box: the island's ears); nothing without a wallpaper to show
pub fn glass_atop(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let Some((bd, ox, oy, s)) = CTX.with(|c| c.borrow().as_ref().map(|c| (c.bd.clone(), c.ox, c.oy, c.s))) else { return };
    let (x0, y0, x1, y1) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw), ((y + h).ceil() as i32).min(ch));
    let data = pm.data_mut();
    for py in y0..y1 {
        let sy = (((oy + (py as f32 + 0.5) / s) * BK) as i32).clamp(0, bd.h as i32 - 1) as usize;
        for px in x0..x1 {
            let i = ((py * cw + px) * 4) as usize;
            let a = data[i + 3] as u32;
            if a == 0 { continue; }
            let sx = (((ox + (px as f32 + 0.5) / s) * BK) as i32).clamp(0, bd.w as i32 - 1) as usize;
            let j = (sy * bd.w + sx) * 3;
            for c in 0..3 { data[i + c] = (bd.px[j + c] as u32 * a / 255) as u8; }
        }
    }
}

/// the Cyberpunk style's static on a panel (the shell's ui/PanelFx + panelfx.frag): a light line
/// every 3 px, and HUD marks (a yellow tick along the top past the cut, an accent bracket at the
/// bottom right). On a menu its static moves: the lines crawl down and a scan bar (a soft band of
/// the accent with a bright leading edge) sweeps down it every 4.5 s; the bar and the dock stay still
pub fn cyber(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color) {
    if w < 8.0 || h < 8.0 { return; }
    // (a menu that lays its moving lines on by itself each frame (cyber_scan): only the marks here)
    if !SCAN_LATER.with(|c| c.get()) { cyber_scan(pm, x, y, w, h, s, accent); }
    cyber_marks(pm, x, y, w, h, s, accent);
}

thread_local! {
    /// a menu's background is being kept to be used again: Cyberpunk's lines are left off it, laid
    /// on each frame with cyber_scan (the background drawn again 20 times a second for them was
    /// most of what it took to draw Settings: it went in jerks)
    static SCAN_LATER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Cyberpunk's moving lines left off what's drawn until the returned guard goes (see SCAN_LATER)
pub struct ScanLater(bool);
impl Drop for ScanLater { fn drop(&mut self) { SCAN_LATER.with(|c| c.set(self.0)); } }
pub fn scan_later() -> ScanLater { ScanLater(SCAN_LATER.with(|c| c.replace(true))) }

/// Cyberpunk's lines move on menus now (the style, animations on)
pub fn scan_live() -> bool { crate::draw::look().chamfer && crate::draw::animations_on() }

/// How a menu's moving lines are drawn. Live: as they are now. The other three are for ScanKeep:
/// without them, and with the panel all the lines' white or all the bar's accent under what's on it
#[derive(Clone, Copy, PartialEq)]
pub enum ScanMode { Live, Plain, White, Accent }
thread_local! {
    static SCAN_MODE: std::cell::Cell<ScanMode> = const { std::cell::Cell::new(ScanMode::Live) };
    /// the panels whose lines moved in what was just drawn (ScanKeep::build: one, or it isn't kept)
    static SCAN_RECTS: std::cell::RefCell<Vec<[f32; 5]>> = const { std::cell::RefCell::new(Vec::new()) };
    /// the lines as at this moment (ms) instead of now (the tests, and the check of a kept menu)
    static SCAN_AT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}
struct ScanModeWas(ScanMode);
impl Drop for ScanModeWas { fn drop(&mut self) { SCAN_MODE.with(|c| c.set(self.0)); } }
fn scan_mode(m: ScanMode) -> ScanModeWas { ScanModeWas(SCAN_MODE.with(|c| c.replace(m))) }

/// where the lines are at a moment: how far the light rows have crawled, the scan bar's leading
/// edge and its height (logical px; no edge: between two sweeps, or nothing moves)
struct ScanAt { drift: i32, sweep: f32, bar_h: f32 }
fn scan_at(lh: f32, moving: bool) -> ScanAt {
    // (whole milliseconds: counted in f32 seconds the clock's steps grow with the hours the shell
    // has run, 16 ms after a day and a half, and the bar went down in those steps)
    let ms = SCAN_AT.with(|c| c.get()).unwrap_or_else(crate::draw::clock_ms);
    let bar_h = (lh * 0.45).min(160.0);
    if !moving { return ScanAt { drift: 0, sweep: 0.0, bar_h }; }
    let t = (ms % 5400) as f32 / 4500.0;
    ScanAt { drift: ((ms / 50) % 384) as i32, sweep: if t <= 1.0 { 1.0 + t * (lh + bar_h) } else { 0.0 }, bar_h }
}
impl ScanAt {
    /// a row's light line (one in three, in logical px)
    fn lit(&self, ly: f32) -> bool { (ly.floor() as i32 - self.drift).rem_euclid(3) == 0 }
    /// how much of the bar's accent a row gets, in 256ths (90 at most, at its leading edge)
    fn bar(&self, ly: f32) -> i32 {
        let t = if self.sweep > 0.0 { (ly - (self.sweep - self.bar_h)) / self.bar_h } else { -1.0 };
        let a = if t > 0.0 && t < 1.0 { if t < 0.8 { 0.07 * t / 0.8 } else if t < 0.97 { 0.07 + 0.09 * (t - 0.8) / 0.17 } else { 0.16 + 0.19 * (t - 0.97) / 0.03 } } else { 0.0 };
        (a * 256.0).round() as i32
    }
}
/// the light lines' strength, in 256ths
const SCAN_LINE: i32 = 19;

/// Cyberpunk's lines on a panel: one light row in three (crawling on a menu) and the scan bar
pub fn cyber_scan(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color) {
    if w < 8.0 || h < 8.0 { return; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let moving = crate::draw::in_menu() && crate::draw::animations_on();
    let acc = [(accent.red() * 255.0) as i32, (accent.green() * 255.0) as i32, (accent.blue() * 255.0) as i32];
    let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
    let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
    let mode = SCAN_MODE.with(|c| c.get());
    if moving && mode != ScanMode::Live {
        // (for ScanKeep: the panel without its lines, or all of what a line or the bar goes towards)
        SCAN_RECTS.with(|r| r.borrow_mut().push([x, y, w, h, s]));
        if mode == ScanMode::Plain { return; }
        let data = pm.data_mut();
        for py in y0..y1 {
            let row = (py * cw) as usize * 4;
            for px in data[row + x0 as usize * 4..row + x1 as usize * 4].chunks_exact_mut(4) {
                let pa = px[3] as i32;
                if pa == 0 { continue; }
                for c in 0..3 { px[c] = if mode == ScanMode::White { pa } else { (acc[c] * pa * 257) >> 16 } as u8; }
            }
        }
        return;
    }
    let at = scan_at(h / s, moving);
    let data = pm.data_mut();
    for py in y0..y1 {
        let ly = (py as f32 + 0.5 - y) / s;
        let a_line: i32 = if at.lit(ly) { SCAN_LINE } else { 0 };
        // (in 256ths, whole numbers: each pixel's sums in floats took most of a frame on a big menu)
        let a_bar = at.bar(ly);
        if a_line == 0 && a_bar == 0 { continue; }
        let row = (py * cw) as usize * 4;
        for px in data[row + x0 as usize * 4..row + x1 as usize * 4].chunks_exact_mut(4) {
            let pa = px[3] as i32;
            if pa == 0 { continue; }
            // (over what's there, only as much as the panel is there)
            for c in 0..3 {
                let mut v = px[c] as i32;
                if a_line > 0 { v += ((pa - v) * a_line + 128) >> 8; }
                if a_bar > 0 { v += ((((acc[c] * pa * 257) >> 16) - v) * a_bar + 128) >> 8; }
                px[c] = v.clamp(0, pa) as u8;
            }
        }
    }
}

/// `dst` a part of the way to `to` (`k` 256ths, 128 at most), a byte at a time
fn toward(dst: &mut [u8], to: &[u8], k: i32) {
    let k = k.clamp(0, 128) as i16;
    for (d, t) in dst.iter_mut().zip(to) {
        let v = *d as i16;
        *d = (v + (((*t as i16 - v) * k + 128) >> 8)) as u8;
    }
}

/// A menu kept for Cyberpunk's moving lines, so they go with every frame of the screen without
/// the menu drawn again each time (a whole menu takes 4 ms; a 240 Hz screen's frame is 4 ms long.
/// Drawn 50 times a second off a timer instead, the bar went down in jerks). The lines lie
/// under what's on the menu, so three pictures of it are kept: without the lines, and with the
/// panel all white, all accent under it. A row with a line is the first a part of the way to the
/// second, the bar's rows on to the third: the same sums as drawing them, whatever is on top.
#[derive(Default)]
pub struct ScanKeep {
    plain: Vec<u8>, white: Vec<u8>, accent: Vec<u8>,
    /// `plain` with the light rows as they are at `base_drift`: what a frame starts from
    base: Vec<u8>, base_drift: Option<i32>,
    /// the panel the lines are on (x, y, w, h in the picture's px, its scale); the picture's width
    rect: [f32; 5], w: usize,
    ok: bool,
    /// the bar's rows in the frame last made from this (None: none made yet)
    shown: Option<(usize, usize)>,
    /// the menu is being drawn whole again: kept on if that turns out the same (still_same)
    held: bool,
    tmp: Vec<u8>,
}

/// The moving lines stay where they are while this lives (a whole draw of a menu: what's kept of
/// it is compared with it, at one moment)
pub struct ScanClock(bool);
impl Drop for ScanClock { fn drop(&mut self) { if self.0 { SCAN_AT.with(|c| c.set(None)); } } }
pub fn scan_clock() -> ScanClock {
    ScanClock(SCAN_AT.with(|c| if c.get().is_none() { c.set(Some(crate::draw::clock_ms())); true } else { false }))
}

impl ScanKeep {
    /// what's on the menu changed (it's drawn whole again): nothing kept holds
    pub fn clear(&mut self) { self.ok = false; self.held = false; self.shown = None; self.base_drift = None; }
    /// the menu is about to be drawn whole: what's kept isn't used until it's seen to be the same
    pub fn doubt(&mut self) { if self.ok { self.ok = false; self.held = true; } }
    /// the menu drawn whole (under scan_clock): what was kept holds if it gives this very picture.
    /// A draw that changed nothing to see (something looked up again, the same as before) used to
    /// cost the menu kept anew, three drawings of it: the bar stood still for two frames each time
    pub fn still_same(&mut self, canvas: &[u8]) {
        if !std::mem::take(&mut self.held) { return; }
        self.ok = true;
        let mut tmp = std::mem::take(&mut self.tmp);
        tmp.resize(canvas.len(), 0);
        let same = self.paint(&mut tmp).is_some()
            && canvas.chunks(4096).zip(tmp.chunks(4096)).all(|(a, b)| a.iter().zip(b).fold(0u8, |m, (x, y)| m.max(x.abs_diff(*y))) <= 2);
        self.tmp = tmp;
        if !same { self.clear(); }
    }
    pub fn ready(&self) -> bool { self.ok }
    /// the kept picture's size (px)
    pub fn size(&self) -> (usize, usize) { (self.w, if self.w > 0 { self.plain.len() / (self.w * 4) } else { 0 }) }

    /// keeps the menu: `paint` draws it whole into the canvas (called three times), and the canvas
    /// ends as it is now. False: nothing kept (no panel with moving lines on it, or more than one),
    /// the canvas drawn the usual way
    pub fn build(&mut self, canvas: &mut [u8], w: usize, mut paint: impl FnMut(&mut [u8])) -> bool {
        self.clear();
        SCAN_RECTS.with(|r| r.borrow_mut().clear());
        for (mode, keep) in [(ScanMode::Plain, &mut self.plain), (ScanMode::White, &mut self.white), (ScanMode::Accent, &mut self.accent)] {
            let _m = scan_mode(mode);
            paint(canvas);
            keep.clear();
            keep.extend_from_slice(canvas);
        }
        let rects = SCAN_RECTS.with(|r| std::mem::take(&mut *r.borrow_mut()));
        // (each drawing told of its panel: the same one three times)
        if w == 0 || rects.len() != 3 || rects[1] != rects[0] || rects[2] != rects[0] { paint(canvas); return false; }
        self.rect = rects[0];
        self.w = w;
        self.ok = true;
        if self.paint(canvas).is_none() { self.clear(); paint(canvas); return false; }
        if std::env::var_os("MONOLITH_SCAN_CHECK").is_some() {
            // (the test session: the kept menu against the menu drawn the usual way, at one moment)
            let was = SCAN_AT.with(|c| c.get());
            let ms = was.unwrap_or_else(crate::draw::clock_ms);
            SCAN_AT.with(|c| c.set(Some(ms)));
            let mut live = vec![0u8; canvas.len()];
            paint(&mut live);
            self.clear(); self.ok = true;
            let mut kept = vec![0u8; canvas.len()];
            let _ = self.paint(&mut kept);
            SCAN_AT.with(|c| c.set(was));
            let (worst, off) = live.iter().zip(&kept).fold((0u8, 0usize), |(m, n), (a, b)| { let d = a.abs_diff(*b); (m.max(d), n + (d > 2) as usize) });
            eprintln!("scan check: kept against drawn, worst difference {worst} of 255, {off} of {} values more than 2 apart", live.len());
            self.clear(); self.ok = true;
            let _ = self.paint(canvas);
        }
        true
    }

    /// a frame from what's kept, the lines where they are now. The rows that differ from the
    /// frame made before (first, one past the last); None: the canvas isn't the kept size
    pub fn paint(&mut self, canvas: &mut [u8]) -> Option<(usize, usize)> {
        let row = self.w * 4;
        if !self.ok || row == 0 || canvas.len() != self.plain.len() || self.white.len() != self.plain.len() || self.accent.len() != self.plain.len() { return None; }
        let rows = canvas.len() / row;
        let [_, y, _, h, s] = self.rect;
        let at = scan_at(h / s, true);
        let (y0, y1) = ((y.floor() as i32).clamp(0, rows as i32) as usize, ((y + h).ceil() as i32).clamp(0, rows as i32) as usize);
        let ly = |py: usize| (py as f32 + 0.5 - y) / s;
        let mut all = self.shown.is_none();
        if self.base_drift != Some(at.drift) || self.base.len() != self.plain.len() {
            // (the light rows moved on, 20 times a second: where a frame starts from made again)
            self.base.clear();
            self.base.extend_from_slice(&self.plain);
            for py in (y0..y1).filter(|py| at.lit(ly(*py))) { toward(&mut self.base[py * row..(py + 1) * row], &self.white[py * row..(py + 1) * row], SCAN_LINE); }
            self.base_drift = Some(at.drift);
            all = true;
        }
        canvas.copy_from_slice(&self.base);
        let mut band = (0usize, 0usize);
        for py in y0..y1 {
            let k = at.bar(ly(py));
            if k <= 0 { continue; }
            toward(&mut canvas[py * row..(py + 1) * row], &self.accent[py * row..(py + 1) * row], k);
            band = if band.1 == 0 { (py, py + 1) } else { (band.0, py + 1) };
        }
        let was = self.shown.replace(band);
        if all { return Some((0, rows)); }
        Some(match (was.filter(|b| b.1 > b.0), band.1 > band.0) {
            (Some(b), true) => (b.0.min(band.0), b.1.max(band.1)),
            (Some(b), false) => b,
            (None, true) => band,
            (None, false) => (0, 0),
        })
    }
}

#[cfg(test)]
mod scan_test {
    use super::*;
    // a kept menu's frame is the menu drawn with its lines, under whatever lies on the panel
    #[test]
    fn kept_is_as_drawn() {
        let (w, h) = (96u32, 400u32);
        let accent = Color::from_rgba8(0, 229, 255, 255);
        let paint = |canvas: &mut [u8]| {
            canvas.fill(0);
            let mut pm = PixmapMut::from_bytes(canvas, w, h).unwrap();
            let _menu = crate::draw::bubbly();
            // (a see-through panel, its lines, then things over it: solid, see-through, soft-edged)
            crate::draw::Painter::pill_plain(&mut pm, 2.0, 2.0, 92.0, 396.0, 12.0, Color::from_rgba8(14, 16, 24, 230));
            cyber_scan(&mut pm, 2.0, 2.0, 92.0, 396.0, 1.0, accent);
            crate::draw::Painter::pill_plain(&mut pm, 10.0, 20.0, 40.0, 120.0, 9.0, Color::from_rgba8(240, 240, 240, 255));
            crate::draw::Painter::pill_plain(&mut pm, 30.0, 100.0, 60.0, 200.0, 20.0, Color::from_rgba8(200, 30, 60, 120));
            crate::draw::Painter::pill_plain(&mut pm, 6.0, 330.0, 84.0, 50.0, 25.0, Color::from_rgba8(0, 0, 0, 60));
        };
        if !crate::draw::animations_on() { return; }
        let mut keep = ScanKeep::default();
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        // (moments with the bar at the top, half-way, leaving, and between two sweeps)
        for ms in [40u64, 1210, 2377, 3333, 4444, 5000, 123_456_789] {
            SCAN_AT.with(|c| c.set(Some(ms)));
            assert!(keep.build(&mut canvas, w as usize, paint), "kept");
            let mut live = vec![0u8; canvas.len()];
            paint(&mut live);
            let worst = live.iter().zip(&canvas).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 2, "at {ms} ms the kept frame is {worst} of 255 off the drawn one");
            // (and a frame later, from what's kept alone)
            SCAN_AT.with(|c| c.set(Some(ms + 4)));
            let rows = keep.paint(&mut canvas).expect("a frame");
            paint(&mut live);
            let worst = live.iter().zip(&canvas).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 2, "at {} ms the next frame is {worst} of 255 off the drawn one", ms + 4);
            assert!(rows.1 <= h as usize);
            // (drawn whole again and the same: still kept; with something else on it: not)
            keep.doubt();
            assert!(!keep.ready());
            keep.still_same(&live);
            assert!(keep.ready(), "the same picture keeps it");
            let mut other = live.clone();
            for v in other[4000..4400].iter_mut() { *v = v.wrapping_add(40); }
            keep.doubt();
            keep.still_same(&other);
            assert!(!keep.ready(), "another picture doesn't");
        }
        SCAN_AT.with(|c| c.set(None));
    }
}

/// Cyberpunk's HUD marks on a panel (a yellow tick along the top, an accent bracket bottom right)
fn cyber_marks(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color) {
    let (lw, lh) = (w / s, h / s);
    let yellow = crate::draw::c(0xfc, 0xee, 0x0a, 255);
    let cut = (w.min(h) * 0.24).clamp(4.0 * s, 18.0 * s);
    if lw > 120.0 { crate::draw::Painter::pill_plain(pm, x + cut + 10.0 * s, y, 38.0 * s, 2.0 * s, 0.0, yellow); }
    if lw > 120.0 && lh > 60.0 {
        crate::draw::Painter::pill_plain(pm, x + w - cut - 10.0 * s - 22.0 * s, y + h - 2.0 * s, 22.0 * s, 2.0 * s, 0.0, accent);
        crate::draw::Painter::pill_plain(pm, x + w - 2.0 * s, y + h - cut - 10.0 * s - 14.0 * s, 2.0 * s, 14.0 * s, 0.0, accent);
    }
}

// ── Christmas ───────────────────────────────────────────────────────────────────────────────

fn xmas() -> serde_json::Value { crate::settings::current()["theme"]["christmas"].clone() }
/// snow on panels and falling in menus (Settings → Style & colours → Snow; the Christmas style)
pub fn snow_on() -> bool { crate::draw::look().festive && xmas()["snow"].as_bool() != Some(false) }
/// the lights along the bar (… → Lights)
pub fn lights_on() -> bool { crate::draw::look().festive && xmas()["lights"].as_bool() != Some(false) }

fn hash(n: f32) -> f32 { ((n * 12.9898).sin() * 43758.547).fract().abs() }

/// Christmas: whether the menus' background is knitted (Settings → Styles → Knitted pattern)
pub fn knit_on() -> bool { crate::draw::look().festive && xmas()["knit"].as_bool() != Some(false) }

// The jumper's motifs, a stitch a character (drawn here, for Monolith): a reindeer, a snowflake,
// a pine, two diamonds.
const DEER: [&str; 13] = [
    "..........X...X",
    "..........XX.XX",
    "...........XXX.",
    "...........XXXX",
    "...........XX..",
    "X.XXXXXXXXXXX..",
    ".XXXXXXXXXXXX..",
    ".XXXXXXXXXXXX..",
    ".XXXXXXXXXXX...",
    ".XX.X....XX.X..",
    ".X...X...X...X.",
    ".X...X...X...X.",
    "XX..XX..XX..XX.",
];
const FLAKE: [&str; 11] = [
    ".....X.....",
    "...X.X.X...",
    "....XXX....",
    ".X...X...X.",
    "..X.XXX.X..",
    "XXXXX.XXXXX",
    "..X.XXX.X..",
    ".X...X...X.",
    "....XXX....",
    "...X.X.X...",
    ".....X.....",
];
const PINE: [&str; 11] = [
    "....X....",
    "...XXX...",
    "..XXXXX..",
    "...XXX...",
    "..XXXXX..",
    ".XXXXXXX.",
    "..XXXXX..",
    ".XXXXXXX.",
    "XXXXXXXXX",
    "....X....",
    "....X....",
];
const GEM: [&str; 5] = ["..X..", ".X.X.", "X.X.X", ".X.X.", "..X.."];
const RING: [&str; 7] = ["...X...", "..X.X..", ".X...X.", "X..X..X", ".X...X.", "..X.X..", "...X..."];

/// the pattern's stitches, one repeat of it: KNIT_W across, KNIT_H down. Bands as on a jumper:
/// lines and dots, reindeer with snowflakes between them, a zigzag, pines with diamonds; then
/// the same again half a repeat along, the reindeer looking the other way
const KNIT_W: usize = 48;
const KNIT_H: usize = 88;
fn knit_stitches() -> &'static [bool] {
    static S: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let mut g = vec![false; KNIT_W * KNIT_H];
        let mut set = |c: i32, r: i32| { g[(r.rem_euclid(KNIT_H as i32)) as usize * KNIT_W + c.rem_euclid(KNIT_W as i32) as usize] = true; };
        let mut stamp = |m: &[&str], c0: i32, r0: i32, flip: bool, set: &mut dyn FnMut(i32, i32)| {
            for (r, row) in m.iter().enumerate() {
                let n = row.len() as i32;
                for (c, ch) in row.bytes().enumerate() { if ch == b'X' { set(c0 + if flip { n - 1 - c as i32 } else { c as i32 }, r0 + r as i32); } }
            }
        };
        let _ = &mut stamp;
        for half in 0..2i32 {
            let (r0, shift, flip) = (half * 44, half * 24, half == 1);
            for c in 0..KNIT_W as i32 {
                // the lines, the dots between two of them, the zigzag between the other two
                for r in [0, 4, 22, 28] { set(c, r0 + r); }
                if c % 2 == 0 { set(c, r0 + 2); }
                match c % 4 { 0 => set(c, r0 + 24), 2 => set(c, r0 + 26), _ => set(c, r0 + 25) }
            }
            // reindeer, a small diamond, a snowflake, a small diamond
            stamp(&DEER, shift + 2, r0 + 7, flip, &mut set);
            stamp(&GEM, shift + 20, r0 + 11, false, &mut set);
            stamp(&FLAKE, shift + 28, r0 + 8, false, &mut set);
            stamp(&GEM, shift + 41, r0 + 11, false, &mut set);
            // pines and diamonds, twice in a repeat
            for k in 0..2 {
                stamp(&PINE, shift / 2 + k * 24 + 2, r0 + 31, false, &mut set);
                stamp(&RING, shift / 2 + k * 24 + 14, r0 + 33, false, &mut set);
            }
        }
        g
    })
}

thread_local! {
    /// the pattern as pixels for a stitch size: how light each pixel is (0..255)
    static KNIT_TILE: std::cell::RefCell<Option<(usize, std::rc::Rc<Vec<u8>>)>> = const { std::cell::RefCell::new(None) };
}

/// one repeat of it, `u` pixels a stitch: every stitch a little V as knitting is (the fabric's
/// faint, a motif's light), a motif's stitches filled a touch between the strokes so it reads as
/// a shape
fn knit_tile(u: usize) -> std::rc::Rc<Vec<u8>> {
    KNIT_TILE.with(|t| {
        if let Some((k, v)) = t.borrow().as_ref() { if *k == u { return v.clone(); } }
        let st = knit_stitches();
        let (tw, th) = (KNIT_W * u, KNIT_H * u);
        let mut px = vec![0u8; tw * th];
        let half = (u as f32 - 1.0) / 2.0;
        for y in 0..th { for x in 0..tw {
            let lit = st[(y / u) * KNIT_W + x / u];
            let (cx, cy) = ((x % u) as f32, (y % u) as f32);
            let v = ((cx - half).abs() - half * (1.0 - cy / (u as f32 - 1.0).max(1.0))).abs() <= 0.5;
            px[y * tw + x] = match (lit, v) { (true, true) => 30, (true, false) => 13, (false, true) => 7, (false, false) => 0 };
        } }
        let v = std::rc::Rc::new(px);
        *t.borrow_mut() = Some((u, v.clone()));
        v
    })
}

/// Christmas: the menus' background knitted like a winter jumper, tone on tone: where the panel
/// is, as solid as it is there (its round corners stay its own). Menus and windows only: on the
/// bar and the dock there's no room for a band of it
pub fn knit(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32) {
    if !knit_on() || w < 200.0 * s || h < 120.0 * s { return; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw), ((y + h).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    let u = ((3.0 * s).round() as usize).max(2);
    let tile = knit_tile(u);
    let (tw, th) = ((KNIT_W * u) as i32, (KNIT_H * u) as i32);
    // (the repeat centred on the panel, so it's cut the same at both sides; from its top down)
    let ox = (x + w / 2.0).round() as i32 - tw / 2;
    let oy = y.round() as i32 + (6 * u) as i32;
    // (a warm white wool; canvas order: blue, green, red)
    let wool = [236u32, 246, 252];
    let data = pm.data_mut();
    for py in y0..y1 {
        let trow = &tile[((py - oy).rem_euclid(th) * tw) as usize..][..tw as usize];
        let row = &mut data[((py * cw + x0) * 4) as usize..((py * cw + x1) * 4) as usize];
        let mut tx = (x0 - ox).rem_euclid(tw) as usize;
        for p in row.chunks_exact_mut(4) {
            let a = trow[tx] as u32;
            tx += 1; if tx == tw as usize { tx = 0; }
            if a == 0 || p[3] == 0 { continue; }
            let pa = p[3] as u32;
            for k in 0..3 {
                let d = p[k] as u32;
                let want = wool[k] * pa / 255;
                p[k] = if want >= d { (d + (want - d) * a / 255) as u8 } else { (d - (d - want) * a / 255) as u8 };
            }
        }
    }
}

/// the Christmas style on a panel: snow lying along its top edge, a little uneven, with icicles
/// hanging from it here and there; and, on a menu, snow falling slowly through it
pub fn festive(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32) {
    if !snow_on() || w < 60.0 * s || h < 30.0 * s { return; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (lw, _lh) = (w / s, h / s);
    let snow = [250u8, 252, 255];
    let data = pm.data_mut();
    // (over the panel only, as solid as it is there: a premultiplied blend toward the snow)
    let mut put = |px: i32, py: i32, a: f32, c: [u8; 3]| {
        if px < 0 || py < 0 || px >= cw || py >= ch || a <= 0.0 { return; }
        let i = ((py * cw + px) * 4) as usize;
        let pa = data[i + 3] as f32;
        if pa < 1.0 { return; }
        let a = a.min(1.0);
        // (canvas order: blue, green, red)
        let t = [c[2], c[1], c[0]];
        for k in 0..3 { data[i + k] = (data[i + k] as f32 + (t[k] as f32 * pa / 255.0 - data[i + k] as f32) * a).round().clamp(0.0, pa) as u8; }
    };
    // the snow along the top: a soft heap (2–7 px), its own shape from the panel's width
    let seed = (lw / 37.0).floor() + (lw % 37.0);
    let depth = |u: f32| -> f32 {
        let a = (u * 0.021 + hash(seed) * 6.0).sin() * 0.5 + 0.5;
        let b = (u * 0.057 + hash(seed + 1.0) * 6.0).sin() * 0.5 + 0.5;
        4.0 + 4.5 * a + 2.5 * b
    };
    for px in (x.floor() as i32)..((x + w).ceil() as i32) {
        let u = (px as f32 + 0.5 - x) / s;
        // (thinner towards the panel's ends, where it slides off)
        let end = (u.min(lw - u) / 26.0).clamp(0.0, 1.0);
        let d = depth(u) * (0.3 + 0.7 * end) * s;
        let top = y;
        for py in (top.floor() as i32)..((top + d + 2.0 * s).ceil() as i32) {
            let dy = py as f32 + 0.5 - top;
            let a = (d - dy + 0.5).clamp(0.0, 1.0);
            if a > 0.0 { put(px, py, a * 0.96, snow); }
            // (a faint blue shade just under it)
            else if dy - d < 2.0 * s { put(px, py, 0.18 * (1.0 - (dy - d) / (2.0 * s)), [150, 185, 215]); }
        }
    }
    // icicles: thin, tapering, a few along it
    let n = ((lw / 70.0) as i32).clamp(1, 14);
    for k in 0..n {
        let f = (k as f32 + 0.5 + (hash(seed + k as f32 * 3.1) - 0.5) * 0.6) / n as f32;
        let u = f * lw;
        if u < 24.0 || u > lw - 24.0 { continue; }
        let len = (5.0 + 9.0 * hash(seed + k as f32 * 7.7)) * s;
        let wid = (2.0 + 1.5 * hash(seed + k as f32 * 5.3)) * s;
        let top = y + depth(u) * s - 0.5 * s;
        let cx = x + u * s;
        for py in (top.floor() as i32)..((top + len).ceil() as i32) {
            let t = ((py as f32 + 0.5 - top) / len).clamp(0.0, 1.0);
            let half = wid * (1.0 - t) / 2.0;
            for px in ((cx - half - 1.0).floor() as i32)..((cx + half + 1.0).ceil() as i32) {
                let dx = (px as f32 + 0.5 - cx).abs();
                let a = (half - dx + 0.5).clamp(0.0, 1.0) * (0.92 - 0.3 * t);
                put(px, py, a, [225, 240, 252]);
            }
        }
    }
    // snow falling, on menus: flakes drifting down and swaying a little
    if crate::draw::in_menu() && crate::draw::animations_on() {
        let t = crate::draw::clock_s();
        let count = ((w * h) / (s * s) / 5200.0).clamp(6.0, 90.0) as i32;
        for k in 0..count {
            let kf = k as f32;
            let speed = 14.0 + 22.0 * hash(kf * 1.7 + 0.3);
            let size = (0.9 + 1.4 * hash(kf * 2.9 + 0.7)) * s;
            let fy = y + ((t * speed + hash(kf * 4.1) * 1000.0) % (h / s + 10.0) - 5.0) * s;
            let fx = x + (hash(kf * 6.3) * lw + (t * 0.6 + kf).sin() * 6.0) * s;
            let alpha = 0.45 + 0.4 * hash(kf * 8.9);
            for py in ((fy - size - 1.0).floor() as i32)..((fy + size + 1.0).ceil() as i32) {
                for px in ((fx - size - 1.0).floor() as i32)..((fx + size + 1.0).ceil() as i32) {
                    let d = ((px as f32 + 0.5 - fx).powi(2) + (py as f32 + 0.5 - fy).powi(2)).sqrt();
                    let a = (size - d + 0.5).clamp(0.0, 1.0) * alpha;
                    put(px, py, a, snow);
                }
            }
        }
    }
}

/// the lights along the bar: a wire sagging between little hooks under its top edge, a bulb on
/// each dip in red, gold, green and ice blue, each glowing and twinkling on its own beat
#[allow(clippy::too_many_arguments)]
pub fn bar_lights(pm: &mut PixmapMut, x0: f32, x1: f32, y: f32, s: f32, wire: Color) {
    if !lights_on() || x1 - x0 < 60.0 * s { return; }
    let t = if crate::draw::animations_on() { crate::draw::clock_s() } else { 0.0 };
    let span = 58.0 * s;
    let n = ((x1 - x0) / span).floor().max(1.0) as i32;
    let span = (x1 - x0) / n as f32;
    let sag = 5.0 * s;
    let cols = [crate::draw::c(232, 64, 80, 255), crate::draw::c(246, 196, 82, 255), crate::draw::c(84, 196, 112, 255), crate::draw::c(150, 210, 240, 255)];
    // the wire
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x0, y);
    for k in 0..n {
        let (a, b) = (x0 + k as f32 * span, x0 + (k + 1) as f32 * span);
        pb.quad_to((a + b) / 2.0, y + sag * 2.0, b, y);
    }
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(wire); paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 1.0 * s, ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
    // the bulbs, at each dip
    for k in 0..n {
        let cx = x0 + (k as f32 + 0.5) * span;
        let cy = y + sag + 4.5 * s;
        let col = cols[k as usize % cols.len()];
        // (each its own slow beat: 0.55 dim to 1 bright)
        let beat = 0.55 + 0.45 * (0.5 + 0.5 * (t * (0.9 + 0.5 * hash(k as f32)) + hash(k as f32 * 3.0) * 6.28).sin());
        // its glow, then the bulb, then its cap
        let mut g = col; g.set_alpha(0.22 * beat);
        crate::draw::Painter::pill_plain(pm, cx - 7.0 * s, cy - 7.0 * s, 14.0 * s, 14.0 * s, 7.0 * s, g);
        let mut b = col; b.set_alpha(0.6 + 0.4 * beat);
        crate::draw::Painter::pill_plain(pm, cx - 3.0 * s, cy - 3.8 * s, 6.0 * s, 8.0 * s, 3.0 * s, b);
        // (a glint on it)
        crate::draw::Painter::pill_plain(pm, cx - 1.6 * s, cy - 2.6 * s, 1.4 * s, 2.4 * s, 0.7 * s, crate::draw::c(255, 255, 255, (110.0 * beat) as u8));
        crate::draw::Painter::pill_plain(pm, cx - 1.8 * s, cy - 5.6 * s, 3.6 * s, 2.2 * s, 0.6 * s, wire);
    }
}

#[cfg(test)]
mod knit_tests {
    use super::*;

    #[test]
    fn the_knitted_pattern_repeats_without_a_seam() {
        let st = knit_stitches();
        assert_eq!(st.len(), KNIT_W * KNIT_H);
        // (the second half is the first, half a repeat along: its lines and zigzag fall on the same stitches)
        for r in [0usize, 4, 22, 28] { assert!((0..KNIT_W).all(|c| st[r * KNIT_W + c] && st[(r + 44) * KNIT_W + c])); }
        // (no motif touches a line above or below it)
        for r in [5usize, 6, 21, 29, 30, 43] { assert!((0..KNIT_W).all(|c| !st[r * KNIT_W + c]), "row {r}"); }
        let t = knit_tile(3);
        assert_eq!(t.len(), KNIT_W * 3 * KNIT_H * 3);
        assert!(t.iter().all(|&a| a <= 30));
    }

    #[test]
    fn knitting_a_big_panel_is_quick() {
        let (w, h) = (1600usize, 1000usize);
        let mut px = vec![40u8; w * h * 4];
        for p in px.chunks_exact_mut(4) { p[3] = 255; }
        let tile = knit_tile(3);
        let t0 = std::time::Instant::now();
        // (the loop knit() runs, on a full-screen menu)
        let (tw, th) = (KNIT_W * 3, KNIT_H * 3);
        for py in 0..h {
            let trow = &tile[(py % th) * tw..][..tw];
            let mut tx = 0;
            for p in px[py * w * 4..(py + 1) * w * 4].chunks_exact_mut(4) {
                let a = trow[tx] as u32; tx += 1; if tx == tw { tx = 0; }
                if a == 0 { continue; }
                for k in 0..3 { let d = p[k] as u32; p[k] = (d + (240u32.saturating_sub(d)) * a / 255) as u8; }
            }
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        eprintln!("knit 1600x1000: {ms:.2} ms");
        assert!(ms < 12.0, "{ms} ms");
    }
}
