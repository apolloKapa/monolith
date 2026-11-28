//! Shutting down, restarting, logging out, going to sleep: what plays first (the shell's
//! status/Goodbye.qml). Each screen is pictured (grim) and shown as it was, then blurred and
//! darkened; a card rises in, piece by piece: a ring (an accent arc that grows and shrinks as it
//! spins, a faint one turning the other way) round the action's icon with a soft glow breathing
//! behind it, then what's happening, then a word or two. As the action runs, everything fades to
//! black.

use crate::draw::{curve, Painter, ENTER};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapMut, Rect, Stroke, LineCap, Transform};

/// the words for each action: icon, what's happening, a word or two
pub fn words(action: &str) -> (&'static str, &'static str, &'static str) {
    match action {
        "reboot" => ("restart_alt", "Restarting", "Back in a moment"),
        "logout" => ("logout", "Logging out", "Closing everything"),
        "suspend" => ("bedtime", "Going to sleep", "Good night"),
        _ => ("power_settings_new", "Shutting down", "See you soon"),
    }
}

/// a screen as it was: sharp (BGRA, the buffer's order) and blurred + darkened, both the screen's size
pub struct Shot { pub sharp: Pixmap, pub soft: Pixmap }

/// `grim -t ppm -o NAME -` → a picture, BGRA
pub fn grab(output: &str) -> Option<Pixmap> {
    let o = std::process::Command::new("grim").args(["-t", "ppm", "-o", output, "-"]).stderr(std::process::Stdio::null()).output().ok()?;
    if !o.status.success() { return None; }
    ppm(&o.stdout)
}

fn ppm(b: &[u8]) -> Option<Pixmap> {
    // "P6\n<w> <h>\n<max>\n" then RGB bytes
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 && i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
        if i < b.len() && b[i] == b'#' { while i < b.len() && b[i] != b'\n' { i += 1; } continue; }
        let st = i;
        while i < b.len() && !b[i].is_ascii_whitespace() { i += 1; }
        fields.push(std::str::from_utf8(&b[st..i]).ok()?.to_string());
    }
    i += 1;
    if fields.first().map(String::as_str) != Some("P6") { return None; }
    let (w, h): (u32, u32) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let px = b.get(i..i + (w * h * 3) as usize)?;
    let mut pm = Pixmap::new(w, h)?;
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(px.chunks_exact(3)) { d[0] = s[2]; d[1] = s[1]; d[2] = s[0]; d[3] = 255; }
    Some(pm)
}

/// the sharp picture at `w`×`h`, and its blurred, darker, greyer twin (the old one at its end:
/// blur all the way, brightness −0.22, saturation −0.3)
pub fn shot(src: &Pixmap, w: u32, h: u32) -> Option<Shot> {
    let sharp = if (src.width(), src.height()) == (w, h) { src.clone() } else { scaled(src, w, h, w as f32 / src.width() as f32, h as f32 / src.height() as f32)? };
    // (blurred small: 1/16 the size, averaged blocks, then a box blur; drawn back up smooth)
    let k = 16u32;
    let (sw, sh) = ((w / k).max(2), (h / k).max(2));
    let mut small = vec![0f32; (sw * sh * 3) as usize];
    let d = sharp.data();
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0f32; 3];
            let (mut n, step) = (0f32, 4);
            for yy in (y * k..((y + 1) * k).min(h)).step_by(step) {
                for xx in (x * k..((x + 1) * k).min(w)).step_by(step) {
                    let i = ((yy * w + xx) * 4) as usize;
                    acc[0] += d[i] as f32; acc[1] += d[i + 1] as f32; acc[2] += d[i + 2] as f32;
                    n += 1.0;
                }
            }
            let o = ((y * sw + x) * 3) as usize;
            for c in 0..3 { small[o + c] = acc[c] / n.max(1.0); }
        }
    }
    for _ in 0..3 { small = box3(&small, sw as usize, sh as usize); }
    let mut sp = Pixmap::new(sw, sh)?;
    for (o, s) in sp.data_mut().chunks_exact_mut(4).zip(small.chunks_exact(3)) {
        let grey = 0.114 * s[0] + 0.587 * s[1] + 0.299 * s[2];
        for c in 0..3 {
            let v = (grey + (s[c] - grey) * 0.7) * 0.78;
            o[c] = v.clamp(0.0, 255.0) as u8;
        }
        o[3] = 255;
    }
    // (a touch bigger than the screen, as the old one was drawn past every edge: a blur near an
    // edge with nothing past it darkens the border)
    let soft = scaled(&sp, w, h, w as f32 / sw as f32 * 1.04, h as f32 / sh as f32 * 1.04)?;
    Some(Shot { sharp, soft })
}

fn scaled(src: &Pixmap, w: u32, h: u32, kx: f32, ky: f32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let (dx, dy) = ((w as f32 - src.width() as f32 * kx) / 2.0, (h as f32 - src.height() as f32 * ky) / 2.0);
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(kx, 0.0, 0.0, ky, dx, dy), None);
    Some(out)
}

