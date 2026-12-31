//! The lock screen: the compositor's secure lock (ext-session-lock: nothing else can show or take
//! input until it's unlocked), your wallpaper blurred and darkened behind a clock and a password
//! field, the password checked by PAM (the "monolith" service, as the shell's lock screen) on a
//! thread of its own. Everything it holds goes when it unlocks.

use std::path::PathBuf;

use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;

/// your login name, from who this process really runs as ($USER can be someone else's: a session
/// started through su keeps it, and that user's password would have unlocked your screen)
pub fn user() -> String {
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() { return String::new(); }
        std::ffi::CStr::from_ptr((*pw).pw_name).to_string_lossy().to_string()
    }
}

/// the PAM service: Monolith's own ("monolith", made by the installer), else the system's login
/// (without one PAM refused every password and the screen could never be unlocked)
#[cfg(not(target_os = "openbsd"))]
fn service() -> &'static str {
    // (FreeBSD: not its "login", whose first rule is pam_self: "you are the account you ask
    // for" passes whoever asks about themselves, so any password unlocked the screen. "system"
    // is the password alone)
    let other = if cfg!(target_os = "freebsd") { "system" } else { "login" };
    if ["/etc/pam.d/monolith", "/usr/lib/pam.d/monolith", "/usr/etc/pam.d/monolith"].iter().any(|p| std::path::Path::new(p).is_file()) { "monolith" } else { other }
}

/// libpam, called directly: the four calls the lock needs. (A binding crate generated these at build
/// time with libclang, which made clang a build requirement everywhere, and hours of building on
/// Gentoo.) The structs and numbers are Linux-PAM's <security/_pam_types.h>, a stable ABI.
#[cfg(not(target_os = "openbsd"))]
mod pam {
    use libc::{c_char, c_int, c_void};
    pub const SUCCESS: c_int = 0;
    pub const BUF_ERR: c_int = 5;
    pub const CONV_ERR: c_int = 19;
    pub const PROMPT_ECHO_OFF: c_int = 1;
    pub const PROMPT_ECHO_ON: c_int = 2;
    #[repr(C)]
    pub struct Message { pub style: c_int, pub msg: *const c_char }
    #[repr(C)]
    pub struct Response { pub resp: *mut c_char, pub retcode: c_int }
    pub type ConvFn = extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int;
    #[repr(C)]
    pub struct Conv { pub conv: Option<ConvFn>, pub appdata: *mut c_void }
    #[link(name = "pam")]
    unsafe extern "C" {
        pub fn pam_start(service: *const c_char, user: *const c_char, conv: *const Conv, handle: *mut *mut c_void) -> c_int;
        pub fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
        pub fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
        pub fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    }
}

/// what PAM's questions are answered with: the name for a shown prompt, the password for a hidden one
#[cfg(not(target_os = "openbsd"))]
struct Answers { user: std::ffi::CString, password: std::ffi::CString }

/// PAM's conversation: one answer per message, in memory PAM frees (malloc'd); notices get none
#[cfg(not(target_os = "openbsd"))]
extern "C" fn converse(n: libc::c_int, msgs: *mut *const pam::Message, out: *mut *mut pam::Response, data: *mut libc::c_void) -> libc::c_int {
    if n <= 0 || msgs.is_null() || out.is_null() || data.is_null() { return pam::CONV_ERR; }
    unsafe {
        let a = &*(data as *const Answers);
        let rs = libc::calloc(n as usize, std::mem::size_of::<pam::Response>()) as *mut pam::Response;
        if rs.is_null() { return pam::BUF_ERR; }
        for i in 0..n as usize {
            // (Linux-PAM: an array of pointers to the messages)
            let m = *msgs.add(i);
            if m.is_null() { continue; }
            let answer = match (*m).style {
                pam::PROMPT_ECHO_OFF => Some(&a.password),
                pam::PROMPT_ECHO_ON => Some(&a.user),
                _ => None,
            };
            if let Some(t) = answer {
                let d = libc::strdup(t.as_ptr());
                if d.is_null() {
                    for k in 0..i { let r = (*rs.add(k)).resp; if !r.is_null() { libc::free(r as *mut libc::c_void); } }
                    libc::free(rs as *mut libc::c_void);
                    return pam::BUF_ERR;
                }
                (*rs.add(i)).resp = d;
            }
        }
        *out = rs;
    }
    pam::SUCCESS
}

/// the password right? (blocking: call it off the main thread)
pub fn check(user: &str, password: &str) -> bool {
    #[cfg(feature = "locktest")]
    { let _ = user; std::thread::sleep(std::time::Duration::from_millis(400)); return password == "letmein"; }
    #[cfg(not(feature = "locktest"))]
    check_pam(user, password)
}

#[cfg_attr(feature = "locktest", allow(dead_code))]
#[cfg(not(target_os = "openbsd"))]
fn check_pam(user: &str, password: &str) -> bool {
    if user.is_empty() { return false; }
    // (FreeBSD: PAM checks a password only as root, the hashes being root's: the helper does)
    #[cfg(target_os = "freebsd")]
    if let Some(ok) = check_helper(password) { return ok; }
    let (Ok(service), Ok(u), Ok(pw)) = (std::ffi::CString::new(service()), std::ffi::CString::new(user), std::ffi::CString::new(password)) else { return false };
    let answers = Answers { user: u.clone(), password: pw };
    let conv = pam::Conv { conv: Some(converse), appdata: &answers as *const Answers as *mut libc::c_void };
    let mut handle: *mut libc::c_void = std::ptr::null_mut();
    let ok = unsafe {
        if pam::pam_start(service.as_ptr(), u.as_ptr(), &conv, &mut handle) != pam::SUCCESS || handle.is_null() { return false; }
        let mut r = pam::pam_authenticate(handle, 0);
        if r == pam::SUCCESS { r = pam::pam_acct_mgmt(handle, 0); }
        pam::pam_end(handle, r);
        r == pam::SUCCESS
    };
    // (our copy of the password, wiped)
    let mut bytes = answers.password.into_bytes();
    for b in bytes.iter_mut() { unsafe { std::ptr::write_volatile(b, 0) }; }
    ok
}

