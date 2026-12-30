//! The wallpaper menu's grid as rows of their own. A scrolled grid is the same cards a little
//! further up, yet the whole screen was put together and sent anew for each step of it (7 ms and
//! 15 MB on a 1440p screen, more than a 240 Hz screen has time for). Once the menu is open and
//! still, each row is a surface under the menu's own (a subsurface, wallpick::Apart says where):
//! a step of the scroll only says where they are now, and a row is drawn when it comes into view
//! or something on it changes, no more of it sent than that. Anything else that moves (opening,
//! another tab or view, closing) is drawn in one picture as before.

use smithay_client_toolkit::shm::slot::SlotPool;
use wayland_client::protocol::{wl_shm, wl_subsurface::WlSubsurface, wl_surface::WlSurface};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use crate::{wallpick::{Apart, Cell, RowOut}, ExactBuffer};

pub struct Shelf {
    pub surface: WlSurface,
    pub sub: WlSubsurface,
    pub viewport: WpViewport,
    pub pool: SlotPool,
    /// the row on it, its cards as drawn (none: nothing on it), and its size in px
    row: usize,
    cells: Vec<Cell>,
    size: (i32, i32),
    /// where it is and what of it shows (logical: x, y, from its top, how much); None: not shown
    at: Option<[i32; 4]>,
}

impl Shelf {
    pub fn new(surface: WlSurface, sub: WlSubsurface, viewport: WpViewport, pool: SlotPool) -> Shelf { Shelf { surface, sub, viewport, pool, row: 0, cells: Vec::new(), size: (0, 0), at: None } }
    fn hide(&mut self) {
        if self.at.take().is_none() && self.cells.is_empty() { return; }
        self.cells.clear();
        self.surface.attach(None, 0, 0);
        self.surface.commit();
    }
}
impl Drop for Shelf {
    fn drop(&mut self) { self.viewport.destroy(); self.sub.destroy(); self.surface.destroy(); }
}

/// what of a row `h` tall at `y` shows between `top` and `bottom` (all px, whole logical ones at
/// scale `s`): where its first shown line is on the screen, which of its own lines that is, how
/// many; None: all of it is out of view
pub fn shown(y: i32, h: i32, (top, bottom): (i32, i32), s: i32) -> Option<(i32, i32, i32)> {
    let s = s.max(1);
    let y = y.div_euclid(s);
    let (h, top, bottom) = (h / s, top.div_euclid(s), bottom.div_euclid(s));
    let (a, b) = (y.max(top), (y + h).min(bottom));
    (b > a).then_some((a, a - y, b - a))
}

/// the parts of a row to send: the cards that aren't as they were (x, how wide), all of it when it's
/// another row's surface
fn changed(was: Option<&[Cell]>, now: &[Cell], w: i32) -> Vec<(i32, i32)> {
    match was {
        Some(o) if o.len() == now.len() && o.iter().zip(now).all(|(a, b)| (a.x, a.w) == (b.x, b.w)) => o.iter().zip(now).filter(|(a, b)| a.key != b.key).map(|(_, b)| (b.x, b.w)).collect(),
        _ => vec![(0, w)],
    }
}

/// the rows put where they are now, with the parent's next commit. `more` makes a surface; `draw`
/// draws a row on its picture
pub fn put(shelves: &mut Vec<Shelf>, ap: Option<&Apart>, s: i32, mut more: impl FnMut() -> Option<Shelf>, mut draw: impl FnMut(&RowOut, &mut [u8], i32, i32)) {
    let Some(ap) = ap else { for q in shelves.iter_mut() { q.hide(); } return };
    let s = s.max(1);
    let up = |v: i32| (v + s - 1) / s * s;
    let size = (up(ap.w), up(ap.h));
    let seen: Vec<(&RowOut, (i32, i32, i32))> = ap.rows.iter().filter_map(|r| Some((r, shown(r.y, size.1, ap.room, s)?))).collect();
    // (a row keeps its surface; one come into view takes one of a row gone from it)
    let mut free: Vec<usize> = (0..shelves.len()).filter(|&i| shelves[i].at.is_none() || !seen.iter().any(|(r, _)| r.n == shelves[i].row)).collect();
    let mut mine: Vec<Option<usize>> = seen.iter().map(|(r, _)| shelves.iter().position(|q| q.at.is_some() && q.row == r.n)).collect();
    for m in mine.iter_mut().filter(|m| m.is_none()) {
        *m = free.pop().or_else(|| { shelves.push(more()?); Some(shelves.len() - 1) });
    }
    for i in free { shelves[i].hide(); }
    for ((r, (y, from, tall)), i) in seen.into_iter().zip(mine) {
        let Some(q) = i.and_then(|i| shelves.get_mut(i)) else { continue };
        let same = q.at.is_some() && q.row == r.n && q.size == size;
        let parts = changed(same.then_some(&q.cells[..]), &r.cells, size.0);
        let mut touched = false;
        if !parts.is_empty() {
            let Ok((buffer, canvas)) = q.pool.buffer_exact(size.0, size.1, size.0 * 4, wl_shm::Format::Argb8888) else { continue };
            canvas.fill(0);
            draw(r, canvas, size.0, size.1);
            q.surface.set_buffer_scale(s);
            for (x, w) in parts { q.surface.damage_buffer(x, 0, w, size.1); }
            if buffer.attach_to(&q.surface).is_err() { continue; }
            (q.row, q.size) = (r.n, size);
            q.cells.clone_from(&r.cells);
            touched = true;
        }
        let at = [ap.x / s, y, from, tall];
        if q.at.is_none_or(|o| (o[0], o[1]) != (at[0], at[1])) { q.sub.set_position(at[0], at[1]); }
        if q.at.is_none_or(|o| (o[2], o[3]) != (at[2], at[3])) || !same {
            q.viewport.set_source(0.0, from as f64, (size.0 / s) as f64, tall as f64);
            q.viewport.set_destination(size.0 / s, tall);
            touched = true;
        }
        q.at = Some(at);
        if touched { q.surface.commit(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a row shows only inside the grid's room, and moves in whole logical px
    #[test]
    fn a_row_shows_in_the_grids_room() {
        assert_eq!(shown(100, 280, (80, 1400), 1), Some((100, 0, 280)));
        // (scrolled half out at the top, and at the bottom)
        assert_eq!(shown(-20, 280, (80, 1400), 1), Some((80, 100, 180)));
        assert_eq!(shown(1300, 280, (80, 1400), 1), Some((1300, 0, 100)));
        assert_eq!(shown(-200, 280, (80, 1400), 1), None);
        assert_eq!(shown(1400, 280, (80, 1400), 1), None);
        // (twice as sharp: the same places, in logical px)
        assert_eq!(shown(-41, 560, (160, 2800), 2), Some((80, 101, 179)));
    }

    /// only the cards that changed are sent; another row on the surface, or other places: all of it
    #[test]
    fn only_what_changed_is_sent() {
        let row = |k: [u64; 3]| -> Vec<Cell> { k.iter().enumerate().map(|(i, k)| Cell { n: i, idx: i, x: i as i32 * 100, w: 90, key: *k }).collect() };
        assert_eq!(changed(None, &row([1, 2, 3]), 300), [(0, 300)]);
        assert!(changed(Some(&row([1, 2, 3])), &row([1, 2, 3]), 300).is_empty());
        assert_eq!(changed(Some(&row([1, 2, 3])), &row([1, 9, 3]), 300), [(100, 90)]);
        assert_eq!(changed(Some(&row([1, 2, 3])[..2]), &row([1, 2, 3]), 300), [(0, 300)]);
    }
}