fn box3(s: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut o = vec![0f32; s.len()];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    let i = (yy * w + xx) * 3;
                    acc[0] += s[i]; acc[1] += s[i + 1]; acc[2] += s[i + 2];
                    n += 1.0;
                }
            }
            let i = (y * w + x) * 3;
            for c in 0..3 { o[i + c] = acc[c] / n; }
        }
    }
    o
}

/// how far along: `bg` the blur (0..1, eased), `card` the card's pieces (0..1, linear),
/// `black` the last fade (0..1)
pub struct At { pub bg: f32, pub card: f32, pub black: f32, pub ms: f32, pub moving: bool }

impl At {
    pub fn new(ms_in: f32, closing_ms: Option<f32>, speed: f32) -> At {
        let sc = if speed > 0.0 { speed } else { 0.0 };
        let span = |ms: f32| if sc > 0.0 { ms / sc } else { 1.0 };
        let bg = curve(ENTER, (ms_in / span(700.0)).clamp(0.0, 1.0));
        let card = (ms_in / span(900.0)).clamp(0.0, 1.0);
        let black = closing_ms.map_or(0.0, |c| { let x = (c / span(420.0)).clamp(0.0, 1.0); x * x * x });
        At { bg, card, black, ms: ms_in, moving: sc > 0.0 }
    }
    /// a piece's own 0 → 1, starting `at` of the way into the card, eased
    fn piece(&self, at: f32) -> f32 { let x = ((self.card - at) / 0.55).clamp(0.0, 1.0); 1.0 - (1.0 - x).powi(3) }
}

/// the background at `bg`: the sharp picture fading into the blurred one, then a little black;
/// without a picture, the screen dims more
pub fn back(canvas: &mut [u8], shot: Option<&Shot>, bg: f32) {
    match shot {
        Some(sh) if sh.sharp.data().len() == canvas.len() => {
            let a = (bg.clamp(0.0, 1.0) * 256.0) as u32;
            let dim = 256 - (0.22 * bg * 256.0) as u32;
            for ((o, s), b) in canvas.chunks_exact_mut(4).zip(sh.sharp.data().chunks_exact(4)).zip(sh.soft.data().chunks_exact(4)) {
                for c in 0..3 { o[c] = (((s[c] as u32 * (256 - a) + b[c] as u32 * a) >> 8) * dim >> 8) as u8; }
                o[3] = 255;
            }
        }
        _ => {
            // (nothing under it to show: it's a see-through shade, the screen dimming behind it)
            let a = (0.7 * bg * 255.0) as u8;
            for o in canvas.chunks_exact_mut(4) { o[0] = 0; o[1] = 0; o[2] = 0; o[3] = a; }
        }
    }
}

