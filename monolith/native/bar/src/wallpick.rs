//! The wallpaper picker: your wallpapers folder as a grid (the shell's own thumbnails, decoded on
//! a thread only for the rows in view), the one in use marked; a click or Enter sets it, written
//! to the setting the shell reads (wallpaper.path), so both shells agree.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use calloop::channel::Sender;
use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;

/// the panel's size on a screen of `sw` x `sh` (wall/WallpaperPicker.qml: 80 and 100 in from the edges, at most 1560 x 860)
pub fn size_for(sw: u32, sh: u32) -> (u32, u32) { (sw.saturating_sub(80).clamp(600, 1560), sh.saturating_sub(100).clamp(420, 860)) }
const PAD: f32 = 18.0;
/// thumbnails: a grid's, and the big ones the coverflow shows (only near the one in the middle)
pub const SMALL: (u32, u32) = (384, 240);
pub const BIG: (u32, u32) = (768, 460);
pub const BIG_KEY: usize = 1 << 40;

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

/// the pictures, videos and GIFs in the folder and the folders in it (as the shell's `find -maxdepth 2`), by path
pub fn list() -> Vec<PathBuf> {
    let d = dir();
    let mut out = Vec::new();
    let walk = |folder: &Path, deeper: bool, out: &mut Vec<PathBuf>, more: &mut Vec<PathBuf>| {
        let Ok(rd) = std::fs::read_dir(folder) else { return };
        for f in rd.flatten() {
            let p = f.path();
            if p.is_dir() { if deeper { more.push(p); } continue; }
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if p.is_file() && ["jpg", "jpeg", "png", "webp", "gif", "mp4", "webm", "mkv", "mov"].contains(&ext.as_str()) { out.push(p); }
        }
    };
    let mut subs = Vec::new();
    walk(&d, true, &mut out, &mut subs);
    for sd in subs { walk(&sd, false, &mut out, &mut Vec::new()); }
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

/// a video or a GIF (the Live tab)
pub fn moving(p: &Path) -> bool { p.extension().is_some_and(|e| ["mp4", "webm", "mkv", "mov", "gif"].contains(&e.to_string_lossy().to_lowercase().as_str())) }

/// a thumbnail `w` x `h` (cropped to fill): the shell's (pictures' 960 px ones, videos' stills), else the picture
fn thumb(p: &Path, (w, h): (u32, u32)) -> Option<Pixmap> {
    let home = std::env::var("HOME").unwrap_or_default();
    let key = format!("{:x}", md5::compute(p.to_string_lossy().as_bytes()));
    let video = p.extension().is_some_and(|e| ["mp4", "webm", "mkv", "mov"].contains(&e.to_string_lossy().to_lowercase().as_str()));
    let cached = if video { PathBuf::from(format!("{home}/.cache/monolith/live-thumbs/{key}.jpg")) } else { PathBuf::from(format!("{home}/.cache/monolith/wall-thumbs/{key}-960.jpg")) };
    let src = if cached.is_file() { cached } else if video { return None } else { p.to_path_buf() };
    let px = crate::wall::render(&src, w, h)?;
    Pixmap::from_vec(px, IntSize::from_wh(w, h)?)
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
            let size = if i >= BIG_KEY { BIG } else { SMALL };
            if tx.send((i, thumb(&p, size))).is_err() { return; }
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

// ── the picker as wall/WallpaperPicker.qml drew it ──

/// what's under the pointer
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    /// Pictures, Live, Favourites
    Tab(usize),
    Wallhaven,
    /// which screen picks set (0: all)
    Aim(usize),
    /// Coverflow (true) or Grid
    View(bool),
    /// dark (true) or light
    Mode(bool),
    Close,
    /// a wallpaper (its place in the whole list)
    Card(usize),
    /// a wallpaper's star
    Star(usize),
    /// a card beside the middle one in the coverflow: steps there
    Step(i64),
    LiveAdd, LiveOpen, LiveSound, LivePause,
    /// the panel itself (a click there stays there)
    Panel,
}

pub struct State {
    pub list: Vec<PathBuf>,
    /// 0 pictures, 1 live, 2 favourites
    pub tab: usize,
    pub flow: bool,
    /// the coverflow: where it's going (in steps, not wrapped) and where it is
    pub flow_to: f32,
    pub flow_at: crate::draw::Tween,
    /// each tab's grid: where it's scrolled to and going, the one picked with the keys
    pub scroll: [f32; 3],
    pub scroll_to: [f32; 3],
    pub sel: [usize; 3],
    pub keyed: bool,
    pub hover: Option<Hit>,
    pub favs: Vec<String>,
    pub thumbs: std::collections::HashMap<usize, Option<Pixmap>>,
    /// the coverflow's cards as drawn (rounded, ringed when in use): by place in the list
    cards: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
    /// the grids' cards as drawn, at their size (rounded, ringed when in use or picked): by place in the list
    tiles: std::collections::HashMap<usize, (bool, u32, Pixmap)>,
    pub tab_k: crate::draw::Tween,
    pub tab_from: usize,
}

impl State {
    pub fn new(list: Vec<PathBuf>, current: Option<&str>, favs: Vec<String>, tab: usize, flow: bool) -> State {
        let mut st = State { list, tab, flow, flow_to: 0.0, flow_at: crate::draw::Tween::at(0.0), scroll: [0.0; 3], scroll_to: [0.0; 3], sel: [0; 3], keyed: false, hover: None, favs, thumbs: Default::default(), cards: Default::default(), tiles: Default::default(), tab_k: crate::draw::Tween::at(1.0), tab_from: tab };
        let pics = st.of(0);
        if let Some(c) = current {
            if let Some(i) = pics.iter().position(|&k| st.list[k].to_string_lossy() == c) { st.flow_to = i as f32; st.flow_at = crate::draw::Tween::at(i as f32); st.sel[0] = i; }
            for t in 1..3 { if let Some(i) = st.of(t).iter().position(|&k| st.list[k].to_string_lossy() == c) { st.sel[t] = i; } }
        }
        st
    }
    /// a tab's wallpapers (their places in the whole list)
    pub fn of(&self, tab: usize) -> Vec<usize> {
        (0..self.list.len()).filter(|&k| match tab { 1 => moving(&self.list[k]), 2 => self.favs.iter().any(|f| *f == self.list[k].to_string_lossy()), _ => !moving(&self.list[k]) }).collect()
    }
    /// the one the coverflow has in the middle (its place in the pictures)
    pub fn flow_index(&self) -> usize { let n = self.of(0).len().max(1) as i64; (self.flow_to.round() as i64).rem_euclid(n) as usize }
    pub fn go(&mut self, d: i64, speed: f32) {
        self.flow_to += d as f32;
        let secs = if speed > 0.0 { 0.38 / speed } else { 0.0 };
        self.flow_at.go(self.flow_to, secs, [0.25, 0.1, 0.25, 1.0]);
    }
    pub fn set_tab(&mut self, t: usize, speed: f32) {
        if t == self.tab { return; }
        self.tab_from = self.tab;
        self.tab = t;
        self.tab_k = crate::draw::Tween::at(0.0);
        self.tab_k.go(1.0, if speed > 0.0 { 0.322 / speed } else { 0.0 }, crate::draw::OUT_CUBIC);
    }
    /// the wallpaper Enter would set
    pub fn chosen(&self) -> Option<usize> {
        if self.tab == 0 && self.flow { return self.of(0).get(self.flow_index()).copied(); }
        self.of(self.tab).get(self.sel[self.tab]).copied()
    }
    /// still moving (frames wanted)
    pub fn moving(&self) -> bool { self.flow_at.moving() || self.tab_k.moving() || (0..3).any(|t| (self.scroll[t] - self.scroll_to[t]).abs() > 0.5) }
}

fn fade(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.01 { return tiny_skia::Rect::from_xywh(x, y, w, h).map(tiny_skia::PathBuilder::from_rect); }
    rounded(x, y, w, h, r)
}
fn fill(pm: &mut PixmapMut, path: &tiny_skia::Path, c: Color) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(c);
    paint.anti_alias = true;
    pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}
