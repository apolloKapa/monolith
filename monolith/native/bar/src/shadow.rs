//! The soft shadow under menus (Settings → Effects → Shadows), as the shell's Theme.shadow* and
//! its RectangularShadow drew it: a subsurface under the menu's own surface (so it moves with it,
//! in step, on the menu's own commits), drawn at a quarter of the size and stretched (a shadow is
//! soft: nothing is lost), the menu's rounded box blurred, in the shadow's colour, this far down
//! and across. A style with a hard shadow (Doodle, Concrete): a solid copy in the ink colour.
//! Only what's outside the box is drawn: under a see-through menu nothing darkens it.

/// what the settings say of shadows now (None: off)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub rgb: (u8, u8, u8), pub alpha: f32, pub blur: f32, pub dx: f32, pub dy: f32, pub hard: bool }

/// the shell's Theme.shadow*: on, strength, softness, distance, sideways, colour; a style's hard shadow
pub fn look(text: (u8, u8, u8), accent: (u8, u8, u8), dark: bool) -> Option<Look> {
    let v = crate::settings::current();
    let sh = &v["theme"]["shadow"];
    if sh["on"].as_bool() == Some(false) { return None; }
    let hard = crate::draw::look().hard_shadow;
    let n = |k: &str, d: f64| sh[k].as_f64().unwrap_or(d) as f32;
    if hard > 0.0 { return Some(Look { rgb: text, alpha: 1.0, blur: 0.0, dx: hard, dy: hard, hard: true }); }
    let tint = sh["colour"].as_str().unwrap_or("black");
    let hex = |t: &str| -> Option<(u8, u8, u8)> {
        let t = t.strip_prefix('#')?;
        if t.len() != 6 { return None; }
        Some((u8::from_str_radix(&t[0..2], 16).ok()?, u8::from_str_radix(&t[2..4], 16).ok()?, u8::from_str_radix(&t[4..6], 16).ok()?))
    };
    let rgb = match tint { "accent" => accent, "ink" => text, t => hex(t).unwrap_or((0, 0, 0)) };
    let alpha = ((if dark { 0.55 } else { 0.28 }) * n("strength", 1.0)).clamp(0.0, 1.0);
    Some(Look { rgb, alpha, blur: n("softness", 0.9).clamp(0.0, 2.0) * 22.0, dx: n("sideways", 0.0), dy: n("distance", 6.0), hard: false })
}

/// how far round the box the shadow reaches (logical px)
pub fn pad(l: &Look) -> f32 { (l.blur * 1.2 + l.dx.abs().max(l.dy.abs()) + 2.0).ceil() }

/// a menu's shadow: its subsurface and what it was last drawn for
pub struct Shadow {
    pub sub: wayland_client::protocol::wl_subsurface::WlSubsurface,
    pub surface: wayland_client::protocol::wl_surface::WlSurface,
    pub viewport: Option<wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport>,
    pub pool: smithay_client_toolkit::shm::slot::SlotPool,
    pub drawn: String,
    pub at: (i32, i32),
    /// how big its picture is shown (logical): stretched with the menu while that's drawn smaller
    pub dest: (i32, i32),
}

/// A menu's picture on its way in or out: drawn `sx` by `sy` of its size about the middle of its
/// surface (`cx`, `cy`, logical) and moved `dy` down (draw::anim_box). Its shadow goes with it:
/// the same picture of the shadow, stretched and moved the same way (nothing drawn again), so it
/// stays under the menu instead of standing at its full size round a smaller one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move { pub sx: f32, pub sy: f32, pub dy: f32, pub cx: f32, pub cy: f32 }

/// `mv` for a box from `y`, `h` tall, in a surface `surf_h` tall: a menu sliding in is cut off at
/// its surface's edge, so its shadow stops there too (the box from where the menu shows to where
/// it's cut, not past the edge with a gap of bare screen in it)
pub fn clipped(mv: Move, (y, h): (f32, f32), surf_h: f32) -> Move {
    if h <= 0.0 { return mv; }
    let at = |v: f32| mv.cy + (v - mv.cy) * mv.sy + mv.dy;
    let (top, bot) = (at(y).max(0.0), at(y + h).min(surf_h));
    if bot <= top { return mv; }
    let sy = (bot - top) / h;
    Move { sy, dy: top - mv.cy - (y - mv.cy) * sy, ..mv }
}

