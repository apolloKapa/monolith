//! wl_drm (protocols/wayland-drm.xml): how an app handed a picture on the graphics card to the
//! desktop before linux-dmabuf. The graphics library used to offer it for us (bind_wl_display,
//! EGL_WL_bind_wayland_display); Mesa took that out, and apps built on old libraries (an old
//! Flatpak or Steam runtime's Mesa, old video-decoding libraries, old Xwayland) found no way to
//! draw on the card at all: they fell back to drawing on the processor, or didn't start.
//! Only the part still used: buffers by file descriptor ("prime"), one plane. The named-buffer
//! requests of before 2013 are refused, as every other desktop refuses them.
#![allow(non_camel_case_types, non_upper_case_globals, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs, clippy::all)]

pub mod server {
    use smithay::reexports::wayland_server;
    use smithay::reexports::wayland_server::protocol::*;
    pub mod __interfaces {
        use smithay::reexports::wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/wayland-drm.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_server_code!("protocols/wayland-drm.xml");
}

use self::server::wl_drm::{self, WlDrm};
use smithay::backend::allocator::{
    dmabuf::{Dmabuf, DmabufFlags},
    Fourcc, Modifier,
};
use smithay::reexports::wayland_server::{protocol::wl_buffer::WlBuffer, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

use crate::state::{AnvilState, Backend};

/// only in a test build (`--features cardtest`, never installed) with BEDROCK_OLD_FAULTS set: the
/// two mistakes of 2 January 2027 made again on purpose (a refused buffer left without data and
/// without an error; a description's last event sent inside the request that made it), to see
/// that the library's guards end the one app and not the session (h-harness/hunt/guards)
pub fn old_faults() -> bool {
    cfg!(feature = "cardtest") && std::env::var_os("BEDROCK_OLD_FAULTS").is_some()
}

/// what every wl_drm is told: the card's device file and the pictures it takes
#[derive(Debug)]
pub struct Card {
    path: String,
    formats: Vec<Fourcc>,
}

/// the formats of a card's list, each once, that a picture with no layout said can have
pub fn formats(all: impl IntoIterator<Item = smithay::backend::allocator::Format>) -> Vec<Fourcc> {
    let mut out: Vec<Fourcc> = Vec::new();
    for f in all {
        if f.modifier == Modifier::Invalid && !out.contains(&f.code) {
            out.push(f.code);
        }
    }
    out
}

/// wl_drm offered, for the card at `path` (its render node: no asking for leave needed)
pub fn init<B: Backend + 'static>(dh: &DisplayHandle, path: String, formats: Vec<Fourcc>)
where
    AnvilState<B>: Dispatch<WlBuffer, Dmabuf> + GlobalDispatch<WlDrm, Card> + 'static,
{
    if formats.is_empty() {
        return;
    }
    tracing::info!("wl_drm for old apps: {path}, {} formats", formats.len());
    dh.create_global::<AnvilState<B>, WlDrm, _>(2, Card { path, formats });
}

/// one plane's worth of what an app says: None when it can't be a picture
pub fn buffer(name: std::os::fd::OwnedFd, width: i32, height: i32, format: Fourcc, offset: i32, stride: i32) -> Option<Dmabuf> {
    if width < 1 || height < 1 || offset < 0 || stride < 1 || width > 16384 || height > 16384 {
        return None;
    }
    let mut b = Dmabuf::builder((width, height), format, Modifier::Invalid, DmabufFlags::empty());
    b.add_plane(name, 0, offset as u32, stride as u32);
    b.build()
}

impl<B: Backend + 'static> GlobalDispatch<WlDrm, Card> for AnvilState<B>
where
    AnvilState<B>: Dispatch<WlBuffer, Dmabuf> + 'static,
{
    fn bind(_state: &mut Self, _dh: &DisplayHandle, _client: &Client, resource: New<WlDrm>, card: &Card, init: &mut DataInit<'_, Self>) {
        let drm = init.init::<WlDrm, Card>(resource, Card { path: card.path.clone(), formats: card.formats.clone() });
        drm.device(card.path.clone());
        if drm.version() >= 2 {
            drm.capabilities(wl_drm::Capability::Prime as u32);
        }
        for f in &card.formats {
            drm.format(*f as u32);
        }
    }
}

impl<B: Backend + 'static> Dispatch<WlDrm, Card> for AnvilState<B>
where
    AnvilState<B>: Dispatch<WlBuffer, Dmabuf> + 'static,
{
    fn request(state: &mut Self, _client: &Client, drm: &WlDrm, request: wl_drm::Request, card: &Card, _dh: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        match request {
            // (a render node needs no leave: yes to whatever it asks with)
            wl_drm::Request::Authenticate { .. } => drm.authenticated(),
            // (a refusal is posted on the wl_drm itself: that ends the app, and only then may the
            // new wl_buffer be left without its data. DataInit::post_error is for a global's bind;
            // in a request it does nothing and the library stops the whole desktop over the
            // buffer left unset. Found by the test's "oldc name", in the hidden session)
            wl_drm::Request::CreateBuffer { .. } | wl_drm::Request::CreatePlanarBuffer { .. } if old_faults() => {}
            wl_drm::Request::CreateBuffer { .. } | wl_drm::Request::CreatePlanarBuffer { .. } => {
                drm.post_error(wl_drm::Error::InvalidName, "wl_drm: buffers by name aren't taken, only by file descriptor")
            }
            wl_drm::Request::CreatePrimeBuffer { id, name, width, height, format, offset0, stride0, .. } => {
                let Some(code) = Fourcc::try_from(format).ok().filter(|c| card.formats.contains(c)) else {
                    drm.post_error(wl_drm::Error::InvalidFormat, "wl_drm: not a format this card was said to take");
                    return;
                };
                match buffer(name, width, height, code, offset0, stride0).filter(|b| B::old_buffer(state, b)) {
                    Some(b) => {
                        init.init::<WlBuffer, Dmabuf>(id, b);
                    }
                    None => drm.post_error(wl_drm::Error::InvalidName, "wl_drm: the graphics card didn't take this buffer"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::allocator::{Buffer, Format};
    use std::os::fd::OwnedFd;

    fn fd() -> OwnedFd {
        std::fs::File::open("/dev/null").unwrap().into()
    }

    #[test]
    fn only_formats_that_need_no_layout_said_each_once() {
        let all = [
            Format { code: Fourcc::Argb8888, modifier: Modifier::Invalid },
            Format { code: Fourcc::Argb8888, modifier: Modifier::Linear },
            Format { code: Fourcc::Xrgb8888, modifier: Modifier::Linear },
            Format { code: Fourcc::Abgr2101010, modifier: Modifier::Invalid },
            Format { code: Fourcc::Argb8888, modifier: Modifier::Invalid },
        ];
        assert_eq!(formats(all), vec![Fourcc::Argb8888, Fourcc::Abgr2101010]);
    }

    #[test]
    fn what_an_old_app_says_becomes_a_picture_or_nothing() {
        let b = buffer(fd(), 640, 480, Fourcc::Xrgb8888, 0, 2560).unwrap();
        assert_eq!((b.width(), b.height()), (640, 480));
        assert_eq!(b.format(), Format { code: Fourcc::Xrgb8888, modifier: Modifier::Invalid });
        assert_eq!(b.strides().collect::<Vec<_>>(), vec![2560]);
        assert_eq!(b.offsets().collect::<Vec<_>>(), vec![0]);
        assert_eq!(b.num_planes(), 1);
        // (sizes and strides an app could only mean harm with, or be broken)
        assert!(buffer(fd(), 0, 480, Fourcc::Xrgb8888, 0, 2560).is_none());
        assert!(buffer(fd(), 640, -1, Fourcc::Xrgb8888, 0, 2560).is_none());
        assert!(buffer(fd(), 640, 480, Fourcc::Xrgb8888, -4, 2560).is_none());
        assert!(buffer(fd(), 640, 480, Fourcc::Xrgb8888, 0, 0).is_none());
        assert!(buffer(fd(), 70000, 480, Fourcc::Xrgb8888, 0, 280000).is_none());
    }
}
