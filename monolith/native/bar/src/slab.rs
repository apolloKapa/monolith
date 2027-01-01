//! The Slab's and the Dunes' lock screen pictures, drawn on the graphics card by a process of its own
//! (`monolith-bar slab`, started by slabhost.rs): the same shaders as the login screen's designs of
//! those names (slab/ and dunes/, copies of sddm/slab and sddm/dunes; a test keeps them the same). It knows no Wayland and nothing of the
//! password but how many characters there are: the lock screen hands it what stands over the slab as a
//! picture and gets finished pictures back, in the graphics card's own memory. Should it stop, for
//! whatever reason, the lock screen goes on without it.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use serde::{Deserialize, Serialize};

use crate::livegpu::{sym, Lib};

// ── what the two say to each other ──

/// which of the two scenes it is
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Kind { #[default] Slab, Dunes }
/// how it looks: three colours (as light: linear), which of its parts are on, its size and place
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Look { pub kind: Kind, pub c: [[f32; 3]; 3], pub tiles: bool, pub dust: bool,
    /// (the Dunes) stars fall behind it, by themselves
    pub stars: bool,
    /// (the Dunes) the logo floats over them
    pub logo: bool,
    /// (the Dunes) the Slab's slab stands in the sand, in place of the numbers
    #[serde(default)]
    pub mono: bool,
    pub calm: bool, pub size: f32, pub x: f32, pub y: f32,
    /// its way in and out take this many times as long
    pub slow: f32 }
/// what has happened so far, with every picture asked for
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Now { pub typed: u32, pub wrong: u32, pub busy: bool, pub at: (f32, f32), pub clicks: u32, pub click: f32, pub out: bool, pub dark: f32 }
#[derive(Debug, Serialize, Deserialize)]
pub enum Tell {
    /// a screen: its size (px) and the layouts its compositor takes; with it three files: what stands over
    /// the slab, the slab's face, and what the screen shows now
    Screen { i: usize, w: u32, h: u32, look: Look, mods: Vec<u64>, dev: u64 },
    /// a picture, please: what changed of what stands over it
    Go { i: usize, now: Now, over: Vec<[i32; 4]>, face: bool },
    /// the screen is done with that one
    Free { i: usize, b: usize },
    /// other colours
    Look { i: usize, look: Look },
    /// that screen isn't there any more
    Gone { i: usize },
}
#[derive(Debug, Serialize, Deserialize)]
pub enum Said {
    /// a place for pictures, its files with it
    Buf { i: usize, b: usize, w: u32, h: u32, code: u32, modifier: u64, planes: Vec<(u32, u32)> },
    /// drawn; the next one in so many ms (0: with the screen's next frame, none: when something happens);
    /// `done`: it has opened, nothing of it shows any more
    Ready { i: usize, b: usize, wait: Option<u32>, done: bool },
    Fail { why: String },
}
/// the face's size: 4 × 9 of the slab's own measures
pub const FACE: (u32, u32) = (768, 1728);
/// four letters for a kind of picture: B, G, R, A in memory
pub const AR24: u32 = u32::from_le_bytes(*b"AR24");
pub const NO_MOD: u64 = 0x00ff_ffff_ffff_ffff;

/// one message and its files; they arrive as they were sent, never in parts
pub fn send<T: Serialize>(sock: RawFd, m: &T, fds: &[RawFd]) -> std::io::Result<()> {
    let text = serde_json::to_vec(m)?;
    unsafe {
        let mut iov = libc::iovec { iov_base: text.as_ptr() as *mut c_void, iov_len: text.len() };
        let mut room = [0u64; 16];
        let mut h: libc::msghdr = std::mem::zeroed();
        h.msg_iov = &mut iov; h.msg_iovlen = 1;
        if !fds.is_empty() {
            let n = std::mem::size_of_val(fds) as u32;
            h.msg_control = room.as_mut_ptr() as *mut c_void; h.msg_controllen = libc::CMSG_SPACE(n) as _;
            let c = libc::CMSG_FIRSTHDR(&h);
            (*c).cmsg_level = libc::SOL_SOCKET; (*c).cmsg_type = libc::SCM_RIGHTS; (*c).cmsg_len = libc::CMSG_LEN(n) as _;
            std::ptr::copy_nonoverlapping(fds.as_ptr() as *const u8, libc::CMSG_DATA(c), n as usize);
        }
        if libc::sendmsg(sock, &h, libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT) < 0 { return Err(std::io::Error::last_os_error()); }
    }
    Ok(())
}
/// the next one; None: nothing there now. An error: the other side is gone
pub fn recv<T: for<'a> Deserialize<'a>>(sock: RawFd) -> std::io::Result<Option<(T, Vec<OwnedFd>)>> {
    let mut buf = vec![0u8; 65536];
    let mut fds = Vec::new();
    let n = unsafe {
        let mut iov = libc::iovec { iov_base: buf.as_mut_ptr() as *mut c_void, iov_len: buf.len() };
        let mut room = [0u64; 16];
        let mut h: libc::msghdr = std::mem::zeroed();
        h.msg_iov = &mut iov; h.msg_iovlen = 1;
        h.msg_control = room.as_mut_ptr() as *mut c_void; h.msg_controllen = std::mem::size_of_val(&room) as _;
        let n = libc::recvmsg(sock, &mut h, libc::MSG_DONTWAIT | libc::MSG_CMSG_CLOEXEC);
        if n < 0 {
            let e = std::io::Error::last_os_error();
            return if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) { Ok(None) } else { Err(e) };
        }
        let mut c = libc::CMSG_FIRSTHDR(&h);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                let k = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / std::mem::size_of::<RawFd>();
                for i in 0..k { fds.push(OwnedFd::from_raw_fd((libc::CMSG_DATA(c) as *const RawFd).add(i).read_unaligned())); }
            }
            c = libc::CMSG_NXTHDR(&h, c);
        }
        n as usize
    };
    if n == 0 { return Err(std::io::ErrorKind::UnexpectedEof.into()); }
    Ok(Some((serde_json::from_slice(&buf[..n])?, fds)))
}
/// memory both can see
pub struct Shared { at: *mut u8, pub len: usize }
unsafe impl Send for Shared {}
impl Shared {
    #[cfg(not(any(target_os = "openbsd", target_os = "netbsd")))]
    fn file() -> std::io::Result<OwnedFd> {
        let fd = unsafe { libc::memfd_create(c"monolith-slab".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING) };
        if fd < 0 { return Err(std::io::Error::last_os_error()); }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
    /// (no memory without a name there: a file only this user can open, its name gone at once)
    #[cfg(any(target_os = "openbsd", target_os = "netbsd"))]
    fn file() -> std::io::Result<OwnedFd> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir);
        let mut name = dir.join("monolith-slab-XXXXXXXXXX").into_os_string().into_encoded_bytes(); name.push(0);
        unsafe {
            let fd = libc::mkostemp(name.as_mut_ptr() as *mut libc::c_char, libc::O_CLOEXEC);
            if fd < 0 { return Err(std::io::Error::last_os_error()); }
            libc::unlink(name.as_ptr() as *const libc::c_char);
            Ok(OwnedFd::from_raw_fd(fd))
        }
    }
    /// new, all nothing; and its file, for the other side
    pub fn new(len: usize) -> std::io::Result<(Shared, OwnedFd)> {
        unsafe {
            let fd = Shared::file()?;
            if libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) != 0 { return Err(std::io::Error::last_os_error()); }
            // (its size stays: neither side can make the other read past its end)
            #[cfg(not(any(target_os = "openbsd", target_os = "netbsd")))]
            libc::fcntl(fd.as_raw_fd(), libc::F_ADD_SEALS, libc::F_SEAL_SHRINK | libc::F_SEAL_GROW);
            Ok((Shared::map(&fd, len)?, fd))
        }
    }
    pub fn map(fd: &OwnedFd, len: usize) -> std::io::Result<Shared> {
        unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            if len == 0 || libc::fstat(fd.as_raw_fd(), &mut st) != 0 || (st.st_size as usize) < len { return Err(std::io::ErrorKind::InvalidData.into()); }
            let p = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0);
            if p == libc::MAP_FAILED { return Err(std::io::Error::last_os_error()); }
            Ok(Shared { at: p as *mut u8, len })
        }
    }
    pub fn data(&self) -> &[u8] { unsafe { std::slice::from_raw_parts(self.at, self.len) } }
    pub fn data_mut(&mut self) -> &mut [u8] { unsafe { std::slice::from_raw_parts_mut(self.at, self.len) } }
}
impl Drop for Shared { fn drop(&mut self) { unsafe { libc::munmap(self.at as *mut c_void, self.len); } } }

// ── what happens to the slab ──

fn soft(v: f32) -> f32 { let v = v.clamp(0.0, 1.0); v * v * (3.0 - 2.0 * v) }
fn part(v: f32) -> f32 { v.clamp(0.0, 1.0) }
type V3 = [f32; 3];
fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn unit(a: V3) -> V3 { let l = dot(a, a).sqrt().max(1e-6); [a[0] / l, a[1] / l, a[2] / l] }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// it stands there, or is being built
    Stand,
    /// it opens on the desktop
    Open,
    /// unlocked before it was built: all of it goes at once
    Fade,
}
#[derive(Clone, Copy)]
enum Later { Ring(f32, f32, f32), Bang, Kick(usize, f32), Round(usize, f32), Flash }
/// one of its nine layers: how far it's turned, how fast, and where to
#[derive(Clone, Copy, Default)]
struct Turn { a: f32, v: f32, to: f32 }
/// how long the opening takes, and the fading (s)
const OPEN: f32 = 1.28;
const FADE: f32 = 0.32;

