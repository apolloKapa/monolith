//! A colour picker (ui/ColourPick.qml): a button with the colour and its code, and under it a
//! card with a saturation-brightness square, a hue bar, how see-through (when asked), the code to
//! type, and a row of colours to pick at once.

use tiny_skia::{Color, PixmapMut, Transform};

use crate::draw::Painter;

pub const W: f32 = 280.0;
const PAD: f32 = 14.0;
const SV_H: f32 = 160.0;

#[derive(Clone, Debug)]
pub struct CPick {
    /// the setting it changes and the row it's on
    pub key: &'static str,
    pub row: usize,
    pub h: f32, pub s: f32, pub v: f32, pub a: f32,
    pub alpha: bool,
    /// where its card hangs (logical, the button's top left and size)
    pub at: (f32, f32, f32, f32),
    /// the code being typed
    pub typing: Option<String>,
}

pub fn parse(t: &str) -> Option<(f32, f32, f32, f32)> {
    let t = t.trim().trim_start_matches('#');
    // (#abc as #aabbcc, as themes may write it: such colours were missing from Edit colours (#566))
    let long: String;
    let t = if t.len() == 3 { long = t.chars().flat_map(|c| [c, c]).collect(); long.as_str() } else { t };
    if t.len() != 6 && t.len() != 8 || !t.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
    let n = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok().map(|x| x as f32 / 255.0);
    Some((n(0)?, n(2)?, n(4)?, if t.len() == 8 { n(6)? } else { 1.0 }))
}
/// a code's digits, its "#" aside
fn digits(t: &str) -> usize { t.trim().trim_start_matches('#').len() }
/// whether a theme's colour says how see-through it is (eight digits)
pub fn theme_sees(t: &str) -> bool { digits(t) == 8 && parse(t).is_some() }
/// a theme's colour as the picker writes it. A theme's are Qt's #aarrggbb, the picker's
/// #rrggbbaa: one place turns them round, for the cards, their swatches and the picker
/// (the swatch read #80ff0000 as a solid yellow-green, the picker as see-through red, #979)
pub fn theme_code(t: &str) -> String {
    let d = t.trim().trim_start_matches('#');
    if theme_sees(t) { format!("#{}{}", &d[2..8], &d[0..2]) } else { t.to_string() }
}
/// the picker's code as a theme keeps it (#rrggbbaa as #aarrggbb)
pub fn code_theme(c: &str) -> String {
    let d = c.trim().trim_start_matches('#');
    if theme_sees(c) { format!("#{}{}", &d[6..8], &d[0..6]) } else { c.to_string() }
}
/// a theme's colour: red, green, blue and how solid (0 to 1)
pub fn from_theme(t: &str) -> Option<(f32, f32, f32, f32)> { parse(&theme_code(t)) }
/// whether a theme colour's picker has the opacity bar: the colour says how see-through it is, or
/// the theme's own does. It went by the saved code's length alone: at 100% the code is six
/// digits, and the bar was gone the next time (#980)
pub fn theme_alpha(base: Option<&str>, now: &str) -> bool { theme_sees(now) || base.is_some_and(theme_sees) }
pub fn to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    let mut h = 0.0;
    if d > 0.0 { h = if mx == r { ((g - b) / d).rem_euclid(6.0) } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 }; }
    ((h * 60.0).rem_euclid(360.0) / 360.0, if mx > 0.0 { d / mx } else { 0.0 }, mx)
}
pub fn from_hsv(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let (r, g, b) = match h6 as u32 { 0 => (c, x, 0.0), 1 => (x, c, 0.0), 2 => (0.0, c, x), 3 => (0.0, x, c), 4 => (x, 0.0, c), _ => (c, 0.0, x) };
    let m = v - c;
    (r + m, g + m, b + m)
}
fn hex2(x: f32) -> String { format!("{:02x}", (x.clamp(0.0, 1.0) * 255.0).round() as u8) }
impl CPick {
    pub fn new(key: &'static str, row: usize, value: &str, alpha: bool, at: (f32, f32, f32, f32)) -> CPick {
        let (r, g, b, a) = parse(value).unwrap_or((1.0, 1.0, 1.0, 1.0));
        let (h, s, v) = to_hsv(r, g, b);
        CPick { key, row, h, s, v, a, alpha, at, typing: None }
    }
    pub fn code(&self) -> String {
        let (r, g, b) = from_hsv(self.h, self.s, self.v);
        format!("#{}{}{}{}", hex2(r), hex2(g), hex2(b), if self.alpha && self.a < 0.999 { hex2(self.a) } else { String::new() })
    }
    /// whether a typed code is one this setting takes: 3 or 6 digits, 8 only where see-through
    /// can be picked. The hint under the field and Enter go by this one check: eight digits were
    /// taken for a solid colour and the last two dropped unsaid, and #abc was warned about though
    /// Enter took it (#982)
    pub fn takes(&self, t: &str) -> bool { parse(t).is_some() && (self.alpha || digits(t) != 8) }
    /// what's said beside a code being typed that isn't one yet (None: Enter takes it)
    pub fn hint(&self, t: &str) -> Option<&'static str> {
        if self.takes(t) { None }
        else if parse(t).is_some() { Some("No opacity here") }
        else if self.alpha { Some("6 or 8 digits, Enter to use") }
        else { Some("6 digits, Enter to use") }
    }
    pub fn set_code(&mut self, t: &str) -> bool {
        if !self.takes(t) { return false; }
        let Some((r, g, b, a)) = parse(t) else { return false };
        let (h, s, v) = to_hsv(r, g, b);
        if s > 0.001 { self.h = h; }
        self.s = s; self.v = v; self.a = a;
        true
    }
    /// its card's place (logical): under the button, kept in `bounds` (x0, y0, x1, y1)
    pub fn card(&self, bounds: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
        let h = PAD * 2.0 + SV_H + 12.0 + 16.0 + 12.0 + if self.alpha { 36.0 + 12.0 } else { 0.0 } + 34.0 + 12.0 + 22.0 * 2.0 + 6.0;
        let x = (self.at.0 + self.at.2 - W).max(bounds.0).min(bounds.2 - W);
        let below = self.at.1 + self.at.3 + 6.0;
        let y = if below + h > bounds.3 { (self.at.1 - 6.0 - h).max(bounds.1) } else { below };
        (x, y, W, h)
    }
    /// the pointer on part `part` at `x`, `y` (logical): the colour follows
    pub fn drag(&mut self, part: u8, x: f32, y: f32, bounds: (f32, f32, f32, f32)) {
        let (cx, cy, _, _) = self.card(bounds);
        let (ix, iw) = (cx + PAD, W - 2.0 * PAD);
        match part {
            1 => { self.s = ((x - ix) / iw).clamp(0.0, 1.0); self.v = (1.0 - (y - (cy + PAD)) / SV_H).clamp(0.0, 1.0); }
            // (a grey or black has no hue to show: only those become a full colour. Any saturation
            // under 2% did, and a pale #fffcfc jumped to bright red at a touch of the bar (#983))
            2 => { self.h = ((x - ix) / iw).clamp(0.0, 0.999); if self.s <= 0.0 { self.s = 1.0; } if self.v <= 0.0 { self.v = 1.0; } }
            3 => { let (tx, tw) = (ix + 68.0, iw - 68.0); self.a = ((x - tx) / tw).clamp(0.0, 1.0); }
            _ => {}
        }
    }
}

