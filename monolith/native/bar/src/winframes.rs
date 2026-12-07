//! Window frames (Settings → Windows → Frame theme): an ornament drawn round each window, under
//! it, on a layer of its own over the wallpaper (one for each screen). Gothic: two metal rails, a
//! thorny vine between them, thorns along the outside and spiky flourishes at the corners and the
//! middle of each side. Royal: gold rails with beads between them, scrolls at the corners and a
//! shell at each side's middle. Neon: glowing lines in your accent colour, brackets at the corners.
//!
//! The windows are the compositor's (niri::State, which Hyprland's and mango's state are read into);
//! a window's frame is drawn once for its size and kept (four strips, its middle is under the
//! window anyway), only put where the window is when it moves. What sticks out between windows is
//! under the next window: the frames are under every window.

use std::collections::HashMap;

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapMut, Stroke, Transform};

/// how far a frame reaches out from its window (logical px)
pub const M: f32 = 54.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Theme { Gothic, Royal, Neon }

impl Theme {
    pub fn now() -> Option<Theme> {
        match crate::settings::get("windows.frameTheme").as_str()? { "gothic" => Some(Theme::Gothic), "royal" => Some(Theme::Royal), "neon" => Some(Theme::Neon), _ => None }
    }
}

/// the gaps a theme wants, between windows and round them (logical px): its rails clear of the next window
pub fn room(t: Theme) -> (i64, i64) { match t { Theme::Gothic => (26, 44), Theme::Royal => (24, 40), Theme::Neon => (18, 30) } }

/// the shell's own things framed too, besides its Settings and AppImages windows (set apart)
pub fn shell_on(what: &str) -> bool { crate::settings::get(&format!("windows.frame{what}")).as_bool() == Some(true) }

/// only the focused window framed (Settings → Windows → Framed windows)
pub fn focused_only() -> bool { crate::settings::get("windows.frameWhich").as_str() == Some("focused") }

/// a window's frame: strips (x, y in px from the frame's top-left, the picture)
pub type Strips = Vec<(i32, i32, Pixmap)>;

/// frames drawn on their own threads, waiting to be taken: window, what for, the frame
type Done = std::sync::Arc<std::sync::Mutex<Vec<(u64, String, Strips)>>>;

/// the frames drawn so far, by window: what they were drawn for, and them. A frame not drawn yet
/// is drawn on a thread of its own (a big window's gothic frame takes tens of ms: on the shell's
/// own thread the bar and everything else stood still that long)
#[derive(Default)]
pub struct Art { kept: HashMap<u64, (String, std::rc::Rc<Strips>)>, done: Done, asked: HashMap<u64, String> }

impl Art {
    /// the frame for window `id`, `w` × `h` logical px, at scale `s`; not drawn yet: asked for,
    /// and None for now (the one it had: peek, stretched to fit)
    #[allow(clippy::too_many_arguments)]
    pub fn get(&mut self, id: u64, theme: Theme, w: f32, h: f32, s: f32, focused: bool, accent: Color) -> Option<std::rc::Rc<Strips>> {
        self.take_done();
        let key = format!("{theme:?}|{w}|{h}|{s}|{focused}|{:?}", accent);
        if let Some((k, st)) = self.kept.get(&id) { if *k == key { return Some(st.clone()); } }
        if self.asked.get(&id) != Some(&key) {
            self.asked.insert(id, key.clone());
            let done = self.done.clone();
            std::thread::spawn(move || {
                let st = strips(theme, w, h, s, focused, accent);
                if let Ok(mut d) = done.lock() { d.push((id, key, st)); }
            });
        }
        None
    }
    /// frames still being drawn
    pub fn waiting(&mut self) -> bool { self.take_done(); !self.asked.is_empty() }
    fn take_done(&mut self) {
        let got: Vec<(u64, String, Strips)> = self.done.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
        for (id, key, st) in got {
            // (only the one last asked for: an older size drawn late is let go)
            if self.asked.get(&id) == Some(&key) { self.asked.remove(&id); self.kept.insert(id, (key, std::rc::Rc::new(st))); }
        }
    }
    /// the frame drawn last for window `id`, whatever its size
    pub fn peek(&self, id: u64) -> Option<std::rc::Rc<Strips>> { self.kept.get(&id).map(|k| k.1.clone()) }
    /// frames for windows no longer shown: let go
    pub fn keep_only(&mut self, ids: &[u64]) { self.kept.retain(|id, _| ids.contains(id)); self.asked.retain(|id, _| ids.contains(id)); }
}

