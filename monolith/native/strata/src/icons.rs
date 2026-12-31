//! Icons from your icon set, found the freedesktop way: the set in use, the sets it inherits,
//! then hicolor; the size nearest the one wanted; SVG or PNG. Sets that follow the colour scheme
//! (`currentColor`, ColorScheme-Text: YAMIS, Breeze) are given the window's own colours, and a
//! set that is one flat white or black is drawn in the text colour, so icons are never lost on
//! the background. Toolbar glyphs are the set's symbolic icons, with small ones of our own for
//! whatever a set lacks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, ColorImage, TextureHandle, TextureId, TextureOptions};

use crate::theme::Theme;
use crate::util;
use crate::i18n::{tr, trf};

struct Dir {
    path: String,
    size: u32,
    min: u32,
    max: u32,
    scalable: bool,
}

struct Set {
    root: PathBuf,
    dirs: Vec<Dir>,
}

pub struct Icons {
    pub theme: String,
    /// the set, what it inherits, hicolor: each in every place it is installed
    chain: Vec<Set>,
    paths: HashMap<(String, u32), Option<PathBuf>>,
    tex: HashMap<(String, u32, bool), Option<TextureHandle>>,
    ink: [u8; 3],
    /// the theme's accent, and which icons take it (0: none, 1: folders, 2: every icon)
    accent: [u8; 3],
    pub tint: u8,
    style: String,
    /// every name the sets have (picking an icon), read when first asked for
    all: Option<std::sync::Arc<Vec<String>>>,
}

fn bases() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![util::data_dir().join("icons"), util::home().join(".icons")];
    for d in util::data_dirs().into_iter().skip(1) {
        v.push(d.join("icons"));
    }
    v
}

fn parse(root: &Path) -> Option<(Set, Vec<String>)> {
    let text = std::fs::read_to_string(root.join("index.theme")).ok()?;
    let (mut dirs, mut inherits) = (Vec::new(), Vec::new());
    // (a folder's lines gathered first, its size worked out once at the end: "Scale=2" before
    // "Size=24" made it 24, after it 48, and a MinSize after the Scale undid it (#677))
    #[derive(Default)]
    struct Raw {
        path: String,
        size: Option<u32>,
        scale: Option<u32>,
        min: Option<u32>,
        max: Option<u32>,
        threshold: Option<u32>,
        kind: String,
    }
    let close = |cur: &mut Option<Raw>, dirs: &mut Vec<Dir>| {
        let Some(r) = cur.take() else { return };
        let size = r.size.unwrap_or(48);
        // (a ×2 folder holds pictures twice the size it says)
        let k = r.scale.filter(|k| *k > 1).unwrap_or(1);
        let scalable = r.kind == "Scalable";
        let (min, max) = match r.kind.as_str() {
            "Scalable" => (r.min.unwrap_or(size) * k, r.max.unwrap_or(size) * k),
            "Fixed" => (size * k, size * k),
            // (Threshold: good for sizes a little either way)
            _ => {
                let t = r.threshold.unwrap_or(2);
                ((size * k).saturating_sub(t), size * k + t)
            }
        };
        dirs.push(Dir { path: r.path, size: size * k, min, max, scalable });
    };
    let mut cur: Option<Raw> = None;
    for l in text.lines() {
        let l = l.trim();
        if let Some(sec) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            close(&mut cur, &mut dirs);
            if sec != "Icon Theme" {
                cur = Some(Raw { path: sec.to_string(), ..Default::default() });
            }
        } else if let Some((k, v)) = l.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            match (&mut cur, k) {
                (None, "Inherits") => inherits = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
                (Some(d), "Size") => d.size = v.parse().ok(),
                (Some(d), "Scale") => d.scale = v.parse().ok(),
                (Some(d), "MinSize") => d.min = v.parse().ok(),
                (Some(d), "MaxSize") => d.max = v.parse().ok(),
                (Some(d), "Threshold") => d.threshold = v.parse().ok(),
                (Some(d), "Type") => d.kind = v.to_string(),
                _ => {}
            }
        }
    }
    close(&mut cur, &mut dirs);
    Some((Set { root: root.to_path_buf(), dirs }, inherits))
}

fn chain_of(theme: &str) -> Vec<Set> {
    let bases = bases();
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut todo = vec![theme.to_string()];
    while let Some(name) = todo.pop() {
        if seen.contains(&name) || name.contains('/') || name.starts_with('.') {
            continue;
        }
        seen.push(name.clone());
        let mut parents = Vec::new();
        for b in &bases {
            if let Some((set, inh)) = parse(&b.join(&name)) {
                out.push(set);
                if parents.is_empty() {
                    parents = inh;
                }
            }
        }
        // (in the order written: the first parent is looked in first)
        for p in parents.into_iter().rev() {
            todo.push(p);
        }
    }
    if !seen.iter().any(|s| s == "hicolor") {
        for b in &bases {
            if let Some((set, _)) = parse(&b.join("hicolor")) {
                out.push(set);
            }
        }
    }
    out
}

impl Set {
    /// this set's file for a name, the size nearest `px`
    fn find(&self, name: &str, px: u32) -> Option<PathBuf> {
        let mut best: Option<(u32, PathBuf)> = None;
        for d in &self.dirs {
            // (a scalable folder fits only the sizes it says (MinSize..MaxSize), as the icon theme
            // spec has it: a set's small pictures are drawn for small sizes (YAMIS' 24 px folder is
            // a plain box with sharp corners), blown up they look wrong even though they're sharp)
            let score = if (d.min..=d.max).contains(&px) {
                if d.scalable { 0 } else { d.size.abs_diff(px) }
            } else if d.scalable {
                if px < d.min { d.min - px } else { (px - d.max) * 3 }
            } else if d.size < px {
                // (a smaller picture blown up looks worse than a bigger one made smaller)
                (px - d.size) * 3 + 1
            } else {
                d.size - px + 1
            };
            if best.as_ref().is_some_and(|(s, _)| *s <= score) {
                continue;
            }
            for ext in ["svg", "png"] {
                let p = self.root.join(&d.path).join(format!("{name}.{ext}"));
                if p.is_file() {
                    best = Some((score, p));
                    break;
                }
            }
        }
        best.map(|b| b.1)
    }
}

