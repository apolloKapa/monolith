//! The player card (#62): a click on the cover or the song of the bar's Now playing or of the dock's
//! player brings it out of the bar or the dock. The cover big, the title, artist and album, a seek
//! line to drag (wavy with Wavy lines on), the times, shuffle / back / play / next / repeat, the
//! player's own volume, and "Media page" for the whole page (the equaliser, the lyrics…). Always
//! one height: a new song never makes it jump.

use tiny_skia::{Color, Pixmap, PixmapMut};

use crate::draw::Painter;
use crate::widgets::DockPlay;

pub const W: u32 = 340;
const COVER: f32 = 104.0;
const R: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Shuffle, Prev, Play, Next, Repeat, Seek, Volume, Page, Art }

/// where its parts are (logical): the margin (more as Roundness cuts the corners in), the seek
/// line's (x, middle, width), the buttons' middle, the volume line's (x, middle, width)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay { pub pad: f32, pub seek: (f32, f32, f32), pub ctl: f32, pub vol: (f32, f32, f32), pub h: f32 }

pub fn lay() -> Lay { lay_with(crate::draw::pad_in(R, W as f32, 300.0, 16.0).min(30.0)) }

fn lay_with(pad: f32) -> Lay {
    let w = W as f32;
    let seek_mid = pad + COVER + 22.0;
    let ctl = seek_mid + 54.0;
    let vol_mid = ctl + 46.0;
    Lay { pad, seek: (pad, seek_mid, w - 2.0 * pad), ctl, vol: (pad + 30.0, vol_mid, w - 2.0 * pad - 30.0 - 44.0), h: (vol_mid + 14.0 + pad).ceil() }
}

/// its height (logical): one, whatever plays
pub fn h() -> u32 { lay().h as u32 }

/// how far along a line (x, _, w) a pointer at `px` is (0..1)
pub fn frac_at(px: f32, line: (f32, f32, f32)) -> f32 { ((px - line.0) / line.2.max(1.0)).clamp(0.0, 1.0) }

/// the repeat after this one (None → Playlist → Track → None, as the Media page goes round)
pub fn next_loop(now: &str) -> &'static str { match now { "None" => "Playlist", "Playlist" => "Track", _ => "None" } }

/// what it shows: the player, where the song is (s), its cover, the part under the pointer, and the
/// seek or volume line being dragged (where to)
pub struct View<'a> { pub d: &'a DockPlay, pub pos: f64, pub art: Option<&'a Pixmap>, pub hover: Option<Hit>, pub seek: Option<f32>, pub vol: Option<f32> }

/// `t` on at most two lines of `room` (as `width` measures): whole words on the first while they
/// fit (letters, a word longer than the line), the rest on the second, cut there by the caller
pub fn wrap2(t: &str, room: f32, mut width: impl FnMut(&str) -> f32) -> (String, Option<String>) {
    if width(t) <= room { return (t.to_string(), None); }
    let mut first = String::new();
    for w in t.split_inclusive(' ') {
        let next = format!("{first}{w}");
        if width(next.trim_end()) > room { break; }
        first = next;
    }
    if first.trim().is_empty() {
        // (one long word: as many letters as fit)
        for ch in t.chars() { let next = format!("{first}{ch}"); if width(&next) > room { break; } first = next; }
    }
    let rest = t[first.len()..].trim_start().to_string();
    let first = first.trim_end().to_string();
    if rest.is_empty() { (first, None) } else { (first, Some(rest)) }
}