/// the card over the background, and the last fade to black
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, action: &str, at: &At, square: bool) {
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    let (icon, title, sub) = words(action);
    let accent = p.colors.accent;
    let text = p.colors.text;
    let frame = p.colors.frame();
    let white = Color::WHITE;
    let t = at.ms / 1000.0;
    // the column: the badge (128), 20, the title (30 px), 20, the words: centred on the screen
    let col_h = 128.0 + 20.0 + 38.0 + 20.0 + 20.0;
    let top = (lh - col_h) / 2.0;
    let cx = lw / 2.0;

    // the badge: in, growing from 0.6, rising 24
    let bp = at.piece(0.0);
    if bp > 0.0 {
        let sc = 0.6 + 0.4 * bp;
        let (bx, by) = (cx, top + 64.0 + (1.0 - bp) * 24.0);
        // the glow, breathing (0.10 ↔ 0.26 over 1.4 s each way)
        let breath = if at.moving { 0.10 + 0.16 * (0.5 - 0.5 * (t * std::f32::consts::PI / 1.4).cos()) } else { 0.18 };
        glow(&mut pm, bx * s, by * s, 128.0 * 0.8 * sc * s, accent, breath * bp);
        // the disc
        let r = 54.0 * sc;
        let mut fill = frame; fill.set_alpha(0.78 * bp);
        let mut edge = text; edge.set_alpha(0.1 * bp);
        let path = if square { Rect::from_xywh((bx - r) * s, (by - r) * s, 2.0 * r * s, 2.0 * r * s).map(PathBuilder::from_rect) } else { PathBuilder::from_circle(bx * s, by * s, r * s) };
        if let Some(path) = path {
            let mut pt = Paint::default(); pt.anti_alias = true;
            pt.set_color(fill); pm.fill_path(&path, &pt, FillRule::Winding, Transform::identity(), None);
            pt.set_color(edge); pm.stroke_path(&path, &pt, &Stroke { width: s, ..Default::default() }, Transform::identity(), None);
        }
        // the faint ring, turning backwards (once each 5.2 s), and the accent arc spinning (1.3 s)
        // while it grows 40° → 250° and back (0.75 s each way)
        let spin_back = if at.moving { -(t / 5.2) * 360.0 } else { 0.0 };
        let mut faint = text; faint.set_alpha(0.16 * bp);
        arc(&mut pm, bx * s, by * s, 61.0 * sc * s, spin_back, 300.0, 2.0 * s, faint);
        let (spin, sweep) = if at.moving {
            let ph = (t / 0.75) % 2.0;
            let k = curve([0.65, 0.0, 0.35, 1.0], if ph < 1.0 { ph } else { 2.0 - ph });
            ((t / 1.3) * 360.0, 40.0 + 210.0 * k)
        } else { (0.0, 250.0) };
        let mut ac = accent; ac.set_alpha(bp);
        arc(&mut pm, bx * s, by * s, 55.0 * sc * s, -90.0 + spin, sweep, 4.0 * s, ac);
        let mut ink = text; ink.set_alpha(bp);
        crate::cc::glyph(p, &mut pm, icon, bx, by, 44.0 * sc, ink, s);
    }
    // what's happening, the dots after it one after another (the title stays centred)
    let tp = at.piece(0.18);
    if tp > 0.0 {
        let y = top + 128.0 + 20.0 + 19.0 + (1.0 - tp) * 16.0;
        let mut ink = white; ink.set_alpha(tp);
        let tw = p.width_k(title, 30.0 * s, 5);
        p.text_k(&mut pm, title, cx * s - tw / 2.0, y * s, 30.0 * s, ink, 5);
        let n = if at.moving { (3 + (at.ms / 420.0) as usize) % 4 } else { 3 };
        if n > 0 { p.text_k(&mut pm, &".".repeat(n), cx * s + tw / 2.0, y * s, 30.0 * s, ink, 5); }
    }
    let sp = at.piece(0.32);
    if sp > 0.0 {
        let y = top + 128.0 + 20.0 + 38.0 + 20.0 + 10.0 + (1.0 - sp) * 12.0;
        let mut ink = white; ink.set_alpha(0.72 * sp);
        let sw = p.width_k(sub, 14.0 * s, 0);
        p.text_k(&mut pm, sub, cx * s - sw / 2.0, y * s, 14.0 * s, ink, 0);
    }
    // as the action runs: everything goes to black
    if at.black > 0.0 {
        let k = (255.0 * (1.0 - at.black)) as u32;
        let lift = (255.0 * at.black) as u32;
        for o in pm.data_mut().chunks_exact_mut(4) {
            for c in 0..3 { o[c] = (o[c] as u32 * k / 255) as u8; }
            o[3] = (o[3] as u32 + (255 - o[3] as u32) * lift / 255) as u8;
        }
    }
}

/// a soft round light: a radial gradient, `r` its radius
fn glow(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, col: Color, a: f32) {
    if a <= 0.0 { return; }
    let mut c0 = col; c0.set_alpha(a);
    let mut c1 = col; c1.set_alpha(a * 0.45);
    let mut c2 = col; c2.set_alpha(0.0);
    let Some(sh) = tiny_skia::RadialGradient::new(tiny_skia::Point::from_xy(cx, cy), 0.0, tiny_skia::Point::from_xy(cx, cy), r * 1.6,
        vec![tiny_skia::GradientStop::new(0.0, c0), tiny_skia::GradientStop::new(0.45, c1), tiny_skia::GradientStop::new(1.0, c2)], tiny_skia::SpreadMode::Pad, Transform::identity()) else { return };
    let mut pt = Paint::default(); pt.shader = sh; pt.anti_alias = true;
    if let Some(path) = PathBuilder::from_circle(cx, cy, r * 1.6) { pm.fill_path(&path, &pt, FillRule::Winding, Transform::identity(), None); }
}

/// an arc from `start` degrees (0 = right, clockwise) through `sweep`, round-capped
fn arc(pm: &mut PixmapMut, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, width: f32, col: Color) {
    let mut pb = PathBuilder::new();
    let n = ((sweep.abs() / 4.0).ceil() as usize).max(2);
    for i in 0..=n {
        let a = (start as f64 + sweep as f64 * i as f64 / n as f64).to_radians();
        let (x, y) = (cx + r * a.cos() as f32, cy + r * a.sin() as f32);
        if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
    }
    let Some(path) = pb.finish() else { return };
    let mut pt = Paint::default(); pt.anti_alias = true; pt.set_color(col);
    pm.stroke_path(&path, &pt, &Stroke { width, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_ppm() {
        let mut b = b"P6\n# hi\n2 1\n255\n".to_vec();
        b.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        let pm = ppm(&b).unwrap();
        assert_eq!((pm.width(), pm.height()), (2, 1));
        assert_eq!(&pm.data()[..4], &[30, 20, 10, 255]);
    }
}
