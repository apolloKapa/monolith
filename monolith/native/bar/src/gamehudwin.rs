//! The windows of what's shown over a game (gamehud.rs draws it): the performance overlay and the keys
//! on screen, over everything, clicks going through them; and moving them: with "Move" on they take
//! the mouse, and are dragged where they should be. They're there whenever they're switched on, game
//! mode or not.

use super::*;
use crate::gamehud::{self, Counts, Extra, Fps, Hud, Now, Pad};
use crate::keyfeed::{self, Feed, Msg};
use smithay_client_toolkit::seat::pointer::PointerEventKind as P;

/// the two of them: which settings are its own
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Which { Hud, Pad }
impl Which {
    fn at(self) -> &'static str { match self { Which::Hud => "gaming.hud.at", Which::Pad => "gaming.pad.at" } }
    fn name(self) -> &'static str { match self { Which::Hud => "monolith-native-perf", Which::Pad => "monolith-native-keys" } }
    fn own(self, v: &serde_json::Value) -> serde_json::Value { v["gaming"][match self { Which::Hud => "hud", Which::Pad => "pad" }].clone() }
}

struct Win {
    which: Which, output: wl_output::WlOutput, layer: LayerSurface, pool: Option<SlotPool>, scale: i32, configured: bool,
    /// its picture's size, where it is and the screen's size (logical)
    size: (u32, u32), at: (i32, i32), screen: (i32, i32),
    /// moving: the strip with Done, over it or under it
    strip: Option<bool>, held: bool, over_done: bool, moved: (f64, f64),
    /// a frame asked for and not here yet; drawn again when it comes
    waits: bool, again: bool,
}

const STRIP: i32 = 44;
/// the narrowest it's while it's moved: Done and its words fit
const STRIP_W: u32 = 236;

#[derive(Default)]
pub struct Huds { wins: Vec<Win>, pub moving: bool, hud: Option<Hud>, pad: Option<Pad>, counts: Counts, extra: Extra, now: Now, fps: Option<Fps>, keys: Option<(Vec<u32>, Feed)>, frames: Option<Feed>, tick: bool }

impl Huds {
    pub fn forget_cat(&mut self) { self.counts.real = Default::default(); }
    pub fn has_real_cat(&self) -> bool { self.pad.as_ref().is_some_and(|p| p.real.is_some()) }
    pub fn follows_mouse(&self) -> bool { self.pad.as_ref().is_some_and(|p| p.real == Some(crate::catreal::Kind::Mouse)) }
}
impl App {
    /// the mouse moved: the cat that follows it
    pub fn hud_mouse_moved(&mut self) { if self.huds.follows_mouse() && self.lock.is_none() { self.draw_hud(Which::Pad); } }
    pub fn hud_is(&self, s: &wl_surface::WlSurface) -> bool { self.huds.wins.iter().any(|w| w.layer.wl_surface() == s) }
    pub fn hud_carried(&self) -> bool { self.huds.wins.iter().any(|w| w.held) }

    /// both as the settings say now: up, gone, or changed. Every second, and at once when one's changed
    pub fn huds_sync(&mut self, v: &serde_json::Value) {
        // (being moved: there, whether game mode is on or not)
        let on = |k: &str| crate::gamehud::shown(v, k, self.game.is_some() || self.huds.moving) && self.lock.is_none();
        let (hud, pad) = (on("overlay"), on("keys"));
        // the frames and the keys: asked for only while something shows them
        let h = hud.then(|| Hud::of(v));
        let want = h.as_ref().is_some_and(|h| h.wants(&["fps", "frametime", "graph"]));
        if want != self.huds.frames.is_some() { self.huds.fps = None; self.huds.frames = want.then(|| keyfeed::frames(self.hud_tx.clone())); }
        let d = pad.then(|| Pad::of(v));
        let codes: Vec<u32> = d.as_ref().map(|d| d.codes()).unwrap_or_default();
        if self.huds.keys.as_ref().map(|k| &k.0[..]).unwrap_or(&[]) != &codes[..] {
            self.huds.counts.let_go(Instant::now());
            self.huds.keys = None;
            keyfeed::SOURCE.store(0, std::sync::atomic::Ordering::Relaxed);
            if !codes.is_empty() { self.huds.keys = Some((codes.clone(), keyfeed::keys(codes, self.hud_tx.clone()))); }
        }
        if let Some(h) = &h { self.huds.now = self.huds.extra.read(h, &self.stats, self.huds.fps.clone()); }
        let same = self.huds.pad == d;
        (self.huds.hud, self.huds.pad) = (h, d);
        if !hud && !pad { self.huds.moving = false; }
        for (which, on) in [(Which::Hud, hud), (Which::Pad, pad)] {
            if !on { self.huds.wins.retain(|w| w.which != which); continue; }
            self.hud_place(which, v);
            // (the numbers change every second; the keys only with a key, or their settings)
            if which == Which::Hud || !same || (self.huds.pad.as_ref().is_some_and(|p| p.cat.is_some()) && self.huds.counts.cat_nods(Instant::now())) { self.draw_hud(which); }
        }
        self.rel_sync();
        self.cat_sync();
    }