/// OpenBSD: BSD Auth (auth_userokay) answers, and only a program of the "auth" group may ask it
/// (its login scripts are that group's). The shell isn't one: monolith-auth is, a few lines of C the
/// installer builds and makes set-group-ID auth. It is handed the password on its input and checks
/// it for the user who runs it, never a name it's given (so it can't be used to try passwords on
/// someone else's account); its exit status is the answer
/// (FreeBSD: the same helper, set-user-ID root there, PAM's answer; see native/freebsd)
#[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
const AUTH_HELPERS: [&str; 2] = ["/usr/local/libexec/monolith-auth", "/usr/libexec/monolith-auth"];

#[cfg_attr(feature = "locktest", allow(dead_code))]
#[cfg(target_os = "openbsd")]
fn check_pam(user: &str, password: &str) -> bool {
    if user.is_empty() { return false; }
    check_helper(password).unwrap_or_else(|| {
        eprintln!("lock: no monolith-auth helper ({}): the password can't be checked; run the installer again", AUTH_HELPERS[0]);
        false
    })
}

/// the helper's answer; None without one
#[cfg_attr(feature = "locktest", allow(dead_code))]
#[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
fn check_helper(password: &str) -> Option<bool> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let helper = AUTH_HELPERS.iter().find(|p| std::path::Path::new(p).is_file())?;
    let Ok(mut c) = Command::new(helper).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return Some(false) };
    let mut pw = password.as_bytes().to_vec();
    pw.push(b'\n');
    let wrote = c.stdin.take().is_some_and(|mut i| i.write_all(&pw).is_ok());
    for b in pw.iter_mut() { unsafe { std::ptr::write_volatile(b, 0) }; }
    let ok = c.wait().is_ok_and(|s| s.success());
    Some(wrote && ok)
}

/// a few passes of a box blur over a small picture, across then down (any channel order)
pub(crate) fn blur(px: &mut [u8], w: usize, h: usize, r: usize, passes: usize) {
    let mut tmp = vec![0u8; px.len()];
    for _ in 0..passes {
        for y in 0..h { for x in 0..w { for c in 0..4 {
            let (lo, hi) = (x.saturating_sub(r), (x + r).min(w - 1));
            let sum: u32 = (lo..=hi).map(|k| px[(y * w + k) * 4 + c] as u32).sum();
            tmp[(y * w + x) * 4 + c] = (sum / (hi - lo + 1) as u32) as u8;
        } } }
        for y in 0..h { for x in 0..w { for c in 0..4 {
            let (lo, hi) = (y.saturating_sub(r), (y + r).min(h - 1));
            let sum: u32 = (lo..=hi).map(|k| tmp[(k * w + x) * 4 + c] as u32).sum();
            px[(y * w + x) * 4 + c] = (sum / (hi - lo + 1) as u32) as u8;
        } } }
    }
}

/// the backdrop for a monitor `w` x `h` as the shell's lock has it: the wallpaper blurred (small,
/// blurred, drawn back at full size), a touch darker, under a shade that deepens downwards
pub fn backdrop(path: Option<&PathBuf>, w: u32, h: u32, frame: (u8, u8, u8)) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let (sw, sh) = ((w / 10).max(8), (h / 10).max(8));
    let small = path.and_then(|p| crate::wall::render_big(p, sw, sh));
    match small {
        Some(mut px) => {
            blur(&mut px, sw as usize, sh as usize, 3, 2);
            for p in px.chunks_exact_mut(4) { for c in 0..3 { p[c] = p[c].saturating_sub(20); } p[3] = 255; }
            let src = Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(sw, sh)?)?;
            let (kx, ky) = (w as f32 / sw as f32, h as f32 / sh as f32);
            out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(kx, ky), None);
        }
        None => out.fill(crate::draw::c(12, 12, 14, 255)),
    }
    // (the shade: the frame colour, a quarter at the top, a third at 60 %, four fifths at the bottom)
    let data = out.data_mut();
    for y in 0..h as usize {
        let t = y as f32 / h as f32;
        let a = if t < 0.6 { 0.25 + 0.10 * t / 0.6 } else { 0.35 + 0.45 * (t - 0.6) / 0.4 };
        let k = 1.0 - a;
        // (towards the frame colour; the buffer is B, G, R)
        let f = [frame.2 as f32 * a, frame.1 as f32 * a, frame.0 as f32 * a];
        for px in data[y * w as usize * 4..(y + 1) * w as usize * 4].chunks_exact_mut(4) { for c in 0..3 { px[c] = (px[c] as f32 * k + f[c]).round() as u8; } }
    }
    Some(out)
}

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

// ── the pieces of the lock screen: each is drawn on a layer of its own, and the lock puts them
// together (so they can slide, fade and shake without anything else being drawn again) ──

/// the buttons of the password column
pub const GO: u8 = 30;
pub const SLEEP: u8 = 31;
pub const REBOOT: u8 = 32;
pub const OFF: u8 = 33;

