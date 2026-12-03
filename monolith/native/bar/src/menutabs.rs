//! Menus share one window with tabs (Settings → Menus & launcher, menus.tabs; the shell's Island
//! tab row): with it on, the menu that's open has a row of tabs above it, one for each menu, the
//! one showing lit; a click on one, or Tab and Shift+Tab, goes to it. The row is a subsurface of
//! the menu's own surface (it moves with it, on its commits).

use tiny_skia::PixmapMut;

use crate::draw::Painter;

/// the menus with a tab: (page, name, icon), in the shell's order
pub const PAGES: &[(&str, &str, &str)] = &[
    ("search", "Search", "search"), ("quick", "Control", "page_info"), ("calendar", "Calendar", "calendar_month"),
    ("network", "Network", "wifi"), ("media", "Media", "music_note"), ("gaming", "Gaming", "sports_esports"),
    ("tools", "Tools", "handyman"), ("wellbeing", "Wellbeing", "self_improvement"), ("clipboard", "Clipboard", "content_paste"),
    ("windows", "Windows", "select_window"), ("keys", "Keys", "keyboard_command_key"),
];

/// the row's height and how far above the menu it sits (logical)
pub const H: f32 = 38.0;
pub const GAP: f32 = 6.0;

/// whether the setting is on
pub fn on() -> bool { crate::settings::get("menus.tabs").as_bool() == Some(true) }

/// the row: a tab each across `w` (logical); returns each tab's (x, w) and page
pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, current: &str, hover: Option<usize>) -> Vec<(f32, f32, &'static str)> {
    canvas.fill(0);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let c = &p.colors;
    let (card, text, sel, hi) = (c.card(), c.text, c.m("secondary_container", (79, 79, 79), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0));
    Painter::pill(&mut pm, 0.0, 0.0, wf * s, hf * s, hf / 2.0 * s, crate::draw::rim(c.hair, card));
    Painter::pill(&mut pm, s, s, (wf - 2.0) * s, (hf - 2.0) * s, (hf / 2.0 - 1.0) * s, card);
    let n = PAGES.len() as f32;
    let tw = (wf - 8.0) / n;
    let mut out = Vec::new();
    for (i, (page, name, icon)) in PAGES.iter().enumerate() {
        let x = 4.0 + i as f32 * tw;
        let on = *page == current;
        if on { Painter::pill(&mut pm, x * s, 4.0 * s, tw * s, (hf - 8.0) * s, (hf / 2.0 - 4.0) * s, sel); }
        else if hover == Some(i) { Painter::pill(&mut pm, x * s, 4.0 * s, tw * s, (hf - 8.0) * s, (hf / 2.0 - 4.0) * s, hi); }
        // (the icon, and the name when there's room for it)
        let lw = p.width_k(name, 11.0 * s, if on { 5 } else { 0 }) / s;
        let with_name = tw >= lw + 34.0;
        let total = if with_name { 18.0 + 5.0 + lw } else { 18.0 };
        let x0 = x + (tw - total) / 2.0;
        crate::cc::glyph_f(p, &mut pm, icon, x0 + 9.0, hf / 2.0, 16.0, text, s, on);
        if with_name { p.text_k(&mut pm, name, (x0 + 23.0) * s, hf / 2.0 * s, 11.0 * s, text, if on { 5 } else { 0 }); }
        out.push((x, tw, *page));
    }
    out
}
