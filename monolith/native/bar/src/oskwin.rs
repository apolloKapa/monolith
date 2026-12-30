//! The virtual keyboard's window (osk.rs draws it): a layer at the bottom of the screen or floating,
//! that never takes the keyboard from the app you type in; the keys it sends, through the desktop's
//! virtual keyboard (zwp_virtual_keyboard_v1); the mouse and the fingers on it. And touch for the rest
//! of the shell: a finger on the bar or a menu is a click there.

use super::*;
use crate::osk::{self, Cap, K, Map, Mods, Opts};
use smithay_client_toolkit::seat::{pointer::PointerEventKind as P, touch::TouchHandler};
use wayland_client::protocol::wl_touch::WlTouch;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1};

delegate_noop!(App: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(App: ignore ZwpVirtualKeyboardV1);

/// what presses a key: the mouse, or a finger by its number
#[derive(Clone, Copy, PartialEq, Debug)]
enum By { Mouse, Finger(i32) }

pub struct Osk {
    pub layer: shadow::Placed, shadow: Option<shadow::Shadow>, blur: BarBlur, pub out: wl_output::WlOutput,
    pool: Option<SlotPool>, size: (u32, u32), pub scale: i32, configured: bool, show: draw::Tween, closing: bool,
    vk: ZwpVirtualKeyboardV1, map: Map, o: Opts, k: f32, caps: Vec<Cap>,
    mods: Mods, last: Option<(K, Instant)>, hover: Option<usize>, down: Vec<(By, usize)>,
    /// floating: where it is on its screen, the screen's size, and what holds it to move it (a
    /// finger: where on it)
    at: (i32, i32), screen: (i32, i32), before: Option<Box<Osk>>, kept_vk: bool,
    /// the language its own key switched to, until the desktop says one itself: some (mango) switch
    /// only the real keyboards
    group: Option<usize>, pub grab: Option<(f64, f64)>, held_by: Option<By>,
    /// its size being changed (its own button): the edges under the pointer, and the pull on them
    resize: Option<u8>, pull: Option<Pull>,
    /// on its way between the bottom of the screen and where it floats; `landing`: down there
    glide: Option<((i32, i32), (i32, i32), draw::Tween)>, landing: bool,
}

/// an edge or a corner (osk::edges; 0: all of it, moved) held, how far it was pulled, how the
/// keyboard was when it was grabbed, and where the finger was last (on the screen)
struct Pull { by: By, edges: u8, far: (f64, f64), size: (u32, u32), at: (i32, i32), last: (f64, f64) }

/// how long it takes from one place to the other
const GLIDE: f32 = 0.34;

impl Osk {
    fn wide(&self) -> (f32, f32) { (self.screen.0 as f32, self.screen.1 as f32) }
    /// its own button to be done resizing, if that's what's there
    fn button_at(&self, x: f64, y: f64) -> Option<usize> { osk::at(&self.caps, x as f32, y as f32).filter(|&i| self.caps[i].k == K::Size) }
    /// where it floats as it's kept: how far along the screen
    fn at_kept(&self) -> serde_json::Value {
        let part = |a: i32, whole: i32, own: u32| { let room = (whole - own as i32).max(1); (a as f64 / room as f64 * 1000.0).round() / 1000.0 };
        serde_json::json!([part(self.at.0, self.screen.0, self.size.0), part(self.at.1, self.screen.1, self.size.1)])
    }
}

impl Drop for Osk {
    fn drop(&mut self) { if !self.kept_vk { self.vk.destroy(); } }
}

/// a terminal pastes with Ctrl+Shift+V: Ctrl+V is a key of its own there
fn terminal(app: &str) -> bool {
    let a = app.to_lowercase();
    ["kitty", "foot", "alacritty", "ghostty", "wezterm", "konsole", "yakuake", "terminal", "ptyxis", "kgx", "tilix", "terminator", "guake", "xterm", "urxvt", "contour", "blackbox", "tabby", "warp", "wave", "cool-retro-term"]
        .iter().any(|t| a.contains(t)) || a == "st"
}

impl App {
    /// An emoji picked: copied, then put where you were typing, once this list is gone and that app
    /// has the keyboard again. It's pasted, as an app takes one from the clipboard whatever way it's
    /// typed in; it stays copied too, as it did
    pub fn put_text(&mut self, text: String) {
        let (tx, rx) = smithay_client_toolkit::reexports::calloop::channel::channel::<bool>();
        std::thread::spawn(move || {
            let mut c = std::process::Command::new("wl-copy");
            // (it's text, said outright: an app asked for a file otherwise by some)
            c.args(["--type", "text/plain;charset=utf-8", "--"]).arg(&text);
            c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            let _ = tx.send(c.status().is_ok_and(|s| s.success()));
        });
        let _ = self.handle.insert_source(rx, |e, _, app: &mut App| {
            let smithay_client_toolkit::reexports::calloop::channel::Event::Msg(ok) = e else { return };
            if !ok { say(i18n::tr("Couldn't copy that"), i18n::tr("wl-copy isn't installed or didn't answer (the package is wl-clipboard).")); return; }
            app.put_when_back(Instant::now());
        });
    }
    /// one of the shell's own surfaces has the keyboard. (One that's gone doesn't, whatever was said
    /// last: Bedrock has nobody left to tell that it went, and the emoji was never put in)
    fn has_keys(&self) -> bool { self.kb_on.as_ref().is_some_and(|s| s.is_alive()) }
    /// (the list fades out first, and the keyboard goes back to the app only then)
    fn put_when_back(&mut self, since: Instant) {
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(30)), move |_, _, app: &mut App| {
            if since.elapsed() > Duration::from_millis(1500) || app.lock.is_some() { return TimeoutAction::Drop; }
            if app.launcher.is_some() || app.has_keys() { return TimeoutAction::ToDuration(Duration::from_millis(20)); }
            let _ = app.handle.insert_source(Timer::from_duration(Duration::from_millis(60)), |_, _, app: &mut App| { app.press_paste(); TimeoutAction::Drop });
            TimeoutAction::Drop
        });
    }
    /// Ctrl+V (Ctrl+Shift+V in a terminal) in the app you're in; nothing with no window in use, or
    /// where programs can't send keys: it's copied all the same
    fn press_paste(&mut self) {
        if self.lock.is_some() || self.launcher.is_some() || self.has_keys() { return; }
        let Some(app) = self.niri.focused_id().and_then(|id| self.niri.window_list().into_iter().find(|w| w.0 == id)).map(|w| w.1) else { return };
        let (Some(mgr), Some(seat), Some(map)) = (self.vk_mgr.clone(), self.seat.clone().or_else(|| self.seats.seats().next()), Map::us()) else { return };
        let Ok(f) = keymap_file(&map.text) else { return };
        let vk = mgr.create_virtual_keyboard(&seat, &self.qh, ());
        use std::os::fd::AsFd;
        vk.keymap(1, f.as_fd(), map.text.len() as u32 + 1);
        // (evdev's numbers for the US keyboard's Ctrl, Shift and V)
        const CTRL: u32 = 29; const SHIFT: u32 = 42; const V: u32 = 47;
        let shift = terminal(&app);
        let mods = 4 | shift as u32;
        vk.key(ms(), CTRL, 1);
        if shift { vk.key(ms(), SHIFT, 1); }
        vk.modifiers(mods, 0, 0, 0);
        vk.key(ms(), V, 1);
        vk.key(ms(), V, 0);
        if shift { vk.key(ms(), SHIFT, 0); }
        vk.key(ms(), CTRL, 0);
        vk.modifiers(0, 0, 0, 0);
        // (gone a moment after: some desktops drop what one sent when it goes at once)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(150)), move |_, _, _: &mut App| { vk.destroy(); TimeoutAction::Drop });
    }
}

