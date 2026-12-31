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
    /// (one number a pixel: each material moves only one of its pair, the other stays put (see
    /// `pair`). Kept as pairs it was 8 bytes a pixel, ~20 MB for a full-screen panel (#40))
    static NOISE: RefCell<HashMap<u8, std::rc::Rc<(u32, u32, Vec<f32>)>>> = RefCell::new(HashMap::new());
}

/// a material's noise number as the pair `shaped` takes: black lacquer's is added, the others' multiply
#[inline]
fn pair(kind: u8, v: f32) -> (f32, f32) { if kind > 2 { (1.0, v) } else { (v, 0.0) } }
#[inline]
fn one(kind: u8, n: (f32, f32)) -> f32 { if kind > 2 { n.1 } else { n.0 } }

/// the materials' noise let go: the style has none any more (made again if one comes back)
pub fn noise_free() {
    let had = NOISE.with(|n| { let had = !n.borrow().is_empty(); n.borrow_mut().clear(); had });
    TONES.with(|t| t.borrow_mut().clear());
    if had {
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

/// a material's noise covering at least `w` × `h` (logical px)
fn noise_map(kind: u8, w: u32, h: u32) -> std::rc::Rc<(u32, u32, Vec<f32>)> {
    if let Some(m) = NOISE.with(|n| n.borrow().get(&kind).cloned()) { if m.0 >= w && m.1 >= h { return m; } }
    // (a little bigger than asked: a menu growing doesn't make it again each step)
    // (never smaller either way than the one there is: a wide bar and a tall window asked in turn,
    // each too big for the other's, and it was made again at every draw of either, 200 ms each)
    let was = NOISE.with(|n| n.borrow().get(&kind).map_or((0, 0), |m| (m.0, m.1)));
    let (w, h) = ((w + 128).max(1200).max(was.0), (h + 128).max(800).max(was.1));
    let (hw, hh) = (w.div_ceil(2) + 1, h.div_ceil(2) + 1);
    let mut half = vec![0.0f32; (hw * hh) as usize];
    // (a quarter of it on a thread each: the shell waits for it, a wide screen's bar 0.2 s)
    let part = hh.div_ceil(4).max(1);
    std::thread::scope(|t| for (n, rows) in half.chunks_mut((part * hw) as usize).enumerate() {
        t.spawn(move || for (k, v) in rows.iter_mut().enumerate() {
            let (i, j) = (k as u32 % hw, n as u32 * part + k as u32 / hw);
            *v = one(kind, noise(kind, i as f32 * 2.0, j as f32 * 2.0));
        });
    });
    let mut out = vec![0.0f32; (w * h) as usize];
    for y in 0..h {
        let (fy, j) = ((y % 2) as f32 * 0.5, (y / 2).min(hh - 2));
        for x in 0..w {
            let (fx, i) = ((x % 2) as f32 * 0.5, (x / 2).min(hw - 2));
            let at = |a: u32, b: u32| half[(b * hw + a) as usize];
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
            let l = |p: f32, q: f32, t: f32| p + (q - p) * t;
            out[(y * w + x) as usize] = l(l(a, b, fx), l(c, d, fx), fy);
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
    (0..h).flat_map(|y| { let m = m.clone(); (0..w).map(move |x| shaped(kind, pair(kind, m.2[(y * m.0 + x) as usize]), x as f32, y as f32, w as f32, h as f32)) }).collect()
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
    if lk.manga { crate::joined::faded(pm, |pm| crate::manga::page(pm, x, y, w, h, s, accent)); }
    if lk.aero { crate::aero::gloss(pm, x, y, w, h, crate::draw::corner_now(r, w, h), s, 0.7, accent); }
    // (Aqua Aero's sea in the glass, over its gloss and under what's on it; a menu that lays it on
    // by itself (Settings, scan_later) gets it from there)
    if lk.aqua && !SCAN_LATER.with(|c| c.get()) { crate::aqua::water(pm, x, y, w, h, crate::draw::corner_now(r, w, h), s, accent); }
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
                let (m, add) = shaped(k0, pair(k0, t.2[(ly * t.0 + lx) as usize]), lx as f32, ly as f32, lw as f32, lh as f32);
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
    // (kept by bytes, as FINALS is: six by count was six menus' worth, two full pictures each, ~34 MB
    // at Settings' size, kept for the life of the shell (#23); 12 MB keeps the last two or three)
    DONE.with(|d| {
        let mut d = d.borrow_mut();
        d.retain(|e| e.0 != key);
        let size = under.len() + out.len();
        while !d.is_empty() && (d.len() >= 6 || d.iter().map(|e| e.1.len() + e.2.len()).sum::<usize>() + size > 12_000_000) { d.remove(0); }
        d.push((key, under, out));
    });
}

#[cfg(test)]
mod tests {
    // (a menu's moving background drawn in strips is the one drawn whole)
    #[test]
    fn strips_are_the_whole_picture() {
        let accent = tiny_skia::Color::from_rgba8(180, 160, 255, 255);
        let paint = |n: usize, lava: bool| {
            let mut m = tiny_skia::Pixmap::new(700, 503).unwrap();
            m.fill(tiny_skia::Color::from_rgba8(24, 22, 34, 200));
            super::in_bands_of(&mut m.as_mut(), n, |pm, y0| if lava { super::lava_whole(pm, 1.0, 1.0 - y0, 698.0, 520.0, accent, 7.3) } else { super::waves_whole(pm, 1.0, 1.0 - y0, 698.0, 520.0, accent, 7.3, 0.8) });
            m
        };
        let (lava, waves) = (paint(1, true), paint(1, false));
        for n in [2, 3, 5] {
            assert!(lava.data() == paint(n, true).data(), "{n} strips: the lava differs");
            // (the waves' edges are smoothed by tiny-skia, which rounds a hair differently where a
            // path is cut: a few levels, here and there, never a line)
            let off: Vec<(usize, u8)> = waves.data().iter().zip(paint(n, false).data()).map(|(a, b)| a.abs_diff(*b)).enumerate().filter(|d| d.1 > 1).collect();
            assert!(off.iter().all(|d| d.1 <= 10) && off.len() < 1000, "{n} strips: {} off", off.len());
            let mut row = [0; 503];
            for d in &off { row[d.0 / (700 * 4)] += 1; }
            assert!(row.iter().all(|r| *r < 40), "{n} strips: a seam");
        }
    }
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
        if t.len() != 6 || !t.is_ascii() { return None; }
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
    if glow_kept(pm, [x, y, w, h], accent, None) { return; }
    if !lava_on() || w < 8.0 || h < 8.0 { return; }
    let t = if crate::draw::animations_on() { t } else { 0.0 };
    // (a menu out of the Frame's frame: fading out towards it, where the frame has none)
    crate::joined::faded(pm, |pm| in_bands(pm, |pm, y0| lava_whole(pm, x, y - y0, w, h, accent, t)));
}
/// a menu's moving background is drawn whole for each of its frames, and is most of what one costs
/// (Settings: 8 ms of 14): in strips, several at once, each a picture of its own (`y0`: its first
/// row in the menu). Small ones on their own: starting the threads would take as long
fn in_bands(pm: &mut PixmapMut, f: impl Fn(&mut PixmapMut, f32) + Sync) {
    static HANDS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let hands = *HANDS.get_or_init(|| (std::thread::available_parallelism().map_or(1, |n| n.get()) / 2).clamp(1, 6));
    let (w, h) = (pm.width(), pm.height());
    in_bands_of(pm, if w * h < 120_000 { 1 } else { hands }, f);
}
fn in_bands_of(pm: &mut PixmapMut, n: usize, f: impl Fn(&mut PixmapMut, f32) + Sync) {
    if n < 2 { return f(pm, 0.0); }
    let (w, h) = (pm.width(), pm.height());
    let rows = (h as usize).div_ceil(n);
    std::thread::scope(|sc| {
        let mut strips = pm.data_mut().chunks_mut(rows * w as usize * 4).enumerate();
        let first = strips.next();
        let draw = |(i, d): (usize, &mut [u8])| { let hh = (d.len() / (w as usize * 4)) as u32; if let Some(mut p) = PixmapMut::from_bytes(d, w, hh) { f(&mut p, (i * rows) as f32); } };
        for s in strips { sc.spawn(move || draw(s)); }
        // (the first one here: a thread less)
        if let Some(s) = first { draw(s); }
    });
}
fn lava_whole(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, accent: Color, t: f32) {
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
    let t = t * speed;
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
    // (only its rows that this picture shows)
    let row_at = |py: f32| (((py - y) / q).clamp(0.0, (gh - 1) as f32 - 0.001)) as usize;
    let (g0, g1) = (row_at(0.0), row_at(pm.height() as f32) + 1);
    let mut grid = vec![[0f32; 4]; gw * (g1 + 1 - g0)];
    // (sticky lava melts together sooner: the edge is where the field crosses a lower line, each
    // blob made smaller to match, so one on its own is as big as it was)
    let th = 1.0 / (1.0 + 0.9 * goo);
    let blobs: Vec<(f32, f32, f32, [f32; 3])> = blobs.into_iter().map(|(bx, by, r, c)| (bx, by, r * r * th, c)).collect();
    for gy in g0..=g1 { for gx in 0..gw {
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
        grid[(gy - g0) * gw + gx] = [c[0] * inv, c[1] * inv, c[2] * inv, a * strength];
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
        let iy = iy - g0;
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

/// how much rounder a pane's contours get, per px further in from its outline
const GROW: f32 = 0.5;

/// Where a point sits in a glass pane's edge, and which way the surface leans there (out of the
/// pane). `u`, `v`: how far in the point is from the nearer side wall and from the nearer of top
/// and bottom; `r`: the pane's corners; `m`: half its shorter side. Gives the depth (the px in
/// from the outline, counted in contours) and the lean's direction.
///
/// The contours are boxes inside the pane's own outline, each a little rounder than the one
/// before it (`GROW` px of corner for every px in), down to a pill at most; the outline itself is
/// the first. (The bent glass used the contours of a much rounder box: the gap between that box
/// and the real corner bent as hard as the very edge all over, a bright and dark wedge in every
/// corner and a ball inside every small tile. The drawn light used the outline's exact distance:
/// past the corner's depth that has a crease down the diagonal, and the light changed sides on it)
fn lean(u: f32, v: f32, r: f32, m: f32) -> (f32, f32, f32) {
    let round_at = |d: f32| (r + GROW * d).min(m - d).max(0.0);
    let (lo, hi, side) = if u <= v { (u, v, true) } else { (v, u, false) };
    let flat = lo.max(0.0);
    if hi >= flat + round_at(flat) { return if side { (flat, 1.0, 0.0) } else { (flat, 0.0, 1.0) }; }
    // on a corner's arc: (c - u)² + (c - v)² = ρ², with ρ = r + GROW·d and c = d + ρ
    let (k, a, b) = (1.0 + GROW, r - u, r - v);
    let (qa, qb, qc) = (2.0 * k * k - GROW * GROW, 2.0 * (k * (a + b) - GROW * r), a * a + b * b - r * r);
    let mut d = ((-qb + (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).max(0.0);
    // (past where the corners have met: a pill's own contours)
    if r + GROW * d > m - d { d = (m - ((m - u).max(0.0).powi(2) + (m - v).max(0.0).powi(2)).sqrt()).max(0.0); }
    let c = d + round_at(d);
    let (nx, ny) = ((c - u).max(0.0), (c - v).max(0.0));
    let l = (nx * nx + ny * ny).sqrt();
    if l < 1e-4 { return if side { (d, 1.0, 0.0) } else { (d, 0.0, 1.0) }; }
    (d, nx / l, ny / l)
}

/// Liquid glass's light on a pane (shaders/glass.frag's lighting, without the bending: the
/// compositor frosts what's behind): a hair-thin bright rim, strong on the edges facing the light
/// (top left) and a dim bounce opposite, a softer glow inside it, a sheen over the lit bezel, the
/// shaded side darker just inside the rim and a faint rainbow in the curve. Only the strip near
/// the edge is touched. `shine`: how strong (the shell's 0.5)
pub fn glass(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, shine: f32) {
    if w < 4.0 || h < 4.0 { return; }
    let r = crate::draw::corner_now(r, w, h).min(w / 2.0).min(h / 2.0).max(0.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    // (what each pixel of the light is depends on the pane's size, corners and where it sits in a
    // pixel alone: worked out once (exp, cos and powers for every pixel along the edge, 16 ms of a
    // Settings frame with a card on every row) and laid from then on)
    let key = ((w * 8.0) as u32, (h * 8.0) as u32, (r * 8.0) as u32, shine.to_bits(), (((x - x0 as f32) * 8.0) as u32) | ((((y - y0 as f32) * 8.0) as u32) << 8) | (((crate::draw::look().smooth * 100.0) as u32) << 16));
    let lit = LIGHTS.with(|l| {
        let mut l = l.borrow_mut();
        let now = std::time::Instant::now();
        let v = match l.iter().position(|e| e.0 == key) {
            Some(i) => { let mut e = l.remove(i); e.2 = now; let v = e.1.clone(); l.push(e); v }
            None => { let v = std::rc::Rc::new(light_px(x - x0 as f32, y - y0 as f32, w, h, r, shine)); l.push((key, v.clone(), now)); v }
        };
        // (the least lately used go first. Ones used a moment ago are what the page showing needs
        // again for its next picture: they stay past the first size. It was the first size and no
        // more: a big Settings window's cards came to more than that, each pushed the others out,
        // and every card's light was worked out again for every picture)
        let mut total: usize = l.iter().map(|e| e.1.len()).sum();
        while l.len() > 1 && (total > LIGHTS_KEPT.1 || total > LIGHTS_KEPT.0 && now.duration_since(l[0].2) > std::time::Duration::from_millis(400)) { total -= l.remove(0).1.len(); }
        v
    });
    let data = pm.data_mut();
    for p in lit.iter() {
        let (px, py) = (x0 + p.dx as i32, y0 + p.dy as i32);
        if px < 0 || py < 0 || px >= cw || py >= ch { continue; }
        let i = ((py * cw + px) * 4) as usize;
        let (dark, add) = (p.dark as f32 / 255.0, p.add as f32 / 255.0);
        let a0 = data[i + 3] as f32;
        // shade: black over it; then the light: white over it (premultiplied)
        let mut a = a0 + (255.0 - a0) * dark;
        let mut c = [0f32; 3];
        for k in 0..3 { c[k] = data[i + k] as f32 * (1.0 - dark); }
        a += (255.0 - a) * add;
        for k in 0..3 { c[k] = c[k] * (1.0 - add) + 255.0 * add + p.rb[k] as f32 / 16.0; }
        let ar = half_up(a).clamp(0, 255);
        data[i + 3] = ar as u8;
        for k in 0..3 { data[i + k] = if c[k] <= 0.0 { 0 } else { half_up(c[k]).min(ar) as u8 }; }
    }
}

/// f32::round for a number that isn't below zero (and far under 2^23): halves go up. On a
/// processor without a rounding instruction of its own (plain x86-64) `round` is a call into the
/// maths library, seven of them for every pixel of a glass card's light: a sixth of a Settings
/// picture's time
#[inline(always)]
fn half_up(v: f32) -> i32 { let t = v as i32; t + i32::from(v - t as f32 >= 0.5) }

/// a pixel of `glass`'s light: where (from the pane's whole px), shade and light (255ths), the
/// rainbow's colour (16ths of a level, blue, green, red)
struct LightPx { dx: i16, dy: i16, dark: u8, add: u8, rb: [i16; 3] }
type LightKey = (u32, u32, u32, u32, u32);
thread_local! { static LIGHTS: RefCell<Vec<(LightKey, std::rc::Rc<Vec<LightPx>>, std::time::Instant)>> = const { RefCell::new(Vec::new()) }; }
/// how many pixels of light are kept: this many of those not used for a moment, and up to the
/// second number while they're in use (12 bytes each)
const LIGHTS_KEPT: (usize, usize) = (600_000, 2_400_000);

/// the light of panes not drawn for `old` is let go, the longest unused first, until `keep`
/// pixels are left (`glass_idle`, once a second): how many pixels went
fn lights_rest(now: std::time::Instant, old: std::time::Duration, keep: usize) -> usize {
    LIGHTS.with(|l| {
        let mut l = l.borrow_mut();
        let had: usize = l.iter().map(|e| e.1.len()).sum();
        let mut total = had;
        // (the list is in the order of use, the longest unused first)
        while total > keep && l.first().is_some_and(|e| now.saturating_duration_since(e.2) > old) { total -= l.remove(0).1.len(); }
        had - total
    })
}

/// the light's pixels for a pane `w` x `h`, corners `r`, at (fx0, fy0) within its first pixel
fn light_px(fx0: f32, fy0: f32, w: f32, h: f32, r: f32, shine: f32) -> Vec<LightPx> { light_px_by(fx0, fy0, w, h, r, shine, true) }
/// … `kept`: along a straight edge every pixel as deep in has the same light, so its powers,
/// exps and cosines are worked out once for each depth on each side, not for every pixel of the
/// edge (a scrolling page asked for every card's light anew for each picture: a third of the
/// drawing). Without: each pixel by itself, the same numbers
fn light_px_by(fx0: f32, fy0: f32, w: f32, h: f32, r: f32, shine: f32, kept: bool) -> Vec<LightPx> {
    const SLOTS: usize = 64;
    type Terms = (f32, f32, f32, [f32; 3]);
    let mut memo: Vec<Option<((u32, u32, u32), Terms)>> = vec![None; if kept { 4 * SLOTS } else { 0 }];
    let mut out = Vec::new();
    let s = 1.0f32;
    let bz = (w.min(h) * 0.3).clamp(6.0, 28.0) * s;
    let reach = (bz + 2.0).ceil() as i32;
    let (x1, y1) = ((fx0 + w).ceil() as i32, (fy0 + h).ceil() as i32);
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (mx, my) = (fx0 + hx, fy0 + hy);
    let light = (-0.6f32, -0.8f32);
    let corner_sn = crate::draw::smooth_corner(r, hx.min(hy), crate::draw::look().smooth);
    for py in 0..y1 {
        let near_y = py < reach || y1 - py <= reach;
        let fy = py as f32 + 0.5 - my;
        let mut px = 0;
        while px < x1 {
            // (inside rows: only the strips at the sides)
            if !near_y && px >= reach && x1 - px > reach { px = x1 - reach; continue; }
            let fx = px as f32 + 0.5 - mx;
            let d = crate::draw::box_sdf(fx, fy, 0.0, 0.0, hx, hy, r, false, corner_sn);
            let at = px;
            px += 1;
            if d >= 0.5 { continue; }
            let cover = (0.5 - d).clamp(0.0, 1.0);
            // (how deep and which way it faces: from the pane's rounding contours, see `lean`)
            let (inset, nx0, ny0) = lean(hx - fx.abs(), hy - fy.abs(), r, hx.min(hy));
            let (nx, ny) = (nx0 * fx.signum(), ny0 * fy.signum());
            if inset > bz + 1.0 { continue; }
            let terms = |inset: f32, nx: f32, ny: f32| -> Terms {
                let facing = nx * light.0 + ny * light.1;
                let lit = facing.max(0.0).powf(1.4);
                let back = (-facing).max(0.0).powi(2);
                let hair = (-inset / s).exp();
                let glow = (-inset / (4.5 * s)).exp();
                let rim = (hair * (0.22 + 0.8 * lit + 0.35 * back) + glow * 0.12 * (0.3 + lit)) * shine;
                let sheen = (-inset / (bz * 0.5)).exp() * lit * lit * 0.18 * shine;
                let shade = 0.14 * (-inset / (bz * 0.5)).exp() * back;
                let band = (inset - bz * 0.45) / (bz * 0.2 + 1.0);
                // (faint: stronger, it gathered in the corners as a smear of colour)
                let bw = (-band * band).exp() * (0.014 + 0.028 * lit) * shine;
                let hue = nx * 0.6 + ny * 0.4 + inset / (bz * 1.7);
                let tau = std::f32::consts::TAU;
                // (blue, green, red: the canvas's order)
                (rim, sheen, shade, [((tau * (hue + 0.67)).cos() * 0.5) * bw, ((tau * (hue + 0.33)).cos() * 0.5) * bw, ((tau * hue).cos() * 0.5) * bw])
            };
            // (a straight edge: a place for each side and each pixel in from it; what's kept there
            // is used only when it was worked out from these very numbers)
            let slot = if memo.is_empty() || !((nx0 == 1.0 && ny0 == 0.0) || (nx0 == 0.0 && ny0 == 1.0)) { usize::MAX }
                else if nx0 == 1.0 { usize::from(fx.signum() >= 0.0) * SLOTS + (at.min(x1 - 1 - at) as usize) % SLOTS }
                else { (2 + usize::from(fy.signum() >= 0.0)) * SLOTS + (py.min(y1 - 1 - py) as usize) % SLOTS };
            let key = (inset.to_bits(), nx.to_bits(), ny.to_bits());
            let (rim, sheen, shade, rb) = match memo.get(slot) {
                Some(Some((k, t))) if *k == key => *t,
                _ => { let t = terms(inset, nx, ny); if let Some(e) = memo.get_mut(slot) { *e = Some((key, t)); } t }
            };
            let add = ((rim + sheen) * cover).clamp(0.0, 1.0);
            let dark = (shade * cover).clamp(0.0, 1.0);
            let q = |v: f32| (v * 255.0 * cover * 16.0).round() as i16;
            let rbq = [q(rb[0]), q(rb[1]), q(rb[2])];
            let (dq, aq) = ((dark * 255.0).round() as u8, (add * 255.0).round() as u8);
            if dq == 0 && aq == 0 && rbq == [0, 0, 0] { continue; }
            out.push(LightPx { dx: at as i16, dy: py as i16, dark: dq, add: aq, rb: rbq });
        }
    }
    out
}

/// Liquid glass's light on a menu's own pane (nothing for other styles)
pub fn glass_pane(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let _part = crate::prof::Part::new(&crate::prof::BACK_NS);
    // (part of the Frame's frame: the frame isn't glass, a pane on it had its rim along where they meet)
    if !crate::draw::look().liquid || !crate::joined::stamp().is_empty() { return; }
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
    if glow_kept(pm, [x, y, w, h], accent, Some((k, t != 0.0))) { return; }
    if !waves_on() || w < 200.0 || h < 120.0 { return; }
    // (a menu out of the Frame's frame: fading out towards it, where the frame has none)
    // (animations off: they stand still, whatever else is drawn again)
    let t = if crate::draw::animations_on() { t } else { 0.0 };
    crate::joined::faded(pm, |pm| in_bands(pm, |pm, y0| waves_whole(pm, x, y - y0, w, h, accent, t, k)));
}
#[allow(clippy::too_many_arguments)]
fn waves_whole(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, accent: Color, t: f32, k: f32) {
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

/// (`failed`: when its picture couldn't be read: tried again 3 s on, not never)
/// (`stale`: `bd` is still the copy from before (another wallpaper, another frost), shown until
/// this one's is made)
struct Kept { path: std::path::PathBuf, screen: (u32, u32), dark: bool, frost: u32, look: Material, bd: Option<Arc<Backdrop>>, failed: Option<std::time::Instant>, stale: bool }
/// Settings → Style & colours → Glass frost, in px of blur (0: clear glass)
fn frost_px() -> u32 { (crate::settings::current()["theme"]["glass"]["frost"].as_f64().unwrap_or(0.1).clamp(0.0, 1.0) * 14.0).round() as u32 }
static BACKDROPS: std::sync::Mutex<Option<HashMap<String, Kept>>> = std::sync::Mutex::new(None);
/// goes up when a wallpaper's copy is ready (or let go): what's drawn with glass is drawn again
static GLASS_GEN: AtomicU64 = AtomicU64::new(0);
pub fn glass_gen() -> u64 { GLASS_GEN.load(AtOrd::Relaxed) }

struct Ctx { bd: Arc<Backdrop>, ox: f32, oy: f32, s: f32, canvas: std::cell::Cell<Option<(u32, u32)>>, real: Option<Real> }
/// a surface whose glass Bedrock draws (realglass.rs): the surface, where its own corner is on
/// the screen, and the panes laid on it in this painting
struct Real { surface: wayland_client::protocol::wl_surface::WlSurface, o0: (f32, f32), panes: RefCell<Vec<crate::realglass::Pane>> }
type FinalKey = (usize, i32, i32, usize, u32, u8);
thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
    static SHAPES: RefCell<Vec<((u32, u32, u32, u32, u32, Option<(u32, u32, bool)>), std::rc::Rc<Shape>, std::time::Instant)>> = const { RefCell::new(Vec::new()) };
    /// panes that stayed put, whole: (what for) -> pixels, least lately used first
    static FINALS: RefCell<Vec<(FinalKey, std::rc::Rc<Shape>, std::rc::Rc<Vec<u8>>, std::time::Instant)>> = const { RefCell::new(Vec::new()) };
    /// panes asked for once (kept whole the second time: one that moves every frame never is)
    static SEEN: RefCell<std::collections::VecDeque<FinalKey>> = const { RefCell::new(std::collections::VecDeque::new()) };
}

/// when a menu of glass was last moved (ms since the shell started; 0 never)
static MOVED_AT: AtomicU64 = AtomicU64::new(0);
pub fn glass_moved_now() { MOVED_AT.store((crate::draw::clock() * 1000.0) as u64 + 1, AtOrd::Relaxed); }
/// a menu of glass is being moved about: what's behind it changes every frame (no fading between)
pub fn glass_moving() -> bool { let t = MOVED_AT.load(AtOrd::Relaxed); t != 0 && ((crate::draw::clock() * 1000.0) as u64).saturating_sub(t) < 250 }

/// a wallpaper's copy is ready: Liquid glass's panes are glass edge to edge (nothing shows through
/// them for the compositor to blur)
pub fn glass_ready() -> bool { real() || glass_copy_ready() }
/// a wallpaper's copy is there to bend (a picture made on the side: share_preview)
pub fn glass_copy_ready() -> bool { BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.values().any(|e| e.bd.is_some())) }

/// panes bend the wallpaper now (a glass_ctx is held, its wallpaper ready)
pub fn glass_live() -> bool { CTX.with(|c| c.borrow().is_some()) }
/// the surface's own canvas is this size (px): glass is drawn on it alone, not on a picture made
/// on the side and laid in later (its place there isn't its place on the screen)
pub fn glass_canvas(w: u32, h: u32) { CTX.with(|c| if let Some(c) = c.borrow().as_ref() { c.canvas.set(Some((w, h))); }) }
/// the canvas the glass takes as the surface's own now (to put back after a picture inside it: the
/// bar's preview in Settings drawn as glass)
pub fn glass_canvas_now() -> Option<(u32, u32)> { CTX.with(|c| c.borrow().as_ref().and_then(|c| c.canvas.get())) }
/// that canvas put back
pub fn glass_canvas_back(was: Option<(u32, u32)>) { CTX.with(|c| if let Some(c) = c.borrow().as_ref() { c.canvas.set(was); }) }

/// what the glass drawn now depends on besides the pane itself (for what keeps a drawing: "" none)
pub fn glass_stamp() -> String {
    let probe = PROBE.with(|p| p.borrow().as_ref().map_or(0, |p| p.1));
    // (Bedrock's glass: the same picture wherever the surface is)
    if CTX.with(|c| c.borrow().as_ref().is_some_and(|c| c.real.is_some())) { return format!("real{}", glass_gen()); }
    CTX.with(|c| c.borrow().as_ref().map_or(String::new(), |c| if probe == 0 { format!("g{} {} {}", glass_gen(), c.ox, c.oy) } else { format!("g{} {} {} probe{probe}", glass_gen(), c.ox, c.oy) }))
}
/// what's drawn from here on is shown that far (logical px) from where it's drawn: a menu drawn at
/// its full height and then set lower in its surface, as it glides to another height. The glass
/// bends the wallpaper that is behind where it's SHOWN (it bent what was behind where it was
/// drawn, so the wallpaper in the menu slid up or down for the glide and jumped back after it)
pub fn glass_nudge(dx: f32, dy: f32) { CTX.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.ox += dx; c.oy += dy; }) }

/// the wallpapers' copies and the panes kept, let go (the style isn't Liquid glass any more)
pub fn glass_free() {
    let had = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).take().is_some_and(|m| !m.is_empty());
    if had { GLASS_GEN.fetch_add(1, AtOrd::Relaxed); }
    SHAPES.with(|s| s.borrow_mut().clear()); FINALS.with(|s| s.borrow_mut().clear()); SEEN.with(|s| s.borrow_mut().clear());
}

thread_local! {
    /// (the light there was when a menu opened; when the last menu closed; how far the steps below have got)
    static MENU_GLASS: RefCell<Option<(Vec<usize>, Option<std::time::Instant>, u8)>> = const { RefCell::new(None) };
}
fn light_ids() -> Vec<usize> { LIGHTS.with(|l| l.borrow().iter().map(|e| std::rc::Rc::as_ptr(&e.1) as *const u8 as usize).collect()) }
/// Asked once a second with whether a menu is open. What a closed menu freed stayed the shell's
/// until the glass went, 75 to 90 seconds later; now it goes back to the system two seconds after
/// the last menu closed, and again at ten (the pictures kept ten seconds have gone by then): 1.
/// The glass itself keeps its 75 seconds, so a menu opened again soon is drawn as fast as it was
/// (let go after ten, Settings' first picture took 16 ms instead of 9.5). At 75 seconds: 2, and
/// the light made while a menu was open goes with the glass (it stayed for good: 1.5 MB), unless
/// something still on screen was drawn with it since
pub fn glass_menus(open: bool) -> u8 { glass_menus_at(open, std::time::Instant::now()) }
fn glass_menus_at(open: bool, now: std::time::Instant) -> u8 {
    let s = std::time::Duration::from_secs;
    MENU_GLASS.with(|m| {
        let mut m = m.borrow_mut();
        let Some(st) = m.as_mut() else { if open { *m = Some((light_ids(), None, 0)); } return 0 };
        if open { st.1 = None; st.2 = 0; return 0; }
        let at = *st.1.get_or_insert(now);
        let since = now.saturating_duration_since(at);
        if since < s(75) {
            let step = if since >= s(10) { 2 } else if since >= s(2) { 1 } else { 0 };
            let first = step > st.2;
            st.2 = st.2.max(step);
            return first as u8;
        }
        let (before, ..) = m.take().unwrap_or_default();
        // (drawn with after the menu was gone: something else's)
        let late = at + std::time::Duration::from_millis(1500);
        LIGHTS.with(|l| { let mut l = l.borrow_mut(); l.retain(|e| e.2 > late || before.contains(&(std::rc::Rc::as_ptr(&e.1) as *const u8 as usize))); if l.is_empty() { l.shrink_to_fit(); } });
        2
    })
}

/// the panes and lenses nothing was drawn with for a while, let go (asked once a second). Settings
/// or the picker, closed, left up to 24 MB of theirs for the rest of the session. What stays on
/// screen (the bar, the dock, the widgets) is drawn oftener than that, or made again in a moment
pub fn glass_idle(settings: bool) {
    const KEEP: std::time::Duration = std::time::Duration::from_secs(75);
    let gone = FINALS.with(|f| { let mut f = f.borrow_mut(); let n = f.len(); f.retain(|e| e.3.elapsed() < KEEP); if f.is_empty() { f.shrink_to_fit(); } n - f.len() })
        + SHAPES.with(|c| { let mut c = c.borrow_mut(); let n = c.len(); c.retain(|e| e.2.elapsed() < KEEP); n - c.len() })
        // (the light of panes not drawn for ten seconds, down to what was kept before 8.2.6: a
        // closed Settings window's cards held up to 29 MB of it until something else was drawn
        // in glass. Not while Settings is open: sitting still, its next picture would work
        // every card's light out again)
        + usize::from(!settings && lights_rest(std::time::Instant::now(), std::time::Duration::from_secs(10), LIGHTS_KEPT.0) > 80_000);
    if gone > 0 {
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

/// while it's held, glass is drawn on a picture of its own (`canvas` px) that will be laid at
/// (dx, dy) logical px from the surface's own top left (a notification card drawn on its own,
/// then laid where it is): the wallpaper behind it is the one behind that place. Put back as it
/// was when dropped
pub struct GlassSub(Option<(f32, f32, Option<(u32, u32)>)>);
impl Drop for GlassSub {
    fn drop(&mut self) {
        if let Some((ox, oy, cv)) = self.0 { CTX.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.ox = ox; c.oy = oy; c.canvas.set(cv); }); }
    }
}
pub fn glass_sub(dx: f32, dy: f32, canvas: (u32, u32)) -> GlassSub {
    GlassSub(CTX.with(|c| {
        let mut c = c.borrow_mut();
        let c = c.as_mut()?;
        let was = (c.ox, c.oy, c.canvas.get());
        c.ox += dx; c.oy += dy; c.canvas.set(Some(canvas));
        Some(was)
    }))
}

// ── A glass menu carried about (Super + drag) ──
//
// Every pixel of a glass menu is the wallpaper's copy somewhere behind it, dimmed and tinted by the
// glass and by what's drawn on it, plus what's drawn on it: `base + gain × copy[where]`. Moving
// the menu changes only `where`, by as far as it moved. So the menu is drawn twice when it's
// picked up, over a black copy (that's `base`) and over a white one (`gain` is the difference),
// with every pane noting where its pixels look (`Tap`); after that a frame of it anywhere on the
// screen is one pass over its pixels, a millisecond or so, where drawing the whole menu again took
// 8 ms and it could only follow the pointer 30 times a second.

thread_local! {
    /// the plain copy every glass_ctx hands out while a recipe is worked out, and its number (1 black, 2 white)
    static PROBE: RefCell<Option<(Arc<Backdrop>, u8)>> = const { RefCell::new(None) };
    static TAP: RefCell<Option<Tap>> = const { RefCell::new(None) };
    /// the menu's pictures over the black and the white copy (its own canvas, as drawn)
    static TAKEN: RefCell<Vec<(Vec<u8>, usize, usize)>> = const { RefCell::new(Vec::new()) };
}

/// one look into the wallpaper's copy: where (1/16 px), how far red and blue look apart (a
/// prism's pixel), the edge's light added to what's seen (then held at white: the one step that
/// isn't a plain mix), and how much of the pixel it is (0: none)
#[derive(Clone, Copy, Default, PartialEq)]
struct Look { at: [i32; 2], split: [i8; 2], add: u8, w: f32, smooth: bool }
/// where each pixel of a canvas looks, as its panes are laid: the two looks that count most (a
/// see-through card's rim looks one way, the pane under it another)
struct Tap { w: i32, h: i32, a: Vec<Look>, b: Vec<Look> }
impl Tap {
    fn size(&mut self, w: i32, h: i32) {
        let n = (w.max(0) * h.max(0)) as usize;
        (self.w, self.h) = (w, h);
        self.a = vec![Look::default(); n]; self.b = vec![Look::default(); n];
    }
    /// a pane laid over what's there, `cover` of 255 of the pixel, what it sees passed on by `pass`
    /// (its tint and sheen take the rest)
    #[inline]
    fn put(&mut self, i: usize, x16: i32, y16: i32, cover: i32, pass: f32, split: Option<(i8, i8)>, add: u8, smooth: bool) {
        if i >= self.a.len() || cover <= 0 { return; }
        let k = (cover as f32 / 255.0).min(1.0);
        let new = Look { at: [x16, y16], split: split.map_or([0, 0], |(x, y)| [x, y]), add, w: k * pass.max(0.004), smooth };
        if k >= 0.999 || self.a[i].w == 0.0 { self.a[i] = new; self.b[i] = Look::default(); return; }
        let (mut a, mut b) = (self.a[i], self.b[i]);
        a.w *= 1.0 - k; b.w *= 1.0 - k;
        let same = |l: &Look| l.w > 0.0 && l.at[0] >> 4 == new.at[0] >> 4 && l.at[1] >> 4 == new.at[1] >> 4 && l.split == new.split && l.add == new.add;
        if same(&a) { a.w += new.w; } else if same(&b) { b.w += new.w; }
        else if b.w == 0.0 { b = new; }
        // (a third: the faintest of the three is let go)
        else if new.w > b.w.min(a.w) { if a.w < b.w { a = new; } else { b = new; } }
        if b.w > a.w { std::mem::swap(&mut a, &mut b); }
        (self.a[i], self.b[i]) = (a, b);
    }
}

/// where the canvas's rows above `y0` and from `y1` down look, kept with draw::Outside's pixels:
/// a row drawn half out of its list and then covered again by what was there leaves no look behind
pub struct TapOutside { y0: usize, y1: usize, w: usize, top: (Vec<Look>, Vec<Look>), bottom: (Vec<Look>, Vec<Look>) }
pub fn tap_keep(w: usize, h: usize, y0: usize, y1: usize) -> Option<TapOutside> {
    TAP.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.as_mut()?;
        if t.w == 0 { t.size(w as i32, h as i32); }
        if (t.w as usize, t.h as usize) != (w, h) { return None; }
        let (y0, y1) = (y0.min(h), y1.min(h));
        Some(TapOutside { y0, y1, w, top: (t.a[..y0 * w].to_vec(), t.b[..y0 * w].to_vec()), bottom: (t.a[y1 * w..].to_vec(), t.b[y1 * w..].to_vec()) })
    })
}
pub fn tap_back(k: &TapOutside, x0: usize, x1: usize) {
    TAP.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t) = t.as_mut() else { return };
        let (w, h) = (t.w as usize, t.h as usize);
        if w != k.w || x0 >= x1 || x1 > w { return; }
        for y in (0..k.y0).chain(k.y1..h) {
            let (src, at) = if y < k.y0 { (&k.top, y * w) } else { (&k.bottom, (y - k.y1) * w) };
            t.a[y * w + x0..y * w + x1].copy_from_slice(&src.0[at + x0..at + x1]);
            t.b[y * w + x0..y * w + x1].copy_from_slice(&src.1[at + x0..at + x1]);
        }
    });
}

/// the same from `y1` down only (draw::Outside::back_under)
pub fn tap_back_under(k: &TapOutside, y1: usize) {
    TAP.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t) = t.as_mut() else { return };
        let (w, h) = (t.w as usize, t.h as usize);
        if w != k.w || y1 < k.y1 || y1 >= h { return; }
        t.a[y1 * w..].copy_from_slice(&k.bottom.0[(y1 - k.y1) * w..]);
        t.b[y1 * w..].copy_from_slice(&k.bottom.1[(y1 - k.y1) * w..]);
    });
}

