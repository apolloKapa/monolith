//! Aqua Aero (the "aqua" style): Frutiger Aero under the sea. Everything Frutiger Aero has (the
//! glossy glass, the bubbles over the wallpaper, the bubble animations), in aqua glass, and the
//! menus made a little aquarium behind that glass:
//! - Fish (theme.aqua.fish): tropical fish swimming slowly across a menu's background, near ones
//!   big and clear, far ones small and faded into the water, each wagging its tail; seaweed
//!   swaying along the bottom of the bigger menus, and bubbles rising through them.
//! - Water light (theme.aqua.light): light rippling through the top of a menu, the bright net
//!   sunlight makes under a water surface (caustics), slowly drifting.
//! Drawn on a menu's own background before what's on it (finish::panel), under the Aero gloss,
//! so the glass shines over the fish. Still (as at the moment it was drawn) with animations off.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};

/// the style's own settings
fn prefs() -> serde_json::Value { crate::settings::current()["theme"]["aqua"].clone() }

/// whether the style is on (and not stripped down by game mode)
pub fn on() -> bool {
    #[cfg(test)]
    if tests::ON.with(|c| c.get()) { return true; }
    crate::draw::look().aqua
}
/// fish, seaweed and bubbles in the menus
pub fn fish_on() -> bool { on() && prefs()["fish"].as_bool() != Some(false) }
/// light rippling through the menus
pub fn light_on() -> bool { on() && prefs()["light"].as_bool() != Some(false) }
/// something of it moves in the menus (they're drawn again for it)
pub fn moving() -> bool { fish_on() || light_on() }

#[inline]
fn hash(n: f32) -> f32 { ((n * 12.9898).sin() * 43758.547).fract().abs() }