/// the frame in four strips, each drawn by itself (its middle never: the window covers it)
pub fn strips(theme: Theme, w: f32, h: f32, s: f32, focused: bool, accent: Color) -> Strips {
    let (fw, fh) = (((w + 2.0 * M) * s).ceil() as i32, ((h + 2.0 * M) * s).ceil() as i32);
    // (each strip reaches a little way under the window, past the inner rail)
    let t = (((M + 10.0) * s).ceil() as i32).min(fh / 2).min(fw / 2).max(1);
    let parts = [(0, 0, fw, t), (0, fh - t, fw, t), (0, t, t, fh - 2 * t), (fw - t, t, t, fh - 2 * t)];
    let mut out = Vec::new();
    for (x, y, pw, ph) in parts {
        if pw <= 0 || ph <= 0 { continue; }
        let Some(mut pm) = Pixmap::new(pw as u32, ph as u32) else { continue };
        let tf = Transform::from_translate(-x as f32, -y as f32).pre_scale(s, s);
        paint(&mut pm.as_mut(), tf, theme, w, h, focused, accent);
        // (nothing drawn there: not kept)
        if pm.data().chunks_exact(4).any(|p| p[3] != 0) { out.push((x, y, pm)); }
    }
    out
}

/// nothing of the strips inside the box (x, y, w, h in px from the frame's top-left): a frame
/// round one of the shell's own things, which it would otherwise reach over
pub fn clear_box(st: &mut Strips, x: f32, y: f32, w: f32, h: f32) {
    let (bx0, by0, bx1, by1) = (x.round() as i32, y.round() as i32, (x + w).round() as i32, (y + h).round() as i32);
    for (sx, sy, p) in st.iter_mut() {
        let (pw, ph) = (p.width() as i32, p.height() as i32);
        let (x0, x1) = ((bx0 - *sx).max(0), (bx1 - *sx).min(pw));
        let (y0, y1) = ((by0 - *sy).max(0), (by1 - *sy).min(ph));
        if x0 >= x1 || y0 >= y1 { continue; }
        let data = p.data_mut();
        for row in y0..y1 { data[((row * pw + x0) * 4) as usize..((row * pw + x1) * 4) as usize].fill(0); }
    }
}

/// the frame of a window `w` × `h` (logical px; the window's top-left at (M, M)) through `tf`
pub fn paint(pm: &mut PixmapMut, tf: Transform, theme: Theme, w: f32, h: f32, focused: bool, accent: Color) {
    match theme {
        Theme::Gothic => gothic(pm, tf, w, h, focused),
        Theme::Royal => royal(pm, tf, w, h, focused),
        Theme::Neon => neon(pm, tf, w, h, focused, accent),
    }
}

// ── metal ──

/// a metal's colours: shadow, dark, light, shine
struct Metal { shade: Color, lo: Color, mid: Color, hi: Color }

fn silver(focused: bool) -> Metal {
    use crate::draw::c;
    if focused { Metal { shade: c(4, 4, 6, 235), lo: c(70, 72, 80, 255), mid: c(176, 178, 186, 255), hi: c(246, 246, 250, 255) } }
    else { Metal { shade: c(4, 4, 6, 220), lo: c(42, 42, 48, 255), mid: c(108, 108, 116, 255), hi: c(162, 162, 170, 255) } }
}

fn gold(focused: bool) -> Metal {
    use crate::draw::c;
    if focused { Metal { shade: c(20, 10, 2, 230), lo: c(112, 72, 20, 255), mid: c(206, 156, 64, 255), hi: c(255, 238, 176, 255) } }
    else { Metal { shade: c(14, 8, 2, 215), lo: c(70, 46, 16, 255), mid: c(138, 104, 46, 255), hi: c(186, 160, 106, 255) } }
}

/// the metal's shine: bands across it, as light catching a cast frame
fn sheen(m: &Metal, tf: Transform) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Default::default() };
    p.shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, 0.0), tiny_skia::Point::from_xy(26.0, 38.0), vec![
        tiny_skia::GradientStop::new(0.0, m.lo), tiny_skia::GradientStop::new(0.35, m.mid), tiny_skia::GradientStop::new(0.55, m.hi),
        tiny_skia::GradientStop::new(0.75, m.mid), tiny_skia::GradientStop::new(1.0, m.lo)], tiny_skia::SpreadMode::Reflect, tf)
        .unwrap_or(tiny_skia::Shader::SolidColor(m.mid));
    p
}

fn solid(c: Color) -> Paint<'static> { let mut p = Paint { anti_alias: true, ..Default::default() }; p.set_color(c); p }

fn stroke(width: f32) -> Stroke { Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() } }

/// a line of metal: its dark edge, the metal, a thin shine along its top
fn metal_line(pm: &mut PixmapMut, path: &Path, width: f32, m: &Metal, tf: Transform) {
    pm.stroke_path(path, &solid(m.shade), &stroke(width + 2.2), tf, None);
    pm.stroke_path(path, &sheen(m, tf), &stroke(width), tf, None);
    let mut hi = m.hi; hi.set_alpha(0.55);
    pm.stroke_path(path, &solid(hi), &stroke((width * 0.3).max(0.6)), tf.pre_translate(-0.35, -0.45), None);
}

