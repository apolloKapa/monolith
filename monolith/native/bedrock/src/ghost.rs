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
    /// the canvas zoom it was drawn at (1: none): it fades as it was shown, not grown back
    pub zoom: f64,
    /// a Picture<the renderer's texture>
    pub pic: Box<dyn Any>,
    pub ids: Vec<Id>,
    pub commit: CommitCounter,
}

impl Ghost {
    /// how far it is, 0 to 1 (eased): it shrinks to 92 % and fades out
    pub fn eased(&self) -> f64 {
        let t = (self.start.elapsed().as_secs_f64() * 1000.0 / self.ms.max(1.0)).min(1.0);
        match self.ease {
            crate::wm::Ease::Spring(_) => 1.0 - (1.0 - t).powi(3),
            e => crate::wm::curve_at(e, t),
        }
    }

    pub fn done(&self) -> bool {
        self.start.elapsed().as_secs_f64() * 1000.0 >= self.ms
    }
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