/// what an icon that follows the colour scheme is told the colours are
fn style_for(t: &Theme) -> String {
    let h = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    format!(
        "svg {{ color: {text}; }} .ColorScheme-Text, .ColorScheme-ButtonText, .ColorScheme-ViewText {{ color: {text}; }} \
         .ColorScheme-Highlight, .ColorScheme-Accent {{ color: {accent}; }} .ColorScheme-Background, .ColorScheme-ViewBackground {{ color: {bg}; }} \
         .ColorScheme-NegativeText {{ color: {err}; }}",
        text = h(t.text),
        accent = h(t.accent),
        bg = h(t.bg),
        err = h(t.error)
    )
}

/// premultiplied RGBA of a picture file, `px` wide and tall
/// whether a picture can be a file's icon: what get_in can show (#377)
pub fn usable_picture(p: &Path) -> Result<(), String> {
    let m = std::fs::metadata(p).map_err(|_| tr("There is no such picture").to_string())?;
    if !m.is_file() {
        return Err(tr("That isn't a file").into());
    }
    if m.len() > 8 << 20 {
        return Err(tr("That picture is too big to be an icon (8 MB at most)").into());
    }
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        return Ok(());
    }
    let (w, h) = image::ImageReader::open(p).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok()).ok_or(tr("That isn't a picture that can be read"))?;
    if w > 4096 || h > 4096 {
        return Err(trf("That picture is too big to be an icon ({} × {}; 4096 at most)", &[&w, &h]));
    }
    Ok(())
}

fn rasterise(bytes: &[u8], svg: bool, px: u32, style: &str) -> Option<Vec<u8>> {
    use resvg::tiny_skia::{Pixmap, Transform};
    if svg {
        let opt = resvg::usvg::Options { style_sheet: Some(style.to_string()), ..Default::default() };
        let tree = resvg::usvg::Tree::from_data(bytes, &opt).ok()?;
        let size = tree.size();
        let k = px as f32 / size.width().max(size.height());
        let mut pm = Pixmap::new(px, px)?;
        let (dx, dy) = ((px as f32 - size.width() * k) / 2.0, (px as f32 - size.height() * k) / 2.0);
        resvg::render(&tree, Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pm.as_mut());
        Some(pm.take())
    } else {
        let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut lim = image::Limits::default();
        lim.max_image_width = Some(4096);
        lim.max_image_height = Some(4096);
        r.limits(lim);
        let img = r.decode().ok()?.resize(px, px, image::imageops::FilterType::Triangle).to_rgba8();
        let (w, h) = (img.width(), img.height());
        let mut out = vec![0u8; (px * px * 4) as usize];
        let (ox, oy) = ((px - w) / 2, (px - h) / 2);
        for (x, y, p) in img.enumerate_pixels() {
            let i = (((y + oy) * px + x + ox) * 4) as usize;
            let a = p[3] as u32;
            out[i] = (p[0] as u32 * a / 255) as u8;
            out[i + 1] = (p[1] as u32 * a / 255) as u8;
            out[i + 2] = (p[2] as u32 * a / 255) as u8;
            out[i + 3] = p[3];
        }
        Some(out)
    }
}

/// a glyph drawn in one colour: its shape (how solid each dot is) kept, the colour the ink
fn mask(px: &mut [u8], ink: [u8; 3]) {
    for q in px.chunks_exact_mut(4) {
        let a = q[3] as u32;
        q[0] = (ink[0] as u32 * a / 255) as u8;
        q[1] = (ink[1] as u32 * a / 255) as u8;
        q[2] = (ink[2] as u32 * a / 255) as u8;
    }
}

fn to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if mx - mn < 1e-5 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

/// An icon in the theme's colour: its coloured parts take the accent's hue, as saturated and as
/// light as the accent on the whole, the icon's own shading kept (a folder's darker back, its
/// lighter front). Grey and white parts (a document's paper, outlines, a folder's emblem) are left
/// as they are; a folder that is all grey takes the colour whole.
pub(crate) fn colourise(px: &mut [u8], accent: [u8; 3], folder: bool) {
    let (ha, sa, la) = to_hsl(accent[0] as f32 / 255.0, accent[1] as f32 / 255.0, accent[2] as f32 / 255.0);
    if sa < 0.05 {
        return;
    }
    // (how much each pixel is "colour", by its saturation: soft at the edge so its outline blends)
    let colourful = |s: f32, l: f32| ((s - 0.10) / 0.15).clamp(0.0, 1.0) * if (0.04..=0.97).contains(&l) { 1.0 } else { 0.0 };
    let (mut seen, mut lit, mut sat, mut weight) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let un = |q: &[u8]| {
        let a = q[3] as f32 / 255.0;
        (q[0] as f32 / 255.0 / a, q[1] as f32 / 255.0 / a, q[2] as f32 / 255.0 / a)
    };
    for q in px.chunks_exact(4) {
        if q[3] <= 40 {
            continue;
        }
        let a = q[3] as f32 / 255.0;
        let (r, g, b) = un(q);
        let (_, s, l) = to_hsl(r.min(1.0), g.min(1.0), b.min(1.0));
        seen += a;
        let w = colourful(s, l) * a;
        weight += w;
        lit += l * w;
        sat += s * w;
    }
    if seen <= 0.0 {
        return;
    }
    // (a grey folder (few coloured pixels): every pixel's lightness becomes shades of the accent)
    let grey = weight < seen * 0.12;
    if grey && !folder {
        return;
    }
    let (lm, sm) = if grey {
        let mut l_sum = 0.0;
        for q in px.chunks_exact(4).filter(|q| q[3] > 40) {
            let (r, g, b) = un(q);
            l_sum += to_hsl(r.min(1.0), g.min(1.0), b.min(1.0)).2 * q[3] as f32 / 255.0;
        }
        (l_sum / seen, 1.0)
    } else {
        (lit / weight, (sat / weight).max(0.05))
    };
    for q in px.chunks_exact_mut(4) {
        if q[3] == 0 {
            continue;
        }
        let a = q[3] as f32 / 255.0;
        let (r, g, b) = un(q);
        let (r, g, b) = (r.min(1.0), g.min(1.0), b.min(1.0));
        let (_, s, l) = to_hsl(r, g, b);
        let w = if grey { 1.0 } else { colourful(s, l) };
        if w <= 0.0 {
            continue;
        }
        let s2 = if grey { sa } else { (sa * s / sm).clamp(0.0, 1.0) };
        let l2 = (la + (l - lm) * if grey { 0.8 } else { 1.0 }).clamp(0.03, 0.97);
        let (r2, g2, b2) = from_hsl(ha, s2, l2);
        let mixc = |o: f32, n: f32| ((o + (n - o) * w).clamp(0.0, 1.0) * a * 255.0).round() as u8;
        q[0] = mixc(r, r2);
        q[1] = mixc(g, g2);
        q[2] = mixc(b, b2);
    }
}

