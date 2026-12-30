//! Shutting down, restarting, logging out, going to sleep: what plays first (the shell's
//! status/Goodbye.qml). Each screen is pictured (grim) and shown as it was, then blurred and
//! darkened; a card rises in, piece by piece: a ring (an accent arc that grows and shrinks as it
//! spins, a faint one turning the other way) round the action's icon with a soft glow breathing
//! behind it, then what's happening, then a word or two. As the action runs, everything fades to
//! black (or, in the styles that go out their own way, closes in a circle, behind blinds, block
//! by block, or as an old TV).

use crate::i18n::Caps as _;
use crate::draw::{curve, Painter, ENTER};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapMut, Rect, Stroke, LineCap, Transform};

/// the words for each action: icon, what's happening, a word or two (in the language picked:
/// they stayed English, #28)
pub fn words(action: &str) -> (&'static str, &'static str, &'static str) {
    let (icon, title, sub) = english(action);
    (icon, crate::i18n::tr(title), crate::i18n::tr(sub))
}

fn english(action: &str) -> (&'static str, &'static str, &'static str) {
    match action {
        "reboot" => ("restart_alt", "Restarting", "Back in a moment"),
        "logout" => ("logout", "Logging out", "Closing everything"),
        "switch" => ("swap_horiz", "Switching desktops", "Back in a moment"),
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
    if fields.len() < 4 || fields[0] != "P6" { return None; }
    let (w, h): (u32, u32) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let px = b.get(i..i + (w * h * 3) as usize)?;
    let mut pm = Pixmap::new(w, h)?;
    // (a stretch of it on each of a few threads: a 4K screen's is eight million pixels, and the lock waits for it)
    let part = (w as usize * h.div_ceil(crate::lock::hands() as u32).max(1) as usize).max(1);
    std::thread::scope(|sc| for (d, s) in pm.data_mut().chunks_mut(part * 4).zip(px.chunks(part * 3)) {
        sc.spawn(move || for (d, s) in d.chunks_exact_mut(4).zip(s.chunks_exact(3)) { d[0] = s[2]; d[1] = s[1]; d[2] = s[0]; d[3] = 255; });
    });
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
    crate::wall::spread(&mut out, src, Transform::from_row(kx, 0.0, 0.0, ky, dx, dy));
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

/// which goodbye plays (Settings → Animations → Goodbye): the card with its ring (Glow), the
/// words alone, letter by letter (Quiet), an old television switched off (Old TV), the screen
/// closing in a circle (Iris), black slats closing down it (Blinds), or the screen going coarse
/// and out block by block (Pixels)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style { Glow, Quiet, Tv, Iris, Blinds, Pixels }

impl Style {
    pub const ALL: [Style; 6] = [Style::Glow, Style::Quiet, Style::Tv, Style::Iris, Style::Blinds, Style::Pixels];
    /// (Reduce motion: the quiet one, a plain fade)
    pub fn now() -> Style { if crate::draw::reduced_motion() { return Style::from("quiet"); } Style::from(crate::settings::get("theme.goodbyeStyle").as_str().unwrap_or("")) }
    pub fn from(name: &str) -> Style { match name { "quiet" => Style::Quiet, "tv" => Style::Tv, "iris" => Style::Iris, "blinds" => Style::Blinds, "pixels" => Style::Pixels, _ => Style::Glow } }
    /// it goes to black its own way, the whole picture changing each frame (not the black layer's fade)
    pub fn own_close(self) -> bool { matches!(self, Style::Tv | Style::Iris | Style::Blinds | Style::Pixels) }
}

/// Blinds: how many slats down a screen `h` px tall (each about 60 px at 1080p)
fn slats(h: usize) -> usize { (h / 60).clamp(8, 40) }
/// Pixels: a block's side, px, on a screen `w` px wide (24 at 1920)
fn block(w: usize) -> usize { (w / 80).max(4) }
/// a number 0..1 for a block, the same each frame
fn dice(x: usize, y: usize) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    v ^= v >> 15; v = v.wrapping_mul(0x2C1B_3C6D); v ^= v >> 12;
    (v & 0xFFFF) as f32 / 65535.0
}

/// how far along: `bg` the blur (0..1, eased), `card` the card's pieces (0..1, linear),
/// `black` the last fade (0..1, eased), `close` that fade's own 0..1 (linear)
pub struct At { pub bg: f32, pub card: f32, pub black: f32, pub close: f32, pub ms: f32, pub moving: bool }

impl At {
    pub fn new(ms_in: f32, closing_ms: Option<f32>, speed: f32) -> At {
        let sc = if speed > 0.0 { speed } else { 0.0 };
        // (no animations: the card there from its first picture, not half of it for one)
        if sc <= 0.0 { let k = if closing_ms.is_some() { 1.0 } else { 0.0 }; return At { bg: 1.0, card: 1.0, black: k, close: k, ms: ms_in, moving: false }; }
        let span = |ms: f32| ms / sc;
        let bg = curve(ENTER, (ms_in / span(700.0)).clamp(0.0, 1.0));
        let card = (ms_in / span(900.0)).clamp(0.0, 1.0);
        let close = closing_ms.map_or(0.0, |c| (c / span(420.0)).clamp(0.0, 1.0));
        At { bg, card, black: close * close * close, close, ms: ms_in, moving: true }
    }
    /// a piece's own 0 → 1, starting `at` of the way into the card, eased
    fn piece(&self, at: f32) -> f32 { let x = ((self.card - at) / 0.55).clamp(0.0, 1.0); 1.0 - (1.0 - x).powi(3) }
}

/// how many threads a whole-screen step is shared between
fn hands() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8))
}