/// the time a key is said to be pressed at (ms, from any one moment on)
fn ms() -> u32 {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u32
}

fn say(title: &str, body: &str) { crate::reap::bg(std::process::Command::new("notify-send").args(["-a", "Monolith", "-t", "5000", title, body]).spawn()); }

/// the layout's text where the desktop can read it: a file only we have, already gone from its folder
fn keymap_file(text: &str) -> std::io::Result<std::fs::File> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let path = format!("{dir}/monolith-keymap-{}-{nanos}", std::process::id());
    let mut f = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    let _ = std::fs::remove_file(&path);
    f.write_all(text.as_bytes())?;
    f.write_all(&[0])?;
    Ok(f)
}

impl App {
    pub fn osk_open(&self) -> bool { self.osk.as_ref().is_some_and(|w| !w.closing) }
    pub fn osk_is(&self, s: &wl_surface::WlSurface) -> bool { self.osk.as_ref().is_some_and(|w| w.layer.wl_surface() == s) }

    pub fn toggle_osk(&mut self, out: Option<wl_output::WlOutput>) { if self.osk_open() { self.close_osk(); } else { self.open_osk(out, true); } }

    /// opened on this screen, or the one in use
    pub fn open_osk(&mut self, out: Option<wl_output::WlOutput>, sound: bool) { self.osk_make(out, sound, None); }

    /// a menu opened (or the password dialog): the keyboard over it again. Under it, the menu's cover
    /// took a click on a key for a click outside, and closed. A layer can't be brought to the front:
    /// a new one takes its place, and the old picture stays until the new one is drawn
    pub fn osk_raise(&mut self) {
        let Some(mut old) = self.osk.take_if(|w| !w.closing && w.grab.is_none() && w.pull.is_none() && w.glide.is_none()) else { return };
        old.before = None;
        let out = old.out.clone();
        self.osk_make(Some(out), false, Some(old));
    }

