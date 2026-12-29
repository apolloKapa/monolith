//! Frutiger Aero (the "aero" style): glossy, domed glass panels and controls lit like sky over
//! water. Everything here is drawn over what a panel or a card already filled, the way the other
//! styles' finishes are (finish.rs): a gradient, a white gloss over the top half with a crisp
//! lower edge, a light rim, and light coming up from the bottom, as on the glossy "gel" buttons
//! and sky-blue glass of the time (see `gloss`). Its strength is Settings → Styles → Reflections
//! (theme.aero.gloss).

use tiny_skia::{Color, PixmapMut};

/// the style's own settings
pub fn prefs() -> serde_json::Value { crate::settings::current()["theme"]["aero"].clone() }

/// Reflections (0 … 1.5, 1 as made)
pub fn gloss_k() -> f32 { prefs()["gloss"].as_f64().unwrap_or(1.0).clamp(0.0, 1.5) as f32 }

/// whether the style is on (and not stripped down by game mode)
pub fn on() -> bool { crate::draw::look().aero }

#[inline]
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// signed distance to a rounded box (negative inside)
#[inline]
fn sdf(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (qx, qy) = ((px - (x + hx)).abs() - (hx - r), (py - (y + hy)).abs() - (hy - r));
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// a premultiplied pixel (B, G, R, A) moved towards the colour `to` (straight, 0..1, canvas order)
/// by `a`: only where something is (light on the glass, never a new opaque box)
#[inline]
fn toward(d: &mut [u8], to: [f32; 3], a: f32) {
    if a <= 0.0 { return; }
    let al = d[3] as f32;
    if al <= 0.5 { return; }
    let a = a.min(1.0);
    for c in 0..3 {
        let v = d[c] as f32;
        d[c] = (v + (to[c] * al - v) * a).clamp(0.0, al) as u8;
    }
}

/// several `toward`s one after another, as one: a pixel times `k` and `to` of its opacity
struct Light { k: f32, to: [f32; 3] }
impl Default for Light { fn default() -> Light { Light { k: 1.0, to: [0.0; 3] } } }
impl Light {
    fn add(&mut self, to: [f32; 3], a: f32) {
        let a = a.clamp(0.0, 1.0);
        self.k *= 1.0 - a;
        for c in 0..3 { self.to[c] = self.to[c] * (1.0 - a) + to[c] * a; }
    }
    fn lay(&self, row: &mut [u8]) {
        let (k, t) = (self.k, self.to);
        for q in row.chunks_exact_mut(4) {
            let al = q[3] as f32;
            for c in 0..3 { q[c] = (q[c] as f32 * k + t[c] * al).min(al) as u8; }
        }
    }
}

#[inline]
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }

