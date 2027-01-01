//! a closed window's last picture, shrinking a little and fading where it was (as niri does): a
//! window that's gone (closed by its app, by Super+Q, its program quit) doesn't just vanish.
//!
//! Each frame render.rs keeps a window's picture as it was drawn: its surfaces' textures (held, not
//! copied) and where they were. When the window goes, wm.rs hands that picture to its screen as a
//! ghost; render.rs draws the ghosts over the windows till they've faded.

use std::{any::Any, cell::RefCell, time::Instant};

use smithay::{
    backend::renderer::{
        element::{Element, Id, Kind, RenderElement},
        utils::{CommitCounter, OpaqueRegions},
        Frame, Renderer,
    },
    output::Output,
    utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
};

/// one surface of a window's picture: its texture and where it was, from the window's box corner
pub struct Part<T> {
    pub tex: T,
    pub geo: Rectangle<i32, Physical>,
    pub src: Rectangle<f64, BufferCoords>,
    pub transform: Transform,
    /// the window's box (its rounded corners), from its corner too
    pub clip: Rectangle<i32, Physical>,
    pub radius: f32,
    pub tex_size: Option<Size<i32, BufferCoords>>,
}

/// a window's picture as last drawn (on a screen of this scale)
pub struct Picture<T> {
    pub parts: Vec<Part<T>>,
    pub scale: f64,
    /// how see-through it was drawn (fading in or between workspaces)
    pub alpha: f32,
    /// Bedrock's own title bar and border round it, kept with it: they went at once while the
    /// window's content faded (#592)
    pub deco: Vec<Deco>,
}

/// a piece of Bedrock's own frame round a window, from the window's box corner (physical)
pub enum Deco {
    Title { buf: smithay::backend::renderer::element::memory::MemoryRenderBuffer, at: Point<f64, Physical>, size: Size<i32, Logical> },
    Ring { geo: Rectangle<i32, Physical>, radius: f32, width: f32, color: [f32; 4] },
    Solid { geo: Rectangle<i32, Physical>, color: [f32; 4] },
}

/// a window gone, its picture fading
pub struct Ghost {
    /// where its box was (on the whole desktop, logical) and how big
    pub at: Point<i32, Logical>,
    pub size: Size<i32, Logical>,
    pub start: Instant,
    pub ms: f64,
    /// its curve (Settings → Animations; a spring: the usual ease-out)
    pub ease: crate::wm::Ease,
    /// how it goes (moves.rs), and the layer it was on (a panel; None: a window)
    pub style: crate::moves::Style,
    pub layer: Option<smithay::wayland::shell::wlr_layer::Layer>,
    /// the canvas zoom it was drawn at (1: none): it fades as it was shown, not grown back
    pub zoom: f64,
    /// a Picture<the renderer's texture>
    pub pic: Box<dyn Any>,
    pub ids: Vec<Id>,
    pub commit: CommitCounter,
    /// minimised, not closed: the point it shrinks into (the bar), from its box's corner; the
    /// window it is and how far along it already was (brought back half way and put away again)
    pub to: Option<Point<f64, Logical>>,
    pub win: Option<u64>,
    pub from: f64,
    /// a panel's glass or blur, as it was, and each piece's own
    pub glass: Option<(Vec<crate::glass::Pane>, crate::glass::Look)>,
    pub mine: Vec<crate::behind::Mine>,
}

impl Ghost {
    /// how far it is, 0 to 1 (eased)
    pub fn eased(&self) -> f64 {
        let t = (self.start.elapsed().as_secs_f64() * 1000.0 / self.ms.max(1.0)).min(1.0);
        let e = match self.ease {
            crate::wm::Ease::Spring(_) => 1.0 - (1.0 - t).powi(3),
            e => crate::wm::curve_at(e, t, self.ms),
        };
        self.from + (1.0 - self.from) * e
    }

    /// how it's drawn at `e`, on a screen of this box (the whole desktop's logical)
    pub fn look(&self, e: f64, screen: Rectangle<i32, Logical>) -> crate::moves::Look {
        match self.to {
            Some(_) => {
                let (k, alpha) = min_look(e);
                crate::moves::Look { sx: k, sy: k, alpha, by: (0.0, 0.0), show: 1.0 }
            }
            None => self.style.look(1.0 - e, Rectangle::new((self.at - screen.loc).to_f64(), self.size.to_f64().upscale(self.zoom)), screen.size.to_f64()),
        }
    }

