//! Settings as islands (Appearance → Settings window → Islands): no plain window, loose pieces over
//! a drawn forest. The groups of parts, the parts and the open part's pages are on one piece along
//! the top; under it every group of a page is a piece of its own, in two columns. The rows, the
//! search and the tabs are the ones of the pages on top (prefrail.rs).

use tiny_skia::{Color, PixmapMut};

use crate::cc::glyph_f;
use crate::draw::{lerp, mid as id, Painter, OUT_BACK, OUT_CUBIC};
use crate::prefs::{alpha, Cat, Ctl, Hit, Prefs, Row};

/// the pieces: this far from the window's sides, and from each other
pub const SIDE: f32 = 18.0;
const GAP: f32 = 18.0;
/// the piece along the top: where it starts, how tall it is, and its three lines' middles
const TOP: f32 = 16.0;
const HEAD: f32 = 146.0;
const LINES: (f32, f32, f32) = (TOP + 27.0, TOP + 77.0, TOP + 99.0);
/// where the page starts to show, and its first piece under that
pub const PAGE_TOP: f32 = TOP + HEAD + 4.0;
pub const LEAD: f32 = 14.0;
/// corners, and how far in from a piece's side its rows are
const R: f32 = 26.0;
const IN: f32 = 20.0;
/// a group's name: how far down its words' middle is, and how tall it is
pub const HEADING: (f32, f32) = (27.0, 42.0);
/// a piece's room above a first row without a name, and under its last one
const PAD: (f32, f32) = (8.0, 8.0);
/// the groups the parts are in, in their order (each begins at a part with `gap`)
pub const GROUPS: [&str; 7] = ["General", "Look", "Desktop", "Hardware", "Sound & alerts", "Tools", "Apps"];

type Hits = Vec<(f32, f32, f32, f32, Hit)>;

pub fn on(st: &Prefs) -> bool { st.guest.is_none() && crate::prefrail::look(&st.v) == "islands" }

/// the page in a window this wide: its left and width
pub fn column(wl: f32) -> (f32, f32) { (SIDE, wl - 2.0 * SIDE) }

/// how you want it: a drawing behind the pieces (`scene`), the style's own menu background (`plain`)
/// or nothing (`loose`), the last two Islands alone, how
/// solid they are, what's behind them blurred. The other layouts keep what's theirs unless you pick
/// a drawing, and have a solidity of their own: with Islands' at 0 their cards would be gone
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mine { pub scene: bool, pub loose: bool, pub plain: bool, pub sand: bool, pub solid: f32, pub blur: bool, pub sky: crate::sky::Mode }

pub fn mine(v: &serde_json::Value) -> Mine {
    let m = &v["menus"];
    let isl = crate::prefrail::look(v) == "islands";
    let (back, solid, blur) = if isl { ("islandBack", "islandSolid", "islandBlur") } else { ("lookBack", "lookSolid", "lookBlur") };
    let (sand, none) = (m[back].as_str() == Some("desert"), m[back].as_str() == Some("none"));
    // (Islands' "plain": the pieces on the window as the style draws any menu, its colour, its material, its glass)
    let plain = isl && m[back].as_str() == Some("plain");
    let scene = if isl { !none && !plain } else { sand || m[back].as_str() == Some("forest") };
    Mine { scene, loose: isl && none, plain, sand, solid: m[solid].as_f64().unwrap_or(if isl { 0.94 } else { 0.8 }).clamp(0.0, 1.0) as f32, blur: m[blur].as_bool() == Some(true),
        sky: if scene { crate::sky::mode(v, sand) } else { crate::sky::Mode::Still } }
}
const NONE: Mine = Mine { scene: false, loose: false, plain: false, sand: false, solid: 0.94, blur: false, sky: crate::sky::Mode::Still };
thread_local! { static ME: std::cell::Cell<Mine> = const { std::cell::Cell::new(NONE) }; }
/// the window being drawn has these (`own`: not a page in another menu, which has none of it)
pub fn take(v: &serde_json::Value, own: bool) -> Mine { let m = if own { mine(v) } else { NONE }; ME.with(|c| c.set(m)); m }
/// this window has the forest or the desert behind it
pub fn scenic(st: &Prefs) -> bool { st.guest.is_none() && mine(&st.v).scene }
/// … and the one being drawn does
pub fn behind() -> bool { me().scene }
/// a box of another layout over the drawing: as solid as you set it, blurred behind when that's on
#[allow(clippy::too_many_arguments)]
pub fn pane(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color, s: f32) {
    if me().blur { frosted(pm, x, y, w, h, r, 1.0, s); }
    Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, alpha(c, me().solid));
}
fn me() -> Mine { ME.with(|c| c.get()) }

/// how solid a piece is now: as you set it, a little less with a see-through theme
pub fn solid(p: &Painter) -> f32 { me().solid * (0.766 + 0.234 * p.colors.frame().alpha()) }
fn fill(p: &Painter) -> Color { alpha(p.colors.m("surface_container", (20, 20, 20), 1.0), solid(p)) }
/// the dimmer words' colour: nearer the others' the less there is behind them
pub fn dim(sub: Color, text: Color) -> Color { lerp(sub, text, (0.9 - me().solid).clamp(0.0, 0.85)) }

/// a piece with its soft shadow; `k`: how much of it is there yet
pub fn piece(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, k: f32, s: f32) {
    // (in proportion to its size: with Roundness turned up a piece of one row was a pill)
    let r = pane_r(w, h);
    let cap = crate::draw::card_corner(R, w, h) * s;
    let me = me();
    if me.blur && me.scene { crate::draw::capped(cap, || frosted(pm, x, y, w, h, R, k, s)); }
    // (see-through: the shadow would show through it)
    let shade = shade(k);
    let (ow, oc) = crate::draw::outline(p.colors.text, p.colors.accent);
    let (fill, line) = (alpha(fill(p), k), alpha(oc, k * me.solid.sqrt()));
    if shade.alpha() > 0.001 {
        // (six layers, each a little wider: laid together, a stretch they share only once)
        let layers = shade_layers(x, y, w, h, r, s);
        // (not under the piece itself, where its own fill overwrites whatever is there)
        let hides = crate::draw::capped(cap, || Painter::outlined_hides(pm, x * s, y * s, w * s, h * s, R * s, fill, ow * s, line));
        crate::draw::exact(|| Painter::pills_stacked(pm, &layers, shade, hides.as_ref()));
    }
    crate::draw::capped(cap, || crate::prefs::boxed(pm, x, y, w, h, R, fill, ow, line, s));
}

/// a piece's shadow: how dark each of its layers is, and where they are (a corner of `r`)
fn shade(k: f32) -> Color { Color::from_rgba(0.0, 0.0, 0.0, 0.035 * k * ((me().solid - 0.5) * 2.0).clamp(0.0, 1.0)).unwrap_or(Color::TRANSPARENT) }
fn shade_layers(x: f32, y: f32, w: f32, h: f32, r: f32, s: f32) -> [[f32; 5]; 6] {
    std::array::from_fn(|i| { let o = 1.0 + i as f32 * 2.5; [(x - o) * s, (y - o + 6.0) * s, (w + 2.0 * o) * s, (h + 2.0 * o) * s, if r > 0.0 { (r + o) * s } else { 0.0 }] })
}
/// how dark the pieces cut at `line` make what's round them, in the rows `y0` to `y1` (a byte a
/// pixel; none: no shadow at all): where a piece really is and where it is as cut, the lighter of
/// the two, so its other end, near as it may be, keeps its own
fn shades(w: usize, y0: usize, y1: usize, boxes: &[[f32; 4]], line: f32, down: bool, s: f32) -> Vec<u8> {
    let shade = shade(1.0);
    let mut out = Vec::new();
    if shade.alpha() <= 0.001 { return out; }
    for b in boxes.iter().filter(|b| b[1] < line && b[1] + b[3] > line) {
        let r = pane_r(b[2], b[3]);
        let at = |y: f32| { let mut m = tiny_skia::Pixmap::new(w as u32, (y1 - y0) as u32)?; let mut l = shade_layers(b[0], y, b[2], b[3], r, s); for q in &mut l { q[1] -= y0 as f32; } crate::draw::exact(|| Painter::pills_stacked(&mut m.as_mut(), &l, shade, None)); Some(m) };
        let (Some(real), Some(cut)) = (at(b[1]), at(if down { line } else { line - b[3] })) else { return out };
        if out.is_empty() { out = vec![0; w * (y1 - y0)]; }
        for ((o, a), c) in out.iter_mut().zip(real.data().chunks_exact(4)).zip(cut.data().chunks_exact(4)) {
            let a = a[3].min(c[3]) as u32;
            if a > 0 { *o = (*o as u32 + a - *o as u32 * a / 255) as u8; }
        }
    }
    out
}

/// the forest under a piece, blurred
#[allow(clippy::too_many_arguments)]
fn frosted(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, k: f32, s: f32) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, x1) = (((x * s).floor() as i32).clamp(0, cw), (((x + w) * s).ceil() as i32).clamp(0, cw));
    let (y0, y1) = (((y * s).floor() as i32).clamp(0, ch), (((y + h) * s).ceil() as i32).clamp(0, ch));
    if x1 <= x0 || y1 <= y0 { return; }
    SOFT.with(|b| {
        let b = b.borrow();
        let Some((_, soft)) = b.as_ref().filter(|b| b.1.width() as i32 == cw && b.1.height() as i32 == ch) else { return };
        let Some(mut m) = tiny_skia::Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
        Painter::pill(&mut m.as_mut(), x * s - x0 as f32, y * s - y0 as f32, w * s, h * s, r * s, Color::WHITE);
        let a = (k.clamp(0.0, 1.0) * 256.0) as i32;
        for yy in y0..y1 {
            let (o, i) = ((yy * cw + x0) as usize * 4, ((yy - y0) * (x1 - x0)) as usize * 4);
            let n = (x1 - x0) as usize * 4;
            for ((o, f), m) in pm.data_mut()[o..o + n].chunks_exact_mut(4).zip(soft.data()[o..o + n].chunks_exact(4)).zip(m.data()[i..i + n].chunks_exact(4)) {
                let t = m[3] as i32 * a / 255;
                if t > 0 { for c in 0..4 { o[c] = (o[c] as i32 + ((f[c] as i32 - o[c] as i32) * t >> 8)) as u8; } }
            }
        }
    });
}

