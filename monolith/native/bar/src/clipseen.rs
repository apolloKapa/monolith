//! Your newest clips on the Clips page of Settings: a picture of each, and with the pointer on one
//! it plays there, without its sound (clipplay.rs, the clips window's own player). A click opens it
//! in that window.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tiny_skia::{Color, FilterQuality, Mask, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::clipplay::{Player, Said};
use crate::clips::{self, Clip};
use crate::draw::Painter;

/// how many are shown
const MOST: usize = 4;
/// how long the pointer rests on one before it plays
const REST: Duration = Duration::from_millis(220);

struct Seen { clip: Clip, pic: Option<Pixmap> }
struct List { seen: Vec<Seen>, dir: PathBuf, looked: Option<Instant>, busy: bool }
static LIST: Mutex<List> = Mutex::new(List { seen: Vec::new(), dir: PathBuf::new(), looked: None, busy: false });

struct Play { path: PathBuf, turn: u64, player: Player, t: f64, long: f64, at: Option<Instant> }
static PLAY: Mutex<Option<Play>> = Mutex::new(None);
/// one that couldn't be played: none is tried again until the page is opened anew
static BROKEN: Mutex<bool> = Mutex::new(false);
/// asks for the page to be drawn again, and nothing else (a picture came: no setting changed)
pub static DRAW: std::sync::OnceLock<calloop::channel::Sender<()>> = std::sync::OnceLock::new();
static TURN: AtomicU64 = AtomicU64::new(0);
/// when the page was last drawn: it's gone when that's a while ago, and so is what plays
static DRAWN: Mutex<Option<Instant>> = Mutex::new(None);

/// the folder looked at again, now and then while the page is there: on a thread, and the page is
/// drawn again only when something is new
fn look(dir: PathBuf) {
    {
        let Ok(mut l) = LIST.lock() else { return };
        if l.busy || (l.dir == dir && l.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(3))) { return; }
        l.busy = true;
    }
    std::thread::spawn(move || {
        let mut now = clips::list(&dir);
        now.sort_by_key(|c| std::cmp::Reverse(c.at));
        now.truncate(MOST);
        let (mut new, mut changed) = (Vec::new(), false);
        if let Ok(mut l) = LIST.lock() {
            let mut old = std::mem::take(&mut l.seen);
            changed = l.looked.is_none() || l.dir != dir || old.len() != now.len();
            for mut c in now {
                let was = old.iter().position(|o| o.clip.path == c.path && o.clip.at == c.at && o.clip.bytes == c.bytes).map(|i| old.swap_remove(i));
                match was {
                    Some(o) => { c.info = o.clip.info; l.seen.push(Seen { clip: c, pic: o.pic }); }
                    None => { changed = true; new.push(c.clone()); l.seen.push(Seen { clip: c, pic: None }); }
                }
            }
            (l.dir, l.looked, l.busy) = (dir, Some(Instant::now()), false);
        }
        if changed { crate::pages::redraw_listed(); }
        for c in new {
            let (info, pic) = clips::look(&c);
            // (the menus' pixels are blue first)
            let pic = pic.map(|mut q| { for p in q.data_mut().chunks_exact_mut(4) { p.swap(0, 2); } q });
            if let Ok(mut l) = LIST.lock() { if let Some(s) = l.seen.iter_mut().find(|s| s.clip.path == c.path) { s.clip.info = info; s.pic = pic; } }
            crate::pages::redraw_listed();
        }
    });
}