    fn osk_make(&mut self, out: Option<wl_output::WlOutput>, sound: bool, mut old: Option<Osk>) {
        if self.lock.is_some() { return; }
        let Some(out) = out.or_else(|| self.focused_output()) else { return };
        let Some(seat) = self.seat.clone().or_else(|| self.seats.seats().next()) else { return };
        let Some(mgr) = self.vk_mgr.clone() else {
            say(i18n::tr("The virtual keyboard can't type here"), i18n::tr("This desktop doesn't let programs send keys (it has no virtual-keyboard protocol)."));
            return;
        };
        let Some(map) = self.osk_map.as_deref().and_then(Map::new).or_else(Map::plain) else { return };
        let Some(b) = self.bars.iter().find(|b| b.output == out) else { return };
        let (screen, scale) = ((b.wall.size.0 as i32, b.wall.size.1 as i32), b.scale);
        self.osk = None;
        let o = Opts::load();
        let size = osk::size(&o, (screen.0 as f32, screen.1 as f32));
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.make_layer(surface, Layer::Overlay, "monolith-native-keyboard", &out);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(size.0, size.1);
        let v = settings::current();
        let at = &v["osk"]["at"];
        // (kept as how far along the screen it is: another screen, another resolution)
        let (rx, ry) = ((screen.0 - size.0 as i32).max(0), (screen.1 - size.1 as i32).max(0));
        let at = ((at[0].as_f64().unwrap_or(0.5).clamp(0.0, 1.0) * rx as f64) as i32, (at[1].as_f64().unwrap_or(0.9).clamp(0.0, 1.0) * ry as f64) as i32);
        if o.float {
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_exclusive_zone(-1);
            layer.set_margin(at.1, 0, 0, at.0);
        } else {
            layer.set_anchor(Anchor::BOTTOM);
            layer.set_margin(0, 0, 8, 0);
            layer.set_exclusive_zone(if o.room { size.1 as i32 } else { 0 });
        }
        layer.commit();
        // (the same one for as long as it's open: a key held down on it stays held)
        let vk = match old.as_mut().filter(|o| o.map.text == map.text) {
            Some(o) => { o.kept_vk = true; o.vk.clone() }
            None => {
                let vk = mgr.create_virtual_keyboard(&seat, &self.qh, ());
                use std::os::fd::AsFd;
                let Ok(f) = keymap_file(&map.text) else { vk.destroy(); return };
                // (1: xkb's text format)
                vk.keymap(1, f.as_fd(), map.text.len() as u32 + 1);
                vk
            }
        };
        // (the room at the edge is the new one's now)
        if let Some(o) = old.as_mut().filter(|o| !o.o.float) { o.layer.set_exclusive_zone(-1); o.layer.commit(); }
        let own = old.as_ref().and_then(|o| o.group).filter(|g| *g < map.names().len());
        let g = own.unwrap_or_else(|| map.group_of(&self.niri.layout(), self.niri.layout_idx, self.niri.layouts.len()));
        let caps = osk::caps(&o, (screen.0 as f32, screen.1 as f32), map.iso(g), map.altgr(g), self.niri.layouts.len().max(map.names().len()) > 1);
        let shadow = self.make_shadow(&layer);
        let mut show = draw::Tween::at(if old.is_some() { 1.0 } else { 0.0 });
        let sp = draw::anim_speed();
        if old.is_none() { show.go(1.0, if sp > 0.0 { 0.22 / sp } else { 0.0 }, draw::OUT_CUBIC); }
        let resize = old.as_ref().and_then(|o| o.resize);
        let (mods, last, down) = old.as_mut().map(|o| (o.mods, o.last, std::mem::take(&mut o.down))).unwrap_or_default();
        self.osk = Some(Osk { shadow, blur: BarBlur::new(self.blur.as_ref(), &layer, &self.qh), layer, out, pool: None, size, scale, configured: false, show, closing: false, vk, k: osk::scale(&o, (screen.0 as f32, screen.1 as f32)), map, o, caps,
            mods, last, hover: None, down, at, screen, before: old.map(Box::new), kept_vk: false, group: own, grab: None, held_by: None, resize, pull: None, glide: None, landing: false });
        if sound { sounds::play("open"); }
        self.redraw_bars();
    }

    pub fn close_osk(&mut self) {
        self.osk_let_go();
        let Some(w) = self.osk.as_mut().filter(|w| !w.closing) else { return };
        w.closing = true;
        w.down.clear();
        let sp = draw::anim_speed();
        w.show.go(0.0, if sp > 0.0 { 0.16 / sp } else { 0.0 }, draw::OUT_CUBIC);
        if let Ok(r) = Region::new(&self.compositor) { w.layer.wl_surface().set_input_region(Some(r.wl_region())); }
        w.layer.set_exclusive_zone(if w.o.float { -1 } else { 0 });
        sounds::play("close");
        self.draw_osk();
        self.redraw_bars();
        // (a screen that shows no frames, switched off: gone anyway)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(900)), |_, _, app: &mut App| { if app.osk.as_ref().is_some_and(|w| w.closing) { app.osk = None; } TimeoutAction::Drop });
    }

    /// which of the layout's languages is in use
    fn osk_group(&self) -> usize { self.osk.as_ref().map_or(0, |w| w.group.unwrap_or_else(|| w.map.group_of(&self.niri.layout(), self.niri.layout_idx, self.niri.layouts.len()))) }
    /// the desktop's language changed
    pub fn osk_language(&mut self) { if let Some(w) = &mut self.osk { w.group = None; } self.osk_changed(); }

