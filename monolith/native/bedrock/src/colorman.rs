//! wp_color_management_v1: apps say how their pictures are to be read (a game's or a video
//! player's HDR: the PQ curve over BT.2020's colours), and are told what the screens show. What
//! they say becomes a `Grade` (hdr.rs) for their surface, taken with its next commit; what
//! they're told is PQ and BT.2020 with the screen's own light while a screen is in HDR, and plain
//! sRGB otherwise. Parametric descriptions only (no ICC files), version 1 of the protocol.

use std::cell::RefCell;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Mutex,
};

use smithay::{
    backend::renderer::element::Id,
    output::Output,
    reexports::{
        wayland_protocols::wp::color_management::v1::server::{
            wp_color_management_output_v1::{self, WpColorManagementOutputV1},
            wp_color_management_surface_feedback_v1::{self, WpColorManagementSurfaceFeedbackV1},
            wp_color_management_surface_v1::{self, WpColorManagementSurfaceV1},
            wp_color_manager_v1::{self, Feature, Primaries, RenderIntent, TransferFunction, WpColorManagerV1},
            wp_image_description_creator_icc_v1::{self, WpImageDescriptionCreatorIccV1},
            wp_image_description_creator_params_v1::{self, WpImageDescriptionCreatorParamsV1},
            wp_image_description_info_v1::WpImageDescriptionInfoV1,
            wp_image_description_v1::{self, WpImageDescriptionV1},
        },
        wayland_server::{protocol::wl_surface::WlSurface, Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum, Weak},
    },
    wayland::compositor::{add_destruction_hook, add_post_commit_hook, with_states},
};

use crate::{
    hdr::{self, Curve, Grade},
    state::{AnvilState, Backend},
};

/// a description of how pictures are: what an app made, or what a screen shows
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Desc {
    pub curve: Curve,
    pub wide: bool,
    /// the darkest (cd/m²), what 1 is for the curves that aren't PQ, and its white
    pub min: f32,
    pub top: f32,
    pub white: f32,
    /// a screen's: the light it really shows (brightest, over a whole picture), told with it
    pub target: Option<(f32, f32)>,
}

impl Desc {
    /// what every picture is without a word, and what a screen not in HDR shows
    pub const PLAIN: Desc = Desc { curve: Curve::Gamma, wide: false, min: 0.2, top: 80.0, white: 80.0, target: None };

    pub fn grade(&self) -> Grade { Grade::new(self.curve, self.wide, self.white, self.top) }

    /// what a screen in HDR shows (and apps are asked to draw for)
    pub fn hdr(caps: &hdr::Caps, sdr: f32) -> Desc {
        Desc { curve: Curve::Pq, wide: true, min: caps.min, top: 10000.0, white: sdr, target: Some((caps.max, caps.avg)) }
    }
}

/// an image description object: what it says (None: it failed), its number, and whether it may be
/// asked what it says (only the ones Bedrock made)
pub struct Described {
    desc: Option<Desc>,
    ours: bool,
}

/// what an app has set for a description it's making
#[derive(Default)]
pub struct Params {
    tf: Option<Curve>,
    wide: Option<bool>,
    lum: Option<(f32, f32, f32)>,
    mastering: bool,
    mastering_lum: bool,
    cll: bool,
    fall: bool,
}

/// a surface's: what's been set and waits for its commit, and that its object exists
#[derive(Default)]
struct Pending {
    next: Mutex<Option<Option<Grade>>>,
    held: AtomicBool,
    hooked: AtomicBool,
}

thread_local! {
    static FEEDBACKS: RefCell<Vec<WpColorManagementSurfaceFeedbackV1>> = const { RefCell::new(Vec::new()) };
    static OUTPUTS: RefCell<Vec<WpColorManagementOutputV1>> = const { RefCell::new(Vec::new()) };
}
static NEXT: AtomicU32 = AtomicU32::new(16);
/// the number of what apps are asked to draw for now
static PREFERRED: AtomicU32 = AtomicU32::new(1);

fn number() -> u32 { NEXT.fetch_add(1, Ordering::Relaxed) }

/// what apps are asked to draw for: the brightest screen in HDR, or plain sRGB
fn preferred() -> Desc { hdr::best().map_or(Desc::PLAIN, |(c, sdr)| Desc::hdr(&c, sdr)) }