/// a recipe is being worked out: the menu is drawn to be looked at, not shown (nothing waits for
/// a frame, nothing is sent)
pub fn carry_capturing() -> bool { PROBE.with(|p| p.borrow().is_some()) }

/// the next draw is over the black copy (`n` 1; pixels noted) or the white one (2); 0: over
pub fn carry_probe(n: u8) {
    if n == 0 { PROBE.with(|p| *p.borrow_mut() = None); TAP.with(|t| *t.borrow_mut() = None); return; }
    let v = if n == 1 { 0u8 } else { 255 };
    PROBE.with(|p| *p.borrow_mut() = Some((Arc::new(Backdrop { w: 4, h: 4, px: vec![v; 4 * 4 * 3] }), n)));
    if n == 1 {
        TAKEN.with(|t| t.borrow_mut().clear());
        TAP.with(|t| *t.borrow_mut() = Some(Tap { w: 0, h: 0, a: Vec::new(), b: Vec::new() }));
    } else {
        // (noted once: the second draw lays the same panes in the same places)
        let tap = TAP.with(|t| t.borrow_mut().take());
        HELD_TAP.with(|h| *h.borrow_mut() = tap);
    }
}
thread_local! { static HELD_TAP: RefCell<Option<Tap>> = const { RefCell::new(None) }; }