pub struct Life {
    look: Look, mode: Mode, t: f32, clock: f32, touched: f32,
    turns: [Turn; 9], rings: Vec<(f32, f32, f32, f32)>, later: Vec<(f32, Later)>,
    eye: (f32, f32), red: f32, pulse: f32, ca: f32, flash: f32, shake: f32, burst: f32, spin: f32, dark: f32,
    was: Now, seed: u32, out_at: f32,
    /// the Dunes: when the next star comes down by itself, how far the sky has turned, the storm a wrong
    /// password brings, and the minute the numbers show
    star: f32, sky: f32, storm: f32, minute: u64,
}
impl Life {
    pub fn new(look: Look, seed: u32) -> Life {
        let (tiles, calm) = (look.tiles && !look.calm, look.calm);
        let mut l = Life { look, mode: Mode::Stand, t: if tiles { 0.0 } else { 3.2 }, clock: 0.0, touched: 0.0, turns: [Turn::default(); 9], rings: Vec::new(), later: Vec::new(),
            eye: (0.0, 0.0), red: 0.0, pulse: 0.0, ca: 0.0, flash: 0.0, shake: 0.0, burst: 0.0, spin: 0.0, dark: 0.0, was: Now::default(), seed: seed | 1, out_at: 0.0, star: 5.0, sky: 0.0, storm: 0.0, minute: unix() as u64 / 60 };
        if calm { l.t = 60.0; return l; }
        if l.look.kind == Kind::Dunes { if !tiles { l.star = 1.2; } return l; }
        if tiles { for i in 0..7 { let (x, z) = ((l.any() - 0.5) * 3.0, (l.any() - 0.5) * 2.0); l.later.push((1.9 + i as f32 * 0.21, Later::Ring(x, z, 0.5))); } }
        // (by its own time, not the clock's: typing already makes it hurry)
        l
    }
    /// what turns: the four numbers, or the slab's nine layers
    fn parts(&self) -> usize { if self.look.kind == Kind::Dunes && !self.look.mono { 4 } else { 9 } }
    /// any number from 0 to 1
    fn any(&mut self) -> f32 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; (self.seed >> 8) as f32 / 16_777_216.0 }
    /// a wave from there on. On the Dunes a star that comes down there first
    fn ring(&mut self, x: f32, z: f32, a: f32) { if self.look.kind == Kind::Dunes { return self.fall(x, z, a, 0.34); } self.rings.insert(0, (x, z, self.clock, a)); self.rings.truncate(8); }
    /// a star that strikes the sand at (x, z) in so many seconds
    fn fall(&mut self, x: f32, z: f32, a: f32, s: f32) {
        let at = self.clock + s;
        // (eight at a time: the one that struck longest ago makes way)
        if self.rings.len() >= 8 { let old = (0..self.rings.len()).min_by(|a, b| self.rings[*a].2.total_cmp(&self.rings[*b].2)).unwrap_or(0); self.rings.remove(old); }
        self.rings.push((x, z, at, a));
    }
    fn after(&mut self, s: f32, w: Later) { self.later.push((self.clock + s, w)); }
    fn fire(&mut self, w: Later) {
        match w {
            Later::Ring(x, z, a) => self.ring(x, z, a),
            Later::Kick(i, v) => self.turns[i].v += v,
            Later::Round(i, v) => { self.turns[i].to += std::f32::consts::TAU; self.turns[i].v += v; }
            Later::Flash if self.look.kind == Kind::Dunes => { self.flash = 0.16; self.ca = 0.05; self.burst = 1.6; self.fall(0.0, -1.2, 3.0, 0.0); }
            Later::Flash => { self.flash = 0.22; self.ca = 0.05; self.burst = 1.1; self.ring(0.0, 0.0, 2.0); }
            // (the last brick is in: the light comes on)
            Later::Bang if self.look.kind == Kind::Dunes => {
                (self.pulse, self.flash, self.shake, self.ca, self.burst) = (1.5, 0.22, 1.1, 0.04, 0.9);
                for (x, z, a, s) in [(0.0, -2.6, 2.6, 0.02), (-7.5, -6.0, 1.6, 0.16), (7.0, -8.0, 1.8, 0.27), (2.5, -15.0, 2.2, 0.42)] { self.fall(x, z, a, s); }
                for i in 0..self.parts() { self.after(i as f32 * 0.05, Later::Kick(i, if i % 2 == 1 { 2.0 } else { -2.0 })); }
            }
            Later::Bang => {
                (self.pulse, self.flash, self.shake, self.ca, self.burst) = (1.5, 0.30, 1.0, 0.05, 1.0);
                self.ring(0.0, 0.0, 1.6); self.after(0.12, Later::Ring(0.0, 0.0, 1.2)); self.after(0.26, Later::Ring(0.0, 0.0, 0.8));
                for i in 0..9 { self.after(i as f32 * 0.045, Later::Kick(i, if i % 2 == 1 { 1.7 } else { -1.7 })); }
            }
        }
    }
    /// what's new since the last picture
    fn hear(&mut self, n: &Now) {
        let was = std::mem::replace(&mut self.was, n.clone());
        if n.at != was.at || *n != was { self.touched = self.clock; }
        self.dark = n.dark;
        let here = self.mode == Mode::Stand && !self.look.calm;
        if n.wrong > was.wrong { self.red = 1.25; }
        if n.out && !was.out {
            self.t = 0.0; self.later.clear();
            self.mode = if self.look.calm || self.out_at < 3.6 { Mode::Fade } else { Mode::Open };
            if self.mode == Mode::Open {
                self.pulse = 1.6; self.burst = 0.4; self.ring(0.0, 0.0, 1.4);
                for i in 0..9 { self.after(i as f32 * 0.02, Later::Round(i, 9.0)); }
                self.after(if self.look.kind == Kind::Dunes { 0.34 } else { 0.5 }, Later::Flash);
            }
            return;
        }
        if !here { return; }
        if self.look.kind == Kind::Dunes { return self.hear_sand(n, &was); }
        if n.typed > was.typed {
            let (i, d) = ((self.any() * 8.99) as usize, if self.any() < 0.5 { -1.0 } else { 1.0 });
            self.turns[i].v += d * 3.4; self.turns[(i + 4) % 9].v -= d * 1.7;
            self.pulse = self.pulse.max(0.75); self.ca = self.ca.max(0.010); self.burst = self.burst.max(0.12);
            let x = (self.any() - 0.5) * 2.4; self.ring(x, 0.8, 0.75);
        } else if n.typed < was.typed && !(n.typed == 0 && self.red > 0.3) { self.turns[0].v += 0.9; self.ring(0.0, 0.6, 0.35); }
        if n.wrong > was.wrong {
            (self.shake, self.ca, self.pulse, self.burst) = (1.5, 0.09, 1.2, 0.5);
            for i in 0..3 { self.after(i as f32 * 0.13, Later::Ring(0.0, 0.0, 1.5)); }
            for i in 0..9 { let v = 6.5 + self.any() * 5.0; self.turns[i].v += if i % 2 == 1 { v } else { -v }; }
        }
        if n.clicks > was.clicks && self.t > 3.0 { self.ring((n.click * 2.0 - 1.0 - self.off()) * 5.0, 3.0, 0.9); self.pulse = self.pulse.max(0.4); }
    }
    /// the same on the Dunes: a star for every key, a storm for a wrong password
    fn hear_sand(&mut self, n: &Now, was: &Now) {
        if n.typed > was.typed {
            // (where its mark appears: the last of the row)
            let k = n.typed.min(16) as f32; let x = (k - 1.0) / 2.0 * (600.0 / k).min(44.0) / if self.look.mono { 192.0 } else { 85.3 };
            self.fall(x, if self.look.mono { 1.7 } else { 3.85 }, 0.58, 0.15);
            let m = self.parts(); let i = (self.any() * (m as f32 - 0.01)) as usize; let d = if self.any() < 0.5 { -1.0 } else { 1.0 };
            self.turns[i].v += d * 3.0; self.turns[(i + m / 3) % m].v -= d * 1.2;
            self.pulse = self.pulse.max(0.8); self.ca = self.ca.max(0.008); self.burst = self.burst.max(0.2);
        } else if n.typed < was.typed && !(n.typed == 0 && self.red > 0.3) { self.turns[0].v += 0.8; self.burst = self.burst.max(0.35); }
        if n.wrong > was.wrong {
            (self.shake, self.ca, self.pulse, self.burst, self.storm) = (1.6, 0.08, 1.2, 1.0, 1.0);
            for i in 0..5 { let (x, z) = ((self.any() - 0.5) * 15.0, -3.0 - self.any() * 9.0); let a = 1.3 + self.any(); self.fall(x, z, a, 0.16 + i as f32 * 0.12); }
            for i in 0..self.parts() { let v = 5.0 + self.any() * 4.0; self.turns[i].v += if i % 2 == 1 { v } else { -v }; }
        }
        if n.clicks > was.clicks && self.t > 3.0 { self.fall((n.click * 2.0 - 1.0 - self.off()) * 7.0, 2.2, 1.2, 0.3); self.pulse = self.pulse.max(0.4); }
    }
    /// the Dunes by themselves: a star now and then, and the numbers turning once for a new minute
    fn sands(&mut self, n: &Now) {
        if self.mode != Mode::Stand { return; }
        if self.look.stars && self.clock >= self.star && self.t > 4.2 {
            let z = -7.0 - self.any() * self.any() * 34.0; let x = (self.any() - 0.5) * (10.0 - z * 1.1); let a = 1.1 + self.any() * 1.2 - z * 0.035;
            self.fall(x, z, a, 0.5); self.star = self.clock + 0.9 + self.any() * 2.4;
        }
        let m = unix() as u64 / 60;
        if m != self.minute { self.minute = m; if self.t > 4.0 && !n.busy { for i in 0..self.parts() { self.after(i as f32 * 0.09, Later::Round(i, 5.0)); } self.pulse = 1.2; self.burst = self.burst.max(0.5); } }
    }
    fn off(&self) -> f32 { self.look.x * 2.0 }
    fn building(&self) -> bool { self.look.tiles && self.t < 4.0 && (self.mode == Mode::Stand || self.mode == Mode::Fade) }
    /// `dt` seconds on: the springs of the layers, what's fading, where the eye is
    pub fn step(&mut self, dt: f32, n: &Now) {
        self.hear(n);
        if self.look.calm { self.red *= (-dt * 1.5).exp(); if self.red < 0.02 { self.red = 0.0; } self.clock += dt; if self.mode != Mode::Stand { self.t += dt; } return; }
        self.clock += dt;
        let (was, open) = (self.t, self.mode == Mode::Open);
        // (typing already: no waiting for the slab)
        self.t += dt * if self.mode == Mode::Stand && self.t < 3.6 && (n.typed > 0 || n.busy) { 2.6 } else { 1.0 };
        if self.mode == Mode::Stand { self.out_at = self.t; if was < 3.55 && self.t >= 3.55 { self.fire(Later::Bang); } }
        let due: Vec<Later> = { let c = self.clock; let (now, rest): (Vec<_>, Vec<_>) = self.later.drain(..).partition(|l| l.0 <= c); self.later = rest; now.into_iter().map(|l| l.1).collect() };
        for w in due { self.fire(w); }
        let on = |k: f32| 1.0 - (-dt * k).exp();
        if self.look.kind == Kind::Dunes {
            self.sands(n);
            self.sky = (self.sky + dt * (0.0035 + 1.5 * self.spin)) % std::f32::consts::TAU;
            self.storm *= (-dt * 0.9).exp();
        }
        self.spin += (if n.busy && !open && self.red < 0.2 { 1.0 } else { 0.0 } - self.spin) * on(5.0);
        for (i, k) in self.turns.iter_mut().enumerate() {
            let h = dt / 4.0;
            if self.spin > 0.02 { k.v += if i % 2 == 1 { 1.0 } else { -1.0 } * 60.0 * self.spin * dt * (self.clock * 5.0 + i as f32 * 0.7).sin(); }
            for _ in 0..4 { k.v += ((k.to - k.a) * if open { 150.0 } else { 46.0 } - k.v * if open { 18.0 } else { 5.2 }) * h; k.a += k.v * h; }
            if !open && k.to > 6.0 && (k.a - k.to).abs() < 0.002 { k.a -= k.to; k.to = 0.0; }
        }
        for (v, k) in [(&mut self.red, 1.5), (&mut self.pulse, 2.6), (&mut self.ca, 5.0), (&mut self.flash, 4.5), (&mut self.shake, 5.0), (&mut self.burst, 1.6)] { *v *= (-dt * k).exp(); }
        self.eye.0 += (n.at.0 - self.eye.0) * on(3.0); self.eye.1 += (n.at.1 - self.eye.1) * on(3.0);
    }
    pub fn done(&self) -> bool { match self.mode { Mode::Stand => false, Mode::Open => self.t >= OPEN, Mode::Fade => self.look.calm || self.t >= FADE } }
    /// something is going on: every frame the screen has; else 60 a second, 30 after a minute alone. Still: none
    fn wait(&self, hz_ms: f32) -> Option<u32> {
        let idle = self.clock - self.touched;
        if self.look.calm { return if self.red > 0.0 || self.mode != Mode::Stand { Some(0) } else { None }; }
        let busy = self.mode != Mode::Stand || self.t < 6.0 || idle < 2.5 || self.red > 0.05 || self.was.busy;
        Some(if busy { 0 } else { (if idle > 60.0 { 33.3f32 } else { 16.6 } - hz_ms).max(1.0) as u32 })
    }
    /// what the shaders are told, for a picture of `w` × `h`
    fn tell(&self, w: f32, h: f32, ph: f32) -> HashMap<&'static str, Vec<f32>> {
        let mut m = self.tell_slab(w, h, ph);
        if self.look.kind == Kind::Dunes { self.tell_sand(&mut m, w, h); }
        m
    }
    /// what's another thing on the Dunes: where the eye is, and the stars, the wind and the minute
    fn tell_sand(&self, m: &mut HashMap<&'static str, Vec<f32>>, w: f32, h: f32) {
        let (asp, el, calm, l, open) = (w / h.max(1.0), self.t, self.look.calm, &self.look, self.mode == Mode::Open);
        // (the numbers are wide: on a narrow screen it's seen from further off)
        // (the slab is high: from a little further off, looking up at it)
        let tanf = if l.mono { 0.37 * (0.64 / asp).max(1.0) } else { 0.36 * (1.42 / asp).max(1.0) } / l.size.clamp(0.6, 1.15);
        let (free, dz) = if open { let k = part((el - 0.10) / 1.1); (1.0 - soft(el / 0.6), k * k * 6.5) } else if l.tiles && !calm { (soft((el - 2.2) / 2.0), (1.0 - soft((el - 0.4) / 3.8)) * -2.2) } else { (1.0, 0.0) };
        let (ex, ey, sway) = (self.eye.0 * free, self.eye.1 * free, if calm { 0.0 } else { (self.clock * 0.19).sin() * 0.55 * free });
        let ro = [ex * 1.5 + sway, 3.45 + ey * 0.55 + if calm { 0.0 } else { (self.clock * 0.13).sin() * 0.10 }, 16.0 - ex.abs() * 0.3 - dz];
        let (ro, at) = if l.mono { ([ro[0] * 1.5, ro[1] - 0.45 + ey * 0.4, ro[2] + 1.6], [ex * 0.1, 4.45, -0.5]) } else { (ro, [ex * 0.25, 3.05, -4.0]) };
        let gone = if open { 1.0 - soft(el / 0.9) } else { 1.0 };
        let mut cf = unit([at[0] - ro[0], at[1] - ro[1], at[2] - ro[2]]);
        if l.y != 0.0 { cf = unit([cf[0], cf[1] + 2.0 * l.y * tanf * gone, cf[2]]); }
        let cr = unit(cross(cf, [0.0, 1.0, 0.0])); let cu = cross(cr, cf);
        let off = self.off() * gone;
        // (what its light streams from: the glow under the sky, behind the time)
        let a = [-2.0 - ro[0], 4.4 - ro[1], -14.0 - ro[2]]; let az = dot(a, cf).max(0.1);
        for (k, v) in [("ro", ro.to_vec()), ("cR", cr.to_vec()), ("cU", cu.to_vec()), ("cF", cf.to_vec()), ("at", vec![dot(a, cr) / (az * tanf * asp) * 0.5 + 0.5 + off * 0.5, dot(a, cu) / (az * tanf) * 0.5 + 0.5]), ("grid", vec![GRAINS.0 as f32, GRAINS.1 as f32])] { m.insert(k, v); }
        let rest = if open { 1.0 - soft(el / 0.25) } else { 1.0 };
        let now = unix();
        let split = if open { part((el - 0.36) / 0.86) } else { 0.0 };
        for (k, v) in [("tanf", tanf), ("lay", 0.0), ("count", SPRAY as f32), ("split", split * split * (1.6 - 0.6 * split)), ("sec", if calm { 0.62 } else { ((now % 60.0) / 60.0) as f32 }), ("turnS", if calm { 0.0 } else { self.sky }), ("logo", l.logo as u8 as f32), ("mono", l.mono as u8 as f32), ("trail", if calm { 0.0 } else { self.spin.clamp(0.0, 1.0) }),
            ("storm", if calm || !l.stars { 0.0 } else { (0.74 + 0.4 * self.storm + 0.4 * self.spin + 0.5 * self.burst) * m["lit"][0].max(0.25) * rest }), ("wind", if l.dust { if calm { 0.45 } else { 0.50 + 0.14 * (self.clock * 0.31).sin() + 1.7 * self.storm + 0.55 * self.burst + if open { 1.4 * soft(el / 0.5) } else if l.tiles { 1.1 * (1.0 - soft((el - 1.8) / 2.2)) } else { 0.0 } } } else { 0.0 })] { m.insert(k, vec![v]); }
        if open { m.insert("through", vec![soft((el - 1.12) / 0.14)]); }
        for (k, from) in [("stA", 0), ("stB", 4)] {
            let mut v = vec![0.0; 16];
            if !calm { for i in 0..4 { if let Some(r) = self.rings.get(from + i) { let e = self.clock - r.2; if e < 3.4 { v[i * 4..i * 4 + 4].copy_from_slice(&[r.0, r.1, e, r.3]); } } } }
            m.insert(k, v);
        }
    }
    fn tell_slab(&self, w: f32, h: f32, ph: f32) -> HashMap<&'static str, Vec<f32>> {
        let (asp, el, calm, l) = (w / h.max(1.0), self.t, self.look.calm, &self.look);
        let (mut build, mut lit, mut split, mut through, mut scan, mut dz, mut free) = (1.0f32, 1.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 1.0f32);
        let (mut opacity, mut over) = (1.0f32, 1.0f32);
        match self.mode {
            Mode::Stand | Mode::Fade => {
                let at = if self.mode == Mode::Fade { self.out_at + el } else { el };
                if l.tiles && !calm {
                    build = part((at - 1.75) / 1.75); free = soft((at - 2.2) / 2.0); dz = (1.0 - soft((at - 0.5) / 3.6)) * -1.6;
                    over = soft((at - 2.6) / 0.9);
                } else if !calm { through = 1.0 - soft((at - 3.2) / 0.7); over = soft((at - 3.4) / 0.6); }
                if !calm { lit = soft((at - 3.5) / 1.1); scan = part((at - 3.45) / 1.1); }
                if self.mode == Mode::Fade { opacity = 1.0 - soft(el / FADE); }
            }
            Mode::Open => {
                let q = part((el - 0.42) / 0.8); let g = soft(q);
                split = if q <= 0.0 { 0.0 } else { 0.015 + g * g * 2.6 };
                let k = part((el - 0.34) / 0.94); dz = k * k * k * 17.0; free = 1.0 - soft(el / 0.6); through = soft((el - 1.02) / 0.24);
                over = 1.0 - soft(el / 0.3);
            }
        }
        let open = self.mode == Mode::Open;
        let tanf = 0.36 * (0.62 / asp).max(1.0) / l.size.clamp(0.6, 1.15);
        let (ex, ey, sway) = (self.eye.0 * free, self.eye.1 * free, if calm { 0.0 } else { (self.clock * 0.22).sin() * 0.8 * free });
        let mut ro = [ex * 3.6 + sway * 0.8, 2.5 + ey * 1.3, 17.2 - ex.abs() * 0.6 - dz];
        let at = [0.0, if open { 4.5 } else { 4.55 }, -0.01 - (dz - 12.0).max(0.0) * 3.0];
        if open { ro[1] += (4.6 - ro[1]) * soft(el / 0.95); }
        let gone = if open { 1.0 - soft(el / 0.9) } else { 1.0 };
        // (moved up or down: it looks that much further down or up)
        let mut cf = unit([at[0] - ro[0], at[1] - ro[1], at[2] - ro[2]]);
        if l.y != 0.0 { cf = unit([cf[0], cf[1] + 2.0 * l.y * tanf * gone, cf[2]]); }
        let cr = unit(cross(cf, [0.0, 1.0, 0.0])); let cu = cross(cr, cf);
        let off = self.off() * gone;
        let a = [-ro[0], 4.9 - ro[1], -ro[2]]; let az = dot(a, cf).max(0.1);
        let yaw = if calm { 0.17 } else { 0.30 * (self.clock * 0.17 + 0.6).sin() } * free + ex * 0.28 * free;
        let mut m: HashMap<&'static str, Vec<f32>> = HashMap::new();
        let red = part(self.red);
        let mut one = |k: &'static str, v: f32| { m.insert(k, vec![v]); };
        for (k, v) in [("tm", if calm { 20.0 } else { self.clock % 4000.0 }), ("uT", if self.mode == Mode::Fade { self.out_at + el } else { el }), ("asp", asp), ("tanf", tanf), ("off", off), ("yaw", yaw), ("build", build), ("lit", lit), ("split", split), ("through", through), ("scan", scan), ("red", red),
            ("uLit", lit), ("uRed", red), ("pulse", self.pulse), ("burst", self.burst), ("ca", if calm { 0.0 } else { self.ca }), ("flash", if calm { 0.0 } else { self.flash }), ("ry", ph), ("dark", self.dark), ("edges", 0.0), ("inK", 1.0), ("count", 420.0), ("mir", 0.0), ("tiles", 0.0), ("hole", 0.0), ("fade", opacity), ("overK", over)] { one(k, v); }
        let q = if calm { 0.0 } else { self.shake * 0.006 };
        for (k, v) in [("ro", ro.to_vec()), ("cR", cr.to_vec()), ("cU", cu.to_vec()), ("cF", cf.to_vec()), ("c1", l.c[0].to_vec()), ("c2", l.c[1].to_vec()), ("c3", l.c[2].to_vec()), ("size", vec![w, h]), ("from", vec![0.5, 0.5]), ("grid", vec![GRID.0 as f32, GRID.1 as f32]),
            ("at", vec![dot(a, cr) / (az * tanf * asp) * 0.5 + 0.5 + off * 0.5, dot(a, cu) / (az * tanf) * 0.5 + 0.5]), ("shake", vec![(self.clock * 71.0).sin() * q, (self.clock * 83.0).cos() * q])] { m.insert(k, v); }
        let mut tw = vec![0.0; 16]; for (i, t) in self.turns.iter().enumerate() { tw[i] = t.a; }
        m.insert("tw", tw);
        for (k, from) in [("ringA", 0), ("ringB", 4)] {
            let mut v = vec![0.0; 16];
            for i in 0..4 { if let Some(r) = self.rings.get(from + i) { let e = self.clock - r.2; v[i * 4..i * 4 + 4].copy_from_slice(&[r.0, r.1, e * 4.2, r.3 * (1.0 - e / 3.6).max(0.0) * (e * 6.0).min(1.0)]); } }
            m.insert(k, v);
        }
        m
    }
}

