//! The widgets' Cyberpunk looks, after Cyberpunk 2077's own screens and Edgerunners: plates with a
//! raised tab and cut corners, print and barcodes too small to matter, readings in slanted blocks.
//! One design in three sets of colours (Styles → Cyberpunk colours): the game's red HUD, its
//! yellow, and the anime's, where words leave the Sandevistan's trail of themselves.

use crate::i18n::Caps as _;
use crate::draw::{c, Painter};
use crate::faces::{alpha, fill, opt_num, opt_on, opt_str, stroke, Buttons, Now};
use crate::wfaces::{elide, fit_px, icon};
use tiny_skia::{Color, FillRule, Mask, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint, Transform};

/// what stands out on a panel of the shell's own, by the colours picked
pub fn shout() -> Color { match scheme() { Scheme::Hud => hex(0x5ef6ff), Scheme::Yellow => hex(0xff003c), Scheme::Edge => hex(0xff2a7f) } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scheme { Hud, Yellow, Edge }
/// the colours picked for everything Cyberpunk (theme.cyber.colours)
pub fn scheme() -> Scheme {
    #[cfg(test)]
    if let Some(s) = tests::PICKED.with(|p| p.get()) { return s; }
    match crate::settings::get("theme.cyber.colours").as_str() { Some("yellow") => Scheme::Yellow, Some("edgerunners") => Scheme::Edge, _ => Scheme::Hud }
}

/// a widget's plate and the colours on it: the tab (and the print on it), the lines, what shouts,
/// readings, words, small print; where there's room, and the size things go by
struct Card { sc: Scheme, tag: Color, on: Color, edge: Color, hot: Color, val: Color, ink: Color, dim: Color, bold: u8, semi: u8, u: f32, x: f32, y: f32, w: f32, h: f32 }

fn hex(v: u32) -> Color { c((v >> 16) as u8, (v >> 8) as u8, v as u8, 255) }
fn own(p: &Painter, n: &Now, key: &str, d: Color) -> Color {
    match opt_str(n.o, key, "") { "" => d, "accent" => p.colors.accent, "text" => p.colors.text, v if v.len() == 7 && v.starts_with('#') => crate::faces::opt_col(p, n.o, key, d), _ => d }
}
/// how solid the plate is when it isn't set
pub fn plate_alpha() -> f64 { if scheme() == Scheme::Yellow { 1.0 } else { 0.95 } }

fn over(pm: &mut PixmapMut, pic: &Pixmap, x: i32, y: i32) { crate::draw::blit_over(pm, &pic, x, y, None); }
fn poly(pts: &[(f32, f32)]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for (i, q) in pts.iter().enumerate() { if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    pb.close();
    pb.finish()
}
fn shape(pm: &mut PixmapMut, pts: &[(f32, f32)], col: Color) { if let Some(q) = poly(pts) { fill(pm, &q, col); } }
fn rect(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, col: Color) { shape(pm, &[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], col); }
fn line(pm: &mut PixmapMut, pts: &[(f32, f32)], w: f32, col: Color) {
    let mut pb = PathBuilder::new();
    for (i, q) in pts.iter().enumerate() { if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
    if let Some(q) = pb.finish() { stroke(pm, &q, col, w); }
}
fn hash(t: &str) -> u32 { t.bytes().fold(2_166_136_261, |a, b| (a ^ b as u32).wrapping_mul(16_777_619)) }
fn mix(a: Color, b: Color, t: f32) -> Color { let m = |x: f32, y: f32| x + (y - x) * t; Color::from_rgba(m(a.red(), b.red()), m(a.green(), b.green()), m(a.blue(), b.blue()), m(a.alpha(), b.alpha())).unwrap_or(a) }

/// a picture by a few of its dots: another song's cover may come at the same place
fn sum(a: &Pixmap) -> u32 { a.data().iter().step_by(a.data().len() / 97 + 1).fold(a.width(), |k, b| (k ^ *b as u32).wrapping_mul(16_777_619)) }

/// two box blurs each way (`k` px to each side): near enough to a round one. Whole rows at a time,
/// also from row to row: a column at a time was most of what the glowing clock cost
fn soften(mut a: Vec<u8>, w: usize, h: usize, k: usize) -> Vec<u8> {
    let mut b = vec![0u8; a.len()];
    let n = 2 * k as u32 + 1;
    // (dividing by the same small number each time: a multiplication, exact for these sums)
    let part = (1u64 << 32).div_ceil(n as u64);
    let share = |s: u32| ((s as u64 * part) >> 32) as u8;
    let row = w * 4;
    if row == 0 { return a; }
    let mut sums = vec![0u32; row];
    for _ in 0..2 {
        for (from, to) in a.chunks_exact(row).zip(b.chunks_exact_mut(row)) {
            // (nothing on this row)
            if from.iter().all(|v| *v == 0) { to.fill(0); continue; }
            let mut s = [0u32; 4];
            for q in from.chunks_exact(4).take(k) { for c in 0..4 { s[c] += q[c] as u32; } }
            for j in 0..w {
                if j + k < w { for c in 0..4 { s[c] += from[(j + k) * 4 + c] as u32; } }
                if j > k { for c in 0..4 { s[c] -= from[(j - k - 1) * 4 + c] as u32; } }
                for c in 0..4 { to[j * 4 + c] = share(s[c]); }
            }
        }
        sums.fill(0);
        for r in b.chunks_exact(row).take(k) { for (s, v) in sums.iter_mut().zip(r) { *s += *v as u32; } }
        for (j, to) in a.chunks_exact_mut(row).enumerate() {
            if j + k < h { for (s, v) in sums.iter_mut().zip(&b[(j + k) * row..]) { *s += *v as u32; } }
            if j > k { for (s, v) in sums.iter_mut().zip(&b[(j - k - 1) * row..]) { *s -= *v as u32; } }
            for (o, s) in to.iter_mut().zip(&sums) { *o = share(*s); }
        }
    }
    a
}
/// a soft light round what `draw` draws in a `w`×`h` box at (x, y): it blurred, then itself
fn glowing(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, strength: f32, draw: impl FnOnce(&mut PixmapMut, f32, f32)) {
    let pad = (r * 2.0).ceil();
    let (px, py) = ((x - pad).floor(), (y - pad).floor());
    let Some(mut pic) = Pixmap::new((w + 2.0 * pad + 2.0).max(1.0) as u32, (h + 2.0 * pad + 2.0).max(1.0) as u32) else { return };
    draw(&mut pic.as_mut(), x - px, y - py);
    let (w, h, k) = (pic.width() as usize, pic.height() as usize, (r / 2.0).max(1.0) as usize);
    let a = soften(pic.data().to_vec(), w, h, k);
    if let Some(size) = tiny_skia::IntSize::from_wh(w as u32, h as u32) && let Some(soft) = Pixmap::from_vec(a, size) {
        for part in [strength.min(1.0), (strength - 1.0).clamp(0.0, 1.0)] { if part > 0.01 { pm.draw_pixmap(px as i32, py as i32, soft.as_ref(), &PixmapPaint { opacity: part, ..Default::default() }, Transform::identity(), None); } }
    }
    over(pm, &pic, px as i32, py as i32);
}

/// the plate: a tab (`tab` px wide, `step` tall) standing up from its top edge, the bottom right cut
fn outline(w: f32, h: f32, tab: f32, step: f32, cut: f32, i: f32, sc: Scheme) -> Vec<(f32, f32)> {
    let (r, b, k) = (w - i, h - i, i * 0.414);
    let mut v = if sc == Scheme::Edge { let q = cut * 0.5; vec![(i, q + k), (q + k, i)] } else { vec![(i, i)] };
    v.extend([(tab + k, i), (tab + step + k, step + i), (r, step + i), (r, b - cut - k), (r - cut - k, b)]);
    // (a notch out of its foot)
    let (n0, n1, d) = (w * 0.34, w * 0.52, step * 0.45);
    if sc != Scheme::Yellow { v.extend([(n1 - k, b), (n1 - d - k, b - d), (n0 + d + k, b - d), (n0 + k, b)]); }
    v.push((i, b));
    v
}

/// What the music widget's tab says: nothing yet, its name, that it's on air
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tab { #[default] Bare, Idle, Air }
impl Tab { fn words(self) -> &'static str { match self { Tab::Bare => "", Tab::Idle => "Radioport", Tab::Air => "Radioport // On air" } } }
/// The tab on its way from one to the other: it shoots out and the new letters are decoded one
/// after another, the lamp flickering on at the end; back in as the song stops
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shift { from: Tab, to: Tab, ms: f32 }
const SHIFT_MS: f32 = 1080.0;
/// a song that ends stays on air this long: the next one is mostly there by then
const LINGER: std::time::Duration = std::time::Duration::from_millis(450);
thread_local! {
    /// the widget being drawn has its tab moving (anywhere else, the lock screen, the editor: as it ends)
    pub static SHIFT: std::cell::Cell<Option<Shift>> = const { std::cell::Cell::new(None) };
}
#[derive(Clone, Default)]
pub struct TabAt { to: Option<Tab>, from: Tab, since: Option<std::time::Instant> }
impl TabAt {
    /// what it's to say now; how far it is, while it moves (`speed` the animations' own, 0: off)
    pub fn step(&mut self, playing: bool, now: std::time::Instant, speed: f32) -> Option<Shift> {
        let want = if playing { Tab::Air } else { Tab::Idle };
        if self.to != Some(want) {
            let waits = self.since.is_some_and(|t| t > now) && self.from == want;
            self.from = self.to.unwrap_or(Tab::Bare);
            self.to = Some(want);
            self.since = if waits { None } else if self.from == Tab::Air { Some(now + LINGER) } else { Some(now) };
        }
        if speed <= 0.0 { self.since = None; }
        let ms = now.saturating_duration_since(self.since?).as_secs_f32() * 1000.0 * speed;
        if ms >= SHIFT_MS { self.since = None; return None; }
        Some(Shift { from: self.from, to: want, ms })
    }
}
impl Shift {
    fn out(&self) -> bool { self.to != Tab::Bare && self.from != Tab::Air }
    /// how wide the tab is between the two (a little past the end before it settles)
    fn wide(&self) -> f32 {
        if self.out() { let t = (self.ms / 330.0).min(1.0) - 1.0; 1.0 + 2.3 * t * t * t + 1.3 * t * t }
        else { let t = ((self.ms - 130.0) / 380.0).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
    }
    /// the `k`th of the `n` letters that come or go: gone, still a cipher (which), or itself
    fn letter(&self, k: usize, n: usize) -> Letter {
        let n = n.max(1);
        let cipher = || Letter::Cipher(hash(&format!("{k}|{}", (self.ms / 42.0) as u32)));
        if self.out() {
            let at = 130.0 + k as f32 * (520.0 / n as f32).min(48.0);
            if self.ms < at { Letter::Gone } else if self.ms < at + 170.0 { cipher() } else { Letter::Itself }
        } else {
            let at = 40.0 + (n - 1 - k.min(n - 1)) as f32 * (260.0 / n as f32).min(30.0);
            if self.ms < at { Letter::Itself } else if self.ms < at + 80.0 { cipher() } else { Letter::Gone }
        }
    }
    /// the lamp: how much light is on the tab (two blinks, then it dies down)
    fn lamp(&self) -> f32 {
        if self.to != Tab::Air { return 0.0; }
        match self.ms { m if (760.0..810.0).contains(&m) => 0.4, m if (860.0..900.0).contains(&m) => 0.5, m if m >= 900.0 => 0.4 * (1.0 - (m - 900.0) / (SHIFT_MS - 900.0)).max(0.0), _ => 0.0 }
    }
}
#[derive(PartialEq, Debug)]
enum Letter { Gone, Cipher(u32), Itself }

fn card(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, label: &str) -> Card { card_at(p, pm, w, h, s, n, label, None) }
#[allow(clippy::too_many_arguments)]
fn card_at(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, label: &str, shift: Option<Shift>) -> Card {
    let sc = scheme();
    let framed = opt_on(n.o, "frame", true);
    // (yellow with no plate: its black print would stand on the wallpaper)
    let sc = if sc == Scheme::Yellow && !framed { Scheme::Hud } else { sc };
    let (tag, on, edge, hot, val, ink, dim, back) = match sc {
        Scheme::Hud => (hex(0xff5147), hex(0x14050a), hex(0xff5147), hex(0xfcee0a), hex(0x5ef6ff), hex(0xffd9d4), hex(0xc0564f), hex(0x12060b)),
        Scheme::Yellow => (hex(0x0b0a08), hex(0xfcee0a), hex(0x0b0a08), hex(0xe8002e), hex(0x0b0a08), hex(0x0b0a08), alpha(hex(0x0b0a08), 0.66), hex(0xfcee0a)),
        Scheme::Edge => (hex(0xf6f000), hex(0x08060d), hex(0xf6f000), hex(0xff2a7f), hex(0xf4fff0), hex(0xf4fff0), hex(0x35e08a), hex(0x08060d)),
    };
    let (tag, edge) = (own(p, n, "mainColor", tag), own(p, n, "accentColor", edge));
    let on = if tag.blue() * 0.3 + tag.green() * 0.59 + tag.red() * 0.11 > 0.3 { hex(0x0b0709) } else { on };
    let (bold, semi) = (p.font_k("Rajdhani", 3), p.font_k("Rajdhani", 5));
    let u = w.min(h * 1.25).max(60.0 * s);
    let pad = (u * 0.06).clamp(8.0 * s, 20.0 * s);
    let (th, px) = ((u * 0.115).clamp(14.0 * s, 30.0 * s), (u * 0.085).clamp(10.0 * s, 22.0 * s));
    let say = |l: &str| if l.is_empty() { String::new() } else { crate::i18n::tr(l).caps() };
    let up = say(label);
    // (a long name in smaller letters: it was cut off at the tab's end, in the languages with long words)
    let fit = |p: &mut Painter, up: &str| {
        let long = |p: &mut Painter, px: f32| p.width_k(up, px, bold) + px * 0.07 * up.chars().count() as f32;
        let room = w * 0.72 - 2.2 * pad;
        let l = long(p, px);
        let px = if l > room { (px * room / l).max(px * 0.6) } else { px };
        (px, (long(p, px) + 2.2 * pad).min(w * 0.72))
    };
    let (px, tab) = fit(p, &up);
    let gap = px * 0.07;
    let step = th * 0.5;
    let cut = (u * 0.13).clamp(9.0 * s, 34.0 * s);
    // (the plate and the tab's words, spaced out: kept while the widget's drawn again and again)
    let a = opt_num(n.o, "bgOpacity", plate_alpha()).clamp(0.0, 1.0) as f32;
    // (the music widget's print is its own whatever its tab says)
    let id = hash(if label == Tab::Air.words() { Tab::Idle.words() } else { label });
    let y = th + pad * 0.7;
    let card = Card { sc, tag, on, edge, hot, val, ink, dim, bold, semi, u, x: pad, y, w: (w - 2.0 * pad).max(1.0), h: (h - y - pad).max(1.0) };
    if let Some(m) = shift {
        let (was, will) = (say(m.from.words()), say(m.to.words()));
        let (a0, a1) = (if was.is_empty() { (px, 0.0) } else { fit(p, &was) }, fit(p, &will));
        let k = m.wide();
        let (px, tab) = (a0.0 + (a1.0 - a0.0) * k.clamp(0.0, 1.0), (a0.1 + (a1.1 - a0.1) * k).clamp(0.0, w - step - pad));
        if framed {
            plate(p, pm, w, h, s, sc, a, (tab, step, cut, th, pad), (tag, edge, hot, back), id, semi);
            let light = m.lamp();
            if light > 0.0 { shape(pm, &tag_shape(sc, tab, step, cut, th), if sc == Scheme::Yellow { alpha(hot, (light * 1.6).min(1.0)) } else { alpha(Color::WHITE, light) }); }
            // (what's thrown ahead of it as it shoots out)
            if m.out() {
                for (late, far) in [(0.0, 34.0), (70.0, 20.0)] {
                    let t = (m.ms - late) / 360.0;
                    if !(0.0..1.0).contains(&t) { continue; }
                    let (d, fat, end) = ((3.0 + far * t) * s, 4.0 * s * (1.0 - t * 0.5), tab + step - (th - step));
                    shape(pm, &[(tab + d, 0.0), (tab + d + fat, 0.0), (tab + step + d + fat, step), (end + d + fat, th), (end + d, th), (tab + step + d, step)], alpha(hot, 1.0 - t));
                }
            }
        }
        let words: Vec<char> = if m.out() { will.chars() } else { was.chars() }.collect();
        let same = was.chars().zip(will.chars()).take_while(|(a, b)| a == b).count();
        let col = if framed { on } else { tag };
        // (it starts with a jolt)
        let jolt = if m.ms < 90.0 && m.ms > 0.0 { [1.5, -2.0, 1.0][(m.ms / 30.0) as usize % 3] * s } else { 0.0 };
        let mut x = pad * 1.1 + jolt;
        for (i, ch) in words.iter().enumerate() {
            let mut b = [0u8; 4];
            let t: &str = ch.encode_utf8(&mut b);
            let cw = p.width_k(t, px, bold);
            if x + cw > if framed { tab + step * 0.7 } else { w * 0.72 } { break; }
            match if i < same { Letter::Itself } else { m.letter(i - same, words.len() - same) } {
                Letter::Itself => { p.text_k(pm, t, x, th / 2.0 + s, px, col, bold); }
                Letter::Cipher(r) if *ch != ' ' => {
                    let c = b"0123456789ABCDEF#<>/_"[r as usize % 21] as char;
                    let mut b = [0u8; 4];
                    let c: &str = c.encode_utf8(&mut b);
                    let own = p.width_k(c, px, bold);
                    p.text_k(pm, c, x + (cw - own) / 2.0, th / 2.0 + s, px, hot, bold);
                }
                _ => {}
            }
            x += cw + gap;
        }
        return card;
    }
    let key = format!("plate|{framed}|{sc:?}|{a}|{tab}|{up}|{:?}|{:?}", tag.to_color_u8(), edge.to_color_u8());
    crate::wmanga::kept(pm, &key, true, |pm| {
        if framed { plate(p, pm, w, h, s, sc, a, (tab, step, cut, th, pad), (tag, edge, hot, back), id, semi); }
        let mut x = pad * 1.1;
        let col = if framed { on } else { tag };
        let room = w * 0.72 - pad;
        for ch in up.chars() { if x > room { break; } let mut b = [0u8; 4]; x = p.text_k(pm, ch.encode_utf8(&mut b), x, th / 2.0 + s, px, col, bold) + gap; }
    });
    card
}
/// the tab, its end slanted both ways
fn tag_shape(sc: Scheme, tab: f32, step: f32, cut: f32, th: f32) -> [(f32, f32); 6] {
    let c = if sc == Scheme::Edge { cut * 0.5 } else { 0.0 };
    [(c, 0.0), (tab, 0.0), (tab + step, step), (tab + step - (th - step), th), (0.0, th), (0.0, c)]
}

#[allow(clippy::too_many_arguments)]
fn plate(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, sc: Scheme, a: f32, (tab, step, cut, th, pad): (f32, f32, f32, f32, f32), (tag, edge, hot, back): (Color, Color, Color, Color), id: u32, small: u8) {
    let lw = (1.3 * s).max(1.0);
    let Some(path) = poly(&outline(w, h, tab, step, cut, lw / 2.0, sc)) else { return };
    let Some(mut m) = Mask::new(pm.width(), pm.height()) else { return };
    m.fill_path(&path, FillRule::Winding, true, Transform::identity());
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, 0.0), tiny_skia::Point::from_xy(w * 0.3, h),
        vec![tiny_skia::GradientStop::new(0.0, alpha(mix(back, edge, if sc == Scheme::Hud { 0.16 } else { 0.03 }), a)), tiny_skia::GradientStop::new(0.75, alpha(back, a))],
        tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(tiny_skia::Shader::SolidColor(alpha(back, a)));
    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    // (inside it: scan lines, and a light slanting across)
    let mut lines = PathBuilder::new();
    let mut y = step;
    while y < h { if let Some(r) = tiny_skia::Rect::from_xywh(0.0, y, w, s.max(1.0)) { lines.push_rect(r); } y += 3.0 * s.max(1.0); }
    let mut soft = tiny_skia::Paint { anti_alias: false, ..Default::default() };
    soft.set_color(alpha(edge, a * if sc == Scheme::Yellow { 0.035 } else { 0.06 }));
    if let Some(q) = lines.finish() { pm.fill_path(&q, &soft, FillRule::Winding, Transform::identity(), Some(&m)); }
    if sc == Scheme::Edge {
        // (speed lines, as the trails run)
        let mut r = id | 1;
        let mut next = || { r ^= r << 13; r ^= r >> 17; r ^= r << 5; (r % 1000) as f32 / 1000.0 };
        for (i, col) in [hot, hex(0x19e3ff), hex(0x35e08a), hot, hex(0x8a3bff)].into_iter().enumerate() {
            let (y, len, x) = (step + (h - step) * (0.1 + 0.85 * next()), w * (0.15 + 0.3 * next()), w * (0.45 + 0.6 * next()));
            let mut q = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            q.set_color(alpha(col, a * 0.3));
            if let Some(r) = poly(&[(x - len, y + i as f32 % 2.0), (x, y - s), (x, y + s)]) { pm.fill_path(&r, &q, FillRule::Winding, Transform::identity(), Some(&m)); }
        }
    }
    if a <= 0.02 { return; }
    // (its edge: two ghosts of it beside it in the anime's colours)
    if sc == Scheme::Edge { for (d, col) in [(-1.6, hot), (1.6, hex(0x19e3ff))] { if let Some(q) = path.clone().transform(Transform::from_translate(d * s, 0.0)) { stroke(pm, &q, alpha(col, 0.55), lw); } } }
    stroke(pm, &path, if sc == Scheme::Yellow { edge } else { alpha(edge, 0.8) }, if sc == Scheme::Yellow { lw * 1.6 } else { lw });
    // the tab, solid, its end slanted
    shape(pm, &tag_shape(sc, tab, step, cut, th), tag);
    // the line on from it, and print nobody reads
    let x = tab + step + pad * 0.7;
    let py = step + (th - step) * 0.95 + 1.0 * s;
    let tiny = (th * 0.34).max(6.5 * s);
    let code = format!("{}_{:03X}-{:05}", ["TRN", "NC", "ARS", "MLT", "KRG"][(id % 5) as usize], id >> 20, id % 99_991);
    let cw = p.width_k(&code, tiny, small);
    if x + cw + pad * 3.0 < w {
        p.text_k(pm, &code, w - pad - cw, py, tiny, alpha(edge, 0.7), small);
        // (a barcode before it)
        let (mut bx, mut r) = (x, id | 1);
        while bx < (w - pad * 2.0 - cw).min(x + 60.0 * s) { r ^= r << 13; r ^= r >> 17; r ^= r << 5; let bw = (1 + r % 3) as f32 * s; rect(pm, bx, py - tiny * 0.4, bw, tiny * 0.8, alpha(edge, 0.6)); bx += bw + (1 + (r >> 8) % 3) as f32 * s; }
    }
    // the cut corner's own line, off the plate; a thick stretch of the left edge; three squares at the foot
    let g = 4.5 * s;
    if cut > 2.5 * g { line(pm, &[(w - s, h - cut + g * 2.0), (w - cut + g * 2.0, h - s)], 2.2 * s, if sc == Scheme::Yellow { hot } else { edge }); }
    if sc == Scheme::Yellow {
        // (hazard stripes along the foot)
        let (sh, sw) = (5.0 * s, 7.0 * s);
        let mut x = 0.0;
        while x < w * 0.42 { shape(pm, &[(x, h), (x + sw * 0.5, h), (x + sw * 0.5 + sh, h - sh), (x + sh, h - sh)], edge); x += sw; }
    } else {
        rect(pm, 0.0, h * 0.42, 3.0 * s, h * 0.3, edge);
        for i in 0..3 { rect(pm, w - cut - (14.0 + i as f32 * 6.0) * s, h - 6.0 * s, 3.0 * s, 3.0 * s, alpha(edge, 1.0 - i as f32 * 0.3)); }
    }
}

/// words in the look's own light: a glow on the HUD, a misprint on the yellow, the Sandevistan's
/// trail in the anime's. `x` their left end, `mid` their middle; returns their right end
#[allow(clippy::too_many_arguments)]
fn bright(p: &mut Painter, pm: &mut PixmapMut, cd: &Card, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
    let tw = p.width_k(t, px, k);
    match cd.sc {
        Scheme::Hud => glowing(pm, x, mid - px * 0.6, tw, px * 1.2, (px * 0.16).clamp(3.0, 18.0), 0.75, |pm, x, y| { p.text_k(pm, t, x, y + px * 0.6, px, col, k); }),
        Scheme::Yellow => { let d = (px * 0.035).max(1.0); p.text_k(pm, t, x + d, mid + d * 0.6, px, alpha(hex(0x00a8c4), 0.75), k); p.text_k(pm, t, x - d, mid, px, alpha(cd.hot, 0.6), k); p.text_k(pm, t, x, mid, px, col, k); }
        Scheme::Edge => {
            let d = (px * 0.075).max(1.6);
            for (i, (echo, a)) in [(0x8a3bff, 0.35), (0xff2a7f, 0.55), (0x19e3ff, 0.6), (0x35e08a, 0.8)].into_iter().enumerate() { p.text_k(pm, t, x + d * (4 - i) as f32 * 0.8, mid, px, alpha(hex(echo), a), k); }
            // (dark round it, so it stands off its trail)
            for q in [-1.0, 1.0] { p.text_k(pm, t, x + q * d * 0.35, mid, px, alpha(hex(0x08060d), 0.9), k); }
            p.text_k(pm, t, x, mid, px, col, k);
        }
    }
    x + tw
}
/// the same, kept while it stays as it is (the clock's time between two minutes, a song's name)
fn bright_kept(p: &mut Painter, pm: &mut PixmapMut, cd: &Card, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
    let tw = p.width_k(t, px, k);
    let pad = px * 0.35 + 40.0;
    let (bx, by) = ((x - pad).floor(), (mid - px * 0.6 - pad).floor());
    let (bw, bh) = ((tw + 2.0 * pad + px * 0.3).ceil() as u32 + 1, (px * 1.2 + 2.0 * pad).ceil() as u32 + 1);
    let key = format!("bright|{:?}|{t}|{px}|{k}|{:?}|{:?}|{}|{}", cd.sc, col.to_color_u8(), cd.hot.to_color_u8(), x - bx, mid - by);
    crate::wmanga::kept_box(pm, &key, (bx as i32, by as i32, bw, bh), |pm| { bright(p, pm, cd, t, x - bx, mid - by, px, col, k); });
    x + tw
}
/// how much of a box the anime's trail needs beside the words
fn trail(cd: &Card, h: f32) -> f32 { if cd.sc == Scheme::Edge { h * 0.2 } else { 0.0 } }

/// text as big as its box allows; `lit`: in the look's own light. `at` 0 left, 0.5 centred. Returns
/// its width
#[allow(clippy::too_many_arguments)]
fn text(p: &mut Painter, pm: &mut PixmapMut, cd: &Card, t: &str, x: f32, y: f32, w: f32, h: f32, col: Color, k: u8, lit: bool, at: f32) -> f32 {
    let t = crate::i18n::tr(t);
    let w = if lit { w - trail(cd, h) } else { w };
    if w < 2.0 || h < 2.0 || t.is_empty() { return 0.0; }
    let mut px = fit_px(p, t, k, w, h).max(8.0).min(h.max(8.0));
    // (letters land on whole pixels: a line can come out wider than its size says, and was cut
    // with … for a pixel)
    while px > 8.0 && p.width_k(t, px, k) + 1.0 > w { px = (px * 0.97).max(8.0); }
    let shown = elide(p, t, px, k, w);
    let tw = p.width_k(&shown, px, k);
    let tx = x + (w - tw).max(0.0) * at;
    if lit { bright_kept(p, pm, cd, &shown, tx, y + h / 2.0, px, col, k); } else { p.text_k(pm, &shown, tx, y + h / 2.0, px, col, k); }
    tw
}
/// a line of text of a set size, sitting in a row `h` tall
#[allow(clippy::too_many_arguments)]
fn label(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, y: f32, h: f32, px: f32, col: Color, k: u8, room: f32) -> f32 {
    let shown = elide(p, crate::i18n::tr(t), px, k, room);
    p.text_k(pm, &shown, x, y + h / 2.0, px, col, k)
}

/// a reading in slanted blocks: so many lit, the last one another colour
#[allow(clippy::too_many_arguments)]
fn bar(pm: &mut PixmapMut, cd: &Card, x: f32, y: f32, w: f32, h: f32, value: f32, count: usize, col: Color) {
    let lit = (value.clamp(0.0, 1.0) * count as f32).round() as usize;
    let lean = h * 0.45;
    let sp = (h * 0.28).clamp(1.0, 5.0);
    let bw = ((w - lean - sp * (count - 1) as f32) / count as f32).max(1.0);
    // (blocks of one colour as one shape: one by one they were half of what a clock's second cost)
    let blocks = |pm: &mut PixmapMut, which: std::ops::Range<usize>, ox: f32, oy: f32, col: Color| {
        let mut b = PathBuilder::new();
        for i in which { let q = ox + i as f32 * (bw + sp); b.move_to(q + lean, oy); b.line_to(q + lean + bw, oy); b.line_to(q + bw, oy + h); b.line_to(q, oy + h); b.close(); }
        if let Some(q) = b.finish() { fill(pm, &q, col); }
    };
    blocks(pm, lit..count, x, y, alpha(cd.edge, if cd.sc == Scheme::Yellow { 0.18 } else { 0.16 }));
    let end = if cd.sc == Scheme::Edge || value >= 0.85 { cd.hot } else { col };
    let all = |pm: &mut PixmapMut, x: f32, y: f32| if lit > 0 { blocks(pm, 0..lit - 1, x, y, col); blocks(pm, lit - 1..lit, x, y, end); };
    if cd.sc == Scheme::Yellow { all(pm, x, y); } else if lit > 0 { glowing(pm, x, y, lit as f32 * (bw + sp) + lean, h, (h * 0.5).clamp(2.0, 9.0), 0.6, all); }
}
/// corner brackets round a box
#[allow(clippy::too_many_arguments)]
fn brackets(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, len: f32, lw: f32, col: Color) {
    let (r, b) = (x + w, y + h);
    for v in [[(x, y + len), (x, y), (x + len, y)], [(r - len, y), (r, y), (r, y + len)], [(r, b - len), (r, b), (r - len, b)], [(x + len, b), (x, b), (x, b - len)]] { line(pm, &v, lw, col); }
}
/// a picture in a cut frame, in the look's two colours (`tint`) and scan lines over it
#[allow(clippy::too_many_arguments)]
fn framed(pm: &mut PixmapMut, cd: &Card, x: f32, y: f32, w: f32, h: f32, s: f32, tint: f32, draw: impl FnOnce(&mut PixmapMut)) {
    let (x, y, w, h) = (x.round(), y.round(), w.round(), h.round());
    let k = (w.min(h) * 0.16).min(26.0 * s);
    let pts = [(x, y), (x + w, y), (x + w, y + h - k), (x + w - k, y + h), (x, y + h)];
    let Some(path) = poly(&pts) else { return };
    fill(pm, &path, alpha(cd.edge, 0.14));
    if let (Some(mut pic), Some(mut m)) = (Pixmap::new(pm.width(), pm.height()), Mask::new(pm.width(), pm.height())) {
        draw(&mut pic.as_mut());
        m.fill_path(&path, FillRule::Winding, true, Transform::identity());
        let (lo, hi) = match cd.sc { Scheme::Hud => (hex(0x22060c), hex(0xff9a8c)), Scheme::Yellow => (hex(0x0b0a08), hex(0xfcee0a)), Scheme::Edge => (hex(0x1a0633), hex(0xc8ff7a)) };
        let pw = pic.width() as usize;
        for (i, q) in pic.data_mut().chunks_exact_mut(4).enumerate() {
            if q[3] == 0 { continue; }
            // (canvases are blue first, and so are the shell's colours: their red() is the blue)
            let l = (q[2] as f32 * 0.3 + q[1] as f32 * 0.59 + q[0] as f32 * 0.11) / q[3] as f32;
            let shade = if (i / pw) as f32 / s % 3.0 < 1.0 { 0.78 } else { 1.0 };
            for (j, (a, b)) in [(lo.red(), hi.red()), (lo.green(), hi.green()), (lo.blue(), hi.blue())].into_iter().enumerate() { let t = (a + (b - a) * l) * q[3] as f32; q[j] = ((q[j] as f32 * (1.0 - tint) + t * tint) * shade).min(q[3] as f32) as u8; }
        }
        pm.draw_pixmap(0, 0, pic.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&m));
    }
    stroke(pm, &path, cd.edge, (1.2 * s).max(1.0));
    let g = k * 0.45;
    line(pm, &[(x + w, y + h - k + g * 1.4), (x + w - k + g * 1.4, y + h)], 1.6 * s, cd.hot);
}
/// `layer` laid over `pm`, the rows from `y0` to `y1` cut into as many slices as `shifts`, each
/// pushed sideways by its shift (a share of `px`)
fn tear(pm: &mut PixmapMut, layer: &tiny_skia::Pixmap, y0: f32, y1: f32, shifts: &[f32], px: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    if layer.width() as usize != w || layer.height() as usize != h { return; }
    let (a, b) = (y0.max(0.0) as usize, (y1.ceil().max(0.0) as usize).min(h));
    let band = ((b.saturating_sub(a)) as f32 / shifts.len().max(1) as f32).max(1.0);
    let src = layer.data();
    let dst = pm.data_mut();
    for y in 0..h {
        let dx = if y >= a && y < b { shifts.get(((y - a) as f32 / band) as usize).map_or(0, |s| (s * px).round() as i32) } else { 0 };
        for x in 0..w {
            let sx = x as i32 - dx;
            if sx < 0 || sx >= w as i32 { continue; }
            let si = (y * w + sx as usize) * 4;
            let sa = src[si + 3] as u32;
            if sa == 0 { continue; }
            let di = (y * w + x) * 4;
            for k in 0..4 { dst[di + k] = (src[si + k] as u32 + dst[di + k] as u32 * (255 - sa) / 255) as u8; }
        }
    }
}

pub fn clock(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let h12 = crate::faces::hour12(n.o);
    let cd = card(p, pm, w, h, s, n, "Night City time");
    let fam = opt_str(n.o, "font", "");
    let bold = if fam.is_empty() { cd.bold } else { p.font_k(fam, 3) };
    // (a colour of its own for the digits, as it always could)
    let col = match opt_str(n.o, "mainColor", "") { "" => cd.val, _ => cd.tag };
    // the foot: the seconds as thirty blocks, the date over them
    let seg = (cd.u * 0.045).max(4.0 * s);
    bar(pm, &cd, cd.x, cd.y + cd.h - seg, cd.w, seg, (n.hms.2 / 2 + 1) as f32 / 30.0, 30, cd.edge);
    let dh = (cd.u * 0.1).clamp(10.0 * s, 40.0 * s);
    let dy = cd.y + cd.h - seg - cd.u * 0.035 - dh;
    let d = crate::wfaces::today();
    let x = label(p, pm, &crate::wfaces::day(d.wday).caps(), cd.x, dy, dh, dh, cd.hot, cd.bold, cd.w * 0.5);
    let x = label(p, pm, "//", x + dh * 0.35, dy, dh, dh, cd.dim, cd.semi, cd.w) + dh * 0.35;
    label(p, pm, &format!("{:02}.{:02}.{}", d.mday, d.mon + 1, d.year), x, dy, dh, dh, cd.ink, cd.semi, cd.x + cd.w - x);
    // the time over it, as big as fits, the seconds in a box beside it
    let (ty, th) = (cd.y, dy - cd.u * 0.01 - cd.y);
    if th < 6.0 { return; }
    let hour = if h12 { match n.hms.0 % 12 { 0 => 12, x => x } } else { n.hms.0 };
    let t = format!("{:02}:{:02}", hour, n.hms.1);
    let tight = p.glyph_k('8', 100.0, bold).map_or(70.0, |(m, _)| m.height as f32).max(1.0);
    let wide = p.width_k("88:88", 100.0, bold);
    let px = (th / tight * 90.0).min(cd.w * if cd.sc == Scheme::Edge { 0.72 } else { 0.78 } / wide * 100.0).max(10.0);
    let mid = ty + th / 2.0;
    let (a, de) = p.metrics(px, bold);
    let base = (mid + (a + de) / 2.0).round();
    // (a digit changing: the time glitches. Torn into slices pushed sideways, its colours split
    // wider, the old and the new digit flickering in turn until it locks: digitfade::glitch)
    let mut going: Option<f32> = None;
    let shown: String = t.chars().enumerate().map(|(i, ch)| match crate::digitfade::step(0, i, ch) {
        Some((was, v)) => { going = Some(going.map_or(v, |g: f32| g.min(v))); (ch, Some(was)) }
        None => (ch, None),
    }).collect::<Vec<_>>().into_iter().map(|(ch, was)| match (was, going) {
        (Some(was), Some(v)) => if crate::digitfade::glitch(v, n.hms.1 * 60 + n.hms.0, 1).0 { ch } else { was },
        _ => ch,
    }).collect();
    let draw = |p: &mut Painter, pm: &mut PixmapMut, split: f32| -> f32 {
        if split > 0.0 { p.text_k(pm, &shown, cd.x - split, mid, px, alpha(hex(0xff2a6d), 0.6), bold); p.text_k(pm, &shown, cd.x + split, mid, px, alpha(hex(0x00f0ff), 0.6), bold); }
        // (the digits themselves: one colour, a colour each, or a gradient over them)
        if opt_str(n.o, "colorMode", "solid") == "solid" { return if split > 0.0 { bright(p, pm, &cd, &shown, cd.x, mid, px, col, bold) } else { bright_kept(p, pm, &cd, &shown, cd.x, mid, px, col, bold) }; }
        let Some(mut layer) = Pixmap::new(pm.width(), pm.height()) else { return cd.x };
        let e = crate::wfaces::inked(p, &mut layer.as_mut(), n, &shown, cd.x, base, px, bold, col, 0, 0.0, 0.0);
        crate::wfaces::tint(p, &mut layer.as_mut(), n);
        over(pm, &layer, 0, 0);
        e
    };
    let end = match (going, Pixmap::new(pm.width(), pm.height())) {
        (Some(v), Some(mut layer)) => {
            let (_, shifts, wider) = crate::digitfade::glitch(v, n.hms.1 * 60 + n.hms.0, 9);
            let e = crate::digitfade::scoped(None, || draw(p, &mut layer.as_mut(), wider * px));
            tear(pm, &layer, ty, ty + th, &shifts, px);
            e
        }
        _ => crate::digitfade::scoped(None, || draw(p, pm, 0.0)),
    };
    let x = end + px * 0.1 + if cd.sc == Scheme::Edge { px * 0.24 } else { 0.0 };
    let bh = (px * 0.34).min(th);
    let bw = (cd.x + cd.w - x).min(bh * 1.35);
    if bw < bh * 0.7 { return; }
    let by = mid + px * 0.33 - bh;
    let k = bh * 0.25;
    shape(pm, &[(x, by), (x + bw, by), (x + bw, by + bh - k), (x + bw - k, by + bh), (x, by + bh)], cd.tag);
    let (spx, secs) = (bh * 0.86, format!("{:02}", n.hms.2));
    let sw = p.width_k(&secs, spx, cd.bold);
    p.text_k(pm, &secs, x + (bw - sw) / 2.0, by + bh / 2.0, spx, cd.on, cd.bold);
    if h12 { label(p, pm, if n.hms.0 < 12 { "AM" } else { "PM" }, x, by - bh * 0.7, bh * 0.6, bh * 0.6, cd.hot, cd.bold, bw); }
}

pub fn date(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Another day in NC");
    let d = crate::wfaces::today();
    let bh = (cd.u * 0.05).max(4.0 * s);
    let dh = cd.h - bh - cd.u * 0.03;
    let tw = text(p, pm, &cd, &format!("{:02}", d.mday), cd.x, cd.y, cd.w * 0.45, dh * 1.1, cd.val, cd.bold, true, 0.0);
    let x = cd.x + tw + trail(&cd, dh) + cd.u * 0.07;
    rect(pm, x - cd.u * 0.035, cd.y + dh * 0.14, 2.0 * s, dh * 0.72, cd.edge);
    text(p, pm, &cd, &crate::wfaces::day(d.wday).caps(), x, cd.y + dh * 0.1, cd.x + cd.w - x, dh * 0.45, cd.ink, cd.bold, false, 0.0);
    text(p, pm, &cd, &format!("{} {}", crate::wfaces::month(d.mon), d.year).caps(), x, cd.y + dh * 0.56, cd.x + cd.w - x, dh * 0.3, cd.dim, cd.semi, false, 0.0);
    // (the week, up to today)
    bar(pm, &cd, cd.x, cd.y + cd.h - bh, cd.w, bh, ((d.wday + 6) % 7 + 1) as f32 / 7.0, 7, cd.edge);
}

pub fn weather(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Sky over NC");
    let (ic, temp, words, city, feels) = match n.weather { Some(t) => (crate::desk::weather_icon(t.code, t.day), format!("{}°", t.temp.round()), crate::desk::describe(t.code), t.city.as_str(), Some(t.feels)), None => ("cloud", "--°".to_string(), "Net's flatlined", "", None) };
    let isz = (cd.h * 0.56).min(cd.w * 0.32);
    let (ix, iy) = (cd.x + cd.w - isz, cd.y);
    brackets(pm, ix, iy, isz, isz, isz * 0.2, 1.4 * s, cd.edge);
    if cd.sc == Scheme::Yellow { icon(p, pm, ic, ix + isz / 2.0, iy + isz / 2.0, isz * 0.74, cd.ink, true); }
    else { glowing(pm, ix, iy, isz, isz, 7.0 * s, 0.6, |pm, x, y| icon(p, pm, ic, x + isz / 2.0, y + isz / 2.0, isz * 0.74, if cd.sc == Scheme::Edge { cd.tag } else { cd.hot }, true)); }
    text(p, pm, &cd, &temp, cd.x, cd.y, cd.w - isz - cd.u * 0.05, cd.h * 0.6, cd.val, cd.bold, true, 0.0);
    let (h1, h2) = (cd.h * 0.2, cd.h * 0.16);
    let y = cd.y + cd.h - h1 - h2;
    text(p, pm, &cd, &words.caps(), cd.x, y, cd.w, h1, cd.ink, cd.bold, false, 0.0);
    let more = feels.map(|f| crate::i18n::trf("FEELS {}°", &[&f.round()])).unwrap_or_default();
    text(p, pm, &cd, &if city.is_empty() { more } else { format!("{} // {more}", city.caps()) }, cd.x, y + h1, cd.w, h2, cd.dim, cd.semi, false, 0.0);
}

pub fn music(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    use crate::faces::{NEXT, PLAY, PREV};
    let m = n.media;
    let has = !m.title.is_empty();
    let cd = card_at(p, pm, w, h, s, n, if has && m.playing { Tab::Air } else { Tab::Idle }.words(), SHIFT.with(|t| t.get()));
    // (the cover in the look's light)
    let side = cd.h.min(cd.w * 0.36);
    let top = cd.y + (cd.h - side) / 2.0;
    let art = n.art.filter(|_| has);
    crate::wmanga::kept(pm, &format!("cover|{:?}|{side}|{:?}|{:?}", cd.sc, cd.edge.to_color_u8(), art.map(sum)), false, |pm| framed(pm, &cd, cd.x, top, side, side, s, 0.45, |pm| if let Some(a) = art { crate::wfaces::cover(pm, a, cd.x, top, side, side, 0.0, 1.0); }));
    if n.art.is_none() || !has { icon(p, pm, "graphic_eq", cd.x + side / 2.0, top + side / 2.0, side * 0.5, cd.edge, true); }
    let x = cd.x + side + cd.u * 0.06;
    let room = cd.x + cd.w - x;
    text(p, pm, &cd, if has { &m.title } else { "Dead air" }, x, cd.y, room, (cd.h * 0.27).min(38.0 * s), cd.val, cd.bold, true, 0.0);
    if has { text(p, pm, &cd, &m.artist.caps(), x, cd.y + cd.h * 0.28, room, (cd.h * 0.15).min(20.0 * s), cd.dim, cd.bold, false, 0.0); }
    let (bh, by) = ((cd.h * 0.075).max(4.0 * s), cd.y + cd.h * 0.5);
    bar(pm, &cd, x, by, room, bh, if m.len > 0.0 { (m.pos / m.len) as f32 } else { 0.0 }, 24, cd.edge);
    let kh = cd.h * 0.28;
    let y = cd.y + cd.h - kh;
    let (kw, sp, lean) = ((room - kh * 0.2) / 3.0, kh * 0.1, kh * 0.28);
    let mut out = Vec::new();
    for (i, (glyph, id)) in [("skip_previous", PREV), (if has && m.playing { "pause" } else { "play_arrow" }, PLAY), ("skip_next", NEXT)].into_iter().enumerate() {
        let kx = x + i as f32 * (kw + sp);
        let (kx, kw) = (kx, kw - sp);
        let key = [(kx + lean, y), (kx + kw, y), (kx + kw - lean, y + kh), (kx, y + kh)];
        let hot = n.hover == Some(id);
        let solid = id == PLAY || hot;
        if solid { shape(pm, &key, if hot && id == PLAY { cd.hot } else { cd.tag }); } else { shape(pm, &key, alpha(cd.edge, 0.12)); if let Some(q) = poly(&key) { stroke(pm, &q, cd.edge, (1.2 * s).max(1.0)); } }
        icon(p, pm, glyph, kx + kw / 2.0, y + kh / 2.0, kh * 0.8, if solid { cd.on } else { cd.edge }, true);
        out.push((kx / s, y / s, kw / s, kh / s, id));
    }
    out
}

/// the sound as columns of blocks, the top one of each another colour
pub fn visualizer(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Chrome rock");
    // (upright blocks on whole pixels, put straight in: as soft-edged shapes, 600 of them 60 times a
    // second, they were most of what the whole desktop cost while music played)
    let gap = (2.0 * s).round().max(1.0) as i32;
    let (bw, bh) = ((cd.u * 0.035).clamp(4.0 * s, 14.0 * s).round() as i32, (cd.h / 18.0).clamp(3.0 * s, 12.0 * s).round() as i32);
    let count = ((cd.w as i32 / (bw + gap)) as usize).max(1);
    let rows = ((cd.h as i32 / (bh + gap)) as usize).max(1);
    let (x0, foot) = (cd.x.round() as i32, (cd.y + cd.h).round() as i32);
    let block = |pm: &mut PixmapMut, i: usize, j: usize, q: [u8; 4]| {
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let (l, top) = (x0 + i as i32 * (bw + gap), foot - j as i32 * (bh + gap) - bh);
        let (r, b) = ((l + bw).min(pw), (top + bh).min(ph));
        if l < 0 || l >= r { return; }
        let ia = 255 - q[3] as u32;
        let data = pm.data_mut();
        for y in top.max(0)..b {
            for d in data[((y * pw + l) * 4) as usize..((y * pw + r) * 4) as usize].chunks_exact_mut(4) {
                if ia == 0 { d.copy_from_slice(&q); } else { for c in 0..4 { d[c] = (q[c] as u32 + (d[c] as u32 * ia + 127) / 255) as u8; } }
            }
        }
    };
    let ink = |c: Color| { let c = c.premultiply().to_color_u8(); [c.red(), c.green(), c.blue(), c.alpha()] };
    let off = ink(alpha(cd.edge, 0.08));
    for i in 0..count { for j in (0..rows).step_by(3) { block(pm, i, j, off); } }
    let (low, high) = if cd.sc == Scheme::Hud { (ink(cd.edge), ink(cd.val)) } else { (ink(cd.tag), ink(cd.hot)) };
    for i in 0..count {
        let v = if n.levels.is_empty() { 0.0 } else { let at = i as f32 / (count.max(2) - 1) as f32 * (n.levels.len() - 1) as f32; let (a, b) = (at as usize, (at as usize + 1).min(n.levels.len() - 1)); n.levels[a] + (n.levels[b] - n.levels[a]) * at.fract() };
        let lit = ((v.clamp(0.0, 1.0) * rows as f32).round() as usize).clamp(1, rows);
        for j in 0..lit { block(pm, i, j, if j + 1 == lit { high } else { low }); }
    }
}

/// the month as a Breach Protocol's code matrix: today's row and column lit, today in brackets
pub fn calendar(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let d = crate::wfaces::today();
    let cd = card(p, pm, w, h, s, n, &format!("{} {}", crate::wfaces::month(d.mon), d.year));
    let first = ((d.wday + 7 - ((d.mday as usize - 1) % 7)) % 7 + 6) % 7;
    let days = crate::wfaces::month_days(d.year, d.mon) as usize;
    let rows = (first + days).div_ceil(7);
    let (cw, ch) = (cd.w / 7.0, cd.h / (rows + 1) as f32);
    let px = (ch * 0.62).min(cw * 0.55).max(8.0 * s);
    let at = first + d.mday as usize - 1;
    let (tc, tr) = ((at % 7) as f32, (at / 7 + 1) as f32);
    rect(pm, cd.x, cd.y + tr * ch, cd.w, ch, alpha(cd.edge, 0.2));
    rect(pm, cd.x + tc * cw, cd.y, cw, cd.h, alpha(cd.edge, 0.11));
    line(pm, &[(cd.x, cd.y + ch), (cd.x + cd.w, cd.y + ch)], s, alpha(cd.edge, 0.6));
    let say = |p: &mut Painter, pm: &mut PixmapMut, t: &str, i: usize, row: f32, col: Color, k: u8| { let tw = p.width_k(t, px, k); p.text_k(pm, t, cd.x + (i as f32 + 0.5) * cw - tw / 2.0, cd.y + (row + 0.5) * ch, px, col, k); };
    let heads = crate::cc::day_heads();
    let wide = heads.iter().map(|l| p.width_k(l, px, cd.bold)).fold(1.0, f32::max);
    let hpx = px * (cw * 0.84 / wide).min(1.0);
    for (i, l) in heads.iter().enumerate() { let tw = p.width_k(l, hpx, cd.bold); p.text_k(pm, l, cd.x + (i as f32 + 0.5) * cw - tw / 2.0, cd.y + 0.5 * ch, hpx, cd.edge, cd.bold); }
    let hol = crate::holidays::of_month(d.year, d.mon as u32 + 1);
    let (bx, by) = (cd.x + tc * cw, cd.y + tr * ch);
    rect(pm, bx + s, by + s, cw - 2.0 * s, ch - 2.0 * s, cd.tag);
    brackets(pm, bx - 2.0 * s, by - 2.0 * s, cw + 4.0 * s, ch + 4.0 * s, cw.min(ch) * 0.3, 1.8 * s, cd.hot);
    for day in 1..=days {
        let i = first + day - 1;
        let (now, off) = (day == d.mday as usize, hol >> day & 1 == 1);
        // (two figures each, as the matrix has them; a public holiday (#84) in the hot colour)
        say(p, pm, &format!("{day:02}"), i % 7, (i / 7 + 1) as f32, if now { cd.on } else if off { cd.hot } else if i % 7 >= 5 { cd.dim } else { cd.val }, if now || off { cd.bold } else { cd.semi });
    }
}

pub fn usage(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let y = &n.sys;
    // (how the machine's doing, as a ripperdoc would say it)
    let worst = y.cpu.max(y.mem).max(y.gpu).max(y.temp / 100.0);
    let cd = card(p, pm, w, h, s, n, if worst >= 0.95 { "Cyberdeck // fried" } else if worst >= 0.85 { "Cyberdeck // hot" } else { "Cyberdeck // nova" });
    let pc = |v: f32| format!("{}%", (v * 100.0).round());
    let rows = [("CPU", y.cpu, pc(y.cpu)), ("MEM", y.mem, pc(y.mem)), ("GPU", y.gpu, pc(y.gpu)), ("TMP", (y.temp / 100.0).min(1.0), crate::stats::temp_text(y.temp, "°"))];
    let rh = cd.h / 4.0;
    let px = (rh * 0.68).clamp(8.0 * s, 34.0 * s);
    let (lw, vw) = (p.width_k("MEM", px, cd.bold) + px * 0.5, p.width_k("100%", px, cd.bold) + px * 0.3);
    for (i, (name, v, val)) in rows.iter().enumerate() {
        let ry = cd.y + i as f32 * rh;
        if i > 0 { rect(pm, cd.x, ry, cd.w, s.max(1.0), alpha(cd.edge, 0.22)); }
        label(p, pm, name, cd.x, ry, rh, px, if cd.sc == Scheme::Hud { cd.edge } else { cd.ink }, cd.bold, lw);
        bar(pm, &cd, cd.x + lw, ry + rh * 0.3, cd.w - lw - vw, rh * 0.4, *v, 18, if cd.sc == Scheme::Hud { cd.val } else { cd.edge });
        let tw = p.width_k(val, px, cd.bold);
        p.text_k(pm, val, cd.x + cd.w - tw, ry + rh / 2.0, px, if *v >= 0.85 { cd.hot } else { cd.val }, cd.bold);
    }
}

/// one reading big, what's behind it in small print, over a row of tall blocks: the CPU, memory,
/// temperature, disk or the battery
pub fn metric(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, kind: &str) {
    let gb = |b: u64| b as f64 / 1073741824.0;
    let (name, value, small) = match kind {
        "battery" => { let b = crate::wfaces::battery(); (if b.charging { "Juice // charging" } else { "Juice" }, b.level, if b.secs > 0 { crate::wfaces::hm(b.secs).caps() } else if b.present { "CELL'S PREEM".into() } else { "NO CELL".into() }) }
        "ram" => ("Memory", n.sys.mem, format!("{:.1} / {:.0} GB", gb(n.sys.mem_used), gb(n.sys.mem_total))),
        "temp" => ("Thermal", (n.sys.temp / 100.0).min(1.0), if n.sys.temp <= 0.5 { "NO SENSOR" } else if n.sys.temp >= 85.0 { "COOKING" } else if n.sys.temp >= 60.0 { "WARMED UP" } else { "ICE COLD" }.into()),
        "disk" => { let (u, a) = crate::wfaces::disk(); ("Stash", if a > 0 { u as f32 / a as f32 } else { 0.0 }, format!("{:.0} / {:.0} GB", gb(u), gb(a))) }
        _ => ("CPU", n.sys.cpu, if n.sys.temp <= 0.5 { String::new() } else { crate::i18n::trf("{}° CORE", &[&n.sys.temp.round()]) }),
    };
    // (a PC with no battery hasn't an empty one)
    let there = kind != "battery" || crate::wfaces::battery().present;
    let number = if !there { "--".into() } else if kind == "temp" { crate::stats::temp_text(n.sys.temp, "°") } else { format!("{}%", (value * 100.0).round()) };
    let low = there && kind == "battery" && value <= 0.15;
    let cd = card(p, pm, w, h, s, n, name);
    let bh = (cd.h * 0.2).clamp(6.0 * s, 40.0 * s);
    let sh = (cd.h * 0.15).clamp(8.0 * s, 26.0 * s);
    let nh = cd.h - bh - sh - cd.u * 0.05;
    text(p, pm, &cd, &number, cd.x, cd.y, cd.w, nh, if low || (kind != "battery" && value >= 0.85) { cd.hot } else { cd.val }, cd.bold, true, 0.0);
    text(p, pm, &cd, &small, cd.x, cd.y + nh, cd.w, sh, cd.dim, cd.semi, false, 0.0);
    bar(pm, &cd, cd.x, cd.y + cd.h - bh, cd.w, bh, value, 16, cd.edge);
}

pub fn github(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let crate::github::Seen { days, total, failed, user, loaded } = crate::github::days();
    // (contributions in the last year, as the other face and GitHub's count say: "Commits" and
    // "this year" they weren't (#512))
    let cd = card(p, pm, w, h, s, n, &crate::i18n::trf("Gigs // {}", &[&(if user.is_empty() { "set a user" } else { &user })]));
    // (a number only once one's come in: "0" stood there while loading, or when GitHub couldn't be
    // reached (#511))
    let shown = if loaded { total.to_string() } else if failed && !user.is_empty() { "--".into() } else { "…".into() };
    let head = cd.h * 0.36;
    let tw = text(p, pm, &cd, &shown, cd.x, cd.y, cd.w * 0.4, head, cd.val, cd.bold, true, 0.0);
    let x = cd.x + tw + trail(&cd, head) + cd.u * 0.05;
    text(p, pm, &cd, "CONTRIBUTIONS, 12 MONTHS", x, cd.y + head * 0.3, cd.x + cd.w - x, head * 0.4, cd.dim, cd.semi, false, 0.0);
    let gh = cd.h - head - cd.u * 0.02;
    let gy = cd.y + cd.h - gh;
    let sp = (gh / 7.0 * 0.18).max(1.0);
    let cell = (gh - sp * 6.0) / 7.0;
    let weeks = (((cd.w + sp) / (cell + sp)).floor() as usize).max(4);
    // (calendar weeks, each day in its weekday's row, the last week as far as it's got (#513))
    let cols = crate::github::weeks(&days);
    for (ci, col) in cols[cols.len().saturating_sub(weeks)..].iter().enumerate() {
        for (ri, d) in col.iter().enumerate() {
            let Some(d) = d else { continue };
            let col = if d.level == 0 { alpha(cd.edge, 0.12) } else if d.level >= 4 { cd.hot } else { alpha(cd.edge, 0.3 + 0.22 * d.level as f32) };
            Painter::pill_plain(pm, cd.x + ci as f32 * (cell + sp), gy + ri as f32 * (cell + sp), cell, cell, 0.0, col);
        }
    }
}

/// your notes as a shard's text
pub fn notes(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Shard");
    let bar_w = 3.0 * s;
    rect(pm, cd.x, cd.y, bar_w, cd.h, alpha(cd.edge, 0.35));
    let x = cd.x + bar_w + cd.u * 0.04;
    crate::wfaces::notes_board(p, pm, x, cd.y, cd.x + cd.w - x, cd.h, (cd.u * 0.055).clamp(12.0 * s, 22.0 * s), s, cd.ink, cd.dim);
}

pub fn words(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, opt_str(n.o, "cyberLabel", "Transmission"));
    let t = match opt_str(n.o, "textContent", "") { "" => "Wake up, samurai".to_string(), t => crate::i18n::theirs(t) };
    text(p, pm, &cd, &t, cd.x, cd.y, cd.w, cd.h, cd.val, cd.bold, true, 0.0);
}

/// a picture as a braindance being edited: brackets on it, its three layers under it
pub fn picture(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Braindance");
    let foot = (cd.h * 0.12).clamp(12.0 * s, 24.0 * s);
    let (iw, ih) = (cd.w.round(), (cd.h - foot - 5.0 * s).max(8.0).round());
    let own = opt_str(n.o, "imagePath", "");
    let path = if own.is_empty() { crate::settings::get("widgets.imagePath").as_str().unwrap_or("").to_string() } else { own.to_string() };
    let pic = crate::wfaces::pic_for(path.trim_start_matches("file://"), true, 1, iw, ih);
    framed(pm, &cd, cd.x, cd.y, iw, ih, s, 0.3, |pm| if let Some(pic) = &pic { over(pm, pic, cd.x.round() as i32, cd.y.round() as i32); });
    if pic.is_none() { icon(p, pm, "image", cd.x + iw / 2.0, cd.y + ih / 2.0, iw.min(ih) * 0.35, cd.dim, false); }
    let e = 9.0 * s;
    brackets(pm, cd.x + e, cd.y + e, iw - 2.0 * e, ih - 2.0 * e, iw.min(ih) * 0.1, 1.4 * s, if cd.sc == Scheme::Yellow { cd.tag } else { cd.val });
    let (mut x, y, px) = (cd.x, cd.y + cd.h - foot, foot * 0.74);
    for (i, t) in ["VISUAL", "THERMAL", "AUDIO"].into_iter().enumerate() {
        let tw = p.width_k(t, px, cd.bold) + px * 1.1;
        if x + tw > cd.x + cd.w { break; }
        if i == 0 { shape(pm, &[(x, y), (x + tw, y), (x + tw - foot * 0.3, y + foot), (x, y + foot)], cd.tag); }
        label(p, pm, t, x + px * 0.4, y, foot, px, if i == 0 { cd.on } else { cd.dim }, cd.bold, tw);
        x += tw + px * 0.3;
    }
}

pub fn user(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Edgerunner");
    let side = cd.h.min(cd.w * 0.36);
    let py = cd.y + (cd.h - side) / 2.0;
    framed(pm, &cd, cd.x, py, side, side, s, 0.5, |pm| if let Some(a) = n.avatar { crate::wfaces::cover(pm, a, cd.x, py, side, side, 0.0, 1.0); });
    if n.avatar.is_none() { icon(p, pm, "person", cd.x + side / 2.0, py + side / 2.0, side * 0.62, cd.edge, true); }
    let x = cd.x + side + cd.u * 0.06;
    let room = cd.x + cd.w - x;
    let host = std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).ok().filter(|h| !h.is_empty()).unwrap_or("local".into());
    let up = crate::cc::up_secs().map_or(String::new(), |t| crate::faces::fmt(t as u64));
    text(p, pm, &cd, &n.user.caps(), x, cd.y, room, cd.h * 0.42, cd.val, cd.bold, true, 0.0);
    rect(pm, x, cd.y + cd.h * 0.47, room, s.max(1.0), alpha(cd.edge, 0.6));
    text(p, pm, &cd, &crate::i18n::trf("NODE // {}", &[&(host.caps())]), x, cd.y + cd.h * 0.53, room, cd.h * 0.2, cd.ink, cd.bold, false, 0.0);
    text(p, pm, &cd, &crate::i18n::trf("ON THE GRID {}", &[&(up.caps())]), x, cd.y + cd.h * 0.75, room, cd.h * 0.18, cd.dim, cd.semi, false, 0.0);
}

/// a hello as Night City says it, another every hour; `skip`: so many lines on, so two on screen
/// don't say the same
pub fn hail(hour: u32, user: &str, skip: u32) -> String {
    let lines: [&str; 4] = match hour {
        0..5 => ["Still up, {}?", "Get some sleep, gonk", "Night City never sleeps, {}", "Time to delta, {}"],
        5..12 => ["Mornin', {}", "Rise and shine, chromie", "Coffee first, {}", "Preem mornin', {}"],
        12..18 => ["What's good, choom?", "Biz is boomin', {}", "Lookin' nova, {}", "Got eddies to make, {}"],
        _ => ["Evenin', {}", "Stay frosty, {}", "Drinks at Lizzie's, {}?", "Afterlife tonight, choom?"],
    };
    crate::i18n::trf(lines[(hour + crate::wfaces::today().mday + skip) as usize % 4], &[&user])
}

pub fn greeting(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, "Incoming");
    let hr = n.hms.0;
    let cur = (cd.h * 0.1).min(cd.w * 0.04);
    let (gw, gh) = (cd.w - cur * 2.0, cd.h * 0.62);
    let tw = text(p, pm, &cd, &hail(hr, n.user, 0), cd.x, cd.y, gw, gh, cd.val, cd.bold, true, 0.0);
    rect(pm, cd.x + tw + trail(&cd, gh * 0.7) + cur * 0.6, cd.y + gh * 0.24, cur, gh * 0.52, cd.hot);
    let msg = match n.notes { 0 => "NO PINGS".to_string(), 1 => "1 PING WAITING".into(), k => crate::i18n::trf("{} PINGS WAITING", &[&k]) };
    text(p, pm, &cd, &msg, cd.x, cd.y + cd.h * 0.72, cd.w, cd.h * 0.26, cd.dim, cd.semi, false, 0.0);
}

/// the notifications as the phone's messages: who in a tag, what beside it
pub fn notifications(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let cd = card(p, pm, w, h, s, n, &crate::i18n::trf("Holo // {}", &[&(n.feed.len())]));
    if n.feed.is_empty() { text(p, pm, &cd, "NO FIXERS CALLING", cd.x, cd.y + cd.h * 0.35, cd.w, (cd.h * 0.3).min(26.0 * s), cd.dim, cd.bold, false, 0.5); return; }
    let (rh, gap) = (36.0 * s, 5.0 * s);
    let fit = (((cd.h + gap) / (rh + gap)).floor() as usize).max(1);
    for (i, note) in n.feed.iter().take(fit).enumerate() {
        let y = cd.y + i as f32 * (rh + gap);
        let k = 8.0 * s;
        shape(pm, &[(cd.x, y), (cd.x + cd.w, y), (cd.x + cd.w, y + rh - k), (cd.x + cd.w - k, y + rh), (cd.x, y + rh)], alpha(cd.edge, if i == 0 { 0.2 } else { 0.1 }));
        rect(pm, cd.x, y, 3.0 * s, rh, if i == 0 { cd.hot } else { cd.edge });
        let (x, room) = (cd.x + 11.0 * s, cd.w - 20.0 * s);
        label(p, pm, &(if note.app.is_empty() { crate::i18n::tr("Unknown").to_string() } else { crate::i18n::theirs(&note.app) }).caps(), x, y + 2.0 * s, 14.0 * s, 11.5 * s, if cd.sc == Scheme::Hud { cd.edge } else { cd.dim }, cd.bold, room);
        label(p, pm, &crate::i18n::theirs(&note.summary), x, y + 15.0 * s, 18.0 * s, 15.0 * s, cd.ink, cd.semi, room);
    }
}

pub fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, d: &crate::faces::Well, n: &Now) {
    let full = match n.o["fullAt"].as_str().and_then(|v| v.parse::<u64>().ok()).or(n.o["fullAt"].as_u64()) { Some(hours) if hours > 0 => hours * 3600, _ => if d.goal > 0 { d.goal } else { 8 * 3600 } }.max(1);
    let cd = card(p, pm, w, h, s, n, if d.total > full { "Touch grass, corpo" } else { "Jacked in today" });
    let th = cd.h * 0.36;
    text(p, pm, &cd, &format!("{}:{:02}", d.total / 3600, d.total % 3600 / 60), cd.x, cd.y, cd.w, th, if d.total > full { cd.hot } else { cd.val }, cd.bold, true, 0.0);
    let bh = (cd.h * 0.08).max(5.0 * s);
    bar(pm, &cd, cd.x, cd.y + th + cd.h * 0.03, cd.w, bh, d.total as f32 / full as f32, 20, cd.edge);
    let y0 = cd.y + th + bh + cd.h * 0.08;
    let rh = ((cd.y + cd.h - y0) / 3.0).max(1.0);
    let px = (rh * 0.72).clamp(8.0 * s, 26.0 * s);
    for (i, (name, _, secs)) in d.top.iter().take(3).enumerate() {
        let y = y0 + i as f32 * rh;
        if y + px > cd.y + cd.h { break; }
        let t = crate::faces::fmt_short(*secs);
        let tw = p.width_k(&t, px, cd.bold);
        label(p, pm, &name.caps(), cd.x, y, rh, px, cd.dim, cd.semi, cd.w - tw - px);
        p.text_k(pm, &t, cd.x + cd.w - tw, y + rh / 2.0, px, cd.ink, cd.bold);
    }
}

