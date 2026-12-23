use std::{io::Read, time::Duration};

use tracing::warn;
use xcursor::{
    parser::{parse_xcursor, Image},
    CursorTheme,
};

static FALLBACK_CURSOR_DATA: &[u8] = include_bytes!("../resources/cursor.rgba");

pub struct Cursor {
    /// each cursor shape's pictures, by its name ("default" first): loaded from the theme the
    /// first time it's wanted. Only "default" was ever drawn before, so an app asking for a text
    /// beam or a hand, and Desktop mode's resize arrows, all got the arrow
    sets: Vec<(String, Vec<Image>)>,
    theme: CursorTheme,
    size: u32,
    /// which pick it was loaded for (`stale`)
    turn: u64,
}

/// the theme and size picked in the settings (None: the login's), and how many times that changed
static PICKED: std::sync::Mutex<(Option<String>, Option<u32>)> = std::sync::Mutex::new((None, None));
static TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// the pointer's theme and size set (look.toml, config.toml's [look]); true: it's another now.
/// They were read once, from the login's XCURSOR_THEME: a pointer picked in Monolith's settings
/// never showed on Bedrock, not even after the next login
pub fn pick(theme: Option<&str>, size: Option<u32>) -> bool {
    let new = (theme.map(str::trim).filter(|t| !t.is_empty()).map(String::from), size.filter(|s| *s > 0).map(|s| s.clamp(8, 256)));
    let mut now = PICKED.lock().unwrap_or_else(|e| e.into_inner());
    if *now == new {
        return false;
    }
    *now = new;
    TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    true
}

/// the theme and size in use: the settings', else the login's. Apps are started with them
pub fn in_use() -> (String, u32) {
    let (theme, size) = PICKED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    (
        theme.or_else(|| env("XCURSOR_THEME")).unwrap_or_else(|| "default".into()),
        size.or_else(|| env("XCURSOR_SIZE").and_then(|s| s.parse().ok()).filter(|s| *s > 0)).unwrap_or(24),
    )
}

/// the arrow by the names themes give it (older ones have only left_ptr)
fn arrow(theme: &CursorTheme) -> Result<Vec<Image>, Error> {
    load_icon(theme, "default").or_else(|e| load_icon(theme, "left_ptr").map_err(|_| e))
}

