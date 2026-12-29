//! Card-less desktop widgets' ink. A widget with its card off draws its words straight on the
//! wallpaper in the theme's text colour: light text over a white wallpaper (a dark theme on a
//! bright picture), only its soft shadow to tell it apart. Here the wallpaper under it is looked
//! at, and when the theme's ink can't be read on it and the other ink (the palette's own inverse)
//! can, that one is used. Nothing changes where the theme's ink reads well enough, which is most
//! setups. The wallpaper is looked at once, coarsely, on a thread (a grid of its brightness as
//! the screen shows it, cropped as "fill" crops), never while drawing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// cells across and down the grid of a wallpaper's brightness
const GW: usize = 96;
const GH: usize = 54;

/// the wallpaper's brightness (relative luminance, 0…1) a cell, as a screen of this shape shows it
struct Grid { lum: Vec<f32> }

/// per wallpaper and screen shape: the grid, or None while it's made (or when it can't be)
static GRIDS: Mutex<Option<HashMap<String, Option<Grid>>>> = Mutex::new(None);
/// one more each time a grid is ready: widgets drawn before it are drawn again
pub static GEN: AtomicU64 = AtomicU64::new(0);

/// a screen's wallpaper (a still: a video's own still), as wall::path_for finds it, from the
/// settings already read (wall::path_for reads the file: 60 times a second under a Lumen clock)
pub fn wall_of(output: &str) -> Option<PathBuf> {
    // (the settings read last held, so a new read can't come back at its address and look the same)
    thread_local! { static LAST: std::cell::RefCell<Option<(String, std::sync::Arc<serde_json::Value>, Option<PathBuf>)>> = const { std::cell::RefCell::new(None) }; }
    let v = crate::settings::current();
    if let Some(p) = LAST.with(|l| l.borrow().as_ref().filter(|(o, a, _)| o == output && std::sync::Arc::ptr_eq(a, &v)).map(|(_, _, p)| p.clone())) { return p; }
    let p = crate::wall::path_for(output);
    LAST.with(|l| *l.borrow_mut() = Some((output.to_string(), v, p.clone())));
    p
}

fn key(path: &PathBuf, screen: (u32, u32)) -> String { format!("{}|{}x{}", path.display(), screen.0, screen.1) }

/// the darkest, the brightest and the middle one of what's under a box (shares of the screen: x, y,
/// w, h), as the 10th, the 90th and the 50th of a hundred: a few odd cells don't decide it. None
/// while not known
pub fn under(path: &PathBuf, screen: (u32, u32), (x, y, w, h): (f32, f32, f32, f32)) -> Option<(f32, f32, f32)> {
    let k = key(path, screen);
    let mut g = GRIDS.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    match map.get(&k) {
        Some(Some(grid)) => {
            let (c0, c1) = (((x * GW as f32).floor().max(0.0) as usize).min(GW - 1), ((x + w) * GW as f32).ceil().clamp(1.0, GW as f32) as usize);
            let (r0, r1) = (((y * GH as f32).floor().max(0.0) as usize).min(GH - 1), ((y + h) * GH as f32).ceil().clamp(1.0, GH as f32) as usize);
            let mut v: Vec<f32> = (r0..r1.max(r0 + 1)).flat_map(|r| (c0..c1.max(c0 + 1)).map(move |c| (r, c))).map(|(r, c)| grid.lum[r * GW + c]).collect();
            if v.is_empty() { return None; }
            v.sort_by(|a, b| a.total_cmp(b));
            let at = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
            Some((at(0.1), at(0.9), at(0.5)))
        }
        Some(None) => None,
        None => {
            // (a few wallpapers at most: the old ones go)
            if map.len() > 8 { map.clear(); }
            map.insert(k.clone(), None);
            let path = path.clone();
            std::thread::spawn(move || {
                let grid = make(&path, screen);
                let mut g = GRIDS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(grid) = grid { g.get_or_insert_with(HashMap::new).insert(k, Some(grid)); GEN.fetch_add(1, Ordering::Relaxed); }
            });
            None
        }
    }
}