/// a menu's draw hands its picture over instead of showing it (`whole`: it's all there, not on
/// its way in or out). Whether it was taken: the draw stops there
pub fn carry_take(canvas: &[u8], w: usize, h: usize, whole: bool) -> bool {
    if !carry_capturing() { return false; }
    if whole && canvas.len() >= w * h * 4 { TAKEN.with(|t| t.borrow_mut().push((canvas[..w * h * 4].to_vec(), w, h))); }
    true
}

/// how much of the copy shows in a pixel: its blue, green and red times `g` / 256, once held at
/// `cap` (white less the edge's light there); `how` it reads the copy: 0 the nearest px (the flat
/// middle), 1 smoothly with red and blue a little apart (a prism), 2 smoothly: as the menu is
/// drawn when it stands still, so nothing sharpens when it's put down
#[derive(Clone, Copy, Default)]
struct Gain { g: [u16; 3], cap: u8, how: u8 }

/// a carried menu's picture, for anywhere on its screen
pub struct Recipe {
    pub w: usize, pub h: usize,
    /// its picture over black (the canvas's bytes)
    base: Vec<u8>,
    /// each pixel's share of the copy
    gain: Vec<Gain>,
    /// the flat middles, row by row: pixels side by side that look at the copy's pixels side by
    /// side (the first pixel, how many, the copy's px the first looked at when this was worked
    /// out). Nearly all of a menu, and a run is one plain pass along two rows of bytes
    runs: Vec<(u32, u32, i32, i32)>,
    /// the rest (the bevels): which pixel, where it looked (1/16 px of the copy), its prism's split
    odd: Vec<(u32, [i32; 2], [i8; 2])>,
    /// each row's runs and its odd pixels (where they start in the two lists; one more at the end)
    row_runs: Vec<u32>,
    row_odd: Vec<u32>,
    /// the pixels that look a second way too (which, and that look as the first is kept)
    more: Vec<(u32, Gain, [i32; 2], [i8; 2])>,
    bd: Arc<Backdrop>,
}

/// the recipe from the two draws (carry_probe 1 and 2, each handed over by carry_take), for a
/// menu whose canvas is at `origin` (logical px) on the screen called `name`, `scale` canvas px
/// to a logical one. None: a draw didn't happen (the menu was on its way in), or no copy yet
pub fn carry_end(name: &str, origin: (i32, i32), scale: f32) -> Option<Recipe> {
    carry_probe(0);
    let tap = HELD_TAP.with(|h| h.borrow_mut().take());
    let mut taken = TAKEN.with(|t| std::mem::take(&mut *t.borrow_mut()));
    if taken.len() != 2 { return None; }
    let (white, w2, h2) = taken.pop()?;
    let (black, w, h) = taken.pop()?;
    if (w, h) != (w2, h2) || w == 0 || h == 0 { return None; }
    if let Some(dir) = std::env::var_os("MONOLITH_CARRY_DUMP") {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, AtOrd::Relaxed);
        for (name, px) in [("black", &black), ("white", &white)] {
            if let Some(mut pm) = tiny_skia::Pixmap::new(w as u32, h as u32) {
                pm.data_mut().copy_from_slice(&px[..w * h * 4]);
                for q in pm.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
                let _ = pm.save_png(std::path::Path::new(&dir).join(format!("carry{n}-{name}.png")));
            }
        }
    }
    let bd = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(name)).and_then(|e| e.bd.clone())?;
    let s = scale.max(0.5);
    let tap = tap.filter(|t| t.w as usize == w && t.h as usize == h);
    let n = w * h;
    let (mut gain, mut at, mut split, mut more) = (vec![Gain::default(); n], vec![[0i32; 2]; n], vec![[0i8; 2]; n], Vec::new());
    let mut any_split = false;
    for i in 0..n {
        let (b, wv) = (&black[i * 4..i * 4 + 4], &white[i * 4..i * 4 + 4]);
        let g = [wv[0].saturating_sub(b[0]), wv[1].saturating_sub(b[1]), wv[2].saturating_sub(b[2])];
        if g == [0, 0, 0] { continue; }
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        // (no pane noted there: it looks straight behind itself)
        let own = Look { at: [((origin.0 as f32 + (x + 0.5) / s) * BK * 16.0) as i32, ((origin.1 as f32 + (y + 0.5) / s) * BK * 16.0) as i32], w: 1.0, ..Default::default() };
        let (la, lb) = match &tap { Some(t) if t.a[i].w > 0.0 => (t.a[i], t.b[i]), _ => (own, Look::default()) };
        // (over black a look saw its `add`, over white 255, a straight line between: the white
        // picture less the black one is every look's share times that span, and the panes said how
        // the shares stand to each other)
        let span = |l: &Look| l.w * (255.0 - l.add as f32).max(1.0);
        let all = span(&la) + span(&lb);
        let of = |l: &Look| Gain { g: [0, 1, 2].map(|c| (g[c] as f32 * l.w / all * 256.0).round().min(65535.0) as u16), cap: (255 - l.add).max(1), how: if l.split != [0, 0] { 1 } else if l.smooth { 2 } else { 0 } };
        gain[i] = of(&la); at[i] = la.at; split[i] = la.split;
        any_split |= la.split != [0, 0];
        if lb.w > 0.0 && lb.w * 50.0 > la.w { more.push((i as u32, of(&lb), lb.at, lb.split)); }
    }
    let _ = any_split;
    let (mut runs, mut odd, mut row_runs, mut row_odd): (Vec<(u32, u32, i32, i32)>, Vec<(u32, [i32; 2], [i8; 2])>, Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new(), Vec::with_capacity(h + 1), Vec::with_capacity(h + 1));
    for y in 0..h {
        row_runs.push(runs.len() as u32); row_odd.push(odd.len() as u32);
        let mut open = false;
        for x in 0..w {
            let i = y * w + x;
            let g = &gain[i];
            if g.g == [0, 0, 0] { open = false; continue; }
            if g.how != 0 { odd.push((i as u32, at[i], split[i])); open = false; continue; }
            let (sx, sy) = (at[i][0] >> 4, at[i][1] >> 4);
            if open { if let Some(r) = runs.last_mut() { if r.3 == sy && r.2 + r.1 as i32 == sx { r.1 += 1; continue; } } }
            runs.push((i as u32, 1, sx, sy));
            open = true;
        }
    }
    row_runs.push(runs.len() as u32); row_odd.push(odd.len() as u32);
    Some(Recipe { w, h, base: black, gain, runs, odd, row_runs, row_odd, more, bd })
}

impl Recipe {
    /// what it's made of (the test session's log)
    pub fn stats(&self) -> String { format!("{}x{}: {} runs ({} px), {} bevel px, {} looking twice", self.w, self.h, self.runs.len(), self.runs.iter().map(|r| r.1 as usize).sum::<usize>(), self.odd.len(), self.more.len()) }
    /// whether the wallpaper shows through any of it
    pub fn shows(&self) -> bool { !self.runs.is_empty() || !self.odd.is_empty() }
    /// its picture `d` logical px from where it was worked out, into `out` (the canvas's bytes)
    pub fn frame(&self, out: &mut [u8], d: (i32, i32)) {
        let n = self.w * self.h;
        // (a big menu: its rows shared between a few threads, a 240 Hz screen leaves 4 ms a frame)
        self.frame_by(out, d, if n >= 300_000 { std::thread::available_parallelism().map_or(1, |p| p.get()).clamp(1, 4) } else { 1 });
    }
    fn frame_by(&self, out: &mut [u8], d: (i32, i32), parts: usize) {
        let n = self.w * self.h;
        if out.len() < n * 4 { return; }
        let (bw, bh) = (self.bd.w as i32, self.bd.h as i32);
        let (dx, dy) = ((d.0 as f32 * BK * 16.0) as i32, (d.1 as f32 * BK * 16.0) as i32);
        let px = &self.bd.px;
        let near = |x16: i32, y16: i32| (((y16 >> 4).clamp(0, bh - 1) * bw + (x16 >> 4).clamp(0, bw - 1)) * 3) as usize;
        // what a look adds to a pixel's blue, green and red
        let seen = |g: &Gain, at: [i32; 2], split: [i8; 2]| -> [u32; 3] {
            let (x16, y16) = (at[0] + dx, at[1] + dy);
            let c = match g.how {
                0 => { let j = near(x16, y16); [px[j] as u32, px[j + 1] as u32, px[j + 2] as u32] }
                1 => { let (cx, cy) = (split[0] as i32, split[1] as i32); [tex1(px, self.bd.w, self.bd.h, x16 - cx, y16 - cy, 0) as u32, tex1(px, self.bd.w, self.bd.h, x16, y16, 1) as u32, tex1(px, self.bd.w, self.bd.h, x16 + cx, y16 + cy, 2) as u32] }
                _ => tex3(px, self.bd.w, self.bd.h, x16, y16).map(|v| v as u32),
            };
            let cap = g.cap as u32;
            [0, 1, 2].map(|k| (g.g[k] as u32 * c[k].min(cap) + 128) >> 8)
        };
        let (dpx, dpy) = (dx >> 4, dy >> 4);
        let w = self.w;
        let rows = |y0: usize, out: &mut [u8]| {
            for (k, row) in out.chunks_exact_mut(w * 4).enumerate() {
                let y = y0 + k;
                // (what's drawn on it and the glass's own light first, then what shows through)
                row.copy_from_slice(&self.base[y * w * 4..(y + 1) * w * 4]);
                for &(i, len, sx, sy) in &self.runs[self.row_runs[y] as usize..self.row_runs[y + 1] as usize] {
                    let (i, len) = (i as usize, len as usize);
                    let x = i - y * w;
                    let (sx, sy) = (sx + dpx, (sy + dpy).clamp(0, bh - 1));
                    let (o, g) = (&mut row[x * 4..(x + len) * 4], &self.gain[i..i + len]);
                    let line = &px[(sy * bw) as usize * 3..(sy * bw + bw) as usize * 3];
                    if sx >= 0 && sx + len as i32 <= bw {
                        let c = &line[sx as usize * 3..(sx as usize + len) * 3];
                        for ((o, g), c) in o.chunks_exact_mut(4).zip(g).zip(c.chunks_exact(3)) {
                            let (cap, a) = (g.cap as u32, o[3] as u32);
                            o[0] = (o[0] as u32 + ((g.g[0] as u32 * (c[0] as u32).min(cap) + 128) >> 8)).min(a) as u8;
                            o[1] = (o[1] as u32 + ((g.g[1] as u32 * (c[1] as u32).min(cap) + 128) >> 8)).min(a) as u8;
                            o[2] = (o[2] as u32 + ((g.g[2] as u32 * (c[2] as u32).min(cap) + 128) >> 8)).min(a) as u8;
                        }
                    } else {
                        // (past the screen's side: the copy's last pixel there)
                        for (n, (o, g)) in o.chunks_exact_mut(4).zip(g).enumerate() {
                            let j = (sx + n as i32).clamp(0, bw - 1) as usize * 3;
                            let (cap, a) = (g.cap as u32, o[3] as u32);
                            for k in 0..3 { o[k] = (o[k] as u32 + ((g.g[k] as u32 * (line[j + k] as u32).min(cap) + 128) >> 8)).min(a) as u8; }
                        }
                    }
                }
                // (the bevels: each pixel between four of the copy's, as tex1 and tex3 read it; a
                // quarter of Settings, so written out here: through `seen` they took 13 ns each)
                let (xmax, ymax, bw3) = ((bw - 2) * 16, (bh - 2) * 16, bw as usize * 3);
                let four = |x16: i32, y16: i32| -> (usize, u32, u32, u32, u32) {
                    let (x, y) = (x16.clamp(0, xmax), y16.clamp(0, ymax));
                    let (fx, fy) = ((x & 15) as u32, (y & 15) as u32);
                    (((y >> 4) * bw + (x >> 4)) as usize * 3, (16 - fx) * (16 - fy), fx * (16 - fy), (16 - fx) * fy, fx * fy)
                };
                for &(i, at, split) in &self.odd[self.row_odd[y] as usize..self.row_odd[y + 1] as usize] {
                    let i = i as usize;
                    let g = &self.gain[i];
                    let (x16, y16) = (at[0] + dx, at[1] + dy);
                    let c = if g.how == 2 {
                        let (j, w00, w10, w01, w11) = four(x16, y16);
                        let (p, q) = (&px[j..j + 6], &px[j + bw3..j + bw3 + 6]);
                        [(p[0] as u32 * w00 + p[3] as u32 * w10 + q[0] as u32 * w01 + q[3] as u32 * w11) >> 8,
                         (p[1] as u32 * w00 + p[4] as u32 * w10 + q[1] as u32 * w01 + q[4] as u32 * w11) >> 8,
                         (p[2] as u32 * w00 + p[5] as u32 * w10 + q[2] as u32 * w01 + q[5] as u32 * w11) >> 8]
                    } else {
                        let (cx, cy) = (split[0] as i32, split[1] as i32);
                        let one = |x16: i32, y16: i32, k: usize| { let (j, w00, w10, w01, w11) = four(x16, y16); let j = j + k; (px[j] as u32 * w00 + px[j + 3] as u32 * w10 + px[j + bw3] as u32 * w01 + px[j + bw3 + 3] as u32 * w11) >> 8 };
                        [one(x16 - cx, y16 - cy, 0), one(x16, y16, 1), one(x16 + cx, y16 + cy, 2)]
                    };
                    let o = &mut row[(i - y * w) * 4..(i - y * w) * 4 + 4];
                    let (cap, a) = (g.cap as u32, o[3] as u32);
                    o[0] = (o[0] as u32 + ((g.g[0] as u32 * c[0].min(cap) + 128) >> 8)).min(a) as u8;
                    o[1] = (o[1] as u32 + ((g.g[1] as u32 * c[1].min(cap) + 128) >> 8)).min(a) as u8;
                    o[2] = (o[2] as u32 + ((g.g[2] as u32 * c[2].min(cap) + 128) >> 8)).min(a) as u8;
                }
            }
        };
        let out = &mut out[..n * 4];
        if parts == 1 { rows(0, out); }
        else {
            let per = self.h.div_ceil(parts);
            std::thread::scope(|sc| {
                let rows = &rows;
                for (k, chunk) in out.chunks_mut(per * self.w * 4).enumerate() { sc.spawn(move || rows(k * per, chunk)); }
            });
        }
        for (i, g, at, split) in &self.more {
            let i = *i as usize;
            let v = seen(g, *at, *split);
            let a = self.base[i * 4 + 3] as u32;
            for k in 0..3 { out[i * 4 + k] = (out[i * 4 + k] as u32 + v[k]).min(a) as u8; }
        }
    }
}

/// while it's held, panes drawn bend the wallpaper behind them (see glass_ctx)
pub struct GlassCtx;
impl Drop for GlassCtx {
    fn drop(&mut self) {
        let was = CTX.with(|c| c.borrow_mut().take());
        WHOSE.with(|w| *w.borrow_mut() = None);
        // (Bedrock's glass: the panes this painting laid, told now. A painting that laid none was
        // given up before it drew (a frame waited for): what Bedrock has stays)
        if let Some(Ctx { real: Some(r), .. }) = was {
            let panes = r.panes.into_inner();
            if !panes.is_empty() { crate::realglass::painted(&r.surface, panes); }
        }
    }
}

/// What the glass is made of, as the settings and the words drawn on it want it (Apple's "regular"
/// Liquid Glass keeps what's on it legible by blurring and shifting the luminosity of what's
/// behind it): how frosted, how much the busy detail behind is calmed, its
/// tint, and how bright what shows through may get so the shell's text keeps its contrast. Worked
/// out once for a wallpaper (on a thread), never per frame: nothing flickers as things move.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Material {
    /// light text on it (a dark theme), else dark text
    pub dark: bool,
    /// blur, px (Glass frost; tinted glass never below a little: words over unblurred detail don't read)
    pub blur: u32,
    /// the text's relative luminance (the dimmer, secondary text: if that reads, the rest does), in 1/1000
    pub text_y: u32,
    /// the contrast the backdrop keeps against it (×10: 45 = 4.5:1, WCAG AA; 70 = 7:1 for Increase contrast)
    pub ratio: u32,
    /// how much of the tint is mixed in (1/100): more with Reduce transparency
    pub tint: u32,
    /// clear glass (Settings → Style & colours → Glass: Clear, the default): the wallpaper as it
    /// is, only as frosted as Glass frost says, with the glass's plain tint. Not clear = Tinted:
    /// what's behind is softened and kept dark (or light) enough for every word to read
    pub clear: bool,
}

impl Material {
    pub fn now(dark: bool, frost: u32) -> Material {
        // (the secondary text: on_surface_variant, as panels draw it; the palette read again only
        // when its file changed)
        thread_local! { static DIM: std::cell::Cell<(Option<std::time::SystemTime>, f32, bool)> = const { std::cell::Cell::new((None, 0.5, false)) }; }
        let stamp = crate::palette::stamp();
        let y = DIM.with(|c| {
            let (s, y, ok) = c.get();
            if ok && s == stamp { return y; }
            let d = crate::palette::load().dim;
            let y = rel_lum(d.red(), d.green(), d.blue());
            c.set((stamp, y, true));
            y
        });
        let a = crate::settings::current();
        let more = a["theme"]["a11y"]["contrast"].as_bool() == Some(true);
        let solid = a["theme"]["a11y"]["solid"].as_bool() == Some(true);
        // (clear unless Tinted is picked, or one of Accessibility's two switches asks for words that
        // always read. The owner on 2026-12-09, seeing the tinted glass as the only one: "what
        // happened to liquid glass": it had turned the whole style grey over a bright wallpaper)
        let clear = a["theme"]["glass"]["material"].as_str() != Some("tinted") && !more && !solid;
        if clear { return Material { dark, blur: frost, text_y: 0, ratio: 0, tint: if dark { 34 } else { 26 }, clear }; }
        Material { dark, blur: if solid { frost.max(18) } else { frost.max(5) }, text_y: (y * 1000.0).round() as u32, ratio: if more { 70 } else { 45 }, tint: if solid { 55 } else if dark { 18 } else { 14 }, clear }
    }
}

/// a colour's relative luminance (WCAG 2), its channels 0..1 in sRGB
pub fn rel_lum(r: f32, g: f32, b: f32) -> f32 { 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) }
fn lin(c: f32) -> f32 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }
fn unlin(c: f32) -> f32 { if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } }
/// two colours' contrast ratio (WCAG 2), from their relative luminances
pub fn contrast(a: f32, b: f32) -> f32 { (a.max(b) + 0.05) / (a.min(b) + 0.05) }

/// the brightest (dark theme) or darkest (light theme) a backdrop may get under text of luminance
/// `ty` to keep `ratio` contrast with it
pub fn limit(dark: bool, ty: f32, ratio: f32) -> f32 {
    if dark { ((ty + 0.05) / ratio - 0.05).clamp(0.01, 0.6) } else { (ratio * (ty + 0.05) - 0.05).clamp(0.3, 0.97) }
}