    pub fn done(&self) -> bool {
        self.start.elapsed().as_secs_f64() * 1000.0 >= self.ms
    }
}

/// how small a minimised window gets by the time it's at the bar
pub const MIN_K: f64 = 0.15;

/// a window minimised (or brought back) `p` of the way to the bar (0: in its place, 1: there):
/// its scale and how see-through. It shrinks all the way and fades mostly at the end
pub fn min_look(p: f64) -> (f64, f32) {
    let k = 1.0 - (1.0 - MIN_K) * p;
    let q = p.clamp(0.0, 1.0);
    (k, (1.0 - q * q) as f32)
}

/// the point to scale a picture about (from its corner), so scaled by `k` on top of a canvas
/// zoom `z` (about the corner) the point `t` (from the corner, as shown) stays put
pub fn about(t: (f64, f64), k: f64, z: f64) -> (f64, f64) {
    let kk = z * k;
    if (1.0 - kk).abs() > 1e-6 { (t.0 * (1.0 - k) / (1.0 - kk), t.1 * (1.0 - k) / (1.0 - kk)) } else { (0.0, 0.0) }
}

/// a screen's ghosts
#[derive(Default)]
pub struct Ghosts(pub RefCell<Vec<Ghost>>);

pub fn on(output: &Output) -> &Ghosts {
    output.user_data().insert_if_missing(Ghosts::default);
    output.user_data().get::<Ghosts>().unwrap()
}

/// a ghost's surface drawn: the held texture, faded
pub struct GhostElement<R: Renderer> {
    pub id: Id,
    pub commit: CommitCounter,
    pub tex: R::TextureId,
    pub geo: Rectangle<i32, Physical>,
    pub src: Rectangle<f64, BufferCoords>,
    pub transform: Transform,
    pub alpha: f32,
}

impl<R: Renderer> Element for GhostElement<R> {
    fn id(&self) -> &Id {
        &self.id
    }

    fn current_commit(&self) -> CommitCounter {
        self.commit
    }

    fn src(&self) -> Rectangle<f64, BufferCoords> {
        self.src
    }

    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geo
    }

    fn transform(&self) -> Transform {
        self.transform
    }

    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::default()
    }

    fn alpha(&self) -> f32 {
        self.alpha
    }

    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: Renderer> RenderElement<R> for GhostElement<R> {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        frame.render_texture_from_to(&self.tex, src, dst, damage, opaque_regions, self.transform, self.alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_look_shrinks_and_fades_to_the_bar() {
        assert_eq!(min_look(0.0), (1.0, 1.0));
        let (k, a) = min_look(1.0);
        assert!((k - MIN_K).abs() < 1e-9 && a == 0.0);
        // (smaller and fainter all the way, still fairly seen half way)
        let mut last = (2.0, 2.0f32);
        for i in 0..=20 {
            let (k, a) = min_look(i as f64 / 20.0);
            assert!(k < last.0 && a <= last.1);
            last = (k, a);
        }
        assert!(min_look(0.5).1 > 0.7);
        // (a bouncy spring past its place: a touch bigger, never more than whole)
        let (k, a) = min_look(-0.05);
        assert!(k > 1.0 && a == 1.0);
    }

    #[test]
    fn about_keeps_the_target_put() {
        // (scaled by k about the anchor, then by z about the corner: the target point maps onto itself)
        for (t, k, z) in [((300.0, 900.0), 0.4, 1.0), ((-50.0, 1200.0), 0.15, 1.0), ((120.0, 40.0), 0.6, 0.5)] {
            let a = about(t, k, z);
            let kk = z * k;
            // (the point t/z of the picture, unzoomed, lands at a + (t/z - a)·kk... shown as z·x
            // at rest: the shown target t is where the picture's point t/z lands now)
            let x = (t.0 / z, t.1 / z);
            let at = (a.0 + (x.0 - a.0) * kk, a.1 + (x.1 - a.1) * kk);
            let want = (t.0 + (x.0 * z - t.0) * k, t.1 + (x.1 * z - t.1) * k);
            assert!((at.0 - want.0).abs() < 1e-9 && (at.1 - want.1).abs() < 1e-9, "{t:?} {k} {z}: {at:?} vs {want:?}");
        }
        assert_eq!(about((10.0, 10.0), 1.0, 1.0), (0.0, 0.0));
    }
}