/// where a shadow's picture goes and how big it's shown: its place and size under the box at
/// rest (`at`, `size`, logical), as `mv` has the menu now
pub fn moved(at: (f32, f32), size: (f32, f32), mv: Option<Move>) -> ((i32, i32), (i32, i32)) {
    let (a, d) = match mv {
        Some(m) => ((m.cx + (at.0 - m.cx) * m.sx, m.cy + (at.1 - m.cy) * m.sy + m.dy), (size.0 * m.sx, size.1 * m.sy)),
        None => (at, size),
    };
    ((a.0.round() as i32, a.1.round() as i32), ((d.0.round() as i32).max(1), (d.1.round() as i32).max(1)))
}

/// the normal distribution's share below `x` (sigmas): the blur's falloff, quickly
fn cdf(x: f32) -> f32 { 0.5 * (1.0 + (0.797_884_6 * (x + 0.044_715 * x * x * x)).tanh()) }

/// the shadow's picture: `bw` x `bh` pixels covering the box (`w` x `h`, corners `r`, logical) and
/// `p` round it, each pixel `k` logical px; B, G, R, A, premultiplied
#[allow(clippy::too_many_arguments)]
pub fn paint(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32) { paint_cut(out, bw, bh, k, w, h, r, p, l, alpha, None) }

/// the same, kept only below the line `cut.0` (in the picture, logical px) when `cut.1`, or above
/// it (faded over a few px): a bar at a screen's edge casts it away from the edge alone
#[allow(clippy::too_many_arguments)]
pub fn paint_cut(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32, cut: Option<(f32, bool)>) { paint_shape(out, bw, bh, k, w, h, r, p, l, alpha, cut, None) }

/// a bar grown out of a screen's edge (`bottom`: the bottom one): its body with round corners away
/// from the edge, and an ear each side `e` across curving its side into the edge (0: none)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge { pub e: f32, pub bottom: bool }

/// how far (x, y) is outside that bar (negative: inside), the bar `w` x `h` with its ears, corners
/// `r`; it goes on past the edge (nothing of that is on screen)
fn edge_sdf(x: f32, y: f32, w: f32, h: f32, r: f32, ed: Edge) -> f32 {
    let y = if ed.bottom { h - y } else { y };
    let e = ed.e.max(0.0);
    let far = 4.0 * (w + h);
    // the body: from far past the edge down to its round corners
    let (cx, cy, hx, hy) = (w / 2.0, (h - far) / 2.0, (w / 2.0 - e).max(1.0), (h + far) / 2.0);
    let r = r.min(hx).min(hy).max(0.0);
    let (qx, qy) = ((x - cx).abs() - (hx - r), (y - cy).abs() - (hy - r));
    let body = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    if e < 0.5 { return body; }
    // an ear: its corner square less the quarter circle hollowed out of it
    let ear = |x0: f32, mx: f32| {
        let (bx, by) = ((x - (x0 + e / 2.0)).abs() - e / 2.0, (y - e / 2.0).abs() - e / 2.0);
        let sq = (bx.max(0.0).powi(2) + by.max(0.0).powi(2)).sqrt() + bx.max(by).min(0.0);
        sq.max(e - ((x - mx).powi(2) + (y - e).powi(2)).sqrt())
    };
    body.min(ear(0.0, 0.0)).min(ear(w - e, w))
}