/// the fingerprint reader's finger, scanned: brackets round it, a line of light over it while it
/// waits
pub fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) {
    let (ok, shake, breath, wrong) = crate::wfaces::fp_moves(n);
    let granted = n.fp.st == 3;
    let cd = card(p, pm, w, h, s, n, if granted { "Cleared" } else if wrong { "Black ICE" } else { "Biometrics" });
    let there = n.fp.there || n.fp.st != 0 || n.editing;
    let dx = shake * w.min(h) * 0.09;
    let foot = (cd.h * 0.16).min(26.0 * s);
    let side = cd.w.min(cd.h - foot - 6.0 * s).max(1.0);
    let (px, py) = (cd.x + (cd.w - side) / 2.0 + dx, cd.y);
    let (cx, cy) = (px + side / 2.0, py + side / 2.0);
    let good = if cd.sc == Scheme::Yellow { cd.tag } else { hex(0x35ffb0) };
    let col = if granted { good } else if wrong { cd.hot } else if there { cd.edge } else { cd.dim };
    brackets(pm, px, py, side, side, side * 0.16, 2.0 * s, col);
    if granted { icon(p, pm, "check", cx, cy, side * 0.8 * (0.3 + 0.7 * ok), good, true); } else { icon(p, pm, "fingerprint", cx, cy, side * 0.76, col, false); }
    if n.fp.st == 1 {
        let y = py + breath * (side - 2.0 * s);
        let bright = if cd.sc == Scheme::Yellow { cd.hot } else { cd.val };
        glowing(pm, px, y, side, 2.0 * s, 8.0 * s, 1.4, |pm, x, y| rect(pm, x, y, side, 2.0 * s, bright));
    }
    text(p, pm, &cd, if granted { "YOU'RE IN" } else if wrong { "NICE TRY, GONK" } else if there { "SCAN IN" } else { "NO READER" }, cd.x + dx, cd.y + cd.h - foot, cd.w, foot, col, cd.bold, false, 0.5);
}

