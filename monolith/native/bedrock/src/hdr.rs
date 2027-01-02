//! HDR: a screen driven with the PQ curve and BT.2020's colours (HDR10), when it's set to
//! (`[output.NAME] hdr = true`, Settings → Displays). What it takes:
//! - the screen told (udev.rs: the connector's Colorspace and HDR_OUTPUT_METADATA, from what its
//!   EDID says it can, `caps`);
//! - everything drawn as it always is, into a picture of the screen's own (`picture`), and that
//!   shown through one last step that turns it into what the screen now expects (round.rs's
//!   HDR_OUT): the desktop's white at `sdr` cd/m², its colours the ones they were;
//! - apps that draw in HDR say so (colorman.rs), and their pictures are brought into the desktop's
//!   own terms as they're drawn (`Grade`, the rounded corners' shader): what's brighter than the
//!   desktop's white is above 1 there, kept by the picture's half-float colours, and comes out at
//!   its own brightness on an HDR screen (on another it's cut off at white).
//! A picture of the screen (a screenshot, a share) is drawn as ever, without the last step.

use std::cell::RefCell;
use std::collections::HashMap;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::{Element, Id, Kind, RenderElement, RenderElementStates},
            gles::{GlesTexture, Uniform},
            utils::{CommitCounter, OpaqueRegions},
            Bind, Color32F, Offscreen,
        },
    },
    output::Output,
    utils::{Buffer as BufferCoords, Physical, Rectangle, Scale, Size, Transform},
};

use crate::round::RoundRenderer;

/// the brightness the desktop's white is shown at when nothing's set (ITU-R BT.2408's)
pub const SDR_NITS: f32 = 203.0;

/// what a screen says it can (its EDID's CTA-861 blocks)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Caps {
    /// it takes the PQ curve (SMPTE ST 2084)
    pub pq: bool,
    /// and BT.2020's colours
    pub bt2020: bool,
    /// the brightest it shows, the brightest over a whole picture, the darkest (cd/m²)
    pub max: f32,
    pub avg: f32,
    pub min: f32,
}

impl Caps {
    pub fn can(&self) -> bool { self.pq && self.bt2020 }
}

/// read from an EDID: its CTA extension's HDR static metadata and colorimetry blocks. None: it has
/// neither (a screen without HDR)
pub fn caps(edid: &[u8]) -> Option<Caps> {
    if edid.len() < 128 {
        return None;
    }
    let mut c = Caps { pq: false, bt2020: false, max: 0.0, avg: 0.0, min: 0.0 };
    let mut found = false;
    for block in edid.chunks_exact(128).skip(1) {
        // (a CTA-861 extension: its data blocks lie from 4 up to where its timings start)
        if block[0] != 0x02 {
            continue;
        }
        let end = (block[2] as usize).clamp(4, 127);
        let mut p = 4;
        while p < end {
            let (tag, len) = (block[p] >> 5, (block[p] & 0x1f) as usize);
            if p + 1 + len > end {
                break;
            }
            let body = &block[p + 1..p + 1 + len];
            // (an extended block: its own tag first)
            if tag == 7 && !body.is_empty() {
                match (body[0], &body[1..]) {
                    (0x06, b) if !b.is_empty() => {
                        found = true;
                        c.pq = b[0] & 0x04 != 0;
                        let lum = |v: u8| 50.0 * 2f32.powf(v as f32 / 32.0);
                        if let Some(v) = b.get(2).filter(|v| **v > 0) {
                            c.max = lum(*v);
                        }
                        if let Some(v) = b.get(3).filter(|v| **v > 0) {
                            c.avg = lum(*v);
                        }
                        if let (Some(v), true) = (b.get(4), c.max > 0.0) {
                            c.min = c.max * (*v as f32 / 255.0).powi(2) / 100.0;
                        }
                    }
                    (0x05, b) if !b.is_empty() => {
                        found = true;
                        c.bt2020 = b[0] & 0x80 != 0;
                    }
                    _ => {}
                }
            }
            p += 1 + len;
        }
    }
    if !found {
        return None;
    }
    // (PQ taken, its brightness not said: a careful guess, as other desktops make)
    if c.pq && c.max <= 0.0 {
        c.max = 400.0;
    }
    if c.pq && c.avg <= 0.0 {
        c.avg = c.max / 2.0;
    }
    Some(c)
}

