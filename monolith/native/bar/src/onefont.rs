//! A font read one letter at a time.
//!
//! fontdue unpacks every glyph of a font when it reads one: 3 MB for each weight of the text
//! font, 3 MB for the icons, for the hundred or so letters ever drawn, and some milliseconds each
//! time. This reads the outline of the one letter asked for out of the file and draws it with
//! fontdue's own arithmetic (its curve cutting, its line walk, its sums, step for step: the
//! geometry and raster parts of fontdue 0.9.5, MIT/Apache-2.0/Zlib, written out for one glyph),
//! so a letter comes out the same to the last bit. The tests draw every letter of the fonts on
//! this computer both ways and compare.

use fontdue::{Metrics, OutlineBounds};
use ttf_parser::{Face, GlyphId};

/// (the size fontdue cuts curves for: its FontSettings::default().scale)
const CUT_SCALE: f32 = 40.0;
/// (letters taller than this get finer curves than fontdue's)
const BIG: f32 = 256.0;

enum Bytes { Own(Vec<u8>), Fixed(&'static [u8]), Shared(std::sync::Arc<Vec<u8>>) }

pub struct Font {
    bytes: Bytes,
    units: f32,
    /// ascender, descender in the font's units
    line: (f32, f32),
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Font({} bytes)", self.bytes().len()) }
}

/// a line's ascent and descent at a size
pub struct Line { pub ascent: f32, pub descent: f32 }

#[derive(Clone, Copy)]
struct Seg { c: [f32; 4], nudge: [u32; 4], adj: [f32; 2], par: [f32; 4] }

impl Seg {
    fn new(sx: f32, sy: f32, ex: f32, ey: f32) -> Seg {
        let (xn, xa) = if ex >= sx { (0, 1.0) } else { (1, 0.0) };
        let (yn, ya) = if ey >= sy { (0, 1.0) } else { (1, 0.0) };
        let xe = if ex > sx { 1 } else { 0 };
        let ye = if ey > sy { 1 } else { 0 };
        let (dx, dy) = (ex - sx, ey - sy);
        let tdx = if dx == 0.0 { f32::MAX } else { 1.0 / dx };
        let tdy = 1.0 / dy;
        Seg { c: [sx, sy, ex, ey], nudge: [xn, yn, xe, ye], adj: [xa, ya], par: [tdx, tdy, dx, dy] }
    }
    fn reposition(&mut self, xmin: f32, ymax: f32, reverse: bool) {
        let [mut x0, mut y0, mut x1, mut y1] = if !reverse { self.c } else { [self.c[2], self.c[3], self.c[0], self.c[1]] };
        x0 -= xmin; y0 -= ymax; y0 = abs(y0);
        x1 -= xmin; y1 -= ymax; y1 = abs(y1);
        *self = Seg::new(x0, y0, x1, y1);
    }
}

#[inline(always)] fn abs(v: f32) -> f32 { f32::from_bits(v.to_bits() & 0x7fff_ffff) }
#[inline(always)] fn copysign(v: f32, s: f32) -> f32 { f32::from_bits((v.to_bits() & 0x7fff_ffff) | (s.to_bits() & 0x8000_0000)) }
#[inline(always)] fn is_negative(v: f32) -> bool { v.to_bits() >= 0x8000_0000 }
/// (towards zero, by way of a whole number, as the processor's own conversion does it)
#[inline(always)] fn trunc(v: f32) -> f32 { (v as i32) as f32 }
#[inline(always)] fn fract(v: f32) -> f32 { v - trunc(v) }
#[inline(always)] fn sub_bits(v: f32, n: u32) -> f32 { f32::from_bits(v.to_bits().wrapping_sub(n)) }

/// one glyph's outline as fontdue keeps it: its straight pieces (upright ones apart), its box
struct Outline { v: Vec<Seg>, m: Vec<Seg>, b: [f32; 4], start: (f32, f32), prev: (f32, f32), area: f32, max_area: f32 }

impl Outline {
    /// (`px`: the size it's for. Up to BIG the curves are cut as fontdue cuts them, for a letter of 40;
    /// a letter several hundred pixels tall showed those cuts as corners, so past it they're cut for its own size)
    fn new(units: f32, px: f32) -> Outline {
        let cut = if px > BIG { px } else { CUT_SCALE };
        Outline { v: Vec::new(), m: Vec::new(), b: [f32::MAX, f32::MIN, f32::MAX, f32::MIN], start: (0.0, 0.0), prev: (0.0, 0.0), area: 0.0, max_area: 3.0 * 2.0 * (units / cut) }
    }
    fn push(&mut self, s: (f32, f32), e: (f32, f32)) {
        if s.1.to_bits() != e.1.to_bits() {
            self.area += (e.1 - s.1) * (e.0 + s.0);
            if s.0.to_bits() == e.0.to_bits() { self.v.push(Seg::new(s.0, s.1, e.0, e.1)); } else { self.m.push(Seg::new(s.0, s.1, e.0, e.1)); }
            for (x, y) in [s, e] {
                if x < self.b[0] { self.b[0] = x; }
                if x > self.b[1] { self.b[1] = x; }
                if y < self.b[2] { self.b[2] = y; }
                if y > self.b[3] { self.b[3] = y; }
            }
        }
    }
    /// a curve cut into pieces: halved until the piece and the curve are near enough
    fn cut(&mut self, end: (f32, f32), point: impl Fn(f32) -> (f32, f32)) {
        let mut stack = vec![(self.prev, 0.0f32, end, 1.0f32)];
        while let Some((a, at, c, ct)) = stack.pop() {
            let bt = (at + ct) * 0.5;
            let b = point(bt);
            let area = (b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1);
            if abs(area) > self.max_area {
                stack.push((a, at, b, bt));
                stack.push((b, bt, c, ct));
            } else {
                self.push(a, c);
            }
        }
        self.prev = end;
    }
    /// the pieces from the glyph's own corner, y going down; its box (xmin, ymin, width, height)
    fn finish(mut self) -> (Vec<Seg>, Vec<Seg>, OutlineBounds) {
        if self.v.is_empty() && self.m.is_empty() {
            self.b = [0.0; 4];
        } else {
            let reverse = self.area > 0.0;
            let (xmin, ymax) = (self.b[0], self.b[3]);
            for s in self.v.iter_mut().chain(self.m.iter_mut()) { s.reposition(xmin, ymax, reverse); }
        }
        let bounds = OutlineBounds { xmin: self.b[0], ymin: self.b[2], width: self.b[1] - self.b[0], height: self.b[3] - self.b[2] };
        (self.v, self.m, bounds)
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) { self.start = (x, y); self.prev = (x, y); }
    fn line_to(&mut self, x: f32, y: f32) { let p = self.prev; self.push(p, (x, y)); self.prev = (x, y); }
    fn quad_to(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let (a, b, c) = (self.prev, (x0, y0), (x1, y1));
        self.cut(c, |t| {
            let tm = 1.0 - t;
            let (ka, kb, kc) = (tm * tm, 2.0 * tm * t, t * t);
            (ka * a.0 + kb * b.0 + kc * c.0, ka * a.1 + kb * b.1 + kc * c.1)
        });
    }
    fn curve_to(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32) {
        let (a, b, c, d) = (self.prev, (x0, y0), (x1, y1), (x2, y2));
        self.cut(d, |t| {
            let tm = 1.0 - t;
            let (ka, kb, kc, kd) = (tm * tm * tm, 3.0 * (tm * tm) * t, 3.0 * tm * (t * t), t * t * t);
            (ka * a.0 + kb * b.0 + kc * c.0 + kd * d.0, ka * a.1 + kb * b.1 + kc * c.1 + kd * d.1)
        });
    }
    fn close(&mut self) {
        if self.start != self.prev { let (p, s) = (self.prev, self.start); self.push(p, s); }
        self.prev = self.start;
    }
}

/// the sums a picture is filled from: what each piece covers of the dots it crosses
struct Raster { w: usize, a: Vec<f32> }

impl Raster {
    #[inline(always)]
    fn add(&mut self, index: i32, height: f32, mid_x: f32) {
        // (fontdue writes without looking; a place outside the picture is left alone here)
        let i = index as usize;
        if index < 0 || i + 1 >= self.a.len() { return; }
        let m = height * mid_x;
        self.a[i] += height - m;
        self.a[i + 1] += m;
    }
    fn placed(s: &Seg, scale: f32, off: (f32, f32)) -> ([f32; 4], [f32; 4]) {
        let c = [s.c[0] * scale + off.0, s.c[1] * scale + off.1, s.c[2] * scale + off.0, s.c[3] * scale + off.1];
        let t = [trunc(sub_bits(c[0], s.nudge[0])), trunc(sub_bits(c[1], s.nudge[1])), trunc(sub_bits(c[2], s.nudge[2])), trunc(sub_bits(c[3], s.nudge[3]))];
        (c, t)
    }
    fn v_line(&mut self, s: &Seg, scale: f32, off: (f32, f32)) {
        let ([x0, y0, _, y1], [start_x, start_y, end_x, end_y]) = Self::placed(s, scale, off);
        let mut target_y = start_y + s.adj[1];
        let sy = copysign(1.0, y1 - y0);
        let mut y_prev = y0;
        let w = self.w as f32;
        let mut index = (start_x + start_y * w) as i32;
        let index_y_inc = copysign(w, sy) as i32;
        let mut dist = abs(start_y - end_y) as i32;
        let mid_x = fract(x0);
        while dist > 0 {
            dist -= 1;
            self.add(index, y_prev - target_y, mid_x);
            index += index_y_inc;
            y_prev = target_y;
            target_y += sy;
        }
        self.add((end_x + end_y * w) as i32, y_prev - y1, mid_x);
    }
    fn m_line(&mut self, s: &Seg, scale: f32, off: (f32, f32)) {
        let ([x0, y0, x1, y1], [start_x, start_y, end_x, end_y]) = Self::placed(s, scale, off);
        let inv = 1.0 / scale;
        let (tdx, tdy, dx, dy) = (s.par[0] * inv, s.par[1] * inv, s.par[2] * scale, s.par[3] * scale);
        let (mut target_x, mut target_y) = (start_x + s.adj[0], start_y + s.adj[1]);
        let (sx, sy) = (copysign(1.0, tdx), copysign(1.0, tdy));
        let mut tmx = tdx * (target_x - x0);
        let mut tmy = tdy * (target_y - y0);
        let (tdx, tdy) = (abs(tdx), abs(tdy));
        let (mut x_prev, mut y_prev) = (x0, y0);
        let w = self.w as f32;
        let mut index = (start_x + start_y * w) as i32;
        let index_x_inc = sx as i32;
        let index_y_inc = copysign(w, sy) as i32;
        let mut dist = (abs(start_x - end_x) + abs(start_y - end_y)) as i32;
        while dist > 0 {
            dist -= 1;
            let prev_index = index;
            let (y_next, x_next);
            if tmx < tmy {
                y_next = tmx * dy + y0;
                x_next = target_x;
                tmx += tdx;
                target_x += sx;
                index += index_x_inc;
            } else {
                y_next = target_y;
                x_next = tmy * dx + x0;
                tmy += tdy;
                target_y += sy;
                index += index_y_inc;
            }
            self.add(prev_index, y_prev - y_next, fract((x_prev + x_next) / 2.0));
            x_prev = x_next;
            y_prev = y_next;
        }
        self.add((end_x + end_y * w) as i32, y_prev - y1, fract((x_prev + x1) / 2.0));
    }
    /// the picture: a running sum along it, each dot how much of it is covered
    fn bitmap(&self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        if cfg!(any(target_arch = "x86", target_arch = "x86_64")) {
            // (four at a time, summed in the order the processor's four-wide sums take: the
            // last bit of a shade depends on it)
            let shade = |x: f32| -> u8 {
                let v = abs(x * 255.9);
                if !(v < 2147483648.0) { 0 } else { (v as i32).clamp(0, 255) as u8 }
            };
            let mut offset = 0.0f32;
            let mut i = 0;
            while i < len {
                let (a0, a1, a2, a3) = (self.a[i], self.a[i + 1], self.a[i + 2], self.a[i + 3]);
                let x = [a0 + offset, (a1 + a0) + offset, ((a2 + a1) + a0) + offset, ((a3 + a2) + (a1 + a0)) + offset];
                for (j, v) in x.iter().enumerate() { if i + j < len { out[i + j] = shade(*v); } }
                offset = x[3];
                i += 4;
            }
        } else {
            let mut height = 0.0f32;
            for (i, o) in out.iter_mut().enumerate() {
                height += self.a[i];
                let v = abs(height) * 255.9;
                *o = (if v < 0.0 { 0.0 } else if v > 255.0 { 255.0 } else { v }) as u8;
            }
        }
        out
    }
}

impl Font {
    /// a font file read into memory
    pub fn from_vec(bytes: Vec<u8>) -> Option<Font> { Self::make(Bytes::Own(bytes)) }
    /// a font that's part of the program (nothing copied)
    #[allow(dead_code)]
    pub fn from_static(bytes: &'static [u8]) -> Option<Font> { Self::make(Bytes::Fixed(bytes)) }
    /// a font file someone else holds too (nothing copied)
    #[allow(dead_code)]
    pub fn from_shared(bytes: std::sync::Arc<Vec<u8>>) -> Option<Font> { Self::make(Bytes::Shared(bytes)) }
    fn make(bytes: Bytes) -> Option<Font> {
        let mut f = Font { bytes, units: 0.0, line: (0.0, 0.0) };
        let face = f.face()?;
        let (units, line) = (face.units_per_em() as f32, (face.ascender() as f32, face.descender() as f32));
        f.units = units;
        f.line = line;
        Some(f)
    }
    pub fn bytes(&self) -> &[u8] { match &self.bytes { Bytes::Own(v) => v, Bytes::Fixed(b) => b, Bytes::Shared(v) => v } }
    fn face(&self) -> Option<Face<'_>> { Face::parse(self.bytes(), 0).ok() }

    /// the glyph a character is drawn with; 0: the font hasn't one (every table of the font that
    /// names characters is asked, a later one's answer over an earlier one's: as fontdue fills
    /// its list)
    fn index_in(face: &Face, ch: char) -> u16 {
        let mut found = 0u16;
        if let Some(cmap) = face.tables().cmap {
            for sub in cmap.subtables {
                if let Some(g) = sub.glyph_index(ch as u32) { if g.0 != 0 { found = g.0; } }
            }
        }
        if found >= face.number_of_glyphs() { 0 } else { found }
    }
    pub fn lookup_glyph_index(&self, ch: char) -> u16 { self.face().map_or(0, |f| Self::index_in(&f, ch)) }
    /// a glyph's picture by its number in the font (one the font hasn't: nothing)
    #[allow(dead_code)]
    pub fn rasterize_indexed(&self, index: u16, px: f32) -> (Metrics, Vec<u8>) {
        let Some(face) = self.face() else { return (Metrics::default(), Vec::new()) };
        if index >= face.number_of_glyphs() { return (Metrics::default(), Vec::new()); }
        self.rasterize_in(&face, index, px)
    }

    /// how far the pen moves on after the letter
    #[allow(dead_code)]
    pub fn advance(&self, ch: char, px: f32) -> f32 {
        let Some(face) = self.face() else { return 0.0 };
        let g = GlyphId(Self::index_in(&face, ch));
        (px / self.units) * face.glyph_hor_advance(g).map_or(0.0, |a| a as f32)
    }

    pub fn horizontal_line_metrics(&self, px: f32) -> Option<Line> {
        let s = px / self.units;
        Some(Line { ascent: self.line.0 * s, descent: self.line.1 * s })
    }

    /// the letter's picture at `px`: where its box is, how far the pen moves on, how much of each
    /// dot it covers (one the font hasn't: the font's own blank, glyph 0)
    pub fn rasterize(&self, ch: char, px: f32) -> (Metrics, Vec<u8>) {
        let Some(face) = self.face() else { return (Metrics::default(), Vec::new()) };
        self.rasterize_in(&face, Self::index_in(&face, ch), px)
    }

    fn rasterize_in(&self, face: &Face, index: u16, px: f32) -> (Metrics, Vec<u8>) {
        if px <= 0.0 { return (Metrics::default(), Vec::new()); }
        let id = GlyphId(index);
        let advance = face.glyph_hor_advance(id).map_or(0.0, |a| a as f32);
        let advance_h = face.glyph_ver_advance(id).map_or(0.0, |a| a as f32);
        let mut o = Outline::new(self.units, px);
        face.outline_glyph(id, &mut o);
        let (v, m, raw) = o.finish();
        let scale = px / self.units;
        let bounds = OutlineBounds { xmin: raw.xmin * scale, ymin: raw.ymin * scale, width: raw.width * scale, height: raw.height * scale };
        let mut offset_x = fract(bounds.xmin + 0.0);
        let mut offset_y = fract(1.0 - fract(bounds.height) - fract(bounds.ymin));
        if is_negative(offset_x) { offset_x += 1.0; }
        if is_negative(offset_y) { offset_y += 1.0; }
        let metrics = Metrics {
            xmin: bounds.xmin.floor() as i32,
            ymin: bounds.ymin.floor() as i32,
            width: ((bounds.width + offset_x).ceil() as i32) as usize,
            height: ((bounds.height + offset_y).ceil() as i32) as usize,
            advance_width: scale * advance,
            advance_height: scale * advance_h,
            bounds,
        };
        // (a box no letter has: no picture of gigabytes from a broken outline)
        let Some(len) = metrics.width.checked_mul(metrics.height).filter(|n| *n <= 64 << 20) else { return (Metrics { width: 0, height: 0, ..metrics }, Vec::new()) };
        let mut r = Raster { w: metrics.width, a: vec![0.0; len + 4] };
        for s in &v { r.v_line(s, scale, (offset_x, offset_y)); }
        for s in &m { r.m_line(s, scale, (offset_x, offset_y)); }
        (metrics, r.bitmap(len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(bytes: &[u8]) -> Option<fontdue::Font> { fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok() }

    /// (this file is the shell's and Bedrock's, a copy each: the shell's icon fonts are beside
    /// the shell, and may not be there when Bedrock is built alone)
    fn icons(name: &str) -> Option<Vec<u8>> {
        let here = env!("CARGO_MANIFEST_DIR");
        std::fs::read(format!("{here}/fonts/{name}")).or_else(|_| std::fs::read(format!("{here}/../bar/fonts/{name}"))).ok()
    }
    fn shell() -> bool { env!("CARGO_PKG_NAME") == "monolith-bar" }

    /// the shell's copy and Bedrock's are the same file
    #[test]
    fn both_copies_are_the_same() {
        let other = format!("{}/../{}/src/onefont.rs", env!("CARGO_MANIFEST_DIR"), if shell() { "bedrock" } else { "bar" });
        let Ok(theirs) = std::fs::read_to_string(other) else { return };
        assert!(theirs == include_str!("onefont.rs"), "onefont.rs differs between native/bar and native/bedrock: copy the newer one over");
    }

    /// every character the font names, drawn both ways at these sizes: how many, and the first
    /// that differs
    fn compare(name: &str, bytes: Vec<u8>, sizes: &[f32], limit: usize) -> (usize, Option<String>) {
        let Some(w) = whole(&bytes) else { return (0, None) };
        let Some(l) = Font::from_vec(bytes) else { return (0, Some(format!("{name}: fontdue reads it, this doesn't"))) };
        let mut chars: Vec<char> = w.chars().keys().copied().collect();
        chars.sort();
        // (and some the font hasn't: its blank)
        chars.extend(['\u{10FFFD}', '\u{E000}', '\u{1}']);
        let step = (chars.len() / limit.max(1)).max(1);
        let mut n = 0;
        for ch in chars.into_iter().step_by(step) {
            if w.lookup_glyph_index(ch) != l.lookup_glyph_index(ch) { return (n, Some(format!("{name} {ch:?}: glyph {} against {}", w.lookup_glyph_index(ch), l.lookup_glyph_index(ch)))); }
            for px in sizes {
                let (a, b) = (w.rasterize(ch, *px), l.rasterize(ch, *px));
                if a.0 != b.0 { return (n, Some(format!("{name} {ch:?} at {px}: {:?} against {:?}", a.0, b.0))); }
                if a.1 != b.1 {
                    let at = a.1.iter().zip(&b.1).position(|(x, y)| x != y);
                    return (n, Some(format!("{name} {ch:?} at {px}: pictures differ at {at:?} of {} ({:?} against {:?})", a.1.len(), at.map(|i| a.1[i]), at.map(|i| b.1[i]))));
                }
                if (w.metrics(ch, *px).advance_width - l.advance(ch, *px)).abs() > 0.0 { return (n, Some(format!("{name} {ch:?} at {px}: step"))); }
                n += 1;
            }
            let (wl, ll) = (w.horizontal_line_metrics(100.0), l.horizontal_line_metrics(100.0));
            if wl.map(|m| (m.ascent, m.descent)) != ll.map(|m| (m.ascent, m.descent)) { return (n, Some(format!("{name}: line"))); }
        }
        (n, None)
    }

    const SIZES: [f32; 14] = [7.0, 9.5, 11.0, 12.0, 13.0, 14.0, 15.25, 16.0, 18.0, 22.5, 28.0, 48.0, 96.0, 213.75];

    /// the icons (part of the program): every one, the same to the bit
    #[test]
    fn the_icons_come_out_the_same() {
        for name in ["MonolithSymbols-Rounded.ttf", "MonolithSymbols-Sharp.ttf", "MonolithSymbols-Rounded-Filled.ttf"] {
            let Some(bytes) = icons(name) else { assert!(!shell(), "{name} isn't there"); continue };
            let (n, bad) = compare(name, bytes, &SIZES, usize::MAX);
            assert!(bad.is_none(), "{}", bad.unwrap());
            assert!(n > 1000, "{name}: only {n} compared");
        }
    }

    /// the fonts on this computer (MONOLITH_FONT_FILES: the files, one a line; else what
    /// fontconfig lists, a few hundred letters of each): the same to the bit
    #[test]
    fn letters_come_out_the_same() {
        let files: Vec<String> = match std::env::var("MONOLITH_FONT_FILES") {
            Ok(l) => l.lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            Err(_) => std::process::Command::new("fc-list").args(["-f", "%{file}\n"]).output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_string).filter(|f| f.ends_with(".ttf") || f.ends_with(".otf")).collect()).unwrap_or_default(),
        };
        let all = std::env::var_os("MONOLITH_FONT_ALL").is_some();
        let (mut fonts, mut letters) = (0, 0);
        for file in files {
            let Ok(bytes) = std::fs::read(&file) else { continue };
            // (the biggest ones take fontdue seconds each: left to MONOLITH_FONT_ALL)
            if !all && bytes.len() > 3 << 20 { continue; }
            let (n, bad) = compare(&file, bytes, if all { &SIZES } else { &[11.0, 13.0, 16.0, 22.5, 64.0] }, if all { usize::MAX } else { 300 });
            assert!(bad.is_none(), "{}", bad.unwrap());
            if n > 0 { fonts += 1; letters += n; }
        }
        eprintln!("{fonts} fonts, {letters} letters drawn both ways");
    }

    /// characters fontdue has no glyph for are ones this has none for either, and the other way
    /// round (the whole range a shell writes from, not only what a font names)
    #[test]
    fn the_same_letters_are_missing() {
        let mut files: Vec<Vec<u8>> = icons("MonolithSymbols-Rounded.ttf").into_iter().collect();
        for name in ["sans", "monospace", "serif", "Noto Sans Symbols2", "DejaVu Sans"] {
            let out = std::process::Command::new("fc-match").args(["-f", "%{file}", name]).output().ok();
            if let Some(b) = out.and_then(|o| std::fs::read(String::from_utf8_lossy(&o.stdout).trim()).ok()) { if b.len() < 3 << 20 { files.push(b); } }
        }
        for bytes in files {
            let Some(w) = whole(&bytes) else { continue };
            let l = Font::from_vec(bytes).unwrap();
            for cp in (0u32..0x3400).chain(0xE000..0xF900).chain(0xFB00..0x10000).chain(0x1F000..0x1FB00).chain(0xF0000..0xF2000) {
                let Some(ch) = char::from_u32(cp) else { continue };
                assert_eq!(w.lookup_glyph_index(ch), l.lookup_glyph_index(ch), "{ch:?} (U+{cp:X})");
            }
        }
    }

    /// how long a font takes to be ready, and a letter to be drawn, both ways (by hand: --ignored --nocapture)
    #[test]
    #[ignore]
    fn how_long_each_way() {
        for name in ["JetBrains Mono:weight=medium", "sans", "Noto Sans CJK JP"] {
            let out = std::process::Command::new("fc-match").args(["-f", "%{file}", name]).output().unwrap();
            let file = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let Ok(bytes) = std::fs::read(&file) else { continue };
            if bytes.len() > 4 << 20 { continue; }
            let t = std::time::Instant::now();
            let w = whole(&bytes).unwrap();
            let whole_ms = t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            let l = Font::from_vec(std::fs::read(&file).unwrap()).unwrap();
            let lazy_ms = t.elapsed().as_secs_f64() * 1000.0;
            let text: Vec<char> = "The quick brown fox jumps over the lazy dog 0123456789".chars().collect();
            let t = std::time::Instant::now();
            for _ in 0..200 { for ch in &text { std::hint::black_box(w.rasterize(*ch, 14.0)); } }
            let whole_us = t.elapsed().as_secs_f64() * 1e6 / (200.0 * text.len() as f64);
            let t = std::time::Instant::now();
            for _ in 0..200 { for ch in &text { std::hint::black_box(l.rasterize(*ch, 14.0)); } }
            let lazy_us = t.elapsed().as_secs_f64() * 1e6 / (200.0 * text.len() as f64);
            eprintln!("{file}: ready in {whole_ms:.2} ms whole, {lazy_ms:.3} ms a letter at a time; a letter at 14 px {whole_us:.1} us whole, {lazy_us:.1} us alone");
        }
        if let Some(b) = icons("MonolithSymbols-Rounded.ttf") {
            let t = std::time::Instant::now();
            let _w = whole(&b).unwrap();
            eprintln!("the icons: ready in {:.2} ms whole", t.elapsed().as_secs_f64() * 1000.0);
        }
    }

    /// a file that isn't a font; a size of nothing
    #[test]
    fn what_cannot_be_read_is_refused() {
        assert!(Font::from_vec(b"not a font at all".to_vec()).is_none());
        assert!(Font::from_vec(Vec::new()).is_none());
        let out = std::process::Command::new("fc-match").args(["-f", "%{file}", "sans"]).output().ok();
        let Some(f) = out.and_then(|o| std::fs::read(String::from_utf8_lossy(&o.stdout).trim()).ok()).and_then(Font::from_vec) else { return };
        assert!(f.rasterize('a', 0.0).1.is_empty() && f.rasterize('a', -3.0).1.is_empty());
        assert!(f.rasterize_indexed(u16::MAX, 14.0).1.is_empty());
        let shared = Font::from_shared(std::sync::Arc::new(f.bytes().to_vec())).unwrap();
        assert!(shared.rasterize('a', 14.0) == f.rasterize('a', 14.0) && f.rasterize_indexed(f.lookup_glyph_index('a'), 14.0) == f.rasterize('a', 14.0));
    }
}
