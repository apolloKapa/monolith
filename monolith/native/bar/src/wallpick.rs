//! The wallpaper picker: your wallpapers folder as a grid (the shell's own thumbnails, decoded on
//! a thread only for the rows in view), the one in use marked; a click or Enter sets it, written
//! to the setting the shell reads (wallpaper.path), so both shells agree.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender as StdSender};

use calloop::channel::Sender;
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;

pub const W: u32 = 900;
pub const H: u32 = 600;
pub const COLS: usize = 4;
const PAD: f32 = 18.0;
const GAP: f32 = 12.0;
const HEAD: f32 = 44.0;
pub const TW: u32 = 201;
pub const TH: u32 = 113;

fn settings() -> PathBuf { PathBuf::from(format!("{}/.config/monolith/next.json", std::env::var("HOME").unwrap_or_default())) }

/// the wallpapers folder (Settings → Wallpaper, as the shell finds it)
fn dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let read = |p: String| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    read(settings().to_string_lossy().to_string()).and_then(|v| v["wallpaper"]["dir"].as_str().map(PathBuf::from))
        .or_else(|| read(format!("{home}/.config/monolith/settings.json")).and_then(|v| v["wallpaperDir"].as_str().map(PathBuf::from)))
        .unwrap_or_else(|| PathBuf::from(format!("{home}/Pictures/Wallpapers")))
}

pub fn current() -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(settings()).ok()?).ok()?;
    v["wallpaper"]["path"].as_str().map(String::from)
}

/// the pictures (and videos) in the folder and its Live folder, by name
pub fn list() -> Vec<PathBuf> {
    let d = dir();
    let mut out = Vec::new();
    for folder in [d.clone(), d.join("Live")] {
        let Ok(rd) = std::fs::read_dir(&folder) else { continue };
        for f in rd.flatten() {
            let p = f.path();
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if p.is_file() && ["jpg", "jpeg", "png", "mp4", "webm", "mkv", "mov"].contains(&ext.as_str()) { out.push(p); }
        }
    }
    out.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
    out
}

/// a thumbnail `TW` x `TH`: the shell's (pictures' 960 px ones, videos' stills), else the picture
fn thumb(p: &Path) -> Option<Pixmap> {
    let home = std::env::var("HOME").unwrap_or_default();
    let key = format!("{:x}", md5::compute(p.to_string_lossy().as_bytes()));
    let video = p.extension().is_some_and(|e| ["mp4", "webm", "mkv", "mov"].contains(&e.to_string_lossy().to_lowercase().as_str()));
    let cached = if video { PathBuf::from(format!("{home}/.cache/monolith/live-thumbs/{key}.jpg")) } else { PathBuf::from(format!("{home}/.cache/monolith/wall-thumbs/{key}-960.jpg")) };
    let src = if cached.is_file() { cached } else if video { return None } else { p.to_path_buf() };
    let px = crate::wall::render(&src, TW, TH)?;
    Pixmap::from_vec(px, IntSize::from_wh(TW, TH)?)
}

/// thumbnails made one after another, the ones asked for last first (what's in view now)
pub fn worker(asks: Receiver<(usize, PathBuf)>, tx: Sender<(usize, Option<Pixmap>)>) {
    std::thread::spawn(move || {
        let mut queue: Vec<(usize, PathBuf)> = Vec::new();
        loop {
            if queue.is_empty() { match asks.recv() { Ok(a) => queue.push(a), Err(_) => return } }
            // (the picker closed: stop, the rest isn't wanted)
            loop {
                match asks.try_recv() {
                    Ok(a) => queue.push(a),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                }
            }
            let Some((i, p)) = queue.pop() else { continue };
            if tx.send((i, thumb(&p))).is_err() { return; }
        }
    });
}

/// the screen the picker is picking for (Settings → Wallpaper → a screen's Pick); none: every screen
pub static AIM: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// one screen's own wallpaper ("" : the shared one again), as the shell's Wall.setFor
pub fn set_for(screen: &str, path: &str) -> bool {
    let mut all = crate::settings::get("wallpaper.screens");
    if !all.is_object() { all = serde_json::json!({}); }
    let key = screen.replace('.', "_");
    if let Some(m) = all.as_object_mut() { if path.is_empty() { m.remove(&key); } else { m.insert(key, serde_json::Value::String(path.to_string())); } }
    crate::settings::write("wallpaper.screens", all)
}