/// the connector's HDR_OUTPUT_METADATA, as the kernel takes it (struct hdr_output_metadata: 32
/// bytes, little-endian): static metadata type 1, the PQ curve, BT.2020's corners and D65, the
/// screen's own brightest and darkest
pub fn metadata(c: &Caps) -> [u8; 32] {
    let mut b = [0u8; 32];
    // (metadata_type: HDMI_STATIC_METADATA_TYPE1 = 0; then the infoframe)
    b[4] = 2; // eotf: SMPTE ST 2084
    b[5] = 0; // metadata_type
    let mut at = 6;
    let mut put = |v: u16| {
        b[at..at + 2].copy_from_slice(&v.to_le_bytes());
        at += 2;
    };
    // (corners red, green, blue, then white; each x, y in 0.00002s)
    for (x, y) in [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046), (0.3127, 0.3290)] {
        put((x / 0.00002f64).round() as u16);
        put((y / 0.00002f64).round() as u16);
    }
    put(c.max.round().clamp(1.0, 10000.0) as u16); // max_display_mastering_luminance, cd/m²
    put((c.min / 0.0001).round().clamp(0.0, 65535.0) as u16); // min, in 0.0001 cd/m²
    put(c.max.round().clamp(1.0, 10000.0) as u16); // max_cll
    put(c.avg.round().clamp(1.0, 10000.0) as u16); // max_fall
    b
}

// ---- the screen told (its connector's properties)

use smithay::reexports::drm::control::{atomic::AtomicModeReq, connector, property, AtomicCommitFlags, Device as ControlDevice};

/// a connector's property by name: its handle, what it is, its value now
fn prop<D: ControlDevice>(dev: &D, con: connector::Handle, name: &[u8]) -> Option<(property::Info, u64)> {
    let props = dev.get_properties(con).ok()?;
    for (handle, now) in props {
        let Ok(info) = dev.get_property(handle) else { continue };
        if info.name().to_bytes() == name {
            return Some((info, now));
        }
    }
    None
}

/// one of a property's named values
fn named(info: &property::Info, name: &[u8]) -> Option<u64> {
    let property::ValueType::Enum(names) = info.value_type() else { return None };
    names.values().1.iter().find(|e| e.name().to_bytes() == name).map(|e| e.value())
}

/// what the screen on a connector can: its EDID read, and the card's driver has the two switches
/// HDR takes (Colorspace with BT.2020, HDR_OUTPUT_METADATA). None: no HDR here
pub fn caps_of<D: ControlDevice>(dev: &D, con: connector::Handle) -> Option<Caps> {
    let (space, _) = prop(dev, con, b"Colorspace")?;
    named(&space, b"BT2020_RGB")?;
    prop(dev, con, b"HDR_OUTPUT_METADATA")?;
    let (_, blob) = prop(dev, con, b"EDID")?;
    if blob == 0 {
        return None;
    }
    caps(&dev.get_property_blob(blob).ok()?)
}

/// the connector is in HDR now (whoever set it: a session before this one may have left it so)
pub fn sent<D: ControlDevice>(dev: &D, con: connector::Handle) -> bool {
    let space = prop(dev, con, b"Colorspace").is_some_and(|(i, now)| named(&i, b"Default").is_some_and(|d| d != now));
    space || prop(dev, con, b"HDR_OUTPUT_METADATA").is_some_and(|(_, now)| now != 0)
}

/// the screen told: HDR from now on (what it can: the light said with it), or None, a plain
/// picture again. One commit of the two properties, which may blank the screen for a moment
pub fn send<D: ControlDevice>(dev: &D, con: connector::Handle, caps: Option<&Caps>) -> Result<(), String> {
    let (space, _) = prop(dev, con, b"Colorspace").ok_or("the graphics driver has no Colorspace switch")?;
    let (meta, _) = prop(dev, con, b"HDR_OUTPUT_METADATA").ok_or("the graphics driver has no HDR_OUTPUT_METADATA switch")?;
    let colours = named(&space, if caps.is_some() { b"BT2020_RGB" } else { b"Default" }).ok_or("the graphics driver has no BT.2020 colours")?;
    let blob = match caps {
        Some(c) => match dev.create_property_blob(&metadata(c)).map_err(|e| e.to_string())? {
            property::Value::Blob(id) => id,
            _ => return Err("no blob for the metadata".into()),
        },
        None => 0,
    };
    let mut req = AtomicModeReq::new();
    req.add_raw_property(con.into(), space.handle(), colours);
    req.add_raw_property(con.into(), meta.handle(), blob);
    let r = dev.atomic_commit(AtomicCommitFlags::ALLOW_MODESET, req).map_err(|e| e.to_string());
    // (the kernel keeps its own hold on it while it's in use)
    if blob != 0 {
        let _ = dev.destroy_property_blob(blob);
    }
    r
}

