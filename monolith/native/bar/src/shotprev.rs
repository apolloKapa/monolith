//! After a screenshot (the shell's capture/ShotPreview.qml): a small card with it at a corner of
//! the screen it was taken on (Settings → Screenshots → Preview), for a few seconds; the pointer on
//! it keeps it. Click the picture to edit it; under it: Edit, Copy, Pin, its folder, Delete, ×.

use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::cc::glyph_f;
use crate::draw::Painter;

/// the surface: the card's 340 wide, as tall as its picture and its row of buttons
/// the margin: 10, more as Roundness makes its corners cut in; the window grows by it
fn pad() -> f32 { crate::draw::pad_in(22.0, 340.0, 248.0, 10.0) }
pub fn w() -> u32 { (320.0 + 2.0 * pad()).round() as u32 }
pub fn h() -> u32 { (180.0 + 8.0 + 40.0 + 2.0 * pad()).round() as u32 }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Picture, Edit, Copy, Pin, Folder, Delete, Close }

/// the corner it's at (capture.previewCorner): (on the right, at the top)
pub fn corner() -> (bool, bool) {
    let v = crate::prefs::load();
    let c = v["capture"]["previewCorner"].as_str().unwrap_or("bottom-right").to_string();
    (c.contains("right"), c.contains("top"))
}

/// how long it stays (capture.previewTime, 2 s at least)
pub fn stay() -> f32 { crate::prefs::load()["capture"]["previewTime"].as_f64().unwrap_or(6.0).max(2.0) as f32 }

/// it isn't being drawn any more (main.rs shot_watch): its next frame never came, or it was never
/// given its place on the screen
pub fn stuck(configured: bool, since: std::time::Duration) -> bool { since.as_millis() > if configured { 200 } else { 3000 } }

/// whether a shot shows it at all (capture.preview; off: a notification)
pub fn on() -> bool { crate::prefs::load()["capture"]["preview"].as_bool() != Some(false) }