/// `buf` (rows of `row` bytes) in bands, each on a thread of its own: `f(first row, band)`. A
/// 1440p screen is 15 MB a frame; on one thread a frame took 9 to 15 ms, two screens one after the
/// other more than a 60 Hz frame (the goodbye moved at about 30 a second)
pub fn bands<F: Fn(usize, &mut [u8]) + Sync>(buf: &mut [u8], row: usize, f: F) {
    if row == 0 || buf.is_empty() { return; }
    let rows = buf.len() / row;
    let per = rows.div_ceil(hands().min(rows).max(1)).max(1);
    if per >= rows { f(0, buf); return; }
    std::thread::scope(|sc| {
        let f = &f;
        for (i, band) in buf.chunks_mut(per * row).enumerate() { sc.spawn(move || f(i * per, band)); }
    });
}

/// the background at `bg`: the sharp picture fading into the blurred one, then a little black
/// (Quiet: darker, for its thin words; Old TV: grey, with scan lines); without a picture, the
/// screen dims more. `w`: the screen's width in pixels
pub fn back(canvas: &mut [u8], w: usize, shot: Option<&Shot>, bg: f32, style: Style) {
    let row = w * 4;
    match shot {
        Some(sh) if sh.sharp.data().len() == canvas.len() && row > 0 => {
            let a = (bg.clamp(0.0, 1.0) * 256.0) as u32;
            let dark = match style { Style::Glow | Style::Iris => 0.22, Style::Quiet | Style::Blinds => 0.45, Style::Tv => 0.5, Style::Pixels => 0.35 };
            let dim = 256 - (dark * bg * 256.0) as u32;
            let (sharp, soft) = (sh.sharp.data(), sh.soft.data());
            bands(canvas, row, |y0, band| {
                let from = y0 * row;
                let (sp, so) = (&sharp[from..from + band.len()], &soft[from..from + band.len()]);
                if style == Style::Pixels {
                    // (the picture coarser and coarser: a block a colour, read at its middle, the
                    // blocks growing to their full size as it settles)
                    let bs = 1 + ((block(w) - 1) as f32 * bg.clamp(0.0, 1.0)).round() as usize;
                    let h_all = sharp.len() / row;
                    for (r, o) in band.chunks_exact_mut(row).enumerate() {
                        let y = y0 + r;
                        let sy = ((y / bs) * bs + bs / 2).min(h_all - 1);
                        let src = &sharp[sy * row..sy * row + row];
                        for (x, o) in o.chunks_exact_mut(4).enumerate() {
                            let sx = ((x / bs) * bs + bs / 2).min(w - 1) * 4;
                            for c in 0..3 { o[c] = (src[sx + c] as u32 * dim >> 8) as u8; }
                            o[3] = 255;
                        }
                    }
                } else if style == Style::Tv {
                    for (r, ((o, s), _)) in band.chunks_exact_mut(row).zip(sp.chunks_exact(row)).zip(so.chunks_exact(row)).enumerate() {
                        // (every third line darker: the screen's lines)
                        let line = if (y0 + r) % 3 == 0 { 180 } else { 256 };
                        for (o, s) in o.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
                            let grey = (s[0] as u32 * 29 + s[1] as u32 * 150 + s[2] as u32 * 77) >> 8;
                            let g = grey * dim >> 8;
                            let g = g * line >> 8;
                            for c in 0..3 { o[c] = ((s[c] as u32 * (256 - a) + g * a) >> 8) as u8; }
                            o[3] = 255;
                        }
                    }
                } else {
                    for ((o, s), b) in band.chunks_exact_mut(4).zip(sp.chunks_exact(4)).zip(so.chunks_exact(4)) {
                        for c in 0..3 { o[c] = (((s[c] as u32 * (256 - a) + b[c] as u32 * a) >> 8) * dim >> 8) as u8; }
                        o[3] = 255;
                    }
                    // (Blinds: each slat's lowest lines a little darker, as the edges of blinds)
                    if style == Style::Blinds {
                        let h_all = sharp.len() / row;
                        let sh = (h_all / slats(h_all)).max(1);
                        let shade = 256 - (70.0 * bg) as u32;
                        for (r, o) in band.chunks_exact_mut(row).enumerate() {
                            if (y0 + r) % sh < sh.saturating_sub(3) { continue; }
                            for o in o.chunks_exact_mut(4) { for c in 0..3 { o[c] = (o[c] as u32 * shade >> 8) as u8; } }
                        }
                    }
                }
            });
        }
        _ => {
            // (nothing under it to show: it's a see-through shade, the screen dimming behind it)
            let a = ((if style == Style::Glow { 0.7 } else { 0.82 }) * bg * 255.0) as u8;
            for o in canvas.chunks_exact_mut(4) { o[0] = 0; o[1] = 0; o[2] = 0; o[3] = a; }
        }
    }
}