#[cfg(test)]
mod tests {
    thread_local! { pub static PICKED: std::cell::Cell<Option<super::Scheme>> = const { std::cell::Cell::new(None) }; }
    /// the tab: comes, goes on air, stays there between two songs, comes back in, ends each time
    #[test]
    fn the_tab_goes_on_air() {
        use super::*;
        let t0 = std::time::Instant::now();
        let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
        let mut t = TabAt::default();
        assert_eq!(t.step(false, at(0), 1.0).unwrap().from, Tab::Bare);
        assert_eq!(t.step(false, at(1200), 1.0), None);
        let m = t.step(true, at(2000), 1.0).unwrap();
        assert!(m.from == Tab::Idle && m.to == Tab::Air && m.wide().abs() < 1e-4 && m.letter(0, 10) == Letter::Gone);
        let m = t.step(true, at(3079), 1.0).unwrap();
        assert!((m.wide() - 1.0).abs() < 1e-4 && (0..10).all(|k| m.letter(k, 10) == Letter::Itself) && m.lamp() < 0.05);
        assert_eq!(t.step(true, at(3100), 1.0), None);
        // (the next song a moment later: nothing moved)
        let m = t.step(false, at(4000), 1.0).unwrap();
        assert!(m.ms == 0.0 && m.wide() == 0.0 && (0..10).all(|k| m.letter(k, 10) == Letter::Itself));
        assert_eq!(t.step(true, at(4300), 1.0), None);
        // (stopped: the last letter goes first, the tab after them)
        t.step(false, at(5000), 1.0);
        let m = t.step(false, at(5450 + 100), 1.0).unwrap();
        assert!(m.letter(0, 10) == Letter::Itself && m.letter(9, 10) != Letter::Itself);
        let m = t.step(false, at(5450 + 600), 1.0).unwrap();
        assert!(m.wide() == 1.0 && (0..10).all(|k| m.letter(k, 10) == Letter::Gone));
        // (animations off)
        assert_eq!(t.step(true, at(9000), 0.0), None);
        assert_eq!(t.step(true, at(9001), 1.0), None);
    }
    // (the quick blur makes the very picture the plain one did)
    #[test]
    fn quick_blur_is_the_same() {
        let plain = |src: &[u8], w: usize, h: usize, k: usize| {
            let (mut a, mut b) = (src.to_vec(), vec![0u8; src.len()]);
            for _ in 0..2 { for (n, m, step, next) in [(h, w, 4, w * 4), (w, h, w * 4, 4)] {
                for i in 0..n { for ch in 0..4 {
                    let at = |j: usize| i * next + j * step + ch;
                    let mut sum: u32 = (0..k.min(m)).map(|j| a[at(j)] as u32).sum();
                    for j in 0..m {
                        if j + k < m { sum += a[at(j + k)] as u32; }
                        if j > k { sum -= a[at(j - k - 1)] as u32; }
                        b[at(j)] = (sum / (2 * k as u32 + 1)) as u8;
                    }
                } }
                std::mem::swap(&mut a, &mut b);
            } }
            a
        };
        for (w, h, k) in [(61, 37, 1), (61, 37, 4), (200, 90, 11), (5, 3, 9)] {
            let mut r = 7u32;
            let src: Vec<u8> = (0..w * h * 4).map(|i| { r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); if (i / (w * 4)) % 5 == 2 { 0 } else { (r >> 24) as u8 } }).collect();
            assert_eq!(plain(&src, w, h, k), super::soften(src.clone(), w, h, k), "{w}x{h} {k}");
        }
    }

    /// how long each widget takes to draw again: `cargo test --release widget_times -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn widget_times() {
        let mut p = crate::draw::Painter::new();
        let art = tiny_skia::Pixmap::new(300, 300).map(|mut a| { a.fill(tiny_skia::Color::from_rgba8(90, 60, 200, 255)); a });
        let media = crate::widgets::Media { title: "A Song With a Name".into(), artist: "Some Artist".into(), playing: true, pos: 85.0, len: 219.0, ..Default::default() };
        let weather = crate::desk::Weather { temp: 7.0, code: 2, day: true, feels: 5.0, city: "Somewhere".into(), hours: vec![], rain: vec![], days: vec![], ..Default::default() };
        for face in ["cyber", "manga"] { for (k, w, h) in [("clock", 440u32, 190u32), ("date", 380, 150), ("weather", 320, 190), ("media", 400, 200), ("visualizer", 600, 180), ("calendar", 300, 280), ("cpu", 200, 170), ("github", 560, 180), ("user", 290, 150), ("wellbeing", 300, 230)] {
            let spec = crate::widgets::from_items(&serde_json::json!([{"type": k, "face": face, "x": 0, "y": 0, "w": w, "h": h, "opts": {}}]), false).remove(0);
            let mut pm = tiny_skia::Pixmap::new(w * 2, h * 2).unwrap();
            let mut took = Vec::new();
            for i in 0..24 {
                let levels: Vec<f32> = (0..36).map(|q| (((q + i) as f32 * 0.7).sin() * 0.4 + 0.5) * (1.0 - q as f32 / 60.0)).collect();
                let ctx = crate::widgets::Ctx { sys: crate::widgets::Sys { cpu: 0.35, mem: 0.91, gpu: 0.5, temp: 48.0, ..Default::default() }, weather: Some(&weather), feed: &[], editing: false, frost: false, media: &media, art: art.as_ref(), hover: None, notes: 2, volume: 0.5, avatar: None, lyrics: None, levels: &levels, hold: None, fp: crate::widgets::Fp { st: 1, t: 0.9, there: true } };
                pm.data_mut().fill(0);
                let t = std::time::Instant::now();
                crate::widgets::paint_as(&mut p, pm.data_mut(), w * 2, h * 2, 2.0, &spec, &ctx, "V");
                took.push(t.elapsed().as_secs_f64() * 1e3);
            }
            let first = took[0]; took.sort_by(|a, b| a.total_cmp(b));
            eprintln!("{face:6} {k:11} first {first:6.2} ms, again {:5.2} ms", took[12]);
        } }
    }
    #[test]
    #[ignore]
    fn sheet() {
        let Ok(dir) = std::env::var("CYBER_PNG") else { return };
        let mut p = crate::draw::Painter::new();
        let media = crate::widgets::Media { title: "A Song With a Name".into(), artist: "Some Artist".into(), playing: true, pos: 85.0, len: 219.0, ..Default::default() };
        let weather = crate::desk::Weather { temp: 7.0, code: 2, day: true, feels: 5.0, city: "Somewhere".into(), hours: vec![], rain: vec![], days: vec![], ..Default::default() };
        let levels: Vec<f32> = (0..36).map(|i| ((i as f32 * 0.7).sin() * 0.4 + 0.5) * (1.0 - i as f32 / 60.0)).collect();
        for (scheme, which) in [("hud", super::Scheme::Hud), ("yellow", super::Scheme::Yellow), ("edgerunners", super::Scheme::Edge)] {
        PICKED.with(|p| p.set(Some(which)));
        for (k, w, h) in [("clock", 440, 190), ("date", 380, 150), ("weather", 320, 190), ("media", 400, 200), ("visualizer", 600, 180), ("calendar", 300, 280), ("usage", 320, 200), ("cpu", 200, 170), ("ram", 200, 170), ("image", 320, 230), ("notes", 300, 280), ("text", 420, 140), ("user", 380, 160), ("greeting", 460, 150), ("notifications", 360, 190), ("fingerprint", 190, 220)] {
            let spec = crate::widgets::from_items(&serde_json::json!([{"type": k, "face": "cyber", "x": 0, "y": 0, "w": w, "h": h, "opts": {}}]), k == "fingerprint").remove(0);
            let ctx = crate::widgets::Ctx { sys: crate::widgets::Sys { cpu: 0.35, mem: 0.91, gpu: 0.5, temp: 48.0, ..Default::default() }, weather: Some(&weather), feed: &[], editing: false, frost: false, media: &media, art: None, hover: None, notes: 2, volume: 0.5, avatar: None, lyrics: None, levels: &levels, hold: None, fp: crate::widgets::Fp { st: 1, t: 0.9, there: true } };
            let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
            crate::widgets::paint_as(&mut p, pm.data_mut(), w, h, 1.0, &spec, &ctx, "V");
            for q in pm.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
            pm.save_png(format!("{dir}/{scheme}-{k}.png")).unwrap();
        }
        }
    }
}
