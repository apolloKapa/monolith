//! App icons, found the freedesktop way (your icon theme, the themes it inherits, then hicolor;
//! the size closest to the one wanted; SVG or PNG; /usr/share/pixmaps last) and drawn with resvg.
//! Themes that follow the colour scheme (YAMIS, Breeze: `currentColor`, ColorScheme-Text) are
//! given the shell's text colour.

use std::collections::HashMap;
use std::path::PathBuf;

use tiny_skia::{Pixmap, Transform};

struct Dir { path: String, size: u32, min: u32, max: u32, scalable: bool }
struct Theme { dirs: Vec<Dir>, inherits: Vec<String> }

fn bases() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut v = vec![format!("{home}/.local/share/icons"), format!("{home}/.icons")];
    for d in std::env::var("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into()).split(':') { v.push(format!("{d}/icons")); }
    v
}

/// the icon theme in use: GNOME's setting (GTK apps), else qt6ct's, else hicolor
pub fn current() -> String {
    let gs = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "icon-theme"]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_string()).filter(|s| !s.is_empty());
    gs.or_else(|| {
        let home = std::env::var("HOME").unwrap_or_default();
        std::fs::read_to_string(format!("{home}/.config/qt6ct/qt6ct.conf")).ok()?.lines()
            .find_map(|l| l.strip_prefix("icon_theme=").map(|s| s.trim().to_string()))
    }).unwrap_or_else(|| "hicolor".into())
}

pub struct Icons {
    themes: HashMap<String, Option<Theme>>,
    order: Vec<String>,
    style: String,
    found: HashMap<String, Option<Pixmap>>,
}

// (kept between one launcher and the next: reading the theme and decoding every icon again was
// most of a 200 ms first frame each time it opened. Same theme and colour only)
thread_local! { static KEPT: std::cell::RefCell<Option<Icons>> = const { std::cell::RefCell::new(None) }; }

impl Drop for Icons {
    fn drop(&mut self) {
        if self.order.is_empty() { return; }
        let me = Icons { themes: std::mem::take(&mut self.themes), order: std::mem::take(&mut self.order), style: std::mem::take(&mut self.style), found: std::mem::take(&mut self.found) };
        // (one kept at most: the one already there is let go once the slot is free, emptied so
        // it doesn't try to keep itself)
        if let Ok(Some(mut old)) = KEPT.try_with(|k| k.borrow_mut().replace(me)) { old.order.clear(); }
    }
}

impl Icons {
    pub fn new(text_hex: &str) -> Self {
        let style = format!("svg {{ color: {text_hex}; }} .ColorScheme-Text, .ColorScheme-ButtonText {{ color: {text_hex}; }}");
        let theme = current();
        if let Some(k) = KEPT.with(|k| k.borrow_mut().take()) {
            if k.style == style && k.order.first() == Some(&theme) { return k; }
        }
        let mut me = Icons { themes: HashMap::new(), order: Vec::new(), found: HashMap::new(),
            style: format!("svg {{ color: {text_hex}; }} .ColorScheme-Text, .ColorScheme-ButtonText {{ color: {text_hex}; }}") };
        // the theme, what it inherits (in order, each once), hicolor last
        let mut queue = vec![current()];
        while let Some(t) = queue.first().cloned() {
            queue.remove(0);
            if me.order.contains(&t) { continue; }
            me.order.push(t.clone());
            if let Some(th) = me.theme(&t) { queue.extend(th.inherits.clone()); }
        }
        if !me.order.iter().any(|t| t == "hicolor") { me.order.push("hicolor".into()); }
        me
    }

    fn theme(&mut self, name: &str) -> Option<&Theme> {
        if !self.themes.contains_key(name) {
            let t = bases().into_iter().find_map(|b| std::fs::read_to_string(format!("{b}/{name}/index.theme")).ok()).map(|s| parse(&s));
            self.themes.insert(name.to_string(), t);
        }
        self.themes.get(name).and_then(|t| t.as_ref())
    }

