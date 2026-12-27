//! The Manga style: a page of manga. White paper with inked edges drawn by a pen that presses
//! harder here and softer there, screentone fading in from a panel's corner, focus lines on the big
//! ones, and menus that print in dot by dot and break up into tone again. The widgets' Manga looks
//! (wmanga.rs) are where it comes from. Everything takes the shell's own colours: black on white as
//! the style has them, a dark page with white ink in dark mode, any colour theme's as a print of it.

use tiny_skia::{Color, PixmapMut};

/// the style's on (and game mode hasn't stripped it down)
pub fn on() -> bool { crate::draw::look().manga }

/// how hard the pen presses at (x, y): a share of the line's width, 0.55 … 1.3, changing slowly along
/// it and the same at the same place, so nothing jitters when it's drawn again
#[inline]
pub fn press(x: f32, y: f32, s: f32) -> f32 {
    let t = (x * 0.83 + y * 0.61) / (46.0 * s);
    let u = (x * 0.37 - y * 0.92) / (19.0 * s);
    0.93 + 0.25 * (t * std::f32::consts::TAU).sin() + 0.12 * (u * std::f32::consts::TAU + 1.3).sin()
}

/// a pixel towards the ink `to` (canvas order, 0…1) by `a`, only as solid as it is already
#[inline]
fn ink(d: &mut [u8], to: [f32; 3], a: f32) {
    if a <= 0.004 || d[3] == 0 { return; }
    let al = d[3] as f32;
    for c in 0..3 { d[c] = (d[c] as f32 + (to[c] * al - d[c] as f32) * a).round().clamp(0.0, al) as u8; }
}

thread_local! {
    /// the fills printed as screentone (a tile that's on, what's picked), each with its paper and its dots
    static TONES: std::cell::Cell<[([u8; 4], [u8; 4], [u8; 4]); 2]> = const { std::cell::Cell::new([([0; 4], [0; 4], [0; 4]); 2]) };
}
/// told the shell's colours, whenever they change
pub fn tones(c: &crate::palette::Colors) {
    let b = |c: Color| { let c = c.premultiply().to_color_u8(); [c.red(), c.green(), c.blue(), c.alpha()] };
    let paper = crate::draw::c(c.card.0, c.card.1, c.card.2, 255);
    TONES.with(|t| t.set(["primary_container", "secondary_container"].map(|n| {
        let f = c.m(n, (c.card.0, c.card.1, c.card.2), 1.0);
        (b(f), b(crate::draw::lerp(f, paper, 0.45)), b(crate::draw::lerp(f, c.text, 0.10)))
    })));
}
/// a box just filled with one of those colours: its flat fill made paper with dots on it (its soft
/// edge stays as it is)
pub fn tone(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, col: Color) {
    if w < 26.0 || h < 18.0 || col.alpha() < 0.999 { return; }
    let p = col.premultiply().to_color_u8();
    let fill = [p.red(), p.green(), p.blue(), p.alpha()];
    let Some((_, paper, dot)) = TONES.with(|t| t.get()).into_iter().find(|t| t.0 == fill && t.0 != t.1) else { return };
    // (the dots keep to a grid of 6 px over the whole menu: where on it is part of what it goes by)
    let (l, t) = ((x as i32).max(0), (y as i32).max(0));
    let key = ("tone", (x - l as f32).to_bits(), (y - t as f32).to_bits(), w.to_bits(), h.to_bits(), l % 6, t % 6, fill, paper, dot);
    crate::kept::over(pm, key, (l, t, (x + w).ceil() as i32, (y + h).ceil() as i32), |pm| tone_drawn(pm, x, y, w, h, fill, paper, dot));
}
#[allow(clippy::too_many_arguments)]
fn tone_drawn(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, fill: [u8; 4], paper: [u8; 4], dot: [u8; 4]) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = ((x as i32).max(0), ((x + w).ceil() as i32).min(cw));
    // (one tile of the pattern, 6 px: a dot in its middle and one at its corners, at eight sizes. On
    // a card the dots grow towards the bottom right, as a page's own do: words stand on bare paper)
    let covers: [[[u32; 6]; 6]; 8] = std::array::from_fn(|n| std::array::from_fn(|j| std::array::from_fn(|i| {
        let (a, b) = (i as f32 + 0.5, j as f32 + 0.5);
        let d = [(3.0, 3.0), (0.0, 0.0), (6.0, 0.0), (0.0, 6.0), (6.0, 6.0f32)].iter().map(|q: &(f32, f32)| (a - q.0).hypot(b - q.1)).fold(f32::MAX, f32::min);
        ((n as f32 * 0.25 + 0.5 - d).clamp(0.0, 1.0) * 256.0) as u32
    })));
    let data = pm.data_mut();
    for yy in (y as i32).max(0)..((y + h).ceil() as i32).min(ch) {
        let v = (yy as f32 - y) / h;
        for xx in x0..x1 {
            let i = ((yy * cw + xx) * 4) as usize;
            let d = &mut data[i..i + 4];
            if d != fill { continue; }
            let t = (xx as f32 - x) / w * 0.7 + v * 0.3;
            let k = covers[(((t - 0.42) / 0.5).clamp(0.0, 1.0) * 7.0) as usize][yy as usize % 6][xx as usize % 6];
            for c in 0..3 { d[c] = ((paper[c] as u32 * (256 - k) + dot[c] as u32 * k) >> 8) as u8; }
        }
    }
}

