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
pub fn paint_cut(out: &mut [u8], bw: u32, bh: u32, k: f32, w: f32, h: f32, r: f32, p: f32, l: &Look, alpha: f32, cut: Option<(f32, bool)>) {
    let (hx, hy) = (w / 2.0, h / 2.0);
    // (the picture is already set this far down and across: the shadow's box sits in its middle,
    // the menu's own box back by as much)
    let (mx, my) = (p + hx, p + hy);
    let r = r.min(hx).min(hy).max(0.0);
    let sigma = (l.blur / 2.0).max(0.5);
    let a = (l.alpha * alpha.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    // (the box the shadow is cast by, where the menu itself is: only outside it is drawn)
    let (ox, oy) = (p + hx - l.dx, p + hy - l.dy);
    let sdf = |px: f32, py: f32, cx: f32, cy: f32| {
        let (qx, qy) = ((px - cx).abs() - (hx - r), (py - cy).abs() - (hy - r));
        let (ax, ay) = (qx.max(0.0), qy.max(0.0));
        (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
    };
    for y in 0..bh {
        for x in 0..bw {
            let (px, py) = ((x as f32 + 0.5) * k, (y as f32 + 0.5) * k);
            let d = sdf(px, py, mx, my);
            let cover = if l.hard { (0.5 - d / k).clamp(0.0, 1.0) } else { cdf(-d / sigma) };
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

/// the same, kept only below (`cut.1`) or above a line (`cut.0`, logical, in the parent)
pub fn frame_cut(sh: &mut Shadow, (x, y, w, h): (f32, f32, f32, f32), r: f32, alpha: f32, l: Option<Look>, cut: Option<(f32, bool)>) {
    let alpha = alpha.clamp(0.0, 1.0);
    let Some(l) = l.filter(|_| alpha > 0.01 && w > 2.0 && h > 2.0) else {
        if !sh.drawn.is_empty() { sh.surface.attach(None, 0, 0); sh.surface.commit(); sh.drawn.clear(); }
        return;
    };
    let p = pad(&l);
    // (a quarter of the size, stretched: a shadow is soft; a hard one as it is)
    let k = if l.hard { 1.0 } else { 4.0 };
    let (bw, bh) = ((((w + 2.0 * p) / k).ceil() as u32).max(1), (((h + 2.0 * p) / k).ceil() as u32).max(1));
    let at = ((x - p + l.dx).round() as i32, (y - p + l.dy).round() as i32);
    if at != sh.at { sh.sub.set_position(at.0, at.1); sh.at = at; }
    let a = (alpha * 40.0).round() / 40.0;
    let key = format!("{bw} {bh} {w:.1} {h:.1} {r:.1} {a:.3} {l:?} {cut:?}");
    if key == sh.drawn { return; }
    let Ok((buffer, canvas)) = sh.pool.create_buffer(bw as i32, bh as i32, bw as i32 * 4, smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888) else { return };
    let need = (bw * bh * 4) as usize;
    // (the line in the picture: the picture's top is at `at` in the parent)
    let cut = cut.map(|(line, below)| (line - at.1 as f32, below));
    paint_cut(&mut canvas[..need], bw, bh, k, w, h, r, p, &l, a, cut);
    if let Some(v) = &sh.viewport { v.set_destination((bw as f32 * k).round() as i32, (bh as f32 * k).round() as i32); }
    let _ = buffer.attach_to(&sh.surface);
    sh.surface.damage_buffer(0, 0, bw as i32, bh as i32);
    sh.surface.commit();
    sh.drawn = key;
}