/// An icon that is one flat white (a white-on-clear set whose colour is written into its files)
/// can't be seen on a light background, nor a flat black one on a dark one: such an icon is drawn
/// in the text colour, its shape kept. Icons with colour or shading of their own are left alone.
fn retone(px: &mut [u8], ink: [u8; 3]) -> bool {
    let lum = 0.2126 * ink[0] as f32 + 0.7152 * ink[1] as f32 + 0.0722 * ink[2] as f32;
    let want_white = if lum < 110.0 {
        true
    } else if lum > 150.0 {
        false
    } else {
        return false;
    };
    let (mut seen, mut flat) = (0u32, 0u32);
    for q in px.chunks_exact(4) {
        let a = q[3] as u32;
        if a <= 40 {
            continue;
        }
        seen += 1;
        let un = |v: u8| (v as u32 * 255 / a).min(255) as i32;
        let (r, g, b) = (un(q[0]), un(q[1]), un(q[2]));
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        if mx - mn < 22 && (if want_white { mn > 205 } else { mx < 56 }) {
            flat += 1;
        }
    }
    if seen == 0 || flat * 100 < seen * 97 {
        return false;
    }
    if want_white && shaded(px) {
        return false;
    }
    mask(px, ink);
    true
}

/// a white icon with drawing on it (a page with grey lines): not one flat white. Drawn in the ink
/// it was a black blot, the lines gone
fn shaded(px: &[u8]) -> bool {
    let (mut n, mut lo, mut hi) = (0u32, [0u32; 256], 0u32);
    for q in px.chunks_exact(4).filter(|q| q[3] > 230) {
        let v = q[0].min(q[1]).min(q[2]);
        lo[v as usize] += 1;
        hi = hi.max(v as u32);
        n += 1;
    }
    // (more than a stray edge pixel or two is darker)
    lo[..hi.saturating_sub(16) as usize].iter().sum::<u32>() * 100 > n * 3
}

/// a white page on a light theme: a shade darker, so it stands off the window
fn dimmed(px: &mut [u8], ink: [u8; 3]) {
    if (ink[0] as u32 + ink[1] as u32 + ink[2] as u32) > 330 || !shaded(px) {
        return;
    }
    let (n, light) = px.chunks_exact(4).filter(|q| q[3] > 230).fold((0u32, 0u32), |(n, l), q| (n + 1, l + (q[0].min(q[1]).min(q[2]) > 200) as u32));
    if light * 100 > n * 60 {
        px.chunks_exact_mut(4).for_each(|q| (0..3).for_each(|i| q[i] = (q[i] as f32 * 0.8) as u8));
    }
}