pub fn blurs() -> bool { me().blur }
pub fn set_solid() -> f32 { me().solid }
/// the drawing blurred, where a picture as big as the window has something
pub fn soft_under(pm: &mut PixmapMut, shape: &tiny_skia::Pixmap) {
    SOFT.with(|b| {
        let b = b.borrow();
        let Some((_, soft)) = b.as_ref().filter(|b| b.1.data().len() == pm.data_mut().len()) else { return };
        for ((o, f), m) in pm.data_mut().chunks_exact_mut(4).zip(soft.data().chunks_exact(4)).zip(shape.data().chunks_exact(4)) {
            match m[3] as i32 { 0 => {} 255 => o.copy_from_slice(f), t => for c in 0..4 { o[c] = (o[c] as i32 + (f[c] as i32 - o[c] as i32) * t / 255) as u8; } }
        }
    });
}

thread_local! { static SOFT: std::cell::RefCell<Option<(String, tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(None) }; }
thread_local! { static KEPT: std::cell::RefCell<Option<(String, tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(None) }; }
// (when the scene was last laid: its pictures are let go a while after)
thread_local! { static USED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }

/// the scene's pictures (a window's size each, the soft one too) are let go once Settings hasn't
/// drawn with them for ten seconds (two minutes until 8.2.7): closed, they were kept for good.
/// Not at once: drawing the forest again is most of what Settings' first picture takes (60 of
/// its 80 ms), and opened again a moment later it should be there at once, as the pages' own
/// pictures are (kept_idle). Never while Settings is open (the shell's rest asks only then).
/// Once a second, from the shell's rest; true: something went
pub const SCENE_KEPT_S: u64 = crate::pages::KEPT_S;
pub fn idle() -> bool { idle_at(std::time::Instant::now()) }
fn idle_at(now: std::time::Instant) -> bool {
    let Some(t) = USED.with(|u| u.get()) else { return false };
    if now.saturating_duration_since(t) < std::time::Duration::from_secs(SCENE_KEPT_S) { return false; }
    USED.with(|u| u.set(None));
    let a = KEPT.with(|k| k.borrow_mut().take().is_some());
    let b = SOFT.with(|k| k.borrow_mut().take().is_some());
    a || b
}

// ── the forest ──

/// the drawing itself. While the window's being dragged bigger or smaller it's drawn once and laid
/// under each new size (the same place, the same measure as drawn anew: only a little softer)
fn backdrop(p: &Painter, pm: &mut PixmapMut) {
    thread_local! { static PLATE: std::cell::RefCell<Option<((bool, bool), f32, tiny_skia::Pixmap)>> = const { std::cell::RefCell::new(None) }; }
    let draw = |pm: &mut PixmapMut| if me().sand { desert(p, pm, fixed()); } else { forest(p, pm); };
    PLATE.with(|k| {
        let mut k = k.borrow_mut();
        if !crate::resize::HELD.load(std::sync::atomic::Ordering::Relaxed) { *k = None; return draw(pm); }
        let t = covers(pm.width() as f32, pm.height() as f32);
        if k.as_ref().is_none_or(|k| k.0 != (me().sand, fixed())) {
            let Some(mut px) = tiny_skia::Pixmap::new((1440.0 * t.sx).round().max(1.0) as u32, (810.0 * t.sx).round().max(1.0) as u32) else { return draw(pm) };
            draw(&mut px.as_mut());
            *k = Some(((me().sand, fixed()), px.width() as f32 / 1440.0, px));
        }
        let Some((_, z, px)) = &*k else { return draw(pm) };
        crate::resize::laid(px, pm, t.sx / z, (t.tx, t.ty));
    });
}

/// the stars part of the drawing itself: they don't move (else they're sky.rs's)
fn fixed() -> bool { me().sky == crate::sky::Mode::Still }
/// what's in the sky moves, on a window of this size: how, and where its drawing lies
pub fn sky(p: &Painter, w: usize, h: usize) -> Option<(crate::sky::Mode, crate::sky::Place)> {
    if fixed() { return None; }
    let t = covers(w as f32, h as f32);
    Some((me().sky, crate::sky::Place { k: t.sx, x: t.tx, y: t.ty, w, h, sand: me().sand, light: light(p) }))
}

/// what's behind the pieces, with the window's corners: drawn once for a size and its colours
pub fn scene(p: &Painter, pm: &mut PixmapMut, at: (f32, f32, f32, f32), r: f32) {
    USED.with(|u| u.set(Some(std::time::Instant::now())));
    let (w, h) = (pm.width(), pm.height());
    let c = &p.colors;
    let key = format!("{} {} {w} {h} {at:?} {r} {:?} {:?} {:?} {}", me().sand, fixed(), c.accent, c.text, c.m("surface", (19, 19, 19), 1.0), crate::draw::corner_now(r, at.2, at.3));
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.as_ref().is_none_or(|x| x.0 != key) {
            let Some(mut px) = tiny_skia::Pixmap::new(w, h) else { return };
            backdrop(p, &mut px.as_mut());
            // (cut to the window's shape, whatever corners the style gives it)
            crate::preflooks::cut(&mut px, at, r);
            *k = Some((key, px));
        }
        let Some((key, px)) = &*k else { return };
        crate::draw::blit_over(pm, px, 0, 0, None);
        // (blurred once too, while that's on; let go of when it isn't)
        SOFT.with(|b| {
            let mut b = b.borrow_mut();
            if !me().blur { *b = None; } else if b.as_ref().is_none_or(|b| b.0 != *key) {
                // (made at a quarter of the size: as soft, and a sixteenth of the work)
                let shrunk = |from: &tiny_skia::Pixmap| {
                    let mut to = tiny_skia::Pixmap::new(from.width().div_ceil(2), from.height().div_ceil(2))?;
                    let q = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                    to.draw_pixmap(0, 0, from.as_ref(), &q, tiny_skia::Transform::from_scale(0.5, 0.5), None);
                    Some(to)
                };
                let Some(mut small) = shrunk(px).and_then(|x| shrunk(&x)) else { return };
                let (sw, sh) = (small.width() as usize, small.height() as usize);
                crate::lock::blur(small.data_mut(), sw, sh, ((w as f32 / 1160.0 * 3.5).round() as usize).max(1), 2);
                let Some(mut soft) = tiny_skia::Pixmap::new(w, h) else { return };
                let q = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
                soft.draw_pixmap(0, 0, small.as_ref(), &q, tiny_skia::Transform::from_scale(4.0, 4.0), None);
                *b = Some((key.clone(), soft));
            }
        });
    });
}

/// the desert, cut to a box's shape
pub fn sands(p: &Painter, pm: &mut PixmapMut, at: (f32, f32, f32, f32), r: f32) {
    let Some(mut px) = tiny_skia::Pixmap::new(pm.width(), pm.height()) else { return };
    desert(p, &mut px.as_mut(), true);
    crate::preflooks::cut(&mut px, at, r);
    crate::draw::blit_over(pm, &px, 0, 0, None);
}

/// a light theme
fn light(p: &Painter) -> bool {
    let su = p.colors.m("surface", (19, 19, 19), 1.0);
    0.3 * su.red() + 0.59 * su.green() + 0.11 * su.blue() > 0.5
}
/// a grey of the drawing in the theme's colours: a hint of the accent, darker in a dark theme
fn wood(p: &Painter, grey: f32, a: f32) -> Color {
    let c = &p.colors;
    let g = if light(p) { 0.42 + 0.58 * grey } else { grey * 0.62 };
    let top = c.accent.red().max(c.accent.green()).max(c.accent.blue()).max(0.01);
    let t = |x: f32| (g * (0.82 + 0.18 * x / top)).clamp(0.0, 1.0);
    Color::from_rgba(t(c.accent.red()), t(c.accent.green()), t(c.accent.blue()), a).unwrap_or(Color::BLACK)
}

/// a drawing of 1440 by 810 covers the window, its middle in the middle
fn covers(w: f32, h: f32) -> tiny_skia::Transform {
    let k = (w / 1440.0).max(h / 810.0);
    tiny_skia::Transform::from_row(k, 0.0, 0.0, k, (w - 1440.0 * k) / 2.0, (h - 810.0 * k) / 2.0)
}

