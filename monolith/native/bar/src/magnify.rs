//! The screen magnified round the pointer (`monolith zoom`, Super+Ctrl and the wheel) where the
//! desktop can't do it itself (niri, mango, sway, DriftWM; Bedrock, Hyprland and Umbriel zoom the
//! live screen). One picture of the screen, taken as it opens, over all of it; the compositor is
//! told which part of it to show (wp_viewport, in fractions of a pixel), so a frame of it is a few
//! numbers and it glides however fast the wheel turns. (A program opened again with a new picture
//! for each notch did it before: it jumped.)

use super::*;

/// the most it magnifies, how much closer a notch is, and how quickly it follows (as Bedrock's zoom.rs)
const MOST: f64 = 16.0;
const NOTCH: f64 = 1.22;
const PACE: f64 = 17.0;

/// how far in, and how far it's going (as logarithms: a step feels as big at 8x as at 1x)
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide { want: f64, now: f64, speed: f64 }

impl Glide {
    fn step(&mut self, what: &str, notches: f64) {
        self.want = match what {
            "in" => self.want + NOTCH.ln() * notches,
            "out" => self.want - NOTCH.ln() * notches,
            "off" => 0.0,
            _ if self.want > 0.0 => 0.0,
            _ => 2f64.ln(),
        }.clamp(0.0, MOST.ln());
    }
    fn tick(&mut self, dt: f64) {
        let n = (dt * PACE / 0.1).ceil().clamp(1.0, 50.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.speed += ((self.want - self.now) * PACE * PACE - self.speed * 2.0 * PACE) * h;
            self.now += self.speed * h;
        }
        if (self.want - self.now).abs() < 0.0004 && self.speed.abs() < 0.01 { self.now = self.want; self.speed = 0.0; }
        self.now = self.now.max(0.0);
    }
}

/// the part of a picture shown at `k` times, what's under the pointer staying there (`at`: how far
/// across and down the screen it is, 0 to 1). In whole 256ths, the finest a compositor is told, and
/// never past the picture's edge: that's an error that ends the whole shell
fn part(size: (u32, u32), at: (f64, f64), k: f64) -> (f64, f64, f64, f64) {
    let one = |len: u32, at: f64| {
        let len = len as f64 * 256.0;
        let long = (len / k.max(1.0)).round().clamp(256.0, len);
        let from = (at.clamp(0.0, 1.0) * (len - long)).round().clamp(0.0, len - long);
        (from / 256.0, long / 256.0)
    };
    let ((x, w), (y, h)) = (one(size.0, at.0), one(size.1, at.1));
    (x, y, w, h)
}

pub struct Mag {
    layer: LayerSurface, view: WpViewport, pool: Option<SlotPool>,
    pic: Option<tiny_skia::Pixmap>, px: (u32, u32), size: (u32, u32), g: Glide, at: (f64, f64), last: Instant, asked: bool,
    /// the pointer moved since the last frame
    moved: bool,
}

impl Drop for Mag {
    fn drop(&mut self) { self.view.destroy(); }
}

impl App {
    /// `monolith zoom in`, `out`, `toggle` or `off`
    pub fn zoom(&mut self, what: &str) {
        if !matches!(what, "in" | "out" | "toggle" | "off") || self.lock.is_some() { return; }
        if let Some(m) = &mut self.mag { m.g.step(what, 1.0); self.mag_go(); return; }
        // (its picture on its way: the steps meanwhile are counted)
        if let Some(g) = &mut self.mag_ask { g.step(what, 1.0); return; }
        let mut g = Glide::default();
        g.step(what, 1.0);
        if g.want <= 0.0 || self.capture.is_some() { return; }
        let Some(out) = self.focused_output() else { return };
        let Some(b) = self.bars.iter().find(|b| b.output == out) else { return };
        let Some((w, h)) = self.outputs.info(&out).and_then(|i| i.logical_size) else { return };
        let asked = vec![(b.name.clone(), (w as u32, h as u32), (0, 0))];
        self.mag_ask = Some(g);
        let (tx, rx) = calloop::channel::channel::<Option<capture::Frozen>>();
        std::thread::spawn(move || { let _ = tx.send(capture::freeze(&asked).pop()); });
        let _ = self.handle.insert_source(rx, |e, _, app: &mut App| {
            let calloop::channel::Event::Msg(f) = e else { return };
            let Some(g) = app.mag_ask.take() else { return };
            if let Some(f) = f.filter(|_| g.want > 0.0 && app.lock.is_none() && app.capture.is_none()) { app.mag_open(f, g); }
        });
    }