/// glyphs of our own, for what an icon set has no symbolic icon for (16 units, drawn as strokes)
const OWN: &[(&str, &str)] = &[
    ("go-previous", "M10 3 5 8l5 5"),
    ("go-next", "M6 3l5 5-5 5"),
    ("go-up", "M3 10l5-5 5 5"),
    ("go-down", "M3 6l5 5 5-5"),
    ("edit-find", "M11 11l3 3M7 2.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9z"),
    ("view-grid", "M2.5 2.5h4v4h-4zM9.5 2.5h4v4h-4zM2.5 9.5h4v4h-4zM9.5 9.5h4v4h-4z"),
    ("view-list", "M2.5 4h11M2.5 8h11M2.5 12h11"),
    ("view-dual", "M2.5 3h11v10h-11zM8 3v10"),
    ("open-menu", "M3.2 8h.01M8 8h.01M12.8 8h.01"),
    ("window-close", "M4 4l8 8M12 4l-8 8"),
    ("list-add", "M8 3v10M3 8h10"),
    ("media-eject", "M3.5 9.5h9L8 3.5zM3.5 12.5h9"),
    ("view-refresh", "M13 8a5 5 0 1 1-1.6-3.7M13 2.5v3h-3"),
    ("object-select", "M3 8.5l3.2 3L13 4.5"),
    ("go-home", "M2.5 7.5 8 3l5.5 4.5M4 6.5v6.5h8V6.5"),
    ("folder-new", "M2 4.5h4l1.5 1.5H14v7H2zM8 8v3.5M6.25 9.75h3.5"),
    ("tab-new", "M2 5h12v8H2zM2 5l1-2h4l1 2M8 7.5v3.5M6.25 9.25h3.5"),
    ("utilities-terminal", "M2 3h12v10H2zM4.5 6l2 2-2 2M8 10.5h3.5"),
    ("view-list-compact", "M2.5 4h4.5M2.5 8h4.5M2.5 12h4.5M9.5 4h4M9.5 8h4M9.5 12h4"),
    ("media-playback-pause", "M5.5 3.5v9M10.5 3.5v9"),
    ("media-playback-start", "M5 3.5v9l7-4.5z"),
    ("dialog-information", "M8 7.2v4M8 4.6h.01M8 1.8a6.2 6.2 0 1 0 0 12.4A6.2 6.2 0 0 0 8 1.8z"),
    // (the menus' rows)
    ("document-open", "M2 12.5V3.5h4L7.5 5H13v2M2 12.5l1.8-5.5h10.7l-1.8 5.5z"),
    ("applications-other", "M2.5 2.5h4v4h-4zM9.5 2.5h4v4h-4zM2.5 9.5h4v4h-4zM11.5 9.5v4M9.5 11.5h4"),
    ("view-reveal", "M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8s-2.5 4.5-6.5 4.5S1.5 8 1.5 8zM8 6a2 2 0 1 0 0 4 2 2 0 0 0 0-4z"),
    ("window-new", "M2 3h12v10H2zM2 5.5h12M8 7.5v3.5M6.25 9.25h3.5"),
    ("edit-cut", "M4.5 9.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM11.5 9.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM5.7 9.9 11 2M10.3 9.9 5 2"),
    ("edit-copy", "M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3"),
    ("edit-paste", "M5.5 3.5h-3v10h11v-10h-3M5.5 2.5h5V5h-5z"),
    ("edit-duplicate", "M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3M9.5 7.5v4M7.5 9.5h4"),
    ("edit-copy-path", "M2.5 13.5 6 2.5M7 13.5l3.5-11M12 13.5h2"),
    ("document-edit", "M3 13l.6-2.9L11 2.7 13.3 5l-7.4 7.4zM9.6 4.1l2.3 2.3"),
    ("user-trash", "M3 4.5h10M6.5 4.5v-2h3v2M4.5 4.5l.6 9h5.8l.6-9M6.8 7v4M9.2 7v4"),
    ("edit-delete", "M3 4.5h10M6.5 4.5v-2h3v2M4.5 4.5l.6 9h5.8l.6-9M6.6 7.4l2.8 3.2M9.4 7.4l-2.8 3.2"),
    ("document-send", "M14 2 2 7l4.5 2L9 14zM14 2 6.5 9"),
    ("emblem-shared", "M11.5 2.5a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6zM4.5 6.2a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6zM11.5 9.9a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6zM6.1 7.2l3.8-2M6.1 8.8l3.8 2"),
    ("document-properties", "M4 2.5h8v11H4zM6 5.5h4M6 8h4M6 10.5h2.5"),
    ("preferences-system", "M2.5 4.5h6M11.5 4.5h2M2.5 11.5h2M7.5 11.5h6M10 3v3M6 10v3"),
    ("document-new", "M4 2.5h5l3 3v8H4zM9 2.5v3h3M8 8v3.5M6.25 9.75h3.5"),
    ("view-sort", "M2.5 4h11M2.5 8h7.5M2.5 12h4"),
    ("tag", "M2.5 2.5H8L13.5 8 8 13.5 2.5 8zM5.5 5.5h.01"),
    ("vcs-branch", "M4.5 2.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM4.5 10.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM11.5 4.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM4.5 5.5v5M11.5 7.5c0 2.5-7 1-7 3"),
    ("starred", "M8 2l1.8 3.9 4.2.5-3.1 2.9.8 4.2L8 11.4l-3.7 2.1.8-4.2L2 6.4l4.2-.5z"),
    ("non-starred", "M8 2l1.8 3.9 4.2.5-3.1 2.9.8 4.2L8 11.4l-3.7 2.1.8-4.2L2 6.4l4.2-.5z"),
    ("insert-link", "M6.8 9.2a2.8 2.8 0 0 0 4 0l2-2a2.8 2.8 0 0 0-4-4l-.9.9M9.2 6.8a2.8 2.8 0 0 0-4 0l-2 2a2.8 2.8 0 0 0 4 4l.9-.9"),
    ("archive-insert", "M2.5 5.5 8 2.5l5.5 3v5.5L8 14l-5.5-3zM2.5 5.5 8 8.5l5.5-3M8 8.5V14"),
    ("archive-extract", "M2.5 8v5.5h11V8M8 10.5v-8M5 5.5l3-3 3 3"),
    ("document-export", "M2.5 5.5h10M10 3l2.5 2.5L10 8M13.5 10.5h-10M6 8l-2.5 2.5L6 13"),
    ("edit-undo", "M5.5 3 2.5 6l3 3M2.5 6h7a4 4 0 0 1 0 8H6"),
    ("edit-redo", "M10.5 3l3 3-3 3M13.5 6h-7a4 4 0 0 0 0 8H10"),
    ("edit-select-all", "M2.5 2.5h11v11h-11zM5 8.3l2.2 2L11 6"),
    ("edit-select-invert", "M2.5 2.5h11v11h-11zM13.5 2.5l-11 11M6 2.5l-3.5 3.5M9.5 2.5l-7 7"),
    ("edit-select", "M2.5 4.5v-2h2M7 2.5h2M11.5 2.5h2v2M13.5 7v2M13.5 11.5v2h-2M9 13.5H7M4.5 13.5h-2v-2M2.5 9V7"),
    ("security-high", "M8 1.8l5 1.9v4.1c0 3-2.1 5.2-5 6.4-2.9-1.2-5-3.4-5-6.4V3.7z"),
    ("bookmark-new", "M4 2.5h8v11l-4-3-4 3z"),
    ("document-open-recent", "M8 1.8a6.2 6.2 0 1 0 0 12.4A6.2 6.2 0 0 0 8 1.8zM8 4.5V8l2.5 1.5"),
    ("view-pin", "M6 2.5h4l-.5 4.5 2.5 2.5H4L6.5 7zM8 9.5v4.5"),
    ("network-server", "M2.5 2.5h11v4.5h-11zM2.5 9h11v4.5h-11zM5 4.75h.01M5 11.25h.01"),
    ("office-chart-pie", "M8 1.8a6.2 6.2 0 1 0 6.2 6.2H8z"),
    ("preferences-desktop-font", "M3 13 7 3h2l4 10M4.6 9.5h6.8"),
    ("help-about", "M8 7.2v4M8 4.6h.01M8 1.8a6.2 6.2 0 1 0 0 12.4A6.2 6.2 0 0 0 8 1.8z"),
    ("mail-send", "M2 3.5h12v9H2zM2 4l6 5 6-5"),
    ("bluetooth", "M4.5 5l7 6L8 14V2l3.5 3-7 6"),
    ("user-desktop", "M2 3h12v8H2zM5.5 13.5h5M8 11v2.5"),
    ("go-jump", "M2.5 12.5c0-5 3-7.5 9-7.5M8.5 2l3 3-3 3"),
    ("image-crop", "M4.5 1.5v10h10M1.5 4.5h10v10"),
    ("view-filter", "M2.5 3h11L9.5 8v5l-3-1.5V8z"),
    ("folder-open", "M2 12.5V3.5h4L7.5 5H13v2M2 12.5l1.8-5.5h10.7l-1.8 5.5z"),
    ("edit-clear", "M5.5 3.5h8v9h-8L2 8zM8 6.2l3 3.6M11 6.2 8 9.8"),
    ("list-remove", "M3 8h10"),
    ("folder", "M2 4.5h4l1.5 1.5H14v7H2z"),
    ("system-run", "M5 3.5v9l7-4.5z"),
    ("network-workgroup", "M8 1.8a6.2 6.2 0 1 0 0 12.4A6.2 6.2 0 0 0 8 1.8zM1.8 8h12.4M8 1.8c-2.3 2-2.3 10.4 0 12.4M8 1.8c2.3 2 2.3 10.4 0 12.4"),
];