fn stroke(pm: &mut PixmapMut, path: &tiny_skia::Path, c: Color, w: f32) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(c);
    paint.anti_alias = true;
    pm.stroke_path(path, &paint, &tiny_skia::Stroke { width: w, ..Default::default() }, Transform::identity(), None);
}

struct Tones { frame: Color, container: Color, high: Color, highest: Color, selected: Color, text: Color, sub: Color, faint: Color, accent: Color, on_accent: Color, ow: f32, oc: Color }
fn tones(p: &Painter) -> Tones {
    let c = &p.colors;
    let text = c.text;
    let accent = c.accent;
    let (ow, oc) = crate::draw::outline(text, accent);
    Tones { frame: c.frame(), container: c.m("surface_container", (20, 20, 20), 1.0), high: c.m("surface_container_high", (26, 26, 26), 1.0), highest: c.m("surface_container_highest", (42, 42, 42), 1.0),
        selected: c.m("secondary_container", (79, 79, 79), 1.0), text, sub: c.m("on_surface_variant", (160, 160, 160), 1.0), faint: fade(text, 0.45), accent, on_accent: c.m("on_primary", (0, 0, 0), 1.0), ow, oc }
}

/// a segmented choice (ui/Segmented.qml), 36 high: the picked one on a tile
#[allow(clippy::too_many_arguments)]
fn segmented(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, w: f32, opts: &[&str], picked: Option<usize>, hover: Option<usize>, s: f32) -> f32 {
    if let Some(path) = round_rect(x * s, y * s, w * s, 36.0 * s, 10.0 * s) { fill(pm, &path, t.container); if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow * s); } }
    let cell = (w - 8.0) / opts.len() as f32;
    for (i, o) in opts.iter().enumerate() {
        let cx = x + 4.0 + i as f32 * cell;
        if Some(i) == picked { if let Some(path) = round_rect(cx * s, (y + 4.0) * s, cell * s, 28.0 * s, 8.0 * s) { fill(pm, &path, t.selected); } }
        else if Some(i) == hover { if let Some(path) = round_rect(cx * s, (y + 4.0) * s, cell * s, 28.0 * s, 8.0 * s) { fill(pm, &path, fade(t.text, 0.08)); } }
        let k = if Some(i) == picked { 5 } else { 0 };
        let tw = p.width_k(o, 11.0 * s, k) / s;
        p.text_k(pm, o, (cx + (cell - tw) / 2.0) * s, (y + 18.0) * s, 11.0 * s, t.text, k);
    }
    cell
}

/// a switch (ui/Toggle.qml)
fn toggle(pm: &mut PixmapMut, t: &Tones, x: f32, mid: f32, on: bool, s: f32) {
    if let Some(path) = round_rect(x * s, (mid - 16.0) * s, 52.0 * s, 32.0 * s, 16.0 * s) { fill(pm, &path, if on { t.accent } else { t.highest }); if !on { stroke(pm, &path, t.sub, 2.0 * s); } }
    let (d, kx) = if on { (24.0, x + 52.0 - 4.0 - 24.0) } else { (16.0, x + 8.0) };
    if let Some(path) = round_rect(kx * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s) { fill(pm, &path, if on { t.on_accent } else { t.sub }); }
}

/// the round mark of the one in use (ui/Bubble.qml with a tick)
fn bubble(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, cx: f32, cy: f32, d: f32, s: f32) {
    if let Some(path) = round_rect((cx - d / 2.0) * s, (cy - d / 2.0) * s, d * s, d * s, d / 2.0 * s) { fill(pm, &path, t.accent); }
    crate::cc::glyph_f(p, pm, "check", cx, cy, d * 0.62, t.on_accent, s, false);
}

