//! The screen magnified round the pointer (Super+Ctrl and the wheel, `monolith zoom`), live. The
//! screen's picture is drawn once into a texture of its own, and a part of that is shown over the
//! whole screen: the part's edges may lie between two pixels, so it glides where windows scaled one
//! by one would jump a pixel each. What's under the pointer stays under it: a click lands on what's
//! seen there, and the pointer itself is drawn over it, sharp, at its own size.
//!
//! Only while zoomed: at 1x screens are drawn as ever and the texture is given back. What's
//! recorded, shared or screenshotted is the screen as it is, not magnified.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            element::{Element, Id, Kind, RenderElement, RenderElementStates},
            gles::GlesTexture,
            utils::{CommitCounter, OpaqueRegions},
            Bind, Color32F, Offscreen,
        },
    },
    output::Output,
    utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Scale, Size, Transform},
};

use crate::round::RoundRenderer;

/// the most it magnifies
const MOST: f64 = 16.0;
/// how much closer a notch of the wheel is
const NOTCH: f64 = 1.22;
/// how quickly it follows (a spring that doesn't swing): there in about a quarter of a second
const PACE: f64 = 17.0;
/// a screen not drawn for this long isn't on its way anywhere
const STILL: std::time::Duration = std::time::Duration::from_millis(500);

struct Zoom {
    /// both as logarithms, so a step feels as big at 8x as at 1x
    want: f64,
    now: f64,
    speed: f64,
    at: Instant,
    /// where the pointer was last on this screen
    focus: Point<f64, Physical>,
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
    part: Rectangle<f64, Physical>,
}

thread_local! {
    static ON: RefCell<HashMap<String, Zoom>> = RefCell::new(HashMap::new());
}

/// what a shortcut asks of the zoom, when that's what it is: `screen-zoom in`, or Monolith's own
/// command for it (`spawn …/monolith zoom in`), which then needs no program started each notch
pub fn asked(action: &str) -> Option<&str> {
    let w: Vec<&str> = action.split_whitespace().map(|x| x.trim_matches('"')).collect();
    let what = match w.as_slice() {
        ["screen-zoom", x] => *x,
        ["screen-zoom"] => "toggle",
        ["spawn" | "exec", prog, "zoom", x] if prog.rsplit('/').next() == Some("monolith") => *x,
        ["spawn" | "exec", prog, "zoom"] if prog.rsplit('/').next() == Some("monolith") => "toggle",
        _ => return None,
    };
    matches!(what, "in" | "out" | "toggle" | "off").then_some(what)
}

/// a step: closer or further by `notches` (a touchpad's parts of one too), or "toggle" and "off"
pub fn step(screen: &str, what: &str, notches: f64, glide: bool) {
    ON.with_borrow_mut(|on| {
        if what == "off" {
            on.values_mut().for_each(|z| z.want = 0.0);
        } else {
            let z = on.entry(screen.to_string()).or_insert_with(|| Zoom { want: 0.0, now: 0.0, speed: 0.0, at: Instant::now(), focus: (0.0, 0.0).into(), pic: None });
            z.want = match what {
                "in" => z.want + NOTCH.ln() * notches,
                "out" => z.want - NOTCH.ln() * notches,
                _ if z.want > 0.0 => 0.0,
                _ => 2f64.ln(),
            }
            .clamp(0.0, MOST.ln());
        }
        for z in on.values_mut() {
            // (still till now: its time starts here, not at the last frame long ago)
            if (z.speed == 0.0 || z.at.elapsed() > STILL) && z.now != z.want {
                z.at = Instant::now();
            }
            if !glide {
                (z.now, z.speed) = (z.want, 0.0);
            }
        }
        on.retain(|_, z| z.want > 0.0 || z.now > 0.0);
    });
}