/// a shape of metal: dark edge, the metal, a fine shine on its edge
fn metal_shape(pm: &mut PixmapMut, path: &Path, m: &Metal, tf: Transform) {
    pm.stroke_path(path, &solid(m.shade), &stroke(1.8), tf, None);
    pm.fill_path(path, &sheen(m, tf), FillRule::Winding, tf, None);
    let mut hi = m.hi; hi.set_alpha(0.4);
    pm.stroke_path(path, &solid(hi), &stroke(0.6), tf, None);
}

// ── shapes ──

type P = (f32, f32);
fn add(a: P, b: P) -> P { (a.0 + b.0, a.1 + b.1) }
fn mul(a: P, k: f32) -> P { (a.0 * k, a.1 * k) }

/// a thorn: from a base (its middle `b`, `hw` either side) out along `d` (a unit) for `len`, its
/// tip bent sideways by `bend` of its length
fn thorn(b: P, d: P, len: f32, hw: f32, bend: f32) -> Option<Path> {
    let n = (-d.1, d.0);
    let tip = add(add(b, mul(d, len)), mul(n, bend * len));
    let mut pb = PathBuilder::new();
    let l = add(b, mul(n, -hw));
    let r = add(b, mul(n, hw));
    pb.move_to(l.0, l.1);
    let c1 = add(add(b, mul(d, len * 0.5)), mul(n, -hw * 0.25 + bend * len * 0.35));
    pb.quad_to(c1.0, c1.1, tip.0, tip.1);
    let c2 = add(add(b, mul(d, len * 0.42)), mul(n, hw * 0.45 + bend * len * 0.15));
    pb.quad_to(c2.0, c2.1, r.0, r.1);
    pb.close();
    pb.finish()
}

/// a curl: a spiral round `c` from radius `r0` at angle `a0` (degrees) turning `turn` degrees to radius `r1`
fn curl(c: P, r0: f32, r1: f32, a0: f32, turn: f32) -> Option<Path> {
    let n = ((turn.abs() / 8.0).ceil() as usize).max(4);
    let mut pb = PathBuilder::new();
    for i in 0..=n {
        let k = i as f32 / n as f32;
        let a = (a0 + turn * k).to_radians();
        let r = r0 + (r1 - r0) * k;
        let p = (c.0 + r * a.cos(), c.1 + r * a.sin());
        if i == 0 { pb.move_to(p.0, p.1); } else { pb.line_to(p.0, p.1); }
    }
    pb.finish()
}

/// the point on a spiral (as `curl`) at `k` of its way, and its direction there
fn curl_at(c: P, r0: f32, r1: f32, a0: f32, turn: f32, k: f32) -> (P, P) {
    let a = (a0 + turn * k).to_radians();
    let r = r0 + (r1 - r0) * k;
    let p = (c.0 + r * a.cos(), c.1 + r * a.sin());
    // (outwards from the middle)
    (p, (a.cos(), a.sin()))
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> { tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect) }

/// a number 0..1 for `i`, the same each time
fn dice(i: u32) -> f32 {
    let mut v = i.wrapping_mul(0x9E37_79B1) ^ 0x5bd1_e995;
    v ^= v >> 15; v = v.wrapping_mul(0x2C1B_3C6D); v ^= v >> 12;
    (v & 0xFFFF) as f32 / 65535.0
}

/// a side of the frame: from `a` to `b` (logical px, along the window's edge), its outward
/// direction `out` (a unit), how long
struct Side { a: P, d: P, out: P, len: f32 }

fn sides(w: f32, h: f32) -> [Side; 4] {
    let (x0, y0, x1, y1) = (M, M, M + w, M + h);
    [
        Side { a: (x0, y0), d: (1.0, 0.0), out: (0.0, -1.0), len: w },
        Side { a: (x1, y0), d: (0.0, 1.0), out: (1.0, 0.0), len: h },
        Side { a: (x1, y1), d: (-1.0, 0.0), out: (0.0, 1.0), len: w },
        Side { a: (x0, y1), d: (0.0, -1.0), out: (-1.0, 0.0), len: h },
    ]
}

/// a point `along` a side and `off` out from the window's edge
fn on(sd: &Side, along: f32, off: f32) -> P { add(add(sd.a, mul(sd.d, along)), mul(sd.out, off)) }

/// the transform that draws an ornament made for the top-left corner (x right, y down, the
/// corner of the outer rail at 0,0, outwards up and left) at corner `k` (clockwise from top-left)
fn corner_tf(tf: Transform, w: f32, h: f32, k: usize, rail: f32) -> Transform {
    let (x0, y0, x1, y1) = (M - rail, M - rail, M + w + rail, M + h + rail);
    match k { 0 => tf.pre_translate(x0, y0), 1 => tf.pre_translate(x1, y0).pre_scale(-1.0, 1.0), 2 => tf.pre_translate(x1, y1).pre_scale(-1.0, -1.0), _ => tf.pre_translate(x0, y1).pre_scale(1.0, -1.0) }
}