/// the card: `see` how much of it shows (fading in and out), `remain` how much of its time is
/// left (the line under the picture), `saved` a file that was saved (its folder, Delete)
#[allow(clippy::too_many_arguments)]
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, img: Option<&Pixmap>, saved: bool, see: f32, remain: f32, hover: Option<Hit>) -> Vec<(f32, f32, f32, f32, Hit)> {
    canvas.fill(0);
    let mut hits = Vec::new();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (text, accent) = (c.text, c.accent);
    let frame = { let mut f = c.frame(); f.set_alpha(1.0); f };
    let hair = c.hair;
    let container = c.m("surface_container", (20, 20, 20), 1.0);
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    let danger = c.m("error", (255, 180, 171), 0.2);
    // the card: the frame's colour with a hairline
    let (ow, oc) = crate::draw::outline(text, accent);
    Painter::outlined(&mut pm, 0.0, 0.0, wl * s, hl * s, 22.0 * s, frame, s, crate::draw::rim(if ow > 0.0 { oc } else { hair }, frame));
    // the picture, fitted whole into its box
    let pd = pad();
    let (bx, by, bw, bh) = (pd, pd, wl - 2.0 * pd, 180.0);
    // (its corner as the window's, less the margin: the two curves run side by side)
    let inner_r = (crate::draw::drawn_corner(22.0, wl, hl) - pd).max(6.0);
    crate::draw::capped(inner_r * s, || Painter::pill(&mut pm, bx * s, by * s, bw * s, bh * s, 16.0 * s, if hover == Some(Hit::Picture) { high } else { container }));
    if let Some(img) = img {
        let k = (bw * s / img.width() as f32).min(bh * s / img.height() as f32);
        let (dx, dy) = (bx * s + (bw * s - img.width() as f32 * k) / 2.0, by * s + (bh * s - img.height() as f32 * k) / 2.0);
        // (inside the box's round corners)
        let mut mask = tiny_skia::Mask::new(w, h);
        if let Some(m) = &mut mask {
            let mut bytes = vec![0u8; (w * h * 4) as usize];
            if let Some(mut mp) = PixmapMut::from_bytes(&mut bytes, w, h) { crate::draw::capped(inner_r * s, || Painter::pill(&mut mp, bx * s, by * s, bw * s, bh * s, 16.0 * s, tiny_skia::Color::WHITE)); }
            for (d, px) in m.data_mut().iter_mut().zip(bytes.chunks_exact(4)) { *d = px[3]; }
        }
        pm.draw_pixmap(0, 0, img.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, dx, dy), mask.as_ref());
    }
    hits.push((bx, by, bw, bh, Hit::Picture));
    // it goes in a moment: a thin line running out (waving with wavy lines on)
    let left = remain.clamp(0.0, 1.0);
    if left > 0.004 {
        if crate::draw::look().wavy { crate::cc::wavy_thin(&mut pm, bx + 6.0, by + bh - 5.0, (bw - 12.0) * left, s, accent); }
        else { Painter::pill(&mut pm, bx * s, (by + bh - 3.0) * s, bw * left * s, 3.0 * s, 1.5 * s, accent); }
    }
    // what to do with it
    let acts: Vec<(&str, Hit)> = [("edit", Hit::Edit), ("content_copy", Hit::Copy), ("push_pin", Hit::Pin), ("folder_open", Hit::Folder), ("delete", Hit::Delete), ("close", Hit::Close)]
        .into_iter().filter(|a| saved || !matches!(a.1, Hit::Folder | Hit::Delete)).collect();
    let (ry, gap) = (by + bh + 8.0, 4.0);
    let aw = (bw - gap * (acts.len() as f32 - 1.0)) / acts.len() as f32;
    for (i, (icon, hit)) in acts.iter().enumerate() {
        let x = bx + i as f32 * (aw + gap);
        if hover == Some(*hit) { Painter::pill(&mut pm, x * s, ry * s, aw * s, 40.0 * s, 12.0 * s, if *hit == Hit::Delete { danger } else { high }); }
        glyph_f(p, &mut pm, icon, x + aw / 2.0, ry + 20.0, 20.0, text, s, false);
        hits.push((x, ry, aw, 40.0, *hit));
    }
    if see < 0.999 {
        let k = (see.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// what one of its buttons does to the file (the ones done by a command; Pin and Edit are the shell's)
pub fn act(hit: Hit, file: &str) {
    use std::process::Command;
    match hit {
        // (a saved JPEG or WebP made into a PNG first: its bytes went out called PNG, and apps that
        // want one refused the paste (#33). No magick: as what it is)
        Hit::Copy => {
            let l = file.to_lowercase();
            let mime = if l.ends_with(".jpg") || l.ends_with(".jpeg") { "image/jpeg" } else if l.ends_with(".webp") { "image/webp" } else { "image/png" };
            let script = if mime == "image/png" { "wl-copy --type image/png < \"$1\" || magick \"$1\" png:- | wl-copy --type image/png" }
                else { "{ command -v magick >/dev/null && magick \"$1\" png:- | wl-copy --type image/png; } || wl-copy --type \"$2\" < \"$1\"" };
            crate::reap::bg(Command::new("sh").args(["-c", script, "_", file, mime]).spawn());
        }
        Hit::Folder => { if let Some(d) = std::path::Path::new(file).parent() { crate::reap::bg(Command::new("xdg-open").arg(d).spawn()); } }
        // (to the Trash, where it can be brought back: not gone for good)
        Hit::Delete => { crate::deskicons::to_trash(&[std::path::PathBuf::from(file)]); }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_card_nobody_draws_is_noticed() {
        use std::time::Duration;
        assert!(!super::stuck(true, Duration::from_millis(17)) && super::stuck(true, Duration::from_millis(250)));
        assert!(!super::stuck(false, Duration::from_millis(900)) && super::stuck(false, Duration::from_secs(4)));
    }
    /// (a look at it: the card drawn to $SHOT_PNG at the Roundness in $HOME's settings)
    #[test]
    #[ignore]
    fn draw_the_card() {
        let Ok(out) = std::env::var("SHOT_PNG") else { return };
        let s = 2.0;
        let (w, h) = ((super::w() as f32 * s) as u32, (super::h() as f32 * s) as u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut p = crate::draw::Painter::new();
        let mut img = tiny_skia::Pixmap::new(640, 360).unwrap();
        img.fill(tiny_skia::Color::from_rgba8(200, 120, 60, 255));
        super::paint(&mut p, &mut buf, w, h, s, Some(&img), true, 1.0, 0.6, None);
        tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().to_owned().save_png(out).unwrap();
    }
}
