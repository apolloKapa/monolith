#![warn(rust_2018_idioms)]
// If no backend is enabled, a large portion of the codebase is unused.
// So silence this useless warning for the CI.
#![cfg_attr(
    not(any(feature = "winit", feature = "x11", feature = "udev")),
    allow(dead_code, unused_imports)
)]

#[cfg(any(feature = "udev", feature = "xwayland"))]
pub mod behind;
pub mod blur;
pub mod glass;
pub mod cursor;
pub mod config;
pub mod drawing;
pub mod ipc;
pub mod layout;
pub mod watchdog;
pub mod wm;
pub mod zoom;
pub mod hdr;
pub mod colorman;
pub mod olddrm;
pub mod desk;
pub mod titlebar;
pub mod files;
pub mod first;
pub mod focus;
pub mod input_handler;
pub mod render;
pub mod redraw;
pub mod part;
pub mod round;
#[cfg(feature = "xwayland")]
pub mod sats;
pub mod curves;
pub mod ghost;
pub mod nudge;
pub mod outman;
pub mod places;
pub mod lock;
pub mod contain;
pub mod lostcard;
pub mod coderest;
pub mod moves;
pub mod mem;
pub mod nvpool;
pub mod onefont;
pub mod procinfo;
#[cfg(feature = "memprof")]
pub mod memprof;
#[cfg(feature = "cpuprof")]
pub mod cpuprof;
pub mod screencopy;
pub mod vpointer;
pub mod gamma;
pub mod share;
pub mod shortbus;
pub mod shortcuts;
pub mod slow;
pub mod shell;
pub mod started;
#[cfg(feature = "xwayland")]
pub mod xdrag;
#[cfg(feature = "xwayland")]
pub mod xout;
#[cfg(feature = "xwayland")]
pub mod xscale;
pub mod state;
#[cfg(feature = "udev")]
pub mod udev;
#[cfg(feature = "udev")]
pub mod underscan;
#[cfg(feature = "winit")]
pub mod winit;

pub use state::{AnvilState, ClientState};