/// whether one is on its way still (the screens are drawn each frame till it's there)
pub fn moving() -> bool {
    // (one that isn't drawn, off or gone, gets no further: it kept every other screen drawing (#1248))
    ON.with_borrow(|on| on.values().any(|z| z.now != z.want && z.at.elapsed() < STILL))
}

/// the screens there are now: what one unplugged was at is forgotten
pub fn only(there: &[String]) {
    ON.with_borrow_mut(|on| on.retain(|n, _| there.contains(n)));
}

/// each screen's: how far it is in, and how far it's going
pub fn levels() -> Vec<(String, f64, f64)> {
    ON.with_borrow(|on| on.iter().map(|(n, z)| (n.clone(), z.now.exp(), z.want.exp())).collect())
}

impl Zoom {
    fn tick(&mut self, dt: f64) {
        // (in steps short against its pace: a late frame doesn't make it overshoot)
        let n = (dt * PACE / 0.1).ceil().clamp(1.0, 50.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.speed += ((self.want - self.now) * PACE * PACE - self.speed * 2.0 * PACE) * h;
            self.now += self.speed * h;
        }
        if (self.want - self.now).abs() < 0.0004 && self.speed.abs() < 0.01 {
            (self.now, self.speed) = (self.want, 0.0);
        }
        self.now = self.now.max(0.0);
    }
}

/// the part of a screen of this size shown at `k` times: what's under `at` is at `at` on it too
fn part(size: Size<f64, Physical>, at: Point<f64, Physical>, k: f64) -> Rectangle<f64, Physical> {
    let at = Point::from((at.x.clamp(0.0, size.w), at.y.clamp(0.0, size.h)));
    Rectangle::new(at.upscale(1.0 - 1.0 / k), size.downscale(k))
}

fn size_of(output: &Output) -> Size<i32, Physical> {
    output.current_mode().map(|m| output.current_transform().transform_size(m.size)).unwrap_or_default()
}

/// this frame's part of a screen, its zoom a frame further. None: drawn as ever. `pointer`: where it
/// is on this screen (None: on another one, the part shown stays)
pub fn view(output: &Output, pointer: Option<Point<f64, Logical>>) -> Option<Rectangle<f64, Physical>> {
    ON.with_borrow_mut(|on| {
        let name = output.name();
        let z = on.get_mut(&name)?;
        let dt = z.at.elapsed().as_secs_f64().min(0.05);
        z.at = Instant::now();
        if z.now != z.want {
            z.tick(dt);
        }
        if let Some(p) = pointer {
            z.focus = p.to_physical(output.current_scale().fractional_scale());
        }
        if z.now <= 0.0 && z.want <= 0.0 {
            on.remove(&name);
            return None;
        }
        // (locked: the lock screen whole)
        if crate::lock::view_of(output).is_some() || z.now <= 0.0 {
            return None;
        }
        Some(part(size_of(output).to_f64(), z.focus, z.now.exp()))
    })
}

/// where a finger on the glass is on the magnified screen (both from the screen's corner)
pub fn under(output: &Output, at: Point<f64, Logical>) -> Point<f64, Logical> {
    // (locked: the lock screen is shown whole (view), so a finger is where it is (#1249))
    if crate::lock::view_of(output).is_some() {
        return at;
    }
    ON.with_borrow(|on| {
        let Some(z) = on.get(&output.name()).filter(|z| z.now > 0.0) else { return at };
        let scale = Scale::from(output.current_scale().fractional_scale());
        let p = part(size_of(output).to_f64(), z.focus, z.now.exp());
        (p.loc + at.to_physical(scale).downscale(z.now.exp())).to_logical(scale)
    })
}

/// the pictures let go: they were made with a renderer that's gone (lostcard.rs). The zoom stays
pub fn forget() {
    ON.with_borrow_mut(|on| on.values_mut().for_each(|z| z.pic = None));
}