pub const PRESETS: [&str; 9] = ["#ffffff", "#000000", "#ff5c5c", "#ffb84d", "#ffe066", "#5cd65c", "#4dd2ff", "#5c7cff", "#c45cff"];

fn rr(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    // (a style without round corners: only what's a full round, a colour's dot, the knobs, stays so)
    let r = if crate::draw::look().square && r < w.min(h) / 2.0 - 0.01 { 0.0 } else { r };
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.01 { return tiny_skia::Rect::from_xywh(x, y, w, h).map(tiny_skia::PathBuilder::from_rect); }
    let mut pb = tiny_skia::PathBuilder::new();
    pb.push_rect(tiny_skia::Rect::from_xywh(x, y, w, h)?);
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    pb.finish()
}
fn fill(pm: &mut PixmapMut, p: &tiny_skia::Path, c: Color) { let mut paint = tiny_skia::Paint::default(); paint.set_color(c); paint.anti_alias = true; pm.fill_path(p, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); }
fn stroke(pm: &mut PixmapMut, p: &tiny_skia::Path, c: Color, w: f32) { let mut paint = tiny_skia::Paint::default(); paint.set_color(c); paint.anti_alias = true; pm.stroke_path(p, &paint, &tiny_skia::Stroke { width: w, ..Default::default() }, Transform::identity(), None); }
fn grad(pm: &mut PixmapMut, path: &tiny_skia::Path, a: (f32, f32), b: (f32, f32), stops: Vec<tiny_skia::GradientStop>) {
    if let Some(sh) = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(a.0, a.1), tiny_skia::Point::from_xy(b.0, b.1), stops, tiny_skia::SpreadMode::Pad, Transform::identity()) {
        let mut paint = tiny_skia::Paint::default(); paint.shader = sh; paint.anti_alias = true;
        pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}