/// what a screen shows
fn of_output(name: &str) -> Desc { hdr::shown(name).map_or(Desc::PLAIN, |(c, sdr)| Desc::hdr(&c, sdr)) }

pub fn init<B: Backend + 'static>(dh: &DisplayHandle) {
    dh.create_global::<AnvilState<B>, WpColorManagerV1, _>(1, ());
}

/// a screen went into HDR or out of it (or its white changed): every app that listens is told
pub fn changed() {
    let id = number();
    PREFERRED.store(id, Ordering::Relaxed);
    FEEDBACKS.with_borrow_mut(|f| {
        f.retain(|o| o.is_alive());
        f.iter().for_each(|o| o.preferred_changed(id));
    });
    OUTPUTS.with_borrow_mut(|f| {
        f.retain(|o| o.is_alive());
        f.iter().for_each(|o| o.image_description_changed());
    });
}

impl<B: Backend + 'static> GlobalDispatch<WpColorManagerV1, ()> for AnvilState<B> {
    fn bind(_state: &mut Self, _handle: &DisplayHandle, _client: &Client, resource: New<WpColorManagerV1>, _data: &(), data_init: &mut DataInit<'_, Self>) {
        let m = data_init.init(resource, ());
        m.supported_intent(RenderIntent::Perceptual);
        for f in [Feature::Parametric, Feature::SetLuminances, Feature::SetMasteringDisplayPrimaries] {
            m.supported_feature(f);
        }
        for t in [TransferFunction::Gamma22, TransferFunction::Srgb, TransferFunction::ExtLinear, TransferFunction::St2084Pq] {
            m.supported_tf_named(t);
        }
        for p in [Primaries::Srgb, Primaries::Bt2020] {
            m.supported_primaries_named(p);
        }
        m.done();
    }
}

impl<B: Backend + 'static> Dispatch<WpColorManagerV1, ()> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, resource: &WpColorManagerV1, request: wp_color_manager_v1::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        use wp_color_manager_v1::Request;
        match request {
            Request::GetOutput { id, output } => {
                let name = Output::from_resource(&output).map(|o| o.name()).unwrap_or_default();
                let o = data_init.init(id, name);
                OUTPUTS.with_borrow_mut(|v| {
                    v.retain(|o| o.is_alive());
                    v.push(o);
                });
            }
            Request::GetSurface { id, surface } => {
                let p = with_states(&surface, |s| {
                    s.data_map.insert_if_missing_threadsafe(Pending::default);
                    let p = s.data_map.get::<Pending>().unwrap();
                    (p.held.swap(true, Ordering::Relaxed), p.hooked.swap(true, Ordering::Relaxed))
                });
                let _ = data_init.init(id, surface.downgrade());
                if p.0 {
                    resource.post_error(wp_color_manager_v1::Error::SurfaceExists, "the surface has a colour management object already");
                    return;
                }
                // (what's set is taken with the surface's commit, and forgotten with the surface)
                if !p.1 {
                    add_post_commit_hook::<Self, _>(&surface, |state, _, surface| {
                        let next = with_states(surface, |s| s.data_map.get::<Pending>().and_then(|p| p.next.lock().ok()?.take()));
                        // (said or taken back with no new picture: the same picture, read another
                        // way. Nothing else would draw it again, so every screen is drawn whole once.
                        // Found with hdrc's "unset": the window kept its HDR look)
                        if next.is_some_and(|g| hdr::grade_set(Id::from_wayland_resource(surface), g)) {
                            hdr::redraw_whole();
                            for o in state.space.outputs().cloned().collect::<Vec<_>>() {
                                state.backend_data.reset_buffers(&o);
                            }
                            crate::redraw::dirty();
                        }
                    });
                    add_destruction_hook::<Self, _>(&surface, |_, surface| {
                        hdr::grade_set(Id::from_wayland_resource(surface), None);
                    });
                }
            }
            Request::GetSurfaceFeedback { id, surface: _ } => {
                let f = data_init.init(id, ());
                FEEDBACKS.with_borrow_mut(|v| {
                    v.retain(|o| o.is_alive());
                    v.push(f);
                });
            }
            Request::CreateIccCreator { obj } => {
                data_init.init(obj, ());
                resource.post_error(wp_color_manager_v1::Error::UnsupportedFeature, "no ICC profiles here");
            }
            Request::CreateParametricCreator { obj } => {
                data_init.init(obj, Mutex::new(Params::default()));
            }
            Request::CreateWindowsScrgb { image_description } => {
                data_init.init(image_description, Described { desc: None, ours: false });
                resource.post_error(wp_color_manager_v1::Error::UnsupportedFeature, "no Windows scRGB here");
            }
            Request::Destroy => {}
            _ => {}
        }
    }
}

