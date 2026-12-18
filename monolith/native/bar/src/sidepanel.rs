//! The side panel (Mod+V, `monolith msg toggle sidebar`): a tall card in from the screen's right
//! edge with the time and date, the weather, this month, the song playing (while there is one)
//! and under them the notifications (notelist.rs, the bell's list drawn without its own card:
//! the same cards, swipes, Do not disturb and Clear). The weather, the calendar and the song are
//! the desktop widgets' own faces (widgets.rs), drawn here in its card.
//!
//! main.rs keeps its window (the bell list's window, `side` set) and draws it: the top part is
//! made once and kept until something on it changes (the minute, the song, the weather).

use tiny_skia::PixmapMut;

use crate::draw::Painter;
use crate::notelist::Hit;

/// as wide as the bell's list, so its cards are the same
pub const W: u32 = crate::notelist::W;
/// the margin: 12.0, more as Roundness makes the window's corners cut in (what's inside stays
/// clear of the curve; the window grows by it, what's inside keeps its size)
fn pad() -> f32 { crate::draw::pad_in(24.0, 2000.0, 2000.0, 12.0) }
const GAP: f32 = 10.0;
const HEAD: f32 = 58.0;
const WEATHER_H: f32 = 132.0;
const CAL_H: f32 = 226.0;
const SONG_H: f32 = 132.0;
/// its corners
pub const R: f32 = 24.0;

/// where its parts go (logical, in its card): (y, h) of the weather, the calendar, the song (h 0:
/// none playing) and where the notifications start
pub struct Lay { pub weather: (f32, f32), pub cal: (f32, f32), pub song: (f32, f32), pub list: f32 }

pub fn lay(song: bool) -> Lay {
    let mut y = pad() + HEAD + GAP;
    let weather = (y, WEATHER_H);
    y += WEATHER_H + GAP;
    let cal = (y, CAL_H);
    y += CAL_H + GAP;
    let song = if song { let r = (y, SONG_H); y += SONG_H + GAP; r } else { (y, 0.0) };
    // (the list's own padding takes over from here)
    Lay { weather, cal, song, list: y - pad() }
}

/// what the top part shows, to know when it must be made again
pub fn top_key(m: &crate::widgets::Media, art: Option<&tiny_skia::Pixmap>, weather: Option<&crate::desk::Weather>, hover: Option<&Hit>, s: f32, w: u32) -> String {
    let (hms, _, _) = crate::stats::clock_parts();
    let d = crate::wfaces::today();
    let wt = weather.map_or(String::new(), |w| format!("{}|{}|{}", w.temp, w.code, w.day));
    let song_at = if m.title.is_empty() { 0 } else { m.pos as i64 };
    let hv = match hover { Some(Hit::Media(b)) => *b as i32, _ => -1 };
    format!("{}:{}|{}.{}.{}|{}|{}|{}|{}|{}|{:?}|{wt}|{hv}|{s}|{w}|{}", hms.0, hms.1, d.mday, d.mon, d.year, m.title, m.artist, m.playing, song_at, m.len as i64,
        art.map(|a| a.data().as_ptr() as usize), crate::settings::get("bar.clock.hour12").as_bool().unwrap_or(false))
}

fn widget(kind: &str, face: &str, w: f32, h: f32) -> crate::widgets::Spec {
    crate::widgets::Spec { id: format!("side-{kind}"), kind: kind.into(), face: face.into(), screen: String::new(), x: 0.0, y: 0.0, w: w as u32, h: h as u32,
        opts: serde_json::json!({ "background": "clear", "showBars": false }), dh: 0.0 }
}

thread_local! {
    /// the faces as last made (what they showed, the picture, its buttons), by kind; and the
    /// card's own background (what it was made for, its bytes). Kept so the cards over them can
    /// be drawn again every frame: in Fluid they're jelly under the pointer
    static FACES: std::cell::RefCell<std::collections::HashMap<&'static str, (String, tiny_skia::Pixmap, Vec<(f32, f32, f32, f32, u8)>)>> = std::cell::RefCell::new(Default::default());
    static BACK: std::cell::RefCell<Option<(String, Vec<u8>)>> = const { std::cell::RefCell::new(None) };
}

/// one of the desktop widgets' faces, made at its size and laid on the panel at (x, y) (logical);
/// its buttons (logical, in the panel). Its card is the menu's own, drawn here as the
/// notifications' cards are (so it's the style's: Fluid's blob, Liquid glass's pane, a
/// material's grain), the face over it with no card of its own: a desktop widget's outlined
/// card looked the same in every style. The face is made again only when what it shows changed
/// (`key`); the card under it is drawn every time
#[allow(clippy::too_many_arguments)]
fn part(p: &mut Painter, pm: &mut PixmapMut, s: f32, kind: &'static str, face: &str, x: f32, y: f32, w: f32, h: f32, ctx: &crate::widgets::Ctx, key: &str) -> Vec<(f32, f32, f32, f32, u8)> {
    Painter::pill(pm, x * s, y * s, w * s, h * s, 16.0 * s, p.colors.m("surface_container_high", (26, 26, 26), 1.0));
    let (pw, ph) = ((w * s).round() as u32, (h * s).round() as u32);
    FACES.with(|f| {
        let mut f = f.borrow_mut();
        if f.get(kind).is_none_or(|e| e.0 != key || e.1.width() != pw.max(1) || e.1.height() != ph.max(1)) {
            let Some(mut pic) = tiny_skia::Pixmap::new(pw.max(1), ph.max(1)) else { return Vec::new() };
            let hits = crate::digitfade::scoped((kind == "clock").then(|| crate::digitfade::panel(0)), || crate::widgets::paint(p, pic.data_mut(), pw, ph, s, &widget(kind, face, w, h), ctx));
            f.insert(kind, (key.to_string(), pic, hits));
        }
        let Some((_, pic, hits)) = f.get(kind) else { return Vec::new() };
        crate::draw::blit_over(pm, pic, (x * s).round() as i32, (y * s).round() as i32, None);
        hits.iter().map(|&(bx, by, bw, bh, b)| (x + bx, y + by, bw, bh, b)).collect()
    })
}