fn own_svg(name: &str) -> Option<String> {
    let key = name.trim_end_matches("-symbolic");
    let d = OWN.iter().find(|(n, _)| *n == key)?.1;
    let w = if key == "open-menu" { 2.2 } else { 1.5 };
    Some(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path d="{d}" fill="none" stroke="#fff" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##))
}

/// a drawing of ours (the inside of an SVG 24 units on a side), `px` wide and tall
pub(crate) fn drawn(inside: &str, px: u32) -> Option<Vec<u8>> {
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">{inside}</svg>"##);
    rasterise(svg.as_bytes(), true, px, "")
}

/// the file for the first of these names a set has, set by set as the icon theme rules say; a
/// `pick` (an icon chosen by hand) before them, from any set
fn in_chain(chain: &[Set], pick: Option<&str>, names: &[&str], px: u32) -> Option<PathBuf> {
    pick.and_then(|p| chain.iter().find_map(|s| s.find(p, px))).or_else(|| chain.iter().find_map(|s| names.iter().find_map(|n| s.find(n, px))))
}

impl Icons {
    pub fn new(theme: &str, t: &Theme) -> Icons {
        Icons { theme: theme.to_string(), chain: chain_of(theme), paths: HashMap::new(), tex: HashMap::new(), ink: [t.text.r(), t.text.g(), t.text.b()], accent: [t.accent.r(), t.accent.g(), t.accent.b()], tint: 0, style: style_for(t), all: None }
    }

    /// another icon set: everything is looked up again
    pub fn set_theme(&mut self, theme: &str) {
        if self.theme != theme {
            self.theme = theme.to_string();
            self.chain = chain_of(theme);
            self.paths.clear();
            self.tex.clear();
            self.all = None;
        }
    }

    /// other colours: the pictures are drawn again in them
    pub fn set_colours(&mut self, t: &Theme) {
        let style = style_for(t);
        let accent = [t.accent.r(), t.accent.g(), t.accent.b()];
        if style != self.style || accent != self.accent {
            self.style = style;
            self.ink = [t.text.r(), t.text.g(), t.text.b()];
            self.accent = accent;
            self.tex.clear();
        }
    }

    /// which icons take the theme's colour (0: none, 1: folders, 2: every icon)
    pub fn set_tint(&mut self, tint: u8) {
        if tint != self.tint {
            self.tint = tint;
            self.tex.clear();
        }
    }

    /// the file for the first of these names any set has: every name in the set in use before
    /// its parents are asked, so the set's own general icon wins over a parent's exact one
    fn path(&mut self, names: &[&str], px: u32) -> Option<PathBuf> {
        let key = (names.join("|"), px);
        if let Some(p) = self.paths.get(&key) {
            return p.clone();
        }
        // (an icon of its own that is a picture file)
        let mut found = names.iter().find(|n| n.starts_with('/') && Path::new(n).is_file()).map(PathBuf::from);
        if found.is_some() {
            self.paths.insert(key, found.clone());
            return found;
        }
        // (an icon picked by hand comes as "!name": that one from whichever set has it, before the
        // usual names. Set by set, the top set's plain folder won over every pick that only a set
        // further down has: "some icons can be used, most can't" (monolith #123))
        let (pick, names) = match names.first().and_then(|n| n.strip_prefix('!')) { Some(p) => (Some(p), &names[1..]), None => (None, names) };
        found = in_chain(&self.chain, pick, names, px);
        // (the first that is there, in the names' order, an SVG before a PNG: a generic one
        // further down the list took the place of the exact one (#678))
        if found.is_none() {
            // (/usr/local: FreeBSD's packages put theirs there)
            found = pick.iter().chain(names.iter()).flat_map(|n| ["/usr/share", "/usr/local/share"].into_iter().flat_map(move |d| ["svg", "png"].map(|ext| PathBuf::from(format!("{d}/pixmaps/{n}.{ext}"))))).find(|p| p.is_file());
        }
        self.paths.insert(key, found.clone());
        found
    }

    /// every icon name the sets have (not the symbolic ones), sorted: for picking one
    pub fn all_names(&mut self) -> std::sync::Arc<Vec<String>> {
        if let Some(a) = &self.all {
            return a.clone();
        }
        let mut set = std::collections::BTreeSet::new();
        for s in &self.chain {
            for d in &s.dirs {
                if let Ok(rd) = std::fs::read_dir(s.root.join(&d.path)) {
                    for e in rd.flatten() {
                        let n = e.file_name().to_string_lossy().into_owned();
                        if let Some(stem) = n.strip_suffix(".svg").or_else(|| n.strip_suffix(".png")) {
                            if !stem.ends_with("-symbolic") && !stem.starts_with('.') {
                                set.insert(stem.to_string());
                            }
                        }
                    }
                }
            }
        }
        let a = std::sync::Arc::new(set.into_iter().collect::<Vec<_>>());
        self.all = Some(a.clone());
        a
    }

    fn upload(ctx: &egui::Context, name: &str, px: u32, data: &[u8]) -> TextureHandle {
        ctx.load_texture(name, ColorImage::from_rgba_premultiplied([px as usize, px as usize], data), TextureOptions::LINEAR)
    }

    /// an icon by name (the first name some set has), `px` real pixels on a side, drawn in a colour of its own when given one (a highlighted file: the icon takes
    /// the colour, its shading kept), else as the settings say
    pub fn get_in(&mut self, ctx: &egui::Context, names: &[&str], px: u32, colour: Option<[u8; 3]>) -> Option<TextureId> {
        let px = px.clamp(8, 512);
        let mut name = names.join("|");
        if let Some([r, g, b]) = colour {
            name.push_str(&format!("#{r:02x}{g:02x}{b:02x}"));
        }
        let key = (name, px, false);
        if let Some(t) = self.tex.get(&key) {
            return t.as_ref().map(|t| t.id());
        }
        let made = self.path(names, px).and_then(|p| {
            let bytes = std::fs::read(&p).ok().filter(|b| b.len() <= 8 << 20)?;
            let svg = p.extension().is_some_and(|e| e == "svg");
            let mut data = rasterise(&bytes, svg, px, &self.style)?;
            if let Some(c) = colour {
                // (a one-colour icon (symbolic, or flat white or black) in the colour; one with
                // shading of its own takes it whole, the shading kept)
                if p.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("-symbolic")) || retone(&mut data, c) {
                    mask(&mut data, c);
                } else {
                    colourise(&mut data, c, true);
                }
            } else if p.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("-symbolic")) {
                mask(&mut data, self.ink);
            } else if !retone(&mut data, self.ink) {
                // (in the theme's colour: folders (a folder's icon names end in "folder"), or all;
                // an icon picked for a file by hand keeps its own colours)
                let folder = names.iter().any(|n| *n == "folder" || *n == "inode-directory");
                let own = names.first().is_some_and(|n| n.starts_with('/'));
                if !own && (self.tint >= 2 || self.tint == 1 && folder) {
                    // (every icon: a grey one (a plain page, a light tile) takes the colour whole, as a
                    // folder does: they stayed grey beside the coloured ones)
                    colourise(&mut data, self.accent, folder || self.tint >= 2);
                } else if !own {
                    dimmed(&mut data, self.ink);
                }
            }
            Some(Self::upload(ctx, &key.0, px, &data))
        });
        // (a picture of its own that can't be shown (too big, not a picture): the usual icon, not
        // none (#377))
        if made.is_none() && names.len() > 1 && names[0].starts_with('/') {
            let id = self.get_in(ctx, &names[1..], px, colour);
            let mut rest = names[1..].join("|");
            if let Some([r, g, b]) = colour {
                rest.push_str(&format!("#{r:02x}{g:02x}{b:02x}"));
            }
            let h = self.tex.get(&(rest, px, false)).cloned().flatten();
            self.room();
            self.tex.insert(key, h);
            return id;
        }
        let id = made.as_ref().map(|t| t.id());
        self.room();
        self.tex.insert(key, made);
        id
    }

    /// room for one more picture. Each size asked for is a picture of its own (every step of
    /// the zoom, a custom icon, a highlight's colour), and none was ever let go: past 48 MB
    /// they all are, and made again as they are asked for (#58)
    fn room(&mut self) {
        let bytes: u64 = self.tex.iter().filter(|(_, t)| t.is_some()).map(|(k, _)| k.1 as u64 * k.1 as u64 * 4).sum();
        if bytes > 48 << 20 || self.tex.len() > 6000 {
            self.tex.clear();
        }
    }

    /// a picture put on a file as its icon, made again (changed, or set again (#378))
    pub fn forget_picture(&mut self, path: &str) {
        self.tex.retain(|k, _| !k.0.split('|').any(|n| n.split('#').next() == Some(path)));
        self.paths.retain(|k, _| !k.0.split('|').any(|n| n == path));
    }

    /// one of a side bar style's own drawings, white: tinted where it is put (side_icons.rs)
    pub fn own_drawing(&mut self, ctx: &egui::Context, style: crate::side_icons::Style, what: crate::side_icons::What, px: u32) -> Option<TextureId> {
        let inside = style.drawing(what)?;
        let px = px.clamp(8, 256);
        let key = (format!("own:{}:{what:?}", style.key()), px, false);
        if let Some(t) = self.tex.get(&key) {
            return t.as_ref().map(|t| t.id());
        }
        let made = drawn(&inside, px).map(|d| Self::upload(ctx, &key.0, px, &d));
        let id = made.as_ref().map(|t| t.id());
        self.room();
        self.tex.insert(key, made);
        id
    }

    /// a toolbar glyph: the set's symbolic icon for the first of these names, else our own for
    /// the first name; always drawn in the text colour
    pub fn glyph(&mut self, ctx: &egui::Context, names: &[&str], px: u32) -> Option<TextureId> {
        let ink = self.ink;
        self.glyph_in(ctx, names, px, px, ink)
    }

    /// a glyph in an ink of its own (a menu's dangerous rows, in the error colour), for a place
    /// `at` wide on a screen that isn't scaled: the set's picture for that size is the one drawn,
    /// sharp at the `px` the screen has there (a set's picture for 24 dots is often its 16 one
    /// with air round it: on a screen at 150% the glyph came out small)
    pub fn glyph_in(&mut self, ctx: &egui::Context, names: &[&str], at: u32, px: u32, ink: [u8; 3]) -> Option<TextureId> {
        let px = px.clamp(8, 256);
        let mut name = names.join("|");
        if ink != self.ink {
            name.push_str(&format!("#{:02x}{:02x}{:02x}", ink[0], ink[1], ink[2]));
        }
        if at != px {
            name.push_str(&format!("@{at}"));
        }
        let key = (name, px, true);
        if let Some(t) = self.tex.get(&key) {
            return t.as_ref().map(|t| t.id());
        }
        // (one that can't be drawn bigger without blurring, a PNG: the one for the dots there are)
        let found = self.path(names, at).filter(|p| at == px || p.extension().is_some_and(|e| e == "svg")).or_else(|| self.path(names, px));
        let themed = found.and_then(|p| {
            let bytes = std::fs::read(&p).ok().filter(|b| b.len() <= 8 << 20)?;
            rasterise(&bytes, p.extension().is_some_and(|e| e == "svg"), px, &self.style)
        });
        let data = themed.or_else(|| names.iter().find_map(|n| own_svg(n)).and_then(|svg| rasterise(svg.as_bytes(), true, px, "")));
        let made = data.map(|mut d| {
            mask(&mut d, ink);
            Self::upload(ctx, &key.0, px, &d)
        });
        let id = made.as_ref().map(|t| t.id());
        self.room();
        self.tex.insert(key, made);
        id
    }
}