/// the time, as seconds since 1970 (every place on earth has the same seconds of the minute)
fn unix() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) }

// ── the graphics card ──

macro_rules! gl { ($($n:ident($($t:ty),*) $(-> $r:ty)?;)*) => {
    #[allow(non_snake_case)]
    struct Gl { $($n: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }
    impl Gl {
        unsafe fn load(get: unsafe extern "C" fn(*const c_char) -> *mut c_void) -> Result<Gl, String> {
            Ok(Gl { $($n: {
                let p = unsafe { get(concat!("gl", stringify!($n), "\0").as_ptr() as *const c_char) };
                if p.is_null() { return Err(concat!("no gl", stringify!($n)).into()); }
                unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($t),*) $(-> $r)?>(p) }
            },)* })
        }
    }
} }
gl! {
    GetString(u32) -> *const c_char; GetError() -> u32; Finish(); Flush();
    GenTextures(c_int, *mut u32); DeleteTextures(c_int, *const u32); BindTexture(u32, u32); ActiveTexture(u32); TexParameteri(u32, u32, c_int); GenerateMipmap(u32); PixelStorei(u32, c_int);
    TexImage2D(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void); TexSubImage2D(u32, c_int, c_int, c_int, c_int, c_int, u32, u32, *const c_void);
    GenFramebuffers(c_int, *mut u32); DeleteFramebuffers(c_int, *const u32); BindFramebuffer(u32, u32); FramebufferTexture2D(u32, u32, u32, u32, c_int); CheckFramebufferStatus(u32) -> u32;
    GenRenderbuffers(c_int, *mut u32); DeleteRenderbuffers(c_int, *const u32); BindRenderbuffer(u32, u32); RenderbufferStorage(u32, u32, c_int, c_int); FramebufferRenderbuffer(u32, u32, u32, u32);
    CreateShader(u32) -> u32; ShaderSource(u32, c_int, *const *const c_char, *const c_int); CompileShader(u32); GetShaderiv(u32, u32, *mut c_int); GetShaderInfoLog(u32, c_int, *mut c_int, *mut c_char); DeleteShader(u32);
    CreateProgram() -> u32; AttachShader(u32, u32); LinkProgram(u32); GetProgramiv(u32, u32, *mut c_int); GetProgramInfoLog(u32, c_int, *mut c_int, *mut c_char); UseProgram(u32);
    GenBuffers(c_int, *mut u32); BindBuffer(u32, u32); BufferData(u32, isize, *const c_void, u32); BindBufferBase(u32, u32, u32);
    GenVertexArrays(c_int, *mut u32); BindVertexArray(u32); VertexAttribPointer(u32, c_int, u32, u8, c_int, *const c_void); EnableVertexAttribArray(u32);
    DrawArrays(u32, c_int, c_int); DrawElements(u32, c_int, u32, *const c_void);
    Viewport(c_int, c_int, c_int, c_int); ClearColor(f32, f32, f32, f32); Clear(u32); Enable(u32); Disable(u32); DepthFunc(u32); BlendFunc(u32, u32);
    EGLImageTargetTexture2DOES(u32, *mut c_void); ReadPixels(c_int, c_int, c_int, c_int, u32, u32, *mut c_void);
}
const TEX: u32 = 0x0DE1;
const FB: u32 = 0x8D40;
const RGBA: u32 = 0x1908;
const U8: u32 = 0x1401;

