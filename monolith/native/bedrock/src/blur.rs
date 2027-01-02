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

/// the most pieces drawn behind one window (a client's region can have any number). A round box is
/// one of them, however many rows its corners were sent as: `rounded`
const MOST: usize = 32;
/// the most pieces looked at to find those
const LOOKED: usize = 512;
/// the most steps of a region gone through (once each time it changes), and looked at
const STEPS: (usize, usize) = (512, 8192);

/// one piece to blur behind: what it covers, and the box its corners (`r`) are those of: bigger
/// where a side has no round corners (a menu coming out of the bar: square there)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub at: Rectangle<i32, Logical>,
    pub of: Rectangle<i32, Logical>,
    pub r: f32,
}

/// the parts last worked out for a surface, and from what
#[derive(Default)]
struct Worked(std::sync::Mutex<Option<(Vec<(RectangleKind, Rectangle<i32, Logical>)>, Rectangle<i32, Logical>, bool, Vec<Part>)>>);

/// the parts of a window's box `geo` to blur behind (both in its surface's own coordinates).
/// `past`: what's drawn is kept inside `geo`, so a box may reach past it
pub fn parts(surface: &WlSurface, geo: Rectangle<i32, Logical>, past: bool) -> Vec<Part> {
    compositor::with_states(surface, |s| {
        if !s.cached_state.has::<Behind>() {
            return Vec::new();
        }
        let mut now = s.cached_state.get::<Behind>();
        let Some(r) = now.current().0.as_ref() else { return Vec::new() };
        // (asked for each frame: worked out when it changes)
        let worked = s.data_map.get_or_insert_threadsafe(Worked::default);
        let mut worked = worked.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = worked.as_ref().filter(|w| w.1 == geo && w.2 == past && same(&w.0, &r.rects)) {
            return w.3.clone();
        }
        let parts = rounded(pieces(&r.rects, geo), geo, past);
        *worked = Some((r.rects.clone(), geo, past, parts.clone()));
        parts
    })
}

/// the same region, step by step
fn same(a: &[(RectangleKind, Rectangle<i32, Logical>)], b: &[(RectangleKind, Rectangle<i32, Logical>)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.1 == b.1 && matches!(a.0, RectangleKind::Add) == matches!(b.0, RectangleKind::Add))
}

/// pieces that are a round box cut into rows, put together as that box again: one piece with a
/// corner. A region is rectangles alone, so a menu with round corners comes as its middle and a
/// row or more for each step of the curve: over 32 of them with big corners, and those past the
/// 32nd weren't blurred: a strip along the menu's top and bottom stayed sharp
fn rounded(pieces: Vec<Rectangle<i32, Logical>>, geo: Rectangle<i32, Logical>, past: bool) -> Vec<Part> {
    let flat = |r: &Rectangle<i32, Logical>| Part { at: *r, of: *r, r: 0.0 };
    // (those that touch belong together)
    let mut groups: Vec<(Rectangle<i32, Logical>, Vec<Rectangle<i32, Logical>>)> = Vec::new();
    if pieces.len() >= 3 {
        for p in pieces {
            let (mut whole, mut mine) = (p, vec![p]);
            groups.retain_mut(|(b, v)| {
                let meet = b.overlaps_or_touches(whole) && v.iter().any(|q| mine.iter().any(|m| m.overlaps_or_touches(*q)));
                if meet {
                    whole = whole.merge(*b);
                    mine.append(v);
                }
                !meet
            });
            groups.push((whole, mine));
        }
    } else {
        return pieces.iter().map(flat).collect();
    }
    let mut out: Vec<Part> = Vec::new();
    for (b, mut v) in groups {
        match round_box(b, &mut v, geo, past) {
            Some(p) => out.push(p),
            None => out.extend(v.iter().map(flat)),
        }
    }
    out.truncate(MOST);
    out
}

