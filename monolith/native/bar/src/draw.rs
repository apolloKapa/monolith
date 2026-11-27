//! The painter every surface uses: tiny-skia straight into the shared-memory buffers, text with
//! fontdue (Monolith's font in its weights, its icon font outlined and filled, the distribution
//! logos, emoji).
//! The buffer is ARGB8888 (B, G, R, A in memory); tiny-skia writes R, G, B, A, so every colour is
//! given with red and blue swapped (`c`). Both are premultiplied, as Wayland wants.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Transform};


/// a colour for this buffer (red and blue swapped)
pub fn c(r: u8, g: u8, b: u8, a: u8) -> Color { Color::from_rgba8(b, g, r, a) }


pub struct Painter {
    font: Option<Font>,
    icons: Option<Font>,
    /// Noto Emoji (its one-colour outlines: fontdue draws no colour emoji, and one colour suits)
    emoji: Option<Font>,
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
    glyphs: HashMap<(char, u32, u8), (Metrics, Vec<u8>)>,
    pub colors: crate::palette::Colors,
}

fn load(path: &str) -> Option<Font> {
    let bytes = std::fs::read(path).ok()?;
    Font::from_bytes(bytes, FontSettings::default()).ok()
}

/// the file of a font family (fontconfig's pick)
fn font_file(family: &str) -> Option<String> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}", family]).output().ok()?;
    let f = String::from_utf8(out.stdout).ok()?;
    (!f.is_empty()).then_some(f)
}

/// Noto Emoji's one-colour file (fontconfig's pick for the name is the colour one)
fn emoji_file() -> Option<String> {
    let out = std::process::Command::new("fc-list").args(["Noto Emoji", "file"]).output().ok()?;
    let files: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().trim_end_matches(':').to_string()).filter(|f| !f.contains("Color")).collect();
    files.iter().find(|f| f.contains("Regular")).or(files.first()).cloned()
}

/// Monolith's text font (Settings → Theme → Font), else the system's sans
fn shell_font() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    std::fs::read_to_string(format!("{home}/.config/monolith/next.json")).ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["theme"]["font"].as_str().map(String::from))
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| "sans-serif".into())
}

impl Painter {
    pub fn new() -> Self {
        let home = std::env::var("HOME").unwrap_or_default();
        // (the icon font is part of the program: it needs nothing of the Quickshell shell's)
        let _ = &home;
        let icons = std::env::var("MONOLITH_ICON_FONT").ok().and_then(|p| load(&p))
            .or_else(|| Font::from_bytes(&include_bytes!("../fonts/MonolithSymbols-Rounded.ttf")[..], FontSettings::default()).ok());
        Painter {
            font: font_file(&format!("{}:weight=medium", shell_font())).and_then(|p| load(&p)),
            icons,
            emoji: None,
            bold: font_file(&format!("{}:weight=black", shell_font())).and_then(|p| load(&p)),
            nerd: None,
            nerd_metrics: None,
            filled: None,
            semi: font_file(&format!("{}:weight=demibold", shell_font())).and_then(|p| load(&p)),
            glyphs: HashMap::new(),
            colors: crate::palette::load(),
        }
    }

    pub fn glyph(&mut self, ch: char, px: f32, icon: bool) -> Option<&(Metrics, Vec<u8>)> { self.glyph_k(ch, px, icon as u8) }

    /// the emoji font, loaded for the emoji list only (all its outlines are ~20 MB) and let go after
    pub fn emoji_font(&mut self, on: bool) {
        if on && self.emoji.is_none() { self.emoji = emoji_file().and_then(|p| load(&p)); }
        if !on && self.emoji.is_some() { self.emoji = None; self.glyphs.retain(|k, _| k.2 != 2); }
    }

