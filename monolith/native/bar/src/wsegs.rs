//! The Segments looks: a card cut into blocks a hair apart, round where they meet the card's own
//! corners and nearly square where they meet each other. The clock (hours, minutes, the day and
//! the date), You (the picture, the name, Lock and the power keys) and System usage (four blocks
//! filling from the bottom).

use crate::i18n::Caps as _;
use crate::draw::Painter;
use crate::faces::{alpha, fill, inks, plate, plate_r, Buttons, Now};
use crate::wfaces::{icon, lh};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Transform};

/// a box with a corner of its own at each end: top left, top right, bottom right, bottom left
fn shape(x: f32, y: f32, w: f32, h: f32, r: [f32; 4]) -> Option<tiny_skia::Path> {
    if !(w > 0.0 && h > 0.0) { return None; }
    let lim = w.min(h) / 2.0;
    let r = r.map(|v| v.max(0.0).min(lim));
    // (how far a corner's curve pulls in: a quarter circle as one curve)
    let k = |v: f32| v * (1.0 - 0.5523);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r[0], y);
    pb.line_to(x + w - r[1], y); pb.cubic_to(x + w - k(r[1]), y, x + w, y + k(r[1]), x + w, y + r[1]);
    pb.line_to(x + w, y + h - r[2]); pb.cubic_to(x + w, y + h - k(r[2]), x + w - k(r[2]), y + h, x + w - r[2], y + h);
    pb.line_to(x + r[3], y + h); pb.cubic_to(x + k(r[3]), y + h, x, y + h - k(r[3]), x, y + h - r[3]);
    pb.line_to(x, y + r[0]); pb.cubic_to(x, y + k(r[0]), x + k(r[0]), y, x + r[0], y);
    pb.close();
    pb.finish()
}
pub(crate) fn seg(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: [f32; 4], col: Color) {
    if col.alpha() <= 0.0 { return; }
    if let Some(path) = shape(x, y, w, h, r) { fill(pm, &path, col); }
}

/// the blocks' corners for a card whose own is `card` (px), its blocks `margin` in: the one on
/// the card's side (the card's, less the margin, so the two run alongside), and where blocks meet
pub(crate) fn corners(card: f32, margin: f32, z: f32) -> (f32, f32) {
    if crate::draw::look().square { return (0.0, 0.0); }
    let out = (card - margin).max(2.0 * z);
    (out, (out * 0.45).clamp(1.5 * z, 5.0 * z).min(out))
}

/// what's written on `col`: dark on a light colour, light on a dark one
pub(crate) fn ink_on(col: Color) -> Color {
    let l = 0.2126 * col.red() + 0.7152 * col.green() + 0.0722 * col.blue();
    if l > 0.55 { Color::from_rgba8(0x15, 0x16, 0x1a, 255) } else { Color::WHITE }
}
/// a block's own shade on its card: the ink, faint (it follows the card, solid or see-through)
fn tile(ink: Color, hover: bool) -> Color { alpha(ink, if hover { 0.12 } else { 0.06 }) }

// ── the clock ──

