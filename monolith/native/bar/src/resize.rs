//! Settings, AppImages and Clips made bigger or smaller: hold a corner (or a side) and drag, as any
//! window. The side across stays where it is; one that comes out of the bar or the frame stays
//! against it and grows from its own place. The size is kept (menus.size.<page>) and it opens like
//! that again; a double click on a corner puts it back. The new size goes to the screen with the
//! picture made for it, in one commit, so nothing is stretched or jumps on the way.

use super::*;

/// one is being dragged bigger or smaller now
pub static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// a whole picture over a surface: `z` times its size, moved by `d` (it covers all of it). The
/// general way took 50 ms for a window's; this is a few
pub fn laid(from: &tiny_skia::Pixmap, to: &mut tiny_skia::PixmapMut, z: f32, d: (f32, f32)) {
    let (fw, fh, w, h) = (from.width() as usize, from.height() as usize, to.width() as usize, to.height() as usize);
    if fw == 0 || fh == 0 || w == 0 || z <= 0.0 { return; }
    // (which pixel of the picture each column and row begins in, and how far into the next, of 256)
    let at = |i: usize, d: f32, n: usize| { let v = (((i as f32 + 0.5 - d) / z - 0.5).clamp(0.0, (n - 1) as f32) * 256.0) as usize; (v >> 8, (v & 255) as u32) };
    let cols: Vec<(usize, u32)> = (0..w).map(|x| at(x, d.0, fw)).collect();
    let src = from.data();
    let px = |b: &[u8]| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
    let mix = |a: u32, b: u32, k: u32| ((((a & 0x00ff_00ff) * (256 - k) + (b & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff) | ((((a >> 8) & 0x00ff_00ff) * (256 - k) + ((b >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00);
    let some = |first: usize, part: &mut [u8]| {
        let mut row = vec![0u32; fw + 1];
        let mut had = (usize::MAX, 0);
        for (y, out) in part.chunks_exact_mut(w * 4).enumerate().map(|(y, o)| (y + first, o)) {
            let (r, k) = at(y, d.1, fh);
            if had != (r, k) {
                let a = &src[r * fw * 4..][..fw * 4];
                let b = &src[(r + 1).min(fh - 1) * fw * 4..][..fw * 4];
                for ((o, a), b) in row.iter_mut().zip(a.chunks_exact(4)).zip(b.chunks_exact(4)) { *o = mix(px(a), px(b), k); }
                row[fw] = row[fw - 1];
                had = (r, k);
            }
            for (o, (c, k)) in out.chunks_exact_mut(4).zip(&cols) { o.copy_from_slice(&mix(row[*c], row[*c + 1], *k).to_ne_bytes()); }
        }
    };
    // (four at once: it's the one thing that takes long in a step)
    let rows = h.div_ceil(4).max(1);
    std::thread::scope(|sc| for (n, part) in to.data_mut().chunks_mut(rows * w * 4).enumerate() { let some = &some; if n == 3 { some(n * rows, part); } else { sc.spawn(move || some(n * rows, part)); } });
}

/// the sides held, added up
pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const TOP: u8 = 4;
pub const BOTTOM: u8 = 8;

/// which corner or side of a window `w` × `h` is under (x, y). `r`: how round its corners are;
/// `taken`: something that can be clicked is there (it keeps all but the very corner)
pub fn edge(x: f64, y: f64, (w, h): (u32, u32), r: f32, taken: bool) -> u8 {
    let (w, h) = (w as f64, h as f64);
    if x < 0.0 || y < 0.0 || x > w || y > h { return 0; }
    // (a rounder corner begins further in: the place to hold goes in with it)
    let near = if taken { 12.0 } else { (0.3 * r as f64 + 14.0).max(22.0) };
    let at = |n: f64| (if x <= n { LEFT } else if x >= w - n { RIGHT } else { 0 }, if y <= n { TOP } else if y >= h - n { BOTTOM } else { 0 });
    let (a, b) = at(near);
    if a != 0 && b != 0 { return a | b; }
    if taken { return 0; }
    let (a, b) = at(6.0);
    a | b
}

/// the window dragged by `d` at `edge`: left, top, width, height. The other side stays; no smaller
/// than `least`, never off a screen this big
pub fn dragged([l, t, w, h]: [i32; 4], edge: u8, d: (f64, f64), least: (i32, i32), room: (i32, i32)) -> [i32; 4] {
    let one = |at: i32, long: i32, d: f64, near: bool, far: bool, least: i32, room: i32| {
        let (least, d) = (least.min(long), d.round() as i32);
        if near { let end = at + long; let a = (at + d).clamp(0.min(at), end - least); (a, end - a) }
        else if far { (at, (long + d).clamp(least, (room - at).max(long.min(least)).max(least))) }
        else { (at, long) }
    };
    let (l, w) = one(l, w, d.0, edge & LEFT != 0, edge & RIGHT != 0, least.0, room.0);
    let (t, h) = one(t, h, d.1, edge & TOP != 0, edge & BOTTOM != 0, least.1, room.1);
    [l, t, w, h]
}

/// a window kept at its place (out of the bar): how much bigger it gets for a pixel of the hand.
/// `far`: the right or bottom side is held; `shift`: where its near side goes when it's 100 bigger
/// (one in the middle grows both ways: twice as fast). 0: that side can't be moved
pub fn pull(far: bool, shift: i32) -> f64 {
    let goes = if far { 100 + shift } else { shift };
    if goes.abs() < 20 { 0.0 } else { 100.0 / goes as f64 }
}

/// a window being sized: which, the side held, how far the hand went, where it was, is to be and is
#[derive(Clone, Copy)]
pub struct Held { pub which: u8, page: &'static str, edge: u8, by: (f64, f64), from: [i32; 4], now: [i32; 4], shown: [i32; 4], moved: bool, least: (i32, i32), room: (i32, i32), fixed: Option<(f64, f64)>, twice: bool }

impl App {
    /// the window of these on this surface: Settings, AppImages or Clips
    fn size_of_window(&self, id: &wayland_client::backend::ObjectId) -> Option<(u8, &'static str, &Panel)> {
        [(1, "settings", self.settings_win.as_ref().map(|w| &w.p)), (3, "appimages", self.appimg_win.as_ref().map(|w| &w.p)), (5, "clips", self.clip_win.as_ref().map(|w| &w.p))]
            .into_iter().find_map(|(k, n, p)| p.filter(|p| p.closing.is_none() && p.layer.wl_surface().id() == *id).map(|p| (k, n, p)))
    }
    fn size_panel(&mut self, which: u8) -> Option<&mut Panel> {
        match which { 1 => self.settings_win.as_mut().map(|w| &mut w.p), 3 => self.appimg_win.as_mut().map(|w| &mut w.p), _ => self.clip_win.as_mut().map(|w| &mut w.p) }
    }
    /// what it is without a size of your own, and the least it can be
    fn size_plain(&mut self, page: &str, screen: (u32, u32)) -> ((u32, u32), (u32, u32)) {
        match page {
            "settings" => {
                let fs = fit_screen(screen);
                let h = if fit_of(screen) < 1.0 { prefs::H.min(fs.1.saturating_sub(48)).max(360) } else { prefs::H.min(screen.1.max(400).saturating_sub(120)).max(360) };
                ((prefs::W, h), (prefs::least(&mut self.painter), 560.min(h)))
            }
            "appimages" => ((appimages::W, appimages::H), (640, 480)),
            _ => ((clippage::W, clippage::H), (760, 540)),
        }
    }
    /// how big it opens: as you left it, as far as this screen has the room
    pub(super) fn size_open(&mut self, page: &str, screen: (u32, u32)) -> (u32, u32) {
        let (plain, least) = self.size_plain(page, screen);
        let v = settings::get(&format!("menus.size.{page}"));
        let (Some(w), Some(h)) = (v["w"].as_f64(), v["h"].as_f64()) else { return plain };
        let fs = fit_screen(screen);
        if fs.0 == 0 { return plain; }
        let one = |v: f64, least: u32, most: u32| (v.clamp(1.0, 16000.0) as u32).min(most.saturating_sub(16)).max(least.min(most));
        (one(w, least.0, fs.0), one(h, least.1, fs.1))
    }

    /// the corner or side under the pointer (or the one held)
    pub(super) fn size_edge(&self, id: &wayland_client::backend::ObjectId, x: f64, y: f64) -> u8 {
        if let Some(h) = &self.sizing { return h.edge; }
        let Some((which, _, p)) = self.size_of_window(id) else { return 0 };
        if !p.there.get() || self.moving.is_some() { return 0; }
        if p.layer.win().is_some() && crate::setapp::MAX.load(Ordering::Relaxed) { return 0; }
        let taken = match which { 1 => !matches!(self.settings_hit(x, y), None | Some(prefs::Hit::Over(_))), 3 => self.appimages_hit(x, y).is_some(), _ => self.clips_at(x, y) };
        edge(x, y, p.size, draw::corner_now(p.blur_r as f32, p.size.0 as f32, p.size.1 as f32), taken)
    }

    /// a pointer event of the windows that can be sized: true, it was this
    pub(super) fn size_event(&mut self, e: &PointerEvent) -> bool {
        match e.kind {
            PointerEventKind::Press { button: 0x110, .. } if self.sizing.is_none() && !self.mods4[0] => {
                let edge = self.size_edge(&e.surface.id(), e.position.0, e.position.1);
                if edge == 0 { return false; }
                let Some((which, page, p)) = self.size_of_window(&e.surface.id()) else { return false };
                let (size, out) = (p.size, p.output.clone());
                let screen = self.bars.iter().find(|b| b.output == out).map(|b| b.wall.size).unwrap_or((0, 0));
                if screen.0 == 0 { return false; }
                let (_, least) = self.size_plain(page, screen);
                let framed = self.size_panel(which).is_some_and(|p| p.framed);
                let place = |w: u32, h: u32| menu_place(screen, (w, h), page, (0, 0), framed);
                let (top, left) = self.glass_at.get(&e.surface.id()).map_or_else(|| place(size.0, size.1), |at| (at.1, at.0));
                // (out of the bar or the frame: its place is Settings', it only grows from there)
                let kept = self.size_panel(which).is_some_and(|p| p.join.is_some()) || menu_where(&prefs::load(), page).0 != "off";
                let fixed = kept.then(|| {
                    let ((t1, l1), (t2, l2)) = (place(size.0, size.1), place(size.0 + 100, size.1 + 100));
                    (if edge & (LEFT | RIGHT) == 0 { 0.0 } else { pull(edge & RIGHT != 0, l2 - l1) }, if edge & (TOP | BOTTOM) == 0 { 0.0 } else { pull(edge & BOTTOM != 0, t2 - t1) })
                });
                let from = [left, top, size.0 as i32, size.1 as i32];
                let fs = fit_screen(screen);
                let twice = edge & (LEFT | RIGHT) != 0 && edge & (TOP | BOTTOM) != 0 && self.size_last.take().is_some_and(|(k, t)| k == which && t.elapsed() < Duration::from_millis(400));
                self.sizing = Some(Held { which, page, edge, by: (0.0, 0.0), from, now: from, shown: from, moved: false, least: (least.0 as i32, least.1 as i32), room: (fs.0 as i32, fs.1 as i32), fixed, twice });
                true
            }
            PointerEventKind::Motion { .. } | PointerEventKind::Axis { .. } => self.sizing.is_some(),
            PointerEventKind::Release { button: 0x110, .. } => {
                let Some(h) = self.sizing else { return false };
                HELD.store(false, Ordering::Relaxed);
                // (where the hand let go: the last step may still be waiting for its frame)
                if h.moved { self.sizing = None; if h.now != h.shown { self.size_set(h.which, h.now); } self.size_keep(&h); }
                else { self.sizing = None; if h.twice { self.size_back(h.page); } else { self.size_last = Some((h.which, Instant::now())); } }
                self.size_draw(h.which);
                true
            }
            _ => false,
        }
    }

    /// the hand went `d` further: the window follows
    pub(super) fn size_by(&mut self, d: (f64, f64)) {
        let Some(mut h) = self.sizing else { return };
        let Some(z) = self.size_panel(h.which).filter(|p| p.closing.is_none()).map(|p| p.zoom as f64) else { self.sizing = None; HELD.store(false, Ordering::Relaxed); return };
        h.by = (h.by.0 + d.0 / z, h.by.1 + d.1 / z);
        if !h.moved && h.by.0.abs() + h.by.1.abs() < 4.0 { self.sizing = Some(h); return; }
        h.moved = true;
        HELD.store(true, Ordering::Relaxed);
        h.now = match h.fixed {
            None => dragged(h.from, h.edge, h.by, h.least, h.room),
            Some(k) => {
                let one = |long: i32, by: f64, k: f64, least: i32, room: i32| (long + (by * k).round() as i32).clamp(least.min(long), room.max(long));
                let (w, t) = (one(h.from[2], h.by.0, k.0, h.least.0, h.room.0 - 32), one(h.from[3], h.by.1, k.1, h.least.1, h.room.1 - 80));
                let framed = self.size_panel(h.which).is_some_and(|p| p.framed);
                let (top, left) = menu_place(self.size_screen(h.which), (w as u32, t as u32), h.page, (0, 0), framed);
                [left, top, w, t]
            }
        };
        self.sizing = Some(h);
        if h.now != h.shown { self.size_draw(h.which); }
    }
    fn size_screen(&mut self, which: u8) -> (u32, u32) {
        let out = self.size_panel(which).map(|p| p.output.clone());
        self.bars.iter().find(|b| Some(&b.output) == out.as_ref()).map(|b| b.wall.size).unwrap_or((0, 0))
    }
    fn size_draw(&mut self, which: u8) { match which { 1 => self.draw_settings(), 3 => self.draw_appimages(), _ => self.draw_clips() } }

    /// about to be drawn: the size it's dragged to goes with this picture
    pub(super) fn size_apply(&mut self, which: u8) {
        let Some(h) = self.sizing.as_mut().filter(|h| h.which == which && h.now != h.shown) else { return };
        h.shown = h.now;
        let to = h.now;
        self.size_set(which, to);
    }
    fn size_set(&mut self, which: u8, [l, t, w, h]: [i32; 4]) {
        let size = (w.max(1) as u32, h.max(1) as u32);
        let Some(p) = self.size_panel(which) else { return };
        p.size = size;
        // (what's kept of it was made for the size before)
        p.still = None;
        p.scan.clear();
        p.fade.reset();
        p.layer.set_size(size.0, size.1);
        p.layer.set_margin(t, 0, 0, l);
        let id = p.layer.wl_surface().id();
        self.glass_at.insert(id, (l, t));
        if which == 1 { if let Some(w) = &mut self.settings_win { w.base = Vec::new(); w.page_from = None; w.st.chrome = None; } }
        if which == 5 { if let Some(w) = &mut self.clip_win { w.resized(); } }
        let comp = &self.compositor;
        if let Some(p) = match which { 1 => self.settings_win.as_mut().map(|w| &mut w.p), 3 => self.appimg_win.as_mut().map(|w| &mut w.p), _ => self.clip_win.as_mut().map(|w| &mut w.p) } { let r = p.blur_r; set_blur(p, comp, r); }
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { eprintln!("sized {which} {l} {t} {w} {h} at {:.1}", prof::since_start_ms()); }
    }

    /// let go: kept, and where it is too (its near sides may have moved)
    fn size_keep(&mut self, h: &Held) {
        let [l, t, w, hh] = h.now;
        settings::write(&format!("menus.size.{}", h.page), serde_json::json!({ "w": w, "h": hh }));
        if h.fixed.is_some() { return; }
        let framed = self.size_panel(h.which).is_some_and(|p| p.framed);
        let (ct, cl) = menu_place_moved(self.size_screen(h.which), (w as u32, hh as u32), h.page, (0, 0), framed, &serde_json::Value::Null);
        settings::write(&format!("menus.moved.{}", h.page), serde_json::json!({ "x": l - cl, "y": t - ct }));
    }
    /// its own size again
    pub(super) fn size_back(&mut self, page: &str) {
        settings::unset(&format!("menus.size.{page}"));
        let which = match page { "settings" => 1, "appimages" => 3, _ => 5 };
        if self.size_panel(which).is_none_or(|p| p.closing.is_some() || !p.configured) { return; }
        let screen = self.size_screen(which);
        if screen.0 == 0 { return; }
        let ((w, h), _) = self.size_plain(page, screen);
        let framed = self.size_panel(which).is_some_and(|p| p.framed);
        let (t, l) = menu_place(screen, (w, h), page, (0, 0), framed);
        self.size_set(which, [l, t, w as i32, h as i32]);
        self.size_draw(which);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_and_sides_can_be_held() {
        let s = (1000, 800);
        assert_eq!(edge(3.0, 3.0, s, 22.0, false), LEFT | TOP);
        assert_eq!(edge(985.0, 790.0, s, 22.0, false), RIGHT | BOTTOM);
        assert_eq!(edge(18.0, 785.0, s, 22.0, false), LEFT | BOTTOM);
        assert_eq!(edge(998.0, 400.0, s, 22.0, false), RIGHT);
        assert_eq!(edge(500.0, 400.0, s, 22.0, false), 0);
        // (something to click near it keeps its place, all but the very corner)
        assert_eq!(edge(985.0, 15.0, s, 22.0, true), 0);
        assert_eq!(edge(998.0, 400.0, s, 22.0, true), 0);
        assert_eq!(edge(995.0, 5.0, s, 22.0, true), RIGHT | TOP);
        // (a very round corner: what's seen of it is further in)
        assert_eq!(edge(30.0, 30.0, s, 80.0, false), LEFT | TOP);
    }

    #[test]
    fn a_picture_laid_over_another_size() {
        // (as big: the same; twice as big: each pixel over its four; a lone colour stays it)
        let mut a = tiny_skia::Pixmap::new(6, 4).unwrap();
        for (i, b) in a.data_mut().iter_mut().enumerate() { *b = if i % 4 == 3 { 255 } else { (i * 7 % 250) as u8 }; }
        let mut b = tiny_skia::Pixmap::new(6, 4).unwrap();
        laid(&a, &mut b.as_mut(), 1.0, (0.0, 0.0));
        assert_eq!(a.data(), b.data());
        let mut c = tiny_skia::Pixmap::new(9, 9).unwrap();
        laid(&a, &mut c.as_mut(), 2.25, (-2.25, 0.0));
        assert!(c.data().iter().skip(3).step_by(4).all(|v| *v >= 254));
        a.fill(tiny_skia::Color::from_rgba8(40, 90, 200, 255));
        laid(&a, &mut c.as_mut(), 1.7, (-0.6, 0.3));
        assert!(c.data().chunks_exact(4).all(|p| p.iter().zip([40u8, 90, 200, 255]).all(|(a, b)| a.abs_diff(b) <= 1)));
    }

    #[test]
    fn the_side_across_stays() {
        let (from, least, room) = ([200, 100, 1000, 800], (700, 500), (2560, 1440));
        assert_eq!(dragged(from, RIGHT | BOTTOM, (150.0, -40.0), least, room), [200, 100, 1150, 760]);
        assert_eq!(dragged(from, LEFT | TOP, (-50.0, 30.0), least, room), [150, 130, 1050, 770]);
        assert_eq!(dragged(from, RIGHT, (60.0, 90.0), least, room), [200, 100, 1060, 800]);
        // (no smaller than it can be: its other side doesn't go along)
        assert_eq!(dragged(from, LEFT | TOP, (900.0, 900.0), least, room), [500, 400, 700, 500]);
        assert_eq!(dragged(from, RIGHT | BOTTOM, (-900.0, -900.0), least, room), [200, 100, 700, 500]);
        // (nor off the screen)
        assert_eq!(dragged(from, RIGHT | BOTTOM, (9000.0, 9000.0), least, room), [200, 100, 2360, 1340]);
        assert_eq!(dragged(from, LEFT | TOP, (-9000.0, -9000.0), least, room), [0, 0, 1200, 900]);
    }

    #[test]
    fn one_out_of_the_bar_follows_the_hand_too() {
        // (in the middle: 100 bigger is 50 to each side, so it grows twice as fast)
        assert_eq!((pull(true, -50), pull(false, -50)), (2.0, -2.0));
        // (against the bar above it: its foot goes with the hand, its head can't)
        assert_eq!((pull(true, 0), pull(false, 0)), (1.0, 0.0));
        assert_eq!((pull(true, -100), pull(false, -100)), (0.0, -1.0));
    }
}