/// the box with round corners these rows are (`b`: all they cover), when that's what they are
fn round_box(b: Rectangle<i32, Logical>, rows: &mut [Rectangle<i32, Logical>], geo: Rectangle<i32, Logical>, past: bool) -> Option<Part> {
    if rows.len() < 3 {
        return None;
    }
    rows.sort_by_key(|r| r.loc.y);
    // (one under the other, nothing left out)
    if rows.windows(2).any(|w| w[0].loc.y + w[0].size.h != w[1].loc.y) {
        return None;
    }
    let sides = |r: &Rectangle<i32, Logical>| (r.loc.x - b.loc.x, b.loc.x + b.size.w - r.loc.x - r.size.w);
    let left = rows.iter().any(|r| sides(r).0 > 0);
    let right = rows.iter().any(|r| sides(r).1 > 0);
    let full = |r: &&Rectangle<i32, Logical>| sides(r) == (0, 0);
    let top: i32 = rows.iter().take_while(|r| !full(r)).map(|r| r.size.h).sum();
    let low: i32 = rows.iter().rev().take_while(|r| !full(r)).map(|r| r.size.h).sum();
    let r = top.max(low);
    if r < 2 || top + low > b.size.h || (top != 0 && low != 0 && top != low) {
        return None;
    }
    // (each row as far in as a circle is there, give or take what it's rounded to)
    let near = |inset: i32, y: i32| {
        let (rf, d) = (r as f32, r as f32 - y as f32 - 0.5);
        let want = if y < r { rf - (rf * rf - d * d).max(0.0).sqrt() } else { 0.0 };
        (inset as f32 - want).abs() <= 3.0
    };
    for p in rows.iter() {
        let (l, e) = sides(p);
        if (left && right && l != e) || (top > 0 && low > 0 && p.loc.y - b.loc.y >= top && p.loc.y - b.loc.y < b.size.h - low && (l, e) != (0, 0)) {
            return None;
        }
        for y in [p.loc.y - b.loc.y, p.loc.y + p.size.h - 1 - b.loc.y] {
            let from = if top > 0 && y < top { y } else if low > 0 { b.size.h - 1 - y } else { r };
            if !near(l.max(e), from) {
                return None;
            }
        }
    }
    // (a side with no corners: the box goes on past it)
    let mut of = b;
    let out = |touches: bool| past && touches;
    if top == 0 {
        if !out(b.loc.y <= geo.loc.y) { return None; }
        of.loc.y -= r;
        of.size.h += r;
    }
    if low == 0 {
        if !out(b.loc.y + b.size.h >= geo.loc.y + geo.size.h) { return None; }
        of.size.h += r;
    }
    if !left {
        if !out(b.loc.x <= geo.loc.x) { return None; }
        of.loc.x -= r;
        of.size.w += r;
    }
    if !right {
        if !out(b.loc.x + b.size.w >= geo.loc.x + geo.size.w) { return None; }
        of.size.w += r;
    }
    // (a little rounder than it was asked for: under the soft edge of what's drawn over it)
    Some(Part { at: b, of, r: (r as f32 + 1.0).min(of.size.w.min(of.size.h) as f32 / 2.0) })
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
    out.truncate(LOOKED);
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
        assert_eq!(rounded(pieces(&many, geo), geo, true).len(), MOST);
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

    /// the rows a box with round corners is sent as (Monolith's hub::blur_rects)
    fn sent(w: i32, h: i32, r: i32) -> Vec<Rectangle<i32, Logical>> {
        let mut v = vec![Rectangle::new((0, r).into(), (w, h - 2 * r).into())];
        for y in 0..r {
            let dy = r as f32 - y as f32 - 0.5;
            let i = (r as f32 - ((r * r) as f32 - dy * dy).max(0.0).sqrt()).ceil() as i32 + 1;
            for y in [y, h - 1 - y] {
                v.push(Rectangle::new((i, y).into(), (w - 2 * i, 1).into()));
            }
        }
        v
    }

    /// a menu's round corners are one piece again, at any size, wherever it is: all of it blurred
    #[test]
    fn a_round_box_is_one_piece() {
        let add = |v: Vec<Rectangle<i32, Logical>>| v.into_iter().map(|r| (RectangleKind::Add, r)).collect::<Vec<_>>();
        let on = |v: Vec<Rectangle<i32, Logical>>, geo| rounded(pieces(&add(v), geo), geo, true);
        for r in [3, 7, 16, 24, 41, 60, 100] {
            let geo = Rectangle::from_size((900, 600).into());
            assert_eq!(on(sent(900, 600, r), geo), [Part { at: geo, of: geo, r: r as f32 + 1.0 }], "{r}");
            // (a window's: never past its own box)
            assert_eq!(rounded(pieces(&add(sent(900, 600, r)), geo), geo, false).len(), 1);
            // (two cards of a pile)
            let big = Rectangle::from_size((900, 1300).into());
            let two: Vec<_> = sent(900, 600, r).into_iter().chain(sent(900, 600, r).into_iter().map(|mut q| { q.loc.y += 640; q })).collect();
            assert_eq!(on(two, big).iter().map(|p| (p.at.loc.y, p.at.size.h)).collect::<std::collections::BTreeSet<_>>(), [(0, 600), (640, 600)].into());
            // (coming out of each side of the screen: square there, its box going on past it)
            for (side, off) in [(0, (0, -r)), (1, (0, 0)), (2, (-r, 0)), (3, (0, 0))] {
                let (w, h) = if side < 2 { (900, 600 + r) } else { (900 + r, 600) };
                let rows: Vec<_> = sent(w, h, r).into_iter().map(|mut q| { q.loc += off.into(); q }).collect();
                assert_eq!(on(rows.clone(), geo), [Part { at: geo, of: Rectangle::new(off.into(), (w, h).into()), r: r as f32 + 1.0 }], "{r} side {side}");
                assert!(rounded(pieces(&add(rows), geo), geo, false).iter().all(|p| p.of == p.at), "a window's stays inside it");
            }
        }
    }

    /// what isn't a round box stays as it was sent: a cut corner, a cross, steps
    #[test]
    fn other_shapes_stay_as_they_are() {
        let geo = Rectangle::<i32, Logical>::from_size((300, 200).into());
        let r = |x: i32, y: i32, w: i32, h: i32| Rectangle::<i32, Logical>::new((x, y).into(), (w, h).into());
        let cut: Vec<_> = std::iter::once(r(0, 0, 300, 182)).chain((0..18).map(|y| r(0, 182 + y, 300 - y - 2, 1))).collect();
        let cross = vec![r(100, 0, 100, 50), r(0, 50, 300, 100), r(100, 150, 100, 20), r(100, 170, 100, 20), r(100, 190, 100, 10)];
        let steps: Vec<_> = (0..10).map(|i| r(i * 10, i * 20, 300 - i * 20, 20)).collect();
        for v in [cut, cross, steps] {
            let got = rounded(v.clone(), geo, true);
            assert_eq!(got.len(), v.len());
            assert!(got.iter().all(|p| p.r == 0.0 && p.at == p.of && v.contains(&p.at)));
        }
    }
}