fn rgb(c: u32) -> [f32; 3] { [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0] }
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }
fn col(c: [f32; 3], a: f32) -> Color { crate::draw::c((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (a.clamp(0.0, 1.0) * 255.0) as u8) }

/// The kinds of fish: body, fins and tail, and its stripes (white bands across it, or none).
/// Made up for Monolith, after the colours of a reef: none of them a particular cartoon's.
struct Kind { body: u32, belly: u32, fins: u32, bands: u8, tall: f32 }
const KINDS: &[Kind] = &[
    // orange, with white bands
    Kind { body: 0xff7a2e, belly: 0xffb067, fins: 0xf2551c, bands: 2, tall: 0.50 },
    // lemon yellow, tall
    Kind { body: 0xffd23a, belly: 0xfff0a0, fins: 0xf5b21b, bands: 0, tall: 0.62 },
    // royal blue, a yellow tail
    Kind { body: 0x2f6dff, belly: 0x6fa6ff, fins: 0xffcf3a, bands: 0, tall: 0.48 },
    // coral pink, violet fins
    Kind { body: 0xff5f9e, belly: 0xffa6c8, fins: 0xa45cff, bands: 1, tall: 0.52 },
    // sea green
    Kind { body: 0x19c4a4, belly: 0x8ff0d8, fins: 0x0e9c8a, bands: 0, tall: 0.44 },
    // small silver-blue
    Kind { body: 0x8fd3ff, belly: 0xe6f7ff, fins: 0x5fb2ea, bands: 0, tall: 0.40 },
];

thread_local! {
    /// what a kept menu needs of its sea, made while it's drawn without it (ScanMode::Plain)
    static REC: std::cell::RefCell<Option<Keep>> = const { std::cell::RefCell::new(None) };
    /// the layer the fish, seaweed and bubbles are drawn on (kept: the same size each frame)
    static LAYER: std::cell::RefCell<Option<tiny_skia::Pixmap>> = const { std::cell::RefCell::new(None) };
    /// where the layer had something last frame (cleared before the next)
    static LAST: std::cell::RefCell<Vec<[f32; 4]>> = const { std::cell::RefCell::new(Vec::new()) };
    /// the water light's tile, made once
    static CAUSTIC: std::cell::OnceCell<Vec<f32>> = const { std::cell::OnceCell::new() };
}

const TILE: usize = 256;

/// a tile of the light under a water surface: bright thin lines in a loose net, the same on every
/// side (it repeats with no seam). Folded waves: 1 − |sum of waves|, sharpened
fn caustic_tile() -> Vec<f32> {
    let tau = std::f32::consts::TAU;
    // (whole numbers of waves across the tile, so it repeats)
    let waves: [(f32, f32, f32); 5] = [(3.0, 1.0, 0.0), (-1.0, 3.0, 1.3), (2.0, -3.0, 2.1), (4.0, 2.0, 4.0), (-3.0, -2.0, 5.2)];
    let mut t = vec![0f32; TILE * TILE];
    for y in 0..TILE {
        for x in 0..TILE {
            let (u, v) = (x as f32 / TILE as f32, y as f32 / TILE as f32);
            let mut sum = 0.0;
            for (a, b, p) in waves { sum += (tau * (a * u + b * v) + p).sin(); }
            let line = (1.0 - (sum / 2.2).abs()).clamp(0.0, 1.0);
            t[y * TILE + x] = line.powi(3);
        }
    }
    t
}

/// a kept menu's sea: its panel (x, y, w, h, corner, scale, in the picture's px), the water's
/// colour, and the panel's background under it as drawn (the rect's pixels, row by row)
pub struct Keep { pub rect: [f32; 6], water: [f32; 3], bg: Vec<u8>, bx: (i32, i32, usize, usize) }

/// Kept menus (the quick menu, the launcher, Settings) have their sea laid on each frame from
/// what's kept (finish::ScanKeep), like Cyberpunk's lines: drawn whole for it 16 times a second,
/// Settings took 27 ms each time and everything went in jerks
pub fn keeps() -> bool { moving() && crate::draw::animations_on() }

/// The sea as it is at `t`, on a panel `w` × `h` px at scale `s`: the fish, seaweed and bubbles on
/// LAYER (the panel's size), and each row's part that has any of it (local px; (0, 0): none)
fn frame(w: f32, h: f32, s: f32, t: f32, water: [f32; 3]) -> Vec<(i32, i32)> {
    let (lw, lh) = (w.ceil().max(1.0) as u32, h.ceil().max(1.0) as u32);
    let mut rows = vec![(0i32, 0i32); lh as usize];
    let mut boxes: Vec<[f32; 4]> = Vec::new();
    LAYER.with(|c| {
        let mut c = c.borrow_mut();
        let fresh = c.as_ref().is_none_or(|p| p.width() != lw || p.height() != lh);
        if fresh { *c = tiny_skia::Pixmap::new(lw, lh); }
        let Some(layer) = c.as_mut() else { return };
        // (only where something was last time: clearing the whole layer each frame cost most of one)
        LAST.with(|l| {
            let last = std::mem::take(&mut *l.borrow_mut());
            if fresh { return; }
            let data = layer.data_mut();
            for b in last {
                let (x0, x1) = ((b[0].floor() as i32).clamp(0, lw as i32) as usize, (b[2].ceil() as i32).clamp(0, lw as i32) as usize);
                for y in (b[1].floor() as i32).clamp(0, lh as i32)..(b[3].ceil() as i32).clamp(0, lh as i32) {
                    let i = y as usize * lw as usize * 4;
                    data[i + x0 * 4..i + x1 * 4].fill(0);
                }
            }
        });
        if fish_on() {
            let mut lm = layer.as_mut();
            seaweed(&mut lm, w, h, s, t, water, &mut boxes);
            school(&mut lm, w, h, s, t, water, &mut boxes);
            bubbles(&mut lm, w, h, s, t, &mut boxes);
        }
    });
    LAST.with(|l| *l.borrow_mut() = boxes.clone());
    for b in boxes {
        let (x0, x1) = ((b[0].floor() as i32).max(0), (b[2].ceil() as i32).min(lw as i32));
        if x0 >= x1 { continue; }
        for y in (b[1].floor() as i32).max(0)..(b[3].ceil() as i32).min(lh as i32) {
            let r = &mut rows[y as usize];
            *r = if r.1 <= r.0 { (x0, x1) } else { (r.0.min(x0), r.1.max(x1)) };
        }
    }
    // (the light: whole rows at the top)
    if light_on() { for r in rows.iter_mut().take(reach(h, s).ceil() as usize) { *r = (0, lw as i32); } }
    rows
}

/// how far down the light reaches (px)
fn reach(h: f32, s: f32) -> f32 { (h * 0.45).min(280.0 * s) }

/// the light at a point of the panel (local px), 0..1: brightest just under the top, gone by
/// halfway down; two drifting copies of the tile over each other, as rippling light moves
fn light(tile: &[f32], lx: f32, ly: f32, fade: f32, s: f32, t: f32) -> f32 {
    if fade < 0.01 { return 0.0; }
    // (a tile is 180 logical px across: the net's cells about the size of a fingertip)
    let k = TILE as f32 / (180.0 * s);
    let (u, v) = (lx * k, ly * k);
    // (the tile's size a power of two: wrapped with a mask; far enough from 0 never to go below it)
    let at = |u: f32, v: f32| tile[(((v + 65536.0) as usize) & (TILE - 1)) * TILE + (((u + 65536.0) as usize) & (TILE - 1))];
    let a = at(u + t * 7.0, v + t * 4.0);
    let b = at(u * 0.83 - t * 5.0 + 37.0, v * 0.83 + t * 6.0 + 91.0);
    (a.min(b) * 2.2 + (a * b) * 0.6).min(1.0) * fade
}

/// how much of the light a panel of this colour takes (canvas order, premultiplied): all of it, a
/// quarter on a dark one (the style in dark mode), where it was a bright white net over the words
fn takes(bg: &[u8]) -> f32 { if bg[3] > 0 && (0.0722 * bg[0] as f32 + 0.7152 * bg[1] as f32 + 0.2126 * bg[2] as f32) / (bg[3] as f32) < 0.35 { 0.25 } else { 1.0 } }

/// The light along a row, worked out for every other pixel of every other row (it's a soft net:
/// a 2 × 2 block of it is one value) and kept for the row under it: `row` the local row,
/// `width` px. `at` holds the row pair it was made for
fn light_row(cache: &mut (i32, Vec<f32>), tile: &[f32], row: usize, width: usize, h: f32, s: f32, t: f32) {
    let pair = (row / 2) as i32;
    if cache.0 == pair && cache.1.len() == width.div_ceil(2) { return; }
    let ly = (pair * 2) as f32 + 1.0;
    let fade = light_fade(ly, h, s);
    cache.0 = pair;
    cache.1.clear();
    cache.1.extend((0..width.div_ceil(2)).map(|i| light(tile, (i * 2) as f32 + 1.0, ly, fade, s, t)));
}

/// the light's strength on a row (local px down): brightest just under the top, gone by halfway
fn light_fade(ly: f32, h: f32, s: f32) -> f32 { (1.0 - ly / reach(h, s)).clamp(0.0, 1.0).powf(1.4) * 0.50 }

/// a row of the rounded panel: where it's wholly inside (px, from..to); outside that, `inside`
fn solid_span(fy: f32, r: &[f32; 6]) -> (f32, f32) {
    let [x, y, w, h, rr, _] = *r;
    let rr = rr.min(w / 2.0).min(h / 2.0).max(0.0) + 1.0;
    if fy < y + rr || fy > y + h - rr { return (f32::MAX, f32::MIN); }
    (x + 1.0, x + w - 1.0)
}

/// how much of a pixel is inside the rounded panel (its edge smoothed a pixel)
#[inline]
fn inside(fx: f32, fy: f32, r: &[f32; 6]) -> f32 {
    let [x, y, w, h, rr, _] = *r;
    let rr = rr.min(w / 2.0).min(h / 2.0).max(0.0);
    let (qx, qy) = ((fx - (x + w / 2.0)).abs() - (w / 2.0 - rr), (fy - (y + h / 2.0)).abs() - (h / 2.0 - rr));
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rr;
    (0.5 - d).clamp(0.0, 1.0)
}

/// One pixel of the panel's background with the sea on it: `bg` its colour (premultiplied, its
/// alpha `bg[3]`), `l` the light, `src` the layer's pixel (premultiplied), `cover` how much of the
/// pixel is inside the panel. The fish are as see-through as the panel (they're in its glass).
/// The same sums for a menu drawn whole and one made from what's kept (ScanKeep): they agree
#[inline]
fn sea_px(bg: &[u8], l: f32, src: &[u8], cover: f32) -> [f32; 3] {
    let pa = bg[3] as f32;
    let mut v = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
    if l > 0.0 { let l = l * cover; for c in &mut v { *c += (pa - *c) * l; } }
    if src[3] > 0 {
        let k = cover * pa / 255.0;
        let a = src[3] as f32 / 255.0 * k;
        for (c, sv) in v.iter_mut().zip(src) { *c = *sv as f32 * k + *c * (1.0 - a); }
    }
    for c in &mut v { *c = c.clamp(0.0, pa); }
    v
}

/// the time between two frames of the sea on a kept menu (Frutiger Aero → Ambient smoothness, 30 a second as made)
pub fn frame_gap() -> f32 { 1.0 / crate::aero::prefs()["fps"].as_f64().unwrap_or(30.0).clamp(5.0, 60.0) as f32 - 0.004 }

/// the time the sea is at (the moving lines' clock: still while a menu is drawn whole and compared)
/// In steps of its own frames: a menu drawn more often than that (a song playing in it) has the same sea in between
fn now() -> f32 {
    if !crate::draw::animations_on() { return 0.0; }
    let step = ((frame_gap() + 0.004) * 1000.0).round().max(1.0) as u64;
    (crate::finish::scan_now_ms() / step * step) as f32 / 1000.0
}

/// The sea on one panel at (x, y), `w` × `h` px, corner `r`, scale `s`; in menus only. Drawn on the
/// panel's background (its fill and gloss) before what's on it. A menu being kept (ScanKeep::build)
/// gets it later instead: drawn without it, its background is what's kept for it
#[allow(clippy::too_many_arguments)]
pub fn water(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, accent: Color) {
    if !on() || !crate::draw::in_menu() || w < 140.0 * s || h < 90.0 * s || !moving() { return; }
    // (the canvas's colours are blue first: draw::c)
    if crate::finish::scan_mode_now() != crate::finish::ScanMode::Live && crate::finish::glow_held() { return; }
    let water = [accent.blue(), accent.green(), accent.red()];
    let rect = [x, y, w, h, r, s];
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0));
    let (x1, y1) = (((x + w).ceil() as i32).min(cw), ((y + h).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    use crate::finish::ScanMode;
    match crate::finish::scan_mode_now() {
        ScanMode::Live => {}
        ScanMode::Plain => {
            // (kept: the background as it is, the sea left off)
            crate::finish::scan_rect(x, y, w, h, s);
            let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
            let data = pm.data_mut();
            let mut bg = Vec::with_capacity(bw * bh * 4);
            for py in y0..y1 { let i = ((py * cw + x0) * 4) as usize; bg.extend_from_slice(&data[i..i + bw * 4]); }
            REC.with(|c| *c.borrow_mut() = Some(Keep { rect, water, bg, bx: (x0, y0, bw, bh) }));
            return;
        }
        mode => {
            // (white or black: how much of the background shows through what's on it, per pixel)
            crate::finish::scan_rect(x, y, w, h, s);
            let white = mode == ScanMode::White;
            let data = pm.data_mut();
            for py in y0..y1 {
                let i = ((py * cw + x0) * 4) as usize;
                for px in data[i..i + ((x1 - x0) * 4) as usize].chunks_exact_mut(4) {
                    let pa = px[3];
                    for c in &mut px[..3] { *c = if white { pa } else { 0 }; }
                }
            }
            return;
        }
    }
    let t = now();
    let key = ("sea", [x, y, w, h, r, s, t].map(f32::to_bits), water.map(f32::to_bits), light_on(), fish_on());
    crate::kept::over(pm, key, (x0, y0, x1, y1), |pm| {
    let rows = frame(w, h, s, t, water);
    CAUSTIC.with(|tc| LAYER.with(|lc| {
        let tile = tc.get_or_init(caustic_tile);
        let lc = lc.borrow();
        let Some(layer) = lc.as_ref() else { return };
        let (src, lw) = (layer.data(), layer.width() as usize);
        let lit = light_on();
        let mut lrow = (-1, Vec::new());
        let data = pm.data_mut();
        let share = { let (mx, my) = ((x + w / 2.0) as i32, (y + h / 2.0) as i32); if mx >= 0 && my >= 0 && mx < cw && my < ch { takes(&data[((my * cw + mx) * 4) as usize..]) } else { 1.0 } };
        for (ly, &(a, b)) in rows.iter().enumerate() {
            let py = y0 + ly as i32;
            if b <= a || py >= y1 { continue; }
            let fy = py as f32 + 0.5;
            let (sa, sb) = solid_span(fy, &rect);
            if lit { light_row(&mut lrow, tile, ly, lw, h, s, t); }
            for lx in a..b {
                let px = x0 + lx;
                if px >= x1 { break; }
                let i = ((py * cw + px) * 4) as usize;
                let si = (ly * lw + lx as usize) * 4;
                let fx = px as f32 + 0.5;
                let l = if lit { lrow.1[lx as usize / 2] * share } else { 0.0 };
                if l < 0.05 && src[si + 3] == 0 { continue; }
                let l = if l < 0.05 { 0.0 } else { l };
                if data[i + 3] == 0 { continue; }
                let cover = if fx >= sa && fx <= sb { 1.0 } else { inside(fx, fy, &rect) };
                if cover <= 0.0 { continue; }
                let v = sea_px(&data[i..i + 4], l, &src[si..si + 4], cover);
                for c in 0..3 { data[i + c] = v[c].round() as u8; }
            }
        }
    }));
    });
}

/// what the last drawing without the sea kept of it (ScanKeep::build takes it)
pub fn take_kept() -> Option<Keep> { REC.with(|c| c.borrow_mut().take()) }

/// A kept menu's frame: `canvas` is its picture without the sea (plain); `white` and `black` the
/// same with the panel's background all white, all black. What's on the menu lets the background
/// through by (white − black) / alpha, per pixel: the sea's change to the background goes
/// through by that much, under the text, faintly through the glass cards. The rows changed
pub fn lay_kept(k: &Keep, canvas: &mut [u8], white: &[u8], black: &[u8], cw: usize) -> (usize, usize) {
    let [_, _, w, h, _, s] = k.rect;
    let t = now();
    let rows = frame(w, h, s, t, k.water);
    let (x0, y0, bw, bh) = k.bx;
    let mut band = (usize::MAX, 0usize);
    CAUSTIC.with(|tc| LAYER.with(|lc| {
        let tile = tc.get_or_init(caustic_tile);
        let lc = lc.borrow();
        let Some(layer) = lc.as_ref() else { return };
        let (src, lw) = (layer.data(), layer.width() as usize);
        let lit = light_on();
        let share = { let (mx, my) = ((k.rect[0] + w / 2.0) as i32 - x0, (k.rect[1] + h / 2.0) as i32 - y0); if mx >= 0 && my >= 0 && (mx as usize) < bw && (my as usize) < bh { takes(&k.bg[(my as usize * bw + mx as usize) * 4..]) } else { 1.0 } };
        let mut lrow = (-1, Vec::new());
        for (ly, &(a, b)) in rows.iter().enumerate().take(bh) {
            if b <= a { continue; }
            let py = y0 as usize + ly;
            let mut any = false;
            let fy = py as f32 + 0.5;
            let (sa, sb) = solid_span(fy, &k.rect);
            if lit { light_row(&mut lrow, tile, ly, lw, h, s, t); }
            for lx in (a.max(0) as usize)..(b as usize).min(bw) {
                let si = (ly * lw + lx) * 4;
                let px = x0 as usize + lx;
                let fx = px as f32 + 0.5;
                let l = if lit { lrow.1[lx / 2] * share } else { 0.0 };
                // (nothing here this frame: most of the lit rows, between the light's lines)
                if l < 0.05 && src[si + 3] == 0 { continue; }
                let l = if l < 0.05 { 0.0 } else { l };
                let bi = (ly * bw + lx) * 4;
                let bg = &k.bg[bi..bi + 4];
                let pa = bg[3] as f32;
                if pa < 1.0 { continue; }
                let cover = if fx >= sa && fx <= sb { 1.0 } else { inside(fx, fy, &k.rect) };
                if cover <= 0.0 { continue; }
                let i = (py * cw + px) * 4;
                let ca = canvas[i + 3] as f32;
                let inv = 1.0 / pa;
                // (the light alone, the most of it: toward white by l, no fish there)
                let v = if src[si + 3] == 0 && cover >= 1.0 {
                    [bg[0] as f32 + (pa - bg[0] as f32) * l, bg[1] as f32 + (pa - bg[1] as f32) * l, bg[2] as f32 + (pa - bg[2] as f32) * l]
                } else { sea_px(bg, l, &src[si..si + 4], cover) };
                for c in 0..3 {
                    let d = v[c] - bg[c] as f32;
                    if d.abs() < 0.5 { continue; }
                    let through = (white[i + c] as f32 - black[i + c] as f32) * inv;
                    if through <= 0.0 { continue; }
                    canvas[i + c] = (canvas[i + c] as f32 + d * through).round().clamp(0.0, ca) as u8;
                    any = true;
                }
            }
            if any { band = (band.0.min(py), band.1.max(py + 1)); }
        }
    }));
    if band.1 > band.0 { band } else { (0, 0) }
}

/// a fish facing right, `len` long at (cx, cy) (canvas px), turned to face `dir` (1 right, −1
/// left), its tail at `wag` (−1 … 1); `fade` how far into the water it is (0 near, 1 far)
#[allow(clippy::too_many_arguments)]
fn fish(out: &mut PixmapMut, cx: f32, cy: f32, len: f32, dir: f32, tilt: f32, wag: f32, kind: &Kind, fade: f32, alpha: f32, water: [f32; 3]) {
    // (drawn whole on a little canvas of its own, then laid down as faint as it is: drawn part by
    // part faint, each part showed through the next, the fins through the body)
    let side = (len * 1.25).ceil() as u32 + 4;
    let Some(mut own) = tiny_skia::Pixmap::new(side, side) else { return };
    let half = side as f32 / 2.0;
    let tf = Transform::from_row(len * dir, 0.0, 0.0, len, half, half).pre_concat(Transform::from_rotate(tilt.to_degrees() * dir));
    let tone = |c: u32| mix(rgb(c), water, fade * 0.55);
    let fill = |pm: &mut PixmapMut, pb: PathBuilder, c: [f32; 3], a: f32| {
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            p.set_color(col(c, a));
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, tf, None);
        }
    };
    let pm = &mut own.as_mut();
    let ht = kind.tall;
    // the tail: two lobes from the body's end, swung by the wag
    let (sw, cwg) = ((wag * 0.45).sin(), (wag * 0.45).cos());
    let rot = |px: f32, py: f32| { let (dx, dy) = (px + 0.30, py); (-0.30 + dx * cwg - dy * sw, dx * sw + dy * cwg) };
    let mut pb = PathBuilder::new();
    let (a, b, c, d) = (rot(-0.27, 0.0), rot(-0.52, -ht * 0.48), rot(-0.44, 0.0), rot(-0.52, ht * 0.48));
    pb.move_to(a.0, a.1);
    pb.quad_to(rot(-0.40, -ht * 0.14).0, rot(-0.40, -ht * 0.14).1, b.0, b.1);
    pb.quad_to(rot(-0.47, -ht * 0.12).0, rot(-0.47, -ht * 0.12).1, c.0, c.1);
    pb.quad_to(rot(-0.47, ht * 0.12).0, rot(-0.47, ht * 0.12).1, d.0, d.1);
    pb.quad_to(rot(-0.40, ht * 0.14).0, rot(-0.40, ht * 0.14).1, a.0, a.1);
    pb.close();
    fill(pm, pb, tone(kind.fins), 0.92);
    // the fin on its back, and the small one under it
    let mut pb = PathBuilder::new();
    pb.move_to(0.18, -ht * 0.40);
    pb.quad_to(0.02, -ht * 0.95, -0.20, -ht * 0.62);
    pb.quad_to(-0.16, -ht * 0.30, -0.22, -ht * 0.18);
    pb.close();
    pb.move_to(0.06, ht * 0.40);
    pb.quad_to(-0.04, ht * 0.78, -0.18, ht * 0.52);
    pb.line_to(-0.16, ht * 0.22);
    pb.close();
    fill(pm, pb, tone(kind.fins), 0.88);
    // the body: a rounded leaf, the nose at the right
    let body = || {
        let mut pb = PathBuilder::new();
        pb.move_to(0.50, 0.02);
        pb.cubic_to(0.42, -ht * 0.62, -0.06, -ht * 0.58, -0.30, -ht * 0.10);
        pb.line_to(-0.30, ht * 0.10);
        pb.cubic_to(-0.06, ht * 0.58, 0.42, ht * 0.62, 0.50, 0.02);
        pb.close();
        pb
    };
    fill(pm, body(), tone(kind.body), 1.0);
    // its paler belly
    let mut pb = PathBuilder::new();
    pb.move_to(0.44, ht * 0.10);
    pb.cubic_to(0.30, ht * 0.46, -0.08, ht * 0.44, -0.26, ht * 0.10);
    pb.cubic_to(-0.02, ht * 0.22, 0.26, ht * 0.24, 0.44, ht * 0.10);
    pb.close();
    fill(pm, pb, tone(kind.belly), 0.75);
    // the bands: white, curved like the body
    for k in 0..kind.bands {
        let bx = 0.20 - k as f32 * 0.24;
        let half = ht * (0.47 - (bx - 0.08).abs() * 0.55);
        let mut pb = PathBuilder::new();
        pb.move_to(bx + 0.035, -half);
        pb.quad_to(bx + 0.075, 0.0, bx + 0.035, half);
        pb.line_to(bx - 0.035, half);
        pb.quad_to(bx + 0.005, 0.0, bx - 0.035, -half);
        pb.close();
        fill(pm, pb, mix([1.0, 1.0, 1.0], water, fade * 0.4), 0.92);
    }
    // the gloss over its back: it's Aero
    let mut pb = PathBuilder::new();
    pb.push_oval(tiny_skia::Rect::from_xywh(-0.08, -ht * 0.40, 0.46, ht * 0.26).unwrap_or(tiny_skia::Rect::from_xywh(0.0, 0.0, 0.1, 0.1).unwrap()));
    fill(pm, pb, [1.0, 1.0, 1.0], 0.38 * (1.0 - fade * 0.6));
    // the eye: white, dark, a glint
    let (ex, ey, er) = (0.31, -ht * 0.10, 0.058);
    let mut pb = PathBuilder::new();
    pb.push_circle(ex, ey, er);
    fill(pm, pb, mix([1.0, 1.0, 1.0], water, fade * 0.4), 1.0);
    let mut pb = PathBuilder::new();
    pb.push_circle(ex + 0.012, ey, er * 0.62);
    fill(pm, pb, mix([0.04, 0.10, 0.16], water, fade * 0.5), 1.0);
    let mut pb = PathBuilder::new();
    pb.push_circle(ex + 0.024, ey - 0.016, er * 0.22);
    fill(pm, pb, [1.0, 1.0, 1.0], 0.9);
    let paint = tiny_skia::PixmapPaint { opacity: alpha.clamp(0.0, 1.0), quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    out.draw_pixmap(0, 0, own.as_ref(), &paint, Transform::from_translate(cx - half, cy - half), None);
}