    /// how big one is now
    fn hud_wants(&mut self, which: Which) -> (u32, u32) {
        match which {
            Which::Hud => { let Some(h) = &self.huds.hud else { return (48, 28) }; let ls = gamehud::lines(&h.items, &self.huds.now); gamehud::hud_size(&mut self.painter, h, &ls) }
            Which::Pad => self.huds.pad.as_ref().map_or((48, 48), gamehud::pad_size),
        }
    }

    /// its window made, or its size and place set right
    fn hud_place(&mut self, which: Which, v: &serde_json::Value) {
        let own = which.own(v);
        let name = own["screen"].as_str().unwrap_or("").to_string();
        let i = self.huds.wins.iter().position(|w| w.which == which);
        // (the screen it's set to; else the one it's on; else the one in use)
        let set = self.bars.iter().find(|b| !name.is_empty() && b.name == name).map(|b| b.output.clone());
        let Some(output) = set.or_else(|| i.map(|i| self.huds.wins[i].output.clone())).or_else(|| self.focused_output()) else { return };
        let i = match i { Some(k) if self.huds.wins[k].output != output => { self.huds.wins.remove(k); None } i => i };
        let info = self.outputs.info(&output);
        let screen = info.as_ref().and_then(|i| i.logical_size).unwrap_or((1920, 1080));
        let size = self.hud_wants(which);
        let part = |k: usize| own["at"][k].as_f64().map(|f| f.clamp(0.0, 1.0));
        let room = ((screen.0 - size.0 as i32).max(0), (screen.1 - size.1 as i32).max(0));
        let at = match (part(0), part(1)) {
            (Some(x), Some(y)) => ((x * room.0 as f64).round() as i32, (y * room.1 as f64).round() as i32),
            // (as they come: the numbers top left, clear of a bar there; the keys bottom left)
            _ => {
                let bar = island::Spec::of(v);
                let clear = |e: &str| if bar.edge() == e { (bar.height + bar.margin) as i32 } else { 0 };
                match which { Which::Hud => (10 + clear("left"), 10 + clear("top")), Which::Pad => {
                    // (above a dock along the bottom, however long it is)
                    let d = &v["dock"];
                    let dock = if d["enabled"].as_bool() != Some(false) && matches!(d["position"].as_str(), None | Some("bottom")) { 80 } else { 0 };
                    (24 + clear("left"), room.1 - 24 - clear("bottom").max(dock))
                } }
            }
        };
        let at = (at.0.clamp(0, room.0), at.1.clamp(0, room.1));
        let i = match i {
            Some(i) => i,
            None => {
                let s = self.compositor.create_surface(&self.qh);
                let layer = self.layer_shell.create_layer_surface(&self.qh, s, Layer::Overlay, Some(which.name()), Some(&output));
                layer.set_anchor(Anchor::TOP | Anchor::LEFT);
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                self.huds.wins.push(Win { which, output, layer, pool: None, scale: info.map_or(1, |i| i.scale_factor).max(1), configured: false, size: (0, 0), at: (-1, -1), screen, strip: None, held: false, over_done: false, moved: (0.0, 0.0), waits: false, again: false });
                self.huds.wins.len() - 1
            }
        };
        let moving = self.huds.moving;
        let w = &mut self.huds.wins[i];
        if w.held { return; }
        // (moving: a strip with Done under it, or over it where there's no room)
        let strip = moving.then(|| at.1 + size.1 as i32 + STRIP > screen.1);
        if (w.size, w.at, w.screen, w.strip) == (size, at, screen, strip) { return; }
        let turned = w.strip.is_some() != strip.is_some() || !w.configured;
        (w.size, w.at, w.screen, w.strip) = (size, at, screen, strip);
        let (fw, fh) = w.full();
        w.layer.set_size(fw, fh);
        let (x, y) = w.corner();
        w.layer.set_margin(y, 0, 0, x);
        if turned {
            // (clicks go through it, but while it's moved)
            if moving { w.layer.wl_surface().set_input_region(None); }
            else if let Ok(r) = Region::new(&self.compositor) { w.layer.wl_surface().set_input_region(Some(r.wl_region())); }
        }
        w.layer.commit();
    }