/// where the moving part of a style is, in pixels (x, y, w, h): once the background has settled,
/// only this is drawn again each frame (the rest of the buffer is the same picture)
pub fn card_box(w: u32, h: u32, s: f32, style: Style) -> [i32; 4] {
    let (lw, lh) = (w as f32 / s, h as f32 / s);
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let (hw, top, bottom) = match style {
        Style::Glow => { let top = (lh - 226.0) / 2.0; (270.0, top - 112.0, top + 226.0 + 40.0) }
        Style::Quiet => (440.0, cy - 80.0, cy + 80.0),
        Style::Tv => (420.0, cy - 80.0, cy + 100.0),
        Style::Iris => (250.0, cy - 160.0, cy + 112.0),
        Style::Blinds => (470.0, cy - 72.0, cy + 72.0),
        Style::Pixels => (270.0, cy - 104.0, cy + 118.0),
    };
    let x0 = ((cx - hw) * s).floor().max(0.0) as i32;
    let y0 = (top * s).floor().max(0.0) as i32;
    let x1 = ((cx + hw) * s).ceil().min(w as f32) as i32;
    let y1 = (bottom * s).ceil().min(h as f32) as i32;
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

/// the card over the background, and the last fade (`at.black`: to black; Old TV: the picture
/// squeezed to a line, then a dot). `black_here`: the fade to black drawn into the picture (the
/// lock screen's); false, a black layer over it does that (the shell's own goodbye)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, action: &str, at: &At, square: bool, style: Style, black_here: bool) {
    {
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
        match style {
            Style::Glow => glow_card(p, &mut pm, s, action, at, square),
            Style::Quiet => quiet_card(p, &mut pm, s, action, at),
            Style::Tv => tv_card(p, &mut pm, s, action, at),
            Style::Iris => iris_card(p, &mut pm, s, action, at),
            Style::Blinds => blinds_card(p, &mut pm, s, action, at),
            Style::Pixels => pixels_card(p, &mut pm, s, action, at),
        }
    }
    if style.own_close() {
        if at.close > 0.0 {
            let (wu, hu) = (w as usize, h as usize);
            match style {
                Style::Tv => collapse(canvas, wu, hu, s, at.close),
                Style::Iris => iris_close(canvas, wu, hu, s, at.close, p.colors.accent),
                Style::Blinds => blinds_close(canvas, wu, hu, at.close, p.colors.accent),
                _ => pixels_close(canvas, wu, hu, at.close, p.colors.accent),
            }
        }
        return;
    }
    // as the action runs: everything goes to black
    if black_here && at.black > 0.0 { darken(canvas, w as usize, at.black); }
}

/// everything darkened by `k` (0..1) and made solid
pub fn darken(canvas: &mut [u8], w: usize, k: f32) {
    let keep = (255.0 * (1.0 - k)) as u32;
    let lift = (255.0 * k) as u32;
    bands(canvas, w * 4, |_, band| {
        for o in band.chunks_exact_mut(4) {
            for c in 0..3 { o[c] = (o[c] as u32 * keep / 255) as u8; }
            o[3] = (o[3] as u32 + (255 - o[3] as u32) * lift / 255) as u8;
        }
    });
}

fn glow_card(p: &mut Painter, pm: &mut PixmapMut, s: f32, action: &str, at: &At, square: bool) {
    let (lw, lh) = (pm.width() as f32 / s, pm.height() as f32 / s);
    let (icon, title, sub) = words(action);
    let accent = p.colors.accent;
    let text = p.colors.text;
    let frame = p.colors.frame();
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
        glow(pm, bx * s, by * s, 128.0 * 0.8 * sc * s, accent, breath * bp);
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
        arc(pm, bx * s, by * s, 61.0 * sc * s, spin_back, 300.0, 2.0 * s, faint);
        let (spin, sweep) = if at.moving {
            let ph = (t / 0.75) % 2.0;
            let k = curve([0.65, 0.0, 0.35, 1.0], if ph < 1.0 { ph } else { 2.0 - ph });
            ((t / 1.3) * 360.0, 40.0 + 210.0 * k)
        } else { (0.0, 250.0) };
        let mut ac = accent; ac.set_alpha(bp);
        arc(pm, bx * s, by * s, 55.0 * sc * s, -90.0 + spin, sweep, 4.0 * s, ac);
        let mut ink = text; ink.set_alpha(bp);
        crate::cc::glyph(p, pm, icon, bx, by, 44.0 * sc, ink, s);
    }
    // what's happening, the dots after it one after another (the title stays centred)
    let tp = at.piece(0.18);
    if tp > 0.0 {
        let y = top + 128.0 + 20.0 + 19.0 + (1.0 - tp) * 16.0;
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(tp);
        let tw = p.width_k(title, 30.0 * s, 5);
        p.text_k(pm, title, cx * s - tw / 2.0, y * s, 30.0 * s, ink, 5);
        let n = if at.moving { (3 + (at.ms / 420.0) as usize) % 4 } else { 3 };
        if n > 0 { p.text_k(pm, &".".repeat(n), cx * s + tw / 2.0, y * s, 30.0 * s, ink, 5); }
    }
    let sp = at.piece(0.32);
    if sp > 0.0 {
        let y = top + 128.0 + 20.0 + 38.0 + 20.0 + 10.0 + (1.0 - sp) * 12.0;
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(0.72 * sp);
        let sw = p.width_k(sub, 14.0 * s, 0);
        p.text_k(pm, sub, cx * s - sw / 2.0, y * s, 14.0 * s, ink, 0);
    }
}

