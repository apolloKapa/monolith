//! Adding apps to the dock (the shell's dock/Dock.qml picker): a small window over the dock with
//! a search, every app that isn't pinned yet in a grid, A to Z. A click pins one and it leaves the
//! grid (the others close up); it stays open for more until Esc, a click outside, or Done.

use tiny_skia::{Color, Pixmap, PixmapMut, Transform};

use crate::cc::glyph_f;
use crate::draw::{mid as id, Motion, Painter, OUT_CUBIC};
use crate::launcher::Entry;

pub const W: u32 = 640;
pub const H: u32 = 480;
const COLS: usize = 5;
const CELL_H: f32 = 88.0;
const GRID_Y: f32 = 100.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Hit { App(String), Close, Clear }

pub struct State {
    pub query: String,
    pub apps: Vec<Entry>,
    pub icons: crate::icons::Icons,
    pub hover: Option<Hit>,
    /// how far down the grid is (where it's going; drawn easing there)
    pub scroll: f32,
    pub opened: std::time::Instant,
    mo: Motion,
    max_scroll: f32,
    glide: crate::draw::Glide,
    /// the app Enter pins (its place among those shown), ringed; moved by the arrow keys and kept
    /// in view. Enter took the first in the whole list, scrolled out of sight or not (#224)
    pub sel: usize,
    /// the arrows moved it last (the grid follows it); the wheel last: it follows the grid
    keyed: bool,
}

