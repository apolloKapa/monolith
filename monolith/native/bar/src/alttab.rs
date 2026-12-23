//! Alt+Tab on Hyprland (the shell's core/HyprSwitch and status/WindowSwitcher): Hyprland has no
//! window switcher, so Monolith's keys hand Alt+Tab to the shell as global shortcuts
//! (monolith-alttab, -back, and -done as Alt is let go). A quick Alt+Tab goes back to the last
//! window; a card shows every window, most recent first (its picture, its app's icon and title),
//! the chosen one outlined in the accent (the outline glides from one to the next), and letting go
//! of Alt switches. Each window's picture is taken with `grim -T` as the card opens and kept: the
//! next time it's there at once, and taken again behind it. It never takes the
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

const GAP: f32 = 14.0;
const PAD: f32 = 18.0;
/// the row under a window's picture: its icon and title
const LABEL: f32 = 38.0;
/// how round a window's frame is, and how far in its picture sits
pub const ROUND: f32 = 16.0;
pub const INSET: f32 = 4.0;

/// the card's measures on a screen: a window's cell (its picture `ph` tall, the label under it),
/// how many go across
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo { pub tw: f32, pub ph: f32, pub across: usize }

impl Geo {
    pub fn th(&self) -> f32 { self.ph + LABEL }
    /// the room a window's picture has in its frame
    pub fn pic(&self) -> (f32, f32) { (self.tw - 2.0 * INSET, self.ph - 2.0 * INSET) }
    /// where the cell of the `k`th window shown is on the card
    pub fn cell(&self, k: usize) -> (f32, f32) { (PAD + (k % self.across) as f32 * (self.tw + GAP), PAD + (k / self.across) as f32 * (self.th() + GAP)) }
    /// the first row shown (more than three rows: the chosen one's row in view)
    pub fn first_row(&self, index: usize) -> usize { (index / self.across).saturating_sub(2) }
}

/// the windows whose picture was asked for while the card is shown (main.rs alt_shots) (#30)
pub static ASKED: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

/// the card's size for this many windows on a screen this wide (logical): a sixth of the screen
/// a window, its picture as wide as a screen is
pub fn size(n: usize, sw: f32) -> (u32, u32, Geo) {
    let tw = (sw / 6.0).clamp(220.0, 340.0).round();
    let ph = (tw * 9.0 / 16.0).round();
    let across = (((sw - 96.0 - 2.0 * PAD + GAP) / (tw + GAP)).floor() as usize).clamp(1, n.max(1));
    let rows = n.div_ceil(across).clamp(1, 3);
    let g = Geo { tw, ph, across };
    (((across as f32) * (tw + GAP) - GAP + 2.0 * PAD) as u32, ((rows as f32) * (g.th() + GAP) - GAP + 2.0 * PAD) as u32, g)
}

fn alpha(c: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// a window's picture (its toplevel identifier, `grim -T`), fitted into w × h pixels with corners
/// rounded by `radius`; in the canvas' byte order
pub fn shot(ident: &str, w: u32, h: u32, radius: f32) -> Option<tiny_skia::Pixmap> {
    use std::io::Read;
    // (Bedrock draws the window itself, already about the size asked: its IPC window-shot. It has
    // no per-window capture for grim, so the card showed only icons there)
    let buf = if crate::umbriel::bedrock() {
        crate::umbriel::window_shot(ident, w, h)?
    } else {
        let mut c = std::process::Command::new("grim").args(["-t", "ppm", "-T", ident, "-"]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
        let mut buf = Vec::new();
        c.stdout.take()?.read_to_end(&mut buf).ok()?;
        let _ = c.wait();
        buf
    };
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
    if let Some(path) = rounded(0.0, 0.0, tw as f32, th as f32, radius) {
        if let Some(mut mask) = tiny_skia::Mask::new(tw, th) {
            mask.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
            out.apply_mask(&mask);
        }
    }
    for px in out.data_mut().chunks_exact_mut(4) { px.swap(0, 2); }
    Some(out)
}

/// a box with round corners (quarter circles, as the frames are drawn)
pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.447_715_25;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y); pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// what the card shows now: the windows, where the chosen one's outline is (the card's own
/// measure; it glides from one window to the next), each picture there is
pub struct View<'a> { pub sw: &'a Switch, pub geo: Geo, pub ring: (f32, f32), pub thumbs: &'a std::collections::HashMap<u64, tiny_skia::Pixmap> }

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let c = &p.colors;
    let (text, accent, dim) = (c.text, c.accent, c.dim);
    let frame = c.frame();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let (wf, hf) = (w as f32, h as f32);
    let (sw, g) = (v.sw, v.geo);
    Painter::outlined(&mut pm, 0.0, 0.0, wf, hf, 26.0 * s, frame, s, crate::draw::rim(alpha(text, 0.12), frame));
    let first = g.first_row(sw.index) * g.across;
    for (i, win) in sw.list.iter().enumerate().skip(first).take(3 * g.across) {
        let (x, y) = g.cell(i - first);
        let chosen = i == sw.index;
        Painter::pill(&mut pm, x * s, y * s, g.tw * s, g.ph * s, ROUND * s, high);
        // the window's picture in the middle of its frame (its corners round as the frame's are,
        // set in by the same all the way round), else the app's icon, big
        let app = crate::desk::App { id: win.app.clone(), icon: win.app.clone(), running: true, focused: false, asking: false };
        let (cx, cy) = ((x + g.tw / 2.0) * s, (y + g.ph / 2.0) * s);
        let room = g.pic();
        let fits = |t: &tiny_skia::Pixmap| t.width() as f32 <= room.0 * s + 1.5 && t.height() as f32 <= room.1 * s + 1.5;
        if let Some(t) = v.thumbs.get(&win.id).filter(|t| fits(t)) {
            pm.draw_pixmap((cx - t.width() as f32 / 2.0).round() as i32, (cy - t.height() as f32 / 2.0).round() as i32, t.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        } else {
            let isz = (72.0 * s).round();
            if let Some(ic) = crate::desk::icon_of(&app, isz as u32) {
                pm.draw_pixmap((cx - isz / 2.0).round() as i32, (cy - isz / 2.0).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
            }
        }
        // its small icon and title under it
        let small = (18.0 * s).round();
        let ly = (y + g.ph + LABEL / 2.0 + 1.0) * s;
        if let Some(ic) = crate::desk::icon_of(&app, small as u32) {
            pm.draw_pixmap(((x + 8.0) * s).round() as i32, (ly - small / 2.0).round() as i32, ic.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
        }
        let full = if win.title.is_empty() { win.app.clone() } else { win.title.clone() };
        let mut t = full.clone();
        let k = if chosen { 5 } else { 0 };
        while p.width_k(&t, 12.5 * s, k) / s > g.tw - 44.0 && t.chars().count() > 1 { t.pop(); }
        if t.chars().count() < full.chars().count() { t = format!("{}…", t.trim_end()); }
        p.text_k(&mut pm, &t, (x + 34.0) * s, ly, 12.5 * s, if chosen { text } else { dim }, k);
        hits.push((x, y, g.tw, g.th(), i));
    }
    // the chosen one's outline, round the frame
    let ring = 3.0 * s;
    if let Some(path) = rounded(v.ring.0 * s + ring / 2.0, v.ring.1 * s + ring / 2.0, g.tw * s - ring, g.ph * s - ring, ROUND * s - ring / 2.0) {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(accent);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: ring, ..Default::default() }, tiny_skia::Transform::identity(), None);
    }
    hits
}
