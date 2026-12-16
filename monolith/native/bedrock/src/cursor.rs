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
}

impl Cursor {
    pub fn load() -> Cursor {
        let name = std::env::var("XCURSOR_THEME")
            .ok()
            .unwrap_or_else(|| "default".into());
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(24);

        let theme = CursorTheme::load(&name);
        let icons = load_icon(&theme, "default")
            .map_err(|err| warn!("Unable to load xcursor: {}, using fallback cursor", err))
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

        Cursor { sets: vec![("default".into(), icons)], theme, size }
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

    /// frames by the size they're for, and frames with no time still (#423, #424)
    #[test]
    fn frames_by_nominal_size() {
        let set = vec![img(24, 32, 50, 1), img(48, 32, 50, 2), img(24, 40, 50, 3)];
        let got: Vec<u8> = nearest_images(24, &set).map(|i| i.pixels_rgba[0]).collect();
        assert_eq!(got, vec![1, 3]);
        let c = Cursor { sets: vec![("default".into(), vec![img(24, 32, 0, 1), img(24, 32, 0, 2)])], theme: CursorTheme::load("default"), size: 24 };
        assert!(!c.animated("default", 1));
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
