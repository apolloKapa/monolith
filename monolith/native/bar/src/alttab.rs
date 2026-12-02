//! Alt+Tab on Hyprland (the shell's core/HyprSwitch and status/WindowSwitcher): Hyprland has no
//! window switcher, so Monolith's keys hand Alt+Tab to the shell as global shortcuts
//! (monolith-alttab, -back, and -done as Alt is let go). A quick Alt+Tab goes back to the last
//! window; held a moment, a card shows every window, most recent first (its app's icon and title),
//! the chosen one outlined in the accent, and letting go of Alt switches. Each window's picture
//! (taken with `grim -T` as the card opens) replaces its icon once it's there. It never takes the
//! keyboard, so what's behind keeps working; a click picks a window too.

use std::time::Instant;

use tiny_skia::PixmapMut;

use crate::draw::Painter;

/// a window in the switcher: its id, app, title
#[derive(Clone, Debug, PartialEq)]
pub struct Win { pub id: u64, pub app: String, pub title: String }

#[derive(Default)]
pub struct Switch {
    /// window ids, the most recently focused first
    pub mru: Vec<u64>,
    /// Alt held and Tab pressed: cycling through `list`, at `index`
    pub active: bool,
    pub list: Vec<Win>,
    pub index: usize,
    pub since: Option<Instant>,
}

impl Switch {
    /// a window focused: first in the order (not while cycling: the list stays put under you)
    pub fn touch(&mut self, id: Option<u64>) {
        let Some(id) = id else { return };
        if self.active { return; }
        self.mru.retain(|x| *x != id);
        self.mru.insert(0, id);
    }

    /// the order kept to the windows there are: closed ones out, new ones in where Hyprland's own
    /// focus order puts them (`hist`: id → its place in Hyprland's history)
    pub fn prune(&mut self, wins: &[(u64, i64)]) {
        self.mru.retain(|id| wins.iter().any(|w| w.0 == *id));
        let mut sorted: Vec<&(u64, i64)> = wins.iter().collect();
        sorted.sort_by_key(|w| w.1);
        for (id, h) in sorted {
            if self.mru.contains(id) { continue; }
            let at = self.mru.iter().position(|x| wins.iter().find(|w| w.0 == *x).is_some_and(|w| w.1 > *h)).unwrap_or(self.mru.len());
            self.mru.insert(at, *id);
        }
    }

    /// Alt+Tab (d = 1) or Alt+Shift+Tab (-1): starts cycling with the window you're on first
    pub fn step(&mut self, d: i32, wins: Vec<Win>, focused: Option<u64>) {
        if !self.active {
            let mut l: Vec<Win> = self.mru.iter().filter_map(|id| wins.iter().find(|w| w.id == *id).cloned()).collect();
            let fi = focused.and_then(|f| l.iter().position(|w| w.id == f));
            if let Some(fi) = fi { if fi > 0 { let w = l.remove(fi); l.insert(0, w); } }
            if l.is_empty() { return; }
            self.list = l;
            // (nothing focused: the first is the last window you used)
            self.index = if fi.is_none() && d > 0 { self.list.len() - 1 } else { 0 };
            self.active = true;
            self.since = Some(Instant::now());
        }
        let n = self.list.len() as i32;
        self.index = ((self.index as i32 + d).rem_euclid(n)) as usize;
    }

    /// Alt let go: the window chosen (none when it's the one you're on)
    pub fn done(&mut self, focused: Option<u64>) -> Option<u64> {
        if !self.active { return None; }
        let w = self.list.get(self.index).map(|w| w.id);
        self.active = false;
        self.list.clear();
        self.since = None;
        w.filter(|id| Some(*id) != focused)
    }
}

pub const TW: f32 = 200.0;
pub const TH: f32 = 150.0;
const GAP: f32 = 12.0;
const PAD: f32 = 16.0;