    /// a glyph of the text font (0), the icon font (1) or the emoji font (2)
    fn glyph_k(&mut self, ch: char, px: f32, k: u8) -> Option<&(Metrics, Vec<u8>)> {
        let key = (ch, (px * 4.0) as u32, k);
        // (the logos' font has 10 000 glyphs, ~20 MB of outlines: loaded for the one glyph, then let go)
        if k == 4 && !self.glyphs.contains_key(&key) {
            let f = font_file("Symbols Nerd Font Mono").and_then(|p| load(&p))?;
            if f.lookup_glyph_index(ch) == 0 { return None; }
            self.glyphs.insert(key, f.rasterize(ch, px));
            if self.nerd.is_none() { self.nerd = Some(None); self.nerd_metrics = f.horizontal_line_metrics(px).map(|m| (m.ascent / px, m.descent / px)); }
            drop(f);
            #[cfg(target_env = "gnu")]
            unsafe { libc::malloc_trim(0); }
        }
        if k == 6 && self.filled.is_none() { self.filled = Some(Font::from_bytes(&include_bytes!("../fonts/MonolithSymbols-Rounded-Filled.ttf")[..], FontSettings::default()).ok()); }
        if !self.glyphs.contains_key(&key) {
            let f = match k { 0 => self.font.as_ref()?, 1 => self.icons.as_ref()?, 3 => self.bold.as_ref().or(self.font.as_ref())?, 4 => self.nerd.as_ref()?.as_ref()?, 5 => self.semi.as_ref().or(self.font.as_ref())?, 6 => self.filled.as_ref()?.as_ref()?, _ => self.emoji.as_ref()? };
            if k > 0 && k != 3 && k != 5 && f.lookup_glyph_index(ch) == 0 { return None; }
            self.glyphs.insert(key, f.rasterize(ch, px));
        }
        self.glyphs.get(&key)
    }

    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        s.chars().map(|ch| self.glyph(ch, px, false).map_or(0.0, |(m, _)| m.advance_width)).sum()
    }

    pub fn width_k(&mut self, s: &str, px: f32, k: u8) -> f32 {
        s.chars().map(|ch| self.glyph_k(ch, px, k).map_or(0.0, |(m, _)| m.advance_width)).sum()
    }

    /// the font's ascent and descent (negative) at `px`
    pub fn metrics(&self, px: f32, k: u8) -> (f32, f32) {
        let f = match k { 0 => self.font.as_ref(), 1 => self.icons.as_ref(), 3 => self.bold.as_ref().or(self.font.as_ref()), 4 => self.nerd.as_ref().and_then(|n| n.as_ref()), 5 => self.semi.as_ref().or(self.font.as_ref()), 6 => self.filled.as_ref().and_then(|n| n.as_ref()), _ => self.emoji.as_ref() };
        match (k, self.nerd_metrics) { (4, Some((a, d))) => (a * px, d * px), _ => f.and_then(|f| f.horizontal_line_metrics(px)).map_or((px * 0.8, -px * 0.2), |m| (m.ascent, m.descent)) }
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
            for y in 0..bh { for xx in 0..bw {
                let v = a[y * bw + xx] * alpha;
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
    pub fn text_k(&mut self, pm: &mut PixmapMut, s: &str, mut x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
        let (asc, desc) = {
            let f = match k { 0 => self.font.as_ref(), 1 => self.icons.as_ref(), 3 => self.bold.as_ref().or(self.font.as_ref()), 4 => self.nerd.as_ref().and_then(|n| n.as_ref()), 5 => self.semi.as_ref().or(self.font.as_ref()), 6 => self.filled.as_ref().and_then(|n| n.as_ref()), _ => self.emoji.as_ref() };
            match (k, self.nerd_metrics) { (4, Some((a, d))) => (a * px, d * px), _ => f.and_then(|f| f.horizontal_line_metrics(px)).map_or((px * 0.8, -px * 0.2), |m| (m.ascent, m.descent)) }
        };
        let base = (mid + (asc + desc) / 2.0).round();
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        for ch in s.chars() {
            let Some((m, bmp)) = self.glyph_k(ch, px, k).map(|(m, b)| (*m, b.clone())) else { continue };
            let gx = (x + m.xmin as f32).round() as i32;
            let gy = (base - m.height as f32 - m.ymin as f32).round() as i32;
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

    pub fn pill(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, col: Color) {
        let k = 0.5523 * r;
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        pb.close();
        if let Some(p) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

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

/// the finished picture at `progress`: faded, and (slide > 0) come down from `slide` pixels
/// higher, squeezed into the rest so its edges stay whole
pub fn still_apply(src: &[u8], dst: &mut [u8], w: u32, h: u32, progress: f32, slide: f32) {
    let (w, h) = (w as usize, h as usize);
    if src.len() < w * h * 4 || dst.len() < w * h * 4 || h == 0 { return; }
    let k = (progress.clamp(0.0, 1.0) * 256.0) as u32;
    let dy = (((1.0 - progress.clamp(0.0, 1.0)) * slide).round() as usize).min(h - 1);
    let row = w * 4;
    for y in 0..h {
        let d = &mut dst[y * row..(y + 1) * row];
        if y < dy { d.fill(0); continue; }
        let sy = if dy == 0 { y } else { (((y - dy) * h) / (h - dy)).min(h - 1) };
        let s = &src[sy * row..(sy + 1) * row];
        for (o, i) in d.iter_mut().zip(s) { *o = ((*i as u32 * k) >> 8) as u8; }
    }
}
