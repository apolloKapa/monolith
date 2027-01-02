//! What's really behind a see-through panel: the windows and the widgets under it, not the
//! wallpaper alone. A screen's picture without what lies over a level (its panels, or its windows
//! too) is drawn into a texture of its own, only what changed, and a pane of glass or a blurred
//! part shows its piece of that, frosted and bent (round.rs LENS). As zoom.rs draws the screen
//! apart, so nothing here reads back from the screen being drawn.
//!
//! It's kept cheap (1 January 2027: with any blur on, games lost their frames on smaller graphics
//! chips): the picture is only drawn where glass sees it, its frost is made once on a small copy of
//! it and kept, and a pane is drawn again only near what changed.
//!
//! Only where something asks: a screen with no glass on it has no picture kept, and one not asked
//! of for a while gives its picture back.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{
        damage::OutputDamageTracker,
        element::{Element, Id, Kind, RenderElement},
        gles::{GlesTexture, Uniform},
        utils::{CommitCounter, DamageBag, DamageSet, OpaqueRegions},
        Bind, Color32F,
    },
    output::Output,
    utils::{Buffer as BufferCoords, Physical, Point, Rectangle, Scale, Size, Transform},
};

use crate::glass::{Look, Pane};
use crate::round::RoundRenderer;

/// what a picture leaves out
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// the panels over the windows (the bar, the menus): the windows and what's under them
    UnderPanels,
    /// the panels over a window that's over the bar already (one growing to fullscreen, or sliding
    /// there with its workspace): that window too
    UnderOverlay,
    /// the windows too: the wallpaper and the widgets on it
    UnderWindows,
    /// one window (its id) and all over it: the windows under it, the widgets, the wallpaper
    UnderWindow(u64),
}
impl Level {
    fn tag(self) -> u32 {
        match self {
            Level::UnderPanels => 1,
            Level::UnderWindows => 2,
            // (a window's piece is its own, behind that window alone: one tag does for them all)
            Level::UnderWindow(_) => 3,
            Level::UnderOverlay => 4,
        }
    }
}

/// windows lying over another with a picture of their own, a screen: the front ones. The rest
/// (and every window with none under it) share the one under all the windows
const OWN: usize = 3;

/// the windows of a screen being listed: whose glass is asked for now
#[derive(Default)]
struct Windows {
    output: Option<Output>,
    /// the window being listed: what's behind it
    now: Option<Level>,
    /// its picture was asked of
    asked: bool,
    /// it's drawn larger or smaller (a Canvas zoomed out, an effect): how much, and from which point of the screen
    grown: Option<(f64, f64, Point<f64, Physical>)>,
    own: usize,
    /// where each one's picture starts, in the windows' own list
    cuts: Vec<(Level, usize)>,
}

/// a picture not asked of for this long is given back
const IDLE: Duration = Duration::from_secs(3);

struct Pic {
    tex: GlesTexture,
    size: Size<i32, Physical>,
    scale: f64,
    tracker: OutputDamageTracker,
    drawn: bool,
    asked: Instant,
    /// this frame's: where in the screen's list what's under it starts
    cut: Option<usize>,
    pieces: Vec<Piece>,
    /// the parts of it that are drawn and kept right: what the pieces read, and a margin
    have: Vec<Rectangle<i32, Physical>>,
    /// its frosts, one for each strength asked
    frosts: Vec<Frost>,
}

/// one of this frame's pieces: its changes, where it's drawn, how far around a pixel of it it reads, and which frost it shows
struct Piece {
    bag: Bag,
    geo: Rectangle<i32, Physical>,
    reach: i32,
    far: Option<u32>,
}
impl Piece {
    fn reads(&self) -> Rectangle<i32, Physical> {
        wider(self.geo, self.reach)
    }
}

/// what of a pane changed since a frame
type Bag = Rc<RefCell<DamageBag<i32, Physical>>>;

/// a picture's frost: a small copy of it, blurred across, then down
struct Frost {
    /// how far it reaches (physical px, its bits)
    far: u32,
    /// pixels of the picture a side to one of it
    by: i32,
    size: Size<i32, Physical>,
    /// shrunk, blurred across, blurred both ways
    tex: [GlesTexture; 3],
    fresh: bool,
    asked: Instant,
}
/// below this a pane takes its frost from the picture itself: few looks, and a small copy would show
const FINE: f32 = 6.0;
/// how much smaller the copy for a frost is: small enough to be cheap, its blur still two of its pixels wide or so
fn shrink(far: f32) -> i32 {
    match far {
        f if f < 12.0 => 2,
        f if f < 32.0 => 4,
        f if f < 64.0 => 8,
        _ => 16,
    }
}
/// the spread of that blur in the copy's pixels: what the pane's own 48 looks came to, less what the
/// shrinking and the stretching back blur already
fn spread(far: f32, by: i32) -> f32 {
    let (s, b) = (0.394 * far, by as f32);
    (s * s - b * b * 0.25).max(0.1).sqrt() / b
}