/// what's behind the pieces: the desktop as it was (`a`) blurring (`b`) and turning into the lock's
/// backdrop (`c`), out = a·(1−k)² + b·k(1−k) + c·k; or the backdrop alone
pub enum Ground<'a> { Mix(&'a [u8], &'a [u8], &'a [u8], f32), Flat(&'a [u8]),
    /// the desktop (sharp, blurred) turning into the backdrop by a lock transition (locktrans.rs) at k,
    /// its edge's light, the intensity
    Trans(&'a [u8], &'a [u8], &'a [u8], f32, crate::locktrans::Trans, [f32; 3], f32) }

/// a piece on its way in or out: where its corner is now (px, parts of a pixel too), how big it
/// is drawn (1 = as it is) and how solid
pub struct Placed<'a> { pub pix: &'a Pixmap, pub x: f32, pub y: f32, pub z: f32, pub opacity: f32 }
impl Placed<'_> {
    /// resting: nothing to work out, its pixels as they are
    fn plain(&self) -> bool { self.z == 1.0 && self.opacity >= 0.999 && self.x.fract() == 0.0 && self.y.fract() == 0.0 }
    /// the box of the screen it touches
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        let (w, h) = (self.pix.width() as f32 * self.z, self.pix.height() as f32 * self.z);
        (self.x.floor() as i32 - 1, self.y.floor() as i32 - 1, w.ceil() as i32 + 3, h.ceil() as i32 + 3)
    }
}

/// threads a frame is put together on (a frame at 240 a second has four milliseconds)
pub(crate) fn hands() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| (std::thread::available_parallelism().map_or(2, |n| n.get()) / 2).clamp(1, 8))
}

