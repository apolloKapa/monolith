//! The Slab lock screen's other half, in the shell: it starts the process that draws it on the graphics
//! card (slab.rs), hands it what stands over the slab (you, the buttons, your widgets), and puts the
//! pictures it gives back on the screen. The lock itself, the typing and the password stay in
//! locking.rs: should that process stop, be slow to start or never answer, the lock screen is drawn by
//! the shell like any other design, and it was locked all along.

use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};

use calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::{
    compositor::FrameCallbackData,
    dmabuf::{DmabufFeedback, DmabufHandler, DmabufState},
    reexports::client::{protocol::{wl_buffer::WlBuffer, wl_output::WlOutput, wl_surface::WlSurface}, Connection, QueueHandle},
    shell::{wlr_layer::{Anchor, KeyboardInteractivity, Layer as WLayer, LayerSurface}, WaylandSurface},
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{zwp_linux_buffer_params_v1::{Flags, ZwpLinuxBufferParamsV1}, zwp_linux_dmabuf_feedback_v1::ZwpLinuxDmabufFeedbackV1};

use crate::lockdesign::{self, Design};
use crate::slab::{self, Look, Now, Said, Shared, Tell};
use crate::{draw, prof, App};

/// how long its first picture may take before the shell draws the lock screen itself
const FIRST: Duration = Duration::from_millis(2000);
/// and any after that
const NEXT: Duration = Duration::from_secs(4);

pub struct Scr {
    target: WlSurface, pub scale: i32, pub size: (u32, u32), look: Look,
    /// what stands over the slab, and what's carved into it: the other side sees the same memory
    pub over: Shared, pub face: Shared, files: Option<[OwnedFd; 3]>,
    pub face_key: String, face_rest: String, face_new: bool, pub rects: Vec<[i32; 4]>,
    /// what of the lock screen's pieces is yet to be put there (locking.rs: slab_lay)
    pub stale: Vec<(i32, i32, i32, i32)>,
    pub now: Now, told: Now,
    bufs: [Option<WlBuffer>; 3], late: Option<usize>,
    added: Instant, asked: Option<Instant>, framed: bool, want: bool, wait: Option<u32>, wake: Option<calloop::RegistrationToken>,
    pub shown: bool, done: bool,
    /// it had nowhere to draw: asked again as soon as the screen gives one back
    starved: bool,
    /// pictures so far (said with MONOLITH_BAR_PROFILE)
    count: u32, hungry: u32,
}
impl Scr {
    /// its face drawn again when `key` changed; `rest` didn't: all of it but what's typed is still right (said to `f`)
    pub fn carve(&mut self, key: String, rest: String, f: impl FnOnce(&mut [u8], bool)) {
        if self.face_key == key { return; }
        f(self.face.data_mut(), !self.face_key.is_empty() && self.face_rest == rest);
        (self.face_key, self.face_rest, self.face_new) = (key, rest, true);
    }
}
pub struct Host {
    child: Option<std::process::Child>, sock: OwnedFd, token: Option<calloop::RegistrationToken>,
    /// what the compositor takes: the layouts, and the card it draws on (None: it hasn't said yet)
    takes: Option<(Vec<u64>, u64)>, feedback: Option<ZwpLinuxDmabufFeedbackV1>,
    pub scr: HashMap<usize, Scr>, next: usize, making: Vec<(ZwpLinuxBufferParamsV1, usize, usize)>,
}
impl Drop for Host {
    fn drop(&mut self) {
        if let Some(f) = self.feedback.take() { f.destroy(); }
        for s in self.scr.values_mut() { for b in s.bufs.iter_mut().filter_map(Option::take) { b.destroy(); } }
        for (p, ..) in self.making.drain(..) { p.destroy(); }
        // (it ends by itself once the line is cut; not waited for here)
        if let Some(mut c) = self.child.take() { let _ = c.kill(); std::thread::spawn(move || { let _ = c.wait(); }); }
    }
}
/// the slab opening on your desktop (unlocked), or played over it with nothing locked (Settings → Preview)
pub struct Out { surfs: Vec<(LayerSurface, usize, bool, (u32, u32), i32)>, preview: Option<Vec<(usize, Vec<u8>)>>, pub unlocked: bool }

/// how it should look now: the colours, its parts, its size and place on this screen
fn look_of(p: &draw::Painter, at: (f32, f32, f32), come_in: bool) -> Look {
    let kind = if lockdesign::picked() == Some(Design::Dunes) { slab::Kind::Dunes } else { slab::Kind::Slab };
    let m = draw::motion();
    let v = crate::settings::get("lock");
    let on = |k: &str| v["part"][k].as_bool() != Some(false);
    let a = p.colors.accent.to_color_u8();
    let calm = !m.on || m.reduced;
    Look { kind, stars: on("stars"), logo: on("logo"), mono: lockdesign::slab_in_sand(), c: slab::colours(on("sunset"), (a.blue(), a.green(), a.red())), tiles: on(if kind == slab::Kind::Dunes { "grains" } else { "tiles" }) && come_in && !calm, dust: on(if kind == slab::Kind::Dunes { "wind" } else { "dust" }), calm, size: at.0, x: at.1, y: at.2,
        slow: (v["animLength"].as_f64().unwrap_or(1.0).clamp(0.3, 3.0) as f32 / m.speed.max(0.2)).clamp(0.25, 4.0) }
}

impl App {
    /// the Slab is picked and there's a way to draw it on the graphics card
    fn slab_wanted(&self) -> bool {
        lockdesign::picked().is_some_and(lockdesign::on_card) && self.dmabuf.version().is_some() && std::env::var("MONOLITH_SLAB_GPU").map_or(true, |v| v != "0")
    }
    /// what it did the last time it was locked doesn't count; an opening still playing makes way
    pub(crate) fn slab_afresh(&mut self) {
        (self.slab_gave_up, self.slab_again) = (false, 0);
        if self.slab_out.take().is_some() { self.slab_drop(); }
    }
    /// the overlay isn't up in time: unlocked without waiting for it
    pub(crate) fn slab_hurry(&mut self) {
        let Some(o) = &mut self.slab_out else { return };
        if !o.unlocked { o.unlocked = true; self.slab_open(); }
    }
    /// the process started, and the compositor asked what it takes. While the desktop is being pictured:
    /// by the time the screen is locked it's nearly there
    pub(crate) fn slab_begin(&mut self) {
        if self.slab.is_some() || self.slab_gave_up || self.slab_bad > 1 || !self.slab_wanted() { return; }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut s = [0 as RawFd; 2];
        if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0, s.as_mut_ptr()) } != 0 { return; }
        let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(s[0]), OwnedFd::from_raw_fd(s[1])) };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg0("monolith-slab").arg("slab").stdin(std::process::Stdio::from(theirs)).stdout(std::process::Stdio::null());
        let child = match cmd.spawn() { Ok(c) => c, Err(e) => { eprintln!("slab: couldn't be started ({e})"); return; } };
        let Ok(line) = ours.try_clone() else { return };
        let token = self.handle.insert_source(calloop::generic::Generic::new(line, calloop::Interest::READ, calloop::Mode::Level), |_, _, app: &mut App| { Ok(app.slab_hear()) }).ok();
        let v = self.dmabuf.version().unwrap_or(0);
        let feedback = if v >= 4 { self.dmabuf.get_default_feedback(&self.qh).ok() } else { None };
        let takes = if v >= 4 { None } else { Some((self.dmabuf.modifiers().iter().filter(|f| f.format == slab::AR24).map(|f| f.modifier).collect(), 0)) };
        self.slab = Some(Host { child: Some(child), sock: ours, token, takes, feedback, scr: HashMap::new(), next: 0, making: Vec::new() });
    }
    /// the process let go of
    pub(crate) fn slab_drop(&mut self) {
        let Some(mut h) = self.slab.take() else { return };
        if let Some(t) = h.token.take() { self.handle.remove(t); }
        for s in h.scr.values_mut() { if let Some(t) = s.wake.take() { self.handle.remove(t); } }
    }
    /// it can't go on: the lock screen is drawn by the shell from here
    fn slab_lost(&mut self, why: &str) {
        eprintln!("slab: {why}: the lock screen is drawn without the graphics card");
        // (it slept and its card forgot its pictures: another one, from what's shown next)
        let again = why.starts_with("again") && self.slab_again < 3;
        self.slab_drop();
        self.slab_gave_up = !again;
        if again { self.slab_again += 1; } else { self.slab_bad += 1; }
        if let Some(l) = &mut self.lock { l.slab_lost(); }
        // (on its way out: it was the right password, and there's nothing to play any more)
        if let Some(o) = self.slab_out.take() { if !o.unlocked { self.lock_end(); } return; }
        if self.lock.is_none() { return; }
        if again { self.slab_begin(); }
        self.redraw_lock();
    }
    /// a screen for it: `desk` is what it shows now (B, G, R, A), which the slab comes out of
    fn slab_add(&mut self, target: WlSurface, size: (u32, u32), scale: i32, look: Look, desk: &[u8]) -> Option<usize> {
        let h = self.slab.as_mut()?;
        let bytes = size.0 as usize * size.1 as usize * 4;
        if desk.len() != bytes || bytes == 0 { return None; }
        let made = (|| -> std::io::Result<_> { let (o, a) = Shared::new(bytes)?; let (f, b) = Shared::new((slab::FACE.0 * slab::FACE.1 * 4) as usize)?; let (mut d, c) = Shared::new(bytes)?; d.data_mut().copy_from_slice(desk); Ok((o, f, [a, b, c])) })();
        let (over, face, files) = match made { Ok(m) => m, Err(e) => { self.slab_lost(&format!("no memory for it ({e})")); return None; } };
        h.next += 1;
        let i = h.next;
        h.scr.insert(i, Scr { target, scale, size, look, over, face, files: Some(files), face_key: String::new(), face_rest: String::new(), face_new: false, rects: Vec::new(), stale: Vec::new(), now: Now::default(), told: Now::default(), bufs: [None, None, None], late: None,
            added: Instant::now(), asked: None, framed: false, want: false, wait: Some(0), wake: None, shown: false, done: false, starved: false, count: 0, hungry: 0 });
        // (never kept waiting by something decorative)
        let _ = self.handle.insert_source(Timer::from_duration(FIRST), move |_, _, app: &mut App| {
            if app.slab.as_ref().and_then(|h| h.scr.get(&i)).is_some_and(|s| !s.shown && s.added.elapsed() >= FIRST - Duration::from_millis(20)) { app.slab_lost("slow to start"); }
            TimeoutAction::Drop
        });
        Some(i)
    }
    /// a screen that isn't there any more
    pub(crate) fn slab_forget(&mut self, i: usize) {
        let Some(h) = &mut self.slab else { return };
        if let Some(mut s) = h.scr.remove(&i) { if let Some(t) = s.wake.take() { self.handle.remove(t); } for b in s.bufs.iter_mut().filter_map(Option::take) { b.destroy(); } let _ = slab::send(h.sock.as_raw_fd(), &Tell::Gone { i }, &[]); }
        h.making.retain(|m| m.1 != i);
    }
    /// new colours
    pub(crate) fn slab_recolour(&mut self) {
        let Some(h) = &mut self.slab else { return };
        for (i, s) in h.scr.iter_mut() {
            s.look = look_of(&self.painter, (s.look.size, s.look.x, s.look.y), s.look.tiles);
            s.face_key.clear();
            if s.files.is_none() { let _ = slab::send(h.sock.as_raw_fd(), &Tell::Look { i: *i, look: s.look.clone() }, &[]); }
            s.told.typed = u32::MAX;
        }
    }
    /// the next picture asked for, if it's time for one
    fn slab_go(&mut self, i: usize) {
        let Some(s) = self.slab.as_mut().filter(|h| h.takes.is_some()).and_then(|h| h.scr.get_mut(&i)) else { return };
        if s.asked.is_some() || s.framed || s.late.is_some() { s.want = true; return; }
        self.slab_lay(i);
        let Some(h) = &mut self.slab else { return };
        let (Some((mods, dev)), Some(s)) = (&h.takes, h.scr.get_mut(&i)) else { return };
        if let Some(t) = s.wake.take() { self.handle.remove(t); }
        let sock = h.sock.as_raw_fd();
        let sent = (|| {
            if let Some(f) = s.files.take() { slab::send(sock, &Tell::Screen { i, w: s.size.0, h: s.size.1, look: s.look.clone(), mods: mods.iter().copied().take(256).collect(), dev: *dev }, &[f[0].as_raw_fd(), f[1].as_raw_fd(), f[2].as_raw_fd()])?; }
            slab::send(sock, &Tell::Go { i, now: s.now.clone(), over: std::mem::take(&mut s.rects), face: std::mem::take(&mut s.face_new) }, &[])
        })();
        (s.asked, s.want, s.told) = (Some(Instant::now()), false, s.now.clone());
        if let Err(e) = sent { self.slab_lost(&format!("it doesn't listen ({e})")); }
    }
    /// something changed on a screen of it: shown with the next picture, asked for now if none is on its way
    pub(crate) fn slab_nudge(&mut self, i: usize) {
        let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) else { return };
        if s.now != s.told || !s.rects.is_empty() || !s.stale.is_empty() || s.face_new || !s.shown { self.slab_go(i); }
    }
    /// what it said
    fn slab_hear(&mut self) -> calloop::PostAction {
        loop {
            let Some(h) = &self.slab else { return calloop::PostAction::Remove };
            let said = match slab::recv::<Said>(h.sock.as_raw_fd()) { Ok(Some(s)) => s, Ok(None) => return calloop::PostAction::Continue, Err(e) => { self.slab_lost(&format!("it stopped ({e})")); return calloop::PostAction::Continue; } };
            match said.0 {
                Said::Fail { why } => { self.slab_lost(&why); return calloop::PostAction::Continue; }
                Said::Buf { i, b, w, h: ph, code, modifier, planes } => {
                    let Some(h) = &mut self.slab else { continue };
                    if !h.scr.contains_key(&i) || b > 2 || planes.len() != said.1.len() { continue; }
                    let Ok(p) = self.dmabuf.create_params(&self.qh) else { continue };
                    for (n, ((off, stride), fd)) in planes.iter().zip(&said.1).enumerate() { p.add(fd.as_fd(), n as u32, *off, *stride, modifier); }
                    // (asked for, never insisted on: a picture the compositor doesn't take is said, not fatal)
                    h.making.push((p.create(w as i32, ph as i32, code, Flags::empty()), i, b));
                }
                Said::Ready { i, b, wait, done } => {
                    let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) else { continue };
                    (s.asked, s.wait, s.done) = (None, wait, done);
                    if b > 2 { s.starved = true; s.hungry += 1; self.slab_wake(i, 50); continue; }
                    if s.bufs[b].is_some() { self.slab_show(i, b); } else { s.late = Some(b); }
                }
            }
        }
    }
    fn slab_wake(&mut self, i: usize, ms: u32) {
        let t = self.handle.insert_source(Timer::from_duration(Duration::from_millis(ms as u64)), move |_, _, app: &mut App| {
            if let Some(s) = app.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) { s.wake = None; }
            app.slab_go(i);
            TimeoutAction::Drop
        }).ok();
        let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) else { return };
        if let Some(old) = std::mem::replace(&mut s.wake, t) { self.handle.remove(old); }
    }
    /// a picture on its screen
    fn slab_show(&mut self, i: usize, b: usize) {
        let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) else { return };
        let Some(buf) = &s.bufs[b] else { return };
        if !s.shown && prof::on() { eprintln!("slab: first picture after {:.0} ms", s.added.elapsed().as_secs_f32() * 1000.0); }
        s.target.set_buffer_scale(s.scale);
        s.target.attach(Some(buf), 0, 0);
        s.target.damage_buffer(0, 0, s.size.0 as i32, s.size.1 as i32);
        s.target.frame(&self.qh, FrameCallbackData(s.target.clone()));
        s.target.commit();
        (s.framed, s.shown) = (true, true);
        s.count += 1;
        self.slab_bad = 0;
        let target = s.target.clone();
        let Some(o) = &mut self.slab_out else { return };
        if let Some(x) = o.surfs.iter_mut().find(|x| x.0.wl_surface() == &target) { x.2 = true; }
        // (every screen has the slab over it, as it was: now the session is unlocked, and it opens)
        if !o.unlocked && o.surfs.iter().all(|x| x.2) {
            o.unlocked = true;
            self.lock_end();
            self.slab_open();
        } else if o.unlocked && self.slab.as_ref().is_some_and(|h| h.scr.values().all(|s| s.done)) {
            self.slab_out = None; self.slab_drop();
        }
    }
    /// it opens, on every screen
    fn slab_open(&mut self) {
        let Some(h) = &mut self.slab else { return };
        for s in h.scr.values_mut() { (s.now.out, s.framed) = (true, false); }
        let all: Vec<usize> = h.scr.keys().copied().collect();
        for i in all { self.slab_go(i); }
        // (and gone in any case: nothing of it stays over your desktop)
        let _ = self.handle.insert_source(Timer::from_duration(Duration::from_millis(6000)), |_, _, app: &mut App| {
            if app.lock.is_none() && app.slab_out.as_ref().is_some_and(|o| o.unlocked && o.preview.is_none()) { app.slab_out = None; app.slab_drop(); }
            TimeoutAction::Drop
        });
    }
    /// the screen took a picture: the next one
    pub(crate) fn slab_frame(&mut self, surface: &WlSurface) -> bool {
        let Some((i, s)) = self.slab.as_mut().and_then(|h| h.scr.iter_mut().find(|s| &s.1.target == surface)) else { return false };
        let i = *i;
        if !s.shown { return false; }
        s.framed = false;
        if s.done { return true; }
        // (something over the slab is moving: as it is by now)
        if let Some(n) = self.lock.as_ref().and_then(|l| l.slab_moves(i)) { self.draw_lock(n); }
        let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) else { return true };
        if s.asked.is_some() { return true; }
        match s.wait { _ if s.want => self.slab_go(i), Some(0) => self.slab_go(i), Some(ms) => self.slab_wake(i, ms), None => {} }
        true
    }
    /// once a second while locked: it still answers
    pub(crate) fn slab_look(&mut self) {
        if prof::on() && let Some(h) = &self.slab { for (i, s) in &h.scr { eprintln!("slab: screen {i}, {} pictures ({} times none free) in {:.1} s", s.count, s.hungry, s.added.elapsed().as_secs_f32()); } }
        if self.slab.as_ref().is_some_and(|h| h.scr.values().any(|s| s.shown && s.asked.is_some_and(|t| t.elapsed() > NEXT))) { self.slab_lost("no answer"); }
    }

    /// the lock screen on surface `i` handed over, out of the desktop as it was (`desk`), or out of the
    /// lock screen as the shell has just drawn it
    pub(crate) fn slab_lock(&mut self, target: WlSurface, size: (u32, u32), scale: i32, desk: &[u8], from_desktop: bool) -> Option<usize> {
        self.slab.as_ref()?;
        let at = lockdesign::slab_now(lockdesign::picked().unwrap_or(Design::Slab), &mut self.painter, size.0 as f32 / scale as f32, size.1 as f32 / scale as f32, scale as f32);
        let look = look_of(&self.painter, at, from_desktop);
        self.slab_add(target, size, scale, look, desk)
    }
    /// the right password, and the slab is on every screen: it's shown over the desktop, then unlocked,
    /// then it opens. False: it can't (the lock screen goes the other way)
    pub(crate) fn slab_leave(&mut self, screens: Vec<(usize, WlOutput, i32)>) -> bool {
        let fine = self.slab.as_ref().is_some_and(|h| screens.iter().all(|s| h.scr.get(&s.0).is_some_and(|x| x.shown)));
        if !fine || screens.is_empty() { return false; }
        let surfs = screens.into_iter().map(|(i, out, scale)| (self.slab_over(&out), i, false, (0, 0), scale)).collect();
        self.slab_out = Some(Out { surfs, preview: None, unlocked: false });
        true
    }
    /// an overlay on a screen that takes no input
    fn slab_over(&mut self, out: &WlOutput) -> LayerSurface {
        let s = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(&self.qh, s, WLayer::Overlay, Some("monolith-native-unlock"), Some(out));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        if let Ok(r) = smithay_client_toolkit::compositor::Region::new(&self.compositor) { layer.wl_surface().set_input_region(Some(r.wl_region())); }
        layer.commit();
        layer
    }
    pub(crate) fn slab_configure(&mut self, layer: &LayerSurface) -> bool {
        let Some(o) = &mut self.slab_out else { return false };
        let Some(x) = o.surfs.iter_mut().find(|x| &x.0 == layer) else { return false };
        let (i, sf, scale, size) = (x.1, x.0.wl_surface().clone(), x.4, x.3);
        if let Some(p) = &mut o.preview {
            // (nothing locked: the desktop's picture is what it comes out of)
            let Some(n) = p.iter().position(|p| p.0 == i) else { return true };
            let (_, desk) = p.swap_remove(n);
            let Some(i) = self.slab_lock(sf.clone(), size, scale, &desk, true) else { self.slab_out = None; self.slab_drop(); return true; };
            if let Some(x) = self.slab_out.as_mut().and_then(|o| o.surfs.iter_mut().find(|x| x.0.wl_surface() == &sf)) { x.1 = i; }
            let s = scale as f32;
            if let Some(scr) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) { lockdesign::slab_sample(lockdesign::picked().unwrap_or(Design::Slab), &mut self.painter, size, s, self.avatar.as_ref(), scr.over.data_mut(), scr.face.data_mut()); scr.face_new = true; scr.rects.push([0, 0, size.0 as i32, size.1 as i32]); }
            self.slab_go(i);
            return true;
        }
        if let Some(s) = self.slab.as_mut().and_then(|h| h.scr.get_mut(&i)) { s.target = sf; s.framed = false; }
        self.slab_go(i);
        true
    }
    /// Settings → Preview with the Slab picked: it comes in over the desktop, stands a moment, opens again
    pub(crate) fn slab_preview(&mut self) -> bool {
        if self.slab.is_some() || self.slab_out.is_some() { return true; }
        (self.slab_gave_up, self.slab_again) = (false, 0);
        self.slab_begin();
        if self.slab.is_none() { return false; }
        let list: Vec<(String, WlOutput, i32)> = self.bars.iter().map(|b| (b.name.clone(), b.output.clone(), b.scale)).collect();
        let names: Vec<String> = list.iter().map(|l| l.0.clone()).collect();
        let (tx, rx) = calloop::channel::channel::<Vec<(usize, Vec<u8>, (u32, u32))>>();
        std::thread::spawn(move || { let _ = tx.send(names.iter().enumerate().filter_map(|(i, n)| crate::goodbye::grab(n).map(|p| (i, p.data().to_vec(), (p.width(), p.height())))).collect()); });
        let _ = self.handle.insert_source(rx, move |e, _, app: &mut App| {
            let calloop::channel::Event::Msg(got) = e else { return };
            if app.lock.is_some() || app.lock_pending.is_some() { return; }
            if got.is_empty() { app.slab_drop(); return; }
            let (mut surfs, mut desks) = (Vec::new(), Vec::new());
            for (i, px, size) in got { let Some((_, out, sc)) = list.get(i) else { continue }; surfs.push((app.slab_over(out), i, false, size, *sc)); desks.push((i, px)); }
            app.slab_out = Some(Out { surfs, preview: Some(desks), unlocked: true });
            let slow = look_of(&app.painter, (1.0, 0.0, 0.0), true).slow;
            let _ = app.handle.insert_source(Timer::from_duration(Duration::from_secs_f32(6.2 * slow)), |_, _, app: &mut App| {
                if app.lock.is_none() && let Some(o) = app.slab_out.as_mut().filter(|o| o.preview.is_some()) { o.preview = None; app.slab_open(); }
                TimeoutAction::Drop
            });
        });
        true
    }
}