/// The wallpaper's copy (B, G, R, x) made into the glass's backdrop, in place:
/// 1. frosted (`blur` px), and where the wallpaper is busy (fine detail, sharp light/dark edges) its
///    detail calmed further, towards a much wider blur: words over noise don't read, a smooth sky
///    keeps all of its own shading;
/// 2. a touch more vivid, then tinted towards the panel's own tone;
/// 3. its brightness kept under (dark theme) or over (light) the limit for the text's contrast,
///    smoothly (a soft knee, never a hard cut: what's behind still shows its shapes and colours),
///    in linear light, each colour's hue kept. Over a white wallpaper a dark theme's glass comes out
///    a tinted mid-dark grey, over black it stays near black: both read.
pub fn adapt(px: &mut Vec<u8>, w: usize, h: usize, m: &Material) {
    if w == 0 || h == 0 || px.len() < w * h * 4 { return; }
    if m.clear {
        // clear glass: a touch more vivid, the glass's tint, and Glass frost's blur (none at 0)
        let tint = if m.dark { [20.0f32, 16.0, 16.0] } else { [255.0f32, 255.0, 255.0] };
        let mix = m.tint as f32 / 100.0;
        for p in px.chunks_exact_mut(4) {
            let lum = p[0] as f32 * 0.114 + p[1] as f32 * 0.587 + p[2] as f32 * 0.299;
            for i in 0..3 { let v = lum + (p[i] as f32 - lum) * 1.15; p[i] = (v + (tint[i] - v) * mix).clamp(0.0, 255.0) as u8; }
        }
        // (three passes of a box this wide come to about `blur` px of soft blur)
        if m.blur > 0 { box_blur_in(px, &mut Vec::new(), w, h, (m.blur as usize).div_ceil(2).max(1)); }
        return;
    }
    // (blurred where they lie, with one scratch picture between them: the copy, the fine blur, the
    // wide blur and each blur's own scratch were four screen-sized pictures at once, now three)
    let mut scratch = Vec::new();
    let mut fine = std::mem::take(px);
    box_blur_in(&mut fine, &mut scratch, w, h, (m.blur as usize).div_ceil(2).max(1));
    let mut wide = fine.clone();
    box_blur_in(&mut wide, &mut scratch, w, h, 14);
    drop(scratch);
    // (the busier it is (the fine blur unlike the wide one), the more of the wide one)
    let to_lin: Vec<f32> = (0..256).map(|i| lin(i as f32 / 255.0)).collect();
    let mut out = fine;
    for (o, wd) in out.chunks_exact_mut(4).zip(wide.chunks_exact(4)) {
        let d = (0..3).map(|c| (o[c] as i32 - wd[c] as i32).abs()).max().unwrap_or(0) as f32 / 255.0;
        let k = smooth(0.03, 0.22, d) * 0.75;
        for c in 0..3 { o[c] = (o[c] as f32 + (wd[c] as f32 - o[c] as f32) * k).round() as u8; }
    }
    let tint = if m.dark { [20.0f32, 16.0, 16.0] } else { [250.0f32, 250.0, 252.0] };
    let mix = m.tint as f32 / 100.0;
    let ty = m.text_y as f32 / 1000.0;
    // (a little past the ratio asked: colours land on whole 8-bit steps)
    let lim = limit(m.dark, ty, m.ratio as f32 / 10.0 * 1.03);
    for p in out.chunks_exact_mut(4) {
        let lum = p[0] as f32 * 0.114 + p[1] as f32 * 0.587 + p[2] as f32 * 0.299;
        let mut c = [0f32; 3];
        for i in 0..3 { let v = lum + (p[i] as f32 - lum) * 1.15; c[i] = to_lin[(v + (tint[i] - v) * mix).clamp(0.0, 255.0) as usize]; }
        // (B, G, R: luminance by the canvas's order)
        let y = 0.0722 * c[0] + 0.7152 * c[1] + 0.2126 * c[2];
        if m.dark {
            // y' = lim·(1 − e^(−y/lim)): about y while it's dark, never past lim
            let y2 = lim * (1.0 - (-y / lim).exp());
            let k = if y > 1e-5 { y2 / y } else { 1.0 };
            for v in &mut c { *v *= k; }
        } else {
            // the same from the white end: never darker than lim
            let (d, dm) = (1.0 - y, 1.0 - lim);
            let y2 = 1.0 - dm * (1.0 - (-d / dm).exp());
            let k = if y < 0.9999 { (y2 - y) / (1.0 - y) } else { 0.0 };
            for v in &mut c { *v += (1.0 - *v) * k; }
        }
        for i in 0..3 { p[i] = (unlin(c[i].clamp(0.0, 1.0)) * 255.0).round() as u8; }
    }
    *px = out;
}

/// three passes of a box blur `r` wide over the picture where it lies (colour channels; alpha
/// as it was), `scratch` the picture between the passes (grown to fit, kept for the next blur)
fn box_blur_in(a: &mut [u8], scratch: &mut Vec<u8>, w: usize, h: usize, r: usize) {
    if w == 0 || h == 0 || a.len() < w * h * 4 { return; }
    scratch.clear();
    scratch.resize(a.len(), 0);
    let b = scratch.as_mut_slice();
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
    let look = Material::now(dark, frost);
    // (its picture not read last time (a video's still not made yet): again, 3 s on. Never again,
    // every card on every menu was drawn the slow way with no wallpaper to bend, for good)
    let fresh = shelf.get(name).is_some_and(|e| e.path == path && e.screen == screen && e.dark == dark && e.frost == frost && e.look == look && !e.failed.is_some_and(|t| t.elapsed().as_secs() >= 3));
    if !fresh {
        // (another wallpaper, or the glass set another way: the copy there is stays until the new
        // one is made. With none for that moment, every pane went grey, the frame's colour over
        // the compositor's blur, for as long as the new wallpaper took to read: up to a second
        // with a big photo, on each change of wallpaper)
        let before = shelf.get(name).filter(|e| e.screen == screen).and_then(|e| e.bd.clone());
        let carried = before.is_some();
        // (another picture, not the same one frosted or tinted anew: the wallpaper is about to
        // read it for the screen. A video's still is read by nobody else)
        let wait_wall = carried && shelf.get(name).is_some_and(|e| e.path != path) && !path.to_string_lossy().contains("/live-thumbs/");
        shelf.insert(name.to_string(), Kept { path: path.clone(), screen, dark, frost, look, bd: before, failed: None, stale: carried });
        let name = name.to_string();
        std::thread::spawn(move || {
            let (w, h) = (screen.0.max(4), screen.1.max(4));
            // (a wallpaper changed: the wallpaper's own reading goes first and makes this copy
            // too (glass_from). This thread reads the picture itself only if that didn't happen:
            // a video's still, a frost changed, the first time)
            let wanted = || BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&name)).is_some_and(|e| e.path == path && e.screen == screen && e.dark == dark && e.frost == frost && e.look == look && (e.bd.is_none() || e.stale));
            // (the shell starts the wallpaper's reading at once when the picker changes it, within
            // a second when the setting was changed from outside: that long it's waited for. The
            // glass shows the wallpaper it had meanwhile, as the screen does)
            if wait_wall { for _ in 0..24 {
                // (the picker's open and the screen shows it already: made from that one)
                if let Some((px, (pw, ph))) = crate::wall::seen_any(&path) { glass_from(&name, &path, &px, pw, ph); }
                if !wanted() { return; }
                std::thread::sleep(std::time::Duration::from_millis(50));
                if !wanted() { return; }
            } }
            let turn = crate::wall::turn();
            if !wanted() { return; }
            // (a video's still made here when there's none: only the wallpaper picker made them)
            let read = crate::wall::render(&path, w, h).or_else(|| {
                if !path.to_string_lossy().contains("/live-thumbs/") { return None; }
                let video = crate::wall::live_for(&name)?;
                if crate::wall::make_still(&video, &path) { crate::wall::render(&path, w, h) } else { None }
            });
            drop(turn);
            let Some(mut px) = read else {
                let mut g = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(e) = g.get_or_insert_with(Default::default).get_mut(&name) { if e.path == path && (e.bd.is_none() || e.stale) { e.failed = Some(std::time::Instant::now()); } }
                return;
            };
            let (w, h) = (w as usize, h as usize);
            if px.len() < w * h * 4 { return; }
            // the glass as a material (see adapt): frosted, its busy detail calmed, a touch more
            // vivid, tinted, and kept as dark (or light) as the words on it need: once, here
            adapt(&mut px, w, h, &look);
            let mut packed = Vec::with_capacity(w * h * 3);
            for p in px.chunks_exact(4) { packed.extend_from_slice(&p[..3]); }
            drop(px);
            let bd = Arc::new(Backdrop { w, h, px: packed });
            let mut g = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(e) = g.get_or_insert_with(Default::default).get_mut(&name) {
                if e.path == path && e.screen == screen && e.dark == dark && e.frost == frost && e.look == look { e.bd = Some(bd); e.stale = false; GLASS_GEN.fetch_add(1, AtOrd::Relaxed); }
            }
        });
        if !carried { return GlassCtx; }
    }
    let Some(bd) = shelf.get(name).and_then(|e| e.bd.clone()) else { return GlassCtx };
    // (a carried menu's recipe being worked out: one plain colour behind it, see carry_probe)
    let bd = PROBE.with(|p| p.borrow().as_ref().map(|p| p.0.clone())).unwrap_or(bd);
    CTX.with(|c| *c.borrow_mut() = Some(Ctx { bd, ox: origin.0 as f32, oy: origin.1 as f32, s: scale.max(0.5), canvas: std::cell::Cell::new(None), real: None }));
    GlassCtx
}

// ── Glass that shows what's really behind it (Bedrock, realglass.rs) ──
//
// A pane is `its tint and its rim's light + what the glass lets through × what's behind`. With a
// copy of the wallpaper for what's behind, the shell works that out itself. On Bedrock it paints
// only the first part, see-through by exactly what the glass lets through, and Bedrock draws what's
// really behind (the windows, the widgets, a video playing) under it, frosted and bent the same way.

static REAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Bedrock draws what's behind the glass from now on (it offers its protocol)
pub fn real_set(on: bool) {
    if REAL.swap(on, AtOrd::Relaxed) != on { GLASS_GEN.fetch_add(1, AtOrd::Relaxed); }
}
pub fn real() -> bool { REAL.load(AtOrd::Relaxed) }

/// glass for a surface over the windows (a bar, a menu, the dock): `on` when it's glass now. On
/// Bedrock its panes are painted see-through and told to Bedrock when the returned value is let
/// go (or that it has none, when it isn't glass now); anywhere else, glass_ctx as ever
#[allow(clippy::too_many_arguments)]
pub fn glass_ctx_on(surface: &wayland_client::protocol::wl_surface::WlSurface, on: bool, name: &str, path: Option<std::path::PathBuf>, screen: (u32, u32), origin: (i32, i32), scale: f32) -> GlassCtx {
    use wayland_client::Proxy;
    if !on { OWN.with(|o| o.borrow_mut().remove(&surface.id())); }
    let whose = on.then(|| (surface.id(), (origin.0 as f32, origin.1 as f32), 0.0));
    if !real() {
        let c = if on { glass_ctx(name, path, screen, origin, scale) } else { GlassCtx };
        WHOSE.with(|w| *w.borrow_mut() = whose);
        return c;
    }
    WHOSE.with(|w| *w.borrow_mut() = whose);
    if !on { crate::realglass::unglass(surface); return GlassCtx; }
    thread_local! { static NOTHING: Arc<Backdrop> = Arc::new(Backdrop { w: 4, h: 4, px: vec![0; 4 * 4 * 3] }); }
    let bd = NOTHING.with(|b| b.clone());
    let (ox, oy) = (origin.0 as f32, origin.1 as f32);
    CTX.with(|c| *c.borrow_mut() = Some(Ctx { bd, ox, oy, s: scale.max(0.5), canvas: std::cell::Cell::new(None), real: Some(Real { surface: surface.clone(), o0: (ox, oy), panes: RefCell::new(Vec::new()) }) }));
    GlassCtx
}

thread_local! {
    /// the surface painted now, where its corner is on the screen (glass_ctx_on), and how big the
    /// largest pane laid on it so far is
    static WHOSE: RefCell<Option<(wayland_client::backend::ObjectId, (f32, f32), f32)>> = const { RefCell::new(None) };
    /// a menu that is glass itself: its glass's own box in it (x, y, w, h) and its corners, logical
    static OWN: RefCell<HashMap<wayland_client::backend::ObjectId, ([f32; 4], f32)>> = RefCell::new(HashMap::new());
}
/// the box of the glass a surface is made of, when that's (all but) the box asked about: many menus
/// have theirs a pixel in from their own box, and what goes round the glass (its shadow) goes by it
pub fn own_glass(surface: &wayland_client::protocol::wl_surface::WlSurface, b: (f32, f32, f32, f32)) -> Option<((f32, f32, f32, f32), f32)> {
    use wayland_client::Proxy;
    if !crate::draw::look().liquid { return None; }
    let (g, r) = OWN.with(|o| o.borrow().get(&surface.id()).copied())?;
    let near = |a: f32, b: f32| a - b >= -0.01 && a - b <= 2.01;
    (near(g[0], b.0) && near(g[1], b.1) && near(b.0 + b.2, g[0] + g[2]) && near(b.1 + b.3, g[1] + g[3])).then_some(((g[0], g[1], g[2], g[3]), r))
}
/// a pane laid on the surface painted now: the largest one is what it's made of (own_glass)
fn note_own(x: f32, y: f32, w: f32, h: f32, r: f32) {
    WHOSE.with(|s| if let Some((id, o, most)) = s.borrow_mut().as_mut().filter(|s| w * h > s.2) {
        *most = w * h;
        OWN.with(|m| { let mut m = m.borrow_mut(); if m.len() > 64 { m.clear(); } m.insert(id.clone(), ([x - o.0, y - o.1, w, h], r)); });
    });
}
/// the box something is given its shadow round, with its corners: its glass's, when it's glass
pub fn cast_box(surface: &wayland_client::protocol::wl_surface::WlSurface, b: (f32, f32, f32, f32), r: f32) -> ((f32, f32, f32, f32), f32) { own_glass(surface, b).unwrap_or((b, r)) }

/// how Bedrock is to show what's behind the glass: Glass frost, and the glass's material as
/// `adapt` makes the wallpaper's copy (a touch more vivid, tinted, kept readable when Tinted)
pub fn real_look() -> [f32; 8] {
    let dark = crate::settings::current()["theme"]["mode"].as_str() != Some("light");
    let m = Material::now(dark, frost_px());
    let mix = m.tint as f32 / 100.0;
    if m.clear {
        let t = if dark { [16.0 / 255.0, 16.0 / 255.0, 20.0 / 255.0] } else { [1.0, 1.0, 1.0] };
        return [m.blur as f32, 1.15, t[0], t[1], t[2], mix, if dark { 1.0 } else { 0.0 }, 0.0];
    }
    let t = if dark { [16.0 / 255.0, 16.0 / 255.0, 20.0 / 255.0] } else { [252.0 / 255.0, 250.0 / 255.0, 250.0 / 255.0] };
    let lim = limit(dark, m.text_y as f32 / 1000.0, m.ratio as f32 / 10.0 * 1.03);
    [m.blur as f32, 1.15, t[0], t[1], t[2], mix, if dark { 1.0 } else { 0.0 }, lim]
}

/// the panes laid so far in this painting (for what's drawn after them and then partly taken
/// back: draw::Outside)
pub fn real_mark() -> Option<usize> { CTX.with(|c| c.borrow().as_ref().and_then(|c| c.real.as_ref().map(|r| r.panes.borrow().len()))) }
/// the panes laid since `mark` were painted on a picture of their own with its corner taken for
/// (`from`) on the surface, and that picture is laid on grown `grow` at `to`, as faint as `a` (a
/// notification on its way in): its glass goes where it is, and is as much there
pub fn real_laid(mark: Option<usize>, from: (f32, f32), grow: (f32, f32), to: (f32, f32), a: f32) {
    let Some(mark) = mark else { return };
    CTX.with(|c| {
        let c = c.borrow();
        let Some(r) = c.as_ref().and_then(|c| c.real.as_ref()) else { return };
        for p in r.panes.borrow_mut().iter_mut().skip(mark) { *p = laid(*p, from, grow, to, a); }
    });
}
fn laid(p: crate::realglass::Pane, from: (f32, f32), grow: (f32, f32), to: (f32, f32), a: f32) -> crate::realglass::Pane {
    let m = grow.0.min(grow.1);
    let rows = if p.rows.1 > p.rows.0 { ((p.rows.0 - from.1) * grow.1 + to.1, (p.rows.1 - from.1) * grow.1 + to.1) } else { p.rows };
    crate::realglass::Pane { x: (p.x - from.0) * grow.0 + to.0, y: (p.y - from.1) * grow.1 + to.1, w: p.w * grow.0, h: p.h * grow.1, r: p.r * m, k: p.k * a.clamp(0.0, 1.0), rows, corner: (p.corner.0 * m, p.corner.1), ..p }
}
/// the panes laid since `mark` show only in the canvas's rows `y0` to `y1` (a card half scrolled
/// out of its list: its glass ends where the list does)
pub fn real_rows(mark: usize, y0: usize, y1: usize) {
    CTX.with(|c| {
        let c = c.borrow();
        let Some(c) = c.as_ref() else { return };
        let Some(r) = &c.real else { return };
        let at = |v: usize| (c.oy - r.o0.1) + v as f32 / c.s;
        let (a, b) = (at(y0), at(y1));
        for p in r.panes.borrow_mut().iter_mut().skip(mark) {
            let (pa, pb) = if p.rows.1 > p.rows.0 { p.rows } else { (p.y, p.y + p.h) };
            let (na, nb) = (pa.max(a), pb.min(b));
            // (none of it left: a pane with no rows, never one with all of them)
            p.rows = if nb > na { (na, nb) } else { (p.y - 2.0, p.y - 1.0) };
        }
    });
}

thread_local! { static KEPT_PANES: RefCell<HashMap<String, Vec<crate::realglass::Pane>>> = RefCell::new(HashMap::new()); }
/// A picture of the whole canvas as painted so far is kept (a menu's background, made once for a
/// look and copied after): the panes laid so far are kept with it, under `kind` and the picture's
/// own key. Laid again later instead of painted, its panes are told again (real_kept): without
/// them a menu's own pane was gone from what Bedrock was told the second time it was drawn
pub fn real_keep(kind: &str, key: &str) {
    let Some(panes) = CTX.with(|c| c.borrow().as_ref().and_then(|c| c.real.as_ref().map(|r| r.panes.borrow().clone()))) else { return };
    KEPT_PANES.with(|k| {
        let mut k = k.borrow_mut();
        k.retain(|name, _| !name.starts_with(kind) || name.as_bytes().get(kind.len()) != Some(&b' '));
        if k.len() > 32 { k.clear(); }
        k.insert(format!("{kind} {key}"), panes);
    });
}
pub fn real_kept(kind: &str, key: &str) {
    CTX.with(|c| {
        let c = c.borrow();
        let Some(r) = c.as_ref().and_then(|c| c.real.as_ref()) else { return };
        KEPT_PANES.with(|k| if let Some(v) = k.borrow().get(&format!("{kind} {key}")) { r.panes.borrow_mut().extend(v.iter().copied()); });
    });
}