/// the desktop's white on an HDR screen as the settings have it (cd/m²): 80 to 500, and no
/// brighter than the screen says it shows over a whole picture
pub fn white(set: Option<f64>, caps: &Caps) -> f32 {
    let top = if caps.avg >= 100.0 { caps.avg.max(SDR_NITS) } else { 500.0 };
    (set.unwrap_or(SDR_NITS as f64) as f32).clamp(80.0, 500.0f32.min(top.max(80.0)))
}

thread_local! {
    /// HDR switched on to be tried: the screen, and the try's number. Not kept by then, it goes
    /// off again by itself (a screen that went black with it comes back)
    static TRIAL: std::cell::Cell<Option<(u64, String)>> = const { std::cell::Cell::new(None) };
}

/// a try starts for a screen: its number (the timer's, to know it's still the one)
pub fn trial_start(name: &str) -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    TRIAL.set(Some((n, name.to_string())));
    n
}

/// kept (or switched another way meanwhile): nothing goes back. True: there was one
pub fn trial_end() -> bool { TRIAL.take().is_some() }

/// the try `n` ran out and wasn't kept: the screen to switch back
pub fn trial_over(n: u64) -> Option<String> {
    let t = TRIAL.take();
    match t {
        Some((m, name)) if m == n => Some(name),
        other => {
            TRIAL.set(other);
            None
        }
    }
}

// ---- the curves and colours (what the shaders do, here to test them against and for tests)

const M1: f64 = 0.1593017578125;
const M2: f64 = 78.84375;
const C1: f64 = 0.8359375;
const C2: f64 = 18.8515625;
const C3: f64 = 18.6875;

/// cd/m² → the PQ signal (0..1)
pub fn pq(nits: f64) -> f64 {
    let p = (nits.clamp(0.0, 10000.0) / 10000.0).powf(M1);
    ((C1 + C2 * p) / (1.0 + C3 * p)).powf(M2)
}

/// the PQ signal → cd/m²
pub fn pq_back(e: f64) -> f64 {
    let p = e.clamp(0.0, 1.0).powf(1.0 / M2);
    10000.0 * ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}

/// BT.709's (sRGB's) colours in BT.2020's, and back: rows, on linear light
pub const TO_2020: [[f32; 3]; 3] = [[0.627404, 0.329283, 0.043313], [0.069097, 0.919540, 0.011362], [0.016391, 0.088013, 0.895595]];
pub const TO_709: [[f32; 3]; 3] = [[1.660491, -0.587641, -0.072850], [-0.124550, 1.132900, -0.008349], [-0.018151, -0.100579, 1.118730]];
pub const SAME: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn times(m: &[[f32; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| (0..3).map(|c| m[r][c] as f64 * v[c]).sum())
}

/// a matrix as a shader's mat3 takes it (column after column)
pub fn columns(m: &[[f32; 3]; 3]) -> [f32; 9] {
    [m[0][0], m[1][0], m[2][0], m[0][1], m[1][1], m[2][1], m[0][2], m[1][2], m[2][2]]
}

/// the last step, for one colour: the desktop's own (gamma 2.2, white = 1, more than 1 brighter
/// than white) → what goes to the screen (PQ, BT.2020), white at `sdr` cd/m², nothing past `max`
pub fn out(c: [f64; 3], sdr: f64, max: f64) -> [f64; 3] {
    let l = c.map(|v| v.signum() * v.abs().powf(2.2) * sdr);
    times(&TO_2020, l).map(|v| pq(v.clamp(0.0, max)))
}

/// how an app says its picture is to be read (colorman.rs)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// gamma 2.2 (and sRGB's own, shown as that): what every picture is without a word
    Gamma,
    /// the PQ curve: the signal is cd/m² outright
    Pq,
    /// no curve: the numbers are light itself, 1 = `top` cd/m²
    Linear,
}