/// a menu's page: screentone from its bottom right corner, dots shrinking as they go, and on a big
/// one focus lines running in from its top right. Over its fill, under what's on it
#[allow(clippy::too_many_arguments)]
pub fn page(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, col: Color) {
    if w < 40.0 * s || h < 24.0 * s { return; }
    let key = ("page", [x, y, w, h, s, col.red(), col.green(), col.blue(), col.alpha()].map(f32::to_bits));
    crate::kept::over(pm, key, (x.floor() as i32 - 1, y.floor() as i32 - 1, (x + w).ceil() as i32 + 1, (y + h).ceil() as i32 + 1), |pm| page_drawn(pm, x, y, w, h, s, col));
}
#[allow(clippy::too_many_arguments)]
fn page_drawn(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, col: Color) {
    let to = [col.red(), col.green(), col.blue()];
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let reach = (w.min(h * 1.6) * 0.62).min(420.0 * s);
    // ── the screentone, a dot at a time: only the pixels of dots are looked at
    let step = 6.0 * s;
    let (px, py) = (x + w, y + h);
    let data = pm.data_mut();
    let rows = (reach / (step * 0.5)) as i32 + 1;
    for r in 0..rows {
        let dy = py - r as f32 * step * 0.5;
        for q in 0..(reach / step) as i32 + 1 {
            let dx = px - (q as f32 + if r % 2 == 1 { 0.5 } else { 0.0 }) * step;
            let k = 1.0 - ((px - dx).hypot(py - dy)) / reach;
            if k <= 0.08 { break; }
            let rad = 2.1 * s * k.powf(0.8);
            let (x0, x1) = (((dx - rad - 1.0) as i32).max(x as i32).max(0), ((dx + rad + 2.0) as i32).min((x + w) as i32).min(cw));
            for yy in ((dy - rad - 1.0) as i32).max(y as i32).max(0)..((dy + rad + 2.0) as i32).min((y + h) as i32).min(ch) {
                for xx in x0..x1 {
                    let d = (xx as f32 + 0.5 - dx).hypot(yy as f32 + 0.5 - dy);
                    let i = ((yy * cw + xx) * 4) as usize;
                    ink(&mut data[i..i + 4], to, (rad + 0.5 - d).clamp(0.0, 1.0) * 0.22);
                }
            }
        }
    }
    // ── the focus lines: thin wedges out of the top right corner, each its own length
    if w < 300.0 * s || h < 220.0 * s { return; }
    let (cx, cy) = (x + w * 0.38, y + h * 0.62);
    let far = (x + w - cx).hypot(cy - y);
    let mut pb = tiny_skia::PathBuilder::new();
    for i in 0..26 {
        let n = crate::fx::hash(i, 7, 0x4D41);
        let t = -(0.10 + 1.02 * (i as f32 + 0.7 * n) / 26.0);
        let near = far * (0.80 + 0.17 * crate::fx::hash(i, 3, 0x4E47));
        let half = 0.0022 + 0.0045 * crate::fx::hash(i, 5, 0x4741);
        let at = |t: f32, d: f32| (cx + t.cos() * d, cy + t.sin() * d);
        let (a, b, c) = (at(t - half, far * 1.25), at(t + half, far * 1.25), at(t, near));
        pb.move_to(a.0, a.1); pb.line_to(b.0, b.1); pb.line_to(c.0, c.1); pb.close();
    }
    let Some(path) = pb.finish() else { return };
    // (kept inside the panel: laid only on what's already solid there)
    let mut paint = tiny_skia::Paint { anti_alias: true, blend_mode: tiny_skia::BlendMode::SourceAtop, ..Default::default() };
    let mut c = col; c.set_alpha(col.alpha() * 0.13); paint.set_color(c);
    pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}