impl<B: Backend + 'static> Dispatch<WpColorManagementOutputV1, String> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _resource: &WpColorManagementOutputV1, request: wp_color_management_output_v1::Request, name: &String, _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        if let wp_color_management_output_v1::Request::GetImageDescription { image_description } = request {
            let d = data_init.init(image_description, Described { desc: Some(of_output(name)), ours: true });
            d.ready(number());
        }
    }
}

impl<B: Backend + 'static> Dispatch<WpColorManagementSurfaceFeedbackV1, ()> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _resource: &WpColorManagementSurfaceFeedbackV1, request: wp_color_management_surface_feedback_v1::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        use wp_color_management_surface_feedback_v1::Request;
        match request {
            Request::GetPreferred { image_description } | Request::GetPreferredParametric { image_description } => {
                let d = data_init.init(image_description, Described { desc: Some(preferred()), ours: true });
                d.ready(PREFERRED.load(Ordering::Relaxed));
            }
            _ => {}
        }
    }
}

/// what's set for the surface from its next commit on (None: as any other picture)
fn set_next(surface: &Weak<WlSurface>, g: Option<Grade>) {
    let Ok(surface) = surface.upgrade() else { return };
    with_states(&surface, |s| {
        if let Some(p) = s.data_map.get::<Pending>() {
            *p.next.lock().unwrap_or_else(|e| e.into_inner()) = Some(g);
        }
    });
}

impl<B: Backend + 'static> Dispatch<WpColorManagementSurfaceV1, Weak<WlSurface>> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, resource: &WpColorManagementSurfaceV1, request: wp_color_management_surface_v1::Request, surface: &Weak<WlSurface>, _dh: &DisplayHandle, _data_init: &mut DataInit<'_, Self>) {
        use wp_color_management_surface_v1::Request;
        match request {
            Request::SetImageDescription { image_description, render_intent } => {
                if render_intent != WEnum::Value(RenderIntent::Perceptual) {
                    resource.post_error(wp_color_management_surface_v1::Error::RenderIntent, "only the perceptual intent here");
                    return;
                }
                let Some(desc) = image_description.data::<Described>().and_then(|d| d.desc) else {
                    resource.post_error(wp_color_management_surface_v1::Error::ImageDescription, "the image description isn't ready");
                    return;
                };
                set_next(surface, Some(desc.grade()));
            }
            Request::UnsetImageDescription => set_next(surface, None),
            Request::Destroy => {}
            _ => {}
        }
    }

    /// its object gone: its pictures as any other again, and another object may be made
    fn destroyed(_state: &mut Self, _client: wayland_backend::server::ClientId, _resource: &WpColorManagementSurfaceV1, surface: &Weak<WlSurface>) {
        set_next(surface, None);
        if let Ok(surface) = surface.upgrade() {
            with_states(&surface, |s| {
                if let Some(p) = s.data_map.get::<Pending>() {
                    p.held.store(false, Ordering::Relaxed);
                }
            });
        }
    }
}

impl<B: Backend + 'static> Dispatch<WpImageDescriptionCreatorIccV1, ()> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _resource: &WpImageDescriptionCreatorIccV1, request: wp_image_description_creator_icc_v1::Request, _data: &(), _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        if let wp_image_description_creator_icc_v1::Request::Create { image_description } = request {
            data_init.init(image_description, Described { desc: None, ours: false });
        }
    }
}

/// what an app set, as a description (Err: what's missing or wrong, as the protocol names it)
pub fn made(p: &Params) -> Result<Desc, &'static str> {
    let (Some(curve), Some(wide)) = (p.tf, p.wide) else { return Err("the transfer function and the primaries are both needed") };
    let (min, top, white) = match (curve, p.lum) {
        // (PQ: the signal is light outright; only its white can be said)
        (Curve::Pq, Some((min, _, white))) => (min, 10000.0, white),
        (Curve::Pq, None) => (0.005, 10000.0, hdr::SDR_NITS),
        (_, Some(l)) => l,
        (_, None) => (0.2, 80.0, 80.0),
    };
    Ok(Desc { curve, wide, min, top, white, target: None })
}

