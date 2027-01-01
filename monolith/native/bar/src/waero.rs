//! The widgets' Frutiger Aero and Aqua Aero looks: glass over a little scene. Frutiger Aero's is a
//! blue sky, clouds, a lens flare and glossy green hills; Aqua Aero's is under the sea, light
//! falling through the water, seaweed, bubbles and a fish. What's on them is gel and glass:
//! buttons, bars and liquid, white words with a dark glow, dark words on frosted plates. Their
//! colours are their own, whatever the theme's are; in dark mode the scene is at night. Dark Aero's
//! is black glass over still water, silver edges and a little cyan, the same in either mode.
//!
//! Everything goes through `paint`. A look is one of the functions under it, for both scenes: `Air`
//! says which one it is and gives the colours. The scene stands still and is kept while a widget is
//! drawn again and again (wmanga::kept), so a playing song or the sound's bars cost little.

use crate::draw::{c, Painter};
use crate::faces::{alpha, fill, opt_num, opt_on, opt_str, stroke, Buttons, Now};
use crate::wfaces::{elide, fit_px, icon, lh};
use tiny_skia::{Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, PixmapMut, Point, RadialGradient, Rect, Shader, SpreadMode, Transform};

/// which of the three (`dark`: Dark Aero, true black at night, by day charcoal glass), and whether it's night there
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Air { aqua: bool, night: bool, dark: bool }

/// #rrggbb, `a` of it
fn hex(v: u32, a: f32) -> Color { c((v >> 16) as u8, (v >> 8) as u8, v as u8, (a.clamp(0.0, 1.0) * 255.0) as u8) }
fn white(a: f32) -> Color { hex(0xffffff, a) }

impl Air {
    fn of(face: &str) -> Air {
        let aqua = face == "aqua";
        #[cfg(test)]
        if let Some(night) = test::NIGHT.with(|n| n.get()) { return Air { aqua, night, dark: face == "darkaero" }; }
        // (its words are light in both: the mode itself says, in any style)
        if face == "darkaero" { return Air { aqua, night: crate::settings::current()["theme"]["mode"].as_str() != Some("light"), dark: true }; }
        // (one of the Aero styles itself in dark mode; with any other it's always day)
        let f = crate::fx::colors();
        Air { aqua, night: crate::draw::look().aero && f.text[1] > f.panel[1], dark: false }
    }
    /// Dark Aero in dark mode: real black, only edges and words lit
    fn oled(self) -> bool { self.dark && self.night }
    /// what's behind it all, from the top down
    fn back(self) -> [(f32, u32); 4] {
        if self.oled() { return [(0.0, 0x000000), (0.45, 0x000000), (0.72, 0x000000), (1.0, 0x000000)]; }
        if self.dark { return [(0.0, 0x1b1e21), (0.45, 0x0a0b0d), (0.72, 0x050607), (1.0, 0x0c0e10)]; }
        match (self.aqua, self.night) {
            (false, false) => [(0.0, 0x0a57b4), (0.45, 0x1c86dc), (0.8, 0x4db2ef), (1.0, 0xa5e0fb)],
            (false, true) => [(0.0, 0x030a24), (0.5, 0x0a2558), (0.85, 0x17508a), (1.0, 0x2a7ba6)],
            (true, false) => [(0.0, 0x12a9c0), (0.3, 0x0b8fb4), (0.7, 0x076a9b), (1.0, 0x064a7c)],
            (true, true) => [(0.0, 0x0a5a70), (0.35, 0x063a58), (0.75, 0x03203f), (1.0, 0x021128)],
        }
    }
    /// the dark glow round white words
    fn deep(self) -> u32 { if self.dark { return 0x000000; } match (self.aqua, self.night) { (false, false) => 0x04306b, (false, true) => 0x010616, (true, false) => 0x02384f, (true, true) => 0x010a18 } }
    /// the gel of buttons and today
    fn gel(self) -> u32 { if self.oled() { 0x0c0e10 } else if self.dark { 0x24282c } else if self.aqua { 0x0aa7bd } else { 0x1583e0 } }
    /// the one colour that stands out: today, a song's line, the seconds
    fn spark(self) -> u32 { if self.dark { 0x18a7cc } else { self.gel() } }
    /// the gel of something filling up, as it should be; getting full; too full
    /// (green up to half, yellow at 65 %, orange at 75 %, red from 85 %, blended between)
    fn level(self, v: f32) -> u32 {
        let l = [(0.5, if self.dark { 0x18a7cc } else if self.aqua { 0x12b8a6 } else { 0x3fb618 }), (0.65, 0xf2c414), (0.75, 0xf18a12), (0.85, 0xe2382c)];
        if v <= l[0].0 { return l[0].1; }
        l.windows(2).find(|q| v < q[1].0).map_or(l[3].1, |q| mix(q[0].1, q[1].1, (v - q[0].0) / (q[1].0 - q[0].0)))
    }
    /// words on a frosted plate, and the quieter ones
    fn ink(self) -> Color { if self.dark { hex(0xf1f4f6, 1.0) } else if self.night { hex(0xf0faff, 1.0) } else if self.aqua { hex(0x023344, 1.0) } else { hex(0x05294a, 1.0) } }
    fn soft(self) -> Color { if self.dark { hex(0xa2abb3, 1.0) } else if self.night { hex(0xa9cfe2, 1.0) } else if self.aqua { hex(0x2c6474, 1.0) } else { hex(0x3a6286, 1.0) } }
    /// the quieter white words, straight on the scene
    fn pale(self) -> Color { if self.dark { hex(0xc6ced5, 1.0) } else if self.aqua { hex(0xdbfaff, 1.0) } else { hex(0xe4f4ff, 1.0) } }
}

/// `a` toward `b`
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let m = |k: u32| { let (x, y) = ((a >> k & 255) as f32, (b >> k & 255) as f32); ((x + (y - x) * t).round() as u32) << k };
    m(16) | m(8) | m(0)
}

// ── shapes and light ──

/// a box with round corners (px)
fn rr(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> { let mut pb = PathBuilder::new(); push_rr(&mut pb, x, y, w, h, r); pb.finish() }
fn push_rr(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if w <= 0.0 || h <= 0.0 { return; }
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    if r < 0.3 { if let Some(q) = Rect::from_xywh(x, y, w, h) { pb.push_rect(q); } return; }
    let k = r * 0.4477;
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
}
fn stops(l: &[(f32, Color)]) -> Vec<GradientStop> { l.iter().map(|q| GradientStop::new(q.0, q.1)).collect() }
fn shade(pm: &mut PixmapMut, path: &Path, shader: Option<Shader>, clip: Option<&Mask>) {
    let Some(shader) = shader else { return };
    pm.fill_path(path, &Paint { shader, anti_alias: true, ..Default::default() }, FillRule::Winding, Transform::identity(), clip);
}
/// filled from the top (`y0`) down (`y1`)
fn down(pm: &mut PixmapMut, path: &Path, y0: f32, y1: f32, l: &[(f32, Color)], clip: Option<&Mask>) {
    shade(pm, path, LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1.max(y0 + 0.1)), stops(l), SpreadMode::Pad, Transform::identity()), clip);
}
/// filled from a point outward
fn out(pm: &mut PixmapMut, path: &Path, x: f32, y: f32, r: f32, l: &[(f32, Color)], clip: Option<&Mask>) {
    let at = Point::from_xy(x, y);
    shade(pm, path, RadialGradient::new(at, 0.0, at, r.max(0.1), stops(l), SpreadMode::Pad, Transform::identity()), clip);
}
/// a soft round light
fn glow(pm: &mut PixmapMut, x: f32, y: f32, r: f32, v: u32, a: f32, clip: Option<&Mask>) {
    if let Some(q) = PathBuilder::from_circle(x, y, r) { out(pm, &q, x, y, r, &[(0.0, hex(v, a)), (0.45, hex(v, a * 0.45)), (1.0, hex(v, 0.0))], clip); }
}
fn mask(pm: &PixmapMut, path: &Path) -> Option<Mask> { let mut m = Mask::new(pm.width(), pm.height())?; m.fill_path(path, FillRule::Winding, true, Transform::identity()); Some(m) }
/// drawn on a small picture of its own round a box, then laid there: a mask as big as the whole
/// widget for every button was most of the time it took
fn local(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, room: f32, draw: impl FnOnce(&mut PixmapMut, f32, f32)) {
    let (ox, oy) = ((x - room).floor(), (y - room).floor());
    let Some(mut l) = Pixmap::new((w + 2.0 * room + 2.0).ceil().max(1.0) as u32, (h + 2.0 * room + 2.0).ceil().max(1.0) as u32) else { return };
    draw(&mut l.as_mut(), x - ox, y - oy);
    crate::draw::blit_over(pm, &l, ox as i32, oy as i32, None);
}

// ── the scene ──

/// how it stands in a widget: `seed` where its clouds or bubbles are, `calm` nothing but light
/// (plates and pictures cover it), `fish` where one swims (0…1 across and down, its length as a
/// share of the height, the way it faces, its kind)
#[derive(Clone, Copy, Debug)]
struct Scene { seed: u32, calm: bool, fish: Option<(f32, f32, f32, f32, usize)> }
const SCENE: Scene = Scene { seed: 1, calm: false, fish: None };

struct Dice(u32);
impl Dice { fn n(&mut self, lo: f32, hi: f32) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; lo + (hi - lo) * (self.0 % 10_000) as f32 / 10_000.0 } }

/// a card's corner (logical), `w` × `h` of it: the widget's own Rounding, else the shell's
pub fn corner(o: &serde_json::Value, w: f32, h: f32) -> f32 { crate::faces::plate_r(o, crate::draw::theme_corner(80.0, 16.0), w, h) }

/// how solid the card is
fn solid(o: &serde_json::Value) -> f32 { if opt_str(o, "background", "") == "clear" { 0.0 } else { (opt_num(o, "bgOpacity", 1.0) as f32).clamp(0.0, 1.0) } }

/// the card: its scene, the gloss over it, its rim. Returns how far in what's on it starts (px)
fn card(pm: &mut PixmapMut, s: f32, n: &Now, t: Air, k: Scene) -> f32 { card_and(pm, s, n, t, k, "", |_, _| {}) }
/// the card with what stands still on it (`what` says which: its name in the kept pictures), one
/// picture: a widget that moves all the time lays it once a picture, not layer by layer
fn card_and(pm: &mut PixmapMut, s: f32, n: &Now, t: Air, k: Scene, what: &str, on: impl FnOnce(&mut PixmapMut, f32)) -> f32 {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let r = corner(n.o, w / s, h / s) * s;
    let (a, busy) = (solid(n.o), opt_on(n.o, "scenery", true));
    let m = (w.min(h) * 0.09).clamp(9.0 * s, 18.0 * s).max(r * 0.32 + 3.0 * s);
    if a > 0.001 || !what.is_empty() { crate::wmanga::kept(pm, &format!("aero|{t:?}|{a}|{r}|{busy}|{k:?}|{what}"), true, |pm| { if a > 0.001 { glass(pm, w, h, r, s, a, t, busy, k); } on(pm, m); }); }
    m
}
#[allow(clippy::too_many_arguments)]
fn glass(pm: &mut PixmapMut, w: f32, h: f32, r: f32, s: f32, a: f32, t: Air, busy: bool, k: Scene) {
    let Some(mut l) = Pixmap::new(pm.width(), pm.height()) else { return };
    let Some(all) = rr(0.0, 0.0, w, h, 0.0) else { return };
    {
        let l = &mut l.as_mut();
        down(l, &all, 0.0, h, &t.back().map(|q| (q.0, hex(q.1, 1.0))), None);
        if t.dark { black(l, w, h, s, t, busy, k); } else if t.aqua { sea(l, w, h, s, t, busy, k); } else { sky(l, w, h, s, t, busy, k); }
        // (the gloss: over the top, ending in a long curve)
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 0.0); pb.line_to(w, 0.0); pb.line_to(w, h * 0.3); pb.cubic_to(w * 0.68, h * 0.5, w * 0.3, h * 0.5, 0.0, h * 0.4); pb.close();
        let g = if t.night { 0.42 } else { 1.0 };
        if !t.dark && let Some(q) = pb.finish() { down(l, &q, 0.0, h * 0.47, &[(0.0, white(0.44 * g)), (0.55, white(0.17 * g)), (1.0, white(0.09 * g))], None); }
    }
    // (cut to the card as the shell draws one: its own corners, however they're rounded)
    let Some(mut cut) = Pixmap::new(pm.width(), pm.height()) else { return };
    crate::draw::exact(|| Painter::pill_plain(&mut cut.as_mut(), 0.0, 0.0, w, h, r, white(1.0)));
    for (q, m) in l.data_mut().chunks_exact_mut(4).zip(cut.data().chunks_exact(4)) {
        let v = (m[3] as f32 * a) as u32;
        if v < 255 { for b in q { *b = (*b as u32 * v / 255) as u8; } }
    }
    crate::draw::blit_over(pm, &l, 0, 0, None);
    // (the rim: a dark line, a bright one inside it, brighter at the top)
    let e = (a * 4.0).min(1.0);
    if let Some(q) = rr(0.5 * s, 0.5 * s, w - s, h - s, r - 0.5 * s) { stroke(pm, &q, hex(t.deep(), 0.6 * e), s); }
    if let Some(q) = rr(1.0 * s, 1.0 * s, w - 2.0 * s, h - 2.0 * s, r - s) && let Some(i) = rr(2.4 * s, 2.4 * s, w - 4.8 * s, h - 4.8 * s, r - 2.4 * s) {
        let mut pb = PathBuilder::new(); pb.push_path(&q); pb.push_path(&i);
        let k = if t.dark { 0.8 } else if t.night { 0.55 } else { 1.0 };
        if let Some(q) = pb.finish() && let Some(sh) = LinearGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, h), stops(&[(0.0, white(0.85 * e * k)), (0.5, white(0.3 * e * k)), (1.0, white(0.55 * e * k))]), SpreadMode::Pad, Transform::identity()) {
            pm.fill_path(&q, &Paint { shader: sh, anti_alias: true, ..Default::default() }, FillRule::EvenOdd, Transform::identity(), None);
        }
    }
}

/// a cloud `wide` across, its flat foot at `y`
fn cloud(pm: &mut PixmapMut, x: f32, y: f32, wide: f32, top: Color, foot: Color) {
    let mut pb = PathBuilder::new();
    for (dx, dy, r) in [(-0.27f32, 0.13f32, 0.13f32), (-0.1, 0.2, 0.2), (0.12, 0.17, 0.165), (0.29, 0.11, 0.11)] { pb.push_circle(x + dx * wide, y - dy * wide, r * wide); }
    push_rr(&mut pb, x - 0.4 * wide, y - 0.24 * wide, 0.8 * wide, 0.24 * wide, 0.12 * wide);
    if let Some(q) = pb.finish() { down(pm, &q, y - 0.4 * wide, y, &[(0.0, top), (1.0, foot)], None); }
}