/// an app's picture brought into the desktop's terms: its curve undone, its colours turned into
/// BT.709's, its light counted in desktop whites
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    pub curve: Curve,
    /// its colours are BT.2020's (else BT.709's)
    pub wide: bool,
    /// linear light × this = desktop whites
    pub scale: f32,
}

impl Grade {
    /// `white`: the brightness its own white is meant at (cd/m²); `top`: what the number 1 is,
    /// for the curves that aren't PQ
    pub fn new(curve: Curve, wide: bool, white: f32, top: f32) -> Grade {
        let white = if white > 0.0 { white } else { SDR_NITS };
        let scale = match curve {
            Curve::Pq => 10000.0 / white,
            _ => if top > 0.0 { top / white } else { 1.0 },
        };
        Grade { curve, wide, scale }
    }

    /// nothing to do: a picture in the desktop's own terms
    pub fn plain(&self) -> bool {
        self.curve == Curve::Gamma && !self.wide && (self.scale - 1.0).abs() < 1e-4
    }

    /// one colour through it (the shader's sums)
    pub fn through(&self, c: [f64; 3]) -> [f64; 3] {
        let l = match self.curve {
            Curve::Gamma => c.map(|v| v.signum() * v.abs().powf(2.2)),
            Curve::Pq => c.map(|v| pq_back(v) / 10000.0),
            Curve::Linear => c,
        };
        let l = if self.wide { times(&TO_709, l) } else { l };
        l.map(|v| v * self.scale as f64).map(|v| v.signum() * v.abs().powf(1.0 / 2.2))
    }

    /// for the shader (round.rs: hdr_tf, hdr_mat, hdr_scale)
    pub fn uniforms(&self) -> Vec<Uniform<'static>> {
        let tf = match self.curve { Curve::Gamma => 0.0f32, Curve::Pq => 1.0, Curve::Linear => 2.0 };
        vec![
            Uniform::new("hdr_tf", tf),
            Uniform::new("hdr_mat", smithay::backend::renderer::gles::UniformValue::Matrix3x3 { matrices: vec![columns(if self.wide { &TO_709 } else { &SAME })], transpose: false }),
            Uniform::new("hdr_scale", self.scale),
        ]
    }
}

thread_local! {
    /// the surfaces whose pictures aren't in the desktop's terms, by their elements' id
    static GRADES: RefCell<HashMap<Id, Grade>> = RefCell::new(HashMap::new());
    /// the screens in HDR: their picture, and how they're shown
    static ON: RefCell<HashMap<String, Screen>> = RefCell::new(HashMap::new());
}

/// a surface's picture is to be read this way from now on (None, or a plain one: as any other)
/// (true: it's another than it was, and what's on screen of it has to be drawn again)
pub fn grade_set(id: Id, g: Option<Grade>) -> bool {
    GRADES.with_borrow_mut(|m| match g.filter(|g| !g.plain()) {
        Some(g) => m.insert(id, g) != Some(g),
        None => m.remove(&id).is_some(),
    })
}

/// the HDR screens' own pictures drawn whole next time (a picture read another way shows no
/// change of its own: nothing would draw it again)
pub fn redraw_whole() {
    ON.with_borrow_mut(|on| {
        for s in on.values_mut() {
            if let Some(p) = s.pic.as_mut() {
                p.drawn = false;
            }
        }
    });
}

/// how the picture of this element is to be read, when not as any other
pub fn grade_of(id: &Id) -> Option<Grade> {
    GRADES.with_borrow(|m| if m.is_empty() { None } else { m.get(id).copied() })
}

struct Screen {
    caps: Caps,
    sdr: f32,
    pic: Option<Pic>,
}

struct Pic {
    tex: GlesTexture,
    size: Size<i32, Physical>,
    scale: f64,
    tracker: OutputDamageTracker,
    drawn: bool,
    id: Id,
    commit: CommitCounter,
    sdr: f32,
}

/// a screen is in HDR from now on (or, None, no longer): its picture's made with its next frame
pub fn set(name: &str, on: Option<(Caps, f32)>) {
    ON.with_borrow_mut(|m| match on {
        Some((caps, sdr)) => match m.get_mut(name) {
            Some(s) => (s.caps, s.sdr) = (caps, sdr),
            None => { m.insert(name.to_string(), Screen { caps, sdr, pic: None }); }
        },
        None => { m.remove(name); }
    });
}