/// the same again, or with `edge` the shadow of a bar at a screen's edge in its real shape (its
/// ears and all: the shadow goes round its corners and up its sides, nothing cut off)
#[allow(clippy::too_many_arguments)]
pub fn paint_shape(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32, cut: Option<(f32, bool)>, edge: Option<Edge>) {
    let (hx, hy) = (w / 2.0, h / 2.0);
    // (the picture is already set this far down and across: the shadow's box sits in its middle,
    // the menu's own box back by as much)
    let (mx, my) = (p + hx, p + hy);
    let r = r.min(hx).min(hy).max(0.0);
    let sigma = (l.blur / 2.0).max(0.5);
    let a = (l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // (the box the shadow is cast by, where the menu itself is: only outside it is drawn)
    let (ox, oy) = (p + hx - l.dx, p + hy - l.dy);
    // (a bar at an edge, soft: its shape really blurred. Measured from its outline alone, as a box's
    // is, the thin tips of its ears cast as much as its whole body: dark in the hollows under them)
    let blurred: Option<Vec<f32>> = edge.filter(|_| !l.hard).map(|ed| {
        let (gw, gh) = (bw as usize, bh as usize);
        let mut cov = vec![0.0f32; gw * gh];
        for y in 0..gh { for x in 0..gw {
            let mut n = 0u32;
            for sy in 0..3 { for sx in 0..3 {
                let (px, py) = ((x as f32 + (sx as f32 + 0.5) / 3.0) * k, (y as f32 + (sy as f32 + 0.5) / 3.0) * k);
                if edge_sdf(px - p, py - p, w, h, r, ed) < 0.0 { n += 1; }
            } }
            cov[y * gw + x] = n as f32 / 9.0;
        } }
        let sg = (sigma / k).max(0.3);
        let rad = (sg * 3.0).ceil() as i32;
        let kern: Vec<f32> = (-rad..=rad).map(|i| (-(i * i) as f32 / (2.0 * sg * sg)).exp()).collect();
        let sum: f32 = kern.iter().sum();
        let mut tmp = vec![0.0f32; gw * gh];
        // (across: nothing past the picture's sides)
        for y in 0..gh { for x in 0..gw as i32 {
            let mut a = 0.0;
            for (j, kv) in kern.iter().enumerate() { let xx = x + j as i32 - rad; if xx >= 0 && xx < gw as i32 { a += cov[y * gw + xx as usize] * kv; } }
            tmp[y * gw + x as usize] = a / sum;
        } }
        // (down: the picture's first and last rows go on past it, as the bar does past the edge)
        for y in 0..gh as i32 { for x in 0..gw {
            let mut a = 0.0;
            for (j, kv) in kern.iter().enumerate() { let yy = (y + j as i32 - rad).clamp(0, gh as i32 - 1); a += tmp[yy as usize * gw + x] * kv; }
            cov[y as usize * gw + x] = a / sum;
        } }
        cov
    });
    let sdf = |px: f32, py: f32, cx: f32, cy: f32| {
        if let Some(ed) = edge { return edge_sdf(px - (cx - hx), py - (cy - hy), w, h, r, ed); }
        let (qx, qy) = ((px - cx).abs() - (hx - r), (py - cy).abs() - (hy - r));
        let (ax, ay) = (qx.max(0.0), qy.max(0.0));
        (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
    };
    for y in 0..bh {
        for x in 0..bw {
            let (px, py) = ((x as f32 + 0.5) * k, (y as f32 + 0.5) * k);
            let d = sdf(px, py, mx, my);
            let cover = if let Some(b) = &blurred { b[(y * bw + x) as usize] } else if l.hard { (0.5 - d / k).clamp(0.0, 1.0) } else { cdf(-d / sigma) };
            // (the menu's own box: nothing under it; softly at its edge, at this size)
            let outside = (sdf(px, py, ox, oy) / k + 0.5).clamp(0.0, 1.0);
            let keep = match cut { Some((line, below)) => { let d = if below { py - line } else { line - py }; (d / 6.0).clamp(0.0, 1.0) } None => 1.0 };
            let v = (a * cover * outside * keep * 255.0).round() as u32;
            let i = ((y * bw + x) * 4) as usize;
            out[i] = (l.rgb.2 as u32 * v / 255) as u8;
            out[i + 1] = (l.rgb.1 as u32 * v / 255) as u8;
            out[i + 2] = (l.rgb.0 as u32 * v / 255) as u8;
            out[i + 3] = v as u8;
        }
    }
}

/// the look with the shell's colours (they're stored with red and blue swapped: draw::c)
pub fn look_in(colors: &crate::palette::Colors) -> Option<Look> {
    let un = |c: tiny_skia::Color| ((c.blue() * 255.0).round() as u8, (c.green() * 255.0).round() as u8, (c.red() * 255.0).round() as u8);
    let (text, accent) = (un(colors.text), un(colors.accent));
    let dark = (text.0 as u32 + text.1 as u32 + text.2 as u32) > 380;
    look(text, accent, dark)
}

/// a shadow for this frame (sent with its parent's next commit, as a subsurface's is): under the
/// box (`rect`, logical, in the parent; corners `r`), as solid as `alpha`, as `l` says (None: none).
/// Drawn again only when the box, the look or how solid it is changed
pub fn frame(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>) { frame_cut(sh, rect, r, alpha, l, None) }

/// the same under a menu on its way in or out (`mv`: how its picture is drawn now)
pub fn frame_moved(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, mv: Option<Move>) { frame_shape(sh, rect, r, alpha, l, None, None, mv) }

/// the same, kept only below (`cut.1`) or above a line (`cut.0`, logical, in the parent)
pub fn frame_cut(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, cut: Option<(f32, bool)>) { frame_shape(sh, rect, r, alpha, l, cut, None, None) }

/// a bar at a screen's edge (`rect`: all of it, its ears too): its shadow in its real shape
pub fn frame_edge(sh: &mut Shadow, rect: (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, edge: Edge) { frame_shape(sh, rect, r, alpha, l, None, Some(edge), None) }

#[allow(clippy::too_many_arguments)]
fn frame_shape(sh: &mut Shadow, (x, y, w, h): (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, cut: Option<(f32, bool)>, edge: Option<Edge>, mv: Option<Move>) {
    let alpha = alpha.clamp(0.0, 1.0);
    let Some(l) = l.filter(|_| alpha > 0.01 && w > 2.0 && h > 2.0) else {
        if !sh.drawn.is_empty() { sh.surface.attach(None, 0, 0); sh.surface.commit(); sh.drawn.clear(); }
        return;
    };
    let p = pad(&l);
    // (a quarter of the size, stretched: a shadow is soft; a hard one as it is)
    let k = if l.hard { 1.0 } else { 4.0 };
    let (bw, bh) = ((((w + 2.0 * p) / k).ceil() as u32).max(1), (((h + 2.0 * p) / k).ceil() as u32).max(1));
    // (where its picture's top left is under the box at rest; and now, under a menu drawn smaller
    // or moved: only with a viewport to stretch it by)
    let rest = ((x - p + l.dx).round() as i32, (y - p + l.dy).round() as i32);
    let (at, dest) = moved((rest.0 as f32, rest.1 as f32), (bw as f32 * k, bh as f32 * k), mv.filter(|_| sh.viewport.is_some()));
    if at != sh.at { sh.sub.set_position(at.0, at.1); sh.at = at; }
    let a = (alpha * 40.0).round() / 40.0;
    let key = format!("{bw} {bh} {w:.1} {h:.1} {r:.1} {a:.3} {l:?} {cut:?} {edge:?}");
    if key == sh.drawn {
        // (the same picture, shown another size: said on a commit of its own, taken with the menu's)
        if dest != sh.dest { if let Some(v) = &sh.viewport { v.set_destination(dest.0, dest.1); sh.dest = dest; sh.surface.commit(); } }
        return;
    }
    let at = rest;
    let Ok((buffer, canvas)) = sh.pool.create_buffer(bw as i32, bh as i32, bw as i32 * 4, smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888) else { return };
    let need = (bw * bh * 4) as usize;
    // (the line in the picture: the picture's top is at `at` in the parent)
    let cut = cut.map(|(line, below)| (line - at.1 as f32, below));
    paint_shape(&mut canvas[..need], bw, bh, k, w, h, r, p, &l, a, cut, edge);
    if let Some(v) = &sh.viewport { v.set_destination(dest.0, dest.1); sh.dest = dest; }
    let _ = buffer.attach_to(&sh.surface);
    sh.surface.damage_buffer(0, 0, bw as i32, bh as i32);
    sh.surface.commit();
    sh.drawn = key;
}

#[cfg(test)]
mod move_test {
    use super::*;
    /// a menu zooming in about its middle has its shadow the same part smaller about the same
    /// middle; one sliding has it moved as far; at rest it's where it always was
    #[test]
    fn a_shadow_is_under_the_menu_as_drawn() {
        // (a 400 by 300 menu, its shadow's picture 40 out all round)
        let (at, size) = ((-40.0, -40.0), (480.0, 380.0));
        assert_eq!(moved(at, size, None), ((-40, -40), (480, 380)));
        assert_eq!(moved(at, size, Some(Move { sx: 1.0, sy: 1.0, dy: 0.0, cx: 200.0, cy: 150.0 })), ((-40, -40), (480, 380)));
        // (half the size: the picture's edges half as far from the middle)
        assert_eq!(moved(at, size, Some(Move { sx: 0.5, sy: 0.5, dy: 0.0, cx: 200.0, cy: 150.0 })), ((80, 55), (240, 190)));
        // (40 down, as a menu sliding up into place starts)
        assert_eq!(moved(at, size, Some(Move { sx: 1.0, sy: 1.0, dy: 40.0, cx: 200.0, cy: 150.0 })), ((-40, 0), (480, 380)));
        // (sliding up into place, 40 down: cut at the surface's bottom edge, the shadow's box from
        // 40 to 300 there, not from 40 to 340)
        let m = clipped(Move { sx: 1.0, sy: 1.0, dy: 40.0, cx: 200.0, cy: 150.0 }, (0.0, 300.0), 300.0);
        let (top, bot) = (m.cy + (0.0 - m.cy) * m.sy + m.dy, m.cy + (300.0 - m.cy) * m.sy + m.dy);
        assert!((top - 40.0).abs() < 0.01 && (bot - 300.0).abs() < 0.01, "{top} {bot}");
        // (a zoom stays inside its surface: left as it is)
        let z = Move { sx: 0.94, sy: 0.94, dy: 0.0, cx: 200.0, cy: 150.0 };
        let c = clipped(z, (0.0, 300.0), 300.0);
        assert!((c.sy - z.sy).abs() < 1e-4 && c.dy.abs() < 0.01);
        // (unfolding from a line: never nothing)
        assert_eq!(moved(at, size, Some(Move { sx: 0.96, sy: 0.0, dy: 0.0, cx: 200.0, cy: 150.0 })).1 .1, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// an island's shadow on a grey desktop, the island over it (SHADOW_OUT: where the picture goes)
    #[test]
    #[ignore]
    fn island_shadow_picture() {
        let out = std::env::var("SHADOW_OUT").unwrap_or_else(|_| "/tmp/shadow.png".into());
        let l = Look { rgb: (0, 0, 0), alpha: 0.5, blur: 22.0, dx: 0.0, dy: 6.0, hard: false };
        let (w, h, r, e) = (300.0f32, 39.0f32, 19.5f32, 20.0f32);
        let p = pad(&l);
        let k = 1.0;
        let (bw, bh) = ((w + 2.0 * p).ceil() as u32, (h + 2.0 * p).ceil() as u32);
        let mut pic = vec![0u8; (bw * bh * 4) as usize];
        let ed = Edge { e, bottom: false };
        paint_shape(&mut pic, bw, bh, k, w, h, r, p, &l, 1.0, None, Some(ed));
        // (the screen: from the bar's top edge down; the shadow's picture set as the shell sets it)
        let (sw, sh) = (bw, (h + p) as u32 + 30);
        let mut pm = tiny_skia::Pixmap::new(sw, sh).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(150, 156, 152, 255));
        let (ax, ay) = (l.dx.round() as i32, (-p + l.dy).round() as i32);
        let data = pm.data_mut();
        for y in 0..sh as i32 { for x in 0..sw as i32 {
            let (sx, sy) = (x - ax, y - ay);
            let i = ((y as u32 * sw + x as u32) * 4) as usize;
            if sx >= 0 && sy >= 0 && (sx as u32) < bw && (sy as u32) < bh {
                let a = pic[((sy as u32 * bw + sx as u32) * 4 + 3) as usize] as u32;
                for c in 0..3 { data[i + c] = (data[i + c] as u32 * (255 - a) / 255) as u8; }
            }
            // (the bar itself)
            let d = edge_sdf(x as f32 + 0.5 - p, y as f32 + 0.5, w, h, r, ed);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let bar = [14u32, 12, 30];
            for c in 0..3 { data[i + c] = (bar[c] as f32 * cov + data[i + c] as f32 * (1.0 - cov)) as u8; }
        } }
        pm.save_png(&out).unwrap();
    }
    /// the shape: inside the body and the ears, outside in the hollow beside an ear and under the bar
    #[test]
    fn edge_shape() {
        let ed = Edge { e: 20.0, bottom: false };
        let (w, h, r) = (300.0, 40.0, 20.0);
        assert!(edge_sdf(150.0, 20.0, w, h, r, ed) < 0.0, "the middle");
        assert!(edge_sdf(15.0, 3.0, w, h, r, ed) < 0.0, "the left ear, by the body");
        assert!(edge_sdf(3.0, 15.0, w, h, r, ed) > 0.0, "the hollow under the left ear");
        assert!(edge_sdf(297.0, 15.0, w, h, r, ed) > 0.0, "and the right one");
        assert!(edge_sdf(21.0, 39.0, w, h, r, ed) > 0.0, "outside the round lower corner");
        assert!(edge_sdf(150.0, 45.0, w, h, r, ed) > 0.0, "under it");
        let b = Edge { e: 20.0, bottom: true };
        assert!(edge_sdf(15.0, 37.0, w, h, r, b) < 0.0, "a bottom bar has its ears at the bottom");
        assert!(edge_sdf(3.0, 25.0, w, h, r, b) > 0.0);
    }
}
