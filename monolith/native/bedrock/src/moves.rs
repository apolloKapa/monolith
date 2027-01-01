//! how a window and a panel come and go (Settings → Animations → Windows & panels): Hyprland's
//! styles, here. `popin N%` grows from N % of its size, `slide [side]` comes over that edge of the
//! screen (none said: the nearest one), `gnomed` unrolls from its middle line, `fade` only fades.
//! Everything fades along with it.
//!
//! Panels (layer surfaces: a launcher like rofi, mako's notifications, waybar) had no animation
//! at all here. One that goes leaves its last picture behind, as a window does (ghost.rs).
//! Monolith's own (`monolith-…`) move by themselves, a selection (slurp) and a colour picker are
//! tools that must be there and gone at once, and the background is no panel: none of those.

use std::{
    any::Any,
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

use smithay::{
    desktop::LayerSurface,
    utils::{Logical, Point, Rectangle, Size},
    wayland::shell::wlr_layer::Layer,
};

use crate::wm::Ease;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Nearest,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    /// from this much of its size
    Grow(f64),
    Slide(Side),
    Unroll,
    Fade,
}

/// how it's drawn at one moment: its scale about its middle, how see-through, how far moved, and
/// how much of its height shows (a strip across its middle, what's in it at its own size)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub sx: f64,
    pub sy: f64,
    pub alpha: f32,
    pub by: (f64, f64),
    pub show: f64,
}

/// the strip of a box `size` shown when `show` of its height is, from its corner (None: all of it)
pub fn strip(size: Size<f64, Logical>, show: f64) -> Option<Rectangle<f64, Logical>> {
    (show < 1.0 - 1e-6).then(|| {
        let h = size.h * show.max(0.0);
        Rectangle::new((0.0, (size.h - h) / 2.0).into(), (size.w, h).into())
    })
}

impl Style {
    /// "popin 87%", "slide", "slide left", "gnomed", "fade" (animations.toml, in Hyprland's words);
    /// anything else: None, and it moves as it always did
    pub fn parse(t: &str) -> Option<Style> {
        let mut w = t.split_whitespace();
        Some(match w.next()? {
            "popin" => Style::Grow(w.next().and_then(|n| n.trim_end_matches('%').parse::<f64>().ok()).filter(|n| n.is_finite()).unwrap_or(80.0).clamp(0.0, 100.0) / 100.0),
            "slide" => Style::Slide(match w.next() {
                Some("top") => Side::Top,
                Some("bottom") => Side::Bottom,
                Some("left") => Side::Left,
                Some("right") => Side::Right,
                _ => Side::Nearest,
            }),
            "gnomed" => Style::Unroll,
            "fade" => Style::Fade,
            _ => return None,
        })
    }

    /// `p` of the way in (0: away, 1: in its place; a bouncy one passes 1), its box on a screen
    pub fn look(self, p: f64, at: Rectangle<f64, Logical>, screen: Size<f64, Logical>) -> Look {
        let seen = |k: f64| (p * k).clamp(0.0, 1.0) as f32;
        let one = Look { sx: 1.0, sy: 1.0, alpha: seen(1.0), by: (0.0, 0.0), show: 1.0 };
        match self {
            Style::Fade => one,
            Style::Grow(from) => {
                let k = (from + (1.0 - from) * p).max(0.0);
                Look { sx: k, sy: k, ..one }
            }
            // (uncovered from its middle, as a blind: squeezed flat instead, its text was
            // pulled out of shape all the way)
            Style::Unroll => Look { show: p.clamp(0.0, 1.0), alpha: seen(2.0), ..one },
            Style::Slide(side) => {
                let (l, t, r, b) = (at.loc.x + at.size.w, at.loc.y + at.size.h, screen.w - at.loc.x, screen.h - at.loc.y);
                let side = match side {
                    Side::Nearest => {
                        // (the edge its middle is nearest to, as a share of the screen)
                        let (cx, cy) = ((at.loc.x + at.size.w / 2.0) / screen.w.max(1.0), (at.loc.y + at.size.h / 2.0) / screen.h.max(1.0));
                        [(cy, Side::Top), (1.0 - cy, Side::Bottom), (cx, Side::Left), (1.0 - cx, Side::Right)].into_iter().fold((f64::MAX, Side::Top), |m, x| if x.0 < m.0 - 1e-6 { x } else { m }).1
                    }
                    s => s,
                };
                let far = 1.0 - p;
                let by = match side {
                    Side::Left => (-l * far, 0.0),
                    Side::Right => (r * far, 0.0),
                    Side::Bottom => (0.0, b * far),
                    _ => (0.0, -t * far),
                };
                Look { by, alpha: seen(2.5), ..one }
            }
        }
    }
}

