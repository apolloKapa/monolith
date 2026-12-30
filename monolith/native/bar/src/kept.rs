//! Finished pixels kept to be used again. What a style lays on a menu's page and on its buttons
//! (Manga's screentone and focus lines, Frutiger Aero's gloss) was worked out anew at every
//! picture, always the same: with a song playing, more than a third of what drawing the control
//! center took. Kept by what it depends on, and used only where what's under it is the very same as
//! then, pixel for pixel: the picture is what it would have been, whatever changed.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use tiny_skia::PixmapMut;

struct Done { key: u64, used: u32, under: Vec<u8>, out: Vec<u8> }
#[derive(Default)]
struct Kept { l: Vec<Done>, bytes: usize, n: u32, at: Option<std::time::Instant> }
thread_local! { static KEPT: RefCell<Kept> = RefCell::new(Kept::default()); }

/// the most kept (bytes): a big menu's page and all its buttons, before and after
const MOST: usize = 16_000_000;
/// the same thing over different things (a button and the button pointed at): so many of each
const EACH: usize = 4;

/// `draw` done on the box (x0, y0) to (x1, y1) of `pm`, or what it made there before with the same
/// `key` (everything it goes by but the pixels) over the same pixels
pub fn over(pm: &mut PixmapMut, key: impl Hash, (x0, y0, x1, y1): (i32, i32, i32, i32), draw: impl FnOnce(&mut PixmapMut)) {
    let (cw, ch) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0, x1, y1) = (x0.max(0), y0.max(0), x1.min(cw), y1.min(ch));
    if x0 >= x1 || y0 >= y1 { return; }
    let (bw, bh) = (((x1 - x0) * 4) as usize, (y1 - y0) as usize);
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    (key, bw, bh).hash(&mut hs);
    let key = hs.finish();
    let rows = move || (0..bh).map(move |j| { let i = ((y0 + j as i32) * cw + x0) as usize * 4; (j * bw, i) });
    let hit = KEPT.with(|k| {
        let mut k = k.borrow_mut();
        k.n = k.n.wrapping_add(1);
        let n = k.n;
        let data = pm.data_mut();
        let Some(e) = k.l.iter_mut().find(|e| e.key == key && rows().all(|(j, i)| data[i..i + bw] == e.under[j..j + bw])) else { return false };
        for (j, i) in rows() { data[i..i + bw].copy_from_slice(&e.out[j..j + bw]); }
        e.used = n;
        true
    });
    if hit { return; }
    let copy = |d: &[u8]| { let mut v = Vec::with_capacity(bw * bh); for (_, i) in rows() { v.extend_from_slice(&d[i..i + bw]); } v };
    let under = copy(pm.data_mut());
    draw(pm);
    let out = copy(pm.data_mut());
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        let size = under.len() + out.len();
        if size > MOST { return; }
        if k.l.iter().filter(|e| e.key == key).count() >= EACH { k.drop_oldest(Some(key)); }
        while k.bytes + size > MOST { if !k.drop_oldest(None) { break; } }
        let n = k.n;
        k.bytes += size;
        k.at = Some(std::time::Instant::now());
        k.l.push(Done { key, used: n, under, out });
    });
}
impl Kept {
    fn drop_oldest(&mut self, key: Option<u64>) -> bool {
        let n = self.n;
        let Some(i) = (0..self.l.len()).filter(|i| key.is_none_or(|k| self.l[*i].key == k)).max_by_key(|i| n.wrapping_sub(self.l[*i].used)) else { return false };
        let e = self.l.swap_remove(i);
        self.bytes -= e.under.len() + e.out.len();
        true
    }
}

/// once a second: nothing asked for in the last ten, all of it let go (no menu's open). True:
/// something went (the shell then hands the room back: a look through Settings' styles left 15 MB
/// of it free in the shell's own keeping until something else gave memory back)
pub fn rest() -> bool {
    thread_local! { static SEEN: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) }; }
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.l.is_empty() { return false; }
        let (n, idle) = SEEN.with(|s| s.get());
        let idle = if n == k.n { idle + 1 } else { 0 };
        SEEN.with(|s| s.set((k.n, idle)));
        if idle < 10 { return false; }
        *k = Kept { n: k.n, ..Kept::default() };
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn px(pm: &tiny_skia::Pixmap, x: u32, y: u32) -> u8 { pm.data()[((y * pm.width() + x) * 4) as usize] }
    #[test]
    fn used_only_over_the_same_pixels() {
        let made = std::cell::Cell::new(0);
        let go = |pm: &mut tiny_skia::Pixmap, key: u8, x: i32| over(&mut pm.as_mut(), key, (x, 2, x + 20, 12), |pm| { made.set(made.get() + 1); let w = pm.width() as i32; for y in 2..12 { for xx in x.max(0)..(x + 20).min(w) { let i = ((y * w + xx) * 4) as usize; pm.data_mut()[i] += 7 + key; } } });
        let new = |v: u8| { let mut p = tiny_skia::Pixmap::new(60, 20).unwrap(); p.data_mut().fill(v); p };
        let mut a = new(10); go(&mut a, 1, 5);
        // (somewhere else on it, over the same: the kept one, and it's laid there)
        let mut b = new(10); go(&mut b, 1, 30);
        assert_eq!((made.get(), px(&a, 6, 3), px(&b, 31, 3), px(&b, 6, 3)), (1, 18, 18, 10));
        // (over something else, by one pixel; and with another key: made anew)
        let mut c = new(10); c.data_mut()[(5 * 60 + 9) * 4] = 11; go(&mut c, 1, 5);
        assert_eq!((made.get(), px(&c, 9, 5), px(&c, 10, 5)), (2, 19, 18));
        let mut d = new(10); go(&mut d, 2, 5);
        assert_eq!((made.get(), px(&d, 6, 3)), (3, 19));
        // (half off the picture: its own size, not the whole one's)
        let mut e = new(10); go(&mut e, 1, -10);
        assert_eq!((made.get(), px(&e, 9, 3), px(&e, 10, 3)), (4, 18, 10));
    }
    #[test]
    fn it_never_grows_past_its_share() {
        for i in 0..40u32 { let mut p = tiny_skia::Pixmap::new(500, 500).unwrap(); p.data_mut().fill(i as u8); over(&mut p.as_mut(), i, (0, 0, 500, 500), |_| {}); }
        for i in 0..9u8 { let mut p = tiny_skia::Pixmap::new(50, 50).unwrap(); p.data_mut().fill(i); over(&mut p.as_mut(), "same", (0, 0, 50, 50), |_| {}); }
        KEPT.with(|k| { let k = k.borrow(); assert!(k.bytes <= MOST && k.bytes == k.l.iter().map(|e| e.under.len() * 2).sum::<usize>() && k.l.iter().filter(|e| e.under.len() == 10_000).count() == EACH, "{} in {}", k.bytes, k.l.len()); });
    }
}