    /// everything it holds down let go, in the app too: a key left down there would go on repeating
    fn osk_let_go(&mut self) {
        let g = self.osk_group();
        let Some(w) = &mut self.osk else { return };
        for (_, i) in std::mem::take(&mut w.down) { if let Some(K::Key(c)) = w.caps.get(i).map(|c| c.k) { w.vk.key(ms(), c, 0); } }
        w.mods = Mods::default();
        w.vk.modifiers(0, 0, 0, w.map.group(g));
    }

    /// its settings, the keyboard layout or the language changed: made again, or its keys' names
    pub fn osk_changed(&mut self) {
        // (being pulled: its size is what the pull says till it's let go)
        let Some(w) = self.osk.as_ref().filter(|w| !w.closing && w.pull.is_none()) else { return };
        let g = self.osk_group();
        // (let go of the edge, or back to it: it goes there, it isn't just there all at once)
        let set = Opts::load();
        let same = w.configured && Opts { float: w.o.float, ..set } == w.o && draw::anim_speed() > 0.0;
        if same && w.o.float && !set.float {
            if !w.landing { let to = self.osk_docked(); self.osk_glide(to, true); }
            return;
        }
        if same && w.landing && set.float { let to = self.osk_set_at(); self.osk_glide(to, false); return; }
        if same && !w.o.float && set.float {
            let from = self.osk_docked();
            let out = w.out.clone();
            self.osk_let_go();
            let old = self.osk.take();
            self.osk_make(Some(out), false, old);
            if let Some(w) = &mut self.osk {
                let to = std::mem::replace(&mut w.at, from);
                w.layer.set_margin(from.1, 0, 0, from.0);
                w.layer.commit();
                self.osk_glide(to, false);
            }
            return;
        }
        let Some(w) = &self.osk else { return };
        if Opts::load() != w.o || osk::size(&w.o, w.wide()) != w.size || self.osk_map.as_ref().is_some_and(|m| *m != w.map.text) || !self.bars.iter().any(|b| b.output == w.out && (b.wall.size.0 as i32, b.wall.size.1 as i32) == w.screen) {
            let out = w.out.clone();
            let out = self.bars.iter().any(|b| b.output == out).then_some(out);
            self.osk_let_go();
            let mut old = self.osk.take();
            if let Some(o) = &mut old { (o.before, o.grab, o.held_by) = (None, None, None); }
            self.osk_make(out, false, old);
            return;
        }
        let langs = self.niri.layouts.len() > 1 || self.osk.as_ref().is_some_and(|w| w.map.names().len() > 1);
        let Some(w) = &mut self.osk else { return };
        let caps = osk::caps(&w.o, w.wide(), w.map.iso(g), w.map.altgr(g), langs);
        if w.down.is_empty() { w.caps = caps; }
        w.hover = None;
        self.draw_osk();
    }

    /// where it's set to float, on its screen
    fn osk_set_at(&self) -> (i32, i32) {
        let Some(w) = &self.osk else { return (0, 0) };
        let v = settings::current();
        let at = &v["osk"]["at"];
        let part = |i: usize, or: f64, room: i32| (at[i].as_f64().unwrap_or(or).clamp(0.0, 1.0) * room.max(0) as f64) as i32;
        (part(0, 0.5, w.screen.0 - w.size.0 as i32), part(1, 0.9, w.screen.1 - w.size.1 as i32))
    }
    /// where it is at the bottom of the screen: over what keeps room there. The desktop places it
    /// and never says where, so it's worked out as they do it: the wlroots kind and Hyprland give an
    /// overlay that keeps room itself the edge, under the bar's and the dock's
    fn osk_docked(&self) -> (i32, i32) {
        let Some(w) = &self.osk else { return (0, 0) };
        let first = w.o.room && (sway::here() || mango::here() || hypr::here());
        let kept = if first { 0 } else { self.bars.iter().find(|b| b.output == w.out).map_or(0, |b| {
            let bar = match b.kept { Some(("bottom", z)) => z + self.island.as_ref().map_or(0, |s| s.margin as i32), _ => 0 };
            let dock = b.dock.as_ref().filter(|d| self.dock_spec.exclusive && d.anchor == Anchor::BOTTOM).map_or(0, |d| d.size.1 as i32);
            let minis: i32 = b.mini_zones.iter().filter(|z| z.0 == "bottom").map(|z| z.1).sum();
            let frame = if self.frame_parts.iter().any(|f| f.screen == b.name && matches!((f.pos, f.side), (0, 2) | (1, 3) | (2 | 3, 1))) { settings::current()["bar"]["frameWidth"].as_f64().unwrap_or(8.0).clamp(2.0, 40.0) as i32 } else { 0 };
            bar + dock + minis + frame
        }) };
        ((w.screen.0 - w.size.0 as i32) / 2, w.screen.1 - w.size.1 as i32 - 8 - kept)
    }
    /// where it's shown now
    fn osk_at(&self) -> (i32, i32) { match &self.osk { Some(w) if w.o.float => w.at, _ => self.osk_docked() } }
    /// off to that place, from where it is
    fn osk_glide(&mut self, to: (i32, i32), landing: bool) {
        let sp = draw::anim_speed();
        let Some(w) = &mut self.osk else { return };
        let mut t = draw::Tween::at(0.0);
        t.go(1.0, if sp > 0.0 { GLIDE / sp } else { 0.0 }, [0.3, 0.0, 0.1, 1.0]);
        (w.grab, w.held_by) = (None, None);
        w.glide = Some((w.at, to, t));
        w.landing = landing;
        self.osk_frame();
    }
    /// its screen is ready for another picture: only moved while it's on its way, else drawn
    pub fn osk_frame(&mut self) {
        let Some(w) = self.osk.as_mut().filter(|w| w.configured && !w.closing && w.before.is_none()) else { self.draw_osk(); return };
        let Some((from, to, t)) = &w.glide else { self.draw_osk(); return };
        let (k, on) = (t.now(), t.moving());
        let part = |a: i32, b: i32| (a as f32 + (b - a) as f32 * k).round() as i32;
        w.at = if on { (part(from.0, to.0), part(from.1, to.1)) } else { *to };
        w.layer.set_margin(w.at.1, 0, 0, w.at.0);
        if on {
            let s = w.layer.wl_surface().clone();
            s.frame(&self.qh, FrameCallbackData(s.clone()));
            w.layer.commit();
            return;
        }
        w.glide = None;
        w.layer.commit();
        if !std::mem::take(&mut w.landing) { self.draw_osk(); return; }
        // (there: the one that's really at the edge in its place, and windows make room)
        let out = w.out.clone();
        self.osk_let_go();
        let old = self.osk.take();
        self.osk_make(Some(out), false, old);
    }