/// The Frutiger Aero finish on one shape at (x, y), `w` × `h` px, corner `r` (as it's drawn:
/// draw::corner_now, Roundness already in it), scale `s`, over its
/// flat fill; `k` how strong (cards 1, the big panels gentler), `accent` the style's blue. Made
/// the way the glossy buttons of the time were drawn, in four layers:
/// 1. a gradient down the shape: lighter at the top, deeper at the bottom;
/// 2. the gloss: a white highlight over the top half, set in a little from the edge, bright at
///    its top and ending in a crisp line across the middle;
/// 3. a light rim round the edge with a fine darker line inside it;
/// 4. light coming back up from the bottom edge.
/// A shape filled with a strong colour (the accent, the red of Off: a button that's on) is made a
/// gel button: cyan-white at the top, deep at the bottom. A pale one (a card, a panel) is made
/// sky glass: white at the top, a little of the accent at the bottom.
#[allow(clippy::too_many_arguments)]
pub fn gloss(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, k: f32, accent: Color) {
    let k = k * gloss_k();
    if k <= 0.01 || w < 6.0 || h < 6.0 { return; }
    let (l, t) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0));
    let key = ("gloss", [x - l as f32, y - t as f32, w, h, r, s, k, accent.red(), accent.green(), accent.blue(), crate::draw::look().smooth, crate::draw::look().noir as u8 as f32 + crate::draw::look().charcoal as u8 as f32].map(f32::to_bits));
    crate::kept::over(pm, key, (l, t, (x + w).ceil() as i32, (y + h).ceil() as i32), |pm| gloss_drawn(pm, x, y, w, h, r, s, k, accent));
}
#[allow(clippy::too_many_arguments)]
fn gloss_drawn(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, k: f32, accent: Color) {
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = ((x.floor() as i32).max(0), (y.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw), ((y + h).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    // (the shape's own edge, as its fill was drawn: continuous corners too. Measured as a plain
    // rounded box, the rim ran outside the fill at the corners and lit what was behind it)
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (mx, my) = (x + hx, y + hy);
    let sn = crate::draw::smooth_corner(r, hx.min(hy), crate::draw::look().smooth);
    let edge = |px: f32, py: f32| crate::draw::box_sdf(px, py, mx, my, hx, hy, r, false, sn);
    // (the shell's colours are kept as the canvas takes them, blue first: draw::c)
    let acc = [accent.red(), accent.green(), accent.blue()];
    let data = pm.data_mut();
    // what it's laid on: the fill, read at the shape's middle
    let (sx, sy) = (((x + w / 2.0) as i32).clamp(0, cw - 1), ((y + h / 2.0) as i32).clamp(0, ch - 1));
    let si = (sy * cw + sx) as usize * 4;
    let sa = data[si + 3] as f32;
    let base = if sa > 20.0 { [data[si] as f32 / sa, data[si + 1] as f32 / sa, data[si + 2] as f32 / sa] } else { [1.0, 0.94, 0.85] };
    let (mx, mn) = (base[0].max(base[1]).max(base[2]), base[0].min(base[1]).min(base[2]));
    let gel = sa > 140.0 && mx > 0.3 && (mx - mn) / mx.max(0.01) > 0.45;
    let big = h > 150.0 * s;
    // (a dark fill, the style in dark mode: its words are light, and the white gloss over the top
    // half hid them; there it's glass at night, a faint sheen)
    let night = sa > 140.0 && 0.0722 * base[0] + 0.7152 * base[1] + 0.2126 * base[2] < 0.34 && 0.7152 * accent.green() + 0.2126 * accent.blue() + 0.0722 * accent.red() > 0.0722 * base[0] + 0.7152 * base[1] + 0.2126 * base[2] + 0.08;
    // (Dark Aero: its fills are black or silver, and shine in their own way)
    if crate::draw::look().noir && sa > 20.0 && mx < 0.42 { return black_glass(data, (cw, x0, y0, x1, y1), (y, h), s, k.min(1.2), (big, crate::draw::look().charcoal), &edge); }
    let kk = k.min(1.0) * if night { 0.24 } else { 1.0 };
    // (canvas order: blue first)
    let white = [1.0f32, 1.0, 1.0];
    let cyan = [1.0f32, 0.93, 0.45];
    let (top, bottom, g_top, g_bot) = if gel { (mix3(base, cyan, 0.5), [base[0] * 0.8, base[1] * 0.62, base[2] * 0.5], 0.95, 0.9) }
        else { (white, mix3(base, acc, 0.55), if big { 0.42 } else { 0.5 }, if big { 0.42 } else { 0.34 }) };
    // the gloss: set in from the edge, over the top half (a band at most so tall on a big panel)
    let m = (h * 0.07).clamp(1.2 * s, 3.5 * s);
    let band_h = if big { 40.0 * s } else { (h * 0.5 - m).max(2.0) };
    let (bx, by, bw) = (x + m, y + m, w - 2.0 * m);
    let br = (r - m).max(1.0).min(band_h / 2.0).min(bw / 2.0);
    let (b_hi, b_lo) = if gel { (0.62, 0.14) } else if big { (0.5, 0.06) } else { (0.66, 0.1) };
    let rim_w = 1.25 * s;
    let rim = if gel { mix3(mix3(base, cyan, 0.7), white, 0.45) } else { white };
    let line = if gel { [base[0] * 0.55, base[1] * 0.45, base[2] * 0.4] } else { mix3(base, acc, 0.75) };
    let glow_h = (h * 0.32).min(46.0 * s).max(1.0);
    let glow = if gel { mix3(base, cyan, 0.7) } else { mix3(white, acc, 0.35) };
    let fine = h >= 16.0 * s && w >= 16.0 * s;
    let side = r.max(sn.0).max(m + br).max(2.0 * rim_w + 0.5) + 1.0;
    for py in y0..y1 {
        let yc = py as f32 + 0.5;
        let row = (py * cw) as usize * 4;
        let t = ((yc - y) / h).clamp(0.0, 1.0);
        let (up, down) = ((1.0 - 2.0 * t).max(0.0), (2.0 * t - 1.0).max(0.0));
        // (past the corners and the rim at the sides, a row is the same all along: how it's lit is
        // worked out once (row_light) and laid on it in one go. A card's every pixel was measured
        // against its corners, and Settings took 30 ms a picture)
        let mid = (((x + side).ceil() as i32).max(x0), ((x + w - side).floor() as i32).min(x1));
        let mid = if mid.1 - mid.0 >= 8 { mid } else { (x1, x1) };
        if mid.0 < mid.1 {
            let mut l = Light::default();
            let xc = x + w / 2.0;
            if edge(xc, yc) <= 0.5 {
                l.add(top, up.powf(1.2) * g_top * kk);
                l.add(bottom, down.powf(1.2) * g_bot * kk);
                let fb = (y + h - yc) / glow_h;
                if fb < 1.0 { l.add(glow, (1.0 - fb).powi(2) * if gel { 0.5 } else { 0.22 } * kk); }
                if yc < by + band_h + 1.0 {
                    let db = sdf(xc, yc, bx, by, bw, band_h, br);
                    if db < 0.6 { l.add(white, smooth(0.6, -0.6, db) * (b_hi + (b_lo - b_hi) * ((yc - by) / band_h).clamp(0.0, 1.0)) * kk); }
                }
                let inner = (yc - y).min(y + h - yc);
                if inner < rim_w + 0.5 { l.add(rim, smooth(rim_w + 0.5, rim_w - 0.5, inner) * if gel { 0.9 } else { 0.85 - 0.3 * t } * kk); }
                else if fine && inner < 2.0 * rim_w + 0.5 { l.add(line, smooth(2.0 * rim_w + 0.5, 2.0 * rim_w - 0.5, inner) * if gel { 0.45 } else { 0.22 } * kk); }
                l.lay(&mut data[row + mid.0 as usize * 4..row + mid.1 as usize * 4]);
            }
        }
        for px in (x0..mid.0).chain(mid.1..x1) {
            let xc = px as f32 + 0.5;
            let d = edge(xc, yc);
            // (only where the fill is, by its own measure: a pixel it left alone stays so)
            if ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32 == 0 { continue; }
            let i = row + px as usize * 4;
            let q = &mut data[i..i + 4];
            // 1. the gradient
            toward(q, top, up.powf(1.2) * g_top * kk);
            toward(q, bottom, down.powf(1.2) * g_bot * kk);
            // 4. light from the bottom edge
            let fb = (y + h - yc) / glow_h;
            if fb < 1.0 { toward(q, glow, (1.0 - fb).powi(2) * if gel { 0.5 } else { 0.22 } * kk); }
            // 2. the gloss
            if yc < by + band_h + 1.0 {
                let db = sdf(xc, yc, bx, by, bw, band_h, br);
                if db < 0.6 {
                    let cov = smooth(0.6, -0.6, db);
                    let f = ((yc - by) / band_h).clamp(0.0, 1.0);
                    toward(q, white, cov * (b_hi + (b_lo - b_hi) * f) * kk);
                }
            }
            // 3. the rim, and the fine line inside it
            let inner = -d;
            if inner < rim_w + 0.5 {
                toward(q, rim, smooth(rim_w + 0.5, rim_w - 0.5, inner) * if gel { 0.9 } else { 0.85 - 0.3 * t } * kk);
            } else if fine && inner < 2.0 * rim_w + 0.5 {
                toward(q, line, smooth(2.0 * rim_w + 0.5, 2.0 * rim_w - 0.5, inner) * if gel { 0.45 } else { 0.22 } * kk);
            }
        }
    }
}

/// Dark Aero's black glass: a sheen over the top half that ends in a crisp line, black under it
/// (a big panel: a band of light across it, as on the start menus of the time), a silver edge,
/// bright at the top, with a black line inside it. In light mode it's `charcoal`, with a full sheen; in
/// dark mode true black, with hardly any
#[allow(clippy::too_many_arguments)]
fn black_glass(data: &mut [u8], (cw, x0, y0, x1, y1): (i32, i32, i32, i32, i32), (y, h): (f32, f32), s: f32, k: f32, (big, charcoal): (bool, bool), edge: &dyn Fn(f32, f32) -> f32) {
    let (silver, black) = ([0.96f32, 0.93, 0.9], [0.0f32; 3]);
    let rim_w = 1.1 * s;
    // (gentler on a card, whose words lie across the line, than on a button)
    let card = 1.0 - 0.5 * smooth(44.0 * s, 80.0 * s, h);
    let line = if big { (h * 0.42).min(210.0 * s) } else { h * 0.5 };
    for py in y0..y1 {
        let yc = py as f32 + 0.5;
        let (d0, t) = (yc - y, ((yc - y) / h).clamp(0.0, 1.0));
        let above = smooth(line + 0.6, line - 0.6, d0);
        let f = (d0 / line).clamp(0.0, 1.0);
        let (shine, dim) = if big {
            // (the band: bright at its crisp top, gone a little further down)
            let below = ((d0 - line) / (90.0 * s).min(h * 0.4)).clamp(0.0, 1.0);
            (if charcoal { 0.1 * (1.0 - (d0 / (34.0 * s)).min(1.0)) * above + 0.13 * (1.0 - below).powf(1.6) * (1.0 - above) } else { 0.035 * (1.0 - (d0 / (22.0 * s)).min(1.0)) * above + 0.045 * (1.0 - below).powf(2.4) * (1.0 - above) }, 0.3 * f * above)
        } else { (if charcoal { 0.24 - 0.12 * f } else { 0.13 - 0.09 * f } * card * above + if charcoal { 0.05 } else { 0.02 } * ((t - 0.75) * 4.0).max(0.0), 0.34 * card * (1.0 - above) * (1.0 - ((t - 0.5) * 1.4).max(0.0))) };
        for px in x0..x1 {
            let d = edge(px as f32 + 0.5, yc);
            if ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32 == 0 { continue; }
            let i = ((py * cw + px) * 4) as usize;
            let q = &mut data[i..i + 4];
            if dim > 0.0 { toward(q, black, dim * k); }
            if shine > 0.0 { toward(q, silver, shine * k); }
            let inner = -d;
            if inner < rim_w + 0.5 { toward(q, silver, smooth(rim_w + 0.5, rim_w - 0.5, inner) * (0.5 - 0.3 * t) * k.min(1.0)); }
            else if inner < 2.0 * rim_w + 0.5 { toward(q, black, smooth(2.0 * rim_w + 0.5, 2.0 * rim_w - 0.5, inner) * 0.5 * k.min(1.0)); }
        }
    }
}

/// a little glass bubble (a ring with a lit crescent and a speck of highlight) at (cx, cy), radius
/// `r` px, `a` how visible, over what's there (premultiplied); used by the ambient layer, the menus'
/// way in and the lock's
pub fn bubble(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, a: f32, tint: [f32; 3]) {
    if r < 0.8 || a <= 0.01 { return; }
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = (((cx - r - 1.0).floor() as i32).max(0), ((cy - r - 1.0).floor() as i32).max(0), ((cx + r + 1.0).ceil() as i32).min(cw), ((cy + r + 1.0).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    let data = pm.data_mut();
    let rim_w = (r * 0.12).max(1.0);
    for py in y0..y1 {
        for px in x0..x1 {
            let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            if d > r + 0.5 { continue; }
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            // (thin, light rim; the body nearly clear with a faint tint; lit up and to the left)
            let rim = smooth(r - rim_w * 2.5, r - 0.2, d) * 0.55;
            let body = 0.06;
            let (nx, ny) = (dx / r.max(1.0), dy / r.max(1.0));
            let crescent = (smooth(0.35, 0.9, -(nx * 0.6 + ny * 0.8)) * smooth(r * 0.95, r * 0.6, d)) * 0.35;
            let spec = smooth(r * 0.22, r * 0.08, ((dx + r * 0.38).powi(2) + (dy + r * 0.42).powi(2)).sqrt()) * 0.9;
            let w = ((rim + crescent + spec).min(1.0)) * a * cov;
            let t = body * a * cov;
            let i = (py * cw + px) as usize * 4;
            let p = &mut data[i..i + 4];
            // (white light and a tint, laid over: premultiplied "over")
            let src_a = (w + t).min(1.0);
            if src_a <= 0.0 { continue; }
            for c in 0..3 {
                let sc = (255.0 * w + tint[c] * 255.0 * t).min(255.0);
                p[c] = (sc + p[c] as f32 * (1.0 - src_a)).min(255.0) as u8;
            }
            p[3] = (src_a * 255.0 + p[3] as f32 * (1.0 - src_a)).min(255.0) as u8;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Dark Aero's black glass keeps to its shape, stays dark enough for light words, and is lit at its edge
    #[test]
    fn black_glass_is_dark_and_stays_inside() {
        for (big, charcoal) in [(false, false), (true, false), (false, true), (true, true)] {
            let (w, h) = (120i32, 60i32);
            let mut d = vec![0u8; (w * h * 4) as usize];
            let inside = |x: f32, y: f32| ((x - 60.0).abs() - 50.0).max((y - 30.0).abs() - 25.0);
            for y in 0..h { for x in 0..w { if inside(x as f32 + 0.5, y as f32 + 0.5) < 0.0 { d[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[26, 24, 22, 255]); } } }
            super::black_glass(&mut d, (w, 0, 0, w, h), (5.0, 50.0), 1.0, 1.0, (big, charcoal), &inside);
            for y in 0..h { for x in 0..w {
                let (q, e) = (&d[((y * w + x) * 4) as usize..][..4], inside(x as f32 + 0.5, y as f32 + 0.5));
                assert!(q[..3].iter().all(|b| *b <= q[3]), "{x},{y}: {q:?}");
                if e > 0.6 { assert_eq!(q, [0; 4], "{x},{y}"); }
                if e < -4.0 { assert!(q[1] < 90, "{x},{y}: {q:?}"); }
            } }
            assert!(d[((5 * w + 60) * 4 + 1) as usize] > 110);
        }
    }
    /// the gloss lightens what's under it and never reaches outside the shape or makes an empty
    /// pixel solid
    #[test]
    fn gloss_stays_inside() {
        let mut pix = tiny_skia::Pixmap::new(120, 80).unwrap();
        // (a shape filled in the middle only)
        let fill = tiny_skia::Color::from_rgba8(30, 80, 140, 255).premultiply();
        for y in 10..70 { for x in 10..110 { let i = (y * 120 + x) * 4; let d = pix.data_mut(); d[i] = (fill.blue() * 255.0) as u8; d[i + 1] = (fill.green() * 255.0) as u8; d[i + 2] = (fill.red() * 255.0) as u8; d[i + 3] = 255; } }
        let before = pix.data().to_vec();
        gloss(&mut pix.as_mut(), 10.0, 10.0, 100.0, 60.0, 12.0, 1.0, 1.0, Color::from_rgba8(220, 160, 30, 255));
        let after = pix.data();
        let mut lit = 0;
        for i in (0..after.len()).step_by(4) {
            if before[i + 3] == 0 { assert_eq!(&after[i..i + 4], &[0, 0, 0, 0], "gloss outside the shape at {}", i / 4); continue; }
            for c in 0..3 { assert!(after[i + c] <= after[i + 3]); }
            if after[i + 2] > before[i + 2] { lit += 1; }
        }
        assert!(lit > 1000, "the dome lit too little ({lit})");
        // (the top brighter than the bottom middle)
        let at = |x: usize, y: usize| after[(y * 120 + x) * 4 + 2];
        assert!(at(60, 14) > at(60, 60));
    }

    /// The gloss stays on its card: a card over something solid (a piece of Settings over the
    /// forest), its corners as they're drawn (continuous, Roundness in them). What the card's fill
    /// didn't touch, the gloss doesn't either: its rim lit a crescent of the forest at each corner
    #[test]
    fn gloss_keeps_to_the_cards_own_corners() {
        for (w, h, r) in [(300.0f32, 180.0f32, 18.0f32), (300.0, 180.0, 42.0), (120.0, 64.0, 26.0), (260.5, 90.25, 30.0)] {
            let mut pix = tiny_skia::Pixmap::new(360, 240).unwrap();
            // (white under a black card: the faintest touch of the card shows)
            for q in pix.data_mut().chunks_exact_mut(4) { q.copy_from_slice(&[255, 255, 255, 255]); }
            let ground = pix.data().to_vec();
            crate::draw::Painter::pill_plain(&mut pix.as_mut(), 20.3, 20.0, w, h, r, Color::from_rgba8(0, 0, 0, 255));
            let filled = pix.data().to_vec();
            gloss_drawn(&mut pix.as_mut(), 20.3, 20.0, w, h, crate::draw::corner_now(r, w, h), 1.0, 1.0, Color::from_rgba8(220, 160, 30, 255));
            let after = pix.data();
            let (mut out, mut lit) = (0, 0);
            for i in (0..after.len()).step_by(4) {
                if filled[i..i + 4] == ground[i..i + 4] { if after[i..i + 4] != ground[i..i + 4] { out += 1; } } else if after[i..i + 4] != filled[i..i + 4] { lit += 1; }
            }
            assert_eq!(out, 0, "{w}x{h} corner {r}: the gloss lit {out} pixels the card isn't on");
            assert!(lit > 1000, "{w}x{h}: the gloss lit too little ({lit})");
        }
    }

    /// a card's middle lit a row at a time looks as it did lit pixel by pixel (its own sides do still)
    #[test]
    fn a_row_is_lit_as_its_pixels() {
        for fill in [[140u8, 80, 30, 255], [90, 90, 90, 200], [250, 250, 250, 255], [30, 200, 240, 255]] {
            let mut a = tiny_skia::Pixmap::new(300, 120).unwrap();
            for q in a.data_mut().chunks_exact_mut(4) { q.copy_from_slice(&fill); }
            // (the same card as wide as its two ends: every one of its pixels measured)
            let mut b = tiny_skia::Pixmap::new(300, 120).unwrap();
            b.data_mut().copy_from_slice(a.data());
            let acc = Color::from_rgba8(220, 160, 30, 255);
            gloss(&mut a.as_mut(), 5.0, 5.0, 280.0, 100.0, 14.0, 1.0, 1.0, acc);
            gloss(&mut b.as_mut(), 5.0, 5.0, 38.0, 100.0, 14.0, 1.0, 1.0, acc);
            for y in 0..120usize { for c in 0..4 {
                let (p, q) = (a.data()[(y * 300 + 145) * 4 + c] as i32, b.data()[(y * 300 + 24) * 4 + c] as i32);
                assert!((p - q).abs() <= 4, "row {y} channel {c}: {p} and {q} on {fill:?}");
            } }
        }
    }
}