/// one starts to play, `w`×`h` pixels
fn start(c: &Clip, w: u32, h: u32) {
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    let player = Player::start(move |s| {
        // (the page went: nothing is left playing behind it)
        let gone = DRAWN.lock().is_ok_and(|d| d.is_none_or(|d| d.elapsed() > Duration::from_millis(1500)));
        let Ok(mut p) = PLAY.lock() else { return };
        let Some(q) = p.as_mut().filter(|q| q.turn == turn) else { return };
        let mut fresh = false;
        match s {
            Said::Pic(a, b, c) => { q.player.pic = Some((a, b, c)); fresh = true; }
            Said::At { t, long, ended, .. } => { (q.t, q.long) = (t, long); if ended { q.player.say("seek 0"); } }
            Said::Err(_) | Said::Gone => { if let Ok(mut b) = BROKEN.lock() { *b = true; } fresh = true; q.long = -1.0; }
        }
        let over = if gone || q.long < 0.0 { p.take() } else { None };
        // (thirty a second is plenty for a picture this small, and it's the whole page that's drawn)
        let draw = fresh && (over.is_some() || p.as_mut().is_some_and(|q| { let due = q.at.is_none_or(|a| a.elapsed() > Duration::from_millis(30)); if due { q.at = Some(Instant::now()); } due }));
        drop(p);
        drop(over);
        if draw && !gone { if let Some(tx) = DRAW.get() { let _ = tx.send(()); } }
    });
    let Some(mut player) = player else { if let Ok(mut b) = BROKEN.lock() { *b = true; } return };
    player.say(&format!("size {w} {h}"));
    player.say("volume 0");
    player.say(&format!("load {}", c.path.display()));
    player.say("pause 0");
    let was = PLAY.lock().ok().and_then(|mut p| p.replace(Play { path: c.path.clone(), turn, player, t: 0.0, long: 0.0, at: None }));
    drop(was);
}
/// nothing plays any more (the pointer left, the page was left)
pub fn stop() { let was = PLAY.lock().ok().and_then(|mut p| p.take()); drop(was); }

/// `src` over all of a picture `w`×`h` with round corners
fn cut(src: tiny_skia::PixmapRef, w: u32, h: u32, r: f32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w.max(1), h.max(1))?;
    let k = (w as f32 / src.width() as f32).max(h as f32 / src.height() as f32);
    let (dx, dy) = ((w as f32 - src.width() as f32 * k) / 2.0, (h as f32 - src.height() as f32 * k) / 2.0);
    out.draw_pixmap(0, 0, src, &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(k, k).post_translate(dx, dy), None);
    if r > 0.5 { let mut m = Mask::new(w.max(1), h.max(1))?; crate::faces::round_mask(&mut m, 0.0, 0.0, w as f32, h as f32, r); out.apply_mask(&m); }
    Some(out)
}

/// how big the video itself is drawn to fill a card `w`×`h` (its sides cut off by `cut`)
fn filling(c: &Clip, w: u32, h: u32) -> (u32, u32) {
    let (iw, ih) = c.info.map_or((16.0, 9.0), |i| (i.w.max(1) as f32, i.h.max(1) as f32));
    let k = (w as f32 / iw).max(h as f32 / ih);
    // (even: the player's pictures come in pairs of rows)
    ((((iw * k).ceil() as u32 + 1) & !1).min(crate::clipplay::MOST.0 as u32), (((ih * k).ceil() as u32 + 1) & !1).min(crate::clipplay::MOST.1 as u32))
}