/// a colour in the buffers' order (they're B, G, R, A: the palette's colours are swapped likewise)
fn col(r: f32, g: f32, b: f32, a: f32) -> Color { Color::from_rgba(b.clamp(0.0, 1.0), g.clamp(0.0, 1.0), r.clamp(0.0, 1.0), a.clamp(0.0, 1.0)).unwrap_or(Color::BLACK) }
fn col_hex(t: &str) -> Color { let (r, g, b, a) = parse(t).unwrap_or((1.0, 1.0, 1.0, 1.0)); col(r, g, b, a) }

/// a swatch: the colour over a checkerboard (see-through ones show it)
pub fn swatch(pm: &mut PixmapMut, x: f32, y: f32, d: f32, r: f32, c: Color, line: Color, s: f32) {
    let Some(path) = rr(x * s, y * s, d * s, d * s, r * s) else { return };
    let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
    if let Some(m) = &mut mask { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
    let q = d / 4.0;
    for i in 0..16 {
        let (cx, cy) = (i % 4, i / 4);
        if let Some(rect) = tiny_skia::Rect::from_xywh((x + cx as f32 * q) * s, (y + cy as f32 * q) * s, q * s + 0.5, q * s + 0.5) {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(if (cx + cy) % 2 == 1 { Color::from_rgba8(0xbb, 0xbb, 0xbb, 255) } else { Color::WHITE });
            pm.fill_rect(rect, &paint, Transform::identity(), mask.as_ref());
        }
    }
    fill(pm, &path, c);
    stroke(pm, &path, line, s);
}

/// the button: the colour and its code (`hov`: the pointer on it); 120 x 36
#[allow(clippy::too_many_arguments)]
pub fn button(p: &mut Painter, pm: &mut PixmapMut, x: f32, mid: f32, code: &str, hov: bool, open: bool, s: f32) {
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let text = p.colors.text;
    if let Some(path) = rr(x * s, (mid - 18.0) * s, 120.0 * s, 36.0 * s, 10.0 * s) {
        fill(pm, &path, if hov { highest } else { high });
        if open { stroke(pm, &path, p.colors.accent, 2.0 * s); }
    }
    let tw = p.width(&code.to_uppercase(), 10.0 * s) / s;
    let x0 = x + (120.0 - 22.0 - 8.0 - tw) / 2.0;
    let mut line = text; line.set_alpha(0.3);
    swatch(pm, x0, mid - 11.0, 22.0, 6.0, col_hex(code), line, s);
    p.text_k(pm, &code.to_uppercase(), (x0 + 30.0) * s, mid * s, 10.0 * s, text, 0);
}

/// the card: its parts to press (logical box, part: 1 square, 2 hue, 3 opacity, 4 code, 10 + n a preset)
pub fn card(p: &mut Painter, pm: &mut PixmapMut, c: &CPick, bounds: (f32, f32, f32, f32), s: f32) -> Vec<(f32, f32, f32, f32, u8)> {
    let mut hits = Vec::new();
    let (x, y, w, h) = c.card(bounds);
    let frame = p.colors.frame();
    let frame = Color::from_rgba(frame.red(), frame.green(), frame.blue(), 1.0).unwrap_or(frame);
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = p.colors.m("surface_container", (20, 20, 20), 1.0);
    let hair = p.colors.hair;
    if let Some(path) = rr(x * s, y * s, w * s, h * s, 16.0 * s) { fill(pm, &path, frame); stroke(pm, &path, hair, s); }
    let (ix, iw) = (x + PAD, w - 2.0 * PAD);
    // the square: white to the hue across, to black down
    let sy = y + PAD;
    let (hr, hg, hb) = from_hsv(c.h, 1.0, 1.0);
    if let Some(path) = rr(ix * s, sy * s, iw * s, SV_H * s, 8.0 * s) {
        grad(pm, &path, (ix * s, 0.0), ((ix + iw) * s, 0.0), vec![tiny_skia::GradientStop::new(0.0, Color::WHITE), tiny_skia::GradientStop::new(1.0, col(hr, hg, hb, 1.0))]);
        grad(pm, &path, (0.0, sy * s), (0.0, (sy + SV_H) * s), vec![tiny_skia::GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)), tiny_skia::GradientStop::new(1.0, Color::BLACK)]);
    }
    let (kx, ky) = (ix + c.s * iw, sy + (1.0 - c.v) * SV_H);
    if let Some(path) = rr((kx - 8.0) * s, (ky - 8.0) * s, 16.0 * s, 16.0 * s, 8.0 * s) { stroke(pm, &path, if c.v > 0.5 { Color::BLACK } else { Color::WHITE }, 2.0 * s); }
    hits.push((ix, sy, iw, SV_H, 1));
    // the hue bar
    let hy = sy + SV_H + 12.0;
    if let Some(path) = rr(ix * s, hy * s, iw * s, 16.0 * s, 8.0 * s) {
        let stops = [0.0f32, 0.17, 0.33, 0.5, 0.67, 0.83, 1.0].iter().enumerate().map(|(k, at)| { let (r, g, b) = from_hsv(k as f32 / 6.0, 1.0, 1.0); tiny_skia::GradientStop::new(*at, col(r, g, b, 1.0)) }).collect();
        grad(pm, &path, (ix * s, 0.0), ((ix + iw) * s, 0.0), stops);
    }
    if let Some(path) = rr((ix + c.h * iw - 4.0) * s, (hy - 2.0) * s, 8.0 * s, 20.0 * s, 4.0 * s) { fill(pm, &path, Color::WHITE); stroke(pm, &path, Color::BLACK, s); }
    hits.push((ix, hy - 4.0, iw, 24.0, 2));
    let mut yy = hy + 16.0 + 12.0;
    // how see-through
    if c.alpha {
        p.text_k(pm, "Opacity", ix * s, (yy + 18.0) * s, 11.0 * s, sub, 0);
        let (tx, tw) = (ix + 68.0, iw - 68.0);
        let accent = p.colors.accent;
        let highest = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        if let Some(path) = rr(tx * s, (yy + 13.0) * s, tw * s, 10.0 * s, 5.0 * s) { fill(pm, &path, highest); }
        if let Some(path) = rr(tx * s, (yy + 13.0) * s, (tw * c.a).max(1.0) * s, 10.0 * s, 5.0 * s) { fill(pm, &path, accent); }
        hits.push((tx - 4.0, yy, tw + 8.0, 36.0, 3));
        yy += 36.0 + 12.0;
    }
    // the code
    p.text_k(pm, "Code", ix * s, (yy + 17.0) * s, 11.0 * s, sub, 0);
    let (fx, fw) = (ix + 68.0, iw - 68.0);
    let typing = c.typing.is_some();
    if let Some(path) = rr(fx * s, yy * s, fw * s, 34.0 * s, 10.0 * s) { fill(pm, &path, container); if typing { stroke(pm, &path, p.colors.accent, 2.0 * s); } }
    let shown = c.typing.clone().unwrap_or_else(|| c.code());
    // (the caret where it really is, and what's selected lit: it was always drawn at the end,
    // and a digit went in somewhere else than it showed (#563))
    let upto = |p: &mut Painter, n: usize| -> f32 { let t: String = shown.chars().take(n).collect(); p.width(&t, 12.0 * s) / s };
    if typing {
        if let Some((a, b)) = crate::typed::selection(&shown) {
            let (xa, xb) = (upto(p, a), upto(p, b));
            if let Some(path) = rr((fx + 12.0 + xa) * s, (yy + 8.0) * s, (xb - xa).max(1.0) * s, 18.0 * s, 3.0 * s) { fill(pm, &path, crate::typed::faded(p.colors.accent, 0.35)); }
        }
    }
    p.text_k(pm, &shown, (fx + 12.0) * s, (yy + 17.0) * s, 12.0 * s, text, 0);
    if typing {
        let at = fx + 12.0 + upto(p, crate::typed::caret(&shown));
        if let Some(path) = rr((at + 1.0) * s, (yy + 9.0) * s, 1.5 * s, 16.0 * s, 0.0) { fill(pm, &path, p.colors.accent); }
        // (a code that can't be one yet: what it takes said under the field (#564); by the same
        // check as Enter (#982))
        // (kept off what's typed: cut short where a long code or a long language leaves it less room)
        if let Some(hint) = c.hint(&shown) { let room = fw - 12.0 - upto(p, usize::MAX) - 8.0 - 10.0; let hint = p.fit(hint, 10.0 * s, 0, room.max(0.0) * s); let hw = p.width(&hint, 10.0 * s) / s; p.text_k(pm, &hint, (fx + fw - 10.0 - hw) * s, (yy + 17.0) * s, 10.0 * s, sub, 0); }
        // (where its letters are: a click in it puts the caret there (#981))
        p.field_seen(&shown, (fx + 12.0) * s, (yy + 17.0) * s, 12.0 * s, 0);
    }
    hits.push((fx, yy, fw, 34.0, 4));
    yy += 34.0 + 12.0;
    // a row of colours: the accent, the text, the quieter text, then the usual ones
    let list = presets(p);
    let mut line = text; line.set_alpha(0.3);
    for (k, hx) in list.iter().enumerate() {
        let (px, py) = (ix + (k % 9) as f32 * 28.0, yy + (k / 9) as f32 * 28.0);
        swatch(pm, px, py, 22.0, 11.0, col_hex(hx), line, s);
        hits.push((px, py, 22.0, 22.0, 10 + k as u8));
    }
    hits
}