fn sky(pm: &mut PixmapMut, w: f32, h: f32, s: f32, t: Air, busy: bool, k: Scene) {
    let mut d = Dice(k.seed.wrapping_mul(2_654_435_761) | 1);
    let u = h.min(w);
    // (the sun, or the moon's light, out past the corner)
    if t.night { glow(pm, w * 0.88, 0.0, u * 0.9, 0x6fb6ff, 0.35, None); } else { glow(pm, w * 0.92, 0.0, u * 1.2, 0xf3fcff, 0.7, None); }
    glow(pm, w * 0.5, h * 1.05, w * 0.6, if t.night { 0x3fe0c0 } else { 0xf0fdff }, if t.night { 0.3 } else { 0.55 }, None);
    if !busy || k.calm { return; }
    if t.night {
        for _ in 0..((w * h) / (s * s) / 900.0).clamp(14.0, 160.0) as usize {
            let (x, y, r) = (d.n(0.0, w), d.n(0.0, h * 0.7), d.n(0.35, 1.05) * s);
            if let Some(q) = PathBuilder::from_circle(x, y, r) { fill(pm, &q, white(d.n(0.3, 0.9))); }
        }
    } else {
        for _ in 0..((w / u) * 1.6).clamp(2.0, 6.0) as usize {
            let (x, y, z) = (d.n(0.0, w), d.n(h * 0.2, h * 0.62), d.n(0.3, 0.6) * u);
            cloud(pm, x, y, z, white(0.42), white(0.05));
        }
    }
    // (the hills: the far one paler, light along the near one's back)
    let foot = (h * 0.24).min(70.0 * s);
    let hill = |a: f32, b: f32, c1: f32, d1: f32| {
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, h - foot * a); pb.cubic_to(w * 0.3, h - foot * b, w * 0.62, h - foot * c1, w, h - foot * d1); pb.line_to(w, h); pb.line_to(0.0, h); pb.close(); pb.finish()
    };
    let (far, near) = if t.night { ([0x1d6b62, 0x0d3d44], [0x15584a, 0x05262c]) } else { ([0xb9ec6a, 0x6cc136], [0x8fdc33, 0x2d8f14]) };
    if let Some(q) = hill(0.35, 0.1, 1.5, 0.95) { down(pm, &q, h - foot, h, &[(0.0, hex(far[0], 1.0)), (1.0, hex(far[1], 1.0))], None); }
    if let Some(q) = hill(0.95, 1.15, 0.05, 0.42) {
        down(pm, &q, h - foot, h, &[(0.0, hex(near[0], 1.0)), (1.0, hex(near[1], 1.0))], None);
        stroke(pm, &q, if t.night { hex(0x7fe8c8, 0.25) } else { hex(0xf2ffc4, 0.75) }, 1.2 * s);
    }
    // (the lens: rings of light on the way from the sun)
    for (f, r, a) in [(0.24f32, 0.1f32, 0.13f32), (0.4, 0.045, 0.2), (0.62, 0.17, 0.08), (0.8, 0.07, 0.13)] {
        let (x, y) = (w * (0.92 - 0.75 * f), h * f * 0.95);
        if let Some(q) = PathBuilder::from_circle(x, y, r * u) { fill(pm, &q, white(a * 0.8)); stroke(pm, &q, white(a), 0.8 * s); }
    }
    for _ in 0..3 { crate::aero::bubble(pm, d.n(w * 0.04, w * 0.96), d.n(h * 0.5, h * 0.92), d.n(0.025, 0.06) * u, 0.8, [1.0, 0.95, 0.8]); }
}

fn sea(pm: &mut PixmapMut, w: f32, h: f32, s: f32, t: Air, busy: bool, k: Scene) {
    let mut d = Dice(k.seed.wrapping_mul(2_654_435_761) | 1);
    let u = h.min(w);
    let lit = if t.night { 0.35 } else { 1.0 };
    glow(pm, w * 0.3, -h * 0.1, u * 1.2, 0xd8fff6, 0.42 * lit, None);
    // (shafts of light from the surface)
    for i in 0..4 {
        let (x, wide, lean) = (w * (0.08 + 0.22 * i as f32) + d.n(-0.05, 0.05) * w, d.n(0.05, 0.13) * u, 0.45 * h);
        let mut pb = PathBuilder::new();
        pb.move_to(x, 0.0); pb.line_to(x + wide, 0.0); pb.line_to(x + wide * 2.4 + lean, h); pb.line_to(x + lean, h); pb.close();
        if let Some(q) = pb.finish() { down(pm, &q, 0.0, h * 0.95, &[(0.0, hex(0xe6fffa, 0.26 * lit)), (1.0, hex(0xe6fffa, 0.0))], None); }
    }
    if !busy { return; }
    // (the bright net the sun makes under the surface)
    let (pw, reach) = (pm.width() as usize, h * 0.55);
    for y in 0..reach as usize {
        let a = (1.0 - y as f32 / reach).powf(1.3) * 0.3 * lit;
        for x in 0..pw {
            let v = crate::aqua::net(x as f32, y as f32, s, 11.0 + k.seed as f32) * a;
            if v > 0.004 { let i = (y * pw + x) * 4; for b in &mut pm.data_mut()[i..i + 3] { *b = (*b as f32 + (255.0 - *b as f32) * v) as u8; } }
        }
    }
    if k.calm { return; }
    // (the sand, and seaweed out of it)
    let foot = (h * 0.12).min(34.0 * s);
    for i in 0..((w / u) * 5.0).clamp(4.0, 16.0) as usize {
        // (thick at the sides, thin in the middle, where the words are)
        let f = d.n(0.0, 1.0); let x = w * if i % 2 == 0 { f * 0.3 } else { 1.0 - f * 0.3 };
        let (tall, wide, lean) = (d.n(0.2, 0.46) * u, d.n(0.018, 0.034) * u, d.n(-0.1, 0.1) * u);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for j in 0..=12 {
            let f = j as f32 / 12.0;
            let (cx, cy) = (x + lean * f * f + (f * 7.0 + i as f32).sin() * wide * 0.8 * f, h - tall * f);
            let e = wide * (1.0 - f * f) * 0.9 + 0.3 * s;
            a.push((cx - e, cy)); b.push((cx + e, cy));
        }
        let mut pb = PathBuilder::new();
        for (j, q) in a.iter().chain(b.iter().rev()).enumerate() { if j == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        pb.close();
        let (tip, root) = if t.night { (0x2fae98, 0x0a4a50) } else if i % 3 == 0 { (0xa6ee6a, 0x14875a) } else { (0x4fe0a0, 0x0b7a6c) };
        if let Some(q) = pb.finish() { down(pm, &q, h - tall, h, &[(0.0, hex(tip, 0.75)), (1.0, hex(root, 0.9))], None); }
    }
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, h - foot * 0.8); pb.cubic_to(w * 0.25, h - foot * 1.2, w * 0.6, h - foot * 0.1, w, h - foot * 0.75); pb.line_to(w, h); pb.line_to(0.0, h); pb.close();
    if let Some(q) = pb.finish() {
        let sand = if t.night { [0x2d6470, 0x0c2f42] } else { [0xf6e6b0, 0x9fb48c] };
        down(pm, &q, h - foot, h, &[(0.0, hex(sand[0], 0.85)), (1.0, hex(sand[1], 0.9))], None);
    }
    if let Some((x, y, len, dir, kind)) = k.fish {
        let b = t.back()[2].1;
        crate::aqua::one_fish(pm, w * x, h * y, len * h, dir, kind, if t.night { 0.45 } else { 0.0 }, 0.95, [(b >> 16 & 255) as f32 / 255.0, (b >> 8 & 255) as f32 / 255.0, (b & 255) as f32 / 255.0]);
    }
    for _ in 0..((w / u) * 6.0).clamp(6.0, 22.0) as usize { crate::aero::bubble(pm, d.n(0.02, 0.98) * w, d.n(0.12, 0.9) * h, d.n(0.012, 0.05) * u, 0.85, [1.0, 1.0, 0.85]); }
}

/// Dark Aero's: black glass, a sheen that ends in a crisp line across the middle and a band of light
/// under it, and still black water with light on its ripples
#[allow(clippy::too_many_arguments)]
fn black(pm: &mut PixmapMut, w: f32, h: f32, s: f32, t: Air, busy: bool, k: Scene) {
    let line = h * 0.46;
    if !t.oled() {
        if let Some(q) = rr(0.0, 0.0, w, line, 0.0) { down(pm, &q, 0.0, line, &[(0.0, white(0.17)), (0.25, white(0.07)), (1.0, white(0.035))], None); }
        if let Some(q) = rr(0.0, line, w, h * 0.34, 0.0) { down(pm, &q, line, line + h * 0.34, &[(0.0, hex(0xaeb8c0, 0.24)), (0.3, hex(0xaeb8c0, 0.12)), (1.0, hex(0xaeb8c0, 0.0))], None); }
        glow(pm, w * 0.5, line, w * 0.42, 0xdfe7ee, 0.13, None);
    }
    // (real black, a dark screen's own: the only light is a thin reflection, gone before the sides, and a
    // breath of it under the line)
    for (tall, a) in if t.oled() { vec![(h * 0.13, 0.085f32), (1.0 * s, 0.3)] } else { vec![] } {
        let Some(q) = Rect::from_xywh(0.0, line, w, tall.max(1.0)) else { continue };
        let Some(sh) = RadialGradient::new(Point::from_xy(0.0, 0.0), 0.0, Point::from_xy(0.0, 0.0), 1.0, stops(&[(0.0, hex(0xc4ced6, a)), (0.45, hex(0xc4ced6, a * 0.45)), (1.0, hex(0xc4ced6, 0.0))]), SpreadMode::Pad, Transform::from_row(w * 0.48, 0.0, 0.0, tall.max(2.0), w * 0.5, line)) else { continue };
        pm.fill_rect(q, &Paint { shader: sh, anti_alias: true, ..Default::default() }, Transform::identity(), None);
    }
    if !busy || k.calm { return; }
    let mut d = Dice(k.seed.wrapping_mul(2_654_435_761) | 1);
    // (nearer ones lower, further apart and longer)
    let foot = (h * 0.34).min(90.0 * s);
    let mut f = 0.0f32;
    while f < 1.0 {
        let y = h - foot + foot * f * f.sqrt();
        let near = 0.25 + 0.75 * f;
        for _ in 0..(3.0 + w / (170.0 * s)) as usize {
            let (x, long, thick) = (d.n(-0.05, 1.0) * w, d.n(26.0, 80.0) * s * near * 1.5, d.n(0.9, 2.0) * s * near);
            let (bend, y) = (d.n(-3.0, 3.0) * s * near, y + d.n(-1.5, 1.5) * s);
            let mut pb = PathBuilder::new();
            pb.move_to(x, y); pb.quad_to(x + long * 0.5, y + bend - thick, x + long, y); pb.quad_to(x + long * 0.5, y + bend + thick, x, y); pb.close();
            if let Some(q) = pb.finish() { fill(pm, &q, hex(0xc4ced6, if t.oled() { d.n(0.03, 0.11) } else { d.n(0.05, 0.2) } * (1.1 - 0.35 * f))); }
        }
        f += 0.13;
    }
}

// ── glass and gel ──

/// a frosted plate: dark words go on it (light ones at night)
#[allow(clippy::too_many_arguments)]
fn plate(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, t: Air) {
    let Some(q) = rr(x, y, w, h, r) else { return };
    let l = if t.oled() { [(0.0, hex(0x000000, 0.9)), (1.0, hex(0x000000, 0.9))] } else if t.dark { [(0.0, hex(0x1d2125, 0.8)), (1.0, hex(0x040506, 0.84))] } else if t.night { [(0.0, hex(0x0b2f52, 0.72)), (1.0, hex(0x04182f, 0.78))] } else { [(0.0, white(0.9)), (1.0, hex(if t.aqua { 0xd6f6f8 } else { 0xdcf0fd }, 0.8))] };
    down(pm, &q, y, y + h, &l, None);
    // (its own gloss, faint)
    if let Some(g) = rr(x + s, y + s, w - 2.0 * s, (h * 0.36).min(34.0 * s), r - s) { down(pm, &g, y, y + (h * 0.36).min(34.0 * s), &[(0.0, white(if t.oled() { 0.0 } else if t.dark || t.night { 0.16 } else { 0.7 })), (1.0, white(0.0))], None); }
    stroke(pm, &q, if t.oled() { white(0.2) } else if t.dark || t.night { white(0.28) } else { white(0.95) }, 1.2 * s);
}

/// Dark Aero's gloss, the same wherever there is one: how strong at its top and its foot, over black
/// glass and pictures, or over something coloured
fn gloss(t: Air, coloured: bool) -> (f32, f32) { match (t.oled(), coloured) { (true, false) => (0.24, 0.02), (true, true) => (0.5, 0.05), (false, false) => (0.42, 0.06), (false, true) => (0.62, 0.1) } }
/// that gloss on a box: a cap along its top, a little in from the edge, gone at the middle
#[allow(clippy::too_many_arguments)]
fn cap(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, z: f32, (top, foot): (f32, f32)) {
    let e = (h * 0.06).clamp(0.8 * z, 2.0 * z);
    if let Some(g) = rr(x + e, y + e, w - 2.0 * e, h * 0.46, (r - e).max(0.0)) { down(pm, &g, y + e, y + e + h * 0.46, &[(0.0, white(top)), (1.0, white(foot))], None); }
}
/// and the thin silver line round a picture
fn frame(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, z: f32) { if let Some(q) = rr(x, y, w, h, r) { stroke(pm, &q, white(0.5), 1.2 * z); } }