/// the star in a card's corner: there when it's a favourite or the pointer's on the card
#[allow(clippy::too_many_arguments)]
fn star(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, x: f32, y: f32, fav: bool, hot: bool, s: f32) {
    if !fav && !hot { return; }
    if let Some(path) = round_rect(x * s, y * s, 30.0 * s, 30.0 * s, 15.0 * s) { fill(pm, &path, if hot && !fav { fade(t.frame, 0.8) } else { fade(t.frame, 0.8) }); }
    crate::cc::glyph_f(p, pm, "star", x + 15.0, y + 15.0, 18.0, if fav { t.accent } else { t.text }, s, fav);
}

/// a picture in a rounded card, ringed in the accent when it's the one in use
#[allow(clippy::too_many_arguments)]
fn card(pm: &mut PixmapMut, t: &Tones, pic: Option<&Pixmap>, x: f32, y: f32, w: f32, h: f32, r: f32, current: bool) {
    let Some(path) = round_rect(x, y, w, h, r) else { return };
    fill(pm, &path, t.container);
    if let Some(pic) = pic {
        let k = (w / pic.width() as f32).max(h / pic.height() as f32);
        let (dx, dy) = (x + (w - pic.width() as f32 * k) / 2.0, y + (h - pic.height() as f32 * k) / 2.0);
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.shader = tiny_skia::Pattern::new(pic.as_ref(), tiny_skia::SpreadMode::Pad, FilterQuality::Bilinear, 1.0, Transform::from_row(k, 0.0, 0.0, k, dx, dy));
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
    if current { if let Some(inner) = round_rect(x + 1.5 * (h / h), y + 1.5, w - 3.0, h - 3.0, (r - 1.5).max(0.0)) { stroke(pm, &inner, t.accent, 3.0); } }
    else if t.ow > 0.0 { stroke(pm, &path, t.oc, t.ow); }
}

/// a card drawn onto the coverflow turned `turn` degrees about its upright middle, `size` big,
/// `op` strong, centred on `cx`, `cy` (as Qt's Rotation with the screen 1024 away). Straight on, a
/// plain copy; turned, column by column: each column of the screen finds the card's column it
/// shows and draws it as tall as its distance makes it. Its box (physical px)
#[allow(clippy::too_many_arguments)]
fn turned(pm: &mut PixmapMut, pic: &Pixmap, cx: f32, cy: f32, size: f32, turn: f32, op: f32, s: f32, clip: (f32, f32)) -> (f32, f32, f32, f32) {
    let (cw, ch) = (pic.width() as f32, pic.height() as f32);
    if turn.abs() < 0.05 && (size - 1.0).abs() < 0.002 {
        let (x, y) = ((cx - cw / 2.0).round(), (cy - ch / 2.0).round());
        blit(pm, pic, x as i32, y as i32, op, (clip.0.floor() as i32, clip.1.ceil() as i32));
        return (x, y, cw, ch);
    }
    if turn.abs() < 0.05 {
        let (w, h) = (cw * size, ch * size);
        let (x, y) = (cx - w / 2.0, cy - h / 2.0);
        let q = if (size - 1.0).abs() < 0.002 { FilterQuality::Nearest } else { FilterQuality::Bilinear };
        let tr = if q == FilterQuality::Nearest { Transform::from_translate(x.round(), y.round()) } else { Transform::from_row(size, 0.0, 0.0, size, x, y) };
        // (cut at the room's sides)
        let mask = if x < clip.0 || x + w > clip.1 {
            let mut m = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(mm), Some(r)) = (&mut m, tiny_skia::Rect::from_ltrb(clip.0, 0.0, clip.1, pm.height() as f32)) { mm.fill_path(&tiny_skia::PathBuilder::from_rect(r), tiny_skia::FillRule::Winding, false, Transform::identity()); }
            m
        } else { None };
        pm.draw_pixmap(0, 0, pic.as_ref(), &PixmapPaint { opacity: op, quality: q, ..Default::default() }, tr, mask.as_ref());
        return (x, y, w, h);
    }
    let (sn, cs) = turn.to_radians().sin_cos();
    let d = 1024.0 * s;
    let f = |u: f32| d / (d - u * sn);
    let xs = |u: f32| cx + size * u * cs * f(u);
    let (xa, xb) = (xs(-cw / 2.0), xs(cw / 2.0));
    let (l, r) = (xa.min(xb).floor().max(clip.0).max(0.0) as i32, (xa.max(xb).ceil().min(clip.1) as i32).min(pm.width() as i32));
    let hmax = size * ch / 2.0 * f(-cw / 2.0).max(f(cw / 2.0));
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let sw = pic.width() as i32;
    let src = pic.data();
    let opk = (op.clamp(0.0, 1.0) * 256.0) as u32;
    let dst = pm.data_mut();
    for px in l..r {
        // (the card's column under this one: X - cx = size u cos f(u), solved for u)
        let a = (px as f32 + 0.5 - cx) / (size * cs * d);
        let u = a * d / (1.0 + a * sn);
        let sx = (u + cw / 2.0).floor() as i32;
        if sx < 0 || sx >= sw { continue; }
        let hh = size * ch / 2.0 * f(u);
        if hh < 0.5 { continue; }
        let (top, bot) = ((cy - hh).max(0.0), (cy + hh).min(dh as f32));
        let k = ch / (2.0 * hh);
        let mut py = top.floor() as i32;
        while (py as f32) < bot {
            if py >= 0 && py < dh {
                let sy = (((py as f32 + 0.5) - (cy - hh)) * k).floor() as i32;
                if sy >= 0 && sy < ch as i32 {
                    let si = ((sy * sw + sx) * 4) as usize;
                    let di = ((py * dw + px) * 4) as usize;
                    let sa = src[si + 3] as u32 * opk >> 8;
                    if sa > 0 {
                        let inv = 255 - sa;
                        for c in 0..3 { dst[di + c] = ((src[si + c] as u32 * opk >> 8) + (dst[di + c] as u32 * inv + 127) / 255).min(255) as u8; }
                        dst[di + 3] = (sa + (dst[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
                    }
                }
            }
            py += 1;
        }
    }
    let _ = dw;
    (l as f32, cy - hmax, (r - l) as f32, 2.0 * hmax)
}

/// a picture laid over the canvas at whole pixels (`op` strong), cut to the canvas and to the
/// columns `clip`: opaque pixels copied, the rest blended (tiny-skia's draw took ~5 ns a pixel)
fn blit(pm: &mut PixmapMut, pic: &Pixmap, x: i32, y: i32, op: f32, clip: (i32, i32)) {
    let (dw, dh) = (pm.width() as i32, pm.height() as i32);
    let (sw, sh) = (pic.width() as i32, pic.height() as i32);
    let (c0, c1) = (clip.0.max(0).max(x), clip.1.min(dw).min(x + sw));
    if c1 <= c0 { return; }
    let opk = (op.clamp(0.0, 1.0) * 256.0) as u32;
    let src = pic.data();
    let dst = pm.data_mut();
    for row in 0..sh {
        let dy = y + row;
        if dy < 0 || dy >= dh { continue; }
        let s0 = ((row * sw + (c0 - x)) * 4) as usize;
        let d0 = ((dy * dw + c0) * 4) as usize;
        let n = ((c1 - c0) * 4) as usize;
        let (sr, dr) = (&src[s0..s0 + n], &mut dst[d0..d0 + n]);
        for (sp, dp) in sr.chunks_exact(4).zip(dr.chunks_exact_mut(4)) {
            let a = if opk >= 256 { sp[3] as u32 } else { sp[3] as u32 * opk >> 8 };
            if a == 0 { continue; }
            if a == 255 { dp.copy_from_slice(sp); continue; }
            let inv = 255 - a;
            for c in 0..3 { let v = if opk >= 256 { sp[c] as u32 } else { sp[c] as u32 * opk >> 8 }; dp[c] = (v + (dp[c] as u32 * inv + 127) / 255).min(255) as u8; }
            dp[3] = (a + (dp[3] as u32 * inv + 127) / 255).min(255) as u8;
        }
    }
}

/// where the coverflow puts a card `t` along its path (0 left edge … 0.5 middle … 1 right edge):
/// how far across (0–1), turned, how big, how far forward, how strong
fn flow_at(t: f32) -> (f32, f32, f32, f32, f32) {
    let stops: [(f32, f32, f32, f32, f32, f32); 5] = [(0.0, 0.0, 62.0, 0.6, 0.0, 0.3), (0.38, 0.33, 48.0, 0.78, 5.0, 0.75), (0.5, 0.5, 0.0, 1.0, 10.0, 1.0), (0.62, 0.67, -48.0, 0.78, 5.0, 0.75), (1.0, 1.0, -62.0, 0.6, 0.0, 0.3)];
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let k = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
            let l = |p: f32, q: f32| p + (q - p) * k;
            return (l(a.1, b.1), l(a.2, b.2), l(a.3, b.3), l(a.4, b.4), l(a.5, b.5));
        }
    }
    (1.0, -62.0, 0.6, 0.0, 0.3)
}

pub struct Ctx<'a> {
    pub current: Option<&'a str>,
    pub screens: &'a [String],
    pub aim: usize,
    pub dark: bool,
    pub live_sound: bool,
    pub live_pause: bool,
    pub dir: String,
    pub speed: f32,
}