    fn file(&mut self, name: &str, size: u32) -> Option<PathBuf> {
        if name.starts_with('/') { return std::path::Path::new(name).is_file().then(|| PathBuf::from(name)); }
        let bases = bases();
        for t in self.order.clone() {
            let Some(theme) = self.theme(&t) else { continue };
            // closest size first; a scalable one counts as exact when it covers the size
            let mut dirs: Vec<&Dir> = theme.dirs.iter().collect();
            dirs.sort_by_key(|d| if d.scalable && size >= d.min && size <= d.max { 0 } else { (d.size as i64 - size as i64).unsigned_abs() as u32 + 1 });
            for d in dirs {
                for b in &bases {
                    for ext in ["svg", "png"] {
                        let p = PathBuf::from(format!("{b}/{t}/{}/{name}.{ext}", d.path));
                        if p.is_file() { return Some(p); }
                    }
                }
            }
        }
        ["svg", "png", "xpm"].iter().map(|e| PathBuf::from(format!("/usr/share/pixmaps/{name}.{e}"))).find(|p| p.is_file() && !p.to_string_lossy().ends_with(".xpm"))
    }

    /// an icon `px` big, its colours swapped for the bar's buffers (B, G, R, A)
    pub fn get(&mut self, name: &str, px: u32) -> Option<&Pixmap> {
        let key = format!("{name}@{px}");
        if !self.found.contains_key(&key) {
            let pm = self.file(name, px).and_then(|f| render(&f, px, &self.style));
            self.found.insert(key.clone(), pm);
        }
        self.found.get(&key).and_then(|p| p.as_ref())
    }
}

fn parse(text: &str) -> Theme {
    let mut dirs = Vec::new();
    let mut inherits = Vec::new();
    let mut sect = String::new();
    let mut cur: Option<Dir> = None;
    let mut listed: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if let Some(d) = cur.take() { if listed.contains(&d.path) || std::path::Path::new(&d.path).components().count() >= 2 { dirs.push(d); } }
            sect = line.trim_matches(|c| c == '[' || c == ']').to_string();
            if sect != "Icon Theme" { cur = Some(Dir { path: sect.clone(), size: 48, min: 0, max: 0, scalable: false }); }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if sect == "Icon Theme" {
            if k == "Inherits" { inherits = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(); }
            if k == "Directories" || k == "ScaledDirectories" { listed.extend(v.split(',').map(|s| s.trim().to_string())); }
        } else if let Some(d) = &mut cur {
            match k {
                "Size" => d.size = v.parse().unwrap_or(48),
                "MinSize" => d.min = v.parse().unwrap_or(0),
                "MaxSize" => d.max = v.parse().unwrap_or(0),
                "Type" => d.scalable = v == "Scalable",
                _ => {}
            }
        }
    }
    if let Some(d) = cur.take() { if listed.contains(&d.path) || std::path::Path::new(&d.path).components().count() >= 2 { dirs.push(d); } }
    for d in &mut dirs { if d.min == 0 { d.min = d.size; } if d.max == 0 { d.max = if d.scalable { 512 } else { d.size }; } }
    Theme { dirs, inherits }
}

/// a picture file (an icon, a cursor's preview) at `px`, whole, in the buffers' order
pub fn file(path: &PathBuf, px: u32) -> Option<Pixmap> { render(path, px, "") }

fn render(path: &PathBuf, px: u32, style: &str) -> Option<Pixmap> {
    let bytes = std::fs::read(path).ok()?;
    let mut pm = if path.extension().is_some_and(|e| e == "svg") {
        let opt = resvg::usvg::Options { style_sheet: Some(style.to_string()), ..Default::default() };
        let tree = resvg::usvg::Tree::from_data(&bytes, &opt).ok()?;
        let size = tree.size();
        let k = px as f32 / size.width().max(size.height());
        let mut pm = Pixmap::new(px, px)?;
        let (dx, dy) = ((px as f32 - size.width() * k) / 2.0, (px as f32 - size.height() * k) / 2.0);
        resvg::render(&tree, Transform::from_row(k, 0.0, 0.0, k, dx, dy), &mut pm.as_mut());
        pm
    } else {
        let src = Pixmap::decode_png(&bytes).ok()?;
        let mut pm = Pixmap::new(px, px)?;
        let k = px as f32 / src.width().max(src.height()) as f32;
        pm.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(k, k), None);
        pm
    };
    // (the buffers are B, G, R, A)
    for px in pm.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
    Some(pm)
}