/// the grid of a picture, cropped to the screen's shape from its middle as "fill" shows it
fn make(path: &PathBuf, screen: (u32, u32)) -> Option<Grid> {
    // (read only as big as the screen: the grid is of what the screen shows)
    let pm = crate::wall::decode_for(path, screen.0.max(1), screen.1.max(1))?;
    Some(grid_of(pm.data(), pm.width() as usize, pm.height() as usize, screen))
}

fn grid_of(px: &[u8], iw: usize, ih: usize, screen: (u32, u32)) -> Grid {
    let (sw, sh) = (screen.0.max(1) as f32, screen.1.max(1) as f32);
    // (the part of the picture the screen shows: its middle, the screen's shape)
    let scale = (sw / iw.max(1) as f32).max(sh / ih.max(1) as f32);
    let (vw, vh) = (sw / scale, sh / scale);
    let (ox, oy) = ((iw as f32 - vw) / 2.0, (ih as f32 - vh) / 2.0);
    let lin = |v: u8| { let c = v as f32 / 255.0; if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    let mut lum = vec![0.0f32; GW * GH];
    for r in 0..GH { for c in 0..GW {
        // (a few points in each cell, averaged)
        let mut sum = 0.0; let mut n = 0.0;
        for sy in 0..3 { for sx in 0..3 {
            let x = (ox + (c as f32 + (sx as f32 + 0.5) / 3.0) * vw / GW as f32) as usize;
            let y = (oy + (r as f32 + (sy as f32 + 0.5) / 3.0) * vh / GH as f32) as usize;
            if x >= iw || y >= ih { continue; }
            let i = (y * iw + x) * 4;
            let a = px[i + 3];
            if a == 0 { continue; }
            // (premultiplied: back to the colour)
            let un = |v: u8| ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
            sum += 0.2126 * lin(un(px[i])) + 0.7152 * lin(un(px[i + 1])) + 0.0722 * lin(un(px[i + 2]));
            n += 1.0;
        } }
        lum[r * GW + c] = if n > 0.0 { sum / n } else { 0.0 };
    } }
    Grid { lum }
}

/// the ink to draw with over wallpaper this bright (darkest, brightest): Some(the other one) only
/// when the theme's can't be read (under 3:1 against some of it, large text's least) and the other
/// one reads clearly better
pub fn pick(text: (u8, u8, u8), other: (u8, u8, u8), (lo, hi): (f32, f32)) -> bool {
    let l = |(r, g, b): (u8, u8, u8)| crate::finish::rel_lum(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let worst = |ink: f32| crate::finish::contrast(ink, lo).min(crate::finish::contrast(ink, hi));
    let (now, alt) = (worst(l(text)), worst(l(other)));
    now < 3.0 && alt > now * 1.5
}

/// one of the theme's own colours (its accent …) as it reads over wallpaper mostly this bright:
/// itself where it can be told apart, else only as much lighter or darker, its hue kept, as it
/// takes for 3:1. None where nothing is to change
pub fn shift((r, g, b): (u8, u8, u8), mid: f32) -> Option<(u8, u8, u8)> {
    let on = |c: (u8, u8, u8)| crate::finish::contrast(crate::finish::rel_lum(c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0), mid);
    if on((r, g, b)) >= 2.2 { return None; }
    (1..=20).flat_map(|i| [(i, 255.0f32), (i, 0.0)]).map(|(i, to)| {
        let m = |v: u8| (v as f32 + (to - v as f32) * i as f32 / 20.0).round() as u8;
        (m(r), m(g), m(b))
    }).find(|c| on(*c) >= 3.0)
}

/// what a card-less widget draws with instead of the theme's: its words, and the roles of the
/// theme's colours that can't be told from the wallpaper under it
#[derive(Clone, PartialEq, Debug)]
pub struct Ink { pub words: Option<(u8, u8, u8)>, pub roles: Vec<(&'static str, (u8, u8, u8))> }

type Rgb = (u8, u8, u8);
/// the colours as they were, to put back once the widget is drawn
pub struct Was { text: tiny_skia::Color, dim: tiny_skia::Color, faint: tiny_skia::Color, hex: String, accent: tiny_skia::Color, ink: tiny_skia::Color, roles: Vec<(&'static str, Option<Rgb>)> }

impl Ink {
    /// the ink for a widget over wallpaper this bright; `accents`: its colours are on the wallpaper
    /// too (not on a dial or a card it draws itself). None: the theme's own does
    pub fn of(c: &crate::palette::Colors, (lo, hi, mid): (f32, f32, f32), accents: bool) -> Option<Ink> {
        let u8s = |c: tiny_skia::Color| { let c = c.to_color_u8(); (c.red(), c.green(), c.blue()) };
        let other = c.roles.get("inverse_on_surface").copied().unwrap_or(c.card);
        let words = pick(u8s(c.text), other, (lo, hi)).then_some(other);
        let mut roles = Vec::new();
        if accents {
            for (role, on) in [("primary", "on_primary"), ("secondary", "on_secondary"), ("tertiary", "on_tertiary")] {
                let Some(new) = c.roles.get(role).copied().or((role == "primary").then(|| u8s(c.accent))).and_then(|v| {
                    // (a colourless one, Manga's black: the words' other ink, clean white, not a dim grey)
                    let plain = v.0.max(v.1).max(v.2) - v.0.min(v.1).min(v.2) < 12;
                    shift(v, mid).map(|n| if plain && shift(other, mid).is_none() { other } else { n })
                }) else { continue };
                roles.push((role, new));
                // (what's drawn on it, a play button's sign: readable on the new one)
                let l = crate::finish::rel_lum(new.0 as f32 / 255.0, new.1 as f32 / 255.0, new.2 as f32 / 255.0);
                roles.push((on, if l > 0.18 { (12, 12, 12) } else { (255, 255, 255) }));
            }
        }
        (words.is_some() || !roles.is_empty()).then_some(Ink { words, roles })
    }

    /// the painter's colours are these from here on
    pub fn put(&self, c: &mut crate::palette::Colors) -> Was {
        let mut was = Was { text: c.text, dim: c.dim, faint: c.faint, hex: c.text_hex.clone(), accent: c.accent, ink: c.ink, roles: Vec::new() };
        let mut set = |c: &mut crate::palette::Colors, k: &'static str, v: Rgb| { was.roles.push((k, c.roles.insert(k.into(), v))); };
        if let Some(o) = self.words {
            c.text = crate::draw::c(o.0, o.1, o.2, 255); c.dim = crate::draw::c(o.0, o.1, o.2, 215); c.faint = crate::draw::c(o.0, o.1, o.2, 70);
            c.text_hex = format!("#{:02x}{:02x}{:02x}", o.0, o.1, o.2);
            // (the faces' own roles for words: the main one, and the softer one a little toward grey)
            let soft = |v: u8| ((v as u16 * 3 + 128) / 4) as u8;
            set(c, "on_surface", o);
            set(c, "on_surface_variant", (soft(o.0), soft(o.1), soft(o.2)));
        }
        for (k, v) in &self.roles {
            if *k == "primary" { c.accent = crate::draw::c(v.0, v.1, v.2, 255); }
            if *k == "on_primary" { c.ink = crate::draw::c(v.0, v.1, v.2, 255); }
            set(c, k, *v);
        }
        was
    }
}

/// the ink a widget at a place on a screen (px, as its size) is drawn with: one without a card, its
/// words straight on the wallpaper, that can't be read there in the theme's own
pub fn for_spec(c: &crate::palette::Colors, s: &crate::widgets::Spec, output: &str, (sw, sh): (u32, u32), (x, y): (f32, f32), cover: bool) -> Option<Ink> {
    use crate::wspec;
    if matches!(s.face.as_str(), "dot" | "cyber" | "manga" | "aero" | "aqua" | "darkaero" | "paper") || s.kind == "image" || crate::widgets::of_lock(&s.kind) { return None; }
    // (lyrics on the song's cover: that's what is under the words, not the wallpaper)
    if s.kind == "media" && matches!(s.face.as_str(), "simpleLyrics" | "karaoke") && matches!(s.opts["lyricsCover"].as_str(), Some("blur" | "picture")) && cover { return None; }
    let carded = wspec::carded(&s.kind, &s.face);
    let bg = s.opts["background"].as_str().unwrap_or(if carded { "blur" } else { "clear" });
    let cardless = !carded || bg == "clear" || (bg == "normal" && s.opts["bgOpacity"].as_f64().unwrap_or(1.0) < 0.35);
    if !cardless { return None; }
    let under = under(&wall_of(output)?, (sw, sh), (x / sw as f32, y / sh as f32, s.w as f32 / sw as f32, s.h as f32 / sh as f32))?;
    // (its accents too: Manga's black clock was gone on a black wallpaper. Not where they're
    // on a dial or on cards the look draws itself)
    let own = matches!(s.face.as_str(), "analog" | "materialAnalog" | "lumen" | "flip");
    Ink::of(c, under, !own)
}

impl Was {
    pub fn back(self, c: &mut crate::palette::Colors) {
        (c.text, c.dim, c.faint, c.text_hex, c.accent, c.ink) = (self.text, self.dim, self.faint, self.hex, self.accent, self.ink);
        for (k, v) in self.roles { match v { Some(v) => { c.roles.insert(k.into(), v); } None => { c.roles.remove(k); } } }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    fn flat(v: u8, w: usize, h: usize) -> Vec<u8> { (0..w * h).flat_map(|_| [v, v, v, 255]).collect() }
    #[test]
    fn light_ink_on_white_flips_dark_ink_stays() {
        let g = grid_of(&flat(250, 64, 36), 64, 36, (1920, 1080));
        let lo = g.lum.iter().cloned().fold(1.0, f32::min); let hi = g.lum.iter().cloned().fold(0.0, f32::max);
        // (a dark theme's light text on white: flipped to the dark inverse)
        assert!(pick((236, 230, 240), (40, 36, 48), (lo, hi)));
        // (a light theme's dark text on white: kept)
        assert!(!pick((30, 28, 36), (236, 230, 240), (lo, hi)));
        // (on black: the light text kept)
        let g = grid_of(&flat(5, 64, 36), 64, 36, (1920, 1080));
        let lo = g.lum[0]; let hi = g.lum[0];
        assert!(!pick((236, 230, 240), (40, 36, 48), (lo, hi)));
    }
    #[test]
    fn mid_grey_keeps_the_theme() {
        // (a middle grey: neither ink is clearly better: nothing changes)
        let g = grid_of(&flat(128, 64, 36), 64, 36, (1920, 1080));
        assert!(!pick((236, 230, 240), (40, 36, 48), (g.lum[0], g.lum[0])));
    }
    #[test]
    fn fill_crop_follows_the_screen() {
        // (a square picture, left half black, right white, on a wide screen: the middle shown,
        // the boundary still in the middle; on a tall screen, the middle third across)
        let (w, h) = (100usize, 100usize);
        let px: Vec<u8> = (0..w * h).flat_map(|i| { let v = if i % w < 50 { 0 } else { 255 }; [v, v, v, 255] }).collect();
        let g = grid_of(&px, w, h, (1920, 1080));
        assert!(g.lum[GW / 4] < 0.01 && g.lum[3 * GW / 4] > 0.9);
    }
    #[test]
    fn an_accent_the_wallpaper_hides_is_moved_just_enough() {
        let on = |c: (u8, u8, u8), l: f32| crate::finish::contrast(crate::finish::rel_lum(c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0), l);
        // (Manga's black on a black wallpaper: a grey that reads)
        assert!(on(shift((15, 15, 15), 0.0).unwrap(), 0.0) >= 3.0);
        // (Paper's dark red on black: lighter, still red)
        let red = shift((110, 40, 30), 0.03).unwrap();
        assert!(red.0 > red.1 + 40 && on(red, 0.03) >= 3.0, "{red:?}");
        // (one that reads is left alone)
        assert_eq!(shift((255, 200, 40), 0.02), None);
        // (white on white: a grey)
        assert!(on(shift((255, 255, 255), 1.0).unwrap(), 1.0) >= 3.0);
    }
}
