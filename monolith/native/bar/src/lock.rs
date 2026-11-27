//! The lock screen: the compositor's secure lock (ext-session-lock: nothing else can show or take
//! input until it's unlocked), your wallpaper blurred and darkened behind a clock and a password
//! field, the password checked by PAM (the "monolith" service, as the shell's lock screen) on a
//! thread of its own. Everything it holds goes when it unlocks.

use std::path::PathBuf;

use tiny_skia::{FilterQuality, Pixmap, PixmapMut, PixmapPaint, Transform};

use crate::draw::Painter;

/// your login name
pub fn user() -> String {
    std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| {
        unsafe {
            let pw = libc::getpwuid(libc::getuid());
            if pw.is_null() { return String::new(); }
            std::ffi::CStr::from_ptr((*pw).pw_name).to_string_lossy().to_string()
        }
    })
}

/// the password right? (blocking: call it off the main thread)
pub fn check(user: &str, password: &str) -> bool {
    use pam_client::{conv_mock::Conversation, Context, Flag};
    let Ok(mut ctx) = Context::new("monolith", Some(user), Conversation::with_credentials(user, password)) else { return false };
    ctx.authenticate(Flag::NONE).is_ok() && ctx.acct_mgmt(Flag::NONE).is_ok()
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

/// the backdrop for a monitor `w` x `h`: the wallpaper small, blurred, darkened, drawn back at
/// full size (the scaling up is most of the blur); plain dark without a wallpaper
pub fn backdrop(path: Option<&PathBuf>, w: u32, h: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let (sw, sh) = ((w / 10).max(8), (h / 10).max(8));
    let small = path.and_then(|p| crate::wall::render(p, sw, sh));
    match small {
        Some(mut px) => {
            blur(&mut px, sw as usize, sh as usize, 3, 2);
            for p in px.chunks_exact_mut(4) { for c in 0..3 { p[c] = (p[c] as u32 * 55 / 100) as u8; } p[3] = 255; }
            let src = Pixmap::from_vec(px, tiny_skia::IntSize::from_wh(sw, sh)?)?;
            let (kx, ky) = (w as f32 / sw as f32, h as f32 / sh as f32);
            out.draw_pixmap(0, 0, src.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, Transform::from_scale(kx, ky), None);
        }
        None => out.fill(crate::draw::c(12, 12, 14, 255)),
    }
    Some(out)
}

pub struct View<'a> {
    pub clock: &'a str,
    pub date: &'a str,
    pub typed: usize,
    pub message: &'a str,
    pub checking: bool,
    pub wrong: bool,
}

/// the lock screen on `canvas` (its backdrop first, then the clock and the field)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, back: &Pixmap, v: &View) {
    canvas.copy_from_slice(back.data());
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return };
    let (wf, hf) = (w as f32, h as f32);
    let (text, dim) = (crate::draw::c(255, 255, 255, 255), crate::draw::c(255, 255, 255, 170));
    // the time, big, and the date
    let cpx = 96.0 * s;
    let cw = p.width(v.clock, cpx);
    p.text(&mut pm, v.clock, (wf - cw) / 2.0, hf * 0.34, cpx, text, false);
    let dw = p.width(v.date, 18.0 * s);
    p.text(&mut pm, v.date, (wf - dw) / 2.0, hf * 0.34 + 74.0 * s, 18.0 * s, dim, false);
    // the field: a dot a letter, or what to do
    let (fw, fh) = (340.0 * s, 52.0 * s);
    let (fx, fy) = ((wf - fw) / 2.0, hf * 0.58);
    Painter::pill(&mut pm, fx, fy, fw, fh, fh / 2.0, crate::draw::c(255, 255, 255, if v.wrong { 70 } else { 34 }));
    Painter::pill(&mut pm, fx + s, fy + s, fw - 2.0 * s, fh - 2.0 * s, fh / 2.0 - s, crate::draw::c(10, 10, 12, 170));
    let mid = fy + fh / 2.0;
    if v.typed == 0 {
        let hint = if v.checking { "Checking…" } else { "Type your password" };
        let hw = p.width(hint, 15.0 * s);
        p.text(&mut pm, hint, (wf - hw) / 2.0, mid, 15.0 * s, dim, false);
    } else {
        let n = v.typed.min(24);
        let (d, gap) = (9.0 * s, 7.0 * s);
        let total = n as f32 * d + (n.saturating_sub(1)) as f32 * gap;
        let mut x = (wf - total) / 2.0;
        for _ in 0..n { Painter::pill(&mut pm, x, mid - d / 2.0, d, d, d / 2.0, if v.checking { dim } else { text }); x += d + gap; }
    }
    if !v.message.is_empty() {
        let mw = p.width(v.message, 14.0 * s);
        p.text(&mut pm, v.message, (wf - mw) / 2.0, fy + fh + 26.0 * s, 14.0 * s, if v.wrong { crate::draw::c(255, 180, 171, 255) } else { dim }, false);
    }
}
