//! A fullscreen game that hides the pointer keeps it on its screen. Geometry Dash plays with the
//! pointer hidden and doesn't hold it: the hand moved a little at each click, it went over to the
//! next screen unseen, and the clicks and the keys with it. The game stood there taking itself for
//! the one in front, and nothing it was played with worked any more.
//!
//! A firm push still goes over: some games hide the pointer and draw their own.

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    input::pointer::CursorImageStatus,
    reexports::wayland_server::protocol::{wl_shm, wl_surface::WlSurface},
    utils::{IsAlive, Logical, Point},
    wayland::shm::with_buffer_contents,
};

use crate::{
    shell::FullscreenSurface,
    state::{AnvilState, Backend},
};

/// how far past the edge it has to be pushed to go over
const FIRM: f64 = 500.0;
/// how much of a push is forgotten each millisecond: small moves never add up to one
const FORGOTTEN: f64 = 0.4;

/// how hard the pointer is being pushed at the edge
#[derive(Debug, Default, Clone, Copy)]
pub struct Edge {
    pushed: f64,
    at: u32,
}

impl Edge {
    /// `beyond` more past the edge, at `now` (ms): firm enough to go over?
    fn push(&mut self, beyond: f64, now: u32) -> bool {
        let since = now.wrapping_sub(self.at) as f64;
        self.at = now;
        self.pushed = (self.pushed - since * FORGOTTEN).max(0.0) + beyond;
        if self.pushed < FIRM {
            return false;
        }
        self.pushed = 0.0;
        true
    }
}

/// a pointer picture with nothing to see in it: Wine hides the pointer with one, not by saying so
fn empty(surface: &WlSurface) -> bool {
    let Some(Some(buffer)) = with_renderer_surface_state(surface, |s| s.buffer().cloned()) else { return false };
    with_buffer_contents(&buffer, |ptr, len, d| {
        if d.format != wl_shm::Format::Argb8888 || d.width <= 0 || d.height <= 0 || d.width > 256 || d.height > 256 || d.offset < 0 || d.stride < d.width * 4 {
            return false;
        }
        let need = d.offset as usize + d.stride as usize * (d.height as usize - 1) + d.width as usize * 4;
        // (inside the memory the app gave, looked at above)
        need <= len
            && (0..d.height as usize).all(|y| {
                (0..d.width as usize).all(|x| unsafe { *ptr.add(d.offset as usize + y * d.stride as usize + x * 4 + 3) } == 0)
            })
    })
    .unwrap_or(false)
}

impl<B: Backend + 'static> AnvilState<B> {
    /// the app under the pointer shows none
    pub(crate) fn pointer_unseen(&self) -> bool {
        match &self.cursor_status {
            CursorImageStatus::Hidden => true,
            CursorImageStatus::Surface(s) => s.alive() && empty(s),
            _ => false,
        }
    }

    /// the pointer going from `from` to `to`: where it may go, `to` or the edge of its screen
    pub(crate) fn kept_with_game(&mut self, from: Point<f64, Logical>, to: Point<f64, Logical>, now: u32) -> Point<f64, Logical> {
        let Some(o) = self.space.output_under(from).next().cloned() else { return to };
        let Some(g) = self.space.output_geometry(&o) else { return to };
        if g.to_f64().contains(to) || self.is_locked() || self.super_held() {
            return to;
        }
        // (no screen there: it stops by itself)
        if self.space.output_under(to).next().is_none_or(|n| *n == o) {
            return to;
        }
        let full = o.user_data().get::<FullscreenSurface>().and_then(|f| f.get());
        if full.is_none_or(|w| self.wm.focused != Some(crate::wm::win_id(&w))) || !self.pointer_unseen() {
            return to;
        }
        let edge = crate::input_handler::clamp_to_screens(&[g], to);
        let beyond = (to.x - edge.x).abs().max((to.y - edge.y).abs());
        if self.extras.edge.push(beyond, now) {
            return to;
        }
        edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_moves_never_go_over() {
        let mut e = Edge::default();
        // (ten minutes of a hand going 12 pixels up at each click, five clicks a second)
        for i in 0..3000u32 {
            assert!(!e.push(12.0, 1000 + i * 200), "at click {i}");
        }
        // (and one bigger slip)
        assert!(!e.push(300.0, 700_000));
    }

    #[test]
    fn a_firm_push_goes_over() {
        // (a mouse that says where it is 1000 times a second, and one 125 times)
        for (step, by) in [(1u32, 4.0), (8, 32.0)] {
            let mut e = Edge::default();
            let n = (1..200u32).find(|i| e.push(by, 5000 + i * step)).expect("never went over");
            assert!(n * step < 200, "{} ms", n * step);
        }
    }

    #[test]
    fn the_clock_going_round_is_no_push() {
        let mut e = Edge { pushed: 400.0, at: u32::MAX - 10 };
        assert!(!e.push(10.0, 1000));
        assert!(e.pushed < 20.0);
    }
}