/// one kind's: how long (ms, 0: none), its curve and its style
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    pub ms: u64,
    pub ease: Ease,
    pub style: Style,
}

/// panels when nothing is set for them: a short, small one
pub const LAYER_IN: Way = Way { ms: 260, ease: Ease::Bezier(0.23, 1.0, 0.32, 1.0), style: Style::Grow(0.94) };
pub const LAYER_OUT: Way = Way { ms: 160, ease: Ease::OutQuad, style: Style::Grow(0.96) };

thread_local! {
    static WAYS: Cell<(Way, Way)> = const { Cell::new((LAYER_IN, LAYER_OUT)) };
    /// something here is on its way till then
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// the panels' ways in and out (wm.rs, when the settings are read)
pub fn set(open: Way, close: Way) {
    WAYS.with(|w| w.set((open, close)));
}

/// a panel is coming or going (every screen keeps drawing meanwhile)
pub fn moving() -> bool {
    UNTIL.with(|u| u.get()).is_some_and(|t| Instant::now() < t)
}

pub fn busy(ms: f64) {
    let t = Instant::now() + Duration::from_millis(ms.max(0.0) as u64 + 50);
    UNTIL.with(|u| u.set(Some(u.get().map_or(t, |x| x.max(t)))));
}

/// a panel's own: since when it's there, its last picture (a ghost::Picture) and where that was
#[derive(Default)]
pub struct Panel {
    since: Cell<Option<Instant>>,
    pub last: RefCell<Option<Kept>>,
}

pub struct Kept {
    pub pic: Box<dyn Any>,
    /// its box on its screen (logical)
    pub at: Rectangle<i32, Logical>,
    pub glass: Option<(Vec<crate::glass::Pane>, crate::glass::Look)>,
}

/// a panel that is animated by Bedrock at all
pub fn mine(l: &LayerSurface) -> bool {
    animated(l.namespace(), l.layer())
}

fn animated(name: &str, layer: Layer) -> bool {
    layer != Layer::Background && !name.starts_with("monolith") && !matches!(name, "selection" | "slurp" | "hyprpicker" | "wayfreeze" | "still" | "satty" | "ghost" | "wl_shimeji")
}

pub fn panel(l: &LayerSurface) -> &Panel {
    l.user_data().insert_if_missing(Panel::default);
    l.user_data().get::<Panel>().unwrap()
}

/// a panel has its first picture (again): it comes in
pub fn came(l: &LayerSurface) {
    if !mine(l) {
        return;
    }
    let way = WAYS.with(|w| w.get()).0;
    panel(l).since.set((way.ms > 0).then(Instant::now));
    if way.ms > 0 {
        busy(way.ease.settle_ms(way.ms));
    }
}

/// panels going are animated at all: their last pictures are worth keeping
pub fn keeps() -> bool {
    WAYS.with(|w| w.get()).1.ms > 0
}

/// how a panel is drawn this frame; None: as it is
pub fn coming(l: &LayerSurface, at: Rectangle<i32, Logical>, screen: Size<f64, Logical>) -> Option<Look> {
    let way = WAYS.with(|w| w.get()).0;
    let p = panel(l);
    let t0 = p.since.get()?;
    if way.ms == 0 || t0.elapsed().as_secs_f64() * 1000.0 >= way.ease.settle_ms(way.ms) {
        p.since.set(None);
        return None;
    }
    Some(way.style.look(crate::wm::reached(t0, way.ms, way.ease), at.to_f64(), screen))
}

/// a panel gone, or its picture taken away: what's left of it goes its way (its ghost), and shown
/// again it comes in again
pub fn gone(output: &smithay::output::Output, l: &LayerSurface) {
    let p = panel(l);
    p.since.set(None);
    let Some(k) = p.last.borrow_mut().take() else { return };
    let way = WAYS.with(|w| w.get()).1;
    if way.ms == 0 {
        return;
    }
    busy(way.ms as f64);
    crate::ghost::on(output).0.borrow_mut().push(crate::ghost::Ghost {
        at: k.at.loc + output.current_location(),
        size: k.at.size,
        start: Instant::now(),
        ms: way.ms as f64,
        ease: way.ease,
        style: way.style,
        layer: Some(l.layer()),
        zoom: 1.0,
        pic: k.pic,
        ids: Vec::new(),
        commit: Default::default(),
        to: None,
        win: None,
        from: 0.0,
        glass: k.glass,
        mine: Vec::new(),
    });
}

/// a colour on its way from one to another (a window's border as the keys come and go)
pub fn mix(a: [f32; 4], b: [f32; 4], k: f32) -> [f32; 4] {
    let k = k.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// where a point of a thing drawn so is (from its box's corner), for `size`
pub fn middle(size: Size<i32, Logical>) -> Point<f64, Logical> {
    (size.w as f64 / 2.0, size.h as f64 / 2.0).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, w: f64, h: f64) -> Rectangle<f64, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn hyprlands_words_are_read() {
        assert_eq!(Style::parse("popin 87%"), Some(Style::Grow(0.87)));
        assert_eq!(Style::parse("popin"), Some(Style::Grow(0.8)));
        assert_eq!(Style::parse("popin 500"), Some(Style::Grow(1.0)));
        assert_eq!(Style::parse("slide"), Some(Style::Slide(Side::Nearest)));
        assert_eq!(Style::parse("slide left"), Some(Style::Slide(Side::Left)));
        assert_eq!(Style::parse("gnomed"), Some(Style::Unroll));
        assert_eq!(Style::parse("fade"), Some(Style::Fade));
        assert_eq!((Style::parse(""), Style::parse("wobble")), (None, None));
    }

    #[test]
    fn every_way_starts_unseen_or_outside_and_ends_in_place() {
        let screen: Size<f64, Logical> = (1920.0, 1080.0).into();
        let b = at(600.0, 30.0, 700.0, 400.0);
        for st in [Style::Grow(0.0), Style::Grow(0.87), Style::Unroll, Style::Fade, Style::Slide(Side::Nearest), Style::Slide(Side::Top), Style::Slide(Side::Bottom), Style::Slide(Side::Left), Style::Slide(Side::Right)] {
            assert_eq!(st.look(1.0, b, screen), Look { sx: 1.0, sy: 1.0, alpha: 1.0, by: (0.0, 0.0), show: 1.0 }, "{st:?}");
            assert_eq!(st.look(0.0, b, screen).alpha, 0.0, "{st:?}");
            // (a bouncy curve goes under 0 and past 1: never inside out, never more than there)
            for p in [-0.2, 1.2] {
                let l = st.look(p, b, screen);
                assert!(l.sx >= 0.0 && l.sy >= 0.0 && (0.0..=1.0).contains(&l.alpha) && (0.0..=1.0).contains(&l.show), "{st:?} {l:?}");
                // (only growing makes what's in it smaller, and the same both ways)
                assert!(l.sx == l.sy && (matches!(st, Style::Grow(_)) || l.sx == 1.0), "{st:?} {l:?}");
            }
        }
        // (a slide starts just outside its edge)
        let out = |s| Style::Slide(s).look(0.0, b, screen).by;
        assert_eq!((out(Side::Top), out(Side::Bottom), out(Side::Left), out(Side::Right)), ((0.0, -430.0), (0.0, 1050.0), (-1300.0, 0.0), (1320.0, 0.0)));
        // (none said: the nearest edge)
        assert_eq!(out(Side::Nearest), out(Side::Top));
        assert_eq!(Style::Slide(Side::Nearest).look(0.0, at(1500.0, 200.0, 400.0, 600.0), screen).by, (420.0, 0.0));
    }

    #[test]
    fn unrolling_uncovers_from_the_middle() {
        let size: Size<f64, Logical> = (700.0, 400.0).into();
        assert_eq!(strip(size, 1.0), None);
        assert_eq!(strip(size, 0.5), Some(Rectangle::new((0.0, 100.0).into(), (700.0, 200.0).into())));
        assert_eq!(strip(size, 0.0).unwrap().size.h, 0.0);
    }

    #[test]
    fn which_panels_are_moved() {
        for n in ["rofi", "notifications", "waybar", "wofi", "launcher", ""] { assert!(animated(n, Layer::Top), "{n}"); }
        for n in ["monolith-bar", "monolith-menu", "selection", "hyprpicker"] { assert!(!animated(n, Layer::Overlay), "{n}"); }
        assert!(!animated("swww-daemon", Layer::Background));
    }
}