/// the screen is in HDR
pub fn on(name: &str) -> bool { ON.with_borrow(|m| !m.is_empty() && m.contains_key(name)) }

/// one of the screens is
pub fn any() -> bool { ON.with_borrow(|m| !m.is_empty()) }

/// what a screen in HDR is shown as: what it can, and the desktop's white (cd/m²)
pub fn shown(name: &str) -> Option<(Caps, f32)> { ON.with_borrow(|m| m.get(name).map(|s| (s.caps, s.sdr))) }

/// the brightest of the screens in HDR (what apps are told to draw for)
pub fn best() -> Option<(Caps, f32)> {
    ON.with_borrow(|m| m.values().map(|s| (s.caps, s.sdr)).max_by(|a, b| a.0.max.total_cmp(&b.0.max)))
}

/// the pictures go with their GL context (a graphics card lost, a renderer made anew)
pub fn forget_pictures() {
    ON.with_borrow_mut(|m| m.values_mut().for_each(|s| s.pic = None));
}

fn size_of(output: &Output) -> Size<i32, Physical> {
    output.current_mode().map(|m| output.current_transform().transform_size(m.size)).unwrap_or_default()
}

/// the screen's whole picture drawn into its own texture (only what changed), and the one element
/// that shows it as the screen expects it. With it, how each window was drawn. None: the screen
/// isn't in HDR, or there's no texture to be had (it's drawn as ever then)
pub fn picture<R, E>(renderer: &mut R, output: &Output, scene: &[E], clear: Color32F) -> Option<(HdrElement, RenderElementStates)>
where
    R: RoundRenderer + Offscreen<GlesTexture> + Bind<GlesTexture>,
    R::TextureId: Clone,
    E: RenderElement<R>,
{
    let size = size_of(output);
    if size.w <= 0 || size.h <= 0 {
        return None;
    }
    let scale = output.current_scale().fractional_scale();
    if !on(&output.name()) {
        return None;
    }
    // (the shaders made ready here too: with no window on the screen nothing else had asked for
    // them yet, and the last step was left out. Found with only Settings open, in the test session)
    renderer.round_prepare();
    ON.with_borrow_mut(|on| {
        let s = on.get_mut(&output.name())?;
        if s.pic.as_ref().is_none_or(|p| p.size != size || p.scale != scale) {
            let buf: Size<i32, BufferCoords> = (size.w, size.h).into();
            // (half-floats: room above white for what apps draw in HDR. Where the card has none
            // to draw on, plain colours: the desktop's right, HDR pictures cut off at white)
            let tex = match renderer.create_buffer(Fourcc::Abgr16161616f, buf) {
                Ok(t) => t,
                Err(e) => {
                    tracing::info!("hdr: no half-float picture to draw in ({e:?}): plain colours");
                    renderer.create_buffer(Fourcc::Abgr8888, buf).map_err(|e| tracing::warn!("hdr: no picture to draw in: {e:?}")).ok()?
                }
            };
            s.pic = Some(Pic { tex, size, scale, tracker: OutputDamageTracker::new(size, scale, Transform::Normal), drawn: false, id: Id::new(), commit: CommitCounter::default(), sdr: s.sdr });
        }
        let (sdr, max) = (s.sdr, s.caps.max);
        let p = s.pic.as_mut()?;
        let mut tex = p.tex.clone();
        let (changed, states) = {
            let mut fb = renderer.bind(&mut tex).map_err(|e| tracing::warn!("hdr: {e:?}")).ok()?;
            let r = p.tracker.render_output(renderer, &mut fb, p.drawn as usize, scene, clear).map_err(|e| tracing::warn!("hdr: {e:?}")).ok()?;
            (r.damage.is_some(), r.states)
        };
        p.drawn = true;
        if changed || p.sdr != sdr {
            p.commit.increment();
            p.sdr = sdr;
        }
        Some((HdrElement { id: p.id.clone(), commit: p.commit, tex: p.tex.clone(), size, sdr, max }, states))
    })
}

/// the screen's picture, shown through the last step
#[derive(Debug)]
pub struct HdrElement {
    id: Id,
    commit: CommitCounter,
    tex: GlesTexture,
    size: Size<i32, Physical>,
    sdr: f32,
    max: f32,
}

