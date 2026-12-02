//! Typed text that moves. A letter typed rises into its place and grows to its size, one taken
//! out lifts off and fades, several at once (a paste) follow one another, and the caret glides to
//! where the text ends instead of jumping there. Every field asks for its text by name each time
//! it's drawn (as draw::Motion's values are); what's still on its way keeps `moving()` true, and
//! the window with the keyboard is drawn again with each frame until it's settled (main.rs:
//! typing_kick). With animations off the text is simply drawn.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use tiny_skia::{Color, PixmapMut};

use crate::draw::{self, Painter, Tween};

/// a letter arriving, one leaving, the caret's glide, the hint's fade (ms at speed 1)
const IN_MS: f32 = 320.0;
const OUT_MS: f32 = 170.0;
const CARET_MS: f32 = 160.0;
const HINT_MS: f32 = 140.0;
/// letters that came together: each this long after the one before (the whole of it capped)
const STAGGER: f32 = 0.018;

struct Field {
    /// the text, each letter with when it arrives
    chars: Vec<(char, Instant)>,
    /// letters taken out, still fading: which, where it was (from the text's start), since when
    ghosts: Vec<(char, f32, Instant)>,
    /// the caret, from the text's start
    caret: Tween,
    seen: Instant,
    /// empty or not, and since when (the hint fades by it)
    empty: bool, flip: Instant,
}

impl Field {
    /// a field as it's found: its text there already, nothing moving
    fn at(s: &str, width: f32, now: Instant) -> Field {
        let long_ago = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        Field { chars: s.chars().map(|c| (c, long_ago)).collect(), ghosts: Vec::new(), caret: Tween::at(width), seen: now, empty: s.is_empty(), flip: long_ago }
    }
}

