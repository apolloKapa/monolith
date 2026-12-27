//! Copied from the shell (monolith/native/bar/src/finish.rs): its style painters, unchanged but for
//! `crate::` paths (super:: here, the shim in draw.rs). Keep in step with the shell's.
#![allow(dead_code, clippy::all)]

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
    let lk = super::draw::look();
    if lk.chamfer { cyber(pm, x, y, w, h, s, accent); }
    if lk.manga { super::manga::page(pm, x, y, w, h, s, accent); }
    if lk.festive { knit(pm, x, y, w, h, s); festive(pm, x, y, w, h, s); }
    if lk.aero { super::aero::gloss(pm, x, y, w, h, super::draw::corner_now(r, w, h), s, 0.7, accent); }
    // (Aqua Aero's sea in the glass, over its gloss and under what's on it; a menu that lays it on
    // by itself (Settings, scan_later) gets it from there)
    if lk.aqua && !SCAN_LATER.with(|c| c.get()) { super::aqua::water(pm, x, y, w, h, super::draw::corner_now(r, w, h), s, accent); }
    if lk.material.is_empty() && !lk.grain && !lk.edge_light { return; }
    let r = super::draw::corner_now(r, w, h);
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
            super::draw::Painter::pill(&mut pmm, lx0 + lw2 * i as f32 / steps as f32, line_y, lw2 / steps as f32 + 0.5, s.max(1.0), 0.0, col);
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
            super::draw::Painter::pill(&mut pmm, x + inset + s, yy, w - 2.0 * (inset + s), s, 0.0, col);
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
                paint.set_color(super::draw::c(201, 168, 110, (255.0 * 0.45 * lk.mat_strength.clamp(0.0, 1.0)) as u8));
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




