//! The pictures a choice is made from (lock and login screens, themes, logos, layouts): the ring
//! glides from the one picked to the next, that one gives way under the press and comes back, and
//! its colours fade in. Each group of pictures has a name; places are kept from the group's corner,
//! so a scroll moves nothing by itself.

use crate::draw::{lerp, mid, Motion, OUT_CUBIC, STANDARD};
use std::cell::RefCell;
use tiny_skia::*;

thread_local! { static M: RefCell<Motion> = RefCell::new(Motion::default()); static LAYOUT: RefCell<String> = const { RefCell::new(String::new()) }; }

/// before a drawing of the page (`instant`: everything where it ends up)
/// `layout`: the window's; in another one the pictures are elsewhere, and the ring is at its place at
/// once (reveal.rs shows the change)
pub fn begin(instant: bool, layout: &str) {
    let other = LAYOUT.with(|l| { let mut l = l.borrow_mut(); let other = *l != layout; if other { *l = layout.to_string(); } other });
    M.with(|m| { let mut m = m.borrow_mut(); if other { *m = Motion::default(); } m.begin(); m.instant = instant; })
}
/// another picture is wanted
pub fn moving() -> bool { M.with(|m| m.borrow().moving) }

/// which column card `i` of `n` stands in: a last row that isn't full is in the middle
pub fn across(i: usize, n: usize, cols: usize) -> f32 {
    let (cols, full) = (cols.max(1), n - n % cols.max(1));
    (i % cols) as f32 + if i >= full { (cols - (n - full)) as f32 / 2.0 } else { 0.0 }
}

/// one picture of a group: how much it's the one picked (0..1) and how much the pointer is on it
#[derive(Clone, Copy)]
pub struct Tile { pub k: f32, pub hov: f32, sink: f32 }
pub fn tile(group: &str, i: usize, on: bool, hov: bool) -> Tile {
    M.with(|m| {
        let mut m = m.borrow_mut();
        let k = m.to(mid(group, i * 8), on as u8 as f32, 340.0, OUT_CUBIC).clamp(0.0, 1.0);
        let hov = m.follow(mid(group, i * 8 + 1), hov as u8 as f32, 140.0, STANDARD).clamp(0.0, 1.0);
        Tile { k, hov, sink: if on && k < 1.0 { (k * std::f32::consts::PI).sin() * 0.055 } else { 0.0 } }
    })
}
impl Tile {
    /// its ground: as it is, under the pointer, picked
    pub fn fill(&self, plain: Color, hover: Color, picked: Color) -> Color { lerp(lerp(plain, hover, self.hov), picked, self.k) }

    /// it, drawn by `draw`: in its place, or a little smaller while it gives way (`at`: its box)
    pub fn draw(&self, pm: &mut PixmapMut, at: (f32, f32, f32, f32), s: f32, draw: impl FnOnce(&mut PixmapMut)) {
        let (x0, y0) = ((at.0 * s).floor() as i32 - 2, (at.1 * s).floor() as i32 - 2);
        let (w, h) = ((at.2 * s).ceil() as u32 + 4, (at.3 * s).ceil() as u32 + 4);
        let small = self.sink > 0.001 && x0 >= 0 && y0 >= 0 && x0 as u32 + w <= pm.width() && y0 as u32 + h <= pm.height();
        // (drawn on a sheet of its own first, as it is: what's behind it stays as it was)
        let sheet = if small { Pixmap::new(pm.width(), pm.height()) } else { None };
        let Some(mut sheet) = sheet else { return draw(pm) };
        draw(&mut sheet.as_mut());
        let Some(cut) = IntRect::from_xywh(x0, y0, w, h).and_then(|r| sheet.clone_rect(r)) else { return };
        let k = 1.0 - self.sink;
        let (mx, my) = (w as f32 * (1.0 - k) / 2.0, h as f32 * (1.0 - k) / 2.0);
        let q = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        pm.draw_pixmap(0, 0, cut.as_ref(), &q, Transform::from_row(k, 0.0, 0.0, k, x0 as f32 + mx, y0 as f32 + my), None);
    }
}

/// the ring round the one picked, over the pictures: on its way from the last one. `at` its box
/// (None: none of them is), `from` the group's corner, `r` its corners, `bw` how thick
#[allow(clippy::too_many_arguments)]
pub fn ring(pm: &mut PixmapMut, group: &str, at: Option<(f32, f32, f32, f32)>, from: (f32, f32), r: f32, bw: f32, col: Color, s: f32) {
    let Some(a) = at else { return };
    let v = M.with(|m| {
        let mut m = m.borrow_mut();
        [a.0 - from.0, a.1 - from.1, a.2, a.3].into_iter().enumerate().map(|(i, v)| m.to(mid(group, i * 8 + 2), v, 340.0, OUT_CUBIC)).collect::<Vec<f32>>()
    });
    crate::prefs::boxed(pm, from.0 + v[0], from.1 + v[1], v[2], v[3], r, Color::TRANSPARENT, bw, col, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// one picked at first is simply there; another one: the ring leaves, and gets there; a scroll
    /// isn't a move
    #[test]
    fn the_ring_goes_from_one_to_the_next() {
        begin(false, "");
        let pic = |i: usize, on: usize| tile("t", i, on == i, false).k;
        let ring_at = |x: f32, top: f32| { let mut p = Pixmap::new(300, 60).unwrap(); ring(&mut p.as_mut(), "t", Some((x, top + 5.0, 40.0, 30.0)), (0.0, top), 0.0, 2.0, Color::WHITE, 1.0); p };
        assert_eq!((pic(0, 0), pic(1, 0)), (1.0, 0.0));
        ring_at(10.0, 0.0);
        assert!(!moving());
        ring_at(10.0, 8.0);
        assert!(!moving());
        if !crate::draw::animations_on() { return; }
        pic(0, 1); pic(1, 1);
        ring_at(110.0, 0.0);
        assert!(moving());
        std::thread::sleep(std::time::Duration::from_millis(900));
        begin(false, "");
        assert_eq!((pic(0, 1), pic(1, 1)), (0.0, 1.0));
        let p = ring_at(110.0, 0.0);
        assert!(!moving() && p.pixel(111, 20).unwrap().alpha() > 200 && p.pixel(11, 20).unwrap().alpha() == 0);
    }

    /// it gives way in its own place, and what's round it stays
    #[test]
    fn a_picture_gives_way_in_its_own_place() {
        let mut p = Pixmap::new(200, 100).unwrap();
        p.fill(Color::from_rgba8(10, 10, 10, 255));
        let t = Tile { k: 0.5, hov: 0.0, sink: 0.1 };
        t.draw(&mut p.as_mut(), (50.0, 20.0, 100.0, 60.0), 1.0, |pm| { let mut a = Paint::default(); a.set_color(Color::WHITE); pm.fill_rect(Rect::from_xywh(50.0, 20.0, 100.0, 60.0).unwrap(), &a, Transform::identity(), None); });
        assert_eq!(p.pixel(100, 50).unwrap().red(), 255);
        assert_eq!((p.pixel(51, 50).unwrap().red(), p.pixel(100, 21).unwrap().red(), p.pixel(40, 50).unwrap().red()), (10, 10, 10));
    }
}
