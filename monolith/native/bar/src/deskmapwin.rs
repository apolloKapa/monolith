//! Your desktop as the menu, its window (deskmap.rs draws it): a layer over the screen in use that
//! lets nothing through, its keys and its pointer, and Settings opened on what's picked.

use super::*;
use crate::deskmap::{Act, Map, Seen};

pub struct MapWin {
    pub layer: LayerSurface, out: wl_output::WlOutput,
    pool: Option<SlotPool>, size: (u32, u32), pub scale: i32, configured: bool,
    pub m: Map, opened: Instant, pub closing: Option<Instant>,
}

impl MapWin {
    /// it's over all of that screen: how far down its search field goes
    pub fn covers(&self, out: &wl_output::WlOutput) -> Option<i32> { (&self.out == out && self.configured && self.closing.is_none()).then(|| self.m.find_low()) }
}

impl App {
    /// opened on the screen in use, or put away when it's open
    pub fn toggle_map(&mut self) {
        if self.map.as_ref().is_some_and(|m| m.closing.is_none()) { self.close_map(); return; }
        self.map = None;
        let Some(out) = self.focused_output().or_else(|| self.bars.first().map(|b| b.output.clone())) else { return };
        let Some((name, scale)) = self.bars.iter().find(|b| b.output == out).map(|b| (b.name.clone(), b.scale)) else { return };
        self.close_hub(); self.close_launcher(); self.close_settings(); self.close_picker();
        if self.board.is_some() { self.close_board(); }
        let m = Map::new(self.map_seen(&name));
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-map"), Some(&out));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        self.map = Some(MapWin { layer, out, pool: None, size: (0, 0), scale, configured: false, m, opened: Instant::now(), closing: None });
        sounds::play("open");
    }

    /// where everything is on this screen now
    fn map_seen(&self, name: &str) -> Seen {
        let v = settings::current();
        let word = |k: &str, d: &str| prefs::get(&v, k).as_str().unwrap_or(d).to_string();
        let mut s = Seen { bar_edge: self.island.as_ref().map_or_else(|| word("bar.position", "bottom"), |i| i.edge().to_string()), dock_edge: self.dock_spec.edge.clone(), notes: word("notifications.position", "top-right"), ..Default::default() };
        let Some(b) = self.bars.iter().find(|b| b.name == name) else { return s };
        let (sw, sh) = (b.wall.size.0 as f32, b.wall.size.1 as f32);
        s.size = (sw, sh);
        (s.bar_off, s.dock_off) = (b.hidden, b.dock.is_none());
        if let Some(sp) = self.island.as_ref().filter(|_| !b.hidden && b.configured && !b.tucked) { let r = sp.place(sw, sh, b.width as f32); s.bar = Some((r[0], r[1], r[2], r[3])); }
        if let Some(d) = b.dock.as_ref().filter(|d| d.configured && !d.hidden && d.show.now() > 0.5) {
            let (cw, ch) = if d.vert { (d.cap.1 as f32, d.cap.0 as f32) } else { (d.cap.0 as f32, d.cap.1 as f32) };
            let (dw, dh) = (d.size.0 as f32, d.size.1 as f32);
            s.dock = Some(match s.dock_edge.as_str() {
                "top" => ((sw - cw) / 2.0, dh - ch, cw, ch), "left" => (dw - cw, (sh - ch) / 2.0, cw, ch), "right" => (sw - dw, (sh - ch) / 2.0, cw, ch),
                _ => ((sw - cw) / 2.0, sh - dh, cw, ch),
            });
        }
        s.minis = b.minis.iter().filter(|m| m.shown && !m.tucked && m.configured).map(|m| (m.at.0 as f32, m.at.1 as f32, m.size.0 as f32, m.size.1 as f32)).collect();
        s.widgets = self.widgets.iter().filter(|w| w.output == b.output && w.configured).filter_map(|w| {
            let p = w.layer.link.borrow().place;
            let (pw, ph) = (p.size.0 as f32, p.size.1 as f32);
            let at = shadow::origin(&p, (sw as i32, sh as i32), (0, 0, 0, 0));
            let (x, y) = (at.0 as f32, at.1 as f32);
            (pw > 8.0 && ph > 8.0 && x < sw && y < sh && x + pw > 0.0 && y + ph > 0.0).then_some((x, y, pw, ph))
        }).collect();
        s.windows = self.niri.frames_on(name).into_iter().map(|w| (w.1[0] as f32, w.1[1] as f32, w.1[2] as f32, w.1[3] as f32)).collect();
        s
    }