/// the colours offered: the accent, the text, the quieter text, then the usual ones, each once
/// (a theme in black and white had white in there twice)
pub fn presets(p: &Painter) -> Vec<String> {
    let hex_of = |c: Color| format!("#{:02x}{:02x}{:02x}", (c.blue() * 255.0) as u8, (c.green() * 255.0) as u8, (c.red() * 255.0) as u8);
    let own = [p.colors.accent, p.colors.text, p.colors.m("on_surface_variant", (160, 160, 160), 1.0)].map(hex_of);
    let mut list: Vec<String> = Vec::new();
    for x in own.into_iter().chain(PRESETS.iter().map(|x| x.to_string())) { if !list.contains(&x) { list.push(x); } }
    list
}

/// the code of preset `k` of those
pub fn preset(p: &Painter, k: usize) -> String { presets(p).get(k).cloned().unwrap_or_else(|| "#ffffff".into()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(code: &str, alpha: bool) -> CPick { CPick::new("test", 0, code, alpha, (0.0, 0.0, 120.0, 36.0)) }
    fn bytes(c: (f32, f32, f32, f32)) -> [u8; 4] { [c.0, c.1, c.2, c.3].map(|x| (x * 255.0).round() as u8) }

    #[test]
    fn a_theme_colour_is_the_same_on_its_card_and_in_its_picker() {
        // (see-through red, as a theme writes it: the see-through first)
        assert_eq!(bytes(from_theme("#80FF0000").unwrap()), [255, 0, 0, 128]);
        assert_eq!(theme_code("#80FF0000"), "#FF000080");
        let p = pick(&theme_code("#80FF0000"), true);
        assert_eq!(bytes((from_hsv(p.h, p.s, p.v).0, from_hsv(p.h, p.s, p.v).1, from_hsv(p.h, p.s, p.v).2, p.a)), [255, 0, 0, 128]);
        // (and back as the theme keeps it; six digits and #abc are the same both ways)
        assert_eq!(code_theme(&p.code()), "#80ff0000");
        assert_eq!((theme_code("#336699"), code_theme("#336699"), theme_code("#abc")), ("#336699".into(), "#336699".into(), "#abc".into()));
        assert_eq!(bytes(from_theme("#abc").unwrap()), [0xaa, 0xbb, 0xcc, 255]);
        // (what isn't a colour stays as it is, letters of more than a byte too)
        assert_eq!((theme_code("#a\u{e9}\u{e9}\u{e9}1"), code_theme("#\u{20ac}\u{20ac}ab"), from_theme("#\u{20ac}")), ("#a\u{e9}\u{e9}\u{e9}1".into(), "#\u{20ac}\u{20ac}ab".into(), None));
    }

    #[test]
    fn a_colour_made_solid_keeps_its_opacity_bar() {
        // (dragged to 100%: saved with six digits)
        let mut p = pick(&theme_code("#80ff0000"), true);
        p.a = 1.0;
        let saved = code_theme(&p.code());
        assert_eq!(saved, "#ff0000");
        // (opened again: the theme's own colour says it can be see-through)
        assert!(theme_alpha(Some("#80ff0000"), &saved));
        // (a solid colour of the theme has none, one made see-through by hand has)
        assert!(!theme_alpha(Some("#336699"), "#112233"));
        assert!(theme_alpha(Some("#336699"), "#80112233"));
        assert!(!theme_alpha(None, "nonsense"));
    }

    #[test]
    fn the_hint_and_enter_agree_on_what_a_code_is() {
        let (mut solid, mut clear) = (pick("#ffffff", false), pick("#ffffff", true));
        for t in ["#abc", "abc", "#336699", "336699"] { assert!(solid.hint(t).is_none() && solid.set_code(t), "{t}"); assert!(clear.hint(t).is_none() && clear.set_code(t), "{t}"); }
        assert_eq!(solid.code(), "#336699");
        // (eight digits: only where see-through can be picked; said before Enter, not dropped after)
        assert_eq!(solid.hint("#33669980"), Some("No opacity here"));
        assert!(!solid.set_code("#33669980"));
        assert_eq!(solid.code(), "#336699");
        assert!(clear.hint("#33669980").is_none() && clear.set_code("#33669980"));
        assert_eq!(clear.code(), "#33669980");
        // (not a code yet: what each takes)
        for t in ["", "#", "#3366", "#3366998", "#12#456", "#33669g"] {
            assert_eq!(solid.hint(t), Some("6 digits, Enter to use"), "{t}");
            assert_eq!(clear.hint(t), Some("6 or 8 digits, Enter to use"), "{t}");
            assert!(!solid.set_code(t) && !clear.set_code(t), "{t}");
        }
    }

    /// (#981)
    #[test]
    fn a_click_in_the_code_being_typed_puts_the_caret_there() {
        let mut p = Painter::new();
        let mut c = pick("#336699", true);
        c.typing = Some("#33".into());
        let b = (0.0, 0.0, 600.0, 800.0);
        let mut pm = tiny_skia::Pixmap::new(600, 800).unwrap();
        let parts = card(&mut p, &mut pm.as_mut(), &c, b, 1.0);
        let (fx, fy) = parts.iter().find(|h| h.4 == 4).map(|h| (h.0, h.1)).expect("the code's box");
        let (x0, mid, end) = (fx + 12.0, fy + 17.0, p.width("#33", 12.0));
        // (before its first letter, then past its last: the caret goes there, what's typed stays)
        assert_eq!(crate::typed::press_at(x0 + 1.0, mid, false).as_deref(), Some("#33"));
        assert_eq!(crate::typed::caret("#33"), 0);
        assert_eq!(crate::typed::press_at(x0 + end + 4.0, mid, false).as_deref(), Some("#33"));
        assert_eq!(crate::typed::caret("#33"), 3);
        assert_eq!(c.typing.as_deref(), Some("#33"));
    }

    #[test]
    fn the_hue_bar_keeps_a_pale_colour_pale() {
        let b = (0.0, 0.0, 1000.0, 1000.0);
        let mut p = pick("#fffcfc", false);
        let (s, v) = (p.s, p.v);
        assert!(s > 0.0 && s < 0.02);
        let (cx, cy, _, _) = p.card(b);
        p.drag(2, cx + PAD + (W - 2.0 * PAD) * 0.5, cy, b);
        assert_eq!((p.s, p.v), (s, v));
        assert_eq!(p.code(), "#fcffff");
        // (a very dark one stays dark)
        let mut p = pick("#030101", false);
        p.drag(2, cx + PAD + (W - 2.0 * PAD) * 0.5, cy, b);
        assert_eq!(p.code(), "#010303");
        // (a grey and black have no hue to show: those still become the colour picked)
        for (grey, red) in [("#808080", "#800000"), ("#ffffff", "#ff0000"), ("#000000", "#ff0000")] {
            let mut p = pick(grey, false);
            p.drag(2, cx + PAD, cy, b);
            assert_eq!(p.code(), red, "{grey}");
        }
    }
}