impl DmabufHandler for App {
    fn dmabuf_state(&mut self) -> &mut DmabufState { &mut self.dmabuf }
    fn dmabuf_feedback(&mut self, _: &Connection, _: &QueueHandle<Self>, proxy: &ZwpLinuxDmabufFeedbackV1, f: DmabufFeedback) {
        let Some(h) = self.slab.as_mut().filter(|h| h.feedback.as_ref() == Some(proxy)) else { return };
        let all = f.format_table();
        let mut mods: Vec<u64> = Vec::new();
        for t in f.tranches() { for m in t.formats.iter().filter_map(|i| all.get(*i as usize)).filter(|x| x.format == slab::AR24) { if !mods.contains(&m.modifier) { mods.push(m.modifier); } } }
        let first = h.takes.is_none();
        h.takes = Some((mods, f.main_device() as u64));
        if first { let list: Vec<usize> = h.scr.keys().copied().collect(); for i in list { self.slab_go(i); } }
    }
    fn created(&mut self, _: &Connection, _: &QueueHandle<Self>, params: &ZwpLinuxBufferParamsV1, buffer: WlBuffer) {
        params.destroy();
        let Some(h) = &mut self.slab else { buffer.destroy(); return };
        let Some(n) = h.making.iter().position(|m| &m.0 == params) else { buffer.destroy(); return };
        let (_, i, b) = h.making.swap_remove(n);
        let Some(s) = h.scr.get_mut(&i) else { buffer.destroy(); return };
        s.bufs[b] = Some(buffer);
        if s.late == Some(b) { s.late = None; self.slab_show(i, b); }
    }
    fn failed(&mut self, _: &Connection, _: &QueueHandle<Self>, params: &ZwpLinuxBufferParamsV1) {
        params.destroy();
        let Some(h) = &mut self.slab else { return };
        if let Some(n) = h.making.iter().position(|m| &m.0 == params) { h.making.swap_remove(n); self.slab_lost("the compositor doesn't take its pictures"); }
    }
    fn released(&mut self, _: &Connection, _: &QueueHandle<Self>, buffer: &WlBuffer) {
        let Some(h) = &mut self.slab else { return };
        let Some((i, s, b)) = h.scr.iter_mut().find_map(|(i, s)| { let b = s.bufs.iter().position(|b| b.as_ref() == Some(buffer))?; Some((*i, s, b)) }) else { return };
        let _ = slab::send(h.sock.as_raw_fd(), &Tell::Free { i, b }, &[]);
        if std::mem::take(&mut s.starved) { self.slab_go(i); }
    }
}
