//! Monolith's glass (protocols/monolith-glass-v1.xml): the shell says where its panels are glass,
//! and what's really behind them is drawn there (behind.rs), frosted and bent. Strata asks for its
//! window too (shell/element.rs draws that). Only Monolith's own ask; any other app's blur comes through ext-background-effect (blur.rs).
#![allow(non_camel_case_types, non_upper_case_globals, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs, clippy::all)]

pub mod server {
    use smithay::reexports::wayland_server;
    use smithay::reexports::wayland_server::protocol::*;
    pub mod __interfaces {
        use smithay::reexports::wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/monolith-glass-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_server_code!("protocols/monolith-glass-v1.xml");
}

use self::server::{
    monolith_glass_manager_v1::{self as manager, MonolithGlassManagerV1},
    monolith_glass_surface_v1::{self as glass, MonolithGlassSurfaceV1},
};
use smithay::reexports::wayland_server::{protocol::wl_surface::WlSurface, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, Weak};
use smithay::wayland::compositor;

use crate::state::{AnvilState, Backend};

/// a pane of glass, in its surface's own coordinates
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    /// how much it is glass (a menu fading in)
    pub k: f32,
    /// the rows it shows in (None: all of it)
    pub rows: Option<(f32, f32)>,
    /// bent at its edge (else only frosted)
    pub lens: bool,
    /// its continuous corner (draw::smooth_corner in the shell): reach and power
    pub corner: (f32, f32),
    /// the curves joining it to the screen's edge: size, the row they start at, hanging from it
    pub ears: Option<(f32, f32, bool)>,
    /// one of its corners cut out round, as wide and tall as it is (the curve where the Frame's
    /// sides meet): 1 top left, 2 top right, 3 bottom left, 4 bottom right, 0 none
    pub cut: u8,
    /// all of a window, whatever its size is now (Strata's)
    pub all: bool,
}

/// how the glass shows what's behind it
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub frost: f32,
    pub vivid: f32,
    pub tint: [f32; 3],
    pub mix: f32,
    pub dark: bool,
    pub limit: f32,
}
impl Default for Look {
    fn default() -> Self {
        Look { frost: 1.4, vivid: 1.15, tint: [16.0 / 255.0, 16.0 / 255.0, 20.0 / 255.0], mix: 0.34, dark: true, limit: 0.0 }
    }
}

/// what a surface asked. It counts at once, not from the surface's next picture: the shell says
/// it right before or after the picture it goes with, in the same breath
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub panes: Vec<Pane>,
    pub look: Look,
}
#[derive(Default)]
struct Kept(std::sync::Mutex<Asked>);

/// the most panes of one surface (a page of Settings has a few dozen cards)
const MOST: usize = 256;

pub fn offer<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, MonolithGlassManagerV1, _>(4, ());
}

impl<B: Backend + 'static> GlobalDispatch<MonolithGlassManagerV1, ()> for AnvilState<B> {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<MonolithGlassManagerV1>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ());
    }
    /// not offered where the processor does the drawing: no picture of what's behind is made
    /// there, and the shell keeps its own glass, which is drawn on its side
    fn can_view(_: Client, _: &()) -> bool {
        crate::behind::can()
    }
}

impl<B: Backend + 'static> Dispatch<MonolithGlassManagerV1, ()> for AnvilState<B> {
    fn request(_: &mut Self, _: &Client, _: &MonolithGlassManagerV1, req: manager::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let manager::Request::GetGlass { id, surface } = req {
            // (a second one for a surface: both say the same thing, nothing is an error here)
            init.init(id, surface.downgrade());
        }
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]])).map(|v| if v.is_finite() { v } else { 0.0 }).collect()
}

/// the panes in a list of numbers (16 each); ones with no size or far too big are left out
pub fn panes_of(v: &[f32]) -> Vec<Pane> {
    v.chunks_exact(16)
        .take(MOST)
        .filter(|p| p[2] >= 2.0 && p[3] >= 2.0 && p[2] <= 32768.0 && p[3] <= 32768.0 && p[0].abs() <= 65536.0 && p[1].abs() <= 65536.0)
        .map(|p| Pane {
            x: p[0],
            y: p[1],
            w: p[2],
            h: p[3],
            r: p[4].clamp(0.0, p[2].min(p[3]) / 2.0),
            k: p[5].clamp(0.0, 1.0),
            rows: (p[7] > p[6]).then_some((p[6], p[7])),
            lens: p[8] < 0.5,
            corner: (p[9].max(0.0), p[10].clamp(0.0, 64.0)),
            ears: (p[11] > 0.0).then_some((p[11], p[12], p[13] > 0.5)),
            cut: p[15].clamp(0.0, 4.0) as u8,
            all: p[14] > 0.5,
        })
        .collect()
}