/// the card and its top part (the time, the weather, the calendar, the song) on a canvas `w` × `h`
/// px; the song's buttons (logical). `key`: what the faces show (top_key), to make them again
/// only when it changes
pub fn paint_top(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, ctx: &crate::widgets::Ctx, key: &str) -> Vec<(f32, f32, f32, f32, Hit)> {
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::draw::blobs_scroll();
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    // the card: the island's fill, the style's edge (as the bell's list) and the style's own
    // background (Fluid's waves, the lava, a material): made once for a look, copied after
    let lk = crate::draw::look();
    let back_key = format!("{w} {h} {s} {:?} {:?} {} {} {} {} {} {} {}", p.colors.accent, p.colors.drop_fill(), crate::draw::style_now()["id"].as_str().unwrap_or(""),
        crate::finish::glass_stamp(), crate::finish::waves_on(), crate::finish::knit_on(), crate::finish::menu_weather(), lk.material, crate::draw::radius()) + &crate::joined::stamp();
    let made = BACK.with(|b| { let b = b.borrow(); match b.as_ref() { Some((k, bytes)) if *k == back_key && bytes.len() == canvas.len() => { canvas.copy_from_slice(bytes); true } _ => false } });
    if !made {
        canvas.fill(0);
        let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
        let edge = { let mut c = p.colors.accent; c.set_alpha(c.alpha() * 0.5); c };
        // (out of the Frame's frame: in its colour, square and with no rim where they meet)
        if !crate::joined::lay(&mut pm) { Painter::outlined(&mut pm, 0.0, 0.0, wf * s, hf * s, R * s, p.colors.drop_fill(), s, crate::draw::rim(edge, p.colors.drop_fill())); }
        let (bx, by, bw, bh) = crate::joined::boxed(s, s, (wf - 2.0) * s, (hf - 2.0) * s, (R - 1.0) * s);
        crate::finish::panel(&mut pm, bx, by, bw, bh, (R - 1.0) * s, s, p.colors.accent);
        crate::finish::glass_pane(&mut pm, bx, by, bw, bh, (R - 1.0) * s);
        crate::finish::lava(&mut pm, bx, by, bw, bh, p.colors.accent, 0.0);
        crate::finish::waves(&mut pm, bx, by, bw, bh, p.colors.accent, 0.0, 0.8);
        BACK.with(|b| *b.borrow_mut() = Some((back_key, canvas.to_vec())));
    }
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    // the time and the date
    let ((hh, mm, _), _, _) = crate::stats::clock_parts();
    let h12 = crate::settings::get("bar.clock.hour12").as_bool().unwrap_or(false);
    let time = if h12 { format!("{}:{mm:02} {}", if hh % 12 == 0 { 12 } else { hh % 12 }, if hh < 12 { "AM" } else { "PM" }) } else { format!("{hh:02}:{mm:02}") };
    let d = crate::wfaces::today();
    let date = format!("{}, {} {} {}", crate::wfaces::day(d.wday), d.mday, crate::wfaces::month(d.mon), d.year);
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    p.text_k(&mut pm, &time, (pad() + 6.0) * s, (pad() + 18.0) * s, 30.0 * s, text, 5);
    p.text_k(&mut pm, &date, (pad() + 7.0) * s, (pad() + 46.0) * s, 13.0 * s, sub, 0);
    // the weather, this month, the song
    let l = lay(!ctx.media.title.is_empty());
    let cw = wf - 2.0 * pad();
    part(p, &mut pm, s, "weather", "full", pad(), l.weather.0, cw, l.weather.1, ctx, key);
    part(p, &mut pm, s, "calendar", "month", pad(), l.cal.0, cw, l.cal.1, ctx, key);
    let mut hits = Vec::new();
    if l.song.1 > 0.0 {
        for (bx, by, bw, bh, b) in part(p, &mut pm, s, "media", "card", pad(), l.song.0, cw, l.song.1, ctx, key) {
            if matches!(b, crate::faces::PREV | crate::faces::PLAY | crate::faces::NEXT) { hits.push((bx, by, bw, bh, Hit::Media(b))); }
        }
    }
    hits
}

#[cfg(test)]
mod lay_test {
    #[test]
    fn the_list_starts_under_what_shows() {
        let (a, b) = (super::lay(false), super::lay(true));
        assert!(a.cal.0 > a.weather.0 + a.weather.1 && a.list + super::pad() >= a.cal.0 + a.cal.1);
        assert_eq!(a.song.1, 0.0);
        assert!(b.list > a.list + 100.0 && b.list + super::pad() >= b.song.0 + b.song.1);
    }
}