/// the picker, drawn; its parts to click (logical) and the thumbnails it wants (keys for the worker)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, st: &mut State, cx: &Ctx) -> (Vec<(f32, f32, f32, f32, Hit)>, Vec<usize>) {
    let mut hits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    let mut want: Vec<usize> = Vec::new();
    let t = tones(p);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let header_hover = st.hover.filter(|h| matches!(h, Hit::Tab(_) | Hit::Wallhaven | Hit::Aim(_) | Hit::View(_) | Hit::Mode(_) | Hit::Close));
    let chrome_key = format!("{w}x{h} {s} {} {} {} {} {:?} {:?} {} {} {} {} {}", st.tab, st.flow, cx.aim, cx.dark, header_hover, cx.screens, cx.dir, st.of(0).len(), st.of(1).len(), st.of(2).len(), p.colors.text_hex);
    thread_local! { static CHROME: std::cell::RefCell<Option<(String, Vec<u8>, Vec<(f32, f32, f32, f32, Hit)>)>> = const { std::cell::RefCell::new(None) }; }
    let _a = crate::prof::Span::new("wp_chrome");
    let kept = CHROME.with(|c| c.borrow().as_ref().filter(|c| c.0 == chrome_key && c.1.len() == canvas.len()).map(|c| { canvas.copy_from_slice(&c.1); c.2.clone() }));
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return (hits, want) };
    if let Some(kh) = kept { hits = kh; } else {
    pm.data_mut().fill(0);
    hits.push((0.0, 0.0, wl, hl, Hit::Panel));
    // the panel
    if let Some(path) = round_rect(0.0, 0.0, w as f32, h as f32, 24.0 * s) { fill(&mut pm, &path, t.frame); if t.ow > 0.0 { stroke(&mut pm, &path, t.oc, t.ow * s); } }
    let (x0, y0, cwid) = (PAD, PAD, wl - 2.0 * PAD);
    let hov = st.hover;
    // ── the header: 40 high ──
    let mid = y0 + 20.0;
    let mut x = x0;
    crate::cc::glyph_f(p, &mut pm, "wallpaper", x + 11.0, mid, 22.0, t.accent, s, true);
    x += 22.0 + 5.0;
    x += p.text_k(&mut pm, "Wallpaper", x * s, mid * s, 18.0 * s, t.text, 5) / s - x + 5.0 + 10.0;
    let tab_opts = ["Pictures", "Live", "Favourites"];
    let tab_hover = match hov { Some(Hit::Tab(i)) => Some(i), _ => None };
    let cell = segmented(p, &mut pm, &t, x, y0 + 2.0, 330.0, &tab_opts, Some(st.tab), tab_hover, s);
    for i in 0..3 { hits.push((x + 4.0 + i as f32 * cell, y0 + 2.0, cell, 36.0, Hit::Tab(i))); }
    x += 330.0 + 5.0;
    {
        let tw = p.width("Wallhaven", 11.0 * s) / s;
        let bw = 18.0 + 6.0 + tw + 26.0;
        if let Some(path) = round_rect(x * s, (y0 + 2.0) * s, bw * s, 36.0 * s, 10.0 * s) { fill(&mut pm, &path, if hov == Some(Hit::Wallhaven) { t.high } else { t.container }); }
        crate::cc::glyph_f(p, &mut pm, "travel_explore", x + 13.0 + 9.0, mid, 18.0, t.text, s, false);
        p.text_k(&mut pm, "Wallhaven", (x + 13.0 + 24.0) * s, mid * s, 11.0 * s, t.text, 0);
        hits.push((x, y0 + 2.0, bw, 36.0, Hit::Wallhaven));
        x += bw + 5.0;
    }
    if cx.screens.len() > 1 {
        x += 10.0;
        x += p.text_k(&mut pm, "Set on", x * s, mid * s, 11.0 * s, t.sub, 0) / s - x + 5.0;
        let mut opts: Vec<&str> = vec!["All"];
        opts.extend(cx.screens.iter().map(|x| x.as_str()));
        let sw = 90.0 * opts.len() as f32;
        let aim_hover = match hov { Some(Hit::Aim(i)) => Some(i), _ => None };
        let c2 = segmented(p, &mut pm, &t, x, y0 + 2.0, sw, &opts, Some(cx.aim), aim_hover, s);
        for i in 0..opts.len() { hits.push((x + 4.0 + i as f32 * c2, y0 + 2.0, c2, 36.0, Hit::Aim(i))); }
        x += sw + 5.0;
    }
    // (from the right: close, dark or light, coverflow or grid)
    let mut rx = x0 + cwid - 36.0;
    if hov == Some(Hit::Close) { if let Some(path) = round_rect(rx * s, (y0 + 2.0) * s, 36.0 * s, 36.0 * s, 10.0 * s) { fill(&mut pm, &path, t.high); } }
    crate::cc::glyph_f(p, &mut pm, "close", rx + 18.0, mid, 20.0, t.text, s, false);
    hits.push((rx, y0 + 2.0, 36.0, 36.0, Hit::Close));
    rx -= 5.0 + 160.0;
    let mode_hover = match hov { Some(Hit::Mode(d)) => Some(if d { 0 } else { 1 }), _ => None };
    let c3 = segmented(p, &mut pm, &t, rx, y0 + 2.0, 160.0, &["Dark", "Light"], Some(if cx.dark { 0 } else { 1 }), mode_hover, s);
    hits.push((rx + 4.0, y0 + 2.0, c3, 36.0, Hit::Mode(true)));
    hits.push((rx + 4.0 + c3, y0 + 2.0, c3, 36.0, Hit::Mode(false)));
    if st.tab == 0 {
        rx -= 5.0 + 180.0;
        let view_hover = match hov { Some(Hit::View(f)) => Some(if f { 0 } else { 1 }), _ => None };
        let c4 = segmented(p, &mut pm, &t, rx, y0 + 2.0, 180.0, &["Coverflow", "Grid"], Some(if st.flow { 0 } else { 1 }), view_hover, s);
        hits.push((rx + 4.0, y0 + 2.0, c4, 36.0, Hit::View(true)));
        hits.push((rx + 4.0 + c4, y0 + 2.0, c4, 36.0, Hit::View(false)));
    }
    // (what's in the tab: in between, cut to the room)
    {
        let pics = st.of(0).len();
        let info = match st.tab {
            1 => { let n = st.of(1).len(); format!("{n} {}   ·   hover to preview", if n == 1 { "live wallpaper" } else { "live wallpapers" }) }
            2 => { let n = st.of(2).len(); format!("{n} {}   ·   S or the star to add or remove", if n == 1 { "favourite" } else { "favourites" }) }
            _ => format!("{}   ·   {pics} pictures", cx.dir),
        };
        let room = (rx - 5.0 - (x + 8.0)) * s;
        let mut info = info;
        if p.width(&info, 11.0 * s) > room { while !info.is_empty() && p.width(&format!("{info}…"), 11.0 * s) > room { info.pop(); } info.push('…'); }
        if room > 20.0 { p.text_k(&mut pm, &info, (x + 8.0) * s, mid * s, 11.0 * s, t.sub, 0); }
    }
    CHROME.with(|c| *c.borrow_mut() = Some((chrome_key.clone(), pm.data_mut().to_vec(), hits.clone())));
    }
    let (x0, y0, cwid) = (PAD, PAD, wl - 2.0 * PAD);
    // ── the tab's content: under the header; sliding in from the side it's on ──
    let body_y = y0 + 40.0 + 12.0;
    let body_h = hl - PAD - body_y;
    let k = st.tab_k.now();
    let shift = (st.tab as f32 - st.tab_from as f32).signum() * 70.0 * (1.0 - k);
    drop(_a);
    let _b = crate::prof::Span::new("wp_body");
    // (still, and not the live tab with its bar: straight onto the panel, on the rows the body has)
    if k >= 0.999 && st.tab != 1 {
        let (r0, r1) = (((body_y * s).round() as usize).min(h as usize), (((body_y + body_h) * s).round() as usize).min(h as usize));
        let mut bhits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
        {
            let data = pm.data_mut();
            let rows = &mut data[r0 * w as usize * 4..r1 * w as usize * 4];
            if let Some(mut b) = PixmapMut::from_bytes(rows, w, (r1 - r0) as u32) {
                match st.tab {
                    0 if st.flow => flow_view(p, &mut b, &t, st, cx, x0, cwid, body_h, s, &mut bhits, &mut want),
                    tab => grid_view(p, &mut b, &t, st, cx, tab, x0, cwid, body_h, s, &mut bhits, &mut want),
                }
            }
        }
        for (bx, by, bw, bh, hit) in bhits {
            let (ty, tb) = (by.max(0.0), (by + bh).min(body_h));
            if tb > ty { hits.push((bx + x0, ty + body_y, bw, tb - ty, hit)); }
        }
        if progress < 0.999 {
            let kk = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * kk / 255) as u8; }
        }
        return (hits, want);
    }
    let (bw_, bh_) = ((cwid * s).ceil() as u32, (body_h * s).ceil() as u32);
    thread_local! { static BODY: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) }; }
    let mut body = BODY.with(|b| b.borrow_mut().take()).filter(|b| b.width() == bw_.max(1) && b.height() == bh_.max(1)).or_else(|| Pixmap::new(bw_.max(1), bh_.max(1)));
    let Some(mut body) = body.take() else { return (hits, want) };
    body.fill(Color::TRANSPARENT);
    let mut bhits: Vec<(f32, f32, f32, f32, Hit)> = Vec::new();
    {
        let mut b = body.as_mut();
        match st.tab {
            0 if st.flow => flow_view(p, &mut b, &t, st, cx, 0.0, cwid, body_h, s, &mut bhits, &mut want),
            tab => grid_view(p, &mut b, &t, st, cx, tab, 0.0, cwid, body_h, s, &mut bhits, &mut want),
        }
    }
    let op = if k < 0.999 { k } else { 1.0 };
    pm.draw_pixmap(((x0 + shift) * s).round() as i32, (body_y * s).round() as i32, body.as_ref(), &PixmapPaint { opacity: op, ..Default::default() }, Transform::identity(), None);
    BODY.with(|b| *b.borrow_mut() = Some(body));
    for (bx, by, bw, bh, hit) in bhits {
        // (only what's in the room: a card scrolled half away answers for its part in view)
        let (ty, tb) = ((by).max(0.0), (by + bh).min(body_h));
        if tb > ty { hits.push((bx + x0 + shift, ty + body_y, bw, tb - ty, hit)); }
    }
    if progress < 0.999 {
        let kk = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * kk / 255) as u8; }
    }
    (hits, want)
}