/// a gel button (round: `r` half its height): deep at the edge, lit from below, a gloss on top
#[allow(clippy::too_many_arguments)]
fn gel(pm: &mut PixmapMut, t: Air, x: f32, y: f32, w: f32, h: f32, r: f32, v: u32, z: f32, hover: bool) {
    if w < 1.0 || h < 1.0 { return; }
    // (true black's buttons are nearly black themselves, and hardly shine)
    let oled = (v >> 16 & 255).max(v >> 8 & 255).max(v & 255) < 0x18;
    let v = if hover { mix(v, 0xffffff, 0.22) } else { v };
    // (black glass: its edge is silver, and it only shines at the top)
    let black = (v >> 16 & 255).max(v >> 8 & 255).max(v & 255) < 0x68;
    let navy = if black { 0 } else { 0x00122e };
    let (dark, light) = if black { (mix(v, 0xffffff, if oled { 0.5 } else { 0.55 }), mix(v, 0xffffff, if oled { 0.15 } else { 0.3 })) } else { (mix(v, 0x00122e, 0.42), mix(v, 0xffffff, 0.62)) };
    let r = r.min(w / 2.0).min(h / 2.0);
    local(pm, x, y, w, h, 3.0 * z, |pm, x, y| {
        // (its shadow, or its light with the pointer over it)
        for i in 1..=2 { let e = i as f32 * z; if let Some(q) = rr(x - e, y - e + z, w + 2.0 * e, h + 2.0 * e, r + e) { fill(pm, &q, if hover { hex(light, 0.28) } else { hex(0x001430, 0.13) }); } }
        let Some(q) = rr(x, y, w, h, r) else { return };
        down(pm, &q, y, y + h, &[(0.0, hex(mix(v, 0xffffff, 0.12), 1.0)), (0.48, hex(mix(v, navy, if black { 0.75 } else { 0.16 }), 1.0)), (1.0, hex(v, 1.0))], None);
        // (light from below, inside it)
        let m = mask(pm, &q);
        let (cx, ry) = (x + w / 2.0, h * 0.75);
        let k = (w * 0.62 / ry).max(0.2);
        if let Some(sh) = RadialGradient::new(Point::from_xy(0.0, 0.0), 0.0, Point::from_xy(0.0, 0.0), ry, stops(&[(0.0, hex(light, 0.95)), (0.5, hex(light, 0.42)), (1.0, hex(light, 0.0))]), SpreadMode::Pad, Transform::from_row(k, 0.0, 0.0, 1.0, cx, y + h)) {
            pm.fill_path(&q, &Paint { shader: sh, anti_alias: true, ..Default::default() }, FillRule::Winding, Transform::identity(), m.as_ref());
        }
        let e = (h * 0.06).max(0.8 * z);
        // (an oval on a round one, along the edge on a long one)
        let round = (w - h).abs() < 1.0 && r > h * 0.45;
        let (top, foot) = if t.dark { gloss(t, !black) } else { (0.88, 0.16) };
        if t.dark && !round { cap(pm, x, y, w, h, r, z, (top, foot)); }
        let cap = if t.dark && !round { None } else if round { Rect::from_xywh(x + w * 0.14, y + e, w * 0.72, h * 0.46).and_then(PathBuilder::from_oval) } else { rr(x + e + r * 0.12, y + e, w - 2.0 * e - r * 0.24, h * 0.46, r * 0.8) };
        if let Some(g) = cap { down(pm, &g, y + e, y + e + h * 0.46, &[(0.0, white(top)), (1.0, white(foot))], None); }
        if let Some(q) = rr(x + 0.5 * z, y + 0.5 * z, w - z, h - z, r - 0.5 * z) { stroke(pm, &q, hex(dark, 0.85), z); }
    });
}
fn orb(pm: &mut PixmapMut, t: Air, x: f32, y: f32, r: f32, v: u32, z: f32, hover: bool) { gel(pm, t, x - r, y - r, 2.0 * r, 2.0 * r, r, v, z, hover); }

/// how full something is: a groove in the glass, gel in it as far as it's got
#[allow(clippy::too_many_arguments)]
fn bar(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, v: f32, col: u32, s: f32, t: Air) {
    if w < 1.0 || h < 1.0 { return; }
    let r = if crate::draw::look().square { 0.0 } else { h / 2.0 };
    local(pm, x, y, w, h, 2.0 * s, |pm, x, y| {
        let Some(q) = rr(x, y, w, h, r) else { return };
        down(pm, &q, y, y + h, &[(0.0, hex(t.deep(), 0.62)), (1.0, hex(t.deep(), 0.3))], None);
        let e = s.min(h * 0.12);
        let (iw, ih, v) = (w - 2.0 * e, h - 2.0 * e, v.clamp(0.0, 1.0));
        if v > 0.0 {
            // (the whole gel, cut where it ends: a little of it has a round end too)
            let long = (iw * v).max(ih.min(iw));
            let (hi, lo) = (mix(col, 0xffffff, 0.35), mix(col, 0x00122e, 0.12));
            if let Some(g) = rr(x + e, y + e, long, ih, r - e) {
                down(pm, &g, y + e, y + e + ih, &[(0.0, hex(hi, 1.0)), (0.5, hex(lo, 1.0)), (1.0, hex(mix(col, 0xffffff, 0.45), 1.0))], None);
            }
            if let Some(g) = rr(x + e + ih * 0.2, y + e + ih * 0.08, long - ih * 0.4, ih * 0.4, ih * 0.2) { down(pm, &g, y + e, y + e + ih * 0.5, &{ let (a, b) = if t.dark { gloss(t, true) } else { (0.85, 0.22) }; [(0.0, white(a)), (1.0, white(b))] }, None); }
        }
        stroke(pm, &q, white(if t.night || t.dark { 0.4 } else { 0.8 }), s);
    });
}

// ── levels on their way ──

