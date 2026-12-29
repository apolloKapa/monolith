//! The Music widget's Cassette look: the song on the tape's label, two reels that turn while it
//! plays with a gauge between them that fills as the song goes, and the keys under it.
//!
//! The reels turn 60 times a second: what stands still (the card, the label, the window, the keys)
//! is drawn once and kept as a picture, and only the reels, the gauge and the times go on it anew.

use crate::draw::Painter;
use crate::faces::{alpha, circle, plate, plate_r, Buttons, Now, NEXT, PLAY, PREV};
use crate::wfaces::{elide, icon, lh};
use crate::wsegs::seg;
use tiny_skia::{PathBuilder, Pixmap, PixmapMut};

/// the label: pressed, it opens the player card
pub const PLAYER: u8 = 12;
/// a reel turns once in this many seconds of the song
const TURN: f64 = 3.0;

thread_local! {
    /// the still part of each cassette drawn lately: what it depends on, the picture, its buttons, when it was last used
    static KEPT: std::cell::RefCell<Vec<(String, Pixmap, Buttons, std::time::Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// how far a reel has turned (radians) `pos` seconds into the song
pub(crate) fn turned(pos: f64) -> f32 { ((pos.max(0.0) % TURN) / TURN * std::f64::consts::TAU) as f32 }

/// where things are in a cassette w × h px (`z`: how big it's drawn): the label, the window,
/// the two reels' middles and their radius, the gauge, the foot's middle line
struct Lay { z: f32, label: (f32, f32, f32, f32), window: (f32, f32, f32, f32), reels: [(f32, f32); 2], reel: f32, gauge: (f32, f32, f32, f32), foot: f32 }
fn lay(w: f32, h: f32) -> Lay {
    let z = (w / 320.0).min(h / 200.0).max(0.05);
    let m = 14.0 * z;
    // (what's left over when it's wider or taller than drawn: between the parts, evenly)
    let spare = ((h - 200.0 * z) / 2.0).max(0.0);
    let label = (m, m, w - 2.0 * m, 60.0 * z);
    let (ww, wh) = ((198.0 * z).min(w - 2.0 * m), 58.0 * z);
    let window = ((w - ww) / 2.0, 84.0 * z + spare, ww, wh);
    let reel = 21.0 * z;
    let cy = window.1 + wh / 2.0;
    let reels = [(window.0 + wh / 2.0, cy), (window.0 + ww - wh / 2.0, cy)];
    let gauge = ((w - 74.0 * z) / 2.0, cy - 12.0 * z, 74.0 * z, 24.0 * z);
    Lay { z, label, window, reels, reel, gauge, foot: h - m - 14.0 * z }
}

fn stamp(t: f64) -> String { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) }

pub fn paint(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now) -> Buttons {
    let m = n.media;
    let has = !m.title.is_empty();
    let l = lay(w, h);
    let z = l.z;
    let (text, accent, on) = (p.colors.text, p.colors.accent, p.colors.ink);
    let subc = crate::wfaces::sub(p);
    let key = format!("{}x{}|{:?}|{:?}|{}|{:?}|{:?}|{}|{}|{}|{:?}|{:?}", pm.width(), pm.height(), m.title, m.artist, m.playing, n.hover, n.o, n.frost, crate::finish::glass_stamp(), crate::draw::see_through(),
        (text.to_color_u8(), accent.to_color_u8(), on.to_color_u8(), ["surface_container", "surface_container_lowest"].map(|k| p.colors.m(k, (12, 12, 12), 1.0).to_color_u8())), crate::draw::radius().to_bits());
    let kept = KEPT.with(|c| {
        let mut c = c.borrow_mut();
        let x = c.iter_mut().find(|x| x.0 == key && x.1.width() == pm.width() && x.1.height() == pm.height())?;
        x.3 = std::time::Instant::now();
        pm.data_mut().copy_from_slice(x.1.data());
        Some(x.2.clone())
    });
    let out = match kept {
        Some(b) => b,
        None => {
            let b = still(p, pm, w, h, s, n, &l);
            // (kept only where it's drawn again and again: the desktop, not the editor's still picture)
            if !n.editing {
                if let Some(mut pic) = Pixmap::new(pm.width(), pm.height()) {
                    pic.data_mut().copy_from_slice(pm.data_mut());
                    KEPT.with(|c| {
                        let mut c = c.borrow_mut();
                        c.retain(|x| x.3.elapsed().as_secs() < 20);
                        if c.len() >= 4 { c.remove(0); }
                        c.push((key, pic, b.clone(), std::time::Instant::now()));
                    });
                }
            }
            b
        }
    };
    // what moves: the reels, the gauge, the times
    // (the line on its way back to the start is the gauge's alone: the reels would only flicker)
    let turn = if has { turned(m.pos - crate::songline::ahead(crate::songline::Of::Shell) as f64 * m.len) } else { 0.0 };
    for (cx, cy) in l.reels {
        circle(pm, cx, cy, l.reel, alpha(text, 0.1));
        for k in 0..6 {
            let a = turn + k as f32 * std::f32::consts::TAU / 6.0;
            let (sn, cs) = a.sin_cos();
            let mut pb = PathBuilder::new();
            pb.move_to(cx + cs * l.reel * 0.56, cy + sn * l.reel * 0.56);
            pb.line_to(cx + cs * l.reel * 0.86, cy + sn * l.reel * 0.86);
            if let Some(path) = pb.finish() { crate::faces::stroke(pm, &path, subc, 4.5 * z); }
        }
        circle(pm, cx, cy, l.reel * 0.46, p.colors.m("surface_container_lowest", (12, 12, 12), 1.0));
    }
    let frac = if has && m.len > 0.0 { (m.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (gx, gy, gw, gh) = l.gauge;
    let gr = if crate::draw::look().square { 0.0 } else { 4.0 * z };
    seg(pm, gx, gy, gw, gh, [gr; 4], alpha(text, 0.1));
    if frac > 0.0 {
        // (cut to the gauge's own shape: full, its far end is as round as its near one)
        let fw = gw * frac;
        seg(pm, gx, gy, fw, gh, [gr, if fw > gw - gr { gr } else { 0.0 }, if fw > gw - gr { gr } else { 0.0 }, gr], alpha(text, 0.3));
    }
    let tpx = 11.0 * z;
    let (a, b) = (if has { stamp(m.pos) } else { "0:00".into() }, if has && m.len > 0.0 { format!("-{}", stamp(m.len - m.pos)) } else if has { "--:--".into() } else { "0:00".into() });
    let side = crate::draw::pad_in(plate_r(n.o, crate::draw::theme_corner(80.0, 14.0), w / s, h / s), w / s, h / s, 14.0 * z / s) * s;
    p.text_k(pm, &a, side, l.foot, tpx, subc, 0);
    let bw = p.width_k(&b, tpx, 0);
    p.text_k(pm, &b, w - side - bw, l.foot, tpx, subc, 0);
    out
}

/// the part that stands still
fn still(p: &mut Painter, pm: &mut PixmapMut, w: f32, h: f32, s: f32, n: &Now, l: &Lay) -> Buttons {
    let mut out = Vec::new();
    let m = n.media;
    let has = !m.title.is_empty();
    let z = l.z;
    let square = crate::draw::look().square;
    plate(p, pm, 0.0, 0.0, w, h, s, n, crate::draw::theme_corner(80.0, 14.0));
    let (text, accent, on) = (p.colors.text, p.colors.accent, p.colors.ink);
    // the label: the ink's colour, written on in the card's
    let dark = crate::wsegs::ink_on(text);
    let (lx, ly, lw, lh_) = l.label;
    let lr = if square { 0.0 } else { 7.0 * z };
    let hov = n.hover == Some(PLAYER);
    seg(pm, lx, ly, lw, lh_, [lr; 4], if hov { crate::draw::lerp(text, dark, 0.08) } else { text });
    let (mx, my, mr) = (lx + 18.0 * z + 9.0 * z, ly + 24.0 * z, 9.0 * z);
    circle(pm, mx, my, mr, dark);
    let side_px = 11.0 * z;
    let sw = p.width_k("A", side_px, 3);
    p.text_k(pm, "A", mx - sw / 2.0, my, side_px, text, 3);
    let tx = mx + mr + 10.0 * z;
    let room = lx + lw - 14.0 * z - tx;
    let (tpx, apx) = (14.0 * z, 12.0 * z);
    let (l1, l2) = (lh(p, tpx, 3), lh(p, apx, 0));
    let title = elide(p, if has { &m.title } else { crate::i18n::tr("Nothing playing") }, tpx, 3, room);
    let y0 = ly + (lh_ - 13.0 * z - l1 - if has && !m.artist.is_empty() { l2 } else { 0.0 }) / 2.0;
    p.text_k(pm, &title, tx, y0 + l1 / 2.0, tpx, dark, 3);
    if has && !m.artist.is_empty() {
        let artist = elide(p, &m.artist, apx, 0, room);
        p.text_k(pm, &artist, tx, y0 + l1 + l2 / 2.0, apx, alpha(dark, 0.8), 0);
    }
    Painter::pill_plain(pm, lx + 18.0 * z, ly + lh_ - 10.0 * z, lw - 36.0 * z, 3.0 * z, if square { 0.0 } else { 1.5 * z }, dark);
    out.push((lx / s, ly / s, lw / s, lh_ / s, PLAYER));
    // the window the reels show through
    let (wx, wy, ww, wh) = l.window;
    let wr = if square { 0.0 } else { wh / 2.0 };
    seg(pm, wx - z, wy - z, ww + 2.0 * z, wh + 2.0 * z, [wr + z; 4], alpha(text, 0.18));
    seg(pm, wx, wy, ww, wh, [wr; 4], p.colors.m("surface_container_lowest", (12, 12, 12), 1.0));
    // the keys: back, play or pause (in the accent), on
    let (kw, kh, gap) = (38.0 * z, 28.0 * z, 3.0 * z);
    let (ko, ki) = if square { (0.0, 0.0) } else { (7.0 * z, 3.0 * z) };
    let mut kx = (w - 3.0 * kw - 2.0 * gap) / 2.0;
    for (glyph, id, r) in [("skip_previous", PREV, [ko, ki, ki, ko]), (if has && m.playing { "pause" } else { "play_arrow" }, PLAY, [ki; 4]), ("skip_next", NEXT, [ki, ko, ko, ki])] {
        let hov = n.hover == Some(id);
        let fill = if id == PLAY { if hov { crate::draw::lerp(accent, on, 0.12) } else { accent } } else { alpha(text, if hov { 0.14 } else { 0.08 }) };
        seg(pm, kx, l.foot - kh / 2.0, kw, kh, r, fill);
        icon(p, pm, glyph, kx + kw / 2.0, l.foot, 20.0 * z, if id == PLAY { on } else { text }, true);
        out.push((kx / s, (l.foot - kh / 2.0) / s, kw / s, kh / s, id));
        kx += kw + gap;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_reel_turns_once_in_three_seconds_of_the_song() {
        assert_eq!(super::turned(0.0), 0.0);
        assert!((super::turned(1.5) - std::f32::consts::PI).abs() < 1e-4);
        assert!(super::turned(3.0).abs() < 1e-4, "a whole turn on it's where it began");
        assert!((super::turned(61.5) - std::f32::consts::PI).abs() < 1e-3, "a minute in, the same");
    }

    #[test]
    fn everything_has_its_place_inside_the_card() {
        for (w, h) in [(320.0, 200.0), (220.0, 138.0), (640.0, 400.0), (400.0, 220.0)] {
            let l = super::lay(w, h);
            let inside = |(x, y, bw, bh): (f32, f32, f32, f32)| x >= 0.0 && y >= 0.0 && x + bw <= w + 0.01 && y + bh <= h + 0.01;
            assert!(inside(l.label) && inside(l.window) && inside(l.gauge), "{w}x{h}");
            // (the reels inside the window, the gauge between them, the label over the window, the foot under it)
            for (cx, _) in l.reels { assert!(cx - l.reel >= l.window.0 && cx + l.reel <= l.window.0 + l.window.2, "{w}x{h}"); }
            assert!(l.gauge.0 >= l.reels[0].0 + l.reel && l.gauge.0 + l.gauge.2 <= l.reels[1].0 - l.reel, "{w}x{h}");
            assert!(l.label.1 + l.label.3 <= l.window.1 && l.window.1 + l.window.3 <= l.foot - 14.0 * l.z, "{w}x{h}");
        }
    }
}