/// the coverflow (PathView): nine cards along a line, the middle one big and straight, the others
/// turned towards it; the name and where it is under it
#[allow(clippy::too_many_arguments)]
fn flow_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, want: &mut Vec<usize>) {
    let pics = st.of(0);
    let n = pics.len();
    if n == 0 { empty(p, pm, t, ox, w, h, "wallpaper", "No pictures yet", "Put pictures in your wallpapers folder (Settings → Wallpaper) and they show up here.", s); return; }
    let fh = h - 34.0;
    let card_w = (w * 0.46).min(760.0);
    let card_h = (card_w * 0.6).min(fh - 20.0);
    let at = st.flow_at.now();
    let shown = n.min(9) as i64;
    let half = shown / 2;
    let base = at.floor() as i64;
    let mut items: Vec<(f32, i64)> = Vec::new();
    for k in (base - half - 1)..=(base + half + 1) {
        let off = k as f32 - at;
        let tpos = 0.5 + off / shown as f32;
        if !(0.0..=1.0).contains(&tpos) { continue; }
        if n < 9 && (off.abs() > (n as f32) / 2.0) { continue; }
        items.push((tpos, k));
    }
    items.sort_by(|a, b| flow_at(a.0).3.partial_cmp(&flow_at(b.0).3).unwrap_or(std::cmp::Ordering::Equal));
    let (pcw, pch) = ((card_w * s).round() as u32, (card_h * s).round() as u32);
    let mut keep: Vec<usize> = Vec::new();
    let mid_k = st.flow_to.round() as i64;
    for &(tpos, k) in &items {
        let idx = pics[k.rem_euclid(n as i64) as usize];
        keep.push(idx);
        let (fx, turn, size, _, op) = flow_at(tpos);
        let current = cx.current == Some(st.list[idx].to_string_lossy().as_ref());
        // (its picture: the big thumbnail, else the small one meanwhile)
        let big = st.thumbs.get(&(idx | BIG_KEY)).and_then(|x| x.as_ref()).cloned();
        if !st.thumbs.contains_key(&(idx | BIG_KEY)) { want.push(idx | BIG_KEY); }
        let pic = big.clone().or_else(|| { if !st.thumbs.contains_key(&idx) { want.push(idx); } st.thumbs.get(&idx).and_then(|x| x.clone()) });
        let stamp = if big.is_some() { 2 } else if pic.is_some() { 1 } else { 0 };
        let fresh = st.cards.get(&idx).is_none_or(|c| c.0 != current || c.1 != stamp || c.2.width() != pcw);
        if fresh {
            let Some(mut cp) = Pixmap::new(pcw.max(1), pch.max(1)) else { continue };
            {
                let mut cm = cp.as_mut();
                card(&mut cm, t, pic.as_ref(), 0.0, 0.0, pcw as f32, pch as f32, (card_h / 2.0).min(16.0) * s, current);
                if current { bubble(p, &mut cm, t, card_w - 12.0 - 14.0, 12.0 + 14.0, 28.0, s); }
            }
            st.cards.insert(idx, (current, stamp, cp));
        }
        let Some((_, _, cp)) = st.cards.get(&idx) else { continue };
        let ccx = (ox + fx * w) * s;
        let ccy = fh / 2.0 * s;
        let (bx, by, bw, bh) = turned(pm, cp, ccx, ccy, size, turn, op, s, (ox * s, (ox + w) * s));
        let hit = if k == mid_k { Hit::Card(idx) } else { Hit::Step(k - mid_k) };
        hits.push((bx / s - ox, by / s, bw / s, bh / s, hit));
        if k == mid_k && !st.flow_at.moving() {
            let fav = st.favs.iter().any(|f| *f == st.list[idx].to_string_lossy());
            let hot = matches!(st.hover, Some(Hit::Card(i)) | Some(Hit::Star(i)) if i == idx);
            let (sx, sy) = (bx / s + 12.0, by / s + 12.0);
            star(p, pm, t, sx, sy, fav, true || hot, s);
            hits.push((sx - ox, sy, 30.0, 30.0, Hit::Star(idx)));
        }
    }
    // (the drawn cards only for those in view)
    st.cards.retain(|k, _| keep.contains(k));
    st.thumbs.retain(|k, _| *k < BIG_KEY || keep.contains(&(*k & !BIG_KEY)));
    let i = st.flow_index();
    let name = st.list[pics[i]].file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
    let label = format!("{name}   ·   {} / {n}", i + 1);
    let lw = p.width(&label, 11.0 * s) / s;
    p.text_k(pm, &label, ((w - lw) / 2.0 + ox) * s, (h - 8.0) * s, 11.0 * s, t.sub, 0);
}