/// a level going from one reading to the next: from, to, how far its surface had rolled, since when
struct Flow { from: f32, to: f32, phase: f32, since: std::time::Instant }
/// a level as it's shown now: how high, how far its surface has rolled, how stirred it is (0..1)
#[derive(Clone, Copy)]
struct Level { v: f32, phase: f32, stir: f32 }
thread_local! {
    /// by the widget's kind and which of its levels
    static FLOW: std::cell::RefCell<std::collections::HashMap<(String, usize), Flow>> = Default::default();
    /// the desktop's widget is being drawn, which can ask for frames; the editor's, the lock
    /// screen's and one under a window show each reading at once
    pub static FLOWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// how long the way to a new reading takes (s): under a second, as they come once a second
fn flow_time() -> f32 { crate::draw::ms(900.0) }
fn flow_at(f: &Flow, secs: f32) -> Level {
    let x = (secs / flow_time().max(0.001)).clamp(0.0, 1.0);
    let (k, far) = (x * x * (3.0 - 2.0 * x), ((f.to - f.from).abs() * 3.0).min(1.0));
    Level { v: f.from + (f.to - f.from) * k, phase: f.phase + (1.5 + 4.5 * far) * k, stir: far * (x * std::f32::consts::PI).sin() }
}
/// the level to show for a reading of `v`: the liquid flows to it, its surface rolling
fn flow(kind: &str, i: usize, v: f32) -> Level {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    if !FLOWS.with(|f| f.get()) || !crate::draw::animations_on() { return Level { v, phase: 0.0, stir: 0.0 }; }
    FLOW.with(|f| {
        let (mut f, now) = (f.borrow_mut(), std::time::Instant::now());
        // (it fills up from empty when it first comes)
        let e = f.entry((kind.to_string(), i)).or_insert(Flow { from: 0.0, to: v, phase: 0.0, since: now });
        let l = flow_at(e, e.since.elapsed().as_secs_f32());
        // (a step too small to see move is no reason to draw sixty pictures)
        if (e.to - v).abs() >= 0.015 { *e = Flow { from: l.v, to: v, phase: l.phase % std::f32::consts::TAU, since: now }; return flow_at(e, 0.0); }
        l
    })
}
/// a widget of this kind has a level on its way (and a moment more, for the last picture)
pub fn moving(kind: &str) -> bool {
    crate::draw::animations_on() && FLOW.with(|f| f.borrow().iter().any(|(k, e)| k.0 == kind && e.since.elapsed().as_secs_f32() < flow_time() + 0.1))
}

/// a glass ball, liquid in it as high as `v` says
#[allow(clippy::too_many_arguments)]
fn ball(pm: &mut PixmapMut, x: f32, y: f32, r: f32, v: f32, col: u32, s: f32, t: Air) {
    // (what's behind the liquid and over it is the same each second)
    let e = (r + 4.0 * s).ceil();
    let (ox, oy) = ((x - e).floor(), (y - e).floor());
    let at = (ox as i32, oy as i32, (2.0 * e) as u32 + 2, (2.0 * e) as u32 + 2);
    let name = |w: &str| format!("aeroball{w}|{t:?}|{r}|{}|{}", x - ox, y - oy);
    crate::wmanga::kept_box(pm, &name("back"), at, |pm| ball_back(pm, x - ox, y - oy, r, s, t));
    ball_liquid(pm, x, y, r, Level { v, phase: 0.0, stir: 0.0 }, col);
    if t.dark { ball_cap(pm, x, y, r, v, t); }
    crate::wmanga::kept_box(pm, &name("glass"), at, |pm| ball_glass(pm, x - ox, y - oy, r, s, t));
}
/// the dark inside of a ball
fn ball_back(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32, t: Air) {
    let Some(q) = PathBuilder::from_circle(x, y, r) else { return };
    if let Some(q) = PathBuilder::from_circle(x, y + 1.5 * s, r + 1.5 * s) { fill(pm, &q, hex(t.deep(), 0.3)); }
    out(pm, &q, x, y, r, &[(0.0, hex(t.deep(), 0.42)), (0.75, hex(t.deep(), 0.6)), (1.0, hex(t.deep(), 0.8))], None);
}
/// what's in it, its surface a wave, lit from below. Right onto the pixels: as three gradients under
/// a mask, three balls took 6 ms a picture, sixty times a second on the way to each new reading
fn ball_liquid(pm: &mut PixmapMut, x: f32, y: f32, r: f32, l: Level, col: u32) {
    let v = l.v.clamp(0.0, 1.0);
    let (top, a) = (y + r * 0.94 - 1.88 * r * v, r * (0.07 + 0.07 * l.stir) * (v * (1.0 - v) * 4.0).min(1.0));
    let part = |v: u32| [(v & 255) as f32, (v >> 8 & 255) as f32, (v >> 16 & 255) as f32];
    let (back, lit) = (part(mix(col, 0xffffff, 0.5)), part(mix(col, 0xffffff, 0.6)));
    let deep = [part(mix(col, 0xffffff, 0.18)), part(mix(col, 0x00122e, 0.2)), part(mix(col, 0xffffff, 0.4))];
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = (((x - r - 1.0).floor() as i32).max(0), ((x + r + 1.0).ceil() as i32).min(cw));
    let (y0, y1) = (((y - r - 1.0).floor() as i32).max(0), ((y + r + 1.0).ceil() as i32).min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    // (where the two waves are over each column, the one behind first, and how steep: an edge that
    // leans is as soft as one that lies)
    let k = std::f32::consts::TAU * 1.2 / (2.0 * r);
    let wave: Vec<[f32; 4]> = (x0..x1).map(|px| {
        let f = (px as f32 + 0.5 - x + r) * k;
        let (b, n) = (f + 2.2 + l.phase, f - l.phase);
        let soft = |c: f32| 1.0 / (1.0 + (a * k * c).powi(2)).sqrt();
        [top - r * 0.05 + a * b.sin(), soft(b.cos()), top + a * n.sin(), soft(n.cos())]
    }).collect();
    let over = |q: &mut [u8], c: &[f32; 3], a: f32| { for i in 0..3 { q[i] = (q[i] as f32 + (c[i] - q[i] as f32) * a + 0.5) as u8; } q[3] = (q[3] as f32 + (255.0 - q[3] as f32) * a + 0.5) as u8; };
    let data = pm.data_mut();
    for py in y0..y1 {
        let yc = py as f32 + 0.5;
        let (dy, up) = (yc - y, y + r - yc);
        // (the ball's own reach on this row)
        let half = ((r + 1.0) * (r + 1.0) - dy * dy).max(0.0).sqrt();
        let (from, to) = (((x - half).floor() as i32).max(x0), ((x + half).ceil() as i32).min(x1));
        let f = ((yc - top) / (y + r - top).max(0.1)).clamp(0.0, 1.0);
        let (c0, c1, g) = if f < 0.55 { (&deep[0], &deep[1], f / 0.55) } else { (&deep[1], &deep[2], (f - 0.55) / 0.45) };
        let tone = [0, 1, 2].map(|i| c0[i] + (c1[i] - c0[i]) * g);
        for px in from..to {
            let dx = px as f32 + 0.5 - x;
            let d2 = dx * dx + dy * dy;
            let cov = if d2 < (r - 1.0) * (r - 1.0) { 1.0 } else { (r + 0.5 - d2.sqrt()).clamp(0.0, 1.0) };
            if cov <= 0.0 { continue; }
            let q = &mut data[((py * cw + px) * 4) as usize..][..4];
            if v > 0.0 {
                let w = &wave[(px - x0) as usize];
                let (b, n) = (((yc - w[0]) * w[1] + 0.5).clamp(0.0, 1.0), ((yc - w[2]) * w[3] + 0.5).clamp(0.0, 1.0));
                // (hidden behind the near one it needn't be drawn)
                if b > 0.0 && n * cov < 1.0 { over(q, &back, 0.6 * b * cov); }
                if n > 0.0 { over(q, &tone, n * cov); }
            }
            // (the light from below: strong at the foot, half gone at 45 % of its reach)
            let far = (dx * dx + up * up) / (0.81 * r * r);
            if far < 1.0 {
                let f = far.sqrt();
                over(q, &lit, cov * if f < 0.45 { 0.55 - 0.3025 * f / 0.45 } else { 0.2475 * (1.0 - f) / 0.55 });
            }
        }
    }
}
/// Dark Aero's gloss on a ball: as strong as on black glass where it's empty, as on colour once the
/// liquid's behind it
fn ball_cap(pm: &mut PixmapMut, x: f32, y: f32, r: f32, v: f32, t: Air) {
    let ((a, b), (c, d), k) = (gloss(t, false), gloss(t, true), ((v - 0.54) / 0.46).clamp(0.0, 1.0));
    // (an oval of white, fading down: right onto the pixels, as the liquid under it)
    let (top, foot) = (a + (c - a) * k, b + (d - b) * k);
    let (rx, ry, cy) = (r * 0.72, r * 0.46, y - r * 0.44);
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for py in ((cy - ry - 1.0).floor() as i32).max(0)..((cy + ry + 1.0).ceil() as i32).min(ch) {
        let v = (py as f32 + 0.5 - cy) / ry;
        let half = rx * (1.0 - v * v).max(0.0).sqrt() + 2.0;
        let a = top + (foot - top) * ((v + 1.0) / 2.0).clamp(0.0, 1.0);
        for px in ((x - half).floor() as i32).max(0)..((x + half).ceil() as i32).min(cw) {
            let u = (px as f32 + 0.5 - x) / rx;
            let e = u * u + v * v;
            // (how far inside its edge, by how fast it grows there)
            let cov = if e < 0.9 { 1.0 } else { (0.5 - (e - 1.0) / (2.0 * ((u / rx).powi(2) + (v / ry).powi(2)).sqrt()).max(1e-6)).clamp(0.0, 1.0) };
            let a = a * cov;
            if a <= 0.0 { continue; }
            for b in &mut data[((py * cw + px) * 4) as usize..][..4] { *b = (*b as f32 + (255.0 - *b as f32) * a + 0.5) as u8; }
        }
    }
}
/// the glass over it: a bright cap (Dark Aero's comes with the liquid: ball_cap), a rim
fn ball_glass(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32, t: Air) {
    let mut pb = PathBuilder::new();
    if let Some(o) = Rect::from_xywh(x - r * 0.72, y - r * 0.94, r * 1.44, r * 0.86) { pb.push_oval(o); }
    if !t.dark && let Some(q) = pb.finish() { down(pm, &q, y - r * 0.94, y - r * 0.08, &[(0.0, white(0.72)), (1.0, white(0.05))], None); }
    if let Some(q) = PathBuilder::from_circle(x, y, r - 0.6 * s) { stroke(pm, &q, white(if t.night || t.dark { 0.55 } else { 0.9 }), 1.5 * s); }
}
fn fill_in(pm: &mut PixmapMut, path: &Path, col: Color, m: &Mask) {
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color(col);
    pm.fill_path(path, &paint, FillRule::Winding, Transform::identity(), Some(m));
}

// ── words ──

/// the glow: how strong its near ring is and its far one, and how wide it is for letters `px` big
const GLOW: (f32, f32) = (0.2, 0.09);
fn glow_wide(px: f32, s: f32) -> f32 { (px * 0.045).clamp(0.9 * s, 3.0 * s) }
/// the dark glow round words that go straight on the scene
#[allow(clippy::too_many_arguments)]
fn halo(p: &mut Painter, pm: &mut PixmapMut, w: &str, x: f32, mid: f32, px: f32, k: u8, s: f32, t: Air) {
    p.glow_k(pm, w, x, mid, px, glow_wide(px, s), GLOW, hex(t.deep(), 1.0), k);
}
/// a clock's digits with their glow. Both fade from one to the next: a glow drawn on its own was
/// already the next second's while the last one's digits were still there
#[allow(clippy::too_many_arguments)]
fn digits(p: &mut Painter, pm: &mut PixmapMut, tag: u32, w: &str, x: f32, mid: f32, px: f32, s: f32, t: Air) {
    let e = glow_wide(px, s);
    crate::digitfade::each(p, tag, w, x, px, 3, &mut |p, ch, cx, dy, a| p.glow_k(pm, ch, cx, mid + dy, px, e, GLOW, hex(t.deep(), a), 3));
    crate::digitfade::text_k(p, pm, tag, w, x, mid, px, white(1.0), 3);
}
#[allow(clippy::too_many_arguments)]
fn say(p: &mut Painter, pm: &mut PixmapMut, w: &str, x: f32, mid: f32, px: f32, col: Color, k: u8, s: f32, t: Air) { halo(p, pm, w, x, mid, px, k, s, t); p.text_k(pm, w, x, mid, px, col, k); }
/// an icon straight on the scene
#[allow(clippy::too_many_arguments)]
fn sign(p: &mut Painter, pm: &mut PixmapMut, g: &str, x: f32, y: f32, px: f32, s: f32, t: Air) { icon(p, pm, g, x, y + 1.2 * s, px, hex(t.deep(), 0.6), true); icon(p, pm, g, x, y, px, white(1.0), true); }

/// how one line is written: its font's weight, its colour, where in its box it stands (0 left, 0.5
/// centred, 1 right), whether it glows (straight on the scene) or not (on a plate or gel)
#[derive(Clone, Copy)]
struct Hand { k: u8, col: Color, at: f32, glows: bool }
/// one line as big as its box allows (cut with … when it would get too small to read), its middle
/// at `mid`. Returns where it starts and ends
#[allow(clippy::too_many_arguments)]
fn line(p: &mut Painter, pm: &mut PixmapMut, w: &str, x: f32, mid: f32, wide: f32, tall: f32, s: f32, t: Air, q: Hand) -> (f32, f32) {
    if wide < 2.0 || tall < 2.0 || w.is_empty() { return (x, x); }
    let w = crate::i18n::tr(w);
    let least = (9.0 * s).min(tall);
    let mut px = fit_px(p, w, q.k, wide, tall).max(least);
    while px > least && p.width_k(w, px, q.k) > wide { px = (px * 0.97).max(least); }
    let w = elide(p, w, px, q.k, wide);
    let tw = p.width_k(&w, px, q.k);
    let x = x + (wide - tw).max(0.0) * q.at;
    if q.glows { halo(p, pm, &w, x, mid, px, q.k, s, t); }
    p.text_k(pm, &w, x, mid, px, q.col, q.k);
    (x, x + tw)
}
fn big(at: f32) -> Hand { Hand { k: 3, col: white(1.0), at, glows: true } }
fn small(t: Air, at: f32) -> Hand { Hand { k: 0, col: t.pale(), at, glows: true } }
fn dark(k: u8, col: Color, at: f32) -> Hand { Hand { k, col, at, glows: false } }

/// a heading: its icon and words. Returns where it ends
#[allow(clippy::too_many_arguments)]
fn heading(p: &mut Painter, pm: &mut PixmapMut, g: &str, w: &str, m: f32, room: f32, px: f32, s: f32, t: Air) -> f32 {
    sign(p, pm, g, m + px * 0.6, m + px * 0.55, px * 1.3, s, t);
    line(p, pm, w, m + px * 1.6, m + px * 0.55, room - px * 1.6, px * 1.4, s, t, big(0.0));
    m + px * 1.5
}

// ── the looks ──

/// one of the two looks (`aqua`: Aqua Aero) of the widget `kind`
pub fn paint(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, kind: &str, face: &str, well: Option<&crate::faces::Well>) -> Buttons {
    let t = Air::of(face);
    match kind {
        "clock" => clock(p, pm, s, n, t),
        "date" => date(p, pm, s, n, t),
        "weather" => weather(p, pm, s, n, t),
        "media" => return music(p, pm, s, n, t),
        "visualizer" => visualizer(p, pm, s, n, t),
        "calendar" => calendar(p, pm, s, n, t),
        "usage" => usage(p, pm, s, n, t),
        "cpu" | "ram" | "temp" | "disk" | "battery" => metric(p, pm, s, n, t, kind),
        "github" => github(p, pm, s, n, t, &crate::github::days()),
        "notes" => notes(p, pm, s, n, t),
        "text" => words(p, pm, s, n, t),
        "image" => picture(p, pm, s, n, t),
        "user" => return user(p, pm, s, n, t),
        "greeting" => greeting(p, pm, s, n, t),
        "notifications" => notifications(p, pm, s, n, t),
        "wellbeing" => if let Some(d) = well { wellbeing(p, pm, s, n, t, d) },
        "fingerprint" => fingerprint(p, pm, s, n, t),
        _ => {}
    }
    Buttons::new()
}

/// the time big on the scene, its seconds in a ball that fills up over the minute, the day under it
fn clock(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let k = Scene { seed: 7, fish: Some((0.88, 0.14, 0.17, -1.0, 0)), ..SCENE };
    let secs = opt_on(n.o, "showSeconds", true);
    let r = if secs { (h * 0.17).min(w * 0.085) } else { 0.0 };
    let gap = if secs { r * 0.45 } else { 0.0 };
    let mut under = Vec::new();
    if opt_on(n.o, "showDate", true) { let d = crate::wfaces::today(); under.push(format!("{} {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon))); }
    if crate::faces::hour12(n.o) { under.push(if crate::stats::clock_parts().0.0 < 12 { "AM" } else { "PM" }.into()); }
    let under = under.join(" · ");
    let foot = if under.is_empty() { 0.0 } else { h * 0.2 };
    let m = card_and(pm, s, n, t, k, &format!("clock|{under}|{}", opt_str(n.o, "font", "")), |pm, m| {
        if !under.is_empty() { line(p, pm, &under, m, h - m - foot * 0.42, w - 2.0 * m, foot * 0.92, s, t, Hand { col: t.pale(), ..big(0.5) }); }
    });
    let (wide, tall) = (w - 2.0 * m - 2.0 * r - gap, h - 2.0 * m - foot);
    let time = format!("{:02}:{:02}", n.hms.0, n.hms.1);
    // (its size by the widest digits: it stays put as the minutes go)
    let px = fit_px(p, "88:88", 3, wide, tall * 1.2);
    let tw = p.width_k(&time, px, 3);
    let (x, mid) = ((w - tw - 2.0 * r - gap) / 2.0, m + tall / 2.0);
    // (the digits: they fade from one to the next, as every clock's)
    digits(p, pm, 0, &time, x, mid, px, s, t);
    if secs {
        let (cx, cy) = (x + tw + gap + r, mid);
        ball(pm, cx, cy, r, (n.hms.2 as f32 / 59.0).min(1.0), t.spark(), s, t);
        let px = fit_px(p, "88", 3, r * 1.15, r * 1.15);
        let sw = p.width_k("88", px, 3);
        let two = format!("{:02}", n.hms.2);
        digits(p, pm, 1, &two, cx - sw / 2.0, cy, px, s, t);
    }
}

/// a page of a desk calendar, the weekday and the month beside it
fn date(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 23, fish: Some((0.9, 0.13, 0.19, -1.0, 1)), ..SCENE });
    let d = crate::wfaces::today();
    let side = (h - 2.0 * m).min(w * 0.36);
    let (x, y) = (m, (h - side) / 2.0);
    let r = if crate::draw::look().square { 0.0 } else { side * 0.16 };
    if let Some(q) = rr(x - s, y + s, side + 2.0 * s, side + 2.0 * s, r) { fill(pm, &q, hex(t.deep(), 0.35)); }
    if let Some(q) = rr(x, y, side, side, r) { down(pm, &q, y, y + side, &if t.oled() { [(0.0, hex(0x14171a, 1.0)), (1.0, hex(0x000000, 1.0))] } else if t.dark { [(0.0, hex(0x32373c, 1.0)), (1.0, hex(0x0b0c0e, 1.0))] } else { [(0.0, white(1.0)), (1.0, hex(if t.aqua { 0xcdf2f4 } else { 0xd3e9f9 }, 1.0))] }, None); }
    let top = side * 0.3;
    gel(pm, t, x, y, side, top, r, if t.dark { t.spark() } else if t.aqua { 0xff6a4d } else { 0xe03a2e }, s, false);
    line(p, pm, crate::wfaces::month3(d.mon), x + side * 0.1, y + top * 0.52, side * 0.8, top * 0.86, s, t, dark(3, white(1.0), 0.5));
    line(p, pm, &d.mday.to_string(), x + side * 0.08, y + top + (side - top) * 0.5, side * 0.84, (side - top) * 1.05, s, t, dark(3, if t.dark { t.ink() } else { hex(if t.aqua { 0x023344 } else { 0x05294a }, 1.0) }, 0.5));
    let (x, room) = (x + side + m, w - side - 3.0 * m);
    line(p, pm, crate::wfaces::day(d.wday), x, h * 0.39, room, h * 0.4, s, t, big(0.0));
    line(p, pm, &format!("{} {}", crate::wfaces::month(d.mon), d.year), x, h * 0.68, room, h * 0.22, s, t, small(t, 0.0));
}

// ── the weather ──

fn sun(pm: &mut PixmapMut, t: Air, x: f32, y: f32, r: f32, s: f32) {
    glow(pm, x, y, r * 1.9, 0xffe98a, 0.75, None);
    let mut pb = PathBuilder::new();
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let at = |a: f32, d: f32| (x + d * r * a.cos(), y + d * r * a.sin());
        let (p1, p2, tip) = (at(a - 0.11, 1.1), at(a + 0.11, 1.1), at(a, if i % 2 == 0 { 1.5 } else { 1.34 }));
        pb.move_to(p1.0, p1.1); pb.line_to(p2.0, p2.1); pb.line_to(tip.0, tip.1); pb.close();
    }
    if let Some(q) = pb.finish() { fill(pm, &q, hex(0xffd23a, 0.95)); }
    orb(pm, t, x, y, r, 0xffae12, s, false);
}
fn moon(pm: &mut PixmapMut, x: f32, y: f32, r: f32, s: f32) {
    glow(pm, x, y, r * 1.9, 0xd6ebff, 0.5, None);
    let Some(q) = PathBuilder::from_circle(x, y, r) else { return };
    out(pm, &q, x - r * 0.3, y - r * 0.35, r * 1.5, &[(0.0, white(1.0)), (0.6, hex(0xd3e3f2, 1.0)), (1.0, hex(0x86a5c4, 1.0))], None);
    for (dx, dy, k) in [(0.3f32, 0.1f32, 0.2f32), (-0.25, 0.4, 0.15), (0.05, -0.45, 0.12)] { if let Some(q) = PathBuilder::from_circle(x + dx * r, y + dy * r, k * r) { fill(pm, &q, hex(0x8fadc9, 0.45)); } }
    stroke(pm, &q, white(0.8), s);
}
/// the weather as a glossy picture, `side` big round (`x`, `y`)
fn picture_of(pm: &mut PixmapMut, t: Air, name: &str, day: bool, x: f32, y: f32, side: f32, s: f32) {
    let star = |pm: &mut PixmapMut, x: f32, y: f32, r: f32| if day { sun(pm, t, x, y, r, s) } else { moon(pm, x, y, r, s) };
    let has = |l: &[&str]| l.iter().any(|q| name.contains(q));
    if has(&["clear", "sunny"]) { return star(pm, x, y, side * 0.31); }
    let falls = has(&["rain", "snow", "thunder", "bolt", "drizzle", "sleet", "hail"]);
    if has(&["partly"]) { star(pm, x + side * 0.17, y - side * 0.15, side * 0.22); }
    let foot = y + side * if falls { 0.12 } else { 0.27 };
    let grey = falls || has(&["fog"]);
    // (its shadow, the cloud, a bright one on its top)
    cloud(pm, x, foot + side * 0.03, side, hex(0x06305c, 0.0), hex(0x06305c, 0.4));
    cloud(pm, x, foot, side * 0.97, white(1.0), if grey { hex(0x8ea9c2, 1.0) } else { hex(0xb9d9f2, 1.0) });
    cloud(pm, x - side * 0.01, foot - side * 0.075, side * 0.8, white(0.95), white(0.0));
    if has(&["fog"]) { for i in 0..2 { if let Some(q) = rr(x - side * (0.4 - 0.08 * i as f32), foot + side * (0.07 + 0.11 * i as f32), side * 0.72, side * 0.055, side * 0.03) { fill(pm, &q, white(0.8)); } } }
    if has(&["thunder", "bolt"]) {
        let mut pb = PathBuilder::new();
        for (i, (dx, dy)) in [(0.04f32, 0.0f32), (-0.12, 0.19), (-0.01, 0.19), (-0.07, 0.36), (0.13, 0.13), (0.02, 0.13), (0.12, 0.0)].into_iter().enumerate() { let q = (x + dx * side, foot + dy * side - side * 0.03); if i == 0 { pb.move_to(q.0, q.1) } else { pb.line_to(q.0, q.1) } }
        pb.close();
        if let Some(q) = pb.finish() { down(pm, &q, foot, foot + side * 0.33, &[(0.0, hex(0xfff3a0, 1.0)), (1.0, hex(0xff9d0a, 1.0))], None); stroke(pm, &q, hex(0xb86400, 0.8), s); }
    } else if falls {
        for (i, dx) in [-0.24f32, 0.0, 0.24].into_iter().enumerate() {
            let (dx, dy, r) = (x + dx * side, foot + side * if i == 1 { 0.23 } else { 0.15 }, side * 0.055);
            if has(&["snow", "hail", "sleet"]) { orb(pm, t, dx, dy, r, 0xd2ecff, s * 0.7, false); continue; }
            let mut pb = PathBuilder::new();
            pb.move_to(dx, dy - r * 1.9); pb.cubic_to(dx + r * 0.3, dy - r, dx + r, dy - r * 0.5, dx + r, dy + r * 0.1); pb.cubic_to(dx + r, dy + r * 1.35, dx - r, dy + r * 1.35, dx - r, dy + r * 0.1); pb.cubic_to(dx - r, dy - r * 0.5, dx - r * 0.3, dy - r, dx, dy - r * 1.9); pb.close();
            if let Some(q) = pb.finish() { down(pm, &q, dy - r * 1.9, dy + r, &[(0.0, white(1.0)), (0.5, hex(0x4fc0ff, 1.0)), (1.0, hex(0x0a6fd0, 1.0))], None); stroke(pm, &q, hex(0x064a96, 0.7), 0.8 * s); }
        }
    }
}

fn weather(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 31, fish: Some((0.52, 0.84, 0.2, 1.0, 2)), ..SCENE });
    let (g, temp, what, city) = match n.weather {
        Some(q) => (crate::desk::weather_icon(q.code, q.day), format!("{}°", q.temp.round()), crate::desk::describe(q.code), q.city.as_str()),
        None => ("cloud", "--°".to_string(), "No weather yet", ""),
    };
    let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
    let side = (ih * 0.78).min(iw * 0.44);
    picture_of(pm, t, g, !t.night, w - m - side * 0.48, m + ih * 0.38, side, s);
    line(p, pm, &temp, m, m + ih * 0.28, iw - side - 4.0 * s, ih * 0.62, s, t, big(0.0));
    line(p, pm, what, m, m + ih * 0.7, iw * 0.82, ih * 0.21, s, t, big(0.0));
    line(p, pm, city, m, m + ih * 0.91, iw * 0.82, ih * 0.16, s, t, small(t, 0.0));
}

