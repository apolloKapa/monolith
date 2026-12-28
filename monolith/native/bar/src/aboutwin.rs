//! "About this computer" (#98): a small window in the middle of the screen with the system's logo,
//! what the computer is and what's in it, as macOS's About This Mac has it. Opened by its module on
//! the bar (Settings → Bar → Layout & modules) or `monolith msg page computer`; More info is the
//! same facts and more, in Settings → General → Information. What's shown is read by pages.rs. Held
//! anywhere off its buttons it moves (main.rs: movable, start_move), and opens there after.

use tiny_skia::{Color, PixmapMut};

use crate::draw::{Motion, Painter, OUT_CUBIC};

pub const W: u32 = 440;
/// the top of the lines, a line's height, and what's under them
const ROWS: f32 = 218.0;
const LINE: f32 = 26.0;
const FOOT: f32 = 84.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit { Close, More, Switch(crate::wmswitch::Hit) }

#[derive(Default)]
pub struct State { pub hover: Option<Hit>, pub mo: Motion }
impl State { pub fn moving(&self) -> bool { self.mo.moving } }

/// "412 GB of 931 GB used" (the disk the system is on)
fn disk() -> Option<String> {
    let (used, all) = crate::wfaces::disk();
    if all == 0 { return None; }
    let g = |b: u64| { let g = b as f64 / 1073741824.0; if g >= 1000.0 { format!("{:.1} TiB", g / 1024.0) } else { format!("{g:.0} GiB") } };
    Some(crate::i18n::trf("{} of {} used", &[&g(used), &g(all)]))
}

/// the system's name for the top, the computer's under it, and the lines (the other way round
/// until #107: the big line was the computer's model, "QEMU Standard PC" or a board's number,
/// and the system's name, the one that's looked for, small under it)
fn facts() -> (String, String, Vec<(&'static str, String)>) {
    let a = crate::pages::about_now();
    let g = |k: &str| a.info.get(k).filter(|v| !v.trim().is_empty()).cloned();
    let dots = || "…".to_string();
    let mut rows: Vec<(&'static str, String)> = Vec::new();
    // (the same lines before they're read, so the window doesn't grow as they come in)
    if a.info.is_empty() { for l in ["CPU", "GPU", "Memory"] { rows.push((l, dots())); } }
    let mut rest = crate::pages::spec_rows(&a);
    rest.retain(|r| r.0 != "Computer" && !(r.0.is_empty() && a.info.is_empty()));
    let up = rest.iter().position(|r| r.0 == "Uptime").map(|i| rest.remove(i));
    let at = rest.iter().position(|r| r.0 == "Screens").unwrap_or(rest.len());
    // (a line for each screen: two of them on one were cut off)
    if let Some((_, all)) = rest.get(at).cloned() {
        rest.splice(at..=at, all.split(" · ").enumerate().map(|(i, one)| (if i == 0 { "Screens" } else { "" }, one.to_string())));
    }
    if let Some(d) = disk() { rest.insert(at, ("Disk", d)); }
    rows.extend(rest);
    rows.push(("Desktop", g("desk").unwrap_or_else(|| crate::pages::wm_name(crate::pages::wm_key()).to_string())));
    rows.push(("Monolith", crate::pages::version()));
    rows.push(("Kernel", g("kernel").unwrap_or_else(dots)));
    match up { Some(u) => rows.push(u), None if a.info.is_empty() => rows.push(("Uptime", dots())), None => {} }
    let name = g("host").or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())).unwrap_or_else(|| "…".into());
    (g("os").unwrap_or_else(dots), if a.info.is_empty() { dots() } else { name }, rows)
}

/// how tall it is with what's known now
pub fn height() -> u32 { (ROWS + facts().2.len() as f32 * LINE + FOOT) as u32 }