    pub fn close_map(&mut self) {
        let Some(w) = self.map.as_mut().filter(|w| w.closing.is_none()) else { return };
        w.closing = Some(Instant::now());
        w.layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        if let Ok(r) = Region::new(&self.compositor) { w.layer.wl_surface().set_input_region(Some(r.wl_region())); }
        self.draw_map();
        // (a screen that shows no frames, switched off: gone anyway)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_secs_f32(draw::ms(160.0) + 0.4)), |_, _, app: &mut App| { if app.map.as_ref().is_some_and(|w| w.closing.is_some()) { app.map = None; } TimeoutAction::Drop });
    }
    pub fn map_is(&self, s: &wl_surface::WlSurface) -> bool { self.map.as_ref().is_some_and(|w| w.layer.wl_surface() == s) }
    pub fn map_size(&mut self, layer: &LayerSurface, size: (u32, u32)) -> bool {
        let Some(w) = self.map.as_mut().filter(|w| &w.layer == layer) else { return false };
        w.size = size;
        if w.m.seen.size != (size.0 as f32, size.1 as f32) { let mut s = std::mem::take(&mut w.m.seen); s.size = (size.0 as f32, size.1 as f32); w.m = Map::new(s); }
        if !w.configured { w.configured = true; w.opened = Instant::now(); }
        self.draw_map();
        true
    }

    pub fn draw_map(&mut self) {
        let _prof = prof::Span::new("draw_map");
        let Some(s) = self.map.as_ref().filter(|w| w.configured && w.size.0 > 0).map(|w| w.layer.wl_surface().clone()) else { return };
        if self.hold(&s) { return; }
        let Some(wb) = &mut self.map else { return };
        let part = |at: Instant, ms: f32| { let d = draw::ms(ms); if d <= 0.0 { 1.0 } else { (at.elapsed().as_secs_f32() / d).min(1.0) } };
        let k = match wb.closing { Some(t) => 1.0 - part(t, 140.0), None => ease_out(part(wb.opened, 200.0)) };
        if wb.closing.is_some() && k <= 0.0 { self.map = None; return; }
        let (w, h) = (wb.size.0 as i32 * wb.scale, wb.size.1 as i32 * wb.scale);
        let need = (w * h * 4) as usize;
        if wb.pool.as_ref().is_none_or(|p| p.len() < need) { wb.pool = SlotPool::new(need * 2, &self.shm).ok(); }
        let Some(pool) = &mut wb.pool else { return };
        let Ok((buffer, canvas)) = pool.buffer_exact(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        wb.m.paint(&mut self.painter, canvas, w as u32, h as u32, wb.scale as f32, k);
        if std::env::var_os("MONOLITH_BAR_DEBUG").is_some() { for q in wb.m.pieces.iter() { eprintln!("mz {:?} {} @ {:.0} {:.0}", q.what, q.tab, q.pill.0 + q.pill.2 / 2.0, q.pill.1 + q.pill.3 / 2.0); } }
        s.set_buffer_scale(wb.scale);
        s.damage_buffer(0, 0, w, h);
        if wb.m.motion.moving || wb.closing.is_some() || k < 1.0 { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        if buffer.attach_to(&s).is_ok() { wb.layer.commit(); }
    }

    fn map_do(&mut self, act: Act) {
        match act {
            Act::None => self.draw_map(),
            Act::Close => { sounds::play("close"); self.close_map(); }
            Act::Go(tab, title) => {
                let out = self.map.as_ref().map(|w| w.out.clone());
                self.close_map();
                if let Some(o) = out { self.open_settings(&o, tab); }
                // (a setting looked up: gone to on its page, and shown there)
                if let Some(t) = title { if let Some(st) = self.pst() { st.go_to(tab, t); } self.draw_settings(); }
            }
        }
    }
    pub fn map_pointer(&mut self, e: &PointerEvent) {
        let Some(w) = self.map.as_mut().filter(|w| w.closing.is_none()) else { return };
        let (x, y) = (e.position.0 as f32, e.position.1 as f32);
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => if w.m.motion(x, y) { self.draw_map(); },
            PointerEventKind::Press { button: 0x110, .. } => { let act = w.m.press(x, y); self.map_do(act); }
            PointerEventKind::Press { button: 0x111, .. } => self.map_do(Act::Close),
            _ => {}
        }
    }
    pub fn map_key(&mut self, e: &KeyEvent) {
        let (ctrl, shift) = (self.ctrl, self.mods4[3]);
        let Some(w) = self.map.as_mut().filter(|w| w.closing.is_none()) else { return };
        let act = w.m.key(e.keysym, e.utf8.as_deref(), ctrl, shift);
        self.map_do(act);
    }
    pub fn map_cursor(&self, x: f32, y: f32) -> CursorShape {
        self.map.as_ref().map_or(CursorShape::Default, |w| if w.m.text(x, y) { CursorShape::Text } else if w.m.hand(x, y) { CursorShape::Pointer } else { CursorShape::Default })
    }
}