/// the transform that draws an ornament made for the middle of the top side (outwards up, its
/// middle at 0,0 on the outer rail) at the middle of side `k`
fn middle_tf(tf: Transform, w: f32, h: f32, k: usize, rail: f32) -> Transform {
    let (cx, cy) = (M + w / 2.0, M + h / 2.0);
    match k {
        0 => tf.pre_translate(cx, M - rail),
        1 => tf.pre_translate(M + w + rail, cy).pre_rotate(90.0),
        2 => tf.pre_translate(cx, M + h + rail).pre_rotate(180.0),
        _ => tf.pre_translate(M - rail, cy).pre_rotate(270.0),
    }
}

// ── Gothic ──

fn gothic(pm: &mut PixmapMut, tf: Transform, w: f32, h: f32, focused: bool) {
    let m = silver(focused);
    let (inner, outer) = (5.5, 20.0);
    // two vines between the rails, twisting round each other: a wave each, half a turn apart,
    // a thorn at each bend
    for (si, sd) in sides(w, h).iter().enumerate() {
        let period = 26.0;
        let n = ((sd.len + 2.0 * inner) / period).round().max(1.0) as usize;
        let step = (sd.len + 2.0 * inner) / n as f32;
        let mid = (inner + outer) / 2.0;
        let amp = 4.4;
        for (vine, phase) in [(0usize, 1.0f32), (1, -1.0)] {
            let mut pb = PathBuilder::new();
            let start = on(sd, -inner, mid);
            pb.move_to(start.0, start.1);
            for i in 0..n {
                let a = -inner + i as f32 * step;
                let sgn = if i % 2 == 0 { phase } else { -phase };
                let c1 = on(sd, a + step * 0.33, mid + amp * sgn * 1.4);
                let c2 = on(sd, a + step * 0.66, mid + amp * sgn * 1.4);
                let e = on(sd, a + step, mid);
                pb.cubic_to(c1.0, c1.1, c2.0, c2.1, e.0, e.1);
            }
            if let Some(p) = pb.finish() { metal_line(pm, &p, if vine == 0 { 2.2 } else { 1.5 }, &m, tf); }
            for i in 0..n {
                let a = -inner + (i as f32 + 0.5) * step;
                let sgn = if i % 2 == 0 { phase } else { -phase };
                let b = on(sd, a, mid + amp * sgn * 1.05);
                let dir = mul(sd.out, sgn);
                let r = dice(i as u32 * 7 + si as u32 * 31 + vine as u32 * 977);
                let bend = if r > 0.5 { 0.32 } else { -0.3 };
                if let Some(p) = thorn(b, dir, 5.0 + 3.0 * r, 1.6, bend) { metal_shape(pm, &p, &m, tf); }
            }
        }
        // thorns along the outside of the outer rail, away from the corners and the middle
        let k = (sd.len / 20.0).floor() as usize;
        for i in 1..k {
            let a = i as f32 * sd.len / k as f32;
            if a < 56.0 || a > sd.len - 56.0 || (a - sd.len / 2.0).abs() < 60.0 { continue; }
            let r = dice(i as u32 * 13 + si as u32 * 101);
            if r < 0.22 { continue; }
            let len = 6.0 + 10.0 * r * r;
            let b = on(sd, a + (r - 0.5) * 8.0, outer + 1.5);
            let lean = if dice(i as u32 * 3 + si as u32) > 0.5 { 0.3 } else { -0.3 };
            if let Some(p) = thorn(b, sd.out, len, 2.1, lean) { metal_shape(pm, &p, &m, tf); }
        }
        // and a few short ones in at the inner rail
        for i in 1..k {
            if i % 3 != 1 { continue; }
            let a = (i as f32 + 0.5) * sd.len / k as f32;
            if a < 40.0 || a > sd.len - 40.0 { continue; }
            if let Some(p) = thorn(on(sd, a, inner + 1.0), sd.out, 4.0, 1.4, 0.25) { metal_shape(pm, &p, &m, tf); }
        }
    }
    // the rails: a heavy outer one, a lighter inner one, a fine line outside both
    if let Some(p) = rect_path(M - outer, M - outer, w + 2.0 * outer, h + 2.0 * outer) { metal_line(pm, &p, 4.4, &m, tf); }
    if let Some(p) = rect_path(M - inner, M - inner, w + 2.0 * inner, h + 2.0 * inner) { metal_line(pm, &p, 3.0, &m, tf); }
    // the flourishes: each corner, then the middle of each side long enough for one
    for k in 0..4 { gothic_corner(pm, corner_tf(tf, w, h, k, outer).pre_scale(1.25, 1.25), &m); }
    for k in 0..4 {
        let len = if k % 2 == 0 { w } else { h };
        if len >= 240.0 { gothic_crest(pm, middle_tf(tf, w, h, k, outer).pre_scale(1.2, 1.2), &m); }
    }
}