/// the card's size for this many windows on a screen this wide (logical)
pub fn size(n: usize, sw: f32) -> (u32, u32, usize) {
    let across = (((sw - 120.0 - 2.0 * PAD + GAP) / (TW + GAP)).floor() as usize).clamp(1, n.max(1));
    let rows = n.div_ceil(across).clamp(1, 3);
    (((across as f32) * (TW + GAP) - GAP + 2.0 * PAD) as u32, ((rows as f32) * (TH + GAP) - GAP + 2.0 * PAD) as u32, across)
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a window's picture (its toplevel identifier, `grim -T`), fitted into w × h pixels with corners
/// rounded by `radius`; in the canvas' byte order
pub fn shot(ident: &str, w: u32, h: u32, radius: f32) -> Option<tiny_skia::Pixmap> {
    use std::io::Read;
    let mut c = std::process::Command::new("grim").args(["-t", "ppm", "-T", ident, "-"]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
    let mut buf = Vec::new();
    c.stdout.take()?.read_to_end(&mut buf).ok()?;
    let _ = c.wait();
    let mut src = crate::capture::ppm(&buf)?;
    // (halved while it's over twice too big: a smooth picture, not a sampled one)
    let k = (w as f32 / src.width() as f32).min(h as f32 / src.height() as f32).min(1.0);
    let goal = (src.width() as f32 * k).max(1.0);
    while goal * 2.0 < src.width() as f32 && src.width() > 2 && src.height() > 2 {
        let mut half = tiny_skia::Pixmap::new(src.width() / 2, src.height() / 2)?;
        half.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_scale(0.5, 0.5), None);
        src = half;
    }
    let k = (w as f32 / src.width() as f32).min(h as f32 / src.height() as f32).min(1.0);
    let (tw, th) = (((src.width() as f32 * k).round() as u32).max(1), ((src.height() as f32 * k).round() as u32).max(1));
    let mut out = tiny_skia::Pixmap::new(tw, th)?;
    out.draw_pixmap(0, 0, src.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() }, tiny_skia::Transform::from_scale(tw as f32 / src.width() as f32, th as f32 / src.height() as f32), None);
    // (its corners rounded like the frame it sits in)
    if let Some(path) = rounded(tw as f32, th as f32, radius.min(tw as f32 / 2.0).min(th as f32 / 2.0)) {
        if let Some(mut mask) = tiny_skia::Mask::new(tw, th) {
            mask.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
            out.apply_mask(&mask);
        }
    }
    for px in out.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
    Some(out)
}

fn rounded(w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(w - r, 0.0); pb.quad_to(w, 0.0, w, r);
    pb.line_to(w, h - r); pb.quad_to(w, h, w - r, h);
    pb.line_to(r, h); pb.quad_to(0.0, h, 0.0, h - r);
    pb.line_to(0.0, r); pb.quad_to(0.0, 0.0, r, 0.0);
    pb.close();
    pb.finish()
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, sw: &Switch, across: usize, thumbs: &std::collections::HashMap<u64, tiny_skia::Pixmap>) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let frame = c.frame();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let (wf, hf) = (w as f32, h as f32);
    Painter::pill(&mut pm, 0.0, 0.0, wf, hf, 22.0 * s, crate::draw::rim(alpha(text, 0.12), frame));
    Painter::pill(&mut pm, s, s, wf - 2.0 * s, hf - 2.0 * s, 21.0 * s, frame);
    // (more than three rows: the chosen one's row in view)
    let first_row = (sw.index / across).saturating_sub(2);
    for (i, win) in sw.list.iter().enumerate().skip(first_row * across).take(3 * across) {
        let k = i - first_row * across;
        let (x, y) = (PAD + (k % across) as f32 * (TW + GAP), PAD + (k / across) as f32 * (TH + GAP));
        let chosen = i == sw.index;
        let fh = TH - 36.0;
        if chosen { Painter::pill(&mut pm, x * s, y * s, TW * s, fh * s, 14.0 * s, accent); }
        let b = if chosen { 3.0 } else { 1.0 };
        Painter::pill(&mut pm, (x + b) * s, (y + b) * s, (TW - 2.0 * b) * s, (fh - 2.0 * b) * s, (14.0 - b) * s, high);
        // the window's picture, else the app's icon, big in the frame
        let app = crate::desk::App { id: win.app.clone(), icon: win.app.clone(), running: true, focused: false };
        let isz = (56.0 * s).round();
        if let Some(t) = thumbs.get(&win.id) {
            let (cx, cy) = ((x + TW / 2.0) * s, (y + fh / 2.0) * s);
            pm.draw_pixmap((cx - t.width() as f32 / 2.0).round() as i32, (cy - t.height() as f32 / 2.0).round() as i32, t.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        } else if let Some(ic) = crate::desk::icon_of(&app, isz as u32) {
            pm.draw_pixmap(((x + TW / 2.0) * s - isz / 2.0).round() as i32, ((y + fh / 2.0) * s - isz / 2.0).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
        // its small icon and title under it
        let small = (16.0 * s).round();
        if let Some(ic) = crate::desk::icon_of(&app, small as u32) {
            pm.draw_pixmap(((x + 6.0) * s).round() as i32, ((y + fh + 18.0) * s - small / 2.0).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
        let mut t = if win.title.is_empty() { win.app.clone() } else { win.title.clone() };
        while p.width(&t, 11.5 * s) / s > TW - 34.0 && t.chars().count() > 1 { t.pop(); }
        if t.chars().count() < win.title.chars().count() { t.push('…'); }
        p.text_k(&mut pm, &t, (x + 28.0) * s, (y + fh + 18.0) * s, 11.5 * s, text, if chosen { 5 } else { 0 });
        hits.push((x, y, TW, TH, i));
    }
    hits
}
