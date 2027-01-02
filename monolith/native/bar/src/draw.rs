//! The painter every surface uses: tiny-skia straight into the shared-memory buffers, text with
//! fontdue (Monolith's font in its weights, its icon font outlined and filled, the distribution
//! logos, emoji).
//! The buffer is ARGB8888 (B, G, R, A in memory); tiny-skia writes R, G, B, A, so every colour is
//! given with red and blue swapped (`c`). Both are premultiplied, as Wayland wants.

use std::collections::HashMap;

use fontdue::Metrics;
use crate::onefont::Font;
use tiny_skia::{Color, Pixmap, PixmapMut};


/// a colour for this buffer (red and blue swapped)
pub fn c(r: u8, g: u8, b: u8, a: u8) -> Color { Color::from_rgba8(b, g, r, a) }


thread_local! {
    /// text_shadow draws no shadow (a widget being drawn has a shadow of its own)
    pub static TEXT_SHADOW_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// text_shadow's own shadows off while it's kept, as they were after
pub struct TextShadowOff(bool);
impl TextShadowOff { pub fn set(off: bool) -> Self { TextShadowOff(TEXT_SHADOW_OFF.with(|c| c.replace(off))) } }
impl Drop for TextShadowOff { fn drop(&mut self) { let was = self.0; TEXT_SHADOW_OFF.with(|c| c.set(was)); } }

pub struct Painter {
    font: Option<Font>,
    /// all text in the fixed-width font while this is set: its number for plain and for strong words
    one: Option<(u8, u8)>,
    icons: Option<Font>,
    /// Noto Emoji (its one-colour outlines: where there's no colour picture of one)
    emoji: Option<Font>,
    /// Noto Color Emoji's file (its pictures, PNGs in its tables: drawn in colour, as the shell's)
    color_emoji: Option<Vec<u8>>,
    /// each colour emoji at a size, scaled once: its picture, where it sits from the pen, its advance
    emoji_pics: HashMap<(char, u32), Option<(tiny_skia::Pixmap, f32, f32, f32)>>,
    /// the emojis of the emoji menu at a size, the ones joined from several too (flags, families)
    emoji_whole: HashMap<(String, u32), Option<tiny_skia::Pixmap>>,
    /// the text font's heaviest weight (the shell's Font.Black / Bold text)
    bold: Option<Font>,
    /// the text font's semi-bold (the shell's "strong" labels)
    semi: Option<Font>,
    /// the icon font filled (its FILL=1 instance, made with fontTools; in the binary), when first wanted
    filled: Option<Option<Font>>,
    /// Symbols Nerd Font (the distribution logos), loaded when first wanted
    nerd: Option<Option<Font>>,
    /// its ascent and descent per pixel (kept, the font isn't)
    nerd_metrics: Option<(f32, f32)>,
    glyphs: HashMap<(char, u32, u8), (Metrics, Vec<u8>), GlyphHash>,
    /// what the glyphs kept take, about (they were never let go: every size a zoom, a spring or a
    /// drag in the widget editor went through stayed, #23)
    glyph_bytes: usize,
    /// fonts a widget asked for by name (its Font setting): font 16 and up, in the order asked;
    /// (family + weight, the font, its line (ascent, descent per px), the font used when it has no such letter)
    custom: Vec<(String, Option<OwnFont>, (f32, f32), u8)>,
    /// when each of `custom` was last asked for: when they're all taken, the one longest unused
    /// makes room (a 13th font choice fell back for good, the editor keeping it all the same (#123))
    custom_at: Vec<std::time::Instant>,
    /// a font has no such glyph (asked again every frame: not looked for again)
    missing: std::collections::HashSet<(char, u8)>,
    /// a character the text font hasn't (an arrow, another script's letters): the file of the font
    /// fontconfig gives for it, asked once a character (none: drawn as it was, the font's own blank)
    spare: HashMap<char, Option<String>>,
    /// those fonts while text is being written (let go with the others)
    spare_fonts: HashMap<String, SpareFont>,
    /// a search for other fonts running (one at a time)
    spare_busy: bool,
    /// characters whose other font is being found and read on a thread of its own (a big one, a
    /// whole Chinese or Japanese font, took half a second on the drawing thread: everything froze,
    /// the lyrics most): they're left out until it's there, then drawn
    spare_want: Vec<char>,
    spare_asked: std::collections::HashSet<char>,
    /// where each text weight's file is (medium, heaviest, semi-bold): a font let go is read again
    src: [Option<String>; 3],
    /// each font's ascent and descent per px of size, kept while the font itself is let go
    lines: HashMap<u8, (f32, f32)>,
    /// when a font was last wanted (a glyph not drawn before at that size)
    font_used: std::time::Instant,
    /// what the fonts were made for (font_key)
    font_key: String,
    pub colors: crate::palette::Colors,
}

/// a font's ascent and descent per px of size
fn line_of(f: &Font) -> Option<(f32, f32)> { f.horizontal_line_metrics(100.0).map(|m| (m.ascent / 100.0, m.descent / 100.0)) }

fn icon_font() -> Option<Font> {
    // (the Cyberpunk style's icons: the Sharp set, square ends and corners, as the shell's)
    if look().chamfer { if let Some(f) = Font::from_static(include_bytes!("../fonts/MonolithSymbols-Sharp.ttf")) { return Some(f); } }
    std::env::var("MONOLITH_ICON_FONT").ok().and_then(|p| load(&p))
        .or_else(|| Font::from_static(include_bytes!("../fonts/MonolithSymbols-Rounded.ttf")))
}

fn load(path: &str) -> Option<Font> {
    let f = Font::from_vec(std::fs::read(path).ok()?)?;
    // A variable font whose letters come out empty (Google Sans Flex, Material's and Fluid's own
    // font: more variations a glyph than the reader takes, so it gives up on every outline): read
    // again as the plain font it also is, its variations left out. Nothing here draws a font at
    // another weight or width than its own, so nothing is lost.
    if names_letters(&f) && !draws(&f) {
        let mut bytes = f.bytes().to_vec();
        if without_variations(&mut bytes) {
            if let Some(plain) = Font::from_vec(bytes).filter(draws) { return Some(plain); }
        }
    }
    Some(f)
}

/// the font has the letters and digits text is written with (not an icon, symbol or emoji font)
fn names_letters(f: &Font) -> bool { "aZ0".chars().all(|c| f.lookup_glyph_index(c) != 0) }

/// A font file's glyph variations taken out of its table list (the table stays, under a name no
/// reader looks for): true when it had them. One font a file only, not a collection.
fn without_variations(bytes: &mut [u8]) -> bool {
    if bytes.len() < 12 || !matches!(&bytes[..4], [0, 1, 0, 0] | b"true") { return false; }
    let n = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let mut found = false;
    for i in 0..n {
        let at = 12 + i * 16;
        if at + 16 > bytes.len() { break; }
        if &bytes[at..at + 4] == b"gvar" { bytes[at..at + 4].copy_from_slice(b"gva_"); found = true; }
    }
    found
}

/// a character worth looking for in another font: one that's drawn (not a space, a control or a
/// joiner); emoji too, in their plain outline font (only the emoji list has the colour pictures)
/// a character that's there but never seen: a control one, a direction mark, a joiner, a
/// variation selector. An app's text can be full of them (Discord wraps every name and channel in
/// direction marks); written with the text font they came out as its "no such letter" box
pub(crate) fn unseen(ch: char) -> bool {
    let c = ch as u32;
    (ch.is_control() && ch != '\t' && ch != '\n') || c == 0xad || c == 0x61c || c == 0x180e || (0x200b..=0x200f).contains(&c) || (0x202a..=0x202e).contains(&c)
        || (0x2060..=0x206f).contains(&c) || (0xfe00..=0xfe0f).contains(&c) || c == 0xfeff || (0xfff9..=0xfffb).contains(&c) || (0xe0000..=0xe0fff).contains(&c)
}

/// `s` with what can't stand by itself made to: a ring, a square, a diamond meant to go round the
/// letter before it (names on Discord) with no letter there was drawn back over whatever came first,
/// a popup's icon; and the letters that are only a gap (Hangul's filler, the empty Braille cell),
/// which came out as boxes, are spaces
pub fn tidy(s: &str) -> String {
    let mut alone = true;
    s.chars().map(|ch| {
        let c = ch as u32;
        let ch = match c {
            0x3164 | 0x115f | 0x1160 | 0xffa0 | 0x2800 => ' ',
            0x20dd..=0x20e0 | 0x20e2 | 0x20e4 if alone => char::from_u32(STANDING + (c - 0x20dd)).unwrap_or(ch),
            _ => ch,
        };
        if !unseen(ch) { alone = ch.is_whitespace() || (ch as u32) >= STANDING; }
        ch
    }).collect()
}
/// where tidy() puts those marks: private characters, drawn as the mark with room of its own
const STANDING: u32 = 0x10ff00;

fn spare_worth(ch: char) -> bool {
    let c = ch as u32;
    // (emoji too, U+1F000 to U+1FAFF, from a plain outline font (Noto Emoji): they were left out and
    // showed as empty boxes in notifications, song and window titles. Not the skin-tone marks
    // (U+1F3FB-F: a second shape after the emoji) nor the tags and such past U+1FAFF)
    !(ch.is_whitespace() || ch.is_control() || c < 0xa0 || c >= 0x1fb00 || (0x1f3fb..=0x1f3ff).contains(&c) || (0x200b..=0x200f).contains(&c) || (0x2060..=0x206f).contains(&c) || (0xfe00..=0xfe0f).contains(&c) || (0xe000..=0xf8ff).contains(&c))
}

/// A weight's own file beside the font's: the shell's fonts are drawn at the weight their file
/// holds (a variable font's other weights aren't made here), so a family that comes as one
/// variable file is given its Medium, SemiBold and Black as files of their own (Google Sans
/// Flex: monolith/fonts, cut with fontTools' instancer).
fn weight_cut(file: &str, weight: &str) -> Option<String> {
    let name = match weight { "medium" => "Medium", "black" => "Black", "demibold" => "SemiBold", _ => return None };
    let p = std::path::Path::new(file);
    let stem = p.file_stem()?.to_str()?;
    let ext = p.extension()?.to_str()?;
    let cut = p.with_file_name(format!("{stem}-{name}.{ext}")).to_str()?.to_string();
    (std::path::Path::new(&cut).is_file() && writes(&cut)).then_some(cut)
}

/// a character from another font: there, on its way (being read on a thread), or none has it
enum Spare { Got((Metrics, Vec<u8>)), Wait, None }

/// Another font, for the letters the shell's own hasn't: its file as it is, a letter's outline
/// read out of it only when that letter is drawn. (fontdue took every glyph of a font in at
/// once: for a CJK font's 65,000 that was 350 MB and half a second, to write the four letters of
/// a song's name. The text fonts are read a letter at a time too now (onefont), with fontdue's
/// own arithmetic; this one cuts curves for the size asked, and is kept as it draws)
pub struct SpareFont { bytes: Vec<u8> }
impl SpareFont {
    pub fn read(path: &str) -> Option<SpareFont> {
        let f = SpareFont { bytes: std::fs::read(path).ok()? };
        f.face().map(|_| ())?;
        Some(f)
    }
    fn face(&self) -> Option<ttf_parser::Face<'_>> { ttf_parser::Face::parse(&self.bytes, 0).ok() }
    /// the font has this letter
    pub fn has(&self, ch: char) -> bool { self.face().and_then(|f| f.glyph_index(ch)).is_some_and(|g| g.0 != 0) }
    /// how many glyphs the font has
    fn glyphs(&self) -> usize { self.face().map_or(0, |f| f.number_of_glyphs() as usize) }
    /// how far the pen moves on after the letter at `px` (0: it hasn't the letter)
    pub fn advance(&self, ch: char, px: f32) -> f32 {
        self.face().and_then(|f| { let g = f.glyph_index(ch)?; Some(f.glyph_hor_advance(g)? as f32 * px / f.units_per_em() as f32) }).unwrap_or(0.0)
    }
    /// a line's ascent and descent (negative), per px of size
    pub fn line(&self) -> Option<(f32, f32)> {
        let f = self.face()?;
        let u = f.units_per_em() as f32;
        (u > 0.0).then(|| (f.ascender() as f32 / u, f.descender() as f32 / u))
    }
    /// the letter's picture at `px` (as the text fonts give theirs: where its box is from the pen
    /// and the baseline, how far the pen moves on, and how much of each dot it covers). A letter
    /// with nothing to draw (a space; one that's a colour picture only) comes without a picture,
    /// its step alone; None: the font hasn't the letter
    pub fn rasterize(&self, ch: char, px: f32) -> Option<(Metrics, Vec<u8>)> {
        // (the outline as straight pieces, at the size asked, y still going up)
        struct Out { s: f32, at: (f32, f32), from: (f32, f32), lines: Vec<((f32, f32), (f32, f32))> }
        impl Out {
            fn to(&mut self, p: (f32, f32)) { self.lines.push((self.at, p)); self.at = p; }
        }
        impl ttf_parser::OutlineBuilder for Out {
            fn move_to(&mut self, x: f32, y: f32) { self.at = (x * self.s, y * self.s); self.from = self.at; }
            fn line_to(&mut self, x: f32, y: f32) { self.to((x * self.s, y * self.s)); }
            fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
                let (p0, p1, p2) = (self.at, (x1 * self.s, y1 * self.s), (x * self.s, y * self.s));
                // (as many pieces as keep the bend within a tenth of a dot)
                let dev = ((p0.0 - 2.0 * p1.0 + p2.0).powi(2) + (p0.1 - 2.0 * p1.1 + p2.1).powi(2)).sqrt();
                let n = ((dev * 2.5).sqrt().ceil() as usize).clamp(1, 256);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    self.to((u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0, u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1));
                }
            }
            fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
                let (p0, p1, p2, p3) = (self.at, (x1 * self.s, y1 * self.s), (x2 * self.s, y2 * self.s), (x * self.s, y * self.s));
                let d = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| ((a.0 - 2.0 * b.0 + c.0).powi(2) + (a.1 - 2.0 * b.1 + c.1).powi(2)).sqrt();
                let dev = d(p0, p1, p2).max(d(p1, p2, p3));
                let n = ((dev * 7.5).sqrt().ceil() as usize).clamp(1, 256);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    self.to((a * p0.0 + b * p1.0 + c * p2.0 + e * p3.0, a * p0.1 + b * p1.1 + c * p2.1 + e * p3.1));
                }
            }
            fn close(&mut self) { if self.at != self.from { let f = self.from; self.to(f); } }
        }
        let face = self.face()?;
        let g = face.glyph_index(ch).filter(|g| g.0 != 0)?;
        let s = px / face.units_per_em() as f32;
        let step = face.glyph_hor_advance(g).unwrap_or(0) as f32 * s;
        let blank = || Some((Metrics { xmin: 0, ymin: 0, width: 0, height: 0, advance_width: step, advance_height: 0.0, bounds: fontdue::OutlineBounds { xmin: 0.0, ymin: 0.0, width: 0.0, height: 0.0 } }, Vec::new()));
        let mut out = Out { s, at: (0.0, 0.0), from: (0.0, 0.0), lines: Vec::new() };
        if face.outline_glyph(g, &mut out).is_none() || out.lines.is_empty() { return blank(); }
        // (the box of what's really drawn: the one the font says for itself may be wrong)
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for (a, b) in &out.lines { for p in [a, b] { lo = (lo.0.min(p.0), lo.1.min(p.1)); hi = (hi.0.max(p.0), hi.1.max(p.1)); } }
        if !(lo.0.is_finite() && lo.1.is_finite() && hi.0.is_finite() && hi.1.is_finite()) { return blank(); }
        let (x0, y0, x1, y1) = (lo.0.floor(), lo.1.floor(), hi.0.ceil(), hi.1.ceil());
        let (w, h) = ((x1 - x0) as i64, (y1 - y0) as i64);
        // (a box no letter has: a broken outline isn't given a picture of megabytes)
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 { return blank(); }
        let (w, h) = (w as usize, h as usize);
        // (How much of each dot the outline covers, exactly: every piece adds what lies to its
        // right to the dots it crosses, signed by its way up or down, and a running sum along the
        // picture then fills the inside. As the text fonts' reader does it, so a letter from here
        // sits beside theirs without looking another weight)
        let mut acc = vec![0f32; w * h + 4];
        let mut add = |i: usize, v: f32| if let Some(c) = acc.get_mut(i) { *c += v; };
        for (a, b) in &out.lines {
            // (to the picture: its left edge at 0, y going down from its top; kept inside it)
            let turn = |p: &(f32, f32)| ((p.0 - x0).clamp(0.0, w as f32), (y1 - p.1).clamp(0.0, h as f32));
            let (p0, p1) = (turn(a), turn(b));
            if p0.1 == p1.1 { continue; }
            let (dir, p0, p1) = if p0.1 < p1.1 { (1.0f32, p0, p1) } else { (-1.0f32, p1, p0) };
            let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
            let mut x = p0.0;
            for y in (p0.1 as usize)..h.min(p1.1.ceil() as usize) {
                let row = y * w;
                let dy = ((y + 1) as f32).min(p1.1) - (y as f32).max(p0.1);
                let xnext = x + dxdy * dy;
                let d = dy * dir;
                let (xa, xb) = if x < xnext { (x, xnext) } else { (xnext, x) };
                let (xaf, xbc) = (xa.floor(), xb.ceil());
                let (xai, xbi) = (xaf as usize, xbc as usize);
                if xbi <= xai + 1 {
                    let xm = 0.5 * (x + xnext) - xaf;
                    add(row + xai, d - d * xm);
                    add(row + xai + 1, d * xm);
                } else {
                    let r = 1.0 / (xb - xa);
                    let f0 = xa - xaf;
                    let a0 = 0.5 * r * (1.0 - f0) * (1.0 - f0);
                    let f1 = xb - xbc + 1.0;
                    let am = 0.5 * r * f1 * f1;
                    add(row + xai, d * a0);
                    if xbi == xai + 2 {
                        add(row + xai + 1, d * (1.0 - a0 - am));
                    } else {
                        let a1 = r * (1.5 - f0);
                        add(row + xai + 1, d * (a1 - a0));
                        for xi in xai + 2..xbi - 1 { add(row + xi, d * r); }
                        let a2 = a1 + (xbi - xai - 3) as f32 * r;
                        add(row + xbi - 1, d * (1.0 - a2 - am));
                    }
                    add(row + xbi, d * am);
                }
                x = xnext;
            }
        }
        let mut sum = 0f32;
        let bits: Vec<u8> = acc[..w * h].iter().map(|v| { sum += v; (sum.abs().min(1.0) * 255.0 + 0.5) as u8 }).collect();
        let m = Metrics {
            xmin: x0 as i32, ymin: y0 as i32, width: w, height: h, advance_width: step, advance_height: 0.0,
            bounds: fontdue::OutlineBounds { xmin: lo.0, ymin: lo.1, width: hi.0 - lo.0, height: hi.1 - lo.1 },
        };
        Some((m, bits))
    }
}

/// A widget's own font (its Font setting; a terminal's): drawn as the text fonts are (Whole), or,
/// a font of thousands of glyphs (a Nerd Font's 10,000, a CJK one's 65,000), with the other
/// fonts' reader (Lazy), as it has been since they were first read letter by letter. Both keep
/// the file's bytes and nothing else
pub(crate) enum OwnFont { Whole(Font), Lazy(SpareFont) }
/// (more glyphs than this: letter by letter. The fonts text is written with have fewer, and are
/// drawn as they always were)
const LAZY_GLYPHS: usize = 4000;
impl OwnFont {
    /// the font at `path`, if text can be written with it
    fn read(path: &str) -> Option<OwnFont> {
        if let Some(l) = SpareFont::read(path).filter(|l| l.glyphs() > LAZY_GLYPHS) {
            let writes = l.line().is_some() && "aZ0".chars().all(|c| l.rasterize(c, 24.0).is_some_and(|(m, bmp)| m.width >= 4 && m.height >= 4 && m.advance_width > 2.0 && bmp.iter().filter(|v| **v > 96).count() >= 12));
            if writes { return Some(OwnFont::Lazy(l)); }
        }
        load(path).filter(draws).map(OwnFont::Whole)
    }
    fn rasterize(&self, ch: char, px: f32) -> Option<(Metrics, Vec<u8>)> {
        match self { OwnFont::Whole(f) => (f.lookup_glyph_index(ch) != 0).then(|| f.rasterize(ch, px)), OwnFont::Lazy(f) => f.rasterize(ch, px) }
    }
    fn advance(&self, ch: char, px: f32) -> f32 { match self { OwnFont::Whole(f) => f.advance(ch, px), OwnFont::Lazy(f) => f.advance(ch, px) } }
    /// a line's ascent and descent (negative), per px of size
    fn line(&self) -> Option<(f32, f32)> {
        match self { OwnFont::Whole(f) => f.horizontal_line_metrics(100.0).map(|m| (m.ascent / 100.0, m.descent / 100.0)), OwnFont::Lazy(f) => f.line() }
    }
}

/// for each character, the font fontconfig has for it (not one of `own`), and each of those fonts
/// read: run on a thread of its own (fontconfig is asked letter by letter, a CJK font's file is
/// tens of megabytes)
/// (`have`: the other fonts read already, not read again)
pub fn find_spares(chars: &[char], own: &[String], have: &[String]) -> (Vec<(char, Option<String>)>, Vec<(String, SpareFont)>) {
    let mut found = Vec::new();
    let mut fonts: Vec<(String, SpareFont)> = Vec::new();
    // (letters first: a word's font is one fontconfig has for its letters, not for an arrow)
    let mut chars = chars.to_vec();
    chars.sort_by_key(|c| !c.is_alphabetic());
    for ch in chars {
        // (the font just read for the letter before has this one too. Each was asked of fontconfig on
        // its own: sixty times for a menu in Russian, its words missing for a second or more (#135))
        if let Some(f) = fonts.iter().find(|f| f.1.has(ch)) { found.push((ch, Some(f.0.clone()))); continue; }
        let mut file = font_file(&format!(":charset={:x}:weight=medium", ch as u32)).filter(|f| !own.contains(f));
        if let Some(f) = file.clone() {
            if !have.contains(&f) && !fonts.iter().any(|x| x.0 == f) {
                match SpareFont::read(&f) { Some(font) => fonts.push((f, font)), None => file = None }
            }
        }
        found.push((ch, file));
    }
    (found, fonts)
}

/// the logos' font file: asked of fontconfig once (found; not found, it's asked again: it may be
/// installed since)
fn nerd_file() -> Option<String> {
    static FILE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let mut f = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if f.is_none() { *f = font_file("Symbols Nerd Font Mono"); }
    f.clone()
}

/// where a logo's picture is kept between runs: ~/.cache/monolith/logo-glyphs, a file for the
/// font's file as it is now (its size and date: another font, another picture), the logo and
/// its size
fn logo_file(font: &str, ch: char, px: f32) -> Option<std::path::PathBuf> {
    let m = std::fs::metadata(font).ok()?;
    let when = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mut h: u64 = 0xcbf29ce484222325;
    for b in font.bytes().chain(m.len().to_le_bytes()).chain(when.to_le_bytes()).chain((ch as u32).to_le_bytes()).chain(px.to_bits().to_le_bytes()) { h = (h ^ b as u64).wrapping_mul(0x100000001b3); }
    let home = std::env::var("HOME").ok().filter(|h| !h.is_empty())?;
    Some(std::path::PathBuf::from(format!("{home}/.cache/monolith/logo-glyphs/{h:016x}")))
}

/// a logo's picture as kept on disk, with its font's line (ascent, descent a px): `Some((None, …))`
/// = the font has no such logo; `None` = not kept (or not readable as one: drawn again)
#[allow(clippy::type_complexity)]
fn logo_kept(font: &str, ch: char, px: f32) -> Option<(Option<(Metrics, Vec<u8>)>, Option<(f32, f32)>)> {
    let b = std::fs::read(logo_file(font, ch, px)?).ok()?;
    if b.len() < 56 || &b[..4] != b"MLG1" { return None; }
    let i = |at: usize| i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let f = |at: usize| f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let line = (b[5] == 1).then(|| (f(8), f(12))).filter(|l| l.0.is_finite() && l.1.is_finite());
    if b[4] == 0 { return Some((None, line)); }
    let (w, h) = (i(24) as usize, i(28) as usize);
    if w > 4096 || h > 4096 || b.len() != 56 + w * h { return None; }
    let m = Metrics { xmin: i(16), ymin: i(20), width: w, height: h, advance_width: f(32), advance_height: f(36),
        bounds: fontdue::OutlineBounds { xmin: f(40), ymin: f(44), width: f(48), height: f(52) } };
    Some((Some((m, b[56..].to_vec())), line))
}

/// a logo's picture written for the next time (None: the font hasn't it). Written whole under
/// another name and moved in place, so a half-written one is never read
fn logo_keep(font: &str, ch: char, px: f32, g: Option<&(Metrics, Vec<u8>)>, line: Option<(f32, f32)>) {
    let Some(file) = logo_file(font, ch, px) else { return };
    let Some(dir) = file.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() { return; }
    let mut b = Vec::with_capacity(56 + g.map_or(0, |g| g.1.len()));
    b.extend_from_slice(b"MLG1");
    b.push(g.is_some() as u8); b.push(line.is_some() as u8); b.extend_from_slice(&[0, 0]);
    let line = line.unwrap_or((0.0, 0.0));
    b.extend_from_slice(&line.0.to_le_bytes()); b.extend_from_slice(&line.1.to_le_bytes());
    match g {
        Some((m, bits)) => {
            if bits.len() != m.width * m.height { return; }
            for v in [m.xmin, m.ymin, m.width as i32, m.height as i32] { b.extend_from_slice(&v.to_le_bytes()); }
            for v in [m.advance_width, m.advance_height, m.bounds.xmin, m.bounds.ymin, m.bounds.width, m.bounds.height] { b.extend_from_slice(&v.to_le_bytes()); }
            b.extend_from_slice(bits);
        }
        None => b.resize(56, 0),
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &b).is_ok() && std::fs::rename(&tmp, &file).is_err() { let _ = std::fs::remove_file(&tmp); }
}

/// the file of a font family (fontconfig's pick)
fn font_file(family: &str) -> Option<String> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}", family]).output().ok()?;
    let f = String::from_utf8(out.stdout).ok()?;
    (!f.is_empty()).then_some(f)
}

/// Which font families the widgets' Font menu can offer: one is left out once it's known its file
/// isn't one this program can draw with (as font_k checks: it fell back to the look's own unsaid,
/// though the menu offered it (#125)). Checked off to the side, a family at a time
static FAMILY_OK: std::sync::Mutex<Option<HashMap<String, bool>>> = std::sync::Mutex::new(None);
pub fn family_usable(family: &str) -> Option<bool> { FAMILY_OK.lock().ok()?.as_ref()?.get(family).copied() }
pub fn check_families(list: Vec<String>) {
    std::thread::spawn(move || {
        for f in list {
            if family_usable(&f).is_some() { continue; }
            let ok = font_installed(&f) && font_file(&format!("{f}:weight=black")).is_some_and(|p| OwnFont::read(&p).is_some());
            if let Ok(mut m) = FAMILY_OK.lock() { m.get_or_insert_with(HashMap::new).insert(f, ok); }
        }
    });
}

// ── a font's name in its own font (the font lists show each font as it looks) ──

/// a font's name written in that font: how much of each dot it covers, its size, its line
/// (ascent and descent, the descent negative, in dots)
pub struct NamePic { pub w: u32, pub h: u32, pub a: Vec<u8>, pub asc: f32, pub desc: f32 }
type NameKey = (String, u32);
/// the pictures made (None: that font can't write its own name: a symbols font, letters missing)
static NAMES: std::sync::Mutex<Option<HashMap<NameKey, Option<std::sync::Arc<NamePic>>>>> = std::sync::Mutex::new(None);
/// the ones asked for and not made yet (the last asked first: the rows on screen now)
static NAMES_WANT: std::sync::Mutex<Vec<NameKey>> = std::sync::Mutex::new(Vec::new());
static NAMES_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// goes up each time some are ready (the lists that show them are drawn again)
pub static NAMES_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the shell told some are ready
pub static NAMES_READY: std::sync::OnceLock<calloop::channel::Sender<()>> = std::sync::OnceLock::new();

/// `family`'s name in its own font at `px` (dots): Some(Some) ready, Some(None) it can't be
/// (written in the shell's font then), None being made (asked for now; written in the shell's
/// font till it's there). Made on a thread of their own, a font at a time: a list of a hundred
/// fonts opened at once read none of them on the drawing thread, and only the rows shown are made
pub fn name_pic(family: &str, px: f32) -> Option<Option<std::sync::Arc<NamePic>>> {
    let key = (family.to_string(), (px * 4.0).round() as u32);
    NAMES_ASKED.store(since_start(), std::sync::atomic::Ordering::Relaxed);
    if let Some(got) = NAMES.lock().ok()?.as_ref().and_then(|m| m.get(&key)) { return Some(got.clone()); }
    if let Ok(mut w) = NAMES_WANT.lock() {
        if let Some(i) = w.iter().position(|k| *k == key) { let k = w.remove(i); w.push(k); } else { w.push(key); }
        // (scrolled past fast: the oldest wishes dropped, they're asked again when shown)
        if w.len() > 48 { w.remove(0); }
    }
    if !NAMES_BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) { std::thread::spawn(names_work); }
    None
}

/// seconds since the shell started (for the "last asked" notes)
fn since_start() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs() + 1
}
/// when a font's name was last asked for (0: never)
static NAMES_ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The fonts' names let go two minutes after a font list was last shown (up to 6 MB of them,
/// kept for the rest of the session once a list had been scrolled through); a list opened again
/// writes them again as its rows are shown. Asked once a second (`open`: Settings or the widget
/// editor is up, where the lists are: a list left open and still keeps its names)
pub fn names_idle(open: bool) {
    use std::sync::atomic::Ordering;
    if open { if NAMES_ASKED.load(Ordering::Relaxed) != 0 { NAMES_ASKED.store(since_start(), Ordering::Relaxed); } return; }
    let asked = NAMES_ASKED.load(Ordering::Relaxed);
    if asked == 0 || since_start().saturating_sub(asked) < 120 || NAMES_BUSY.load(Ordering::SeqCst) { return; }
    NAMES_ASKED.store(0, Ordering::Relaxed);
    let had = NAMES.lock().ok().and_then(|mut m| m.take()).is_some_and(|m| !m.is_empty());
    if had {
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}
/// how many names are kept, and their bytes (for `debug mem`)
pub fn names_kept() -> (usize, usize) {
    NAMES.lock().ok().and_then(|m| m.as_ref().map(|m| (m.len(), m.values().flatten().map(|p| p.a.len() + 64).sum()))).unwrap_or((0, 0))
}
/// the letters' pictures kept: how many, their bytes (noted once a second, for `debug mem`)
pub static GLYPHS_KEPT: [std::sync::atomic::AtomicUsize; 2] = [std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0)];

fn names_work() {
    use std::sync::atomic::Ordering;
    let mut told = std::time::Instant::now();
    loop {
        let next = NAMES_WANT.lock().ok().and_then(|mut w| w.pop());
        let Some(key) = next else {
            // (nothing left: done, unless one was asked for just now)
            NAMES_BUSY.store(false, Ordering::SeqCst);
            if NAMES_WANT.lock().map_or(true, |w| w.is_empty()) || NAMES_BUSY.swap(true, Ordering::SeqCst) {
                // (the font files read on the way given back: a CJK one is tens of megabytes;
                // glibc only: FreeBSD, OpenBSD and musl have no malloc_trim)
                #[cfg(target_env = "gnu")]
                unsafe { libc::malloc_trim(0); }
                break;
            }
            continue;
        };
        let pic = make_name_pic(&key.0, key.1 as f32 / 4.0).map(std::sync::Arc::new);
        if let Ok(mut m) = NAMES.lock() {
            let m = m.get_or_insert_with(HashMap::new);
            // (a few hundred at most: ~10 kB each)
            if m.len() > 600 { m.clear(); }
            m.insert(key, pic);
        }
        NAMES_GEN.fetch_add(1, Ordering::SeqCst);
        // (the list drawn again when all asked for are there, or every tenth of a second meanwhile)
        let last = NAMES_WANT.lock().map_or(true, |w| w.is_empty());
        if last || told.elapsed().as_millis() >= 100 { told = std::time::Instant::now(); if let Some(tx) = NAMES_READY.get() { let _ = tx.send(()); } }
    }
}

fn make_name_pic(family: &str, px: f32) -> Option<NamePic> {
    // (fontconfig answers any name with some font: only the family itself counts)
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{family}", &format!("{family}:weight=medium")]).output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).to_string();
    let (file, fams) = t.split_once('\n')?;
    if !fams.split(',').any(|n| n.trim().eq_ignore_ascii_case(family)) { return None; }
    let f = OwnFont::read(file)?;
    let (asc, desc) = f.line()?;
    let (asc, desc) = ((asc * px).clamp(px * 0.5, px * 1.4), (desc * px).clamp(-px * 0.6, 0.0));
    let mut parts = Vec::new();
    let mut x = 1.0f32;
    for ch in family.chars().take(60) {
        if ch.is_whitespace() { x += f.advance(' ', px).max(px * 0.25); continue; }
        // (a letter of its name it hasn't: not written in it at all)
        let (m, bmp) = f.rasterize(ch, px)?;
        parts.push((x, m, bmp));
        x += m.advance_width;
    }
    let (w, h) = ((x.ceil() as u32 + 2).min(900), (asc - desc).ceil() as u32 + 2);
    let base = asc.ceil() as i32 + 1;
    let mut a = vec![0u8; (w * h) as usize];
    let mut ink = 0usize;
    for (gx, m, bmp) in parts {
        let (x0, y0) = ((gx + m.xmin as f32).round() as i32, base - m.height as i32 - m.ymin);
        for r in 0..m.height as i32 {
            let y = y0 + r;
            if y < 0 || y >= h as i32 { continue; }
            for c in 0..m.width as i32 {
                let xx = x0 + c;
                if xx < 0 || xx >= w as i32 { continue; }
                let v = bmp[(r as usize) * m.width + c as usize];
                if v > 96 { ink += 1; }
                let i = (y as u32 * w + xx as u32) as usize;
                a[i] = a[i].max(v);
            }
        }
    }
    // (letters that leave no ink: pictures or bitmaps this program doesn't read)
    if ink < 12 { return None; }
    Some(NamePic { w, h, a, asc: base as f32, desc: base as f32 - h as f32 })
}

/// a name's picture written at `x` (its left), its line's middle at `mid` (dots, as text_k), no
/// wider than `room`: what's past it fades out
pub fn put_name(pm: &mut PixmapMut, pic: &NamePic, x: f32, mid: f32, col: Color, room: f32) {
    let top = (mid + (pic.asc + pic.desc) / 2.0).round() as i32 - pic.asc as i32;
    let x0 = x.round() as i32;
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let cp = col.premultiply().to_color_u8();
    let src = [cp.red() as u32, cp.green() as u32, cp.blue() as u32, cp.alpha() as u32];
    let shown = (pic.w as f32).min(room.max(0.0));
    let fade = if (pic.w as f32) > room { (room * 0.15).clamp(4.0, 24.0) } else { 0.0 };
    let data = pm.data_mut();
    for r in 0..pic.h as i32 {
        let y = top + r;
        if y < 0 || y >= h { continue; }
        for c in 0..shown as i32 {
            let xx = x0 + c;
            if xx < 0 || xx >= w { continue; }
            let mut cov = pic.a[(r as u32 * pic.w + c as u32) as usize] as u32;
            if cov == 0 { continue; }
            if fade > 0.0 { let left = shown - c as f32; if left < fade { cov = (cov as f32 * (left / fade).max(0.0)) as u32; } }
            let a = cov * src[3] / 255;
            let i = ((y * w + xx) * 4) as usize;
            for k in 0..4 { data[i + k] = (src[k] * cov / 255 + data[i + k] as u32 * (255 - a) / 255) as u8; }
        }
    }
}

/// a font file text can be written with: one this program reads (TrueType or OpenType: not a
/// Type 1 font, not a bitmap one) that has letters and digits (not a symbols or emoji font)
fn writes(path: &str) -> bool { load(path).is_some_and(|f| draws(&f)) }

/// A font really puts letters on the screen: it has them, and drawing one leaves ink. (A font can
/// name every letter and still draw none of them: one whose shapes are pictures or bitmaps, or
/// kept in a form this program doesn't read. Its file was taken as fine, and every word was blank.)
fn draws(f: &Font) -> bool {
    line_of(f).is_some() && names_letters(f) && "aZ0".chars().all(|c| {
        let (m, bmp) = f.rasterize(c, 24.0);
        m.width >= 4 && m.height >= 4 && m.advance_width > 2.0 && bmp.iter().filter(|v| **v > 96).count() >= 12
    })
}

/// the families asked after the font that's wanted, in turn: the system's sans, then ones a
/// desktop usually has (JetBrains Mono comes with Monolith's installer)
const TEXT_FALLBACKS: [&str; 12] = ["sans-serif", "JetBrains Mono", "Noto Sans", "DejaVu Sans", "Liberation Sans", "Cantarell", "Adwaita Sans", "Inter", "Roboto", "Ubuntu", "Open Sans", "monospace"];

/// The text font's file at a weight: the font that's wanted when its file can be written with,
/// else the first of the usual ones that can, else any font on the system that can. (fontconfig
/// answers every name with some file, and the system's default sans may be one this program
/// can't read, a Type 1 or bitmap font, or one with no letters: the whole shell was then drawn
/// without a word in it.)
fn text_font_file(wanted: &str, weight: &str) -> Option<String> {
    let mut tried: Vec<String> = Vec::new();
    for fam in std::iter::once(wanted).chain(TEXT_FALLBACKS) {
        let Some(f) = font_file(&format!("{fam}:weight={weight}")) else { continue };
        if tried.contains(&f) { continue; }
        if writes(&f) {
            if !tried.is_empty() { font_note(&format!("\"{wanted}\" is {} here, which can't be used for text; using {f}", tried[0])); }
            return Some(weight_cut(&f, weight).unwrap_or(f));
        }
        tried.push(f);
    }
    let f = any_text_font();
    match &f {
        Some(f) => font_note(&format!("no usual text font can be used here (\"{wanted}\" is {}); using {f}", tried.first().map_or("not found", |t| t.as_str()))),
        None => font_note("no font on this system can be used for text: install one (JetBrains Mono, Noto Sans, DejaVu Sans)"),
    }
    f
}

/// said once in the shell's log
fn font_note(what: &str) {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.iter().any(|s| s == what) { eprintln!("text font: {what}"); said.push(what.to_string()); }
}

/// any font on the system text can be written with (looked for once): fontconfig's list, and the
/// usual folders themselves when it has none (fontconfig's tools not installed); plain upright
/// ones first, the huge East Asian collections last
fn any_text_font() -> Option<String> {
    static FOUND: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| {
        let mut files: Vec<String> = std::process::Command::new("fc-list").args([":", "file"]).output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().trim_end_matches(':').to_string()).filter(|f| !f.is_empty()).collect()).unwrap_or_default();
        if files.is_empty() {
            let home = std::env::var("HOME").unwrap_or_default();
            let mut dirs = vec![std::path::PathBuf::from("/usr/share/fonts"), "/usr/local/share/fonts".into(), format!("{home}/.local/share/fonts").into(), format!("{home}/.fonts").into()];
            // (NixOS: no /usr; the system's fonts are under its profile's share folder)
            for d in std::env::var("XDG_DATA_DIRS").unwrap_or_default().split(':').filter(|d| !d.is_empty() && !d.starts_with("/usr")) {
                dirs.push(format!("{d}/fonts").into());
                dirs.push(format!("{d}/X11/fonts").into());
            }
            let mut seen = 0;
            while let Some(d) = dirs.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    seen += 1;
                    if seen > 20000 { break; }
                    let p = e.path();
                    if p.is_dir() { dirs.push(p); } else if let Some(s) = p.to_str() { files.push(s.to_string()); }
                }
            }
        }
        files.retain(|f| { let l = f.to_ascii_lowercase(); l.ends_with(".ttf") || l.ends_with(".otf") || l.ends_with(".ttc") });
        files.sort();
        files.dedup();
        let rank = |f: &String| {
            let l = f.rsplit('/').next().unwrap_or(f).to_ascii_lowercase();
            let mut r = 0;
            if l.ends_with(".ttc") { r += 8; }
            if ["italic", "oblique", "condensed", "narrow"].iter().any(|w| l.contains(w)) { r += 4; }
            if ["bold", "black", "thin", "light", "heavy"].iter().any(|w| l.contains(w)) { r += 2; }
            if !(l.contains("regular") || l.contains("medium") || l.contains("sans")) { r += 1; }
            // (a plain sans before the rest: what the shell asks for when you've picked nothing)
            if !(l.contains("sans") && !l.contains("mono")) { r += 1; }
            r
        };
        files.sort_by_key(rank);
        files.into_iter().take(400).find(|f| writes(f))
    }).clone()
}

/// whether there's a font to write with at all, and which file (`monolith-bar check`)
pub fn text_font_now() -> Option<String> { text_font_file(&shell_font(), "medium") }

/// Noto Emoji's one-colour file (fontconfig's pick for the name is the colour one)
/// A colour emoji font's file: Noto's, else any other there is. One with pictures in it: Fedora's
/// Noto (and others now) has its emojis as shapes and gradients (COLR) instead, which aren't drawn
/// here, and the emoji menu was empty with it. Monolith brings one that has them (fonts/)
fn color_emoji_file() -> Option<String> {
    let list = |what: &str| std::process::Command::new("fc-list").args([what, "file"]).output().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().trim_end_matches(':').to_string()).filter(|f| !f.is_empty()).collect::<Vec<_>>()).unwrap_or_default();
    list("Noto Color Emoji").into_iter().find(|f| has_pictures(f)).or_else(|| list(":lang=und-zsye").into_iter().find(|f| has_pictures(f)))
}
/// a font file whose signs are pictures (its table says CBDT or sbix)
fn has_pictures(file: &str) -> bool {
    use std::io::Read;
    let mut b = Vec::new();
    let Ok(f) = std::fs::File::open(file) else { return false };
    if f.take(4096).read_to_end(&mut b).is_err() { return false; }
    pictures_in(&b)
}
fn pictures_in(b: &[u8]) -> bool {
    if b.len() < 12 || &b[..4] == b"ttcf" { return false; }
    let n = u16::from_be_bytes([b[4], b[5]]) as usize;
    b[12..].chunks_exact(16).take(n).any(|t| matches!(&t[..4], b"CBDT" | b"sbix"))
}
#[cfg(test)]
mod tidy_test {
    use super::tidy;
    #[test]
    fn marks_alone_get_room_of_their_own() {
        // (a diamond round nothing; one round its letter stays there; the filler is a space)
        let t = tidy("\u{20df}");
        assert_eq!((t.chars().count(), t.contains('\u{20df}')), (1, false));
        assert_eq!(tidy("ry\u{20df}"), "ry\u{20df}");
        assert!(tidy("\u{3164}\u{2800}").trim().is_empty());
        for s in ["apollo", "\u{1d4ea}\u{1d4f9}", "e\u{301}t\u{e9}", "1\u{20e3}", "\u{2764}\u{fe0f}"] { assert_eq!(tidy(s), s); }
    }
}
#[cfg(test)]
mod emoji_font_test {
    // (Fedora's Noto Color Emoji has no pictures in it: another one is looked for)
    #[test]
    fn only_one_with_pictures() {
        let font = |tables: &[&[u8; 4]]| { let mut b = vec![0u8, 1, 0, 0, 0, tables.len() as u8, 0, 0, 0, 0, 0, 0]; for t in tables { b.extend_from_slice(*t); b.extend_from_slice(&[0; 12]); } b };
        assert!(super::pictures_in(&font(&[b"CBDT", b"CBLC", b"cmap"])));
        assert!(super::pictures_in(&font(&[b"cmap", b"sbix"])));
        assert!(!super::pictures_in(&font(&[b"COLR", b"CPAL", b"cmap"])));
        assert!(!super::pictures_in(b"short"));
        // (the one Monolith brings)
        let own = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts/NotoColorEmoji.ttf");
        assert!(super::has_pictures(&own.to_string_lossy()));
    }
}

fn emoji_file() -> Option<String> {
    let out = std::process::Command::new("fc-list").args(["Noto Emoji", "file"]).output().ok()?;
    let files: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().trim_end_matches(':').to_string()).filter(|f| !f.contains("Color")).collect();
    files.iter().find(|f| f.contains("Regular")).or(files.first()).cloned()
}

/// Monolith's text font (Settings → Theme → Font), else the system's sans
fn shell_font() -> String {
    std::fs::read_to_string(crate::settings::path()).ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["theme"]["font"].as_str().map(String::from))
        .filter(|f| !f.is_empty())
        // (none of yours: the style's own, when it's installed (Cyberpunk's Rajdhani, Fluid's Google
        // Sans Flex), as the shell's Theme.font)
        .or_else(|| style_now()["font"].as_str().filter(|f| !f.is_empty() && font_installed(f)).map(String::from))
        .unwrap_or_else(|| "sans-serif".into())
}

/// a font family installed (for a profile's fonts: Settings says which aren't)
pub fn font_there(family: &str) -> bool { font_installed(family) }
/// a font family installed (fontconfig knows it by that name)
pub fn font_installed(family: &str) -> bool {
    std::process::Command::new("fc-list").arg(format!("{family}:")).arg("family").output().ok()
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split(',').any(|n| n.trim().eq_ignore_ascii_case(family))))
}

/// what the fonts in use depend on: your font, the style (its own font, Cyberpunk's sharp icons)
fn font_key() -> String {
    let v = crate::settings::current();
    format!("{}|{}|{}", v["theme"]["font"], v["theme"]["style"], look().chamfer)
}

/// the colour font's glyph for an emoji of several signs: its glyphs joined as the font says
/// (a flag's two letters, faces with "in clouds", families). None when it doesn't join them all
fn emoji_glyph(face: &ttf_parser::Face, s: &str) -> Option<ttf_parser::GlyphId> {
    use ttf_parser::gsub::SubstitutionSubtable as Sub;
    let mut g: Vec<ttf_parser::GlyphId> = s.chars().filter(|c| *c != '\u{fe0f}').map(|c| face.glyph_index(c)).collect::<Option<_>>()?;
    if g.len() > 1 {
        let gsub = face.tables().gsub?;
        for lookup in gsub.lookups {
            for st in lookup.subtables.into_iter::<Sub>() {
                let Sub::Ligature(l) = st else { continue };
                let mut i = 0;
                while i < g.len() {
                    if let Some(set) = l.coverage.get(g[i]).and_then(|c| l.ligature_sets.get(c)) {
                        if let Some(lig) = set.into_iter().find(|lig| g[i + 1..].len() >= lig.components.len() as usize && lig.components.into_iter().zip(&g[i + 1..]).all(|(a, b)| a == *b)) {
                            let n = lig.components.len() as usize;
                            g.splice(i..=i + n, [lig.glyph]);
                        }
                    }
                    i += 1;
                }
            }
            if g.len() == 1 { break; }
        }
    }
    (g.len() == 1).then(|| g[0])
}

/// a glyph's picture from the colour font at `px`: the picture, its left and top from the pen and
/// the baseline, how far the pen moves on
fn emoji_raster(face: &ttf_parser::Face, gid: ttf_parser::GlyphId, px: f32) -> Option<(tiny_skia::Pixmap, f32, f32, f32)> {
    let img = face.glyph_raster_image(gid, (px * 2.0).max(16.0) as u16)?;
    if img.format != ttf_parser::RasterImageFormat::PNG { return None; }
    // (Noto's pictures are palette PNGs: expanded to full colour, 8 bits)
    let mut dec = png::Decoder::new(std::io::Cursor::new(img.data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0u8; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    // (to the canvases' order, blue first, and premultiplied)
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    match info.color_type {
        png::ColorType::Rgba => for c in buf[..(w * h * 4) as usize].chunks_exact(4) { let a = c[3] as u32; rgba.extend_from_slice(&[(c[2] as u32 * a / 255) as u8, (c[1] as u32 * a / 255) as u8, (c[0] as u32 * a / 255) as u8, c[3]]); },
        png::ColorType::Rgb => for c in buf[..(w * h * 3) as usize].chunks_exact(3) { rgba.extend_from_slice(&[c[2], c[1], c[0], 255]); },
        png::ColorType::GrayscaleAlpha => for c in buf[..(w * h * 2) as usize].chunks_exact(2) { let v = (c[0] as u32 * c[1] as u32 / 255) as u8; rgba.extend_from_slice(&[v, v, v, c[1]]); },
        png::ColorType::Grayscale => for c in buf[..(w * h) as usize].iter() { rgba.extend_from_slice(&[*c, *c, *c, 255]); },
        _ => return None,
    }
    let mut src = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h)?)?;
    // (the strike's pixels per em to ours)
    let k = px / img.pixels_per_em.max(1) as f32;
    // (halved while it's over twice too big: smooth, not rough from skipped pixels)
    while src.width() as f32 > w as f32 * k * 2.0 && src.width() > 2 && src.height() > 2 {
        let mut half = tiny_skia::Pixmap::new(src.width() / 2, src.height() / 2)?;
        half.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(0.5, 0.5), None);
        src = half;
    }
    let (sw, sh) = (((w as f32) * k).round().max(1.0) as u32, ((h as f32) * k).round().max(1.0) as u32);
    let mut out = tiny_skia::Pixmap::new(sw, sh)?;
    out.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_scale(sw as f32 / src.width() as f32, sh as f32 / src.height() as f32), None);
    let adv = face.glyph_hor_advance(gid).map_or(sw as f32, |a| a as f32 * px / face.units_per_em() as f32);
    Some((out, img.x as f32 * k, (img.y as f32 + h as f32) * k, adv))
}

impl Painter {
    pub fn new() -> Self {
        // (the icon font is part of the program: it needs nothing of the Quickshell shell's)
        // (each weight's file one that can be written with: text_font_file)
        let want = shell_font();
        let src = [text_font_file(&want, "medium"), text_font_file(&want, "black"), text_font_file(&want, "demibold")];
        let mut p = Painter {
            one: None,
            font: None,
            icons: None,
            emoji: None,
            color_emoji: None,
            emoji_pics: HashMap::new(),
            emoji_whole: HashMap::new(),
            bold: None,
            nerd: None,
            nerd_metrics: None,
            filled: None,
            semi: None,
            glyphs: HashMap::default(), glyph_bytes: 0,
            custom: Vec::new(), custom_at: Vec::new(),
            missing: Default::default(), spare: Default::default(), spare_fonts: Default::default(), spare_want: Vec::new(), spare_busy: false, spare_asked: Default::default(),
            src,
            lines: HashMap::new(),
            font_used: std::time::Instant::now(),
            font_key: font_key(),
            colors: crate::palette::load(),
        };
        // (each font read once now, for its line's height; they're let go when nothing new has
        // been written for a while: see rest)
        for k in [0u8, 3, 5, 1] { p.ensure(k); }
        p
    }

    /// the font for `k` in memory (the text font 0, its heaviest 3, its semi-bold 5, the icons 1,
    /// the icons filled 6): read if it was let go. A font is its file's bytes and no more (the
    /// icons are part of the program): a letter's outline is read when it's first drawn (onefont).
    /// (fontdue unpacked every glyph of each: 3 MB a weight, 3.6 the icons, 16 MB the set, and
    /// 19 ms each time they were read again)
    fn ensure(&mut self, k: u8) {
        self.font_used = std::time::Instant::now();
        match k {
            0 => if self.font.is_none() { self.font = self.src[0].as_deref().and_then(load); },
            3 => { if self.bold.is_none() { self.bold = self.src[1].as_deref().and_then(load); } if self.bold.is_none() { self.ensure(0); } }
            5 => { if self.semi.is_none() { self.semi = self.src[2].as_deref().and_then(load); } if self.semi.is_none() { self.ensure(0); } }
            1 => if self.icons.is_none() { self.icons = icon_font(); },
            6 => if !matches!(self.filled, Some(Some(_))) { self.filled = Some(Font::from_static(include_bytes!("../fonts/MonolithSymbols-Rounded-Filled.ttf"))); },
            _ => {}
        }
        if !self.lines.contains_key(&k) {
            let f = match k { 0 => self.font.as_ref(), 1 => self.icons.as_ref(), 3 => self.bold.as_ref().or(self.font.as_ref()), 5 => self.semi.as_ref().or(self.font.as_ref()), 6 => self.filled.as_ref().and_then(|n| n.as_ref()), _ => None };
            if let Some(l) = f.and_then(line_of) { self.lines.insert(k, l); }
        }
    }

    /// nothing new written for a while: the fonts are let go (what's been drawn before is kept as
    /// pictures, glyph by glyph and size by size; a new one reads its font again, a few ms). Looked
    /// at once a second
    /// the fonts made again when what they depend on changed (font_key): true then (draw everything again)
    pub fn fonts_changed(&mut self) -> bool {
        let k = font_key();
        if self.font_key == k { return false; }
        self.font_key = k;
        let want = shell_font();
        self.src = [text_font_file(&want, "medium"), text_font_file(&want, "black"), text_font_file(&want, "demibold")];
        self.font = None; self.bold = None; self.semi = None; self.icons = None; self.filled = None;
        // (what's been written lately: the letters on screen, among others)
        let mut on: Vec<char> = self.glyphs.keys().filter(|g| matches!(g.2, 0 | 3 | 5) && spare_worth(g.0)).map(|g| g.0).collect();
        on.sort_unstable();
        on.dedup();
        self.glyphs.clear(); self.glyph_bytes = 0; self.missing.clear(); self.lines.clear(); self.spare.clear(); self.custom.clear(); self.custom_at.clear();
        // (the other fonts read already stay, but for one that's the shell's own now)
        let src = self.src.clone();
        self.spare_fonts.retain(|f, _| !src.iter().flatten().any(|s| s == f));
        for k in [0u8, 3, 5, 1] { self.ensure(k); }
        self.spares_now(on);
        glows_go();
        crate::wmanga::forget();
        true
    }

    pub fn rest(&mut self) {
        GLYPHS_KEPT[0].store(self.glyphs.len(), std::sync::atomic::Ordering::Relaxed);
        GLYPHS_KEPT[1].store(self.glyph_bytes, std::sync::atomic::Ordering::Relaxed);
        if self.font_used.elapsed().as_secs() < 20 { return; }
        if self.font.is_none() && self.bold.is_none() && self.semi.is_none() && self.icons.is_none() && !matches!(self.filled, Some(Some(_))) && self.spare_fonts.is_empty() { return; }
        self.font = None; self.bold = None; self.semi = None; self.icons = None; self.spare_fonts.clear();
        if matches!(self.filled, Some(Some(_))) { self.filled = None; }
        if std::env::var_os("MONOLITH_BAR_MEM").is_some() { eprintln!("fonts let go"); }
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }

    /// a place in `custom` for a new font: a free one, else the one longest unused (not one asked
    /// for in the last few seconds: a frame may be drawing with it), what was drawn with it let go
    fn custom_slot(&mut self) -> Option<usize> {
        if self.custom.len() < 12 { return Some(self.custom.len()); }
        let (i, at) = self.custom_at.iter().enumerate().min_by_key(|(_, t)| **t).map(|(i, t)| (i, *t))?;
        if at.elapsed().as_secs() < 5 { return None; }
        let k = 16 + i as u8;
        self.glyphs.retain(|g, _| g.2 != k);
        self.glyph_bytes = self.glyphs.values().map(|g| g.1.len() + 48).sum();
        self.missing.retain(|m| m.1 != k);
        self.lines.remove(&k);
        Some(i)
    }

    /// a font put at `slot` (from custom_slot)
    fn custom_put(&mut self, slot: usize, entry: (String, Option<OwnFont>, (f32, f32), u8)) {
        if slot == self.custom.len() { self.custom.push(entry); self.custom_at.push(std::time::Instant::now()); }
        else { self.custom[slot] = entry; self.custom_at[slot] = std::time::Instant::now(); }
    }

    /// the system's fixed-width font (what a terminal writes with), as a font number for the text
    /// calls, and how wide one of its letters is per px of size; the text font (0) when there's none
    pub fn mono_k(&mut self) -> (u8, f32) {
        let key = "monospace:medium";
        let i = match self.custom.iter().position(|c| c.0 == key) {
            Some(i) => { self.custom_at[i] = std::time::Instant::now(); i }
            None => {
                let Some(slot) = self.custom_slot() else { return (0, self.width("0", 100.0) / 100.0) };
                // (fontconfig's own choice for "monospace"; kept only if its letters really are one width)
                let f = font_file("monospace:weight=medium").and_then(|f| OwnFont::read(&f))
                    .filter(|f| { let a = |c| f.advance(c, 100.0); (a('i') - a('M')).abs() < 0.5 });
                let line = f.as_ref().and_then(|f| f.line()).unwrap_or((0.8, -0.2));
                self.custom_put(slot, (key.to_string(), f, line, 0));
                slot
            }
        };
        match &self.custom[i].1 {
            Some(f) => (16 + i as u8, f.advance('M', 100.0) / 100.0),
            None => (0, self.width("0", 100.0) / 100.0),
        }
    }

    /// its bold, when the system has one as wide
    pub(crate) fn mono_bold(&mut self) -> Option<u8> {
        let key = "monospace:bold";
        let i = match self.custom.iter().position(|c| c.0 == key) {
            Some(i) => { self.custom_at[i] = std::time::Instant::now(); i }
            None => {
                let slot = self.custom_slot()?;
                let f = font_file("monospace:weight=bold").and_then(|f| OwnFont::read(&f)).filter(|f| (f.advance('i', 100.0) - f.advance('M', 100.0)).abs() < 0.5);
                let line = f.as_ref().and_then(|f| f.line()).unwrap_or((0.8, -0.2));
                self.custom_put(slot, (key.to_string(), f, line, 5));
                slot
            }
        };
        self.custom[i].1.is_some().then_some(16 + i as u8)
    }

    /// a font by its family's name (a widget's Font setting), as a font number for the text
    /// calls; `fallback` (0, 3 or 5: its weight too) when it isn't installed or can't be written with
    pub fn font_k(&mut self, family: &str, fallback: u8) -> u8 {
        let weight = match fallback { 3 => "black", 5 => "demibold", _ => "medium" };
        let key = format!("{family}:{weight}");
        if let Some(i) = self.custom.iter().position(|c| c.0 == key) { self.custom_at[i] = std::time::Instant::now(); return if self.custom[i].1.is_some() { 16 + i as u8 } else { fallback }; }
        // (a handful at most: each is a font held in memory; the one longest unused gives way)
        let Some(slot) = self.custom_slot() else { return fallback };
        let f = font_installed(family).then(|| font_file(&format!("{family}:weight={weight}"))).flatten().and_then(|f| OwnFont::read(&f));
        let line = f.as_ref().and_then(|f| f.line()).unwrap_or((0.8, -0.2));
        self.custom_put(slot, (key, f, line, fallback));
        if self.custom[slot].1.is_some() { 16 + slot as u8 } else { fallback }
    }

    /// a line's ascent and descent (negative) in font `k` at `px`
    /// all text in the fixed-width font from here on, or as it was again
    pub fn one_font(&mut self, on: bool) {
        self.one = None;
        if on { let a = self.mono_k().0; self.one = Some((a, self.mono_bold().unwrap_or(a))); }
    }
    pub(crate) fn line(&self, px: f32, k: u8) -> (f32, f32) {
        let k = match (self.one, k) { (Some(o), 0) => o.0, (Some(o), 3 | 5) => o.1, _ => k };
        if k >= 16 { if let Some(c) = self.custom.get((k - 16) as usize) { return (c.2.0 * px, c.2.1 * px); } }
        match k {
            4 => self.nerd_metrics.map(|(a, d)| (a * px, d * px)).or_else(|| self.nerd.as_ref().and_then(|n| n.as_ref()).and_then(|f| f.horizontal_line_metrics(px)).map(|m| (m.ascent, m.descent))).unwrap_or((px * 0.8, -px * 0.2)),
            0 | 1 | 3 | 5 | 6 => self.lines.get(&k).or_else(|| if k == 6 { self.lines.get(&1) } else { None }).map_or((px * 0.8, -px * 0.2), |(a, d)| (a * px, d * px)),
            _ => self.emoji.as_ref().and_then(|f| f.horizontal_line_metrics(px)).map_or((px * 0.8, -px * 0.2), |m| (m.ascent, m.descent)),
        }
    }

    pub fn glyph(&mut self, ch: char, px: f32, icon: bool) -> Option<&(Metrics, Vec<u8>)> { self.glyph_k(ch, px, icon as u8) }

    /// the emoji font, loaded for the emoji list only (all its outlines are ~20 MB) and let go after
    /// there's something to draw emojis with
    pub fn emoji_there(&self) -> bool { self.emoji.is_some() || self.color_emoji.is_some() }
    pub fn emoji_font(&mut self, on: bool) {
        if on && self.emoji.is_none() { self.emoji = emoji_file().and_then(|p| load(&p)); }
        if on && self.color_emoji.is_none() { self.color_emoji = color_emoji_file().and_then(|p| std::fs::read(p).ok()); }
        if !on && self.emoji.is_some() { self.emoji = None; self.glyphs.retain(|k, _| k.2 != 2); self.glyph_bytes = self.glyphs.values().map(|g| g.1.len() + 48).sum(); }
        if !on && self.color_emoji.is_some() { self.color_emoji = None; self.emoji_pics.clear(); self.emoji_whole.clear(); }
    }

    /// an emoji in the middle of (cx, cy), `px` tall, whole: one joined from several signs (a flag
    /// from its two letters, "heart on fire") is its own picture. Without the colour font, or a
    /// picture for it: its first sign, as text
    pub fn emoji_at(&mut self, pm: &mut PixmapMut, s: &str, cx: f32, cy: f32, px: f32, col: Color) {
        let key = (s.to_string(), (px * 4.0) as u32);
        if !self.emoji_whole.contains_key(&key) {
            let made = self.color_emoji.as_ref().and_then(|bytes| {
                let face = ttf_parser::Face::parse(bytes, 0).ok()?;
                let gid = emoji_glyph(&face, s)?;
                emoji_raster(&face, gid, px).map(|x| x.0)
            });
            self.emoji_whole.insert(key.clone(), made);
        }
        if let Some(Some(pic)) = self.emoji_whole.get(&key) {
            crate::draw::blit_over(pm, &pic, (cx - pic.width() as f32 / 2.0).round() as i32, (cy - pic.height() as f32 / 2.0).round() as i32, None);
            return;
        }
        let first: String = s.chars().take(1).collect();
        let w = self.width_k(&first, px, 2);
        self.text_k(pm, &first, cx - w / 2.0, cy, px, col, 2);
    }

    /// an emoji's colour picture at `px` (scaled from the font's PNG once, then kept): the picture,
    /// its left and top from the pen and the baseline, and how far the pen moves on
    fn emoji_pic(&mut self, ch: char, px: f32) -> Option<&(tiny_skia::Pixmap, f32, f32, f32)> {
        let key = (ch, (px * 4.0) as u32);
        if !self.emoji_pics.contains_key(&key) {
            let made = self.color_emoji.as_ref().and_then(|bytes| {
                let face = ttf_parser::Face::parse(bytes, 0).ok()?;
                let gid = face.glyph_index(ch)?;
                emoji_raster(&face, gid, px)
            });
            self.emoji_pics.insert(key, made);
        }
        self.emoji_pics.get(&key).and_then(|x| x.as_ref())
    }

    /// a glyph of the text font (0), the icon font (1) or the emoji font (2)
    /// many logos at once (Settings' logo picker): the logos' font read once for all of them, not
    /// once each (77 ms a time: a page of them held the shell up for seconds)
    pub fn logos_ready(&mut self, chars: &[char], px: f32) {
        let want: Vec<char> = chars.iter().copied().filter(|c| !self.glyphs.contains_key(&(*c, (px * 4.0) as u32, 4))).collect();
        if want.is_empty() { return; }
        let Some(file) = nerd_file() else { return };
        // (the ones drawn before come from their kept pictures; the font is read only for the rest)
        let mut rest = Vec::new();
        for ch in want {
            if let Some(g) = own_logo(ch, px) { self.keep_glyph((ch, (px * 4.0) as u32, 4), g); continue; }
            match logo_kept(&file, ch, px) {
                Some((g, line)) => { if self.nerd.is_none() { self.nerd = Some(None); self.nerd_metrics = line; } if let Some(g) = g { self.keep_glyph((ch, (px * 4.0) as u32, 4), g); } }
                None => rest.push(ch),
            }
        }
        if rest.is_empty() { return; }
        let Some(f) = load(&file) else { return };
        let line = f.horizontal_line_metrics(px).map(|m| (m.ascent / px, m.descent / px));
        for ch in rest {
            if f.lookup_glyph_index(ch) != 0 { let g = f.rasterize(ch, px); logo_keep(&file, ch, px, Some(&g), line); self.keep_glyph((ch, (px * 4.0) as u32, 4), g); } else { logo_keep(&file, ch, px, None, line); }
        }
        if self.nerd.is_none() { self.nerd = Some(None); self.nerd_metrics = line; }
        drop(f);
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }

    /// a glyph kept; past 6 MB of them all are let go first (drawn again as they're wanted: a
    /// screenful of text is a few hundred KB, so this only ever trims sizes gone by. It was 16 MB
    /// while drawing one again meant reading its whole font; a letter alone is some microseconds)
    fn keep_glyph(&mut self, key: (char, u32, u8), g: (Metrics, Vec<u8>)) {
        let n = g.1.len() + 48;
        if self.glyph_bytes + n > 6_000_000 {
            if std::env::var_os("MONOLITH_BAR_MEM").is_some() { eprintln!("glyphs let go ({} kept, {} bytes)", self.glyphs.len(), self.glyph_bytes); }
            self.glyphs.clear(); self.glyph_bytes = 0;
        }
        if let Some(old) = self.glyphs.insert(key, g) { self.glyph_bytes = self.glyph_bytes.saturating_sub(old.1.len() + 48); }
        self.glyph_bytes += n;
    }
    /// which fonts the words are written in, as one number: for what's kept by how it was drawn
    pub(crate) fn fonts_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&self.src, self.one).hash(&mut h);
        h.finish()
    }
    pub(crate) fn glyph_k(&mut self, ch: char, px: f32, k: u8) -> Option<&(Metrics, Vec<u8>)> {
        let k = match (self.one, k) { (Some(o), 0) => o.0, (Some(o), 3 | 5) => o.1, _ => k };
        // (in text: nothing is drawn for one that isn't seen, and it takes no room)
        if (matches!(k, 0 | 3 | 5) || k >= 16) && unseen(ch) { return None; }
        let key = (ch, (px * 4.0) as u32, k);
        // (a mark standing alone (tidy): its picture from where the pen is, and past it)
        if (STANDING..STANDING + 8).contains(&(ch as u32)) {
            if !self.glyphs.contains_key(&key) {
                let (mut m, b) = self.glyph_k(char::from_u32(0x20dd + (ch as u32 - STANDING))?, px, k).cloned()?;
                m.xmin = (px * 0.06).round() as i32;
                m.advance_width = m.width as f32 + 2.0 * m.xmin as f32;
                self.keep_glyph(key, (m, b));
            }
            return self.glyphs.get(&key);
        }
        // (a widget's own font; a letter it hasn't: from the shell's font of that weight)
        if k >= 16 {
            if !self.glyphs.contains_key(&key) {
                let Some(c) = self.custom.get((k - 16) as usize) else { return None };
                let back = c.3;
                match c.1.as_ref().and_then(|f| f.rasterize(ch, px)) {
                    Some(g) => { self.keep_glyph(key, g); }
                    // (from the shell's own font, whatever all text is in now)
                    None => {
                        let one = self.one.take();
                        let there = self.glyph_k(ch, px, back).is_some();
                        self.one = one;
                        return if there { self.glyphs.get(&(ch, (px * 4.0) as u32, back)) } else { None };
                    }
                }
            }
            return self.glyphs.get(&key);
        }
        // (the logos' font has 10 000 glyphs, ~20 MB of outlines: loaded for the one glyph, then let go)
        if k == 4 && !self.glyphs.contains_key(&key) { if let Some(g) = own_logo(ch, px) { self.keep_glyph(key, g); } }
        // (drawn once before, by this run or an earlier one: its picture is kept on disk (logo_kept),
        // and the font isn't read at all. It was read at every start, 70 ms of the bar's first
        // picture for the one logo on it)
        if k == 4 && !self.glyphs.contains_key(&key) {
            if self.missing.contains(&(ch, 4)) { return None; }
            let file = nerd_file()?;
            let kept = logo_kept(&file, ch, px);
            if let Some((g, line)) = kept {
                if self.nerd.is_none() { self.nerd = Some(None); self.nerd_metrics = line; }
                match g { Some(g) => self.keep_glyph(key, g), None => { self.missing.insert((ch, 4)); return None; } }
                return self.glyphs.get(&key);
            }
            let f = load(&file)?;
            let line = f.horizontal_line_metrics(px).map(|m| (m.ascent / px, m.descent / px));
            if f.lookup_glyph_index(ch) == 0 { logo_keep(&file, ch, px, None, line); self.missing.insert((ch, 4)); return None; }
            let g = f.rasterize(ch, px);
            logo_keep(&file, ch, px, Some(&g), line);
            self.keep_glyph(key, g);
            if self.nerd.is_none() { self.nerd = Some(None); self.nerd_metrics = line; }
            drop(f);
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0); }
        }
        if !self.glyphs.contains_key(&key) {
            if self.missing.contains(&(ch, k)) { return None; }
            // (the emoji and logo fonts are their own matter: only these are let go and read again)
            if matches!(k, 0 | 1 | 3 | 5 | 6) {
                if std::env::var_os("MONOLITH_BAR_MEM").is_some() { eprintln!("font wanted: {ch:?} size {px} font {k}"); }
                self.ensure(k);
            }
            // (a character the text font hasn't: from the font fontconfig has for it)
            if matches!(k, 0 | 3 | 5) && spare_worth(ch) {
                let lacks = match k { 3 => self.bold.as_ref().or(self.font.as_ref()), 5 => self.semi.as_ref().or(self.font.as_ref()), _ => self.font.as_ref() }.is_some_and(|f| f.lookup_glyph_index(ch) == 0);
                if lacks {
                    match self.spare_glyph(ch, px) {
                        Spare::Got(g) => { self.keep_glyph(key, g); return self.glyphs.get(&key); }
                        // (its font on its way: nothing yet, nothing kept)
                        Spare::Wait => return None,
                        Spare::None => {}
                    }
                }
            }
            let f = match k { 0 => self.font.as_ref()?, 1 => self.icons.as_ref()?, 3 => self.bold.as_ref().or(self.font.as_ref())?, 4 => self.nerd.as_ref()?.as_ref()?, 5 => self.semi.as_ref().or(self.font.as_ref())?, 6 => self.filled.as_ref()?.as_ref()?, _ => self.emoji.as_ref()? };
            if k > 0 && k != 3 && k != 5 && f.lookup_glyph_index(ch) == 0 { self.missing.insert((ch, k)); return None; }
            let g = f.rasterize(ch, px);
            self.keep_glyph(key, g);
        }
        self.glyphs.get(&key)
    }

    /// `ch` from another font, when the text font hasn't it: Qt did this for the shell, so an arrow
    /// in a font without arrows (Google Sans Flex) or a song's title in another script was written
    fn spare_glyph(&mut self, ch: char, px: f32) -> Spare {
        // (not known yet, or its font not read (or let go since): asked of the thread)
        // (one of the other fonts read already has it: that one, without asking: a page of titles
        // in Chinese asks once, not for each new letter)
        if !self.spare.contains_key(&ch) {
            if let Some(file) = self.spare_fonts.iter().find(|(_, f)| f.has(ch)).map(|x| x.0.clone()) { self.spare.insert(ch, Some(file)); }
        }
        let ready = match self.spare.get(&ch) { None => false, Some(None) => return Spare::None, Some(Some(f)) => self.spare_fonts.contains_key(f) };
        if !ready {
            if self.spare_asked.insert(ch) { self.spare_want.push(ch); }
            return Spare::Wait;
        }
        let Some(Some(file)) = self.spare.get(&ch).cloned() else { return Spare::None };
        let Some(f) = self.spare_fonts.get(&file) else { return Spare::Wait };
        let g = f.rasterize(ch, px).filter(|(m, b)| m.width > 0 && b.iter().any(|v| *v > 0));
        // (a font that has it only as a picture, or not after all: not asked again)
        match g { Some(g) => Spare::Got(g), None => { self.spare.insert(ch, None); Spare::None } }
    }

    /// the characters to find another font for, and the shell's own files (not those): for
    /// `find_spares` on a thread; None when there are none
    pub fn spare_wants(&mut self) -> Option<(Vec<char>, Vec<String>, Vec<String>)> {
        // (one search at a time: the letters asked meanwhile wait for it, and most are then in
        // the font it read)
        if self.spare_want.is_empty() || self.spare_busy { return None; }
        let mut want = std::mem::take(&mut self.spare_want);
        want.retain(|ch| {
            let had = self.spare_fonts.iter().find(|(_, f)| f.has(*ch)).map(|x| x.0.clone());
            if let Some(f) = had { self.spare.insert(*ch, Some(f)); self.spare_asked.remove(ch); false } else { true }
        });
        if want.is_empty() { return None; }
        self.spare_busy = true;
        Some((want, self.src.iter().flatten().cloned().collect(), self.spare_fonts.keys().cloned().collect()))
    }

    /// the fonts for those of `on` the new text font hasn't, found at once: with a style whose font
    /// has no Cyrillic every such word went blank till they were found on the thread (#135). A few at
    /// most, for what most of them are written in; what's left is found on the thread as ever
    fn spares_now(&mut self, mut on: Vec<char>) {
        let faces = [self.font.as_ref(), self.bold.as_ref(), self.semi.as_ref()];
        on.retain(|&c| faces.iter().flatten().any(|f| f.lookup_glyph_index(c) == 0) && !self.spare_fonts.values().any(|f| f.has(c)));
        on.sort_by_key(|c| !c.is_alphabetic());
        let own: Vec<String> = self.src.iter().flatten().cloned().collect();
        for _ in 0..3 {
            let Some(&c) = on.first() else { return };
            let have: Vec<String> = self.spare_fonts.keys().cloned().collect();
            let (_, fonts) = find_spares(&[c], &own, &have);
            for (f, font) in fonts { self.spare_fonts.entry(f).or_insert(font); }
            on.retain(|&o| o != c && !self.spare_fonts.values().any(|f| f.has(o)));
        }
    }

    /// no font here has this character (asked for before, and looked for)
    pub fn lacks(&self, ch: char) -> bool { matches!(self.spare.get(&ch), Some(None)) }
    /// what the fonts were made for (pictures of text kept go by it)
    pub fn font_stamp(&self) -> &str { &self.font_key }
    /// a character's font is still being read: what's drawn now lacks it (not to be kept)
    pub fn waiting(&self) -> bool { !self.spare_asked.is_empty() }
    /// `t` has a character whose font is still being read
    pub fn waits_for(&self, t: &str) -> bool { !self.spare_asked.is_empty() && t.chars().any(|c| self.spare_asked.contains(&c)) }
    /// the fonts for `t`'s characters asked for now, before it's shown (a song's lyrics as they come)
    pub fn want_for(&mut self, t: &str) { for k in [3u8, 0] { let _ = self.width_k(t, 16.0, k); } }

    /// what `find_spares` found: each character's font file (or none) and the fonts read
    pub fn spares_found(&mut self, found: Vec<(char, Option<String>)>, fonts: Vec<(String, SpareFont)>) {
        self.spare_busy = false;
        for (f, font) in fonts { self.spare_fonts.entry(f).or_insert(font); }
        for (ch, f) in found {
            self.spare_asked.remove(&ch);
            match f {
                // (a font read before, let go since: not known, asked again when it's drawn)
                Some(f) if !self.spare_fonts.contains_key(&f) => {}
                f => { self.spare.insert(ch, f); }
            }
        }
    }

    /// words written from right to left (Arabic, Hebrew, Persian, Urdu) in the order they're seen,
    /// Arabic's letters joined. Only the lyrics had it: a song's title in the bar, a notification,
    /// a window's name came out backwards with every letter standing alone
    fn seen<'a>(&mut self, s: &'a str) -> std::borrow::Cow<'a, str> {
        if s.is_ascii() || crate::rtl::is_seen(s) || !s.chars().any(crate::rtl::is) { return std::borrow::Cow::Borrowed(s); }
        if let Some(v) = crate::rtl::kept(s) { return std::borrow::Cow::Owned(v); }
        // (asked for once, so the fonts know whether they have the joined shape)
        let v = crate::rtl::seen(s, &mut |c| { let _ = self.glyph(c, 14.0, false); self.lacks(c) }).unwrap_or_else(|| s.to_string());
        crate::rtl::keep(s, &v);
        std::borrow::Cow::Owned(v)
    }

    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        let s = crate::i18n::drawn(s);
        let s = self.seen(s);
        s.chars().map(|ch| self.glyph(ch, px, false).map_or(0.0, |(m, _)| m.advance_width)).sum()
    }

    pub fn width_k(&mut self, s: &str, px: f32, k: u8) -> f32 {
        let s = if k == 1 || k == 2 { std::borrow::Cow::Borrowed(s) } else { self.seen(crate::i18n::drawn(s)) };
        s.chars().map(|ch| self.glyph_k(ch, px, k).map_or(0.0, |(m, _)| m.advance_width)).sum()
    }

    /// `s` as it fits in `room` at `px` (weight `k`, 0 plain): whole, or cut with an ellipsis. One
    /// pass over its letters: cut one letter at a time, measuring all of it again each time, a
    /// long name took a good part of a frame, at every frame
    pub fn fit(&mut self, s: &str, px: f32, k: u8, room: f32) -> String {
        let s = if k == 1 || k == 2 { std::borrow::Cow::Borrowed(s) } else { self.seen(crate::i18n::drawn(s)) };
        let s: &str = &s;
        let adv = |p: &mut Self, ch: char| if k == 0 { p.glyph(ch, px, false) } else { p.glyph_k(ch, px, k) }.map_or(0.0, |(m, _)| m.advance_width);
        let mut total = 0.0;
        for ch in s.chars() { total += adv(self, ch); }
        if total <= room { return s.to_string(); }
        let ell = adv(self, '…');
        // (a line read from the right begins at its right end: that end is kept, the dots at the left)
        if s.starts_with(crate::rtl::SEEN_RTL) {
            let (mut acc, mut cut) = (0.0, s.len());
            for (i, ch) in s.char_indices().rev() {
                let w = adv(self, ch);
                if acc + w + ell > room || i == 0 { break; }
                acc += w;
                cut = i;
            }
            return format!("{}…{}", crate::rtl::SEEN_RTL, &s[cut..]);
        }
        let mut acc = 0.0;
        let mut cut = 0;
        for (i, ch) in s.char_indices() {
            let w = adv(self, ch);
            if acc + w + ell > room { break; }
            acc += w;
            cut = i + ch.len_utf8();
        }
        format!("{}…", &s[..cut])
    }

    /// the font's ascent and descent (negative) at `px`
    pub fn metrics(&self, px: f32, k: u8) -> (f32, f32) {
        self.line(px, k)
    }

    /// text with its baseline at `base`
    #[allow(clippy::too_many_arguments)]
    pub fn text_at(&mut self, pm: &mut PixmapMut, s: &str, x: f32, base: f32, px: f32, col: Color, k: u8) -> f32 {
        let (a, d) = self.metrics(px, k);
        self.text_k(pm, s, x, base - (a + d) / 2.0, px, col, k)
    }

    /// text over a soft dark shadow (the shell's "inked" text on the wallpaper): the shadow `dy`
    /// lower, blurred `blur` px, at `alpha`
    #[allow(clippy::too_many_arguments)]
    pub fn text_shadow(&mut self, pm: &mut PixmapMut, s: &str, x: f32, base: f32, px: f32, col: Color, k: u8, alpha: f32, dy: f32, blur: f32) -> f32 {
        let (asc, desc) = self.metrics(px, k);
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let r = blur.max(1.0).round() as i32;
        // (a widget with a shadow of its own: that one, which isn't cut at the widget's edges)
        if TEXT_SHADOW_OFF.with(|c| c.get()) { return self.text_at(pm, s, x, base, px, col, k); }
        let wid = self.width_k(s, px, k);
        let (x0, x1) = ((x as i32 - 3 * r - 2).max(0), ((x + wid) as i32 + 3 * r + 2).min(w));
        let (y0, y1) = (((base - asc + dy) as i32 - 3 * r - 2).max(0), ((base - desc + dy) as i32 + 3 * r + 2).min(h));
        if x1 > x0 && y1 > y0 {
            let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
            let mut a = vec![0f32; bw * bh];
            let mut cx = x;
            for ch in s.chars() {
                let Some((m, bmp)) = self.glyph_k(ch, px, k).map(|(m, b)| (*m, b.clone())) else { continue };
                let gx = (cx + m.xmin as f32).round() as i32 - x0;
                let gy = (base + dy - m.height as f32 - m.ymin as f32).round() as i32 - y0;
                for row in 0..m.height as i32 {
                    for col in 0..m.width as i32 {
                        let (px_, py_) = (gx + col, gy + row);
                        if px_ < 0 || py_ < 0 || px_ >= bw as i32 || py_ >= bh as i32 { continue; }
                        let v = bmp[row as usize * m.width + col as usize] as f32 / 255.0;
                        let i = py_ as usize * bw + px_ as usize;
                        a[i] = a[i].max(v);
                    }
                }
                cx += m.advance_width;
            }
            // (three box blurs: near enough a gaussian)
            let rr = (r / 2).max(1) as usize;
            let mut tmp = vec![0f32; bw * bh];
            for _ in 0..3 {
                for y in 0..bh { let mut acc = 0.0; let row = y * bw;
                    for xx in 0..bw + rr { if xx < bw { acc += a[row + xx]; } if xx >= 2 * rr + 1 && xx - 2 * rr - 1 < bw { acc -= a[row + xx - 2 * rr - 1]; } if xx >= rr && xx - rr < bw { tmp[row + xx - rr] = acc / (2 * rr + 1) as f32; } } }
                for xx in 0..bw { let mut acc = 0.0;
                    for y in 0..bh + rr { if y < bh { acc += tmp[y * bw + xx]; } if y >= 2 * rr + 1 && y - 2 * rr - 1 < bh { acc -= tmp[(y - 2 * rr - 1) * bw + xx]; } if y >= rr && y - rr < bh { a[(y - rr) * bw + xx] = acc / (2 * rr + 1) as f32; } } }
            }
            let data = pm.data_mut();
            // (gone softly before the picture's edges: text up to them had its shadow end in a
            // straight hard line there)
            let fade = (r as f32 * 1.5).max(1.0);
            let ramp = |d: i32| { let t = ((d as f32 + 0.5) / fade).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
            for y in 0..bh { let ry = ramp((y0 + y as i32).min(h - 1 - y0 - y as i32)); for xx in 0..bw {
                let v = a[y * bw + xx] * alpha * ry * ramp((x0 + xx as i32).min(w - 1 - x0 - xx as i32));
                if v <= 0.002 { continue; }
                let i = (((y0 as usize + y) * w as usize) + x0 as usize + xx) * 4;
                for c in 0..4 { data[i + c] = (data[i + c] as f32 * (1.0 - v)) as u8; }
                data[i + 3] = (data[i + 3] as f32 + 255.0 * v).min(255.0) as u8;
            } }
        }
        self.text_at(pm, s, x, base, px, col, k)
    }

    /// text (or an icon) at x, centred on the bar's middle; returns where it ends
    pub fn text(&mut self, pm: &mut PixmapMut, s: &str, x: f32, mid: f32, px: f32, col: Color, icon: bool) -> f32 { self.text_k(pm, s, x, mid, px, col, icon as u8) }

    /// text in the text font (0), the icon font (1) or the emoji font (2)
    #[allow(clippy::too_many_arguments)]
    /// the soft glow of words (the words themselves aren't drawn): each letter laid eight times on a
    /// ring `e` px round where it goes and eight on one twice as far, the first `near` strong, the
    /// second `far`. A letter's sixteen are worked out once, as one picture, and kept: laid one by
    /// one they were most of what a widget with glowing words took to draw. Returns where it ends
    #[allow(clippy::too_many_arguments)]
    pub fn glow_k(&mut self, pm: &mut PixmapMut, s: &str, mut x: f32, mid: f32, px: f32, e: f32, (near, far): (f32, f32), col: Color, k: u8) -> f32 {
        let s = if k == 1 || k == 2 { std::borrow::Cow::Borrowed(s) } else { self.seen(crate::i18n::drawn(s)) };
        let (asc, desc) = self.line(px, k);
        let base = (mid + (asc + desc) / 2.0).round();
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red() as u32, cp.green() as u32, cp.blue() as u32, cp.alpha() as u32];
        let one = self.one;
        for ch in s.chars() {
            let Some((m, bmp)) = self.glyph_k(ch, px, k) else { continue };
            let (gx, gy) = ((x + m.xmin as f32).round() as i32, (base - m.height as f32 - m.ymin as f32).round() as i32);
            x += m.advance_width;
            if m.width == 0 || m.height == 0 { continue; }
            let key = (ch, (px * 4.0) as u32, k, one, [e, near, far].map(f32::to_bits));
            GLOWS.with(|g| {
                let mut g = g.borrow_mut();
                if !g.map.contains_key(&key) {
                    let made = glow_of(m.width, m.height, bmp, e, near, far);
                    if g.bytes + made.2.len() > GLOWS_MOST { g.map.clear(); g.bytes = 0; }
                    g.bytes += made.2.len();
                    g.map.insert(key, made);
                }
                g.used = std::time::Instant::now();
                let (room, wide, cov) = &g.map[&key];
                let (gx, gy, wide) = (gx - *room, gy - *room, *wide as i32);
                let data = pm.data_mut();
                let (a, b) = ((-gx).max(0), wide.min(w - gx));
                if a >= b { return; }
                for (n, line) in cov.chunks_exact(wide as usize).enumerate() {
                    let y = gy + n as i32;
                    if y < 0 || y >= h { continue; }
                    let from = ((y * w + gx + a) * 4) as usize;
                    for (q, v) in data[from..from + (b - a) as usize * 4].chunks_exact_mut(4).zip(&line[a as usize..b as usize]) {
                        if *v == 0 { continue; }
                        let v = *v as u32;
                        let ia = 255 - src[3] * v / 255;
                        for i in 0..4 { q[i] = (src[i] * v / 255 + q[i] as u32 * ia / 255) as u8; }
                    }
                }
            });
        }
        x
    }
    pub fn text_k(&mut self, pm: &mut PixmapMut, s: &str, mut x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
        let _part = crate::prof::Part::new(&crate::prof::TEXT_NS);
        // (words of the shell's own in the language picked: i18n.rs; never icons or emoji)
        let s = if k == 1 || k == 2 { std::borrow::Cow::Borrowed(s) } else { self.seen(crate::i18n::drawn(s)) };
        let (asc, desc) = self.line(px, k);
        let base = (mid + (asc + desc) / 2.0 + 0.5).floor();
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        for ch in s.chars() {
            // (an emoji in colour, from its picture, where the font has one)
            if k == 2 && self.color_emoji.is_some() {
                if let Some((pic, left, top, adv)) = self.emoji_pic(ch, px).map(|(p, l, t, a)| (p.clone(), *l, *t, *a)) {
                    crate::draw::blit_over(pm, &pic, (x + left).round() as i32, (base - top).round() as i32, None);
                    x += adv;
                    continue;
                }
            }
            let Some((m, bmp)) = self.glyph_k(ch, px, k).map(|(m, b)| (*m, b.clone())) else { continue };
            // (somewhere far out, by a setting gone wrong: not there, and the sums still work out)
            // (half way between two pixels: always to the right one. round() goes away from nought, so
            // a letter that began left of the picture (a part of a page drawn again) stood a pixel
            // to the left of where the whole page had it)
            let gx = (x + m.xmin as f32 + 0.5).floor().clamp(-1e6, 1e6) as i32;
            let gy = (base - m.height as f32 - m.ymin as f32 + 0.5).floor().clamp(-1e6, 1e6) as i32;
            let data = pm.data_mut();
            for row in 0..m.height as i32 {
                let y = gy + row;
                if y < 0 || y >= h { continue; }
                for colx in 0..m.width as i32 {
                    let px_x = gx + colx;
                    if px_x < 0 || px_x >= w { continue; }
                    let cov = bmp[(row as usize) * m.width + colx as usize] as u32;
                    if cov == 0 { continue; }
                    let a = cov * cp.alpha() as u32 / 255;
                    let i = ((y * w + px_x) * 4) as usize;
                    let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
                    for k in 0..4 {
                        let s = src[k] as u32 * cov / 255;
                        data[i + k] = (s + data[i + k] as u32 * (255 - a) / 255) as u8;
                    }
                }
            }
            x += m.advance_width;
        }
        x
    }

    /// a rounded box's edge alone, `bw` thick, what's under it left as it is. Drawn as a box with its
    /// inside cut out, the cut went through the bar as well: the wallpaper showed in every empty
    /// workspace's square. (pill and clear_box as before, so each style keeps its own shape; what was
    /// there is put back by the share that was cut)
    #[allow(clippy::too_many_arguments)]
    pub fn edge_only(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, bw: f32, line: Color) {
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let (x0, x1) = (((x + bw).floor() as i32 - 1).clamp(0, cw) as usize, ((x + w - bw).ceil() as i32 + 1).clamp(0, cw) as usize);
        let (y0, y1) = (((y + bw).floor() as i32 - 1).clamp(0, ch) as usize, ((y + h - bw).ceil() as i32 + 1).clamp(0, ch) as usize);
        let grab = |pm: &mut PixmapMut| -> Vec<u8> { let d = pm.data_mut(); (y0..y1).flat_map(|py| d[(py * cw as usize + x0) * 4..(py * cw as usize + x1.max(x0)) * 4].to_vec()).collect() };
        let under = grab(pm);
        Painter::pill(pm, x, y, w, h, r, line);
        let full = grab(pm);
        Painter::clear_box(pm, x + bw, y + bw, w - 2.0 * bw, h - 2.0 * bw, (r - bw).max(0.0));
        let row = x1.saturating_sub(x0) * 4;
        let d = pm.data_mut();
        for (k, py) in (y0..y1).enumerate() {
            let a = (py * cw as usize + x0) * 4;
            for (i, px) in d[a..a + row].chunks_exact_mut(4).enumerate() {
                let o = k * row + i * 4;
                let (was, now) = (full[o + 3] as u32, px[3] as u32);
                if now >= was { continue; }
                for c in 0..4 { px[c] = (px[c] as u32 + (under[o + c] as u32 * (was - now) + was / 2) / was).min(255) as u8; }
            }
        }
    }

    /// a rounded box's inside made see-through (what's under it gone, its edge pixels by their
    /// share): the middle of each row zeroed outright, not through tiny-skia's path filler
    pub fn clear_box(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
        let _part = crate::prof::Part::new(&crate::prof::PILL_NS);
        if !(w > 0.0 && h > 0.0) { return; }
        // (the Fluid style: a card's edge is a bubble, its inside is cut as the same bubble; a plain
        // box cut out of a bubble left its outline in dashes)
        if bubbles_here(pm, x, y, w, h, r) { blob_draw(pm, x, y, w, h, (r * 1.5).min(w.min(h) * 0.46), Color::BLACK, true); return; }
        let lk = look();
        let r = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let (hx, hy) = (w / 2.0, h / 2.0);
        let (mx, my) = (x + hx, y + hy);
        let cut = lk.chamfer && r > 1.5;
        let r = if cut { (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4) } else { r };
        // (its continuous corner worked out once for the box, not for each pixel of its edge)
        let corner_sn = smooth_corner(r, hx.min(hy), lk.smooth);
        let sdf = |px: f32, py: f32| -> f32 { box_sdf(px, py, mx, my, hx, hy, r, cut, corner_sn) };
        let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
        let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
        if x0 >= x1 || y0 >= y1 { return; }
        let data = pm.data_mut();
        let fade = |d: &mut [u8], cov: f32| { let keep = ((1.0 - cov) * 256.0) as u32; for v in d.iter_mut() { *v = ((*v as u32 * keep) >> 8) as u8; } };
        for py in y0..y1 {
            let yc = py as f32 + 0.5;
            let row = &mut data[(py * cw * 4) as usize..((py + 1) * cw * 4) as usize];
            let mut l = x0;
            while l < x1 {
                let d = sdf(l as f32 + 0.5, yc);
                if d <= -0.5 { break; }
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 { fade(&mut row[(l * 4) as usize..(l * 4 + 4) as usize], cov); }
                l += 1;
            }
            let mut rr = x1 - 1;
            while rr >= l {
                let d = sdf(rr as f32 + 0.5, yc);
                if d <= -0.5 { break; }
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 { fade(&mut row[(rr * 4) as usize..(rr * 4 + 4) as usize], cov); }
                rr -= 1;
            }
            if l <= rr { row[(l * 4) as usize..((rr + 1) * 4) as usize].fill(0); }
        }
    }

    /// a rounded box with a line round it, `bw` px thick, inside its edge (px, as pill): the line
    /// and the fill worked out together from one distance to the edge, the fill's edge exactly `bw`
    /// in all the way round. Drawn as a box in the line's colour, its inside cut out and filled, the
    /// cut's soft pixels and the fill's met at the same spot and left it part see-through (the
    /// light behind showing on every curve), and a fill drawn a px in with a corner a px smaller
    /// isn't a px in along a continuous corner: the line came out thicker and whiter at the corners.
    /// The Fluid style's bubbles and Liquid glass draw their own way (pill), as before
    #[allow(clippy::too_many_arguments)]
    pub fn outlined(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color, bw: f32, line: Color) {
        if bw <= 0.0 || line.alpha() <= 0.003 { Painter::pill(pm, x, y, w, h, r, fill); return; }
        // (Liquid glass: one glass card the whole size, its outline drawn plainly over its edge. Two
        // cards (the line's, and the fill's inside it) each brought their own rim and shadow: a ring
        // inside the line and dark corners round it)
        if GLASSY.with(|b| b.get()) && !bubbles_here(pm, x, y, w, h, r) {
            Painter::pill(pm, x, y, w, h, r, fill);
            Painter::outlined_plain(pm, x, y, w, h, r, Color::TRANSPARENT, bw, line);
            return;
        }
        if bubbles_here(pm, x, y, w, h, r) || GLASSY.with(|b| b.get()) {
            // (nothing in it but what's under it: the ring round a picked logo or picture. Its inside is
            // cut out of the line, and what it goes round went with that: the tile stood there empty)
            let under = (fill.alpha() <= 0.003).then(|| Under::take(pm, x - bw, y - bw, w + 2.0 * bw, h + 2.0 * bw));
            Painter::pill(pm, x, y, w, h, r, line);
            Painter::clear_box(pm, x + bw, y + bw, w - 2.0 * bw, h - 2.0 * bw, (r - bw).max(0.0));
            match under {
                Some(u) => u.back(pm),
                None => Painter::pill(pm, x + bw, y + bw, w - 2.0 * bw, h - 2.0 * bw, (r - bw).max(0.0), fill),
            }
            return;
        }
        Painter::outlined_plain(pm, x, y, w, h, r, fill, bw, line);
        if look().manga { crate::manga::tone(pm, x, y, w, h, fill); }
    }

    /// `outlined` always drawn plain (a card that must stay solid whatever the style)
    #[allow(clippy::too_many_arguments)]
    pub fn outlined_plain(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color, bw: f32, line: Color) {
        let _part = crate::prof::Part::new(&crate::prof::PILL_NS);
        if !(w > 0.0 && h > 0.0) { return; }
        let lk = look();
        let r = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let (hx, hy) = (w / 2.0, h / 2.0);
        let (mx, my) = (x + hx, y + hy);
        let cut = lk.chamfer && r > 1.5;
        let r = if cut { (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4) } else { r };
        let corner_sn = smooth_corner(r, hx.min(hy), lk.smooth);
        let sdf = |px: f32, py: f32| -> f32 { box_sdf(px, py, mx, my, hx, hy, r, cut, corner_sn) };
        // (Manga: the line as a pen draws it, heavier here and lighter there; `deep`: as far in as
        // it can reach, the solid middle starts past it)
        let pen = lk.manga && bw >= 1.0 && w >= 28.0 && h >= 20.0;
        let (ps, bw) = (bw.max(1.0), if pen { bw * 1.45 } else { bw });
        let deep = if pen { bw * 1.31 } else { bw };
        let pre = |c: Color| { let c = c.premultiply(); [c.red(), c.green(), c.blue(), c.alpha()] };
        let (lp, fp) = (pre(line), pre(fill));
        // (the fill as bytes, premultiplied, for the solid middle)
        let fs: [u8; 4] = std::array::from_fn(|k| (fp[k] * 255.0).round().clamp(0.0, 255.0) as u8);
        let mut keep: Option<[u8; 256]> = None;
        // (a pixel: its share of the line and of the fill, over what's there)
        let put = |d: &mut [u8], cl: f32, cf: f32| {
            let a = lp[3] * cl + fp[3] * cf;
            if a <= 0.0 { return; }
            for k in 0..4 { d[k] = ((lp[k] * cl + fp[k] * cf) * 255.0 + d[k] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8; }
        };
        let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
        let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
        if x0 >= x1 || y0 >= y1 { return; }
        let data = pm.data_mut();
        for py in y0..y1 {
            let yc = py as f32 + 0.5;
            let row = &mut data[(py * cw * 4) as usize..((py + 1) * cw * 4) as usize];
            let px_at = |row: &mut [u8], px: i32, d: f32| {
                let co = (0.5 - d).clamp(0.0, 1.0);
                let bw = if pen { bw * crate::manga::press(px as f32, yc, ps) } else { bw };
                let cf = (0.5 - d - bw).clamp(0.0, 1.0);
                if co > 0.0 { put(&mut row[(px * 4) as usize..(px * 4 + 4) as usize], co - cf, cf); }
            };
            // (from either side until a pixel is wholly fill; between, the fill alone)
            let mut l = x0;
            while l < x1 { let d = sdf(l as f32 + 0.5, yc); if d + deep <= -0.5 { break; } px_at(row, l, d); l += 1; }
            let mut rr = x1 - 1;
            while rr >= l { let d = sdf(rr as f32 + 0.5, yc); if d + deep <= -0.5 { break; } px_at(row, rr, d); rr -= 1; }
            if l <= rr {
                // (the solid middle as pill_plain does it: copied when the fill is opaque, else one
                // table for what's kept of what's under; per pixel in floats it was most of a
                // hub's draw in the outlined styles, 9 ms of 11)
                let span = &mut row[(l * 4) as usize..((rr + 1) * 4) as usize];
                if fs[3] == 255 { fill4(span, fs); }
                else if fs[3] > 0 || fs != [0; 4] {
                    let lut = keep.get_or_insert_with(|| { let ia = 255 - fs[3] as u32; std::array::from_fn::<u8, 256, _>(|v| ((v as u32 * ia + 127) / 255) as u8) });
                    for d in span.chunks_exact_mut(4) { for k in 0..4 { d[k] = fs[k].saturating_add(lut[d[k] as usize]); } }
                }
            }
        }
    }

    /// a rounded box, filled. Drawn here, not by tiny-skia's path filler (that was 5 of a hub's
    /// 7.5 ms): each row's solid middle blended straight, only the pixels at its edge given their
    /// share of coverage (from the distance to the rounded edge)
    pub fn pill(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        let _part = crate::prof::Part::new(&crate::prof::PILL_NS);
        if !(w > 0.0 && h > 0.0) || col.alpha() <= 0.0 { return; }
        // (Liquid glass bending the wallpaper: the menu's own box is glass edge to edge (glass_pane);
        // its fill under that would never be seen. Not a picture made on the side, a preview's: its ground
        // was left out, and what was drawn on it stood on the glass)
        if GLASSY.with(|b| b.get()) && w >= pm.width() as f32 - 8.0 && h >= pm.height() as f32 - 40.0 && crate::finish::glass_live() && crate::finish::glass_canvas_now().is_none_or(|c| c == (pm.width(), pm.height())) { return; }
        // (the Fluid style's bubbles: cards, tiles and buttons on a menu's page, not its own box (at
        // the canvas's edge), nor lines, tracks and dots (under 36 px across))
        if bubbles_here(pm, x, y, w, h, r) { blob_draw(pm, x, y, w, h, (r * 1.5).min(w.min(h) * 0.46), col, false); return; }
        // (Liquid glass: cards and tiles (not the menu's own box, nor small things) get the glass's
        // lit rim over their fill)
        // (not the menu's own box, which reaches the canvas's edges; a row half scrolled out is one)
        let glassy = GLASSY.with(|b| b.get()) && w >= 56.0 && h >= 56.0 && r > 2.0 && {
            let (cw, ch) = (pm.width() as f32, pm.height() as f32);
            x > 4.0 && x + w < cw - 4.0 && (y > 4.0 || y + h < ch - 4.0)
        };
        if glassy {
            // (a card's fill is glass; something faint laid over (the pointer's light on a row) is
            // faint glass, coming in with it)
            let op = ((col.alpha() - 0.02) / 0.11).clamp(0.0, 1.0);
            // (its colour a tint over the glass, not a fill: the glass shows through; a lit one (a
            // tile that's on) stronger; laid with the glass, in the same pass)
            let cap = if col.alpha() > 0.9 { 0.5 } else { 0.3 };
            let tint = Color::from_rgba(col.red(), col.green(), col.blue(), col.alpha().min(cap)).unwrap_or(col);
            if op > 0.0 && crate::finish::glass_card(pm, x, y, w, h, r, op, Some(tint)).is_some() { return; }
            if !crate::finish::glass_live() {
                // (no wallpaper to bend yet: lit glass over the compositor's frost)
                Painter::pill_plain(pm, x, y, w, h, r, col);
                crate::finish::glass(pm, x, y, w, h, r, 0.55);
                return;
            }
        }
        Painter::pill_plain(pm, x, y, w, h, r, col);
        // (Manga: what's on or picked is printed in screentone, not a flat grey)
        if look().manga { crate::manga::tone(pm, x, y, w, h, col); return; }
        // (Frutiger Aero: cards, tiles, buttons and toggles in a menu are glossy; not the menu's own
        // box (its gloss is the panel's), nor hairlines and dots)
        if IN_MENU.with(|b| b.get()) && w >= 14.0 && h >= 12.0 && col.alpha() > 0.08 && look().aero {
            let (cw, ch) = (pm.width() as f32, pm.height() as f32);
            if !(x <= 2.0 && y <= 2.0 && w >= cw - 4.0 && h >= ch - 4.0) {
                let accent = AERO_ACCENT.with(|a| a.get());
                // (the corner its fill has, Roundness in it: given the corner as asked for, the gloss's
                // rim stood out past the fill's rounder corners, a light crescent at each)
                crate::aero::gloss(pm, x, y, w, h, corner_now(r, w, h), 1.0, if h < 30.0 { 0.8 } else { 1.0 }, accent);
            }
        }
    }
    /// the edge of a rounded box, `width` thick inside it, with the very corners pill_plain gives
    /// the box (Roundness, the style, continuous corners): an outline stroked as a plain rounded
    /// rectangle ran apart from the fill inside it at the corners, a dark gap between the two
    #[allow(clippy::too_many_arguments)]
    pub fn ring_plain(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, col: Color) {
        if !(w > 0.0 && h > 0.0 && width > 0.0) || col.alpha() <= 0.0 { return; }
        let lk = look();
        let r = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
        let sa = cp.alpha() as u32;
        let (hx, hy) = (w / 2.0, h / 2.0);
        let (mx, my) = (x + hx, y + hy);
        let cut = lk.chamfer && r > 1.5;
        let r = if cut { (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4) } else { r };
        let corner_sn = smooth_corner(r, hx.min(hy), lk.smooth);
        let hw = width / 2.0;
        let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
        let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
        if x0 >= x1 || y0 >= y1 { return; }
        let data = pm.data_mut();
        // (only near the edge: rows in the middle need just their two ends looked at)
        let reach = (r + width + 2.0).ceil() as i32;
        for py in y0..y1 {
            let yc = py as f32 + 0.5;
            let row = &mut data[(py * cw * 4) as usize..((py + 1) * cw * 4) as usize];
            let near_top_bottom = py < y0 + reach || py >= y1 - reach;
            let mut px = x0;
            while px < x1 {
                if !near_top_bottom && px >= x0 + reach && px < x1 - reach { px = x1 - reach; continue; }
                // (in the band between the edge and `width` inside it)
                let d = box_sdf(px as f32 + 0.5, yc, mx, my, hx, hy, r, cut, corner_sn);
                let cov = ((0.5 - ((d + hw).abs() - hw)).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if cov > 0 {
                    let a = sa * cov / 255;
                    let dp = &mut row[(px * 4) as usize..(px * 4 + 4) as usize];
                    for k in 0..4 { dp[k] = ((src[k] as u32 * cov / 255) + (dp[k] as u32 * (255 - a) + 127) / 255) as u8; }
                }
                px += 1;
            }
        }
    }
    /// a rounded box, plain (no bubble, no glass)
    /// a box's shape as pill_plain draws it: its middle, its half sizes, its corner, whether that's
    /// cut straight, and its continuous corner
    fn pill_shape(x: f32, y: f32, w: f32, h: f32, r: f32) -> (f32, f32, f32, f32, f32, bool, (f32, f32)) {
        // (the look's own corners: rounder or less with Roundness and the style, square, or cut)
        let lk = look();
        let r = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
        let (hx, hy) = (w / 2.0, h / 2.0);
        let cut = lk.chamfer && r > 1.5;
        let r = if cut { (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4) } else { r };
        // (its continuous corner worked out once for the box, not for each pixel of its edge)
        (x + hx, y + hy, hx, hy, r, cut, smooth_corner(r, hx.min(hy), lk.smooth))
    }
    /// the canvas's pixels (x0, y0, x1, y1) that are wholly inside that box, as one rectangle: its
    /// middle, clear of its corners. None: too small to have one
    fn pill_inside(pm: &PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<[i32; 4]> {
        if !(w > 0.0 && h > 0.0) { return None; }
        let (mx, my, hx, hy, r, cut, sn) = Self::pill_shape(x, y, w, h, r);
        let m = r.max(sn.0) + 2.0;
        let (x0, x1) = (((x + m).ceil() as i32).max(0), ((x + w - m).floor() as i32).min(pm.width() as i32));
        let (y0, y1) = (((y + m).ceil() as i32).max(0), ((y + h - m).floor() as i32).min(pm.height() as i32));
        if x1 <= x0 || y1 <= y0 { return None; }
        // (the shape bulges nowhere inwards: its four corners in, all of it is)
        let within = |px: i32, py: i32| box_sdf(px as f32 + 0.5, py as f32 + 0.5, mx, my, hx, hy, r, cut, sn) <= -0.5;
        (within(x0, y0) && within(x1 - 1, y0) && within(x0, y1 - 1) && within(x1 - 1, y1 - 1)).then_some([x0, y0, x1, y1])
    }
    pub fn pill_plain(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        if !(w > 0.0 && h > 0.0) || col.alpha() <= 0.0 { return; }
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
        let sa = cp.alpha() as u32;
        let (mx, my, hx, hy, r, cut, corner_sn) = Self::pill_shape(x, y, w, h, r);
        // the signed distance from a pixel's middle to the box's edge (< 0 inside)
        let sdf = |px: f32, py: f32| -> f32 { box_sdf(px, py, mx, my, hx, hy, r, cut, corner_sn) };
        let blend = |d: &mut [u8], cov: u32| {
            if cov >= 255 && sa == 255 { d.copy_from_slice(&src); return; }
            let a = sa * cov / 255;
            for k in 0..4 { d[k] = ((src[k] as u32 * cov / 255) + (d[k] as u32 * (255 - a) + 127) / 255) as u8; }
        };
        let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(ch));
        let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(cw));
        if x0 >= x1 || y0 >= y1 { return; }
        let data = pm.data_mut();
        let mut keep: Option<[u8; 256]> = None;
        for py in y0..y1 {
            let yc = py as f32 + 0.5;
            let row = &mut data[(py * cw * 4) as usize..((py + 1) * cw * 4) as usize];
            // from the left until a pixel is wholly in, then the same from the right; between, solid
            let mut l = x0;
            while l < x1 {
                let d = sdf(l as f32 + 0.5, yc);
                if d <= -0.5 { break; }
                let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if cov > 0 { blend(&mut row[(l * 4) as usize..(l * 4 + 4) as usize], cov); }
                l += 1;
            }
            let mut rr = x1 - 1;
            while rr >= l {
                let d = sdf(rr as f32 + 0.5, yc);
                if d <= -0.5 { break; }
                let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if cov > 0 { blend(&mut row[(rr * 4) as usize..(rr * 4 + 4) as usize], cov); }
                rr -= 1;
            }
            if l > rr { continue; }
            let span = &mut row[(l * 4) as usize..((rr + 1) * 4) as usize];
            if sa == 255 { fill4(span, src); }
            else {
                // (what's under, kept by the colour's see-through part: one table for the box)
                let lut = keep.get_or_insert_with(|| { let ia = 255 - sa; std::array::from_fn::<u8, 256, _>(|v| ((v as u32 * ia + 127) / 255) as u8) });
                for d in span.chunks_exact_mut(4) { for k in 0..4 { d[k] = src[k].saturating_add(lut[d[k] as usize]); } }
            }
        }
    }
    /// Rounded boxes of one colour laid one over the other (x, y, w, h, r each: a soft shadow's
    /// layers), the very pixels pill_plain gives for each in turn. Row by row: a stretch where the
    /// same layers are solid gets what they'd do to it in one go (a table), and only the few pixels
    /// at a layer's edge go through the layers one at a time. Settings' loose pieces filled their
    /// whole card six times for each frame drawn: half of what a frame took
    /// `hidden`: pixels something laid right after overwrites whatever is there (outlined_hides):
    /// nothing is laid on those
    pub fn pills_stacked(pm: &mut PixmapMut, boxes: &[[f32; 5]], col: Color, hidden: Option<&Hidden>) {
        if col.alpha() <= 0.0 { return; }
        if boxes.len() < 2 || boxes.len() > 8 { for b in boxes { Self::pill_plain(pm, b[0], b[1], b[2], b[3], b[4], col); } return; }
        let (cw, ch) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red(), cp.green(), cp.blue(), cp.alpha()];
        let sa = cp.alpha() as u32;
        // (each layer as pill_plain sees it: its shape, and the canvas's pixels it may touch)
        // (`uy`: its rows whether they're on the canvas or not)
        #[derive(Clone, Copy)]
        struct Layer { mx: f32, my: f32, hx: f32, hy: f32, r: f32, cut: bool, sn: (f32, f32), x0: i32, x1: i32, y0: i32, y1: i32, uy: (i32, i32) }
        let layers: Vec<Layer> = boxes.iter().filter(|b| b[2] > 0.0 && b[3] > 0.0).filter_map(|b| {
            let (mx, my, hx, hy, r, cut, sn) = Self::pill_shape(b[0], b[1], b[2], b[3], b[4]);
            let uy = (b[1].floor() as i32, (b[1] + b[3]).ceil() as i32);
            let (y0, y1) = (uy.0.max(0), uy.1.min(ch));
            let (x0, x1) = ((b[0].floor() as i32).max(0), ((b[0] + b[2]).ceil() as i32).min(cw));
            (x0 < x1 && y0 < y1).then_some(Layer { mx, my, hx, hy, r, cut, sn, x0, x1, y0, y1, uy })
        }).collect();
        if layers.is_empty() { return; }
        // (what one layer does to a solid pixel, and what 2, 3, ... of them do: tables)
        let ia = 255 - sa;
        let once: [u8; 256] = std::array::from_fn(|v| ((v as u32 * ia + 127) / 255) as u8);
        let one = |k: usize, v: u8| src[k].saturating_add(once[v as usize]);
        let mut times: Vec<[[u8; 256]; 4]> = Vec::with_capacity(layers.len() + 1);
        times.push(std::array::from_fn(|_| std::array::from_fn(|v| v as u8)));
        for n in 0..layers.len() { let was = times[n]; times.push(std::array::from_fn(|k| std::array::from_fn(|v| one(k, was[k][v])))); }
        let edge = |d: &mut [u8; 4], cov: u32| {
            if cov >= 255 && sa == 255 { *d = src; return; }
            let a = sa * cov / 255;
            for k in 0..4 { d[k] = ((src[k] as u32 * cov / 255) + (d[k] as u32 * (255 - a) + 127) / 255) as u8; }
        };
        let (top, bottom) = (layers.iter().map(|l| l.y0).min().unwrap_or(0), layers.iter().map(|l| l.y1).max().unwrap_or(0));
        let nl = layers.len();
        // (a row's shape: its pixels at a layer's edge (where, which layer, how much of the pixel
        // it covers), in order; where the solid stretches begin and end; each layer's solid
        // stretch. It depends on the boxes alone, not on what's on the canvas)
        // (measured from the whole pixel the first layer's middle is in, (ox, oy): the very numbers
        // measuring from the canvas's corner gives (a number less its own whole part loses nothing,
        // nor does one near it), and the same ones wherever the stack is moved to by whole pixels,
        // however much of it is on the canvas. `py`, the pixels: from there too)
        let (ox, oy) = (layers[0].mx.floor() as i32, layers[0].my.floor() as i32);
        let (fx, fy) = (ox as f32, oy as f32);
        let shape = |py: i32, edges: &mut Vec<(i32, u8, u32)>, cuts: &mut Vec<i32>, solid: &mut [(i32, i32); 8]| {
            let yc = py as f32 + 0.5;
            for (i, l) in layers.iter().enumerate() {
                solid[i] = (0, 0);
                let l = &Layer { mx: l.mx - fx, my: l.my - fy, x0: l.x0 - ox, x1: l.x1 - ox, y0: l.uy.0 - oy, y1: l.uy.1 - oy, ..*l };
                if py < l.y0 || py >= l.y1 { continue; }
                let sdf = |px: i32| box_sdf(px as f32 + 0.5, yc, l.mx, l.my, l.hx, l.hy, l.r, l.cut, l.sn);
                // (pill_plain's own walk: from the left until a pixel is wholly in, then from the right)
                let mut a = l.x0;
                while a < l.x1 {
                    let d = sdf(a);
                    if d <= -0.5 { break; }
                    let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                    if cov > 0 { edges.push((a, i as u8, cov)); }
                    a += 1;
                }
                let mut b = l.x1 - 1;
                while b >= a {
                    let d = sdf(b);
                    if d <= -0.5 { break; }
                    let cov = ((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                    if cov > 0 { edges.push((b, i as u8, cov)); }
                    b -= 1;
                }
                if a <= b { solid[i] = (a, b + 1); cuts.push(a); cuts.push(b + 1); }
            }
            edges.sort_unstable_by_key(|e| (e.0, e.1));
            cuts.sort_unstable();
            cuts.dedup();
        };
        let data = pm.data_mut();
        let mut was: Vec<[u8; 4]> = Vec::new();
        // (a row laid on the canvas from its shape)
        let mut lay = |py: i32, edges: &[(i32, u8, u32)], cuts: &[i32], solid: &[(i32, i32); 8]| {
            // (the row of the canvas, and what's hidden counted from the stack's corner as the rest is)
            let (ha, hb) = hidden.map_or((0, 0), |h| h.at(py + oy));
            let (ha, hb) = if hb > ha { (ha - ox, hb - ox) } else { (0, 0) };
            let shown = |x: i32| !(x >= ha && x < hb);
            let row = &mut data[((py + oy) * cw * 4) as usize..((py + oy + 1) * cw * 4) as usize];
            // (a pixel counted from the stack's corner, in the canvas's row)
            let spot = |x: i32| ((x + ox) * 4) as usize;
            // (the edge pixels as they are now: the stretches below go over them too)
            was.clear();
            let mut last = i32::MIN;
            for e in edges.iter().filter(|e| shown(e.0)) {
                if e.0 != last { last = e.0; was.push([row[spot(e.0)], row[spot(e.0) + 1], row[spot(e.0) + 2], row[spot(e.0) + 3]]); }
            }
            for c in cuts.windows(2) {
                let (a, b) = (c[0], c[1]);
                let n = solid[..nl].iter().filter(|s| s.0 <= a && b <= s.1).count();
                if n == 0 { continue; }
                let t = &times[n];
                // (not under what hides it: before that, and after it)
                let parts = if hb > ha { [(a, ha.clamp(a, b)), (hb.clamp(a, b), b)] } else { [(a, b), (b, b)] };
                for (from, to) in parts {
                    if to <= from { continue; }
                    for d in row[spot(from)..spot(to)].chunks_exact_mut(4) { for k in 0..4 { d[k] = t[k][d[k] as usize]; } }
                }
            }
            // (the edge pixels: every layer in its turn, from what was there)
            let (mut i, mut seen) = (0, 0);
            while i < edges.len() {
                let x = edges[i].0;
                let mut j = i;
                while j < edges.len() && edges[j].0 == x { j += 1; }
                if shown(x) {
                    let mut d = was[seen];
                    seen += 1;
                    let mut at = i;
                    for (li, s) in solid[..nl].iter().enumerate() {
                        if x >= s.0 && x < s.1 { for k in 0..4 { d[k] = one(k, d[k]); } }
                        else if at < j && edges[at].1 as usize == li { edge(&mut d, edges[at].2); at += 1; }
                    }
                    row[spot(x)..spot(x) + 4].copy_from_slice(&d);
                }
                i = j;
            }
        };
        // (the same boxes as a moment ago, there or a whole number of pixels from there (a piece
        // of Settings that hasn't moved, or scrolls): each row's shape is kept from when it was
        // first on the canvas. Working the shapes out, a power for each pixel of six corners
        // four times over, was a third of each picture of Settings)
        let key = StackKey::of(layers.iter().map(|l| [l.mx - fx, l.my - fy, l.hx, l.hy, l.r, if l.cut { 1.0 } else { 0.0 }, l.sn.0, l.sn.1, (l.x0 - ox) as f32, (l.x1 - ox) as f32, (l.uy.0 - oy) as f32, (l.uy.1 - oy) as f32]));
        let first = layers.iter().map(|l| l.uy.0).min().unwrap_or(0) - oy;
        let count = (layers.iter().map(|l| l.uy.1).max().unwrap_or(0) - oy - first).max(0) as usize;
        // (seen a moment ago and here again: kept from now on. Not at once: a piece under the
        // fingers on a touchpad is somewhere else within a pixel for every picture)
        let kept = key.and_then(|k| stack_kept(&k).or_else(|| stack_seen(&k).then(|| stack_keep(k, StackShape::new(first, count)))));
        let mut edges: Vec<(i32, u8, u32)> = Vec::new();
        let mut solid = [(0i32, 0i32); 8];
        let mut cuts: Vec<i32> = Vec::with_capacity(16);
        let mut kept = kept.as_ref().map(|k| k.borrow_mut());
        for py in top - oy..bottom - oy {
            if let Some(k) = kept.as_mut() {
                let i = match k.row(py) { Some(i) => i, None => {
                    edges.clear();
                    cuts.clear();
                    shape(py, &mut edges, &mut cuts, &mut solid);
                    k.put(py, &edges, &cuts, solid)
                } };
                let r = &k.uniq[i];
                if r.edges.0 == r.edges.1 && r.cuts.0 == r.cuts.1 { continue; }
                lay(py, &k.edges[r.edges.0 as usize..r.edges.1 as usize], &k.cuts[r.cuts.0 as usize..r.cuts.1 as usize], &r.solid);
                continue;
            }
            edges.clear();
            cuts.clear();
            shape(py, &mut edges, &mut cuts, &mut solid);
            if edges.is_empty() && cuts.is_empty() { continue; }
            lay(py, &edges, &cuts, &solid);
        }
    }
    /// The pixels that `outlined` with these overwrites whatever lies there, row by row: a
    /// solid fill's middle, or a whole card of Bedrock's glass. None when what's under may show
    /// (a see-through fill, the Fluid style's bubbles, glass that bends a copy of the wallpaper),
    /// or it can't be said. What's laid under it first needn't be laid there
    #[allow(clippy::too_many_arguments)]
    pub fn outlined_hides(pm: &PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Color, bw: f32, line: Color) -> Option<Hidden> {
        if !(w > 0.0 && h > 0.0) || BUBBLY.with(|b| b.get()) || look().manga { return None; }
        let lined = !(bw <= 0.0 || line.alpha() <= 0.003);
        if GLASSY.with(|b| b.get()) {
            // (pill's own way for a card of glass: not the menu's own box, big enough, clear of the canvas's edges)
            let (cw, ch) = (pm.width() as f32, pm.height() as f32);
            if w >= cw - 8.0 && h >= ch - 40.0 { return None; }
            if !(w >= 56.0 && h >= 56.0 && r > 2.0 && x > 4.0 && x + w < cw - 4.0 && (y > 4.0 || y + h < ch - 4.0)) { return None; }
            if crate::finish::glass_live() {
                // (a whole card: the fill solid enough for all of its glass)
                if (fill.alpha() - 0.02) / 0.11 < 1.0 { return None; }
                return crate::finish::real_hides(pm, x, y, w, h, r);
            }
            // (no glass to make it of (Islands over its forest: the window isn't glass): pill fills
            // it plainly and lays the light on its rim, so a solid one hides as any solid card does)
        }
        if fill.premultiply().to_color_u8().alpha() != 255 || (fill.alpha() * 255.0).round() < 255.0 { return None; }
        let [x0, y0, x1, y1] = Self::pill_inside(pm, x, y, w, h, r)?;
        // (past the line, which a pen may press wider)
        let m = if lined { (bw.max(1.0) * 2.0).ceil() as i32 + 1 } else { 0 };
        if !(x1 - x0 > 2 * m && y1 - y0 > 2 * m) { return None; }
        // (and the rows above and below that, between its corners: its straight top and bottom
        // cover those as wholly. Left out, a card's shadow was laid across its whole width there,
        // as many rows as its corners are tall, only to be written over)
        let (ya, yb) = ((y.ceil() as i32 + 1 + m).max(0), ((y + h).floor() as i32 - 1 - m).min(pm.height() as i32));
        let (mx, my, hx, hy, rr, cut, sn) = Self::pill_shape(x, y, w, h, r);
        let deep = |px: i32, py: i32| box_sdf(px as f32 + 0.5, py as f32 + 0.5, mx, my, hx, hy, rr, cut, sn) <= -(m as f32) - 0.5;
        let tall = ya <= y0 + m && yb >= y1 - m && deep(x0 + m, ya) && deep(x1 - m - 1, ya) && deep(x0 + m, yb - 1) && deep(x1 - m - 1, yb - 1);
        Some(if tall { Hidden::rect([x0 + m, ya, x1 - m, yb]) } else { Hidden::rect([x0 + m, y0 + m, x1 - m, y1 - m]) })
    }

}

// ── the look's shapes (Settings → Appearance → Style & colours), as core/Theme.qml had them ──
/// what the style and the settings say of shapes: how much rounder (or less) every corner is
/// than it's drawn here (the sizes in this program are the shell's at Roundness 10: the style's
/// factor times your Roundness, less that 10), square corners (Terminal, Concrete, or Roundness
/// 0), corners cut straight across (Cyberpunk), and wavy lines
#[derive(Clone, Copy, Debug)]
pub struct Look { pub round: f32,
    /// the same with Roundness no higher than it is at first (12): what small cards keep to
    pub calm: f32, pub square: bool, pub chamfer: bool, pub wavy: bool,
    /// the style's outlines: how thick on panels, cards and controls (0: none), and whose colour
    /// ("accent", "accentSoft", "ink", "rule")
    pub outline: f32, pub outline_role: &'static str,
    /// its own effect for menus coming and going ("fjord"…; "": the usual way), how long it takes (ms)
    pub fx: &'static str, pub fx_in: f32, pub fx_out: f32,
    /// a shadow with a hard edge, this far down and across (Doodle, Concrete; 0: the soft one)
    pub hard_shadow: f32,
    /// the panels' finishes (Settings → Effects): their material ("concrete", "paper", "steel",
    /// "lacquer"; "": a flat fill) and how much of it shows, film grain, the edge light
    pub material: &'static str, pub mat_strength: f32, pub grain: bool, pub edge_light: bool,
    /// continuous corners (Appearance → Corner smoothing, theme.cornerSmoothing; 0: round as a circle)
    pub smooth: f32,
    /// menus' cards, tiles and buttons as soft, slowly moving bubbles (the Fluid style)
    pub blobs: bool,
    /// Liquid glass: menus, cards and tiles get the glass's lit rim and sheen (finish::glass)
    pub liquid: bool,
    /// the Christmas style: lights along the bar, snow on panels, snowfall in menus (finish::festive)
    pub festive: bool,
    /// Frutiger Aero: glossy domed panels, cards and controls (aero.rs)
    pub aero: bool,
    /// Aqua Aero (Frutiger Aero under the sea): fish, seaweed and water light in the menus (aqua.rs)
    pub aqua: bool,
    /// Dark Aero (Frutiger Aero in black glass): a dark gloss with silver edges (aero.rs)
    pub noir: bool,
    /// Dark Aero in light mode: its glass is charcoal, with more light on it (in dark mode it's true black)
    pub charcoal: bool,
    /// Manga: pen-weight outlines, screentone and focus lines on the panels (manga.rs)
    pub manga: bool,
    /// game mode stripping the shell down: the style's effects off (it's drawn plain)
    pub lean: bool }

/// the look now (read again when the settings file changes, looked at four times a second at most)
/// the style in use, as its file says (themes/styles: name, material, fonts…); read once a second at most
pub fn style_now() -> serde_json::Value {
    use std::cell::RefCell;
    thread_local! { static S: RefCell<(serde_json::Value, Option<std::time::Instant>)> = const { RefCell::new((serde_json::Value::Null, None)) }; }
    S.with(|c| {
        let mut c = c.borrow_mut();
        if c.1.is_none_or(|t| t.elapsed().as_millis() > 1000) {
            let v = crate::prefs::load();
            let id = v["theme"]["style"].as_str().unwrap_or("material").to_string();
            let raw = crate::helper::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default().into_iter().find(|s| s["id"].as_str() == Some(id.as_str())).unwrap_or_default();
            // (with what it is in light mode, where it has a set for that: Dark Aero is see-through there)
            c.0 = crate::makepal::schemed(raw, &v["theme"]);
            c.1 = Some(std::time::Instant::now());
        }
        c.0.clone()
    })
}
/// one value of the style in use
pub fn style_value(key: &str) -> serde_json::Value { style_now()[key].clone() }

thread_local! { static BOXY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// what's drawn while this is kept has no round corners and none of the style's effects (Settings
/// as a terminal draws)
pub struct Boxy(bool);
pub fn boxy() -> Boxy { Boxy(BOXY.with(|b| b.replace(true))) }
impl Drop for Boxy { fn drop(&mut self) { BOXY.with(|b| b.set(self.0)); } }

pub fn look() -> Look {
    let l = look_set();
    if !BOXY.with(|b| b.get()) { return l; }
    Look { round: 0.0, square: true, chamfer: false, wavy: false, hard_shadow: 0.0, smooth: 0.0, blobs: false, liquid: false, festive: false, aero: false, aqua: false, noir: false, charcoal: false, manga: false, ..l }
}

fn look_set() -> Look {
    use std::cell::Cell;
    thread_local! {
        static L: Cell<(Look, Option<std::time::Instant>, Option<(std::time::SystemTime, u64)>)> = const { Cell::new((Look { round: 0.0, calm: 0.0, square: false, chamfer: false, wavy: false, outline: 0.0, outline_role: "rule", fx: "", fx_in: 420.0, fx_out: 560.0, hard_shadow: 0.0, material: "", mat_strength: 1.0, grain: false, edge_light: false, smooth: 0.0, blobs: false, liquid: false, festive: false, aero: false, aqua: false, noir: false, charcoal: false, manga: false, lean: false }, None, None)) };
    }
    L.with(|l| {
        let (mut look, at, stamp) = l.get();
        if at.is_some_and(|t| t.elapsed().as_millis() < 250) { return look; }
        // (the time of the settings as they're kept, not the file's own: a style set from outside
        // (`monolith set`) was seen here up to 50 ms before what's kept was read again, and its
        // corners and edges stayed the last style's until something else was changed)
        let t = crate::settings::stamp();
        let lean = crate::settings::lean();
        if at.is_none() || t != stamp || lean != look.lean {
            let v = crate::prefs::load();
            let th = &v["theme"];
            let id = th["style"].as_str().unwrap_or("material");
            let style = crate::helper::shell_dir().map(|d| crate::makepal::styles(&d)).unwrap_or_default().into_iter().find(|s| s["id"].as_str() == Some(id)).unwrap_or_default();
            let setting = th["radius"].as_f64().unwrap_or(12.0) as f32;
            let square = style["square"].as_bool() == Some(true) || setting <= 0.0;
            let name = |t: &str, list: &[&'static str]| -> &'static str { list.iter().find(|x| **x == t).copied().unwrap_or("") };
            let fx = style["fx"].as_str().unwrap_or(if style["glitch"].as_bool() == Some(true) { "cyber" } else { "" });
            // (Frutiger Aero → Bubble animations off: menus, notifications and the lock come and
            // go the plain way, the look stays)
            let fx = if fx == "aero" && th["aero"]["effects"].as_bool() == Some(false) { "" } else { fx };
            look = Look { round: setting * style["radiusScale"].as_f64().unwrap_or(1.0) as f32 - 10.0, calm: setting.min(12.0) * style["radiusScale"].as_f64().unwrap_or(1.0) as f32 - 10.0, square, chamfer: style["chamfer"].as_bool() == Some(true), wavy: th["wavyLines"].as_bool() == Some(true),
                outline: style["outline"][0].as_f64().unwrap_or(0.0) as f32, outline_role: { let r = name(style["outlineRole"].as_str().unwrap_or("rule"), &["accent", "accentSoft", "ink", "text", "rule"]); if r.is_empty() { "rule" } else { r } },
                fx: name(fx, &["liquid", "terminal", "paper", "fjord", "doodle", "cyber", "concrete", "industrial", "luxe", "fluid", "christmas", "aero", "manga"]),
                fx_in: style["fxIn"].as_f64().unwrap_or(420.0) as f32, fx_out: style["fxOut"].as_f64().unwrap_or(560.0) as f32,
                hard_shadow: style["hardShadow"].as_f64().unwrap_or(0.0) as f32,
                material: {
                    // (the one picked, else the style's own; none for the see-through Liquid glass)
                    let picked = th["material"].as_str().unwrap_or("");
                    let m = if picked == "none" || style["liquid"].as_bool() == Some(true) { "" } else if !picked.is_empty() { picked } else { style["material"].as_str().unwrap_or("") };
                    name(m, &["concrete", "paper", "steel", "lacquer"])
                },
                mat_strength: th["materialStrength"].as_f64().unwrap_or(1.0).clamp(0.0, 1.5) as f32,
                grain: th["effects"]["grain"].as_bool() == Some(true),
                edge_light: th["effects"]["edge"].as_bool() == Some(true),
                // (the shell's Theme.cornerSmooth: off with square corners or continuous corners off)
                blobs: style["blobs"].as_bool() == Some(true),
                liquid: style["liquid"].as_bool() == Some(true),
                festive: style["festive"].as_bool() == Some(true),
                aero: style["aero"].as_bool() == Some(true),
                aqua: style["aqua"].as_bool() == Some(true),
                noir: style["noir"].as_bool() == Some(true),
                charcoal: style["noir"].as_bool() == Some(true) && th["mode"].as_str() == Some("light"),
                manga: style["manga"].as_bool() == Some(true),
                smooth: if square || th["continuousCorners"].as_bool() == Some(false) { 0.0 } else { th["cornerSmoothing"].as_f64().unwrap_or(0.6).clamp(0.0, 1.0) as f32 }, lean };
            if lean { look.fx = ""; look.blobs = false; look.liquid = false; look.festive = false; look.aero = false; look.aqua = false; look.noir = false; look.charcoal = false; look.manga = false; look.hard_shadow = 0.0; }
        }
        l.set((look, Some(std::time::Instant::now()), t));
        look
    })
}

/// a box's corner as it's drawn (`r` its base, Roundness and the style applied): for what has to
/// match a drawn shape, a menu's blur behind it
/// a box's shape as a mask, cut exactly as a card's (its corner as Roundness makes it, continuous
/// corners, the Cyberpunk style's cut corner): what's drawn over a card (a widget's level, filling
/// it) stays inside its edge. A round mask over Cyberpunk's cut card left a gap at one corner and
/// poked out past the cut at the other
pub fn box_mask(m: &mut tiny_skia::Mask, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if !(w > 0.0 && h > 0.0) { return; }
    let lk = look();
    let r = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (mx, my) = (x + hx, y + hy);
    let cut = lk.chamfer && r > 1.5;
    let r = if cut { (w.min(h) * 0.24).clamp(4.0, 18.0).min(r * 1.4) } else { r };
    let sn = smooth_corner(r, hx.min(hy), lk.smooth);
    let (mw, mh) = (m.width() as i32, m.height() as i32);
    let (x0, x1) = ((x.floor() as i32).max(0), ((x + w).ceil() as i32).min(mw));
    let (y0, y1) = ((y.floor() as i32).max(0), ((y + h).ceil() as i32).min(mh));
    let data = m.data_mut();
    for py in y0..y1 {
        for px in x0..x1 {
            let d = box_sdf(px as f32 + 0.5, py as f32 + 0.5, mx, my, hx, hy, r, cut, sn);
            data[(py * mw + px) as usize] = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
}
thread_local! { static CUT_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) }; }
/// the scale of what cut_now is asked about (the cut is at most 18 px of the picture, not of the screen)
pub fn cut_scale(s: i32) { CUT_SCALE.with(|c| c.set(s.max(1) as f32)); }
/// how much of a box's bottom right corner is cut off (logical), its corner being `r` as drawn;
/// None when its corners are round, or there are none
pub fn cut_now(r: f32, w: f32, h: f32) -> Option<f32> {
    if !look().chamfer || r <= 1.5 { return None; }
    let s = CUT_SCALE.with(|c| c.get());
    Some((w.min(h) * 0.24).clamp(4.0 / s, 18.0 / s).min(r * 1.4))
}
/// what shapes boxes now (Roundness, the style's corners): another number, other corners
pub fn shape_stamp() -> u64 {
    let l = look();
    (l.round.to_bits() as u64) << 32 | (l.smooth.to_bits() as u64 & !3) | (l.square as u64) << 1 | l.chamfer as u64
}
pub fn corner_now(r: f32, w: f32, h: f32) -> f32 { corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &look()) }

/// the shell's Theme.radius: Roundness as the style takes it (0 when square)
pub fn radius() -> f32 { let l = look(); if l.square { 0.0 } else { (l.round + 10.0).max(0.0) } }
/// the shell's Theme.corner: a box `h` tall's corner, Roundness and a little, at most half of it
pub fn theme_corner(h: f32, extra: f32) -> f32 { if look().square { 0.0 } else { (h / 2.0).min(radius() + extra).max(0.0) } }
/// the shell's Theme.inset: room inside a shape with corners of radius `r`, at least `base`, more
/// once they're round enough to cut into what sits near them (text and controls stay clear of the curve)
pub fn inset(r: f32, base: f32) -> f32 { base.max((r * 0.3 + base * 0.4).round()) }

/// the corner a box gets as drawn (logical): `r` as given to `Painter::pill` for a box `w`×`h`,
/// with Roundness and the style on it as pill_plain does, and the Fluid style's rounder bubbles
pub fn drawn_corner(r: f32, w: f32, h: f32) -> f32 {
    let lk = look();
    if lk.square { return 0.0; }
    let c = corner(r.max(0.0).min(w / 2.0).min(h / 2.0), w, h, &lk);
    // (a bubble: blob_draw's corner, a little wobble added)
    if BUBBLY.with(|b| b.get()) && r > 2.0 && w >= 72.0 && h >= 56.0 { return c.max((r * 1.5).min(w.min(h) * 0.46) + 3.0); }
    c
}
/// how far in from a box's edges text and controls keep (logical): at least `base`, more once its
/// corners (as drawn: `drawn_corner`) are round enough to cut into what sits near them. A point
/// that far in from both edges stays inside the curve with room to spare. Cards that place their
/// text with this follow Roundness by themselves
/// the room to keep at the top and bottom of a box with corners of `r` (as drawn, `w`×`h`) so a
/// strip of content `side` in from its left and right stays clear of the curve: the sides kept as
/// they are (a scrolling list's width, its text's wrapping, unchanged by Roundness)
pub fn pad_v(r: f32, w: f32, h: f32, side: f32, base: f32) -> f32 {
    let c = drawn_corner(r, w, h);
    if c <= side { return base; }
    (c - (c * c - (c - side) * (c - side)).sqrt() + 2.0).ceil().max(base)
}
/// a corner that turned-up Roundness takes no further than `most` (or than it is at Roundness 12,
/// as the style comes, if that's more: turned no higher, everything is as it was): a small card stays a card, not a pill its words stick out of
pub fn held_corner(r: f32, most: f32) -> f32 { let l = look(); if l.square { 0.0 } else { (r + l.calm).max((r + l.round).min(most)).max(0.0) } }
/// the same for a card of a page, in proportion to its size: every menu's cards are as round
pub fn card_corner(r: f32, w: f32, h: f32) -> f32 { held_corner(r, w.min(h) * 0.16) }
/// how far in from its side a box's edge is, `d` from its top or bottom, with a corner of `c` as
/// drawn (continuous corners reach further along the sides); `half` its shorter half
pub fn curve_in(c: f32, half: f32, d: f32) -> f32 {
    if !turned_up() { return 0.0; }
    let (e, n) = smooth_corner(c.min(half), half, look().smooth);
    if d >= e || e <= 0.0 { return 0.0; }
    let o = ((e - d.max(0.0)) / e).powf(n);
    e - (1.0 - o).max(0.0).powf(1.0 / n) * e
}
/// Roundness is higher than it is at first: only then does anything make room for its corners
pub fn turned_up() -> bool { let l = look(); l.round > l.calm }
/// how far in words keep from a corner of `c`, as drawn
pub fn clear_of(c: f32, base: f32) -> f32 { if !turned_up() { return base; } base.max((c * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + 4.0).ceil()) }
pub fn pad_in(r: f32, w: f32, h: f32, base: f32) -> f32 {
    let c = drawn_corner(r, w, h);
    base.max((c * (1.0 - std::f32::consts::FRAC_1_SQRT_2) + 4.0).ceil())
}

thread_local! { static CAP: std::cell::Cell<f32> = const { std::cell::Cell::new(f32::MAX) }; static EXACT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// what's drawn in `f` has its corners exactly as given: a widget's card, whose corner was already
/// worked out with Roundness (Theme.corner, or the widget's own Rounding). Drawn the usual way,
/// Roundness went on a second time: at Roundness 30 the cards were pills, and the Disk and
/// Battery fills (cut with the corner as given) poked out past the card's rounder corners
pub fn exact<R>(f: impl FnOnce() -> R) -> R {
    let was = EXACT.with(|c| c.replace(true));
    let out = f();
    EXACT.with(|c| c.set(was));
    out
}
/// a fixed base corner (26: a card's) with Roundness and the style applied once, as it's drawn on
/// a big box: for what's then drawn exactly
pub fn themed(r: f32) -> f32 {
    let l = look();
    if l.square { 0.0 } else if r < 6.0 { r } else { (r + l.round).max(2.0) }
}
/// what's drawn in `f` keeps its corners to at most `cap` pixels: a big box the shell rounded as a
/// smaller one (Theme.corner(56) on a tall panel), so turned-up Roundness doesn't make it a blob
pub fn capped<R>(cap: f32, f: impl FnOnce() -> R) -> R {
    let was = CAP.with(|c| c.replace(cap));
    let out = f();
    CAP.with(|c| c.set(was));
    out
}
/// a corner as the look has it: `r` as drawn here, of a box `w` × `h` (pixels, `s` the scale).
/// A pill's end (r half its height) stays one; square goes square
fn corner(r: f32, w: f32, h: f32, l: &Look) -> f32 {
    if l.square { return 0.0; }
    let cap = CAP.with(|c| c.get());
    let half = (w.min(h) / 2.0).min(cap);
    if EXACT.with(|c| c.get()) { return r.min(half); }
    // (small fixed corners, a mark's, a handle's, stay as they are: the shell's Theme.rnd; the
    // rest are Roundness and a little, the shell's Theme.corner)
    if r < 6.0 || r >= half - 0.75 { return r.min(half); }
    (r + l.round).clamp(2.0, half)
}

/// (ox^n + oy^n)^(1/n), a continuous corner's measure: three powers for every pixel of a box's
/// edge, and down a straight side the very same numbers row after row. The last few asked for
/// are kept, and given again as they were worked out
#[inline]
fn corner_root(ox: f32, oy: f32, n: f32) -> f32 {
    use std::cell::Cell;
    // (a key no real one equals: the bits of a number that isn't one)
    thread_local! { static KEPT: [Cell<(u32, u32, u32, f32)>; 16] = const { [const { Cell::new((u32::MAX, 0, 0, 0.0)) }; 16] }; }
    let key = (ox.to_bits(), oy.to_bits(), n.to_bits());
    let i = ((key.0 ^ key.1.rotate_left(13) ^ key.2.rotate_left(7)).wrapping_mul(0x9E37_79B1) >> 28) as usize;
    KEPT.with(|k| {
        let was = k[i].get();
        if (was.0, was.1, was.2) == key { return was.3; }
        let v = (ox.powf(n) + oy.powf(n)).powf(1.0 / n);
        k[i].set((key.0, key.1, key.2, v));
        v
    })
}

/// The rows of a stack of rounded boxes (`Painter::pills_stacked`), kept: each row's edge pixels
/// and solid stretches, as worked out from the boxes, by its place in the stack (from row
/// `first`), worked out when the row is first on the canvas. Rows that are the same (all those
/// down its straight sides) are kept once
struct StackShape { first: i32, rows: Vec<u32>, uniq: Vec<StackRow>, edges: Vec<(i32, u8, u32)>, cuts: Vec<i32> }
#[derive(Clone, Copy)]
struct StackRow { edges: (u32, u32), cuts: (u32, u32), solid: [(i32, i32); 8] }
impl StackShape {
    fn new(first: i32, count: usize) -> StackShape { StackShape { first, rows: vec![0; count], uniq: Vec::new(), edges: Vec::new(), cuts: Vec::new() } }
    fn bytes(&self) -> usize { self.rows.len() * 4 + self.uniq.len() * std::mem::size_of::<StackRow>() + self.edges.len() * 12 + self.cuts.len() * 4 }
    /// a row worked out before: which of `uniq` it is
    fn row(&self, py: i32) -> Option<usize> { self.rows.get((py - self.first) as usize).filter(|i| **i > 0).map(|i| *i as usize - 1) }
    /// a row worked out now
    fn put(&mut self, py: i32, edges: &[(i32, u8, u32)], cuts: &[i32], solid: [(i32, i32); 8]) -> usize {
        // (the same as the row worked out before it, as down a straight side: that one)
        let same = self.uniq.last().is_some_and(|r| self.edges[r.edges.0 as usize..r.edges.1 as usize] == *edges && self.cuts[r.cuts.0 as usize..r.cuts.1 as usize] == *cuts && r.solid == solid);
        if !same {
            let (e0, c0) = (self.edges.len() as u32, self.cuts.len() as u32);
            self.edges.extend_from_slice(edges);
            self.cuts.extend_from_slice(cuts);
            self.uniq.push(StackRow { edges: (e0, self.edges.len() as u32), cuts: (c0, self.cuts.len() as u32), solid });
        }
        let i = self.uniq.len() - 1;
        if let Some(r) = self.rows.get_mut((py - self.first) as usize) { *r = i as u32 + 1; }
        i
    }
}
/// what a stack's rows depend on, bit for bit: each layer's shape and the canvas's pixels it may touch
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct StackKey { n: u8, v: [[u32; 12]; 8] }
impl StackKey {
    fn of(layers: impl Iterator<Item = [f32; 12]>) -> Option<StackKey> {
        let mut k = StackKey { n: 0, v: [[0; 12]; 8] };
        for l in layers {
            if k.n as usize >= 8 { return None; }
            k.v[k.n as usize] = l.map(f32::to_bits);
            k.n += 1;
        }
        Some(k)
    }
    fn hash(&self) -> u64 { use std::hash::{Hash, Hasher}; let mut h = std::collections::hash_map::DefaultHasher::new(); Hash::hash(self, &mut h); h.finish() }
}
/// how much of them is kept (bytes, stacks): the longest unused go first
const STACKS_KEPT: (usize, usize) = (6 << 20, 48);
thread_local! {
    static STACKS: std::cell::RefCell<Vec<(StackKey, std::rc::Rc<std::cell::RefCell<StackShape>>, std::time::Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
    // (stacks seen once, by their hash: the last few)
    static STACKS_SEEN: std::cell::RefCell<(Vec<u64>, usize)> = const { std::cell::RefCell::new((Vec::new(), 0)) };
}
fn stack_kept(k: &StackKey) -> Option<std::rc::Rc<std::cell::RefCell<StackShape>>> {
    STACKS.with(|s| {
        let mut s = s.borrow_mut();
        let i = s.iter().position(|e| e.0 == *k)?;
        // (the last asked for is the last to go; nearly always it's the same few, in turn)
        let mut e = s.remove(i);
        e.2 = std::time::Instant::now();
        let out = e.1.clone();
        s.push(e);
        Some(out)
    })
}
/// true: this stack was here a moment ago too (and it is noted that it's here now)
fn stack_seen(k: &StackKey) -> bool {
    let h = k.hash();
    STACKS_SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if s.0.contains(&h) { return true; }
        if s.0.len() < 64 { s.0.push(h); } else { let at = s.1 % 64; s.0[at] = h; s.1 = at + 1; }
        false
    })
}
fn stack_keep(k: StackKey, shape: StackShape) -> std::rc::Rc<std::cell::RefCell<StackShape>> {
    let out = std::rc::Rc::new(std::cell::RefCell::new(shape));
    STACKS.with(|s| {
        let mut s = s.borrow_mut();
        s.push((k, out.clone(), std::time::Instant::now()));
        // (their rows come as they're shown: counted again each time one is added)
        let mut total: usize = s.iter().map(|e| e.1.try_borrow().map_or(0, |x| x.bytes())).sum();
        while s.len() > 1 && (total > STACKS_KEPT.0 || s.len() > STACKS_KEPT.1) { total -= s.remove(0).1.try_borrow().map_or(0, |x| x.bytes()); }
    });
    out
}
/// the kept stacks not used for ten seconds are let go (once a second, from the shell's rest;
/// not while Settings is open: sitting still, its next picture would work them all out again).
/// True: something went
pub fn stacks_rest() -> bool { stacks_rest_at(std::time::Instant::now()) }
fn stacks_rest_at(now: std::time::Instant) -> bool {
    STACKS.with(|s| {
        let mut s = s.borrow_mut();
        let n = s.len();
        s.retain(|e| now.saturating_duration_since(e.2) < std::time::Duration::from_secs(10));
        if s.is_empty() && n > 0 { s.shrink_to_fit(); STACKS_SEEN.with(|x| *x.borrow_mut() = (Vec::new(), 0)); }
        s.len() < n
    })
}
/// how many stacks are kept, and their bytes (for the tests and `debug mem`)
pub fn stacks_kept() -> (usize, usize) { STACKS.with(|s| { let s = s.borrow(); (s.len(), s.iter().map(|e| e.1.borrow().bytes()).sum()) }) }

/// The letters' map looked up quickly: a letter, its size and its weight are three small numbers,
/// mixed in a few multiplications. The standard hash (made to stand up to hostile keys) took
/// longer than finding the letter did: a twelfth of a picture of Settings went on it, a page's
/// words being measured letter by letter for every picture
#[derive(Default, Clone, Copy)]
pub struct GlyphHasher(u64);
impl std::hash::Hasher for GlyphHasher {
    fn finish(&self) -> u64 { let h = self.0; (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ (h >> 32) }
    fn write(&mut self, bytes: &[u8]) { for b in bytes { self.write_u64(*b as u64); } }
    fn write_u8(&mut self, v: u8) { self.write_u64(v as u64); }
    fn write_u32(&mut self, v: u32) { self.write_u64(v as u64); }
    fn write_u64(&mut self, v: u64) { self.0 = (self.0.rotate_left(23) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15); }
    fn write_usize(&mut self, v: usize) { self.write_u64(v as u64); }
}
pub type GlyphHash = std::hash::BuildHasherDefault<GlyphHasher>;

/// Pixels of a canvas that what's laid next overwrites whatever is there: from row `top` down,
/// each row's pixels (from, to)
pub struct Hidden { pub top: i32, pub rows: Vec<(i32, i32)> }
impl Hidden {
    pub fn rect(q: [i32; 4]) -> Hidden { Hidden { top: q[1], rows: vec![(q[0], q[2]); (q[3] - q[1]).max(0) as usize] } }
    fn at(&self, py: i32) -> (i32, i32) { if py < self.top { (0, 0) } else { self.rows.get((py - self.top) as usize).copied().unwrap_or((0, 0)) } }
}

/// one pixel's four bytes written all along `dst` (as long as whole pixels go): the first, then
/// what's written copied on, twice as much each time. Pixel by pixel a flat fill called the
/// library's copy once for every pixel of a card
pub(crate) fn fill4(dst: &mut [u8], px: [u8; 4]) {
    let n = dst.len() & !3;
    if n == 0 { return; }
    dst[..4].copy_from_slice(&px);
    let mut have = 4;
    while have < n {
        let take = have.min(n - have);
        dst.copy_within(0..take, have);
        have += take;
    }
}

/// how far from a box's edge a point is (under 0: inside), its corners round (r) or cut straight
/// across (chamfer: `r` is then how big the cut is)
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn box_sdf(px: f32, py: f32, mx: f32, my: f32, hx: f32, hy: f32, r: f32, chamfer: bool, (e, n): (f32, f32)) -> f32 {
    if chamfer {
        // (the Cyberpunk style cuts one corner, the bottom right, as the shell's SmoothRect did; the
        // others square. It cut all four)
        let (dx, dy) = (px - mx, py - my);
        let boxd = (dx.abs() - hx).max(dy.abs() - hy);
        if dx > 0.0 && dy > 0.0 { return boxd.max((dx + dy - (hx + hy - r)) * std::f32::consts::FRAC_1_SQRT_2); }
        return boxd;
    }
    // continuous corners (the shell's ui/SmoothRect): a superellipse that reaches further along
    // each side and crosses the circle of radius r at 45°, so it reads as just as round
    if n > 2.05 {
        let (qx, qy) = ((px - mx).abs() - (hx - e), (py - my).abs() - (hy - e));
        let (ox, oy) = ((qx.max(0.0) / e), (qy.max(0.0) / e));
        let lp = corner_root(ox, oy, n) * e;
        return lp + qx.max(qy).min(0.0) - e;
    }
    let (qx, qy) = ((px - mx).abs() - (hx - r), (py - my).abs() - (hy - r));
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// a corner of radius `r` (px) as a continuous one: how far it reaches along each side (never past
/// the middle, `half`: a capsule stays one) and its superellipse's exponent (2: a circle)
/// the menus' bubbles move (the style has them, animations on): menus are drawn again 20 times a
/// second for them, and fade nothing over that
pub fn blobs_on() -> bool { (look().blobs || look().chamfer || crate::finish::menu_weather() || crate::finish::lava_on()) && animations_on() }

/// a box here is drawn as the Fluid style's bubble: cards, tiles and buttons on a menu's page, not
/// its own box (at the canvas's edge), nor lines, tracks and dots (under 70 px across). A card's
/// edge and its inside (a px in) count the same, so both are bubbles or neither is
fn bubbles_here(pm: &PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    // (square corners asked for (Roundness 0): plain square boxes, no bubbles; they stayed round)
    if !BUBBLY.with(|b| b.get()) || r <= 2.0 || look().square { return false; }
    // (only on the menu's own canvas: a picture made on the side, a preview's little stage, is drawn plain)
    if BLOB_CANVAS.with(|c| c.get()).is_some_and(|c| c != (pm.width(), pm.height())) { return false; }
    // (sized and placed as the edge would be: an inside a px or two in is measured out to it)
    let (ex, ey, ew, eh) = (x.floor() - 1.0, y.floor() - 1.0, w + 2.0, h + 2.0);
    let (cw, ch) = (pm.width() as f32, pm.height() as f32);
    // (long and low counts too, up to 40 times as wide as it's tall: at 12 a Settings row with one
    // line of help was flat and its neighbour with two lines a bubble)
    ew >= 72.0 && eh >= 56.0 && ew.max(eh) < 40.0 * ew.min(eh) && ex > 3.0 && ey > 3.0 && ex + ew < cw - 3.0 && ey + eh < ch - 3.0
}

thread_local! { static IN_MENU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
thread_local! { static BUBBLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; static GLASSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
thread_local! {
    /// the accent the Aero gloss glows with (set with the palette)
    pub static AERO_ACCENT: std::cell::Cell<Color> = const { std::cell::Cell::new(Color::BLACK) };
}
/// while it's held, boxes drawn are bubbles (the Fluid style's cards, tiles and buttons: Painter::pill)
pub struct Bubbly(bool, bool, bool);
impl Drop for Bubbly { fn drop(&mut self) { BUBBLY.with(|b| b.set(self.0)); GLASSY.with(|b| b.set(self.1)); IN_MENU.with(|b| b.set(self.2)); BLOB_SCROLLS.with(|b| b.set(false)); BLOB_CANVAS.with(|c| c.set(None)); LAST_BLOB.with(|l| l.set(None)); } }
/// the Fluid style's bubbles on for what's drawn until the returned value goes (a menu's page)
/// a piece of a picture taken out of it while something is drawn in its place, and laid back under that
struct Under { x: usize, y: usize, w: usize, h: usize, px: Vec<u8> }
impl Under {
    /// (a bubble reaches some px past its box: taken with it)
    fn take(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32) -> Under {
        let m = 24.0 + w.max(h) * 0.12;
        let (cw, ch) = (pm.width() as f32, pm.height() as f32);
        let (x0, y0) = ((x - m).floor().clamp(0.0, cw), (y - m).floor().clamp(0.0, ch));
        let (x1, y1) = ((x + w + m).ceil().clamp(x0, cw), (y + h + m).ceil().clamp(y0, ch));
        let u = Under { x: x0 as usize, y: y0 as usize, w: (x1 - x0) as usize, h: (y1 - y0) as usize, px: Vec::new() };
        let mut px = Vec::with_capacity(u.w * u.h * 4);
        let row = pm.width() as usize * 4;
        let data = pm.data_mut();
        for r in 0..u.h { let o = (u.y + r) * row + u.x * 4; px.extend_from_slice(&data[o..o + u.w * 4]); data[o..o + u.w * 4].fill(0); }
        Under { px, ..u }
    }
    fn back(self, pm: &mut PixmapMut) {
        if self.w == 0 { return; }
        let row = pm.width() as usize * 4;
        let data = pm.data_mut();
        for (r, was) in self.px.chunks_exact(self.w * 4).enumerate() {
            let o = (self.y + r) * row + self.x * 4;
            for (d, u) in data[o..o + self.w * 4].chunks_exact_mut(4).zip(was.chunks_exact(4)) {
                let keep = 255 - d[3] as u32;
                if keep == 255 { d.copy_from_slice(u); } else if keep > 0 { for k in 0..4 { d[k] = (d[k] as u32 + (u[k] as u32 * keep + 127) / 255).min(255) as u8; } }
            }
        }
    }
}
/// the same, with the accent for the blobs' inner light
pub fn bubbly_for(accent: Color) -> Bubbly { BLOB_ACCENT.with(|c| c.set(accent)); LAST_BLOB.with(|l| l.set(None)); bubbly() }
pub fn bubbly() -> Bubbly { let lk = look(); let was = BUBBLY.with(|b| b.replace(lk.blobs)); let wg = GLASSY.with(|b| b.replace(lk.liquid)); let wm = IN_MENU.with(|b| b.replace(true)); Bubbly(was, wg, wm) }
/// a menu is being drawn now (its moving effects run: Cyberpunk's scanlines crawl, its scan bar sweeps)
pub fn in_menu() -> bool { IN_MENU.with(|b| b.get()) }

thread_local! {
    /// the last blob drawn: its box, seed and corners (an outline and its inside a px in are one shape)
    static LAST_BLOB: std::cell::Cell<Option<([f32; 4], f32, [f32; 4], Jig)>> = const { std::cell::Cell::new(None) };
    /// the page scrolls: blobs keep their shape as they go up and down (it goes by their column and
    /// size, not their row)
    static BLOB_SCROLLS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the menu's own canvas (px): blobs are drawn on it alone
    static BLOB_CANVAS: std::cell::Cell<Option<(u32, u32)>> = const { std::cell::Cell::new(None) };
    /// the accent, for the wave of light inside a big blob
    static BLOB_ACCENT: std::cell::Cell<Color> = const { std::cell::Cell::new(Color::WHITE) };
}
/// the menu's own canvas is this size (see BLOB_CANVAS); until the Bubbly guard goes
pub fn blob_canvas(w: u32, h: u32) { BLOB_CANVAS.with(|c| c.set(Some((w, h)))); }

/// while it's held, boxes are drawn plain: no blobs, no glass (a miniature: a little screen with
/// its bar and a window on a card, monitors to arrange. As blobs they came out a doodled mess)
pub struct Plain(bool, bool);
/// what's drawn now is drawn as Liquid glass draws it (cards of glass)
pub fn glassy() -> bool { GLASSY.with(|b| b.get()) }
impl Drop for Plain { fn drop(&mut self) { BUBBLY.with(|b| b.set(self.0)); GLASSY.with(|b| b.set(self.1)); } }
pub fn plain() -> Plain { Plain(BUBBLY.with(|b| b.replace(false)), GLASSY.with(|b| b.replace(false))) }

/// the page drawn now scrolls (see BLOB_SCROLLS); until the Bubbly guard goes
pub fn blobs_scroll() { BLOB_SCROLLS.with(|b| b.set(true)); }

/// a colour lighter (k > 0) or darker (k < 0), as solid as it was
fn shade(c: Color, k: f32) -> Color {
    let f = |v: f32| if k >= 0.0 { v + (1.0 - v) * k } else { v * (1.0 + k) };
    Color::from_rgba(f(c.red()), f(c.green()), f(c.blue()), c.alpha()).unwrap_or(c)
}

/// a blob's outline in the box (px): a pebble. Each corner its own roundness (`radii`: top left,
/// top right, bottom right, bottom left), the sides swelling and dipping a little along the way,
/// all of it inside the box; slowly moving (`t`, seconds)
#[allow(clippy::too_many_arguments)]
fn blob_path(x: f32, y: f32, w: f32, h: f32, radii: [f32; 4], seed: f32, t: f32, jig: &Jig) -> Option<tiny_skia::Path> {
    let tau = std::f32::consts::TAU;
    // (the pointer's push: where it is, from the box's middle)
    let (mx, my) = (x + w / 2.0, y + h / 2.0);
    let ph = |k: f32| (seed * k).sin().abs() * 43.7 % tau;
    let amp = (w.min(h) * 0.04).clamp(1.0, 4.0);
    // (the box a swell bigger: the outline runs that much inside it to that much outside, so what's
    // in the card keeps its room and neighbours a gap apart never meet)
    let (x, y, w, h) = (x - amp, y - amp, w + 2.0 * amp, h + 2.0 * amp);
    let [r0, r1, r2, r3] = radii;
    // (the outline walked: each stretch's points with their outward direction)
    let mut pts: Vec<(f32, f32, f32, f32, f32)> = Vec::with_capacity(256);
    let mut len = 0.0f32;
    let edge = |pts: &mut Vec<(f32, f32, f32, f32, f32)>, len: &mut f32, a: (f32, f32), b: (f32, f32), n: (f32, f32)| {
        let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let steps = (l / 3.0).ceil().max(1.0) as usize;
        for i in 0..steps { let f = i as f32 / steps as f32; pts.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, n.0, n.1, *len + l * f)); }
        *len += l;
    };
    let arc = |pts: &mut Vec<(f32, f32, f32, f32, f32)>, len: &mut f32, c: (f32, f32), r: f32, a0: f32| {
        let l = r * std::f32::consts::FRAC_PI_2;
        let steps = (l / 2.5).ceil().max(4.0) as usize;
        for i in 0..steps { let f = i as f32 / steps as f32; let a = a0 + f * std::f32::consts::FRAC_PI_2; pts.push((c.0 + a.cos() * r, c.1 + a.sin() * r, a.cos(), a.sin(), *len + l * f)); }
        *len += l;
    };
    let hp = std::f32::consts::FRAC_PI_2;
    edge(&mut pts, &mut len, (x + r0, y), (x + w - r1, y), (0.0, -1.0));
    arc(&mut pts, &mut len, (x + w - r1, y + r1), r1, -hp);
    edge(&mut pts, &mut len, (x + w, y + r1), (x + w, y + h - r2), (1.0, 0.0));
    arc(&mut pts, &mut len, (x + w - r2, y + h - r2), r2, 0.0);
    edge(&mut pts, &mut len, (x + w - r2, y + h), (x + r3, y + h), (0.0, 1.0));
    arc(&mut pts, &mut len, (x + r3, y + h - r3), r3, hp);
    edge(&mut pts, &mut len, (x, y + h - r3), (x, y + r0), (-1.0, 0.0));
    arc(&mut pts, &mut len, (x + r0, y + r0), r0, 2.0 * hp);
    if len <= 0.0 { return None; }
    let mut pb = tiny_skia::PathBuilder::new();
    for (i, (px, py, nx, ny, at)) in pts.iter().enumerate() {
        let th = at / len * tau;
        let k = 0.55 * (2.0 * th + ph(1.3) + t * 0.5).sin() + 0.3 * (3.0 * th + ph(2.7) - t * 0.37).sin() + 0.15 * (4.0 * th + ph(4.1) + t * 0.6).sin();
        // (inward only, twice the swell at most: never past the box)
        let off = amp * (k - 1.0) + jig.push(px - mx, py - my, *nx, *ny, th, w, h, amp);
        let (qx, qy) = (px + nx * off, py + ny * off);
        if i == 0 { pb.move_to(qx, qy); } else { pb.line_to(qx, qy); }
    }
    pb.close();
    pb.finish()
}

/// a blob filling the box (px), base corner `r`: the Fluid style's cards, tiles and buttons. A
/// solid colour is a glossy pebble (a soft shadow under it, lighter at the top, a rim of light, a
/// wave of the accent inside a big one); a see-through one (the pointer's light over a tile) only
/// its shape; `cut`: what's under it made see-through instead
pub fn blob(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) { blob_draw(pm, x, y, w, h, r, col, false) }

#[allow(clippy::too_many_arguments)]
/// A bubble as it was last worked out: its coverage alone (a hole, a see-through colour), or the
/// whole pebble (colour and how solid, each pixel; with its shadow), and each row's solid run
enum BlobPic { Mask(Vec<u8>), Pic(Vec<u8>) }
struct BlobKept { bw: i32, rows: i32, pic: BlobPic, runs: Vec<(i32, i32)> }

/// how often a bubble's shape moves on: 8 times a second, each at its own moment (by its seed).
/// Its drift is slow (its outline goes 2 px a second at most: a third of a pixel a step);
/// between two of its steps a bubble is the same picture, so it's kept and laid again (BLOBS)
/// instead of worked out for every frame the pointer asks for. Each at its own moment: they
/// don't all fall due in the same frame
const BLOB_STEP: f32 = 1.0 / 8.0;

/// The bubbles' own clock: the shell's (clock_s), stopped while a pointer button is held on a
/// menu. Something dragged then moves over bubbles that are all kept pictures, none worked out
/// meanwhile; let go, they drift on from where they were (no jump)
fn blob_clock() -> f32 {
    let (stopped, since) = *BLOB_CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    ((since.unwrap_or_else(clock) - stopped) % 21_600.0) as f32
}
static BLOB_CLOCK: std::sync::Mutex<(f64, Option<f64>)> = std::sync::Mutex::new((0.0, None));

/// a pointer button went down on the shell, or up (or the pointer left): see blob_clock, jiggle_for
pub fn pointer_down(down: bool) {
    PTR_DOWN.store(down, std::sync::atomic::Ordering::Relaxed);
    let mut c = BLOB_CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    match (down, c.1) {
        (true, None) => c.1 = Some(clock()),
        (false, Some(since)) => { c.0 += clock() - since; c.1 = None; }
        _ => {}
    }
}
fn blob_time(t: f32, seed: f32) -> f32 {
    if t <= 0.0 { return 0.0; }
    let ph = ((seed * 0.731).sin() * 937.13).fract().abs() * BLOB_STEP;
    ((t + ph) / BLOB_STEP).floor() * BLOB_STEP - ph
}

thread_local! {
    /// the bubbles worked out lately, by everything their picture depends on (blob_draw); one not
    /// laid for a fifth of a second is dropped
    static BLOBS: std::cell::RefCell<(HashMap<[u32; 21], (std::rc::Rc<BlobKept>, std::time::Instant)>, std::time::Instant, usize)> = std::cell::RefCell::new((HashMap::new(), std::time::Instant::now(), 0));
}

fn blob_draw(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color, cut: bool) {
    if !(w > 4.0 && h > 4.0) { return; }
    let _part = crate::prof::Part::new(&crate::prof::BLOB_NS);
    let (hx, hy) = (w / 2.0, h / 2.0);
    let t_now = if animations_on() { blob_clock() } else { 0.0 };
    // (the inside of the blob just drawn, a px or so in: the same shape, that much smaller)
    let last = LAST_BLOB.with(|l| l.get()).and_then(|(b, sd, rr, jg)| {
        let (dl, dt, dr, db) = (x - b[0], y - b[1], b[0] + b[2] - (x + w), b[1] + b[3] - (y + h));
        let d = dl.max(0.0);
        ([dl, dt, dr, db].iter().all(|v| *v > -0.05 && *v <= 3.05) && (dl - dt).abs() < 0.6 && (dl - dr).abs() < 0.6 && (dl - db).abs() < 0.6).then(|| (sd, rr.map(|v| (v - d).max(1.0)), d > 0.05, jg))
    });
    let (seed, radii, inner, jig) = match last {
        Some(v) => v,
        None => {
            let (mx, my) = (x + hx, y + hy);
            let seed = if BLOB_SCROLLS.with(|b| b.get()) { (mx / 16.0).floor() * 12.9898 + (w / 8.0).round() * 4.1414 + (h / 8.0).round() * 7.233 }
                else { (mx / 16.0).floor() * 12.9898 + (my / 16.0).floor() * 78.233 };
            let unit = |k: f32| ((seed * k).sin() * 43758.547).fract().abs();
            let lim = hx.min(hy) * 0.98;
            let t = blob_time(t_now, seed);
            // (the top left the least round: titles and their icons sit there)
            let f = [0.74 + 0.24 * unit(1.7), 0.88 + 0.34 * unit(2.9), 0.85 + 0.37 * unit(4.3), 0.88 + 0.34 * unit(5.9)];
            let radii: [f32; 4] = std::array::from_fn(|i| (r * (f[i] + 0.06 * (t * (0.31 + 0.07 * i as f32) + unit(7.1 + i as f32) * 6.283).sin())).min(lim).max(2.0));
            let jig = jiggle_for(pm.width(), pm.height(), x, y, w, h);
            LAST_BLOB.with(|l| l.set(Some(([x, y, w, h], seed, radii, jig))));
            (seed, radii, false, jig)
        }
    };
    let t = blob_time(t_now, seed);
    let amp = (w.min(h) * 0.04).clamp(1.0, 4.0);
    let glossy = !cut && col.alpha() >= 0.9;
    let d = (w.min(h) * 0.035).clamp(1.5, 4.0);
    let (d1, d2) = ((d.round() as i32).max(1), ((d * 2.2).round() as i32).max(2));
    let sh = if glossy && !inner { d2 + 1 } else { 0 };
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    // (room for a jiggle out past the box)
    let reach = amp + jig.out(amp);
    let (ox, oy) = ((x - reach).floor() as i32 - 1, (y - reach).floor() as i32 - 1);
    let (bw, bh) = (((x + w + reach).ceil() as i32 + 1 - ox).max(1), ((y + h + reach).ceil() as i32 + 1 - oy).max(1));
    if bw > 8192 || bh > 8192 { return; }
    // (where it is in its own picture: the same wherever on the canvas a whole pixel's step puts it)
    let (xr, yr) = (x - ox as f32, y - oy as f32);
    let acc = BLOB_ACCENT.with(|c| c.get());
    // (a bubble swinging under the pointer is another shape each frame: worked out, not kept)
    let still = jig.d == (0.0, 0.0) && jig.q == 0.0 && jig.hs == 0.0;
    let key: [u32; 21] = [xr.to_bits(), yr.to_bits(), w.to_bits(), h.to_bits(), radii[0].to_bits(), radii[1].to_bits(), radii[2].to_bits(), radii[3].to_bits(), seed.to_bits(), t.to_bits(),
        col.red().to_bits(), col.green().to_bits(), col.blue().to_bits(), col.alpha().to_bits(), acc.red().to_bits(), acc.green().to_bits(), acc.blue().to_bits(),
        cut as u32 | (glossy as u32) << 1 | (inner as u32) << 2, bw as u32, bh as u32, sh as u32];
    let now = std::time::Instant::now();
    let kept = if still { BLOBS.with(|b| b.borrow_mut().0.get_mut(&key).map(|e| { e.1 = now; e.0.clone() })) } else { None };
    let kept = match kept {
        Some(k) => k,
        None => {
            let Some(k) = blob_make(xr, yr, w, h, radii, seed, t, &jig, col, acc, glossy, bw, bh, sh, d1, d2) else { return };
            let k = std::rc::Rc::new(k);
            if still {
                BLOBS.with(|b| {
                    let mut b = b.borrow_mut();
                    let size = |k: &BlobKept| match &k.pic { BlobPic::Mask(m) => m.len(), BlobPic::Pic(p) => p.len() };
                    // (the ones not laid lately dropped, a few times a second; and never more than 96 MB of them)
                    if now.duration_since(b.1).as_millis() >= 60 || b.2 > 96 << 20 {
                        let all = b.2 > 96 << 20;
                        b.0.retain(|_, e| !all && now.duration_since(e.1).as_millis() < 200);
                        b.2 = b.0.values().map(|e| size(&e.0)).sum();
                        b.1 = now;
                    }
                    b.2 += size(&k);
                    b.0.insert(key, (k.clone(), now));
                });
            }
            k
        }
    };
    let data = pm.data_mut();
    let (x_lo, x_hi) = ((-ox).max(0), (cw - ox).min(bw));
    if x_lo >= x_hi { return; }
    match &kept.pic {
        BlobPic::Mask(o) => {
            // (a hole, or a see-through colour over what's there)
            let rgb = [(col.red() * 255.0) as i32, (col.green() * 255.0) as i32, (col.blue() * 255.0) as i32];
            let ca = (col.alpha() * 256.0) as i32;
            // (its whole pixels, most of it: what's under kept by the colour's see-through part
            // from one table for the bubble, the colour's own part added; the same sums a pixel
            // at a time took most of a see-through card's time)
            let full = 255 * ca >> 8;
            let keep: [u8; 256] = std::array::from_fn(|v| (v as i32 * (255 - full) / 255) as u8);
            let add = [(rgb[0] * full / 255) as u8, (rgb[1] * full / 255) as u8, (rgb[2] * full / 255) as u8, full.min(255) as u8];
            for ly in 0..bh {
                let cy = oy + ly;
                if cy < 0 || cy >= ch { continue; }
                let line = (cy * cw + ox) as usize * 4;
                let mut one = |lx: i32| {
                    let co = o[(ly * bw + lx) as usize] as i32;
                    if co == 0 { return; }
                    let px = &mut data[line + lx as usize * 4..line + lx as usize * 4 + 4];
                    if cut { for v in px.iter_mut() { *v = (*v as i32 * (255 - co) / 255) as u8; } return; }
                    let a = co * ca >> 8;
                    for c in 0..3 { px[c] = ((rgb[c] * a + px[c] as i32 * (255 - a)) / 255) as u8; }
                    px[3] = (a + px[3] as i32 * (255 - a) / 255).min(255) as u8;
                };
                let (s0, s1) = kept.runs[ly as usize];
                let (s0, s1) = (s0.clamp(x_lo, x_hi), s1.clamp(x_lo, x_hi));
                if s0 >= s1 { for lx in x_lo..x_hi { one(lx); } continue; }
                for lx in x_lo..s0 { one(lx); }
                for lx in s1..x_hi { one(lx); }
                let span = &mut data[line + s0 as usize * 4..line + s1 as usize * 4];
                if cut { span.fill(0); }
                else { for px in span.chunks_exact_mut(4) { for c in 0..4 { px[c] = add[c].saturating_add(keep[px[c] as usize]); } } }
            }
        }
        BlobPic::Pic(pic) => {
            let runs = &kept.runs;
            let lay = |px: &mut [u8], s: &[u8]| {
                let a = s[3] as i32;
                if a == 0 { return; }
                if a >= 254 { px[0] = s[0]; px[1] = s[1]; px[2] = s[2]; px[3] = 255; return; }
                for n in 0..3 { px[n] = ((s[n] as i32 * a + px[n] as i32 * (255 - a)) / 255) as u8; }
                px[3] = (a + px[3] as i32 * (255 - a) / 255).min(255) as u8;
            };
            for ly in 0..kept.rows {
                let cy = oy + ly;
                if cy < 0 || cy >= ch { continue; }
                let line = (cy * cw + ox) as usize * 4;
                let srow = &pic[(ly * bw) as usize * 4..((ly + 1) * bw) as usize * 4];
                // (its solid run copied as it is; the pixels at its edges, and its shadow, blended)
                let (s0, s1) = runs[ly as usize];
                let (s0, s1) = (s0.clamp(x_lo, x_hi), s1.clamp(x_lo, x_hi));
                if s0 < s1 {
                    for lx in x_lo..s0 { lay(&mut data[line + lx as usize * 4..line + lx as usize * 4 + 4], &srow[lx as usize * 4..lx as usize * 4 + 4]); }
                    data[line + s0 as usize * 4..line + s1 as usize * 4].copy_from_slice(&srow[s0 as usize * 4..s1 as usize * 4]);
                    for lx in s1..x_hi { lay(&mut data[line + lx as usize * 4..line + lx as usize * 4 + 4], &srow[lx as usize * 4..lx as usize * 4 + 4]); }
                } else {
                    for lx in x_lo..x_hi { lay(&mut data[line + lx as usize * 4..line + lx as usize * 4 + 4], &srow[lx as usize * 4..lx as usize * 4 + 4]); }
                }
            }
        }
    }
}

/// a bubble's picture worked out (blob_draw lays it): `xr`, `yr` where its box is in the picture
/// (`bw` × `bh`, and `sh` more rows under it for its shadow)
#[allow(clippy::too_many_arguments)]
fn blob_make(xr: f32, yr: f32, w: f32, h: f32, radii: [f32; 4], seed: f32, t: f32, jig: &Jig, col: Color, accent: Color, glossy: bool, bw: i32, bh: i32, sh: i32, d1: i32, d2: i32) -> Option<BlobKept> {
    crate::prof::BLOB_MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Its coverage worked out once by the path filler (a mask its own size), then laid by hand:
    // gradients, the rim and the shadow through tiny-skia's pipeline cost half a ms a blob
    let cover = |inset: f32| -> Option<tiny_skia::Mask> {
        let path = blob_path(xr + inset, yr + inset, w - 2.0 * inset, h - 2.0 * inset, radii.map(|v| (v - inset).max(1.0)), seed, t, jig)?;
        let mut m = tiny_skia::Mask::new(bw as u32, bh as u32)?;
        m.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
        Some(m)
    };
    let outer = cover(0.0)?;
    let o = outer.data();
    if !glossy {
        // (each row's run of whole pixels: laid in one go)
        let runs = (0..bh).map(|ly| {
            let row = &o[(ly * bw) as usize..((ly + 1) * bw) as usize];
            let Some(s) = row.iter().position(|v| *v == 255) else { return (0, 0) };
            (s as i32, row[s..].iter().position(|v| *v != 255).map_or(bw, |n| (s + n) as i32))
        }).collect();
        return Some(BlobKept { bw, rows: bh, pic: BlobPic::Mask(o.to_vec()), runs });
    }
    let rows = bh + sh;
    let mut pic = vec![0u8; (bw * rows) as usize * 4];
    let bytes = |c: Color| [(c.red() * 255.0) as i32, (c.green() * 255.0) as i32, (c.blue() * 255.0) as i32];
    // its shadow, soft, a little under it (not where the blob itself will be): black, this solid
    // (a row's run of whole pixels in a mask, from its first: the middle of the bubble, where
    // nothing is worked out pixel by pixel)
    let run = |m: &[u8], ly: i32| -> (i32, i32) {
        if ly < 0 || ly >= bh { return (0, 0); }
        let row = &m[(ly * bw) as usize..((ly + 1) * bw) as usize];
        let Some(s) = row.iter().position(|v| *v == 255) else { return (0, 0) };
        let e = row[s..].iter().position(|v| *v != 255).map_or(bw as usize, |n| s + n);
        (s as i32, e as i32)
    };
    if sh > 0 {
        for ly in 0..rows {
            // (under the bubble's own solid part, and that of the rows it's the shadow of, it's
            // either not drawn or the same all along: only its ends are looked at)
            let (a0, a1) = run(o, ly);
            let (b0, b1) = run(o, ly - d1);
            let (c0, c1) = run(o, ly - d2);
            let (m0, m1) = (a0.max(b0).max(c0), a1.min(b1).min(c1));
            let mut one = |lx: i32| {
                if ly < bh && o[(ly * bw + lx) as usize] == 255 { return; }
                let at = |dy: i32| if ly - dy >= 0 && ly - dy < bh { o[((ly - dy) * bw + lx) as usize] as i32 } else { 0 };
                let a = (at(d1) * 41 + at(d2) * 26) >> 8;
                if a > 0 { pic[(ly * bw + lx) as usize * 4 + 3] = a.min(255) as u8; }
            };
            if ly < bh && m0 < m1 { for lx in 0..m0 { one(lx); } for lx in m1..bw { one(lx); } } else { for lx in 0..bw { one(lx); } }
        }
    }
    // the pebble: lighter at the top and darker below, a rim of light bright along the top and gone
    // by the bottom, and inside a big one a wave of the accent from its top right
    let inner_m = cover(1.3)?;
    let im = inner_m.data();
    let (top, bot) = (bytes(shade(col, 0.085)), bytes(shade(col, -0.11)));
    let ca = (col.alpha() * 256.0) as i32;
    let wave = w >= 250.0 && h >= 110.0;
    let acc = bytes(accent);
    // (the wave's light: strongest at the top right corner, gone towards the middle)
    let (gdx, gdy) = (-0.45 * w, 0.7 * h);
    let glen = gdx * gdx + gdy * gdy;
    for ly in 0..bh {
        let fy = ((ly as f32 + 0.5 - yr) / h).clamp(0.0, 1.0);
        let body: [i32; 3] = std::array::from_fn(|c| top[c] + ((bot[c] - top[c]) as f32 * fy) as i32);
        let rk = if fy < 0.55 { 0.30 - 0.22 * fy / 0.55 } else { 0.08 - 0.06 * (fy - 0.55) / 0.45 };
        let rim: [i32; 3] = std::array::from_fn(|c| body[c] + ((255 - body[c]) as f32 * rk) as i32);
        // (where the wave's edge crosses this row: an S from the top edge to the right side)
        let wx = if wave {
            // (as far down as 72 % of it, or about its width on a tall one: a sidebar isn't cut in two)
            let u = (ly as f32 + 0.5 - yr).max(0.0) / ((0.72 * h).min(0.95 * w) * (1.0 + 0.03 * (t * 0.21 + seed).sin()));
            if u >= 1.0 { f32::MAX } else { xr + w * (0.42 + 0.58 * (0.3 * u + 0.7 * u * u * (3.0 - 2.0 * u)) + 0.012 * (t * 0.27 + seed + u * 3.0).sin()) }
        } else { f32::MAX };
        let (orow, irow) = (&o[(ly * bw) as usize..((ly + 1) * bw) as usize], &im[(ly * bw) as usize..((ly + 1) * bw) as usize]);
        let prow = &mut pic[(ly * bw) as usize * 4..((ly + 1) * bw) as usize * 4];
        let one = |prow: &mut [u8], lx: i32| {
            let co = orow[lx as usize] as i32;
            if co == 0 { return; }
            let ci = irow[lx as usize] as i32;
            let mut c = if ci >= co { body } else { let k = ci * 256 / co; std::array::from_fn(|n| rim[n] + ((body[n] - rim[n]) * k >> 8)) };
            let fx = lx as f32 + 0.5;
            if fx > wx - 0.5 && ci > 0 {
                let tt = (((fx - (xr + w)) * gdx + (ly as f32 + 0.5 - yr) * gdy) / glen).clamp(0.0, 1.0);
                let aw = ((0.34 - 0.31 * tt) * (fx - wx + 0.5).min(1.0) * ci as f32) as i32;
                for n in 0..3 { c[n] += (acc[n] - c[n]) * aw / 255; }
            }
            let a = co * ca >> 8;
            let px = &mut prow[lx as usize * 4..lx as usize * 4 + 4];
            if a >= 254 { px[0] = c[0].clamp(0, 255) as u8; px[1] = c[1].clamp(0, 255) as u8; px[2] = c[2].clamp(0, 255) as u8; px[3] = 255; }
            else {
                // (over its shadow there: the two as one colour, as solid as both)
                let s = px[3] as i32;
                let both = a + s * (255 - a) / 255;
                if both > 0 { for n in 0..3 { px[n] = (c[n] * a / both).clamp(0, 255) as u8; } }
                px[3] = both.min(255) as u8;
            }
        };
        // (its solid middle, left of the wave: one colour all along the row, laid in one go)
        let (s, end) = if ca >= 255 { run(im, ly) } else { (0, 0) };
        let e = if wx < f32::MAX { end.min(((wx - 1.0).floor() as i32).max(s)) } else { end };
        if s < e {
            for lx in 0..s { one(prow, lx); }
            let fill = [body[0].clamp(0, 255) as u8, body[1].clamp(0, 255) as u8, body[2].clamp(0, 255) as u8, 255];
            for px in prow[s as usize * 4..e as usize * 4].chunks_exact_mut(4) { px.copy_from_slice(&fill); }
            // (and its solid middle under the wave, a pixel past the wave's edge on: the wave's
            // light there by the same sums as `one`, with what doesn't change along the row
            // worked out once (this part was most of a big card's millisecond))
            let ws = if wx < f32::MAX { ((wx.ceil() as i32) + 1).clamp(e, end) } else { end };
            for lx in e..ws { one(prow, lx); }
            if ws < end {
                let (kx, k0) = (gdx / glen, ((0.5 - (xr + w)) * gdx + (ly as f32 + 0.5 - yr) * gdy) / glen);
                let dl: [i32; 3] = std::array::from_fn(|n| acc[n] - body[n]);
                for (i, px) in prow[ws as usize * 4..end as usize * 4].chunks_exact_mut(4).enumerate() {
                    let tt = (k0 + (ws as usize + i) as f32 * kx).clamp(0.0, 1.0);
                    let aw = ((0.34 - 0.31 * tt) * 255.0) as i32;
                    px[0] = (body[0] + dl[0] * aw / 255).clamp(0, 255) as u8;
                    px[1] = (body[1] + dl[1] * aw / 255).clamp(0, 255) as u8;
                    px[2] = (body[2] + dl[2] * aw / 255).clamp(0, 255) as u8;
                    px[3] = 255;
                }
            }
            for lx in end..bw { one(prow, lx); }
        } else { for lx in 0..bw { one(prow, lx); } }
    }
    // (each row's run of solid pixels, from its first: copied whole when it's laid)
    let runs: Vec<(i32, i32)> = (0..rows).map(|ly| {
        let row = &pic[(ly * bw) as usize * 4..((ly + 1) * bw) as usize * 4];
        let Some(s) = (0..bw).find(|lx| row[*lx as usize * 4 + 3] == 255) else { return (0, 0) };
        let e = (s..bw).find(|lx| row[*lx as usize * 4 + 3] != 255).unwrap_or(bw);
        (s, e)
    }).collect();
    Some(BlobKept { bw, rows, pic: BlobPic::Pic(pic), runs })
}

/// a menu's picture changes every frame for its look's own reasons (bubbles, lava, glass on the
/// move): a change isn't faded in, it would trail behind
pub fn no_fade() -> bool { blobs_on() || crate::finish::glass_moving() }
/// seconds since the shell started: the bubbles' clock (the same in every menu). From the start again
/// every six hours: this small a number counts in steps, and after days of use what moves went in jerks
pub fn clock_s() -> f32 { (clock() % 21_600.0) as f32 }
/// the same, never from the start again: for how long ago something was
pub fn clock() -> f64 {
    #[cfg(test)]
    if let Some(t) = CLOCK_AT.with(|c| c.get()) { return t; }
    clock_start().elapsed().as_secs_f64()
}
#[cfg(test)]
thread_local! { /// a test's own time, on its thread only
    pub static CLOCK_AT: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) }; }
fn clock_start() -> std::time::Instant { static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); *T.get_or_init(std::time::Instant::now) }
/// A mask in the shape `Painter::pill` gives a box (Roundness, the style's smoothing, Cyberpunk's
/// cut corners), added to `m` (canvas pixels). Pictures cut with a fixed radius poked out past the
/// rounded box under them once Roundness was up (the system monitor's graphs, covers)
pub fn pill_mask(m: &mut tiny_skia::Mask, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if !(w > 0.0 && h > 0.0) { return; }
    let (fx, fy) = (x.floor(), y.floor());
    let (pw, ph) = ((x + w).ceil() - fx, (y + h).ceil() - fy);
    let Some(mut px) = tiny_skia::Pixmap::new(pw.max(1.0) as u32, ph.max(1.0) as u32) else { return };
    Painter::pill_plain(&mut px.as_mut(), x - fx, y - fy, w, h, r, Color::WHITE);
    let (mw, mh) = (m.width() as i32, m.height() as i32);
    let (ox, oy, pw) = (fx as i32, fy as i32, px.width() as i32);
    let src = px.data();
    let dst = m.data_mut();
    for yy in 0..px.height() as i32 {
        let ty = oy + yy;
        if ty < 0 || ty >= mh { continue; }
        for xx in 0..pw {
            let tx = ox + xx;
            if tx < 0 || tx >= mw { continue; }
            let a = src[((yy * pw + xx) * 4 + 3) as usize];
            let d = &mut dst[(ty * mw + tx) as usize];
            if a > *d { *d = a; }
        }
    }
}

/// the same clock in whole milliseconds (clock_s's steps grow as the shell runs: a 64th of a second
/// after a day and a half)
pub fn clock_ms() -> u64 { clock_start().elapsed().as_millis() as u64 }

pub fn smooth_corner(r: f32, half: f32, sm: f32) -> (f32, f32) {
    if sm <= 0.01 || r < 4.0 { return (r, 2.0); }
    let e = half.min(r * (1.0 + 0.85 * sm));
    if e <= r + 0.01 { return (r, 2.0); }
    (e, -std::f32::consts::LN_2 / (1.0 - 0.292893 * r / e).ln())
}

/// a thin line across, waving when wavy lines are on (a divider)
pub fn divider(pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, col: Color) {
    if !look().wavy || w < 24.0 * s { Painter::pill(pm, x, y, w, s.max(1.0), 0.0, col); return; }
    // (stroked once and kept: a page has a dozen of these, each a path of hundreds of points
    // drawn smooth, a fifth of a millisecond at every frame of a scroll. Kept for where it falls
    // within a pixel too, in quarters, so a scroll's in-between places stay as smooth)
    let (fx, fy) = ((x.fract() * 4.0).round() as u8 % 4, (y.fract() * 4.0).round() as u8 % 4);
    let c = col.to_color_u8();
    let key = (w.round() as i32, (s * 100.0).round() as u32, u32::from_be_bytes([c.red(), c.green(), c.blue(), c.alpha()]), fx, fy);
    let pad = (3.0 * s).ceil() + 2.0;
    let drawn = DIVIDERS.with(|d| {
        let mut d = d.borrow_mut();
        if !d.contains_key(&key) {
            if d.len() > 48 { d.clear(); }
            let (cw, ch) = ((w + 2.0 * pad).ceil() as u32 + 1, (2.0 * pad).ceil() as u32 + 1);
            let Some(mut px) = tiny_skia::Pixmap::new(cw, ch) else { return false };
            wavy_line(&mut px.as_mut(), pad + fx as f32 / 4.0, pad + fy as f32 / 4.0, w, s, col);
            d.insert(key, px);
        }
        let Some(px) = d.get(&key) else { return false };
        crate::draw::blit_over(pm, &px, (x.floor() - pad) as i32, (y.floor() - pad) as i32, None);
        true
    });
    if !drawn { wavy_line(pm, x, y, w, s, col); }
}

thread_local! {
    static DIVIDERS: std::cell::RefCell<std::collections::HashMap<(i32, u32, u32, u8, u8), tiny_skia::Pixmap>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn wavy_line(pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32, col: Color) {
    let (amp, wl) = (1.5 * s, 18.0 * s);
    let mut pb = tiny_skia::PathBuilder::new();
    let mut xx = 0.0f32;
    while xx <= w {
        let yy = y + (xx / wl * std::f32::consts::TAU).sin() * amp;
        if xx == 0.0 { pb.move_to(x, yy); } else { pb.line_to(x + xx, yy); }
        xx += 2.0;
    }
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: 1.5 * s, line_cap: tiny_skia::LineCap::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
}

/// a frame you drag (a screenshot's area): its outline, waving when wavy lines are on
pub fn frame_line(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, thick: f32, s: f32, col: Color) {
    if !look().wavy || w < 40.0 * s || h < 40.0 * s {
        for (a, b, c, d) in [(x - thick / 2.0, y - thick / 2.0, w + thick, thick), (x - thick / 2.0, y + h - thick / 2.0, w + thick, thick), (x - thick / 2.0, y - thick / 2.0, thick, h + thick), (x + w - thick / 2.0, y - thick / 2.0, thick, h + thick)] {
            Painter::pill(pm, a, b, c, d, 0.0, col);
        }
        return;
    }
    let (amp, wl) = (2.2 * s, 22.0 * s);
    let mut pb = tiny_skia::PathBuilder::new();
    // (whole waves along each side, so they meet at the corners)
    let side = |pb: &mut tiny_skia::PathBuilder, x0: f32, y0: f32, dx: f32, dy: f32, len: f32, first: bool| {
        let waves = (len / wl).round().max(1.0);
        let n = (len / 3.0).ceil().max(2.0) as usize;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let off = (t * waves * std::f32::consts::TAU).sin() * amp;
            let (px, py) = (x0 + dx * len * t - dy * off, y0 + dy * len * t + dx * off);
            if first && i == 0 { pb.move_to(px, py); } else { pb.line_to(px, py); }
        }
    };
    side(&mut pb, x, y, 1.0, 0.0, w, true);
    side(&mut pb, x + w, y, 0.0, 1.0, h, false);
    side(&mut pb, x + w, y + h, -1.0, 0.0, w, false);
    side(&mut pb, x, y + h, 0.0, -1.0, h, false);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: thick, line_join: tiny_skia::LineJoin::Round, ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
}

// ── a big picture's memory, used again ──

/// A window's worth of bytes for the length of one draw: a copy to put back, to blend from, to
/// compare with. Asked of the system each time, memory that big is mapped in, cleared page by
/// page as it's written, and handed back, at every draw: in Settings that took longer than the
/// drawing itself. These are kept from one draw to the next (bufs_tick lets go of them when
/// nothing has asked for a while)
pub struct Buf(Vec<u8>);

thread_local! { static BUFS: std::cell::RefCell<(Vec<Vec<u8>>, Option<std::time::Instant>)> = const { std::cell::RefCell::new((Vec::new(), None)) }; }
/// smaller ones are quick to ask for
const BUF_MIN: usize = 128 * 1024;
/// how many are kept at most
const BUF_KEPT: usize = 8;

impl Buf {
    fn take(len: usize) -> Vec<u8> {
        if len < BUF_MIN { return Vec::with_capacity(len); }
        BUFS.with(|b| {
            let mut b = b.borrow_mut();
            b.1 = Some(std::time::Instant::now());
            // (the smallest that's big enough)
            let i = b.0.iter().enumerate().filter(|(_, v)| v.capacity() >= len).min_by_key(|(_, v)| v.capacity()).map(|(i, _)| i);
            match i { Some(i) => b.0.swap_remove(i), None => Vec::with_capacity(len) }
        })
    }
    /// a copy of `src`
    pub fn of(src: &[u8]) -> Buf { let mut v = Buf::take(src.len()); v.extend_from_slice(src); Buf(v) }
    /// `len` bytes, all zero
    pub fn zeroed(len: usize) -> Buf { let mut v = Buf::take(len); v.resize(len, 0); Buf(v) }
}
impl std::ops::Deref for Buf { type Target = [u8]; fn deref(&self) -> &[u8] { &self.0 } }
impl std::ops::DerefMut for Buf { fn deref_mut(&mut self) -> &mut [u8] { &mut self.0 } }
impl Drop for Buf {
    fn drop(&mut self) {
        if self.0.capacity() < BUF_MIN { return; }
        let mut v = std::mem::take(&mut self.0);
        v.clear();
        // (try_with: at the very end the thread's own things may be gone already)
        let _ = BUFS.try_with(|b| { if let Ok(mut b) = b.try_borrow_mut() { if b.0.len() < BUF_KEPT { b.0.push(v); } } });
    }
}
/// now and then: the kept ones go back to the system once nothing has taken one for two seconds
pub fn bufs_tick() {
    BUFS.with(|b| { let mut b = b.borrow_mut(); if b.1.is_some_and(|t| t.elapsed().as_secs() >= 2) { b.0 = Vec::new(); b.1 = None; } });
}
#[cfg(test)]
pub fn bufs_kept() -> usize { BUFS.with(|b| b.borrow().0.len()) }

/// what's above and below a list that scrolls, kept while the list is drawn and put back after:
/// a row half out of its list never shows over what's around it (a clip, for everything drawn)
pub struct Outside { y0: usize, y1: usize, top: Buf, bottom: Buf, tap: Option<crate::finish::TapOutside>, real: Option<usize> }

impl Outside {
    /// the canvas's rows above `y0` and from `y1` down (pixels), as they are now
    pub fn keep(pm: &PixmapMut, y0: f32, y1: f32) -> Outside {
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let (y0, y1) = ((y0.round().max(0.0) as usize).min(h), (y1.round().max(0.0) as usize).min(h));
        let d = pm.as_ref();
        let d = d.data();
        // (a carried glass menu's recipe: where those pixels look is kept with them)
        // (Bedrock's glass: the panes laid from here on end where the list does, as their pixels do)
        Outside { y0, y1, top: Buf::of(&d[..y0 * w * 4]), bottom: Buf::of(&d[y1 * w * 4..]), tap: crate::finish::tap_keep(w, h, y0, y1), real: crate::finish::real_mark() }
    }
    /// put back (only between `x0` and `x1`: what else was drawn beside the list since stays)
    pub fn back(&self, pm: &mut PixmapMut, x0: f32, x1: f32) {
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let (a, b) = ((x0.floor().max(0.0) as usize).min(w), (x1.ceil().max(0.0) as usize).min(w));
        if a >= b { return; }
        if let Some(t) = &self.tap { crate::finish::tap_back(t, a, b); }
        if let Some(m) = self.real { crate::finish::real_rows(m, self.y0, self.y1); }
        let d = pm.data_mut();
        for y in (0..self.y0).chain(self.y1..h) {
            let src = if y < self.y0 { &self.top[y * w * 4..] } else { &self.bottom[(y - self.y1) * w * 4..] };
            d[(y * w + a) * 4..(y * w + b) * 4].copy_from_slice(&src[a * 4..b * 4]);
        }
    }
}

impl Outside {
    /// put back from `y1` down only (rows cut there once it's known how tall they came out);
    /// `y1` is at or under where it was kept from
    pub fn back_under(&self, pm: &mut PixmapMut, y1: f32) {
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        let y1 = (y1.round().max(0.0) as usize).clamp(self.y1, h.max(self.y1));
        if let Some(t) = &self.tap { crate::finish::tap_back_under(t, y1); }
        if let Some(m) = self.real { crate::finish::real_rows(m, 0, y1); }
        if y1 < h { pm.data_mut()[y1 * w * 4..].copy_from_slice(&self.bottom[(y1 - self.y1) * w * 4..]); }
    }
}

// ── motion, as the shell had it (core/Theme.qml): every curve and length from here ──
/// coming in: fast out with a long settle
pub const ENTER: [f32; 4] = [0.05, 0.7, 0.1, 1.0];
/// going: it gathers, then goes
pub const EXIT: [f32; 4] = [0.3, 0.0, 0.8, 0.15];
/// going away and coming to rest out there: it gathers, then settles (EXIT stopped dead at its
/// fastest: the bar hiding hit the edge)
pub const AWAY: [f32; 4] = [0.45, 0.0, 0.25, 1.0];
/// a move between two resting places
pub const STANDARD: [f32; 4] = [0.2, 0.0, 0.0, 1.0];
/// a move that goes a touch past and settles
pub const SPRING: [f32; 4] = [0.22, 1.0, 0.36, 1.1];

/// a livelier one of those (the shell's springyCurve: things dropped in a new place)
pub const SPRINGY: [f32; 4] = [0.38, 1.21, 0.22, 1.0];

/// a quick start easing to rest (Qt's OutCubic)
pub const OUT_CUBIC: [f32; 4] = [0.215, 0.61, 0.355, 1.0];

/// a cubic Bézier easing curve (x1, y1, x2, y2, as CSS and Qt have them) at `x` (0..1)
pub fn curve(c: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| { let u = 1.0 - t; 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t };
    // (x rises with t: halved until it's found)
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 { let mid = (lo + hi) / 2.0; if at(c[0], c[2], mid) < x { lo = mid } else { hi = mid } }
    at(c[1], c[3], (lo + hi) / 2.0)
}

/// a value on its way from one place to another over a set time, along a curve; sent somewhere
/// else on the way, it goes on from where it is
#[derive(Clone, Copy, Debug)]
pub struct Tween { from: f32, to: f32, at: std::time::Instant, secs: f32, curve: [f32; 4] }
impl Tween {
    pub fn at(v: f32) -> Tween { Tween { from: v, to: v, at: std::time::Instant::now(), secs: 0.0, curve: STANDARD } }
    pub fn goal(&self) -> f32 { self.to }
    /// where it set off from
    pub fn start(&self) -> f32 { self.from }
    pub fn now(&self) -> f32 { self.now_at(std::time::Instant::now()) }
    /// where it is at `when` (one moment for everything drawn in a frame: the bar and the frame's
    /// strips, each read a moment apart, were a pixel or two apart where they meet)
    pub fn now_at(&self, when: std::time::Instant) -> f32 {
        if self.secs <= 0.0 { return self.to; }
        let t = when.saturating_duration_since(self.at).as_secs_f32() / self.secs;
        if t >= 1.0 { self.to } else { self.from + (self.to - self.from) * curve(self.curve, t) }
    }
    pub fn moving(&self) -> bool { self.moving_at(std::time::Instant::now()) }
    /// whether it's still on its way at `when`: asked with the moment `now_at` is, or a slide that
    /// ends in between is both over and not quite there
    pub fn moving_at(&self, when: std::time::Instant) -> bool { self.secs > 0.0 && when.saturating_duration_since(self.at).as_secs_f32() < self.secs && self.from != self.to }
    /// sent to `to` over `secs` (0: at once) along `curve`; nothing if it's going there already
    pub fn go(&mut self, to: f32, secs: f32, curve: [f32; 4]) { self.go_at(to, secs, curve, std::time::Instant::now()) }
    /// sent there from where it is at `when` (what else is drawn with it that frame has it there)
    pub fn go_at(&mut self, to: f32, secs: f32, curve: [f32; 4], when: std::time::Instant) {
        if to == self.to { return; }
        // (animations off: there at once, however long whoever sends it says)
        let secs = if animations_on() { secs } else { 0.0 };
        *self = Tween { from: self.now_at(when), to, at: when, secs, curve };
    }
}

/// Easing.OutBack as a curve (it goes a little past and comes back), and a bouncier one
pub const OUT_BACK: [f32; 4] = [0.34, 1.56, 0.64, 1.0];
pub const OUT_BACK_BIG: [f32; 4] = [0.34, 2.2, 0.64, 1.0];

/// Theme.ms: a length at the animation speed set (0: animations off, at once), in seconds
pub fn ms(x: f32) -> f32 { let k = anim_speed(); if k > 0.0 { x / k / 1000.0 } else { 0.0 } }

/// A colour on its way to another (a song's colour, when the next song's cover has another): asked
/// where it is each time it's drawn. Its first colour is there at once
#[derive(Clone, Copy)]
pub struct Hue { from: Color, to: Color, t0: std::time::Instant, dur: f32 }
impl Hue {
    pub fn at(c: Color) -> Hue { Hue { from: c, to: c, t0: std::time::Instant::now(), dur: 0.0 } }
    /// where it is now, and whether it's still on its way
    pub fn now(&self) -> (Color, bool) {
        let k = if self.dur <= 0.0 { 1.0 } else { (self.t0.elapsed().as_secs_f32() / self.dur).min(1.0) };
        // (gently off and gently there: a colour that set off at full pace still read as a jump)
        if k >= 1.0 { (self.to, false) } else { (lerp(self.from, self.to, k * k * (3.0 - 2.0 * k)), true) }
    }
    /// on its way to `to` from where it is now (`ms_` long at speed 1; there at once with animations off)
    pub fn go(&mut self, to: Color, ms_: f32) {
        if self.to == to { return; }
        let from = self.now().0;
        let on = animations_on() && !reduced_motion() && !still();
        *self = Hue { from, to, t0: std::time::Instant::now(), dur: if on { ms(ms_) } else { 0.0 } };
    }
}
/// how long a song's colours take to become the next song's (ms at speed 1)
pub const HUE_MS: f32 = 700.0;

/// Things that move by themselves, as the shell's `Behavior on …` did: every value that animates
/// (a switch's knob, a hover's tint, a row rising in) is asked for by name each time it's drawn,
/// with where it should be; it goes there over its time. `moving` says another frame is wanted.
#[derive(Default)]
pub struct Motion { vals: std::collections::HashMap<u64, (Tween, std::time::Instant)>, pub moving: bool,
    /// everything where it's going at once, for this drawing (a menu's picture for its opening:
    /// the menu itself is what moves then)
    pub instant: bool }

/// a name for a moving value: what it is and which one
pub fn mid(kind: &str, i: usize) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in kind.bytes() { h = (h ^ b as u64).wrapping_mul(0x100000001b3); }
    (h ^ (i as u64).wrapping_mul(0x9E3779B97F4A7C15)).wrapping_mul(0x100000001b3)
}

impl Motion {
    /// before a drawing: nothing known to be moving yet
    pub fn begin(&mut self) { self.moving = false; }
    /// the value `id` on its way to `goal` (`ms` long at speed 1); one not seen before is there already
    pub fn to(&mut self, id: u64, goal: f32, ms_: f32, curve: [f32; 4]) -> f32 {
        if self.instant { self.set(id, goal); return goal; }
        let e = self.vals.entry(id).or_insert_with(|| (Tween::at(goal), std::time::Instant::now()));
        e.0.go(goal, ms(ms_), curve);
        if e.0.moving() { self.moving = true; }
        e.0.now()
    }
    /// the same for what follows the pointer: slower animations don't slow it, it would lag behind
    pub fn follow(&mut self, id: u64, goal: f32, ms_: f32, curve: [f32; 4]) -> f32 {
        self.to(id, goal, ms_ * anim_speed().clamp(0.05, 1.0), curve)
    }
    /// the same for something arriving: new, it starts at `from` after `delay` ms and goes to `goal`
    pub fn arrive(&mut self, id: u64, from: f32, goal: f32, delay: f32, ms_: f32, curve: [f32; 4]) -> f32 {
        if self.instant { self.set(id, goal); return goal; }
        let now = std::time::Instant::now();
        let e = self.vals.entry(id).or_insert_with(|| (Tween::at(from), now + std::time::Duration::from_secs_f32(ms(delay))));
        if now < e.1 { self.moving = true; return e.0.now(); }
        e.0.go(goal, ms(ms_), curve);
        if e.0.moving() { self.moving = true; }
        e.0.now()
    }
    /// there already, unless it's on its way
    pub fn there(&mut self, id: u64, v: f32) { self.vals.entry(id).or_insert_with(|| (Tween::at(v), std::time::Instant::now())); }
    /// put where it is at once (no way there)
    pub fn set(&mut self, id: u64, v: f32) { self.vals.insert(id, (Tween::at(v), std::time::Instant::now())); }
    /// forgotten: what's drawn next arrives anew (another page)
    pub fn clear(&mut self) { self.vals.clear(); }
    pub fn forget(&mut self, id: u64) { self.vals.remove(&id); }
    /// where it was last sent (None: not seen yet)
    pub fn goal(&self, id: u64) -> Option<f32> { self.vals.get(&id).map(|v| v.0.to) }
}

/// one colour on its way to another (a ColorAnimation): `k` from 0 (a) to 1 (b)
pub fn lerp_f(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }
pub fn lerp(a: Color, b: Color, k: f32) -> Color {
    let k = k.clamp(0.0, 1.0);
    Color::from_rgba(a.red() + (b.red() - a.red()) * k, a.green() + (b.green() - a.green()) * k, a.blue() + (b.blue() - a.blue()) * k, a.alpha() + (b.alpha() - a.alpha()) * k).unwrap_or(b)
}

/// How an animation frame is drawn. A menu fading (and sliding) in or out shows the same thing
/// all the way, so it's drawn once, finished (Make), and every frame after is that picture faded
/// (Use): a copy, not a whole menu drawn again (at 240 Hz a frame has 4 ms). A menu that isn't
/// moving is drawn whole (Paint).
#[derive(Clone, Copy, PartialEq)]
pub enum Still { Use, Make, Paint }

pub fn still_mode(still: &Option<Vec<u8>>, len: usize, progress: f32, _in_frame: bool) -> Still {
    // (whatever asked for the draw while it moves, the picture is reused: something that changed
    // meanwhile shows on its last frame, drawn whole, a fifth of a second later at most)
    if progress >= 0.999 { return Still::Paint; }
    if still.as_ref().is_some_and(|v| v.len() == len) { Still::Use } else { Still::Make }
}

/// how menus open (Settings → Menus → How menus open, theme.menuAnim), as the shell's did:
/// zoom from 94 %, pop from 84 % past full and back, slide up or drop down 40 px, fade, unfold
/// (opening top to bottom from the middle). Dynamic, out of the module it came from, zooms here
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Anim { Zoom, Pop, Slide, Drop, Fade, Unfold, Rise,
    /// the side panel (sidepanel.rs): in from the screen's right edge, its whole width
    Side,
    /// out of the bar (Where menus open → From the bar): it unrolls from the bar's edge (0 top,
    /// 1 bottom, 2 left, 3 right), first narrow then settling to its width, and rolls back into it
    Grow(u8),
    /// a menu that's part of the Frame's frame (joined.rs): it slides out of the edge, whole, and
    /// back into it (0 top, 1 bottom, 2 left, 3 right)
    Out(u8),
    /// out of the bar or a side of the screen, not part of a frame (Menus → Out of the bar or a
    /// side → Slide): it slides out of that edge whole, as the frame's menus do, and back into it
    Glide(u8),
    /// a menu opened at the pointer (a right click): it grows out of the place it was opened
    /// from and goes back into it, always whole inside its own box (Drop moved it 40 px up out
    /// of its box, so its top was cut off as it came and went). Where that place is on the menu:
    /// across (0 left, 1 middle, 2 right) + 3 × down (0 top, 1 middle, 2 bottom)
    From(u8),
    /// the style's own effect (fx.rs): it draws the menu in and out itself
    Fx(crate::fx::Kind) }

/// From, for a menu at (`left`, `top`), `w` by `h`, opened from the point (`px`, `py`): the
/// corner, side or middle of the menu nearest to it
pub fn from_point(px: f32, py: f32, left: f32, top: f32, w: f32, h: f32) -> Anim {
    let third = |p: f32, a: f32, n: f32| if p <= a + n / 3.0 { 0 } else if p >= a + n * 2.0 / 3.0 { 2 } else { 1 };
    Anim::From(third(px, left, w) + 3 * third(py, top, h))
}
/// how big a From menu is `t` of its way in (of its full size)
fn from_z(t: f32) -> f32 { if motion().reduced { 1.0 } else { 0.88 + 0.12 * t.clamp(0.0, 1.0) } }

impl Anim {
    /// for a menu that only fades: the style's effect when it has one, else the fade
    pub fn or_fade(self) -> Anim { if let Anim::Fx(_) = self { self } else { Anim::Fade } }
}

/// the style's outline: how thick, and its colour from the palette's text and accent
pub fn outline(text: Color, accent: Color) -> (f32, Color) {
    let l = look();
    let a = |c: Color, k: f32| Color::from_rgba(c.red(), c.green(), c.blue(), c.alpha() * k).unwrap_or(c);
    (l.outline, match l.outline_role { "accent" => accent, "accentSoft" => a(accent, 0.5), "ink" | "text" => text, _ => a(text, 0.22) })
}

/// a menu's way in for `page`: out of the bar when it's set to come from the bar (not with a
/// style's own effect, nor Dynamic, which has its own way out of the bar's module)
/// a menu out of the bar or a side of the screen (`e`: 0 top, 1 bottom, 2 left, 3 right): it
/// slides out whole, or unrolls (Menus → Out of the bar or a side)
pub fn edge_anim(e: u8) -> Anim { if crate::settings::get("menus.edgeMotion").as_str() == Some("unroll") { Anim::Grow(e) } else { Anim::Glide(e) } }

pub fn menu_anim_for(page: &str) -> Anim {
    let a = menu_anim();
    if matches!(a, Anim::Fx(_)) || reduced_motion() { return a; }
    // (out of a side of the screen: out of that side, Dynamic or not (it has no module there))
    if let Some(e) = crate::screen_edge_of(&crate::prefs::load(), page) { return edge_anim(e); }
    if menu_dynamic() { return a; }
    match crate::menu_bar_edge(page) { Some(e) => edge_anim(e), None => a }
}

pub fn menu_anim() -> Anim {
    // (a style with its own effect draws menus its way instead)
    if let Some(k) = crate::fx::kind() { return Anim::Fx(k); }
    // (Reduce motion: menus fade, nothing zooms or swings)
    if reduced_motion() { return Anim::Fade; }
    match crate::settings::get("theme.menuAnim").as_str().unwrap_or("zoom") { "pop" => Anim::Pop, "slide" => Anim::Slide, "drop" => Anim::Drop, "fade" => Anim::Fade, "unfold" => Anim::Unfold, _ => Anim::Zoom }
}

/// how long menus take to open and close (ms), as the shell worked it out: 320 and 260 ms over
/// the speed (Animations → Speed) and the opening/closing speeds, at least 130 and 100 (faster
/// is a jump, not an animation); animations off: none
pub fn menu_timing() -> (f32, f32) {
    let v = crate::prefs::load();
    let t = &v["theme"];
    if t["animations"].as_bool() == Some(false) { return (0.0, 0.0); }
    if let Some(x) = crate::fx::timing(&v) { return x; }
    let speed = t["animSpeed"].as_f64().unwrap_or(1.0).max(0.2) as f32;
    let (i, o) = (t["menuInSpeed"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0) as f32, t["menuOutSpeed"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0) as f32);
    ((320.0 / speed / i).round().max(130.0), (260.0 / speed / o).round().max(100.0))
}

/// (animations on, how long a change's fade takes in ms): from the settings, read again when
/// the file changes (asked every frame by what's moving)
/// The shell's motion, in one place (every animation reads its numbers from here):
/// - on/off (Animations), speed (Speed: durations ÷ it);
/// - intensity (Animations → Intensity: how far bounces overshoot and how far things travel,
///   0 = no overshoot, 1 as made, 1.5 livelier);
/// - reduced (Accessibility → Reduce motion: no bounce, no zoom or swing, style effects become a
///   plain fade, travel cut to a short way; animations stay on, only gentler).
/// Read again only when the settings file changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPrefs { pub on: bool, pub speed: f32, pub intensity: f32, pub reduced: bool }
static MOTION_PREFS: std::sync::Mutex<(Option<std::time::SystemTime>, Option<MotionPrefs>)> = std::sync::Mutex::new((None, None));
pub fn motion() -> MotionPrefs {
    let t = crate::settings::stamp().map(|s| s.0);
    let mut c = MOTION_PREFS.lock().unwrap_or_else(|e| e.into_inner());
    if let (true, Some(m)) = (c.0 == t, c.1) { return m; }
    let v = crate::prefs::load();
    let th = &v["theme"];
    let reduced = th["a11y"]["motion"].as_bool() == Some(true);
    let m = MotionPrefs {
        on: th["animations"].as_bool() != Some(false) && !crate::settings::lean(),
        speed: th["animSpeed"].as_f64().unwrap_or(1.0).max(0.2) as f32,
        intensity: if reduced { 0.0 } else { th["animIntensity"].as_f64().unwrap_or(1.0).clamp(0.0, 1.5) as f32 },
        reduced,
    };
    *c = (t, Some(m));
    m
}
/// Accessibility → Reduce motion
pub fn reduced_motion() -> bool { motion().reduced }
/// how far things overshoot and travel (0 with Reduce motion)
pub fn intensity() -> f32 { motion().intensity }
/// an overshoot as made (`over`, e.g. 1.70158 for an ease-out-back) at the user's intensity
pub fn bounce(over: f32) -> f32 { over * intensity() }
/// how far something travels as made (`px`) at the user's intensity: a quarter of it with Reduce motion
pub fn travel(px: f32) -> f32 { let m = motion(); if m.reduced { px * 0.25 } else { px * (0.6 + 0.4 * m.intensity.min(1.0)) * if m.intensity > 1.0 { 1.0 + (m.intensity - 1.0) * 0.5 } else { 1.0 } } }
/// ease-out-back with the user's intensity (no overshoot at 0, a plain ease-out-cubic then)
pub fn out_back(t: f32, over: f32) -> f32 { let c = bounce(over); let u = t.clamp(0.0, 1.0) - 1.0; 1.0 + (c + 1.0) * u * u * u + c * u * u }
/// a damped spring from 0 to 1 at `t` seconds: `freq` Hz, `damping` 0..1 (1 = no overshoot).
/// Reduce motion and intensity 0 make it critically damped (no overshoot)
pub fn spring(t: f32, freq: f32, damping: f32) -> f32 {
    let z = if intensity() <= 0.0 { 1.0 } else { (1.0 - (1.0 - damping.clamp(0.05, 1.0)) * intensity().min(1.5)).clamp(0.05, 1.0) };
    let w = std::f32::consts::TAU * freq.max(0.01);
    let t = t.max(0.0);
    if z >= 0.999 { return 1.0 - (1.0 + w * t) * (-w * t).exp(); }
    let wd = w * (1.0 - z * z).sqrt();
    1.0 - (-z * w * t).exp() * ((wd * t).cos() + z * w / wd * (wd * t).sin())
}

fn anim_prefs() -> (bool, f32, f32) {
    use std::sync::Mutex;
    static C: Mutex<(Option<std::time::SystemTime>, bool, f32, bool, f32)> = Mutex::new((None, true, 140.0, false, 1.0));
    let t = crate::settings::stamp().map(|s| s.0);
    let mut c = C.lock().unwrap_or_else(|e| e.into_inner());
    // (game mode stripping the shell down, or not any more: read again)
    static LEAN_WAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let lean = crate::settings::lean();
    if LEAN_WAS.swap(lean, std::sync::atomic::Ordering::Relaxed) != lean { c.3 = false; }
    if !c.3 || c.0 != t {
        let v = crate::prefs::load();
        let speed = v["theme"]["animSpeed"].as_f64().unwrap_or(1.0).max(0.2) as f32;
        *c = (t, v["theme"]["animations"].as_bool() != Some(false), (140.0 / speed).clamp(70.0, 300.0), true, speed);
    }
    (c.1, c.2, c.4)
}
/// how fast things move (Animations → Speed: 1 as made, 3 three times as fast); 0 with animations off
/// how much longer animations take (1 normal, 0 when they're off): durations are multiplied by it
pub fn anim_scale() -> f32 { let s = anim_speed(); if s > 0.0 { 1.0 / s } else { 0.0 } }
pub fn anim_speed() -> f32 { let a = anim_prefs(); if a.0 { a.2 } else { 0.0 } }

/// part of a picture faded from what it was to what it is: the columns from `x0` on of `canvas`
/// (the new picture) mixed with the same of `from` (the old), `k` of 256 the new
pub fn mix_cols(from: &[u8], canvas: &mut [u8], w: usize, x0: usize, k: u32) {
    if w == 0 || from.len() != canvas.len() || x0 >= w { return; }
    let (row, ik) = (w * 4, 256 - k.min(256));
    let k = k.min(256);
    for (old, new) in from.chunks_exact(row).zip(canvas.chunks_exact_mut(row)) {
        for (o, x) in new[x0 * 4..].chunks_exact_mut(4).zip(old[x0 * 4..].chunks_exact(4)) {
            let (p, q) = (u32::from_ne_bytes([x[0], x[1], x[2], x[3]]), u32::from_ne_bytes([o[0], o[1], o[2], o[3]]));
            let lo = (((p & 0x00ff_00ff) * ik + (q & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff;
            let hi = (((p >> 8) & 0x00ff_00ff) * ik + ((q >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00;
            o.copy_from_slice(&(lo | hi).to_ne_bytes());
        }
    }
}
/// "No animations" (Settings → Animations) is on
pub fn still() -> bool { crate::settings::still() }
/// whether animations are on (Settings → Animations)
pub fn animations_on() -> bool { anim_prefs().0 }

/// the blur behind a menu is there once the menu is this solid, and gone again below it going
/// out. A blur can't fade (it's there or it isn't): under a menu still faint it was a bright
/// blurred box flashing up with nothing on it
pub const BLUR_FROM: f32 = 0.9;

/// a menu's shape at `t` of its way in: how wide and tall it is (of its full size, about its
/// middle) and how far down it's moved (pixels at scale `s`). The picture and the blur behind it
/// both go by this, so the blur doesn't stand out around a menu still growing
pub fn anim_box(anim: Anim, t: f32, s: f32, h: f32) -> (f32, f32, f32) {
    let back_out = |t: f32| out_back(t, 1.5);
    match anim {
        Anim::Zoom => { let z = 0.94 + 0.06 * t; (z, z, 0.0) }
        Anim::Pop => { let z = 0.84 + 0.16 * back_out(t); (z, z, 0.0) }
        Anim::Slide => (1.0, 1.0, (1.0 - t) * travel(40.0) * s),
        Anim::Drop => (1.0, 1.0, -(1.0 - t) * travel(40.0) * s),
        Anim::Fade => (1.0, 1.0, 0.0),
        // (its side at the pointer stays where it is: the rest grows away from it)
        Anim::From(at) => { let z = from_z(t); (z, z, ((at / 3).min(2) as f32 - 1.0) * (1.0 - z) * h / 2.0) }
        Anim::Unfold => (0.96 + 0.04 * t, t.max(0.006), 0.0),
        // (the start menu: up out of the taskbar)
        Anim::Rise => { let z = 0.95 + 0.05 * t; (z, z, (1.0 - t) * 56.0 * s) }
        Anim::Grow(e) => {
            // (along: out of the bar on a quick ease that settles softly; across: a touch narrower
            // at first, widening a hair past and back)
            let tt = t.clamp(0.0, 1.0);
            // (t is already on the menus' curve: used as it is)
            let along = tt.max(0.004);
            let across = (0.9 + 0.1 * back_out(tt)).clamp(0.9, 1.012);
            match e {
                0 => (across, along, -(1.0 - along) * h / 2.0),
                1 => (across, along, (1.0 - along) * h / 2.0),
                _ => (along, across, 0.0),
            }
        }
        Anim::Out(0) | Anim::Glide(0) => (1.0, 1.0, -((1.0 - t) * h).round()),
        Anim::Out(1) | Anim::Glide(1) => (1.0, 1.0, ((1.0 - t) * h).round()),
        Anim::Side | Anim::Out(_) | Anim::Glide(_) | Anim::Fx(_) => (1.0, 1.0, 0.0),
    }
}

/// how far right of its place a picture is drawn `t` of its way in (px, `w` its width): only the
/// side panel moves across
pub fn anim_dx(anim: Anim, t: f32, w: f32) -> f32 {
    match anim {
        Anim::Side | Anim::Out(3) | Anim::Glide(3) => (1.0 - t.clamp(0.0, 1.0)) * w,
        Anim::Out(2) | Anim::Glide(2) => -(1.0 - t.clamp(0.0, 1.0)) * w,
        Anim::From(at) => ((at % 3) as f32 - 1.0) * (1.0 - from_z(t)) * w / 2.0,
        // (out of a bar down a side: its edge against the bar, the rest unrolling from it)
        Anim::Grow(e @ (2 | 3)) => { let along = anim_box(anim, t, 1.0, 0.0).0; (1.0 - along) * w / 2.0 * if e == 2 { -1.0 } else { 1.0 } }
        _ => 0.0,
    }
}

/// the finished picture `progress` of its way in (0..1, on its curve: where it is), `alpha` there
/// (its fade has a curve of its own), moved as `anim` says; `s` the screen's scale (for the
/// slides' 40 px)
pub fn still_apply(src: &[u8], dst: &mut [u8], w: u32, h: u32, progress: f32, alpha: f32, anim: Anim, s: f32) {
    let (w, h) = (w as usize, h as usize);
    if src.len() < w * h * 4 || dst.len() < w * h * 4 || h == 0 || w == 0 { return; }
    // (the style's own effect: `alpha` is how far along it is by the clock, under 0 when it's going)
    if let Anim::Fx(kind) = anim { crate::fx::apply(kind, src, dst, w, h, alpha.abs(), alpha < 0.0, s); return; }
    let t = progress.clamp(0.0, 1.0);
    let k = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
    let (sx, sy, dy) = anim_box(anim, t, s, h as f32);
    let row = w * 4;
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let dx = anim_dx(anim, t, w as f32).round();
    // (each destination pixel from the source pixel it shows: the columns worked out once a frame)
    let cols: Vec<i32> = (0..w).map(|x| { let f = cx + (x as f32 + 0.5 - dx - cx) / sx; if f < 0.0 || f >= w as f32 { -1 } else { f as i32 } }).collect();
    let plain = sx == 1.0 && dx == 0.0;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        let fy = cy + (y as f32 + 0.5 - dy - cy) / sy;
        if fy < 0.0 || fy >= h as f32 { d.fill(0); continue; }
        let sr = &src[fy as usize * row..(fy as usize + 1) * row];
        // (a whole pixel at once: its four bytes faded two by two in one multiply)
        let fade = |p: u32| -> u32 { (((p & 0x00ff_00ff) * k >> 8) & 0x00ff_00ff) | ((((p >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00) };
        let px = |b: &[u8], i: usize| u32::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        if plain {
            for (o, i) in d.chunks_exact_mut(4).zip(sr.chunks_exact(4)) { o.copy_from_slice(&fade(u32::from_ne_bytes([i[0], i[1], i[2], i[3]])).to_ne_bytes()); }
        } else {
            for (x, &c) in cols.iter().enumerate() {
                let v = if c < 0 { 0 } else { fade(px(sr, c as usize * 4)) };
                d[x * 4..x * 4 + 4].copy_from_slice(&v.to_ne_bytes());
            }
        }
    }
}

/// a part of a picture the canvas's size (`clip`: x0, y0, x1, y1, px) laid over it `dx` px across
/// and as solid as `alpha` (a page sliding in: nothing of it shows outside its part)
pub fn blit_shift(pm: &mut PixmapMut, src: &tiny_skia::Pixmap, clip: (f32, f32, f32, f32), dx: f32, alpha: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    if src.width() as i32 != w || src.height() as i32 != h { return; }
    let (x0, y0, x1, y1) = ((clip.0.floor() as i32).max(0), (clip.1.floor() as i32).max(0), (clip.2.ceil() as i32).min(w), (clip.3.ceil() as i32).min(h));
    let (dx, a) = (dx.round() as i32, (alpha.clamp(0.0, 1.0) * 256.0) as u32);
    if a == 0 { return; }
    let (sd, dd) = (src.data(), pm.data_mut());
    for y in y0..y1 {
        for x in x0..x1 {
            let sx = x - dx;
            if sx < x0 || sx >= x1 { continue; }
            let (si, di) = (((y * w + sx) * 4) as usize, ((y * w + x) * 4) as usize);
            let sa = sd[si + 3] as u32 * a >> 8;
            if sa == 0 { continue; }
            for c in 0..4 { dd[di + c] = ((sd[si + c] as u32 * a >> 8) + dd[di + c] as u32 * (255 - sa) / 255).min(255) as u8; }
        }
    }
}

/// a premultiplied picture laid over at whole pixels, only inside `clip` (x0, y0, x1, y1) if given.
/// tiny-skia's draw_pixmap costs 0.4 ms for a 280 px picture even unscaled, and more with a mask;
/// this is a few hundredths
/// `src` (the canvas's size) laid over `pm` only inside the box (x, y, w, h, pixels): what drawing
/// it through a rectangle mask did, without the mask or tiny-skia's slow masked draw
pub fn blit_clip(pm: &mut PixmapMut, src: &tiny_skia::Pixmap, x: f32, y: f32, w: f32, h: f32) {
    blit_over(pm, src, 0, 0, Some((x.round() as i32, y.round() as i32, (x + w).round() as i32, (y + h).round() as i32)));
}

/// a letter's glow: how far it reaches past the letter (px), how wide it is, how strong at each pixel
type Glow = (i32, usize, Vec<u8>);
/// a letter, its size (quarter px), its weight, what all words are in now, the glow's three numbers
type GlowKey = (char, u32, u8, Option<(u8, u8)>, [u32; 3]);
struct Glows { map: std::collections::HashMap<GlowKey, Glow>, bytes: usize, used: std::time::Instant }
/// no more than this many bytes of them (a clock's digits at twice the size are some 150 KB)
const GLOWS_MOST: usize = 1 << 20;
thread_local! { static GLOWS: std::cell::RefCell<Glows> = std::cell::RefCell::new(Glows { map: Default::default(), bytes: 0, used: std::time::Instant::now() }); }
fn glows_go() { GLOWS.with(|g| { let mut g = g.borrow_mut(); g.map = Default::default(); g.bytes = 0; }); }
/// none drawn for a while: let go
pub fn glows_idle() { if GLOWS.with(|g| { let g = g.borrow(); g.bytes > 0 && g.used.elapsed().as_secs() > 20 }) { glows_go(); } }
fn glow_of(w: usize, h: usize, bmp: &[u8], e: f32, near: f32, far: f32) -> Glow {
    let room = (2.4 * e).ceil() as usize + 1;
    let (gw, gh) = (w + 2 * room, h + 2 * room);
    // (what's left of what's behind it, after each of the sixteen)
    let mut left = vec![1.0f32; gw * gh];
    for (r, a) in [(2.0f32, far), (1.0, near)] {
        for i in 0..8 {
            let q = i as f32 / 8.0 * std::f32::consts::TAU;
            let (dx, dy) = ((room as f32 + r * e * q.cos()).round() as usize, (room as f32 + r * e * q.sin() + 0.4 * e).round() as usize);
            for (y, line) in bmp.chunks_exact(w).enumerate() {
                let at = (y + dy) * gw + dx;
                for (l, c) in left[at..at + w].iter_mut().zip(line) { if *c > 0 { *l *= 1.0 - a * *c as f32 / 255.0; } }
            }
        }
    }
    (room as i32, gw, left.iter().map(|l| ((1.0 - l) * 255.0 + 0.5) as u8).collect())
}

/// a picture laid at `x`, `y`, turned by `deg` about `cx`, `cy` (px), its outline smooth. tiny-skia
/// cuts a turned picture off without smoothing: a widget's card reaches to its picture's very edge, so
/// a tilted one had steps all along its sides. With a clear margin round it there's something for its
/// edge to run out into
pub fn blit_turned(pm: &mut PixmapMut, src: &tiny_skia::Pixmap, x: i32, y: i32, deg: f32, cx: f32, cy: f32) {
    const ROOM: usize = 2;
    let (w, h) = (src.width() as usize, src.height() as usize);
    let Some(mut wide) = tiny_skia::Pixmap::new((w + 2 * ROOM) as u32, (h + 2 * ROOM) as u32) else { return };
    let row = (w + 2 * ROOM) * 4;
    for (n, line) in src.data().chunks_exact(w * 4).enumerate() { let at = (n + ROOM) * row + ROOM * 4; wide.data_mut()[at..at + w * 4].copy_from_slice(line); }
    pm.draw_pixmap(x - ROOM as i32, y - ROOM as i32, wide.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_rotate_at(deg, cx, cy), None);
}

pub fn blit_over(pm: &mut PixmapMut, src: &tiny_skia::Pixmap, x: i32, y: i32, clip: Option<(i32, i32, i32, i32)>) {
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let (cx0, cy0, cx1, cy1) = clip.map_or((0, 0, dw, dh), |c| (c.0.max(0), c.1.max(0), c.2.min(dw), c.3.min(dh)));
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let sd = src.data();
    let (a, b) = ((cx0 - x).max(0), sw.min(cx1 - x));
    let (y0, y1) = (cy0.max(y), cy1.min(y + sh));
    if a >= b || y0 >= y1 { return; }
    let some = |first: i32, part: &mut [u8]| {
        for (n, line) in part.chunks_exact_mut(dw as usize * 4).enumerate() {
            let row = first + n as i32 - y;
            let s = &sd[((row * sw + a) * 4) as usize..((row * sw + b) * 4) as usize];
            let d = &mut line[((x + a) * 4) as usize..((x + b) * 4) as usize];
            // (sixteen solid ones in a row are copied in one go: most of a big picture is)
            for (dp, sp) in d.chunks_mut(64).zip(s.chunks(64)) {
                if sp.iter().skip(3).step_by(4).fold(255u8, |m, v| m & v) == 255 { dp.copy_from_slice(sp); continue; }
                for (dp, sp) in dp.chunks_exact_mut(4).zip(sp.chunks_exact(4)) {
                    let ia = 255 - sp[3] as u32;
                    if ia == 255 { continue; }
                    if ia == 0 { dp.copy_from_slice(sp); continue; }
                    for c in 0..4 { dp[c] = (sp[c] as u32 + (dp[c] as u32 * ia + 127) / 255) as u8; }
                }
            }
        }
    };
    let dst = &mut pm.data_mut()[(y0 * dw * 4) as usize..(y1 * dw * 4) as usize];
    // (a picture as big as a window: four parts of it at once)
    let rows = (y1 - y0) as usize;
    if rows * (b - a) as usize > 600_000 {
        let each = rows.div_ceil(4);
        std::thread::scope(|sc| for (n, part) in dst.chunks_mut(each * dw as usize * 4).enumerate() {
            let (some, first) = (&some, y0 + (n * each) as i32);
            if n == 3 { some(first, part); } else { sc.spawn(move || some(first, part)); }
        });
    } else { some(y0, dst); }
}

#[cfg(test)]
mod stacked_test {
    use super::*;

    /// the layers of a soft shadow laid together are the pixels of each laid in turn: over a
    /// ground with every value in it, solid and see-through, round and square, odd sizes
    #[test]
    fn stacked_pills_are_the_pills_one_by_one() {
        let ground = |w: u32, h: u32| { let mut p = Pixmap::new(w, h).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = ((i * 7) % 256) as u32; d[3] = a as u8; d[0] = (((i * 13) % 256) as u32 * a / 255) as u8; d[1] = (((i * 29) % 256) as u32 * a / 255) as u8; d[2] = (((i * 3) % 256) as u32 * a / 255) as u8; } p };
        for (n, (w, h, r, alpha)) in [(300.0f32, 180.0f32, 18.0f32, 0.035f32), (300.0, 180.0, 18.0, 1.0), (97.5, 64.25, 0.0, 0.4), (40.0, 30.0, 12.0, 0.2), (260.0, 22.0, 9.0, 0.6), (500.0, 400.0, 60.0, 0.011)].into_iter().enumerate() {
            let col = Color::from_rgba(0.1, 0.0, 0.3, alpha).unwrap();
            let layers: [[f32; 5]; 6] = std::array::from_fn(|i| { let o = 1.0 + i as f32 * 2.5; [40.3 - o, 30.0 - o + 6.0, w + 2.0 * o, h + 2.0 * o, if r > 0.0 { r + o } else { 0.0 }] });
            let (mut a, mut b) = (ground(600, 520), ground(600, 520));
            for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); }
            Painter::pills_stacked(&mut b.as_mut(), &layers, col, None);
            assert!(a.data() == b.data(), "case {n}");
            // (and exactly as given, the way a card's shadow is drawn)
            let (mut a, mut b) = (ground(600, 520), ground(600, 520));
            exact(|| { for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); } });
            exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, col, None));
            assert!(a.data() == b.data(), "case {n}, exact");
        }
        // (half off the canvas)
        let col = Color::from_rgba(0.0, 0.0, 0.0, 0.3).unwrap();
        let layers = [[-50.0f32, -20.0, 300.0, 200.0, 20.0], [-55.0, -25.0, 310.0, 210.0, 25.0], [420.0, 380.0, 300.0, 300.0, 30.0]];
        let (mut a, mut b) = (ground(600, 520), ground(600, 520));
        for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); }
        Painter::pills_stacked(&mut b.as_mut(), &layers, col, None);
        assert!(a.data() == b.data(), "off the canvas");
    }

    /// the same boxes laid a second and a third time come from their kept rows: the very pixels
    /// of the first time, over another ground, in another colour, and with a part hidden
    #[test]
    fn kept_rows_give_the_same_pixels() {
        STACKS.with(|s| s.borrow_mut().clear());
        STACKS_SEEN.with(|s| *s.borrow_mut() = (Vec::new(), 0));
        let ground = |k: usize| { let mut p = Pixmap::new(600, 520).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = ((i * k) % 256) as u32; d[3] = a as u8; d[0] = (a * ((i * 3) % 256) as u32 / 255) as u8; d[1] = (a * ((i * 11) % 256) as u32 / 255) as u8; d[2] = (a / 2) as u8; } p };
        for (n, (w, h, r)) in [(300.0f32, 180.0f32, 18.0f32), (97.5, 64.25, 0.0), (500.0, 400.0, 26.0)].into_iter().enumerate() {
            let layers: [[f32; 5]; 6] = std::array::from_fn(|i| { let o = 1.0 + i as f32 * 2.5; [40.3 - o, 30.0 - o + 6.0, w + 2.0 * o, h + 2.0 * o, if r > 0.0 { r + o } else { 0.0 }] });
            let hides = Hidden::rect([60, 50, (30.0 + w) as i32, (20.0 + h) as i32]);
            for (turn, (k, alpha, hid)) in [(7usize, 0.035f32, false), (7, 0.035, false), (13, 0.6, false), (5, 0.3, true), (7, 0.035, false)].into_iter().enumerate() {
                let col = Color::from_rgba(0.1, 0.0, 0.3, alpha).unwrap();
                let (mut a, mut b) = (ground(k), ground(k));
                if hid {
                    // (laid one by one, then what's hidden put back as it was: nothing was laid there)
                    let was = a.clone();
                    exact(|| { for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); } });
                    for y in 50..(20.0 + h) as usize { let (i, j) = ((y * 600 + 60) * 4, (y * 600 + (30.0 + w) as usize) * 4); a.data_mut()[i..j].copy_from_slice(&was.data()[i..j]); }
                } else {
                    exact(|| { for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); } });
                }
                exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, col, hid.then_some(&hides)));
                assert!(a.data() == b.data(), "case {n}, turn {turn}");
                // (the first time it's only noted, the second it's kept, and used from the third)
                assert_eq!(stacks_kept().0, n + usize::from(turn >= 1), "case {n}, turn {turn}");
            }
        }
        // (moved by whole pixels it's the same stack, kept once; by half a pixel it's another)
        let at = |x: f32, y: f32| -> [[f32; 5]; 6] { std::array::from_fn(|i| { let o = 1.0 + i as f32 * 2.5; [x - o, y - o + 6.0, 300.0 + 2.0 * o, 180.0 + 2.0 * o, 18.0 + o] }) };
        let col = Color::from_rgba(0.0, 0.0, 0.0, 0.2).unwrap();
        for (turn, (x, y, kept)) in [(40.25f32, 30.5f32, 3usize), (40.25, 30.5, 4), (47.25, 33.5, 4), (140.25, 230.5, 4), (20.25, 16.5, 4), (40.75, 30.5, 4), (40.75, 30.5, 5), (41.75, 91.5, 5)].into_iter().enumerate() {
            let layers = at(x, y);
            let hides = Hidden::rect([x as i32 + 20, y as i32 + 20, x as i32 + 280, y as i32 + 160]);
            let (mut a, mut b) = (ground(7 + turn), ground(7 + turn));
            let was = a.clone();
            exact(|| { for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); } });
            for yy in y as usize + 20..y as usize + 160 { let (i, j) = ((yy * 600 + x as usize + 20) * 4, (yy * 600 + x as usize + 280) * 4); a.data_mut()[i..j].copy_from_slice(&was.data()[i..j]); }
            exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, col, Some(&hides)));
            assert!(a.data() == b.data(), "moved, turn {turn}");
            assert_eq!(stacks_kept().0, kept, "moved, turn {turn}");
        }
        // (half off the canvas's top or bottom it's the same stack still: a tall piece that scrolls)
        for (turn, y) in [-29.5f32, -100.5, 400.5, 330.5, -160.5].into_iter().enumerate() {
            let layers = at(40.25, y);
            let (mut a, mut b) = (ground(7 + turn), ground(7 + turn));
            exact(|| { for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); } });
            exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, col, None));
            assert!(a.data() == b.data(), "off the canvas, turn {turn}");
            assert_eq!(stacks_kept().0, 5, "off the canvas, turn {turn}");
        }
        // (off its side it's another: fewer of its pixels are there)
        for turn in 0..3 {
            let layers = at(-39.75, 30.5);
            let (mut a, mut b) = (ground(7), ground(7));
            exact(|| { for l in &layers { Painter::pill_plain(&mut a.as_mut(), l[0], l[1], l[2], l[3], l[4], col); } });
            exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, col, None));
            assert!(a.data() == b.data(), "off the side, turn {turn}");
            assert_eq!(stacks_kept().0, 5 + usize::from(turn >= 1), "off the side, turn {turn}");
        }
        // (a straight side's rows are kept once: far fewer rows kept than the stack is tall)
        STACKS.with(|s| for e in s.borrow().iter() { let e = e.1.borrow(); assert!(e.uniq.len() * 2 < e.rows.len().max(1) || e.rows.len() < 120, "{} rows kept of {}", e.uniq.len(), e.rows.len()); });
        // (let go when they haven't been used for a while)
        assert!(!stacks_rest_at(std::time::Instant::now()));
        assert!(stacks_rest_at(std::time::Instant::now() + std::time::Duration::from_secs(11)));
        assert_eq!(stacks_kept(), (0, 0));
    }

    /// what a solid card hides needn't be laid under it: a shadow's layers with their middle left
    /// out where the card says it overwrites, then the card, are the same picture as all of it
    #[test]
    fn what_a_solid_card_hides_is_left_out() {
        let ground = |w: u32, h: u32| { let mut p = Pixmap::new(w, h).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = ((i * 7) % 256) as u32; d[3] = a as u8; d[0] = (((i * 13) % 256) as u32 * a / 255) as u8; d[1] = (((i * 29) % 256) as u32 * a / 255) as u8; d[2] = (((i * 3) % 256) as u32 * a / 255) as u8; } p };
        let shade = Color::from_rgba(0.0, 0.0, 0.0, 0.035).unwrap();
        let line = Color::from_rgba(1.0, 1.0, 1.0, 0.22).unwrap();
        let mut hid = 0;
        for (x, y, w, h, r, bw, fa) in [(40.0f32, 30.0f32, 420.0f32, 300.0f32, 26.0f32, 1.0f32, 1.0f32), (40.5, 30.25, 333.3, 250.0, 26.0, 2.0, 1.0), (40.0, 30.0, 420.0, 300.0, 26.0, 0.0, 1.0), (40.0, 30.0, 420.0, 300.0, 26.0, 1.0, 0.94), (40.0, 30.0, 60.0, 44.0, 26.0, 1.0, 1.0)] {
            let fill = Color::from_rgba(0.08, 0.08, 0.09, fa).unwrap();
            let layers: [[f32; 5]; 6] = std::array::from_fn(|i| { let o = 1.0 + i as f32 * 2.5; [x - o, y - o + 6.0, w + 2.0 * o, h + 2.0 * o, r + o] });
            let (mut a, mut b) = (ground(520, 400), ground(520, 400));
            exact(|| Painter::pills_stacked(&mut a.as_mut(), &layers, shade, None));
            Painter::outlined(&mut a.as_mut(), x, y, w, h, r, fill, bw, line);
            let hides = Painter::outlined_hides(&b.as_mut(), x, y, w, h, r, fill, bw, line);
            if fa < 1.0 { assert!(hides.is_none(), "a see-through fill hides nothing"); }
            hid += hides.is_some() as usize;
            exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, shade, hides.as_ref()));
            Painter::outlined(&mut b.as_mut(), x, y, w, h, r, fill, bw, line);
            assert!(a.data() == b.data(), "{w}x{h} line {bw} fill {fa}");
        }
        assert!(hid >= 3, "{hid}");
    }

    /// the same under Liquid glass with no glass to make the card of (Islands over its forest):
    /// the card is filled plainly with the light on its rim, and hides what a solid card hides
    #[test]
    fn a_solid_card_with_the_light_on_it_hides_too() {
        let ground = |w: u32, h: u32| { let mut p = Pixmap::new(w, h).unwrap(); for (i, d) in p.data_mut().chunks_exact_mut(4).enumerate() { let a = ((i * 7) % 256) as u32; d[3] = a as u8; d[0] = (((i * 13) % 256) as u32 * a / 255) as u8; d[1] = (((i * 5) % 256) as u32 * a / 255) as u8; d[2] = (((i * 29) % 256) as u32 * a / 255) as u8; } p };
        let shade = Color::from_rgba(0.0, 0.0, 0.0, 0.035).unwrap();
        let line = Color::from_rgba(1.0, 1.0, 1.0, 0.22).unwrap();
        assert!(!crate::finish::glass_live());
        GLASSY.with(|b| b.set(true));
        let mut hid = 0;
        for (x, y, w, h, r, bw, fa) in [(40.0f32, 30.0f32, 420.0f32, 300.0f32, 26.0f32, 1.0f32, 1.0f32), (40.5, 30.25, 333.3, 250.0, 26.0, 2.0, 1.0), (40.0, 30.0, 420.0, 300.0, 26.0, 0.0, 1.0), (40.0, 30.0, 420.0, 300.0, 26.0, 1.0, 0.6), (40.0, 30.0, 420.0, 40.0, 14.0, 1.0, 1.0)] {
            let fill = Color::from_rgba(0.08, 0.08, 0.09, fa).unwrap();
            let layers: [[f32; 5]; 6] = std::array::from_fn(|i| { let o = 1.0 + i as f32 * 2.5; [x - o, y - o + 6.0, w + 2.0 * o, h + 2.0 * o, r + o] });
            let (mut a, mut b) = (ground(520, 400), ground(520, 400));
            exact(|| Painter::pills_stacked(&mut a.as_mut(), &layers, shade, None));
            Painter::outlined(&mut a.as_mut(), x, y, w, h, r, fill, bw, line);
            let hides = Painter::outlined_hides(&b.as_mut(), x, y, w, h, r, fill, bw, line);
            if fa < 1.0 || h < 56.0 { assert!(hides.is_none(), "{w}x{h} fill {fa} hides nothing"); }
            hid += hides.is_some() as usize;
            exact(|| Painter::pills_stacked(&mut b.as_mut(), &layers, shade, hides.as_ref()));
            Painter::outlined(&mut b.as_mut(), x, y, w, h, r, fill, bw, line);
            let same = a.data() == b.data();
            if !same { GLASSY.with(|b| b.set(false)); }
            assert!(same, "{w}x{h} line {bw} fill {fa}");
        }
        GLASSY.with(|b| b.set(false));
        assert!(hid >= 3, "{hid}");
    }

    #[test]
    fn a_flat_fill_writes_every_whole_pixel() {
        for n in [0usize, 3, 4, 5, 8, 12, 36, 37, 4000, 4003] {
            let mut v = vec![9u8; n];
            fill4(&mut v, [1, 2, 3, 4]);
            for (i, b) in v.iter().enumerate() { assert_eq!(*b, if i < n & !3 { [1, 2, 3, 4][i % 4] } else { 9 }, "{n} at {i}"); }
        }
    }
}

#[cfg(test)]
mod blit_test {
    // (a picture laid on another by hand is what tiny-skia makes of it, a shade more or less at most)
    #[test]
    fn laid_as_tiny_skia_lays_it() {
        let make = |w: u32, h: u32, seed: u32| { let mut p = tiny_skia::Pixmap::new(w, h).unwrap(); let mut r = seed; for q in p.data_mut().chunks_exact_mut(4) { r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); let a = match r >> 29 { 0 => 0, 1 => 255, _ => (r >> 16) as u8 }; for c in 0..3 { q[c] = ((r >> (c * 7)) as u8 as u32 * a as u32 / 255) as u8; } q[3] = a; } p };
        let (under, top) = (make(90, 60, 3), make(50, 40, 9));
        for (x, y) in [(0, 0), (12, 7), (-9, -5), (70, 45), (200, 3)] {
            let (mut a, mut b) = (under.clone(), under.clone());
            super::blit_over(&mut a.as_mut(), &top, x, y, None);
            b.draw_pixmap(x, y, top.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            assert!(a.data().iter().zip(b.data()).all(|(a, b)| a.abs_diff(*b) <= 2), "at {x}, {y}");
        }
        // (big enough to be done in parts: the same)
        let (under, top) = (make(1100, 900, 5), make(1000, 803, 11));
        for (x, y) in [(0, 0), (31, 50), (-40, -21), (200, 300)] {
            let (mut a, mut b) = (under.clone(), under.clone());
            super::blit_over(&mut a.as_mut(), &top, x, y, None);
            b.draw_pixmap(x, y, top.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            assert!(a.data().iter().zip(b.data()).all(|(a, b)| a.abs_diff(*b) <= 2), "big, at {x}, {y}");
        }
    }
}

#[cfg(test)]
mod logo_keep_test {
    /// a logo's picture kept and read back: the same picture, the same measures; one the font
    /// hasn't: said so; a file cut short: not taken
    #[test]
    fn kept_logo_reads_back() {
        let dir = std::env::temp_dir().join(format!("monolith-logo-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let font = dir.join("font.ttf");
        std::fs::write(&font, b"not a font, only a file with a size and a date").unwrap();
        let font = font.to_str().unwrap();
        // (kept under HOME: a scratch one for this test)
        let home = std::env::var("HOME").unwrap_or_default();
        if !(home.starts_with("/tmp/") || home.contains("scratch")) { eprintln!("skipped: HOME isn't a scratch one"); return; }
        let m = super::Metrics { xmin: -2, ymin: 3, width: 4, height: 3, advance_width: 5.5, advance_height: 0.0, bounds: fontdue::OutlineBounds { xmin: -1.5, ymin: 2.5, width: 3.75, height: 2.25 } };
        let bits: Vec<u8> = (0..12).map(|i| i * 20).collect();
        super::logo_keep(font, 'x', 18.0, Some(&(m, bits.clone())), Some((0.8, -0.2)));
        let (g, line) = super::logo_kept(font, 'x', 18.0).expect("kept");
        let (m2, b2) = g.expect("a picture");
        assert_eq!((m2.xmin, m2.ymin, m2.width, m2.height), (-2, 3, 4, 3));
        assert_eq!((m2.advance_width, m2.bounds.xmin, m2.bounds.width, m2.bounds.height), (5.5, -1.5, 3.75, 2.25));
        assert_eq!(b2, bits);
        assert_eq!(line, Some((0.8, -0.2)));
        assert!(super::logo_kept(font, 'x', 19.0).is_none(), "another size: not kept");
        super::logo_keep(font, 'y', 18.0, None, None);
        assert!(matches!(super::logo_kept(font, 'y', 18.0), Some((None, None))), "the font hasn't it: said so");
        let file = super::logo_file(font, 'x', 18.0).unwrap();
        let whole = std::fs::read(&file).unwrap();
        std::fs::write(&file, &whole[..whole.len() - 3]).unwrap();
        assert!(super::logo_kept(font, 'x', 18.0).is_none(), "cut short: not taken");
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod still_test {
    /// a menu opened at the pointer: whole inside its own box all the way in and out (Drop moved
    /// it up out of its box, so its top was cut off), growing out of the side the pointer is at
    #[test]
    fn a_menu_at_the_pointer_grows_out_of_it_and_is_never_cut() {
        use super::{anim_box, anim_dx, from_point, still_apply, Anim};
        // (which part of the menu the pointer is at)
        assert_eq!(from_point(100.0, 100.0, 100.0, 100.0, 280.0, 400.0), Anim::From(0));
        assert_eq!(from_point(700.0, 500.0, 420.0, 100.0, 280.0, 400.0), Anim::From(8));
        assert_eq!(from_point(240.0, 90.0, 100.0, 100.0, 280.0, 400.0), Anim::From(1));
        assert_eq!(from_point(100.0, 700.0, 100.0, 300.0, 280.0, 400.0), Anim::From(6));
        let (w, h) = (60u32, 80u32);
        // (a picture with a solid rim all round: any of it cut off shows as a side without its rim)
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 0..h { for x in 0..w { if x < 2 || y < 2 || x >= w - 2 || y >= h - 2 { let i = ((y * w + x) * 4) as usize; src[i..i + 4].copy_from_slice(&[255, 255, 255, 255]); } } }
        for at in 0..9u8 {
            for step in 0..=10 {
                let t = step as f32 / 10.0;
                let (sx, sy, dy) = anim_box(Anim::From(at), t, 1.0, h as f32);
                let dx = anim_dx(Anim::From(at), t, w as f32);
                // (its box at t: inside the surface, and the side at the pointer where it always is)
                let (bw, bh) = (w as f32 * sx, h as f32 * sy);
                let (x0, y0) = ((w as f32 - bw) / 2.0 + dx, (h as f32 - bh) / 2.0 + dy);
                assert!(x0 >= -0.01 && y0 >= -0.01 && x0 + bw <= w as f32 + 0.01 && y0 + bh <= h as f32 + 0.01, "at {at} t {t}: {x0} {y0} {bw} {bh}");
                match at % 3 { 0 => assert!(x0.abs() < 0.01), 2 => assert!((x0 + bw - w as f32).abs() < 0.01), _ => assert!((x0 + bw / 2.0 - w as f32 / 2.0).abs() < 0.01) }
                match at / 3 { 0 => assert!(y0.abs() < 0.01), 2 => assert!((y0 + bh - h as f32).abs() < 0.01), _ => assert!((y0 + bh / 2.0 - h as f32 / 2.0).abs() < 0.01) }
                // (drawn: all four rims are there, none pushed out of the picture)
                let mut dst = vec![0u8; src.len()];
                still_apply(&src, &mut dst, w, h, t, 1.0, Anim::From(at), 1.0);
                let lit = |x: u32, y: u32| dst[((y * w + x) * 4 + 3) as usize] > 0;
                let (row, col) = (|y: u32| (0..w).any(|x| lit(x, y)), |x: u32| (0..h).any(|y| lit(x, y)));
                let (top, bottom) = ((0..h).find(|&y| row(y)).unwrap(), (0..h).rev().find(|&y| row(y)).unwrap());
                let (left, right) = ((0..w).find(|&x| col(x)).unwrap(), (0..w).rev().find(|&x| col(x)).unwrap());
                // (a rim is a full line of the box's own length, not a stump of the two sides)
                let full_row = |y: u32| (left..=right).all(|x| lit(x, y));
                let full_col = |x: u32| (top..=bottom).all(|y| lit(x, y));
                assert!(full_row(top) && full_row(bottom) && full_col(left) && full_col(right), "at {at} t {t}: a rim is missing");
            }
            // (all the way in: the picture itself)
            let mut dst = vec![0u8; src.len()];
            still_apply(&src, &mut dst, w, h, 1.0, 1.0, Anim::From(at), 1.0);
            assert!(dst == src);
        }
        // (and what it replaced: at the start its top rim is out of the picture)
        let mut dst = vec![0u8; src.len()];
        still_apply(&src, &mut dst, w, h, 0.0, 1.0, Anim::Drop, 1.0);
        let top_row_full = (0..w).all(|x| dst[(x * 4 + 3) as usize] > 0);
        // (the upper third: its bottom rim, moved up by 40 of 80, is just above the middle)
        let any_full_row = (0..h / 3).any(|y| (0..w).all(|x| dst[((y * w + x) * 4 + 3) as usize] > 0));
        assert!(!top_row_full && !any_full_row);
    }
    // cargo test --release still_frame -- --nocapture: an animation frame of a Settings-sized menu
    #[test]
    fn still_frame() {
        let (w, h) = (1160u32, 860u32);
        let src: Vec<u8> = (0..w * h * 4).map(|i| (i % 251) as u8).collect();
        let mut dst = vec![0u8; src.len()];
        for anim in [super::Anim::Zoom, super::Anim::Fade, super::Anim::Slide] {
            let t = std::time::Instant::now();
            for i in 0..50 { super::still_apply(&src, &mut dst, w, h, i as f32 / 50.0, i as f32 / 50.0, anim, 1.0); }
            eprintln!("{anim:?} frame: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 50.0);
        }
        // (fully open, a plain copy: every byte as it was)
        super::still_apply(&src, &mut dst, w, h, 1.0, 1.0, super::Anim::Fade, 1.0);
        assert!(dst.iter().zip(&src).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 1));
    }
}

/// A change on a menu that's open (a row lit under the pointer, a switch thrown, a page turned)
/// shown as a short fade from what was there to what is, as the shell's own little animations did
/// it everywhere; not while scrolling, typing or dragging, which stay at once.
#[derive(Default)]
pub struct Fade {
    /// what the menu shows (or is fading to)
    shown: Vec<u8>,
    /// fading: what it showed before, since when, and the rows that differ
    from: Option<(Vec<u8>, std::time::Instant, usize, usize)>,
    changed: Option<std::time::Instant>,
}

// the pointer's last doing: moved over things (when), or pressed / scrolled after
static HOVERED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// the pointer moved (true) or pressed, let go or scrolled (false)
pub fn pointer_hovered(moved: bool) { *HOVERED.lock().unwrap_or_else(|e| e.into_inner()) = moved.then(std::time::Instant::now); }
/// a change now is the pointer moving over things (a highlight): shown at once, never faded. The
/// fade trailed the pointer, the highlight a beat behind it, slower still at a slower animation speed
fn hover_change() -> bool { HOVERED.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed().as_millis() < 250) }

/// how long such a fade takes (ms): 140 over the animation speed, 70 to 300
pub fn fade_ms() -> f32 { anim_prefs().1 }

fn mix_rows(a: &[u8], b: &[u8], out: &mut [u8], k: u32) {
    // (a whole pixel at once: two bytes a multiply)
    let ik = 256 - k;
    for ((o, x), y) in out.chunks_exact_mut(4).zip(a.chunks_exact(4)).zip(b.chunks_exact(4)) {
        let (p, q) = (u32::from_ne_bytes([x[0], x[1], x[2], x[3]]), u32::from_ne_bytes([y[0], y[1], y[2], y[3]]));
        let lo = (((p & 0x00ff_00ff) * ik + (q & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff;
        let hi = ((((p >> 8) & 0x00ff_00ff) * ik + ((q >> 8) & 0x00ff_00ff) * k)) & 0xff00_ff00;
        o.copy_from_slice(&(lo | hi).to_ne_bytes());
    }
}

impl Fade {
    pub fn reset(&mut self) { self.shown.clear(); self.from = None; }
    /// what it shows now (the last picture given to it)
    pub fn shown(&self) -> &[u8] { &self.shown }

    fn blend(&self, canvas: &mut [u8], row: usize, ms: f32) -> bool {
        let Some((from, at, y0, y1)) = &self.from else { return false };
        let t = at.elapsed().as_secs_f32() * 1000.0 / ms.max(1.0);
        canvas.copy_from_slice(&self.shown);
        if t >= 1.0 { return false; }
        // (eased out: quick at first, settling)
        let e = 1.0 - (1.0 - t) * (1.0 - t);
        let (a, z) = (y0 * row, (y1 * row).min(canvas.len()));
        mix_rows(&from[a..z], &self.shown[a..z], &mut canvas[a..z], (e * 256.0) as u32);
        true
    }

    /// an animation frame while a fade runs: the canvas filled with it. None: no fade running
    /// (draw the menu); else whether another frame is wanted
    pub fn frame(&mut self, canvas: &mut [u8], w: usize, ms: f32) -> Option<bool> {
        // (a carried menu's recipe being worked out, finish::carry_probe: the menu itself is
        // wanted, over the plain copy; see `present`)
        if crate::finish::carry_capturing() { return None; }
        if self.from.is_none() || self.shown.len() != canvas.len() { return None; }
        let more = self.blend(canvas, w * 4, ms);
        if !more { self.from = None; }
        Some(more)
    }

    /// the menu freshly drawn into `canvas`: shown, fading there from what it showed if it
    /// changed and `allow` (animations on, not scrolling or typing). Whether another frame is wanted
    pub fn present(&mut self, canvas: &mut [u8], w: usize, allow: bool, ms: f32) -> bool {
        // (a carried menu's recipe being worked out: these two draws are looked at, not shown.
        // Taken for a change, the draw over black was faded to from what the menu showed, so it
        // came back as that picture, wallpaper and all, when the pointer had rested a quarter of
        // a second before the menu was picked up: carried, the menu had the wallpaper in it twice,
        // washed out and far too bright. And the draw over white was left as "what it shows", to
        // fade from when the menu was put down)
        if crate::finish::carry_capturing() { return false; }
        let row = w * 4;
        if row == 0 || self.shown.len() != canvas.len() { self.shown = canvas.to_vec(); self.from = None; return false; }
        if self.shown == canvas {
            // (nothing new: a fade under way goes on)
            let more = self.blend(canvas, row, ms);
            if !more { self.from = None; }
            return more;
        }
        // (one change after another, a slider dragged, a pointer run down a list: at once; a
        // fade each would trail behind)
        let busy = self.changed.is_some_and(|t| t.elapsed().as_millis() < 160);
        self.changed = Some(std::time::Instant::now());
        if !allow || busy || hover_change() { self.shown.copy_from_slice(canvas); self.from = None; return false; }
        // the rows that differ
        let rows = canvas.len() / row;
        let y0 = (0..rows).find(|y| canvas[y * row..(y + 1) * row] != self.shown[y * row..(y + 1) * row]).unwrap_or(0);
        let y1 = (0..rows).rev().find(|y| canvas[y * row..(y + 1) * row] != self.shown[y * row..(y + 1) * row]).map_or(rows, |y| y + 1);
        // what's on screen now (mid-fade: the blend as it stands) is where this one starts
        let mut now = self.shown.clone();
        let (mut a, mut z) = (y0, y1);
        if let Some((_, _, p0, p1)) = &self.from { let mut tmp = vec![0u8; canvas.len()]; self.blend(&mut tmp, row, ms); now = tmp; a = a.min(*p0); z = z.max(*p1); }
        self.shown.copy_from_slice(canvas);
        self.from = Some((now, std::time::Instant::now(), a, z));
        self.blend(canvas, row, ms)
    }
}

#[cfg(test)]
mod fade_test {
    // a change fades from what was shown to what is; one arriving right after another shows at once
    #[test]
    fn fade_steps() {
        let (w, h) = (8usize, 4usize);
        let a = vec![10u8; w * h * 4];
        let mut b = a.clone();
        for v in b[w * 4..2 * w * 4].iter_mut() { *v = 210; }   // (the second row changes)
        let mut f = super::Fade::default();
        let mut canvas = a.clone();
        assert!(!f.present(&mut canvas, w, true, 100.0));        // first picture: shown as it is
        let mut canvas = b.clone();
        assert!(f.present(&mut canvas, w, true, 100.0));         // a change: fading
        assert!(canvas[w * 4] < 120, "starts near what was shown, not at the new picture");
        assert_eq!(canvas[0], 10, "rows that didn't change stay as they are");
        std::thread::sleep(std::time::Duration::from_millis(120));
        let mut canvas = vec![0u8; w * h * 4];
        assert_eq!(f.frame(&mut canvas, w, 100.0), Some(false)); // done: the new picture
        assert_eq!(canvas, b);
        // another change at once after: no fade
        let mut canvas = a.clone();
        assert!(!f.present(&mut canvas, w, true, 100.0));
        assert_eq!(canvas, a);
    }

    // a carried glass menu's recipe is worked out from two draws nobody sees (finish::carry_probe):
    // they come back as drawn, and what the menu shows is still what it showed
    #[test]
    fn probe_draws_are_not_faded() {
        let (w, h) = (8usize, 4usize);
        let shown = vec![150u8; w * h * 4];
        let mut f = super::Fade::default();
        f.present(&mut shown.clone(), w, true, 100.0);
        std::thread::sleep(std::time::Duration::from_millis(300));   // (the pointer at rest: a change would fade)
        crate::finish::carry_probe(1);
        let mut black = vec![0u8; w * h * 4];
        let more = f.present(&mut black, w, true, 100.0);
        let mut again = vec![7u8; w * h * 4];
        let framed = f.frame(&mut again, w, 100.0);
        crate::finish::carry_probe(0);
        assert!(!more && black.iter().all(|v| *v == 0), "the draw over black comes back as drawn");
        assert_eq!(framed, None);
        assert_eq!(f.shown(), &shown[..], "what the menu shows is untouched");
        // (and without a probe the same change does fade: the test tests something)
        let mut black = vec![0u8; w * h * 4];
        assert!(f.present(&mut black, w, true, 100.0));
        assert!(black[0] > 100);
    }
}

/// whether menus open the Dynamic way (out of their module of the bar)
pub fn menu_dynamic() -> bool { crate::settings::get("theme.menuAnim").as_str() == Some("dynamic") }

/// how stiff the Dynamic spring is coming and going: the opening/closing speeds times the
/// animation speed, 0.4 to 1.5 (as the shell's dynFastIn/Out)
pub fn dyn_fast() -> (f32, f32) {
    let v = crate::prefs::load();
    let t = &v["theme"];
    let speed = t["animSpeed"].as_f64().unwrap_or(1.0).max(0.2) as f32;
    let f = |k: &str| (t[k].as_f64().unwrap_or(1.0).clamp(0.25, 4.0) as f32 * speed).clamp(0.4, 1.5);
    (f("menuInSpeed"), f("menuOutSpeed"))
}

/// a frame of a menu growing out of its module (dynmenu.rs): a rounded box (x, y, w, h, corner
/// r, in the cleared canvas' pixels) filled with the menu's colour at `ca`, and over it the menu's
/// picture (`still`, sw × sh), its top-left corner in the box's, at `ck`; cut to the box
pub fn dyn_frame(canvas: &mut [u8], cw: usize, ch: usize, still: &[u8], sw: usize, sh: usize, x: f32, y: f32, w: f32, h: f32, r: f32, fill: [u8; 4], ca: f32, ck: f32) {
    if w <= 0.0 || h <= 0.0 || ca <= 0.0 || still.len() < sw * sh * 4 || canvas.len() < cw * ch * 4 { return; }
    let (hx, hy) = (w / 2.0, h / 2.0);
    let (mx, my) = (x + hx, y + hy);
    let r = r.max(0.0).min(hx).min(hy);
    let sdf = |px: f32, py: f32| -> f32 {
        let (qx, qy) = ((px - mx).abs() - (hx - r), (py - my).abs() - (hy - r));
        let (ox, oy) = (qx.max(0.0), qy.max(0.0));
        (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
    };
    let (ox, oy) = (x.round() as i64, y.round() as i64);
    let (y0, y1) = ((y.floor() as i64).max(0), ((y + h).ceil() as i64).min(ch as i64));
    let (x0, x1) = ((x.floor() as i64).max(0), ((x + w).ceil() as i64).min(cw as i64));
    let (kc, ka) = ((ck.clamp(0.0, 1.0) * 256.0) as u32, (ca.clamp(0.0, 1.0) * 256.0) as u32);
    let fillp = u32::from_ne_bytes(fill);
    // one pixel: the fill and the picture mixed, then as solid as the shape is (and its edge)
    let px_of = |sx: i64, sy: i64, cov: u32| -> u32 {
        let p = if sx >= 0 && sy >= 0 && (sx as usize) < sw && (sy as usize) < sh && kc > 0 {
            let i = (sy as usize * sw + sx as usize) * 4;
            let q = u32::from_ne_bytes([still[i], still[i + 1], still[i + 2], still[i + 3]]);
            if kc >= 256 { q } else {
                let ik = 256 - kc;
                ((((fillp & 0x00ff_00ff) * ik + (q & 0x00ff_00ff) * kc) >> 8) & 0x00ff_00ff) | ((((fillp >> 8) & 0x00ff_00ff) * ik + ((q >> 8) & 0x00ff_00ff) * kc) & 0xff00_ff00)
            }
        } else { fillp };
        let a = ka * cov >> 8;
        if a >= 256 { p } else { (((p & 0x00ff_00ff) * a >> 8) & 0x00ff_00ff) | ((((p >> 8) & 0x00ff_00ff) * a) & 0xff00_ff00) }
    };
    for py in y0..y1 {
        let yc = py as f32 + 0.5;
        let row = &mut canvas[py as usize * cw * 4..(py as usize + 1) * cw * 4];
        let mut l = x0;
        while l < x1 {
            let d = sdf(l as f32 + 0.5, yc);
            if d <= -0.5 { break; }
            let cov = ((0.5 - d).clamp(0.0, 1.0) * 256.0) as u32;
            if cov > 0 { row[l as usize * 4..l as usize * 4 + 4].copy_from_slice(&px_of(l - ox, py - oy, cov).to_ne_bytes()); }
            l += 1;
        }
        let mut rr = x1 - 1;
        while rr >= l {
            let d = sdf(rr as f32 + 0.5, yc);
            if d <= -0.5 { break; }
            let cov = ((0.5 - d).clamp(0.0, 1.0) * 256.0) as u32;
            if cov > 0 { row[rr as usize * 4..rr as usize * 4 + 4].copy_from_slice(&px_of(rr - ox, py - oy, cov).to_ne_bytes()); }
            rr -= 1;
        }
        if l > rr { continue; }
        // (the inside: the picture's own row copied when it's all there, else pixel by pixel)
        let sy = py - oy;
        let whole = ka >= 256 && kc >= 256 && sy >= 0 && (sy as usize) < sh && l - ox >= 0 && ((rr - ox) as usize) < sw;
        if whole {
            let a = (sy as usize * sw + (l - ox) as usize) * 4;
            let n = (rr - l + 1) as usize * 4;
            row[l as usize * 4..l as usize * 4 + n].copy_from_slice(&still[a..a + n]);
        } else {
            for px in l..=rr { row[px as usize * 4..px as usize * 4 + 4].copy_from_slice(&px_of(px - ox, sy, 256).to_ne_bytes()); }
        }
    }
}

#[cfg(test)]
mod curve_test {
    // the shell's curves: ends where they should, enter fast then settling, exit slow then going
    #[test]
    fn curves() {
        for c in [super::ENTER, super::EXIT, super::STANDARD, super::OUT_CUBIC] {
            assert!(super::curve(c, 0.0).abs() < 0.01 && (super::curve(c, 1.0) - 1.0).abs() < 0.01);
        }
        assert!(super::curve(super::ENTER, 0.2) > 0.7, "enter is most of the way there early");
        assert!(super::curve(super::EXIT, 0.5) < 0.2, "exit gathers first");
        assert!((0..=100).any(|i| super::curve(super::SPRING, i as f32 / 100.0) > 1.0), "the spring curve goes a touch past");
        let mut t = super::Tween::at(0.0);
        t.go(10.0, 0.05, super::STANDARD);
        assert!(t.moving());
        std::thread::sleep(std::time::Duration::from_millis(70));
        assert!(!t.moving() && t.now() == 10.0);
        // (asked about the same moment, where it is and whether it's moving agree)
        let when = std::time::Instant::now() - std::time::Duration::from_millis(60);
        assert!(t.moving_at(when) && t.now_at(when) < 10.0);
        // (turned round, it sets off from where it was at that moment)
        let was = t.now_at(when);
        t.go_at(0.0, 0.05, super::STANDARD, when);
        assert!(t.now_at(when) == was);
    }
}

/// a scrolled list's place: where it's going (`to`) and where it's drawn (`now`), gliding there
/// after a wheel's notch (about a fifth of a second), at once after a touchpad (which follows the fingers exactly), as the
/// shell's ui/SmoothWheel.qml
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide { pub to: f32, from: f32, at: Option<std::time::Instant>, secs: f32 }
impl Glide {
    pub fn now(&self) -> f32 {
        let Some(at) = self.at else { return self.to };
        let t = at.elapsed().as_secs_f32() / self.secs.max(0.001);
        if t >= 1.0 { self.to } else { self.from + (self.to - self.from) * (1.0 - (1.0 - t).powi(3)) }
    }
    pub fn moving(&self) -> bool { self.at.is_some_and(|a| a.elapsed().as_secs_f32() < self.secs) }
    /// moved by `d` (kept within lo..hi); a notch glides there, a touchpad's move is there at once
    pub fn by(&mut self, d: f32, glide: bool, lo: f32, hi: f32) { let to = (self.to + d).clamp(lo, hi.max(lo)); self.go(to, glide); }
    /// to `to`, gliding or at once
    pub fn go(&mut self, to: f32, glide: bool) {
        // (long enough that notch after notch runs on as one movement, not a step and a stop each)
        if glide && anim_speed() > 0.0 { *self = Glide { to, from: self.now(), at: Some(std::time::Instant::now()), secs: ms(220.0).max(0.001) }; }
        else { *self = Glide { to, from: to, at: None, secs: 0.0 }; }
    }
}

/// a wheel or touchpad's scroll: how far (logical px) and whether it was a wheel's notch. A notch
/// (in 120ths: niri gives those, older compositors whole steps) is 110 px × Menu scroll speed; a
/// touchpad moves exactly as far as it says
pub fn wheel_px(a: &smithay_client_toolkit::seat::pointer::AxisScroll) -> (f32, bool) {
    let notches = if a.value120 != 0 { a.value120 as f32 / 120.0 } else { a.discrete as f32 };
    if notches != 0.0 { (notches * notch_px(), true) } else { (a.absolute as f32, false) }
}

/// how far one whole notch of a wheel goes
pub fn notch_px() -> f32 { 110.0 * scroll_speed() }

/// Settings → Menus → Menu scroll speed (read again at most once a second)
fn scroll_speed() -> f32 {
    use std::sync::Mutex;
    static C: Mutex<Option<(std::time::Instant, f32)>> = Mutex::new(None);
    let mut g = C.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, v)) = *g { if t.elapsed().as_secs() < 1 { return v; } }
    let v = crate::settings::get("menus.scrollSpeed").as_f64().unwrap_or(1.6).clamp(0.1, 5.0) as f32;
    *g = Some((std::time::Instant::now(), v));
    v
}

// ── Windows → Borders: Monolith's own windows follow it (their outer line) ──
static EDGES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// whether windows have borders (niri's layout border, or Hyprland's): Monolith's windows then
/// have their outer line too
pub fn edges() -> bool { EDGES.load(std::sync::atomic::Ordering::Relaxed) }
/// read again from the compositor's config (at the start, and when Borders is switched)
pub fn edges_load() {
    let specs: Vec<String> = ["layout/border|on", "layout/border|off", "layout/border|width"].iter().map(|x| x.to_string()).collect();
    let m = crate::prefs::niri_read(&specs);
    if m.is_empty() { return; }
    let has = |k: &str| m.get(k).is_some_and(|x| !x.is_null());
    let on = has("layout/border|on") || (!has("layout/border|off") && has("layout/border|width"));
    EDGES.store(on, std::sync::atomic::Ordering::Relaxed);
    if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("edges: borders {}", if on { "on" } else { "off" }); }
}
/// a window's outer line: its colour, or with Borders off the window's own fill (no line)
pub fn rim(edge: Color, body: Color) -> Color { if edges() { edge } else { body } }

// ── The Fluid style's bubbles and the pointer: each bubble is a blob of jelly on a spring. The
// pointer going through pushes it along (harder the faster it goes: slowly, hardly at all), and it
// swings back and forth until it settles; pointed at, it leans out towards the pointer a little.
// One simulation carried on from frame to frame (a new push adds to the swing it's in: nothing
// starts over, nothing jumps) ──

/// the pointer over a menu: its surface and where it's been lately (logical x, y, its speed
/// smoothed, when)
struct Ptr { surface: u32, trail: std::collections::VecDeque<(f32, f32, f32, f32, std::time::Instant)> }
static PTR: std::sync::Mutex<Option<Ptr>> = std::sync::Mutex::new(None);
thread_local! {
    /// the menu being drawn now: its surface, scale, and where its canvas is on the surface
    static PTR_CTX: std::cell::Cell<Option<(u32, f32, f32, f32)>> = const { std::cell::Cell::new(None) };
    /// the bubbles' springs: (canvas, a bubble's column and size) → those bubbles, each by its row
    static JIGS: std::cell::RefCell<std::collections::HashMap<(u32, u32, i32, i32, i32), Vec<Spring>>> = std::cell::RefCell::new(Default::default());
}

/// the pointer moved on a menu's surface (logical position); how fast it's going (logical px a second)
pub fn pointer_at(surface: u32, x: f32, y: f32) -> f32 {
    let now = std::time::Instant::now();
    let mut g = PTR.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|p| p.surface != surface) { *g = Some(Ptr { surface, trail: Default::default() }); }
    let Some(p) = g.as_mut() else { return 0.0 };
    let (vx, vy) = match p.trail.back() {
        Some(&(lx, ly, lvx, lvy, at)) => {
            let dt = now.duration_since(at).as_secs_f32();
            if dt > 0.2 { (0.0, 0.0) } else {
                // (smoothed over about 25 ms: a mouse reporting a thousand times a second moves a
                // pixel at a time, each report alone says a wild speed)
                let dt = dt.max(0.0005);
                let k = 1.0 - (-dt / 0.025).exp();
                (lvx + ((x - lx) / dt - lvx) * k, lvy + ((y - ly) / dt - lvy) * k)
            }
        }
        None => (0.0, 0.0),
    };
    p.trail.push_back((x, y, vx, vy, now));
    while p.trail.len() > 400 || p.trail.front().is_some_and(|t| now.duration_since(t.4).as_millis() > 400 && p.trail.len() > 1) { p.trail.pop_front(); }
    vx.hypot(vy)
}
/// it left that surface
pub fn pointer_gone(surface: u32) {
    let mut g = PTR.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_some_and(|p| p.surface == surface) { *g = None; }
}
/// the menu on this surface is drawn until the returned value goes (its bubbles feel the pointer)
/// (`at`: where the canvas's top left is on the surface, logical)
pub struct PtrCtx(Option<(u32, f32, f32, f32)>);
impl Drop for PtrCtx { fn drop(&mut self) { PTR_CTX.with(|c| c.set(self.0)); } }
/// the same menu, a part of it drawn `dx` (logical) further in than its canvas says
pub fn pointer_in(dx: f32) -> PtrCtx { PtrCtx(PTR_CTX.with(|c| { let was = c.get(); c.set(was.map(|(i, k, x, y)| (i, k, x + dx, y))); was })) }
pub fn pointer_ctx(surface: u32, scale: f32, at: (f32, f32)) -> PtrCtx { PtrCtx(PTR_CTX.with(|c| c.replace(Some((surface, scale, at.0, at.1))))) }

/// a bubble somewhere is still swinging or leaning: its menu is drawn again with the next frame
/// a pointer button is held on a menu (see jiggle_for)
pub static PTR_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn jiggling() -> bool {
    if !look().blobs || !animations_on() { return false; }
    JIGS.with(|j| j.borrow().values().flatten().any(|s| s.active && s.last.elapsed().as_millis() < 250))
}

/// how fast it swings (times a second) and how soon it settles (0: never, 1: without swinging)
const JIG_HZ: f32 = 2.5;
const JIG_ZETA: f32 = 0.2;
/// the pointer's push: px/s² at 2200 px a second, growing with the speed's square
const JIG_PUSH: f32 = 2100.0;

/// one bubble's spring: its row, how far it's pushed aside and how fast that changes, its wobble
/// round the outline the same, how much it leans to the pointer and where, where it was pushed
struct Spring { y: f32, d: (f32, f32), v: (f32, f32), q: f32, vq: f32, hs: f32, hp: (f32, f32), cp: (f32, f32), last: std::time::Instant, active: bool }

/// a bubble's shape off its rest as it's drawn now: pushed aside by `d` (px), wobbling by `q`,
/// pushed at (cx, cy) from its middle, leaning `hs` (0..1) towards (hx, hy)
#[derive(Clone, Copy, Default, Debug)]
pub struct Jig { d: (f32, f32), q: f32, cx: f32, cy: f32, hs: f32, hx: f32, hy: f32 }

impl Jig {
    /// how far out past its box it can reach now (px)
    fn out(&self, amp: f32) -> f32 { self.d.0.hypot(self.d.1) + self.q.abs() + amp * 0.7 * self.hs }
    /// the outline's point (px, py from the middle, outward nx, ny, `th` round it) moved out (+) or in
    #[allow(clippy::too_many_arguments)]
    fn push(&self, px: f32, py: f32, nx: f32, ny: f32, th: f32, w: f32, h: f32, amp: f32) -> f32 {
        let sigma = 0.32 * w.min(h) + 14.0;
        let mut off = 0.0;
        if self.d.0 != 0.0 || self.d.1 != 0.0 || self.q != 0.0 {
            let g = (-((px - self.cx).powi(2) + (py - self.cy).powi(2)) / (sigma * sigma)).exp();
            // (the side it's pushed towards out, the side it's pushed from in, most where it was pushed)
            off += (0.55 + 0.45 * g) * (nx * self.d.0 + ny * self.d.1);
            // (and a wobble round the whole of it)
            off += self.q * (3.0 * th + self.cx * 0.01).sin();
        }
        if self.hs > 0.003 {
            // (pointed at: it swells out towards the pointer, as a drop to a finger)
            let g = (-((px - self.hx).powi(2) + (py - self.hy).powi(2)) / (sigma * sigma * 0.8)).exp();
            off += amp * 1.6 * g * self.hs;
        }
        off
    }
}

/// the bubble about to be drawn in the box (canvas px): its spring moved on to now (pushed by
/// where the pointer went since it was last drawn), and its shape from that
fn jiggle_for(cw: u32, ch: u32, x: f32, y: f32, w: f32, h: f32) -> Jig {
    if !animations_on() { return Jig::default(); }
    let now = std::time::Instant::now();
    let (mx, my) = (x + w / 2.0, y + h / 2.0);
    let ctx = PTR_CTX.with(|c| c.get());
    let sc = ctx.map_or(1.0, |c| c.1);
    let max_a = (w.min(h) * 0.12).clamp(4.0, 14.0 * sc);
    let key = (cw, ch, (x / 4.0).round() as i32, (w / 4.0).round() as i32, (h / 4.0).round() as i32);
    JIGS.with(|j| {
        let mut m = j.borrow_mut();
        // (the ones not drawn in a while let go of)
        if m.len() > 96 { m.retain(|_, l| { l.retain(|s| s.last.elapsed().as_secs_f32() < 3.0); !l.is_empty() }); }
        let list = m.entry(key).or_default();
        // (its own spring: the one in this column nearest its row, so a page scrolling takes its
        // bubbles' swing along)
        let at = list.iter().enumerate().filter(|(_, s)| (s.y - y).abs() < h * 0.5 + 2.0).min_by(|a, b| (a.1.y - y).abs().total_cmp(&(b.1.y - y).abs())).map(|(i, _)| i);
        let at = at.unwrap_or_else(|| { list.push(Spring { y, d: (0.0, 0.0), v: (0.0, 0.0), q: 0.0, vq: 0.0, hs: 0.0, hp: (0.0, 0.0), cp: (0.0, 0.0), last: now, active: false }); list.len() - 1 });
        let st = &mut list[at];
        st.y = y;
        let since = now.duration_since(st.last).as_secs_f32();
        // (not drawn for a while: at rest again, nothing to catch up on)
        if since > 0.4 { (st.d, st.v, st.q, st.vq, st.hs) = ((0.0, 0.0), (0.0, 0.0), 0.0, 0.0, 0.0); }
        let dt = since.min(0.1);
        // the pointer since then: pushed along wherever it went through the bubble
        let mut ptr_now: Option<(f32, f32)> = None;
        let (mut ix, mut iy, mut hit) = (0.0f32, 0.0f32, None::<(f32, f32)>);
        // (not while a button is held, something dragged or a slider moved: the bubbles under it
        // keep still. One that leans or swings is another shape each frame, worked out again
        // each time, every card the pointer is over: what's dragged then came along in jerks)
        if let Some((surface, _, ax, ay)) = ctx.filter(|_| !PTR_DOWN.load(std::sync::atomic::Ordering::Relaxed)) {
            let g = PTR.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = g.as_ref().filter(|p| p.surface == surface) {
                let near = 8.0 * sc;
                let mut before: Option<std::time::Instant> = None;
                for &(lx, ly, vx, vy, t) in p.trail.iter() {
                    let prev = before.replace(t);
                    if t <= st.last || since > 0.4 { continue; }
                    let (px, py) = ((lx - ax) * sc, (ly - ay) * sc);
                    if px < x - near || px > x + w + near || py < y - near || py > y + h + near { continue; }
                    let seg = prev.map_or(0.004, |b| t.duration_since(b).as_secs_f32()).min(0.03);
                    let speed = vx.hypot(vy);
                    let k = JIG_PUSH * sc * (speed / 2200.0).min(2.5) / 2200.0 * seg;
                    ix += vx * k; iy += vy * k;
                    hit = Some((px - mx, py - my));
                }
                ptr_now = p.trail.back().map(|t| ((t.0 - ax) * sc, (t.1 - ay) * sc));
            }
        }
        let w0 = JIG_HZ * std::f32::consts::TAU;
        if let Some(c) = hit {
            let push = ix.hypot(iy);
            // (where it's pushed: there at once when it was still, else gliding over to there)
            let still = st.d.0.hypot(st.d.1) + st.v.0.hypot(st.v.1) / w0 < 0.3;
            st.cp = if still { c } else { (st.cp.0 + (c.0 - st.cp.0) * 0.35, st.cp.1 + (c.1 - st.cp.1) * 0.35) };
            st.v.0 += ix; st.v.1 += iy;
            st.vq += 0.45 * push;
            // (never flung further than it can go)
            let top = max_a * w0 * 1.25;
            let sp = st.v.0.hypot(st.v.1);
            if sp > top { st.v.0 *= top / sp; st.v.1 *= top / sp; }
            st.vq = st.vq.clamp(-top * 0.4, top * 0.4);
        }
        // the springs moved on to now, in steps of 3 ms at most
        let inside = ptr_now.is_some_and(|(px, py)| px > x && px < x + w && py > y && py < y + h);
        let (kk, cc) = (w0 * w0, 2.0 * JIG_ZETA * w0);
        let wq = w0 * 1.37;
        let (kq, cq) = (wq * wq, 2.0 * JIG_ZETA * 1.2 * wq);
        let steps = (dt / 0.003).ceil().max(1.0) as usize;
        let hstep = dt / steps as f32;
        for _ in 0..steps {
            st.v.0 += (-kk * st.d.0 - cc * st.v.0) * hstep;
            st.v.1 += (-kk * st.d.1 - cc * st.v.1) * hstep;
            st.d.0 += st.v.0 * hstep;
            st.d.1 += st.v.1 * hstep;
            st.vq += (-kq * st.q - cq * st.vq) * hstep;
            st.q += st.vq * hstep;
        }
        // (a button held: what was swinging comes to rest in a moment, not after its own second
        // and a half; until it has, the bubble is worked out again each frame)
        let held = PTR_DOWN.load(std::sync::atomic::Ordering::Relaxed);
        if held {
            let k = (-dt / 0.045).exp();
            st.d = (st.d.0 * k, st.d.1 * k); st.v = (st.v.0 * k, st.v.1 * k); st.q *= k; st.vq *= k; st.hs *= k;
            if st.hs < 0.03 { st.hs = 0.0; }
        }
        // the lean towards the pointer: eased in and out, following it smoothly
        let target = if inside { 1.0 } else { 0.0 };
        if let (true, Some((px, py))) = (inside, ptr_now) {
            let to = (px - mx, py - my);
            if st.hs < 0.02 { st.hp = to; } else { let k = 1.0 - (-dt / 0.07).exp(); st.hp = (st.hp.0 + (to.0 - st.hp.0) * k, st.hp.1 + (to.1 - st.hp.1) * k); }
        }
        st.hs += (target - st.hs) * (1.0 - (-dt / 0.14).exp());
        if (st.hs - target).abs() < 0.004 { st.hs = target; }
        st.last = now;
        let energy = st.d.0.hypot(st.d.1) + st.v.0.hypot(st.v.1) / w0 + st.q.abs() + st.vq.abs() / wq;
        let following = inside && ptr_now.is_some_and(|(px, py)| (st.hp.0 - (px - mx)).hypot(st.hp.1 - (py - my)) > 0.4);
        st.active = energy > 0.12 || st.hs != target || following;
        if !st.active && energy <= 0.12 { (st.d, st.v, st.q, st.vq) = ((0.0, 0.0), (0.0, 0.0), 0.0, 0.0); }
        // (as far as it can go and no further, without a hard stop: eased off towards that)
        let len = st.d.0.hypot(st.d.1);
        let soft = if len > 0.001 { max_a * (len / max_a).tanh() / len } else { 1.0 };
        let q = (max_a * 0.4) * (st.q / (max_a * 0.4)).tanh();
        Jig { d: (st.d.0 * soft, st.d.1 * soft), q, cx: st.cp.0, cy: st.cp.1, hs: st.hs, hx: st.hp.0, hy: st.hp.1 }
    })
}

#[cfg(test)]
mod jig_tests {
    use super::*;

    /// whole-window copies come from memory that's kept between draws, and what's taken is never
    /// what the last one left in it
    #[test]
    fn copies_use_kept_memory_again() {
        let src = vec![7u8; 300_000];
        let a = Buf::of(&src);
        assert!(a[..] == src[..]);
        let at = a.as_ptr();
        drop(a);
        assert_eq!(bufs_kept(), 1);
        let z = Buf::zeroed(200_000);
        assert_eq!(z.as_ptr(), at, "the kept one, used again");
        assert!(z.len() == 200_000 && z.iter().all(|b| *b == 0), "and cleared");
        drop(z);
        // (a small one isn't worth keeping)
        drop(Buf::of(&[1, 2, 3]));
        assert_eq!(bufs_kept(), 1);
    }

    /// a continuous corner's measure, remembered: the number the three powers give, to the bit
    #[test]
    fn a_remembered_corner_is_the_same_number() {
        let mut seed = 3u32;
        let mut next = || { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 8) as f32 / 16_777_216.0 };
        for _ in 0..20_000 {
            let (ox, oy, n) = (next() * 1.2, next() * 1.2, 2.0 + (next() * 8.0).floor() * 0.25);
            let want = (ox.powf(n) + oy.powf(n)).powf(1.0 / n);
            // (asked twice: worked out, then remembered)
            assert_eq!(corner_root(ox, oy, n).to_bits(), want.to_bits());
            assert_eq!(corner_root(ox, oy, n).to_bits(), want.to_bits());
        }
    }
    /// a bubble pushed aside by more and less, wobbling, and one pointed at
    /// how long a bubble takes to work out (cargo test --release blob_timing -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn blob_timing() {
        for (w, h) in [(850.0f32, 240.0f32), (860.0, 70.0), (250.0, 700.0)] {
            let (bw, bh) = (w as i32 + 12, h as i32 + 12);
            let col = Color::from_rgba8(30, 28, 44, 255);
            let t = std::time::Instant::now();
            for i in 0..100 { let _ = blob_make(6.0, 6.0, w, h, [20.0; 4], 3.3, i as f32 * 0.0625, &Jig::default(), col, Color::WHITE, true, bw, bh, 9, 4, 8); }
            let whole = t.elapsed().as_secs_f64() * 10.0;
            let t = std::time::Instant::now();
            for i in 0..100 {
                let path = blob_path(6.0, 6.0, w, h, [20.0; 4], 3.3, i as f32 * 0.0625, &Jig::default()).unwrap();
                let mut m = tiny_skia::Mask::new(bw as u32, bh as u32).unwrap();
                m.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
            }
            eprintln!("bubble {w}x{h}: {:.2} ms, of which one outline's fill {:.2} ms", whole, t.elapsed().as_secs_f64() * 10.0);
        }
    }

    #[test]
    #[ignore]
    fn jiggle_frames() {
        let out = std::env::var("JIG_OUT").unwrap_or_else(|_| "/tmp/jig.png".into());
        let (cw, ch) = (1300u32, 420u32);
        let mut pm = tiny_skia::Pixmap::new(cw, ch).unwrap();
        pm.fill(Color::from_rgba8(19, 18, 31, 255));
        let frames: [Jig; 6] = [
            Jig::default(),
            Jig { d: (12.0, 0.0), q: 2.0, cx: -170.0, ..Default::default() },
            Jig { d: (-7.0, 0.0), q: -3.0, cx: -170.0, ..Default::default() },
            Jig { d: (4.0, 3.0), q: 2.0, cx: -170.0, ..Default::default() },
            Jig { d: (0.0, -9.0), q: 1.0, cy: 70.0, ..Default::default() },
            Jig { hs: 1.0, hx: 60.0, hy: -40.0, ..Default::default() },
        ];
        for (i, jig) in frames.iter().enumerate() {
            let (x, y) = (30.0 + (i % 3) as f32 * 420.0, 30.0 + (i / 3) as f32 * 200.0);
            let (w, h) = (360.0, 150.0);
            let path = blob_path(x, y, w, h, [40.0; 4], 3.3, 0.0, jig).unwrap();
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(Color::from_rgba8(49, 45, 75, 255));
            paint.anti_alias = true;
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            let r = tiny_skia::Rect::from_xywh(x, y, w, h).unwrap();
            let mut st = tiny_skia::Paint::default();
            st.set_color(Color::from_rgba8(140, 130, 200, 120));
            pm.stroke_path(&tiny_skia::PathBuilder::from_rect(r), &st, &tiny_skia::Stroke::default(), tiny_skia::Transform::identity(), None);
        }
        pm.save_png(&out).unwrap();
    }

    /// the pointer swept fast through a bubble: it swings, never jumps from one frame to the next
    /// (a second sweep in the middle of the swing included), and comes to rest
    #[test]
    fn jiggle_is_smooth() {
        if !animations_on() { return; }
        let _ctx = pointer_ctx(77, 1.0, (0.0, 0.0));
        let (x, y, w, h) = (100.0, 100.0, 360.0, 150.0);
        let sweep = |from: f32, to: f32| { for i in 0..=20 { pointer_at(77, from + (to - from) * i as f32 / 20.0, 175.0); std::thread::sleep(std::time::Duration::from_millis(2)); } };
        let _ = jiggle_for(1000, 600, x, y, w, h);
        sweep(60.0, 500.0);
        let (mut peak, mut jump, mut last) = (0.0f32, 0.0f32, jiggle_for(1000, 600, x, y, w, h));
        for i in 0..420 {
            std::thread::sleep(std::time::Duration::from_millis(4));
            if i == 40 { sweep(500.0, 60.0); }
            let j = jiggle_for(1000, 600, x, y, w, h);
            // (a frame after a sweep is 40 ms on: more moved in it)
            if i != 40 { jump = jump.max((j.d.0 - last.d.0).hypot(j.d.1 - last.d.1)); }
            peak = peak.max(j.d.0.hypot(j.d.1));
            last = j;
        }
        pointer_gone(77);
        assert!(peak > 3.0, "a fast sweep moves it: {peak}");
        assert!(peak <= 14.5, "never past its reach: {peak}");
        assert!(jump < 2.5, "no jump between frames 4 ms apart: {jump}");
        let rest = last.d.0.hypot(last.d.1) + last.q.abs();
        assert!(rest < 0.6, "at rest a second and a half on: {rest} (peak {peak}, biggest step {jump})");
    }
}

/// Effects → Transparency: things may be see-through (Liquid glass always is)
pub fn see_through() -> bool {
    let v = crate::settings::current();
    // (Accessibility → Reduce transparency: solid panels; Liquid glass stays glass, only frostier)
    look().liquid || (v["theme"]["transparency"].as_bool() != Some(false) && v["theme"]["a11y"]["solid"].as_bool() != Some(true))
}
/// Effects → Blur behind panels on (and something can be seen through)
/// a picture known by a few hundred of its dots, not by where it lies in memory: the next song's
/// cover can come at the place of one let go, and its blurred ground stayed the old song's
pub fn pic_key(a: &Pixmap) -> usize { a.data().iter().step_by(a.data().len() / 397 + 1).fold(a.width() as usize, |k, b| (k ^ *b as usize).wrapping_mul(0x100_0000_01b3)) }
pub fn blur_on() -> bool { crate::settings::current()["theme"]["blur"].as_bool() == Some(true) && see_through() }


#[cfg(test)]
mod text_font_test {
    use super::*;

    /// Material's and Fluid's own font, which Monolith installs: its letters came out empty, and
    /// on a system with no font of yours set every word in the shell was blank
    #[test]
    /// a family that comes as one variable file has its heavier weights as files beside it
    /// (titles were as thin as the text in Google Sans Flex), and they are heavier
    #[test]
    fn a_weight_has_its_own_file() {
        let ink = |f: &Font| f.rasterize('H', 40.0).1.iter().map(|v| *v as u32).sum::<u32>();
        for file in ["GoogleSansFlex.ttf", "Lora-Variable.ttf", "PlayfairDisplay.ttf", "SpaceGrotesk-Variable.ttf"] {
            let path = format!("{}/../../fonts/{file}", env!("CARGO_MANIFEST_DIR"));
            let plain = load(&path).expect("the font");
            let black = weight_cut(&path, "black").expect("its Black");
            let semi = weight_cut(&path, "demibold").expect("its SemiBold");
            assert!(weight_cut(&path, "medium").is_some());
            assert!(ink(&load(&black).unwrap()) > ink(&load(&semi).unwrap()), "{file}");
            assert!(ink(&load(&semi).unwrap()) > ink(&plain), "{file}");
        }
        // (a font with no such file keeps its own)
        assert!(weight_cut(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/Roboto-Regular.ttf"), "black").is_none());
    }

    #[test]
    fn only_drawn_characters_are_looked_for_elsewhere() {
        // (emoji too: outside the emoji list they came out as boxes; not a skin-tone mark)
        assert!(spare_worth('→') && spare_worth('日') && spare_worth('é') && spare_worth('😀') && spare_worth('🎉'));
        assert!(!spare_worth(' ') && !spare_worth('a') && !spare_worth('\u{200d}') && !spare_worth('\u{fe0f}') && !spare_worth('\u{1f3fb}') && !spare_worth('\u{e0067}'));
    }

    #[test]
    fn the_styles_own_font_is_written_with() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/GoogleSansFlex.ttf");
        if !std::path::Path::new(path).exists() { return; }
        let f = load(path).expect("Google Sans Flex wasn't read");
        assert!(draws(&f), "Google Sans Flex is read, but its letters draw nothing");
        assert!(writes(path));
        let (m, _) = f.rasterize('a', 24.0);
        assert!(m.width > 6 && m.height > 6, "an 'a' of Google Sans Flex at 24 px is {} x {}", m.width, m.height);
    }

    /// a font whose letters still draw nothing is passed over for one that writes
    #[test]
    fn a_font_with_empty_letters_is_not_written_with() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fonts/GoogleSansFlex.ttf");
        let Ok(bytes) = std::fs::read(path) else { return };
        // (as the reader takes it by itself: every letter named, none drawn)
        let raw = Font::from_vec(bytes).unwrap();
        assert!(names_letters(&raw) && !draws(&raw));
    }

    /// every font of this system: the ones that name letters yet draw none (run by hand, --ignored --nocapture)
    #[test]
    #[ignore]
    fn survey_of_fonts_that_draw_nothing() {
        let out = std::process::Command::new("fc-list").args([":", "file"]).output().unwrap();
        let (mut all, mut named, mut blank) = (0, 0, Vec::new());
        for l in String::from_utf8_lossy(&out.stdout).lines() {
            let f = l.trim().trim_end_matches(':');
            all += 1;
            let Some(font) = load(f) else { continue };
            if !"aZ0".chars().all(|c| font.lookup_glyph_index(c) != 0) { continue; }
            named += 1;
            if !draws(&font) { blank.push(f.to_string()); }
        }
        println!("{all} files, {named} with letters, {} of those draw nothing:", blank.len());
        for b in blank { println!("  {b}"); }
    }

    #[test]
    fn a_font_that_cannot_be_read_is_not_written_with() {
        // (not a font at all, and a Type 1 one when the system has it)
        let junk = std::env::temp_dir().join("monolith-not-a-font.t1");
        std::fs::write(&junk, b"%!PS-AdobeFont-1.0: Nothing 1.0\n").unwrap();
        assert!(!writes(junk.to_str().unwrap()));
        let _ = std::fs::remove_file(&junk);
        assert!(!writes("/nonexistent/font.ttf"));
        // (the icon font has no letters: not a text font either)
        let icons = std::env::temp_dir().join("monolith-icons-test.ttf");
        std::fs::write(&icons, &include_bytes!("../fonts/MonolithSymbols-Rounded.ttf")[..]).unwrap();
        assert!(!writes(icons.to_str().unwrap()));
        let _ = std::fs::remove_file(&icons);
    }

    #[test]
    fn marks_you_cannot_see_take_no_room() {
        // (a chat app wraps names in direction marks (U+2068, U+2069), a name such as "shadoww (#general, chat)" was drawn
        // with an empty box for each one)
        if any_text_font().is_none() { return; }
        let mut p = Painter::new();
        let plain = p.width("shadoww (#general, chat)", 14.0);
        let marked = p.width("\u{2068}shadoww\u{2069} (\u{2068}#general\u{2069}, \u{2068}chat\u{2069})\u{200b}\u{feff}\u{1b}", 14.0);
        assert!((plain - marked).abs() < 0.01, "{plain} against {marked}");
        for ch in ['\u{2068}', '\u{2069}', '\u{200e}', '\u{202a}', '\u{1b}', '\u{7f}', '\u{fe0f}'] { assert!(unseen(ch), "{:x}", ch as u32); }
        for ch in ['a', ' ', '\t', '\n', 'é', '★', '—'] { assert!(!unseen(ch), "{:x}", ch as u32); }
    }

    #[test]
    fn a_font_asked_for_by_any_name_ends_in_one_that_writes() {
        // (only where there are fonts at all: a build machine may have none)
        if any_text_font().is_none() { return; }
        for weight in ["medium", "black", "demibold"] {
            let f = text_font_file("No Such Font Family 12345", weight).expect("fonts are installed, yet none was picked");
            assert!(writes(&f), "{f} was picked but can't be written with");
        }
    }
}

#[cfg(test)]
mod motion_test {
    #[test]
    fn spring_settles_at_one() {
        for z in [0.3f32, 0.7, 1.0] {
            // (with no settings file intensity reads 1)
            let end = super::spring(3.0, 4.0, z);
            assert!((end - 1.0).abs() < 0.01, "damping {z}: ends at {end}");
            assert!(super::spring(0.0, 4.0, z).abs() < 1e-4);
        }
    }
}


/// Logos the shell draws itself (the logos' font has none for them): one char of Unicode's
/// private plane 16 each, drawn here the size and place the font's own logos are (a box `px`
/// square, a fifth of it under the line).
pub const LOGO_EXHERBO: char = '\u{10fe00}';
pub const LOGO_MODOS: char = '\u{10fe01}';

/// one of the shell's own logos at `px`, as the font would give it: how it sits, and its
/// coverage (a byte a pixel)
fn own_logo(ch: char, px: f32) -> Option<(Metrics, Vec<u8>)> {
    use tiny_skia::{BlendMode, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
    if ch != LOGO_EXHERBO && ch != LOGO_MODOS { return None; }
    let n = px.round().max(4.0) as u32;
    let mut pm = Pixmap::new(n, n)?;
    let t = Transform::from_scale(n as f32 / 100.0, n as f32 / 100.0);
    let mut ink = Paint::default(); ink.set_color(Color::WHITE); ink.anti_alias = true;
    let mut cut = Paint::default(); cut.set_color(Color::WHITE); cut.anti_alias = true; cut.blend_mode = BlendMode::DestinationOut;
    let oval = |cx: f32, cy: f32, rx: f32, ry: f32| Rect::from_ltrb(cx - rx, cy - ry, cx + rx, cy + ry).and_then(PathBuilder::from_oval);
    let shape = |pts: &[(f32, f32)]| { let mut b = PathBuilder::new(); b.move_to(pts[0].0, pts[0].1); for q in &pts[1..] { b.line_to(q.0, q.1); } b.close(); b.finish() };
    if ch == LOGO_MODOS {
        // modOS's M in a hexagon with its corners open (logos/os/modos.svg's lines, a little
        // stouter: at a bar's size they'd be hairs)
        let t = Transform::from_scale(n as f32 / 1226.0, n as f32 / 1226.0).pre_translate(-155.0, -154.0);
        let line = tiny_skia::Stroke { width: 118.0, ..Default::default() };
        for l in [&[(598.0f32, 316.0f32), (768.0, 217.0), (938.0, 316.0)], &[(1236.0, 640.0), (1236.0, 490.0), (1106.0, 414.0)], &[(1236.0, 894.0), (1236.0, 1044.0), (1106.0, 1120.0)],
            &[(598.0, 1218.0), (768.0, 1317.0), (938.0, 1218.0)], &[(430.0, 1120.0), (300.0, 1044.0), (300.0, 894.0)], &[(300.0, 640.0), (300.0, 490.0), (430.0, 414.0)]] {
            let mut b = PathBuilder::new(); b.move_to(l[0].0, l[0].1); for q in &l[1..] { b.line_to(q.0, q.1); }
            if let Some(p) = b.finish() { pm.stroke_path(&p, &ink, &line, t, None); }
        }
        if let Some(p) = shape(&[(472.0, 604.0), (640.0, 508.0), (768.0, 740.0), (896.0, 508.0), (1064.0, 604.0), (1064.0, 938.0), (914.0, 1024.0), (914.0, 738.0), (768.0, 1000.0), (622.0, 738.0), (622.0, 1024.0), (472.0, 938.0)]) {
            pm.fill_path(&p, &ink, FillRule::Winding, t, None);
        }
        return Some(as_glyph(px, n, &pm));
    }
    // Exherbo's zebrapig, head on: a pig's head with a zebra's stripes
    let mut lay = |path: Option<tiny_skia::Path>, paint: &Paint| { if let Some(p) = path { pm.fill_path(&p, paint, FillRule::Winding, t, None); } };
    // the ears, then the head over them
    for k in [1.0f32, -1.0] { let x = |v: f32| 50.0 + k * v; lay(shape(&[(x(-45.0), 9.0), (x(-10.0), 23.0), (x(-35.0), 46.0)]), &ink); }
    lay(oval(50.0, 56.0, 37.0, 35.0), &ink);
    // the stripes: one down the brow, two beside it, two in from each cheek
    lay(shape(&[(45.0, 18.0), (55.0, 18.0), (51.5, 43.0), (48.5, 43.0)]), &cut);
    for k in [1.0f32, -1.0] {
        let x = |v: f32| 50.0 + k * v;
        lay(shape(&[(x(-22.0), 22.0), (x(-13.0), 21.0), (x(-12.0), 40.0)]), &cut);
        lay(shape(&[(x(-40.0), 50.0), (x(-40.0), 60.0), (x(-22.0), 58.0)]), &cut);
        lay(shape(&[(x(-38.0), 66.0), (x(-34.0), 76.0), (x(-21.0), 69.0)]), &cut);
        // an eye
        lay(oval(x(-16.0), 49.0, 5.0, 5.5), &cut);
    }
    // the snout: a ring, and its nostrils
    lay(oval(50.0, 70.0, 19.0, 13.5), &cut);
    lay(oval(50.0, 70.0, 14.5, 9.5), &ink);
    for k in [1.0f32, -1.0] { lay(oval(50.0 + k * 6.0, 70.0, 3.0, 4.0), &cut); }
    Some(as_glyph(px, n, &pm))
}
/// a drawing as the font would give it: a box `px` square, a fifth of it under the line
fn as_glyph(px: f32, n: u32, pm: &tiny_skia::Pixmap) -> (Metrics, Vec<u8>) {
    let cover: Vec<u8> = pm.data().chunks_exact(4).map(|c| c[3]).collect();
    let low = -(px * 0.2).round();
    (Metrics { xmin: 0, ymin: low as i32, width: n as usize, height: n as usize, advance_width: px, advance_height: 0.0,
        bounds: fontdue::OutlineBounds { xmin: 0.0, ymin: low, width: n as f32, height: n as f32 } }, cover)
}

#[cfg(test)]
mod own_logo_test {
    /// MONO_LOGO_OUT=dir: the logo written there as PNGs at a few sizes, to look at
    #[test]
    fn its_own_logos_are_drawn_like_a_font_logo() {
        for (logo, name) in [(super::LOGO_EXHERBO, "exherbo"), (super::LOGO_MODOS, "modos")] { for px in [14.0f32, 24.0, 28.0, 64.0, 200.0] {
            let (m, cover) = super::own_logo(logo, px).expect("drawn");
            assert_eq!((m.width, m.height), (px.round() as usize, px.round() as usize));
            assert_eq!(cover.len(), m.width * m.height);
            let inked = cover.iter().filter(|&&c| c > 128).count() as f32 / cover.len() as f32;
            assert!((0.2..0.7).contains(&inked), "{px}: {inked}");
            if let Some(dir) = std::env::var_os("MONO_LOGO_OUT") {
                let mut pm = tiny_skia::Pixmap::new(m.width as u32, m.height as u32).unwrap();
                for (i, c) in cover.iter().enumerate() { pm.data_mut()[i * 4..i * 4 + 4].copy_from_slice(&[*c, *c, *c, 255]); }
                pm.save_png(std::path::Path::new(&dir).join(format!("{name}-{px}.png"))).unwrap();
            }
        } }
        assert!(super::own_logo('\u{f30d}', 24.0).is_none());
    }
}

// ── scratch pictures: a frame's layers, kept between frames ──

thread_local! {
    /// pictures handed back (each the size it was), and when one was last asked for
    static SCRATCH: std::cell::RefCell<(Vec<Pixmap>, Option<std::time::Instant>)> = const { std::cell::RefCell::new((Vec::new(), None)) };
}

/// a layer for this frame, cleared: one of the same size handed back before, else a new one.
/// Made new each frame, a panel-sized one was mapped and unmapped by the allocator every frame
/// (hundreds of page faults a frame, per layer: #42). Back to the pool when it's dropped
pub struct Scratch(Option<Pixmap>);
impl std::ops::Deref for Scratch { type Target = Pixmap; fn deref(&self) -> &Pixmap { self.0.as_ref().expect("scratch") } }
impl std::ops::DerefMut for Scratch { fn deref_mut(&mut self) -> &mut Pixmap { self.0.as_mut().expect("scratch") } }
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            SCRATCH.with(|s| { let mut s = s.borrow_mut(); s.0.push(p); while s.0.len() > 6 { s.0.remove(0); } });
        }
    }
}
pub fn scratch(w: u32, h: u32) -> Option<Scratch> {
    let found = SCRATCH.with(|s| {
        let mut s = s.borrow_mut();
        s.1 = Some(std::time::Instant::now());
        let i = s.0.iter().rposition(|p| p.width() == w && p.height() == h)?;
        Some(s.0.swap_remove(i))
    });
    match found {
        Some(mut p) => { p.data_mut().fill(0); Some(Scratch(Some(p))) }
        None => Pixmap::new(w, h).map(|p| Scratch(Some(p))),
    }
}
/// the pool let go once nothing's asked for one for a few seconds (asked once a second)
pub fn scratch_idle() {
    let freed = SCRATCH.with(|s| {
        let mut s = s.borrow_mut();
        if s.0.is_empty() || s.1.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3)) { return false; }
        s.0.clear();
        true
    });
    if freed {
        #[cfg(target_env = "gnu")]
        unsafe { libc::malloc_trim(0); }
    }
}

#[cfg(test)]
mod spare_font_test {
    use super::*;
    /// one asked for many letters reads their font once, and says the same font for all of them
    #[test]
    fn a_word_takes_one_font() {
        let (found, fonts) = find_spares(&['→', 'Н', 'а', 'с', 'т', 'р', 'о', 'й', 'к', 'и'], &[], &[]);
        if fonts.is_empty() { return; }
        assert_eq!(found.len(), 10);
        let word: std::collections::HashSet<_> = found.iter().filter(|f| f.0.is_alphabetic()).map(|f| f.1.clone()).collect();
        assert_eq!(word.len(), 1, "{found:?}");
    }
    /// the ring round a picked tile leaves the tile there, under Fluid's bubbles too
    #[test]
    fn a_ring_keeps_what_it_goes_round() {
        BUBBLY.with(|b| b.set(true));
        let mut p = tiny_skia::Pixmap::new(400, 300).unwrap();
        p.fill(Color::from_rgba8(10, 20, 30, 255));
        let mut pm = p.as_mut();
        Painter::pill_plain(&mut pm, 160.0, 120.0, 40.0, 30.0, 0.0, Color::WHITE);
        Painter::outlined(&mut pm, 100.0, 80.0, 160.0, 120.0, 14.0, Color::TRANSPARENT, 2.0, Color::from_rgba8(200, 0, 0, 255));
        BUBBLY.with(|b| b.set(false));
        assert_eq!(p.pixel(180, 135).unwrap().red(), 255, "what's inside");
        assert_eq!((p.pixel(130, 100).unwrap().red(), p.pixel(130, 100).unwrap().alpha()), (10, 255), "the tile");
        assert_eq!(p.pixel(20, 20).unwrap().green(), 20);
        assert!((90..115).any(|x| p.pixel(x, 140).unwrap().red() > 120), "the ring itself");
    }
    /// a letter read on its own comes out as the text fonts' reader draws it: the same box, the
    /// same step, and a picture a dot's shade apart at most here and there
    #[test]
    fn a_letter_alone_matches_the_whole_font() {
        let Some(file) = font_file("DejaVu Sans").or_else(|| font_file("sans")) else { return };
        if !file.ends_with(".ttf") && !file.ends_with(".otf") { return; }
        let (Some(whole), Some(lazy)) = (load(&file), SpareFont::read(&file)) else { return };
        for ch in ['a', 'g', 'W', '8', '@', 'é'] {
            if whole.lookup_glyph_index(ch) == 0 { continue; }
            assert!(lazy.has(ch), "{ch}");
            for px in [11.0f32, 14.0, 22.5, 48.0] {
                let (m, bits) = whole.rasterize(ch, px);
                let (lm, lbits) = lazy.rasterize(ch, px).expect("a picture");
                assert!((m.advance_width - lm.advance_width).abs() < 0.01, "{ch} {px}: step {} against {}", m.advance_width, lm.advance_width);
                assert!((m.xmin - lm.xmin).abs() <= 1 && (m.ymin - lm.ymin).abs() <= 1, "{ch} {px}: box at {},{} against {},{}", m.xmin, m.ymin, lm.xmin, lm.ymin);
                assert!((m.width as i64 - lm.width as i64).abs() <= 1 && (m.height as i64 - lm.height as i64).abs() <= 1, "{ch} {px}: {}x{} against {}x{}", m.width, m.height, lm.width, lm.height);
                assert_eq!(lbits.len(), lm.width * lm.height);
                // (as much ink in both: the letter is as heavy)
                let (a, b) = (bits.iter().map(|v| *v as f64).sum::<f64>(), lbits.iter().map(|v| *v as f64).sum::<f64>());
                assert!((a - b).abs() <= a * 0.04 + 255.0, "{ch} {px}: ink {a} against {b}");
                if (m.width, m.height, m.xmin, m.ymin) == (lm.width, lm.height, lm.xmin, lm.ymin) {
                    let off = bits.iter().zip(&lbits).map(|(x, y)| (*x as i32 - *y as i32).abs() as f64).sum::<f64>() / bits.len().max(1) as f64;
                    assert!(off < 6.0, "{ch} {px}: {off} apart a dot");
                }
            }
        }
        assert!(!lazy.has('\u{10FFFD}') && lazy.rasterize('\u{10FFFD}', 14.0).is_none());
        // (a space: no picture, the same step)
        let (sm, sb) = lazy.rasterize(' ', 14.0).expect("a space");
        assert!(sb.is_empty() && sm.width == 0 && (sm.advance_width - whole.advance(' ', 14.0)).abs() < 0.01);
        assert!((lazy.advance('M', 100.0) - whole.advance('M', 100.0)).abs() < 0.01);
        let (l, w) = (lazy.line().unwrap(), whole.horizontal_line_metrics(100.0).unwrap());
        assert!((l.0 - w.ascent / 100.0).abs() < 0.001 && (l.1 - w.descent / 100.0).abs() < 0.001, "line {l:?} against {} {}", w.ascent / 100.0, w.descent / 100.0);
    }
    /// the fonts on this computer that are read letter by letter (thousands of glyphs) write as
    /// they did read whole: the digits and letters of a clock at its sizes (MONOLITH_FONT_FILES:
    /// the files to try, one a line; else a Nerd Font fontconfig knows)
    #[test]
    fn big_fonts_write_as_before() {
        let files: Vec<String> = match std::env::var("MONOLITH_FONT_FILES") {
            Ok(l) => l.lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
            Err(_) => ["JetBrainsMono Nerd Font", "Symbols Nerd Font Mono"].iter().filter_map(|n| font_file(n)).collect(),
        };
        for file in files {
            let Some(OwnFont::Lazy(lazy)) = OwnFont::read(&file) else { continue };
            let Some(whole) = load(&file).filter(draws) else { continue };
            let (l, w) = (lazy.line().unwrap(), whole.horizontal_line_metrics(100.0).unwrap());
            assert!((l.0 - w.ascent / 100.0).abs() < 0.001 && (l.1 - w.descent / 100.0).abs() < 0.001, "{file}: line {l:?} against {} {}", w.ascent / 100.0, w.descent / 100.0);
            let (mut worst, mut moved, mut which) = (0.0f64, 0, (' ', 0.0f32));
            for ch in "0123456789:AMPamp gWy.,-".chars() {
                for px in [13.0f32, 16.0, 28.0, 64.0, 120.0] {
                    let (m, bits) = whole.rasterize(ch, px);
                    let (lm, lbits) = lazy.rasterize(ch, px).expect("the letter");
                    assert!((m.advance_width - lm.advance_width).abs() < 0.01, "{file} {ch:?} {px}: step");
                    if m.width == 0 { assert!(lbits.is_empty()); continue; }
                    assert!((m.xmin - lm.xmin).abs() <= 1 && (m.ymin - lm.ymin).abs() <= 1 && (m.width as i64 - lm.width as i64).abs() <= 1 && (m.height as i64 - lm.height as i64).abs() <= 1, "{file} {ch:?} {px}: box {m:?} against {lm:?}");
                    if (m.width, m.height, m.xmin, m.ymin) != (lm.width, lm.height, lm.xmin, lm.ymin) { moved += 1; continue; }
                    let off = bits.iter().zip(&lbits).map(|(x, y)| (*x as i32 - *y as i32).abs() as f64).sum::<f64>() / bits.len().max(1) as f64;
                    if off > worst { worst = off; which = (ch, px); }
                }
            }
            eprintln!("{file}: at most {worst:.2} of 255 apart a dot ({:?} at {}), {moved} boxes a dot off", which.0, which.1);
            // (a few shades of 255 on the smallest marks, where the two cut a bend into straight
            // pieces differently: not seen)
            assert!(worst < 10.0, "{file}: {worst} apart a dot");
        }
    }
    /// every logo of the pickers, from the font as it's found (#115; MONOLITH_LOGO_FONT: another file)
    #[test]
    fn every_logo_draws() {
        let Some(file) = std::env::var("MONOLITH_LOGO_FONT").ok().or_else(nerd_file) else { return };
        let Some(lazy) = SpareFont::read(&file).filter(|f| f.has(crate::desk::LOGOS[0].2)) else { return };
        let whole = std::env::var_os("MONOLITH_LOGO_WHOLE").and_then(|_| load(&file));
        for (key, _, ch) in crate::desk::LOGOS {
            for px in [15.0f32, 28.0, 56.0] {
                if own_logo(*ch, px).is_some() { continue; }
                let g = lazy.rasterize(*ch, px);
                assert!(g.as_ref().is_some_and(|(m, b)| m.width > 3 && b.len() == m.width * m.height), "{key} at {px}");
                if let (Some(w), Some((lm, _))) = (&whole, g) {
                    let (m, _) = w.rasterize(*ch, px);
                    assert!((m.width as i64 - lm.width as i64).abs() <= 1 && (m.height as i64 - lm.height as i64).abs() <= 1 && (m.xmin - lm.xmin).abs() <= 1 && (m.ymin - lm.ymin).abs() <= 1, "{key} at {px}: {m:?} {lm:?}");
                }
            }
        }
    }
    /// (by hand: which of the fonts in MONOLITH_FONT_LIST the whole-font reader falls over)
    #[test]
    #[ignore]
    fn which_fonts_fall_over() {
        std::panic::set_hook(Box::new(|_| {}));
        for f in std::fs::read_to_string(std::env::var("MONOLITH_FONT_LIST").unwrap()).unwrap().lines() {
            let t = std::time::Instant::now();
            let r = std::panic::catch_unwind(|| load(f).map(|x| crate::desk::LOGOS.iter().filter(|l| x.lookup_glyph_index(l.2) != 0).map(|l| x.rasterize(l.2, 28.0).1.len()).sum::<usize>()));
            let ms = t.elapsed().as_millis();
            let lazy = std::panic::catch_unwind(|| SpareFont::read(f).map(|x| crate::desk::LOGOS.iter().filter_map(|l| x.rasterize(l.2, 28.0)).count()));
            if r.is_err() || lazy.is_err() || ms > 1500 { eprintln!("FONT {f}: whole {} ({ms} ms), lazy {}", if r.is_err() { "PANIC" } else { "ok" }, if lazy.is_err() { "PANIC" } else { "ok" }); }
        }
    }
    /// a font that isn't one is refused, not kept
    #[test]
    fn not_a_font_is_refused() {
        let d = std::env::temp_dir().join(format!("monolith-spare-{}", std::process::id()));
        std::fs::write(&d, b"not a font at all").unwrap();
        assert!(SpareFont::read(&d.to_string_lossy()).is_none());
        let _ = std::fs::remove_file(&d);
        assert!(SpareFont::read("/nonexistent/font.ttf").is_none());
    }
}

/// each row of `data` (`stride` bytes) handed to `f` with its number, shared out between up to four
/// threads when there's enough of it to be worth it
pub fn rows(data: &mut [u8], stride: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let n = if stride == 0 { return } else { data.len() / stride };
    let k = if data.len() < 1 << 20 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(4) };
    if k <= 1 { data.chunks_exact_mut(stride).enumerate().for_each(|(i, r)| f(i, r)); return; }
    let per = n.div_ceil(k).max(1);
    std::thread::scope(|sc| {
        for (j, part) in data.chunks_mut(per * stride).enumerate() {
            let f = &f;
            sc.spawn(move || part.chunks_exact_mut(stride).enumerate().for_each(|(i, r)| f(j * per + i, r)));
        }
    });
}

#[cfg(test)]
mod emoji_tests {
    use super::*;
    /// every emoji of the menu is one picture in the colour font: the joined ones were drawn as
    /// their first sign, the flags as a letter each
    #[test]
    fn joined_emojis_are_whole() {
        let Some(bytes) = color_emoji_file().and_then(|p| std::fs::read(p).ok()) else { eprintln!("no colour emoji font here"); return };
        let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
        let js = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shell/core/emoji.js")).unwrap();
        let list = crate::emojigrid::parse(&js);
        assert!(list.len() > 1500);
        let missing: Vec<&str> = list.iter().filter(|e| emoji_glyph(&face, &e.0).is_none()).map(|e| e.0.as_str()).collect();
        eprintln!("{} of {} without a picture: {missing:?}", missing.len(), list.len());
        assert!(missing.len() * 20 < list.len());
        let flags: Vec<_> = ["🇪🇸", "🇬🇷", "🇩🇪"].iter().map(|f| emoji_glyph(&face, f)).collect();
        assert!(flags.iter().all(|f| f.is_some()) && flags[0] != flags[1] && flags[1] != flags[2]);
    }
}

#[cfg(test)]
mod turned_test {
    /// a tilted card's sides are smooth: along each, solid and clear are never next to each other
    #[test]
    fn a_turned_picture_has_no_steps() {
        let mut pic = tiny_skia::Pixmap::new(400, 130).unwrap();
        pic.fill(tiny_skia::Color::BLACK);
        for deg in [1.0f32, -1.0, 3.0, 12.0, 45.0, 359.0] {
            let mut out = tiny_skia::Pixmap::new(460, 460).unwrap();
            super::blit_turned(&mut out.as_mut(), &pic, 30, 165, deg, 230.0, 230.0);
            let at = |x: usize, y: usize| out.data()[(y * 460 + x) * 4 + 3] as i32;
            let steps = (1..460).flat_map(|y| (1..460).map(move |x| (x, y))).filter(|&(x, y)| (at(x, y) - at(x - 1, y)).abs() > 250 || (at(x, y) - at(x, y - 1)).abs() > 250).count();
            // (where a side happens to fall right on the pixels it's as sharp as an upright one)
            assert!(steps < 90, "{deg}: {steps} steps");
        }
        // (upright, it's the picture itself)
        let mut out = tiny_skia::Pixmap::new(400, 130).unwrap();
        super::blit_turned(&mut out.as_mut(), &pic, 0, 0, 0.0, 200.0, 65.0);
        assert!(out.data() == pic.data());
    }
}