/// the words' colour (Settings → Animations → Goodbye's words): the style's own (white, TV's
/// green), white, the accent, or a colour of your own. TV was always green (#28)
fn words_ink(own: Color, p: &Painter) -> Color {
    let hex = |t: &str| {
        let t = t.trim().trim_start_matches('#');
        if t.len() != 6 { return None; }
        let v = u32::from_str_radix(t, 16).ok()?;
        Some(Color::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, 255))
    };
    match crate::settings::get("theme.goodbyeInk").as_str().unwrap_or("") {
        "white" => Color::WHITE,
        "accent" => { let mut c = p.colors.accent; c.set_alpha(1.0); c }
        "own" => crate::settings::get("theme.goodbyeInkHex").as_str().and_then(hex).unwrap_or(own),
        _ => own,
    }
}

/// Quiet: the words alone, big, each letter rising in after the one before; a thin accent line
/// opening out from the middle under them, the smaller words last. As it closes, the letters
/// go again, last first
fn quiet_card(p: &mut Painter, pm: &mut PixmapMut, s: f32, action: &str, at: &At) {
    let (lw, lh) = (pm.width() as f32 / s, pm.height() as f32 / s);
    let (_, title, sub) = words(action);
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let size = 46.0;
    let tw = p.width_k(title, size * s, 0) / s;
    let x0 = cx - tw / 2.0;
    let n = title.chars().count().max(1);
    let ms = if at.moving { at.ms } else { 100_000.0 };
    let out = at.close;
    let ease = |x: f32| { let x = x.clamp(0.0, 1.0); 1.0 - (1.0 - x).powi(3) };
    let mut x = x0;
    for (i, ch) in title.chars().enumerate() {
        let st = ch.to_string();
        let cw = p.width_k(&st, size * s, 0) / s;
        let k = ease((ms - 120.0 - i as f32 * 42.0) / 460.0);
        // (going: the last letters first, all of them gone two thirds of the way in)
        let gone = ease((out * 1.5 - (n - 1 - i) as f32 / n as f32 * 0.6) / 0.4);
        let a = k * (1.0 - gone);
        if a > 0.003 && ch != ' ' {
            let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(a);
            let y = cy - 14.0 + (1.0 - k) * 18.0 - gone * 10.0;
            p.text_k(pm, &st, x * s, y * s, size * s, ink, 0);
        }
        x += cw;
    }
    // the line, opening out from the middle (and closing in again)
    let lk = ease((ms - 380.0) / 700.0) * (1.0 - ease(out * 1.6));
    if lk > 0.003 {
        let half = (tw / 2.0 + 30.0) * lk;
        let mut ac = p.colors.accent; ac.set_alpha(0.9 * lk.min(1.0));
        let mut pt = Paint::default(); pt.anti_alias = true;
        let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy((cx - half) * s, 0.0), tiny_skia::Point::from_xy((cx + half) * s, 0.0),
            vec![tiny_skia::GradientStop::new(0.0, { let mut c = ac; c.set_alpha(0.0); c }), tiny_skia::GradientStop::new(0.5, ac), tiny_skia::GradientStop::new(1.0, { let mut c = ac; c.set_alpha(0.0); c })],
            tiny_skia::SpreadMode::Pad, Transform::identity()) else { return };
        pt.shader = sh;
        if let Some(r) = Rect::from_xywh((cx - half) * s, (cy + 22.0) * s, 2.0 * half * s, (1.5 * s).max(1.0)) { pm.fill_rect(r, &pt, Transform::identity(), None); }
    }
    let sk = ease((ms - 700.0) / 600.0) * (1.0 - ease(out * 2.0));
    if sk > 0.003 {
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(0.6 * sk);
        let sw = p.width_k(sub, 15.0 * s, 0);
        p.text_k(pm, sub, cx * s - sw / 2.0, (cy + 48.0 + (1.0 - sk) * 8.0) * s, 15.0 * s, ink, 0);
    }
}