impl<B: Backend + 'static> Dispatch<WpImageDescriptionCreatorParamsV1, Mutex<Params>> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, resource: &WpImageDescriptionCreatorParamsV1, request: wp_image_description_creator_params_v1::Request, data: &Mutex<Params>, _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        use wp_image_description_creator_params_v1::{Error, Request};
        let mut p = data.lock().unwrap_or_else(|e| e.into_inner());
        // (each thing said once)
        let once = |was: bool| {
            if was {
                resource.post_error(Error::AlreadySet, "set twice");
            }
            !was
        };
        match request {
            Request::SetTfNamed { tf } => {
                let curve = match tf {
                    WEnum::Value(TransferFunction::Gamma22 | TransferFunction::Srgb) => Curve::Gamma,
                    WEnum::Value(TransferFunction::St2084Pq) => Curve::Pq,
                    WEnum::Value(TransferFunction::ExtLinear) => Curve::Linear,
                    _ => {
                        resource.post_error(Error::InvalidTf, "a transfer function that isn't offered");
                        return;
                    }
                };
                if once(p.tf.is_some()) {
                    p.tf = Some(curve);
                }
            }
            Request::SetPrimariesNamed { primaries } => {
                let wide = match primaries {
                    WEnum::Value(Primaries::Srgb) => false,
                    WEnum::Value(Primaries::Bt2020) => true,
                    _ => {
                        resource.post_error(Error::InvalidPrimariesNamed, "primaries that aren't offered");
                        return;
                    }
                };
                if once(p.wide.is_some()) {
                    p.wide = Some(wide);
                }
            }
            Request::SetLuminances { min_lum, max_lum, reference_lum } => {
                let (min, top, white) = (min_lum as f32 / 10000.0, max_lum as f32, reference_lum as f32);
                if top <= min || white <= min {
                    resource.post_error(Error::InvalidLuminance, "the brightest and the white must be above the darkest");
                    return;
                }
                if once(p.lum.is_some()) {
                    p.lum = Some((min, top, white));
                }
            }
            // (what the picture was made on: taken, not used. The screen tones it itself)
            Request::SetMasteringDisplayPrimaries { .. } => {
                if once(p.mastering) {
                    p.mastering = true;
                }
            }
            Request::SetMasteringLuminance { min_lum, max_lum } => {
                if max_lum as f32 <= min_lum as f32 / 10000.0 {
                    resource.post_error(Error::InvalidLuminance, "the brightest must be above the darkest");
                    return;
                }
                if once(p.mastering_lum) {
                    p.mastering_lum = true;
                }
            }
            Request::SetMaxCll { .. } => {
                if once(p.cll) {
                    p.cll = true;
                }
            }
            Request::SetMaxFall { .. } => {
                if once(p.fall) {
                    p.fall = true;
                }
            }
            Request::SetTfPower { .. } | Request::SetPrimaries { .. } => {
                resource.post_error(Error::UnsupportedFeature, "only named transfer functions and primaries here");
            }
            Request::Create { image_description } => match made(&p) {
                Ok(desc) => {
                    let d = data_init.init(image_description, Described { desc: Some(desc), ours: false });
                    d.ready(number());
                }
                Err(why) => {
                    data_init.init(image_description, Described { desc: None, ours: false });
                    resource.post_error(Error::IncompleteSet, why);
                }
            },
            _ => {}
        }
    }
}

/// a million times each: red, green, blue, white (x, y)
fn corners(wide: bool) -> [i32; 8] {
    if wide { [708_000, 292_000, 170_000, 797_000, 131_000, 46_000, 312_700, 329_000] } else { [640_000, 330_000, 300_000, 600_000, 150_000, 60_000, 312_700, 329_000] }
}