    pub fn hud_configured(&mut self, layer: &LayerSurface) -> bool {
        let Some(w) = self.huds.wins.iter_mut().find(|w| &w.layer == layer) else { return false };
        w.configured = true;
        let which = w.which;
        self.draw_hud(which);
        true
    }
    pub fn hud_closed(&mut self, layer: &LayerSurface) { self.huds.wins.retain(|w| &w.layer != layer); }
    pub fn hud_output_gone(&mut self, o: &wl_output::WlOutput) { self.huds.wins.retain(|w| &w.output != o); }
    pub fn hud_scaled(&mut self, s: &wl_surface::WlSurface, scale: i32) {
        let Some(w) = self.huds.wins.iter_mut().find(|w| w.layer.wl_surface() == s) else { return };
        if w.scale == scale.max(1) { return; }
        w.scale = scale.max(1);
        let which = w.which;
        self.draw_hud(which);
    }
    /// the frame asked for came
    pub fn hud_frame(&mut self, s: &wl_surface::WlSurface) {
        let Some(w) = self.huds.wins.iter_mut().find(|w| w.layer.wl_surface() == s) else { return };
        w.waits = false;
        if std::mem::take(&mut w.again) { let which = w.which; self.draw_hud(which); }
    }

    fn draw_hud(&mut self, which: Which) {
        let now = Instant::now();
        let Some(w) = self.huds.wins.iter_mut().find(|w| w.which == which) else { return };
        if !w.configured || w.size.0 == 0 { return; }
        if w.waits { w.again = true; return; }
        let sc = w.scale;
        let (fw, fh) = w.full();
        let (pw, ph) = (fw as i32 * sc, fh as i32 * sc);
        let need = (pw * ph * 4) as usize;
        if w.pool.as_ref().is_none_or(|p| p.len() < need) { w.pool = SlotPool::new(need * 2, &self.shm).ok(); }
        let Some(pool) = &mut w.pool else { return };
        let Ok((buffer, canvas)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        canvas.fill(0);
        let p = &mut self.painter;
        let s = sc as f32;
        let top = if w.strip == Some(true) { STRIP } else { 0 };
        let mut goes = false;
        if let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, pw as u32, ph as u32) {
            let at = (0.0, top as f32 * s);
            match which {
                Which::Hud => if let Some(h) = &self.huds.hud {
                    let ls = gamehud::lines(&h.items, &self.huds.now);
                    gamehud::paint_hud(p, &mut pm, h, &ls, self.huds.now.fps.as_ref().map_or(&[][..], |f| &f.times), at, s);
                },
                Which::Pad => if let Some(d) = &self.huds.pad { gamehud::paint_pad(p, &mut pm, d, &mut self.huds.counts, now, at, s); goes = self.huds.counts.moving(d.trail.as_ref().map(|t| t.takes()), now) || d.real.is_some_and(|k| self.huds.counts.real.moving(k, now)); },
            }
            if let Some(over) = w.strip {
                let accent = p.colors.accent;
                let (cw, ch) = (w.size.0 as f32 * s, w.size.1 as f32 * s);
                let mut tint = accent; tint.set_alpha(if w.held { 0.16 } else { 0.08 });
                draw::Painter::outlined_plain(&mut pm, s, at.1 + s, cw - 2.0 * s, ch - 2.0 * s, 10.0 * s, tint, 2.0 * s, accent);
                let y = (if over { 4.0 } else { w.size.1 as f32 + 6.0 }) * s;
                draw::Painter::pill(&mut pm, 0.0, y, STRIP_W as f32 * s, 34.0 * s, 12.0 * s, gamehud::backing(p, 1.0));
                let words = p.fit(crate::i18n::tr("Drag it anywhere"), 12.0 * s, 0, 138.0 * s);
                p.text_k(&mut pm, &words, 12.0 * s, y + 17.0 * s, 12.0 * s, p.colors.text, 0);
                let b = Win::done(over, w.size.1);
                let fill = if w.over_done { draw::lerp(accent, p.colors.text, 0.15) } else { accent };
                draw::Painter::pill(&mut pm, b[0] * s, b[1] * s, b[2] * s, b[3] * s, 9.0 * s, fill);
                let on = p.colors.m("on_primary", (0, 0, 0), 1.0);
                let t = p.fit(crate::i18n::tr("Done"), 12.0 * s, 5, (b[2] - 8.0) * s);
                let tw = p.width_k(&t, 12.0 * s, 5);
                p.text_k(&mut pm, &t, b[0] * s + (b[2] * s - tw) / 2.0, (b[1] + b[3] / 2.0) * s, 12.0 * s, on, 5);
            }
        }
        let sf = w.layer.wl_surface().clone();
        sf.set_buffer_scale(sc);
        sf.damage_buffer(0, 0, pw, ph);
        // (one picture a frame, however many keys: the next waits for this one to be shown)
        if which == Which::Pad { sf.frame(&self.qh, FrameCallbackData(sf.clone())); w.waits = true; w.again = goes; }
        if buffer.attach_to(&sf).is_ok() { w.layer.commit(); }
        // (nothing moves, but presses get older: the numbers looked at again a few times a second)
        if which == Which::Pad && !goes && self.huds.counts.counting(now) && !std::mem::replace(&mut self.huds.tick, true) {
            let _ = self.handle.insert_source(calloop::timer::Timer::from_duration(Duration::from_millis(100)), |_, _, app: &mut App| { app.huds.tick = false; app.draw_hud(Which::Pad); TimeoutAction::Drop });
        }
    }