/// a gothic corner (top-left; outwards is up and left): a boss, long thorns out of the corner,
/// a curl along each side with thorns on its back
fn gothic_corner(pm: &mut PixmapMut, tf: Transform, m: &Metal) {
    // the curls, along the top and (mirrored about the diagonal) down the left
    for flip in [false, true] {
        let t = if flip { tf.pre_concat(Transform::from_row(0.0, 1.0, 1.0, 0.0, 0.0, 0.0)) } else { tf };
        // a scroll rising off the rail and curling back over it
        let mut pb = PathBuilder::new();
        pb.move_to(4.0, -2.0);
        pb.cubic_to(18.0, -4.0, 30.0, -16.0, 46.0, -14.0);
        if let Some(p) = pb.finish() { metal_line(pm, &p, 2.4, m, t); }
        if let Some(p) = curl((50.0, -8.0), 6.5, 1.5, 215.0, 380.0) { metal_line(pm, &p, 2.0, m, t); }
        // thorns on its back, pointing out
        for (i, x) in [12.0f32, 24.0, 36.0].iter().enumerate() {
            let y = -3.0 - (x / 46.0) * 11.0 - 1.0;
            if let Some(p) = thorn((*x, y), (0.15, -1.0), 6.0 + 2.0 * i as f32, 1.6, if i % 2 == 0 { 0.3 } else { -0.2 }) { metal_shape(pm, &p, m, t); }
        }
        // a second, smaller curl inside the first's sweep
        if let Some(p) = curl((30.0, -6.0), 4.0, 1.0, 160.0, 300.0) { metal_line(pm, &p, 1.4, m, t); }
    }
    // the long thorns out of the corner
    let d = std::f32::consts::FRAC_1_SQRT_2;
    if let Some(p) = thorn((0.0, 0.0), (-d, -d), 30.0, 3.6, 0.06) { metal_shape(pm, &p, m, tf); }
    for (dx, dy, len, bend) in [(-0.96f32, -0.28f32, 18.0f32, -0.2f32), (-0.28, -0.96, 18.0, 0.2), (-0.8, -0.6, 11.0, 0.25), (-0.6, -0.8, 11.0, -0.25)] {
        if let Some(p) = thorn((dx * 3.0, dy * 3.0), (dx, dy), len, 2.2, bend) { metal_shape(pm, &p, m, tf); }
    }
    // the boss: a ring with a diamond in it
    if let Some(p) = PathBuilder::from_circle(0.0, 0.0, 6.2) { metal_shape(pm, &p, m, tf); }
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, -4.2); pb.line_to(3.0, 0.0); pb.line_to(0.0, 4.2); pb.line_to(-3.0, 0.0); pb.close();
    if let Some(p) = pb.finish() { pm.fill_path(&p, &solid(m.shade), FillRule::Winding, tf, None); }
}

/// a gothic crest (the middle of the top side; outwards is up): a tall spike between two curls,
/// thorns fanning out
fn gothic_crest(pm: &mut PixmapMut, tf: Transform, m: &Metal) {
    for side in [-1.0f32, 1.0] {
        let t = tf.pre_scale(side, 1.0);
        let mut pb = PathBuilder::new();
        pb.move_to(3.0, -1.0);
        pb.cubic_to(10.0, -10.0, 24.0, -12.0, 34.0, -6.0);
        if let Some(p) = pb.finish() { metal_line(pm, &p, 2.2, m, t); }
        if let Some(p) = curl((37.0, -1.0), 5.5, 1.2, 250.0, 330.0) { metal_line(pm, &p, 1.8, m, t); }
        if let Some(p) = thorn((14.0, -8.0), (0.35, -0.94), 9.0, 1.7, 0.25) { metal_shape(pm, &p, m, t); }
        if let Some(p) = thorn((26.0, -10.0), (0.6, -0.8), 7.0, 1.5, -0.2) { metal_shape(pm, &p, m, t); }
        if let Some(p) = thorn((5.0, -4.0), (0.5, -0.87), 14.0, 2.0, -0.1) { metal_shape(pm, &p, m, t); }
        let (q, dir) = curl_at((37.0, -1.0), 5.5, 1.2, 250.0, 330.0, 0.0);
        if let Some(p) = thorn(q, dir, 5.0, 1.2, 0.3) { metal_shape(pm, &p, m, t); }
    }
    if let Some(p) = thorn((0.0, -2.0), (0.0, -1.0), 26.0, 3.4, 0.0) { metal_shape(pm, &p, m, tf); }
    if let Some(p) = PathBuilder::from_circle(0.0, -1.0, 4.6) { metal_shape(pm, &p, m, tf); }
}