fn wider(r: Rectangle<i32, Physical>, by: i32) -> Rectangle<i32, Physical> {
    Rectangle::new((r.loc.x - by, r.loc.y - by).into(), (r.size.w + 2 * by, r.size.h + 2 * by).into())
}
fn area(all: &[Rectangle<i32, Physical>]) -> i64 {
    all.iter().map(|r| r.size.w as i64 * r.size.h as i64).sum()
}
/// boxes that lie over each other made one, and no more than `most` of them
fn apart(mut all: Vec<Rectangle<i32, Physical>>, most: usize) -> Vec<Rectangle<i32, Physical>> {
    all.retain(|r| !r.is_empty());
    if all.len() > most {
        return all.into_iter().reduce(|a, b| a.merge(b)).into_iter().collect();
    }
    let mut i = 0;
    while i < all.len() {
        match (i + 1..all.len()).find(|j| all[i].overlaps(all[*j])) {
            Some(j) => {
                let b = all.swap_remove(j);
                all[i] = all[i].merge(b);
                i = 0;
            }
            None => i += 1,
        }
    }
    all
}
/// what of `all` lies in `keep`
fn within_all(all: &[Rectangle<i32, Physical>], keep: &[Rectangle<i32, Physical>]) -> Vec<Rectangle<i32, Physical>> {
    all.iter().flat_map(|d| keep.iter().filter_map(|k| d.intersection(*k))).filter(|r| !r.is_empty()).collect()
}
/// the parts to keep for what's read now: as they were while it all lies in them and they aren't far too much, else
/// anew, with room around (a menu being dragged would have them anew every frame)
fn kept_parts(have: &[Rectangle<i32, Physical>], reads: &[Rectangle<i32, Physical>], screen: Rectangle<i32, Physical>) -> Option<Vec<Rectangle<i32, Physical>>> {
    let reads: Vec<_> = reads.iter().filter_map(|r| r.intersection(screen)).filter(|r| !r.is_empty()).collect();
    let anew = apart(reads.iter().filter_map(|r| wider(*r, 96).intersection(screen)).collect(), 6);
    let holds = reads.iter().all(|r| have.iter().any(|h| h.contains_rect(*r)));
    (!holds || area(have) > 2 * area(&anew)).then_some(anew)
}

/// something of the scene, drawn in `keep` alone
struct Only<'a, E> {
    e: &'a E,
    keep: &'a [Rectangle<i32, Physical>],
}
impl<E: Element> Only<'_, E> {
    fn cut(&self, all: impl Iterator<Item = Rectangle<i32, Physical>>, at: Point<i32, Physical>) -> Vec<Rectangle<i32, Physical>> {
        let all: Vec<_> = all.map(|d| Rectangle::new(d.loc + at, d.size)).collect();
        within_all(&all, self.keep).into_iter().map(|d| Rectangle::new(d.loc - at, d.size)).collect()
    }
}
impl<E: Element> Element for Only<'_, E> {
    fn id(&self) -> &Id {
        self.e.id()
    }
    fn current_commit(&self) -> CommitCounter {
        self.e.current_commit()
    }
    fn location(&self, scale: Scale<f64>) -> Point<i32, Physical> {
        self.e.location(scale)
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        self.e.src()
    }
    fn transform(&self) -> Transform {
        self.e.transform()
    }
    fn geometry(&self, scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.e.geometry(scale)
    }
    fn damage_since(&self, scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.cut(self.e.damage_since(scale, commit).into_iter(), self.e.geometry(scale).loc).into_iter().collect()
    }
    fn opaque_regions(&self, scale: Scale<f64>) -> OpaqueRegions<i32, Physical> {
        self.e.opaque_regions(scale)
    }
    fn alpha(&self) -> f32 {
        self.e.alpha()
    }
    fn kind(&self) -> Kind {
        self.e.kind()
    }
}
impl<R: RoundRenderer, E: RenderElement<R>> RenderElement<R> for Only<'_, E> {
    fn draw(&self, frame: &mut R::Frame<'_, '_>, src: Rectangle<f64, BufferCoords>, dst: Rectangle<i32, Physical>, damage: &[Rectangle<i32, Physical>], opaque: &[Rectangle<i32, Physical>]) -> Result<(), R::Error> {
        let damage = self.cut(damage.iter().copied(), dst.loc);
        if damage.is_empty() {
            return Ok(());
        }
        self.e.draw(frame, src, dst, &damage, opaque)
    }
}

thread_local! {
    static ON: RefCell<HashMap<(String, Level), Pic>> = RefCell::new(HashMap::new());
    static WINDOWS: RefCell<Windows> = RefCell::new(Windows::default());
}

/// a screen's windows are listed from here (None: done), front to back: each may ask for what's
/// behind it (`window`, `window_lens`, `window_done`), and `placed` says where the list went
pub fn windows(output: Option<&Output>) {
    WINDOWS.with_borrow_mut(|w| *w = Windows { output: output.cloned(), ..Default::default() });
}

/// the next window: `id`, `over` when another window lies under its box, `grown` when it's drawn larger or
/// smaller (how much, and from which point of the screen)
pub fn window(id: u64, over: bool, grown: Option<(f64, f64, Point<f64, Physical>)>) {
    WINDOWS.with_borrow_mut(|w| {
        if w.output.is_none() {
            return;
        }
        w.asked = false;
        w.grown = grown;
        w.now = Some(if over && w.own < OWN { Level::UnderWindow(id) } else { Level::UnderWindows });
    });
}