fn alpha(c: Color, a: f32) -> Color { let mut x = c; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the card; returns its parts' boxes (logical: x, y, w, h, what)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, sub, accent) = (c.text, c.dim, c.accent);
    let on_accent = c.m("on_primary", (0, 0, 0), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    // (out of the Frame's frame: in its colour, square where they meet; else a card of its own)
    let (ow, oc) = crate::draw::outline(text, accent);
    if !crate::joined::lay(&mut pm) { crate::cc::edged(&mut pm, 0.0, 0.0, wf, hf, R, s, c.drop_fill(), if ow > 0.0 { oc } else { c.hair }); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s);
    crate::finish::panel(&mut pm, bx, by, bw, bh, (R - 1.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, bx, by, bw, bh, (R - 1.0) * s);
    let l = lay();
    let pad = l.pad;
    let m = &v.d.m;
    // the cover
    Painter::pill(&mut pm, pad * s, pad * s, COVER * s, COVER * s, 14.0 * s, highest);
    match v.art {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let Some(mk) = &mut mask { crate::draw::pill_mask(mk, pad * s, pad * s, COVER * s, COVER * s, 14.0 * s); }
            let k = COVER * s / a.width().min(a.height()).max(1) as f32;
            let (ox, oy) = (pad * s - (a.width() as f32 * k - COVER * s) / 2.0, pad * s - (a.height() as f32 * k - COVER * s) / 2.0);
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, ox, oy), mask.as_ref());
        }
        None => crate::cc::glyph_f(p, &mut pm, "music_note", pad + COVER / 2.0, pad + COVER / 2.0, 40.0, sub, s, true),
    }
    hits.push((pad, pad, COVER, COVER, Hit::Art));
    // the title, the artist, the album (cut to fit), and the Media page under them
    let tx = pad + COVER + 14.0;
    let room = wf - tx - pad;
    // (the title on two lines before it's cut; the artist and album under it)
    let title = if m.title.is_empty() { crate::i18n::tr("Nothing playing").to_string() } else { m.title.clone() };
    let (l1, l2) = wrap2(&title, room * s, |t| p.width_k(t, 15.0 * s, 5));
    let l1 = p.fit(&l1, 15.0 * s, 5, room * s);
    p.text_k(&mut pm, &l1, tx * s, (pad + 12.0) * s, 15.0 * s, text, 5);
    let down = match l2 {
        Some(l2) => { let l2 = p.fit(&l2, 15.0 * s, 5, room * s); p.text_k(&mut pm, &l2, tx * s, (pad + 31.0) * s, 15.0 * s, text, 5); 17.0 }
        None => 0.0,
    };
    for (line, at, px) in [(&m.artist, 34.0 + down, 13.0), (&m.album, 53.0 + down * 0.88, 12.0)] {
        if line.is_empty() { continue; }
        let t = p.fit(line, px * s, 0, room * s);
        p.text_k(&mut pm, &t, tx * s, (pad + at) * s, px * s, sub, 0);
    }
    {
        let label = crate::i18n::tr("Media page");
        let lw = (p.width_k(&label, 12.0 * s, 0) / s + 40.0).min(room);
        let (cx0, cy0) = (tx, pad + COVER - 28.0);
        Painter::pill(&mut pm, cx0 * s, cy0 * s, lw * s, 28.0 * s, 14.0 * s, if v.hover == Some(Hit::Page) { highest } else { high });
        crate::cc::glyph_f(p, &mut pm, "equalizer", cx0 + 16.0, cy0 + 14.0, 15.0, text, s, false);
        let lt = p.fit(&label, 12.0 * s, 0, (lw - 36.0) * s);
        p.text_k(&mut pm, &lt, (cx0 + 28.0) * s, (cy0 + 14.0) * s, 12.0 * s, text, 0);
        hits.push((cx0, cy0, lw, 28.0, Hit::Page));
    }
    // the seek line (wavy with Wavy lines on), the times under its ends
    let (sx, smid, sw) = l.seek;
    let frac = v.seek.unwrap_or(if m.len > 0.0 { (v.pos / m.len).clamp(0.0, 1.0) as f32 } else { 0.0 });
    if crate::draw::look().wavy && m.playing && v.seek.is_none() { crate::cc::wavy_line(&mut pm, sx, smid, sw, frac, s, accent, highest); }
    else { crate::mediapage::line_slider(&mut pm, sx, smid, sw, frac, s, accent, highest, if v.seek.is_some() { 1.25 } else if v.hover == Some(Hit::Seek) { 1.15 } else { 1.0 }); }
    if m.len > 0.0 {
        hits.push((sx, smid - 12.0, sw, 24.0, Hit::Seek));
        let at = m.len * frac as f64;
        let lt = crate::mediapage::fmt(at);
        let rt = format!("-{}", crate::mediapage::fmt(m.len - at));
        p.text_k(&mut pm, &lt, sx * s, (smid + 18.0) * s, 11.0 * s, sub, 0);
        let rw = p.width_k(&rt, 11.0 * s, 0) / s;
        p.text_k(&mut pm, &rt, (sx + sw - rw) * s, (smid + 18.0) * s, 11.0 * s, sub, 0);
    }
    // shuffle, back, play or pause, next, repeat
    let row = [("shuffle", 34.0, Hit::Shuffle), ("skip_previous", 40.0, Hit::Prev), (if m.playing { "pause" } else { "play_arrow" }, 52.0, Hit::Play), ("skip_next", 40.0, Hit::Next),
        (if v.d.looping == "Track" { "repeat_one" } else { "repeat" }, 34.0, Hit::Repeat)];
    let gap = 12.0;
    let row_w: f32 = row.iter().map(|r| r.1).sum::<f32>() + gap * 4.0;
    let mut bx = (wf - row_w) / 2.0;
    let mid = l.ctl;
    for (ic, d, hit) in row {
        let c0 = bx + d / 2.0;
        let lit = v.hover == Some(hit);
        match hit {
            Hit::Shuffle | Hit::Repeat => {
                let on = match hit { Hit::Shuffle => v.d.shuffle == Some(true), _ => !v.d.looping.is_empty() && v.d.looping != "None" };
                let usable = match hit { Hit::Shuffle => v.d.shuffle.is_some(), _ => !v.d.looping.is_empty() };
                if lit && usable { Painter::pill(&mut pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, high); }
                crate::cc::glyph_f(p, &mut pm, ic, c0, mid, 20.0, if on { accent } else if usable { sub } else { alpha(sub, 0.4) }, s, false);
                if on { Painter::pill(&mut pm, (c0 - 2.0) * s, (mid + d / 2.0 - 4.0) * s, 4.0 * s, 4.0 * s, 2.0 * s, accent); }
                if usable { hits.push((bx, mid - d / 2.0, d, d, hit)); }
            }
            Hit::Play => {
                Painter::pill(&mut pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, accent);
                crate::cc::glyph_f(p, &mut pm, ic, c0, mid, 28.0, on_accent, s, true);
                hits.push((bx, mid - d / 2.0, d, d, hit));
            }
            _ => {
                Painter::pill(&mut pm, (c0 - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if lit { highest } else { high });
                crate::cc::glyph_f(p, &mut pm, ic, c0, mid, 22.0, text, s, true);
                hits.push((bx, mid - d / 2.0, d, d, hit));
            }
        }
        bx += d + gap;
    }
    // the player's own volume (none: the line greyed, nothing to drag)
    let (vx, vmid, vw) = l.vol;
    let vol = v.vol.or(v.d.vol);
    crate::cc::glyph_f(p, &mut pm, if vol == Some(0.0) { "volume_off" } else { "volume_up" }, pad + 11.0, vmid, 18.0, if vol.is_some() { sub } else { alpha(sub, 0.4) }, s, false);
    match vol {
        Some(f) => {
            crate::mediapage::line_slider(&mut pm, vx, vmid, vw, f, s, accent, highest, if v.vol.is_some() { 1.25 } else if v.hover == Some(Hit::Volume) { 1.15 } else { 1.0 });
            let t = format!("{} %", (f * 100.0).round());
            let tw = p.width_k(&t, 11.0 * s, 0) / s;
            p.text_k(&mut pm, &t, (wf - pad - tw) * s, vmid * s, 11.0 * s, sub, 0);
            hits.push((vx, vmid - 12.0, vw, 24.0, Hit::Volume));
        }
        None => Painter::pill_plain(&mut pm, vx * s, (vmid - 2.0) * s, vw * s, 4.0 * s, 2.0 * s, alpha(highest, 0.6)),
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    // (#62: one height whatever plays, everything inside it, the lines the card's width)
    #[test]
    fn parts_fit() {
        for pad in [16.0, 22.0, 30.0] {
            let l = lay_with(pad);
            assert!(l.vol.1 + 14.0 <= l.h - pad + 0.5, "the volume inside");
            assert!(l.seek.0 + l.seek.2 <= W as f32 - pad + 0.01);
            assert!(l.vol.0 + l.vol.2 < W as f32 - pad - 30.0, "room for the percent");
            assert!(l.seek.1 - 12.0 > pad + COVER, "the seek line under the cover");
            assert!(l.ctl - 26.0 > l.seek.1 + 18.0, "the buttons under the times");
        }
    }

    // (the title on two lines before it's cut, #62)
    #[test]
    fn titles_on_two_lines() {
        let w = |t: &str| t.chars().count() as f32;
        assert_eq!(wrap2("Short", 10.0, w), ("Short".into(), None));
        assert_eq!(wrap2("Watch Love Stage!! - AniWave", 20.0, w), ("Watch Love Stage!! -".into(), Some("AniWave".into())));
        assert_eq!(wrap2("Supercalifragilistic", 8.0, w), ("Supercal".into(), Some("ifragilistic".into())));
        let (a, b) = wrap2("one two three four five six seven", 9.0, w);
        assert_eq!(a, "one two");
        assert_eq!(b.as_deref(), Some("three four five six seven"), "the rest cut by the caller");
    }

    #[test]
    fn dragging_and_repeat() {
        let line = (20.0, 0.0, 200.0);
        assert_eq!(frac_at(20.0, line), 0.0);
        assert_eq!(frac_at(120.0, line), 0.5);
        assert_eq!(frac_at(500.0, line), 1.0);
        assert_eq!(frac_at(-5.0, line), 0.0);
        assert_eq!(next_loop("None"), "Playlist");
        assert_eq!(next_loop("Playlist"), "Track");
        assert_eq!(next_loop("Track"), "None");
    }
}