/// the screen's picture drawn into its texture (only what changed), and the element that shows the
/// part. With it, how each window was drawn (apps are told of their frames by that). None: no
/// texture to be had, the screen is drawn unmagnified
pub fn picture<R, E>(renderer: &mut R, output: &Output, scene: &[E], clear: Color32F, part: Rectangle<f64, Physical>) -> Option<(ZoomElement, RenderElementStates)>
where
    R: RoundRenderer + Offscreen<GlesTexture> + Bind<GlesTexture>,
    R::TextureId: Clone,
    E: RenderElement<R>,
{
    let size = size_of(output);
    let scale = output.current_scale().fractional_scale();
    ON.with_borrow_mut(|on| {
        let z = on.get_mut(&output.name())?;
        if z.pic.as_ref().is_none_or(|p| p.size != size || p.scale != scale) {
            let buf: Size<i32, BufferCoords> = (size.w, size.h).into();
            let tex = renderer.create_buffer(Fourcc::Abgr8888, buf).map_err(|e| tracing::warn!("zoom: no picture to draw in: {e:?}")).ok()?;
            z.pic = Some(Pic { tex, size, scale, tracker: OutputDamageTracker::new(size, scale, Transform::Normal), drawn: false, id: Id::new(), commit: CommitCounter::default(), part });
        }
        let p = z.pic.as_mut()?;
        let mut tex = p.tex.clone();
        let (changed, states) = {
            let mut fb = renderer.bind(&mut tex).map_err(|e| tracing::warn!("zoom: {e:?}")).ok()?;
            let r = p.tracker.render_output(renderer, &mut fb, p.drawn as usize, scene, clear).map_err(|e| tracing::warn!("zoom: {e:?}")).ok()?;
            (r.damage.is_some(), r.states)
        };
        p.drawn = true;
        if changed || p.part != part {
            p.commit.increment();
            p.part = part;
        }
        let src = Rectangle::new((part.loc.x, part.loc.y).into(), (part.size.w, part.size.h).into());
        Some((ZoomElement { id: p.id.clone(), commit: p.commit, tex: p.tex.clone(), src, size }, states))
    })
}

/// a part of the screen's picture over the whole screen
#[derive(Debug)]
pub struct ZoomElement {
    id: Id,
    commit: CommitCounter,
    tex: GlesTexture,
    src: Rectangle<f64, BufferCoords>,
    size: Size<i32, Physical>,
}