/// that window's all listed: what's behind it starts at `index` of the windows' list
pub fn window_done(index: usize) {
    WINDOWS.with_borrow_mut(|w| {
        if let (Some(l @ Level::UnderWindow(_)), true) = (w.now.take(), w.asked) {
            w.own += 1;
            w.cuts.push((l, index));
        }
    });
}

/// something went in at the front of the windows' list
pub fn shifted(by: usize) {
    WINDOWS.with_borrow_mut(|w| w.cuts.iter_mut().for_each(|c| c.1 += by));
}

/// the windows' list starts at `base` of the screen's
pub fn placed(output: &Output, base: usize) {
    let cuts = WINDOWS.with_borrow_mut(|w| std::mem::take(&mut w.cuts));
    for (level, at) in cuts {
        cut(output, level, base + at);
    }
}

/// what's behind the window being listed, blurred `far` logical px: `whole` is its box on the
/// screen (its title bar too), rounded `r`, shown in `rows` of it (logical, from its top). None:
/// not asked for now, or no picture to be had (the wallpaper's own is used then, as before)
#[allow(clippy::too_many_arguments)]
pub fn window_lens<R: RoundRenderer>(renderer: &mut R, mine: &mut Mine, whole: Rectangle<f64, Physical>, part: Option<(Rectangle<f64, Physical>, f32)>, rows: Option<(f32, f32)>, r: f32, far: f32, scale: f64, alpha: f32) -> Option<Lens> {
    let (output, level, grown) = WINDOWS.with_borrow(|w| Some((w.output.clone()?, w.now?, w.grown)))?;
    // (a part of the window alone: its own box and corners)
    let (at, r, rows) = match part {
        Some((p, r)) => (p, r, None),
        None => (whole, r, rows),
    };
    // (the glass lies where the window is seen, and shows what's there: it isn't made smaller with the rest)
    let (at, r, rows, far) = match grown {
        Some(g) => (grow(at, g), r * g.0 as f32, rows.map(|(a, b)| (a * g.1 as f32, b * g.1 as f32)), far * g.0 as f32),
        None => (at, r, rows, far),
    };
    let pane = Pane { x: 0.0, y: 0.0, w: (at.size.w / scale) as f32, h: (at.size.h / scale) as f32, r, k: 1.0, rows, lens: false, corner: (0.0, 0.0), ears: None, cut: 0, all: false };
    let look = Look { frost: far / 2.0, vivid: 1.0, tint: [0.0; 3], mix: 0.0, dark: true, limit: 0.0 };
    let lens = lens(renderer, &output, level, mine, at, &pane, &look, scale, alpha, None)?;
    WINDOWS.with_borrow_mut(|w| w.asked = true);
    Some(lens)
}

/// a window that's glass (Strata, in Liquid glass): `pane` behind it, bent and tinted as `look`
/// says. `whole`: the window's box on the screen (its title bar too), rounded `r`; `rows`: the
/// window's own of it (logical, from its top); `at`: where its surface's corner is
#[allow(clippy::too_many_arguments)]
pub fn window_glass<R: RoundRenderer>(renderer: &mut R, mine: &mut Mine, whole: Rectangle<f64, Physical>, rows: (f32, f32), r: f32, at: Point<f64, Physical>, pane: &Pane, look: &Look, scale: f64, alpha: f32) -> Option<Lens> {
    let (output, level, grown) = WINDOWS.with_borrow(|w| Some((w.output.clone()?, w.now?, w.grown)))?;
    let (mut at, mut pane) = if pane.all {
        (whole, Pane { x: 0.0, y: 0.0, w: (whole.size.w / scale) as f32, h: (whole.size.h / scale) as f32, r, rows: Some(rows), corner: (0.0, 0.0), ears: None, ..*pane })
    } else {
        (Rectangle::new((at.x + pane.x as f64 * scale, at.y + pane.y as f64 * scale).into(), (pane.w as f64 * scale, pane.h as f64 * scale).into()), Pane { ears: None, ..*pane })
    };
    let (mut within, mut look) = (whole, *look);
    if let Some(g) = grown {
        let (kx, ky) = (g.0 as f32, g.1 as f32);
        at = grow(at, g);
        within = grow(within, g);
        pane = Pane { x: pane.x * kx, y: pane.y * ky, w: pane.w * kx, h: pane.h * ky, r: pane.r * kx, rows: pane.rows.map(|(a, b)| (a * ky, b * ky)), corner: (pane.corner.0 * kx, pane.corner.1), ..pane };
        look.frost *= kx;
    }
    let within = Rectangle::new((within.loc.x.floor() as i32, within.loc.y.floor() as i32).into(), ((within.size.w.ceil() as i32) + 1, (within.size.h.ceil() as i32) + 1).into());
    let lens = lens(renderer, &output, level, mine, at, &pane, &look, scale, alpha, Some(within))?;
    WINDOWS.with_borrow_mut(|w| w.asked = true);
    Some(lens)
}