/// set as the wallpaper: wallpaper.path in the settings, everything else as it was
pub fn set(p: &Path) -> bool {
    let aim = AIM.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
    if !aim.is_empty() { return set_for(&aim, &p.to_string_lossy()); }
    // (every screen: each one's own choice cleared, as the shell's Wall.set)
    crate::settings::write("wallpaper.path", serde_json::Value::String(p.to_string_lossy().to_string())) && crate::settings::write("wallpaper.screens", serde_json::json!({}))
}

pub fn rows_shown() -> usize { ((H as f32 - PAD * 2.0 - HEAD + GAP) / (TH as f32 + 28.0 + GAP)).floor() as usize }

pub struct View<'a> {
    pub list: &'a [PathBuf],
    pub thumbs: &'a std::collections::HashMap<usize, Option<Pixmap>>,
    pub current: Option<&'a str>,
    pub sel: usize,
    pub top_row: usize,
    pub hover: Option<usize>,
}

/// the picker; returns each tile's box (logical) and its index, and the indexes in view
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> (Vec<(f32, f32, f32, f32, usize)>, Vec<usize>) {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return (Vec::new(), Vec::new()) };
    let (wf, hf) = (w as f32, h as f32);
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 24.0 * s, p.colors.edge);
    Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 23.0 * s, p.colors.panel);
    p.text(&mut pm, "Wallpapers", PAD * s + 4.0 * s, PAD * s + 14.0 * s, 17.0 * s, p.colors.text, false);
    let count = format!("{}", v.list.len());
    let cw = p.width(&count, 13.0 * s);
    p.text(&mut pm, &count, wf - PAD * s - cw - 4.0 * s, PAD * s + 14.0 * s, 13.0 * s, p.colors.dim, false);
    let mut tiles = Vec::new();
    let mut shown = Vec::new();
    let (tw, th) = (TW as f32 * s, TH as f32 * s);
    let row_h = th + 28.0 * s + GAP * s;
    let x0 = (wf - (COLS as f32 * tw + (COLS - 1) as f32 * GAP * s)) / 2.0;
    let y0 = PAD * s + HEAD * s;
    // where the tiles are, and one mask with all their rounded corners (the pictures cut by it)
    let mut place = Vec::new();
    for r in 0..rows_shown() {
        for c in 0..COLS {
            let i = (v.top_row + r) * COLS + c;
            if i >= v.list.len() { break; }
            place.push((i, x0 + c as f32 * (tw + GAP * s), y0 + r as f32 * row_h));
        }
    }
    let mut mask = tiny_skia::Mask::new(w, h);
    if let Some(m) = &mut mask {
        for &(_, x, y) in &place { if let Some(path) = rounded(x, y, tw, th, 12.0 * s) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); } }
    }
    for &(i, x, y) in &place {
        let on = v.current == Some(v.list[i].to_string_lossy().as_ref());
        if i == v.sel || on { Painter::pill(&mut pm, x - 3.0 * s, y - 3.0 * s, tw + 6.0 * s, th + 6.0 * s, 15.0 * s, if i == v.sel { p.colors.accent } else { p.colors.softer }); }
        match v.thumbs.get(&i) {
            Some(Some(t)) => {
                let k = tw / t.width() as f32;
                pm.draw_pixmap(0, 0, t.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, x, y), mask.as_ref());
            }
            _ => Painter::pill(&mut pm, x, y, tw, th, 12.0 * s, p.colors.soft),
        }
        if v.hover == Some(i) && i != v.sel { Painter::pill(&mut pm, x, y, tw, th, 12.0 * s, p.colors.soft); }
        let mut name = v.list[i].file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        while p.width(&name, 12.0 * s) > tw && name.chars().count() > 2 { name.pop(); name.pop(); name.push('…'); }
        p.text(&mut pm, &name, x + 2.0 * s, y + th + 15.0 * s, 12.0 * s, if on { p.colors.text } else { p.colors.dim }, false);
        tiles.push((x / s, y / s, tw / s, th / s, i));
        shown.push(i);
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    (tiles, shown)
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    pb.finish()
}

#[allow(dead_code)]
pub type Asks = StdSender<(usize, PathBuf)>;