/// what a description of Bedrock's says, told in full
fn tell(i: &WpImageDescriptionInfoV1, d: &Desc) {
    let c = corners(d.wide);
    i.primaries(c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]);
    i.primaries_named(if d.wide { Primaries::Bt2020 } else { Primaries::Srgb });
    i.tf_named(match d.curve { Curve::Gamma => TransferFunction::Gamma22, Curve::Pq => TransferFunction::St2084Pq, Curve::Linear => TransferFunction::ExtLinear });
    let dark = |v: f32| (v * 10000.0).round().max(0.0) as u32;
    i.luminances(dark(d.min), d.top.round() as u32, d.white.round() as u32);
    i.target_primaries(c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]);
    match d.target {
        Some((max, avg)) => {
            i.target_luminance(dark(d.min), max.round() as u32);
            i.target_max_cll(max.round() as u32);
            i.target_max_fall(avg.round() as u32);
        }
        None => i.target_luminance(dark(d.min), d.top.round() as u32),
    }
    i.done();
}

impl<B: Backend + 'static> Dispatch<WpImageDescriptionV1, Described> for AnvilState<B> {
    fn request(state: &mut Self, _client: &Client, resource: &WpImageDescriptionV1, request: wp_image_description_v1::Request, data: &Described, _dh: &DisplayHandle, data_init: &mut DataInit<'_, Self>) {
        if let wp_image_description_v1::Request::GetInformation { information } = request {
            let i = data_init.init(information, ());
            match (data.desc, data.ours) {
                // (told once this request is through: its last event ends the object, and ended
                // inside the request that made it, libwayland is handed a freed object after
                // (the nested test session died of it))
                (Some(d), true) if crate::olddrm::old_faults() => tell(&i, &d),
                (Some(d), true) => _ = state.handle.insert_idle(move |_| tell(&i, &d)),
                (None, _) => resource.post_error(wp_image_description_v1::Error::NotReady, "the image description isn't ready"),
                (Some(_), false) => resource.post_error(wp_image_description_v1::Error::NoInformation, "only the compositor's own descriptions say what they are"),
            }
        }
    }
}

impl<B: Backend + 'static> Dispatch<WpImageDescriptionInfoV1, ()> for AnvilState<B> {
    fn request(_state: &mut Self, _client: &Client, _resource: &WpImageDescriptionInfoV1, _request: <WpImageDescriptionInfoV1 as Resource>::Request, _data: &(), _dh: &DisplayHandle, _data_init: &mut DataInit<'_, Self>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// what an app says becomes how its picture is read
    #[test]
    fn what_an_app_says_of_its_picture() {
        // (HDR10 as Mesa and mpv say it: PQ, BT.2020, nothing more: white at 203)
        let d = made(&Params { tf: Some(Curve::Pq), wide: Some(true), ..Default::default() }).unwrap();
        let g = d.grade();
        assert!(g.curve == Curve::Pq && g.wide && (g.scale - 10000.0 / 203.0).abs() < 1e-3);
        // (its own white said: 100)
        let d = made(&Params { tf: Some(Curve::Pq), wide: Some(true), lum: Some((0.0, 1000.0, 100.0)), ..Default::default() }).unwrap();
        assert!((d.grade().scale - 100.0).abs() < 1e-3);
        // (plain sRGB said out loud: nothing to do)
        assert!(made(&Params { tf: Some(Curve::Gamma), wide: Some(false), ..Default::default() }).unwrap().grade().plain());
        // (light itself, 1 = 80 under a white of 203: scRGB)
        let d = made(&Params { tf: Some(Curve::Linear), wide: Some(false), lum: Some((0.0, 80.0, 203.0)), ..Default::default() }).unwrap();
        assert!((d.grade().scale - 80.0 / 203.0).abs() < 1e-5);
        // (half said: no description)
        assert!(made(&Params { tf: Some(Curve::Pq), ..Default::default() }).is_err());
        assert!(made(&Params { wide: Some(true), ..Default::default() }).is_err());
    }

    /// what a screen in HDR is said to show, and one that isn't
    #[test]
    fn what_the_screens_are_said_to_show() {
        let caps = hdr::Caps { pq: true, bt2020: true, max: 603.7, avg: 276.8, min: 0.0001 };
        let d = Desc::hdr(&caps, 250.0);
        assert!(d.curve == Curve::Pq && d.wide && d.white == 250.0 && d.target == Some((603.7, 276.8)));
        // (an app that draws for just that: its white lands on the desktop's)
        assert!((d.grade().scale - 40.0).abs() < 1e-4);
        assert!(Desc::PLAIN.grade().plain());
        assert_eq!(corners(true)[0], 708_000);
    }
}