#[cfg(test)]
mod tint_tests {
    use super::*;

    fn px(r: u8, g: u8, b: u8) -> [u8; 4] {
        [r, g, b, 255]
    }

    #[test]
    fn a_folder_takes_the_accent_its_paper_stays_white() {
        // a blue folder: a darker back, a lighter front, a white sheet and a grey outline
        let mut icon: Vec<u8> = [px(40, 90, 170), px(80, 140, 220), px(250, 250, 250), px(90, 90, 90), [0, 0, 0, 0]].concat();
        let cyan = [0, 220, 230];
        colourise(&mut icon, cyan, true);
        let (h_back, _, l_back) = to_hsl(icon[0] as f32 / 255.0, icon[1] as f32 / 255.0, icon[2] as f32 / 255.0);
        let (h_front, _, l_front) = to_hsl(icon[4] as f32 / 255.0, icon[5] as f32 / 255.0, icon[6] as f32 / 255.0);
        let (h_cyan, _, _) = to_hsl(0.0, 220.0 / 255.0, 230.0 / 255.0);
        assert!((h_back - h_cyan).abs() < 0.01 && (h_front - h_cyan).abs() < 0.01, "cyan now");
        assert!(l_front > l_back, "its shading kept");
        assert_eq!(&icon[8..12], &[250, 250, 250, 255], "the paper");
        assert_eq!(&icon[12..16], &[90, 90, 90, 255], "the outline");
        assert_eq!(&icon[16..20], &[0, 0, 0, 0]);
        // a grey folder takes it whole; a grey document doesn't
        let grey: Vec<u8> = [px(200, 200, 200), px(150, 150, 150)].concat();
        let mut f = grey.clone();
        colourise(&mut f, cyan, true);
        assert!(f[0] < f[2] && f[1] > f[0] + 40, "{f:?}");
        let mut d = grey.clone();
        colourise(&mut d, cyan, false);
        assert_eq!(d, grey);
        // a grey accent changes nothing
        let mut n = icon.clone();
        colourise(&mut n, [128, 128, 128], true);
        assert_eq!(n, icon);
        // back and forth through HSL is the same colour
        let (h, s, l) = to_hsl(0.2, 0.6, 0.9);
        let (r, g, b) = from_hsl(h, s, l);
        assert!((r - 0.2).abs() < 1e-4 && (g - 0.6).abs() < 1e-4 && (b - 0.9).abs() < 1e-4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: u8) -> Vec<u8> {
        let mut v = vec![0u8; 16 * 16 * 4];
        for y in 4..12 {
            for x in 4..12 {
                let i = (y * 16 + x) * 4;
                v[i..i + 4].copy_from_slice(&[w, w, w, 255]);
            }
        }
        v
    }

    #[test]
    fn flat_icons_take_the_text_colour_where_they_would_vanish() {
        let mut white = flat(255);
        assert!(retone(&mut white, [10, 30, 50]), "white on a light theme is redrawn");
        assert_eq!(&white[(8 * 16 + 8) * 4..][..4], &[10, 30, 50, 255]);
        let mut white = flat(255);
        assert!(!retone(&mut white, [235, 235, 240]), "white on a dark theme stays");
        let mut black = flat(0);
        assert!(retone(&mut black, [235, 235, 240]));
        let mut colour = flat(255);
        for y in 4..12 {
            let i = (y * 16 + 5) * 4;
            colour[i..i + 4].copy_from_slice(&[200, 60, 20, 255]);
        }
        assert!(!retone(&mut colour, [10, 30, 50]), "an icon with colour is left alone");
        // (a white page with grey lines: its lines stay, a shade darker on a light window)
        let mut page = flat(255);
        for y in [5, 7, 9] {
            for x in 4..12 {
                let i = (y * 16 + x) * 4;
                page[i..i + 4].copy_from_slice(&[210, 210, 210, 255]);
            }
        }
        assert!(!retone(&mut page, [10, 30, 50]), "a page with lines isn't one flat white");
        dimmed(&mut page, [10, 30, 50]);
        assert!(page[(5 * 16 + 5) * 4] < page[(6 * 16 + 5) * 4] && page[(6 * 16 + 5) * 4] < 215);
    }

    #[test]
    fn our_own_glyphs_draw() {
        for (name, _) in OWN {
            let svg = own_svg(&format!("{name}-symbolic")).unwrap();
            let d = rasterise(svg.as_bytes(), true, 32, "").unwrap();
            assert!(d.chunks_exact(4).any(|q| q[3] > 200), "{name} draws something");
        }
    }

    #[test]
    fn index_files_are_read() {
        let d = std::env::temp_dir().join(format!("strata-icons-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Mine/places/scalable")).unwrap();
        std::fs::create_dir_all(d.join("Mine/places/16")).unwrap();
        std::fs::write(d.join("Mine/index.theme"), "[Icon Theme]\nName=Mine\nInherits=Papa,hicolor\nDirectories=places/16,places/scalable\n\n[places/16]\nSize=16\nType=Fixed\n\n[places/scalable]\nSize=64\nMinSize=8\nMaxSize=512\nType=Scalable\n").unwrap();
        std::fs::write(d.join("Mine/places/scalable/folder.svg"), "<svg/>").unwrap();
        std::fs::write(d.join("Mine/places/16/folder.png"), "x").unwrap();
        let (set, inh) = parse(&d.join("Mine")).unwrap();
        assert_eq!(inh, ["Papa", "hicolor"]);
        assert_eq!(set.dirs.len(), 2);
        assert!(set.find("folder", 16).unwrap().ends_with("places/16/folder.png"));
        assert!(set.find("folder", 96).unwrap().ends_with("places/scalable/folder.svg"));
        assert!(set.find("nothing", 96).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a folder's icon picked by hand is found in a set further down too (monolith #123: the top
    /// set's plain folder was shown for every pick it didn't hold itself)
    #[test]
    fn a_picked_icon_is_found_in_any_set() {
        let d = std::env::temp_dir().join(format!("strata-icons-p-{}", std::process::id()));
        for (set, icon) in [("Top", "folder"), ("Under", "applications-games")] {
            std::fs::create_dir_all(d.join(set).join("x/scalable")).unwrap();
            std::fs::write(d.join(set).join("index.theme"), format!("[Icon Theme]\nName={set}\nDirectories=x/scalable\n\n[x/scalable]\nSize=64\nMinSize=8\nMaxSize=512\nType=Scalable\n")).unwrap();
            std::fs::write(d.join(set).join(format!("x/scalable/{icon}.svg")), "<svg/>").unwrap();
        }
        let chain = vec![parse(&d.join("Top")).unwrap().0, parse(&d.join("Under")).unwrap().0];
        assert!(in_chain(&chain, Some("applications-games"), &["folder"], 96).unwrap().ends_with("Under/x/scalable/applications-games.svg"));
        // (a pick no set has any more: the usual one)
        assert!(in_chain(&chain, Some("gone"), &["folder"], 96).unwrap().ends_with("Top/x/scalable/folder.svg"));
        // (the usual names: set by set, as before)
        assert!(in_chain(&chain, None, &["applications-games", "folder"], 96).unwrap().ends_with("Top/x/scalable/folder.svg"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// two scalable folders (as YAMIS: a small design for 8–28 px, the big one 29–512): each size
    /// gets the design made for it, whichever folder is listed first
    #[test]
    fn scalable_ranges_are_kept() {
        let d = std::env::temp_dir().join(format!("strata-icons-r-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Y/places/scalable")).unwrap();
        std::fs::create_dir_all(d.join("Y/places/16")).unwrap();
        std::fs::write(d.join("Y/index.theme"), "[Icon Theme]\nName=Y\nDirectories=places/16,places/scalable\n\n[places/16]\nSize=24\nMinSize=8\nMaxSize=28\nType=Scalable\n\n[places/scalable]\nSize=64\nMinSize=29\nMaxSize=512\nType=Scalable\n").unwrap();
        std::fs::write(d.join("Y/places/scalable/folder.svg"), "<svg/>").unwrap();
        std::fs::write(d.join("Y/places/16/folder.svg"), "<svg/>").unwrap();
        let (set, _) = parse(&d.join("Y")).unwrap();
        assert!(set.find("folder", 18).unwrap().ends_with("places/16/folder.svg"));
        assert!(set.find("folder", 72).unwrap().ends_with("places/scalable/folder.svg"));
        assert!(set.find("folder", 600).unwrap().ends_with("places/scalable/folder.svg"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// a folder's size the same whichever order its lines are in (#677)
    #[test]
    fn scale_before_size_is_the_same() {
        let d = std::env::temp_dir().join(format!("strata-icons-s-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Z")).unwrap();
        std::fs::write(d.join("Z/index.theme"), "[Icon Theme]\nName=Z\n\n[a@2x]\nScale=2\nSize=24\nType=Fixed\n\n[b@2x]\nSize=24\nScale=2\nType=Fixed\n\n[c]\nType=Scalable\nScale=2\nSize=16\nMinSize=8\nMaxSize=32\n").unwrap();
        let (set, _) = parse(&d.join("Z")).unwrap();
        let got: Vec<(u32, u32, u32)> = set.dirs.iter().map(|x| (x.size, x.min, x.max)).collect();
        assert_eq!(got, [(48, 48, 48), (48, 48, 48), (32, 16, 64)]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