/// Old TV: the screen gone grey with lines; the words typed out in capitals with a block cursor
/// blinking after them, a bar filling under them as the time runs out. As it closes, the picture
/// squeezes to a bright line, the line to a dot, and the dot goes out (`collapse`)
fn tv_card(p: &mut Painter, pm: &mut PixmapMut, s: f32, action: &str, at: &At) {
    let (lw, lh) = (pm.width() as f32 / s, pm.height() as f32 / s);
    let (_, title, sub) = words(action);
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let ms = if at.moving { at.ms } else { 100_000.0 };
    let up = title.caps();
    let size = 32.0;
    let gap = 6.0;
    let chars: Vec<char> = up.chars().collect();
    let widths: Vec<f32> = chars.iter().map(|c| p.width_k(&c.to_string(), size * s, 5) / s).collect();
    let full: f32 = widths.iter().sum::<f32>() + gap * chars.len().saturating_sub(1) as f32;
    // typed: a letter each 55 ms from 0.25 s
    let typed = (((ms - 250.0) / 55.0).floor().max(0.0) as usize).min(chars.len());
    let green = words_ink(Color::from_rgba8(150, 255, 170, 255), p);
    let mut x = cx - full / 2.0;
    let y = cy - 18.0;
    // (a soft light behind the words, as a tube's glow)
    if typed > 0 { glow(pm, cx * s, y * s, 140.0 * s, green, 0.06); }
    for (i, c) in chars.iter().enumerate() {
        if i >= typed { break; }
        let st = c.to_string();
        // (each letter a little off and blurred: drawn twice, the second faint and to the right)
        let mut ghost = green; ghost.set_alpha(0.25);
        p.text_k(pm, &st, (x + 2.0) * s, y * s, size * s, ghost, 5);
        p.text_k(pm, &st, x * s, y * s, size * s, green, 5);
        x += widths[i] + gap;
    }
    // the cursor: after the typed letters, blinking every 0.5 s once they're all in
    let blink = typed < chars.len() || ((ms / 500.0) as i32) % 2 == 0;
    if ms > 250.0 && blink {
        let mut pt = Paint::default(); pt.set_color(green);
        if let Some(r) = Rect::from_xywh((x + 2.0) * s, (y - size * 0.42) * s, 16.0 * s, size * 0.84 * s) { pm.fill_rect(r, &pt, Transform::identity(), None); }
    }
    // the bar: 320 wide, filling from 0.4 s over the time it shows (1.7 s)
    let bw = 320.0;
    let (bx, by) = (cx - bw / 2.0, cy + 26.0);
    let fill = ((ms - 400.0) / 1300.0).clamp(0.0, 1.0);
    let mut edge = green; edge.set_alpha(0.55);
    let mut pt = Paint::default(); pt.anti_alias = true; pt.set_color(edge);
    if let Some(r) = Rect::from_xywh(bx * s, by * s, bw * s, 10.0 * s).map(PathBuilder::from_rect) { pm.stroke_path(&r, &pt, &Stroke { width: s, ..Default::default() }, Transform::identity(), None); }
    // (in blocks, as an old screen would)
    let blocks = (fill * 32.0).floor() as i32;
    pt.set_color(green);
    for i in 0..blocks {
        if let Some(r) = Rect::from_xywh((bx + 2.0 + i as f32 * 10.0) * s, (by + 2.0) * s, 8.0 * s, 6.0 * s) { pm.fill_rect(r, &pt, Transform::identity(), None); }
    }
    let mut ink = green; ink.set_alpha(0.6 * ((ms - 600.0) / 400.0).clamp(0.0, 1.0));
    let sub = sub.caps();
    let sw = p.width_k(&sub, 13.0 * s, 0);
    p.text_k(pm, &sub, cx * s - sw / 2.0, (cy + 62.0) * s, 13.0 * s, ink, 0);
}

/// the old TV going off (`k` 0..1): the picture squeezed to the middle line, brighter as it
/// thins (to 0.55), the line drawn in from both sides to a dot (to 0.85), the dot going out
fn collapse(canvas: &mut [u8], w: usize, h: usize, s: f32, k: f32) {
    let row = w * 4;
    if canvas.len() != row * h || h == 0 { return; }
    let mid = h / 2;
    if k < 0.55 {
        // (the rows kept: each line of the new picture is a line of the old one, copied whole)
        let e = k / 0.55;
        let tall = ((1.0 - e * e) * h as f32).max(2.0 * s);
        let src = canvas.to_vec();
        let lift = (e * e * 200.0) as u32;
        let top = mid as f32 - tall / 2.0;
        bands(canvas, row, |y0, band| {
            for (r, o) in band.chunks_exact_mut(row).enumerate() {
                let y = (y0 + r) as f32;
                if y < top || y >= top + tall { o.fill(0); for p in o.chunks_exact_mut(4) { p[3] = 255; } continue; }
                let sy = (((y - top) / tall) * h as f32) as usize;
                let from = sy.min(h - 1) * row;
                o.copy_from_slice(&src[from..from + row]);
                if lift > 0 { for p in o.chunks_exact_mut(4) { for c in 0..3 { p[c] = (p[c] as u32 + (255 - p[c] as u32) * lift / 255) as u8; } } }
            }
        });
        return;
    }
    // black all over, then the line or the dot, white
    bands(canvas, row, |_, band| { for p in band.chunks_exact_mut(4) { p[0] = 0; p[1] = 0; p[2] = 0; p[3] = 255; } });
    let (lw, lt) = if k < 0.85 { let e = (k - 0.55) / 0.3; ((1.0 - e * e) * w as f32, 2.0 * s) } else { (4.0 * s, 4.0 * s) };
    let a = if k < 0.85 { 1.0 } else { 1.0 - (k - 0.85) / 0.15 };
    if let Some(mut pm) = PixmapMut::from_bytes(canvas, w as u32, h as u32) {
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        glow(&mut pm, cx, cy, (lw / 2.0).max(12.0 * s).min(160.0 * s), Color::WHITE, 0.35 * a);
        let mut pt = Paint::default(); pt.anti_alias = true;
        let mut c = Color::WHITE; c.set_alpha(a); pt.set_color(c);
        let r = if k < 0.85 { Rect::from_xywh(cx - lw.max(lt) / 2.0, cy - lt / 2.0, lw.max(lt), lt).map(PathBuilder::from_rect) } else { PathBuilder::from_circle(cx, cy, lw / 2.0) };
        if let Some(r) = r { pm.fill_path(&r, &pt, FillRule::Winding, Transform::identity(), None); }
    }
}

