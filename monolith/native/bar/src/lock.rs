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
fn service() -> &'static str {
    if ["/etc/pam.d/monolith", "/usr/lib/pam.d/monolith", "/usr/etc/pam.d/monolith"].iter().any(|p| std::path::Path::new(p).is_file()) { "monolith" } else { "login" }
}

/// libpam, called directly: the four calls the lock needs. (A binding crate generated these at build
/// time with libclang, which made clang a build requirement everywhere, and hours of building on
/// Gentoo.) The structs and numbers are Linux-PAM's <security/_pam_types.h>, a stable ABI.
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
struct Answers { user: std::ffi::CString, password: std::ffi::CString }

/// PAM's conversation: one answer per message, in memory PAM frees (malloc'd); notices get none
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
fn check_pam(user: &str, password: &str) -> bool {
    if user.is_empty() { return false; }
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

/// a few passes of a box blur over a small picture, across then down (any channel order)
fn blur(px: &mut [u8], w: usize, h: usize, r: usize, passes: usize) {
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
    let small = path.and_then(|p| crate::wall::render(p, sw, sh));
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

/// out = a·(1−k)² + b·k(1−k) + c·k: the desktop as it was (`a`) blurring (`b`) and turning into the
/// lock's backdrop (`c`). On a few threads: two screens of 1440p are 60 MB a frame
pub fn mix3(dst: &mut [u8], a: &[u8], b: &[u8], c: &[u8], k: f32) {
    let k = k.clamp(0.0, 1.0);
    let wc = (k * 256.0).round() as u32;
    let wb = (k * (1.0 - k) * 256.0).round() as u32;
    let wa = 256 - wb - wc;
    let n = dst.len();
    if a.len() != n || b.len() != n || c.len() != n { dst.copy_from_slice(&c[..n.min(c.len())]); return; }
    let part = (n / 4 / 4).max(1) * 4;
    std::thread::scope(|sc| {
        for (((d, a), b), c) in dst.chunks_mut(part).zip(a.chunks(part)).zip(b.chunks(part)).zip(c.chunks(part)) {
            sc.spawn(move || { for i in 0..d.len() { d[i] = ((a[i] as u32 * wa + b[i] as u32 * wb + c[i] as u32 * wc) >> 8) as u8; } });
        }
    });
}

/// a layer over the picture at (x, y), as it is (both premultiplied, the buffer's order)
pub fn blit(dst: &mut [u8], dw: usize, dh: usize, src: &Pixmap, x: i32, y: i32) {
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (x.max(0), (x + sw).min(dw as i32));
    let (y0, y1) = (y.max(0), (y + sh).min(dh as i32));
    if x0 >= x1 || y0 >= y1 { return; }
    let sd = src.data();
    for yy in y0..y1 {
        let srow = &sd[((yy - y) * sw + (x0 - x)) as usize * 4..((yy - y) * sw + (x1 - x)) as usize * 4];
        let drow = &mut dst[(yy as usize * dw + x0 as usize) * 4..(yy as usize * dw + x1 as usize) * 4];
        for (d, s) in drow.chunks_exact_mut(4).zip(srow.chunks_exact(4)) {
            let a = s[3] as u32;
            if a == 255 { d.copy_from_slice(s); }
            else if a > 0 { let k = 255 - a; for c in 0..3 { d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255).min(255) as u8; } d[3] = 255; }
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
    if let Some(wt) = weather { parts_w += 10.0 + 17.0 + 10.0 + p.width_k(&format!("{}°C", wt.temp.round()), 13.0 * s, 0) / s; }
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
        p.text_k(pm, &format!("{}°C", wt.temp.round()), x * s, mid * s, 13.0 * s, text, 0);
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
}
/// its layer: the column and a margin round it (logical)
pub const WHO_PAD: f32 = 6.0;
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
        let hint = if !v.message.is_empty() { v.message.to_string() } else if v.checking { "Checking…".into() } else { format!("{}  ·  password", v.user) };
        p.text_k(pm, &hint, (tx + 4.0) * s, mid * s, 15.0 * s, alpha(if v.message.is_empty() { sub } else { danger }, hint_a), 0);
    }
    // the arrow
    let gx = fx + fw - 8.0 - 48.0;
    let gr = crate::draw::theme_corner(48.0, 10.0);
    Painter::pill(pm, gx * s, (mid - 24.0) * s, 48.0 * s, 48.0 * s, gr * s, accent);
    if v.hover == Some(GO) { Painter::pill(pm, gx * s, (mid - 24.0) * s, 48.0 * s, 48.0 * s, gr * s, crate::draw::c(255, 255, 255, 36)); }
    let arrow = crate::glyphs::icon(if v.checking { "hourglass_top" } else { "arrow_forward" }).to_string();
    let aw = p.width_k(&arrow, 22.0 * s, 1);
    p.text_k(pm, &arrow, (gx + 24.0) * s - aw / 2.0, mid * s, 22.0 * s, p.colors.m("on_primary", (0, 0, 0), 1.0), 1);
    hits.push((gx, mid - 24.0, 48.0, 48.0, GO));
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
        // (drawn once plain and, held, once red: the red one shows as far as it has filled)
        let draw = |p: &mut Painter, pm: &mut PixmapMut, ox: f32, oy: f32, red: bool| {
            Painter::pill(pm, ox * s, oy * s, bw * s, 44.0 * s, br * s, if red { danger } else { frame(0.75) });
            if !red && v.hover == Some(*id) && level <= 0.0 { Painter::pill(pm, ox * s, oy * s, bw * s, 44.0 * s, br * s, alpha(text, 0.08)); }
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
                pm.draw_pixmap((bx * s).round() as i32, (by * s).round() as i32, red.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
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