/// Segments: the hours and the minutes a block each (the minutes in the accent), the day over the
/// date in a column beside them
pub fn clock(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let base = crate::draw::themed(26.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let z = (w / 340.0).min(h / 128.0).max(0.05);
    let (m, g) = (10.0 * z, 3.0 * z);
    let (ro, ri) = corners(plate_r(n.o, base, w / s, h / s) * s, m, z);
    let (main, accent, subc) = inks(p, n);
    let on = if crate::faces::opt_str(n.o, "accentColor", "").is_empty() { p.colors.ink } else { ink_on(accent) };
    let side = (92.0 * z).min((w - 2.0 * m) * 0.3);
    let (bw, bh) = ((w - 2.0 * m - side - 2.0 * g) / 2.0, h - 2.0 * m);
    seg(pm, m, m, bw, bh, [ro, ri, ri, ro], tile(main, false));
    seg(pm, m + bw + g, m, bw, bh, [ri; 4], accent);
    let (sx, sh) = (m + 2.0 * (bw + g), (bh - g) / 2.0);
    seg(pm, sx, m, side, sh, [ri, ro, ri, ri], tile(main, false));
    seg(pm, sx, m + sh + g, side, sh, [ri, ri, ro, ri], tile(main, false));
    // (the digits: as big as a block takes)
    let (hh, mm) = (format!("{:02}", n.hms.0), format!("{:02}", n.hms.1));
    let mut px = (64.0 * z).min(bh * 0.62);
    let widest = p.width_k(&hh, px, 3).max(p.width_k(&mm, px, 3));
    if widest > bw * 0.8 { px *= bw * 0.8 / widest; }
    for (tag, t, x0, col) in [(0u32, &hh, m, main), (1, &mm, m + bw + g, on)] {
        let tw = p.width_k(t, px, 3);
        crate::digitfade::text_k(p, pm, tag, t, x0 + (bw - tw) / 2.0, m + bh / 2.0, px, col, 3);
    }
    let d = crate::wfaces::today();
    let day: String = crate::wfaces::day3(d.wday).caps();
    let date = format!("{} {}", d.mday, crate::wfaces::month3(d.mon).caps());
    for (t, px0, k, col, y) in [(day, 20.0, 3u8, main, m), (date, 14.0, 0, subc, m + sh + g)] {
        let mut px = (px0 * z).min(sh * 0.6);
        let tw = p.width_k(&t, px, k);
        if tw > side * 0.86 { px *= side * 0.86 / tw; }
        let tw = p.width_k(&t, px, k);
        p.text_k(pm, &t, sx + (side - tw) / 2.0, y + sh / 2.0, px, col, k);
    }
}

// ── you ──

/// Segments: your picture and your name (with how long the computer is up) on top, Lock and the
/// three power keys under them. The name opens Settings, as on the card; the power keys are held
pub fn user(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    use crate::faces::{LOCK, OFF, REBOOT, SETTINGS, SLEEP};
    let mut out = Vec::new();
    let base = crate::draw::themed(24.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let z = (w / 300.0).min(h / 150.0).max(0.05);
    let (m, g) = (10.0 * z, 3.0 * z);
    let (ro, ri) = corners(plate_r(n.o, base, w / s, h / s) * s, m, z);
    let (text, accent) = (p.colors.text, p.colors.accent);
    let subc = crate::wfaces::sub(p);
    let on = p.colors.ink;
    let bot = (h - 2.0 * m - g) * 43.0 / 125.0;
    let top = h - 2.0 * m - g - bot;
    // the picture, in a block as wide as the row is high
    let pic = top.min((w - 2.0 * m) * 0.4);
    seg(pm, m, m, pic, top, [ro, ri, ri, ri], tile(text, false));
    let (cx, cy, r) = (m + pic / 2.0, m + top / 2.0, pic * 29.0 / 82.0);
    match n.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(mk), Some(path)) = (&mut mask, PathBuilder::from_circle(cx, cy, r)) { mk.fill_path(&path, FillRule::Winding, true, Transform::identity()); }
            let sc = 2.0 * r / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(sc, 0.0, 0.0, sc, cx - r, cy - r), mask.as_ref());
        }
        None => {
            crate::faces::circle(pm, cx, cy, r, alpha(text, 0.14));
            icon(p, pm, "person", cx, cy, r * 1.15, text, true);
        }
    }
    // the name, and how long it's been up
    let (nx, nw) = (m + pic + g, w - 2.0 * m - pic - g);
    seg(pm, nx, m, nw, top, [ri, ro, ri, ri], tile(text, n.hover == Some(SETTINGS)));
    let pad = crate::draw::pad_in(ro / s, nw / s, top / s, 14.0 * z / s) * s;
    let (npx, upx) = (16.0 * z, 12.0 * z);
    let (l1, l2) = (lh(p, npx, 3), lh(p, upx, 0));
    let up = crate::cc::uptime();
    let up = if up.is_empty() { String::new() } else { crate::i18n::trf("up {}", &[&up]) };
    let y0 = m + (top - l1 - if up.is_empty() { 0.0 } else { l2 + 2.0 * z }) / 2.0;
    let name = crate::faces::shorten(p, n.user, npx, 3, nw - 2.0 * pad);
    p.text_k(pm, &name, nx + pad, y0 + l1 / 2.0, npx, text, 3);
    if !up.is_empty() {
        let up = crate::faces::shorten(p, &up, upx, 0, nw - 2.0 * pad);
        p.text_k(pm, &up, nx + pad, y0 + l1 + 2.0 * z + l2 / 2.0, upx, subc, 0);
    }
    out.push((nx / s, m / s, nw / s, top / s, SETTINGS));
    // Lock, 1.7 times as wide as a power key
    let by = m + top + g;
    let unit = (w - 2.0 * m - 3.0 * g) / 4.7;
    let lw = unit * 1.7;
    let hov = n.hover == Some(LOCK);
    seg(pm, m, by, lw, bot, [ri, ri, ri, ro], if hov { crate::draw::lerp(accent, on, 0.12) } else { accent });
    let (gpx, wpx) = ((18.0 * z).min(bot * 0.5), (13.0 * z).min(bot * 0.4));
    let word = crate::i18n::tr("Lock");
    let ww = p.width_k(word, wpx, 3);
    let gw = gpx + 7.0 * z;
    let x0 = m + (lw - gw - ww).max(0.0) / 2.0;
    icon(p, pm, "lock", x0 + gpx / 2.0, by + bot / 2.0, gpx, on, true);
    if gw + ww <= lw - 6.0 * z { p.text_k(pm, word, x0 + gw, by + bot / 2.0, wpx, on, 3); }
    out.push((m / s, by / s, lw / s, bot / s, LOCK));
    // sleep, restart, shut down: held a second (it fills, flashes, and happens)
    let mut x = m + lw + g;
    for (i, (ic, id, fillc)) in [("bedtime", SLEEP, (0x89, 0xb4, 0xfa)), ("restart_alt", REBOOT, (0xfa, 0xb3, 0x87)), ("power_settings_new", OFF, (0xf3, 0x8b, 0xa8))].into_iter().enumerate() {
        let rr = if i == 2 { [ri, ri, ro, ri] } else { [ri; 4] };
        let hov = n.hover == Some(id);
        let (level, flash) = n.hold.filter(|hd| hd.0 == id).map_or((0.0, 0.0), |hd| (hd.1, hd.2));
        seg(pm, x, by, unit, bot, rr, tile(text, hov));
        let ipx = (19.0 * z).min(bot * 0.52);
        icon(p, pm, ic, x + unit / 2.0, by + bot / 2.0, ipx, if hov { text } else { subc }, true);
        if level > 0.001 {
            // (the fill, and the glyph dark where it's filled: on a layer cut to the fill)
            if let Some(mut layer) = tiny_skia::Pixmap::new(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                seg(&mut lm, x, by, unit, bot, rr, crate::draw::c(fillc.0, fillc.1, fillc.2, 255));
                icon(p, &mut lm, ic, x + unit / 2.0, by + bot / 2.0, ipx, crate::draw::c(0x15, 0x16, 0x1a, 255), true);
                crate::draw::blit_clip(pm, &layer, x, by, (unit * level).max(0.5), bot);
            }
        }
        if flash > 0.0 { seg(pm, x, by, unit, bot, rr, alpha(Color::WHITE, 0.6 * flash)); }
        out.push((x / s, by / s, unit / s, bot / s, id));
        x += unit + g;
    }
    out
}