/// nothing to show (ui/Empty.qml)
#[allow(clippy::too_many_arguments)]
fn empty(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, ox: f32, w: f32, h: f32, icon: &str, title: &str, sub: &str, s: f32) {
    let cy = h / 2.0 - 30.0;
    let w2 = w;
    let w = w2 + 2.0 * ox;
    crate::cc::glyph_f(p, pm, icon, w / 2.0, cy, 44.0, t.faint, s, false);
    let tw = p.width_k(title, 15.0 * s, 5) / s;
    p.text_k(pm, title, (w / 2.0 - tw / 2.0) * s, (cy + 44.0) * s, 15.0 * s, t.text, 5);
    let lines = crate::prefs::wrap(p, sub, 12.0 * s, (w * 0.6).min(560.0) * s, 4);
    for (k, l) in lines.iter().enumerate() { let lw = p.width(l, 12.0 * s) / s; p.text_k(pm, l, (w / 2.0 - lw / 2.0) * s, (cy + 70.0 + k as f32 * 17.0) * s, 12.0 * s, t.sub, 0); }
}

/// a grid: the pictures five across, the live ones three (with their bar of buttons), the favourites four
#[allow(clippy::too_many_arguments)]
fn grid_view(p: &mut Painter, pm: &mut PixmapMut, t: &Tones, st: &mut State, cx: &Ctx, tab: usize, ox: f32, w: f32, h: f32, s: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>, want: &mut Vec<usize>) {
    let items = st.of(tab);
    let top = if tab == 1 { 40.0 + 12.0 } else { 0.0 };
    let gh = h - top;
    if items.is_empty() {
        let (icon, title, sub) = match tab {
            1 => ("animated_images", "No live wallpapers yet", "Add a video (mp4, webm, mkv, mov) or a GIF and it plays behind your windows. They're kept in your wallpapers folder's Live folder."),
            2 => ("star", "No favourites yet", "Star a wallpaper (the star in a card's corner, or S on the one you're on) and it shows up here. The playlist can play just your favourites too."),
            _ => ("wallpaper", "No pictures yet", "Put pictures in your wallpapers folder (Settings → Wallpaper) and they show up here."),
        };
        empty(p, pm, t, ox, w, h, icon, title, sub, s);
        if tab != 1 { return; }
    }
    let (cols, ratio, margin) = match tab { 1 => (3usize, 0.6, 6.0), 2 => (4, 0.62, 6.0), _ => (5, 0.64, 5.0) };
    let cw = w / cols as f32;
    let ch = cw * ratio;
    let rows = items.len().div_ceil(cols);
    let last_ok = items.len().max(1) - 1;
    let max = (rows as f32 * ch - gh).max(0.0);
    st.scroll_to[tab] = st.scroll_to[tab].clamp(0.0, max);
    // (keys: the picked one kept in view)
    if st.keyed {
        let r = (st.sel[tab].min(last_ok) / cols) as f32;
        if r * ch < st.scroll_to[tab] { st.scroll_to[tab] = r * ch; }
        if (r + 1.0) * ch > st.scroll_to[tab] + gh { st.scroll_to[tab] = (r + 1.0) * ch - gh; }
    }
    // (eased towards where it's going, a little more each frame)
    let d = st.scroll_to[tab] - st.scroll[tab];
    st.scroll[tab] += if d.abs() < 0.5 { d } else { d * 0.3 };
    let sc = st.scroll[tab];
    let first = ((sc / ch).floor().max(0.0) as usize) * cols;
    let last = ((((sc + gh) / ch).ceil() as usize + 1) * cols).min(items.len());
    let mut keep = Vec::new();
    // (the grid cut to its room)
    let gx0 = 0.0;
    let _ = gx0;
    {
        let lm: &mut PixmapMut = pm;
        for (n, &idx) in items.iter().enumerate().take(last).skip(first.saturating_sub(cols)) {
            keep.push(idx);
            let (gx, gy) = (ox + (n % cols) as f32 * cw, top + (n / cols) as f32 * ch - sc);
            let (x, y, ww, hh) = (gx + margin, gy + margin, cw - 2.0 * margin, ch - 2.0 * margin);
            let path = &st.list[idx];
            let current = cx.current == Some(path.to_string_lossy().as_ref());
            let keyed = st.keyed && st.sel[tab] == n;
            let live = moving(path);
            let size_key = if tab == 1 || (tab == 2 && cw * s > SMALL.0 as f32) { idx | BIG_KEY } else { idx };
            if !st.thumbs.contains_key(&size_key) { want.push(size_key); }
            let pic = st.thumbs.get(&size_key).and_then(|x| x.as_ref()).cloned();
            let hot = matches!(st.hover, Some(Hit::Card(i)) | Some(Hit::Star(i)) if i == idx);
            let r = (hh / 2.0).min(16.0);
            // (drawn once at its size, then copied: scaling every card again each frame was slow)
            let (tw_, th_) = ((ww * s).round() as u32, (hh * s).round() as u32);
            let stamp = (pic.is_some() as u32) << 1 | ((size_key >= BIG_KEY) as u32) << 2 | tw_ << 3;
            let ring = current || keyed;
            if st.tiles.get(&idx).is_none_or(|c| c.0 != ring || c.1 != stamp) {
                if let Some(mut tp) = Pixmap::new(tw_.max(1), th_.max(1)) {
                    card(&mut tp.as_mut(), t, pic.as_ref(), 0.0, 0.0, tw_ as f32, th_ as f32, r * s, ring);
                    st.tiles.insert(idx, (ring, stamp, tp));
                }
            }
            if let Some((_, _, tp)) = st.tiles.get(&idx) { blit(lm, tp, (x * s).round() as i32, (y * s).round() as i32, 1.0, (0, i32::MAX)); }
            if live {
                if pic.is_none() { crate::cc::glyph_f(p, lm, "movie", x + ww / 2.0, y + hh / 2.0, 40.0, t.faint, s, false); }
                // (a dark fall at the bottom with its name, LIVE or GIF in the corner)
                if let Some(path_) = round_rect(x * s, (y + hh * 0.58) * s, ww * s, hh * 0.42 * s, 0.0) {
                    let mut paint = tiny_skia::Paint::default();
                    paint.shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, (y + hh * 0.58) * s), tiny_skia::Point::from_xy(0.0, (y + hh) * s), vec![tiny_skia::GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)), tiny_skia::GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 153))], tiny_skia::SpreadMode::Pad, Transform::identity()).unwrap_or(paint.shader);
                    let mut cm = tiny_skia::Mask::new(lm.width(), lm.height());
                    if let (Some(m), Some(rp)) = (&mut cm, round_rect(x * s, y * s, ww * s, hh * s, r * s)) { m.fill_path(&rp, tiny_skia::FillRule::Winding, true, Transform::identity()); }
                    lm.fill_path(&path_, &paint, tiny_skia::FillRule::Winding, Transform::identity(), cm.as_ref());
                }
                let mut nm = path.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                let room = (ww - 24.0) * s;
                if p.width_k(&nm, 11.0 * s, 5) > room { while !nm.is_empty() && p.width_k(&format!("{nm}…"), 11.0 * s, 5) > room { nm.pop(); } nm.push('…'); }
                p.text_k(lm, &nm, (x + 12.0) * s, (y + hh - 12.0 - 7.0) * s, 11.0 * s, Color::WHITE, 5);
                let word = if path.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("gif")) { "GIF" } else { "LIVE" };
                let bwid = 7.0 + 5.0 + p.width_k(word, 10.0 * s, 5) / s + 18.0;
                if let Some(bp) = round_rect((x + 10.0) * s, (y + 10.0) * s, bwid * s, 22.0 * s, 11.0 * s) { fill(lm, &bp, Color::from_rgba8(0, 0, 0, 140)); }
                if let Some(dp) = round_rect((x + 19.0) * s, (y + 17.5) * s, 7.0 * s, 7.0 * s, 3.5 * s) { fill(lm, &dp, Color::from_rgba8(0xff, 0x5a, 0x6e, 255)); }
                p.text_k(lm, word, (x + 31.0) * s, (y + 21.0) * s, 10.0 * s, Color::WHITE, 5);
            }
            if current && (tab != 0) { bubble(p, lm, t, x + ww - 10.0 - 13.0, y + 10.0 + 13.0, 26.0, s); }
            let fav = st.favs.iter().any(|f| *f == path.to_string_lossy());
            let (sx, sy) = (x + if tab == 0 { 5.0 } else { 6.0 }, y + if live { 34.0 } else if tab == 0 { 5.0 } else { 6.0 });
            star(p, lm, t, sx, sy, fav, hot, s);
            hits.push((gx - ox, gy, cw, ch, Hit::Card(idx)));
            if fav || hot { hits.push((sx - ox, sy, 30.0, 30.0, Hit::Star(idx))); }
        }
    }
    if tab == 1 {
        // (cards scrolled up under it: gone there)
        let cut = ((top * s).round() as usize * pm.width() as usize * 4).min(pm.data_mut().len());
        pm.data_mut()[..cut].fill(0);
        // the live tab's bar: add a video, its folder, sound, pausing under fullscreen apps
        let mid = 20.0;
        let bw = crate::prefs::button_w(p, "Add video…", "add", s);
        let hk = (st.hover == Some(Hit::LiveAdd)) as u8 as f32;
        crate::prefs::button(p, pm, 0.0, mid, bw, "Add video…", "add", t.accent, t.on_accent, hk, 0.0, s);
        hits.push((0.0, 0.0, bw, 40.0, Hit::LiveAdd));
        let bw2 = crate::prefs::button_w(p, "Open folder", "folder_open", s);
        let hk2 = (st.hover == Some(Hit::LiveOpen)) as u8 as f32;
        crate::prefs::button(p, pm, bw + 8.0, mid, bw2, "Open folder", "folder_open", t.highest, t.text, hk2, 0.0, s);
        hits.push((bw + 8.0, 0.0, bw2, 40.0, Hit::LiveOpen));
        let mut rx = w - 52.0;
        toggle(pm, t, rx, mid, cx.live_pause, s);
        hits.push((rx, mid - 16.0, 52.0, 32.0, Hit::LivePause));
        let l1 = p.width("Pause under fullscreen apps", 11.0 * s) / s;
        rx -= 8.0 + l1;
        p.text_k(pm, "Pause under fullscreen apps", rx * s, mid * s, 11.0 * s, t.sub, 0);
        rx -= 10.0 + 8.0 + 52.0;
        toggle(pm, t, rx, mid, cx.live_sound, s);
        hits.push((rx, mid - 16.0, 52.0, 32.0, Hit::LiveSound));
        let l2 = p.width("Sound", 11.0 * s) / s;
        p.text_k(pm, "Sound", (rx - 8.0 - l2) * s, mid * s, 11.0 * s, t.sub, 0);
    }
    // (thumbnails far from view let go)
    let lo = first.saturating_sub(cols * 8);
    let hi = (last + cols * 8).min(items.len());
    let near: std::collections::HashSet<usize> = items[lo..hi].iter().copied().collect();
    if tab != 0 || !st.flow { st.thumbs.retain(|k, _| near.contains(&(*k & !BIG_KEY))); }
    let lo2 = first.saturating_sub(cols * 3);
    let hi2 = (last + cols * 3).min(items.len());
    let near2: std::collections::HashSet<usize> = items[lo2..hi2].iter().copied().collect();
    st.tiles.retain(|k, _| near2.contains(k));
    let _ = keep;
    // (the star's hits first: they're over their cards)
    hits.sort_by_key(|h| matches!(h.4, Hit::Star(_)) as u8);
}

use tiny_skia::Color;

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let k = 0.5523 * r;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
    pb.finish()
}