/// one fish on its own, standing still (a widget's scene: waero.rs), `kind` whichever of them
#[allow(clippy::too_many_arguments)]
pub(crate) fn one_fish(out: &mut PixmapMut, cx: f32, cy: f32, len: f32, dir: f32, kind: usize, fade: f32, alpha: f32, water: [f32; 3]) { fish(out, cx, cy, len, dir, 0.06, 0.5, &KINDS[kind % KINDS.len()], fade, alpha, water); }
/// the water light at a point (px), 0..1, at the moment `t`: nothing of it fades with the depth
pub(crate) fn net(x: f32, y: f32, s: f32, t: f32) -> f32 { CAUSTIC.with(|c| light(c.get_or_init(caustic_tile), x, y, 1.0, s, t)) }

/// the fish: a few, far ones first, each crossing the menu at its own pace and depth, bobbing a
/// little; out at one side, back in at the other
#[allow(clippy::too_many_arguments)]
fn school(pm: &mut PixmapMut, w: f32, h: f32, s: f32, t: f32, water: [f32; 3], boxes: &mut Vec<[f32; 4]>) {
    let n = ((w * h) / (s * s) / 52000.0).clamp(3.0, 9.0) as usize;
    let mut order: Vec<(f32, usize)> = (0..n).map(|k| (hash(k as f32 * 3.7 + 1.1), k)).collect();
    // (far ones drawn first: the near ones swim over them)
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (near, k) in order {
        let kf = k as f32;
        let kind = &KINDS[(hash(kf * 5.3 + 0.2) * KINDS.len() as f32) as usize % KINDS.len()];
        let len = (26.0 + 30.0 * near) * s * if kind.body == 0x8fd3ff { 0.7 } else { 1.0 };
        let fade = 1.0 - near;
        let dir = if hash(kf * 9.1) < 0.5 { 1.0 } else { -1.0 };
        let speed = (9.0 + 13.0 * hash(kf * 2.3 + 0.7)) * (0.6 + 0.6 * near) * s;
        let span = w + len * 2.0;
        let along = (t * speed + hash(kf * 7.9) * span) % span;
        let cx = if dir > 0.0 { along - len } else { w + len - along };
        let lane = 0.16 + 0.68 * hash(kf * 4.4 + 0.3);
        let bob = (t * (0.5 + 0.4 * hash(kf * 1.9)) + kf * 2.0).sin();
        let cy = h * lane + bob * 7.0 * s;
        let tilt = (t * (0.5 + 0.4 * hash(kf * 1.9)) + kf * 2.0).cos() * 0.10;
        let wag = (t * (5.0 + 3.0 * hash(kf * 6.6)) + kf).sin();
        let alpha = 0.45 + 0.40 * near;
        fish(pm, cx, cy, len, dir, tilt, wag, kind, fade, alpha, water);
        let half = ((len * 1.25).ceil() + 4.0) / 2.0 + 1.0;
        boxes.push([cx - half, cy - half, cx + half, cy + half]);
    }
}