// ── system usage ──

thread_local! {
    /// each usage widget's four levels as they're shown (by its size): gliding to the readings
    static LEVELS: std::cell::RefCell<std::collections::HashMap<(u32, u32), ([f32; 4], std::time::Instant)>> = Default::default();
}
/// a Segments usage widget drawn last was still gliding: it's drawn by frames until it's there
pub static MOVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// the levels shown `dt` seconds on, each a share of its way nearer its reading (all of it with
/// animations off); whether any is still on its way
pub(crate) fn glide(shown: [f32; 4], to: [f32; 4], dt: f32, tau: f32) -> ([f32; 4], bool) {
    if tau <= 0.0 { return (to, false); }
    let k = 1.0 - (-dt.max(0.0) / tau).exp();
    let mut out = shown;
    let mut moving = false;
    for i in 0..4 {
        out[i] += (to[i] - out[i]) * k;
        if (to[i] - out[i]).abs() < 0.004 { out[i] = to[i]; } else { moving = true; }
    }
    (out, moving)
}

/// a line `line` thick with its top at `top` runs through a word `tall` high whose middle is at `mid`
pub(crate) fn crossing(top: f32, line: f32, mid: f32, tall: f32) -> bool { top + line > mid - tall * 0.42 && top < mid + tall * 0.42 }

