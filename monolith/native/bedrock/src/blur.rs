//! Blur behind windows that ask for it (ext-background-effect-v1: kitty's background_blur, foot's
//! blur, GTK and Qt apps): what's under them, blurred, as a see-through title bar has it: the
//! widgets, and the windows it lies over (behind.rs). Where that picture can't be had (the
//! processor draws, more windows over each other than it keeps pictures for) the wallpaper alone
//! (round.rs).

use smithay::reexports::wayland_protocols::ext::background_effect::v1::server::{
    ext_background_effect_manager_v1::{self as manager, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::{self as effect, ExtBackgroundEffectSurfaceV1},
};
use smithay::reexports::wayland_server::{
    protocol::wl_surface::WlSurface, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, Weak,
};
use smithay::utils::{Logical, Rectangle};
use smithay::wayland::compositor::{self, Cacheable, RectangleKind, RegionAttributes};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::state::{AnvilState, Backend};

/// what a surface asked to have blurred behind it (kept with the rest of its state: it changes as
/// the surface is committed)
#[derive(Debug, Clone, Default)]
pub struct Behind(Option<RegionAttributes>);
impl Cacheable for Behind {
    fn commit(&mut self, _dh: &DisplayHandle) -> Self {
        self.clone()
    }
    fn merge_into(self, into: &mut Self, _dh: &DisplayHandle) {
        *into = self;
    }
}

/// a surface has one of these at most
#[derive(Default)]
struct Has(AtomicBool);

pub fn offer<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, ExtBackgroundEffectManagerV1, _>(1, ());
}

impl<B: Backend + 'static> GlobalDispatch<ExtBackgroundEffectManagerV1, ()> for AnvilState<B> {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<ExtBackgroundEffectManagerV1>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ()).capabilities(manager::Capability::Blur);
    }
}

impl<B: Backend + 'static> Dispatch<ExtBackgroundEffectManagerV1, ()> for AnvilState<B> {
    fn request(_: &mut Self, _: &Client, m: &ExtBackgroundEffectManagerV1, req: manager::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let manager::Request::GetBackgroundEffect { id, surface } = req {
            let had = compositor::with_states(&surface, |s| s.data_map.get_or_insert_threadsafe(Has::default).0.swap(true, Ordering::AcqRel));
            if had {
                m.post_error(manager::Error::BackgroundEffectExists, "this surface has a background effect already");
                return;
            }
            init.init(id, surface.downgrade());
        }
    }
}

impl<B: Backend + 'static> Dispatch<ExtBackgroundEffectSurfaceV1, Weak<WlSurface>> for AnvilState<B> {
    fn request(_: &mut Self, _: &Client, e: &ExtBackgroundEffectSurfaceV1, req: effect::Request, surface: &Weak<WlSurface>, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        let surface = surface.upgrade().ok();
        let set = |s: &WlSurface, r: Option<RegionAttributes>| compositor::with_states(s, |st| st.cached_state.get::<Behind>().pending().0 = r);
        match req {
            effect::Request::SetBlurRegion { region } => match surface {
                Some(s) => set(&s, region.map(|r| compositor::get_region_attributes(&r))),
                None => e.post_error(effect::Error::SurfaceDestroyed, "the surface is gone"),
            },
            effect::Request::Destroy => {
                if let Some(s) = surface {
                    set(&s, None);
                    compositor::with_states(&s, |st| st.data_map.get_or_insert_threadsafe(Has::default).0.store(false, Ordering::Release));
                }
            }
            _ => {}
        }
    }
}

/// the most pieces drawn behind one window (a client's region can have any number)
const MOST: usize = 32;
/// the most steps of a region gone through (each drawing), and looked at
const STEPS: (usize, usize) = (256, 8192);

/// the parts of a window's box `geo` to blur behind (both in its surface's own coordinates)
pub fn parts(surface: &WlSurface, geo: Rectangle<i32, Logical>) -> Vec<Rectangle<i32, Logical>> {
    compositor::with_states(surface, |s| {
        if !s.cached_state.has::<Behind>() {
            return Vec::new();
        }
        s.cached_state.get::<Behind>().current().0.as_ref().map_or(Vec::new(), |r| pieces(&r.rects, geo))
    })
}

/// a region's rectangles, added and taken away in turn, inside `geo`; none over another. One with
/// too many steps isn't blurred at all: stopped part way it blurred what a later step took out (#1259)
fn pieces(rects: &[(RectangleKind, Rectangle<i32, Logical>)], geo: Rectangle<i32, Logical>) -> Vec<Rectangle<i32, Logical>> {
    let mut out: Vec<Rectangle<i32, Logical>> = Vec::new();
    // (from the end: what was there before the last step over all of the window doesn't count)
    let mut steps = Vec::new();
    for (i, (kind, r)) in rects.iter().rev().enumerate() {
        if steps.len() >= STEPS.0 || i >= STEPS.1 {
            return out;
        }
        let Some(r) = r.intersection(geo).filter(|r| !r.is_empty()) else { continue };
        steps.push((kind, r));
        if r == geo {
            break;
        }
    }
    for (kind, r) in steps.into_iter().rev() {
        out = Rectangle::subtract_rects_many_in_place(out, [r]);
        if matches!(kind, RectangleKind::Add) {
            // (all of it: one piece, whatever was there)
            if r == geo {
                out.clear();
            }
            out.push(r);
        }
    }
    out.truncate(MOST);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_s_pieces_stay_inside_the_window_and_apart() {
        let r = |x: i32, y: i32, w: i32, h: i32| Rectangle::<i32, Logical>::new((x, y).into(), (w, h).into());
        let geo = r(10, 10, 100, 80);
        let area = |v: &[Rectangle<i32, Logical>]| v.iter().map(|r| r.size.w * r.size.h).sum::<i32>();
        use RectangleKind::{Add, Subtract};
        assert!(pieces(&[], geo).is_empty());
        // (kitty's: as big as can be)
        assert_eq!(pieces(&[(Add, r(0, 0, i32::MAX, i32::MAX))], geo), [geo]);
        assert_eq!(pieces(&[(Add, r(20, 20, 5, 5)), (Add, geo)], geo), [geo]);
        let two = pieces(&[(Add, r(0, 0, 30, 30)), (Add, r(20, 20, 30, 30))], geo);
        assert_eq!(area(&two), 400 + 900 - 100);
        let hole = pieces(&[(Add, geo), (Subtract, r(20, 20, 10, 10))], geo);
        assert_eq!(area(&hole), 8000 - 100);
        assert!(hole.iter().all(|p| p.intersection(r(20, 20, 10, 10)).is_none_or(|i| i.is_empty())));
        assert!(pieces(&[(Add, r(500, 500, 10, 10))], geo).is_empty());
        let many: Vec<_> = (0..200).map(|i| (Add, r(10 + i % 100, 10 + i / 100 * 2, 1, 1))).collect();
        assert_eq!(pieces(&many, geo).len(), MOST);
        // (however many steps before the last one over all of it (#1259))
        for n in [255, 256, 5000] {
            let mut all = vec![(Add, geo); n];
            all.push((Subtract, geo));
            assert!(pieces(&all, geo).is_empty(), "{n}");
            all.push((Add, r(20, 20, 5, 5)));
            assert_eq!(pieces(&all, geo), [r(20, 20, 5, 5)], "{n}");
        }
        // (too many to work out: none, never a part)
        let mut far = vec![(Add, r(20, 20, 30, 30)); 300];
        far.push((Subtract, r(20, 20, 30, 30)));
        assert!(pieces(&far, geo).is_empty());
    }
}