/// Iris: the icon inside an accent ring that draws itself closed and settles in, a dot running
/// round it, the words under it
fn iris_card(p: &mut Painter, pm: &mut PixmapMut, s: f32, action: &str, at: &At) {
    let (lw, lh) = (pm.width() as f32 / s, pm.height() as f32 / s);
    let (icon, title, sub) = words(action);
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let (ix, iy) = (cx, cy - 34.0);
    let t = at.ms / 1000.0;
    let rk = at.piece(0.0);
    if rk > 0.0 {
        let r = 58.0 + 40.0 * (1.0 - rk);
        glow(pm, ix * s, iy * s, 58.0 * s, p.colors.accent, 0.14 * rk);
        let mut faint = p.colors.text; faint.set_alpha(0.14 * rk);
        arc(pm, ix * s, iy * s, r * s, 0.0, 359.9, 1.5 * s, faint);
        let mut ac = p.colors.accent; ac.set_alpha(rk);
        arc(pm, ix * s, iy * s, r * s, -90.0, 360.0 * rk.min(0.9999), 3.0 * s, ac);
        if at.moving && rk >= 1.0 {
            let a = (t * 240.0 - 90.0).to_radians();
            let mut pt = Paint::default(); pt.anti_alias = true; pt.set_color(Color::WHITE);
            if let Some(d) = PathBuilder::from_circle((ix + r * a.cos()) * s, (iy + r * a.sin()) * s, 3.5 * s) { pm.fill_path(&d, &pt, FillRule::Winding, Transform::identity(), None); }
        }
    }
    let ik = at.piece(0.1);
    if ik > 0.0 { let mut ink = p.colors.text; ink.set_alpha(ik); crate::cc::glyph(p, pm, icon, ix, iy, (34.0 + 10.0 * ik) * 1.0, ink, s); }
    let tk = at.piece(0.2);
    if tk > 0.0 {
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(tk);
        let tw = p.width_k(title, 28.0 * s, 5);
        p.text_k(pm, title, cx * s - tw / 2.0, (cy + 58.0 + (1.0 - tk) * 12.0) * s, 28.0 * s, ink, 5);
    }
    let sk = at.piece(0.32);
    if sk > 0.0 {
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(0.7 * sk);
        let sw = p.width_k(sub, 14.0 * s, 0);
        p.text_k(pm, sub, cx * s - sw / 2.0, (cy + 90.0 + (1.0 - sk) * 8.0) * s, 14.0 * s, ink, 0);
    }
}

/// Iris closing (`k` 0..1): everything outside a circle black, the circle shrinking from the
/// screen's corners to its middle (gone at 0.8), an accent edge round it
fn iris_close(canvas: &mut [u8], w: usize, h: usize, s: f32, k: f32, accent: Color) {
    let row = w * 4;
    if canvas.len() != row * h || h == 0 { return; }
    let e = (k / 0.8).clamp(0.0, 1.0);
    // (closing on the icon, a little above the middle)
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0 - 34.0 * s);
    let far = (cx * cx + (h as f32 - cy).powi(2)).sqrt();
    let r = far * (1.0 - e * e * (3.0 - 2.0 * e));
    bands(canvas, row, |y0, band| {
        for (ri, o) in band.chunks_exact_mut(row).enumerate() {
            let dy = (y0 + ri) as f32 + 0.5 - cy;
            let inside = r * r - dy * dy;
            let half = if inside > 0.0 { inside.sqrt() } else { -1.0 };
            for (x, px) in o.chunks_exact_mut(4).enumerate() {
                let dx = (x as f32 + 0.5 - cx).abs();
                if dx < half - 1.5 { continue; }
                // (the edge: soft over a pixel or two)
                let d = if half < 0.0 { 2.0 } else { ((dx * dx + dy * dy).sqrt() - r).clamp(-0.5, 2.0) };
                let keep = (0.5 - d).clamp(0.0, 1.0);
                for c in 0..3 { px[c] = (px[c] as f32 * keep) as u8; }
                px[3] = 255;
            }
        }
    });
    if r > 1.0 {
        if let Some(mut pm) = PixmapMut::from_bytes(canvas, w as u32, h as u32) {
            let mut ac = accent; ac.set_alpha(0.9 * (1.0 - e).max(0.25));
            let mut pt = Paint::default(); pt.anti_alias = true; pt.set_color(ac);
            if let Some(c) = PathBuilder::from_circle(cx, cy, r) { pm.stroke_path(&c, &pt, &Stroke { width: (3.0 * s).min(r * 0.4), ..Default::default() }, Transform::identity(), None); }
        }
    } else { canvas.chunks_exact_mut(4).for_each(|p| { p[0] = 0; p[1] = 0; p[2] = 0; p[3] = 255; }); }
}

/// Blinds: the words, their letters drawing together from wide apart, a short accent bar
/// opening above them, the smaller words under
fn blinds_card(p: &mut Painter, pm: &mut PixmapMut, s: f32, action: &str, at: &At) {
    let (lw, lh) = (pm.width() as f32 / s, pm.height() as f32 / s);
    let (_, title, sub) = words(action);
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    let size = 38.0;
    let k = at.piece(0.0);
    if k > 0.0 {
        let chars: Vec<String> = title.chars().map(|c| c.to_string()).collect();
        let widths: Vec<f32> = chars.iter().map(|c| p.width_k(c, size * s, 5) / s).collect();
        let track = 16.0 * (1.0 - k) + 1.5;
        let full = widths.iter().sum::<f32>() + track * chars.len().saturating_sub(1) as f32;
        let mut x = cx - full / 2.0;
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(k);
        for (c, cw) in chars.iter().zip(&widths) { p.text_k(pm, c, x * s, (cy - 6.0) * s, size * s, ink, 5); x += cw + track; }
    }
    let bk = at.piece(0.15);
    if bk > 0.0 {
        let mut pt = Paint::default(); pt.anti_alias = true; pt.set_color(p.colors.accent);
        let bw = 56.0 * bk;
        if let Some(r) = Rect::from_xywh((cx - bw / 2.0) * s, (cy - 50.0) * s, bw * s, 3.0 * s) { pm.fill_rect(r, &pt, Transform::identity(), None); }
    }
    let sk = at.piece(0.3);
    if sk > 0.0 {
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(0.65 * sk);
        let sw = p.width_k(sub, 15.0 * s, 0);
        p.text_k(pm, sub, cx * s - sw / 2.0, (cy + 38.0 + (1.0 - sk) * 8.0) * s, 15.0 * s, ink, 0);
    }
}