impl Element for HdrElement {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.commit
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        Rectangle::from_size((self.size.w as f64, self.size.h as f64).into())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        Rectangle::from_size(self.size)
    }
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::from_slice(&[Rectangle::from_size(self.size)])
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: RoundRenderer> RenderElement<R> for HdrElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        let u = [Uniform::new("sdr_nits", self.sdr), Uniform::new("max_nits", self.max)];
        R::hdr_texture(frame, &self.tex, src, dst, damage, &u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// an EDID with one CTA block holding `blocks`
    fn edid(blocks: &[&[u8]]) -> Vec<u8> {
        let mut e = vec![0u8; 256];
        e[126] = 1;
        e[128] = 0x02;
        e[129] = 3;
        let mut p = 132;
        for b in blocks {
            e[p..p + b.len()].copy_from_slice(b);
            p += b.len();
        }
        e[130] = (p - 128) as u8;
        e
    }

    /// the owner's main screen says PQ, BT.2020, and 115 / 79 / 1 for its light
    #[test]
    fn what_a_screen_can_is_read_from_its_edid() {
        let e = edid(&[&[0x83, 0x01, 0x00, 0x00], &[0xe3, 0x05, 0xc0, 0x00], &[0xe6, 0x06, 0x05, 0x01, 115, 79, 1]]);
        let c = caps(&e).unwrap();
        assert!(c.can());
        assert!((c.max - 603.666).abs() < 0.01 && (c.avg - 276.782).abs() < 0.01, "{c:?}");
        assert!(c.min > 0.0 && c.min < 0.001);
        // (a screen without those blocks; one with PQ but not the wide colours; a cut-off one)
        assert_eq!(caps(&edid(&[&[0x83, 0x01, 0x00, 0x00]])), None);
        assert!(!caps(&edid(&[&[0xe6, 0x06, 0x05, 0x01, 115, 79, 1]])).unwrap().can());
        assert_eq!(caps(&[0u8; 100]), None);
        // (PQ with no light said: a guess, never nothing)
        let c = caps(&edid(&[&[0xe3, 0x05, 0x80, 0x00], &[0xe2, 0x06, 0x04]])).unwrap();
        assert!(c.can() && c.max == 400.0 && c.avg == 200.0);
        // (a block that says it's longer than the room there is: left, nothing read past the end)
        let mut bad = edid(&[&[0xe6, 0x06, 0x05, 0x01, 115, 79, 1]]);
        bad[130] = 5;
        assert_eq!(caps(&bad), None);
    }

    #[test]
    fn the_desktops_white_stays_in_what_the_screen_shows() {
        let c = Caps { pq: true, bt2020: true, max: 603.7, avg: 276.8, min: 0.0 };
        assert_eq!(white(None, &c), 203.0);
        assert_eq!(white(Some(250.0), &c), 250.0);
        assert_eq!(white(Some(900.0), &c), 276.8);
        assert_eq!(white(Some(5.0), &c), 80.0);
        // (a screen that says nothing of it, or something silly)
        assert_eq!(white(Some(900.0), &Caps { avg: 0.0, ..c }), 500.0);
        assert_eq!(white(Some(300.0), &Caps { avg: 120.0, ..c }), 203.0);
    }

    #[test]
    fn a_try_thats_kept_doesnt_go_back() {
        let a = trial_start("DP-1");
        assert_eq!(trial_over(a + 100), None, "another try's timer");
        assert_eq!(trial_over(a).as_deref(), Some("DP-1"));
        assert_eq!(trial_over(a), None);
        let b = trial_start("DP-1");
        assert!(trial_end());
        assert_eq!(trial_over(b), None);
        assert!(!trial_end());
    }

    #[test]
    fn the_kernels_block_is_laid_out_as_it_reads_it() {
        let m = metadata(&Caps { pq: true, bt2020: true, max: 603.666, avg: 276.782, min: 0.00009 });
        assert_eq!(&m[0..4], &[0, 0, 0, 0]);
        assert_eq!((m[4], m[5]), (2, 0));
        let at = |i: usize| u16::from_le_bytes([m[i], m[i + 1]]);
        assert_eq!((at(6), at(8)), (35400, 14600), "red");
        assert_eq!((at(18), at(20)), (15635, 16450), "white");
        assert_eq!((at(22), at(24), at(26), at(28)), (604, 1, 604, 277));
        assert_eq!((m[30], m[31]), (0, 0));
    }

    /// known points of the PQ curve, and there and back
    #[test]
    fn the_pq_curve() {
        for (nits, e) in [(0.0, 0.0), (100.0, 0.5081), (203.0, 0.5807), (1000.0, 0.7518), (10000.0, 1.0)] {
            assert!((pq(nits) - e).abs() < 0.0005, "{nits}: {}", pq(nits));
        }
        for n in [0.01, 1.0, 80.0, 203.0, 603.7, 4000.0] {
            assert!((pq_back(pq(n)) - n).abs() / n < 1e-9);
        }
    }

    /// the desktop on an HDR screen: white at the brightness set, black black, grey where gamma 2.2
    /// has it, red no redder than it was (inside BT.2020: all three channels lit)
    #[test]
    fn the_desktops_colours_on_an_hdr_screen() {
        let w = out([1.0, 1.0, 1.0], 203.0, 604.0);
        assert!(w.iter().all(|v| (v - pq(203.0)).abs() < 1e-4), "{w:?}");
        // (black: the curve's own foot, a millionth, which is 0 in the screen's ten bits)
        assert!(out([0.0, 0.0, 0.0], 203.0, 604.0).iter().all(|v| *v < 1e-6));
        let g = out([0.5, 0.5, 0.5], 203.0, 604.0);
        assert!((pq_back(g[0]) - 203.0 * 0.5f64.powf(2.2)).abs() < 0.01);
        let r = out([1.0, 0.0, 0.0], 203.0, 604.0).map(pq_back);
        assert!((r[0] - 203.0 * 0.627404).abs() < 0.01 && (r[1] - 203.0 * 0.069097).abs() < 0.01 && r[2] > 0.0);
        // (brighter, and nothing past what the screen shows)
        assert!((pq_back(out([1.0; 3], 400.0, 604.0)[0]) - 400.0).abs() < 0.01);
        assert!((pq_back(out([3.0; 3], 203.0, 604.0)[0]) - 604.0).abs() < 0.01);
    }

    /// an HDR picture through the desktop and out again: the light it asked for, at the standard
    /// white; scaled with the desktop's white when that's set brighter; plain pictures untouched
    #[test]
    fn an_hdr_picture_comes_out_at_its_own_brightness() {
        let g = Grade::new(Curve::Pq, true, 0.0, 0.0);
        for nits in [0.5, 50.0, 203.0, 450.0, 600.0] {
            let inside = g.through([pq(nits); 3]);
            let shown = out(inside, 203.0, 604.0).map(pq_back);
            assert!(shown.iter().all(|v| (v - nits).abs() / nits < 0.002), "{nits}: {shown:?}");
            if nits > 203.0 { assert!(inside[0] > 1.0); }
        }
        // (a pure BT.2020 red: outside what the desktop's colours hold, kept all the same)
        let inside = g.through([pq(100.0), 0.0, 0.0]);
        assert!(inside[1] < 0.0, "{inside:?}");
        let shown = out(inside, 203.0, 604.0).map(pq_back);
        assert!((shown[0] - 100.0).abs() < 0.3 && shown[1] < 0.05 && shown[2] < 0.05, "{shown:?}");
        // (the desktop's white at 300: the picture's own white comes with it)
        let shown = out(g.through([pq(203.0); 3]), 300.0, 604.0).map(pq_back);
        assert!((shown[0] - 300.0).abs() < 0.5);
        // (light itself, 1 = white: as it is; scRGB's 1 = 80 under a white of 203)
        let l = Grade::new(Curve::Linear, false, 80.0, 80.0);
        assert!((l.through([1.0; 3])[0] - 1.0).abs() < 1e-9 && l.through([4.0; 3])[0] > 1.8);
        assert!((Grade::new(Curve::Linear, false, 203.0, 80.0).scale - 80.0 / 203.0).abs() < 1e-6);
        assert!(Grade::new(Curve::Gamma, false, 80.0, 80.0).plain() && !g.plain() && !Grade::new(Curve::Gamma, true, 80.0, 80.0).plain());
    }

    #[test]
    fn the_two_colour_tables_undo_each_other() {
        for v in [[1.0, 0.0, 0.0], [0.2, 0.7, 0.1], [0.0, 0.0, 1.0]] {
            let back = times(&TO_709, times(&TO_2020, v));
            assert!(back.iter().zip(v).all(|(a, b)| (a - b).abs() < 2e-5), "{back:?}");
        }
        assert_eq!(columns(&TO_2020)[1], 0.069097);
    }
}