#[inline(always)]
fn px(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
/// every channel of a pixel times k/256
#[inline(always)]
fn scale(a: u32, k: u32) -> u32 { ((((a & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff) | ((((a >> 8) & 0x00ff_00ff) * k) & 0xff00_ff00) }
/// between two pixels, f/256 of the way to the second
#[inline(always)]
fn lerp(a: u32, b: u32, f: u32) -> u32 {
    let g = 256 - f;
    ((((a & 0x00ff_00ff) * g + (b & 0x00ff_00ff) * f) >> 8) & 0x00ff_00ff) | ((((a >> 8) & 0x00ff_00ff) * g + ((b >> 8) & 0x00ff_00ff) * f) & 0xff00_ff00)
}
/// every channel of a pixel times k/255, to the nearest
#[inline(always)]
fn part(a: u32, k: u32) -> u32 {
    let rb = (a & 0x00ff_00ff) * k + 0x0080_0080;
    let ag = ((a >> 8) & 0x00ff_00ff) * k + 0x0080_0080;
    (((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff) | ((ag + ((ag >> 8) & 0x00ff_00ff)) & 0xff00_ff00)
}
/// a pixel over another (both premultiplied)
#[inline(always)]
fn over(d: u32, p: u32) -> u32 { let a = p >> 24; if a == 255 { p } else { p + part(d, 255 - a) } }

/// rows y0..y1 of the frame (`band`): a layer over them at (x, y), as it is
fn blit_rows(band: &mut [u8], dw: usize, y0: usize, y1: usize, src: &Pixmap, x: i32, y: i32) {
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (x.max(0), (x + sw).min(dw as i32));
    let (r0, r1) = (y.max(y0 as i32), (y + sh).min(y1 as i32));
    if x0 >= x1 || r0 >= r1 { return; }
    let sd = src.data();
    for yy in r0..r1 {
        let srow = &sd[((yy - y) * sw + (x0 - x)) as usize * 4..((yy - y) * sw + (x1 - x)) as usize * 4];
        let at = (yy as usize - y0) * dw;
        let drow = &mut band[(at + x0 as usize) * 4..(at + x1 as usize) * 4];
        for (d, s) in drow.chunks_exact_mut(4).zip(srow.chunks_exact(4)) {
            let p = px(s);
            if p >> 24 == 255 { d.copy_from_slice(s); } else if p >> 24 > 0 { d.copy_from_slice(&over(px(d), p).to_le_bytes()); }
        }
    }
}

/// rows y0..y1 of the frame: a piece over them, moved by parts of a pixel, sized and see-through.
/// Each of its pixels is read between the four nearest of the layer (first between two rows of it,
/// once a row; then between two neighbours)
fn place_rows(band: &mut [u8], dw: usize, y0: usize, y1: usize, pc: &Placed) {
    if pc.opacity <= 0.004 || pc.z <= 0.01 { return; }
    if pc.plain() { return blit_rows(band, dw, y0, y1, pc.pix, pc.x as i32, pc.y as i32); }
    let (sw, sh) = (pc.pix.width() as i64, pc.pix.height() as i64);
    let sd = pc.pix.data();
    let one = 65536i64;
    let step = (one as f64 / pc.z as f64).round() as i64;
    // (a screen pixel's middle, in the layer's own pixels: 16.16)
    let u_at = |dx: i64| (((dx as f64 + 0.5 - pc.x as f64) / pc.z as f64 - 0.5) * one as f64).round() as i64;
    let v_at = |dy: i64| (((dy as f64 + 0.5 - pc.y as f64) / pc.z as f64 - 0.5) * one as f64).round() as i64;
    let (mut x0, mut x1) = (((pc.x - 0.5 - 0.5 * pc.z).floor() as i64).max(0), ((pc.x + sw as f32 * pc.z).ceil() as i64 + 1).min(dw as i64));
    while x0 < x1 && u_at(x0) < -one { x0 += 1; }
    let u0 = u_at(x0);
    while x0 < x1 && u0 + (x1 - 1 - x0) * step >= sw * one { x1 -= 1; }
    if x0 >= x1 { return; }
    let (r0, r1) = (((pc.y - 0.5 - 0.5 * pc.z).floor() as i64).max(y0 as i64), ((pc.y + sh as f32 * pc.z).ceil() as i64 + 1).min(y1 as i64));
    let op = (pc.opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
    // (the row between two of the layer's, with a clear pixel at each end)
    let mut row = vec![0u32; sw as usize + 2];
    for dy in r0..r1 {
        let v = v_at(dy);
        let (yi, fy) = (v >> 16, ((v >> 8) & 0xff) as u32);
        if yi < -1 || yi >= sh { continue; }
        let line = |y: i64| (y >= 0 && y < sh).then(|| &sd[(y * sw) as usize * 4..((y + 1) * sw) as usize * 4]);
        match (line(yi), line(yi + 1)) {
            (Some(a), Some(b)) if fy > 0 => for ((o, a), b) in row[1..=sw as usize].iter_mut().zip(a.chunks_exact(4)).zip(b.chunks_exact(4)) { *o = lerp(px(a), px(b), fy); },
            (Some(a), _) if fy == 0 => for (o, a) in row[1..=sw as usize].iter_mut().zip(a.chunks_exact(4)) { *o = px(a); },
            (Some(a), None) => for (o, a) in row[1..=sw as usize].iter_mut().zip(a.chunks_exact(4)) { *o = scale(px(a), 256 - fy); },
            (None, Some(b)) => for (o, b) in row[1..=sw as usize].iter_mut().zip(b.chunks_exact(4)) { *o = scale(px(b), fy); },
            _ => continue,
        }
        let at = (dy as usize - y0) * dw;
        let drow = &mut band[(at + x0 as usize) * 4..(at + x1 as usize) * 4];
        let mut u = u0;
        for d in drow.chunks_exact_mut(4) {
            let (xi, fx) = (((u >> 16) + 1) as usize, ((u >> 8) & 0xff) as u32);
            u += step;
            let (a, b) = (row[xi], row[xi + 1]);
            if (a | b) >> 24 == 0 { continue; }
            let p = scale(if fx == 0 { a } else { lerp(a, b, fx) }, op);
            if p >> 24 == 0 { continue; }
            d.copy_from_slice(&over(px(d), p).to_le_bytes());
        }
    }
}

/// A whole frame of the lock screen on its way in or out: what's behind, the pieces over it, all
/// of it darkened for the goodbye (`dim`, of 256). In bands, each on a thread of its own: a screen
/// of 1440p is 15 MB a frame, and a frame has four milliseconds
pub fn compose(dst: &mut [u8], dw: usize, dh: usize, ground: &Ground, pieces: &[Placed], dim: Option<u32>) {
    if dw == 0 || dh == 0 || dst.len() != dw * dh * 4 { return; }
    let n = dst.len();
    let ground = match ground {
        Ground::Mix(a, b, c, _) if a.len() != n || b.len() != n || c.len() != n => &Ground::Flat(c),
        Ground::Trans(a, b, c, ..) if a.len() != n || b.len() != n || c.len() != n => &Ground::Flat(c),
        g => g,
    };
    if let Ground::Flat(c) = ground { if c.len() != n { return; } }
    let rows = dh.div_ceil(hands().min(dh));
    let job = |band: &mut [u8], y0: usize| {
        let (y1, from) = (y0 + band.len() / (dw * 4), y0 * dw * 4);
        match ground {
            Ground::Flat(c) => band.copy_from_slice(&c[from..from + band.len()]),
            Ground::Mix(a, b, c, k) => {
                let k = k.clamp(0.0, 1.0);
                let wc = (k * 256.0).round() as u32;
                let wb = (k * (1.0 - k) * 256.0).round() as u32;
                let wa = 256 - wb - wc;
                let (a, b, c) = (&a[from..from + band.len()], &b[from..from + band.len()], &c[from..from + band.len()]);
                for i in 0..band.len() { band[i] = ((a[i] as u32 * wa + b[i] as u32 * wb + c[i] as u32 * wc) >> 8) as u8; }
            }
            Ground::Trans(a, b, c, k, tr, light, inten) => crate::locktrans::band(band, dw, dh, y0, a, b, c, *k, *tr, *light, *inten),
        }
        for pc in pieces { place_rows(band, dw, y0, y1, pc); }
        if let Some(k) = dim { for d in band.chunks_exact_mut(4) { d.copy_from_slice(&scale(px(d), k).to_le_bytes()); } }
    };
    std::thread::scope(|sc| {
        let job = &job;
        let mut bands = dst.chunks_mut(rows * dw * 4).enumerate().peekable();
        while let Some((i, band)) = bands.next() {
            // (the last band here, not on a thread more)
            if bands.peek().is_none() { job(band, i * rows); } else { sc.spawn(move || job(band, i * rows)); }
        }
    });
}

/// a layer over the picture at (x, y), as it is (both premultiplied, the buffer's order)
pub fn blit(dst: &mut [u8], dw: usize, dh: usize, src: &Pixmap, x: i32, y: i32) {
    if dst.len() == dw * dh * 4 { blit_rows(dst, dw, 0, dh, src, x, y); }
}

/// the part of a layer that falls in the box `r`, over the picture
pub fn blit_in(dst: &mut [u8], dw: usize, dh: usize, src: &Pixmap, x: i32, y: i32, r: (i32, i32, i32, i32)) {
    if dst.len() != dw * dh * 4 { return; }
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (x.max(0).max(r.0), (x + sw).min(dw as i32).min(r.0 + r.2));
    let (r0, r1) = (y.max(0).max(r.1), (y + sh).min(dh as i32).min(r.1 + r.3));
    if x0 >= x1 || r0 >= r1 { return; }
    let sd = src.data();
    for yy in r0..r1 {
        let srow = &sd[((yy - y) * sw + (x0 - x)) as usize * 4..((yy - y) * sw + (x1 - x)) as usize * 4];
        let at = yy as usize * dw;
        let drow = &mut dst[(at + x0 as usize) * 4..(at + x1 as usize) * 4];
        for (d, s) in drow.chunks_exact_mut(4).zip(srow.chunks_exact(4)) {
            let p = px(s);
            if p >> 24 == 255 { d.copy_from_slice(s); } else if p >> 24 > 0 { d.copy_from_slice(&over(px(d), p).to_le_bytes()); }
        }
    }
}

/// a box of `src` (the backdrop) back into the picture
pub fn restore(dst: &mut [u8], src: &[u8], dw: usize, dh: usize, r: (i32, i32, i32, i32)) {
    let (x0, x1) = (r.0.max(0) as usize, ((r.0 + r.2).max(0) as usize).min(dw));
    let (y0, y1) = (r.1.max(0) as usize, ((r.1 + r.3).max(0) as usize).min(dh));
    if x0 >= x1 || dst.len() != src.len() { return; }
    for y in y0..y1 { dst[(y * dw + x0) * 4..(y * dw + x1) * 4].copy_from_slice(&src[(y * dw + x0) * 4..(y * dw + x1) * 4]); }
}

/// the island hanging from the top: locked, the date, the weather. Its layer's size (logical), then
/// drawn on a layer that big; the ears turn out into the screen's edge
const EAR: f32 = 6.0;
pub fn island_size(p: &mut Painter, s: f32, weather: Option<&crate::desk::Weather>) -> (f32, f32) {
    let date = crate::stats::long_date();
    let mut parts_w = 17.0 + 10.0 + p.width_k(&date, 13.0 * s, 5) / s;
    if let Some(wt) = weather { parts_w += 10.0 + 17.0 + 10.0 + p.width_k(&format!("{}{}", wt.temp.round(), crate::desk::unit()), 13.0 * s, 0) / s; }
    (parts_w + 2.0 * 24.0 + 10.0 + 2.0 * EAR + 2.0, 51.0 + 2.0)
}
pub fn island(p: &mut Painter, pm: &mut PixmapMut, lw: f32, s: f32, weather: Option<&crate::desk::Weather>) {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let f = p.colors.frame;
    let (bx, bw, bh) = (EAR + 1.0, lw - 2.0 * EAR - 2.0, 51.0);
    let date = crate::stats::long_date();
    let ear = EAR;
    let mut pb = tiny_skia::PathBuilder::new();
    let r = bh / 2.0;
    let kk = 0.5523;
    pb.move_to((bx - ear) * s, 0.0);
    pb.cubic_to((bx - ear + ear * kk) * s, 0.0, bx * s, (ear - ear * kk) * s, bx * s, ear * s);
    pb.line_to(bx * s, (bh - r) * s);
    pb.cubic_to(bx * s, (bh - r + r * kk) * s, (bx + r - r * kk) * s, bh * s, (bx + r) * s, bh * s);
    pb.line_to((bx + bw - r) * s, bh * s);
    pb.cubic_to((bx + bw - r + r * kk) * s, bh * s, (bx + bw) * s, (bh - r + r * kk) * s, (bx + bw) * s, (bh - r) * s);
    pb.line_to((bx + bw) * s, ear * s);
    pb.cubic_to((bx + bw) * s, (ear - ear * kk) * s, (bx + bw + ear - ear * kk) * s, 0.0, (bx + bw + ear) * s, 0.0);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.set_color(crate::draw::c(f.0, f.1, f.2, 191));
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        paint.set_color(alpha(accent, 0.5));
        pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: s, ..Default::default() }, Transform::identity(), None);
    }
    let mid = bh / 2.0;
    let mut x = bx + 24.0 + 5.0;
    p.text_k(pm, &crate::glyphs::icon("lock").to_string(), x * s, mid * s, 17.0 * s, accent, 6);
    x += 17.0 + 10.0;
    x = p.text_k(pm, &date, x * s, mid * s, 13.0 * s, text, 5) / s;
    if let Some(wt) = weather {
        x += 10.0;
        p.text_k(pm, &crate::glyphs::icon(crate::desk::weather_icon(wt.code, wt.day)).to_string(), x * s, mid * s, 17.0 * s, accent, 1);
        x += 17.0 + 10.0;
        p.text_k(pm, &format!("{}{}", wt.temp.round(), crate::desk::unit()), x * s, mid * s, 13.0 * s, text, 0);
    }
}

/// a screen without the password box: what's typed (as dots) or what went wrong
pub const NOTE: (f32, f32) = (460.0, 44.0);
pub fn note(p: &mut Painter, pm: &mut PixmapMut, s: f32, typed: usize, message: &str) {
    let f = p.colors.frame;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let t = if !message.is_empty() { message.to_string() } else if typed > 0 { format!("{}   Enter to unlock", "●".repeat(typed.min(24))) } else { "Type your password".to_string() };
    let tw = p.width_k(&t, 13.0 * s, 0) / s;
    let (bw, bh) = ((tw + 32.0 + 28.0).min(NOTE.0), NOTE.1);
    let bx = (NOTE.0 - bw) / 2.0;
    Painter::pill(pm, bx * s, 0.0, bw * s, bh * s, 12.0 * s, crate::draw::c(f.0, f.1, f.2, 217));
    p.text_k(pm, &crate::glyphs::icon("lock").to_string(), (bx + 16.0) * s, bh / 2.0 * s, 18.0 * s, if message.is_empty() { p.colors.accent } else { danger }, 6);
    p.text_k(pm, &t, (bx + 44.0) * s, bh / 2.0 * s, 13.0 * s, if message.is_empty() { p.colors.text } else { danger }, 0);
}

/// the password column: the box (your picture, the dots, the arrow) and under it sleep, restart
/// and power off, each held for a second to do
pub struct Who<'a> {
    pub typed: usize,
    pub message: &'a str,
    pub checking: bool,
    pub wrong: bool,
    pub avatar: Option<&'a Pixmap>,
    pub user: &'a str,
    pub hover: Option<u8>,
    /// the button held: which, how far open its name is (0..1), how full (0..1)
    pub hold: Option<(u8, f32, f32)>,
    /// the keyboard language in use ("English (US)", "Persian"): shown on the box, so a password
    /// typed in the wrong one is seen before Enter, not after
    pub layout: &'a str,
}
/// its layer: the column and a margin round it (logical). The margin clears the language pill,
/// which straddles the box's top edge: half its 22px height sits above the box, and at 6 the
/// layer cut the pill's top (and the label's) off
pub const WHO_PAD: f32 = 12.0;
pub const WHO: (f32, f32) = (420.0 + 2.0 * WHO_PAD, 64.0 + 14.0 + 44.0 + 2.0 * WHO_PAD);

/// drawn on its layer; its buttons' boxes (logical, in the layer)
pub fn who(p: &mut Painter, pm: &mut PixmapMut, s: f32, v: &Who) -> Vec<(f32, f32, f32, f32, u8)> {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let f = p.colors.frame;
    let frame = move |a: f32| crate::draw::c(f.0, f.1, f.2, (a * 255.0).round() as u8);
    let (fw, fh) = (420.0, 64.0);
    let (fx, top) = (WHO_PAD, WHO_PAD);
    let cx = fx + fw / 2.0;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let mut hits = Vec::new();
    let r = crate::draw::theme_corner(48.0, 8.0) + 8.0;
    let edge = if v.wrong || !v.message.is_empty() { danger } else { accent };
    Painter::pill(pm, fx * s, top * s, fw * s, fh * s, r * s, edge);
    Painter::pill(pm, (fx + 2.0) * s, (top + 2.0) * s, (fw - 4.0) * s, (fh - 4.0) * s, (r - 2.0).max(0.0) * s, frame(1.0));
    let mid = top + fh / 2.0;
    // your picture
    let (ax, ay) = (fx + 8.0, mid - 24.0);
    match v.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, tiny_skia::PathBuilder::from_circle((ax + 24.0) * s, (ay + 24.0) * s, 24.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
            let k = 48.0 * s / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ax * s, ay * s), mask.as_ref());
        }
        None => {
            Painter::pill(pm, ax * s, ay * s, 48.0 * s, 48.0 * s, 24.0 * s, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
            p.text_k(pm, &crate::glyphs::icon("person").to_string(), (ax + 12.0) * s, (ay + 24.0) * s, 24.0 * s, text, 6);
        }
    }
    // the dots, or whose password, or what went wrong
    let tx = ax + 48.0 + 14.0;
    // (each dot arrives as it's typed, and they lift off when the password's cleared: typed.rs)
    let dots: String = "●".repeat(v.typed.min(24));
    let caret = p.typed(pm, crate::draw::mid("typed-lock", 0), &dots, tx * s, mid * s, 16.0 * s, if v.checking { sub } else { text }, 0);
    if !v.checking { Painter::pill(pm, caret + if v.typed > 0 { 2.0 * s } else { 0.0 }, (mid - 10.0) * s, 1.5 * s, 20.0 * s, 0.0, text); }
    let hint_a = crate::typed::hint(crate::draw::mid("typed-lock", 0), v.typed == 0);
    if hint_a > 0.01 {
        let hint = if !v.message.is_empty() { v.message.to_string() } else if v.checking { "Checking…".into() } else { crate::i18n::trf("{}  ·  password", &[&v.user]) };
        crate::stir::words(p, pm, "lhint", &hint, tx + 4.0, mid, 15.0, alpha(if v.message.is_empty() { sub } else { danger }, hint_a), 0, 0.0, false, s);
    }
    // the arrow
    let gx = fx + fw - 8.0 - 48.0;
    let gr = crate::draw::theme_corner(48.0, 10.0);
    // (pointed at it lights up, pressed it gives, and it turns into an hourglass while it's checked)
    let k = crate::stir::lit("lkgo", v.hover == Some(GO));
    let z = if v.hover == Some(GO) { crate::stir::give() } else { 1.0 };
    let (gd, gi) = (48.0 * z, 24.0 * (1.0 - z));
    Painter::pill(pm, (gx + gi) * s, (mid - 24.0 + gi) * s, gd * s, gd * s, gr * s, accent);
    if k > 0.004 { Painter::pill(pm, (gx + gi) * s, (mid - 24.0 + gi) * s, gd * s, gd * s, gr * s, crate::draw::c(255, 255, 255, (36.0 * k).round() as u8)); }
    let (name, on) = (if v.checking { "hourglass_top" } else { "arrow_forward" }, p.colors.m("on_primary", (0, 0, 0), 1.0));
    if crate::stir::turn("ligo", name, 260.0).0.is_some() { crate::stir::icon(p, pm, "ligo", name, gx + 24.0, mid, 22.0 * z, on, false, s); } else {
        let arrow = crate::glyphs::icon(name).to_string();
        let aw = p.width_k(&arrow, 22.0 * z * s, 1);
        p.text_k(pm, &arrow, (gx + 24.0) * s - aw / 2.0, mid * s, 22.0 * z * s, on, 1);
    }
    hits.push((gx, mid - 24.0, 48.0, 48.0, GO));
    // the keyboard language, a pill on the box's top edge
    if !v.layout.is_empty() {
        let label = v.layout.split('(').next().unwrap_or(v.layout).trim();
        let tw = p.width_k(label, 12.0 * s, 3) / s;
        let (bw2, bh2) = (tw + 20.0, 22.0);
        let bx2 = cx - bw2 / 2.0;
        Painter::pill(pm, bx2 * s, (top - bh2 / 2.0) * s, bw2 * s, bh2 * s, bh2 / 2.0 * s, accent);
        p.text_k(pm, label, (bx2 + 10.0) * s, top * s, 12.0 * s, p.colors.m("on_primary", (0, 0, 0), 1.0), 3);
    }
    // sleep, restart, power off: held, a button opens up with its name and fills red from the left
    let by = top + fh + 14.0;
    let items = [("bedtime", "Hold to sleep", SLEEP), ("restart_alt", "Hold to restart", REBOOT), ("power_settings_new", "Hold to power off", OFF)];
    let widths: Vec<f32> = items.iter().map(|(_, name, id)| match v.hold { Some((h, open, _)) if h == *id => 44.0 + (p.width_k(name, 13.0 * s, 3) / s + 56.0 - 44.0) * open, _ => 44.0 }).collect();
    let mut bx = cx - (widths.iter().sum::<f32>() + 2.0 * 10.0) / 2.0;
    let on_err = p.colors.m("on_error", (255, 255, 255), 1.0);
    let br = crate::draw::theme_corner(44.0, 10.0);
    for (i, (ic, name, id)) in items.iter().enumerate() {
        let bw = widths[i];
        let (open, level) = match v.hold { Some((h, o, l)) if h == *id => (o, l), _ => (0.0, 0.0) };
        let k = crate::stir::lit(&format!("lkp{id}"), v.hover == Some(*id) && level <= 0.0);
        let z = if v.hover == Some(*id) { crate::stir::give() } else { 1.0 };
        // (drawn once plain and, held, once red: the red one shows as far as it has filled)
        let draw = |p: &mut Painter, pm: &mut PixmapMut, ox: f32, oy: f32, red: bool| {
            let (qx, qy, qw, qh) = (ox + bw * (1.0 - z) / 2.0, oy + 22.0 * (1.0 - z), bw * z, 44.0 * z);
            Painter::pill(pm, qx * s, qy * s, qw * s, qh * s, br * s, if red { danger } else { frame(0.75) });
            if !red && k > 0.004 { Painter::pill(pm, qx * s, qy * s, qw * s, qh * s, br * s, alpha(text, 0.08 * k)); }
            let col = if red { on_err } else { text };
            let g = crate::glyphs::icon(ic).to_string();
            let gw = p.width_k(&g, 20.0 * s, 1) / s;
            let tw = if open > 0.5 { p.width_k(name, 13.0 * s, 3) / s + 8.0 } else { 0.0 };
            let x0 = ox + (bw - gw - tw) / 2.0;
            p.text_k(pm, &g, x0 * s, (oy + 22.0) * s, 20.0 * s, col, if red { 6 } else { 1 });
            if open > 0.5 { p.text_k(pm, name, (x0 + gw + 8.0) * s, (oy + 22.0) * s, 13.0 * s, alpha(col, ((open - 0.5) * 2.0).min(1.0)), 3); }
        };
        draw(p, pm, bx, by, false);
        if level > 0.001 {
            if let Some(mut red) = Pixmap::new((bw * s).ceil() as u32, (44.0 * s).ceil() as u32) {
                draw(p, &mut red.as_mut(), 0.0, 0.0, true);
                let (rw, cut) = (red.width() as usize, ((bw * level.min(1.0)) * s).round() as usize);
                // (what's past the fill: taken away)
                for row in red.data_mut().chunks_exact_mut(rw * 4) { row[cut.min(rw) * 4..].fill(0); }
                crate::draw::blit_over(pm, &red, (bx * s).round() as i32, (by * s).round() as i32, None);
            }
        }
        hits.push((bx, by, bw, 44.0, *id));
        bx += bw + 10.0;
    }
    hits
}

// ── the fingerprint reader (fprintd), for the Fingerprint widget: while it's locked and you have a
// finger enrolled, fprintd-verify waits for one. The right finger unlocks; a wrong one is said and
// it waits again; five wrong in a row and it stops: the password then ──

pub enum FpEvent { There(bool), Ready, Miss, Match, GaveUp }

/// a finger of `user`'s is enrolled (and so there's a reader)
fn fp_enrolled(user: &str) -> bool {
    let Ok(o) = std::process::Command::new("fprintd-list").arg(user).stderr(std::process::Stdio::null()).output() else { return false };
    // (" - #0: right-index-finger")
    String::from_utf8_lossy(&o.stdout).lines().any(|l| l.split_once('#').is_some_and(|(_, r)| r.split_once(':').is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))))
}