impl Element for ZoomElement {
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
        Rectangle::from_size(self.size)
    }
    fn opaque_regions(&self, _scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        OpaqueRegions::from_slice(&[Rectangle::from_size(self.size)])
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: RoundRenderer> RenderElement<R> for ZoomElement {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        R::plain_texture(frame, &self.tex, src, dst, damage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monoliths_own_command_is_known() {
        assert_eq!(asked("spawn /home/x/.local/bin/monolith zoom in"), Some("in"));
        assert_eq!(asked("spawn monolith zoom toggle"), Some("toggle"));
        assert_eq!(asked("spawn \"/home/x/monolith\" \"zoom\" \"out\""), Some("out"));
        assert_eq!(asked("screen-zoom off"), Some("off"));
        assert_eq!(asked("spawn monolith zoom sideways"), None);
        assert_eq!(asked("spawn monolith settings"), None);
        assert_eq!(asked("spawn notmonolith zoom in"), None);
        assert_eq!(asked("zoom-in"), None, "the canvas's own");
    }

    /// what's under the pointer is where the pointer is, and nothing past the screen is shown
    #[test]
    fn the_part_shown_keeps_the_pointer_s_place() {
        let size: Size<f64, Physical> = (2560.0, 1440.0).into();
        for k in [1.0, 1.01, 2.0, 7.3, 16.0] {
            for at in [(0.0, 0.0), (2560.0, 1440.0), (913.5, 77.25), (-40.0, 5000.0)] {
                let p = part(size, at.into(), k);
                assert!(p.loc.x >= 0.0 && p.loc.y >= 0.0 && p.loc.x + p.size.w <= 2560.0 + 1e-6 && p.loc.y + p.size.h <= 1440.0 + 1e-6, "{k} {at:?}: {p:?}");
                let (x, y) = (at.0.clamp(0.0, 2560.0), at.1.clamp(0.0, 1440.0));
                assert!((p.loc.x + x / k - x).abs() < 1e-6 && (p.loc.y + y / k - y).abs() < 1e-6);
            }
        }
    }

    /// it only ever nears where it's going, at any frame rate, and gets there
    #[test]
    fn it_glides_without_swinging() {
        for hz in [30.0, 60.0, 144.0, 240.0] {
            let mut z = Zoom { want: 1.0, now: 0.0, speed: 0.0, at: Instant::now(), focus: (0.0, 0.0).into(), pic: None };
            let (mut was, mut t) = (0.0, 0.0);
            while z.now != z.want {
                z.tick(1.0 / hz);
                assert!(z.now >= was && z.now <= 1.0 + 1e-6, "{hz} Hz: {was} then {}", z.now);
                (was, t) = (z.now, t + 1.0 / hz);
                assert!(t < 1.2, "{hz} Hz: not there after {t} s");
            }
            z.want = 0.0;
            for _ in 0..(hz as usize * 2) { z.tick(1.0 / hz); }
            assert_eq!(z.now, 0.0);
        }
    }

    /// a screen unplugged, or off, while it zooms (#1248)
    #[test]
    fn a_screen_thats_gone_isnt_waited_for() {
        step("A", "toggle", 1.0, false);
        step("B", "off", 1.0, true);
        assert!(moving(), "A glides back");
        only(&["B".to_string()]);
        assert!(!moving() && levels().is_empty());
        step("A", "toggle", 1.0, true);
        ON.with_borrow_mut(|on| on.get_mut("A").unwrap().at = Instant::now() - STILL * 2);
        assert!(!moving(), "never drawn");
        // (drawn again: on from there)
        step("B", "in", 1.0, true);
        assert!(moving());
        only(&[]);
    }

    /// the lock screen isn't magnified, so a touch on it isn't moved either (#1249)
    #[test]
    fn a_touch_on_the_lock_screen_stays_where_it_is() {
        use smithay::output::{Mode, PhysicalProperties, Subpixel};
        let o = Output::new("L".into(), PhysicalProperties { size: (0, 0).into(), subpixel: Subpixel::Unknown, make: "x".into(), model: "x".into() });
        o.change_current_state(Some(Mode { size: (1920, 1080).into(), refresh: 60_000 }), None, None, None);
        step("L", "toggle", 1.0, false);
        ON.with_borrow_mut(|on| on.get_mut("L").unwrap().focus = (960.0, 540.0).into());
        let at = Point::from((160.0, 100.0));
        let p = under(&o, at);
        assert!((p.x - 560.0).abs() < 0.01 && (p.y - 320.0).abs() < 0.01, "{p:?}");
        o.user_data().insert_if_missing(crate::lock::LockView::default);
        *o.user_data().get::<crate::lock::LockView>().unwrap().0.borrow_mut() = Some(None);
        assert_eq!(under(&o, at), at);
        only(&[]);
    }

    #[test]
    fn off_leaves_nothing_behind() {
        step("A", "in", 3.0, false);
        assert!(!moving() && levels().len() == 1 && levels()[0].1 > 1.7);
        step("B", "toggle", 1.0, true);
        assert!(moving());
        step("A", "off", 1.0, false);
        assert!(levels().is_empty() && !moving());
        step("A", "out", 1.0, true);
        assert!(levels().is_empty(), "nothing to go out of");
        for _ in 0..60 { step("A", "in", 1.0, false); }
        assert!((levels()[0].1 - MOST).abs() < 1e-6);
        step("A", "off", 1.0, false);
    }
}
