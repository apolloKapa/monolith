//! Chisel (clickwin.rs): a place to click picked on the screen itself. A thin shade over every
//! screen, a pill at the top that says where the pointer is, and the next press is the place. Esc or
//! the right button: never mind.

use super::*;
use smithay_client_toolkit::seat::pointer::PointerEventKind as P;

/// the pill's surface (logical)
const PW: u32 = 460;
const PH: u32 = 64;

/// one screen's: the shade, and the pill (a small surface of its own: only it is drawn as the pointer moves)
pub struct Pick { shade: LayerSurface, pill: LayerSurface, name: String, scale: i32, size: (u32, u32), pools: [Option<SlotPool>; 2], ready: [bool; 2], at: Option<(i32, i32)> }

impl App {
    pub fn clk_picking(&self) -> bool { !self.clk.pick.is_empty() }
    pub fn clk_pick_is(&self, id: &wayland_client::backend::ObjectId) -> bool { self.clk.pick.iter().any(|p| p.shade.wl_surface().id() == *id) }

    /// asked where
    pub fn clk_pick(&mut self) {
        if self.lock.is_some() || self.clk_picking() || self.clk_going() { return; }
        let on = self.focused_output();
        let screens: Vec<_> = self.bars.iter().map(|b| (b.output.clone(), b.name.clone(), b.scale)).collect();
        for (out, name, scale) in screens {
            let shade = self.layer_shell.create_layer_surface(&self.qh, self.compositor.create_surface(&self.qh), Layer::Overlay, Some("monolith-native-clickpick"), Some(&out));
            shade.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            shade.set_exclusive_zone(-1);
            // (Esc: heard by the screen in use)
            shade.set_keyboard_interactivity(if on.as_ref() == Some(&out) { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None });
            shade.commit();
            let pill = self.layer_shell.create_layer_surface(&self.qh, self.compositor.create_surface(&self.qh), Layer::Overlay, Some("monolith-native-clickpill"), Some(&out));
            pill.set_anchor(Anchor::TOP);
            pill.set_exclusive_zone(-1);
            pill.set_margin(72, 0, 0, 0);
            pill.set_size(PW, PH);
            pill.set_keyboard_interactivity(KeyboardInteractivity::None);
            if let Ok(r) = Region::new(&self.compositor) { pill.wl_surface().set_input_region(Some(r.wl_region())); }
            pill.commit();
            self.clk.pick.push(Pick { shade, pill, name, scale: scale.max(1), size: (0, 0), pools: [None, None], ready: [false, false], at: None });
        }
        if self.clk_picking() { sounds::play("open"); }
    }
    pub fn clk_pick_end(&mut self) { if self.clk_picking() { self.clk.pick.clear(); sounds::play("close"); } }

    pub fn clk_pick_configured(&mut self, layer: &LayerSurface, size: (u32, u32)) -> bool {
        let Some(i) = self.clk.pick.iter().position(|p| &p.shade == layer || &p.pill == layer) else { return false };
        let p = &mut self.clk.pick[i];
        if &p.shade == layer { p.size = size; p.ready[0] = true; self.clk_shade(i); } else { p.ready[1] = true; self.clk_pill(i); }
        true
    }
    pub fn clk_pick_closed(&mut self, layer: &LayerSurface) { if self.clk.pick.iter().any(|p| &p.shade == layer || &p.pill == layer) { self.clk.pick.clear(); } }
    pub fn clk_pick_scaled(&mut self, s: &wl_surface::WlSurface, scale: i32) {
        let Some(i) = self.clk.pick.iter().position(|p| p.shade.wl_surface() == s || p.pill.wl_surface() == s) else { return };
        if self.clk.pick[i].scale != scale.max(1) { self.clk.pick[i].scale = scale.max(1); self.clk_shade(i); self.clk_pill(i); }
    }
    /// the pill's next frame
    pub fn clk_pick_frame(&mut self, s: &wl_surface::WlSurface) -> bool {
        let Some(i) = self.clk.pick.iter().position(|p| p.pill.wl_surface() == s || p.shade.wl_surface() == s) else { return false };
        if self.clk.pick[i].pill.wl_surface() == s { self.clk_pill(i); }
        true
    }