/// listens until `stop` (or the right finger, or too many wrong ones); the verify running now is
/// kept in `child` so the lock can end it
pub fn fp_listen(tx: calloop::channel::Sender<FpEvent>, stop: std::sync::Arc<std::sync::atomic::AtomicBool>, child: std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>>) {
    use std::io::BufRead;
    use std::sync::atomic::Ordering;
    let there = fp_enrolled(&user());
    if tx.send(FpEvent::There(there)).is_err() || !there { return; }
    let mut misses = 0;
    while !stop.load(Ordering::Relaxed) {
        if tx.send(FpEvent::Ready).is_err() { return; }
        let Ok(mut c) = std::process::Command::new("fprintd-verify").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn() else { return };
        let out = c.stdout.take();
        if let Ok(mut slot) = child.lock() { *slot = Some(c); }
        let mut result = None;
        if let Some(out) = out {
            for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                if line.contains("verify-match") { result = Some(true); break; }
                if line.contains("verify-no-match") || line.contains("verify-unknown-error") { result = Some(false); break; }
            }
        }
        if let Ok(mut slot) = child.lock() { if let Some(mut c) = slot.take() { let _ = c.kill(); let _ = c.wait(); } }
        if stop.load(Ordering::Relaxed) { return; }
        match result {
            Some(true) => { let _ = tx.send(FpEvent::Match); return; }
            Some(false) => {
                misses += 1;
                if tx.send(FpEvent::Miss).is_err() { return; }
                std::thread::sleep(std::time::Duration::from_millis(900));
                if misses >= 5 { let _ = tx.send(FpEvent::GaveUp); return; }
            }
            // (it ended without a word: a swipe too short to read, or the reader's gone; again in a moment)
            None => std::thread::sleep(std::time::Duration::from_millis(900)),
        }
    }
}