/// sand at night, lit from the left: stars and three rows of dunes
fn desert(p: &Painter, pm: &mut PixmapMut, stars: bool) {
    use tiny_skia::*;
    let t = covers(pm.width() as f32, pm.height() as f32);
    // (a dark drawing already: as it is in a dark theme)
    let sand = |grey: f32, a: f32| wood(p, if light(p) { grey } else { grey * 1.5 }, a);
    let down = |a: Color, b: Color, y0: f32, y1: f32| LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1), vec![GradientStop::new(0.0, a), GradientStop::new(1.0, b)], SpreadMode::Pad, Transform::identity());
    let fill = |pm: &mut PixmapMut, path: &Path, shader: Option<Shader<'static>>| if let Some(shader) = shader { pm.fill_path(path, &Paint { shader, anti_alias: true, ..Default::default() }, FillRule::Winding, t, None); };
    // (the sky a little lighter than drawn: the pieces stand out from it)
    if let Some(all) = Rect::from_xywh(0.0, 0.0, 1440.0, 810.0) { fill(pm, &PathBuilder::from_rect(all), down(sand(0.12, 1.0), sand(0.34, 1.0), 0.0, 810.0)); }
    if stars { for (x, y, r, a) in STARS { if let Some(dot) = PathBuilder::from_circle(x as f32, y as f32, r) { fill_path(pm, &dot, Color::from_rgba(1.0, 1.0, 1.0, a).unwrap_or(Color::WHITE), t); } } }
    for (pts, lit, dark) in DUNES {
        // (the ridge: a soft line through its points)
        let ridge = |b: &mut PathBuilder| {
            b.move_to(pts[0].0, pts[0].1);
            for i in 0..pts.len() - 1 {
                let (p0, p1, p2, p3) = (pts[i.max(1) - 1], pts[i], pts[i + 1], pts[(i + 2).min(pts.len() - 1)]);
                b.cubic_to((p1.0 + (p2.0 - p0.0) / 6.0).round(), (p1.1 + (p2.1 - p0.1) / 6.0).round(), (p2.0 - (p3.0 - p1.0) / 6.0).round(), (p2.1 - (p3.1 - p1.1) / 6.0).round(), p2.0, p2.1);
            }
        };
        let mut b = PathBuilder::new();
        ridge(&mut b);
        b.line_to(1480.0, 810.0); b.line_to(-40.0, 810.0); b.close();
        if let Some(path) = b.finish() {
            let top = path.compute_tight_bounds().map_or(500.0, |r| r.top());
            fill(pm, &path, down(sand(lit, 1.0), sand(dark, 1.0), top, 810.0));
        }
        // (the side away from the light, down from each crest)
        for i in 1..pts.len() - 1 {
            let ((x, y), (nx, ny)) = (pts[i], pts[i + 1]);
            if y >= pts[i - 1].1 || y >= ny { continue; }
            let mut b = PathBuilder::new();
            b.move_to(x, y);
            b.cubic_to(x + 40.0, y + 10.0, nx - 80.0, ny - 6.0, nx, ny);
            b.cubic_to(nx - 90.0, ny + 60.0, x + 60.0, y + 130.0, x - 60.0, y + 190.0);
            b.cubic_to(x - 10.0, y + 110.0, x + 26.0, y + 50.0, x, y);
            b.close();
            if let Some(path) = b.finish() { fill_path(pm, &path, Color::from_rgba(0.0, 0.0, 0.0, 0.34).unwrap_or(Color::BLACK), t); }
        }
        let mut b = PathBuilder::new();
        ridge(&mut b);
        if let Some(path) = b.finish() {
            let mut paint = Paint { anti_alias: true, ..Default::default() };
            paint.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.3).unwrap_or(Color::WHITE));
            pm.stroke_path(&path, &paint, &Stroke { width: 1.5, ..Default::default() }, t, None);
        }
    }
}