/// Segments: CPU, memory, GPU and temperature, a block each filling from the bottom as high as
/// its value, a line along the fill's top
pub fn usage(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let base = crate::draw::theme_corner(80.0, 16.0);
    plate(p, pm, 0.0, 0.0, w, h, s, n, base);
    let z = (w / 330.0).min(h / 130.0).max(0.05);
    let (m, g) = (10.0 * z, 3.0 * z);
    let (ro, ri) = corners(plate_r(n.o, base, w / s, h / s) * s, m, z);
    let (text, accent, _) = inks(p, n);
    let subc = crate::faces::opt_col(p, n.o, "mainColor", crate::wfaces::sub(p));
    let own = !crate::faces::opt_str(n.o, "accentColor", "").is_empty();
    let (fillc, on_fill) = if own { (alpha(accent, 0.38), text) } else { (p.colors.m("primary_container", (68, 68, 68), 1.0), p.colors.m("on_primary_container", (236, 236, 236), 1.0)) };
    let y = &n.sys;
    let to = [y.cpu, y.mem, y.gpu, y.temp / 100.0].map(|v| v.clamp(0.0, 1.0));
    let vals = [format!("{}%", (y.cpu * 100.0).round()), format!("{}%", (y.mem * 100.0).round()), format!("{}%", (y.gpu * 100.0).round()), format!("{}°", y.temp.round())];
    // (a still picture in the editor; else each level glides to its reading)
    let shown = if n.editing { to } else {
        let tau = if crate::draw::animations_on() { crate::draw::ms(160.0) } else { 0.0 };
        LEVELS.with(|l| {
            let mut l = l.borrow_mut();
            let now = std::time::Instant::now();
            let e = l.entry((w as u32, h as u32)).or_insert((to, now));
            let (v, moving) = glide(e.0, to, e.1.elapsed().as_secs_f32().min(0.25), tau);
            *e = (v, now);
            if moving { MOVING.store(true, std::sync::atomic::Ordering::Relaxed); }
            v
        })
    };
    let (bw, bh) = ((w - 2.0 * m - 3.0 * g) / 4.0, h - 2.0 * m);
    let radii = |i: usize| match i { 0 => [ro, ri, ri, ro], 3 => [ri, ro, ro, ri], _ => [ri; 4] };
    // (the fills and their lines stay inside the blocks' own shape)
    let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
    for i in 0..4 {
        let x = m + i as f32 * (bw + g);
        seg(pm, x, m, bw, bh, radii(i), tile(text, false));
        if let (Some(mk), Some(path)) = (&mut mask, shape(x, m, bw, bh, radii(i))) { mk.fill_path(&path, FillRule::Winding, true, Transform::identity()); }
    }
    let line = (2.0 * z).max(1.0);
    let (vpx, npx) = (18.0 * z, 11.0 * z);
    let (lv, ln) = (lh(p, vpx, 3), lh(p, npx, 0));
    for (i, name) in ["CPU", "Memory", "GPU", "Temp"].into_iter().enumerate() {
        let x = m + i as f32 * (bw + g);
        // (the line stays whole at both ends of the way)
        let top = m + (bh - line) * (1.0 - shown[i]);
        let mut paint = Paint::default();
        paint.set_color(fillc);
        if let Some(r) = tiny_skia::Rect::from_xywh(x, top, bw, (m + bh - top).max(0.1)) { pm.fill_rect(r, &paint, Transform::identity(), mask.as_ref()); }
        let (vy, ny) = (m + 10.0 * z + lv / 2.0, m + bh - 10.0 * z - ln / 2.0);
        let val = crate::faces::shorten(p, &vals[i], vpx, 3, bw - 12.0 * z);
        let name = crate::faces::shorten(p, crate::i18n::tr(name), npx, 0, bw - 12.0 * z);
        // (the line never runs through a word: at a word's height it starts past the word)
        let past = |p: &mut Painter, t: &str, px: f32, k: u8, mid: f32, tall: f32| if crossing(top, line, mid, tall) { 9.0 * z + p.width_k(t, px, k) + 5.0 * z } else { 0.0 };
        let from = past(p, &val, vpx, 3, vy, lv).max(past(p, &name, npx, 0, ny, ln)).min(bw);
        paint.set_color(accent);
        if let Some(r) = tiny_skia::Rect::from_xywh(x + from, top, (bw - from).max(0.1), line) { pm.fill_rect(r, &paint, Transform::identity(), mask.as_ref()); }
        // (words the fill has reached: in the fill's own ink)
        p.text_k(pm, &val, x + 9.0 * z, vy, vpx, if top < vy { on_fill } else { text }, 3);
        p.text_k(pm, &name, x + 9.0 * z, ny, npx, if top < ny { on_fill } else { subc }, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_glides_to_its_reading_and_stops_there() {
        let (v, moving) = glide([0.0; 4], [1.0, 0.5, 0.0, 0.2], 0.016, 0.16);
        assert!(moving && v[0] > 0.05 && v[0] < 0.2, "a frame on it's a little of the way: {v:?}");
        assert_eq!(v[2], 0.0, "one already there stays");
        let mut v = [0.0; 4];
        let mut frames = 0;
        loop { let (nv, moving) = glide(v, [1.0, 0.5, 0.0, 0.2], 0.016, 0.16); v = nv; frames += 1; if !moving { break; } assert!(frames < 200, "it never got there"); }
        assert_eq!(v, [1.0, 0.5, 0.0, 0.2]);
        // (animations off: there at once)
        assert_eq!(glide([0.0; 4], [1.0; 4], 0.016, 0.0), ([1.0; 4], false));
    }

    #[test]
    fn the_level_line_goes_round_a_word_it_would_cross() {
        // (a word 12 high about 100: a line at 98 crosses it, one at 80 or 110 doesn't)
        assert!(crossing(98.0, 2.0, 100.0, 12.0));
        assert!(!crossing(80.0, 2.0, 100.0, 12.0) && !crossing(110.0, 2.0, 100.0, 12.0));
    }

    #[test]
    fn blocks_run_alongside_the_cards_corner() {
        // (a card 21 round, its blocks 10 in: 11 on the card's side, 5 where blocks meet)
        let (out, inn) = corners(21.0, 10.0, 1.0);
        assert!((out - 11.0).abs() < 0.01 && (inn - 4.95).abs() < 0.01, "{out} {inn}");
        // (a card barely round: the blocks keep a small corner, never a negative one)
        let (out, inn) = corners(4.0, 10.0, 1.0);
        assert!(out >= 2.0 && inn <= out && inn > 0.0);
    }

    #[test]
    fn ink_on_a_colour_can_be_read() {
        assert_eq!(ink_on(Color::WHITE).red(), Color::from_rgba8(0x15, 0x16, 0x1a, 255).red());
        assert_eq!(ink_on(Color::BLACK), Color::WHITE);
    }
}
