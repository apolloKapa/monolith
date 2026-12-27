//! Super + Tab: every window as a card with its picture (its app's icon where the desktop gives
//! none), its title, its app and its workspace, the last ones used first. The arrows or Tab go from
//! one to the next, Enter or a click goes to it, typing looks for one.

use tiny_skia::PixmapMut;

use crate::alttab::{Geo, INSET, ROUND};
use crate::draw::Painter;
use crate::launcher::{self, Entry, FIELD};

const GAP: f32 = 12.0;
const TOP: f32 = 14.0;
/// under a window's picture: its icon, title and app
const LABEL: f32 = 54.0;

#[derive(Clone, Debug)]
pub struct Grid {
    /// a picture's size, as Alt+Tab's (the pictures are shared)
    pub geo: Geo,
    pub cols: usize,
    /// the rows shown at once
    shown: usize,
    /// each window's workspace, by its id
    pub ws: std::collections::HashMap<String, String>,
    /// what each one's app uses, and its End button (winmem.rs)
    pub mem: crate::winmem::Watch,
}

impl Grid {
    /// `n` windows on a screen of this size (logical)
    pub fn new(n: usize, screen: (f32, f32)) -> Grid {
        let (_, _, mut geo) = crate::alttab::size(n.max(1), screen.0);
        let most = (((screen.0 - 64.0 - 2.0 * launcher::pad() + GAP) / (geo.tw + GAP)).floor() as usize).max(1);
        // (a square-ish block of them, not one long strip: 4 side by side at most, 5 once there are many)
        let cols = match n { 0..=4 => n.max(1), 5..=6 => 3, 7..=12 => 4, _ => 5 }.min(most);
        geo.across = cols;
        let room = screen.1 * 0.88 - 2.0 * launcher::pad() - FIELD - TOP;
        let fit = ((room + GAP) / (geo.ph + LABEL + GAP)).floor().max(1.0) as usize;
        Grid { geo, cols, shown: n.div_ceil(cols).clamp(1, fit.min(3)), ws: Default::default(), mem: Default::default() }
    }
    fn step(&self) -> f32 { self.geo.ph + LABEL + GAP }
    fn cell_w(&self) -> f32 { self.geo.tw + GAP }
    fn room(&self) -> f32 { self.shown as f32 * self.step() - GAP }
    pub fn size(&self) -> (u32, u32) {
        let w = (self.cols as f32 * self.cell_w() - GAP).max(launcher::W as f32 - 2.0 * launcher::pad());
        ((w + 2.0 * launcher::pad()).round() as u32, (2.0 * launcher::pad() + FIELD + TOP + self.room()).round() as u32)
    }
    /// how far `n` windows scroll
    pub fn end(&self, n: usize) -> f32 { (n.div_ceil(self.cols) as f32 * self.step() - GAP - self.room()).max(0.0) }
    /// how far down it has to be for the `i`th to show
    pub fn show(&self, i: usize, y: f32) -> f32 {
        let top = (i / self.cols) as f32 * self.step();
        if top < y { top } else if top + self.step() - GAP > y + self.room() { top + self.step() - GAP - self.room() } else { y }
    }
    /// where the `i`th of `n` is in the block (a row not full: in the middle)
    pub fn at(&self, i: usize, n: usize, wide: f32) -> (f32, f32) {
        let row = i / self.cols;
        let here = (n - row * self.cols).min(self.cols) as f32;
        ((wide - (here * self.cell_w() - GAP)) / 2.0 + (i % self.cols) as f32 * self.cell_w(), row as f32 * self.step())
    }
    /// the arrows: a card on, or a row up or down (into a shorter last row: its last)
    pub fn go(&self, sel: usize, n: usize, dx: i32, dy: i32) -> usize {
        if n == 0 { return 0; }
        if dx != 0 { return (sel as i32 + dx).rem_euclid(n as i32) as usize; }
        let to = sel as i32 + dy * self.cols as i32;
        if to < 0 { sel } else if to as usize >= n { if (n - 1) / self.cols > sel / self.cols { n - 1 } else { sel } } else { to as usize }
    }
}

pub struct View<'a> { pub apps: &'a [Entry], pub results: &'a [usize], pub query: &'a str, pub hover: Option<usize>, pub sel: usize, pub grid: &'a Grid, pub y: f32,
    /// where the chosen one's outline is (gliding), in the block
    pub ring: Option<(f32, f32)>,
    pub thumbs: &'a std::collections::HashMap<u64, tiny_skia::Pixmap> }

/// the menu's inside width
pub fn wide(w: f32) -> f32 { w - 2.0 * launcher::pad() }

