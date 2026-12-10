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

/// the darkest and the brightest of what's under a box (shares of the screen: x, y, w, h), as
/// the 10th and 90th of a hundred: a few odd cells don't decide it. None while not known
pub fn under(path: &PathBuf, screen: (u32, u32), (x, y, w, h): (f32, f32, f32, f32)) -> Option<(f32, f32)> {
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
            Some((at(0.1), at(0.9)))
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
}