/// how many bricks the screen breaks into
const GRID: (u32, u32) = (56, 32);
/// and how many grains on the Dunes (Qt's grids hold 65536 points: four each), and what flies through their air
const GRAINS: (u32, u32) = (170, 96);
const SPRAY: u32 = 900;
/// and the picture of how the land lies
const LAND: (i32, i32) = (1664, 1152);

/// a shader as the login screen has it, for here: this kind of shader's first lines, what a lock screen
/// needs besides (the gap is a real hole: your desktop as it is, not a picture of it)
fn source(name: &str, text: &str) -> String {
    let head = "#version 310 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;";
    let t = text.replacen("#version 440", head, 1);
    if name != "end" { return t; }
    t.replacen("float inK;", "float inK;\n    float hole;\n    float fade;", 1)
        .replacen("o=vec4(mix(c,d,raw)*inK,1)*qt_Opacity;", "o=hole>.5?vec4(c*(1.-raw)+(d-m.rgb)*raw,1.-raw)*fade:vec4(mix(c,d,raw),1);", 1)
}
const QUAD: &str = "#version 310 es\nprecision highp float;\nlayout(location = 0) out vec2 qt_TexCoord0;\nvoid main() { vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)); qt_TexCoord0 = p; gl_Position = vec4(p * 2. - 1., 0., 1.); }";
/// what stands over the slab, as the lock screen drew it
const OVER: &str = "#version 310 es\nprecision highp float;\nprecision highp sampler2D;\nlayout(location = 0) in vec2 qt_TexCoord0;\nlayout(location = 0) out vec4 o;\nlayout(std140, binding = 0) uniform buf { float overK; float fade; };\nlayout(binding = 1) uniform sampler2D t;\nvoid main() { o = texture(t, qt_TexCoord0) * overK * fade; }";
macro_rules! shader { ($f:literal) => { include_str!(concat!("slab/slab-", $f)) } }
macro_rules! sand { ($f:literal) => { include_str!(concat!("dunes/dunes-", $f)) } }
/// the Dunes' own; the rest it has from the Slab (by the name they're drawn by)
const SAND: &[(&str, Option<&str>, &str)] = &[("end", None, sand!("end.frag")), ("sky", None, sand!("sky.frag")), ("land", None, sand!("land.frag")), ("wave", None, sand!("wave.frag")), ("scene", None, sand!("scene.frag")), ("tile", Some(sand!("grain.vert")), sand!("grain.frag")), ("dust", Some(sand!("spray.vert")), sand!("spray.frag"))];
const SHADERS: &[(&str, Option<&str>, &str)] = &[
    ("sky", None, shader!("sky.frag")), ("scene", None, shader!("scene.frag")), ("bright", None, shader!("bright.frag")), ("down", None, shader!("down.frag")), ("up", None, shader!("up.frag")), ("ray", None, shader!("ray.frag")), ("end", None, shader!("end.frag")),
    ("face", None, shader!("face.frag")), ("soft", None, shader!("soft.frag")), ("tile", Some(shader!("tile.vert")), shader!("tile.frag")), ("dust", Some(shader!("dust.vert")), shader!("dust.frag")), ("over", None, OVER),
];
/// the numbers a shader asks for: each one's name, where it lies and how many it is; and how much room they take
fn block(text: &str) -> (Vec<(String, usize, usize)>, usize) {
    let (mut out, mut at) = (Vec::new(), 0usize);
    let inner = text.split_once("uniform buf").and_then(|(_, r)| r.split_once('{')).and_then(|(_, r)| r.split_once('}')).map_or("", |x| x.0);
    for st in inner.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join(" ").split(';') {
        let Some((kind, names)) = st.trim().split_once(char::is_whitespace) else { continue };
        let (n, align) = match kind { "float" => (1, 4), "vec2" => (2, 8), "vec3" => (3, 16), "vec4" => (4, 16), "mat4" => (16, 16), _ => continue };
        for name in names.split(',') { at = at.div_ceil(align) * align; out.push((name.trim().to_string(), at, n)); at += n * 4; }
    }
    (out, at.div_ceil(16) * 16)
}
struct Prog { id: u32, block: Vec<(String, usize, usize)>, size: usize }
/// a picture drawn into, and read from after
#[derive(Clone, Copy, Default)]
struct Pic { tex: u32, fbo: u32, w: i32, h: i32 }
struct Mesh { vao: u32, n: i32 }