impl Cursor {
    /// another pointer was picked since this one was loaded
    pub fn stale(&self) -> bool {
        self.turn != TURN.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn load() -> Cursor {
        let turn = TURN.load(std::sync::atomic::Ordering::Relaxed);
        let (name, size) = in_use();
        // (one that isn't installed, or was removed: the login's, then a common one, rather than
        // the plain built-in arrow)
        let login = std::env::var("XCURSOR_THEME").unwrap_or_default();
        let theme = [name.as_str(), login.as_str(), "default", "Adwaita", "breeze_cursors", "Breeze_Light"]
            .into_iter()
            .filter(|n| !n.is_empty())
            .map(CursorTheme::load)
            .find(|t| arrow(t).is_ok())
            .unwrap_or_else(|| CursorTheme::load(&name));
        let icons = arrow(&theme)
            .map_err(|err| warn!("Unable to load xcursor {name:?}: {}, using fallback cursor", err))
            .unwrap_or_else(|_| {
                vec![Image {
                    size: 32,
                    width: 64,
                    height: 64,
                    xhot: 1,
                    yhot: 1,
                    delay: 1,
                    pixels_rgba: Vec::from(FALLBACK_CURSOR_DATA),
                    pixels_argb: vec![], //unused
                }]
            });

        Cursor { sets: vec![("default".into(), icons)], theme, size, turn }
    }

    /// a shape's pictures ready (from the theme, by its name or one of its other names; the
    /// arrow when the theme has none of them): call before frame_at/animated with that name
    pub fn want(&mut self, icon: smithay::input::pointer::CursorIcon) {
        let name = icon.name();
        if self.sets.iter().any(|(n, _)| n == name) {
            return;
        }
        let found = std::iter::once(name)
            .chain(icon.alt_names().iter().copied())
            .find_map(|n| load_icon(&self.theme, n).ok());
        let icons = found.unwrap_or_else(|| self.sets[0].1.clone());
        self.sets.push((name.to_string(), icons));
    }

    fn set(&self, name: &str) -> &[Image] {
        self.sets.iter().find(|(n, _)| n == name).map_or(&self.sets[0].1, |(_, v)| v)
    }

    pub fn get_image(&self, scale: u32, time: Duration) -> Image {
        let size = self.size * scale;
        frame(time.as_millis() as u32, size, self.set("default")).clone()
    }

    /// the picture of shape `name` for `time` and its place in that shape's list: what a cache
    /// keys on (each pass cloned the picture and compared its pixels with every cached one before)
    pub fn frame_at(&self, name: &str, scale: u32, time: Duration) -> (usize, &Image) {
        let size = self.size * scale;
        let icons = self.set(name);
        let at = frame(time.as_millis() as u32, size, icons);
        let i = icons.iter().position(|im| std::ptr::eq(im, at)).unwrap_or(0);
        (i, at)
    }

    /// whether the picture changes by itself (a busy pointer's frames): the screen keeps drawing
    /// (frames that never come (no time to any): still. One with several kept every screen
    /// drawing for a picture that never changed (#424))
    pub fn animated(&self, name: &str, scale: u32) -> bool {
        let images = self.set(name);
        let n = nearest_images(self.size * scale, images).count();
        n > 1 && nearest_images(self.size * scale, images).map(|i| i.delay).sum::<u32>() > 0
    }

    /// how many times bigger than the theme made it the picture frame_at gives is drawn on a
    /// screen at `scale`, so the pointer is as big there as on a screen at 100 % (1: the theme
    /// has the size for it). A theme with one size only was put on a 200 % screen as it was, at
    /// that screen's buffer scale: half as big as on the screen beside it (#948)
    pub fn grow(&self, name: &str, scale: u32) -> f64 {
        let images = self.set(name);
        let made_for = |size: u32| nearest_images(size, images).next().map_or(0, |i| i.size);
        let (base, got) = (made_for(self.size), made_for(self.size * scale));
        if base == 0 || got == 0 {
            1.0
        } else {
            (base * scale) as f64 / got as f64
        }
    }
}

/// where the tip is in a picture, in the screen's own units (`scale`: the picture's buffer scale;
/// `grow`: as Cursor::grow), kept as a fraction and rounded only with the pointer's place. Halved
/// to a whole number first, an odd place put the tip a pixel beside the click at 200 % (#947)
pub fn hotspot(img: &Image, scale: i32, grow: f64) -> (f64, f64) {
    let k = grow / scale.max(1) as f64;
    (img.xhot as f64 * k, img.yhot as f64 * k)
}

/// a picture's pixels `grow` times as big, with the width and height they have then (1: its own,
/// not copied). Each new pixel is mixed from the four nearest old ones (#948)
pub fn sized(img: &Image, grow: f64) -> (std::borrow::Cow<'_, [u8]>, i32, i32) {
    let (w, h) = (img.width as usize, img.height as usize);
    let new = |n: usize| ((n as f64 * grow).round() as usize).clamp(1, 1024);
    let (nw, nh) = (new(w), new(h));
    if (nw, nh) == (w, h) || w == 0 || h == 0 || img.pixels_rgba.len() < w * h * 4 {
        return (std::borrow::Cow::Borrowed(&img.pixels_rgba), w as i32, h as i32);
    }
    // (where a new pixel's middle falls among the old ones: the one before, and how far past it)
    let from = |i: usize, old: usize, new: usize| {
        let f = ((i as f64 + 0.5) * old as f64 / new as f64 - 0.5).clamp(0.0, (old - 1) as f64);
        (f.floor() as usize, f.fract())
    };
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        let (y0, ty) = from(y, h, nh);
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..nw {
            let (x0, tx) = from(x, w, nw);
            let x1 = (x0 + 1).min(w - 1);
            for c in 0..4 {
                let p = |xx: usize, yy: usize| img.pixels_rgba[(yy * w + xx) * 4 + c] as f64;
                let top = p(x0, y0) * (1.0 - tx) + p(x1, y0) * tx;
                let bottom = p(x0, y1) * (1.0 - tx) + p(x1, y1) * tx;
                out[(y * nw + x) * 4 + c] = (top * (1.0 - ty) + bottom * ty).round() as u8;
            }
        }
    }
    (std::borrow::Cow::Owned(out), nw as i32, nh as i32)
}

fn nearest_images(size: u32, images: &[Image]) -> impl Iterator<Item = &Image> {
    // Follow the nominal size of the cursor to choose the nearest
    let nearest_image = images
        .iter()
        .min_by_key(|image| (size as i32 - image.size as i32).abs())
        .unwrap();

    // (the frames of that size, by the size they're made for: two sizes drawn on the same canvas
    // took turns as one animation, and a size's frames of other dimensions were left out (#423))
    images.iter().filter(move |image| image.size == nearest_image.size)
}

fn frame(mut millis: u32, size: u32, images: &[Image]) -> &Image {
    let total = nearest_images(size, images).fold(0, |acc, image| acc + image.delay);
    if total == 0 {
        return nearest_images(size, images).next().unwrap();
    }
    millis %= total;

    for img in nearest_images(size, images) {
        if millis < img.delay {
            return img;
        }
        millis -= img.delay;
    }

    unreachable!()
}