/// a box drawn larger or smaller from a point
pub fn grow(b: Rectangle<f64, Physical>, (sx, sy, from): (f64, f64, Point<f64, Physical>)) -> Rectangle<f64, Physical> {
    Rectangle::new((from.x + (b.loc.x - from.x) * sx, from.y + (b.loc.y - from.y) * sy).into(), (b.size.w * sx, b.size.h * sy).into())
}

/// a piece's own, kept with what it's behind (a surface, a window): its id and its changes
#[derive(Debug, Clone)]
pub struct Mine {
    pub id: Id,
    bag: Bag,
    was: Option<[u32; 25]>,
    /// the frost it asked for last: one that's another every frame (a window growing) isn't made ready
    far: Option<u32>,
}
impl Default for Mine {
    fn default() -> Self {
        Mine { id: Id::new(), bag: Bag::default(), was: None, far: None }
    }
}

pub fn size_of(output: &Output) -> Size<i32, Physical> {
    output.current_mode().map(|m| output.current_transform().transform_size(m.size)).unwrap_or_default()
}

/// a screen's frame starts: nothing asked yet, and pictures long not asked of let go
pub fn frame(output: &Output) {
    let name = output.name();
    ON.with_borrow_mut(|on| {
        on.retain(|(n, _), p| n != &name || p.asked.elapsed() < IDLE);
        for ((n, _), p) in on.iter_mut() {
            if n == &name {
                p.cut = None;
                p.pieces.clear();
                p.frosts.retain(|f| f.asked.elapsed() < IDLE);
            }
        }
    });
}

/// the screens there are now
pub fn only(there: &[String]) {
    ON.with_borrow_mut(|on| on.retain(|(n, _), _| there.contains(n)));
}

static DRAWS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// times a picture had something changed in it and was drawn again (ipc mem)
pub fn draws() -> u64 {
    DRAWS.load(std::sync::atomic::Ordering::Relaxed)
}

/// how many pictures are kept (ipc: what the glass costs)
pub fn kept() -> Vec<(String, Level, Size<i32, Physical>)> {
    ON.with_borrow(|on| on.iter().map(|((n, l), p)| (n.clone(), *l, p.size)).collect())
}

/// the memory those pictures' frosts take (the same)
pub fn frosts_kb() -> u64 {
    ON.with_borrow(|on| on.values().flat_map(|p| &p.frosts).map(|f| 3 * f.size.w as u64 * f.size.h as u64 * 4 / 1024).sum())
}