// ── the music ──

fn stamp(t: f64) -> String { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) }
/// the cover on glass with its reflection, round gel buttons, the song's line of gel
fn music(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) -> Buttons {
    use crate::faces::{NEXT, PLAY, PREV, SEEK};
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let e = (card(pm, s, n, t, Scene { seed: 47, fish: Some((0.93, 0.6, 0.18, -1.0, 3)), ..SCENE }) - 18.0 * s).max(0.0);
    let z = ((w - 2.0 * e) / 400.0).min((h - 2.0 * e) / 176.0).max(0.05);
    // (all of it in the middle, when the box is another shape)
    let (ox, oy) = (e, (h - 176.0 * z) / 2.0);
    let lw = (w - 2.0 * e) / z;
    let (q, has) = (n.media, !n.media.title.is_empty());
    let (x, right) = (134.0, lw - 20.0);
    let (px, py) = ((x + right) / 2.0, 90.0);
    let btn = [("skip_previous", PREV, px - 52.0, 16.0), (if has && q.playing { "pause" } else { "play_arrow" }, PLAY, px, 23.0), ("skip_next", NEXT, px + 52.0, 16.0)];
    // (the cover by a few of its dots: another song's may come at the same place)
    let art = n.art.map(|a| a.data().iter().step_by(a.data().len() / 97 + 1).fold(a.width(), |k, b| (k ^ *b as u32).wrapping_mul(16_777_619)));
    let key = format!("aeromusic|{t:?}|{}|{}|{}|{}|{:?}|{art:?}|{e}|{}", q.title, q.artist, q.playing, q.len as u64, n.hover, opt_str(n.o, "font", ""));
    crate::wmanga::kept(pm, &key, false, |pm| {
        let side = 98.0;
        let r = if crate::draw::look().square { 0.0 } else { 9.0 };
        let Some(mut pic) = Pixmap::new((side * z).ceil().max(1.0) as u32, (side * z).ceil().max(1.0) as u32) else { return };
        {
            let (pw, l) = (side * z, &mut pic.as_mut());
            match n.art.filter(|_| has) {
                Some(a) => crate::wfaces::cover(l, a, 0.0, 0.0, pw, pw, r * z, 1.0),
                None => { if let Some(q) = rr(0.0, 0.0, pw, pw, r * z) { down(l, &q, 0.0, pw, &if t.dark { [(0.0, hex(mix(t.gel(), 0xffffff, 0.08), 1.0)), (1.0, hex(mix(t.gel(), 0x000000, 0.5), 1.0))] } else { [(0.0, hex(mix(t.gel(), 0xffffff, 0.35), 1.0)), (1.0, hex(mix(t.gel(), 0x00122e, 0.35), 1.0))] }, None); } icon(p, l, "music_note", pw / 2.0, pw / 2.0, pw * 0.5, white(1.0), true); }
            }
            // (light across the glass)
            let mut pb = PathBuilder::new();
            pb.move_to(0.0, 0.0); pb.line_to(pw * 0.86, 0.0); pb.cubic_to(pw * 0.6, pw * 0.3, pw * 0.3, pw * 0.52, 0.0, pw * 0.62); pb.close();
            if t.dark { cap(l, 0.0, 0.0, pw, pw, r * z, z, gloss(t, false)); }
            else if let Some(q) = pb.finish() && let Some(c) = rr(0.0, 0.0, pw, pw, r * z) { let m = mask(l, &c); down(l, &q, 0.0, pw * 0.62, &[(0.0, white(0.5)), (1.0, white(0.08))], m.as_ref()); }
        }
        let (cx, cy) = (ox + 20.0 * z, oy + 16.0 * z);
        if !t.dark && let Some(q) = rr(cx - 3.0 * z, cy - 3.0 * z, (side + 6.0) * z, (side + 6.0) * z, (r + 3.0) * z) { fill(pm, &q, white(0.38)); stroke(pm, &q, white(0.85), z); }
        crate::draw::blit_over(pm, &pic, cx.round() as i32, cy.round() as i32, None);
        if t.dark { frame(pm, cx, cy, side * z, side * z, r * z, z); }
        // (what's under it, upside down and fading)
        let (pw, rows) = (pic.width() as usize, (14.0 * z) as usize);
        if let Some(mut back) = Pixmap::new(pic.width(), rows.max(1) as u32) {
            for y in 0..rows.min(pic.height() as usize) {
                let from = (pic.height() as usize - 1 - y) * pw * 4;
                let k = 0.45 * (1.0 - y as f32 / rows as f32);
                for i in 0..pw * 4 { back.data_mut()[y * pw * 4 + i] = (pic.data()[from + i] as f32 * k) as u8; }
            }
            crate::draw::blit_over(pm, &back, cx.round() as i32, (cy + (side + 4.0) * z).round() as i32, None);
        }
        let name = elide(p, if has { &q.title } else { crate::i18n::tr("Nothing playing") }, 18.0 * z, 3, (right - x) * z);
        say(p, pm, &name, ox + x * z, oy + 27.0 * z, 18.0 * z, white(1.0), 3, z, t);
        let by = elide(p, &q.artist, 13.0 * z, 0, (right - x) * z);
        say(p, pm, &by, ox + x * z, oy + 48.0 * z, 13.0 * z, t.pale(), 0, z, t);
        for (g, id, bx, r) in btn {
            orb(pm, t, ox + bx * z, oy + py * z, r * z, t.gel(), z, n.hover == Some(id));
            icon(p, pm, g, ox + bx * z, oy + (py + 0.8) * z, r * 1.25 * z, hex(t.deep(), 0.5), true);
            icon(p, pm, g, ox + bx * z, oy + py * z, r * 1.25 * z, white(1.0), true);
        }
        let end = if has && q.len > 0.0 { stamp(q.len) } else if has { "--:--".into() } else { "0:00".into() };
        let ew = p.width_k(&end, 11.0 * z, 0);
        say(p, pm, &end, ox + (right - 9.0) * z - ew, oy + 158.0 * z, 11.0 * z, t.pale(), 0, z, t);
    });
    // (what moves: the line, its knob, how far the song's got)
    let frac = if has && q.len > 0.0 { (q.pos / q.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (bx, by, bw) = (ox + 20.0 * z, oy + 137.0 * z, (right - 20.0) * z);
    bar(pm, bx, by, bw, 9.0 * z, frac, if t.dark { t.spark() } else if t.aqua { 0x12b8a6 } else { 0x3fb618 }, z, t);
    if has && q.len > 0.0 { orb(pm, t, bx + (bw * frac).clamp(4.5 * z, bw - 4.5 * z), by + 4.5 * z, 7.5 * z, 0xdff1fb, z, false); }
    say(p, pm, &if has { stamp(q.pos) } else { "0:00".into() }, ox + 29.0 * z, oy + 158.0 * z, 11.0 * z, t.pale(), 0, z, t);
    let mut hits: Buttons = btn.iter().map(|q| { let r = q.3.max(18.0); ((ox + (q.2 - r) * z) / s, (oy + (py - r) * z) / s, 2.0 * r * z / s, 2.0 * r * z / s, q.1) }).collect();
    if has && q.len > 0.0 { hits.push((bx / s, (by - 6.0 * z) / s, bw / s, 21.0 * z / s, SEEK)); }
    hits
}

/// the sound in bars of gel, their reflection under them (the visualiser's own settings, but for its
/// colours and fading)
fn visualizer(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 59, fish: Some((0.94, 0.25, 0.16, -1.0, 5)), ..SCENE });
    let mut v = crate::wfaces::vis_of(p, n.o, s, false);
    (v.fade, v.dynamic) = (false, false);
    let mirrored = !v.mirror && !v.flip;
    let tall = (h - 2.0 * m) * if mirrored { 0.8 } else { 1.0 };
    let bars = crate::wfaces::bars_of(m, m, w - 2.0 * m, tall, n.levels, n.editing, &v, 1.0);
    // (straight onto the pixels: as paths, a gradient through a hundred bars took 10 ms a picture)
    let l: [(f32, u32); 3] = if t.dark { [(0.0, 0xf6f9fb), (0.45, 0xa9b4bd), (1.0, 0x18a7cc)] } else if t.aqua { [(0.0, 0xeafff2), (0.45, 0x5ff0d8), (1.0, 0x0ab4cf)] } else { [(0.0, 0xf4ff9c), (0.45, 0x9bea3c), (1.0, 0x27c6f4)] };
    let tone = |y: f32| { let f = ((y - m) / tall).clamp(0.0, 1.0); if f < l[1].0 { mix(l[0].1, l[1].1, f / l[1].0) } else { mix(l[1].1, l[2].1, (f - l[1].0) / (1.0 - l[1].0)) } };
    for b in &bars {
        gel_bar(pm, b, 1.4 * s, t.deep(), &|y| (tone(y), 1.0));
        let deep = (b.h * 0.24).min(h - m - m - tall);
        if mirrored && deep > 0.5 {
            let y0 = m + tall + 2.0 * s;
            gel_bar(pm, &crate::wfaces::Bar { y: y0, h: deep, r: b.r.min(deep / 2.0), ..*b }, 0.0, 0, &|y| (l[2].1, 0.5 * (1.0 - (y - y0) / (h - m - y0).max(1.0)).clamp(0.0, 1.0)));
        }
    }
}
/// one bar of gel, `tone` its colour and how solid it is at a height, light down its left side, a
/// dark edge `rim` wide round it (0: a reflection, neither)
fn gel_bar(pm: &mut PixmapMut, b: &crate::wfaces::Bar, rim: f32, dark: u32, tone: &dyn Fn(f32) -> (u32, f32)) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = (((b.x - rim).floor() as i32).max(0), ((b.x + b.w + rim).ceil() as i32).min(cw));
    let (y0, y1) = (((b.y - rim).floor() as i32).max(0), ((b.y + b.h + rim).ceil() as i32).min(ch));
    let (hx, hy) = (b.w / 2.0, b.h / 2.0);
    let r = if crate::draw::look().square { 0.0 } else { b.r.min(hx).min(hy) };
    let data = pm.data_mut();
    // (a colour laid over a pixel, both as the screen has them: blue first)
    let over = |q: &mut [u8], v: u32, a: f32| { for (i, k) in [0, 8, 16].into_iter().enumerate() { q[i] = (q[i] as f32 + ((v >> k & 255) as f32 - q[i] as f32) * a) as u8; } q[3] = (q[3] as f32 + (255.0 - q[3] as f32) * a) as u8; };
    for y in y0..y1 {
        let yc = y as f32 + 0.5;
        let (v, a) = tone(yc);
        let lit = if rim > 0.0 && b.w > 2.5 { ((yc - b.y - b.w * 0.2).min(b.y + b.h - b.w * 0.2 - yc) + 0.5).clamp(0.0, 1.0) * 0.6 } else { 0.0 };
        for x in x0..x1 {
            let xc = x as f32 + 0.5;
            let (qx, qy) = ((xc - b.x - hx).abs() - hx + r, (yc - b.y - hy).abs() - hy + r);
            // (straight sides most of the way: only its round ends need the root)
            let d = if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() - r } else { qx.max(qy) - r };
            let q = &mut data[((y * cw + x) * 4) as usize..][..4];
            if rim > 0.0 && d > -0.5 { over(q, dark, 0.45 * (rim * 0.5 + 0.5 - d).clamp(0.0, 1.0)); }
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 { continue; }
            let side = ((xc - b.x - b.w * 0.16).min(b.x + b.w * 0.46 - xc) + 0.5).clamp(0.0, 1.0);
            over(q, mix(v, 0xffffff, lit * side), a * cov);
        }
    }
}

// ── the month ──