/// the lava lamp is on (Settings → Styles → Lava lamp)
pub fn lava_on() -> bool { super::settings::current()["theme"]["lava"]["on"].as_bool() == Some(true) }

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
    if !lava_on() || w < 8.0 || h < 8.0 { return; }
    let v = super::settings::current();
    let l = &v["theme"]["lava"];
    let n = |key: &str, d: f64| l[key].as_f64().unwrap_or(d) as f32;
    let count = n("count", 6.0).round().clamp(1.0, 14.0) as usize;
    let size = n("size", 1.0).clamp(0.3, 2.5);
    let speed = n("speed", 1.0).clamp(0.1, 4.0);
    let strength = n("strength", 0.35).clamp(0.05, 1.0);
    let soft = n("softness", 0.4).clamp(0.0, 1.0);
    let goo = n("goo", 1.0).clamp(0.0, 2.0);
    let cols = lava_colours(l, accent);
    let t = if super::draw::animations_on() { t * speed } else { 0.0 };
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
    let r = super::draw::corner_now(r, w, h).min(w / 2.0).min(h / 2.0).max(0.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    // (what each pixel of the light is depends on the pane's size, corners and where it sits in a
    // pixel alone: worked out once (exp, cos and powers for every pixel along the edge, 16 ms of a
    // Settings frame with a card on every row) and laid from then on)
    let key = ((w * 8.0) as u32, (h * 8.0) as u32, (r * 8.0) as u32, shine.to_bits(), (((x - x0 as f32) * 8.0) as u32) | ((((y - y0 as f32) * 8.0) as u32) << 8) | (((super::draw::look().smooth * 100.0) as u32) << 16));
    let lit = LIGHTS.with(|l| {
        let mut l = l.borrow_mut();
        if let Some(i) = l.iter().position(|e| e.0 == key) { let e = l.remove(i); let v = e.1.clone(); l.push(e); return v; }
        let v = std::rc::Rc::new(light_px(x - x0 as f32, y - y0 as f32, w, h, r, shine));
        while !l.is_empty() && l.iter().map(|e| e.1.len()).sum::<usize>() + v.len() > 600_000 { l.remove(0); }
        l.push((key, v.clone()));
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
        data[i + 3] = a.round().clamp(0.0, 255.0) as u8;
        for k in 0..3 { data[i + k] = c[k].round().clamp(0.0, a.round().clamp(0.0, 255.0)) as u8; }
    }
}

/// a pixel of `glass`'s light: where (from the pane's whole px), shade and light (255ths), the
/// rainbow's colour (16ths of a level, blue, green, red)
struct LightPx { dx: i16, dy: i16, dark: u8, add: u8, rb: [i16; 3] }
type LightKey = (u32, u32, u32, u32, u32);
thread_local! { static LIGHTS: RefCell<Vec<(LightKey, std::rc::Rc<Vec<LightPx>>)>> = const { RefCell::new(Vec::new()) }; }

/// the light's pixels for a pane `w` x `h`, corners `r`, at (fx0, fy0) within its first pixel
fn light_px(fx0: f32, fy0: f32, w: f32, h: f32, r: f32, shine: f32) -> Vec<LightPx> {
    let mut out = Vec::new();
    let s = 1.0f32;
    let bz = (w.min(h) * 0.3).clamp(6.0, 28.0) * s;
    let reach = (bz + 2.0).ceil() as i32;
    let (x1, y1) = ((fx0 + w).ceil() as i32, (fy0 + h).ceil() as i32);
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (mx, my) = (fx0 + hx, fy0 + hy);
    let light = (-0.6f32, -0.8f32);
    let corner_sn = super::draw::smooth_corner(r, hx.min(hy), super::draw::look().smooth);
    for py in 0..y1 {
        let near_y = py < reach || y1 - py <= reach;
        let fy = py as f32 + 0.5 - my;
        let mut px = 0;
        while px < x1 {
            // (inside rows: only the strips at the sides)
            if !near_y && px >= reach && x1 - px > reach { px = x1 - reach; continue; }
            let fx = px as f32 + 0.5 - mx;
            let d = super::draw::box_sdf(fx, fy, 0.0, 0.0, hx, hy, r, false, corner_sn);
            let at = px;
            px += 1;
            if d >= 0.5 { continue; }
            let cover = (0.5 - d).clamp(0.0, 1.0);
            // (how deep and which way it faces: from the pane's rounding contours, see `lean`)
            let (inset, nx, ny) = lean(hx - fx.abs(), hy - fy.abs(), r, hx.min(hy));
            let (nx, ny) = (nx * fx.signum(), ny * fy.signum());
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
            // (faint: stronger, it gathered in the corners as a smear of colour)
            let bw = (-band * band).exp() * (0.014 + 0.028 * lit) * shine;
            let hue = nx * 0.6 + ny * 0.4 + inset / (bz * 1.7);
            let tau = std::f32::consts::TAU;
            // (blue, green, red: the canvas's order)
            let rb = [((tau * (hue + 0.67)).cos() * 0.5) * bw, ((tau * (hue + 0.33)).cos() * 0.5) * bw, ((tau * hue).cos() * 0.5) * bw];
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
/// the Fluid style's waves are on (Settings → Style & colours → Waves)
pub fn waves_on() -> bool { super::draw::look().blobs && super::settings::current()["theme"]["fluid"]["waves"].as_bool() != Some(false) }

/// the Fluid style's waves behind a menu's page (x, y, w, h: its box, px), as its concept: a big
/// wave of the accent flowing in from the top right, a lighter one over it, and one rising from the
/// bottom left; their edges slowly swaying (`t`, seconds). Laid only over the panel (not past its
/// rounded edge). `k`: how strong (1: as the concept; less where words lie straight on them)
#[allow(clippy::too_many_arguments)]
pub fn waves(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, accent: Color, t: f32, k: f32) {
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
pub fn scan_live() -> bool { super::draw::look().chamfer && super::draw::animations_on() }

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
pub fn scan_now_ms() -> u64 { SCAN_AT.with(|c| c.get()).unwrap_or_else(super::draw::clock_ms) }
#[cfg(test)]
pub fn scan_at_for_tests(ms: Option<u64>) { SCAN_AT.with(|c| c.set(ms)); }
#[cfg(test)]
pub struct ScanModeGuard(#[allow(dead_code)] ScanModeWas);
#[cfg(test)]
pub fn scan_mode_for_tests(m: ScanMode) -> ScanModeGuard { ScanModeGuard(scan_mode(m)) }
/// something on a kept menu moves by itself (Cyberpunk's lines, Aqua Aero's sea): the quick menu,
/// the launcher and Settings are kept for it and made from what's kept each frame
pub fn kept_live() -> bool { scan_live() || super::aqua::keeps() }

/// where the lines are at a moment: how far the light rows have crawled, the scan bar's leading
/// edge and its height (logical px; no edge: between two sweeps, or nothing moves)
struct ScanAt { drift: i32, sweep: f32, bar_h: f32 }
fn scan_at(lh: f32, moving: bool) -> ScanAt {
    // (whole milliseconds: counted in f32 seconds the clock's steps grow with the hours the shell
    // has run, 16 ms after a day and a half, and the bar went down in those steps)
    let ms = SCAN_AT.with(|c| c.get()).unwrap_or_else(super::draw::clock_ms);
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
    let moving = super::draw::in_menu() && super::draw::animations_on();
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
    /// Aqua Aero's sea, laid on each frame instead of the lines (`accent` holds the black picture)
    sea: Option<super::aqua::Keep>,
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
    ScanClock(SCAN_AT.with(|c| if c.get().is_none() { c.set(Some(super::draw::clock_ms())); true } else { false }))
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
        let aqua = super::aqua::keeps();
        let _ = super::aqua::take_kept();
        for (mode, keep) in [(ScanMode::Plain, &mut self.plain), (ScanMode::White, &mut self.white), (if aqua { ScanMode::Black } else { ScanMode::Accent }, &mut self.accent)] {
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
        self.sea = if aqua { super::aqua::take_kept() } else { None };
        if aqua && self.sea.is_none() { paint(canvas); return false; }
        self.ok = true;
        if self.paint(canvas).is_none() { self.clear(); paint(canvas); return false; }
        if std::env::var_os("MONOLITH_SCAN_CHECK").is_some() {
            // (the test session: the kept menu against the menu drawn the usual way, at one moment)
            let was = SCAN_AT.with(|c| c.get());
            let ms = was.unwrap_or_else(super::draw::clock_ms);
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
        if let Some(sea) = &self.sea {
            // (Aqua Aero: the picture without the sea, the sea laid on through what's over it)
            canvas.copy_from_slice(&self.plain);
            let band = super::aqua::lay_kept(sea, canvas, &self.white, &self.accent, self.w);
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



/// Cyberpunk's HUD marks on a panel (a yellow tick along the top, an accent bracket bottom right)
fn cyber_marks(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, accent: Color) {
    let alpha = |col: Color, a: f32| { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x };
    let (lw, lh) = (w / s, h / s);
    if lw <= 120.0 { return; }
    // (the colours picked for Cyberpunk: theme.cyber.colours)
    let set = super::settings::current()["theme"]["cyber"]["colours"].as_str().unwrap_or("hud").to_string();
    let hot = match set.as_str() { "yellow" => super::draw::c(0xff, 0x00, 0x3c, 255), "edgerunners" => super::draw::c(0xff, 0x2a, 0x7f, 255), _ => super::draw::c(0x5e, 0xf6, 0xff, 255) };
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
        super::draw::Painter::pill_plain(pm, bx, y + s, bw, 3.0 * s, 0.0, alpha(accent, 0.6));
        bx += bw + (1 + (r >> 8) % 3) as f32 * s;
    }
    super::draw::Painter::pill_plain(pm, x, y + h * 0.3, 2.5 * s, (h * 0.18).min(90.0 * s), 0.0, accent);
    let g = 4.0 * s;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + w - s, y + h - cut + 2.0 * g); pb.line_to(x + w - cut + 2.0 * g, y + h - s);
    if cut > 2.5 * g && let Some(q) = pb.finish() {
        let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
        paint.set_color(hot);
        let st = tiny_skia::Stroke { width: 2.0 * s, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
        pm.stroke_path(&q, &paint, &st, tiny_skia::Transform::identity(), None);
    }
    if set == "yellow" {
        let (sh, step) = (4.0 * s, 7.0 * s);
        let mut q = x;
        while q + sh + step * 0.5 < x + w * 0.24 { shape(pm, &[(q, y + h), (q + step * 0.5, y + h), (q + step * 0.5 + sh, y + h - sh), (q + sh, y + h - sh)], accent); q += step; }
    } else { for i in 0..3 { super::draw::Painter::pill_plain(pm, x + w - cut - (12.0 + i as f32 * 6.0) * s, y + h - 4.0 * s, 3.0 * s, 3.0 * s, 0.0, alpha(accent, 1.0 - i as f32 * 0.3)); } }
}

/// a filled shape, straight from corner to corner
fn cyber_shape(pm: &mut PixmapMut, pts: &[(f32, f32)], col: Color) {
    let mut pb = tiny_skia::PathBuilder::new();
    for (i, q) in pts.iter().enumerate() { if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    pb.close();
    if let Some(q) = pb.finish() { let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() }; paint.set_color(col); pm.fill_path(&q, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None); }
}

// ── Christmas ───────────────────────────────────────────────────────────────────────────────

fn xmas() -> serde_json::Value { super::settings::current()["theme"]["christmas"].clone() }
/// snow on panels and falling in menus (Settings → Style & colours → Snow; the Christmas style)
pub fn snow_on() -> bool { super::draw::look().festive && xmas()["snow"].as_bool() != Some(false) }
/// something moving in the menus' background (Christmas's snow, Aqua Aero's fish and water
/// light): menus are drawn again for it, the small ones too
pub fn menu_weather() -> bool { snow_on() || super::aqua::moving() }
/// the lights along the bar (… → Lights)
pub fn lights_on() -> bool { super::draw::look().festive && xmas()["lights"].as_bool() != Some(false) }

fn hash(n: f32) -> f32 { ((n * 12.9898).sin() * 43758.547).fract().abs() }

/// Christmas: whether the menus' background is knitted (Settings → Styles → Knitted pattern)
pub fn knit_on() -> bool { super::draw::look().festive && xmas()["knit"].as_bool() != Some(false) }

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
    // (No animations: the flakes stay where they are)
    if super::draw::in_menu() && (super::draw::animations_on() || super::draw::still()) {
        let t = if super::draw::still() { 20.0 } else { super::draw::clock_s() };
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