/// whether pictures of what's behind can be made at all (not where the processor draws)
pub fn can() -> bool {
    #[cfg(feature = "udev")]
    if crate::udev::SOFTWARE.load(std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    true
}

/// a pane of glass on `output` (`at`: its box on the screen, physical; `scale`: the screen's):
/// its piece of the picture under `level`. None: no picture to be had (the processor does the
/// drawing, the screen is another card's), the pane stays as see-through as it was. `within`: the
/// box of what it's behind, on the screen
#[allow(clippy::too_many_arguments)]
pub fn lens<R: RoundRenderer>(renderer: &mut R, output: &Output, level: Level, mine: &mut Mine, at: Rectangle<f64, Physical>, pane: &Pane, look: &Look, scale: f64, alpha: f32, within: Option<Rectangle<i32, Physical>>) -> Option<Lens> {
    // (BEDROCK_GLASS_PLAIN=1: no pictures made, as on a screen another card shows; to try that, or
    // to do without them)
    static PLAIN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !can() || *PLAIN.get_or_init(|| std::env::var_os("BEDROCK_GLASS_PLAIN").is_some_and(|v| v == "1")) {
        return None;
    }
    // (asked every time: a screenshot or a share of a screen another card shows is drawn by the first
    // one alone, and leaves a picture this one can't draw in)
    if !renderer.can_own() {
        return None;
    }
    let size = size_of(output);
    if size.w <= 0 || size.h <= 0 || pane.k <= 0.0 || alpha <= 0.0 {
        return None;
    }
    // (the rows it shows in, and no further than the screen)
    // (and no further than what it's behind: a bar sliding off its own surface takes its glass along)
    let geo = shown(at, pane, scale, size)?;
    let geo = match within {
        Some(w) => geo.intersection(w).filter(|g| g.size.w > 0 && g.size.h > 0)?,
        None => geo,
    };
    let far = (look.frost as f64 * scale * 2.0) as f32;
    let name = output.name();
    // (ready made on a small copy: where it's all glass already, and asked for as strong as last time)
    let ready = pane.k >= 0.999 && far >= FINE && mine.far == Some(far.to_bits());
    mine.far = Some(far.to_bits());
    let (tex, by, small) = ON.with_borrow_mut(|on| {
        let key = (name, level);
        if on.get(&key).is_none_or(|p| p.size != size || p.scale != scale) {
            let tex = renderer.own_texture((size.w, size.h).into())?;
            on.insert(key.clone(), Pic { tex, size, scale, tracker: OutputDamageTracker::new(size, scale, Transform::Normal), drawn: false, asked: Instant::now(), cut: None, pieces: Vec::new(), have: Vec::new(), frosts: Vec::new() });
        }
        let p = on.get_mut(&key)?;
        p.asked = Instant::now();
        // (what it reads: its own box, and as far out as its edge bends and its frost reaches)
        let bend = if pane.lens { 64.0 * scale as f32 } else { 0.0 };
        let mut piece = Piece { bag: mine.bag.clone(), geo, reach: (far + bend).ceil() as i32 + 2, far: None };
        if ready {
            let (bits, by) = (far.to_bits(), shrink(far));
            if !p.frosts.iter().any(|f| f.far == bits) {
                let s: Size<i32, Physical> = ((size.w + by - 1) / by, (size.h + by - 1) / by).into();
                let mut one = || renderer.own_texture((s.w, s.h).into());
                if let (Some(a), Some(b), Some(c)) = (one(), one(), one()) {
                    p.frosts.push(Frost { far: bits, by, size: s, tex: [a, b, c], fresh: false, asked: Instant::now() });
                }
            }
            if let Some(f) = p.frosts.iter_mut().find(|f| f.far == bits) {
                f.asked = Instant::now();
                // (its blur goes on a little further than the looks did)
                piece.reach = (1.25 * far + bend).ceil() as i32 + 3 * by + 2;
                piece.far = Some(bits);
                p.pieces.push(piece);
                return Some((f.tex[2].clone(), f.by, f.size));
            }
        }
        p.pieces.push(piece);
        Some((p.tex.clone(), 1, size))
    })?;
    let lens = Lens {
        id: mine.id.clone(),
        bag: mine.bag.clone(),
        tex,
        by,
        tex_size: small,
        geo,
        pane: [at.loc.x as f32, at.loc.y as f32, at.size.w as f32, at.size.h as f32],
        shape: [pane.r, pane.corner.0, pane.corner.1, scale as f32],
        how: [pane.k, far, if pane.lens { 1.0 } else { 0.0 }, look.vivid],
        shade: [look.tint[0], look.tint[1], look.tint[2], look.mix],
        keep: [look.limit, if look.dark { 1.0 } else { 0.0 }],
        ear: match pane.ears { Some((e, row, up)) => [e, row - pane.y, if up { 1.0 } else { -1.0 }, pane.cut as f32], None => [0.0, 0.0, 1.0, pane.cut as f32] },
        alpha,
        level: level.tag(),
    };
    // (drawn again when it's another shape or look; the picture under it changing is seen in `draw`)
    let now = lens.key();
    if mine.was != Some(now) {
        mine.bag.borrow_mut().reset();
        mine.was = Some(now);
    }
    Some(lens)
}

/// the pixels a pane is drawn in: its box on the screen `at`, in its rows, no further than the
/// screen. None: none of it shows
pub fn shown(at: Rectangle<f64, Physical>, pane: &Pane, scale: f64, screen: Size<i32, Physical>) -> Option<Rectangle<i32, Physical>> {
    // (its ears stand out at its sides)
    let e = pane.ears.map_or(0.0, |e| e.0 as f64 * scale);
    let at = Rectangle::<f64, Physical>::new((at.loc.x - e, at.loc.y).into(), (at.size.w + 2.0 * e, at.size.h).into());
    let mut geo = Rectangle::<i32, Physical>::new((at.loc.x.floor() as i32, at.loc.y.floor() as i32).into(), ((at.loc.x + at.size.w).ceil() as i32 - at.loc.x.floor() as i32, (at.loc.y + at.size.h).ceil() as i32 - at.loc.y.floor() as i32).into());
    if let Some((y0, y1)) = pane.rows {
        // (rows count in the surface, as the pane's own y does)
        let top = at.loc.y + (y0 - pane.y) as f64 * scale;
        let bottom = at.loc.y + (y1 - pane.y) as f64 * scale;
        let (a, b) = (geo.loc.y.max(top.round() as i32), (geo.loc.y + geo.size.h).min(bottom.round() as i32));
        geo.loc.y = a;
        geo.size.h = b - a;
    }
    // (scrolled right out of its rows: less than nothing of it left, which is none)
    if geo.size.w <= 0 || geo.size.h <= 0 {
        return None;
    }
    geo.intersection(Rectangle::from_size(screen)).filter(|g| g.size.w > 0 && g.size.h > 0)
}

/// where in the screen's list (front to back) what's under `level` starts
pub fn cut(output: &Output, level: Level, index: usize) {
    ON.with_borrow_mut(|on| {
        if let Some(p) = on.get_mut(&(output.name(), level)) {
            p.cut = Some(index);
        }
    });
}

/// every picture let go: they were made with a renderer that's gone (lostcard.rs)
pub fn forget() {
    ON.with_borrow_mut(|on| on.clear());
}

/// the pictures asked of this frame drawn (only what changed), the deepest first: one over it may
/// have a piece of it in its own. A piece whose part of the picture changed is drawn again
pub fn draw<R, E>(renderer: &mut R, output: &Output, scene: &[E], clear: Color32F)
where
    R: RoundRenderer + Bind<GlesTexture>,
    R::TextureId: Clone,
    E: RenderElement<R>,
{
    let name = output.name();
    ON.with_borrow_mut(|on| {
        let mut todo: Vec<(usize, Level)> = on.iter().filter(|((n, _), p)| n == &name && !p.pieces.is_empty()).filter_map(|((_, l), p)| p.cut.map(|c| (c.min(scene.len()), *l))).collect();
        todo.sort_by(|a, b| b.0.cmp(&a.0));
        for (cut, level) in todo {
            let Some(p) = on.get_mut(&(name.clone(), level)) else { continue };
            // (only where glass sees it: a game beside a pane, or under a bar far from it, isn't drawn twice)
            let reads: Vec<_> = p.pieces.iter().map(Piece::reads).collect();
            if let Some(anew) = kept_parts(&p.have, &reads, Rectangle::from_size(p.size)) {
                p.have = anew;
                p.drawn = false;
            }
            let have = std::mem::take(&mut p.have);
            let under: Vec<Only<'_, E>> = scene[cut..].iter().map(|e| Only { e, keep: &have }).collect();
            let mut tex = p.tex.clone();
            let changed: Option<Vec<Rectangle<i32, Physical>>> = match renderer.bind(&mut tex) {
                Ok(mut fb) => match p.tracker.render_output(renderer, &mut fb, p.drawn as usize, &under, clear) {
                    Ok(r) => Some(r.damage.map_or_else(Vec::new, |d| within_all(d, &have))),
                    Err(e) => {
                        tracing::warn!("glass: {e:?}");
                        None
                    }
                },
                Err(e) => {
                    tracing::warn!("glass: {e:?}");
                    None
                }
            };
            drop(under);
            p.have = have;
            let Some(changed) = changed else { continue };
            if !p.drawn {
                p.frosts.iter_mut().for_each(|f| f.fresh = false);
            }
            p.drawn = true;
            let changed = apart(changed, 8);
            for f in p.frosts.iter_mut() {
                // (one nobody asked for now: made whole when it's asked again)
                let used = p.pieces.iter().any(|q| q.far == Some(f.far));
                if !used {
                    f.fresh &= changed.is_empty();
                    continue;
                }
                if f.fresh && changed.is_empty() {
                    continue;
                }
                let was = f.fresh;
                f.fresh = frost(renderer, &p.tex, f, if was { &changed } else { &p.have });
                if !was {
                    p.pieces.iter().filter(|q| q.far == Some(f.far)).for_each(|q| q.bag.borrow_mut().add([Rectangle::from_size(q.geo.size)]));
                }
            }
            if changed.is_empty() {
                continue;
            }
            DRAWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            for q in &p.pieces {
                let near: Vec<_> = changed.iter().filter_map(|d| wider(*d, q.reach).intersection(q.geo)).filter(|d| !d.is_empty()).map(|d| Rectangle::new(d.loc - q.geo.loc, d.size)).collect();
                if !near.is_empty() {
                    q.bag.borrow_mut().add(near);
                }
            }
        }
    });
}

/// a picture's frost made in `parts` of it (physical px of the picture)
fn frost<R: RoundRenderer>(renderer: &mut R, pic: &GlesTexture, f: &Frost, parts: &[Rectangle<i32, Physical>]) -> bool {
    let (by, size) = (f.by, f.size);
    let s = spread(f32::from_bits(f.far), by);
    let r = (3.0 * s).ceil() as i32 + 3;
    let all = Rectangle::from_size(size);
    let small = |p: &Rectangle<i32, Physical>, x: i32, y: i32| {
        let (x0, y0) = (p.loc.x.div_euclid(by) - x, p.loc.y.div_euclid(by) - y);
        let (x1, y1) = ((p.loc.x + p.size.w + by - 1).div_euclid(by) + x, (p.loc.y + p.size.h + by - 1).div_euclid(by) + y);
        Rectangle::<i32, Physical>::new((x0, y0).into(), (x1 - x0, y1 - y0).into()).intersection(all)
    };
    let of = |x: i32, y: i32| apart(parts.iter().filter_map(|p| small(p, x, y)).collect(), 8);
    let whole = Rectangle::from_size((size.w as f64, size.h as f64).into());
    renderer.frost(pic, Rectangle::from_size(((size.w * by) as f64, (size.h * by) as f64).into()), &f.tex[0], size, &of(0, 0), (0.0, 0.0), (by / 2) as f32)
        && renderer.frost(&f.tex[0], whole, &f.tex[1], size, &of(r, 0), (1.0, 0.0), s)
        && renderer.frost(&f.tex[1], whole, &f.tex[2], size, &of(r, r), (0.0, 1.0), s)
}

/// a pane's piece of the picture under it, frosted and bent
#[derive(Debug, Clone)]
pub struct Lens {
    id: Id,
    bag: Bag,
    /// the picture, or its frost: how many pixels of the picture a side to one of it (1: the picture)
    tex: GlesTexture,
    by: i32,
    tex_size: Size<i32, Physical>,
    /// what's drawn: the pane's box in its rows, on the screen
    geo: Rectangle<i32, Physical>,
    /// the whole pane on the screen (x, y, w, h)
    pane: [f32; 4],
    shape: [f32; 4],
    how: [f32; 4],
    shade: [f32; 4],
    keep: [f32; 2],
    ear: [f32; 4],
    alpha: f32,
    /// which picture it shows (another one: drawn again)
    level: u32,
}

impl Lens {
    fn key(&self) -> [u32; 25] {
        let mut k = [0u32; 25];
        let all = self.pane.iter().chain(&self.shape).chain(&self.how).chain(&self.shade).chain(&self.keep).chain([&self.alpha]);
        for (o, v) in k.iter_mut().zip(all) {
            *o = v.to_bits();
        }
        k[19] = (self.geo.loc.y as u32) ^ ((self.geo.size.h as u32) << 16);
        k[20] = self.level | (self.by as u32) << 8;
        for (o, v) in k[21..].iter_mut().zip(self.ear) {
            *o = v.to_bits();
        }
        k
    }
}

impl Element for Lens {
    fn id(&self) -> &Id {
        &self.id
    }
    fn current_commit(&self) -> CommitCounter {
        self.bag.borrow().current_commit()
    }
    fn damage_since(&self, _scale: Scale<f64>, commit: Option<CommitCounter>) -> DamageSet<i32, Physical> {
        self.bag.borrow().damage_since(commit).unwrap_or_else(|| DamageSet::from_slice(&[Rectangle::from_size(self.geo.size)]))
    }
    fn src(&self) -> Rectangle<f64, BufferCoords> {
        let by = self.by as f64;
        Rectangle::new((self.geo.loc.x as f64 / by, self.geo.loc.y as f64 / by).into(), (self.geo.size.w as f64 / by, self.geo.size.h as f64 / by).into())
    }
    fn geometry(&self, _scale: Scale<f64>) -> Rectangle<i32, Physical> {
        self.geo
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
    fn kind(&self) -> Kind {
        Kind::Unspecified
    }
}

impl<R: RoundRenderer> RenderElement<R> for Lens {
    fn draw(
        &self,
        frame: &mut R::Frame<'_, '_>,
        src: Rectangle<f64, BufferCoords>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        _opaque_regions: &[Rectangle<i32, Physical>],
    ) -> Result<(), R::Error> {
        if dst.is_empty() || src.size.w <= 0.0 || src.size.h <= 0.0 {
            return Ok(());
        }
        let u = [
            Uniform::new("tex_size", ((self.tex_size.w * self.by) as f32, (self.tex_size.h * self.by) as f32)),
            Uniform::new("soft", if self.by > 1 { (0.5 / self.tex_size.w as f32, 0.5 / self.tex_size.h as f32) } else { (0.0, 0.0) }),
            Uniform::new("pane", (self.pane[0], self.pane[1], self.pane[2], self.pane[3])),
            Uniform::new("shape", (self.shape[0], self.shape[1], self.shape[2], self.shape[3])),
            Uniform::new("how", (self.how[0], self.how[1], self.how[2], self.how[3])),
            Uniform::new("shade", (self.shade[0], self.shade[1], self.shade[2], self.shade[3])),
            Uniform::new("keep", (self.keep[0], self.keep[1])),
            Uniform::new("ear", (self.ear[0], self.ear[1], self.ear[2], self.ear[3])),
        ];
        R::lens_texture(frame, &self.tex, src, dst, damage, self.alpha, &u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(y: f32, h: f32, rows: Option<(f32, f32)>) -> Pane {
        Pane { x: 0.0, y, w: 100.0, h, r: 12.0, k: 1.0, rows, lens: true, corner: (0.0, 0.0), ears: None, cut: 0, all: false }
    }

    /// the parts kept: as they were while all that's read lies in them, anew when it doesn't or when they're far too much
    #[test]
    fn parts_of_a_picture_are_kept_while_they_do() {
        let screen = Rectangle::from_size((2560, 1440).into());
        let r = |x: i32, y: i32, w: i32, h: i32| Rectangle::<i32, Physical>::new((x, y).into(), (w, h).into());
        let bar = r(-20, -20, 2600, 90);
        let first = kept_parts(&[], &[bar], screen).unwrap();
        assert_eq!(first, vec![r(0, 0, 2560, 166)]);
        assert!(kept_parts(&first, &[bar], screen).is_none());
        // (a menu under the bar, then gone; a dock at the other end: a part of its own)
        let menu = kept_parts(&first, &[bar, r(900, 60, 700, 900)], screen).unwrap();
        assert!(kept_parts(&menu, &[bar], screen).is_some());
        assert_eq!(kept_parts(&first, &[bar, r(800, 1300, 900, 200)], screen).unwrap().len(), 2);
        // (dragged a little: nothing anew)
        let pane = kept_parts(&[], &[r(500, 500, 400, 300)], screen).unwrap();
        assert!(kept_parts(&pane, &[r(560, 470, 400, 300)], screen).is_none());
        assert!(kept_parts(&pane, &[r(700, 470, 400, 300)], screen).is_some());
    }

    /// boxes over each other become one, however they chain
    #[test]
    fn boxes_over_each_other_are_one() {
        let r = |x: i32, y: i32, w: i32, h: i32| Rectangle::<i32, Physical>::new((x, y).into(), (w, h).into());
        assert_eq!(apart(vec![r(0, 0, 10, 10), r(18, 0, 10, 10), r(8, 0, 12, 10)], 6), vec![r(0, 0, 28, 10)]);
        assert_eq!(apart(vec![r(0, 0, 10, 10), r(40, 0, 10, 10)], 6).len(), 2);
        assert_eq!(apart(vec![r(0, 0, 10, 10), r(40, 0, 10, 10)], 1), vec![r(0, 0, 50, 10)]);
    }

    /// the frost's blur stays a pixel or more wide on its copy, and no wider than its shader looks (16 pairs)
    #[test]
    fn a_frost_fits_its_copy() {
        let mut far = FINE;
        while far < 420.0 {
            let s = spread(far, shrink(far));
            assert!(s > 0.9 && s * 3.0 < 32.0, "{far}: {s}");
            far += 0.5;
        }
    }

    /// a window on a Canvas at half its size: its glass where it's seen, not cut where the full one leaves the screen
    #[test]
    fn a_smaller_window_has_its_glass_where_it_is_seen() {
        let at = grow(Rectangle::new((1500.0, 100.0).into(), (1000.0, 600.0).into()), (0.5, 0.5, (1500.0, 100.0).into()));
        assert_eq!(at, Rectangle::new((1500.0, 100.0).into(), (500.0, 300.0).into()));
        assert_eq!(shown(at, &pane(0.0, 300.0, None), 1.0, (1920, 1080).into()).unwrap().size.w, 420);
    }

    /// a card half out of a list shows in the list's rows only, and nothing past the screen
    #[test]
    fn a_pane_shows_in_its_rows_and_on_the_screen() {
        let screen: Size<i32, Physical> = (1000, 500).into();
        let at = Rectangle::<f64, Physical>::new((10.0, 300.0).into(), (150.0, 120.0).into());
        // (whole)
        assert_eq!(shown(at, &pane(200.0, 80.0, None), 1.5, screen), Some(Rectangle::new((10, 300).into(), (150, 120).into())));
        // (the list ends 20 logical px into it: 30 px at 1.5)
        assert_eq!(shown(at, &pane(200.0, 80.0, Some((100.0, 220.0))), 1.5, screen), Some(Rectangle::new((10, 300).into(), (150, 30).into())));
        // (all of it scrolled out)
        assert_eq!(shown(at, &pane(200.0, 80.0, Some((100.0, 190.0))), 1.5, screen), None);
        // (hanging off the screen's bottom)
        let low = Rectangle::<f64, Physical>::new((10.0, 450.0).into(), (150.0, 120.0).into());
        assert_eq!(shown(low, &pane(0.0, 80.0, None), 1.5, screen), Some(Rectangle::new((10, 450).into(), (150, 50).into())));
    }

    /// the front windows lying over another get a picture of their own, the rest share one; a
    /// window nothing was asked for costs none
    #[test]
    fn windows_over_another_get_their_own_picture() {
        WINDOWS.with_borrow_mut(|w| *w = Windows::default());
        // (no screen's windows being listed: nothing)
        window(1, true, None);
        assert!(WINDOWS.with_borrow(|w| w.now.is_none()));
        // (stand-in for `windows(Some(output))`: an Output can't be made here)
        let pick = |w: &mut Windows, id: u64, over: bool, asked: bool, index: usize| {
            w.asked = false;
            let level = if over && w.own < OWN { Level::UnderWindow(id) } else { Level::UnderWindows };
            w.now = Some(level);
            w.asked = asked;
            if let (Some(l @ Level::UnderWindow(_)), true) = (w.now.take(), w.asked) {
                w.own += 1;
                w.cuts.push((l, index));
            }
            level
        };
        let mut w = Windows::default();
        assert_eq!(pick(&mut w, 1, true, true, 4), Level::UnderWindow(1));
        assert_eq!(pick(&mut w, 2, false, true, 8), Level::UnderWindows);
        assert_eq!(pick(&mut w, 3, true, false, 9), Level::UnderWindow(3));
        assert_eq!(pick(&mut w, 4, true, true, 12), Level::UnderWindow(4));
        assert_eq!(pick(&mut w, 5, true, true, 15), Level::UnderWindow(5));
        assert_eq!(pick(&mut w, 6, true, true, 18), Level::UnderWindows, "the fourth shares");
        assert_eq!(w.cuts, vec![(Level::UnderWindow(1), 4), (Level::UnderWindow(4), 12), (Level::UnderWindow(5), 15)]);
        WINDOWS.with_borrow_mut(|k| *k = w);
        shifted(1);
        assert_eq!(WINDOWS.with_borrow(|w| w.cuts[0].1), 5);
        WINDOWS.with_borrow_mut(|w| *w = Windows::default());
    }

    #[test]
    fn each_picture_has_its_own_tag() {
        let all = [Level::UnderPanels, Level::UnderWindows, Level::UnderWindow(7)];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a.tag(), b.tag(), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn nothing_is_kept_for_a_screen_thats_gone() {
        only(&[]);
        assert!(kept().is_empty());
    }
}
