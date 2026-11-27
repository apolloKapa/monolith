//! The bar's picture: three pills (workspaces, the focused window, the numbers and the clock),
//! drawn with tiny-skia straight into the shared-memory buffer, the text with fontdue.
//! The buffer is ARGB8888 (B, G, R, A in memory); tiny-skia writes R, G, B, A, so every colour is
//! given with red and blue swapped (`c`). Both are premultiplied, as Wayland wants.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Transform};

use crate::Model;

/// a colour for this buffer (red and blue swapped)
pub fn c(r: u8, g: u8, b: u8, a: u8) -> Color { Color::from_rgba8(b, g, r, a) }


pub struct Painter {
    font: Option<Font>,
    icons: Option<Font>,
    /// Noto Emoji (its one-colour outlines: fontdue draws no colour emoji, and one colour suits)
    emoji: Option<Font>,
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

const ICON_CPU: char = '\u{e30d}';   // developer_board
const ICON_MEM: char = '\u{e322}';   // memory
const ICON_TIME: char = '\u{e8b5}';  // schedule

impl Painter {
    pub fn new() -> Self {
        let home = std::env::var("HOME").unwrap_or_default();
        let icons = [
            std::env::var("MONOLITH_ICON_FONT").unwrap_or_default(),
            format!("{home}/.local/share/monolith/shell/fonts/MonolithSymbols-Rounded.ttf"),
        ].into_iter().find_map(|p| load(&p));
        Painter {
            font: font_file(&format!("{}:weight=medium", shell_font())).and_then(|p| load(&p)),
            icons,
            emoji: None,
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
        if !self.glyphs.contains_key(&key) {
            let f = match k { 0 => self.font.as_ref()?, 1 => self.icons.as_ref()?, _ => self.emoji.as_ref()? };
            if k > 0 && f.lookup_glyph_index(ch) == 0 { return None; }
            self.glyphs.insert(key, f.rasterize(ch, px));
        }
        self.glyphs.get(&key)
    }

    pub fn width(&mut self, s: &str, px: f32) -> f32 {
        s.chars().map(|ch| self.glyph(ch, px, false).map_or(0.0, |(m, _)| m.advance_width)).sum()
    }

    /// text (or an icon) at x, centred on the bar's middle; returns where it ends
    pub fn text(&mut self, pm: &mut PixmapMut, s: &str, x: f32, mid: f32, px: f32, col: Color, icon: bool) -> f32 { self.text_k(pm, s, x, mid, px, col, icon as u8) }

    /// text in the text font (0), the icon font (1) or the emoji font (2)
    #[allow(clippy::too_many_arguments)]
    pub fn text_k(&mut self, pm: &mut PixmapMut, s: &str, mut x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
        let (asc, desc) = {
            let f = match k { 0 => self.font.as_ref(), 1 => self.icons.as_ref(), _ => self.emoji.as_ref() };
            f.and_then(|f| f.horizontal_line_metrics(px)).map_or((px * 0.8, -px * 0.2), |m| (m.ascent, m.descent))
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

    /// the whole bar; returns where each workspace's dot is (in surface coordinates, for clicks)
    pub fn paint(&mut self, canvas: &mut [u8], w: u32, h: u32, scale: f32, m: &Model, tray: &[Option<&tiny_skia::Pixmap>]) -> Vec<(f64, f64, crate::BarHit)> {
        canvas.fill(0);
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
        let (wf, hf) = (w as f32, h as f32);
        let mid = hf / 2.0;
        let px = 13.5 * scale;
        let pad = 14.0 * scale;
        let r = hf / 2.0;
        let (pill, text, dim, faint, accent) = (self.colors.pill, self.colors.text, self.colors.dim, self.colors.faint, self.colors.accent);
        let mut hits = Vec::new();

        // workspaces: the active one a long pill, the others dots (brighter with windows on them)
        let (dot, long, gap) = (8.0 * scale, 22.0 * scale, 6.0 * scale);
        let ws_w: f32 = m.workspaces.iter().map(|ws| if ws.active { long } else { dot }).sum::<f32>()
            + gap * (m.workspaces.len().saturating_sub(1)) as f32;
        let search_w = 30.0 * scale;
        let left_w = (ws_w + 2.0 * pad + search_w).max(hf);
        Self::pill(&mut pm, 0.0, 0.0, left_w, hf, r, pill);
        self.text(&mut pm, "\u{e8b6}", pad - 2.0 * scale, mid, 18.0 * scale, dim, true);
        // (the button's area runs up to the first dot's: no dead gap between them)
        hits.push((0.0, ((pad + search_w - gap / 2.0) / scale) as f64, crate::BarHit::Launcher));
        let mut x = pad + search_w;
        for ws in &m.workspaces {
            let ww = if ws.active { long } else { dot };
            let col = if ws.active { accent } else if ws.has_windows { dim } else { faint };
            Self::pill(&mut pm, x, mid - dot / 2.0, ww, dot, dot / 2.0, col);
            hits.push((((x - gap / 2.0) / scale) as f64, ((x + ww + gap / 2.0) / scale) as f64, crate::BarHit::Workspace(ws.id)));
            x += ww + gap;
        }

        // the numbers and the clock, on the right
        let items: [(char, String, &str); 3] = [
            (ICON_CPU, format!("{}%", m.cpu), "CPU"),
            (ICON_MEM, format!("{}%", m.mem), "RAM"),
            (ICON_TIME, m.clock.clone(), ""),
        ];
        let ipx = 17.0 * scale;
        let iw = |p: &mut Self, ic: char, label: &str| if p.glyph(ic, ipx, true).is_some() { ipx + 5.0 * scale } else if label.is_empty() { 0.0 } else { p.width(label, px) + 5.0 * scale };
        let mut right_w = pad * 2.0 - 14.0 * scale;
        for (ic, v, label) in &items { right_w += iw(self, *ic, label) + self.width(v, px) + 14.0 * scale; }
        let rx = wf - right_w;
        Self::pill(&mut pm, rx, 0.0, right_w, hf, r, pill);
        hits.push(((rx / scale) as f64, (wf / scale) as f64, crate::BarHit::Hub));
        let mut x = rx + pad;
        for (ic, v, label) in &items {
            if self.glyph(*ic, ipx, true).is_some() {
                self.text(&mut pm, &ic.to_string(), x, mid, ipx, dim, true);
                x += ipx + 5.0 * scale;
            } else if !label.is_empty() {
                x = self.text(&mut pm, label, x, mid, px, dim, false) + 5.0 * scale;
            }
            x = self.text(&mut pm, v, x, mid, px, text, false) + 14.0 * scale;
        }

        // the tray: the apps' icons, a pill of their own beside it (a click opens one, a right
        // click its menu)
        let mut rx = rx;
        if !tray.is_empty() {
            let (isz, tgap) = (18.0 * scale, 9.0 * scale);
            let tw = 2.0 * (pad - 2.0 * scale) + tray.len() as f32 * isz + (tray.len() - 1) as f32 * tgap;
            let tx = rx - 8.0 * scale - tw;
            Self::pill(&mut pm, tx, 0.0, tw, hf, r, pill);
            let mut x = tx + pad - 2.0 * scale;
            for (i, icon) in tray.iter().enumerate() {
                match icon {
                    Some(ic) => {
                        let k = isz / ic.width() as f32;
                        pm.draw_pixmap(0, 0, ic.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, x.round(), (mid - isz / 2.0).round()), None);
                    }
                    None => Self::pill(&mut pm, x + isz * 0.25, mid - isz * 0.25, isz * 0.5, isz * 0.5, isz * 0.25, dim),
                }
                hits.push((((x - tgap / 2.0) / scale) as f64, ((x + isz + tgap / 2.0) / scale) as f64, crate::BarHit::Tray(i)));
                x += isz + tgap;
            }
            rx = tx;
        }

        // the focused window, in the middle (cut short to fit)
        if !m.title.is_empty() {
            let room = (rx - left_w - 4.0 * pad).min(wf * 0.4);
            let mut t = m.title.clone();
            while self.width(&t, px) > room - 2.0 * pad && t.chars().count() > 1 {
                t.pop();
                while t.ends_with(' ') { t.pop(); }
                if !t.ends_with('…') { t.pop(); t.push('…'); }
            }
            let tw = self.width(&t, px) + 2.0 * pad;
            let tx = ((wf - tw) / 2.0).round();
            Self::pill(&mut pm, tx, 0.0, tw, hf, r, pill);
            self.text(&mut pm, &t, tx + pad, mid, px, text, false);
        }
        hits
    }
}