pub struct Card { kind: Kind, gl: Gl, progs: HashMap<&'static str, Prog>, ubo: u32, none: u32, flat: u32, bricks: Mesh, specks: Mesh }
impl Card {
    unsafe fn new(kind: Kind, get: unsafe extern "C" fn(*const c_char) -> *mut c_void) -> Result<Card, String> { unsafe {
        let gl = Gl::load(get)?;
        let name = |k| { let p = (gl.GetString)(k); if p.is_null() { String::new() } else { std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned() } };
        let who = name(0x1F01);
        // (drawn by the processor it would take all of it: the lock screen draws a plain one itself)
        if ["llvmpipe", "softpipe", "swrast", "SwiftShader"].iter().any(|s| who.contains(s)) && std::env::var_os("MONOLITH_SLAB_SOFT").is_none() { return Err(format!("no graphics card ({who})")); }
        let mut progs = HashMap::new();
        let own = if kind == Kind::Dunes { SAND } else { &[] };
        // (DUNES_DIR, tests only: the shaders as they are in a folder, tried without building it all again)
        #[cfg(test)] let own: Vec<(&str, Option<&str>, &str)> = own.iter().map(|x| { let f = |e: &str| std::env::var("DUNES_DIR").ok().and_then(|d| std::fs::read_to_string(format!("{d}/dunes-{}.{e}", match x.0 { "tile" => "grain", "dust" => "spray", n => n })).ok()).map(|t| &*t.leak()); (x.0, x.1.map(|t| f("vert").unwrap_or(t)), f("frag").unwrap_or(x.2)) }).collect();
        for (n, vert, frag) in own.iter().chain(SHADERS.iter().filter(|s| !own.iter().any(|o| o.0 == s.0))) {
            let (v, f) = (vert.map_or(QUAD.to_string(), |v| source("", v)), source(n, frag));
            let id = (gl.CreateProgram)();
            for (kind, text) in [(0x8B31, &v), (0x8B30, &f)] {
                let sh = (gl.CreateShader)(kind);
                let (p, len) = (text.as_ptr() as *const c_char, text.len() as c_int);
                (gl.ShaderSource)(sh, 1, &p, &len); (gl.CompileShader)(sh);
                let mut ok = 0; (gl.GetShaderiv)(sh, 0x8B81, &mut ok);
                if ok == 0 { let mut b = vec![0u8; 2000]; let mut k = 0; (gl.GetShaderInfoLog)(sh, 2000, &mut k, b.as_mut_ptr() as *mut c_char); return Err(format!("{n}: {}", String::from_utf8_lossy(&b[..k.max(0) as usize]))); }
                (gl.AttachShader)(id, sh); (gl.DeleteShader)(sh);
            }
            (gl.LinkProgram)(id);
            let mut ok = 0; (gl.GetProgramiv)(id, 0x8B82, &mut ok);
            if ok == 0 { let mut b = vec![0u8; 2000]; let mut k = 0; (gl.GetProgramInfoLog)(id, 2000, &mut k, b.as_mut_ptr() as *mut c_char); return Err(format!("{n}: {}", String::from_utf8_lossy(&b[..k.max(0) as usize]))); }
            let (block, size) = block(&f);
            progs.insert(*n, Prog { id, block, size });
        }
        let (mut ubo, mut none, mut flat) = (0, 0, 0);
        (gl.GenBuffers)(1, &mut ubo); (gl.GenVertexArrays)(1, &mut flat);
        (gl.GenTextures)(1, &mut none); (gl.BindTexture)(TEX, none);
        (gl.PixelStorei)(0x0CF5, 1);
        (gl.TexImage2D)(TEX, 0, 0x8058, 1, 1, 0, RGBA, U8, [0u8; 4].as_ptr() as *const c_void);
        for p in [0x2800, 0x2801] { (gl.TexParameteri)(TEX, p, 0x2601); }
        // (the login screen's grids: points in one long row, folded into bricks and specks by the shader. The
        // strips between two of them, which it draws to nothing, are left out here)
        let mesh = |cols: u32, rows: u32, each: u32| {
            let mut pts: Vec<f32> = Vec::with_capacity((cols * rows * 2) as usize);
            for y in 0..rows { for x in 0..cols { pts.extend([x as f32 / (cols - 1) as f32, y as f32 / (rows - 1) as f32]); } }
            let mut ix: Vec<u32> = Vec::new();
            for y in 0..rows - 1 { for x in (0..cols - 1).filter(|x| x % each != each - 1) { let a = y * cols + x; ix.extend([a, a + 1, a + cols, a + 1, a + cols + 1, a + cols]); } }
            let (mut vao, mut b) = (0, [0u32; 2]);
            (gl.GenVertexArrays)(1, &mut vao); (gl.BindVertexArray)(vao); (gl.GenBuffers)(2, b.as_mut_ptr());
            (gl.BindBuffer)(0x8892, b[0]); (gl.BufferData)(0x8892, (pts.len() * 4) as isize, pts.as_ptr() as *const c_void, 0x88E4);
            (gl.BindBuffer)(0x8893, b[1]); (gl.BufferData)(0x8893, (ix.len() * 4) as isize, ix.as_ptr() as *const c_void, 0x88E4);
            (gl.VertexAttribPointer)(1, 2, 0x1406, 0, 0, std::ptr::null()); (gl.EnableVertexAttribArray)(1);
            (gl.BindVertexArray)(0);
            Mesh { vao, n: ix.len() as i32 }
        };
        let (bricks, specks) = if kind == Kind::Dunes { (mesh(GRAINS.0 * GRAINS.1 * 4, 2, 4), mesh(SPRAY * 4, 2, 4)) } else { (mesh(GRID.0 * GRID.1 * 6, 4, 6), mesh(420 * 4, 2, 4)) };
        Ok(Card { kind, gl, progs, ubo, none, flat, bricks, specks })
    } }
    /// a picture to draw into: with the room light needs (`deep`), or plain
    unsafe fn pic(&self, w: i32, h: i32, deep: bool) -> Result<Pic, String> { unsafe {
        let g = &self.gl; let (w, h) = (w.max(2), h.max(2)); let mut p = Pic { tex: 0, fbo: 0, w, h };
        (g.GenTextures)(1, &mut p.tex); (g.BindTexture)(TEX, p.tex);
        if deep { (g.TexImage2D)(TEX, 0, 0x881A, w, h, 0, RGBA, 0x140B, std::ptr::null()); } else { (g.TexImage2D)(TEX, 0, 0x8058, w, h, 0, RGBA, U8, std::ptr::null()); }
        for k in [0x2800, 0x2801] { (g.TexParameteri)(TEX, k, 0x2601); }
        for k in [0x2802, 0x2803] { (g.TexParameteri)(TEX, k, 0x812F); }
        (g.GenFramebuffers)(1, &mut p.fbo); (g.BindFramebuffer)(FB, p.fbo); (g.FramebufferTexture2D)(FB, 0x8CE0, TEX, p.tex, 0);
        if (g.CheckFramebufferStatus)(FB) != 0x8CD5 { return Err(format!("no picture of {w}x{h} to draw into")); }
        Ok(p)
    } }
    unsafe fn drop_pic(&self, p: Pic) { unsafe { (self.gl.DeleteFramebuffers)(1, &p.fbo); (self.gl.DeleteTextures)(1, &p.tex); } }
    /// a picture from memory (B, G, R, A), its colours the right way round
    unsafe fn load(&self, w: i32, h: i32, data: &[u8], mips: bool) -> u32 { unsafe {
        let g = &self.gl; let mut t = 0;
        (g.GenTextures)(1, &mut t); (g.BindTexture)(TEX, t);
        (g.TexImage2D)(TEX, 0, 0x8058, w, h, 0, RGBA, U8, if data.len() >= (w * h * 4) as usize { data.as_ptr() as *const c_void } else { std::ptr::null() });
        (g.TexParameteri)(TEX, 0x8E42, 0x1905); (g.TexParameteri)(TEX, 0x8E44, 0x1903);
        (g.TexParameteri)(TEX, 0x2800, 0x2601); (g.TexParameteri)(TEX, 0x2801, if mips { 0x2703 } else { 0x2601 });
        for k in [0x2802, 0x2803] { (g.TexParameteri)(TEX, k, 0x812F); }
        if mips { (g.GenerateMipmap)(TEX); }
        t
    } }
    /// one shader over `to` (`mesh`: that shape instead of all of it), told `m` and shown `texs`
    unsafe fn draw(&self, name: &str, to: (u32, i32, i32), m: &HashMap<&'static str, Vec<f32>>, more: &[(&str, &[f32])], texs: &[u32], mesh: Option<&Mesh>) { unsafe {
        let (g, p) = (&self.gl, &self.progs[name]);
        let mut b = vec![0f32; p.size / 4];
        for (k, at, n) in &p.block {
            let v = more.iter().find(|x| x.0 == k).map(|x| x.1).or_else(|| m.get(k.as_str()).map(|v| v.as_slice()));
            match (v, k.as_str()) {
                (Some(v), _) => for i in 0..(*n).min(v.len()) { b[at / 4 + i] = v[i]; },
                (None, "qt_Opacity") => b[at / 4] = 1.0,
                // (an item's places to the picture's, its first row the top one)
                (None, "qt_Matrix") => if let Some(s) = m.get("size") { b[at / 4] = 2.0 / s[0]; b[at / 4 + 5] = 2.0 / s[1]; b[at / 4 + 10] = 1.0; b[at / 4 + 12] = -1.0; b[at / 4 + 13] = -1.0; b[at / 4 + 15] = 1.0; },
                _ => debug_assert!(false, "{name}: nobody says {k}"),
            }
        }
        (g.BindFramebuffer)(FB, to.0); (g.Viewport)(0, 0, to.1, to.2); (g.UseProgram)(p.id);
        (g.BindBuffer)(0x8A11, self.ubo); (g.BufferData)(0x8A11, p.size as isize, b.as_ptr() as *const c_void, 0x88E0); (g.BindBufferBase)(0x8A11, 0, self.ubo);
        for (i, t) in texs.iter().enumerate() { (g.ActiveTexture)(0x84C1 + i as u32); (g.BindTexture)(TEX, *t); }
        (g.ActiveTexture)(0x84C0);
        match mesh { Some(k) => { (g.BindVertexArray)(k.vao); (g.DrawElements)(4, k.n, 0x1405, std::ptr::null()); } None => { (g.BindVertexArray)(self.flat); (g.DrawArrays)(4, 0, 3); } }
    } }
}

/// when what hardly changes on the Dunes was drawn last (the land, the sky), and how it was looked at then
#[derive(Clone, Copy, Default)]
struct Kept { land: Option<(f32, [f32; 3])>, sky: Option<f32> }