/// the cards on the page; how tall they are
#[allow(clippy::too_many_arguments)]
pub fn cards(p: &mut Painter, pm: Option<&mut PixmapMut>, x: f32, y: f32, w: f32, s: f32, st: &mut crate::prefs::Prefs, hits: &mut Vec<(f32, f32, f32, f32, crate::prefs::Hit)>) -> f32 {
    use crate::prefs::Hit;
    const GAP: f32 = 10.0;
    const WORDS: f32 = 48.0;
    let n = if w < 640.0 { 2 } else { MOST };
    let cw = (w - GAP * (n as f32 - 1.0)) / n as f32;
    let ih = (cw * 9.0 / 16.0).round();
    look(clips::folder(&st.v));
    let Ok(l) = LIST.lock() else { return 0.0 };
    if l.seen.is_empty() {
        // (not looked yet: nothing said, so nothing blinks)
        const H: f32 = 56.0;
        let Some(pm) = pm else { return H };
        let (_, high, _, _, sub, _) = crate::pages::tones(p);
        crate::prefs::boxed(pm, x, y, w, H, 14.0, crate::prefrail::card(p, high), 0.0, high, s);
        if l.looked.is_some() {
            crate::cc::glyph_f(p, pm, "movie", x + 30.0, y + H / 2.0, 22.0, sub, s, false);
            let t = p.fit(crate::i18n::tr("No clips yet. The ones you save show here, and play when you point at them"), 11.5 * s, 0, (w - 72.0) * s);
            p.text_k(pm, &t, (x + 58.0) * s, (y + H / 2.0) * s, 11.5 * s, sub, 0);
        }
        return H;
    }
    let rows = l.seen.len().div_ceil(n) as f32;
    let all = rows * (ih + WORDS + GAP) - GAP;
    let Some(pm) = pm else { return all };
    if let Ok(mut d) = DRAWN.lock() { if d.is_none_or(|d| d.elapsed() > Duration::from_secs(3)) { if let Ok(mut b) = BROKEN.lock() { *b = false; } } *d = Some(Instant::now()); }
    let (_, high, highest, text, sub, accent) = crate::pages::tones(p);
    thread_local! { static ON: std::cell::RefCell<Option<(PathBuf, Instant)>> = const { std::cell::RefCell::new(None) }; }
    let mut on: Option<usize> = None;
    let mut begin: Option<(usize, u32, u32)> = None;
    for (i, c) in l.seen.iter().enumerate() {
        let (cx, cy) = (x + (i % n) as f32 * (cw + GAP), y + (i / n) as f32 * (ih + WORDS + GAP));
        let hit = Hit::Set("act", crate::prefs::intern(&format!("clips.open:{}", c.clip.path.display())));
        let lit = st.hover.as_ref() == Some(&hit);
        crate::prefs::boxed(pm, cx, cy, cw, ih + WORDS, 14.0, if lit { crate::draw::lerp(high, highest, 0.7) } else { high }, 0.0, high, s);
        let (gw, gh) = ((cw * s).round() as u32, (ih * s).round() as u32);
        let r = crate::draw::drawn_corner(14.0 * s, gw as f32, (ih + WORDS) * s).min(gh as f32 / 2.0);
        let at = ((cx * s).round() as i32, (cy * s).round() as i32);
        let mut live = None;
        if lit {
            on = Some(i);
            let since = ON.with(|o| { let mut o = o.borrow_mut(); if o.as_ref().is_none_or(|o| o.0 != c.clip.path) { *o = Some((c.clip.path.clone(), Instant::now())); } o.as_ref().map(|o| o.1) });
            if let Ok(q) = PLAY.lock() {
                match q.as_ref().filter(|q| q.path == c.clip.path) {
                    Some(q) => live = q.player.picture().and_then(|(px, a, b)| tiny_skia::PixmapRef::from_bytes(px, a as u32, b as u32)).and_then(|q| solid(q, gw, gh, r)).map(|m| (m, q.t, q.long)),
                    None if BROKEN.lock().is_ok_and(|b| *b) => {}
                    None if since.is_some_and(|t| t.elapsed() >= REST) => { let (a, b) = filling(&c.clip, gw, gh); begin = Some((i, a, b)); }
                    None => st.motion.moving = true,
                }
            }
        }
        let still = if live.is_none() { c.pic.as_ref().and_then(|q| cut(q.as_ref(), gw, gh, r)) } else { None };
        match live.as_ref().map(|q| &q.0).or(still.as_ref()) {
            Some(q) => crate::draw::blit_over(pm, q, at.0, at.1, None),
            None => crate::cc::glyph_f(p, pm, "movie", cx + cw / 2.0, cy + ih / 2.0, 30.0, sub, s, false),
        }
        let badge = |p: &mut Painter, pm: &mut PixmapMut, t: &str| {
            let lw = p.width_k(t, 11.0 * s, 5) / s;
            crate::draw::exact(|| Painter::pill(pm, (cx + cw - lw - 20.0) * s, (cy + ih - 27.0) * s, (lw + 12.0) * s, 19.0 * s, 6.0 * s, Color::from_rgba8(0, 0, 0, 170)));
            p.text_k(pm, t, (cx + cw - lw - 14.0) * s, (cy + ih - 17.5) * s, 11.0 * s, Color::WHITE, 5);
        };
        match (&live, c.clip.info) {
            (Some((_, t, long)), _) if *long > 0.0 => {
                badge(p, pm, &clips::clock((long - t).max(0.0), false));
                let k = (t / long).clamp(0.0, 1.0) as f32;
                crate::draw::exact(|| { Painter::pill(pm, (cx + 10.0) * s, (cy + ih - 6.0) * s, (cw - 20.0) * s, 3.0 * s, 1.5 * s, Color::from_rgba8(255, 255, 255, 70)); Painter::pill(pm, (cx + 10.0) * s, (cy + ih - 6.0) * s, ((cw - 20.0) * k).max(3.0) * s, 3.0 * s, 1.5 * s, accent); });
            }
            (_, Some(i)) => badge(p, pm, &clips::clock(i.secs, false)),
            _ => {}
        }
        if live.is_none() && still.is_some() {
            let (mx, my) = (cx + cw / 2.0, cy + ih / 2.0);
            crate::draw::exact(|| Painter::pill(pm, (mx - 19.0) * s, (my - 19.0) * s, 38.0 * s, 38.0 * s, 19.0 * s, Color::from_rgba8(0, 0, 0, if lit { 170 } else { 110 })));
            crate::cc::glyph_f(p, pm, "play_arrow", mx, my, 23.0, Color::WHITE, s, true);
        }
        let inset = 12.0f32;
        let t = p.fit(&c.clip.name, 12.5 * s, 5, (cw - 2.0 * inset) * s);
        p.text_k(pm, &t, (cx + inset) * s, (cy + ih + 17.0) * s, 12.5 * s, text, 5);
        let under = if lit && BROKEN.lock().is_ok_and(|b| *b) { crate::i18n::tr("It can't play here: is mpv installed?").to_string() } else { crate::clippage::when(c.clip.at) };
        let t = p.fit(&under, 11.0 * s, 0, (cw - 2.0 * inset) * s);
        p.text_k(pm, &t, (cx + inset) * s, (cy + ih + 34.0) * s, 11.0 * s, sub, 0);
        hits.push((cx, cy, cw, ih + WORDS, hit));
    }
    if on.is_none() { ON.with(|o| *o.borrow_mut() = None); stop(); }
    if let Some((i, a, b)) = begin { let c = l.seen[i].clip.clone(); drop(l); start(&c, a, b); }
    all
}

