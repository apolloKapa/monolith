//! What floats over the window (menus, dialogs, the progress window, the list of tabs) comes and
//! goes smoothly: it grows out of where it was asked for as it appears, and shrinks back there as
//! it goes. One place for all of them, after the whole window is drawn: each one's picture is
//! moved as it opens, and its last picture is kept and drawn a moment longer once it has closed
//! (it is gone already: a click goes to what is under it). egui only fades them in, barely, and
//! takes them away at once.

use crate::ui::curve;
use egui::emath::TSTransform;
use egui::epaint::ClippedShape;
use egui::{Context, Id, LayerId, Order, Pos2, Rect};
use std::collections::HashMap;

/// how long one takes to come, and to go (seconds; the shell's animation speed on top)
const COME: f32 = 0.18;
const GO: f32 = 0.13;
/// quick to start, gentle to stop
const OUT: [f32; 4] = [0.16, 1.0, 0.3, 1.0];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// a menu: out of where the pointer asked for it
    Menu,
    /// the progress window: out of the status bar's corner, where it lives
    Corner,
    /// a dialog, the quick look: they come in by themselves (with the window behind them
    /// dimming, so they can't be moved whole), and only fade as they go
    Fade,
}

struct Up {
    at: f64,
    from: Pos2,
    kind: Kind,
    rect: Rect,
    shapes: Vec<ClippedShape>,
}

struct Gone {
    at: f64,
    from: Pos2,
    kind: Kind,
    shapes: Vec<ClippedShape>,
    layer: LayerId,
}

#[derive(Default)]
pub struct Pops {
    up: HashMap<LayerId, Up>,
    gone: Vec<Gone>,
    count: u64,
}

/// how the thing at `id` moves; None: one that looks after itself (messages, the drag's badge)
fn kind(id: Id) -> Option<Kind> {
    if ["toast", "drag-badge"].iter().any(|n| id == Id::unique(*n)) {
        return None;
    }
    Some(if id == Id::unique("jobs-list") {
        Kind::Corner
    } else if ["question", "look", "look-back"].iter().any(|n| id == Id::unique(*n)) {
        Kind::Fade
    } else {
        Kind::Menu
    })
}

/// `k` of the way to its place and size, held at the point it comes out of
fn placed(kind: Kind, from: Pos2, k: f32) -> TSTransform {
    let (small, drop) = match kind {
        Kind::Menu => (0.90, 0.0),
        Kind::Corner => (0.92, 10.0),
        Kind::Fade => return TSTransform::IDENTITY,
    };
    let s = small + (1.0 - small) * k;
    TSTransform::new(from.to_vec2() * (1.0 - s) + egui::vec2(0.0, drop * (1.0 - k)), s)
}