#[cfg(test)]
mod pam_tests {
    /// a real PAM check: MONOLITH_PAM_USER / MONOLITH_PAM_PASSWORD (run it in a throwaway system: a
    /// wrong password counts towards the account's lockout)
    #[test]
    #[ignore]
    fn pam_check() {
        let (Ok(u), Ok(p)) = (std::env::var("MONOLITH_PAM_USER"), std::env::var("MONOLITH_PAM_PASSWORD")) else { return };
        assert!(super::check(&u, &p), "the right password");
        assert!(!super::check(&u, &format!("{p}x")), "a wrong one");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(w: u32, h: u32, seed: u32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        let mut x = seed;
        for px in p.data_mut().chunks_exact_mut(4) {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let a = (x >> 24) as u8;
            // (premultiplied: no channel above its alpha)
            px.copy_from_slice(&[((x >> 16) as u8).min(a), ((x >> 8) as u8).min(a), (x as u8).min(a), a]);
        }
        p
    }

    /// a piece at rest is put down exactly as the plain copy does, whatever the bands
    #[test]
    fn resting_is_a_plain_copy() {
        let (w, h) = (97usize, 61usize);
        let back: Vec<u8> = (0..w * h * 4).map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 }).collect();
        let l = layer(40, 30, 7);
        let mut a = vec![0u8; back.len()];
        compose(&mut a, w, h, &Ground::Flat(&back), &[Placed { pix: &l, x: 20.0, y: -4.0, z: 1.0, opacity: 1.0 }], None);
        let mut b = back.clone();
        blit(&mut b, w, h, &l, 20, -4);
        assert_eq!(a, b);
    }

    /// anywhere, any size, half off the screen or wholly: nothing read or written outside, and a
    /// solid backdrop stays solid
    #[test]
    fn pieces_anywhere_stay_inside() {
        let (w, h) = (83usize, 59usize);
        let back = vec![255u8; w * h * 4];
        let mut x = 12345u32;
        let mut next = |n: u32| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 8) % n };
        for i in 0..4000 {
            let l = layer(1 + next(120), 1 + next(90), i);
            let pc = Placed { pix: &l, x: next(3000) as f32 / 10.0 - 150.0, y: next(2400) as f32 / 10.0 - 120.0, z: 0.4 + next(900) as f32 / 1000.0, opacity: next(101) as f32 / 100.0 };
            let mut out = vec![0u8; back.len()];
            compose(&mut out, w, h, &Ground::Flat(&back), &[pc], None);
            assert!(out.chunks_exact(4).all(|p| p[3] == 255), "a hole at try {i}");
        }
    }

    /// nearly at rest is nearly the plain copy: no jump as a piece lands
    #[test]
    fn landing_has_no_jump() {
        let (w, h) = (120usize, 80usize);
        let back = vec![255u8; w * h * 4];
        let l = layer(60, 40, 3);
        let (mut a, mut b) = (vec![0u8; back.len()], vec![0u8; back.len()]);
        compose(&mut a, w, h, &Ground::Flat(&back), &[Placed { pix: &l, x: 30.0, y: 20.0, z: 1.0, opacity: 1.0 }], None);
        compose(&mut b, w, h, &Ground::Flat(&back), &[Placed { pix: &l, x: 30.0, y: 20.004, z: 0.99999, opacity: 0.9996 }], None);
        let worst = a.iter().zip(&b).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap();
        assert!(worst <= 3, "off by {worst}");
    }
}