/// a screen's pictures on their way to it: the sizes they're drawn at, and each one
struct Chain { w: i32, h: i32, pw: i32, ph: i32, stage: Pic, tiles: Option<(Pic, u32)>, down: Vec<Pic>, up: Vec<Pic>, rays: Pic, sky: Pic, land: Option<Pic>, base: Option<Pic>, kept: Kept, soft: Pic, face: Pic, raw: u32, over: u32, desk: u32 }
impl Chain {
    unsafe fn new(c: &Card, w: i32, h: i32, quality: f32, tiles: bool, desk: &[u8]) -> Result<Chain, String> { unsafe {
        // (never more than a 2K picture's points: the sea and the glow don't show the rest)
        let k = (if c.kind == Kind::Dunes { 3.8e6 } else { 2.6e6 } / (w * h) as f32).sqrt().min(1.0) * quality;
        let (pw, ph) = (((w as f32 * k).round() as i32).max(2), ((h as f32 * k).round() as i32).max(2));
        let g = &c.gl;
        let sky = c.pic(640, 256, true)?; (g.BindTexture)(TEX, sky.tex); (g.TexParameteri)(TEX, 0x2802, 0x2901);
        let face = c.pic(FACE.0 as i32, FACE.1 as i32, false)?; (g.BindTexture)(TEX, face.tex); (g.TexParameteri)(TEX, 0x2801, 0x2703); (g.GenerateMipmap)(TEX);
        let down = (1..=6).map(|n| c.pic(pw >> n, ph >> n, true)).collect::<Result<Vec<_>, _>>()?;
        let up = (1..=5).map(|n| c.pic(pw >> n, ph >> n, true)).collect::<Result<Vec<_>, _>>()?;
        let tiles = if tiles {
            let p = c.pic(pw, ph, true)?; let mut d = 0;
            (g.GenRenderbuffers)(1, &mut d); (g.BindRenderbuffer)(0x8D41, d); (g.RenderbufferStorage)(0x8D41, 0x81A6, pw, ph); (g.FramebufferRenderbuffer)(FB, 0x8D00, 0x8D41, d);
            if (g.CheckFramebufferStatus)(FB) != 0x8CD5 { return Err("no depth to draw with".into()); }
            Some((p, d))
        } else { None };
        Ok(Chain { w, h, pw, ph, stage: c.pic(pw, ph, true)?, tiles, rays: c.pic(pw >> 2, ph >> 2, true)?, down, up, sky, land: if c.kind == Kind::Dunes { Some(c.pic(LAND.0, LAND.1, true)?) } else { None }, base: if c.kind == Kind::Dunes { Some(c.pic(LAND.0, LAND.1, true)?) } else { None }, kept: Kept::default(), soft: c.pic(96, 216, false)?, face, raw: c.load(FACE.0 as i32, FACE.1 as i32, &[], true), over: c.load(w, h, &vec![0; (w * h * 4) as usize], false), desk: if desk.is_empty() { 0 } else { c.load(w, h, desk, false) } })
    } }
    unsafe fn free(self, c: &Card) { unsafe {
        for p in [self.stage, self.rays, self.sky, self.soft, self.face].into_iter().chain(self.land).chain(self.base).chain(self.down).chain(self.up) { c.drop_pic(p); }
        if let Some((p, d)) = self.tiles { c.drop_pic(p); (c.gl.DeleteRenderbuffers)(1, &d); }
        for t in [self.raw, self.over, self.desk] { if t != 0 { (c.gl.DeleteTextures)(1, &t); } }
    } }
    /// what's carved into the slab is another thing now
    unsafe fn carve(&self, c: &Card, data: &[u8]) { unsafe {
        let g = &c.gl;
        if data.len() < (FACE.0 * FACE.1 * 4) as usize { return; }
        (g.BindTexture)(TEX, self.raw); (g.TexSubImage2D)(TEX, 0, 0, 0, FACE.0 as i32, FACE.1 as i32, RGBA, U8, data.as_ptr() as *const c_void); (g.GenerateMipmap)(TEX);
        let m = HashMap::new();
        c.draw("soft", (self.soft.fbo, 96, 216), &m, &[("qt_Matrix", &[]), ("d", &[1.0 / 96.0, 1.0 / 216.0])], &[self.raw], None);
        c.draw("face", (self.face.fbo, self.face.w, self.face.h), &m, &[("qt_Matrix", &[])], &[self.raw, self.soft.tex], None);
        (g.BindTexture)(TEX, self.face.tex); (g.GenerateMipmap)(TEX);
    } }
    /// these places of what stands over the slab are new
    unsafe fn lay(&self, c: &Card, data: &[u8], rects: &[[i32; 4]]) { unsafe {
        let g = &c.gl;
        if data.len() < (self.w * self.h * 4) as usize { return; }
        (g.BindTexture)(TEX, self.over); (g.PixelStorei)(0x0CF2, self.w);
        for r in rects {
            let (x0, y0, x1, y1) = (r[0].clamp(0, self.w), r[1].clamp(0, self.h), (r[0].saturating_add(r[2])).clamp(0, self.w), (r[1].saturating_add(r[3])).clamp(0, self.h));
            if x1 <= x0 || y1 <= y0 { continue; }
            (g.TexSubImage2D)(TEX, 0, x0, y0, x1 - x0, y1 - y0, RGBA, U8, data.as_ptr().add(((y0 * self.w + x0) * 4) as usize) as *const c_void);
        }
        (g.PixelStorei)(0x0CF2, 0);
    } }
    /// the whole of it into `to`. `hole`: its gap is see-through
    unsafe fn frame(&mut self, c: &Card, life: &Life, to: u32) { unsafe {
        let g = &c.gl;
        let mut m = life.tell(self.pw as f32, self.ph as f32, self.ph as f32);
        let hole = life.mode != Mode::Stand;
        m.insert("hole", vec![hole as u8 as f32]);
        for k in [0x0B71, 0x0BE2, 0x0B44, 0x0C11] { (g.Disable)(k); }
        // (the dunes' sky drifts: twenty times a second is as good as always, unless something happens in it)
        let sky_stirs = c.kind == Kind::Slab || life.look.calm || life.spin > 0.004 || life.red > 0.01 || m["uLit"][0] < 1.0 || hole;
        if sky_stirs || self.kept.sky.is_none_or(|t| life.clock - t >= 0.045) {
            self.kept.sky = Some(life.clock);
            c.draw("sky", (self.sky.fbo, self.sky.w, self.sky.h), &m, &[], &[], None);
        }
        if let (Some(l), Some(b)) = (&self.land, &self.base) {
            // (the dunes crawl: less than a point of the screen in this time)
            let view = [m["tanf"][0], m["asp"][0], m["off"][0]];
            if self.kept.land.is_none_or(|(t, v)| life.look.calm || v != view || life.clock - t >= 0.064) {
                self.kept.land = Some((life.clock, view));
                c.draw("land", (b.fbo, b.w, b.h), &m, &[], &[], None);
            }
            c.draw("wave", (l.fbo, l.w, l.h), &m, &[], &[b.tex], None);
        }
        // (all in: what was on the screen is let go of)
        if !life.building() && let Some((p, d)) = self.tiles.take() { c.drop_pic(p); (g.DeleteRenderbuffers)(1, &d); }
        let through = m["through"][0] > 0.0 && !hole;
        if self.desk != 0 && self.tiles.is_none() && !through { (g.DeleteTextures)(1, &self.desk); self.desk = 0; }
        let desk = if self.desk == 0 { c.none } else { self.desk };
        let bricks = match &self.tiles {
            Some((p, _)) => {
                (g.BindFramebuffer)(FB, p.fbo); (g.ClearColor)(0.0, 0.0, 0.0, 0.0); (g.Clear)(0x4100); (g.Enable)(0x0B71); (g.DepthFunc)(0x0201);
                c.draw("tile", (p.fbo, self.pw, self.ph), &m, &[], &[desk], Some(&c.bricks));
                // (the finer sand that comes out of the pieces)
                if c.kind == Kind::Dunes { for lay in [1.0, 2.0] { c.draw("tile", (p.fbo, self.pw, self.ph), &m, &[("lay", &[lay])], &[desk], Some(&c.bricks)); } }
                if c.kind == Kind::Slab && m["uT"][0] > 0.6 { c.draw("tile", (p.fbo, self.pw, self.ph), &m, &[("mir", &[1.0])], &[desk], Some(&c.bricks)); }
                (g.Disable)(0x0B71);
                p.tex
            }
            None => c.none,
        };
        let st = (self.stage.fbo, self.pw, self.ph);
        // (through the gap when it's a real hole: nothing at all)
        c.draw("scene", st, &m, &[("tiles", &[self.tiles.is_some() as u8 as f32])], &[self.sky.tex, self.face.tex, if hole && life.mode == Mode::Open { c.none } else { desk }, bricks, self.land.map_or(c.none, |l| l.tex)], None);
        let lit = m["lit"][0] * (1.0 - soft(m["split"][0] * 1.4));
        if life.look.dust && !life.look.calm && lit > 0.0 {
            (g.Enable)(0x0BE2); (g.BlendFunc)(1, 1);
            // (light only: what says where the gap is stays)
            c.draw("dust", st, &m, &[("lit", &[lit])], &[], Some(&c.specks));
            (g.Disable)(0x0BE2);
        }
        c.draw("bright", (self.down[0].fbo, self.down[0].w, self.down[0].h), &m, &[], &[self.stage.tex], None);
        for i in 1..6 { let (a, b) = (self.down[i - 1], self.down[i]); c.draw("down", (b.fbo, b.w, b.h), &m, &[("d", &[1.0 / a.w as f32, 1.0 / a.h as f32])], &[a.tex], None); }
        for i in (0..5).rev() { let (small, own, b) = (if i == 4 { self.down[5] } else { self.up[i + 1] }, self.down[i], self.up[i]); c.draw("up", (b.fbo, b.w, b.h), &m, &[("d", &[1.0 / small.w as f32, 1.0 / small.h as f32]), ("k", &[0.62])], &[small.tex, own.tex], None); }
        c.draw("ray", (self.rays.fbo, self.rays.w, self.rays.h), &m, &[], &[self.down[1].tex], None);
        c.draw("end", (to, self.w, self.h), &m, &[], &[self.stage.tex, self.up[0].tex, self.rays.tex], None);
        if m["overK"][0] > 0.0 { (g.Enable)(0x0BE2); (g.BlendFunc)(1, 0x0303); c.draw("over", (to, self.w, self.h), &m, &[], &[self.over], None); (g.Disable)(0x0BE2); }
    } }
}

// ── memory the screen can take straight from the graphics card (libgbm) ──

macro_rules! lib { ($name:ident, $($n:ident: $sym:literal($($t:ty),*) $(-> $r:ty)?;)*) => {
    struct $name { _lib: Lib, $($n: unsafe extern "C" fn($($t),*) $(-> $r)?,)* }
    impl $name { unsafe fn load(files: &[&str]) -> Result<$name, String> { unsafe { let lib = Lib::open(files)?; Ok($name { $($n: sym(&lib, concat!($sym, "\0").as_bytes())?,)* _lib: lib }) } } }
} }
type P = *mut c_void;
lib! { Gbm,
    device: "gbm_create_device"(c_int) -> P;
    bo: "gbm_bo_create"(P, u32, u32, u32, u32) -> P;
    bo_mods: "gbm_bo_create_with_modifiers"(P, u32, u32, u32, *const u64, u32) -> P;
    modifier: "gbm_bo_get_modifier"(P) -> u64;
    planes: "gbm_bo_get_plane_count"(P) -> c_int;
    fd: "gbm_bo_get_fd_for_plane"(P, c_int) -> c_int;
    stride: "gbm_bo_get_stride_for_plane"(P, c_int) -> u32;
    offset: "gbm_bo_get_offset"(P, c_int) -> u32;
    drop: "gbm_bo_destroy"(P);
}
lib! { Egl,
    proc: "eglGetProcAddress"(*const c_char) -> P;
    display: "eglGetPlatformDisplay"(u32, P, *const isize) -> P;
    init: "eglInitialize"(P, *mut i32, *mut i32) -> u32;
    api: "eglBindAPI"(u32) -> u32;
    config: "eglChooseConfig"(P, *const i32, *mut P, i32, *mut i32) -> u32;
    context: "eglCreateContext"(P, P, P, *const i32) -> P;
    current: "eglMakeCurrent"(P, P, P, P) -> u32;
}
type MakeImage = unsafe extern "C" fn(P, P, u32, P, *const i32) -> P;
type DropImage = unsafe extern "C" fn(P, P) -> u32;

struct Seat { gbm: Gbm, dev: P, dpy: P, image: MakeImage, unimage: DropImage, _egl: Egl, _node: std::fs::File }
/// the cards' doors, the one the compositor draws on first
fn nodes(dev: u64) -> Vec<std::path::PathBuf> {
    let mut all: Vec<_> = std::fs::read_dir("/dev/dri").into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).collect();
    all.sort();
    let (maj, min) = (libc::major(dev as libc::dev_t), libc::minor(dev as libc::dev_t));
    // (the compositor names the card, or its door for drawing: the same device either way)
    let of = |p: &std::path::Path| { use std::os::unix::fs::MetadataExt; std::fs::metadata(p).map(|m| m.rdev()).ok() };
    let home = |ma: u32, mi: u32| std::fs::canonicalize(format!("/sys/dev/char/{ma}:{mi}/device")).ok();
    let want = home(maj as u32, min as u32);
    all.sort_by_key(|p| !(dev != 0 && of(p).is_some_and(|d| d == dev || want.is_some() && home(libc::major(d as libc::dev_t) as u32, libc::minor(d as libc::dev_t) as u32) == want)));
    all
}
impl Seat {
    unsafe fn open(dev: u64, kind: Kind) -> Result<(Seat, Card), String> { unsafe {
        let mut why = "no graphics card".to_string();
        for n in nodes(dev) {
            let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(&n) else { continue };
            match Seat::on(f, kind) { Ok(s) => return Ok(s), Err(e) => why = format!("{}: {e}", n.display()) }
        }
        Err(why)
    } }
    unsafe fn on(node: std::fs::File, kind: Kind) -> Result<(Seat, Card), String> { unsafe {
        let gbm = Gbm::load(&["libgbm.so.1", "libgbm.so"])?;
        let egl = Egl::load(&["libEGL.so.1", "libEGL.so"])?;
        let dev = (gbm.device)(node.as_raw_fd());
        if dev.is_null() { return Err("libgbm doesn't know it".into()); }
        let dpy = (egl.display)(0x31D7, dev, std::ptr::null());
        if dpy.is_null() || (egl.init)(dpy, std::ptr::null_mut(), std::ptr::null_mut()) == 0 { return Err("EGL doesn't open it".into()); }
        (egl.api)(0x30A0);
        let want = [0x3098, 3, 0x30FB, 1, 0x3038];
        let mut cx = (egl.context)(dpy, std::ptr::null_mut(), std::ptr::null_mut(), want.as_ptr());
        if cx.is_null() {
            let (mut cfg, mut n) = (std::ptr::null_mut(), 0);
            let ask = [0x3040, 0x40, 0x3033, 0, 0x3038];
            if (egl.config)(dpy, ask.as_ptr(), &mut cfg, 1, &mut n) != 0 && n > 0 { cx = (egl.context)(dpy, cfg, std::ptr::null_mut(), want.as_ptr()); }
        }
        if cx.is_null() || (egl.current)(dpy, std::ptr::null_mut(), std::ptr::null_mut(), cx) == 0 { return Err("no OpenGL ES 3.1".into()); }
        let (a, b) = ((egl.proc)(c"eglCreateImageKHR".as_ptr()), (egl.proc)(c"eglDestroyImageKHR".as_ptr()));
        if a.is_null() || b.is_null() { return Err("no eglCreateImageKHR".into()); }
        let card = Card::new(kind, egl.proc)?;
        Ok((Seat { gbm, dev, dpy, image: std::mem::transmute::<P, MakeImage>(a), unimage: std::mem::transmute::<P, DropImage>(b), _egl: egl, _node: node }, card))
    } }
}
/// a place for a picture, which the screen takes as it is
struct Place { bo: P, img: P, pic: Pic, busy: bool }
impl Seat {
    unsafe fn place(&self, c: &Card, w: u32, h: u32, mods: &[u64]) -> Result<(Place, u64, Vec<(u32, u32)>, Vec<OwnedFd>), String> { unsafe {
        let g = &self.gbm;
        let named: Vec<u64> = mods.iter().copied().filter(|m| *m != NO_MOD).collect();
        let mut bo = if named.is_empty() { std::ptr::null_mut() } else { (g.bo_mods)(self.dev, w, h, AR24, named.as_ptr(), named.len() as u32) };
        let plain = bo.is_null();
        if plain { bo = (g.bo)(self.dev, w, h, AR24, 4); }
        if bo.is_null() { return Err("no memory for its pictures".into()); }
        let (n, modifier) = ((g.planes)(bo).clamp(1, 4), if plain { NO_MOD } else { (g.modifier)(bo) });
        let (mut planes, mut fds) = (Vec::new(), Vec::new());
        let mut at: Vec<i32> = vec![0x3057, w as i32, 0x3056, h as i32, 0x3271, AR24 as i32];
        for i in 0..n {
            let fd = (g.fd)(bo, i);
            if fd < 0 { (g.drop)(bo); return Err("its pictures can't be shared".into()); }
            let (off, st) = ((g.offset)(bo, i), (g.stride)(bo, i));
            let (k, m) = ([0x3272, 0x3275, 0x3278, 0x3440][i as usize], [0x3443, 0x3445, 0x3447, 0x3449][i as usize]);
            at.extend([k, fd, k + 1, off as i32, k + 2, st as i32]);
            if modifier != NO_MOD { at.extend([m, modifier as u32 as i32, m + 1, (modifier >> 32) as i32]); }
            planes.push((off, st)); fds.push(OwnedFd::from_raw_fd(fd));
        }
        at.push(0x3038);
        let img = (self.image)(self.dpy, std::ptr::null_mut(), 0x3270, std::ptr::null_mut(), at.as_ptr());
        if img.is_null() { (g.drop)(bo); return Err("its pictures can't be drawn into".into()); }
        let gl = &c.gl; let mut pic = Pic { tex: 0, fbo: 0, w: w as i32, h: h as i32 };
        (gl.GenTextures)(1, &mut pic.tex); (gl.BindTexture)(TEX, pic.tex); (gl.EGLImageTargetTexture2DOES)(TEX, img);
        (gl.GenFramebuffers)(1, &mut pic.fbo); (gl.BindFramebuffer)(FB, pic.fbo); (gl.FramebufferTexture2D)(FB, 0x8CE0, TEX, pic.tex, 0);
        let p = Place { bo, img, pic, busy: false };
        if (gl.CheckFramebufferStatus)(FB) != 0x8CD5 { self.leave(c, p); return Err("its pictures can't be drawn into".into()); }
        Ok((p, modifier, planes, fds))
    } }
    unsafe fn leave(&self, c: &Card, p: Place) { unsafe { c.drop_pic(p.pic); (self.unimage)(self.dpy, p.img); (self.gbm.drop)(p.bo); } }
}