/// a menu's picture printed: halftone dots that grow from the top left until they meet, a rim of ink
/// on each as it lands; `going`, it breaks up into tone the same way and is gone
pub fn print(src: &[u8], dst: &mut [u8], w: usize, h: usize, p: f32, going: bool, s: f32) {
    let row = w * 4;
    let p = if going { 1.0 - p } else { p };
    if p >= 1.0 { dst[..h * row].copy_from_slice(&src[..h * row]); return; }
    if p <= 0.0 { dst[..h * row].fill(0); return; }
    let ink = crate::fx::colors().text.map(|c| (c * 255.0) as u32);
    let half = ((6.5 * s).round() as usize).max(3);
    let cell = half * 2;
    let (span, soft) = ((w as f32 + h as f32 * 0.8).max(1.0), 0.42);
    // (each dot's own moment, by how far down the page's diagonal it stands: a straight slope)
    let slope = 1.0 / (span * soft);
    let start = p * (1.0 + soft) / soft;
    let most = cell as f32 * 0.54;
    // the dots stand on a grid turned 45°, the same in every cell: how far each of its pixels is from
    // its nearest dot, and how much sooner or later than the pixel's own moment that dot's is
    let spot: Vec<(f32, f32)> = (0..cell * cell).map(|i| {
        let (x, y, c, m) = ((i % cell) as f32 + 0.5, (i / cell) as f32 + 0.5, cell as f32, half as f32);
        [(0.0, 0.0), (c, 0.0), (0.0, c), (c, c), (m, m)].iter().map(|q: &(f32, f32)| ((x - q.0).hypot(y - q.1), ((x - q.0) + (y - q.1) * 0.8) * slope))
            .fold((f32::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a })
    }).collect();
    let ink = ink.map(|v| v as f32 / 255.0);
    crate::fx::rows(dst, row, h, |y, d| {
        let sr = &src[y * row..(y + 1) * row];
        let line = &spot[(y % cell) * cell..(y % cell + 1) * cell];
        let at = start - (y as f32 + 0.5) * 0.8 * slope;
        // (what's all there yet, then the dots that grow, then what's still to come)
        let reach = cell as f32 * 1.4 * slope;
        let edge = |k: f32| ((at - k) / slope).clamp(0.0, w as f32) as usize;
        let (a, b) = (edge(1.0 + reach), edge(-reach));
        d[..a * 4].copy_from_slice(&sr[..a * 4]);
        d[b * 4..].fill(0);
        for (x, (o, i)) in d[a * 4..b * 4].chunks_exact_mut(4).zip(sr[a * 4..b * 4].chunks_exact(4)).enumerate() {
            let x = a + x;
            let (near, off) = line[x % cell];
            let k = at - (x as f32 + 0.5) * slope;
            let r = (k + off).clamp(0.0, 1.0) * most;
            let cov = (r + 0.5 - near).clamp(0.0, 1.0);
            // (its rim in ink, gone as the dot's full)
            let rim = (near - (r - 1.8 * s)).clamp(0.0, 1.0) * (1.0 - k).clamp(0.0, 1.0) * cov;
            let (keep, rim) = ((cov - rim) * 256.0, rim * i[3] as f32);
            for c in 0..3 { o[c] = ((i[c] as f32 * keep) as i32 >> 8) as u8 + (ink[c] * rim) as u8; }
            o[3] = ((i[3] as f32 * cov * 256.0) as i32 >> 8) as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_prints_the_whole_picture() {
        let (w, h) = (260usize, 90usize);
        let src: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 }).collect();
        let mut dst = vec![9u8; w * h * 4];
        super::print(&src, &mut dst, w, h, 0.0, false, 1.5);
        assert!(dst.iter().all(|b| *b == 0));
        let mut last = 0u64;
        for i in 1..=10 {
            super::print(&src, &mut dst, w, h, i as f32 / 10.0, false, 1.5);
            let sum: u64 = dst.chunks_exact(4).map(|q| q[3] as u64).sum();
            assert!(sum > last, "more of it at each step: {i}");
            assert!(dst.chunks_exact(4).all(|q| q[0] <= q[3] && q[1] <= q[3] && q[2] <= q[3]));
            last = sum;
        }
        assert_eq!(src, dst);
        super::print(&src, &mut dst, w, h, 1.0, true, 1.5);
        assert!(dst.iter().all(|b| *b == 0));
    }
    // (the page's marks only darken what's there: nothing drawn outside the panel's shape)
    #[test]
    fn the_page_stays_in_its_panel() {
        let mut m = tiny_skia::Pixmap::new(600, 400).unwrap();
        crate::draw::Painter::pill_plain(&mut m.as_mut(), 20.0, 20.0, 560.0, 360.0, 20.0, tiny_skia::Color::WHITE);
        let was = m.clone();
        super::page(&mut m.as_mut(), 20.0, 20.0, 560.0, 360.0, 1.0, tiny_skia::Color::BLACK);
        assert!(was.data().chunks_exact(4).zip(m.data().chunks_exact(4)).all(|(a, b)| a[3] == b[3]));
        assert!(was.data() != m.data());
    }
    #[test]
    #[ignore]
    fn manga_times() {
        let (w, h) = (1500usize, 1050usize);
        let src = vec![200u8; w * h * 4];
        let mut dst = vec![0u8; w * h * 4];
        let t = std::time::Instant::now();
        for i in 1..10 { super::print(&src, &mut dst, w, h, i as f32 / 10.0, false, 1.5); }
        eprintln!("print {:.2} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 9.0);
        let mut m = tiny_skia::Pixmap::new(w as u32, h as u32).unwrap(); m.fill(tiny_skia::Color::WHITE);
        let t = std::time::Instant::now();
        super::page(&mut m.as_mut(), 0.0, 0.0, w as f32, h as f32, 1.5, tiny_skia::Color::BLACK);
        eprintln!("page {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
}