#[derive(thiserror::Error, Debug)]
enum Error {
    #[error("Theme has no default cursor")]
    NoDefaultCursor,
    #[error("Error opening xcursor file: {0}")]
    File(#[from] std::io::Error),
    #[error("Failed to parse XCursor file")]
    Parse,
}

fn load_icon(theme: &CursorTheme, name: &str) -> Result<Vec<Image>, Error> {
    let icon_path = theme.load_icon(name).ok_or(Error::NoDefaultCursor)?;
    let mut cursor_file = std::fs::File::open(icon_path)?;
    let mut cursor_data = Vec::new();
    cursor_file.read_to_end(&mut cursor_data)?;
    parse_xcursor(&cursor_data).filter(|v| !v.is_empty()).ok_or(Error::Parse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::input::pointer::CursorIcon;

    fn img(size: u32, w: u32, delay: u32, px: u8) -> Image {
        Image { size, width: w, height: w, xhot: 0, yhot: 0, delay, pixels_rgba: vec![px; (w * w * 4) as usize], pixels_argb: vec![] }
    }

    /// the hand, the text beam and a resize arrow are other pictures than the arrow, from a
    /// theme that has them (run where MONOLITH_CURSOR_TEST names one; the pictures compared)
    #[test]
    fn shapes_are_their_own_pictures() {
        let Ok(theme) = std::env::var("MONOLITH_CURSOR_TEST") else { return };
        std::env::set_var("XCURSOR_THEME", &theme);
        std::env::set_var("XCURSOR_SIZE", "22");
        let mut c = Cursor::load();
        use smithay::input::pointer::CursorIcon;
        let arrow = c.frame_at("default", 1, Duration::ZERO).1.pixels_rgba.clone();
        for icon in [CursorIcon::Pointer, CursorIcon::Text, CursorIcon::EwResize, CursorIcon::Grab, CursorIcon::NotAllowed] {
            c.want(icon);
            let px = &c.frame_at(icon.name(), 1, Duration::ZERO).1.pixels_rgba;
            assert!(*px != arrow, "{} is the arrow's picture", icon.name());
        }
    }

    /// a pointer picked in the settings is loaded once, and the login's is back when it's taken out
    #[test]
    fn a_picked_pointer_is_used() {
        let t0 = TURN.load(std::sync::atomic::Ordering::Relaxed);
        assert!(pick(Some("  Some Theme (Big) "), Some(4)));
        assert_eq!(in_use(), ("Some Theme (Big)".to_string(), 8));
        assert!(!pick(Some("Some Theme (Big)"), Some(8)), "the same again isn't a change");
        assert!(pick(Some(""), Some(0)), "empty and 0: the login's");
        assert_eq!(TURN.load(std::sync::atomic::Ordering::Relaxed), t0 + 2);
    }

    /// frames by the size they're for, and frames with no time still (#423, #424)
    #[test]
    fn frames_by_nominal_size() {
        let set = vec![img(24, 32, 50, 1), img(48, 32, 50, 2), img(24, 40, 50, 3)];
        let got: Vec<u8> = nearest_images(24, &set).map(|i| i.pixels_rgba[0]).collect();
        assert_eq!(got, vec![1, 3]);
        let c = Cursor { sets: vec![("default".into(), vec![img(24, 32, 0, 1), img(24, 32, 0, 2)])], theme: CursorTheme::load("default"), size: 24, turn: 0 };
        assert!(!c.animated("default", 1));
    }

    fn theme_of(images: Vec<Image>, size: u32) -> Cursor {
        Cursor { sets: vec![("default".into(), images)], theme: CursorTheme::load("default"), size, turn: 0 }
    }

    /// whether the pointer moves by itself is a question for the frames that are drawn: the ones
    /// for the screen's scale, not the ones for 100 % (#946)
    #[test]
    fn a_pointer_moves_or_not_by_the_size_that_is_drawn() {
        let c = theme_of(vec![img(24, 24, 0, 1), img(48, 48, 50, 2), img(48, 48, 50, 3)], 24);
        assert!(!c.animated("default", 1));
        assert!(c.animated("default", 2));
        let at = |ms: u64| c.frame_at("default", 2, Duration::from_millis(ms)).1.pixels_rgba[0];
        assert_eq!((at(0), at(60)), (2, 3));
        // (the other way round: still at 200 %, so that screen may rest)
        let c = theme_of(vec![img(24, 24, 50, 1), img(24, 24, 50, 2), img(48, 48, 0, 3)], 24);
        assert!(c.animated("default", 1));
        assert!(!c.animated("default", 2));
    }

    /// the tip at an odd place of a 200 % picture is drawn on the click, not a pixel beside it (#947)
    #[test]
    fn an_odd_tip_is_drawn_on_the_click() {
        let mut i = img(48, 48, 0, 1);
        (i.xhot, i.yhot) = (5, 7);
        let (hx, hy) = hotspot(&i, 2, 1.0);
        assert_eq!((hx, hy), (2.5, 3.5));
        // (the pointer at 100, 100 on a 200 % screen is pixel 200, 200: the picture's corner goes
        // 5 and 7 pixels before it. Halved to whole numbers first it went 4 and 6)
        let corner = |p: f64, h: f64| ((p - h) * 2.0).round() as i32;
        assert_eq!((corner(100.0, hx), corner(100.0, hy)), (200 - 5, 200 - 7));
        assert_eq!(hotspot(&i, 1, 1.0), (5.0, 7.0));
    }

    /// a theme with one size is drawn as big on a 200 % screen as on a 100 % one, its tip in the
    /// same place; a theme that has the size is left as it is (#948)
    #[test]
    fn a_theme_with_one_size_is_as_big_on_every_screen() {
        let mut only = img(24, 24, 0, 200);
        (only.xhot, only.yhot) = (5, 3);
        let c = theme_of(vec![only], 24);
        assert_eq!((c.grow("default", 1), c.grow("default", 2)), (1.0, 2.0));
        let f = c.frame_at("default", 2, Duration::ZERO).1;
        let (px, w, h) = sized(f, c.grow("default", 2));
        // (48 pixels at buffer scale 2: 24 on the screen, as at 100 %)
        assert_eq!((w, h, px.len()), (48, 48, 48 * 48 * 4));
        assert!(px.iter().all(|p| *p == 200));
        assert_eq!(hotspot(f, 2, 2.0), hotspot(f, 1, 1.0));

        let c = theme_of(vec![img(24, 24, 0, 1), img(48, 48, 0, 2)], 24);
        assert_eq!(c.grow("default", 2), 1.0);
        let (px, w, _) = sized(c.frame_at("default", 2, Duration::ZERO).1, 1.0);
        assert!(matches!(px, std::borrow::Cow::Borrowed(_)));
        assert_eq!(w, 48);

        // (its one size isn't the size asked for: as it was at 100 %, the same size at 200 %)
        let c = theme_of(vec![img(32, 32, 0, 1)], 24);
        assert_eq!((c.grow("default", 1), c.grow("default", 2)), (1.0, 2.0));
        // (the nearest size is too big, 96 for 72: made smaller)
        let c = theme_of(vec![img(24, 24, 0, 1), img(96, 96, 0, 2)], 24);
        assert_eq!(c.grow("default", 3), 0.75);
        assert_eq!(sized(c.frame_at("default", 3, Duration::ZERO).1, 0.75).1, 72);
    }

    /// a bigger picture is the old one stretched: its halves stay where they were
    #[test]
    fn a_bigger_picture_keeps_its_shape() {
        let mut i = img(24, 2, 0, 0);
        // (left column solid, right column clear)
        for y in 0..2 {
            for c in 0..4 {
                i.pixels_rgba[(y * 2) * 4 + c] = 255;
            }
        }
        let (px, w, h) = sized(&i, 2.0);
        assert_eq!((w, h), (4, 4));
        let a = |x: usize, y: usize| px[(y * 4 + x) * 4 + 3];
        for y in 0..4 {
            assert_eq!((a(0, y), a(3, y)), (255, 0));
            assert!(a(1, y) > a(2, y));
        }
    }

    #[test]
    fn a_named_shape_is_its_own_picture() {
        // (any theme with a text beam: the system's, as the compositor finds it)
        let mut c = Cursor::load();
        if c.sets[0].1.first().is_some_and(|i| i.pixels_rgba.as_slice() == FALLBACK_CURSOR_DATA) {
            return; // no cursor theme on this machine
        }
        c.want(CursorIcon::Text);
        c.want(CursorIcon::EwResize);
        let arrow = c.frame_at("default", 1, Duration::ZERO).1.pixels_rgba.clone();
        assert_ne!(c.frame_at("text", 1, Duration::ZERO).1.pixels_rgba, arrow);
        assert_ne!(c.frame_at("ew-resize", 1, Duration::ZERO).1.pixels_rgba, arrow);
        // (one the theme hasn't: the arrow, not nothing)
        assert!(!c.frame_at("no-such-shape", 1, Duration::ZERO).1.pixels_rgba.is_empty());
    }
}