/// seaweed along the bottom of the bigger menus: a few tall blades swaying, sea green going into
/// the water at their tips
#[allow(clippy::too_many_arguments)]
fn seaweed(pm: &mut PixmapMut, w: f32, h: f32, s: f32, t: f32, water: [f32; 3], boxes: &mut Vec<[f32; 4]>) {
    if h < 260.0 * s || w < 260.0 * s { return; }
    let n = ((w / s) / 90.0).clamp(3.0, 12.0) as usize;
    let bottom = h + 2.0 * s;
    for k in 0..n {
        let kf = k as f32;
        let bx = w * ((kf + 0.2 + 0.6 * hash(kf * 3.3 + 0.9)) / n as f32);
        let tall = (50.0 + 70.0 * hash(kf * 2.1)) * s * (h / (500.0 * s)).clamp(0.7, 1.4);
        let wide = (6.0 + 5.0 * hash(kf * 4.7)) * s;
        let green = mix(rgb(if k % 3 == 1 { 0x2fae6a } else { 0x1d9b7c }), water, 0.25);
        // (a blade: its middle line swaying more the higher it goes, its sides along it)
        let steps = 10;
        let mut left = Vec::with_capacity(steps + 1);
        let mut right = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let f = i as f32 / steps as f32;
            let sway = ((t * 0.9 + kf * 1.7) - f * 2.2).sin() * 12.0 * s * f * f;
            let cx = bx + sway;
            let cy = bottom - tall * f;
            let half = wide * (1.0 - f * 0.85) * (0.6 + 0.4 * (f * 9.0 + kf).sin().abs());
            left.push((cx - half, cy));
            right.push((cx + half, cy));
        }
        let mut pb = PathBuilder::new();
        pb.move_to(left[0].0, left[0].1);
        for p in &left[1..] { pb.line_to(p.0, p.1); }
        for p in right.iter().rev() { pb.line_to(p.0, p.1); }
        pb.close();
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            p.set_color(col(green, 0.30));
            boxes.push([bx - wide - 14.0 * s, bottom - tall - 2.0, bx + wide + 14.0 * s, bottom]);
            p.anti_alias = true;
            pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// bubbles rising through a menu, wobbling as they go: a light ring and a glint each
#[allow(clippy::too_many_arguments)]
fn bubbles(pm: &mut PixmapMut, w: f32, h: f32, s: f32, t: f32, boxes: &mut Vec<[f32; 4]>) {
    let n = ((w * h) / (s * s) / 26000.0).clamp(4.0, 22.0) as usize;
    let mut ring = Paint::default();
    ring.anti_alias = true;
    for k in 0..n {
        let kf = k as f32;
        let size = (1.6 + 3.2 * hash(kf * 7.1 + 0.4)) * s;
        let speed = (16.0 + 26.0 * hash(kf * 3.9)) * s;
        let span = h + size * 4.0;
        let up = (t * speed + hash(kf * 5.5) * span) % span;
        let by = h + size * 2.0 - up;
        let bx = w * hash(kf * 8.3 + 0.1) + (t * 1.7 + kf * 3.0).sin() * 4.0 * s;
        // (fading in from the bottom, out near the top: they reach the surface)
        let a = ((up / (40.0 * s)).min(1.0) * ((h - up + size * 4.0) / (60.0 * s)).clamp(0.0, 1.0)) * 0.7;
        if a <= 0.01 { continue; }
        boxes.push([bx - size - 2.0, by - size - 2.0, bx + size + 2.0, by + size + 2.0]);
        let mut pb = PathBuilder::new();
        pb.push_circle(bx, by, size);
        if let Some(path) = pb.finish() {
            ring.set_color(crate::draw::c(255, 255, 255, (a * 60.0) as u8));
            pm.fill_path(&path, &ring, FillRule::Winding, Transform::identity(), None);
            ring.set_color(crate::draw::c(255, 255, 255, (a * 230.0) as u8));
            pm.stroke_path(&path, &ring, &Stroke { width: (0.9 * s).max(0.8), ..Default::default() }, Transform::identity(), None);
        }
        let mut pb = PathBuilder::new();
        pb.push_circle(bx - size * 0.35, by - size * 0.35, size * 0.28);
        if let Some(path) = pb.finish() {
            ring.set_color(crate::draw::c(255, 255, 255, (a * 255.0) as u8));
            pm.fill_path(&path, &ring, FillRule::Winding, Transform::identity(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_water_light_repeats_without_a_seam() {
        let t = super::caustic_tile();
        let n = super::TILE;
        // (each edge row/column next to the one across: as close as two neighbours inside are)
        let step = |a: f32, b: f32| (a - b).abs();
        let inner: f32 = (0..n).map(|y| step(t[y * n + 1], t[y * n + 2])).sum::<f32>() / n as f32;
        let edge: f32 = (0..n).map(|y| step(t[y * n + n - 1], t[y * n])).sum::<f32>() / n as f32;
        assert!(edge < inner * 3.0 + 0.02, "seam {edge} vs {inner}");
        // (lines, not a wash: mostly dark, some bright)
        let bright = t.iter().filter(|v| **v > 0.5).count() as f32 / t.len() as f32;
        assert!(bright > 0.01 && bright < 0.35, "{bright}");
    }

    thread_local! { pub static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    /// a menu: a see-through panel, then a glass card, solid text, a soft shadow over it
    fn content(pm: &mut tiny_skia::PixmapMut) {
        use crate::draw::Painter;
        Painter::pill_plain(pm, 60.0, 80.0, 500.0, 300.0, 20.0, tiny_skia::Color::from_rgba8(235, 250, 255, 150));
        Painter::pill_plain(pm, 90.0, 120.0, 300.0, 24.0, 4.0, tiny_skia::Color::from_rgba8(10, 30, 50, 255));
        Painter::pill_plain(pm, 600.0, 500.0, 300.0, 200.0, 30.0, tiny_skia::Color::from_rgba8(0, 0, 0, 50));
    }

    // a kept menu's frame is the menu drawn whole with the sea, at the same moment
    #[test]
    fn kept_is_as_drawn() {
        ON.with(|c| c.set(true));
        let (w, h) = (1000u32, 800u32);
        let accent = tiny_skia::Color::from_rgba8(201, 184, 15, 255);
        let back = |pm: &mut tiny_skia::PixmapMut| crate::draw::Painter::pill_plain(pm, 4.0, 4.0, 992.0, 792.0, 28.0, tiny_skia::Color::from_rgba8(150, 215, 225, 215));
        let _menu = crate::draw::bubbly();
        for ms in [0u64, 1234, 98_765] {
            crate::finish::scan_at_for_tests(Some(ms));
            // (drawn whole: the background, the sea, what's on it)
            let mut whole = tiny_skia::Pixmap::new(w, h).unwrap();
            { let mut pm = whole.as_mut(); back(&mut pm); super::water(&mut pm, 4.0, 4.0, 992.0, 792.0, 28.0, 1.0, accent); content(&mut pm); }
            // (kept: drawn three ways, then the sea laid on)
            let mut pics = Vec::new();
            for mode in [crate::finish::ScanMode::Plain, crate::finish::ScanMode::White, crate::finish::ScanMode::Black] {
                let _m = crate::finish::scan_mode_for_tests(mode);
                let mut p = tiny_skia::Pixmap::new(w, h).unwrap();
                { let mut pm = p.as_mut(); back(&mut pm); super::water(&mut pm, 4.0, 4.0, 992.0, 792.0, 28.0, 1.0, accent); content(&mut pm); }
                pics.push(p.data().to_vec());
            }
            let keep = super::take_kept().expect("kept");
            let mut canvas = pics[0].clone();
            super::lay_kept(&keep, &mut canvas, &pics[1], &pics[2], w as usize);
            let (worst, off) = whole.data().iter().zip(&canvas).fold((0u8, 0usize), |(m, n), (a, b)| { let d = a.abs_diff(*b); (m.max(d), n + (d > 2) as usize) });
            assert!(worst <= 3, "at {ms} ms the kept frame is {worst} of 255 off ({off} values)");
            // (and the sea is there: something changed from the plain picture)
            assert!(pics[0] != canvas, "no sea at {ms} ms");
            // (the text is untouched)
            let i = ((130 * w + 200) * 4) as usize;
            assert_eq!(&canvas[i..i + 4], &pics[0][i..i + 4], "the text changed");
        }
        crate::finish::scan_at_for_tests(None);
        ON.with(|c| c.set(false));
    }

    #[test]
    fn a_kept_frame_is_quick() {
        ON.with(|c| c.set(true));
        let (w, h) = (2000u32, 1300u32);
        let mut plain = tiny_skia::Pixmap::new(w, h).unwrap();
        plain.fill(tiny_skia::Color::from_rgba8(150, 215, 225, 215));
        let _menu = crate::draw::bubbly();
        {
            let _m = crate::finish::scan_mode_for_tests(crate::finish::ScanMode::Plain);
            super::water(&mut plain.as_mut(), 0.0, 0.0, w as f32, h as f32, 22.0, 1.0, tiny_skia::Color::from_rgba8(201, 184, 15, 255));
        }
        let keep = super::take_kept().expect("kept");
        let white = vec![200u8; plain.data().len()];
        let black = vec![10u8; plain.data().len()];
        let mut canvas = plain.data().to_vec();
        let t0 = std::time::Instant::now();
        let mut copy = std::time::Duration::ZERO;
        for f in 0..10u64 {
            crate::finish::scan_at_for_tests(Some(f * 33));
            let c0 = std::time::Instant::now();
            canvas.copy_from_slice(plain.data());
            copy += c0.elapsed();
            super::lay_kept(&keep, &mut canvas, &white, &black, w as usize);
        }
        eprintln!("of which copying: {:.2} ms", copy.as_secs_f32() * 100.0);
        crate::finish::scan_at_for_tests(None);
        ON.with(|c| c.set(false));
        let ms = t0.elapsed().as_secs_f32() * 100.0;
        eprintln!("aqua kept frame 2000x1300: {ms:.2} ms");
        assert!(ms < 25.0, "{ms} ms");
    }
}