/// Blinds closing (`k` 0..1): each slat goes black from its top down, the top ones first, a thin
/// accent line at each one's edge as it comes down
fn blinds_close(canvas: &mut [u8], w: usize, h: usize, k: f32, accent: Color) {
    let row = w * 4;
    if canvas.len() != row * h || h == 0 { return; }
    let n = slats(h);
    let sh = h.div_ceil(n);
    let ac = accent.premultiply().to_color_u8();
    // (the palette's colours are already in the buffer's order: draw::c)
    let ac = [ac.red(), ac.green(), ac.blue()];
    bands(canvas, row, |y0, band| {
        for (ri, o) in band.chunks_exact_mut(row).enumerate() {
            let y = y0 + ri;
            let i = y / sh;
            // (the top one closed by 0.5, the bottom one by 0.9)
            let f = (k * 2.5 - i as f32 / n as f32).clamp(0.0, 1.0);
            let f = f * f * (3.0 - 2.0 * f);
            let down = f * sh as f32;
            let pos = (y % sh) as f32;
            if pos + 1.0 <= down {
                for px in o.chunks_exact_mut(4) { px[0] = 0; px[1] = 0; px[2] = 0; px[3] = 255; }
            } else if f > 0.0 && f < 1.0 && pos < down + 2.0 {
                // (the edge coming down: the accent, over the picture)
                for px in o.chunks_exact_mut(4) { px[..3].copy_from_slice(&ac); px[3] = 255; }
            }
        }
    });
}

/// Pixels: the icon big, the words, and a row of squares filling one after another
fn pixels_card(p: &mut Painter, pm: &mut PixmapMut, s: f32, action: &str, at: &At) {
    let (lw, lh) = (pm.width() as f32 / s, pm.height() as f32 / s);
    let (icon, title, sub) = words(action);
    let (cx, cy) = (lw / 2.0, lh / 2.0);
    // (in steps, as an old screen would)
    let step = |x: f32| (x * 4.0).floor() / 4.0;
    let ms = if at.moving { at.ms } else { 100_000.0 };
    let ik = step(at.piece(0.0));
    if ik > 0.0 { let mut ink = p.colors.text; ink.set_alpha(ik); crate::cc::glyph(p, pm, icon, cx, cy - 46.0, 56.0, ink, s); }
    let tk = step(at.piece(0.15));
    if tk > 0.0 {
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(tk);
        let tw = p.width_k(title, 26.0 * s, 5);
        p.text_k(pm, title, cx * s - tw / 2.0, (cy + 22.0) * s, 26.0 * s, ink, 5);
    }
    // twelve squares, one more each 110 ms from 0.3 s
    let n = 12;
    let filled = (((ms - 300.0) / 110.0).floor().max(0.0) as usize).min(n);
    let (sq, gap) = (10.0, 6.0);
    let x0 = cx - (n as f32 * sq + (n - 1) as f32 * gap) / 2.0;
    let rk = step(at.piece(0.2));
    if rk > 0.0 {
        let mut pt = Paint::default();
        for i in 0..n {
            let mut c = if i < filled { p.colors.accent } else { p.colors.text };
            c.set_alpha(if i < filled { rk } else { 0.18 * rk });
            pt.set_color(c);
            if let Some(r) = Rect::from_xywh((x0 + i as f32 * (sq + gap)) * s, (cy + 54.0) * s, sq * s, sq * s) { pm.fill_rect(r, &pt, Transform::identity(), None); }
        }
    }
    let sk = step(at.piece(0.32));
    if sk > 0.0 {
        let mut ink = words_ink(Color::WHITE, p); ink.set_alpha(0.6 * sk);
        let sw = p.width_k(sub, 13.0 * s, 0);
        p.text_k(pm, sub, cx * s - sw / 2.0, (cy + 94.0) * s, 13.0 * s, ink, 0);
    }
}