/// the player's picture has no see-through part of its own, only an empty fourth byte
fn solid(q: tiny_skia::PixmapRef, w: u32, h: u32, r: f32) -> Option<Pixmap> {
    let mut whole = q.to_owned();
    for p in whole.data_mut().chunks_exact_mut(4) { p[3] = 255; }
    cut(whole.as_ref(), w, h, r)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clip(w: u32, h: u32) -> Clip { Clip { path: "/x/a.mp4".into(), name: "a".into(), at: 1, bytes: 1, info: Some(clips::Info { secs: 5.0, w, h, sound: true, fps: 60.0, tracks: 1 }), note: Default::default() } }

    /// a video of any shape fills its card, and what's cut off is cut off evenly
    #[test]
    fn it_fills_the_card() {
        for (w, h) in [(2560, 1440), (1080, 1920), (3440, 1440), (640, 480)] {
            let (a, b) = filling(&clip(w, h), 250, 141);
            assert!(a >= 250 && b >= 141 && (a <= 254 || b <= 145) && a % 2 == 0 && b % 2 == 0, "{w}x{h}: {a}x{b}");
        }
        let mut src = Pixmap::new(400, 100).unwrap();
        src.fill(Color::WHITE);
        let c = cut(src.as_ref(), 100, 60, 10.0).unwrap();
        assert_eq!(c.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(c.pixel(50, 30).unwrap().alpha(), 255);
        assert_eq!(c.pixel(99, 30).unwrap().alpha(), 255);
    }
}