pub fn paint(p: &mut Painter, icons: &mut crate::icons::Icons, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, usize)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (text, dim, accent) = (p.colors.text, p.colors.dim, p.colors.accent);
    let (soft, softer) = (p.colors.soft, p.colors.softer);
    let chip = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let dy = (1.0 - progress) * 14.0 * s;
    launcher::sheet(p, &mut pm, dy, s);
    let pad = launcher::pad();
    let (g, room_h) = (v.grid, v.grid.room());
    let in_w = wide(w as f32 / s);
    launcher::field(p, &mut pm, launcher::Kind::Windows, v.query, v.results.len(), (pad * s, dy + pad * s, in_w * s), s);
    let gy = pad + FIELD + TOP;
    let n = v.results.len();
    let y = v.y.clamp(0.0, g.end(n));
    let (tw, ph) = (g.geo.tw, g.geo.ph);
    // (on a layer cut to the cards' room, a hair more for the outline)
    let Some(mut layer) = tiny_skia::Pixmap::new(w, h) else { return hits };
    let mut lm = layer.as_mut();
    for (i, &a) in v.results.iter().enumerate() {
        let (cx, cy) = g.at(i, n, in_w);
        let (x, top) = (pad + cx, gy + cy - y);
        if top + ph + LABEL < gy { continue; }
        if top > gy + room_h { break; }
        let e = &v.apps[a];
        let end = v.hover == Some(crate::winmem::END + i);
        let (sel, hov) = (i == v.sel, v.hover == Some(i) || end);
        // the card: its picture in it, all the way to its sides but for a thin edge
        Painter::pill(&mut lm, x * s, dy + top * s, tw * s, (ph + LABEL) * s, ROUND * s, if sel || hov { softer } else { soft });
        let (mx, my) = ((x + tw / 2.0) * s, dy + (top + ph / 2.0) * s);
        let room = g.geo.pic();
        let fits = |t: &&tiny_skia::Pixmap| t.width() as f32 <= room.0 * s + 1.5 && t.height() as f32 <= room.1 * s + 1.5;
        // (the picture's room, a shade darker: windows of any shape sit in the same screen. Not on
        // glass: a rim within a rim)
        if !crate::draw::look().liquid { Painter::pill(&mut lm, (x + INSET) * s, dy + (top + INSET) * s, room.0 * s, room.1 * s, (ROUND - INSET) * s, p.colors.panel); }
        // (without an icon: a tile with the app's letter, not the title's)
        let tile = Entry { name: if e.sub.is_empty() { e.name.clone() } else { e.sub.clone() }, ..e.clone() };
        let pic = e.id.parse::<u64>().ok().and_then(|id| v.thumbs.get(&id)).filter(fits);
        if let Some(t) = pic { crate::draw::blit_over(&mut lm, &t, (mx - t.width() as f32 / 2.0).round() as i32, (my - t.height() as f32 / 2.0).round() as i32, None); }
        else {
            // (no picture of it: its app's icon, big)
            launcher::app_icon(p, icons, &mut lm, &tile, mx, my, (72.0 * s).round(), s);
        }
        // its workspace, on the picture's corner
        if let Some(name) = g.ws.get(&e.id) {
            let name = p.fit(name, 11.5 * s, 5, 90.0 * s);
            let nw = p.width_k(&name, 11.5 * s, 5) / s;
            let cw = (nw + 14.0).max(22.0);
            let (bx, by) = (x + tw - cw - 10.0, top + 10.0);
            Painter::pill(&mut lm, bx * s, dy + by * s, cw * s, 22.0 * s, 8.0 * s, chip);
            p.text_k(&mut lm, &name, (bx + (cw - nw) / 2.0) * s, dy + (by + 11.0) * s, 11.5 * s, text, 5);
        }
        let id = e.id.parse::<u64>().unwrap_or(0);
        // the pointer on it, or chosen: End, on the picture's lower corner. Pressed once: it says so
        let armed = g.mem.armed(id);
        let mut button = None;
        if armed || (sel || hov) && g.mem.can(id) {
            let say = if armed { crate::i18n::tr("Press again to end it") } else { crate::i18n::tr("End") }.to_string();
            let sw = p.width_k(&say, 11.5 * s, 5) / s;
            let bw = sw + 34.0;
            let (bx, by) = (x + tw - bw - 10.0, top + ph - 36.0);
            let red = p.colors.m("error", (255, 180, 171), 1.0);
            let (fill, ink) = if armed { (red, p.colors.m("on_error", (60, 8, 8), 1.0)) } else { (chip, if end { red } else { text }) };
            Painter::pill(&mut lm, bx * s, dy + by * s, bw * s, 26.0 * s, 9.0 * s, fill);
            let ic = crate::glyphs::icon("dangerous").to_string();
            p.text_k(&mut lm, &ic, (bx + 8.0) * s, dy + (by + 13.0) * s, 15.0 * s, ink, 1);
            p.text_k(&mut lm, &say, (bx + 27.0) * s, dy + (by + 13.0) * s, 11.5 * s, ink, 5);
            button = Some((bx, by, bw, 26.0f32));
        }
        // its icon, title and app under it, what it uses at the end
        let ly = top + ph + LABEL / 2.0 - 2.0;
        launcher::app_icon(p, icons, &mut lm, &tile, (x + 26.0) * s, dy + ly * s, (28.0 * s).round(), s);
        let used = g.mem.of(id).map(crate::winmem::size);
        let uw = used.as_ref().map_or(0.0, |u| p.width(u, 11.5 * s) / s);
        if let Some(u) = &used { p.text(&mut lm, u, (x + tw - 12.0 - uw) * s, dy + ly * s, 11.5 * s, dim, false); }
        let room = tw - 48.0 - 12.0 - if uw > 0.0 { uw + 10.0 } else { 0.0 };
        // (a title that's only the app's name: once)
        let one = e.sub.is_empty() || e.sub == e.name;
        let title = p.fit(&e.name, 13.5 * s, 5, room * s);
        p.text_k(&mut lm, &title, (x + 48.0) * s, dy + (ly - if one { 0.0 } else { 8.0 }) * s, 13.5 * s, text, 5);
        if !one { let app = p.fit(&e.sub, 12.0 * s, 0, room * s); p.text(&mut lm, &app, (x + 48.0) * s, dy + (ly + 9.5) * s, 12.0 * s, dim, false); }
        let (v0, v1) = (top.max(gy), (top + ph + LABEL).min(gy + room_h));
        // (the button first: the first box under the pointer counts)
        if let Some((bx, by, bw, bh)) = button { let (b0, b1) = (by.max(gy), (by + bh).min(gy + room_h)); if b1 > b0 + 4.0 { hits.push((bx, b0, bw, b1 - b0, crate::winmem::END + i)); } }
        if v1 > v0 + 4.0 { hits.push((x, v0, tw, v1 - v0, i)); }
    }
    // the chosen one's outline
    if let Some((rx, ry)) = v.ring.filter(|_| n > 0) {
        let b = 2.5 * s;
        // (in the style's own shape, cut corners and all; on glass a plain line, not more glass)
        if !crate::draw::look().liquid { Painter::edge_only(&mut lm, (pad + rx) * s, dy + (gy + ry - y) * s, tw * s, (ph + LABEL) * s, ROUND * s, b, accent); }
        else if let Some(path) = crate::alttab::rounded((pad + rx) * s + b / 2.0, dy + (gy + ry - y) * s + b / 2.0, tw * s - b, (ph + LABEL) * s - b, crate::draw::corner_now(ROUND * s, tw * s, (ph + LABEL) * s) - b / 2.0) {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(accent);
            paint.anti_alias = true;
            lm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: b, ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
    }
    crate::draw::blit_clip(&mut pm, &layer, 0.0, dy + (gy - 1.0) * s, w as f32, (room_h + 2.0) * s);
    if v.results.is_empty() {
        let say = crate::i18n::tr(if v.apps.is_empty() { "No windows open" } else { "Nothing matches that" }).to_string();
        let tw = p.width(&say, 14.0 * s);
        p.text(&mut pm, &say, (w as f32 - tw) / 2.0, dy + (gy + room_h / 2.0) * s, 14.0 * s, dim, false);
    }
    let end = g.end(n);
    if end > 0.0 {
        let bar = (room_h * room_h / (room_h + end)).max(28.0);
        Painter::pill(&mut pm, (pad + in_w + (pad - 3.0) / 2.0) * s, dy + (gy + (room_h - bar) * y / end) * s, 3.0 * s, bar * s, 1.5 * s, p.colors.hair);
    }
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_any_screen() {
        for screen in [(1280.0, 720.0), (1366.0, 768.0), (1920.0, 1080.0), (2560.0, 1440.0), (1080.0, 1920.0), (3440.0, 1440.0)] {
            for n in 0..40 {
                let g = Grid::new(n, screen);
                let (w, h) = g.size();
                assert!(w as f32 <= screen.0 && h as f32 <= screen.1, "{n} on {screen:?}: {w}x{h}");
                // (every card inside, none on another)
                let mut seen: Vec<(f32, f32)> = Vec::new();
                for i in 0..n {
                    let (x, y) = g.at(i, n, wide(w as f32));
                    assert!(x >= -0.6 && x + g.geo.tw <= wide(w as f32) + 0.6, "{i} of {n}: {x}");
                    assert!(seen.iter().all(|s| (s.0 - x).abs() >= g.geo.tw || (s.1 - y).abs() >= g.geo.ph + LABEL));
                    seen.push((x, y));
                    let to = g.show(i, 0.0);
                    assert!(y >= to - 0.01 && y + g.geo.ph + LABEL <= to + g.room() + 0.01 && to <= g.end(n) + 0.01);
                }
            }
        }
    }

    #[test]
    fn the_arrows() {
        let g = Grid::new(6, (1920.0, 1080.0));
        assert_eq!(g.cols, 3);
        assert_eq!(g.go(0, 6, 1, 0), 1);
        assert_eq!(g.go(5, 6, 1, 0), 0);
        assert_eq!(g.go(0, 6, -1, 0), 5);
        assert_eq!(g.go(1, 6, 0, 1), 4);
        assert_eq!(g.go(4, 6, 0, 1), 4);
        assert_eq!(g.go(2, 5, 0, 1), 4);
        assert_eq!(g.go(1, 6, 0, -1), 1);
        assert_eq!(g.go(0, 0, 0, 1), 0);
    }
}