/// the window; where its buttons are (logical)
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, st: &mut State) -> Vec<(f32, f32, f32, f32, Hit)> {
    let mut hits = Vec::new();
    st.mo.begin();
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return hits };
    pm.fill(Color::TRANSPARENT);
    let (wl, hl) = (w as f32 / s, h as f32 / s);
    let (os, name, rows) = facts();
    let c = &p.colors;
    let (text, accent, frame, hair) = (c.text, c.accent, c.frame(), c.hair);
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    let highest = c.m("surface_container_highest", (42, 42, 42), 1.0);
    let ink = c.m("on_primary", (0, 0, 0), 1.0);
    let r = crate::draw::theme_corner(80.0, 12.0);
    let (ow, oc) = crate::draw::outline(text, accent);
    crate::prefs::boxed(&mut pm, 0.0, 0.0, wl, hl, r, frame, ow.max(1.0), crate::draw::rim(if ow > 0.0 { oc } else { hair }, frame), s);
    crate::finish::panel(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s, s, accent);
    crate::finish::glass_pane(&mut pm, s, s, (wl - 2.0) * s, (hl - 2.0) * s, (r - 1.0).max(0.0) * s);

    // (how much further in everything by a corner sits: as far as Roundness makes it cut in)
    let e = (crate::draw::pad_in(r, wl, hl, 14.0) - 14.0).max(0.0);
    let hk = st.mo.to(crate::draw::mid("aboutx", 0), (st.hover == Some(Hit::Close)) as u8 as f32, 150.0, OUT_CUBIC);
    if hk > 0.01 { let mut b = highest; b.set_alpha(b.alpha() * hk); Painter::pill(&mut pm, (wl - 46.0 - e) * s, (12.0 + e) * s, 32.0 * s, 32.0 * s, 16.0 * s, b); }
    crate::cc::glyph_f(p, &mut pm, "close", wl - 30.0 - e, 28.0 + e, 20.0, crate::draw::lerp(sub, text, hk), s, false);
    hits.push((wl - 48.0 - e, 10.0 + e, 36.0, 36.0, Hit::Close));

    // the system's logo, the system, the computer
    let logo = crate::desk::distro_auto();
    p.logos_ready(&[logo], 92.0 * s);
    let g = logo.to_string();
    let gw = p.width_k(&g, 92.0 * s, 4);
    p.text_k(&mut pm, &g, (wl * s - gw) / 2.0, 82.0 * s, 92.0 * s, accent, 4);
    let mid = |p: &mut Painter, pm: &mut PixmapMut, t: &str, y: f32, px: f32, col: Color, wt: u8| {
        let t = p.fit(t, px * s, wt, (wl - 56.0) * s);
        let tw = p.width_k(&t, px * s, wt);
        p.text_k(pm, &t, (wl * s - tw) / 2.0, y * s, px * s, col, wt);
    };
    // (a long name smaller, down to 14, before any of it is cut off)
    let nw = p.width_k(&os, 20.0 * s, 5) / s;
    mid(p, &mut pm, &os, 156.0, (19.6 * (wl - 56.0) / nw.max(1.0)).clamp(12.0, 20.0), text, 5);
    mid(p, &mut pm, &name, 181.0, 13.0, sub, 0);

    // what's in it: what a line is up to the middle's left, the rest after it
    // (as wide as the longest of them, in any language)
    let widest = rows.iter().map(|r| p.width_k(crate::i18n::tr(r.0), 12.5 * s, 5) / s).fold(0.0f32, f32::max);
    let col = (widest + 30.0).clamp(134.0, 200.0);
    for (i, (label, val)) in rows.iter().enumerate() {
        let y = ROWS + i as f32 * LINE + LINE / 2.0;
        let l = p.fit(label, 12.5 * s, 5, (col - 28.0) * s);
        let lw = p.width_k(&l, 12.5 * s, 5);
        p.text_k(&mut pm, &l, col * s - lw, y * s, 12.5 * s, text, 5);
        let v = p.fit(val, 12.5 * s, 0, (wl - col - 14.0 - 24.0) * s);
        p.text_k(&mut pm, &v, (col + 14.0) * s, y * s, 12.5 * s, sub, 0);
    }

    // More info
    let bw = crate::prefs::button_w(p, "More info", "info", s);
    let (bx, by) = ((wl - bw) / 2.0, hl - 42.0);
    let bk = st.mo.to(crate::draw::mid("aboutmore", 0), (st.hover == Some(Hit::More)) as u8 as f32, 150.0, OUT_CUBIC);
    crate::prefs::button(p, &mut pm, bx, by, bw, "More info", "info", accent, ink, bk, 0.0, s);
    hits.push((bx, by - 20.0, bw, 40.0, Hit::More));
    hits
}

#[cfg(test)]
mod tests {
    /// its lines fit in it, and its buttons are on it
    #[test]
    fn it_fits() {
        let mut p = crate::draw::Painter::new();
        let h = super::height();
        for s in [1u32, 2] {
            let (w, hh) = (super::W * s, h * s);
            let mut px = vec![0u8; (w * hh * 4) as usize];
            let hits = super::paint(&mut p, &mut px, w, hh, s as f32, &mut super::State::default());
            assert_eq!(hits.len(), 2);
            for b in &hits { assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= super::W as f32 && b.1 + b.3 <= h as f32, "{b:?}"); }
            assert!(px.iter().any(|b| *b != 0));
        }
    }
}