// ── the process ──

struct Screen { w: u32, h: u32, life: Life, chain: Chain, places: Vec<Place>, over: Shared, face: Shared, last: std::time::Instant, first: bool, pace: Pace }
/// how long its pictures take: too long, and they're drawn smaller; far too long even so, and there are none
#[derive(Default)]
struct Pace { n: u32, sum: f32, quality: f32 }
impl Pace {
    /// None: as it is; a smaller one's size, 0: it can't be drawn here
    fn say(&mut self, ms: f32) -> Option<f32> {
        self.n += 1;
        // (the first ones: everything is being made)
        if self.n < 6 { return None; }
        self.sum += ms;
        if self.n < 26 { return None; }
        let avg = self.sum / 20.0; (self.n, self.sum) = (6, 0.0);
        if avg > 90.0 && self.quality < 0.4 { return Some(0.0); }
        if avg > 13.0 && self.quality > 0.35 { self.quality *= if avg > 40.0 { 0.55 } else { 0.78 }; return Some(self.quality); }
        None
    }
}
fn asleep() -> f64 {
    let t = |c| unsafe { let mut t: libc::timespec = std::mem::zeroed(); libc::clock_gettime(c, &mut t); t.tv_sec as f64 + t.tv_nsec as f64 / 1e9 };
    #[cfg(target_os = "linux")] { t(libc::CLOCK_BOOTTIME) - t(libc::CLOCK_MONOTONIC) }
    #[cfg(not(target_os = "linux"))] { let _ = t; 0.0 }
}
/// `monolith-bar slab`: its end of the line is its standard input
pub fn main() -> i32 {
    unsafe {
        #[cfg(target_os = "linux")] libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
        let sock = libc::STDIN_FILENO;
        let why = match run(sock) { Ok(()) => return 0, Err(e) => e };
        eprintln!("slab: {why}");
        let _ = send(sock, &Said::Fail { why }, &[]);
        2
    }
}
unsafe fn run(sock: RawFd) -> Result<(), String> { unsafe {
    let gone = |e: std::io::Error| format!("the lock screen is gone ({e})");
    let mut seat: Option<(Seat, Card)> = None;
    let mut screens: HashMap<usize, Screen> = HashMap::new();
    let slept = asleep();
    // (MONOLITH_BAR_PROFILE: how long a picture takes, once a second)
    let (said, mut told) = (std::env::var_os("MONOLITH_BAR_PROFILE").is_some(), (0u32, 0.0f32, 0.0f32, std::time::Instant::now()));
    loop {
        let mut p = libc::pollfd { fd: sock, events: libc::POLLIN, revents: 0 };
        if libc::poll(&mut p, 1, -1) < 0 { continue; }
        let Some((m, fds)) = recv::<Tell>(sock).map_err(gone)? else { continue };
        match m {
            Tell::Screen { i, w, h, look, mods, dev } => {
                let mut fds = fds.into_iter();
                let (Some(a), Some(b), Some(d)) = (fds.next(), fds.next(), fds.next()) else { return Err("a screen without its files".into()) };
                if w == 0 || h == 0 || w > 16384 || h > 16384 { return Err("a screen of no size".into()); }
                let bytes = w as usize * h as usize * 4;
                let bad = |e: std::io::Error| format!("its files can't be read ({e})");
                let (over, face, desk) = (Shared::map(&a, bytes).map_err(bad)?, Shared::map(&b, (FACE.0 * FACE.1 * 4) as usize).map_err(bad)?, Shared::map(&d, bytes).map_err(bad)?);
                if seat.is_none() { seat = Some(Seat::open(dev, look.kind)?); }
                let Some((st, c)) = &seat else { continue };
                if let Some(s) = screens.remove(&i) { for p in s.places { st.leave(c, p); } s.chain.free(c); }
                let chain = Chain::new(c, w as i32, h as i32, 1.0, look.tiles && !look.calm, desk.data())?;
                chain.carve(c, face.data());
                let mut places = Vec::new();
                for n in 0..3 {
                    let (p, modifier, planes, files) = st.place(c, w, h, &mods)?;
                    let raw: Vec<RawFd> = files.iter().map(|f| f.as_raw_fd()).collect();
                    send(sock, &Said::Buf { i, b: n, w, h, code: AR24, modifier, planes }, &raw).map_err(gone)?;
                    places.push(p);
                }
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos()) ^ (i as u32) << 9;
                screens.insert(i, Screen { w, h, life: Life::new(look, seed), chain, places, over, face, last: std::time::Instant::now(), first: true, pace: Pace { quality: 1.0, ..Default::default() } });
            }
            Tell::Free { i, b } => if let Some(p) = screens.get_mut(&i).and_then(|s| s.places.get_mut(b)) { p.busy = false; },
            Tell::Look { i, look } => if let Some(s) = screens.get_mut(&i) { s.life.look = Look { tiles: s.life.look.tiles, ..look }; },
            Tell::Gone { i } => if let (Some((st, c)), Some(s)) = (&seat, screens.remove(&i)) { for p in s.places { st.leave(c, p); } s.chain.free(c); },
            Tell::Go { i, now, over, face } => {
                let (Some((_, c)), Some(s)) = (&seat, screens.get_mut(&i)) else { continue };
                // (asleep meanwhile: some cards forget their pictures then. The lock screen starts another)
                if asleep() - slept > 1.0 && { let v = (c.gl.GetString)(0x1F00); !v.is_null() && std::ffi::CStr::from_ptr(v).to_string_lossy().contains("NVIDIA") } { return Err("again: the computer slept".into()); }
                if face { s.chain.carve(c, s.face.data()); }
                if !over.is_empty() { s.chain.lay(c, s.over.data(), &over); }
                // (every place still on the screen: the next time it asks)
                let Some(b) = s.places.iter().position(|p| !p.busy) else { send(sock, &Said::Ready { i, b: usize::MAX, wait: Some(4), done: false }, &[]).map_err(gone)?; continue };
                let dt = if s.first { 0.0 } else { s.last.elapsed().as_secs_f32() };
                let began = std::time::Instant::now();
                (s.first, s.last) = (false, began);
                // (never a leap: after a pause it goes on from where it was)
                let slow = if s.life.mode != Mode::Stand || now.out || s.life.t < 5.0 { s.life.look.slow.max(0.1) } else { 1.0 };
                s.life.step(dt.min(0.05) / slow, &now);
                s.chain.frame(c, &s.life, s.places[b].pic.fbo);
                (c.gl.Finish)();
                let ms = began.elapsed().as_secs_f32() * 1000.0;
                if said { told.0 += 1; told.1 += ms; told.2 = told.2.max(ms); if told.3.elapsed().as_secs() >= 1 { eprintln!("slab: drew {} at {:.2} of the size, {:.2} ms each, {:.2} at most", told.0, s.pace.quality, told.1 / told.0 as f32, told.2); told = (0, 0.0, 0.0, std::time::Instant::now()); } }
                let err = (c.gl.GetError)();
                if err != 0 && err != 0x0501 { return Err(format!("the graphics card says {err:#x}")); }
                s.places[b].busy = true;
                send(sock, &Said::Ready { i, b, wait: s.life.wait(4.0), done: s.life.done() }, &[]).map_err(gone)?;
                if !s.life.look.calm && s.life.mode == Mode::Stand && let Some(q) = s.pace.say(ms) {
                    if q == 0.0 { return Err("far too slow here".into()); }
                    let keep = (std::mem::take(&mut s.chain.desk), s.chain.tiles.is_some());
                    let mut next = Chain::new(c, s.w as i32, s.h as i32, q, keep.1, &[])?;
                    next.desk = keep.0;
                    next.carve(c, s.face.data()); next.lay(c, s.over.data(), &[[0, 0, s.w as i32, s.h as i32]]);
                    std::mem::replace(&mut s.chain, next).free(c);
                }
            }
        }
    }
} }