// ── Royal ──

fn royal(pm: &mut PixmapMut, tf: Transform, w: f32, h: f32, focused: bool) {
    let m = gold(focused);
    let (inner, outer) = (5.0, 16.0);
    // beads between the rails
    for sd in sides(w, h).iter() {
        let n = ((sd.len + 2.0 * inner) / 11.0).floor().max(1.0) as usize;
        let step = (sd.len + 2.0 * inner) / n as f32;
        for i in 0..n {
            let p = on(sd, -inner + (i as f32 + 0.5) * step, (inner + outer) / 2.0);
            if let Some(c) = PathBuilder::from_circle(p.0, p.1, 2.3) { metal_shape(pm, &c, &m, tf); }
        }
    }
    if let Some(p) = rect_path(M - outer, M - outer, w + 2.0 * outer, h + 2.0 * outer) { metal_line(pm, &p, 3.2, &m, tf); }
    if let Some(p) = rect_path(M - outer - 5.0, M - outer - 5.0, w + 2.0 * (outer + 5.0), h + 2.0 * (outer + 5.0)) { metal_line(pm, &p, 1.2, &m, tf); }
    if let Some(p) = rect_path(M - inner, M - inner, w + 2.0 * inner, h + 2.0 * inner) { metal_line(pm, &p, 2.0, &m, tf); }
    for k in 0..4 { royal_corner(pm, corner_tf(tf, w, h, k, outer), &m); }
    for k in 0..4 {
        let len = if k % 2 == 0 { w } else { h };
        if len >= 200.0 { royal_shell(pm, middle_tf(tf, w, h, k, outer), &m); }
    }
}

/// a royal corner: two C-scrolls back to back along each side, a leaf out of the corner, a jewel
fn royal_corner(pm: &mut PixmapMut, tf: Transform, m: &Metal) {
    for flip in [false, true] {
        let t = if flip { tf.pre_concat(Transform::from_row(0.0, 1.0, 1.0, 0.0, 0.0, 0.0)) } else { tf };
        let mut pb = PathBuilder::new();
        pb.move_to(6.0, -4.0);
        pb.cubic_to(16.0, -18.0, 34.0, -18.0, 40.0, -9.0);
        if let Some(p) = pb.finish() { metal_line(pm, &p, 2.6, m, t); }
        if let Some(p) = curl((36.0, -6.0), 5.0, 1.0, 330.0, 340.0) { metal_line(pm, &p, 2.0, m, t); }
        if let Some(p) = curl((10.0, -10.0), 4.5, 1.0, 120.0, -320.0) { metal_line(pm, &p, 1.8, m, t); }
        if let Some(c) = PathBuilder::from_circle(24.0, -17.0, 1.8) { metal_shape(pm, &c, m, t); }
    }
    // the leaf: a long drop out of the corner, a vein down it
    let mut pb = PathBuilder::new();
    pb.move_to(-2.0, -2.0);
    pb.cubic_to(-4.0, -14.0, -14.0, -22.0, -24.0, -24.0);
    pb.cubic_to(-22.0, -14.0, -14.0, -4.0, -2.0, -2.0);
    pb.close();
    if let Some(p) = pb.finish() { metal_shape(pm, &p, m, tf); }
    if let Some(c) = PathBuilder::from_circle(0.0, 0.0, 5.5) { metal_shape(pm, &c, m, tf); }
    if let Some(c) = PathBuilder::from_circle(0.0, 0.0, 2.6) { pm.fill_path(&c, &solid(crate::draw::c(150, 20, 40, 255)), FillRule::Winding, tf, None); }
}

/// a royal shell: a fan of lobes rising off the rail, a scroll each side
fn royal_shell(pm: &mut PixmapMut, tf: Transform, m: &Metal) {
    for i in 0..5 {
        let a = (-150.0 + i as f32 * 30.0f32).to_radians();
        let tip = (a.cos() * 18.0, a.sin() * 18.0 - 1.0);
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, -1.0);
        let n = (-a.sin(), a.cos());
        pb.quad_to(tip.0 * 0.6 + n.0 * 5.0, tip.1 * 0.6 + n.1 * 5.0, tip.0, tip.1);
        pb.quad_to(tip.0 * 0.6 - n.0 * 5.0, tip.1 * 0.6 - n.1 * 5.0, 0.0, -1.0);
        pb.close();
        if let Some(p) = pb.finish() { metal_shape(pm, &p, m, tf); }
    }
    for side in [-1.0f32, 1.0] {
        let t = tf.pre_scale(side, 1.0);
        if let Some(p) = curl((26.0, -5.0), 5.0, 1.0, 180.0, 330.0) { metal_line(pm, &p, 2.0, m, t); }
        let mut pb = PathBuilder::new();
        pb.move_to(14.0, -2.0);
        pb.quad_to(18.0, -10.0, 26.0, -10.0);
        if let Some(p) = pb.finish() { metal_line(pm, &p, 2.0, m, t); }
    }
    if let Some(c) = PathBuilder::from_circle(0.0, -1.0, 3.6) { metal_shape(pm, &c, m, tf); }
}