fn calendar(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 67, calm: true, ..SCENE });
    let d = crate::wfaces::today();
    let px = (h * 0.075).clamp(11.0 * s, 26.0 * s);
    let top = heading(p, pm, "calendar_month", &format!("{} {}", crate::wfaces::month(d.mon), d.year), m, w - 2.0 * m, px, s, t) + 2.0 * s;
    let e = m * 0.7;
    let (x0, y0, iw, ih) = (e, top, w - 2.0 * e, h - top - e);
    plate(pm, x0, y0, iw, ih, (corner(n.o, w / s, h / s) * s - e).max(if crate::draw::look().square { 0.0 } else { 6.0 * s }), s, t);
    // (the week starts on Monday: where the 1st falls)
    let first = ((d.wday + 7 - ((d.mday as usize - 1) % 7)) % 7 + 6) % 7;
    let days = crate::wfaces::month_days(d.year, d.mon) as usize;
    let rows = 1 + (first + days).div_ceil(7);
    let pad = 6.0 * s;
    let (cw, ch) = ((iw - 2.0 * pad) / 7.0, (ih - 1.4 * pad) / rows as f32);
    let (dx, r) = ((cw.min(ch) * 0.54).max(6.0 * s), cw.min(ch) * 0.47);
    let at = |i: usize, row: usize| (x0 + pad + (i as f32 + 0.5) * cw, y0 + pad * 0.7 + (row as f32 + 0.5) * ch);
    // (longer names, three letters in some languages: small enough to stand apart)
    let heads = crate::cc::day_heads();
    let wide = heads.iter().map(|l| p.width_k(l, dx, 3)).fold(1.0, f32::max);
    let hpx = dx * (cw * 0.84 / wide).min(1.0);
    for (i, l) in heads.iter().enumerate() { let (cx, cy) = at(i, 0); let tw = p.width_k(l, hpx, 3); p.text_k(pm, l, cx - tw / 2.0, cy, hpx, t.soft(), 3); }
    let off = crate::holidays::of_month(d.year, d.mon as u32 + 1);
    for day in 1..=days {
        let i = first + day - 1;
        let (cx, cy) = at(i % 7, 1 + i / 7);
        let (now, free) = (day == d.mday as usize, off >> day & 1 == 1);
        if now { orb(pm, t, cx, cy, r, t.spark(), s, false); }
        else if free && let Some(q) = PathBuilder::from_circle(cx, cy, r) { fill(pm, &q, hex(t.spark(), 0.16)); stroke(pm, &q, hex(t.spark(), 0.8), 1.2 * s); }
        let (txt, k) = (day.to_string(), if now || free { 3 } else { 0 });
        let tw = p.width_k(&txt, dx, k);
        p.text_k(pm, &txt, cx - tw / 2.0, cy, dx, if now { white(1.0) } else if i % 7 >= 5 && !free { t.soft() } else { t.ink() }, k);
    }
}

// ── the computer ──

/// three glass balls: the more is used, the higher the liquid
fn usage(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let y = &n.sys;
    let r = (h * 0.41).min(w / 6.0 * 0.88);
    let gb = y.mem_used as f64 / 1073741824.0;
    let all = [("CPU", y.cpu, format!("{}%", (y.cpu * 100.0).round())), ("Memory", y.mem, format!("{gb:.1}G")), ("Temp", (y.temp / 100.0).min(1.0), crate::stats::temp_text(y.temp, "°"))];
    let at = |i: usize| (w * (0.5 + (i as f32 - 1.0) * 0.31), h / 2.0);
    // (only the liquid is drawn for each picture of its way: what's behind it and over it is kept)
    card_and(pm, s, n, t, Scene { seed: 71, ..SCENE }, "balls", |pm, _| for i in 0..3 { let (cx, cy) = at(i); ball_back(pm, cx, cy, r, s, t); });
    for (i, q) in all.iter().enumerate() {
        let ((cx, cy), l) = (at(i), flow("usage", i, q.1));
        ball_liquid(pm, cx, cy, r, l, t.level(l.v));
        if t.dark { ball_cap(pm, cx, cy, r, l.v, t); }
    }
    let key = format!("aerouse|{t:?}|{}|{}|{}|{}", all[0].2, all[1].2, all[2].2, crate::faces::opt_str(n.o, "font", ""));
    crate::wmanga::kept(pm, &key, false, |pm| for (i, (name, _, val)) in all.iter().enumerate() {
        let (cx, cy) = at(i);
        ball_glass(pm, cx, cy, r, s, t);
        line(p, pm, val, cx - r * 0.78, cy - r * 0.1, r * 1.56, r * 0.62, s, t, big(0.5));
        line(p, pm, name, cx - r * 0.66, cy + r * 0.42, r * 1.32, r * 0.4, s, t, small(t, 0.5));
    });
}

/// one reading: its name, the number big, a bar of gel (a battery's has its knob)
fn metric(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air, kind: &str) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 83 + kind.len() as u32, fish: Some((0.82, 0.36, 0.2, -1.0, kind.bytes().map(usize::from).sum::<usize>())), ..SCENE });
    let b = (kind == "battery").then(crate::wfaces::battery);
    let there = b.as_ref().is_none_or(|b| b.present);
    let (g, name, v) = match (kind, &b) {
        ("battery", Some(b)) => (if b.charging { "bolt" } else { "battery_full" }, if !b.present { "No battery" } else if b.full { "Fully charged" } else if b.charging { "Charging" } else { "Battery" }, b.level),
        ("ram", _) => ("memory_alt", "Memory", n.sys.mem),
        ("temp", _) => ("device_thermostat", "Temperature", (n.sys.temp / 100.0).min(1.0)),
        ("disk", _) => { let (used, all) = crate::wfaces::disk(); ("hard_drive", "Disk", if all > 0 { used as f32 / all as f32 } else { 0.0 }) }
        _ => ("developer_board", "CPU", n.sys.cpu),
    };
    let number = if !there { "--".into() } else if kind == "temp" { crate::stats::temp_text(n.sys.temp, "°") } else { format!("{}%", (v * 100.0).round()) };
    let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
    let px = (ih * 0.16).clamp(8.0 * s, 24.0 * s);
    let gh = (ih * 0.19).clamp(7.0 * s, 32.0 * s);
    // (its words stand still while the bar flows)
    crate::wmanga::kept(pm, &format!("aerometric|{t:?}|{g}|{name}|{number}|{m}|{}", opt_str(n.o, "font", "")), false, |pm| {
        let top = heading(p, pm, g, name, m, iw, px, s, t);
        line(p, pm, &number, m, (top + h - m - gh) / 2.0, iw, (h - m - gh - top) * 1.1, s, t, big(0.5));
    });
    // (a battery worries when it's low, the rest when they're high)
    let shown = flow(kind, 0, if there { v } else { 0.0 }).v;
    let col = t.level(if kind == "battery" && there { 1.0 - shown } else { shown });
    let knob = if b.is_some() { gh * 0.32 } else { 0.0 };
    bar(pm, m, h - m - gh, iw - knob, gh, shown, col, s, t);
    if knob > 0.0 && let Some(q) = rr(w - m - knob + s, h - m - gh * 0.72, knob - s, gh * 0.44, knob * 0.4) { fill(pm, &q, white(0.8)); }
}

/// the year in little tiles of gel: the more was done on a day, the brighter
fn github(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air, seen: &crate::github::Seen) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 97, calm: true, ..SCENE });
    let (iw, ih) = (w - 2.0 * m, h - 2.0 * m);
    let shown = if seen.loaded { seen.total.to_string() } else if seen.failed && !seen.user.is_empty() { "--".into() } else { "…".into() };
    let head = ih * 0.3;
    let (_, x) = line(p, pm, &shown, m, m + head * 0.42, iw * 0.4, head * 1.1, s, t, big(0.0));
    let x = x + 10.0 * s;
    line(p, pm, if seen.user.is_empty() { "Set a GitHub username" } else { &seen.user }, x, m + head * 0.24, w - m - x, head * 0.46, s, t, big(0.0));
    line(p, pm, "contributions in the last year", x, m + head * 0.68, w - m - x, head * 0.4, s, t, small(t, 0.0));
    let (top, tall) = (m + head + 6.0 * s, ih - head - 6.0 * s);
    let step = tall / 7.0;
    let cell = step * 0.84;
    let cols = crate::github::weeks(&seen.days);
    let fit = (((iw + step - cell) / step).floor() as usize).max(1);
    let cols = &cols[cols.len().saturating_sub(fit)..];
    let mut tiles: [PathBuilder; 5] = Default::default();
    let mut lit = PathBuilder::new();
    let r = if crate::draw::look().square { 0.0 } else { cell * 0.24 };
    let x0 = m + (iw - (cols.len() as f32 * step - (step - cell))).max(0.0) / 2.0;
    for (i, col) in cols.iter().enumerate() {
        for (j, d) in col.iter().enumerate() {
            let Some(d) = d else { continue };
            let (x, y, l) = (x0 + i as f32 * step, top + j as f32 * step, d.level.min(4) as usize);
            push_rr(&mut tiles[l], x, y, cell, cell, r);
            if l > 0 { push_rr(&mut lit, x + cell * 0.12, y + cell * 0.08, cell * 0.76, cell * 0.36, r * 0.8); }
        }
    }
    let shades = if t.dark { [0, 0x24505f, 0x1a7f9b, 0x2bb7dc, 0xb4efff] } else if t.aqua { [0, 0x0f8fa6, 0x17bfc0, 0x5fe6cf, 0xd4fff0] } else { [0, 0x2f9a1c, 0x62c728, 0xa4e83c, 0xf0ff8c] };
    for (l, pb) in tiles.into_iter().enumerate() {
        let Some(q) = pb.finish() else { continue };
        if l == 0 { fill(pm, &q, hex(t.deep(), 0.3)); stroke(pm, &q, white(0.22), 0.7 * s); } else { fill(pm, &q, hex(shades[l], 1.0)); stroke(pm, &q, hex(t.deep(), 0.45), 0.7 * s); }
    }
    if let Some(q) = lit.finish() { fill(pm, &q, white(if t.dark { gloss(t, true).0 * 0.7 } else { 0.45 })); }
}

// ── words ──

fn notes(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 101, calm: true, ..SCENE });
    let top = heading(p, pm, "edit", "Notes", m, w - 2.0 * m, 15.0 * s, s, t) + 2.0 * s;
    let e = m * 0.7;
    plate(pm, e, top, w - 2.0 * e, h - top - e, (corner(n.o, w / s, h / s) * s - e).max(if crate::draw::look().square { 0.0 } else { 6.0 * s }), s, t);
    crate::wfaces::notes_board(p, pm, e + 10.0 * s, top + 8.0 * s, w - 2.0 * e - 20.0 * s, h - top - e - 14.0 * s, 13.0 * s, s, t.ink(), t.soft());
}

/// your words, over as many lines as makes them biggest
fn words(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 103, fish: Some((0.9, 0.78, 0.24, -1.0, 0)), ..SCENE });
    // (measured as drawn: your own words, not their translation's width)
    crate::i18n::as_it_is(|| {
        let own = match opt_str(n.o, "textContent", "") { "" => crate::i18n::tr("Write something here!"), t => t };
        let (iw, ih) = (w - 2.4 * m, h - 1.8 * m);
        let mut px = ih.min(140.0 * s);
        let (lines, tall) = loop {
            let l: Vec<String> = own.lines().flat_map(|l| crate::faces::wrap_pub(p, l, px, iw, 3)).collect();
            let tall = lh(p, px, 3);
            if px <= 9.0 * s || (l.len() as f32 * tall <= ih && l.iter().all(|x| p.width_k(x, px, 3) <= iw)) { break (l, tall); }
            px *= 0.92;
        };
        let lines = &lines[..lines.len().min(((ih / tall) as usize).max(1))];
        for (i, l) in lines.iter().enumerate() {
            let l = elide(p, l, px, 3, iw);
            let tw = p.width_k(&l, px, 3);
            say(p, pm, &l, (w - tw) / 2.0, h / 2.0 + (i as f32 + 0.5 - lines.len() as f32 / 2.0) * tall, px, white(1.0), 3, s, t);
        }
    });
}

/// the sun (the moon in dark mode), and good morning
fn greeting(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let hr = n.hms.0;
    let m = card(pm, s, n, t, Scene { seed: 107, fish: Some((0.9, 0.15, 0.2, -1.0, 1)), ..SCENE });
    let side = (h - 2.0 * m).min(w * 0.24);
    if !t.night { sun(pm, t, m + side * 0.5, h * 0.48, side * 0.3, s) } else { moon(pm, m + side * 0.5, h * 0.48, side * 0.32, s) }
    let part = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
    let (x, room) = (m + side + m * 0.6, w - side - 2.6 * m);
    line(p, pm, &format!("{}, {}!", crate::i18n::tr(part), n.user), x, h * 0.4, room, h * 0.4, s, t, big(0.0));
    let what = match n.notes { 0 => crate::i18n::tr("Nothing new for you").to_string(), 1 => crate::i18n::tr("1 notification waiting").to_string(), k => crate::i18n::trf("{} notifications waiting", &[&k]) };
    line(p, pm, &what, x, h * 0.68, room, h * 0.19, s, t, small(t, 0.0));
}

fn notifications(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 109, calm: true, ..SCENE });
    let px = 15.0 * s;
    let top = heading(p, pm, "notifications", "Notifications", m, w - 2.0 * m - 30.0 * s, px, s, t) + 2.0 * s;
    let e = m * 0.7;
    let (iw, ih) = (w - 2.0 * e, h - top - e);
    plate(pm, e, top, iw, ih, (corner(n.o, w / s, h / s) * s - e).max(if crate::draw::look().square { 0.0 } else { 6.0 * s }), s, t);
    if n.feed.is_empty() { line(p, pm, "All quiet…", e, top + ih / 2.0, iw, 24.0 * s, s, t, dark(0, t.soft(), 0.5)); return; }
    let r = 11.0 * s;
    orb(pm, t, w - m - r, m + px * 0.55, r, 0xe2382c, s, false);
    line(p, pm, &n.feed.len().min(99).to_string(), w - m - r * 1.7, m + px * 0.55, r * 1.4, r * 1.3, s, t, dark(3, white(1.0), 0.5));
    let (l1, l2) = (lh(p, 10.5 * s, 0), lh(p, 13.0 * s, 3));
    let row = l1 + l2 + 7.0 * s;
    let fit = (((ih - 6.0 * s) / row).floor() as usize).max(1);
    let (x, room) = (e + 10.0 * s, iw - 20.0 * s);
    for (i, note) in n.feed.iter().take(fit).enumerate() {
        let y = top + 4.0 * s + i as f32 * row;
        if i > 0 { crate::draw::divider(pm, x, y - s, room, s, alpha(t.soft(), 0.35)); }
        let app = elide(p, &if note.app.is_empty() { "Notification".to_string() } else { crate::i18n::theirs(&note.app) }, 10.5 * s, 0, room);
        p.text_k(pm, &app, x, y + l1 / 2.0 + s, 10.5 * s, t.soft(), 0);
        let what = elide(p, &crate::i18n::theirs(&note.summary), 13.0 * s, 3, room);
        p.text_k(pm, &what, x, y + l1 + l2 / 2.0 + s, 13.0 * s, t.ink(), 3);
    }
}