thread_local! {
    static FIELDS: RefCell<HashMap<u64, Field>> = RefCell::new(HashMap::new());
    static BUSY: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// something typed is still on its way: another frame is wanted
pub fn moving() -> bool { BUSY.with(|b| b.get().is_some_and(|t| Instant::now() < t)) }

fn busy_for(secs: f32) {
    let t = Instant::now() + Duration::from_secs_f32(secs.max(0.0));
    BUSY.with(|b| if b.get().is_none_or(|o| o < t) { b.set(Some(t)); });
}

/// a colour, `a` of the way to see-through
pub fn faded(c: Color, a: f32) -> Color { Color::from_rgba(c.red(), c.green(), c.blue(), c.alpha() * a.clamp(0.0, 1.0)).unwrap_or(c) }

/// how much of a field's hint shows (1: all of it): it fades out as the first letter comes and
/// back in when the last one goes
pub fn hint(id: u64, empty: bool) -> f32 {
    let secs = draw::ms(HINT_MS);
    if secs <= 0.0 { return empty as u8 as f32; }
    FIELDS.with(|m| m.borrow().get(&id).map_or(empty as u8 as f32, |f| {
        let t = (f.flip.elapsed().as_secs_f32() / secs).min(1.0);
        if f.empty { t } else { 1.0 - t }
    }))
}

/// what changed between two texts: how many letters at the start stayed
fn kept(old: &[(char, Instant)], new: &[char]) -> usize { old.iter().zip(new).take_while(|(a, b)| a.0 == **b).count() }

impl Painter {
    /// the text of the field `id`, its letters arriving and leaving as they're typed; where its
    /// caret is right now (gliding to the text's end)
    #[allow(clippy::too_many_arguments)]
    pub fn typed(&mut self, pm: &mut PixmapMut, id: u64, s: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
        let width = self.width_k(s, px, k);
        let (t_in, t_out) = (draw::ms(IN_MS), draw::ms(OUT_MS));
        // (animations off, or emoji in their own colours: as it is)
        if t_in <= 0.0 || k == 2 {
            FIELDS.with(|m| m.borrow_mut().remove(&id));
            self.text_k(pm, s, x, mid, px, col, k);
            return x + width;
        }
        let now = Instant::now();
        let mut f = FIELDS.with(|m| m.borrow_mut().remove(&id)).unwrap_or_else(|| Field::at(s, width, now));
        let new: Vec<char> = s.chars().collect();
        if f.chars.len() != new.len() || kept(&f.chars, &new) != new.len() {
            let pre = kept(&f.chars, &new);
            // (a field not drawn in a while whose text is another one altogether, a menu opened
            // again say, or a whole page of text at once: it's simply there)
            let stale = f.seen.elapsed() > Duration::from_millis(1200) && (new.is_empty() || pre == 0);
            if stale || new.len() > pre + 48 {
                f = Field::at(s, width, now);
            } else {
                let mut gx: f32 = f.chars[..pre].iter().map(|c| self.advance(c.0, px, k)).sum();
                for i in pre..f.chars.len() {
                    let ch = f.chars[i].0;
                    if f.ghosts.len() < 48 { f.ghosts.push((ch, gx, now)); }
                    gx += self.advance(ch, px, k);
                }
                f.chars.truncate(pre);
                for (i, &ch) in new[pre..].iter().enumerate() {
                    f.chars.push((ch, now + Duration::from_secs_f32((i as f32 * STAGGER).min(0.25) * t_in / (IN_MS / 1000.0))));
                }
                if f.empty != new.is_empty() { f.empty = new.is_empty(); f.flip = now; }
            }
        }
        f.seen = now;
        f.caret.go(width, draw::ms(CARET_MS), draw::OUT_CUBIC);

        let mut busy = 0f32;
        // the letters taken out: lifting off, shrinking, fading
        f.ghosts.retain(|g| g.2.elapsed().as_secs_f32() < t_out);
        for &(ch, off, at) in &f.ghosts {
            let t = at.elapsed().as_secs_f32() / t_out;
            self.glyph_moved(pm, ch, x + off, mid, px, col, k, 1.0 - 0.4 * t * t, -px * 0.45 * t * t, (1.0 - t) * (1.0 - t));
            busy = busy.max(t_out * (1.0 - t));
        }
        // the text: what has settled drawn as text is, a letter on its way by itself
        let (mut cx, mut run, mut run_x) = (x, String::new(), x);
        for &(ch, born) in &f.chars {
            let adv = self.advance(ch, px, k);
            let age = now.saturating_duration_since(born).as_secs_f32();
            if born <= now && age >= t_in {
                if run.is_empty() { run_x = cx; }
                run.push(ch);
            } else {
                if !run.is_empty() { self.text_k(pm, &run, run_x, mid, px, col, k); run.clear(); }
                if born <= now {
                    // (up from below and out to its size, a little past both and back; seen at once)
                    let e = draw::curve(draw::OUT_BACK, age / t_in);
                    let a = (age / draw::ms(110.0).max(1e-4)).min(1.0);
                    self.glyph_moved(pm, ch, cx, mid, px, col, k, 0.5 + 0.5 * e, px * 0.6 * (1.0 - e), a);
                }
                busy = busy.max(born.saturating_duration_since(now).as_secs_f32() + t_in - age);
            }
            cx += adv;
        }
        if !run.is_empty() { self.text_k(pm, &run, run_x, mid, px, col, k); }
        if f.caret.moving() { busy = busy.max(0.05); }
        let hint_left = draw::ms(HINT_MS) - f.flip.elapsed().as_secs_f32();
        if hint_left > 0.0 { busy = busy.max(hint_left); }
        if busy > 0.0 { busy_for(busy + 0.04); }
        let caret = x + f.caret.now();
        FIELDS.with(|m| {
            let mut m = m.borrow_mut();
            // (fields long gone: forgotten)
            if m.len() > 64 { m.retain(|_, f| f.seen.elapsed() < Duration::from_secs(120)); }
            m.insert(id, f);
        });
        caret
    }

    /// how far a letter moves the pen on
    fn advance(&mut self, ch: char, px: f32, k: u8) -> f32 { self.glyph_k(ch, px, k).map_or(0.0, |(m, _)| m.advance_width) }

    /// one letter of a text at `x`, at `scale` about its own middle, `dy` lower, `alpha` of itself.
    /// At scale 1 with no offset it falls exactly where text_k draws it.
    #[allow(clippy::too_many_arguments)]
    fn glyph_moved(&mut self, pm: &mut PixmapMut, ch: char, x: f32, mid: f32, px: f32, col: Color, k: u8, scale: f32, dy: f32, alpha: f32) {
        if alpha <= 0.003 || scale <= 0.01 { return; }
        let (asc, desc) = self.metrics(px, k);
        let base = (mid + (asc + desc) / 2.0).round();
        let Some((m, bmp)) = self.glyph_k(ch, px, k).map(|(m, b)| (*m, b.clone())) else { return };
        if m.width == 0 || m.height == 0 { return; }
        // (where it rests, on whole pixels as text_k has it)
        let gx = (x + m.xmin as f32).round();
        let gy = (base - m.height as f32 - m.ymin as f32).round();
        let (gw, gh) = (m.width as f32, m.height as f32);
        // (scaled about the middle of its own picture across, the text's middle line down)
        let x0 = gx + gw / 2.0 - gw * scale / 2.0;
        let y0 = mid + (gy - mid) * scale + dy;
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let cp = col.premultiply().to_color_u8();
        let src = [cp.red() as u32, cp.green() as u32, cp.blue() as u32, cp.alpha() as u32];
        let cov_at = |ix: i32, iy: i32| -> f32 { if ix < 0 || iy < 0 || ix >= m.width as i32 || iy >= m.height as i32 { 0.0 } else { bmp[iy as usize * m.width + ix as usize] as f32 } };
        let data = pm.data_mut();
        for py in (y0.floor() as i32).max(0)..((y0 + gh * scale).ceil() as i32).min(h) {
            let sy = (py as f32 + 0.5 - y0) / scale - 0.5;
            let (iy, fy) = (sy.floor() as i32, sy - sy.floor());
            for pxx in (x0.floor() as i32).max(0)..((x0 + gw * scale).ceil() as i32).min(w) {
                let sx = (pxx as f32 + 0.5 - x0) / scale - 0.5;
                let (ix, fx) = (sx.floor() as i32, sx - sx.floor());
                let cov = (cov_at(ix, iy) * (1.0 - fx) + cov_at(ix + 1, iy) * fx) * (1.0 - fy) + (cov_at(ix, iy + 1) * (1.0 - fx) + cov_at(ix + 1, iy + 1) * fx) * fy;
                // (in whole steps, as text_k blends: at rest it's the same picture to the last bit)
                let c = (cov * alpha).round() as u32;
                if c == 0 { continue; }
                let a = c * src[3] / 255;
                let i = ((py * w + pxx) * 4) as usize;
                for j in 0..4 { data[i + j] = (src[j] * c / 255 + data[i + j] as u32 * (255 - a) / 255) as u8; }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> tiny_skia::Pixmap { tiny_skia::Pixmap::new(w, h).unwrap() }

    #[test]
    fn a_settled_letter_is_drawn_exactly_as_text_is() {
        let mut p = Painter::new();
        let col = Color::from_rgba8(230, 230, 230, 255);
        let (mut a, mut b) = (canvas(120, 40), canvas(120, 40));
        p.text_k(&mut a.as_mut(), "g", 20.3, 20.0, 16.0, col, 0);
        p.glyph_moved(&mut b.as_mut(), 'g', 20.3, 20.0, 16.0, col, 0, 1.0, 0.0, 1.0);
        assert!(a.data().iter().any(|&v| v != 0), "the test font drew nothing");
        assert!(a.data() == b.data(), "a letter at rest differs from the text's own");
    }

    #[test]
    fn text_found_as_it_is_does_not_move_and_typing_does() {
        let mut p = Painter::new();
        let col = Color::from_rgba8(230, 230, 230, 255);
        let id = draw::mid("typed-test", 1);
        let (mut plain, mut first) = (canvas(200, 40), canvas(200, 40));
        let end = p.text_k(&mut plain.as_mut(), "abc", 10.0, 20.0, 16.0, col, 0);
        // (a field seen for the first time: its text is there, the caret at its end)
        let caret = p.typed(&mut first.as_mut(), id, "abc", 10.0, 20.0, 16.0, col, 0);
        assert!(plain.data() == first.data());
        assert!((caret - end).abs() < 0.01);
        if draw::ms(IN_MS) <= 0.0 { return; }
        // (a letter typed: not all there at once, the caret not at the end yet, more frames wanted)
        let (mut plain, mut next) = (canvas(200, 40), canvas(200, 40));
        let end = p.text_k(&mut plain.as_mut(), "abcd", 10.0, 20.0, 16.0, col, 0);
        let caret = p.typed(&mut next.as_mut(), id, "abcd", 10.0, 20.0, 16.0, col, 0);
        assert!(plain.data() != next.data());
        assert!(caret < end);
        assert!(moving());
        assert_eq!(hint(id, false), 0.0);
        // (taken out again: it's still seen for a moment, leaving)
        let (mut plain, mut back) = (canvas(200, 40), canvas(200, 40));
        p.text_k(&mut plain.as_mut(), "abc", 10.0, 20.0, 16.0, col, 0);
        p.typed(&mut back.as_mut(), id, "abc", 10.0, 20.0, 16.0, col, 0);
        assert!(plain.data() != back.data());
    }

    #[test]
    fn what_stayed_is_counted_from_the_start() {
        let now = Instant::now();
        let old: Vec<(char, Instant)> = "fire".chars().map(|c| (c, now)).collect();
        assert_eq!(kept(&old, &"firefox".chars().collect::<Vec<_>>()), 4);
        assert_eq!(kept(&old, &"fir".chars().collect::<Vec<_>>()), 3);
        assert_eq!(kept(&old, &"wire".chars().collect::<Vec<_>>()), 0);
    }
}