/// Pixels closing (`k` 0..1): block by block in no order the screen goes out, each block
/// flashing the accent on its way to black
fn pixels_close(canvas: &mut [u8], w: usize, h: usize, k: f32, accent: Color) {
    let row = w * 4;
    if canvas.len() != row * h || h == 0 { return; }
    let bs = block(w);
    let ac = accent.to_color_u8();
    let ac = [ac.red() as f32, ac.green() as f32, ac.blue() as f32];
    bands(canvas, row, |y0, band| {
        for (ri, o) in band.chunks_exact_mut(row).enumerate() {
            let by = (y0 + ri) / bs;
            for (bx, run) in o.chunks_mut(bs * 4).enumerate() {
                let t = ((k * 1.4 - dice(bx, by)) / 0.3).clamp(0.0, 1.0);
                if t <= 0.0 { continue; }
                let flash = (t * std::f32::consts::PI).sin() * 0.6;
                let keep = 1.0 - t;
                for px in run.chunks_exact_mut(4) {
                    for c in 0..3 { px[c] = ((px[c] as f32 * (1.0 - flash) + ac[c] * flash) * keep) as u8; }
                    px[3] = 255;
                }
            }
        }
    });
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
    fn a_picture_read_in_stretches_is_whole() {
        let (w, h) = (37usize, 23usize);
        let mut b = format!("P6\n{w} {h}\n255\n").into_bytes();
        b.extend((0..w * h * 3).map(|i| (i * 7 % 251) as u8));
        let p = super::ppm(&b).unwrap();
        for (i, d) in p.data().chunks_exact(4).enumerate() { let c = |k: usize| ((i * 3 + k) * 7 % 251) as u8; assert_eq!(d, [c(2), c(1), c(0), 255], "{i}"); }
    }
    #[test]
    #[ignore]
    fn bench_frame() {
        let (w, h) = (2560u32, 1440u32);
        let mut px = Pixmap::new(w, h).unwrap();
        for (i, b) in px.data_mut().iter_mut().enumerate() { *b = (i * 7 % 251) as u8; }
        let sh = shot(&px, w, h).unwrap();
        let mut p = Painter::new();
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        for (label, ms, closing) in [("blend", 300.0, None), ("settled", 1200.0, None), ("fading", 1900.0, Some(200.0))] {
            let at = At::new(ms, closing, 1.0);
            let t = std::time::Instant::now();
            for _ in 0..20 { back(&mut canvas, w as usize, Some(&sh), at.bg, Style::Glow); paint(&mut p, &mut canvas, w, h, 1.0, "poweroff", &at, false, Style::Glow, true); }
            eprintln!("{label}: {:.2} ms a frame", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
        let t = std::time::Instant::now();
        let bk = canvas.clone();
        for _ in 0..20 { canvas.copy_from_slice(&bk); }
        eprintln!("copy: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        let at = At::new(1200.0, None, 1.0);
        let _ = std::time::Instant::now();
        for st in Style::ALL { let t = std::time::Instant::now(); for _ in 0..20 { paint(&mut p, &mut canvas, w, h, 1.0, "poweroff", &at, false, st, false); } eprintln!("{st:?} card: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0); }
        let at = At::new(1900.0, Some(150.0), 1.0);
        let t = std::time::Instant::now();
        for _ in 0..20 { paint(&mut p, &mut canvas, w, h, 1.0, "poweroff", &at, false, Style::Tv, false); }
        eprintln!("tv collapse: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        for st in [Style::Iris, Style::Blinds, Style::Pixels] {
            let t = std::time::Instant::now();
            for _ in 0..20 { back(&mut canvas, w as usize, Some(&sh), 0.5, st); }
            eprintln!("{st:?} back: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
            let t = std::time::Instant::now();
            for _ in 0..20 { paint(&mut p, &mut canvas, w, h, 1.0, "poweroff", &at, false, st, false); }
            eprintln!("{st:?} closing: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }
    /// the closing frames of the styles that close their own way, side by side (BYE_OUT: a PNG)
    #[test]
    #[ignore]
    fn closing_sheet() {
        let Ok(out) = std::env::var("BYE_OUT") else { return };
        let (w, h) = (640u32, 360u32);
        let mut px = Pixmap::new(w, h).unwrap();
        for (i, b) in px.data_mut().chunks_exact_mut(4).enumerate() { let (x, y) = (i as u32 % w, i as u32 / w); b[0] = (x * 255 / w) as u8; b[1] = (y * 255 / h) as u8; b[2] = 160; b[3] = 255; }
        let sh = shot(&px, w, h).unwrap();
        let mut p = Painter::new();
        let ks = [0.0f32, 0.15, 0.35, 0.55, 0.75];
        let mut sheet = Pixmap::new(w * ks.len() as u32, h * 3).unwrap();
        for (r, st) in [Style::Iris, Style::Blinds, Style::Pixels].into_iter().enumerate() {
            for (c, k) in ks.iter().enumerate() {
                let mut canvas = vec![0u8; (w * h * 4) as usize];
                back(&mut canvas, w as usize, Some(&sh), 1.0, st);
                let at = At::new(1700.0 + k * 420.0, Some(k * 420.0), 1.0);
                paint(&mut p, &mut canvas, w, h, 1.0, "reboot", &at, false, st, true);
                // (BGRA → RGBA for the PNG)
                for q in canvas.chunks_exact_mut(4) { q.swap(0, 2); }
                let fr = Pixmap::from_vec(canvas, tiny_skia::IntSize::from_wh(w, h).unwrap()).unwrap();
                crate::draw::blit_over(&mut sheet.as_mut(), &fr, (c as u32 * w) as i32, (r as u32 * h) as i32, None);
            }
        }
        sheet.save_png(out).unwrap();
    }
    #[test]
    fn reads_ppm() {
        let mut b = b"P6\n# hi\n2 1\n255\n".to_vec();
        b.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        let pm = ppm(&b).unwrap();
        assert_eq!((pm.width(), pm.height()), (2, 1));
        assert_eq!(&pm.data()[..4], &[30, 20, 10, 255]);
    }
}
