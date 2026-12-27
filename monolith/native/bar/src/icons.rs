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
    // (a profile's picture is drawn with no desktop to ask: it's told)
    if crate::settings::rehearsing() { return std::env::var("MONOLITH_ICON_THEME").ok().filter(|t| !t.is_empty()).unwrap_or_else(|| "hicolor".into()); }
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
    /// the ink the kept pictures were made for (see `retone`)
    ink: ((u8, u8, u8), bool),
    /// a theme's folders that are really there, nearest size first, for a size asked (and when
    /// that was worked out). An icon was looked for in every folder a theme names under every
    /// place themes can be: 12 000 looks for one that isn't in any, 60 to 100 ms each time an app
    /// with no icon of its own showed up, the dock's or the start menu's whole drawing held
    dirs: HashMap<(String, u32), (std::sync::Arc<Vec<String>>, std::time::Instant)>,
    /// folders looked at: there or not, and when (one not there is looked at again after a
    /// while: an app installed since may have brought it)
    there: HashMap<String, (bool, std::time::Instant)>,
}

/// how long a folder that wasn't there is taken as still not there
const ABSENT_SECS: u64 = 30;

// The shell's text colour, for icons that are one flat colour (set as the palette is read).
static INK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x00ff_ffff);
// Its accent, for them when they're to follow the theme's colours (Settings → Appearance → Dark
// mode, font & icons → Icon colour)
static ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x00ff_ffff);
fn packed((r, g, b): (u8, u8, u8)) -> u32 { ((r as u32) << 16) | ((g as u32) << 8) | b as u32 }
pub fn set_inks(text: (u8, u8, u8), accent: (u8, u8, u8)) {
    INK.store(packed(text), std::sync::atomic::Ordering::Relaxed);
    ACCENT.store(packed(accent), std::sync::atomic::Ordering::Relaxed);
}
/// the colour one-colour icons are drawn in, and whether it was picked (the accent or a colour of
/// your own): then every one of them takes it, not only those that couldn't be seen
pub fn ink_now() -> ((u8, u8, u8), bool) {
    let un = |v: u32| ((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let text = un(INK.load(std::sync::atomic::Ordering::Relaxed));
    match crate::settings::current()["icons"]["colour"].as_str() {
        Some("accent") => (un(ACCENT.load(std::sync::atomic::Ordering::Relaxed)), true),
        Some(c) if c.starts_with('#') => crate::dock::code(c).map_or((text, false), |c| (c, true)),
        _ => (text, false),
    }
}

/// what an icon that follows the colour scheme (`currentColor`, ColorScheme-Text: YAMIS, Breeze) is told its colour is
fn style_for(ink: (u8, u8, u8)) -> String {
    let hex = format!("#{:02x}{:02x}{:02x}", ink.0, ink.1, ink.2);
    format!("svg {{ color: {hex}; }} .ColorScheme-Text, .ColorScheme-ButtonText {{ color: {hex}; }}")
}

/// An icon that is one flat white (a white-on-clear icon pack such as YAMIS, whose colour is
/// written into its files) can't be seen on a light style's panels, nor a flat black one on a
/// dark style's: such an icon is drawn in the shell's text colour `ink` (R, G, B) instead, its
/// shape and soft edges kept. Icons with any colour or shading of their own are left alone.
/// With a colour `picked` for them, every flat white or black icon is drawn in it.
/// The picture is premultiplied, blue first. True when it was recoloured.
pub fn retone(pm: &mut Pixmap, ink: (u8, u8, u8), picked: bool) -> bool {
    if picked { return retone_flat(pm, ink, true) || retone_flat(pm, ink, false); }
    let ink_lum = 0.2126 * ink.0 as f32 + 0.7152 * ink.1 as f32 + 0.0722 * ink.2 as f32;
    // (a mid-grey ink goes with either: nothing to do)
    let want_white = if ink_lum < 110.0 { true } else if ink_lum > 150.0 { false } else { return false };
    retone_flat(pm, ink, want_white)
}
/// an icon of one flat white (`want_white`) or black drawn in `ink`; any other left alone
fn retone_flat(pm: &mut Pixmap, ink: (u8, u8, u8), want_white: bool) -> bool {
    // (its lightest and darkest solid parts: a white page with grey lines on it isn't one flat
    // white, and drawn in the ink it was a black blot with the lines gone)
    let (mut lo, mut hi) = (255i32, 0i32);
    let (mut seen, mut flat) = (0u32, 0u32);
    for q in pm.data().chunks_exact(4) {
        let a = q[3] as u32;
        if a <= 40 { continue; }
        seen += 1;
        let un = |v: u8| (v as u32 * 255 / a).min(255) as i32;
        let (b, g, r) = (un(q[0]), un(q[1]), un(q[2]));
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        if mx - mn < 22 && (if want_white { mn > 205 } else { mx < 56 }) { flat += 1; }
        if a > 230 { lo = lo.min(mn); hi = hi.max(mx); }
    }
    if want_white && hi - lo > 24 { return false; }
    if seen < 12 || (flat as f32) < seen as f32 * 0.99 { return false; }
    for q in pm.data_mut().chunks_exact_mut(4) {
        let a = q[3] as u32;
        if a == 0 { continue; }
        q[0] = (ink.2 as u32 * a / 255) as u8; q[1] = (ink.1 as u32 * a / 255) as u8; q[2] = (ink.0 as u32 * a / 255) as u8;
    }
    true
}

// (kept between one launcher and the next: reading the theme and decoding every icon again was
// most of a 200 ms first frame each time it opened. Same theme and colour only)
thread_local! { static KEPT: std::cell::RefCell<Option<Icons>> = const { std::cell::RefCell::new(None) }; }

impl Drop for Icons {
    fn drop(&mut self) {
        if self.order.is_empty() { return; }
        let me = Icons { themes: std::mem::take(&mut self.themes), order: std::mem::take(&mut self.order), style: std::mem::take(&mut self.style), found: std::mem::take(&mut self.found), ink: self.ink, dirs: std::mem::take(&mut self.dirs), there: std::mem::take(&mut self.there) };
        // (one kept at most: the one already there is let go once the slot is free, emptied so
        // it doesn't try to keep itself)
        // (a thread that is ending has no slot any more: let go for good. Handed over all the
        // same, it was dropped by the refusal, tried to keep itself again, and so on without end:
        // the stack ran out and the whole program died with the thread)
        let mut me = Some(me);
        match KEPT.try_with(|k| me.take().and_then(|m| k.borrow_mut().replace(m))) {
            Ok(Some(mut old)) => old.order.clear(),
            Ok(None) => {}
            Err(_) => if let Some(m) = me.as_mut() { m.order.clear(); },
        }
    }
}

impl Icons {
    /// (`_text_hex`: what callers took the text's colour to be; several passed plain white, and
    /// their icons from a pack that follows the colour scheme stayed white on a light style: the
    /// dock's, the taskbar's, notifications'. Every list follows the shell's text colour now, and
    /// follows it when the style changes: see `get`)
    pub fn new(_text_hex: &str) -> Self {
        let style = style_for(ink_now().0);
        let theme = current();
        if let Some(k) = KEPT.with(|k| k.borrow_mut().take()) {
            if k.style == style && k.order.first() == Some(&theme) { return k; }
        }
        let mut me = Icons { themes: HashMap::new(), order: Vec::new(), found: HashMap::new(), ink: ink_now(), style, dirs: HashMap::new(), there: HashMap::new() };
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
        // (a name, not a way out of the theme's folders)
        if name.split('/').any(|part| part == "..") { return None; }
        let bases = bases();
        for t in self.order.clone() {
            for d in self.dirs_of(&t, size, &bases).iter() {
                for ext in ["svg", "png"] {
                    let p = PathBuf::from(format!("{d}/{name}.{ext}"));
                    if p.is_file() { return Some(p); }
                }
            }
        }
        ["svg", "png", "xpm"].iter().map(|e| PathBuf::from(crate::helper::data_file(&format!("pixmaps/{name}.{e}")))).find(|p| p.is_file() && !p.to_string_lossy().ends_with(".xpm"))
    }

    /// a theme's folders that exist, in the order an icon `size` big is looked for in them:
    /// closest size first (a scalable one counts as exact when it covers the size), and for each
    /// the places themes can be, in their order
    fn dirs_of(&mut self, t: &str, size: u32, bases: &[String]) -> std::sync::Arc<Vec<String>> {
        let key = (t.to_string(), size);
        if let Some((l, at)) = self.dirs.get(&key) { if at.elapsed().as_secs() < ABSENT_SECS { return l.clone(); } }
        let mut there = std::mem::take(&mut self.there);
        let mut is_dir = |p: &str| -> bool {
            match there.get(p) {
                Some((y, at)) if *y || at.elapsed().as_secs() < ABSENT_SECS => *y,
                _ => { let y = std::path::Path::new(p).is_dir(); there.insert(p.to_string(), (y, std::time::Instant::now())); y }
            }
        };
        let roots: Vec<String> = bases.iter().map(|b| format!("{b}/{t}")).filter(|r| is_dir(r)).collect();
        let mut out = Vec::new();
        if let Some(theme) = self.theme(t) {
            let mut ds: Vec<&Dir> = theme.dirs.iter().collect();
            ds.sort_by_key(|d| if d.scalable && size >= d.min && size <= d.max { 0 } else { (d.size as i64 - size as i64).unsigned_abs() as u32 + 1 });
            for d in ds {
                for r in &roots {
                    let p = format!("{r}/{}", d.path);
                    if is_dir(&p) { out.push(p); }
                }
            }
        }
        self.there = there;
        let out = std::sync::Arc::new(out);
        self.dirs.insert(key, (out.clone(), std::time::Instant::now()));
        out
    }

    /// an icon read again next time it's asked for (a tray app's, changed in place: #409)
    pub fn forget(&mut self, name: &str, px: u32) { self.found.remove(&format!("{name}@{px}")); }

    /// an icon `px` big, its colours swapped for the bar's buffers (B, G, R, A). One you gave an app
    /// (appicons.rs) in the place of its own, as long as it's there
    pub fn get(&mut self, name: &str, px: u32) -> Option<&Pixmap> {
        if let Some(n) = name.strip_prefix(crate::appicons::OWN) { return self.of_name(n, px); }
        if let Some(n) = crate::appicons::named(name) {
            let n = n.strip_prefix(crate::appicons::OWN).unwrap_or(&n);
            if self.of_name(n, px).is_some() { return self.of_name(n, px); }
        }
        self.of_name(name, px)
    }
    fn of_name(&mut self, name: &str, px: u32) -> Option<&Pixmap> {
        // (the style went light or dark: the one-colour icons are made again in the new ink)
        let ink = ink_now();
        if self.ink != ink { self.ink = ink; self.style = style_for(ink.0); self.found.clear(); }
        let key = format!("{name}@{px}");
        if !self.found.contains_key(&key) {
            let pm = self.file(name, px).and_then(|f| render(&f, px, &self.style)).map(|mut pm| { retone(&mut pm, ink.0, ink.1); pm });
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

/// an icon's file as `Icons::get` would show it (its own colours, or the shell's ink)
pub fn shown(path: &std::path::Path, px: u32) -> Option<Pixmap> {
    let ink = ink_now();
    let mut pm = render(&path.to_path_buf(), px, &style_for(ink.0))?;
    retone(&mut pm, ink.0, ink.1);
    Some(pm)
}

/// the folders a pack's icons are in, each with its place in the pack ("apps/scalable"), how
/// manyth pack it's from and how big its icons are (one that scales: 512). `alone`: only this
/// pack's, not those it leans on nor the apps' own (hicolor)
pub fn folders(pack: &str, alone: bool) -> Vec<((String, String, usize), u32)> {
    let mut me = Icons { themes: HashMap::new(), order: Vec::new(), found: HashMap::new(), ink: ink_now(), style: String::new(), dirs: HashMap::new(), there: HashMap::new() };
    let (mut queue, mut order) = (vec![pack.to_string()], Vec::<String>::new());
    while !queue.is_empty() {
        let t = queue.remove(0);
        if order.contains(&t) || t.contains('/') || t == ".." { continue; }
        if let Some(th) = me.theme(&t).filter(|_| !alone) { queue.extend(th.inherits.clone()); }
        order.push(t);
    }
    if !alone && !order.iter().any(|t| t == "hicolor") { order.push("hicolor".into()); }
    let mut out = Vec::new();
    for (k, t) in order.iter().enumerate() {
        for b in bases() {
            for d in me.theme(t).map(|th| th.dirs.as_slice()).unwrap_or_default() {
                let p = format!("{b}/{t}/{}", d.path);
                if d.path.split('/').any(|x| x == "..") || !std::path::Path::new(&p).is_dir() { continue; }
                out.push(((p, d.path.clone(), k), if d.scalable { 512 } else { d.size }));
            }
        }
    }
    if !alone { for d in crate::launcher::dirs() { let p = format!("{d}/pixmaps"); if std::path::Path::new(&p).is_dir() { out.push(((p, "apps".into(), order.len()), 48)); } } }
    out
}

/// a picture file (an icon, a cursor's preview) at `px`, whole, in the buffers' order
pub fn file(path: &PathBuf, px: u32) -> Option<Pixmap> { render(path, px, "") }

fn render(path: &PathBuf, px: u32, style: &str) -> Option<Pixmap> {
    // (an icon another program names by its path (a tray item, a notification): an ordinary file
    // of an icon's size, not one that fills the memory read or drawn)
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 32 * 1024 * 1024) { return None; }
    let bytes = std::fs::read(path).ok()?;
    if crate::wall::too_big(&bytes) { return None; }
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

#[cfg(test)]
mod tone_test {
    use super::*;
    fn pic(f: impl Fn(u32, u32) -> [u8; 4]) -> Pixmap {
        let mut p = Pixmap::new(32, 32).unwrap();
        for y in 0..32 { for x in 0..32 { let i = ((y * 32 + x) * 4) as usize; p.data_mut()[i..i + 4].copy_from_slice(&f(x, y)); } }
        p
    }
    /// a flat white icon (soft edges and all) turns dark on a light style and stays as it is on a
    /// dark one; an icon with colour in it is never touched
    #[test]
    fn white_icons_take_the_ink_on_light_styles() {
        let white = |x: u32, y: u32| { if (8..24).contains(&x) && (8..24).contains(&y) { let a = if x == 8 || x == 23 { 128u8 } else { 255 }; [a, a, a, a] } else { [0, 0, 0, 0] } };
        let mut p = pic(white);
        assert!(retone(&mut p, (6, 38, 56), false));
        let q = &p.data()[(16 * 32 + 16) * 4..][..4];
        assert_eq!(q, &[56, 38, 6, 255], "blue first, the ink");
        let e = &p.data()[(16 * 32 + 8) * 4..][..4];
        assert_eq!(e[3], 128, "a soft edge keeps how solid it is");
        assert!(e[0] <= 128 && e[2] < 8);
        let mut p = pic(white);
        assert!(!retone(&mut p, (230, 230, 240), false), "white on a dark style: left alone");
        assert!(retone(&mut p.clone(), (255, 30, 60), true), "a colour picked for them: this one too");
        let colourful = |x: u32, y: u32| if (8..24).contains(&x) && (8..24).contains(&y) { if x < 16 { [255, 255, 255, 255] } else { [200, 80, 20, 255] } } else { [0, 0, 0, 0] };
        let mut p = pic(colourful);
        let before = p.data().to_vec();
        assert!(!retone(&mut p, (6, 38, 56), false));
        assert_eq!(p.data(), &before[..]);
        // (and a flat black one on a dark style)
        let black = |x: u32, y: u32| if (8..24).contains(&x) && (8..24).contains(&y) { [0, 0, 0, 255] } else { [0, 0, 0, 0] };
        let mut p = pic(black);
        assert!(retone(&mut p, (230, 230, 240), false));
        assert_eq!(&p.data()[(16 * 32 + 16) * 4..][..4], &[240, 230, 230, 255]);
    }

    /// `MONO_ICON=/path/to/icon.svg MONO_ICON_OUT=dir cargo test --release icons::tone_test::a_real -- --ignored`:
    /// a real icon as a light style draws it (light.png) and as a dark one does (dark.png)
    #[test]
    #[ignore]
    fn a_real_icon_both_ways() {
        let (Some(f), Some(out)) = (std::env::var_os("MONO_ICON"), std::env::var_os("MONO_ICON_OUT")) else { return };
        for (name, ink) in [("light", (3u8, 36u8, 58u8)), ("dark", (229u8, 225u8, 233u8))] {
            let mut p = render(&PathBuf::from(&f), 96, &style_for(ink)).unwrap();
            let did = retone(&mut p, ink, false);
            eprintln!("{name}: recoloured {did}");
            for q in p.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
            p.save_png(std::path::Path::new(&out).join(format!("{name}.png"))).unwrap();
        }
    }
}
