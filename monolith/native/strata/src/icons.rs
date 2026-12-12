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
    let mut cur: Option<Dir> = None;
    let mut kind_fixed = false;
    let mut threshold = 2u32;
    let mut close = |cur: &mut Option<Dir>, fixed: bool, threshold: u32| {
        if let Some(mut d) = cur.take() {
            if !d.scalable && !fixed {
                // (Threshold: good for sizes a little either way)
                d.min = d.size.saturating_sub(threshold);
                d.max = d.size + threshold;
            }
            dirs.push(d);
        }
    };
    for l in text.lines() {
        let l = l.trim();
        if let Some(sec) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            close(&mut cur, kind_fixed, threshold);
            kind_fixed = false;
            threshold = 2;
            if sec != "Icon Theme" {
                cur = Some(Dir { path: sec.to_string(), size: 48, min: 48, max: 48, scalable: false });
            }
        } else if let Some((k, v)) = l.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            match (&mut cur, k) {
                (None, "Inherits") => inherits = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
                (Some(d), "Size") => {
                    d.size = v.parse().unwrap_or(48);
                    d.min = d.size;
                    d.max = d.size;
                }
                (Some(d), "Scale") => {
                    // (a ×2 folder holds pictures twice the size it says)
                    let k: u32 = v.parse().unwrap_or(1);
                    if k > 1 {
                        d.size *= k;
                        d.min *= k;
                        d.max *= k;
                    }
                }
                (Some(d), "MinSize") => d.min = v.parse().unwrap_or(d.min),
                (Some(d), "MaxSize") => d.max = v.parse().unwrap_or(d.max),
                (Some(_), "Threshold") => threshold = v.parse().unwrap_or(2),
                (Some(d), "Type") => {
                    d.scalable = v == "Scalable";
                    kind_fixed = v == "Fixed";
                }
                _ => {}
            }
        }
    }
    close(&mut cur, kind_fixed, threshold);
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
    mask(px, ink);
    true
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
];

fn own_svg(name: &str) -> Option<String> {
    let key = name.trim_end_matches("-symbolic");
    let d = OWN.iter().find(|(n, _)| *n == key)?.1;
    let w = if key == "open-menu" { 2.2 } else { 1.5 };
    Some(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path d="{d}" fill="none" stroke="#fff" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##))
}

impl Icons {
    pub fn new(theme: &str, t: &Theme) -> Icons {
        Icons { theme: theme.to_string(), chain: chain_of(theme), paths: HashMap::new(), tex: HashMap::new(), ink: [t.text.r(), t.text.g(), t.text.b()], style: style_for(t), all: None }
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
        if style != self.style {
            self.style = style;
            self.ink = [t.text.r(), t.text.g(), t.text.b()];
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
        'all: for set in &self.chain {
            for n in names {
                if let Some(p) = set.find(n, px) {
                    found = Some(p);
                    break 'all;
                }
            }
        }
        if found.is_none() {
            for n in names {
                for ext in ["svg", "png"] {
                    let p = PathBuf::from(format!("/usr/share/pixmaps/{n}.{ext}"));
                    if p.is_file() {
                        found = Some(p);
                    }
                }
            }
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

    /// an icon by name (the first name some set has), `px` real pixels on a side
    pub fn get(&mut self, ctx: &egui::Context, names: &[&str], px: u32) -> Option<TextureId> {
        let px = px.clamp(8, 512);
        let key = (names.join("|"), px, false);
        if let Some(t) = self.tex.get(&key) {
            return t.as_ref().map(|t| t.id());
        }
        let made = self.path(names, px).and_then(|p| {
            let bytes = std::fs::read(&p).ok().filter(|b| b.len() <= 8 << 20)?;
            let svg = p.extension().is_some_and(|e| e == "svg");
            let mut data = rasterise(&bytes, svg, px, &self.style)?;
            if p.file_stem().is_some_and(|s| s.to_string_lossy().ends_with("-symbolic")) {
                mask(&mut data, self.ink);
            } else {
                retone(&mut data, self.ink);
            }
            Some(Self::upload(ctx, &key.0, px, &data))
        });
        let id = made.as_ref().map(|t| t.id());
        self.tex.insert(key, made);
        id
    }

    /// a toolbar glyph: the set's symbolic icon for the first of these names, else our own for
    /// the first name; always drawn in the text colour
    pub fn glyph(&mut self, ctx: &egui::Context, names: &[&str], px: u32) -> Option<TextureId> {
        let px = px.clamp(8, 256);
        let key = (names.join("|"), px, true);
        if let Some(t) = self.tex.get(&key) {
            return t.as_ref().map(|t| t.id());
        }
        let themed = self.path(names, px).and_then(|p| {
            let bytes = std::fs::read(&p).ok().filter(|b| b.len() <= 8 << 20)?;
            rasterise(&bytes, p.extension().is_some_and(|e| e == "svg"), px, &self.style)
        });
        let data = themed.or_else(|| names.iter().find_map(|n| own_svg(n)).and_then(|svg| rasterise(svg.as_bytes(), true, px, "")));
        let made = data.map(|mut d| {
            mask(&mut d, self.ink);
            Self::upload(ctx, &key.0, px, &d)
        });
        let id = made.as_ref().map(|t| t.id());
        self.tex.insert(key, made);
        id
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
}