/// today at the screen: how long, against the goal, and the busiest apps
fn wellbeing(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air, d: &crate::faces::Well) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let m = card(pm, s, n, t, Scene { seed: 113, calm: true, ..SCENE });
    let px = (h * 0.07).clamp(10.0 * s, 22.0 * s);
    let top = heading(p, pm, "self_improvement", "Screen time", m, w - 2.0 * m, px, s, t);
    let (iw, ih) = (w - 2.0 * m, h - m - top);
    let share = d.total as f32 / if d.goal > 0 { d.goal } else { 8 * 3600 } as f32;
    line(p, pm, &crate::faces::fmt_short(d.total), m, top + ih * 0.16, iw, ih * 0.36, s, t, big(0.0));
    let gh = (ih * 0.1).clamp(7.0 * s, 22.0 * s);
    bar(pm, m, top + ih * 0.36, iw, gh, share, t.level(if share >= 1.0 { 1.0 } else if share >= 0.8 { 0.7 } else { 0.0 }), s, t);
    let y0 = top + ih * 0.36 + gh + 7.0 * s;
    let e = m * 0.7;
    let tall = h - e - y0;
    let row = ((tall - 6.0 * s) / 3.0).min(34.0 * s);
    if row < 11.0 * s { return; }
    plate(pm, e, y0, w - 2.0 * e, tall, (corner(n.o, w / s, h / s) * s - e).max(if crate::draw::look().square { 0.0 } else { 6.0 * s }), s, t);
    let (x, room) = (e + 9.0 * s, w - 2.0 * e - 18.0 * s);
    let from = y0 + (tall - 3.0 * row) / 2.0;
    for (i, (name, _, secs)) in d.top.iter().take(3).enumerate() {
        let (mid, tall) = (from + (i as f32 + 0.5) * row, (row * 0.85).min(20.0 * s));
        let (end, _) = line(p, pm, &crate::faces::fmt_short(*secs), x + room * 0.65, mid, room * 0.35, tall, s, t, dark(3, t.ink(), 1.0));
        line(p, pm, name, x, mid, end - x - 8.0 * s, tall, s, t, dark(0, t.soft(), 0.0));
    }
}

// ── you, a photo, your finger ──

/// your picture under glass, gel buttons (held a second, a power button fills up and goes)
fn user(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) -> Buttons {
    use crate::faces::{LOCK, OFF, REBOOT, SETTINGS, SLEEP};
    let (fw, fh) = (pm.width() as f32, pm.height() as f32);
    let e = (card(pm, s, n, t, Scene { seed: 127, ..SCENE }) - 14.0 * s).max(0.0);
    let k = ((fw - 2.0 * e) / 290.0).min((fh - 2.0 * e) / 150.0);
    let (iw, ih) = ((fw - 2.0 * e) / k, (fh - 2.0 * e) / k);
    let row = ih - 50.0;
    let mid = (12.0 + row) / 2.0;
    let square = crate::draw::look().square;
    let r = if square { 0.0 } else { 13.0 * k };
    let (x, right) = (100.0, iw - 16.0);
    let one = (right - 16.0 - 16.0) / 3.0;
    let mut b = vec![(x, mid - 33.0, right - x, 30.0, "person", n.user, SETTINGS, if t.dark { t.gel() } else { 0xc9e6f8 }), (x, mid + 3.0, right - x, 30.0, "lock", "Lock", LOCK, if t.dark { t.gel() } else { 0xc9e6f8 })];
    for (i, (g, id, col)) in [("bedtime", SLEEP, t.gel()), ("restart_alt", REBOOT, if t.aqua { 0x12b88a } else { 0x3fb618 }), ("power_settings_new", OFF, 0xe2382c)].into_iter().enumerate() { b.push((16.0 + i as f32 * (one + 8.0), row, one, 34.0, g, "", id, col)); }
    let held = n.hold.map(|q| q.0);
    // (the picture by a few of its dots, as a song's cover)
    let face = n.avatar.map(|a| a.data().iter().step_by(a.data().len() / 97 + 1).fold(a.width(), |k, b| (k ^ *b as u32).wrapping_mul(16_777_619)));
    let key = format!("aerouser|{t:?}|{}|{:?}|{held:?}|{face:?}|{e}|{}", n.user, n.hover, opt_str(n.o, "font", ""));
    let button = |p: &mut Painter, pm: &mut PixmapMut, q: &(f32, f32, f32, f32, &str, &str, u8, u32), level: f32, flash: f32| {
        let (bx, by, bw, bh, g, name, id, col) = *q;
        let (x, y, w, h) = (e + bx * k, e + by * k, bw * k, bh * k);
        gel(pm, t, x, y, w, h, r, col, k, n.hover == Some(id));
        if name.is_empty() {
            // (held: it lights up from the left)
            if level > 0.001 {
                let (ox, oy) = ((x - 3.0 * k).floor(), (y - 3.0 * k).floor());
                if let Some(mut l) = Pixmap::new((w + 6.0 * k).ceil() as u32 + 2, (h + 6.0 * k).ceil() as u32 + 2) {
                    gel(&mut l.as_mut(), t, x - ox, y - oy, w, h, r, 0xffc21a, k, true);
                    crate::draw::blit_over(pm, &l, ox as i32, oy as i32, Some((x.round() as i32, y.round() as i32, (x + (w * level).max(1.0)).round() as i32, (y + h).round() as i32)));
                }
            }
            icon(p, pm, g, x + w / 2.0, y + h / 2.0 + k, 19.0 * k, hex(t.deep(), 0.5), true);
            icon(p, pm, g, x + w / 2.0, y + h / 2.0, 19.0 * k, white(1.0), true);
        } else {
            let ink = if t.dark { t.ink() } else { hex(if t.aqua { 0x023344 } else { 0x05294a }, 1.0) };
            icon(p, pm, g, x + 18.0 * k, y + h / 2.0, 17.0 * k, ink, true);
            let name = elide(p, name, 13.0 * k, 3, w - 42.0 * k);
            p.text_k(pm, &name, x + 33.0 * k, y + h / 2.0, 13.0 * k, ink, 3);
        }
        if flash > 0.0 && let Some(q) = rr(x, y, w, h, r) { fill(pm, &q, white(0.8 * flash)); }
    };
    // (all but a held button stands still while that fills up)
    crate::wmanga::kept(pm, &key, false, |pm| {
        // (the picture in its frame of glass)
        let (ax, ay, side) = (e + 18.0 * k, e + (mid - 33.0) * k, 66.0 * k);
        let ar = if square { 0.0 } else { 11.0 * k };
        if !t.dark && let Some(q) = rr(ax - 4.0 * k, ay - 4.0 * k, side + 8.0 * k, side + 8.0 * k, ar + 4.0 * k) { down(pm, &q, ay, ay + side, &[(0.0, white(0.75)), (1.0, white(0.35))], None); stroke(pm, &q, white(0.9), k); }
        match n.avatar {
            Some(a) => crate::wfaces::cover(pm, a, ax, ay, side, side, ar, 1.0),
            None => { gel(pm, t, ax, ay, side, side, ar, t.gel(), k, false); icon(p, pm, "person", ax + side / 2.0, ay + side / 2.0, side * 0.68, white(1.0), true); }
        }
        if t.dark { if n.avatar.is_some() { cap(pm, ax, ay, side, side, ar, k, gloss(t, false)); } frame(pm, ax, ay, side, side, ar, k); }
        else if n.avatar.is_some() && let Some(q) = rr(ax + k, ay + k, side - 2.0 * k, side * 0.42, ar) { down(pm, &q, ay, ay + side * 0.42, &[(0.0, white(0.5)), (1.0, white(0.06))], None); }
        for q in b.iter().filter(|q| Some(q.6) != held) { button(p, pm, q, 0.0, 0.0); }
    });
    if let Some((id, level, flash)) = n.hold && let Some(q) = b.iter().find(|q| q.6 == id) { button(p, pm, q, level, flash); }
    let hits: Buttons = b.iter().map(|q| ((e + q.0 * k) / s, (e + q.1 * k) / s, q.2 * k / s, q.3 * k / s, q.6)).collect();
    hits
}

/// a photo under glass
fn picture(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    card(pm, s, n, t, Scene { seed: 131, calm: true, ..SCENE });
    let m = (w.min(h) * 0.05).clamp(5.0 * s, 12.0 * s).round();
    let (iw, ih) = ((w - 2.0 * m).round(), (h - 2.0 * m).round());
    let r = (corner(n.o, w / s, h / s) * s - m).max(0.0);
    let own = opt_str(n.o, "imagePath", "");
    let path = if own.is_empty() { crate::settings::get("widgets.imagePath").as_str().unwrap_or("").to_string() } else { own.to_string() };
    match crate::wfaces::pic_for(path.trim_start_matches("file://"), true, 1, iw, ih) {
        Some(pic) => crate::wfaces::cover(pm, &pic, m, m, iw, ih, r, 1.0),
        None => sign(p, pm, "image", w / 2.0, h / 2.0, iw.min(ih) * 0.4, s, t),
    }
    let Some(edge) = rr(m, m, iw, ih, r) else { return };
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.0); pb.line_to(w * 0.82, 0.0); pb.cubic_to(w * 0.6, h * 0.28, w * 0.3, h * 0.44, 0.0, h * 0.52); pb.close();
    if t.dark { cap(pm, m, m, iw, ih, r, s, gloss(t, false)); return frame(pm, m, m, iw, ih, r, s); }
    if let Some(q) = pb.finish() { let k = mask(pm, &edge); down(pm, &q, 0.0, h * 0.52, &[(0.0, white(0.36)), (1.0, white(0.05))], k.as_ref()); }
    stroke(pm, &edge, white(0.85), 1.3 * s);
}

/// the fingerprint reader's finger in a ball of gel: a light goes over it while it waits, green and
/// a tick for the right one, red and a shake for a wrong one
fn fingerprint(p: &mut Painter, pm: &mut PixmapMut, s: f32, n: &Now, t: Air) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (ok, shake, breath, wrong) = crate::wfaces::fp_moves(n);
    let there = n.fp.there || n.fp.st != 0 || n.editing;
    let m = card(pm, s, n, t, Scene { seed: 137, ..SCENE });
    let foot = (h * 0.17).min(30.0 * s);
    let r = (w - 2.0 * m).min(h - 2.0 * m - foot) / 2.0;
    let (cx, cy) = (w / 2.0 + shake * m * 0.6, m + (h - 2.0 * m - foot) / 2.0);
    crate::wmanga::kept(pm, &format!("aerofinger|{t:?}|{ok}|{shake}|{wrong}|{there}|{m}"), false, |pm| {
        orb(pm, t, cx, cy, r * 0.96, if ok > 0.0 { 0x3fb618 } else if wrong { 0xe2382c } else if there { t.gel() } else { 0x7f97a8 }, s, false);
        let g = if ok > 0.0 { ("check", r * 1.2 * ok.min(1.1)) } else { ("fingerprint", r * 1.35) };
        icon(p, pm, g.0, cx, cy + 1.2 * s, g.1, hex(t.deep(), 0.5), ok > 0.0);
        icon(p, pm, g.0, cx, cy, g.1, white(1.0), ok > 0.0);
    });
    if n.fp.st == 1 {
        let y = cy + (breath - 0.5) * r * 1.4;
        let half = (r * r * 0.9 - (y - cy).powi(2)).max(1.0).sqrt();
        for (e, a) in [(5.0f32, 0.22f32), (2.6, 0.4), (1.0, 1.0)] { if let Some(q) = rr(cx - half, y - e * s, 2.0 * half, 2.0 * e * s, e * s) { fill(pm, &q, white(a)); } }
    }
    let say = if ok > 0.0 { "Welcome!" } else if wrong { "Not you!" } else if there { "Scan finger" } else { "No reader" };
    line(p, pm, say, m, h - m - foot * 0.38, w - 2.0 * m, foot * 0.85, s, t, big(0.5));
}