    pub fn hud_msg(&mut self, m: Msg) {
        match m {
            Msg::Key(c, down) => if self.lock.is_none() && self.huds.pad.as_ref().is_some_and(|d| d.hear(&mut self.huds.counts, c, down, Instant::now())) { self.draw_hud(Which::Pad); },
            Msg::At(..) | Msg::By(..) => {}
            Msg::LetGo => { self.huds.counts.let_go(Instant::now()); self.draw_hud(Which::Pad); }
            Msg::Fps(f) => {
                let was = self.huds.fps.is_some();
                self.huds.fps = f.clone();
                self.huds.now.fps = f;
                // (told now or not any more: its line comes or goes)
                if was != self.huds.fps.is_some() { let v = settings::raw(); if self.huds.hud.is_some() { self.hud_place(Which::Hud, &v); } }
                self.draw_hud(Which::Hud);
            }
        }
    }

    /// moved about with the mouse, or fixed where they are (the ones off are switched on by who asks)
    pub fn huds_move(&mut self, on: bool) {
        self.huds.moving = on;
        // (Settings would be over them where they're dragged)
        if on && self.settings_win.is_some() { self.close_settings(); }
        if on && self.hub.is_some() { self.close_hub(); }
        for w in &mut self.huds.wins { (w.held, w.over_done) = (false, false); }
        self.huds_now();
    }
    /// the settings looked at now, not in a second
    pub fn huds_now(&mut self) {
        let v = settings::raw();
        self.huds_sync(&v);
        for which in [Which::Hud, Which::Pad] { self.draw_hud(which); }
    }
    pub fn huds_reset(&mut self) { self.huds.counts = Counts::default(); self.draw_hud(Which::Pad); }