/// Where a whole card of Bedrock's glass laid at this box (glass_card, as solid as can be)
/// overwrites the canvas whatever is there, row by row: all of it but the pixels its edge only
/// partly covers. None: no such glass is being drawn here
pub fn real_hides(pm: &PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<crate::draw::Hidden> {
    let (cw, ch) = (pm.width(), pm.height());
    // (glass_eared's own way in: Bedrock's glass, and on the canvas it is drawn for)
    let s = CTX.with(|c| c.borrow().as_ref().filter(|c| c.real.is_some() && c.canvas.get().is_none_or(|k| k == (cw, ch))).map(|c| c.s))?;
    let (x0, y0, wi, hi) = (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    if wi < 4 || hi < 4 || wi > 16000 || hi > 16000 { return None; }
    let r = crate::draw::corner_now(r, wi as f32, hi as f32).min(wi as f32 / 2.0).min(hi as f32 / 2.0).max(0.0);
    // (the very shape glass_eared lays: kept, so it's made once for the two)
    let sh = shape_for(wi as usize, hi as usize, r, s, None);
    let cw = cw as i32;
    Some(crate::draw::Hidden { top: y0, rows: sh.whole.iter().map(|&(a, b)| ((x0 + a as i32).clamp(0, cw), (x0 + b as i32).clamp(0, cw))).collect() })
}

/// each row's pixels (from, to) the shape covers whole: its flat middle and the rim's pixels
/// next to it, as far as they are wholly in (lay_real overwrites those, and blends the rest)
fn whole_rows(rows: &[Row], bev: &[Bev]) -> Vec<(u16, u16)> {
    rows.iter().map(|r| {
        if r.xe <= r.xs || r.xa < r.xs || r.xb < r.xa || r.xe < r.xb { return (0, 0); }
        let (left, right) = ((r.xa - r.xs) as usize, (r.xe - r.xb) as usize);
        let at = r.at as usize;
        if at + left + right > bev.len() { return (0, 0); }
        // (the row as one line of pixels: the rim's left part, the flat middle, the rim's right part)
        let whole = |x: u16| if x < r.xa { bev[at + (x - r.xs) as usize].cover == 255 } else if x < r.xb { true } else { bev[at + left + (x - r.xb) as usize].cover == 255 };
        let Some(a) = (r.xs..r.xe).find(|&x| whole(x)) else { return (0, 0) };
        let b = (a..r.xe).find(|&x| !whole(x)).unwrap_or(r.xe);
        // (one stretch, as a shape without dents has it: if more follows, only this one is said)
        (a, b)
    }).collect()
}

/// the pane as Bedrock's glass has it: its tint and its rim's light, see-through by what the
/// glass lets through (`lay` with nothing behind, and the alpha said)
#[allow(clippy::too_many_arguments)]
fn lay_real(data: &mut [u8], cw: i32, ch: i32, x0: i32, y0: i32, sh: &Shape, op: f32, tint: ([i32; 3], i32)) { lay_real_by(data, cw, ch, x0, y0, sh, op, tint, true) }
/// `quick`: the rim from its kept pixels (Shape::skin), a row's whole stretches copied in
#[allow(clippy::too_many_arguments)]
fn lay_real_by(data: &mut [u8], cw: i32, ch: i32, x0: i32, y0: i32, sh: &Shape, op: f32, tint: ([i32; 3], i32), quick: bool) {
    let skin = quick.then(|| sh.skin(tint));
    let opq = (op.clamp(0.0, 1.0) * 256.0) as i32;
    let whole = opq >= 255;
    let (tc, ta) = tint;
    // (the flat middle: the tint alone)
    let fb = sh.add_flat as i32;
    let flat: [i32; 3] = std::array::from_fn(|c| (fb + (((tc[c] - fb) * ta) >> 8)).clamp(0, 255));
    let flat_a = (255 * ta) >> 8;
    for yy in 0..sh.h as i32 {
        let y = y0 + yy;
        if y < 0 || y >= ch { continue; }
        let row = sh.rows[yy as usize];
        if row.xe <= row.xs { continue; }
        let line = (y * cw) as usize * 4;
        if row.xb > row.xa {
            let (xa, xb) = ((x0 + row.xa as i32).max(0), (x0 + row.xb as i32).min(cw));
            if xb > xa {
                let dst = &mut data[line + xa as usize * 4..line + xb as usize * 4];
                if whole {
                    crate::draw::fill4(dst, [flat[0] as u8, flat[1] as u8, flat[2] as u8, flat_a as u8]);
                } else {
                    let k = 256 - opq;
                    for d in dst.chunks_exact_mut(4) {
                        for c in 0..3 { d[c] = ((flat[c] * opq + d[c] as i32 * k) >> 8) as u8; }
                        d[3] = ((flat_a * opq + d[3] as i32 * k) >> 8) as u8;
                    }
                }
            }
        }
        let mut bi = row.at as usize;
        for (a, b) in [(row.xs, row.xa), (row.xb, row.xe)] {
            // (a stretch all on the canvas: its finished pixels, copied where they cover whole,
            // mixed with what's there along the edge)
            if let Some(sk) = skin.as_ref().filter(|_| b > a && x0 + a as i32 >= 0 && x0 + b as i32 <= cw) {
                let n = (b - a) as usize;
                let at = line + (x0 + a as i32) as usize * 4;
                let (dst, sk, bv, runs) = (&mut data[at..at + n * 4], &sk[bi * 4..(bi + n) * 4], &sh.bev[bi..bi + n], &sh.runs()[bi..bi + n]);
                bi += n;
                let mut i = 0;
                while i < n {
                    let a = if whole { bv[i].cover as i32 } else { (bv[i].cover as i32 * opq) >> 8 };
                    if a >= 255 {
                        let j = (i + runs[i].max(1) as usize).min(n);
                        dst[i * 4..j * 4].copy_from_slice(&sk[i * 4..j * 4]);
                        i = j;
                        continue;
                    }
                    if a > 0 { for c in 0..4 { dst[i * 4 + c] = ((sk[i * 4 + c] as i32 * a + dst[i * 4 + c] as i32 * (255 - a)) / 255) as u8; } }
                    i += 1;
                }
                continue;
            }
            for xx in a..b {
                let bv = sh.bev[bi];
                bi += 1;
                let x = x0 + xx as i32;
                if x < 0 || x >= cw { continue; }
                let (add, fr) = (bv.add as i32, bv.fres as i32);
                let a = if whole { bv.cover as i32 } else { (bv.cover as i32 * opq) >> 8 };
                if a <= 0 { continue; }
                // (what the glass lets through there: less where its edge mirrors, and under its tint)
                let through = ((256 - fr) * (256 - ta)) >> 8;
                let al = 255 - ((255 * through) >> 8);
                let d = &mut data[line + x as usize * 4..line + x as usize * 4 + 4];
                for c in 0..3 {
                    let v = add + (((255 - add) * fr) >> 8);
                    let v = (v + (((tc[c] - v) * ta) >> 8)).clamp(0, 255);
                    d[c] = if a >= 255 { v as u8 } else { ((v * a + d[c] as i32 * (255 - a)) / 255) as u8 };
                }
                d[3] = if a >= 255 { al as u8 } else { ((al * a + d[3] as i32 * (255 - a)) / 255) as u8 };
            }
        }
    }
}

/// The glass's copy of a screen's wallpaper made from the wallpaper as it was just read for the
/// screen itself (`px`: B, G, R, A, `w` x `h`, the screen's size or a whole multiple of it), when
/// that screen's glass is waiting for this very picture. Called by the wallpaper's own thread
pub fn glass_from(name: &str, path: &std::path::Path, px: &[u8], w: u32, h: u32) {
    let want = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(name))
        .filter(|e| e.path == path && (e.bd.is_none() || e.stale)).map(|e| (e.screen, e.dark, e.frost, e.look));
    let Some((screen, dark, frost, look)) = want else { return };
    let (sw, sh) = (screen.0.max(4) as usize, screen.1.max(4) as usize);
    let (w, h) = (w as usize, h as usize);
    if px.len() < w * h * 4 || sw == 0 || sh == 0 || w % sw != 0 || h % sh != 0 || w / sw != h / sh { return; }
    let k = w / sw;
    let mut copy = if k == 1 { px[..w * h * 4].to_vec() } else {
        // (a HiDPI screen: each of the copy's pixels the average of the k x k it stands for)
        let mut out = vec![0u8; sw * sh * 4];
        let n = (k * k) as u32;
        for y in 0..sh { for x in 0..sw {
            let mut acc = [0u32; 4];
            for dy in 0..k { let row = ((y * k + dy) * w + x * k) * 4; for dx in 0..k { for c in 0..4 { acc[c] += px[row + dx * 4 + c] as u32; } } }
            let o = (y * sw + x) * 4;
            for c in 0..4 { out[o + c] = ((acc[c] + n / 2) / n) as u8; }
        } }
        out
    };
    adapt(&mut copy, sw, sh, &look);
    let mut packed = Vec::with_capacity(sw * sh * 3);
    for p in copy.chunks_exact(4) { packed.extend_from_slice(&p[..3]); }
    drop(copy);
    let bd = Arc::new(Backdrop { w: sw, h: sh, px: packed });
    let mut g = BACKDROPS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = g.get_or_insert_with(Default::default).get_mut(name) {
        if e.path == path && e.screen == screen && e.dark == dark && e.frost == frost && e.look == look { e.bd = Some(bd); e.stale = false; e.failed = None; GLASS_GEN.fetch_add(1, AtOrd::Relaxed); }
    }
}

/// a bevel pixel: how much of it is the pane, how it reads the copy (255: the nearest px; 1: smoothly;
/// 0: smoothly, red and blue apart), light added, Fresnel, where it
/// looks from its own place and the prism's split (both in 1/16 of the wallpaper copy's px)
#[derive(Clone, Copy, PartialEq, Debug)]
struct Bev { cover: u8, mix: u8, add: u8, fres: u8, dx: i16, dy: i16, cx: i8, cy: i8 }
/// a row of the pane: covered from `xs` to `xe`, flat from `xa` to `xb`; its bevel pixels start at `at`
#[derive(Clone, Copy, PartialEq, Debug)]
struct Row { xs: u16, xa: u16, xb: u16, xe: u16, at: u32 }
/// a pane's lens, for its size (px), corners and scale
struct Shape { w: usize, h: usize, rows: Vec<Row>, bev: Vec<Bev>, fxs: f32, fys: f32, add_flat: u8, whole: Vec<(u16, u16)>, skins: std::cell::RefCell<Vec<Skin>>, runs: std::cell::OnceCell<Vec<u16>> }
/// a rim as Bedrock's glass has it under one tint: each of its pixels' colour and alpha, finished
type Skin = (([i32; 3], i32), std::rc::Rc<Vec<u8>>);
impl Shape {
    /// for each rim pixel, how many from it on (in `bev`'s order) the shape covers whole: a
    /// stretch's length read off, not counted pixel by pixel at every picture
    fn runs(&self) -> &[u16] {
        self.runs.get_or_init(|| {
            let mut v = vec![0u16; self.bev.len()];
            let mut n = 0u16;
            for i in (0..self.bev.len()).rev() { n = if self.bev[i].cover == 255 { n.saturating_add(1) } else { 0 }; v[i] = n; }
            v
        })
    }
    /// the rim's pixels under this tint, four bytes each in `bev`'s order (worked out once: a
    /// page of glass cards laid every rim pixel by pixel for each picture, two fifths of the
    /// time a scrolled page took)
    fn skin(&self, tint: ([i32; 3], i32)) -> std::rc::Rc<Vec<u8>> {
        let mut k = self.skins.borrow_mut();
        if let Some(i) = k.iter().position(|e| e.0 == tint) { let e = k.remove(i); let v = e.1.clone(); k.push(e); return v; }
        let (tc, ta) = tint;
        // (a pixel's colour comes from one number of its own, its alpha from another: each
        // answer worked out once for the tint, then looked up)
        let col: [[u8; 256]; 3] = std::array::from_fn(|c| std::array::from_fn(|x| (x as i32 + (((tc[c] - x as i32) * ta) >> 8)).clamp(0, 255) as u8));
        let alp: [u8; 256] = std::array::from_fn(|fr| (255 - ((255 * (((256 - fr as i32) * (256 - ta)) >> 8)) >> 8)) as u8);
        let mut v = Vec::with_capacity(self.bev.len() * 4);
        for bv in &self.bev {
            let (add, fr) = (bv.add as i32, bv.fres as i32);
            let x = (add + (((255 - add) * fr) >> 8)) as usize;
            v.extend_from_slice(&[col[0][x], col[1][x], col[2][x], alp[fr as usize]]);
        }
        let v = std::rc::Rc::new(v);
        // (every theme's card has its own tint on one shape: as many as are in use are kept, the
        // one used longest ago let go first, and all the shapes' together stay under SKINS_MB)
        let held = SKINS.with(|n| { n.set(n.get() + v.len()); n.get() });
        let most = if held > SKINS_MB << 20 { 2 } else { 48 };
        while k.len() >= most { let e = k.remove(0); SKINS.with(|n| n.set(n.get().saturating_sub(e.1.len()))); }
        k.push((tint, v.clone()));
        v
    }
}
impl Drop for Shape {
    fn drop(&mut self) { let n: usize = self.skins.borrow().iter().map(|e| e.1.len()).sum(); if n > 0 { let _ = SKINS.try_with(|k| k.set(k.get().saturating_sub(n))); } }
}
/// the most the kept rims take together (MB)
const SKINS_MB: usize = 12;
thread_local! {
    /// the bytes of rims kept now, over all shapes
    static SKINS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// the wallpaper copy's px to a logical px
const BK: f32 = 1.0;

/// the curves that join a bar to the screen's edge, each end (px of the shape): how big, how far down
/// the shape that edge is, and whether the shape hangs from it (else it stands on it). `w` counts them
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ears { pub e: f32, pub edge: f32, pub up: bool }

fn make_shape(w: usize, h: usize, r: f32, s: f32, sm: f32, ears: Option<Ears>) -> Shape { make_shape_by(w, h, r, s, sm, ears, true) }
/// `quick`: a straight stretch of an edge worked out once. Along the top or the bottom every pixel
/// of a row is the same there, and down a side every pixel of a column, but for the stroke's light
/// (brighter towards the top). Each was worked out by itself, 10 ms and more for a big card the
/// first time it was drawn: every page of Settings came in with a hitch under Liquid glass.
/// Without it, pixel by pixel as before (the tests hold the two against each other)
fn make_shape_by(w: usize, h: usize, r: f32, s: f32, sm: f32, ears: Option<Ears>, quick: bool) -> Shape {
    let ew = ears.map_or(0.0, |k| k.e);
    let (hx, hy) = ((w as f32 / 2.0 - ew) / s, h as f32 / 2.0 / s);
    // (the outline: continuous corners when they're on, as every box, line and fill of the shell
    // has them. The glass kept plain round ones: a card's outline and its glass parted at each corner)
    let corner_sn = { let bw = w as f32 - 2.0 * ew; let (e, n) = crate::draw::smooth_corner(r.min(bw / 2.0).min(h as f32 / 2.0).max(0.0), bw.min(h as f32) / 2.0, sm); (e / s, n) };
    let r = (r / s).min(hx).min(hy).max(0.0);
    // (a wide bevel, bending hard, a clear prism and a bright rim: with a narrow, gentle one the
    // edges hardly showed it was glass)
    let zr = (hx.min(hy) * 0.8).clamp(8.0, 34.0);
    let m = hx.min(hy);
    let round_at = |d: f32| (r + GROW * d).min(m - d).max(0.0);
    let lean = |u: f32, v: f32| lean(u, v, r, m);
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
    // (a side's column: its pixel, and the lights its `add` is made of)
    #[derive(Clone, Copy)]
    struct Col { bev: Bev, spec: f32, st: f32, glow: f32, env: f32 }
    let quick = quick && ears.is_none();
    let mut cols: Vec<Option<Col>> = if quick { vec![None; w] } else { Vec::new() };
    // (where the outline's corner begins, from the middle: box_sdf's own measure)
    let ec = if corner_sn.1 > 2.05 { corner_sn.0 } else { r };
    for yy in 0..h {
        let py = (yy as f32 + 0.5 - h as f32 / 2.0) / s;
        let mut row_same: Option<Bev> = None;
        // the flat span, where the surface is level: inside the bevel's box by `zr` (a rounded box too)
        let (mut xa, mut xb) = (0usize, 0usize);
        if py.abs() < hy - zr - 0.5 {
            let ri = round_at(zr);
            let dy = py.abs() - (hy - zr - ri);
            let xh = if dy > 0.0 { if dy < ri { (hx - zr - ri) + (ri * ri - dy * dy).sqrt() } else { -1.0 } } else { hx - zr };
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
            let (mut for_row, mut for_col) = (false, false);
            if quick {
                let (u, v) = (hx - px.abs(), hy - py.abs());
                let (qx, qy) = (px.abs() - (hx - ec), py.abs() - (hy - ec));
                let (uf, vf) = (u.max(0.0), v.max(0.0));
                if u > v && qx <= qy.min(0.0) && u >= vf + round_at(vf) {
                    // (the top's or the bottom's straight stretch: nothing here asks where along it)
                    if let Some(b) = row_same {
                        bev.push(b);
                        if xs == usize::MAX { xs = xx; }
                        xe = xx + 1;
                        xx += 1;
                        continue;
                    }
                    for_row = true;
                } else if u <= v && qy <= qx.min(0.0) && v >= uf + round_at(uf) {
                    // (a side's straight stretch: the same down it, but the stroke brighter towards the top)
                    if let Some(c) = cols[xx] {
                        let top_bias = 0.5 + 0.5 * (-py / hy).clamp(-1.0, 1.0);
                        let stroke = c.st * (0.4 + 0.6 * top_bias) * 0.5;
                        let add = ((c.spec + stroke + c.glow + c.env) * 255.0).clamp(0.0, 255.0) as u8;
                        bev.push(Bev { add, ..c.bev });
                        if xs == usize::MAX { xs = xx; }
                        xe = xx + 1;
                        xx += 1;
                        continue;
                    }
                    for_col = true;
                }
            }
            // (beside the screen's edge the side isn't straight: it's the ear's curve, so its light and
            // its bend run along that and out to the edge. The body had its own straight side there: a
            // bright line down through where each ear joins it, and no light on the ears at all)
            let ear = ears.and_then(|k| {
                let (e, t) = (k.e / s, (if k.up { yy as f32 + 0.5 - k.edge } else { k.edge - yy as f32 - 0.5 }) / s);
                (e > 0.0 && t < e).then(|| {
                    let (dx, dt) = (hx + e - px.abs(), e - t.max(0.0));
                    let far = (dx * dx + dt * dt).sqrt().max(0.001);
                    (if dx > 0.0 { far - e } else { -e }, dx / far, if k.up { dt / far } else { -dt / far })
                })
            });
            let v = hy - py.abs();
            let sdf = match ear { Some((u, ..)) => (-u).max(-v), None => crate::draw::box_sdf(px, py, 0.0, 0.0, hx, hy, r, false, corner_sn) };
            let cover = (0.5 - sdf * s).clamp(0.0, 1.0);
            if cover <= 0.0 { xx += 1; continue; }
            let (d, nx, ny) = lean(ear.map_or(hx - px.abs(), |e| e.0), v);
            let (nx, ny) = match ear { Some((_, ax, ay)) => (nx * ax * px.signum(), nx * ay + ny * py.signum()), None => (nx * px.signum(), ny * py.signum()) };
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
            let made = Bev { cover: (cover * 255.0) as u8, mix, add, fres: (fres * 0.2 * 255.0).clamp(0.0, 255.0) as u8,
                dx: (ofx * BK * 16.0).clamp(-32000.0, 32000.0) as i16, dy: (ofy * BK * 16.0).clamp(-32000.0, 32000.0) as i16, cx: cxy.0, cy: cxy.1 };
            bev.push(made);
            if for_row { row_same = Some(made); }
            if for_col { cols[xx] = Some(Col { bev: made, spec, st, glow, env }); }
            if xs == usize::MAX { xs = xx; }
            xe = xx + 1;
            xx += 1;
        }
        if xs == usize::MAX { rows.push(Row { xs: 0, xa: 0, xb: 0, xe: 0, at }); continue; }
        // (no flat span: all of it counts as the bevel before it)
        if xb <= xa { xa = xe; xb = xe; }
        rows.push(Row { xs: xs.min(xa) as u16, xa: xa as u16, xb: xb as u16, xe: xe.max(xb) as u16, at });
    }
    // (grown as it was filled: up to twice what it holds)
    bev.shrink_to_fit();
    let whole = whole_rows(&rows, &bev);
    Shape { w, h, rows, bev, fxs: 1.0, fys: 1.0, add_flat, whole, skins: Default::default(), runs: Default::default() }
}

fn shape_for(w: usize, h: usize, r: f32, s: f32, ears: Option<Ears>) -> std::rc::Rc<Shape> {
    let sm = crate::draw::look().smooth;
    let key = (w as u32, h as u32, r.to_bits(), s.to_bits(), sm.to_bits(), ears.map(|k| (k.e.to_bits(), k.edge.to_bits(), k.up)));
    SHAPES.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(i) = c.iter().position(|e| e.0 == key) { let mut e = c.remove(i); let v = e.1.clone(); e.2 = std::time::Instant::now(); c.push(e); return v; }
        let v = std::rc::Rc::new(make_shape(w, h, r, s, sm, ears));
        // (a few MB of lenses at most)
        while c.len() > 96 || c.iter().map(|e| e.1.bev.len() * 10).sum::<usize>() > 12_000_000 || (c.len() > 8 && SKINS.with(|n| n.get()) > SKINS_MB << 20) { c.remove(0); }
        c.push((key, v.clone(), std::time::Instant::now()));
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
    // (a carried menu's recipe: where each pixel of this pane looks, noted as it's laid)
    let mut tap = TAP.with(|t| t.borrow_mut().take());
    if let Some(t) = tap.as_mut() { if t.w == 0 { t.size(cw, ch); } }
    let tapping = tap.as_ref().is_some_and(|t| t.w == cw && t.h == ch);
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
                if tapping {
                    let t = tap.as_mut().unwrap();
                    let wt = if whole { 255 } else { (opq * 255) >> 8 };
                    let pass = 1.0 - ta as f32 / 256.0;
                    let mut f = fp;
                    // (where it looks in the real copy: not held inside the probe's few pixels)
                    let sy_real = ((oy + (y0 as f32 + sh.h as f32 / 2.0) / s + py * sh.fys) * BK) as i32;
                    for x in xa..xb { t.put((y * cw + x) as usize, (f >> 16) as i32 * 16 + 8, sy_real * 16 + 8, wt, pass, None, sh.add_flat, false); f += step; }
                }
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
                if tapping && a > 0 { tap.as_mut().unwrap().put((y * cw + x) as usize, sx, sy, a, (1.0 - fr as f32 / 256.0) * (1.0 - ta as f32 / 256.0), (bv.mix != 255 && bv.mix != 1).then_some((bv.cx, bv.cy)), bv.add, bv.mix != 255); }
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
    if tap.is_some() { TAP.with(|t| *t.borrow_mut() = tap); }
}

/// the pane (x, y, w, h, corners r: canvas px) as glass bending the wallpaper behind it, as solid
/// as `op`; where it was drawn (at whole px: x, y, w, h), or None when there's no wallpaper to bend
/// here (none ready, or this isn't the surface's own canvas: a picture kept and moved about)
pub fn glass_card(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, op: f32, tint: Option<Color>) -> Option<(f32, f32, f32, f32)> { glass_eared(pm, x, y, w, h, r, op, tint, None) }

/// a piece of the see-through Frame (canvas px): a box with this corner, or the curve between two of
/// its sides, a box with one corner cut out round (realglass::Pane::cut), or a box hanging from what's
/// over it: square along its top, its far corners round
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flat { Box(f32, f32, f32, f32, f32), Cut(f32, f32, f32, f32, u8), Hang(f32, f32, f32, f32, f32) }
impl Flat {
    /// as Bedrock is told of it, on a surface drawn `s` px to a point
    pub fn pane(&self, s: f32, k: f32) -> crate::realglass::Pane {
        let (x, y, w, h, r, cut) = match *self {
            Flat::Box(x, y, w, h, r) => (x, y, w, h, r, 0),
            Flat::Cut(x, y, w, h, c) => (x, y, w, h, 0.0, c),
            Flat::Hang(x, y, w, h, r) => return crate::realglass::Pane { x: x / s, y: (y - 2.0 * r) / s, w: w / s, h: (h + 2.0 * r) / s, r: r / s, k, flat: true, rows: (y / s, (y + h) / s), ..Default::default() },
        };
        crate::realglass::Pane { x: x / s, y: y / s, w: w / s, h: h / s, r: r / s, k, flat: true, cut, ..Default::default() }
    }
}
/// what's behind the see-through Frame under Liquid glass: frosted as the glass is, and no more. Its
/// sides are one piece, each on a surface of its own: a rim and a bend along where they meet would
/// draw it in parts. False: no glass here
pub fn flat(pm: &mut PixmapMut, parts: &[Flat], k: f32) -> bool {
    if !crate::draw::look().liquid || !glass_live() { return false; }
    let (cw, ch) = (pm.width(), pm.height());
    let real = CTX.with(|c| {
        let c = c.borrow();
        let c = c.as_ref()?;
        let re = c.real.as_ref()?;
        let (dx, dy) = (c.ox - re.o0.0, c.oy - re.o0.1);
        re.panes.borrow_mut().extend(parts.iter().map(|p| { let mut q = p.pane(c.s, k); q.x += dx; q.y += dy; if q.rows.1 > q.rows.0 { q.rows = (q.rows.0 + dy, q.rows.1 + dy); } q }));
        Some(())
    });
    if real.is_some() { return true; }
    // (a pane larger than the canvas: its edge, where it bends, is outside)
    let Some(mut tmp) = tiny_skia::Pixmap::new(cw, ch) else { return false };
    let more = CTX.with(|c| c.borrow().as_ref().map_or(1.0, |c| c.s)) * 40.0;
    if glass_card(&mut tmp.as_mut(), -more, -more, cw as f32 + 2.0 * more, ch as f32 + 2.0 * more, 0.0, 1.0, None).is_none() { return false; }
    let Some(mut mask) = tiny_skia::Pixmap::new(cw, ch) else { return false };
    for p in parts { match *p {
        Flat::Box(x, y, w, h, r) => crate::draw::Painter::pill_plain(&mut mask.as_mut(), x, y, w, h, r, Color::WHITE),
        Flat::Cut(x, y, w, h, c) => crate::island::ear_oval_px(&mut mask.as_mut(), x, y, w, h, c % 2 == 0, c > 2, Color::WHITE),
        Flat::Hang(x, y, w, h, r) => {
            crate::draw::Painter::pill_plain(&mut mask.as_mut(), x, y - 2.0 * r, w, h + 2.0 * r, r, Color::WHITE);
            let top = (y.round().max(0.0) as usize).min(ch as usize) * cw as usize * 4;
            mask.data_mut()[..top].fill(0);
        }
    } }
    let k = (k.clamp(0.0, 1.0) * 255.0) as u32;
    for (q, m) in tmp.data_mut().chunks_exact_mut(4).zip(mask.data().chunks_exact(4)) {
        let a = m[3] as u32 * k / 255;
        if a < 255 { for c in q { *c = (*c as u32 * a / 255) as u8; } }
    }
    pm.draw_pixmap(0, 0, tmp.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    true
}

/// The bar's glass open where a card of its own glass hangs from it (`open`: from and to, px; its
/// edge there at `y1`, `y0` halfway up the bar): no rim and no bend along that stretch. The bar was
/// closed all round, and its bright rim ran on across the top of every notification
pub fn open_rim(pm: &mut PixmapMut, open: &[(f32, f32)], y0: f32, y1: f32) {
    let (cw, ch) = (pm.width() as usize, pm.height() as usize);
    let real = CTX.with(|c| c.borrow().as_ref().is_some_and(|c| c.real.is_some()));
    for &(a, b) in open {
        let (a, b, t, z) = (a.round().max(0.0), b.round().min(cw as f32), y0.min(y1).round().max(0.0), y0.max(y1).round().min(ch as f32));
        if b - a < 2.0 || z - t < 2.0 { continue; }
        let mark = real_mark();
        flat(pm, &[Flat::Box(a, t, b - a, z - t, 0.0)], 1.0);
        if !real { continue; }
        // (over the bar's own pane: Bedrock has the first one said on top)
        CTX.with(|c| if let (Some(m), Some(r)) = (mark, c.borrow().as_ref().and_then(|c| c.real.as_ref())) { r.panes.borrow_mut()[..].rotate_right(1.min(m)); });
        // (Bedrock's: the light on the rim is in this picture: the bar's middle row down to its edge,
        // coming in over a few px at the two ends, where the card's curves are)
        let mid = if y1 >= y0 { t as usize } else { z as usize - 1 };
        let soft = ((b - a) / 4.0).min(14.0);
        let data = pm.data_mut();
        for x in a as usize..b as usize {
            let k = (((x as f32 + 0.5 - a).min(b - x as f32 - 0.5)) / soft).clamp(0.0, 1.0);
            let k = (k * k * (3.0 - 2.0 * k) * 256.0) as i32;
            let m: [i32; 4] = std::array::from_fn(|c| data[(mid * cw + x) * 4 + c] as i32);
            for y in t as usize..z as usize { for c in 0..4 { let i = (y * cw + x) * 4 + c; data[i] = (data[i] as i32 + (((m[c] - data[i] as i32) * k) >> 8)) as u8; } }
        }
    }
}

/// the same with curves joining it to the screen's edge (the island bar), one lens with them
#[allow(clippy::too_many_arguments)]
pub fn glass_eared(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, op: f32, tint: Option<Color>, ears: Option<Ears>) -> Option<(f32, f32, f32, f32)> {
    let (cw, ch) = (pm.width(), pm.height());
    let (bd, ox, oy, s) = CTX.with(|c| {
        let c = c.borrow();
        let c = c.as_ref()?;
        match c.canvas.get() { None => c.canvas.set(Some((cw, ch))), Some(k) if k != (cw, ch) => return None, _ => {} }
        Some((c.bd.clone(), c.ox, c.oy, c.s))
    })?;
    let (x0, y0, wi, hi) = (x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    if wi < 4 || hi < 4 || wi > 16000 || hi > 16000 { return None; }
    let bw = wi as f32 - 2.0 * ears.map_or(0.0, |k| k.e);
    if bw < 4.0 { return None; }
    let r = crate::draw::corner_now(r, bw, hi as f32).min(bw / 2.0).min(hi as f32 / 2.0).max(0.0);
    let sh = shape_for(wi as usize, hi as usize, r, s, ears);
    let done = Some((x0 as f32, y0 as f32, wi as f32, hi as f32));
    if ears.is_none() { note_own(ox + x0 as f32 / s, oy + y0 as f32 / s, wi as f32 / s, hi as f32 / s, r / s); }
    let (cw, ch) = (cw as i32, ch as i32);
    // (the card's colour over the glass, with it: its bytes as the canvas has them)
    let tn = tint.map_or(([0i32; 3], 0i32), |t| ([(t.red() * 255.0) as i32, (t.green() * 255.0) as i32, (t.blue() * 255.0) as i32], (t.alpha() * 256.0) as i32));
    let tkey = ((tn.0[0] as u32) << 24) | ((tn.0[1] as u32) << 16) | ((tn.0[2] as u32) << 8) | (tn.1.min(255) as u32);
    // (kept whole once it's asked for twice in the same place; a see-through one too, as much as it
    // shows (in 255ths), over nothing. Only the solid ones were kept: most cards on a page are a
    // little see-through, and each was worked out again for every frame drawn, 17 of Settings'
    // 18 ms a frame; with the pointer on the move and a 240 Hz screen, more than a whole core)
    let opk = (op.clamp(0.0, 1.0) * 255.0).round() as u8;
    if opk == 0 { return done; }
    let op = opk as f32 / 255.0;
    // (Bedrock's glass: painted see-through, and Bedrock told where it is)
    let real = CTX.with(|c| {
        let c = c.borrow();
        let Some(re) = c.as_ref().and_then(|c| c.real.as_ref()) else { return false };
        let ew = ears.map_or(0.0, |k| k.e);
        let (e, n) = crate::draw::smooth_corner(r, bw.min(hi as f32) / 2.0, crate::draw::look().smooth);
        re.panes.borrow_mut().push(crate::realglass::Pane {
            x: (ox - re.o0.0) + (x0 as f32 + ew) / s, y: (oy - re.o0.1) + y0 as f32 / s, w: bw / s, h: hi as f32 / s,
            r: r / s, k: op, rows: (0.0, 0.0), flat: false,
            corner: if n > 2.05 { (e / s, n) } else { (0.0, 0.0) },
            ears: ears.map_or((0.0, 0.0, false), |k| (k.e / s, (oy - re.o0.1) + (y0 as f32 + k.edge) / s, k.up)),
            cut: 0,
        });
        true
    });
    if real { lay_real(pm.data_mut(), cw, ch, x0, y0, &sh, op, tn); return done; }
    let key: FinalKey = (std::rc::Rc::as_ptr(&sh) as usize, (ox * s).round() as i32 + x0, (oy * s).round() as i32 + y0, Arc::as_ptr(&bd) as usize, tkey, opk);
    // (a carried menu's recipe being worked out: every pane laid straight on the canvas, so where
    // each of its pixels looks is seen)
    let tapped = PROBE.with(|p| p.borrow().is_some());
    if tapped { lay(pm.data_mut(), cw, ch, x0, y0, &sh, &bd, ox, oy, s, op, true, tn); return done; }
    let kept = FINALS.with(|f| { let mut f = f.borrow_mut(); f.iter().position(|e| e.0 == key).map(|i| { let mut e = f.remove(i); let v = e.2.clone(); e.3 = std::time::Instant::now(); f.push(e); v }) });
    let pix = match kept {
        Some(v) => v,
        None => {
            let again = SEEN.with(|q| { let mut q = q.borrow_mut(); if q.contains(&key) { true } else { if q.len() >= 256 { q.pop_front(); } q.push_back(key); false } });
            if !again { lay(pm.data_mut(), cw, ch, x0, y0, &sh, &bd, ox, oy, s, op, true, tn); return done; }
            let mut v = vec![0u8; sh.w * sh.h * 4];
            lay(&mut v, sh.w as i32, sh.h as i32, 0, 0, &sh, &bd, ox + x0 as f32 / s, oy + y0 as f32 / s, s, op, false, tn);
            let v = std::rc::Rc::new(v);
            FINALS.with(|f| {
                let mut f = f.borrow_mut();
                while !f.is_empty() && f.iter().map(|e| e.2.len()).sum::<usize>() + v.len() > 12_000_000 { f.remove(0); }
                f.push((key, sh.clone(), v.clone(), std::time::Instant::now()));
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
        // (the flat span: solid, copied; see-through, laid over like the bevel)
        let flat = if opk == 255 { if lb > la { dst[la..lb].copy_from_slice(&src[la..lb]); } None } else { Some((la, lb)) };
        for (range_a, range_b) in [(0, la), (lb, dst.len())].into_iter().chain(flat) {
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
pub enum ScanMode { Live, Plain, White, Accent, Black }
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
/// how what's being drawn is drawn (Live, or one of a kept menu's pictures: ScanKeep::build)
pub fn scan_mode_now() -> ScanMode { SCAN_MODE.with(|c| c.get()) }
/// a panel whose background moves (kept menus: one each)
pub fn scan_rect(x: f32, y: f32, w: f32, h: f32, s: f32) { SCAN_RECTS.with(|r| r.borrow_mut().push([x, y, w, h, s])); }
/// the moving things' clock (ms): still while a menu is drawn whole and compared (scan_clock)
pub fn scan_now_ms() -> u64 { SCAN_AT.with(|c| c.get()).unwrap_or_else(crate::draw::clock_ms) }
#[cfg(test)]
pub fn scan_at_for_tests(ms: Option<u64>) { SCAN_AT.with(|c| c.set(ms)); }
#[cfg(test)]
pub struct ScanModeGuard(#[allow(dead_code)] ScanModeWas);
#[cfg(test)]
pub fn scan_mode_for_tests(m: ScanMode) -> ScanModeGuard { ScanModeGuard(scan_mode(m)) }
/// something on a kept menu moves by itself (Cyberpunk's lines, Aqua Aero's sea): the quick menu,
/// the launcher and Settings are kept for it and made from what's kept each frame
pub fn kept_live() -> bool { scan_live() || crate::aqua::keeps() || glow_held() }

/// a menu is being carried (Super + drag): its lava and its waves go on from what's kept of it.
/// They stood still in the hand: the menu isn't drawn while it's carried, or it follows in jerks
static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn glow_hold(on: bool) { HELD.store(on, AtOrd::Relaxed); }
pub fn glow_held() -> bool { HELD.load(AtOrd::Relaxed) && (lava_on() || waves_on() || snow_on()) && crate::draw::animations_on() && !crate::draw::look().liquid }

/// what's kept of a carried menu's background: its panel without the glow, and which glow goes on it
/// (the waves' strength, 0: none; in Settings they stand still, `wt`)
struct GlowKeep { snow: Option<[f32; 5]>, rect: [f32; 4], accent: Color, waves: f32, wt: bool, bg: Vec<u8>, bx: (usize, usize, usize, usize), tmp: Vec<u8> }
thread_local! {
    static GLOW: RefCell<Option<GlowKeep>> = const { RefCell::new(None) };
    /// the panel snow was falling through (told of just before the glow, on the same panel)
    static GLOW_SNOW: std::cell::Cell<Option<[f32; 5]>> = const { std::cell::Cell::new(None) };
}

/// the glow asked for while a carried menu is being kept: its panel told of instead (Plain), or all
/// white, all black (how much of it shows through what's on it). false: draw it as ever
fn glow_kept(pm: &mut PixmapMut, r: [f32; 4], accent: Color, waves: Option<(f32, bool)>) -> bool {
    let mode = scan_mode_now();
    if mode == ScanMode::Live || !glow_held() { return false; }
    if let Some((k, moves)) = waves { if mode == ScanMode::Plain && waves_on() { GLOW.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.waves = k; g.wt = moves; }); } return true; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = ((r[0].floor() as i32).clamp(0, cw), (r[1].floor() as i32).clamp(0, ch));
    let (x1, y1) = (((r[0] + r[2]).ceil() as i32).clamp(x0, cw), ((r[1] + r[3]).ceil() as i32).clamp(y0, ch));
    scan_rect(r[0], r[1], r[2], r[3], 1.0);
    let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let data = pm.data_mut();
    let row = |py: usize| ((py + y0 as usize) * cw as usize + x0 as usize) * 4;
    if mode == ScanMode::Plain {
        let mut bg = Vec::with_capacity(bw * bh * 4);
        for py in 0..bh { bg.extend_from_slice(&data[row(py)..row(py) + bw * 4]); }
        GLOW.with(|g| *g.borrow_mut() = Some(GlowKeep { snow: GLOW_SNOW.with(|c| c.take()), rect: r, accent, waves: 0.0, wt: false, bg, bx: (x0 as usize, y0 as usize, bw, bh), tmp: Vec::new() }));
        return true;
    }
    for py in 0..bh { for px in data[row(py)..row(py) + bw * 4].chunks_exact_mut(4) { let v = if mode == ScanMode::White { px[3] } else { 0 }; px[..3].fill(v); } }
    true
}

impl GlowKeep {
    /// the glow as it is at `t` on the panel, and through what's on it by as much as each pixel lets
    fn lay(&mut self, canvas: &mut [u8], white: &[u8], black: &[u8], cw: usize, t: f32) {
        let (x0, y0, bw, bh) = self.bx;
        if bw == 0 || bh == 0 { return; }
        let mut tmp = std::mem::take(&mut self.tmp);
        tmp.clear();
        tmp.extend_from_slice(&self.bg);
        if let Some(mut pm) = PixmapMut::from_bytes(&mut tmp, bw as u32, bh as u32) {
            let [x, y, w, h] = [self.rect[0] - x0 as f32, self.rect[1] - y0 as f32, self.rect[2], self.rect[3]];
            let (accent, k) = (self.accent, self.waves);
            if let Some([sx, sy, w, h, s]) = self.snow { snow_fall(&mut pm, sx - x0 as f32, sy - y0 as f32, w, h, s); }
            if lava_on() { in_bands(&mut pm, |pm, b| lava_whole(pm, x, y - b, w, h, accent, t)); }
            if k > 0.0 && w >= 200.0 && h >= 120.0 { let t = if self.wt { t } else { 0.0 }; in_bands(&mut pm, |pm, b| waves_whole(pm, x, y - b, w, h, accent, t, k)); }
        }
        let row = cw * 4;
        let (bg, new) = (&self.bg, &tmp);
        let lay = |first: usize, part: &mut [u8]| for (n, line) in part.chunks_exact_mut(row).enumerate() {
            let py = first + n;
            let (b, i) = (py * bw * 4, ((py + y0) * cw + x0) * 4);
            let (bg, new) = (&bg[b..b + bw * 4], &new[b..b + bw * 4]);
            if bg == new { continue; }
            let (wh, bl) = (&white[i..i + bw * 4], &black[i..i + bw * 4]);
            for (((d, g), v), (w, k)) in line[x0 * 4..(x0 + bw) * 4].chunks_exact_mut(4).zip(bg.chunks_exact(4)).zip(new.chunks_exact(4)).zip(wh.chunks_exact(4).zip(bl.chunks_exact(4))) {
                let pa = g[3] as i32;
                if pa == 0 { continue; }
                for c in 0..3 {
                    let by = (v[c] as i32 - g[c] as i32) * (w[c] as i32 - k[c] as i32);
                    d[c] = (d[c] as i32 + (by + by.signum() * pa / 2) / pa).clamp(0, d[3] as i32) as u8;
                }
            }
        };
        let part = &mut canvas[y0 * row..(y0 + bh) * row];
        let each = bh.div_ceil(if bw * bh < 120_000 { 1 } else { 4 });
        std::thread::scope(|sc| for (n, p) in part.chunks_mut(each * row).enumerate() { let lay = &lay; sc.spawn(move || lay(n * each, p)); });
        self.tmp = tmp;
    }
}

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
    // (carried with its lava on: that goes on, the lines wait)
    if mode != ScanMode::Live && glow_held() { return; }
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
    /// Aqua Aero's sea, laid on each frame instead of the lines (`accent` holds the black picture)
    sea: Option<crate::aqua::Keep>,
    /// a carried menu's lava and waves, laid on instead (`accent`: the black picture)
    glow: Option<GlowKeep>,
    /// when the last frame was made (the sea goes at Frutiger Aero's Ambient smoothness)
    pub painted: Option<std::time::Instant>,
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

/// Cyberpunk's lines at rest while this lives (between two of the bar's ways down): for a menu
/// that's only drawn when something on it changes. Its bar stood wherever it was then, and jumped
/// at the next change: as the pointer went from one row to another (#92)
pub fn scan_rest() -> ScanClock {
    ScanClock(crate::draw::look().chamfer && SCAN_AT.with(|c| if c.get().is_none() { c.set(Some(5000)); true } else { false }))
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
        let glow = glow_held();
        let aqua = crate::aqua::keeps() && !glow;
        let _ = crate::aqua::take_kept();
        self.glow = None;
        GLOW.with(|g| *g.borrow_mut() = None);
        for (mode, keep) in [(ScanMode::Plain, &mut self.plain), (ScanMode::White, &mut self.white), (if aqua || glow { ScanMode::Black } else { ScanMode::Accent }, &mut self.accent)] {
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
        self.sea = if aqua { crate::aqua::take_kept() } else { None };
        if aqua && self.sea.is_none() { paint(canvas); return false; }
        if glow { self.glow = GLOW.with(|g| g.borrow_mut().take()); if self.glow.is_none() { paint(canvas); return false; } }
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
        self.painted = Some(std::time::Instant::now());
        if let Some(g) = &mut self.glow {
            canvas.copy_from_slice(&self.plain);
            g.lay(canvas, &self.white, &self.accent, self.w, crate::draw::clock_s());
            return Some((0, rows));
        }
        if let Some(sea) = &self.sea {
            // (Aqua Aero: the picture without the sea, the sea laid on through what's over it)
            canvas.copy_from_slice(&self.plain);
            let band = crate::aqua::lay_kept(sea, canvas, &self.white, &self.accent, self.w);
            let was = self.shown.replace(band);
            return Some(match was { None => (0, rows), Some(b) if b.1 > b.0 && band.1 > band.0 => (b.0.min(band.0), b.1.max(band.1)), Some(b) if b.1 > b.0 => b, _ => band });
        }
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

/// Cyberpunk's HUD marks on a panel: a tab along its top edge with a barcode after it, a thick
/// stretch of its left edge, a line off its cut corner, and at its foot three squares, or hazard
/// stripes in the game's yellow. All of it on the edge itself, clear of what's on the panel
fn cyber_marks(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color) {
    use crate::faces::{alpha, stroke};
    use crate::wcyber::Scheme;
    let (lw, lh) = (w / s, h / s);
    if lw <= 120.0 { return; }
    let (sc, hot) = (crate::wcyber::scheme(), crate::wcyber::shout());
    let cut = (w.min(h) * 0.24).clamp(4.0 * s, 18.0 * s);
    let shape = cyber_shape;
    let big = lh > 60.0;
    let (t, tab) = (if big { 4.0 } else { 2.0 } * s, (w * 0.16).clamp(38.0 * s, 120.0 * s));
    shape(pm, &[(x, y), (x + tab + t, y), (x + tab, y + t), (x, y + t)], accent);
    if !big { return; }
    // (the barcode: the same bars every time)
    let (mut bx, mut r) = (x + tab + 10.0 * s, 0x2077_u32);
    while bx < x + tab + 52.0 * s && bx < x + w - 20.0 * s {
        r ^= r << 13; r ^= r >> 17; r ^= r << 5;
        let bw = (1 + r % 3) as f32 * s;
        crate::draw::Painter::pill_plain(pm, bx, y + s, bw, 3.0 * s, 0.0, alpha(accent, 0.6));
        bx += bw + (1 + (r >> 8) % 3) as f32 * s;
    }
    crate::draw::Painter::pill_plain(pm, x, y + h * 0.3, 2.5 * s, (h * 0.18).min(90.0 * s), 0.0, accent);
    let g = 4.0 * s;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + w - s, y + h - cut + 2.0 * g); pb.line_to(x + w - cut + 2.0 * g, y + h - s);
    if cut > 2.5 * g && let Some(q) = pb.finish() { stroke(pm, &q, hot, 2.0 * s); }
    if sc == Scheme::Yellow {
        let (sh, step) = (4.0 * s, 7.0 * s);
        let mut q = x;
        while q + sh + step * 0.5 < x + w * 0.24 { shape(pm, &[(q, y + h), (q + step * 0.5, y + h), (q + step * 0.5 + sh, y + h - sh), (q + sh, y + h - sh)], accent); q += step; }
    } else { for i in 0..3 { crate::draw::Painter::pill_plain(pm, x + w - cut - (12.0 + i as f32 * 6.0) * s, y + h - 4.0 * s, 3.0 * s, 3.0 * s, 0.0, alpha(accent, 1.0 - i as f32 * 0.3)); } }
}

/// a filled shape, straight from corner to corner
fn cyber_shape(pm: &mut PixmapMut, pts: &[(f32, f32)], col: Color) {
    let mut pb = tiny_skia::PathBuilder::new();
    for (i, q) in pts.iter().enumerate() { if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    pb.close();
    if let Some(q) = pb.finish() { crate::faces::fill(pm, &q, col); }
}
/// Cyberpunk's marks on a card in a menu: its top left corner bracketed, a short line by its cut
pub fn cyber_card(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color) {
    if w < 60.0 * s || h < 40.0 * s { return; }
    let (t, l) = (2.0 * s, (w.min(h) * 0.16).clamp(10.0 * s, 26.0 * s));
    for r in [[x, y, l, t], [x, y, t, l], [x + w - l, y, l, t]] { crate::draw::Painter::pill_plain(pm, r[0], r[1], r[2], r[3], 0.0, accent); }
    let hot = crate::wcyber::shout();
    crate::draw::Painter::pill_plain(pm, x, y + h - t, l * 1.6, t, 0.0, hot);
}
/// a tag with a slanted end, for a name printed on it
pub fn cyber_tag(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, col: Color) {
    cyber_shape(pm, &[(x, y), (x + w, y), (x + w + h * 0.5, y + h * 0.5), (x + w, y + h), (x, y + h)], col);
}
/// slanted cuts through a level's fill: blocks, as the game's bars
pub fn cyber_cuts(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, col: Color) {
    let (lean, step) = (h * 0.3, 12.0 * s);
    let mut q = x;
    while q + lean + 2.0 * s < x + w { cyber_shape(pm, &[(q + lean, y), (q + lean + 2.0 * s, y), (q + 2.0 * s, y + h), (q, y + h)], col); q += step; }
}

// ── Christmas ───────────────────────────────────────────────────────────────────────────────

fn xmas() -> serde_json::Value { crate::settings::current()["theme"]["christmas"].clone() }
/// snow on panels and falling in menus (Settings → Style & colours → Snow; the Christmas style)
pub fn snow_on() -> bool { crate::draw::look().festive && xmas()["snow"].as_bool() != Some(false) }
/// something moving in the menus' background (Christmas's snow, Aqua Aero's fish and water
/// light): menus are drawn again for it, the small ones too
pub fn menu_weather() -> bool { snow_on() || crate::aqua::moving() }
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
    if scan_mode_now() != ScanMode::Live && glow_held() { GLOW_SNOW.with(|c| c.set(Some([x, y, w, h, s]))); return; }
    snow_fall(pm, x, y, w, h, s);
}
/// the snow falling through a menu
fn snow_fall(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let lw = w / s;
    let data = pm.data_mut();
    let mut put = |px: i32, py: i32, a: f32| {
        if px < 0 || py < 0 || px >= cw || py >= ch || a <= 0.0 { return; }
        let i = ((py * cw + px) * 4) as usize;
        let pa = data[i + 3] as f32;
        if pa < 1.0 { return; }
        for (k, t) in [255.0f32, 252.0, 250.0].into_iter().enumerate() { data[i + k] = (data[i + k] as f32 + (t * pa / 255.0 - data[i + k] as f32) * a).round().clamp(0.0, pa) as u8; }
    };
    // snow falling, on menus: flakes drifting down and swaying a little
    // (No animations: the flakes stay where they are)
    let moves = crate::draw::animations_on();
    if crate::draw::in_menu() && (moves || crate::settings::still_drawn()) {
        let t = if moves { crate::draw::clock_s() } else { 20.0 };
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
                    put(px, py, a);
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

#[cfg(test)]
mod glass_contrast_test {
    use super::*;

    fn wall(kind: u8, w: usize, h: usize) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w {
            let i = (y * w + x) * 4;
            let v: [u8; 3] = match kind {
                0 => [255, 255, 255],
                1 => [0, 0, 0],
                2 => { let t = x as f32 / w as f32 * 6.0; let f = |o: f32| ((((t + o) % 6.0) - 3.0).abs() - 1.0).clamp(0.0, 1.0); [(f(4.0) * 255.0) as u8, (f(2.0) * 255.0) as u8, (f(0.0) * 255.0) as u8] }
                3 => { let hsh = |a: usize| ((a.wrapping_mul(2654435761) >> 13) & 255) as u8; [hsh(x / 7 + y / 9 * 997), hsh(x / 5 * 31 + y / 11), hsh(x / 13 + y / 3 * 7)] }
                _ => { if (x / 120) % 2 == 0 { [255, 255, 255] } else { [10, 10, 10] } }
            };
            px[i..i + 3].copy_from_slice(&v); px[i + 3] = 255;
        } }
        px
    }

    /// the worst contrast between the text and any pixel of the backdrop
    fn worst(m: &Material, kind: u8) -> f32 {
        let (w, h) = (240, 140);
        let mut px = wall(kind, w, h);
        adapt(&mut px, w, h, m);
        let ty = m.text_y as f32 / 1000.0;
        px.chunks_exact(4).map(|p| contrast(ty, rel_lum(p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0))).fold(f32::MAX, f32::min)
    }

    #[test]
    fn glass_keeps_text_legible_over_any_wallpaper() {
        // (Monolith's dark look: secondary text #c8c4d0; light look: #45464f)
        let dark_y = rel_lum(200.0 / 255.0, 196.0 / 255.0, 208.0 / 255.0);
        let light_y = rel_lum(69.0 / 255.0, 70.0 / 255.0, 79.0 / 255.0);
        for (dark, ty) in [(true, dark_y), (false, light_y)] {
            for (ratio, want) in [(45u32, 4.5f32), (70, 7.0)] {
                let m = Material { dark, blur: 5, text_y: (ty * 1000.0).round() as u32, ratio, tint: 18, clear: false };
                for kind in 0..5u8 {
                    let c = worst(&m, kind);
                    assert!(c >= want - 0.05, "dark {dark} ratio {ratio} wall {kind}: worst contrast {c:.2} < {want}");
                }
            }
        }
    }

    /// clear glass (the default): the wallpaper as it is, only tinted: no blur at Glass frost 0,
    /// and white stays bright (the tinted material made it a mid grey)
    #[test]
    fn clear_glass_keeps_the_wallpaper() {
        let (w, h) = (64usize, 64usize);
        // (white and black stripes, 1 px wide: any blur would grey them)
        let mut px: Vec<u8> = (0..w * h).flat_map(|i| { let v = if (i % w) % 2 == 0 { 255u8 } else { 0 }; [v, v, v, 255] }).collect();
        let m = Material { dark: true, blur: 0, text_y: 0, ratio: 0, tint: 34, clear: true };
        adapt(&mut px, w, h, &m);
        let (a, b) = (px[(10 * w + 10) * 4 + 1], px[(10 * w + 11) * 4 + 1]);
        assert!(a > 160, "white through clear dark glass came out {a}");
        assert!(b < 12, "black through clear dark glass came out {b}");
    }

    #[test]
    fn dark_wallpapers_are_left_almost_alone() {
        // (a dark wallpaper under a dark theme's glass: the glass doesn't flatten it)
        let m = Material { dark: true, blur: 5, text_y: 550, ratio: 45, tint: 18, clear: false };
        let (w, h) = (64, 32);
        let mut px = vec![0u8; w * h * 4];
        for (i, p) in px.chunks_exact_mut(4).enumerate() { let v = ((i % w) as f32 / w as f32 * 60.0) as u8; p[0] = v; p[1] = v; p[2] = v; p[3] = 255; }
        let before: Vec<u8> = px.clone();
        adapt(&mut px, w, h, &m);
        let diff = px.chunks_exact(4).zip(before.chunks_exact(4)).map(|(a, b)| (a[1] as i32 - b[1] as i32).abs()).max().unwrap_or(0);
        assert!(diff <= 22, "a dark wallpaper changed by {diff}");
    }
}

#[cfg(test)]
mod carry_test {
    use super::*;

    /// a small menu of glass at `origin`: its pane, a see-through tinted card on it, the light on
    /// both, and things drawn on top (one solid, one see-through)
    fn scene(real: &Arc<Backdrop>, origin: (i32, i32)) -> Vec<u8> {
        let (w, h) = (300u32, 200u32);
        let bd = PROBE.with(|p| p.borrow().as_ref().map(|p| p.0.clone())).unwrap_or(real.clone());
        CTX.with(|c| *c.borrow_mut() = Some(Ctx { bd, ox: origin.0 as f32, oy: origin.1 as f32, s: 1.0, canvas: std::cell::Cell::new(None), real: None }));
        let mut data = vec![0u8; (w * h * 4) as usize];
        {
            let mut pm = PixmapMut::from_bytes(&mut data, w, h).unwrap();
            glass_card(&mut pm, 0.0, 0.0, 300.0, 200.0, 24.0, 1.0, None).unwrap();
            glass(&mut pm, 0.0, 0.0, 300.0, 200.0, 24.0, 0.5);
            glass_card(&mut pm, 20.0, 30.0, 200.0, 60.0, 14.0, 0.7, Some(Color::from_rgba8(40, 60, 200, 60))).unwrap();
            glass(&mut pm, 20.0, 30.0, 200.0, 60.0, 14.0, 0.5);
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(Color::from_rgba8(250, 250, 250, 255));
            pm.fill_rect(tiny_skia::Rect::from_xywh(40.0, 50.0, 90.0, 12.0).unwrap(), &paint, tiny_skia::Transform::identity(), None);
            paint.set_color(Color::from_rgba8(20, 200, 90, 120));
            pm.fill_rect(tiny_skia::Rect::from_xywh(10.0, 120.0, 250.0, 50.0).unwrap(), &paint, tiny_skia::Transform::identity(), None);
        }
        CTX.with(|c| *c.borrow_mut() = None);
        data
    }

    /// a carried menu's picture from its recipe is the picture drawn there outright, wherever
    /// it's carried: over a busy wallpaper, the worst pixel within a few levels
    #[test]
    fn a_recipe_frame_is_the_menu_drawn_there() {
        let (bw, bh) = (640usize, 480usize);
        let mut px = vec![0u8; bw * bh * 3];
        let mut seed = 12345u32;
        for y in 0..bh { for x in 0..bw {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = (y * bw + x) * 3;
            // (as a photograph goes: shapes a few dozen px across, fine grain on top)
            let (fx, fy) = (x as f32, y as f32);
            let n = (seed >> 29) as f32;
            px[i] = (127.0 + 90.0 * (fx / 23.0).sin() * (fy / 31.0).cos() + n) as u8;
            px[i + 1] = (120.0 + 100.0 * ((fx + fy) / 41.0).sin() + n) as u8;
            px[i + 2] = (110.0 + 80.0 * (fx / 17.0 - fy / 29.0).cos() + n) as u8;
        } }
        let real = Arc::new(Backdrop { w: bw, h: bh, px });
        let name = "carry-test-screen";
        BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert(name.into(), Kept { path: "/none".into(), screen: (bw as u32, bh as u32), dark: true, frost: 0, look: Material { dark: true, blur: 0, text_y: 550, ratio: 45, tint: 18, clear: false }, bd: Some(real.clone()), failed: None, stale: false });
        let o0 = (120, 90);
        carry_probe(1);
        let a = scene(&real, o0);
        assert!(carry_take(&a, 300, 200, true));
        carry_probe(2);
        let b = scene(&real, o0);
        assert!(carry_take(&b, 300, 200, true));
        let rec = carry_end(name, o0, 1.0).expect("a recipe");
        assert!(!carry_capturing());
        for d in [(0, 0), (37, 21), (-15, 40), (200, 150), (-119, -89), (220, 190), (-120, -90)] {
            // (as it's drawn standing still: the second draw in a place is the smooth one)
            let _ = scene(&real, (o0.0 + d.0, o0.1 + d.1));
            let want = scene(&real, (o0.0 + d.0, o0.1 + d.1));
            let mut got = vec![0u8; want.len()];
            rec.frame(&mut got, d);
            let (mut worst, mut sum) = (0i32, 0u64);
            for (g, w) in got.iter().zip(want.iter()) { let e = (*g as i32 - *w as i32).abs(); worst = worst.max(e); sum += e as u64; }
            let mean = sum as f64 / want.len() as f64;
            if std::env::var_os("CARRY_DEBUG").is_some() {
                let mut big = Vec::new();
                for i in 0..(300 * 200) { let e = (0..4).map(|c| (got[i * 4 + c] as i32 - want[i * 4 + c] as i32).abs()).max().unwrap(); if e > 6 { big.push((i % 300, i / 300, e, rec.gain[i].g, rec.gain[i].cap, [want[i * 4], want[i * 4 + 1], want[i * 4 + 2]], [got[i * 4], got[i * 4 + 1], got[i * 4 + 2]])); } }
                eprintln!("moved {d:?}: {} px off by more than 6; some: {:?}", big.len(), big.iter().step_by((big.len() / 12).max(1)).collect::<Vec<_>>());
            }
            assert!(worst <= 8 && mean < 0.3, "moved {d:?}: worst pixel off by {worst}, mean {mean:.3}");
            if std::env::var_os("CARRY_DEBUG").is_some() { eprintln!("moved {d:?}: worst {worst}, mean {mean:.3}"); }
        }
        BACKDROPS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|m| m.remove(name));
    }

    /// how long a frame of a Settings-sized menu takes from its recipe (run with --ignored
    /// --nocapture): as Settings is, a little over a quarter of it bevels read smoothly
    #[test]
    #[ignore]
    fn recipe_frame_time() {
        let (bw, bh) = (1920usize, 1080usize);
        let real = Arc::new(Backdrop { w: bw, h: bh, px: (0..bw * bh * 3).map(|i| (i * 7 % 251) as u8).collect() });
        let (w, h) = (1160usize, 875usize);
        let n = w * h;
        let (mut runs, mut odd, mut row_runs, mut row_odd) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut gain = vec![Gain { g: [180, 180, 180], cap: 255, how: 0 }; n];
        for y in 0..h {
            row_runs.push(runs.len() as u32); row_odd.push(odd.len() as u32);
            // (of every 60 rows, 16 are a card's bevel: half of those a prism)
            if y % 60 < 16 { for x in 0..w { let i = y * w + x; gain[i].how = if y % 60 < 8 { 1 } else { 2 }; gain[i].cap = 230; odd.push((i as u32, [(x as i32 + 300) * 16 + 5, (y as i32 + 100) * 16 + 11], [6, 3])); } }
            else { runs.push(((y * w) as u32, w as u32, 300, y as i32 + 100)); }
        }
        row_runs.push(runs.len() as u32); row_odd.push(odd.len() as u32);
        let rec = Recipe { w, h, base: vec![40; n * 4], gain, runs, odd, row_runs, row_odd, more: Vec::new(), bd: real };
        let mut out = vec![0u8; n * 4];
        for parts in [1usize, 4] {
            let t = std::time::Instant::now();
            for k in 0..100 { rec.frame_by(&mut out, (k % 50, k % 30), parts); }
            eprintln!("recipe frame {}x{} ({}), {} thread(s): {:.2} ms", w, h, rec.stats(), parts, t.elapsed().as_secs_f64() * 1000.0 / 100.0);
        }
        let mut rec = rec;
        let odd = std::mem::take(&mut rec.odd); let ro = std::mem::replace(&mut rec.row_odd, vec![0; h + 1]);
        let t = std::time::Instant::now();
        for k in 0..100 { rec.frame_by(&mut out, (k % 50, k % 30), 1); }
        eprintln!("  runs alone, 1 thread: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 100.0);
        rec.odd = odd; rec.row_odd = ro; rec.runs.clear(); rec.row_runs = vec![0; h + 1];
        let t = std::time::Instant::now();
        for k in 0..100 { rec.frame_by(&mut out, (k % 50, k % 30), 1); }
        eprintln!("  bevels alone, 1 thread: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 100.0);
        rec.odd.clear(); rec.row_odd = vec![0; h + 1];
        let t = std::time::Instant::now();
        for k in 0..100 { rec.frame_by(&mut out, (k % 50, k % 30), 1); }
        eprintln!("  the copy of the base alone: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 100.0);
    }
}

#[cfg(test)]
mod blur_in_tests {
    /// the blur as it was (a copy and a scratch of its own each time): the one in place must give
    /// the very same picture
    fn box_blur_old(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
        let mut a = src.to_vec();
        let mut b = vec![0u8; a.len()];
        for _ in 0..3 {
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
    #[test]
    fn the_blur_in_place_is_the_blur_it_was() {
        let (w, h) = (97, 61);
        let mut x = 7u32;
        let src: Vec<u8> = (0..w * h * 4).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect();
        let mut scratch = Vec::new();
        for r in [1usize, 3, 14] {
            let mut got = src.clone();
            super::box_blur_in(&mut got, &mut scratch, w, h, r);
            assert_eq!(got, box_blur_old(&src, w, h, r), "r = {r}");
        }
    }
}

#[cfg(test)]
mod colour_tests {
    /// a colour typed with a letter of more than one byte is passed over, not cut in the middle
    /// of that letter (six bytes, as a real colour has: the shell and Strata stopped there, #58)
    #[test]
    fn a_colour_with_a_strange_letter_is_passed_over() {
        let l = serde_json::json!({ "colours": "custom", "custom": "#\u{20ac}abc #ff0000, #\u{e9}\u{e9}\u{e9}" });
        let got = super::lava_colours(&l, tiny_skia::Color::from_rgba8(1, 2, 3, 255));
        assert_eq!(got, vec![[0.0, 0.0, 255.0]]);
    }
}

#[cfg(test)]
mod ear_tests {
    /// a whole pane of Bedrock's glass overwrites the pixels its shape says it covers whole,
    /// whatever was there (what's laid under it there is left out: Painter::outlined_hides)
    #[test]
    fn a_whole_real_pane_overwrites_what_it_covers() {
        for &(wi, hi, r) in &[(420i32, 300i32, 26.0f32), (64, 60, 12.0), (900, 90, 40.0), (300, 300, 150.0), (57, 200, 0.0)] {
            let sh = super::shape_for(wi as usize, hi as usize, r, 1.0, None);
            let (cw, ch, x0, y0) = (wi + 40, hi + 30, 17, 11);
            let ground = |k: usize| -> Vec<u8> { (0..(cw * ch * 4) as usize).map(|i| ((i * k) % 251) as u8).collect() };
            let (mut a, mut b) = (ground(7), ground(13));
            super::lay_real(&mut a, cw, ch, x0, y0, &sh, 1.0, ([20, 20, 24], 77));
            super::lay_real(&mut b, cw, ch, x0, y0, &sh, 1.0, ([20, 20, 24], 77));
            assert_eq!(sh.whole.len(), hi as usize);
            let mut n = 0;
            for (yy, &(p0, p1)) in sh.whole.iter().enumerate() {
                for x in p0 as i32..p1 as i32 { let i = (((y0 + yy as i32) * cw + x0 + x) * 4) as usize; assert_eq!(a[i..i + 4], b[i..i + 4], "{wi}x{hi} at {x},{yy}"); n += 1; }
            }
            // (nearly all of it: only its edge lets what's under through, and there the two differ)
            assert!(n as f32 > (wi * hi) as f32 * 0.7, "{wi}x{hi}: {n}");
            assert!(a != b);
        }
    }

    /// the rim copied in from its kept pixels is the rim worked out pixel by pixel: whole or
    /// half faded, any tint, on the canvas or partly off it
    #[test]
    fn the_kept_rim_is_the_rim() {
        for &(wi, hi, r) in &[(420i32, 300i32, 26.0f32), (64, 60, 12.0), (900, 90, 40.0), (300, 300, 150.0), (57, 200, 0.0)] {
            let sh = super::shape_for(wi as usize, hi as usize, r, 1.0, None);
            for &(x0, y0) in &[(17i32, 11i32), (-9, -6), (33, 25)] {
                for &(op, tint) in &[(1.0f32, ([20, 20, 24], 77)), (0.6, ([20, 20, 24], 77)), (1.0, ([250, 180, 90], 200)), (0.999, ([0, 0, 0], 0)), (1.0, ([255, 255, 255], 256))] {
                    let (cw, ch) = (wi + 40, hi + 30);
                    let ground: Vec<u8> = (0..(cw * ch * 4) as usize).map(|i| ((i * 7) % 251) as u8).collect();
                    let (mut a, mut b) = (ground.clone(), ground.clone());
                    super::lay_real_by(&mut a, cw, ch, x0, y0, &sh, op, tint, true);
                    super::lay_real_by(&mut b, cw, ch, x0, y0, &sh, op, tint, false);
                    assert!(a == b, "{wi}x{hi} at {x0},{y0} op {op} tint {tint:?}");
                    assert!(a != ground);
                }
            }
        }
    }

    /// a pane's lens with its straight edges worked out once is the lens worked out pixel by
    /// pixel: big and small, round, continuous and square, at one scale and another
    #[test]
    fn a_quick_shape_is_the_shape() {
        let mut n = 0;
        for &(w, h) in &[(900usize, 520usize), (64, 64), (57, 300), (300, 57), (1200, 90), (11, 9), (420, 421), (130, 700)] {
            for &r in &[0.0f32, 7.0, 18.0, 26.0, 400.0] {
                for &s in &[1.0f32, 1.5] {
                    for &sm in &[0.0f32, 0.49, 1.0] {
                        let (a, b) = (super::make_shape_by(w, h, r * s, s, sm, None, true), super::make_shape_by(w, h, r * s, s, sm, None, false));
                        assert_eq!(a.rows, b.rows, "rows of {w}x{h} r{r} s{s} sm{sm}");
                        assert_eq!(a.bev.len(), b.bev.len(), "{w}x{h} r{r} s{s} sm{sm}");
                        if let Some(i) = (0..a.bev.len()).find(|&i| a.bev[i] != b.bev[i]) { panic!("{w}x{h} r{r} s{s} sm{sm}: pixel {i} of {}: {:?} for {:?}", a.bev.len(), a.bev[i], b.bev[i]); }
                        n += 1;
                    }
                }
            }
        }
        assert!(n > 200);
    }

    /// …and much sooner made: cargo test --release a_big_shape_is_made_quickly -- --nocapture
    #[test]
    fn a_big_shape_is_made_quickly() {
        let t = std::time::Instant::now();
        let a = super::make_shape_by(1600, 900, 26.0, 1.0, 0.49, None, false);
        let slow = t.elapsed();
        let t = std::time::Instant::now();
        let b = super::make_shape_by(1600, 900, 26.0, 1.0, 0.49, None, true);
        let quick = t.elapsed();
        eprintln!("a 1600x900 pane's lens: {slow:?} pixel by pixel, {quick:?} quick ({} bevel pixels)", a.bev.len());
        assert_eq!(a.bev.len(), b.bev.len());
        assert!(quick < slow, "{quick:?} against {slow:?}");
    }

    /// a notification painted on a picture of its own and laid on half as faint, smaller: its
    /// glass with it
    #[test]
    fn a_cards_glass_goes_where_its_picture_is_laid() {
        let p = crate::realglass::Pane { x: 30.0, y: 100.0, w: 200.0, h: 60.0, r: 16.0, k: 1.0, ..Default::default() };
        // (laid where it was painted for, only fainter)
        let same = super::laid(p, (20.0, 90.0), (1.0, 1.0), (20.0, 90.0), 0.5);
        assert_eq!((same.x, same.y, same.w, same.h, same.r, same.k), (30.0, 100.0, 200.0, 60.0, 16.0, 0.5));
        // (grown from half its size somewhere else)
        let small = super::laid(p, (20.0, 90.0), (0.5, 0.5), (300.0, 10.0), 1.0);
        assert_eq!((small.x, small.y, small.w, small.h, small.r, small.k), (305.0, 15.0, 100.0, 30.0, 8.0, 1.0));
    }

    use super::*;
    /// a bar in Liquid glass with its ears: no bright line down where an ear joins it, light on the
    /// ears' own outline, both sides the same shape, at the top of the screen and at the bottom
    #[test]
    fn a_glass_bars_ears_are_one_with_it() {
        let (w, h, e) = (400usize, 60usize, 30.0f32);
        for up in [true, false] {
            let edge = if up { 0.0 } else { h as f32 };
            let sh = make_shape(w, h, 24.0, 1.0, 0.0, Some(Ears { e, edge, up }));
            // (how much of a pixel is glass, and the light on it)
            let at = |x: usize, i: usize| {
                let r = &sh.rows[if up { i } else { h - 1 - i }];
                let (x, xs, xa, xb, xe, at) = (x, r.xs as usize, r.xa as usize, r.xb as usize, r.xe as usize, r.at as usize);
                if x < xs || x >= xe { return (0i32, 0i32); }
                if x >= xa && x < xb { return (255, 0); }
                let b = &sh.bev[at + if x < xa { x - xs } else { xa - xs + x - xb }];
                (b.cover as i32, b.add as i32)
            };
            for i in 2..16 {
                for x in 24..36 {
                    let (a, b) = (at(x, i), at(x + 1, i));
                    if a.0 == 255 && b.0 == 255 && at(x - 3, i).0 == 255 { assert!((a.1 - b.1).abs() <= 16, "{up}: a line at {x},{i}: {a:?} {b:?}"); }
                }
                // (the brightest of the ear: near its own outline, not at the seam)
                let first = (0..w).find(|x| at(*x, i).0 > 0).unwrap();
                let rim = (first..first + 4).map(|x| at(x, i).1).max().unwrap();
                assert!(rim > at(first + 12, i).1, "{up}: no light on the ear's outline in row {i}");
                let want = e - (e * e - (e - i as f32 - 0.5).powi(2)).sqrt();
                assert!((first as f32 - (e - want)).abs() < 2.5, "{up}: row {i} begins at {first}");
            }
            for i in 0..h { for x in 0..w / 2 { assert!((at(x, i).0 - at(w - 1 - x, i).0).abs() <= 2, "{up}: {x},{i} isn't as its other side"); } }
        }
    }
}


#[cfg(test)]
mod light_tests {
    use super::*;

    /// what a closed menu freed goes back after two seconds and after ten; the light made while a
    /// menu was open goes at 75; what was there before, and what's drawn with again after, stays
    #[test]
    fn what_a_menu_left_goes_after_it_closed() {
        LIGHTS.with(|l| l.borrow_mut().clear());
        MENU_GLASS.with(|m| *m.borrow_mut() = None);
        let t0 = std::time::Instant::now();
        let s = std::time::Duration::from_secs;
        let new = || std::rc::Rc::new(light_px(0.0, 0.0, 60.0, 40.0, 8.0, 0.5));
        let keys = || LIGHTS.with(|l| l.borrow().iter().map(|e| e.0 .0).collect::<Vec<_>>());
        let put = |k: u32, at: u64| LIGHTS.with(|l| l.borrow_mut().push(((k, k, k, k, k), new(), t0 + s(at))));
        assert_eq!(glass_menus_at(false, t0), 0);
        put(1, 0);
        assert_eq!(glass_menus_at(true, t0 + s(1)), 0);
        put(2, 2); put(3, 3);
        // (closed at 5: the freed room goes back at two seconds and at ten, once each)
        assert_eq!([5, 6, 7, 8, 14, 15, 16, 60].map(|t| glass_menus_at(false, t0 + s(t))), [0, 0, 1, 0, 0, 1, 0, 0]);
        assert_eq!(keys(), [1, 2, 3]);
        // (the third is drawn with again at 9, by something still on screen)
        LIGHTS.with(|l| l.borrow_mut()[2].2 = t0 + s(9));
        assert_eq!(glass_menus_at(false, t0 + s(79)), 0);
        assert_eq!(glass_menus_at(false, t0 + s(80)), 2);
        assert_eq!(keys(), [1, 3]);
        assert_eq!(glass_menus_at(false, t0 + s(81)), 0);
        // (a menu opened again before the time was over: what the first one made is still a
        // menu's when the second closes)
        assert_eq!(glass_menus_at(true, t0 + s(100)), 0);
        put(4, 101);
        assert_eq!(glass_menus_at(false, t0 + s(102)), 0);
        assert_eq!(glass_menus_at(true, t0 + s(125)), 0);
        put(5, 126);
        assert_eq!(glass_menus_at(false, t0 + s(127)), 0);
        assert_eq!(glass_menus_at(false, t0 + s(129)), 1);
        assert_eq!(glass_menus_at(false, t0 + s(202)), 2);
        assert_eq!(keys(), [1, 3]);
        LIGHTS.with(|l| l.borrow_mut().clear());
    }

    /// what wasn't drawn for a while is let go by the rest, down to what may stay; what was
    /// drawn just now stays whatever its size
    #[test]
    fn the_rest_lets_old_light_go() {
        LIGHTS.with(|l| l.borrow_mut().clear());
        let t0 = std::time::Instant::now();
        let v = std::rc::Rc::new(light_px(0.0, 0.0, 200.0, 120.0, 20.0, 0.5));
        let n = v.len();
        let (s, ten) = (std::time::Duration::from_secs, std::time::Duration::from_secs(10));
        LIGHTS.with(|l| { let mut l = l.borrow_mut(); for (k, at) in [(1, 0), (2, 1), (3, 8)] { l.push(((k, k, k, k, k), v.clone(), t0 + s(at))); } });
        // (12 s on: the first two are old, the third isn't. Room for two: only the oldest goes)
        assert_eq!(lights_rest(t0 + s(12), ten, n * 2), n);
        assert_eq!(LIGHTS.with(|l| l.borrow().iter().map(|e| e.0 .0).collect::<Vec<_>>()), [2, 3]);
        // (room for none: the old one goes, the one drawn 4 s ago stays)
        assert_eq!(lights_rest(t0 + s(12), ten, 0), n);
        assert_eq!(LIGHTS.with(|l| l.borrow().iter().map(|e| e.0 .0).collect::<Vec<_>>()), [3]);
        // (and it too, once it's old)
        assert_eq!(lights_rest(t0 + s(30), ten, 0), n);
        assert_eq!(LIGHTS.with(|l| l.borrow().len()), 0);
        // (within what may stay, nothing goes however old)
        LIGHTS.with(|l| l.borrow_mut().push(((9, 9, 9, 9, 9), v.clone(), t0)));
        assert_eq!(lights_rest(t0 + s(300), ten, n), 0);
        LIGHTS.with(|l| l.borrow_mut().clear());
    }

    /// the light worked out once for each depth of a straight edge is the light of every pixel
    /// worked out by itself
    #[test]
    fn the_light_kept_along_an_edge_is_the_light() {
        for (fx, fy, w, h, r, shine) in [(0.0f32, 0.0f32, 420.0f32, 300.0f32, 26.0f32, 0.55f32), (0.375, 0.625, 333.3, 61.7, 18.0, 0.5), (0.5, 0.0, 64.0, 64.0, 32.0, 1.0), (0.0, 0.875, 900.0, 58.0, 4.0, 0.55), (0.125, 0.125, 57.0, 240.0, 12.5, 0.3), (0.0, 0.0, 1400.0, 700.0, 24.0, 0.55)] {
            let (a, b) = (light_px_by(fx, fy, w, h, r, shine, false), light_px_by(fx, fy, w, h, r, shine, true));
            assert_eq!(a.len(), b.len(), "{w}x{h}");
            assert!(a.len() > 200, "{w}x{h}: {}", a.len());
            for (p, q) in a.iter().zip(b.iter()) { assert!((p.dx, p.dy, p.dark, p.add, p.rb) == (q.dx, q.dy, q.dark, q.add, q.rb), "{w}x{h} at {} {}", p.dx, p.dy); }
        }
    }

    /// halves up is f32::round for what the light is laid with
    #[test]
    fn halves_go_up_as_round_does() {
        let mut v = 0.0f32;
        while v < 400.0 { assert_eq!(half_up(v), v.round() as i32, "{v}"); v += 0.003_906_25; }
        for v in [0.0f32, 0.49999997, 0.5, 0.50000006, 1.4999999, 1.5, 254.5, 254.49998, 255.0, 255.49998, 127.5, 2.5, 3.5] { assert_eq!(half_up(v), v.round() as i32, "{v}"); }
        let mut x = 0x3000_0000u32;
        while x < 0x4380_0000 { let v = f32::from_bits(x); assert_eq!(half_up(v), v.round() as i32, "{v}"); x += 9973; }
    }

    /// and the light laid with it is the light laid with f32::round
    #[test]
    fn the_light_is_laid_as_round_laid_it() {
        let ground = |w: u32, h: u32| { let mut p = tiny_skia::Pixmap::new(w, h).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = ((i * 7) % 256) as u32; d[3] = a as u8; d[0] = (((i * 13) % 256) as u32 * a / 255) as u8; d[1] = (((i * 5) % 256) as u32 * a / 255) as u8; d[2] = (((i * 29) % 256) as u32 * a / 255) as u8; } p };
        for (x, y, w, h, r, shine) in [(20.0f32, 14.0f32, 300.0f32, 200.0f32, 22.0f32, 0.55f32), (20.375, 14.625, 233.3, 61.7, 18.0, 1.0)] {
            let (mut a, mut b) = (ground(360, 240), ground(360, 240));
            glass(&mut a.as_mut(), x, y, w, h, r, shine);
            let rr = crate::draw::corner_now(r, w, h).min(w / 2.0).min(h / 2.0).max(0.0);
            let (x0, y0) = (x.floor() as i32, y.floor() as i32);
            let data = b.data_mut();
            for p in light_px_by(x - x0 as f32, y - y0 as f32, w, h, rr, shine, false) {
                let i = (((y0 + p.dy as i32) * 360 + x0 + p.dx as i32) * 4) as usize;
                let (dark, add) = (p.dark as f32 / 255.0, p.add as f32 / 255.0);
                let a0 = data[i + 3] as f32;
                let mut al = a0 + (255.0 - a0) * dark;
                let mut c = [0f32; 3];
                for k in 0..3 { c[k] = data[i + k] as f32 * (1.0 - dark); }
                al += (255.0 - al) * add;
                for k in 0..3 { c[k] = c[k] * (1.0 - add) + 255.0 * add + p.rb[k] as f32 / 16.0; }
                data[i + 3] = al.round().clamp(0.0, 255.0) as u8;
                for k in 0..3 { data[i + k] = c[k].round().clamp(0.0, al.round().clamp(0.0, 255.0)) as u8; }
            }
            assert!(a.data() == b.data(), "{w}x{h}");
        }
    }
}