// ── Neon ──

fn neon(pm: &mut PixmapMut, tf: Transform, w: f32, h: f32, focused: bool, accent: Color) {
    let a = if focused { 1.0 } else { 0.45 };
    let col = |k: f32| { let mut c = accent; c.set_alpha((k * a).clamp(0.0, 1.0)); c };
    // a glow: the same line wider and fainter, then its bright core
    let glow = |pm: &mut PixmapMut, p: &Path, core: f32| {
        for (wd, k) in [(core + 14.0, 0.05), (core + 8.0, 0.09), (core + 4.0, 0.18), (core + 1.5, 0.45)] { pm.stroke_path(p, &solid(col(k)), &stroke(wd), tf, None); }
        let mut white = Color::WHITE; white.set_alpha(0.85 * a);
        pm.stroke_path(p, &solid(col(1.0)), &stroke(core), tf, None);
        pm.stroke_path(p, &solid(white), &stroke(core * 0.4), tf, None);
    };
    if let Some(p) = rect_path(M - 6.0, M - 6.0, w + 12.0, h + 12.0) { glow(pm, &p, 1.4); }
    // the corner brackets, a little out from the line
    let g = 14.0;
    let l = (w.min(h) * 0.25).clamp(24.0, 64.0);
    for (cx, cy, dx, dy) in [(M - g, M - g, 1.0f32, 1.0f32), (M + w + g, M - g, -1.0, 1.0), (M + w + g, M + h + g, -1.0, -1.0), (M - g, M + h + g, 1.0, -1.0)] {
        let mut pb = PathBuilder::new();
        pb.move_to(cx + dx * l, cy); pb.line_to(cx + dx * 6.0, cy); pb.line_to(cx, cy + dy * 6.0); pb.line_to(cx, cy + dy * l);
        if let Some(p) = pb.finish() { glow(pm, &p, 3.0); }
    }
    // ticks along each side, every 48 px between the brackets
    for sd in sides(w, h).iter() {
        let n = (sd.len / 48.0).floor() as usize;
        for i in 1..n {
            let at = i as f32 * sd.len / n as f32;
            if at < l + 10.0 || at > sd.len - l - 10.0 { continue; }
            let (p0, p1) = (on(sd, at, 9.0), on(sd, at, if i % 4 == 0 { 17.0 } else { 13.0 }));
            let mut pb = PathBuilder::new();
            pb.move_to(p0.0, p0.1); pb.line_to(p1.0, p1.1);
            if let Some(p) = pb.finish() { pm.stroke_path(&p, &solid(col(0.7)), &stroke(1.2), tf, None); }
        }
    }
}

/// a strip onto a buffer (`cw` × `ch` px, premultiplied, the strip's top-left at `x`, `y`): over
/// what's there. Transparent pixels skipped, solid ones copied (most of a strip is either);
/// tiny-skia's own drawing of a picture took 5 ms for two big windows' frames, this well under one
pub fn put(canvas: &mut [u8], cw: i32, ch: i32, x: i32, y: i32, p: &Pixmap) {
    let (pw, ph) = (p.width() as i32, p.height() as i32);
    let (x0, x1) = (x.max(0), (x + pw).min(cw));
    if x0 >= x1 { return; }
    let src = p.data();
    for row in y.max(0)..(y + ph).min(ch) {
        let s0 = ((row - y) * pw + (x0 - x)) as usize * 4;
        let d0 = (row * cw + x0) as usize * 4;
        let n = (x1 - x0) as usize * 4;
        for (d, s) in canvas[d0..d0 + n].chunks_exact_mut(4).zip(src[s0..s0 + n].chunks_exact(4)) {
            match s[3] {
                0 => {}
                255 => d.copy_from_slice(s),
                a => { let k = 255 - a as u32; for c in 0..4 { d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255) as u8; } }
            }
        }
    }
}

/// how far into its way in (`t_in`, 0..1) or out (`t_out`) a frame is: its opacity, and its size
/// (1: its own; a little smaller on its way in, it grows into place)
pub fn anim(t_in: f32, t_out: f32) -> (f32, f32) {
    // (its size eases out, no sudden stop; its opacity starts and ends gently, no pop)
    let out = |t: f32| { let t = t.clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(4) };
    let soft = |t: f32| { let t = t.clamp(0.0, 1.0); t * t * t * (t * (t * 6.0 - 15.0) + 10.0) };
    let a = soft((t_in * 1.25).min(1.0)) * (1.0 - soft(t_out));
    (a, (0.92 + 0.08 * out(t_in)) * (1.0 - 0.06 * out(t_out)))
}