    pub fn osk_size(&mut self, layer: &LayerSurface) -> bool {
        let Some(w) = self.osk.as_mut().filter(|w| &w.layer == layer) else { return false };
        w.configured = true;
        self.draw_osk();
        true
    }

    pub fn draw_osk(&mut self) {
        let _prof = prof::Span::new("draw_osk");
        let Some(s) = self.osk.as_ref().filter(|w| w.configured).map(|w| w.layer.wl_surface().clone()) else { return };
        if self.hold(&s) { return; }
        let g = self.osk_group();
        let lang = self.osk.as_ref().and_then(|w| w.map.names().into_iter().nth(g)).filter(|n| !n.is_empty()).unwrap_or_else(|| self.niri.layout());
        let place = self.osk.as_ref().map(|w| if w.o.float { w.at } else { ((w.screen.0 - w.size.0 as i32) / 2, -8) });
        let _glass = match &self.osk { Some(w) => self.glass_for_h(Some(w.layer.wl_surface()), &w.out, place, w.size.0 as f32, w.size.1), None => finish::GlassCtx };
        let blur_on = self.bar_blur;
        let Some(wd) = &mut self.osk else { return };
        let k = wd.show.now();
        if wd.closing && !wd.show.moving() { self.osk = None; return; }
        let sc = wd.scale;
        let (w, h) = (wd.size.0 as i32 * sc, wd.size.1 as i32 * sc);
        let need = (w * h * 4) as usize;
        // (growing under the pointer: room for some more, not new memory for every pixel)
        if wd.pool.as_ref().is_none_or(|p| p.len() < need) { wd.pool = SlotPool::new(if wd.pull.is_some() { need * 3 } else { need * 2 }, &self.shm).ok(); }
        let Some(pool) = &mut wd.pool else { return };
        let Ok((buffer, canvas)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        let down: Vec<usize> = wd.down.iter().map(|d| d.1).collect();
        osk::paint(&mut self.painter, canvas, w as u32, h as u32, sc as f32, &osk::View { caps: &wd.caps, o: wd.o, k: wd.k, map: &wd.map, group: g, mods: wd.mods, hover: wd.hover, down: &down, lang: &lang, sizing: wd.resize });
        if k < 0.999 { let a = (k.clamp(0.0, 1.0) * 256.0) as u32; for b in canvas.iter_mut() { *b = (*b as u32 * a >> 8) as u8; } }
        s.set_buffer_scale(sc);
        s.damage_buffer(0, 0, w, h);
        if wd.show.moving() || wd.glide.is_some() { s.frame(&self.qh, FrameCallbackData(s.clone())); }
        wd.blur.update(&self.compositor, blur_on && !wd.closing, canvas, w, sc);
        if let Some(sh) = &mut wd.shadow {
            let (lw, lh) = (wd.size.0 as f32, wd.size.1 as f32);
            let (b, r) = crate::finish::cast_box(wd.layer.wl_surface(), (0.0, 0.0, lw, lh), draw::corner_now(22.0, lw, lh));
            shadow::frame(sh, b, r, k, shadow::look_in(&self.painter.colors));
        }
        // (pulled: its size and place go with the picture that has them)
        if wd.pull.is_some() {
            wd.layer.set_size(wd.size.0, wd.size.1);
            if wd.o.float { wd.layer.set_margin(wd.at.1, 0, 0, wd.at.0); }
        }
        if buffer.attach_to(&s).is_ok() { wd.layer.commit(); wd.before = None; }
    }

    /// pressed at a point of it, by the mouse or a finger
    fn osk_down(&mut self, by: By, x: f64, y: f64) {
        let g = self.osk_group();
        let shown = self.osk_at();
        let Some(w) = self.osk.as_mut().filter(|w| !w.closing) else { return };
        // (being resized: its edges, or all of it to move it; no key types)
        if w.resize.is_some() && w.button_at(x, y).is_none() {
            let edges = osk::edges(&w.o, w.wide(), x as f32, y as f32);
            if w.pull.is_none() && w.glide.is_none() && (edges != 0 || w.o.float) {
                w.pull = Some(Pull { by, edges, far: (0.0, 0.0), size: w.size, at: w.at, last: (shown.0 as f64 + x, shown.1 as f64 + y) });
                w.resize = Some(edges);
                self.draw_osk();
            }
            return;
        }
        let Some(i) = osk::at(&w.caps, x as f32, y as f32) else { return };
        let k = w.caps[i].k;
        let twice = w.last.is_some_and(|(l, t)| l == k && t.elapsed() < Duration::from_millis(400));
        w.last = Some((k, Instant::now()));
        w.down.push((by, i));
        match k {
            K::Key(c) => {
                let (held, locked) = w.map.mask(g, &w.mods);
                w.vk.modifiers(held, 0, locked, w.map.group(g));
                w.vk.key(ms(), c, 1);
            }
            K::Caps => { w.mods.caps = !w.mods.caps; self.osk_say_mods(); }
            K::Shift | K::Ctrl | K::Alt | K::AltGr => { if let Some(h) = w.mods.of(k) { *h = h.press(twice); } self.osk_say_mods(); }
            K::Grip => if w.glide.is_none() { w.grab = Some((x, y)); w.held_by = Some(by); },
            // (these when let go, on them still)
            K::Launcher | K::Layout | K::Emoji | K::Fkeys | K::Float | K::Hide | K::Size => {}
        }
        self.draw_osk();
    }
    fn osk_say_mods(&mut self) {
        let g = self.osk_group();
        if let Some(w) = &self.osk { let (held, locked) = w.map.mask(g, &w.mods); w.vk.modifiers(held, 0, locked, w.map.group(g)); }
    }

    /// let go (`at`: where, None: the press was called off)
    fn osk_up(&mut self, by: By, at: Option<(f64, f64)>) {
        let g = self.osk_group();
        if self.osk_pulled_by(by) { self.osk_pulled(); return; }
        let Some(w) = &mut self.osk else { return };
        let Some(n) = w.down.iter().position(|d| d.0 == by) else { return };
        let (_, i) = w.down.remove(n);
        let Some(k) = w.caps.get(i).map(|c| c.k) else { return };
        let still = at.is_some_and(|(x, y)| osk::at(&w.caps, x as f32, y as f32) == Some(i));
        let out = w.out.clone();
        match k {
            K::Key(c) => {
                w.vk.key(ms(), c, 0);
                if w.mods.spent() { let (held, locked) = w.map.mask(g, &w.mods); w.vk.modifiers(held, 0, locked, w.map.group(g)); }
            }
            K::Grip => {
                w.held_by = None;
                if w.grab.take().is_some() { let at = w.at_kept(); settings::write("osk.at", at); }
            }
            K::Size if still => { w.resize = if w.resize.is_some() { None } else { Some(0) }; }
            K::Launcher if still => self.toggle_launcher(&out, launcher::Kind::Apps),
            K::Emoji if still => self.toggle_launcher(&out, launcher::Kind::Emoji),
            K::Layout if still => {
                let n = w.map.names().len();
                if n > 1 { w.group = Some((g + 1) % n); }
                self.next_layout();
                self.osk_changed();
            }
            K::Hide if still => { self.close_osk(); return; }
            K::Fkeys if still => { let to = !w.o.fkeys; settings::write("osk.fkeys", to.into()); self.osk_changed(); return; }
            K::Float if still => { let to = !w.o.float; settings::write("osk.float", to.into()); self.osk_changed(); return; }
            _ => {}
        }
        self.draw_osk();
    }

    fn osk_pulled_by(&self, by: By) -> bool { self.osk.as_ref().is_some_and(|w| w.pull.as_ref().is_some_and(|p| p.by == by)) }
    /// an edge or a corner pulled this much further: it's that size now, the far side where it was
    /// (at the bottom of the screen it stays in the middle: both sides go). Floating and held off
    /// its edges, it moves
    fn osk_pull(&mut self, dx: f64, dy: f64) {
        let g = self.osk_group();
        let langs = self.niri.layouts.len() > 1 || self.osk.as_ref().is_some_and(|w| w.map.names().len() > 1);
        let Some(w) = &mut self.osk else { return };
        let wide = w.wide();
        let Some(p) = &mut w.pull else { return };
        p.far = (p.far.0 + dx, p.far.1 + dy);
        let (e, x, y, was, at) = (p.edges, p.far.0 as f32, p.far.1 as f32, (p.size.0 as i32, p.size.1 as i32), p.at);
        let (sw, sh) = w.screen;
        let inside = |v: i32, room: i32| v.clamp(0, room.max(0));
        if e == 0 {
            w.at = (inside(at.0 + x.round() as i32, sw - was.0), inside(at.1 + y.round() as i32, sh - was.1));
        } else {
            let (right, foot) = (at.0 + was.0, at.1 + was.1);
            let twice = if w.o.float { 1.0 } else { 2.0 };
            let mut want = (was.0 as f32 + twice * (if e & 2 != 0 { x } else if e & 1 != 0 { -x } else { 0.0 }), was.1 as f32 + if e & 8 != 0 { y } else if e & 4 != 0 { -y } else { 0.0 });
            // (never off its screen)
            if w.o.float {
                want.0 = want.0.min((if e & 1 != 0 { right } else { sw - at.0 }) as f32);
                want.1 = want.1.min((if e & 4 != 0 { foot } else { sh - at.1 }) as f32);
            }
            w.o = osk::fitted(&w.o, wide, (want.0.max(1.0), want.1.max(1.0)));
            w.size = osk::size(&w.o, wide);
            w.k = osk::scale(&w.o, wide);
            w.caps = osk::caps(&w.o, wide, w.map.iso(g), w.map.altgr(g), langs);
            let (nw, nh) = (w.size.0 as i32, w.size.1 as i32);
            w.at = (inside(if e & 1 != 0 { right - nw } else { at.0 }, sw - nw), inside(if e & 4 != 0 { foot - nh } else { at.1 }, sh - nh));
        }
        self.draw_osk();
    }
    /// let go of it: kept
    fn osk_pulled(&mut self) {
        let Some(w) = &mut self.osk else { return };
        let Some(p) = w.pull.take() else { return };
        w.layer.set_size(w.size.0, w.size.1);
        if w.o.float { w.layer.set_margin(w.at.1, 0, 0, w.at.0); } else { w.layer.set_exclusive_zone(if w.o.room { w.size.1 as i32 } else { 0 }); }
        w.layer.commit();
        let round = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
        let mut list = Vec::new();
        if p.edges != 0 { list.push(("osk.size", serde_json::json!(round(w.o.size)))); list.push(("osk.tall", serde_json::json!(round(w.o.tall)))); }
        if w.o.float { list.push(("osk.at", w.at_kept())); }
        if !list.is_empty() { settings::write_all(&list); }
        self.draw_osk();
    }

    /// floating and held: this much further
    pub fn osk_move_by(&mut self, dx: f64, dy: f64) {
        if self.osk.as_ref().is_some_and(|w| w.pull.is_some()) { self.osk_pull(dx, dy); return; }
        let Some(w) = &mut self.osk else { return };
        let to = ((w.at.0 as f64 + dx).round() as i32, (w.at.1 as f64 + dy).round() as i32);
        let to = (to.0.clamp(0, (w.screen.0 - w.size.0 as i32).max(0)), to.1.clamp(0, (w.screen.1 - w.size.1 as i32).max(0)));
        if to == w.at { return; }
        w.at = to;
        w.layer.set_margin(to.1, 0, 0, to.0);
        w.layer.commit();
    }
    /// held by the mouse: its own movements are followed (where it is on the keyboard moves with the keyboard)
    pub fn osk_carried(&self) -> bool { self.osk.as_ref().is_some_and(|w| w.held_by == Some(By::Mouse)) || self.osk_pulled_by(By::Mouse) }
    /// the edges the mouse is on (or holds) while it's resized; None: it isn't
    pub fn osk_edge(&self) -> Option<(u8, bool, bool)> { self.osk.as_ref().and_then(|w| Some((w.resize?, w.o.float && w.hover.is_none(), w.pull.is_some()))) }

    pub fn osk_pointer(&mut self, e: &PointerEvent) {
        let (x, y) = e.position;
        match e.kind {
            P::Press { button: 0x110, .. } => self.osk_down(By::Mouse, x, y),
            P::Release { button: 0x110, .. } => self.osk_up(By::Mouse, Some((x, y))),
            P::Leave { .. } => { if let Some(w) = &mut self.osk {
                let edge = w.pull.is_none() && w.resize.is_some_and(|e| e != 0);
                if edge { w.resize = Some(0); }
                if w.hover.take().is_some() || edge { self.draw_osk(); }
            } }
            P::Enter { .. } | P::Motion { .. } => if let Some(w) = &mut self.osk {
                if w.pull.is_some() { return; }
                if w.resize.is_some() {
                    let b = w.button_at(x, y);
                    let e = if b.is_some() { 0 } else { osk::edges(&w.o, w.wide(), x as f32, y as f32) };
                    if (w.hover, w.resize) != (b, Some(e)) { (w.hover, w.resize) = (b, Some(e)); self.draw_osk(); }
                    return;
                }
                let h = osk::at(&w.caps, x as f32, y as f32);
                if w.hover != h { w.hover = h; self.draw_osk(); }
            },
            _ => {}
        }
    }

    /// the desktop's next keyboard language
    pub fn next_layout(&mut self) {
        if mango::here() { mango::next_layout(); }
        else if drift::here() { drift::next_layout(); }
        else if umbriel::here() { umbriel::next_layout(); }
        else if sway::here() { sway::next_layout(); }
        else if hypr::here() { crate::reap::bg(std::process::Command::new("hyprctl").args(["switchxkblayout", "all", "next"]).stdout(std::process::Stdio::null()).spawn()); }
        else { crate::reap::bg(std::process::Command::new("niri").args(["msg", "action", "switch-layout", "next"]).spawn()); }
    }

    /// a finger's movement as the pointer's, for everything but the keyboard
    fn finger(&mut self, s: &wl_surface::WlSurface, at: (f64, f64), kinds: Vec<P>) {
        let e: Vec<PointerEvent> = kinds.into_iter().map(|kind| PointerEvent { surface: s.clone(), position: at, kind }).collect();
        self.pointer_frame_all(&e);
    }
}

impl TouchHandler for App {
    fn down(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, serial: u32, time: u32, s: wl_surface::WlSurface, id: i32, at: (f64, f64)) {
        if self.osk_is(&s) { self.osk_down(By::Finger(id), at.0, at.1); return; }
        // (one finger at a time is the pointer)
        if self.finger.is_some() { return; }
        self.finger = Some((id, s.clone(), at));
        self.finger(&s, at, vec![P::Enter { serial }, P::Motion { time }, P::Press { time, button: 0x110, serial }]);
    }
    fn up(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, serial: u32, time: u32, id: i32) {
        if self.osk_pulled_by(By::Finger(id)) { self.osk_pulled(); return; }
        // (where it was last: a finger lifted says no place)
        let last = self.osk.as_ref().and_then(|w| w.down.iter().find(|d| d.0 == By::Finger(id))).map(|d| d.1);
        if let Some(i) = last {
            let gone = self.touch_off.remove(&id);
            let at = self.osk.as_ref().and_then(|w| w.caps.get(i)).map(|c| ((c.x + c.w / 2.0) as f64, (c.y + c.h / 2.0) as f64)).filter(|_| !gone);
            self.osk_up(By::Finger(id), at);
            return;
        }
        if self.finger.as_ref().is_none_or(|f| f.0 != id) { return; }
        if let Some((_, s, at)) = self.finger.take() { self.finger(&s, at, vec![P::Release { time, button: 0x110, serial }, P::Leave { serial }]); }
    }
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, time: u32, id: i32, at: (f64, f64)) {
        // (an edge of the keyboard pulled by it: where it is on the screen, as the keyboard moves under it)
        if self.osk_pulled_by(By::Finger(id)) {
            let on = self.osk_at();
            let now = (on.0 as f64 + at.0, on.1 as f64 + at.1);
            let was = self.osk.as_mut().and_then(|w| w.pull.as_mut()).map_or(now, |p| std::mem::replace(&mut p.last, now));
            self.osk_pull(now.0 - was.0, now.1 - was.1);
            return;
        }
        if let Some(w) = &mut self.osk {
            if let Some((_, i)) = w.down.iter().find(|d| d.0 == By::Finger(id)).copied() {
                if w.held_by == Some(By::Finger(id)) { if let Some((gx, gy)) = w.grab { self.osk_move_by(at.0 - gx, at.1 - gy); } return; }
                // (slid off the key: a button of it isn't pressed then)
                if osk::at(&w.caps, at.0 as f32, at.1 as f32) != Some(i) { self.touch_off.insert(id); } else { self.touch_off.remove(&id); }
                return;
            }
        }
        let Some(f) = self.finger.as_mut().filter(|f| f.0 == id) else { return };
        f.2 = at;
        let s = f.1.clone();
        self.finger(&s, at, vec![P::Motion { time }]);
    }
    fn shape(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64, _: f64) {}
    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64) {}
    /// (the desktop took the touch for a gesture of its own: nothing is clicked)
    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch) {
        if self.osk.as_ref().is_some_and(|w| w.pull.as_ref().is_some_and(|p| p.by != By::Mouse)) { self.osk_pulled(); }
        let ids: Vec<By> = self.osk.as_ref().map(|w| w.down.iter().map(|d| d.0).filter(|b| *b != By::Mouse).collect()).unwrap_or_default();
        for b in ids { self.osk_up(b, None); }
        self.touch_off.clear();
        if let Some((_, s, _)) = self.finger.take() { self.finger(&s, (-10_000.0, -10_000.0), vec![P::Release { time: 0, button: 0x110, serial: 0 }, P::Leave { serial: 0 }]); }
    }
}

#[cfg(test)]
mod tests {
    /// Ctrl+V does something else in a terminal
    #[test]
    fn terminals_are_known() {
        for t in ["kitty", "foot", "org.wezfurlong.wezterm", "com.mitchellh.ghostty", "org.gnome.Terminal", "Alacritty", "st", "org.kde.konsole"] { assert!(super::terminal(t), "{t}"); }
        for t in ["firefox", "vesktop", "steam", "org.gnome.TextEditor", "code", "zenity", ""] { assert!(!super::terminal(t), "{t}"); }
    }
}
