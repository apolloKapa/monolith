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

pub struct View<'a> {
    pub typed: usize,
    pub message: &'a str,
    pub checking: bool,
    pub wrong: bool,
    /// the lock screen's widgets (as placed for it), the password box: here, and where (share of the screen)
    pub items: &'a [crate::widgets::Spec],
    pub password: Option<(f64, f64)>,
    pub avatar: Option<&'a Pixmap>,
    pub weather: Option<&'a crate::desk::Weather>,
    pub stats: (f32, f32, u64, f32),
    pub user: &'a str,
}

fn alpha(col: tiny_skia::Color, a: f32) -> tiny_skia::Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

/// the lock screen on `canvas`: its backdrop, the widgets placed for it, the date at the top, the
/// password box (your picture, the dots, the arrow) and the power buttons under it
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, back: &Pixmap, v: &View) {
    canvas.copy_from_slice(back.data());
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32, h as f32);
    let (lw, lh) = (wf / s, hf / s);
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let surface = p.colors.frame;
    let frame = move |a: f32| crate::draw::c(surface.0, surface.1, surface.2, (a * 255.0).round() as u8);
    let user = v.user.to_string();
    let hms = crate::stats::clock_parts().0;
    // the widgets
    for spec in v.items {
        let k = if spec.dh > 0.0 && (lh as f64) < spec.dh { lh as f64 / spec.dh } else { 1.0 };
        let (sw, sh) = ((spec.w as f64 * k).round() as f32, (spec.h as f64 * k).round() as f32);
        let x = ((spec.x * lw as f64) as f32).clamp(0.0, (lw - sw).max(0.0));
        let y = ((spec.y * lh as f64) as f32).clamp(0.0, (lh - sh).max(0.0));
        let (pw, ph) = ((sw * s).round() as u32, (sh * s).round() as u32);
        let Some(mut face) = Pixmap::new(pw.max(1), ph.max(1)) else { continue };
        {
            let mut fm = face.as_mut();
            let (fw, fh) = (pw as f32, ph as f32);
            let media = crate::widgets::Media::default();
            let now = crate::faces::Now { hms, user: &user, notes: 0, media: &media, art: None, hover: None, avatar: v.avatar, volume: 0.0, levels: &[], hold: None, o: &spec.opts, frost: false, sys: Default::default(), weather: v.weather, feed: &[], editing: false };
            match (spec.kind.as_str(), spec.face.as_str()) {
                ("clock", "lumen") => crate::faces::lumen(p, &mut fm, fw, fh, &now),
                ("clock", _) => crate::faces::stretched(p, &mut fm, fw, fh, &now, text),
                ("usage", _) => crate::faces::usage(p, &mut fm, fw, fh, s, v.stats.0, v.stats.1, v.stats.2, v.stats.3, true),
                ("weather", _) => crate::faces::weather_full(p, &mut fm, fw, fh, s, v.weather, hms.0, true),
                ("greeting", _) => crate::faces::greeting(p, &mut fm, fw, fh, &now),
                _ => {}
            }
        }
        pm.draw_pixmap((x * s).round() as i32, (y * s).round() as i32, face.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    // the date (and the weather) hanging from the top
    {
        const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
        let _ = DAYS;
        let date = crate::stats::long_date();
        let mut parts_w = 17.0 + 10.0 + p.width_k(&date, 13.0 * s, 5) / s;
        let temp = v.weather.map(|wt| format!("{}°C", wt.temp.round()));
        if let Some(t) = &temp { parts_w += 10.0 + 17.0 + 10.0 + p.width_k(t, 13.0 * s, 0) / s; }
        let bw = parts_w + 2.0 * 24.0 + 10.0;
        let bh = 51.0;
        let bx = (lw - bw) / 2.0;
        // (its top corners turn outwards into the screen's edge, like the shell's island)
        let ear = 6.0;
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
            paint.set_color(frame(0.75));
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
            paint.set_color(alpha(accent, 0.5));
            pm.stroke_path(&path, &paint, &tiny_skia::Stroke { width: s, ..Default::default() }, Transform::identity(), None);
        }
        let mid = bh / 2.0;
        let mut x = bx + 24.0 + 5.0;
        p.text_k(&mut pm, &crate::glyphs::icon("lock").to_string(), x * s, mid * s, 17.0 * s, accent, 6);
        x += 17.0 + 10.0;
        x = p.text_k(&mut pm, &date, x * s, mid * s, 13.0 * s, text, 5) / s;
        if let (Some(t), Some(wt)) = (&temp, v.weather) {
            x += 10.0;
            p.text_k(&mut pm, &crate::glyphs::icon(crate::desk::weather_icon(wt.code, wt.day)).to_string(), x * s, mid * s, 17.0 * s, accent, 1);
            x += 17.0 + 10.0;
            p.text_k(&mut pm, t, x * s, mid * s, 13.0 * s, text, 0);
        }
    }
    // the password box, or where it is
    let Some((px, py)) = v.password else {
        let t = if v.typed > 0 { format!("{}   Enter to unlock", "●".repeat(v.typed.min(24))) } else { "Type your password".to_string() };
        let tw = p.width_k(&t, 13.0 * s, 0) / s;
        let (bw, bh) = (tw + 32.0 + 28.0, 44.0);
        let (bx, by) = ((lw - bw) / 2.0, lh * 0.92 - bh);
        Painter::pill(&mut pm, bx * s, by * s, bw * s, bh * s, 12.0 * s, frame(0.75));
        p.text_k(&mut pm, &crate::glyphs::icon("lock").to_string(), (bx + 16.0) * s, (by + bh / 2.0) * s, 18.0 * s, accent, 6);
        p.text_k(&mut pm, &t, (bx + 44.0) * s, (by + bh / 2.0) * s, 13.0 * s, text, 0);
        return;
    };
    let col_h = 64.0 + 14.0 + 44.0;
    let (fw, fh) = (420.0, 64.0);
    let cx = (px as f32 * lw).clamp(fw / 2.0, lw - fw / 2.0);
    let top = (py as f32 * lh - col_h / 2.0).clamp(0.0, lh - col_h);
    let fx = cx - fw / 2.0;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let edge = if v.wrong || !v.message.is_empty() { danger } else { accent };
    Painter::pill(&mut pm, fx * s, top * s, fw * s, fh * s, 18.0 * s, edge);
    Painter::pill(&mut pm, (fx + 2.0) * s, (top + 2.0) * s, (fw - 4.0) * s, (fh - 4.0) * s, 16.0 * s, frame(1.0));
    let mid = top + fh / 2.0;
    // your picture
    let (ax, ay) = (fx + 8.0, mid - 24.0);
    match v.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(w, h);
            if let (Some(m), Some(path)) = (&mut mask, tiny_skia::PathBuilder::from_circle((ax + 24.0) * s, (ay + 24.0) * s, 24.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
            let k = 48.0 * s / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ax * s, ay * s), mask.as_ref());
        }
        None => {
            Painter::pill(&mut pm, ax * s, ay * s, 48.0 * s, 48.0 * s, 24.0 * s, p.colors.m("surface_container_highest", (42, 42, 42), 1.0));
            p.text_k(&mut pm, &crate::glyphs::icon("person").to_string(), (ax + 12.0) * s, (ay + 24.0) * s, 24.0 * s, text, 6);
        }
    }
    // the dots, or whose password, or what went wrong
    let tx = ax + 48.0 + 14.0;
    // (each dot arrives as it's typed, and they lift off when the password's cleared: typed.rs)
    let dots: String = "●".repeat(v.typed.min(24));
    p.typed(&mut pm, crate::draw::mid("typed-lock", 0), &dots, tx * s, mid * s, 16.0 * s, if v.checking { sub } else { text }, 0);
    if v.typed == 0 {
        let hint = if !v.message.is_empty() { v.message.to_string() } else if v.checking { "Checking…".into() } else { format!("{}  ·  password", v.user) };
        // (the caret before it)
        Painter::pill(&mut pm, tx * s, (mid - 10.0) * s, 1.5 * s, 20.0 * s, 0.0, text);
        p.text_k(&mut pm, &hint, (tx + 2.0) * s, mid * s, 15.0 * s, if v.message.is_empty() { sub } else { danger }, 0);
    }
    // the arrow
    let gx = fx + fw - 8.0 - 48.0;
    Painter::pill(&mut pm, gx * s, (mid - 24.0) * s, 48.0 * s, 48.0 * s, 10.0 * s, accent);
    let arrow = crate::glyphs::icon(if v.checking { "hourglass_top" } else { "arrow_forward" }).to_string();
    let aw = p.width_k(&arrow, 22.0 * s, 1);
    p.text_k(&mut pm, &arrow, (gx + 24.0) * s - aw / 2.0, mid * s, 22.0 * s, p.colors.m("on_primary", (0, 0, 0), 1.0), 1);
    // sleep, restart, power off (held to do in the shell; shown here)
    let by = top + fh + 14.0;
    let mut bx = cx - (3.0 * 44.0 + 2.0 * 10.0) / 2.0;
    for ic in ["bedtime", "restart_alt", "power_settings_new"] {
        Painter::pill(&mut pm, bx * s, by * s, 44.0 * s, 44.0 * s, 10.0 * s, frame(0.75));
        let g = crate::glyphs::icon(ic).to_string();
        let gw = p.width_k(&g, 18.0 * s, 1);
        p.text_k(&mut pm, &g, (bx + 22.0) * s - gw / 2.0, (by + 22.0) * s, 18.0 * s, text, 1);
        bx += 54.0;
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