/// how long a frame's way in and out take (ms), at the animations' speed; None: no animations
pub fn anim_ms() -> Option<(f32, f32)> {
    let sp = crate::draw::anim_speed();
    (sp > 0.0).then(|| (380.0 / sp, 260.0 / sp))
}

/// a strip as `put` does, at opacity `a`, its place drawn in towards (`cx`, `cy`) (px) as the
/// frame's size `k` says: each side slides into place as it fades in. (The frame scaled whole,
/// resampled, took 12 to 15 ms a step for two big windows; this is the plain copy's cost)
#[allow(clippy::too_many_arguments)]
pub fn put_anim(pm: &mut PixmapMut, cw: i32, ch: i32, x: i32, y: i32, p: &Pixmap, a: f32, k: f32, cx: f32, cy: f32) {
    if a <= 0.002 { return; }
    // (the strip's middle, moved as the frame's size says)
    let (mx, my) = (x as f32 + p.width() as f32 / 2.0, y as f32 + p.height() as f32 / 2.0);
    let (dx, dy) = (((cx + (mx - cx) * k) - mx).round() as i32, ((cy + (my - cy) * k) - my).round() as i32);
    // (a side moves only across itself: the top and bottom up and down, the sides in and out)
    let (dx, dy) = if p.width() >= p.height() { (0, dy) } else { (dx, 0) };
    if a >= 0.999 { put(pm.data_mut(), cw, ch, x + dx, y + dy, p); return; }
    let canvas = pm.data_mut();
    let (x, y) = (x + dx, y + dy);
    let (pw, ph) = (p.width() as i32, p.height() as i32);
    let (x0, x1) = (x.max(0), (x + pw).min(cw));
    if x0 >= x1 { return; }
    let k = (a * 256.0) as u32;
    let src = p.data();
    for row in y.max(0)..(y + ph).min(ch) {
        let s0 = ((row - y) * pw + (x0 - x)) as usize * 4;
        let d0 = (row * cw + x0) as usize * 4;
        let n = (x1 - x0) as usize * 4;
        for (d, s) in canvas[d0..d0 + n].chunks_exact_mut(4).zip(src[s0..s0 + n].chunks_exact(4)) {
            if s[3] == 0 { continue; }
            let sa = s[3] as u32 * k >> 8;
            let keep = 255 - sa;
            for c in 0..4 { d[c] = ((s[c] as u32 * k >> 8) + (d[c] as u32 * keep + 127) / 255).min(255) as u8; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// each theme round a window, focused and not, a big and a small one (FRAMES_OUT: a PNG)
    #[test]
    #[ignore]
    fn frames_sheet() {
        let Ok(out) = std::env::var("FRAMES_OUT") else { return };
        let (cw, ch) = (1500u32, 760u32);
        let _ = (cw, ch);
        let mut sheet = Pixmap::new(cw, ch).unwrap();
        sheet.fill(Color::from_rgba8(30, 34, 44, 255));
        let accent = crate::draw::c(150, 120, 255, 255);
        let mut col = 0.0f32;
        for (i, th) in [Theme::Gothic, Theme::Royal, Theme::Neon].into_iter().enumerate() {
            for (j, focused) in [true, false].into_iter().enumerate() {
                let (w, h) = if j == 0 { (380.0, 240.0) } else { (300.0, 170.0) };
                let x = 70.0 + i as f32 * 480.0;
                let y = 70.0 + j as f32 * 360.0;
                let t = std::time::Instant::now();
                let st = strips(th, w, h, 1.0, focused, accent);
                eprintln!("{th:?} {w}x{h}: {:.2} ms, {} strips", t.elapsed().as_secs_f64() * 1000.0, st.len());
                for (sx, sy, p) in st.iter() { sheet.draw_pixmap((x - M) as i32 + sx, (y - M) as i32 + sy, p.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None); }
                // (the window)
                if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) { sheet.fill_rect(r, &solid(Color::from_rgba8(225, 225, 230, 255)), Transform::identity(), None); }
                col += 1.0;
            }
        }
        let _ = col;
        // (BGRA → RGBA for the PNG)
        for q in sheet.data_mut().chunks_exact_mut(4) { q.swap(0, 2); }
        sheet.save_png(out).unwrap();
    }

    #[test]
    fn a_big_window_s_frame_is_quick_and_only_round_it() {
        let t = std::time::Instant::now();
        let st = strips(Theme::Gothic, 2400.0, 1300.0, 1.0, true, Color::WHITE);
        let took = t.elapsed();
        let px: usize = st.iter().map(|s| (s.2.width() * s.2.height()) as usize).sum();
        assert!(px < 2560 * 1440 / 4, "the strips are {px} px");
        eprintln!("gothic 2400x1300: {took:?}");
    }
}