fn forest(p: &Painter, pm: &mut PixmapMut) {
    // (a big window's in strips, one for each of a few cores: it was most of the wait for Settings'
    // first picture)
    let n = if pm.width() * pm.height() < 400_000 { 1 } else { crate::lock::hands() };
    forest_in(&trees(p), pm, n);
}
/// a part of the drawing: a box across it with its shading, or a shape in one colour
enum Part { Band(f32, f32, tiny_skia::Shader<'static>), Shape(tiny_skia::Path, Color) }
/// the forest's parts, from the back to the front
fn trees(p: &Painter) -> Vec<Part> {
    use tiny_skia::*;
    let mut out = Vec::new();
    let down = |a: Color, b: Color, y0: f32, y1: f32| LinearGradient::new(Point::from_xy(0.0, y0), Point::from_xy(0.0, y1), vec![GradientStop::new(0.0, a), GradientStop::new(1.0, b)], SpreadMode::Pad, Transform::identity());
    if let Some(sh) = down(wood(p, 0.604, 1.0), wood(p, 0.816, 1.0), 0.0, 810.0) { out.push(Part::Band(0.0, 810.0, sh)); }
    if let Some(moon) = PathBuilder::from_circle(420.0, 210.0, 60.0) { out.push(Part::Shape(moon, wood(p, 0.957, 0.8))); }
    for (n, (base, tall, grey, trees)) in PINES.iter().enumerate() {
        let col = wood(p, *grey as f32 / 255.0, 1.0);
        let mut b = PathBuilder::new();
        for (x, th) in trees.iter() {
            let (x, th) = (*x as f32, *th as f32);
            let (tw, m) = (th * 0.19, 7);
            b.move_to(x, base - th);
            for j in 1..=m { let f = j as f32 / m as f32; b.line_to(x + tw * f, base - th + th * f); b.line_to(x + tw * f * 0.5, base - th + th * f - th * 0.025); }
            for j in (1..=m).rev() { let f = j as f32 / m as f32; b.line_to(x - tw * f * 0.5, base - th + th * f - th * 0.025); b.line_to(x - tw * f, base - th + th * f); }
            b.close();
        }
        if let Some(path) = b.finish() { out.push(Part::Shape(path, col)); }
        if *base < 810.0 { out.push(Part::Band(base - 20.0, 830.0 - base, Shader::SolidColor(col))); }
        // (fog between this row and the next)
        if n < 4 { let (y0, y1) = (base - tall * 0.8, base + tall * 0.3); if let Some(sh) = down(wood(p, 0.824, 0.0), wood(p, 0.824, 0.5), y0, y1) { out.push(Part::Band(y0, y1 - y0, sh)); } }
    }
    out
}
/// …drawn over `pm` in `n` strips at once
fn forest_in(parts: &[Part], pm: &mut PixmapMut, n: usize) {
    let (w, h) = (pm.width(), pm.height());
    let t = covers(w as f32, h as f32);
    let draw = |pm: &mut PixmapMut, t: tiny_skia::Transform| for part in parts {
        match part {
            Part::Band(y, hh, sh) => if let Some(r) = tiny_skia::Rect::from_xywh(0.0, *y, 1440.0, *hh) { pm.fill_rect(r, &tiny_skia::Paint { shader: sh.clone(), anti_alias: true, ..Default::default() }, t, None); },
            Part::Shape(path, c) => fill_path(pm, path, *c, t),
        }
    };
    if n < 2 { return draw(pm, t); }
    let rows = h.div_ceil(n as u32).max(1);
    std::thread::scope(|sc| {
        for (i, strip) in pm.data_mut().chunks_mut((rows * w * 4) as usize).enumerate() {
            let draw = &draw;
            sc.spawn(move || {
                let hh = (strip.len() / (w as usize * 4)) as u32;
                if let Some(mut pm) = PixmapMut::from_bytes(strip, w, hh) { draw(&mut pm, t.post_translate(0.0, -((i as u32 * rows) as f32))); }
            });
        }
    });
}

fn fill_path(pm: &mut PixmapMut, path: &tiny_skia::Path, c: Color, t: tiny_skia::Transform) {
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(c);
    pm.fill_path(path, &paint, tiny_skia::FillRule::Winding, t, None);
}

// ── a page's groups, each a piece ──

/// where a page's pieces are: which rows each starts at, the column it's in (2: across both), how
/// tall it came out. The columns are picked once for a page: a piece never hops to the other one
/// because something opened in it
#[derive(Default)]
pub struct Isl { pub boxes: Vec<[f32; 4]>, key: PageKey, side: Vec<u8>, high: Vec<f32>, set: bool, wide: Vec<usize>, pub again: bool,
    /// its heights are those it had when it was last open (KNOWN), not yet seen to be right
    known: bool,
    /// whose first row each piece's is (preffold's slots), and the pieces kept in their columns
    slots: Vec<usize>, held: Vec<bool>, kept: bool,
    /// while rows come and go: how far along each height was found, and how it goes on from there
    way: Vec<(f32, f32)>,
    /// how many times over the page was drawn for the last picture
    pub drawn: u32 }

type PageKey = (&'static str, u32, Vec<usize>);
// (what each page came out as, for the next time it's opened: without it a page was drawn three
// times over for its first picture, only to know how tall its pieces are)
thread_local! { static KNOWN: std::cell::RefCell<std::collections::HashMap<PageKey, (Vec<u8>, Vec<f32>)>> = std::cell::RefCell::new(std::collections::HashMap::new()); }

/// a row that begins a piece: one with a group's name
fn named(r: &Row) -> bool {
    match r.ctl {
        Ctl::Head => !crate::prefrail::sentence(r.title),
        Ctl::Custom(k) => ["small:", "title:", "line:", "name:", "snd:head:"].iter().any(|p| k.starts_with(p)),
        _ => false,
    }
}

/// words about the whole page, over it: a piece of their own across both columns
pub fn intro(r: &Row) -> bool {
    match r.ctl {
        Ctl::Head => !named(r),
        Ctl::Custom(k) => k.starts_with("text:") || matches!(k, "ws:intro" | "menu:intro" | "login:intro" | "boot:intro" | "term:says"),
        _ => false,
    }
}
/// a card that says all there is about one thing: a piece of its own
fn alone(r: &Row) -> bool { matches!(r.ctl, Ctl::Custom(k) if k.starts_with("extras:") || k == "about:changelog") }
/// how much wider than the rows a part of a page is drawn, each way: its own box isn't there, so
/// what's in it begins where the rows do
pub fn wider(kind: &str) -> f32 {
    if ["extras:", "health:", "about:update", "about:pc", "about:changelog", "mic:check", "clips:new", "look:fontpreview", "phone:card", "edit:", "mini:card"].iter().any(|k| kind.starts_with(k)) { 14.0 } else { 0.0 }
}

/// the rows each piece starts at. A page of one group is parted at its plain lines
pub fn starts(rows: &[&'static Row]) -> Vec<usize> {
    let line = |r: &Row| matches!(r.ctl, Ctl::Custom("line"));
    let ends = |r: &Row| line(r) || named(r);
    let find = |lines: bool| {
        let mut out: Vec<usize> = Vec::new();
        let mut card = false;
        for (i, r) in rows.iter().enumerate() {
            match r.ctl { Ctl::Custom("disp:card:start") => card = true, Ctl::Custom("disp:card:end") => { card = false; continue; } _ => {} }
            // (a name with nothing under it isn't drawn: no piece for it)
            if matches!(r.ctl, Ctl::Custom(k) if k == "line" || k.starts_with("line:") || k.starts_with("name:")) && rows.get(i + 1).is_none_or(|n| ends(n)) { continue; }
            if card && !matches!(r.ctl, Ctl::Custom("disp:card:start")) { continue; }
            let after = i == 1 && intro(rows[0]) && !ends(r);
            // (the update's state goes across the top, what's under it begins a piece)
            let after = after || i > 0 && matches!(rows[i - 1].ctl, Ctl::Custom("about:update"));
            // (the boot animation's preview: under the switch and what's in place)
            let after = after || i > 0 && matches!(r.ctl, Ctl::Custom("boot:stage"));
            let own = alone(r) && !rows.get(i.wrapping_sub(1)).is_some_and(|b| named(b));
            if out.is_empty() || named(r) || after || own || (lines && line(r)) { out.push(i); }
        }
        out
    };
    let l = find(false);
    if l.len() > 1 + rows.first().is_some_and(|r| intro(r)) as usize { l } else { find(true) }
}

/// the pieces as the page is drawn: each column's end so far, and the piece being drawn
pub struct Lay { cols: [f32; 2], at: Option<usize>, from: f32, x: f32, w: f32, one: bool,
    /// how much of each piece there is: one whose rows all come or go together (preffold)
    ks: Vec<f32>, bys: Vec<f32> }

impl Lay {
    /// `narrow` measures what a part of a page takes in one column (a tall one goes across both)
    pub fn new(isl: &mut Isl, tab: &'static str, rows: &[&'static Row], px: f32, pw: f32, start: f32, folds: &crate::preffold::Folds, mut tall: impl FnMut(&str, f32) -> f32) -> Lay {
        let key = (tab, pw as u32, starts(rows));
        let one = pw < 860.0;
        let cw = (pw - GAP) / 2.0 - 2.0 * IN;
        isl.again = false;
        isl.boxes.clear();
        let ends = |g: usize| key.2.get(g + 1).copied().unwrap_or(rows.len());
        let ks: Vec<f32> = (0..key.2.len()).map(|g| folds.piece(key.2[g], ends(g))).collect();
        let bys: Vec<f32> = (0..key.2.len()).map(|g| { let b = folds.by(key.2[g]); if (key.2[g]..ends(g)).all(|i| folds.by(i) == b) { b } else { 0.0 } }).collect();
        // (rows came or went under a switch, the page still open: every piece stays in its column)
        let mut held = if folds.keep && isl.key != key && isl.key.0 == key.0 && isl.key.1 == key.1 && isl.slots.len() == isl.side.len() && isl.set {
            Some(key.2.iter().map(|a| isl.slots.iter().position(|q| *q == folds.slot(*a)).map(|o| (isl.side[o], isl.high[o]))).collect::<Vec<_>>())
        } else { None };
        let slots: Vec<usize> = key.2.iter().map(|a| folds.slot(*a)).collect();
        let had = if isl.key != key && held.is_none() { KNOWN.with(|k| k.borrow().get(&key).cloned()) } else { None };
        if let Some((side, high)) = had {
            (isl.side, isl.high, isl.set, isl.known, isl.key) = (side, high, true, true, key);
            isl.wide.clear();
            isl.held.clear();
            isl.kept = false;
        } else if isl.key != key {
            isl.known = false;
            let n = key.2.len();
            // (a switch or two over the whole page, before its groups: across the top)
            let lead = rows.first().is_some_and(|r| intro(r)) as usize;
            let few = |a: usize, b: usize| n > lead + 1 && !named(rows[a]) && rows[a..b].iter().all(|r| !matches!(r.ctl, Ctl::Custom("ws:stage"))) && rows[a..b].iter().filter(|r| !matches!(r.ctl, Ctl::Custom(k) if k.starts_with("line") || k.starts_with("name:"))).count() <= 3;
            isl.side = (0..n).map(|g| {
                let (a, b) = (key.2[g], key.2.get(g + 1).copied().unwrap_or(rows.len()));
                let big = rows[a..b].iter().any(|r| match r.ctl { Ctl::Gallery(_) => true, Ctl::Custom(k) if !named(r) && k != "line" => k.starts_with("look:") || tall(k, cw) > 230.0, _ => false });
                if big || n == 1 || (g == 0 && lead == 1) || (g == lead && few(a, b)) { 2 } else { 0 }
            }).collect();
            isl.high = vec![0.0; n];
            isl.set = false;
            isl.wide.clear();
            isl.held.clear();
            isl.kept = held.is_some();
            isl.way.clear();
            if let Some(h) = held.take() {
                isl.held = h.iter().map(|x| x.is_some()).collect();
                for (g, x) in h.into_iter().enumerate() { if let Some((side, high)) = x { isl.side[g] = side; isl.high[g] = high; } }
                isl.set = isl.held.iter().all(|x| *x);
            }
            isl.key = key;
        }
        isl.slots = slots;
        // (how tall each is now, from how tall it was in the picture before: right, so the page
        // is drawn once, not again and again to find out)
        if folds.moving() { for (h, w) in isl.high.iter_mut().zip(&mut isl.way) { *h += w.1 * (folds.e() - w.0); w.0 = folds.e(); } }
        isl.way.resize(isl.high.len(), (folds.e(), 0.0));
        Lay { cols: [start; 2], at: None, from: start, x: px, w: pw, one, ks, bys }
    }
    /// one starts at row `i`
    pub fn begins(&self, isl: &Isl, i: usize) -> bool { isl.key.2.contains(&i) }
    /// how much there is of the piece being drawn
    pub fn part(&self) -> f32 { self.at.map_or(1.0, |g| self.ks[g]) }
    /// and how much of it comes or goes from the beginning to the end
    pub fn by(&self) -> f32 { self.at.map_or(0.0, |g| self.bys[g]) }
    /// the piece that starts at row `i`, if one does: its box (as tall as it was last time)
    pub fn open(&mut self, isl: &mut Isl, i: usize, y: f32, folds: &mut crate::preffold::Folds) -> Option<(f32, f32, f32, f32)> {
        let g = isl.key.2.iter().position(|a| *a == i)?;
        self.close(isl, y, folds);
        folds.grew = 0.0;
        let side = if self.one { 2 } else { isl.side[g] };
        let half = (self.w - GAP) / 2.0;
        let (x, w, y) = match side {
            2 => (self.x, self.w, self.cols[0].max(self.cols[1])),
            c => (self.x + c as f32 * (half + GAP), half, self.cols[c as usize]),
        };
        self.at = Some(g);
        self.from = y;
        Some((x, y, w, isl.high[g]))
    }
    /// the piece being drawn ends at `y`
    fn close(&mut self, isl: &mut Isl, y: f32, folds: &mut crate::preffold::Folds) {
        let Some(g) = self.at.take() else { return };
        let k = self.ks[g];
        let h = y - self.from + PAD.1 * k;
        isl.way[g] = (folds.e(), folds.grew + PAD.1 * self.bys[g]);
        if (isl.high[g] - h).abs() > if folds.moving() { 1.2 } else { 0.5 } { isl.again = true; }
        isl.high[g] = h;
        let end = self.from + h + GAP * k;
        match if self.one { 2 } else { isl.side[g] } { 2 => self.cols = [end; 2], c => self.cols[c as usize] = end }
    }
    /// a row of this piece has too little room for its words in one column: it goes across both
    pub fn tight(&mut self, isl: &mut Isl) { if let (Some(g), false) = (self.at, isl.set) { isl.wide.push(g); } }
    /// all drawn: where the page ends. The first time, now that every piece's height is known,
    /// each goes into the column that's shorter then, in their order
    pub fn done(&mut self, isl: &mut Isl, y: f32, folds: &mut crate::preffold::Folds) -> f32 {
        self.close(isl, y, folds);
        if !isl.set {
            let held = |isl: &Isl, g: usize| isl.held.get(g).copied().unwrap_or(false);
            for g in std::mem::take(&mut isl.wide) { if !held(isl, g) { isl.side[g] = 2; } }
            // (one alone between two that go across, or at the end: across too, not beside nothing)
            let n = isl.side.len();
            for g in 0..n { if !held(isl, g) && isl.side[g] != 2 && (g == 0 || isl.side[g - 1] == 2) && (g + 1 == n || isl.side[g + 1] == 2) { isl.side[g] = 2; } }
            let mut c = [0.0f32; 2];
            for g in 0..isl.side.len() {
                if isl.side[g] == 2 { c = [c[0].max(c[1]) + isl.high[g] + GAP; 2]; continue; }
                let n = if held(isl, g) { isl.side[g] as usize } else { (c[1] < c[0] - 0.5) as usize };
                isl.side[g] = n as u8;
                c[n] += isl.high[g] + GAP;
            }
            isl.set = true;
            isl.again = true;
        } else if !isl.again {
            isl.known = false;
            // (pieces held in their columns as rows came and went: the next time it's opened it's laid out afresh)
            if !isl.kept { KNOWN.with(|k| {
                let mut k = k.borrow_mut();
                if k.get(&isl.key).is_some_and(|x| x.0 == isl.side && x.1 == isl.high) { return; }
                if k.len() >= 128 { k.clear(); }
                k.insert(isl.key.clone(), (isl.side.clone(), isl.high.clone()));
            }); }
        } else if isl.known {
            // (not as it was: laid out from nothing, as a page never seen)
            KNOWN.with(|k| k.borrow_mut().remove(&isl.key));
            isl.known = false;
            isl.key = Default::default();
        }
        self.cols[0].max(self.cols[1]) - GAP
    }
}

/// a piece's rows: how far in from its box (more with rounder corners), and the first one's top
pub fn inside(x: f32, y: f32, w: f32, h: f32, first: &Row) -> (f32, f32, f32) {
    let i = crate::draw::pad_in(R, w, h.max(120.0), IN).min(34.0);
    (x + i, w - 2.0 * i, if named(first) { y } else if intro(first) { y + 13.0 } else if matches!(first.ctl, Ctl::Custom(k) if wider(k) == 0.0) { y + IN } else { y + PAD.0 })
}

// ── along the top ──

/// the piece along the top, kept with the window's background
pub fn panel(p: &Painter, pm: &mut PixmapMut, wl: f32, s: f32) {
    let (x, w) = column(wl);
    piece(p, pm, x, TOP, w, HEAD, 1.0, s);
    let hair = p.colors.hair;
    let line = |pm: &mut PixmapMut, x: f32, y: f32, w: f32| Painter::pill_plain(pm, x * s, y * s, w * s, s.max(1.0), 0.0, hair);
    line(pm, x, TOP + 54.0, w);
    // (clear of the piece's round or cut corners)
    line(pm, x + IN, LINES.2 + 38.0, w - 2.0 * IN);
}

/// the page ends in the open: a little under the top piece a piece scrolled there is cut with round
/// corners of its own (never into that one: they're one colour, and ran into each other), and at
/// the window's end it's cut to the window's corners, or with nothing behind them to round ones
/// again. `kept`: the window without its page, `shape`: its corners, `boxes`: the page's pieces
pub fn tuck(pm: &mut PixmapMut, kept: Under, shape: &[u8], boxes: &[[f32; 4]], hl: f32, s: f32) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    if shape.len() != w * h * 4 || matches!(kept, Under::All(k) if k.len() != shape.len()) { return; }
    let mut cut = |line: f32, down: bool| {
        let tall = boxes.iter().map(|b| pane_r(b[2], b[3]) * 2.0).fold(14.0f32, f32::max) + 2.0;
        let (from, to) = if down { (PAGE_TOP, line + tall) } else { (line - tall, hl) };
        let (y0, y1) = ((from * s).max(0.0) as usize, ((to * s).ceil() as usize).min(h));
        if y1 <= y0 { return; }
        // (the pieces cut there, as they'd be drawn starting there)
        let Some(mut m) = tiny_skia::Pixmap::new(w as u32, (y1 - y0) as u32) else { return };
        let mut there = vec![false; w];
        for b in boxes.iter().filter(|b| b[1] < line && b[1] + b[3] > line) {
            let y = if down { line } else { line - b[3] };
            Painter::pill(&mut m.as_mut(), b[0] * s, y * s - y0 as f32, b[2] * s, b[3] * s, R * s, Color::WHITE);
            for t in &mut there[((b[0] * s).floor().max(0.0) as usize).min(w)..(((b[0] + b[2]) * s).ceil() as usize).min(w)] { *t = true; }
        }
        // (and their shadow, round the shape they have there. The page's own shadow is the whole
        // piece's: straight down beside it and none at all in the corner cut out of it, a hard
        // edge from the one to the other at both sides of every cut piece)
        let dark = shades(w, y0, y1, boxes, line, down, s);
        // (beside a cut piece there's its shadow alone; a piece that isn't cut has its columns)
        let mut near = vec![false; if dark.is_empty() { 0 } else { w }];
        if !near.is_empty() {
            let cols = |b: &[f32; 4], o: f32| (((b[0] - o) * s).floor().max(0.0) as usize).min(w)..(((b[0] + b[2] + o) * s).ceil().max(0.0) as usize).min(w);
            for b in boxes.iter().filter(|b| b[1] < line && b[1] + b[3] > line) { near[cols(b, 14.0)].fill(true); }
            for b in boxes.iter().filter(|b| if down { b[1] >= line && b[1] < to } else { b[1] + b[3] <= line && b[1] + b[3] > from }) { near[cols(b, 0.0)].fill(false); }
        }
        let data = pm.data_mut();
        for y in y0..y1 {
            let d = if down { (y as f32 + 0.5) / s - line } else { line - (y as f32 + 0.5) / s };
            // (beside them there's only a shadow, which fades)
            let fade = ((d / 12.0).clamp(0.0, 1.0) * 255.0) as i32;
            let mask = &m.data()[(y - y0) * w * 4..];
            // (a row the bands don't have: the window as it's kept. There is none, under_rows takes
            // more rows than any cut reaches)
            let kept = kept.row(y, w).unwrap_or(&shape[y * w * 4..(y + 1) * w * 4]);
            for x in 0..w {
                let k = if there[x] { mask[x * 4 + 3] as i32 } else if near.get(x) == Some(&true) { 0 } else { fade };
                if k >= 255 { continue; }
                let i = (y * w + x) * 4;
                let dk = dark.get((y - y0) * w + x).copied().unwrap_or(0) as i32;
                for (c, (o, b)) in data[i..i + 4].iter_mut().zip(&kept[x * 4..x * 4 + 4]).enumerate() {
                    let b = (*b as i32 * (255 - dk) + 127) / 255 + if c == 3 { dk } else { 0 };
                    *o = (b + (*o as i32 - b) * k / 255) as u8;
                }
            }
        }
    };
    cut(CUT, true);
    if me().loose { cut(hl - 1.0, false); } else {
        let data = pm.data_mut();
        let row = (((hl - 90.0).max(0.0) * s) as usize).min(h);
        let a = row * w * 4;
        // (a solid window: where it is, is in what's kept of it. One you see through, glass or
        // Transparency, is nowhere whole there: cut by that, the page's last 90 px were gone
        // with it, a piece ending in a straight line above an empty band (Plain behind the
        // pieces under Liquid glass). Its shape is drawn for the cut then: the window's own
        // corners; none when it comes out of the Frame, which is the whole picture)
        let mid = (((hl - 45.0).max(0.0) * s) as usize).min(h.saturating_sub(1));
        let solid = h == 0 || [w / 4, w / 2, w * 3 / 4].iter().all(|x| shape[(mid * w + x.min(&(w.saturating_sub(1)))) * 4 + 3] == 255);
        if solid {
            for (o, k) in data[a..].chunks_exact_mut(4).zip(shape[a..].chunks_exact(4)) {
                if k[3] < 255 { for v in o { *v = (*v as u16 * k[3] as u16 / 255) as u8; } }
            }
        } else if !crate::joined::on() && row < h {
            let Some(mut m) = tiny_skia::Pixmap::new(w as u32, (h - row) as u32) else { return };
            Painter::pill_plain(&mut m.as_mut(), 0.0, -(row as f32), w as f32, hl * s, WINDOW_R * s, Color::WHITE);
            for ((o, k), b) in data[a..].chunks_exact_mut(4).zip(m.data().chunks_exact(4)).zip(shape[a..].chunks_exact(4)) {
                let k = k[3] as i32;
                if k >= 255 { continue; }
                for (o, b) in o.iter_mut().zip(b) { *o = (*b as i32 + (*o as i32 - *b as i32) * k / 255) as u8; }
            }
        }
    }
}
/// The window without its page, for `tuck`: all of it, or only the rows a cut can reach (with
/// something moving in the sky it's another picture at every draw: the whole window was copied
/// each time for the hundred rows that are looked at)
pub enum Under<'a> { All(&'a [u8]), Rows(&'a [(usize, crate::draw::Buf)]) }
impl Under<'_> {
    fn row(&self, y: usize, w: usize) -> Option<&[u8]> {
        match self {
            Under::All(k) => k.get(y * w * 4..(y + 1) * w * 4),
            Under::Rows(bands) => bands.iter().find_map(|(y0, b)| y.checked_sub(*y0).and_then(|d| b.get(d * w * 4..(d + 1) * w * 4))),
        }
    }
}
/// the rows of `data` (a window `w` by `h` pixels) that `tuck` can look at, whatever pieces there are:
/// a corner is never rounder than R and Roundness together
pub fn under_rows(data: &[u8], w: usize, h: usize, hl: f32, s: f32) -> Vec<(usize, crate::draw::Buf)> {
    let tall = (2.0 * (R + crate::draw::look().round.max(0.0))).max(14.0) + 2.0;
    let mut rows = vec![(PAGE_TOP, CUT + tall)];
    if me().loose { rows.push((hl - 1.0 - tall, hl)); }
    rows.into_iter().filter_map(|(from, to)| {
        let (y0, y1) = ((from * s).max(0.0) as usize, ((to * s).ceil() as usize).min(h));
        (y1 > y0 && data.len() >= y1 * w * 4).then(|| (y0, crate::draw::Buf::of(&data[y0 * w * 4..y1 * w * 4])))
    }).collect()
}

/// the Settings window's corner (prefs::paint_once draws it so)
pub const WINDOW_R: f32 = 22.0;

/// where a scrolled piece is cut: a gap under the top one
const CUT: f32 = PAGE_TOP + 6.0;

/// which group a part is in
pub fn group(cats: &[Cat], k: usize) -> usize { cats[..=k.min(cats.len() - 1)].iter().skip(1).filter(|c| c.gap).count() }

/// the least space between two groups, and the narrowest the search gets
const GAPS: f32 = 14.0;
const FIND: f32 = 140.0;
/// the narrowest window the groups' names fit in, in your language
pub fn least(p: &mut Painter) -> f32 {
    let words: f32 = GROUPS.iter().map(|t| p.width_k(crate::i18n::tr(t), 13.0, 3) + GAPS).sum();
    let name = 41.0 + p.width_k(crate::i18n::tr("Settings"), 15.0, 3);
    2.0 * (SIDE + 30.0) + name + 32.0 + words + FIND + 46.0
}

/// what's on it: the groups, the search and you; the open group's parts; the open part's pages
pub fn top(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat]) -> Hits {
    let mut hits: Hits = Vec::new();
    let c = &p.colors;
    let (text, sub, accent) = (c.text, dim(c.m("on_surface_variant", (160, 160, 160), 1.0), c.text), c.accent);
    let (on_accent, high, highest) = (c.m("on_primary", (0, 0, 0), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0));
    let (wx, ww) = column(wl);
    let pad = crate::draw::pad_in(R, ww, HEAD, 18.0).min(30.0);
    let (px, pw) = (wx + pad, ww - 2.0 * pad);
    let ci = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab)).unwrap_or(0);
    let cat = &cats[ci];
    let cur = group(cats, ci);

    // its name, and you at the other end
    let y = LINES.0;
    Painter::pill(pm, px * s, (y - 15.0) * s, 30.0 * s, 30.0 * s, 9.0 * s, accent);
    glyph_f(p, pm, "settings", px + 15.0, y, 19.0, on_accent, s, true);
    let name_end = p.text_k(pm, "Settings", (px + 41.0) * s, y * s, 15.0 * s, text, 3) / s;
    let sc = st.motion.to(id("rlme", 0), if st.hover == Some(Hit::Me) { 1.08 } else { 1.0 }, 260.0, OUT_BACK);
    crate::pages::avatar(p, pm, px + pw - 16.0, y, 32.0 * sc, s);
    hits.push((px + pw - 36.0, y - 20.0, 40.0, 40.0, Hit::Me));
    // the groups: each opens at its first part
    let names: Vec<(usize, &str, f32)> = (0..=group(cats, cats.len() - 1)).filter_map(|g| Some((cats.iter().enumerate().position(|(k, _)| group(cats, k) == g)?, *GROUPS.get(g)?, 0.0))).map(|(k, t, _)| (k, t, p.width_k(t, 13.0 * s, 3) / s)).collect();
    // (a narrow window: the search gives way first, then the space between the groups)
    let words: f32 = names.iter().map(|n| n.2).sum();
    let fw = 230.0f32.min(pw * 0.24).min((px + pw - 46.0 - name_end - 32.0 - words - GAPS * names.len() as f32).max(FIND));
    let find = (px + pw - 32.0 - 14.0 - fw, y - 17.0, fw, 34.0);
    crate::prefrail::find_box(p, pm, s, st, find, highest_mix(high, highest), &mut hits);

    let (a, b) = (name_end + 16.0, find.0 - 16.0);
    let gp = {
        ((b - a - words) / names.len().max(1) as f32).clamp(GAPS, 34.0)
    };
    let all: f32 = names.iter().map(|n| n.2 + gp).sum();
    let mut x = a + ((b - a - all) / 2.0).max(0.0);
    let seats: Vec<f32> = names.iter().map(|n| { let at = x; x += n.2 + gp; at }).collect();
    if let (Some(gx), Some(n)) = (seats.get(cur), names.get(cur)) {
        let (gx, gw) = (st.motion.to(id("isgx", 0), *gx, 300.0, OUT_CUBIC), st.motion.to(id("isgw", 0), n.2 + gp, 300.0, OUT_CUBIC));
        Painter::pill(pm, gx * s, (y - 16.0) * s, gw * s, 32.0 * s, 16.0 * s, accent);
    }
    for (g, (k, t, w)) in names.iter().enumerate() {
        let is = g == cur;
        // (a part of the row under it has the same hit: only this one lights up under the pointer when it isn't there)
        let hk = st.motion.to(id("isgh", g), (!is && st.hover == Some(Hit::Cat(*k))) as u8 as f32, 160.0, OUT_CUBIC);
        let ck = st.motion.to(id("isgc", g), is as u8 as f32, 220.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, seats[g] * s, (y - 16.0) * s, (w + gp) * s, 32.0 * s, 16.0 * s, alpha(highest, hk)); }
        let off = (w + gp - p.width_k(t, 13.0 * s, if is { 3 } else { 0 }) / s) / 2.0;
        p.text_k(pm, t, (seats[g] + off) * s, y * s, 13.0 * s, lerp(lerp(sub, text, 0.6 + 0.4 * hk), on_accent, ck), if is { 3 } else { 0 });
        if !is { hits.push((seats[g], y - 20.0, w + gp, 40.0, Hit::Cat(*k))); }
    }

    // the open group's parts. (Too long for the row in some language: only the open one says its name)
    let y = LINES.1;
    let here: Vec<usize> = (0..cats.len()).filter(|k| group(cats, *k) == cur).collect();
    let wide = |p: &mut Painter, k: usize| p.width_k(cats[k].title, 13.0 * s, 0) / s + 50.0;
    let whole: f32 = here.iter().map(|k| wide(p, *k) + 8.0).sum::<f32>() - 8.0;
    let names_fit = whole <= pw;
    let mut x = px;
    for k in here {
        let is = k == ci;
        let w = if names_fit || is { wide(p, k) } else { 40.0 };
        let hit = Hit::Cat(k);
        let hk = st.motion.to(id("isph", k), (!is && st.hover.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
        let ck = st.motion.to(id("ispc", k), is as u8 as f32, 220.0, OUT_CUBIC);
        let sz = st.motion.to(id("isps", k), if st.pressed.as_ref() == Some(&hit) { 0.9 } else { 1.0 }, 200.0, OUT_BACK);
        let lit = lerp(highest, text, 0.12);
        Painter::pill(pm, x * s, (y - 16.0) * s, w * s, 32.0 * s, 10.0 * s, lerp(lerp(high, highest, hk), lit, ck));
        glyph_f(p, pm, cats[k].icon, x + 20.0, y, 17.0 * sz, lerp(sub, text, hk.max(ck)), s, is);
        if names_fit || is { p.text_k(pm, cats[k].title, (x + 36.0) * s, y * s, 13.0 * s, lerp(sub, text, hk.max(ck).max(0.35)), 0); }
        hits.push((x - 4.0, y - 19.0, w + 8.0, 38.0, hit));
        x += w + 8.0;
    }

    // its pages, then what hangs over the page
    let mut over: Hits = Vec::new();
    if st.rail_cat != Some(ci) { st.rail_cat = Some(ci); st.motion.moving = true; }
    crate::prefrail::tabs(p, pm, s, st, cat, ci, (px, pw, LINES.2, 38.0), pw, &mut hits, &mut over);
    crate::prefrail::found(p, pm, s, st, cats, (find.0 + find.2, find.1 + find.3, hl), &mut over);
    over.extend(hits);
    over
}

fn highest_mix(a: Color, b: Color) -> Color { lerp(a, b, 0.35) }

/// the found settings' card: its left and right in a window this wide (the wheel over it is its own)
/// where the pieces are in the window, for the blur behind them: the top one, and what's seen of
/// the page's
pub fn panes(st: &Prefs, wl: f32, hl: f32) -> Vec<[f32; 4]> {
    let (x, w) = column(wl);
    let mut out = vec![[x, TOP, w, HEAD]];
    for [x, y, w, h] in &st.isl.boxes {
        let (a, b) = (y.max(CUT), (y + h).min(hl - 1.0));
        if b - a > 4.0 { out.push([*x, a, *w, b - a]); }
    }
    out
}
/// the same as Bedrock is told of them (realglass::soft)
pub fn glass(st: &Prefs, wl: f32, hl: f32) -> Vec<crate::realglass::Pane> {
    panes(st, wl, hl).into_iter().map(|[x, y, w, h]| {
        let r = pane_r(w, h);
        let (e, n) = crate::draw::smooth_corner(r, w.min(h) / 2.0, crate::draw::look().smooth);
        crate::realglass::Pane { x, y, w, h, r, k: 1.0, flat: true, corner: if n > 2.05 { (e, n) } else { (0.0, 0.0) }, ..Default::default() }
    }).collect()
}
/// their corners
pub fn pane_r(w: f32, h: f32) -> f32 { crate::draw::capped(crate::draw::card_corner(R, w, h), || crate::draw::corner_now(R, w, h)).min(h / 2.0) }

pub fn found_span(wl: f32) -> (f32, f32) {
    let (wx, ww) = column(wl);
    let pad = crate::draw::pad_in(R, ww, HEAD, 18.0).min(30.0);
    let right = wx + ww - pad - 46.0;
    (right - crate::prefrail::FOUND_W, right)
}

/// the desert's dunes, far to near: the points of each ridge, its grey at the top and at the bottom
const DUNES: [(&[(f32, f32)], f32, f32); 3] = [
    (&[(-40.0, 560.0), (180.0, 520.0), (420.0, 560.0), (640.0, 500.0), (900.0, 552.0), (1180.0, 498.0), (1480.0, 556.0)], 0.416, 0.235),
    (&[(-40.0, 640.0), (240.0, 585.0), (520.0, 640.0), (820.0, 560.0), (1080.0, 640.0), (1480.0, 590.0)], 0.494, 0.18),
    (&[(-40.0, 690.0), (320.0, 720.0), (700.0, 630.0), (1020.0, 720.0), (1480.0, 660.0)], 0.561, 0.122),
];
/// its stars: where, how big, how bright
pub const STARS: [(u16, u16, f32, f32); 110] = [
    (487, 303, 1.4, 0.28), (1236, 242, 1.4, 0.58), (1240, 6, 1.0, 0.37), (479, 98, 1.4, 0.51), (1125, 243, 1.0, 0.62), (308, 118, 1.4, 0.30), (1071, 199, 1.4, 0.21), (131, 81, 1.4, 0.23),
    (63, 137, 1.0, 0.59), (793, 365, 1.0, 0.46), (1181, 227, 0.7, 0.77), (199, 18, 0.7, 0.52), (528, 344, 1.0, 0.71), (616, 215, 1.4, 0.74), (1175, 179, 1.4, 0.58), (1196, 118, 1.0, 0.64),
    (58, 143, 1.4, 0.64), (334, 357, 1.0, 0.83), (1171, 291, 0.7, 0.66), (432, 324, 1.4, 0.37), (254, 32, 1.0, 0.76), (990, 45, 1.0, 0.72), (840, 77, 0.7, 0.39), (850, 60, 0.7, 0.59),
    (92, 193, 1.4, 0.58), (1128, 142, 1.4, 0.35), (73, 158, 0.7, 0.25), (1228, 274, 0.7, 0.82), (835, 149, 1.4, 0.37), (1412, 21, 1.0, 0.40), (283, 193, 1.0, 0.50), (1065, 197, 1.4, 0.76),
    (1394, 286, 0.7, 0.60), (1038, 138, 1.0, 0.61), (486, 154, 1.0, 0.84), (1067, 155, 1.4, 0.42), (850, 296, 1.0, 0.21), (1261, 301, 1.4, 0.29), (1297, 321, 1.0, 0.50), (1391, 180, 1.4, 0.66),
    (1002, 11, 1.4, 0.24), (1384, 10, 1.0, 0.36), (934, 152, 1.4, 0.59), (363, 186, 0.7, 0.40), (756, 304, 1.0, 0.40), (772, 53, 0.7, 0.83), (1400, 376, 0.7, 0.40), (455, 334, 1.0, 0.36),
    (383, 347, 1.0, 0.62), (198, 52, 1.4, 0.41), (683, 345, 0.7, 0.48), (346, 40, 1.0, 0.68), (446, 291, 1.0, 0.38), (247, 17, 1.4, 0.82), (645, 413, 1.4, 0.32), (570, 174, 1.4, 0.26),
    (1268, 176, 1.4, 0.28), (597, 265, 1.0, 0.50), (1298, 213, 1.0, 0.47), (838, 18, 1.0, 0.30), (9, 244, 1.4, 0.84), (889, 286, 1.4, 0.34), (935, 385, 1.4, 0.69), (591, 278, 1.0, 0.78),
    (139, 301, 1.0, 0.28), (500, 23, 0.7, 0.79), (1420, 262, 0.7, 0.78), (880, 295, 0.7, 0.21), (247, 87, 1.4, 0.39), (1357, 10, 1.4, 0.55), (109, 313, 0.7, 0.42), (517, 276, 1.0, 0.73),
    (125, 180, 0.7, 0.33), (1094, 418, 0.7, 0.31), (560, 412, 0.7, 0.74), (15, 249, 1.4, 0.57), (819, 25, 1.0, 0.36), (1265, 269, 1.4, 0.47), (968, 165, 0.7, 0.76), (259, 23, 0.7, 0.23),
    (988, 16, 1.4, 0.26), (1028, 250, 1.0, 0.30), (146, 179, 1.0, 0.62), (1201, 155, 1.0, 0.37), (673, 219, 0.7, 0.28), (7, 366, 1.4, 0.45), (163, 290, 0.7, 0.23), (943, 309, 1.4, 0.71),
    (778, 325, 0.7, 0.60), (883, 27, 1.0, 0.61), (1439, 161, 1.0, 0.82), (856, 235, 0.7, 0.36), (1097, 138, 1.4, 0.58), (870, 114, 1.0, 0.28), (57, 166, 1.0, 0.83), (1144, 404, 1.0, 0.28),
    (1414, 63, 1.4, 0.63), (1085, 405, 1.0, 0.63), (652, 288, 1.4, 0.27), (1203, 366, 0.7, 0.51), (483, 396, 1.0, 0.23), (188, 288, 0.7, 0.63), (769, 91, 0.7, 0.42), (248, 13, 0.7, 0.64),
    (1426, 145, 1.4, 0.39), (181, 18, 1.4, 0.53), (488, 54, 1.4, 0.69), (1133, 31, 1.4, 0.41), (1155, 92, 0.7, 0.36), (368, 330, 0.7, 0.50),
];
/// the forest's trees, row by row from the farthest: how far down the row stands, its height, its
/// grey, and each tree's middle and height (on 1440 × 810, as drawn in the design)
const PINES: [(f32, f32, u8, &[(u16, u16)]); 5] = [
    (520.0, 170.0, 162, &[(13, 184), (52, 164), (94, 129), (163, 127), (195, 146), (232, 148), (266, 174), (305, 128), (346, 131), (400, 180), (441, 119), (480, 186), (516, 158), (568, 161), (609, 163), (656, 160), (711, 155), (731, 115), (797, 148), (817, 183), (871, 166), (922, 132), (949, 178), (984, 169), (1026, 163), (1086, 183), (1133, 149), (1156, 122), (1208, 149), (1237, 180), (1292, 164), (1326, 129), (1362, 137), (1412, 143)]),
    (600.0, 230.0, 124, &[(21, 236), (91, 168), (125, 167), (186, 250), (221, 229), (276, 151), (344, 185), (374, 195), (427, 192), (487, 193), (543, 179), (577, 158), (629, 203), (689, 233), (746, 223), (814, 156), (831, 164), (896, 209), (960, 186), (1020, 150), (1066, 171), (1119, 153), (1174, 228), (1226, 210), (1248, 250), (1309, 158), (1367, 201), (1413, 165)]),
    (690.0, 300.0, 82, &[(15, 273), (96, 212), (161, 293), (239, 259), (290, 244), (347, 222), (423, 210), (501, 291), (561, 198), (616, 253), (669, 326), (764, 263), (828, 222), (871, 266), (960, 282), (992, 278), (1099, 295), (1165, 328), (1198, 235), (1279, 327), (1336, 322), (1423, 265)]),
    (800.0, 380.0, 42, &[(53, 411), (153, 298), (247, 280), (307, 411), (427, 300), (482, 352), (607, 364), (702, 371), (785, 350), (846, 320), (944, 337), (1056, 293), (1098, 372), (1201, 319), (1281, 389), (1381, 297)]),
    (900.0, 470.0, 17, &[(93, 412), (176, 493), (319, 382), (501, 473), (612, 358), (749, 432), (881, 383), (1008, 473), (1102, 444), (1269, 516), (1413, 472)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// the backdrop's pictures stay while Settings draws with them and go ten seconds after
    #[test]
    fn the_scene_is_let_go_after_settings_closed() {
        let t0 = std::time::Instant::now();
        let pic = || tiny_skia::Pixmap::new(8, 8).map(|p| ("k".to_string(), p));
        KEPT.with(|k| *k.borrow_mut() = pic());
        SOFT.with(|k| *k.borrow_mut() = pic());
        USED.with(|u| u.set(Some(t0)));
        assert!(!idle_at(t0 + std::time::Duration::from_secs(SCENE_KEPT_S - 1)));
        assert!(KEPT.with(|k| k.borrow().is_some()) && SOFT.with(|k| k.borrow().is_some()));
        assert!(idle_at(t0 + std::time::Duration::from_secs(SCENE_KEPT_S + 1)));
        assert!(KEPT.with(|k| k.borrow().is_none()) && SOFT.with(|k| k.borrow().is_none()));
        // (nothing kept: nothing to do, and no memory given back for nothing each second)
        assert!(!idle_at(t0 + std::time::Duration::from_secs(SCENE_KEPT_S * 4)));
    }

    /// Islands over the style's plain background is neither a drawing nor nothing: the window is
    /// drawn as any menu, so it is neither `scene` (the forest's sky, its blur, no glass) nor
    /// `loose` (no window at all). Another layout has no such choice
    #[test]
    fn plain_is_the_window_itself() {
        let of = |look: &str, back: &str| mine(&serde_json::json!({ "menus": { "settingsLook": look, "islandBack": back, "lookBack": back } }));
        let (f, n, p) = (of("islands", "forest"), of("islands", "none"), of("islands", "plain"));
        assert!(f.scene && !f.loose && !f.plain);
        assert!(n.loose && !n.scene && !n.plain);
        assert!(p.plain && !p.scene && !p.loose && p.sky == crate::sky::Mode::Still);
        let c = of("cards", "plain");
        assert!(!c.plain && !c.scene && !c.loose);
        // (and Settings offers it)
        let row = crate::prefs::CUSTOM.iter().find(|r| r.key == "menus.islandBack").unwrap();
        assert!(matches!(row.ctl, crate::prefs::Ctl::Choice(c) if c.iter().any(|(v, _)| matches!(v, crate::prefs::Lit::S("plain")))));
    }

    /// the cut where a page goes under its head, from the rows `under_rows` takes: the very picture
    /// it is from the whole window
    #[test]
    fn the_cut_reads_no_row_that_was_not_kept() {
        let (w, h, s) = (640usize, 520usize, 1.0f32);
        let hl = h as f32 / s;
        let mut seed = 7u32;
        let mut noise = |n: usize| -> Vec<u8> { (0..n).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 }).collect() };
        let (kept, shape, page) = (noise(w * h * 4), noise(w * h * 4), noise(w * h * 4));
        // (pieces across the cut at the top and the one at the bottom, tall and low, wide and narrow)
        let boxes = [[20.0, 60.0, 300.0, 200.0], [340.0, 90.0, 280.0, 30.0], [20.0, 300.0, 600.0, 260.0], [200.0, 100.0, 40.0, 500.0]];
        for loose in [false, true] {
            ME.with(|c| c.set(Mine { loose, ..NONE }));
            let draw = |under: Under| { let mut out = page.clone(); let mut pm = PixmapMut::from_bytes(&mut out, w as u32, h as u32).unwrap(); tuck(&mut pm, under, &shape, &boxes, hl, s); out };
            let whole = draw(Under::All(&kept));
            assert!(whole != page, "the cut drew nothing: the test tests nothing");
            let rows = under_rows(&kept, w, h, hl, s);
            assert!(rows.iter().map(|r| r.1.len()).sum::<usize>() < kept.len() / 2, "most of the window copied after all");
            assert!(draw(Under::Rows(&rows)) == whole, "loose {loose}");
        }
        ME.with(|c| c.set(NONE));
    }

    /// a window you see through (glass; Plain behind the pieces): the page stays on it to its
    /// very end, cut only at the window's corners. A solid one: as its alpha says, as ever
    #[test]
    fn the_page_stays_on_a_window_you_see_through() {
        let (w, h, s) = (400usize, 300usize, 1.0f32);
        let hl = h as f32;
        ME.with(|c| c.set(Mine { loose: false, ..NONE }));
        let page: Vec<u8> = vec![200; w * h * 4];
        let at = |d: &[u8], x: usize, y: usize| d[(y * w + x) * 4 + 3];
        // (glass: nothing of the window in its picture but a faint rim)
        let mut glass = vec![0u8; w * h * 4];
        { let mut pm = PixmapMut::from_bytes(&mut glass, w as u32, h as u32).unwrap(); Painter::pill_plain(&mut pm, 0.0, 0.0, w as f32, hl, WINDOW_R, Color::from_rgba8(255, 255, 255, 20)); }
        let mut out = page.clone();
        tuck(&mut PixmapMut::from_bytes(&mut out, w as u32, h as u32).unwrap(), Under::All(&glass), &glass, &[], hl, s);
        for (x, y) in [(200, 299), (200, 220), (30, 290), (370, 290), (5, 260), (394, 260)] { assert_eq!(at(&out, x, y), 200, "the page at {x},{y}"); }
        // (outside its corners: the window as kept, which is nothing there)
        for (x, y) in [(0, 299), (399, 299), (2, 297), (397, 297)] { assert_eq!(at(&out, x, y), at(&glass, x, y), "the corner at {x},{y}"); }
        // (a solid window: every pixel as before, the page times the window's alpha)
        let mut solid = vec![0u8; w * h * 4];
        { let mut pm = PixmapMut::from_bytes(&mut solid, w as u32, h as u32).unwrap(); Painter::pill_plain(&mut pm, 0.0, 0.0, w as f32, hl, WINDOW_R, Color::from_rgba8(30, 30, 30, 255)); }
        let mut out = page.clone();
        tuck(&mut PixmapMut::from_bytes(&mut out, w as u32, h as u32).unwrap(), Under::All(&solid), &solid, &[], hl, s);
        let from = (hl - 90.0) as usize * w * 4;
        for (i, (o, k)) in out[from..].chunks_exact(4).zip(solid[from..].chunks_exact(4)).enumerate() { assert_eq!(o[3], (200u16 * k[3] as u16 / 255) as u8, "pixel {i}"); }
        ME.with(|c| c.set(NONE));
    }

    fn row(ctl: Ctl, title: &'static str) -> &'static Row { crate::prefs::intern_row(Row { page: "General", key: "", def: crate::prefs::Lit::Null, icon: "", title, desc: "", ctl, show: crate::prefs::Show::Always }) }

    /// a page drawn: each row `high`, headings 42; where each piece came out
    fn drawn(isl: &mut Isl, rows: &[&'static Row], high: &[f32], w: f32) -> (Vec<(f32, f32, f32, f32)>, f32) {
        let mut l = Lay::new(isl, "t", rows, 0.0, w, 0.0, &Default::default(), |_, _| 0.0);
        let (mut y, mut out) = (0.0, Vec::new());
        for i in 0..rows.len() {
            if let Some(b) = l.open(isl, i, y, &mut Default::default()) { out.push(b); y = inside(b.0, b.1, b.2, b.3, rows[i]).2; }
            y += high[i];
        }
        let end = l.done(isl, y, &mut Default::default());
        (out, end)
    }

    #[test]
    fn a_page_opened_again_is_drawn_once() {
        let (a, n) = (row(Ctl::Info, "a"), |t| row(Ctl::Head, t));
        let rows = [n("One"), a, n("Two"), a, a, n("Three"), a];
        let settle = |isl: &mut Isl, high: &[f32]| { let mut k = 1; let mut l = drawn(isl, &rows, high, 1100.0); while isl.again && k < 9 { l = drawn(isl, &rows, high, 1100.0); k += 1; } (l, k) };
        let high = [42.0, 60.0, 42.0, 60.0, 60.0, 42.0, 60.0];
        let (l, k) = settle(&mut Isl::default(), &high);
        assert!(k > 1);
        assert_eq!(settle(&mut Isl::default(), &high), (l, 1), "known: right the first time");
        // (what's in it is taller now: as if it had never been open)
        let mut more = high; more[1] = 500.0;
        let (m, k) = settle(&mut Isl::default(), &more);
        assert!(k <= 4, "{k}");
        KNOWN.with(|k| k.borrow_mut().clear());
        assert_eq!(settle(&mut Isl::default(), &more).0, m);
    }
    #[test]
    fn the_forest_is_the_same_in_strips() {
        let p = Painter::new();
        for (w, h) in [(1160u32, 820u32), (2321, 1643)] {
            let (mut a, mut b) = (tiny_skia::Pixmap::new(w, h).unwrap(), tiny_skia::Pixmap::new(w, h).unwrap());
            let l = trees(&p);
            let t = std::time::Instant::now();
            forest_in(&l, &mut a.as_mut(), 1);
            let one = t.elapsed();
            let t = std::time::Instant::now();
            forest_in(&l, &mut b.as_mut(), 8);
            println!("forest {w}x{h}: {one:?} whole, {:?} in strips", t.elapsed());
            let off = a.data().iter().zip(b.data()).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
            let far = a.data().iter().zip(b.data()).filter(|(x, y)| x.abs_diff(**y) > 2).count();
            // (a tree's slanted edge falls a hair elsewhere: a few pixels in a hundred thousand, too little to see)
            assert!(far * 5_000 < a.data().len() && off <= 16, "{off} at most, {far} by more than 2");
        }
    }

    #[test]
    fn a_piece_for_each_group_in_the_shorter_column() {
        let (a, n) = (row(Ctl::Info, "a"), |t| row(Ctl::Head, t));
        let rows = [a, n("One"), a, n("Two"), a, a, n("Three"), a];
        assert_eq!(starts(&rows), vec![0, 1, 3, 6]);
        let high = [100.0, 42.0, 60.0, 42.0, 60.0, 60.0, 42.0, 60.0];
        let mut isl = Isl::default();
        drawn(&mut isl, &rows, &high, 1000.0);
        assert!(isl.again, "the first time: again, now the heights are known");
        let (l, end) = drawn(&mut isl, &rows, &high, 1000.0);
        assert!(!isl.again);
        // (none over another, all inside, each as tall as what's in it)
        for (i, p) in l.iter().enumerate() {
            assert!(p.0 >= 0.0 && p.0 + p.2 <= 1000.0 && p.3 > 40.0 && p.1 + p.3 <= end + 0.1, "{l:?}");
            for q in &l[i + 1..] { assert!(p.0 + p.2 <= q.0 || q.0 + q.2 <= p.0 || p.1 + p.3 <= q.1 || q.1 + q.3 <= p.1, "{l:?}"); }
        }
        assert!(l.iter().any(|p| p.0 == 0.0) && l.iter().any(|p| p.0 > 500.0), "both columns: {l:?}");
        // (something opens in one: it grows, and every piece stays in its own column)
        let mut more = high; more[2] = 400.0;
        drawn(&mut isl, &rows, &more, 1000.0);
        let (m, _) = drawn(&mut isl, &rows, &more, 1000.0);
        assert!(!isl.again && l.iter().zip(&m).all(|(a, b)| a.0 == b.0));
        // (a window too narrow for two: one under the other)
        let mut one = Isl::default();
        for _ in 0..3 { drawn(&mut one, &rows, &high, 600.0); }
        assert!(drawn(&mut one, &rows, &high, 600.0).0.iter().all(|p| p.0 == 0.0 && p.2 == 600.0));
    }

    #[test]
    fn every_page_part_is_in_a_named_group() {
        let cats = crate::prefs_data::CATS;
        assert_eq!(group(cats, cats.len() - 1) + 1, GROUPS.len());
        let en: serde_json::Value = serde_json::from_str(include_str!("../../../shell/i18n/en.json")).unwrap();
        for g in GROUPS { assert!(en[g].is_string(), "{g}"); }
    }
}