impl State {
    pub fn new(text_hex: &str) -> State {
        let mut apps: Vec<Entry> = crate::launcher::load(crate::launcher::Kind::Apps).into_iter().filter(|e| !e.id.is_empty()).collect();
        apps.sort_by_key(|e| e.name.to_lowercase());
        apps.dedup_by(|a, b| a.id == b.id);
        State { query: String::new(), apps, icons: crate::icons::Icons::new(text_hex), hover: None, scroll: 0.0, opened: std::time::Instant::now(), mo: Motion::default(), max_scroll: 0.0, glide: Default::default(), sel: 0, keyed: false }
    }
    /// the apps to show: not pinned, matching what's typed (name, or its keywords)
    fn shown(&self, pinned: &[String]) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        self.apps.iter().enumerate().filter(|(_, e)| !pinned.iter().any(|p| p == &e.id || format!("{p}.desktop") == e.id || p == e.id.trim_end_matches(".desktop")))
            .filter(|(_, e)| q.is_empty() || e.name.to_lowercase().contains(&q) || e.keywords.to_lowercase().contains(&q)).map(|(i, _)| i).collect()
    }
    /// the one picked (Enter pins it)
    pub fn first(&self, pinned: &[String]) -> Option<Entry> { let l = self.shown(pinned); l.get(self.sel.min(l.len().saturating_sub(1))).map(|&i| self.apps[i].clone()) }
    /// the arrows: the pick moved `d` places (a row is COLS), kept in the list
    pub fn step(&mut self, d: i32, pinned: &[String]) {
        let n = self.shown(pinned).len();
        if n == 0 { return; }
        let to = self.sel as i32 + d;
        if (0..n as i32).contains(&to) { self.sel = to as usize; }
        self.keyed = true;
    }
    /// a row's worth of places, for the arrows
    pub const ROW: i32 = COLS as i32;
    pub fn entry(&self, app: &str) -> Option<Entry> { self.apps.iter().find(|e| e.id == app).cloned() }
    pub fn scroll_by(&mut self, d: f32, notch: bool) { self.glide.to = self.scroll; self.glide.by(d, notch, 0.0, self.max_scroll); self.scroll = self.glide.to; self.keyed = false; }
    pub fn typed(&mut self) { self.scroll = 0.0; self.sel = 0; }
    /// something still easing: more frames
    pub fn moving(&self) -> bool { self.mo.moving || self.glide.moving() }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the window; where its buttons are (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State, pinned: &[String]) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    st.mo.begin();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    pm.fill(Color::TRANSPARENT);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = c.m("surface_container", (20, 20, 20), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let r = crate::draw::theme_corner(80.0, 12.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, wl, hl, r, c.frame(), ow.max(1.0), crate::draw::rim(if ow > 0.0 { oc } else { c.hair }, c.frame()), s);
    crate::finish::panel(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s);

    // (how much further in than before everything sits: as far as Roundness makes the corners cut in)
    let e = (crate::draw::pad_in(r, wl, hl, 14.0) - 14.0).max(0.0);
    let gy = GRID_Y + e;
    // the title, and ×
    p.text_k(&mut pm, "Add to the dock", (18.0 + e) * s, (28.0 + e) * s, 16.0 * s, text, 5);
    let hk = st.mo.to(id("dpclose", 0), (st.hover == Some(Hit::Close)) as u8 as f32, 150.0, OUT_CUBIC);
    if hk > 0.01 { Painter::pill(&mut pm, (wl - 46.0 - e) * s, (12.0 + e) * s, 32.0 * s, 32.0 * s, 16.0 * s, alpha(highest, hk)); }
    glyph_f(p, &mut pm, "close", wl - 30.0 - e, 28.0 + e, 20.0, crate::draw::lerp(sub, text, hk), s, false);
    hits.push((wl - 48.0 - e, 10.0 + e, 36.0, 36.0, Hit::Close));

    // the search
    let (fx, fy, fw, fh) = (16.0 + e * 0.5, 48.0 + e, wl - 32.0 - e, 40.0);
    Painter::pill(&mut pm, fx * s, fy * s, fw * s, fh * s, (fh / 2.0).min(r) * s, container);
    glyph_f(p, &mut pm, "search", fx + 22.0, fy + fh / 2.0, 19.0, sub, s, false);
    let tx = fx + 42.0;
    // (what's typed arrives letter by letter, the caret gliding after it: typed.rs)
    let tid = crate::draw::mid("typed-dockpick", 0);
    let shown = crate::typed::fit_end(p, &st.query, 13.5 * s, (fx + fw - 40.0 - tx) * s);
    let end = p.typed(&mut pm, tid, &shown, tx * s, (fy + fh / 2.0) * s, 13.5 * s, text, 0) / s;
    let ha = crate::typed::hint(tid, st.query.is_empty());
    if ha > 0.01 { p.text_k(&mut pm, "Search apps", tx * s, (fy + fh / 2.0) * s, 13.5 * s, crate::typed::faded(sub, ha), 0); }
    // (the caret, blinking, and still while it moves; and a × to clear what's typed)
    if crate::typed::moving() || crate::draw::still() || (st.opened.elapsed().as_millis() / 530) % 2 == 0 { Painter::pill(&mut pm, (end + 2.0 * (1.0 - ha)) * s, (fy + 11.0) * s, 2.0 * s, (fh - 22.0) * s, 1.0 * s, accent); }
    if !st.query.is_empty() {
        glyph_f(p, &mut pm, "close", fx + fw - 20.0, fy + fh / 2.0, 17.0, sub, s, false);
        hits.push((fx + fw - 38.0, fy, 38.0, fh, Hit::Clear));
    }

    // the grid: drawn on a layer of its own, cut to its room
    let list = st.shown(pinned);
    let (gx, gw, gh) = (12.0, wl - 24.0, hl - gy - 12.0 - e);
    let cw = gw / COLS as f32;
    let rows = list.len().div_ceil(COLS);
    st.max_scroll = (rows as f32 * CELL_H - gh + 8.0).max(0.0);
    st.sel = st.sel.min(list.len().saturating_sub(1));
    // (the pick kept in view as the arrows move it; the grid scrolled by the wheel: the pick
    // moved onto a row that shows)
    let top = (st.sel / COLS) as f32 * CELL_H;
    if st.keyed {
        if top < st.scroll { st.scroll = top; }
        if top + CELL_H > st.scroll + gh { st.scroll = top + CELL_H - gh + 8.0; }
    } else if !list.is_empty() && (top < st.scroll - 1.0 || top + CELL_H > st.scroll + gh + 1.0) {
        let row = ((st.scroll / CELL_H).ceil() as usize).min((rows.max(1) - 1) as usize);
        st.sel = (row * COLS + st.sel % COLS).min(list.len() - 1);
    }
    st.scroll = st.scroll.clamp(0.0, st.max_scroll);
    if (st.glide.to - st.scroll).abs() > 0.01 { st.glide.go(st.scroll, false); }
    let sy = st.glide.now();
    if list.is_empty() {
        let msg = if st.query.trim().is_empty() { "Every app is in the dock already" } else { "No apps match" };
        let mw = p.width(msg, 13.0 * s) / s;
        p.text_k(&mut pm, msg, (wl / 2.0 - mw / 2.0) * s, (gy + 60.0) * s, 13.0 * s, sub, 0);
    }
    if let Some(mut layer) = Pixmap::new((gw * s).ceil() as u32, (gh * s).ceil() as u32) {
        {
            let mut lm = layer.as_mut();
            for (k, &ai) in list.iter().enumerate() {
                let e = &st.apps[ai];
                // (each app eases to its place: pinning one, the others close up)
                let (tx0, ty0) = ((k % COLS) as f32 * cw, (k / COLS) as f32 * CELL_H);
                let ax = st.mo.to(id(&format!("dpx {}", e.id), 0), tx0, 220.0, OUT_CUBIC);
                let ay = st.mo.to(id(&format!("dpy {}", e.id), 0), ty0, 220.0, OUT_CUBIC) - sy;
                // (arriving as it opens: each a little after the one before)
                let arrive = st.mo.arrive(id(&format!("dpa {}", e.id), 0), 0.0, 1.0, (k.min(20) * 14) as f32, 260.0, OUT_CUBIC);
                if ay + CELL_H < 0.0 || ay > gh { continue; }
                let ay = ay + 10.0 * (1.0 - arrive);
                let hot = st.hover.as_ref() == Some(&Hit::App(e.id.clone()));
                let hk = st.mo.to(id(&format!("dph {}", e.id), 0), hot as u8 as f32, 140.0, OUT_CUBIC);
                if hk > 0.01 { Painter::pill(&mut lm, (ax + 2.0) * s, (ay + 2.0) * s, (cw - 4.0) * s, (CELL_H - 4.0) * s, 12.0_f32.min(r) * s, alpha(crate::draw::lerp(high, highest, 0.5), hk * arrive)); }
                // (the one Enter pins: ringed)
                if k == st.sel { crate::prefs::boxed(&mut lm, ax + 2.0, ay + 2.0, cw - 4.0, CELL_H - 4.0, 12.0_f32.min(r), Color::TRANSPARENT, 2.0, alpha(accent, 0.8 * arrive), s); }
                let isz = 38.0 * (1.0 + 0.08 * hk);
                crate::launcher::app_icon(p, &mut st.icons, &mut lm, e, (ax + cw / 2.0) * s, (ay + 32.0) * s, isz * s, s);
                let mut name = e.name.clone();
                while p.width(&name, 11.5 * s) / s > cw - 12.0 && name.chars().count() > 1 { name.pop(); }
                if name != e.name { name.push('…'); }
                let nw = p.width(&name, 11.5 * s) / s;
                p.text_k(&mut lm, &name, (ax + (cw - nw) / 2.0) * s, (ay + 68.0) * s, 11.5 * s, alpha(text, arrive), 0);
                if ay + CELL_H > 0.0 && ay < gh { hits.push((gx + ax, gy + ay.max(0.0), cw, (CELL_H).min(gh - ay.max(0.0)), Hit::App(e.id.clone()))); }
            }
        }
        pm.draw_pixmap((gx * s).round() as i32, (gy * s).round() as i32, layer.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
    }
    // (a thin bar showing where in the list it is)
    if st.max_scroll > 0.0 {
        let track = gh - 8.0;
        let bh = (gh / (st.max_scroll + gh) * track).max(28.0);
        let by = gy + 4.0 + (track - bh) * (sy / st.max_scroll).clamp(0.0, 1.0);
        Painter::pill(&mut pm, (wl - 9.0) * s, by * s, 3.0 * s, bh * s, 1.5 * s, alpha(text, 0.25));
    }
    hits
}

#[cfg(test)]
mod tests {
    /// (a look at it: the picker drawn to $PICK_PNG at the Roundness in $HOME's settings)
    #[test]
    #[ignore]
    fn draw_the_picker() {
        let Ok(out) = std::env::var("PICK_PNG") else { return };
        let s = 2.0;
        let (w, h) = ((super::W as f32 * s) as u32, (super::H as f32 * s) as u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut p = crate::draw::Painter::new();
        let mut st = super::State::new("#ffffff");
        super::paint(&mut p, &mut buf, w, h, s, &mut st, &[]);
        tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().to_owned().save_png(out).unwrap();
    }
}
