//! Night light (wlr-gamma-control, as wlsunset uses): a screen's colour ramps set on its DRM
//! output. One client per screen at a time; when it goes, the screen's colours go back to normal.

use std::{collections::HashMap, os::unix::fs::FileExt};

use smithay::{
    output::Output,
    reexports::{
        wayland_protocols_wlr::gamma_control::v1::server::{
            zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
            zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
        },
        wayland_server::{backend::ClientId, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource},
    },
};

use crate::state::{AnvilState, Backend, ClientState};

/// which client sets each screen's colours (by the screen's name)
#[derive(Debug, Default)]
pub struct GammaState {
    pub active: HashMap<String, ZwlrGammaControlV1>,
    /// the colours each has now: set again when the session is come back to (another one may have set
    /// its own, or the client asked while that one was in front)
    pub ramps: HashMap<String, Vec<u16>>,
}

pub struct ControlData {
    output: Option<Output>,
    size: u32,
}

pub fn init<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, ZwlrGammaControlManagerV1, _>(1, ());
}

impl<B: Backend + 'static> GlobalDispatch<ZwlrGammaControlManagerV1, ()> for AnvilState<B> {
    fn bind(
        _state: &mut Self,
        _dh: &DisplayHandle,
        _client: &Client,
        resource: New<ZwlrGammaControlManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }

    fn can_view(client: Client, _data: &()) -> bool {
        client.get_data::<ClientState>().is_none_or(|c| c.security_context.is_none())
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrGammaControlManagerV1, ()> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        _manager: &ZwlrGammaControlManagerV1,
        request: zwlr_gamma_control_manager_v1::Request,
        _data: &(),
        _dh: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        let zwlr_gamma_control_manager_v1::Request::GetGammaControl { id, output } = request else { return };
        let out = Output::from_resource(&output);
        let taken = out.as_ref().is_some_and(|o| state.gamma.active.get(&o.name()).is_some_and(|c| c.is_alive()));
        let size = out.as_ref().filter(|_| !taken).and_then(|o| B::gamma_size(state, o));
        match (out, size) {
            (Some(o), Some(size)) => {
                let name = o.name();
                let c = data_init.init(id, ControlData { output: Some(o), size });
                c.gamma_size(size);
                state.gamma.active.insert(name, c);
            }
            _ => {
                let c = data_init.init(id, ControlData { output: None, size: 0 });
                c.failed();
            }
        }
    }
}

impl<B: Backend + 'static> Dispatch<ZwlrGammaControlV1, ControlData> for AnvilState<B> {
    fn request(
        state: &mut Self,
        _client: &Client,
        control: &ZwlrGammaControlV1,
        request: zwlr_gamma_control_v1::Request,
        data: &ControlData,
        _dh: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_gamma_control_v1::Request::SetGamma { fd } => {
                let Some(o) = data.output.as_ref() else { return };
                // (red, green, blue: `size` 16-bit values each, read from the start of the file)
                let mut bytes = vec![0u8; data.size as usize * 3 * 2];
                let file = std::fs::File::from(fd);
                if file.read_exact_at(&mut bytes, 0).is_err() {
                    control.post_error(zwlr_gamma_control_v1::Error::InvalidGamma, "the ramps couldn't be read");
                    return;
                }
                let ramp: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_ne_bytes([b[0], b[1]])).collect();
                let done = B::set_gamma(state, o, Some(&ramp));
                match done {
                    // (another session is in front, the screen isn't Bedrock's to colour now: when it's back.
                    // Refused, wlsunset gave up for good and the night light stayed as it was)
                    Err(_) if B::away(state) => _ = state.gamma.ramps.insert(o.name(), ramp),
                    Err(e) => {
                        tracing::warn!("gamma {}: {e}", o.name());
                        control.failed();
                        state.gamma.active.remove(&o.name());
                        state.gamma.ramps.remove(&o.name());
                    }
                    Ok(()) => _ = state.gamma.ramps.insert(o.name(), ramp),
                }
            }
            zwlr_gamma_control_v1::Request::Destroy => {}
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, _control: &ZwlrGammaControlV1, data: &ControlData) {
        // (its client is done: the screen's colours back to normal)
        if let Some(o) = data.output.as_ref() {
            let mine = state.gamma.active.get(&o.name()).is_none_or(|c| !c.is_alive());
            if mine {
                state.gamma.active.remove(&o.name());
                // (gone while another session is in front: normal when it's back)
                let _ = B::set_gamma(state, o, None);
                if B::away(state) {
                    state.gamma.ramps.insert(o.name(), Vec::new());
                } else {
                    state.gamma.ramps.remove(&o.name());
                }
            }
        }
    }
}

impl<B: Backend + 'static> AnvilState<B> {
    /// the screens' colours set again as they were
    pub fn gamma_again(&mut self) {
        for (name, ramp) in std::mem::take(&mut self.gamma.ramps) {
            let Some(o) = self.space.outputs().find(|o| o.name() == name).cloned() else { continue };
            if let Err(e) = B::set_gamma(self, &o, (!ramp.is_empty()).then_some(&ramp[..])) {
                tracing::warn!("gamma {name}: {e}");
            }
            if !ramp.is_empty() {
                self.gamma.ramps.insert(name, ramp);
            }
        }
    }
}

/// a straight ramp of n values (normal colours)
pub fn linear(n: usize) -> Vec<u16> {
    (0..n).map(|i| if n > 1 { ((i as u64 * 0xffff) / (n as u64 - 1)) as u16 } else { 0xffff }).collect()
}