pub fn look_of(v: &[f32]) -> Option<Look> {
    (v.len() >= 8).then(|| Look {
        frost: v[0].clamp(0.0, 64.0),
        vivid: v[1].clamp(0.0, 3.0),
        tint: [v[2].clamp(0.0, 1.0), v[3].clamp(0.0, 1.0), v[4].clamp(0.0, 1.0)],
        mix: v[5].clamp(0.0, 1.0),
        dark: v[6] > 0.5,
        limit: v[7].clamp(0.0, 1.0),
    })
}

impl<B: Backend + 'static> Dispatch<MonolithGlassSurfaceV1, Weak<WlSurface>> for AnvilState<B> {
    fn request(_: &mut Self, _: &Client, _: &MonolithGlassSurfaceV1, req: glass::Request, surface: &Weak<WlSurface>, _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        let Ok(surface) = surface.upgrade() else { return };
        let set = |f: &mut dyn FnMut(&mut Asked)| compositor::with_states(&surface, |st| f(&mut st.data_map.get_or_insert_threadsafe(Kept::default).0.lock().unwrap_or_else(|e| e.into_inner())));
        match req {
            glass::Request::SetPanes { panes } => {
                let p = panes_of(&floats(&panes));
                set(&mut |a| a.panes = p.clone());
            }
            // (a page with many: the rest of them, a message holds only so much)
            glass::Request::AddPanes { panes } => {
                let p = panes_of(&floats(&panes));
                set(&mut |a| { let room = MOST.saturating_sub(a.panes.len()); a.panes.extend(p.iter().take(room).cloned()); });
            }
            glass::Request::SetLook { look } => {
                if let Some(l) = look_of(&floats(&look)) {
                    set(&mut |a| a.look = l);
                }
            }
            glass::Request::Destroy => set(&mut |a| a.panes.clear()),
        }
        // (seen on the next frame, with no new picture from the surface needed)
        crate::redraw::dirty();
    }
}

/// a surface's glass as it's shown now (None: it has none)
pub fn of(surface: &WlSurface) -> Option<Asked> {
    compositor::with_states(surface, |s| {
        let a = s.data_map.get::<Kept>()?.0.lock().unwrap_or_else(|e| e.into_inner());
        (!a.panes.is_empty()).then(|| a.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_are_read_as_sent_and_bad_ones_left_out() {
        let mut v = vec![0.0f32; 48];
        v[..16].copy_from_slice(&[10.0, 20.0, 300.0, 200.0, 24.0, 1.0, 0.0, 0.0, 0.0, 30.0, 3.1, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // (no size: not a pane)
        v[16..32].copy_from_slice(&[0.0, 0.0, 0.0, 50.0, 4.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        v[32..48].copy_from_slice(&[5.0, 5.0, 40.0, 20.0, 99.0, 7.0, 4.0, 12.0, 1.0, 0.0, 0.0, 6.0, 3.0, 1.0, 0.0, 0.0]);
        let p = panes_of(&v);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].x, p[0].y, p[0].w, p[0].h, p[0].r, p[0].k, p[0].rows, p[0].lens), (10.0, 20.0, 300.0, 200.0, 24.0, 1.0, None, true));
        // (a corner rounder than the pane, glass more than whole: held in)
        assert_eq!((p[1].r, p[1].k, p[1].rows, p[1].lens, p[1].ears), (10.0, 1.0, Some((4.0, 12.0)), false, Some((6.0, 3.0, true))));
        // (all of a window: said by one of its last numbers)
        assert!(!p[0].all && panes_of(&[1.0, 1.0, 9.0, 9.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0])[0].all);
        assert!(panes_of(&[1.0; 15]).is_empty());
        assert_eq!(panes_of(&vec![50.0; 16 * 1000]).len(), MOST);
        // (not a number: nothing)
        assert!(floats(&f32::NAN.to_ne_bytes()).iter().all(|v| *v == 0.0));
        assert!(look_of(&[1.0; 7]).is_none());
        assert_eq!(look_of(&[200.0, 1.15, 0.1, 0.1, 0.1, 0.3, 1.0, 0.0]).unwrap().frost, 64.0);
    }
}