    /// the shade: one plain colour, drawn once
    fn clk_shade(&mut self, i: usize) {
        let p = &mut self.clk.pick[i];
        if !p.ready[0] || p.size.0 == 0 { return; }
        // (one colour: no need for the screen's own sharpness)
        let (w, h) = (p.size.0 as i32, p.size.1 as i32);
        let need = (w * h * 4) as usize;
        if p.pools[0].as_ref().is_none_or(|q| q.len() < need) { p.pools[0] = SlotPool::new(need, &self.shm).ok(); }
        let Some(pool) = &mut p.pools[0] else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        for b in canvas.chunks_exact_mut(4) { b.copy_from_slice(&[0, 0, 0, 84]); }
        let s = p.shade.wl_surface();
        s.set_buffer_scale(1);
        s.damage_buffer(0, 0, w, h);
        if buffer.attach_to(s).is_ok() { p.shade.commit(); }
    }

    /// the pill: what to do, and where the pointer is
    fn clk_pill(&mut self, i: usize) {
        let Some(sf) = self.clk.pick.get(i).filter(|p| p.ready[1]).map(|p| p.pill.wl_surface().clone()) else { return };
        if self.hold(&sf) { return; }
        let pr = &mut self.painter;
        let p = &mut self.clk.pick[i];
        let sc = p.scale;
        let (w, h, s) = (PW as i32 * sc, PH as i32 * sc, sc as f32);
        let need = (w * h * 4) as usize;
        if p.pools[1].as_ref().is_none_or(|q| q.len() < need) { p.pools[1] = SlotPool::new(need * 2, &self.shm).ok(); }
        let Some(pool) = &mut p.pools[1] else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let Some(mut pm) = tiny_skia::PixmapMut::from_bytes(canvas, w as u32, h as u32) else { return };
        pm.fill(tiny_skia::Color::TRANSPARENT);
        let (text, sub, mut fill) = (pr.colors.text, pr.colors.m("on_surface_variant", (160, 160, 160), 1.0), pr.colors.frame());
        // (it has to be read over anything)
        fill.set_alpha(fill.alpha().max(0.92));
        let hair = pr.colors.hair;
        prefs::boxed(&mut pm, 0.0, 0.0, PW as f32, PH as f32, draw::theme_corner(PH as f32, 8.0), fill, 1.0, hair, s);
        let mut line = |t: &str, y: f32, px: f32, k: u8, c: tiny_skia::Color| { let t = pr.fit(t, px * s, k, (PW as f32 - 48.0) * s); let tw = pr.width_k(&t, px * s, k); pr.text_k(&mut pm, &t, (w as f32 - tw) / 2.0, y * s, px * s, c, k); };
        match p.at { Some((x, y)) => line(&format!("X {x}   Y {y}"), 23.0, 15.0, 5, text), None => line(i18n::tr("Pick location"), 23.0, 15.0, 5, text) }
        line(i18n::tr("Press where it should click. Esc: never mind"), 44.0, 11.5, 0, sub);
        sf.set_buffer_scale(sc);
        sf.damage_buffer(0, 0, w, h);
        if buffer.attach_to(&sf).is_ok() { p.pill.commit(); }
    }

    pub fn clk_pick_pointer(&mut self, e: &PointerEvent) {
        let id = e.surface.id();
        let Some(i) = self.clk.pick.iter().position(|p| p.shade.wl_surface().id() == id) else { return };
        let at = (e.position.0.floor().max(0.0) as i32, e.position.1.floor().max(0.0) as i32);
        match e.kind {
            P::Enter { .. } | P::Motion { .. } => if self.clk.pick[i].at.replace(at) != Some(at) { self.clk_pill(i); },
            P::Leave { .. } => if self.clk.pick[i].at.take().is_some() { self.clk_pill(i); },
            P::Press { button: 0x110, .. } => {
                let name = self.clk.pick[i].name.clone();
                self.clk.pick.clear();
                sounds::play("click");
                self.clk_place(at, Some(name));
            }
            P::Press { .. } => self.clk_pick_end(),
            _ => {}
        }
    }
}