#[cfg(test)]
mod boxes {
    use super::*;

    /// a layer drawn box by box is the layer drawn whole
    #[test]
    fn a_layer_in_boxes_is_the_layer_whole() {
        let (w, h) = (40usize, 30usize);
        let mut layer = Pixmap::new(17, 13).unwrap();
        for (i, px) in layer.data_mut().chunks_exact_mut(4).enumerate() { let a = (i * 37 % 256) as u8; px.copy_from_slice(&[(a as u16 * 200 / 255) as u8, (a as u16 * 90 / 255) as u8, (a as u16 * 30 / 255) as u8, a]); }
        let ground: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        for (x, y) in [(5, 4), (-6, -3), (30, 24)] {
            let mut whole = ground.clone();
            blit(&mut whole, w, h, &layer, x, y);
            let mut parts = ground.clone();
            for r in [(0, 0, 11, 30), (11, 0, 29, 9), (11, 9, 29, 21)] { blit_in(&mut parts, w, h, &layer, x, y, r); }
            assert!(whole == parts, "at {x},{y}");
            // (and nothing outside its box)
            let mut one = ground.clone();
            blit_in(&mut one, w, h, &layer, x, y, (8, 6, 4, 4));
            for yy in 0..h { for xx in 0..w { if !(8..12).contains(&xx) || !(6..10).contains(&yy) { assert_eq!(one[(yy * w + xx) * 4..][..4], ground[(yy * w + xx) * 4..][..4]); } } }
        }
    }
}