    fn mag_open(&mut self, f: capture::Frozen, g: Glide) {
        let Some(out) = self.bars.iter().find(|b| b.name == f.name).map(|b| b.output.clone()) else { return };
        let Ok(vp) = self.viewporter.get().cloned() else { return };
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("monolith-native-zoom"), Some(&out));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        // (Esc closes it. The desktop's own shortcuts still work: more of the wheel gets to it)
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        let view = vp.get_viewport(layer.wl_surface(), &self.qh, ());
        layer.commit();
        let px = (f.px.width(), f.px.height());
        self.mag = Some(Mag { layer, view, pool: None, pic: Some(f.px), px, size: (0, 0), g, at: (0.5, 0.5), last: Instant::now(), asked: false, moved: false });
    }

    /// its size (each time: a screen that changed closes it, its picture is of the old one)
    pub fn mag_size(&mut self, layer: &LayerSurface, size: (u32, u32)) -> bool {
        let Some(m) = self.mag.as_mut().filter(|m| &m.layer == layer) else { return false };
        if size.0 == 0 || size.1 == 0 { return true; }
        if m.pic.is_none() { if m.size != size { self.mag = None; } return true; }
        m.size = size;
        let (w, h) = (m.px.0 as i32, m.px.1 as i32);
        let Some(pic) = m.pic.take() else { return true };
        let shown = SlotPool::new((w * h * 4) as usize, &self.shm).ok().and_then(|mut pool| {
            let (buffer, canvas) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Xrgb8888).ok()?;
            for (d, s) in canvas.chunks_exact_mut(4).zip(pic.data().chunks_exact(4)) { d.copy_from_slice(&[s[2], s[1], s[0], 255]); }
            let s = m.layer.wl_surface();
            m.view.set_destination(size.0 as i32, size.1 as i32);
            s.damage_buffer(0, 0, w, h);
            buffer.attach_to(s).ok()?;
            Some(pool)
        });
        if shown.is_none() { self.mag = None; return true; }
        m.pool = shown;
        // (the same picture as what's under it: nothing is seen to change till it moves. The
        // pointer's place comes with the first frames, as it enters)
        m.last = Instant::now();
        self.mag_draw();
        true
    }

    fn mag_go(&mut self) {
        let Some(m) = &mut self.mag else { return };
        if m.pool.is_none() || m.asked { return; }
        m.last = Instant::now();
        self.mag_draw();
    }

    pub fn mag_is(&self, s: &wl_surface::WlSurface) -> bool { self.mag.as_ref().is_some_and(|m| m.layer.wl_surface() == s) }
    pub fn mag_closed(&mut self, layer: &LayerSurface) { if self.mag.as_ref().is_some_and(|m| &m.layer == layer) { self.mag = None; } }

    pub fn mag_frame(&mut self) {
        let Some(m) = &mut self.mag else { return };
        m.asked = false;
        if m.moved || m.g.now != m.g.want { self.mag_draw(); }
    }

    /// this frame's part of it
    fn mag_draw(&mut self) {
        let Some(m) = &mut self.mag else { return };
        let dt = m.last.elapsed().as_secs_f64().min(0.05);
        m.last = Instant::now();
        if draw::animations_on() { m.g.tick(dt); } else { m.g.now = m.g.want; }
        // (all the way out: gone, the live screen as it was under it)
        if m.g.now <= 0.0 && m.g.want <= 0.0 { self.mag = None; return; }
        let (x, y, w, h) = part(m.px, m.at, m.g.now.exp());
        m.view.set_source(x, y, w, h);
        let s = m.layer.wl_surface();
        s.frame(&self.qh, FrameCallbackData(s.clone()));
        m.asked = true;
        m.moved = false;
        m.layer.commit();
    }

    pub fn mag_pointer(&mut self, e: &PointerEvent) {
        let Some(m) = &mut self.mag else { return };
        match e.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if m.size.0 == 0 { return; }
                m.at = (e.position.0 / m.size.0 as f64, e.position.1 / m.size.1 as f64);
                // (one picture a frame: the next one has where it is by then)
                m.moved = true;
            }
            PointerEventKind::Axis { vertical: v, .. } => {
                let n = if v.discrete != 0 { v.discrete as f64 } else { v.absolute / 15.0 };
                if n == 0.0 { return; }
                m.g.step(if n < 0.0 { "in" } else { "out" }, n.abs());
            }
            PointerEventKind::Press { .. } => m.g.step("off", 1.0),
            _ => return,
        }
        self.mag_go();
    }

    pub fn mag_key(&mut self, e: &KeyEvent) {
        let what = match e.keysym {
            Keysym::plus | Keysym::equal | Keysym::KP_Add => "in",
            Keysym::minus | Keysym::KP_Subtract => "out",
            Keysym::Escape | Keysym::_0 | Keysym::KP_0 | Keysym::q => "off",
            _ => return,
        };
        self.zoom(what);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a part past the picture's edge ends the shell (wp_viewport.out_of_buffer)
    #[test]
    fn the_part_shown_is_inside_the_picture() {
        for size in [(1366u32, 768u32), (2560, 1440), (3440, 1440), (1, 1), (3841, 2161)] {
            for k in [1.0, 1.0000001, 1.013, 2.0, 7.77, 16.0] {
                for at in [(0.0, 0.0), (1.0, 1.0), (0.31337, 0.77), (-3.0, 9.0)] {
                    let (x, y, w, h) = part(size, at, k);
                    assert!(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= size.0 as f64 && y + h <= size.1 as f64, "{size:?} {k} {at:?}: {x} {y} {w} {h}");
                    for v in [x, y, w, h] { assert_eq!((v * 256.0).fract(), 0.0); }
                }
            }
        }
        let (x, _, w, _) = part((2560, 1440), (0.25, 0.5), 2.0);
        assert_eq!((x, w), (320.0, 1280.0));
        assert_eq!((640.0 - x) * 2.0, 640.0, "what was under the pointer still is");
    }

    #[test]
    fn it_glides_there_and_back() {
        let mut g = Glide::default();
        g.step("toggle", 1.0);
        let mut n = 0;
        while g.now != g.want { let was = g.now; g.tick(1.0 / 144.0); assert!(g.now >= was); n += 1; assert!(n < 200); }
        assert!((g.now.exp() - 2.0).abs() < 1e-9);
        g.step("toggle", 1.0);
        for _ in 0..200 { g.tick(1.0 / 60.0); }
        assert_eq!(g.now, 0.0);
        for _ in 0..99 { g.step("in", 1.0); }
        assert!((g.want.exp() - MOST).abs() < 1e-6);
    }
}