impl Pops {
    /// after the whole window is drawn: `pace` is how long things take (1: as they are, 0: no
    /// movement, as the shell's Animations off)
    pub fn frame(&mut self, ctx: &Context, pace: f32) {
        if pace <= 0.0 {
            self.up.clear();
            self.gone.clear();
            return;
        }
        let (now, pointer) = ctx.input(|i| (i.time, i.pointer.latest_pos()));
        let pressed = ctx.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        let ours = |l: &LayerId| l.order == Order::Foreground;
        let layers: Vec<LayerId> = ctx.memory(|m| m.areas().visible_layer_ids()).into_iter().filter(ours).collect();
        let mut seen: Vec<LayerId> = Vec::with_capacity(layers.len());
        let mut moving = false;
        for layer in layers {
            let Some(kind) = kind(layer.id) else { continue };
            // (drawn this time? one being measured draws nothing yet; one just closed neither)
            let shapes: Vec<ClippedShape> = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().filter(|s| !matches!(s.shape, egui::Shape::Noop)).cloned().collect())).unwrap_or_default();
            if shapes.is_empty() {
                continue;
            }
            let Some(rect) = ctx.memory(|m| m.area_rect(layer.id)) else { continue };
            seen.push(layer);
            // (a menu asked for somewhere else while it is open: that one goes, this one comes)
            if kind == Kind::Menu && pressed && self.up.get(&layer).is_some_and(|u| u.rect.min.distance(rect.min) > 24.0) {
                self.leave(layer, now);
            }
            let up = self.up.entry(layer).or_insert_with(|| {
                let from = match kind {
                    Kind::Corner => rect.right_bottom(),
                    // (no pointer near: opened by a key, from the top)
                    _ => pointer.filter(|p| rect.expand(48.0).contains(*p)).map_or(rect.center_top(), |p| rect.clamp(p)),
                };
                Up { at: now, from, kind, rect, shapes: Vec::new() }
            });
            if kind == Kind::Corner {
                up.from = rect.right_bottom();
            }
            (up.rect, up.shapes) = (rect, shapes);
            let k = ((now - up.at) as f32 / (COME * pace)).clamp(0.0, 1.0);
            if k < 1.0 && kind != Kind::Fade {
                moving = true;
                let to = placed(kind, up.from, curve(OUT, k));
                ctx.graphics_mut(|g| g.entry(layer).transform_after_rounding(to));
            }
        }
        let closed: Vec<LayerId> = self.up.keys().filter(|l| !seen.contains(l)).copied().collect();
        for l in closed {
            self.leave(l, now);
        }
        self.gone.retain(|g| ((now - g.at) as f32) < GO * pace);
        for g in &self.gone {
            moving = true;
            let k = 1.0 - curve(OUT, ((now - g.at) as f32 / (GO * pace)).clamp(0.0, 1.0));
            let mut p = ctx.layer_painter(g.layer);
            p.set_opacity(k);
            for s in &g.shapes {
                p.with_clip_rect(s.clip_rect).add(s.shape.clone());
            }
            ctx.graphics_mut(|gr| gr.entry(g.layer).transform_after_rounding(placed(g.kind, g.from, 0.5 + k * 0.5)));
        }
        if moving {
            ctx.request_repaint();
        }
    }

    fn leave(&mut self, layer: LayerId, now: f64) {
        let Some(u) = self.up.remove(&layer) else { return };
        self.count += 1;
        self.gone.push(Gone { at: now, from: u.from, kind: u.kind, shapes: u.shapes, layer: LayerId::new(Order::Foreground, Id::unique(("pop-gone", self.count))) });
    }

    /// whether one is on its way out (the tests)
    #[cfg(test)]
    pub fn leaving(&self) -> usize {
        self.gone.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a pass of a window with a small pop-up in it, or not
    fn pass(ctx: &Context, p: &mut Pops, t: f64, open: bool, pace: f32) -> usize {
        let input = egui::RawInput { time: Some(t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))), ..Default::default() };
        let mut drawn = 0;
        let mut out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            if open {
                egui::Area::new(Id::unique("a-menu")).order(Order::Foreground).fixed_pos(egui::pos2(50.0, 50.0)).show(&ctx, |ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(80.0, 60.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 0.0, egui::Color32::RED);
                });
            }
            p.frame(&ctx, pace);
            drawn = p.gone.iter().map(|g| ctx.graphics(|gr| gr.get(g.layer).map_or(0, |l| l.all_entries().len()))).sum();
        });
        // (no screen here to give the letters' pictures to: epaint panics on ones dropped unseen)
        out.textures_delta.clear();
        drawn
    }

    #[test]
    fn a_closed_one_is_drawn_a_moment_longer() {
        let (ctx, mut p) = (Context::default(), Pops::default());
        for k in 0..20 {
            pass(&ctx, &mut p, k as f64 * 0.016, true, 1.0);
        }
        assert_eq!((p.up.len(), p.leaving()), (1, 0));
        // (closed: its last picture still there, then gone for good)
        assert!(pass(&ctx, &mut p, 0.34, false, 1.0) > 0);
        assert_eq!((p.up.len(), p.leaving()), (0, 1));
        pass(&ctx, &mut p, 0.40, false, 1.0);
        assert_eq!(p.leaving(), 1);
        pass(&ctx, &mut p, 0.60, false, 1.0);
        assert_eq!(p.leaving(), 0);
    }

    #[test]
    fn nothing_moves_with_animations_off() {
        let (ctx, mut p) = (Context::default(), Pops::default());
        for k in 0..4 {
            pass(&ctx, &mut p, k as f64 * 0.016, true, 0.0);
        }
        assert_eq!(pass(&ctx, &mut p, 0.1, false, 0.0), 0);
        assert_eq!((p.up.len(), p.leaving()), (0, 0));
    }

    #[test]
    fn it_ends_exactly_in_its_place() {
        let at = egui::pos2(120.0, 80.0);
        for kind in [Kind::Menu, Kind::Corner] {
            let t = placed(kind, at, 1.0);
            assert!((t * egui::pos2(33.0, 44.0)).distance(egui::pos2(33.0, 44.0)) < 0.01);
            // (and the point it comes out of stays put all along)
            let m = placed(Kind::Menu, at, 0.3);
            assert!((m * at).distance(at) < 0.01);
        }
    }
}