/// its colours, as light: an odd sunset, or round your accent (greys from a grey one)
pub fn colours(sunset: bool, accent: (u8, u8, u8)) -> [V3; 3] {
    let lin = |h: f32, s: f32, l: f32| {
        let f = |n: f32| { let k = (n + h.rem_euclid(1.0) * 12.0) % 12.0; (l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)).max(0.0).powf(2.2) };
        [f(0.0), f(8.0), f(4.0)]
    };
    if sunset { return [lin(0.915, 0.95, 0.70), lin(0.745, 0.92, 0.63), lin(0.655, 0.78, 0.44)]; }
    let (r, g, b) = (accent.0 as f32 / 255.0, accent.1 as f32 / 255.0, accent.2 as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (d, l) = (hi - lo, (hi + lo) / 2.0);
    let s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-3) };
    if s < 0.08 { return [lin(0.0, 0.0, 0.84), lin(0.0, 0.0, 0.60), lin(0.0, 0.0, 0.36)]; }
    let h = if hi == r { ((g - b) / d).rem_euclid(6.0) } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 } / 6.0;
    [lin(h, 0.82, 0.68), lin(h - 0.12, 0.8, 0.60), lin(h - 0.22, 0.6, 0.44)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the lock screen's shaders are the login screen's
    #[test]
    fn the_same_shaders_as_the_login_screens() {
        for d in ["slab", "dunes"] {
            let there = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sddm").join(d);
            if !there.is_dir() { return; }
            for f in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(d)).unwrap().flatten() {
                assert!(std::fs::read(f.path()).unwrap() == std::fs::read(there.join(f.file_name())).unwrap(), "{:?} isn't sddm/{d}'s: copy it over", f.file_name());
            }
        }
        // (and what a lock screen needs besides did find its place)
        let end = source("end", SHADERS.iter().find(|s| s.0 == "end").unwrap().2);
        assert!(end.contains("float hole;") && end.contains("hole>.5?"));
    }
    #[test]
    fn numbers_lie_where_the_card_looks_for_them() {
        let (b, size) = block("uniform buf {\n mat4 m;\n float a;\n vec3 v, w; // three\n float k;\n vec2 d;\n};");
        assert_eq!(b, vec![("m".into(), 0, 16), ("a".into(), 64, 1), ("v".into(), 80, 3), ("w".into(), 96, 3), ("k".into(), 108, 1), ("d".into(), 112, 2)]);
        assert_eq!(size, 128);
    }
    #[test]
    fn messages_and_files_cross() {
        let mut s = [0; 2];
        unsafe { assert_eq!(libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, s.as_mut_ptr()), 0); }
        let (mut a, fd) = Shared::new(64).unwrap(); a.data_mut()[5] = 9;
        send(s[0], &Tell::Go { i: 1, now: Now { typed: 3, ..Default::default() }, over: vec![[1, 2, 3, 4]], face: true }, &[fd.as_raw_fd()]).unwrap();
        let (m, f) = recv::<Tell>(s[1]).unwrap().unwrap();
        assert!(matches!(m, Tell::Go { i: 1, now: Now { typed: 3, .. }, face: true, .. }));
        assert_eq!(Shared::map(&f[0], 64).unwrap().data()[5], 9);
        // (a file shorter than it's said to be isn't read past its end)
        assert!(Shared::map(&f[0], 65).is_err());
        assert!(recv::<Tell>(s[1]).unwrap().is_none());
        unsafe { libc::close(s[0]); }
        assert!(recv::<Tell>(s[1]).is_err());
        unsafe { libc::close(s[1]); }
    }
    /// it opens only once it stands; before that it goes at once; still, there's nothing to wait for
    #[test]
    fn it_always_ends() {
        let look = |tiles, calm| Look { kind: Kind::Slab, stars: true, logo: std::env::var("DUNES_LOGO").map_or(true, |v| v != "0"), mono: std::env::var_os("DUNES_MONO").is_some(), c: colours(true, (0, 0, 0)), tiles, dust: true, calm, size: 1.0, x: 0.0, y: 0.0, slow: 1.0 };
        for (kind, (tiles, calm, stand, want)) in [Kind::Slab, Kind::Dunes].into_iter().flat_map(|k| [(true, false, 8.0, Mode::Open), (true, false, 1.0, Mode::Fade), (false, false, 2.0, Mode::Open), (true, true, 1.0, Mode::Fade)].map(|c| (k, c))) {
            let mut l = Life::new(Look { kind, ..look(tiles, calm) }, 5);
            let mut n = Now::default();
            for _ in 0..(stand * 60.0) as u32 { l.step(1.0 / 60.0, &n); assert!(!l.done()); }
            n.out = true;
            let mut k = 0;
            while { l.step(1.0 / 60.0, &n); !l.done() } { k += 1; assert!(k < 120); }
            assert_eq!(l.mode, want);
            for v in l.tell(1920.0, 1080.0, 1080.0).values().flatten() { assert!(v.is_finite()); }
        }
    }
    /// how long the shell itself is held up by a face and by the sketches in Settings
    #[test]
    #[ignore]
    fn face_times() {
        let mut p = crate::draw::Painter::new();
        let mut face = vec![0u8; (FACE.0 * FACE.1 * 4) as usize];
        for slab in [false, true] { for round in 0..2 { let b = std::time::Instant::now(); crate::lockdesign::face_sample(&mut p, &mut face, slab); println!("face slab={slab} {round}: {:.1} ms", b.elapsed().as_secs_f32() * 1000.0); } }
        for (w, h) in [(620usize, 349usize), (1240, 698), (2560, 1440)] { let mut b = vec![0u8; w * h * 4]; let t = std::time::Instant::now(); crate::lockdesign::desert(&mut b, w, h, colours(true, (0, 0, 0)), true, None); println!("desert {w}x{h}: {:.1} ms", t.elapsed().as_secs_f32() * 1000.0); }
    }
    /// SLAB_PNG=dir: it drawn at moments of its life, on this computer's graphics card, no screen needed
    #[test]
    #[ignore]
    fn slab_pictures() {
        let Some(dir) = std::env::var_os("SLAB_PNG").map(std::path::PathBuf::from) else { return };
        let (w, h) = std::env::var("SLAB_SIZE").ok().and_then(|v| v.split_once('x').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((1600i32, 900i32));
        unsafe {
            let kind = if std::env::var_os("DUNES").is_some() { Kind::Dunes } else { Kind::Slab };
            let (_seat, c) = Seat::open(0, kind).unwrap();
            let bytes = (w * h * 4) as usize;
            // (what the screen shows: a picture of squares; the face: 12 47 in blocks)
            let desk: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| { let k = (x / 80 + y / 80) % 2; [40 + k as u8 * 60, 90, (x * 255 / w) as u8, 255] })).collect();
            let mut face = vec![0u8; (FACE.0 * FACE.1 * 4) as usize];
            for p in face.chunks_exact_mut(4) { p[3] = 255; }
            for (x0, y0, x1, y1, c) in [(140, 220, 200, 600, 2), (300, 220, 620, 280, 2), (560, 280, 620, 600, 2), (140, 720, 620, 780, 2), (360, 780, 420, 1080, 2), (330, 1448, 345, 1524, 1), (370, 1448, 385, 1524, 1), (410, 1448, 425, 1524, 1)] { for y in y0..y1 { for x in x0..x1 { face[((y * FACE.0 as usize + x) * 4) + c] = 255; } } }
            if kind == Kind::Dunes { crate::lockdesign::face_sample(&mut crate::draw::Painter::new(), &mut face, std::env::var_os("DUNES_MONO").is_some()); }
            let mut over = vec![0u8; bytes];
            for y in 840..870 { for x in 40..200 { let i = (y * w as usize + x) * 4; over[i..i + 4].copy_from_slice(&[90, 30, 60, 200]); } }
            let look = Look { kind, stars: true, logo: std::env::var("DUNES_LOGO").map_or(true, |v| v != "0"), mono: std::env::var_os("DUNES_MONO").is_some(), c: colours(true, (0, 0, 0)), tiles: true, dust: true, calm: false, size: 1.0, x: 0.0, y: 0.0, slow: 1.0 };
            let shoot = |name: &str, look: Look, until: &[(f32, &str)], out: Option<f32>, wrong: Option<f32>| {
                let mut life = Life::new(look.clone(), 77);
                let mut ch = Chain::new(&c, w, h, 1.0, look.tiles && !look.calm, &desk).unwrap();
                ch.carve(&c, &face); ch.lay(&c, &over, &[[0, 0, w, h]]);
                let to = c.pic(w, h, false).unwrap();
                let mut t = 0.0f32; let mut n = Now::default();
                // (SLAB_BENCH: what a picture costs, many in a row, as it stands there)
                if std::env::var_os("SLAB_BENCH").is_some() {
                    while t < 7.3 { life.step(1.0 / 60.0, &n); t += 1.0 / 60.0; }
                    for round in 0..3 {
                        let b = std::time::Instant::now();
                        for _ in 0..200 { life.step(1.0 / 60.0, &n); ch.frame(&c, &life, to.fbo); }
                        (c.gl.Finish)();
                        if round > 0 { print!("{:.3} ", b.elapsed().as_secs_f32() * 5.0); }
                    }
                    println!("ms a picture"); c.drop_pic(to); ch.free(&c); return;
                }
                for (at, tag) in until {
                    while t < *at { if out.is_some_and(|o| t >= o) { n.out = true; } if wrong.is_some_and(|o| t >= o) { n.wrong = 1; } life.step(1.0 / 60.0, &n); t += 1.0 / 60.0; }
                    let b = std::time::Instant::now();
                    ch.frame(&c, &life, to.fbo); (c.gl.Finish)();
                    println!("{name} {tag}: {:.2} ms, gl {:#x}", b.elapsed().as_secs_f32() * 1000.0, (c.gl.GetError)());
                    let mut px = tiny_skia::Pixmap::new(w as u32, h as u32).unwrap();
                    (c.gl.BindFramebuffer)(FB, to.fbo); (c.gl.ReadPixels)(0, 0, w, h, RGBA, U8, px.data_mut().as_mut_ptr() as *mut c_void);
                    px.save_png(dir.join(format!("{name}-{tag}.png"))).unwrap();
                }
                c.drop_pic(to); ch.free(&c);
            };
            // (DUNES=a word: one part of it alone)
            if kind == Kind::Dunes {
                let only = std::env::var("DUNES").unwrap_or_default();
                let on = |w: &str| only.len() < 2 || only == w;
                if on("stand") { shoot("stand", look.clone(), &[(7.3, "1"), (9.1, "2")], None, None); }
                if on("in") { shoot("in", look.clone(), &[(0.3, "0"), (0.9, "1"), (1.4, "2"), (2.0, "3"), (2.7, "4"), (3.62, "5"), (3.8, "6")], None, None); }
                if on("out") { shoot("out", look.clone(), &[(6.25, "1"), (6.5, "2"), (6.7, "3"), (6.95, "4"), (7.15, "5")], Some(6.0), None); }
                if on("red") { shoot("red", look.clone(), &[(6.3, "1"), (6.7, "2")], None, Some(6.0)); }
                if on("own") { shoot("own", Look { c: colours(false, (90, 200, 160)), tiles: false, size: 0.8, x: -0.2, y: 0.1, ..look.clone() }, &[(4.0, "2")], None, None); }
                if on("still") { shoot("still", Look { calm: true, ..look }, &[(0.1, "1")], None, None); }
                return;
            }
            shoot("in", look.clone(), &[(0.05, "0"), (0.9, "1"), (1.9, "2"), (3.0, "3"), (6.0, "4")], None, None);
            shoot("out", look.clone(), &[(6.3, "1"), (6.65, "2"), (6.9, "3"), (7.2, "4")], Some(6.0), None);
            shoot("red", look.clone(), &[(6.3, "1")], None, Some(6.0));
            shoot("early", look.clone(), &[(1.65, "1")], Some(1.5), None);
            shoot("own", Look { c: colours(false, (90, 200, 160)), tiles: false, size: 0.8, x: -0.2, y: 0.1, ..look.clone() }, &[(0.3, "1"), (4.0, "2")], None, None);
            shoot("still", Look { calm: true, ..look }, &[(0.1, "1")], None, None);
        }
    }
}