#[cfg(test)]
mod test {
    use crate::faces::Buttons;
    use tiny_skia::Pixmap;
    thread_local! { /// day or night, whatever the shell's own mode
        pub static NIGHT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) }; }
    /// every kind with these looks, and the size it's shown at here
    const ALL: [(&str, u32, u32); 21] = [("clock", 330, 160), ("date", 310, 125), ("weather", 290, 150), ("media", 400, 176), ("visualizer", 600, 150), ("calendar", 270, 250), ("usage", 310, 100),
        ("cpu", 180, 130), ("ram", 180, 130), ("temp", 180, 130), ("disk", 180, 130), ("battery", 180, 130), ("github", 560, 180), ("notes", 260, 280), ("text", 320, 130), ("image", 300, 200),
        ("user", 290, 150), ("greeting", 400, 130), ("notifications", 360, 190), ("wellbeing", 300, 230), ("fingerprint", 180, 200)];

    /// one drawn with made-up things to show (but for the disk, the battery and the notes: this computer's)
    #[allow(clippy::too_many_arguments)]
    fn show(p: &mut crate::draw::Painter, face: &str, kind: &str, w: u32, h: u32, s: u32, o: &serde_json::Value, hold: Option<(u8, f32, f32)>, st: u8, code: u32) -> (Pixmap, Buttons) {
        let media = crate::widgets::Media { title: "A Song With a Name".into(), artist: "Some Artist".into(), playing: true, pos: 1285.0, len: 2219.0, ..Default::default() };
        let weather = crate::desk::Weather { temp: 7.0, code, day: true, feels: 5.0, city: "Somewhere".into(), hours: vec![], rain: vec![], days: vec![], humid: None, wind: None, uv: None };
        let feed: Vec<crate::notify::Note> = [("Discord", "New message in #general"), ("Steam", "A download has finished"), ("", "A very long notification that can't possibly fit on one line of this widget")].iter().enumerate()
            .map(|(i, x)| crate::notify::Note { id: i as u32, app: x.0.into(), summary: x.1.into(), body: String::new(), actions: vec![], critical: false, quiet: false, icon: String::new(), expires: None, at: std::time::SystemTime::now(), paused: None, desktop: String::new(), born: std::time::Instant::now() }).collect();
        let levels: Vec<f32> = (0..36).map(|i| ((i as f32 * 0.7).sin() * 0.4 + 0.5) * (1.0 - i as f32 / 60.0)).collect();
        let spec = crate::widgets::from_items(&serde_json::json!([{"type": kind, "face": face, "x": 0, "y": 0, "w": w, "h": h, "opts": o}]), kind == "fingerprint").remove(0);
        assert_eq!((spec.face.as_str(), spec.w, spec.h), (face, w, h), "{kind}: not at the size asked for");
        let sys = crate::widgets::Sys { cpu: 0.35, mem: 0.91, temp: 68.0, mem_used: 6 << 30, mem_total: 31 << 30, ..Default::default() };
        let ctx = crate::widgets::Ctx { sys, weather: Some(&weather), feed: &feed, editing: false, frost: false, media: &media, art: None,
            hover: hold.map(|_| crate::faces::LOCK), notes: feed.len(), volume: 0.5, avatar: None, lyrics: None, levels: &levels, hold, fp: crate::widgets::Fp { st, t: 0.9, there: true } };
        let mut pm = Pixmap::new(w * s, h * s).unwrap();
        let hits = match kind {
            // (these two read files of this computer's: given a year and a day of their own)
            "github" | "wellbeing" => {
                let now = crate::faces::Now { hms: (12, 0, 0), user: "You", notes: 0, media: &media, art: None, hover: None, avatar: None, volume: 0.5, levels: &[], hold: None, fp: Default::default(), o, frost: false, sys: ctx.sys, weather: None, feed: &[], editing: false };
                let t = super::Air::of(face);
                if kind == "github" {
                    let days = (0..364u64).map(|i| crate::github::Day { date: format!("{}-{:02}-{:02}", 2026, i / 31 + 1, i % 28 + 1), count: i % 7, level: ((i * i / 5 + i) % 5) as u8 }).collect();
                    super::github(p, &mut pm.as_mut(), s as f32, &now, t, &crate::github::Seen { days, total: 1204, failed: false, user: "someone".into(), loaded: true });
                } else {
                    let top = [("Firefox", 7300), ("A terminal", 4100), ("Some game with a long name", 2000)].iter().map(|a| (a.0.to_string(), String::new(), a.1)).collect();
                    super::wellbeing(p, &mut pm.as_mut(), s as f32, &now, t, &crate::faces::Well { total: 15300, yesterday: 0, top, week: vec![], goal: 0 });
                }
                Buttons::new()
            }
            _ => crate::widgets::paint_as(p, pm.data_mut(), w * s, h * s, s as f32, &spec, &ctx, "You"),
        };
        for b in &hits { assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= w as f32 + 0.01 && b.1 + b.3 <= h as f32 + 0.01, "{kind} {b:?}"); }
        (pm, hits)
    }
    /// (AERO_PNG=dir: the pictures kept there, their colours turned from the screen's order)
    fn keep(pm: &Pixmap, name: &str) {
        let Ok(d) = std::env::var("AERO_PNG") else { return };
        let mut pm = pm.clone();
        for q in pm.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
        pm.save_png(format!("{d}/{name}.png")).unwrap();
    }

    fn every(face: &str) {
        let mut p = crate::draw::Painter::new();
        let none = serde_json::json!({});
        for night in [false, true] {
            NIGHT.with(|n| n.set(Some(night)));
            for (kind, w, h) in ALL {
                for (what, w, h, s) in [("usual", w, h, 1), ("sharp", w, h, 2), ("small", 1, 1, 1), ("big", 9999, 9999, 1)] {
                    // (at night only the pictures worth looking at)
                    if night && what != "sharp" { continue; }
                    // (as small or big as the look's own limits let it)
                    let (w, h) = if matches!(what, "small" | "big") { let (w, h) = crate::wspec::size(&serde_json::json!({"type": kind, "face": face, "w": w, "h": h})); (w as u32, h as u32) } else { (w, h) };
                    // (the biggest visualiser is a screen wide: its height's enough)
                    let (pm, hits) = show(&mut p, face, kind, w, h, s, &none, None, 0, 2);
                    assert!(pm.data().chunks_exact(4).filter(|q| q[3] > 200).count() > pm.data().len() / 8, "{kind} {what}: a card");
                    assert_eq!(hits.len(), match kind { "media" => 4, "user" => 5, _ => 0 });
                    keep(&pm, &format!("{face}-{}{what}-{kind}", if night { "night-" } else { "" }));
                }
            }
        }
    }
    /// every look at its usual size, on a screen twice as sharp, as small and as big as it goes: a card
    /// drawn, its buttons inside it
    #[test]
    fn every_frutiger_look_draws_inside_its_box() { every("aero"); }
    #[test]
    fn every_aqua_look_draws_inside_its_box() { every("aqua"); }
    #[test]
    fn every_dark_look_draws_inside_its_box() { every("darkaero"); }

    /// a power button held, the reader's states, each weather
    #[test]
    fn every_state_draws() {
        let mut p = crate::draw::Painter::new();
        let none = serde_json::json!({});
        NIGHT.with(|n| n.set(Some(false)));
        for face in ["aero", "aqua", "darkaero"] {
            keep(&show(&mut p, face, "user", 290, 150, 2, &none, Some((crate::faces::OFF, 0.6, 0.0)), 0, 2).0, &format!("{face}-state-held"));
            let l: Vec<Pixmap> = (1..=3).map(|st| show(&mut p, face, "fingerprint", 180, 200, 2, &none, None, st, 2).0).collect();
            assert!(l[0].data() != l[1].data() && l[1].data() != l[2].data());
            for (i, q) in l.iter().enumerate() { keep(q, &format!("{face}-state-finger{}", i + 1)); }
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for code in [0, 2, 3, 45, 61, 73, 95] { let q = show(&mut p, face, "weather", 290, 150, 2, &none, None, 0, code).0; keep(&q, &format!("{face}-weather-{code}")); assert!(!seen.contains(&q.data().to_vec()), "{code} looks like another"); seen.push(q.data().to_vec()); }
        }
    }

    /// Rounding, Background opacity, Opacity and the scenery do what they say on every card
    #[test]
    fn settings_show() {
        let mut p = crate::draw::Painter::new();
        NIGHT.with(|n| n.set(Some(false)));
        let at = |pm: &Pixmap, x: u32, y: u32| pm.data()[((y * pm.width() + x) * 4 + 3) as usize];
        for face in ["aero", "aqua", "darkaero"] { for (k, w, h) in ALL {
            let mut run = |o: serde_json::Value| show(&mut p, face, k, w, h, 1, &o, None, 0, 2).0;
            assert!(at(&run(serde_json::json!({"radius": 0.0})), 1, 1) > 200, "{k}: square");
            let round = run(serde_json::json!({"radius": 40.0}));
            assert!(at(&round, 1, 1) == 0 && at(&round, w / 2, 3) > 200, "{k}: its corner cut");
            keep(&round, &format!("{face}-round-{k}"));
            let thin = at(&run(serde_json::json!({"radius": 0.0, "bgOpacity": 0.5})), 4, h - 5);
            assert!((90..=175).contains(&thin), "{k}: half there: {thin}");
            assert_eq!(at(&run(serde_json::json!({"radius": 0.0, "bgOpacity": 0.0})), 4, h - 5), 0, "{k}: gone");
            if !matches!(k, "github" | "wellbeing") { assert!(run(serde_json::json!({"opacity": 0.5})).data().chunks_exact(4).all(|q| q[3] <= 128), "{k}: opacity"); }
        }
            let mut run = |o: serde_json::Value| show(&mut p, face, "text", 320, 130, 1, &o, None, 0, 2).0;
            let (with, bare) = (run(serde_json::json!({})), run(serde_json::json!({"scenery": false})));
            assert_ne!(with.data(), bare.data());
            keep(&bare, &format!("{face}-bare"));
        }
    }

    /// Dark Aero follows the mode: real black in dark, charcoal in light (its words light in both)
    #[test]
    fn dark_aero_is_black_at_night_only() {
        let mut p = crate::draw::Painter::new();
        for (k, w, h) in ALL { if matches!(k, "image" | "visualizer") { continue; }
            let mut lit = |night| {
                NIGHT.with(|n| n.set(Some(night)));
                let pm = show(&mut p, "darkaero", k, w, h, 1, &serde_json::json!({"scenery": false}), None, 0, 2).0;
                let all = pm.data().chunks_exact(4).filter(|q| q[3] == 255).count();
                pm.data().chunks_exact(4).filter(|q| q[3] == 255 && q[0].max(q[1]).max(q[2]) <= 1).count() as f32 / all as f32
            };
            let (black, charcoal) = (lit(true), lit(false));
            assert!(black > 0.25 && black > 3.0 * charcoal, "{k}: {black} of it black, {charcoal} by day");
        }
    }

    /// as a second passes, nothing of the next one is there before its digits are: glow and digits fade as one
    #[test]
    fn the_glow_goes_with_the_digits() {
        if !crate::draw::animations_on() { return; }
        let mut p = crate::draw::Painter::new();
        let t = super::Air { aqua: false, night: false, dark: false };
        let mut draw = |id: u64, w: &str| {
            let mut pm = Pixmap::new(120, 80).unwrap();
            pm.fill(tiny_skia::Color::WHITE);
            crate::digitfade::scoped(Some(id), || super::digits(&mut p, &mut pm.as_mut(), 1, w, 20.0, 40.0, 50.0, 1.0, t));
            pm
        };
        let far = |a: &Pixmap, b: &Pixmap| a.data().iter().zip(b.data()).map(|q| q.0.abs_diff(*q.1) as u64).sum::<u64>();
        let (id, other) = (crate::digitfade::widget(901), crate::digitfade::widget(902));
        let (was, next) = (draw(id, "43"), draw(other, "44"));
        // (the moment it changes: still the old one, but for the little of the fade that drawing takes)
        let turning = draw(id, "44");
        assert!(far(&turning, &was) * 2 < far(&turning, &next), "{} from the old, {} from the new", far(&turning, &was), far(&turning, &next));
        std::thread::sleep(std::time::Duration::from_secs_f32(crate::digitfade::dur() + 0.05));
        assert_eq!(far(&draw(id, "44"), &next), 0);
    }

    /// long words are wrapped and cut; empty ones are fine
    #[test]
    fn any_words_fit() {
        let mut p = crate::draw::Painter::new();
        for (i, t) in ["Hi!", "Two\nlines", "What should I do today? Maybe draw something, or just stay in bed and look at the clouds until the evening…", "Donaudampfschifffahrtsgesellschaftskapitän", "\n\n", " "].iter().enumerate() {
            for (w, h) in [(320, 130), (120, 70), (600, 100)] { let (pm, _) = show(&mut p, "aero", "text", w, h, 1, &serde_json::json!({"textContent": t}), None, 0, 2); if w == 320 { keep(&pm, &format!("aero-words-{i}")); } }
        }
    }

    /// drawn again from the kept scene it's the very same picture
    #[test]
    fn kept_is_as_drawn() {
        let mut p = crate::draw::Painter::new();
        NIGHT.with(|n| n.set(Some(false)));
        for face in ["aero", "aqua", "darkaero"] {
            let l: Vec<Pixmap> = (0..3).map(|_| show(&mut p, face, "media", 400, 176, 2, &serde_json::json!({}), None, 0, 2).0).collect();
            let far = |a: &Pixmap, b: &Pixmap| a.data().iter().zip(b.data()).map(|q| q.0.abs_diff(*q.1)).max().unwrap();
            assert!(far(&l[0], &l[1]) <= 2 && far(&l[1], &l[2]) <= 2);
        }
    }

    /// a level goes from one reading to the next without a jump, is there at the end, and takes the
    /// colours in between; a widget that can't ask for frames shows the reading at once
    #[test]
    fn a_level_flows_to_its_reading() {
        let f = super::Flow { from: 0.1, to: 0.95, phase: 0.0, since: std::time::Instant::now() };
        let air = super::Air { aqua: false, night: false, dark: false };
        let (mut was, mut seen) = (f.from, std::collections::HashSet::new());
        for i in 0..=60 {
            let l = super::flow_at(&f, super::flow_time() * i as f32 / 60.0);
            assert!(l.v >= was - 1e-4 && l.v - was < 0.05, "a jump at {i}: {was} to {}", l.v);
            was = l.v; seen.insert(air.level(l.v));
        }
        assert!((was - 0.95).abs() < 1e-4 && seen.len() > 8);
        assert_eq!((air.level(0.2), air.level(0.65), air.level(0.95)), (0x3fb618, 0xf2c414, 0xe2382c));
        assert_eq!(super::flow("none", 0, 0.7).v, 0.7);
        assert!(!super::moving("none"));
        super::FLOWS.with(|q| q.set(true));
        let first = super::flow("some", 0, 0.7).v;
        super::FLOWS.with(|q| q.set(false));
        if crate::draw::animations_on() { assert!(first < 0.1 && super::moving("some") && !super::moving("none")); } else { assert_eq!(first, 0.7); }
    }
    /// the way from low to high as pictures (AERO_PNG)
    #[test]
    fn the_way_up_draws() {
        let f = super::Flow { from: 0.1, to: 0.95, phase: 0.0, since: std::time::Instant::now() };
        for aqua in [false, true] {
            let t = super::Air { aqua, night: false, dark: false };
            let mut pm = Pixmap::new(8 * 100, 100).unwrap();
            for i in 0..8 {
                let (l, x) = (super::flow_at(&f, super::flow_time() * i as f32 / 7.0), 50.0 + 100.0 * i as f32);
                let m = &mut pm.as_mut();
                super::ball_back(m, x, 50.0, 44.0, 1.0, t);
                super::local(m, x - 44.0, 6.0, 88.0, 88.0, 2.0, |m, x, y| { super::ball_liquid(m, x + 44.0, y + 44.0, 44.0, l, t.level(l.v)); if t.dark { super::ball_cap(m, x + 44.0, y + 44.0, 44.0, l.v, t); } });
                super::ball_glass(m, x, 50.0, 44.0, 1.0, t);
            }
            keep(&pm, &format!("{}-way-up", if aqua { "aqua" } else { "aero" }));
        }
    }
    /// how long each takes to draw again: `cargo test --release aero_times -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn aero_times() {
        let mut p = crate::draw::Painter::new();
        for face in ["aero", "aqua", "darkaero"] { for (k, w, h) in ALL {
            let mut took: Vec<f64> = (0..16).map(|_| { let t = std::time::Instant::now(); show(&mut p, face, k, w, h, 2, &serde_json::json!({}), None, 0, 2); t.elapsed().as_secs_f64() * 1e3 }).collect();
            let first = took[0];
            took.sort_by(f64::total_cmp);
            eprintln!("{face:5} {k:13} first {first:6.2} ms, again {:5.2} ms", took[8]);
        } }
    }
}