    /// `monolith overlay …`: the numbers or the keys shown, hidden or the other way round; moved; counted from zero
    pub fn hud_cmd(&mut self, what: &str) {
        let v = settings::raw();
        // (one that waits for game mode, asked for outside it: it's to be seen now, so always)
        let game = self.game.is_some();
        let flip = |k: &str, to: Option<bool>| {
            let to = to.unwrap_or(!crate::gamehud::shown(&v, k, game));
            if to && !game && crate::gamehud::only_playing(&v, k) { settings::write(&format!("gaming.{k}When"), "always".into()); }
            settings::write(&format!("gaming.{k}"), to.into());
        };
        match what {
            "" => flip("overlay", None), "show" => flip("overlay", Some(true)), "hide" => flip("overlay", Some(false)),
            "keys" => flip("keys", None), "keys show" => flip("keys", Some(true)), "keys hide" => flip("keys", Some(false)),
            "keys reset" => { self.huds_reset(); return; }
            "move" => { let on = !self.huds.moving; self.huds_move(on); return; }
            _ => return,
        }
        self.huds_now();
        self.draw_hub();
    }

    pub fn hud_pointer(&mut self, e: &PointerEvent) {
        let Some(i) = self.huds.wins.iter().position(|w| w.layer.wl_surface() == &e.surface) else { return };
        let w = &mut self.huds.wins[i];
        let Some(over) = w.strip else { return };
        let which = w.which;
        let b = Win::done(over, w.size.1);
        let done = { let (x, y) = (e.position.0 as f32, e.position.1 as f32); x >= b[0] && x <= b[0] + b[2] && y >= b[1] && y <= b[1] + b[3] };
        match e.kind {
            P::Press { button: 0x110, .. } => if done { sounds::play("click"); self.huds_move(false); return; } else { w.held = true; w.moved = (w.at.0 as f64, w.at.1 as f64); self.rel_sync(); self.draw_hud(which); }
            P::Release { button: 0x110, .. } if w.held => {
                w.held = false;
                let part = |a: i32, whole: i32, own: u32| { let room = (whole - own as i32).max(1); (a as f64 / room as f64 * 10000.0).round() / 10000.0 };
                settings::write(which.at(), serde_json::json!([part(w.at.0, w.screen.0, w.size.0), part(w.at.1, w.screen.1, w.size.1)]));
                self.huds_now();
            }
            P::Leave { .. } | P::Enter { .. } | P::Motion { .. } => { let on = done && !matches!(e.kind, P::Leave { .. }); if w.over_done != on { w.over_done = on; self.draw_hud(which); } }
            _ => {}
        }
    }
    /// the mouse moved this much with one held
    pub fn hud_move_by(&mut self, dx: f64, dy: f64) {
        let Some(w) = self.huds.wins.iter_mut().find(|w| w.held) else { return };
        w.moved = (w.moved.0 + dx, w.moved.1 + dy);
        let room = ((w.screen.0 - w.size.0 as i32).max(0), (w.screen.1 - w.size.1 as i32).max(0));
        // (the edges and the middle catch it, a few pixels away)
        let snap = |a: f64, room: i32| { let a = a.round() as i32; [0, 10, room / 2, room - 10, room].into_iter().find(|t| (a - t).abs() <= 5).unwrap_or(a).clamp(0, room) };
        let to = (snap(w.moved.0, room.0), snap(w.moved.1, room.1));
        if to == w.at { return; }
        w.at = to;
        let (x, y) = w.corner();
        w.layer.set_margin(y, 0, 0, x);
        w.layer.commit();
    }
}

impl Win {
    /// its window's size: its picture, and the strip while it's moved
    fn full(&self) -> (u32, u32) { if self.strip.is_some() { (self.size.0.max(STRIP_W), self.size.1 + STRIP as u32) } else { self.size } }
    /// where its window's corner is
    fn corner(&self) -> (i32, i32) { (self.at.0, self.at.1 - if self.strip == Some(true) { STRIP } else { 0 }) }
    fn done(over: bool, h: u32) -> [f32; 4] { [STRIP_W as f32 - 76.0, if over { 8.0 } else { h as f32 + 10.0 }, 72.0, 26.0] }
}
