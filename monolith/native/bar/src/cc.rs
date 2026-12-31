//! The control center (hub/QuickPage.qml + hub/cc/Controls.qml, with your look): the header,
//! you and the time you've been up, the tabs, nine tiles (Wi-Fi, Bluetooth, Do not disturb,
//! Night light, Stay awake, Airplane mode, Power mode, Keyboard, Record), the levels (volume,
//! microphone, brightness: wavy), the media card and the power row. Sizes as the shell's.

use crate::i18n::Caps as _;
use tiny_skia::{Color, LineCap, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::Painter;
use crate::glyphs::icon;

/// its two newer layouts: the pages in a list on top, or at the side
#[path = "hublook.rs"]
pub mod hublook;

pub const PAGE_W: f32 = 1040.0;
pub const PAD: f32 = 11.0;
pub const W: u32 = (PAGE_W + 2.0 * PAD) as u32 + 1;
const NAV_Y: f32 = 66.0;
/// Controls, Overview, Monitor and Gaming as the concept lays them out (#61): 1063 × 636, their one
/// header row, their content from 22 to 1041 across and from 90 to 618 down
const TOP_Y: f32 = 90.0;
const LX: f32 = 22.0;
pub const H: u32 = 636;

/// the Calendar page's size in each of its looks
pub fn cal_size(orbit: bool) -> (u32, u32) { if orbit { (W, H) } else { ((780.0 + 2.0 * PAD) as u32 + 1, (NAV_Y + 490.0 + 10.0) as u32) } }

/// its height on a tab (the shell's page grows and shrinks with what's on it)
pub fn height(tab: usize) -> u32 { hublook::tall(tab, height0(tab)) }
fn height0(tab: usize) -> u32 {
    match tab { 9 => 430, 10 => 460, 8 => (NAV_Y + crate::toolspage::H + 10.0) as u32, 7 => (NAV_Y + crate::wellpage::H + 10.0) as u32, 4 => cal_size(crate::calpage::orbit_on()).1, 3 => H + GAME_TABS as u32, _ => H }
}

/// the Gaming tab's own row of pages (Play, then every page of Settings → Gaming): how much taller it makes the tab
const GAME_TABS: f32 = 50.0;
/// those pages: Settings' tab, what it's called, its icon ("" : the games and game mode)
pub const GAME_PAGES: [(&str, &str, &str); 4] = [("", "Play", "sports_esports"), ("hud", "Performance overlay", "speed"), ("pad", "Keys on screen", "keyboard"), ("clips", "Clips", "movie")];
/// a page of Settings shown in a menu: its state, where its controls went
pub type Guest = (std::cell::RefCell<crate::prefs::Prefs>, std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::prefs::Hit)>>);

/// what the Overview and Monitor tabs show
#[derive(Default)]
pub struct Extra<'a> {
    pub weather: Option<&'a crate::desk::Weather>,
    /// (the clipboard: no longer on Overview since #61, its own menu has it; main.rs still fills it)
    #[allow(dead_code)]
    pub clips: &'a [String],
    pub info: &'a [(String, String)],
    pub stats: Option<&'a crate::stats::Stats>,
    pub disks: &'a [(String, u64, u64)],
    pub pings: &'a [f32],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Tile(usize), Level(usize), LevelIcon(usize), Tab(usize), Prev, Play, Next, Expand, Power(usize), Avatar, Calendar,
    GameMode, GameSetting(usize), HudEdit(usize), GamePage(usize), Kill, Lact, Steam, MonthPrev, MonthNext,
    /// the Calendar page (#78): back to today, its look (Orbit: true), a day of the 42, the public
    /// holidays' setting (#84)
    MonthToday, CalLook(bool), CalDay(usize), CalHolidays,
    /// Gaming (#61): a recent game's Play, a power profile picked
    Game(usize), Profile(usize),
    /// the newer layouts (#120): the greeting's buttons (settings, the power buttons, close), the
    /// lyrics' translation on or off, a clipboard entry, all of the clipboard
    Settings, PowerMenu, Close, Translate, Clip(usize), ClipX(usize), ClipAll,
    /// the song's line on Controls (held, it follows the pointer), the weather's place shown for a moment
    Song, Place }

/// a page's width (the shell's hub pages each have theirs; Gaming is a tab like the first three (#61)): 4 Calendar
pub fn width(tab: usize) -> u32 { hublook::wide(tab, width0(tab)) }
fn width0(tab: usize) -> u32 { match tab { 9 | 10 => 480, 8 => (crate::toolspage::W + 2.0 * PAD) as u32 + 1, 7 => (crate::wellpage::W + 2.0 * PAD) as u32 + 1, 4 => cal_size(crate::calpage::orbit_on()).0, 5 => crate::netpage::W, 6 => crate::mediapage::W, _ => W } }

/// the Media page's height (with a song, or not)
pub fn media_height(playing: bool) -> u32 { hublook::tall(6, (NAV_Y + crate::mediapage::page_h(playing) + 10.0).ceil() as u32) }

/// the Network page's height for its content (the shell caps the page at 600)
pub fn net_height(content: f32) -> u32 { hublook::tall(5, (NAV_Y + content.min(600.0) + 10.0).ceil() as u32) }

/// game mode and its settings, as the Gaming page shows them
#[derive(Clone, Default)]
pub struct Gaming { pub clips: bool, pub active: bool, pub overlay: bool, pub keys: bool, pub overlay_game: bool, pub keys_game: bool, pub lean: bool, pub hide_island: bool, pub armed: bool, pub focused_app: String }

pub struct View<'a> {
    /// what moves by itself on it (tiles, tabs, buttons: the shell's Behaviors), and what's held
    pub motion: &'a std::cell::RefCell<crate::draw::Motion>,
    pub pressed: Option<Hit>,
    pub data: &'a crate::hub::Data,
    pub dnd: bool,
    pub hover: Option<Hit>,
    /// a level being dragged: which, to what
    pub drag: Option<(usize, f32)>,
    pub brightness: f32,
    pub avatar: Option<&'a tiny_skia::Pixmap>,
    pub user: &'a str,
    pub date: &'a str,
    pub uptime: &'a str,
    pub layout: &'a str,
    pub tab: usize,
    pub extra: Extra<'a>,
    pub gaming: &'a Gaming,
    /// the Gaming tab's page (GAME_PAGES), and the page of Settings it shows
    pub game_page: usize,
    pub guest: Option<&'a Guest>,
    /// the stay-awake tile
    pub awake: bool,
    /// the night light on, a recording's seconds
    pub night: bool,
    pub recording: Option<u64>,
    /// a power button held (which, how far: 0..1), or one let go too soon (it says "Hold…")
    pub hold: Option<(usize, f32)>,
    pub hint: Option<usize>,
    /// the Calendar page's month (0: this one)
    pub cal: &'a std::cell::RefCell<crate::calpage::Cal>,
    /// the Network page: its data, state, where its controls went, the one hovered
    /// the Media page: what it shows, where its controls went
    pub media: Option<(crate::mediapage::View<'a>, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::mediapage::Hit)>>)>,
    /// the Wellbeing page: the screen time, how many days back, whether its week is shown, the apps' names, the one hovered, where its controls went
    /// Tools: its state, the timer, the notes, what's under the pointer, its controls
    /// the Convert and Download menus: their settings, what's under the pointer, their buttons
    pub tool: Option<(&'a serde_json::Value, Option<u8>, &'a std::cell::RefCell<crate::faces::Buttons>)>,
    pub tools: Option<(&'a crate::toolspage::Tools, crate::toolspage::Timer, &'a [crate::toolspage::Note], Option<crate::toolspage::Hit>, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::toolspage::Hit)>>)>,
    pub well: Option<(&'a serde_json::Value, i64, bool, &'a [(String, String)], Option<crate::wellpage::Hit>, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::wellpage::Hit)>>)>,
    pub net: Option<(&'a crate::netpage::Data, &'a crate::netpage::State, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::netpage::Hit)>>, Option<&'a crate::netpage::Hit>)>,
}

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn clear(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    crate::draw::Painter::clear_box(pm, x, y, w, h, r);
}
thread_local! { static LINED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// while this is held, cards have their line with windows' borders off too: the newer control
/// center's cards are told apart by it
pub struct Lined;
pub fn lined() -> Lined { LINED.set(true); Lined }
impl Drop for Lined { fn drop(&mut self) { LINED.set(false); } }
/// a box with the style's 1 px edge
pub fn edged(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, body: Color, edge: Color) {
    // (no outline in this style: the body right to the edge. Inset under a see-through outline it
    // left a 1 px ring the blur showed through, a light line along the window's straight edges)
    // (Windows → Borders off: no line around Monolith's windows either)
    if edge.alpha() <= 0.003 || !(crate::draw::edges() || LINED.get()) { Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, body); return; }
    // (the Fluid style's bubbles: the body over its outline, no hole cut (a hole is a plain rounded
    // box: the bubble's corners would show through))
    if crate::draw::look().blobs {
        Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, edge);
        let opaque = Color::from_rgba(body.red(), body.green(), body.blue(), 1.0).unwrap_or(body);
        Painter::pill(pm, (x + 1.0) * s, (y + 1.0) * s, (w - 2.0) * s, (h - 2.0) * s, (r - 1.0) * s, opaque);
        return;
    }
    // (edge and body in one go: cut out and filled, its corners came out whiter and grainy)
    Painter::outlined(pm, x * s, y * s, w * s, h * s, r * s, body, s, edge);
}
fn centered(p: &mut Painter, pm: &mut PixmapMut, t: &str, cx: f32, mid: f32, px: f32, col: Color, k: u8, s: f32) {
    let w = p.width_k(t, px * s, k);
    p.text_k(pm, t, cx * s - w / 2.0, mid * s, px * s, col, k);
}
pub fn glyph(p: &mut Painter, pm: &mut PixmapMut, name: &str, cx: f32, mid: f32, px: f32, col: Color, s: f32) { glyph_f(p, pm, name, cx, mid, px, col, s, false) }
/// an icon, filled (the shell's `filled: true`) or not
#[allow(clippy::too_many_arguments)]
pub fn glyph_f(p: &mut Painter, pm: &mut PixmapMut, name: &str, cx: f32, mid: f32, px: f32, col: Color, s: f32, filled: bool) {
    // (not in the icon font: drawn)
    if name == crate::cat::MODULE { crate::cat::icon(pm, cx * s, mid * s, px * s, col); return; }
    let g = icon(name).to_string();
    let k = if filled { 6 } else { 1 };
    let w = p.width_k(&g, px * s, k);
    p.text_k(pm, &g, cx * s - w / 2.0, mid * s, px * s, col, k);
}

/// a wavy level (WavyBar + its handle): `to` 0..1 along `len`
#[allow(clippy::too_many_arguments)]
pub fn wavy(pm: &mut PixmapMut, x: f32, mid: f32, len: f32, to: f32, s: f32, col: Color, track: Color) {
    // (wavy lines off, Settings → Appearance: it runs straight)
    let (thick, gap, amp, wl) = (4.0, 7.0, if crate::draw::look().wavy { 3.2f32 } else { 0.0 }, 32.0f32);
    let hi = to.clamp(0.0, 1.0) * len;
    let (wa, wb, rb) = (0.0f32, (hi - gap).max(0.0), hi + gap);
    let stroke = |pm: &mut PixmapMut, pb: PathBuilder, col: Color| {
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pm.stroke_path(&path, &paint, &Stroke { width: thick * s, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
    };
    if len - rb > 1.0 {
        let mut pb = PathBuilder::new();
        pb.move_to((x + rb.min(len)) * s, mid * s);
        pb.line_to((x + len) * s, mid * s);
        stroke(pm, pb, track);
    }
    if wb - wa >= 1.0 {
        let edge = 10.0f32.min((wb - wa) / 2.0);
        let k2 = std::f32::consts::TAU / wl;
        let mut pb = PathBuilder::new();
        let mut xx = wa;
        let mut first = true;
        loop {
            let px = xx.min(wb);
            let k = 1.0f32.min((px - wa) / edge).min((wb - px) / edge);
            let y = mid + amp * k * (px * k2).sin();
            if first { pb.move_to((x + px) * s, y * s); first = false; } else { pb.line_to((x + px) * s, y * s); }
            if px >= wb { break; }
            xx += 2.0;
        }
        stroke(pm, pb, col);
    }
    Painter::pill(pm, (x + hi - 3.0) * s, (mid - 12.0) * s, 6.0 * s, 24.0 * s, 3.0 * s, col);
}

thread_local! { static LAST_TAB: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) }; }

/// a page of the control center coming in (0 → 1) after its tab is picked
fn page_k(v: &View) -> (f32, bool) {
    use crate::draw::{mid as id, STANDARD};
    let mut mo = v.motion.borrow_mut();
    let was = LAST_TAB.with(|c| c.replace(v.tab));
    if was != v.tab && was != usize::MAX { mo.set(id("ccpg", 0), 0.0); }
    // (a calm rise: the standard curve, a little longer and a little less far (#61))
    let (ms, curve) = if hublook::on(v.tab) { hublook::turn() } else { (380.0, STANDARD) };
    let k = mo.to(id("ccpg", 0), 1.0, ms, curve);
    (k, k < 0.999)
}

/// what's on `pm` now, only `k` of it over what was there before; along its right and bottom sides
/// (`rim` wide) what was there
fn blend_from(pm: &mut PixmapMut, was: &[u8], k: f32, rim: usize) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let a = (k.clamp(0.0, 1.0) * 256.0) as u16;
    let (row, n) = (w * 4, w.saturating_sub(rim) * 4);
    for (y, (d, b)) in pm.data_mut().chunks_exact_mut(row).zip(was.chunks_exact(row)).enumerate() {
        if y + rim >= h { d.copy_from_slice(b); continue; }
        d[n..].copy_from_slice(&b[n..]);
        if a < 256 { for (px, &b) in d[..n].iter_mut().zip(&b[..n]) { *px = ((b as u16 * (256 - a) + *px as u16 * a) >> 8) as u8; } }
    }
}
/// `src` from the left top, `k` as solid as it is, cut `rim` before `pm` ends; `split`: what's right
/// of the first in it, the second further to the left, as solid as the third
fn blit_faded(pm: &mut PixmapMut, src: &tiny_skia::Pixmap, k: f32, rim: usize, split: Option<(usize, usize, f32)>) {
    let a = (k.clamp(0.0, 1.0) * 256.0) as u32;
    let (dw, dh, sw) = (pm.width() as usize, pm.height() as usize, src.width() as usize);
    let end = dw.saturating_sub(rim);
    // (each piece: from where in the source, to where, how wide)
    let (cut, by, ka) = split.map_or((sw, 0, 0.0), |t| (t.0.min(sw), t.1, t.2));
    let to = cut.saturating_sub(by);
    let pieces = [(0, 0, cut.min(end), a), (cut, to, (sw - cut).min(end.saturating_sub(to)), (ka.clamp(0.0, 1.0) * 256.0) as u32)];
    for (d, o) in pm.data_mut().chunks_exact_mut(dw * 4).zip(src.data().chunks_exact(sw * 4)).take(dh.saturating_sub(rim)) {
        for (from, to, n, a) in pieces {
            if a == 0 || n == 0 { continue; }
            for (d, o) in d[to * 4..(to + n) * 4].chunks_exact_mut(4).zip(o[from * 4..(from + n) * 4].chunks_exact(4)) {
                let oa = o[3] as u32 * a >> 8;
                if oa == 0 { continue; }
                for c in 0..4 { d[c] = ((o[c] as u32 * a >> 8) + d[c] as u32 * (255 - oa) / 255).min(255) as u8; }
            }
        }
    }
}

/// the page drawn over `bg` (the panel as it was before the page) coming in: faint and a little
/// low at first, rising into place (as the shell's pages did, each part rising in)
fn page_in(pm: &mut PixmapMut, bg: &[u8], top: f32, s: f32, k: f32) {
    if k >= 0.999 || bg.len() != pm.data_mut().len() { return; }
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let row = w * 4;
    let y0 = (top * s).max(0.0) as usize;
    let off = ((1.0 - k) * 10.0 * s).round() as usize;
    let a = (k.clamp(0.0, 1.0) * 256.0) as u32;
    let d = pm.data_mut();
    let (ka, kb) = (a as u16, (256 - a) as u16);
    // (from the bottom up: each row takes the one `off` above it, not yet changed; whole rows at a
    // time (byte by byte with indexes it cost 0.8 ms a frame))
    for y in (y0..h).rev() {
        let o = y * row;
        if y >= y0 + off {
            let src = (y - off) * row;
            let (above, here) = d.split_at_mut(o);
            let back = &bg[o..o + row];
            if off == 0 {
                // (in place: the page's own row is where it goes)
                for (px, &b) in here[..row].iter_mut().zip(back) { *px = ((b as u16 * kb + *px as u16 * ka) >> 8) as u8; }
            } else {
                for ((px, &b), &c) in here[..row].iter_mut().zip(back).zip(&above[src..src + row]) { *px = ((b as u16 * kb + c as u16 * ka) >> 8) as u8; }
            }
        } else {
            d[o..o + row].copy_from_slice(&bg[o..o + row]);
        }
    }
}

pub fn paint(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View) -> Vec<(f32, f32, f32, f32, Hit)> {
    if hublook::on(v.tab) { hublook::paint(p, canvas, w, h, s, progress, v) } else { paint_page(p, canvas, w, h, s, progress, v, None) }
}

/// the panel every page is on, `dy` lower while it comes in
fn back(p: &mut Painter, pm: &mut PixmapMut, wf: f32, hf: f32, dy: f32, s: f32) {
    let (text, accent) = (p.colors.text, p.colors.accent);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(pm) { edged(pm, 0.0, dy, wf, hf - dy, 16.0, s, p.colors.card(), edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, (dy + 1.0) * s, (wf - 2.0) * s, (hf - dy - 2.0) * s, 15.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 15.0 * s, s, accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 15.0 * s);
    crate::finish::lava(pm, bx, by, bw, bh, accent, crate::draw::clock_s());
    crate::finish::waves(pm, bx, by, bw, bh, accent, crate::draw::clock_s(), 1.0);
}

/// a page on its own panel, or (`inside`: how far down it starts, how wide and tall it is) alone,
/// in one of the newer layouts, which have the panel, the list and the page's coming in themselves
#[allow(clippy::too_many_arguments)]
fn paint_page(p: &mut Painter, canvas: &mut [u8], w: u32, h: u32, s: f32, progress: f32, v: &View, inside: Option<(f32, f32, f32)>) -> Vec<(f32, f32, f32, f32, Hit)> {
    let alone = inside.is_none();
    if alone { canvas.fill(0); }
    // (the Fluid style: its cards, tiles and buttons bubbles)
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    let (pg_k, pg_moving) = if alone { page_k(v) } else { (1.0, false) };
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wf, hf) = inside.map_or((w as f32 / s, h as f32 / s), |i| (i.1, i.2));
    let d = v.data;
    let mut hits = Vec::new();
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_box = p.colors.m("primary_container", (100, 100, 100), 1.0);
    let on_text = p.colors.m("on_primary_container", (0, 0, 0), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    let dy = inside.map_or((1.0 - progress) * 14.0, |i| i.0);
    let progress = if alone { progress } else { 1.0 };
    if alone { back(p, pm, wf, hf, dy, s); }
    let y0 = dy;
    // the header: the page's icon on the accent, its name
    let (pic, name) = match v.tab { 3 => ("sports_esports", "Gaming"), 4 => ("calendar_month", "Calendar"), 5 => ("wifi", "Network"), 6 => ("music_note", "Media"), 7 => ("self_improvement", "Wellbeing"), 8 => ("handyman", "Tools"), _ => ("page_info", "Control center") };
    // (the Fluid style's Controls page is laid out as its concept: controls_fluid draws all of it)
    let fluid_controls = alone && crate::draw::look().blobs && v.tab == 0;
    // (Controls, Overview, Monitor and Gaming: one header row of their own, head_row (#61))
    if v.tab >= 9 {
        // (Convert, Download: as their widgets are, on the menu's own panel; in from its corners as far as Roundness needs)
        if let Some((o, hover, th)) = v.tool {
            let song = crate::widgets::Media::default();
            let n = crate::faces::Now { hms: (0, 0, 0), user: "", notes: 0, media: &song, art: None, hover, avatar: None, volume: 0.0, levels: &[], hold: None, o, frost: false, sys: Default::default(), weather: None, feed: &[], editing: false, fp: Default::default() };
            let by = (crate::draw::pad_in(16.0, wf, hf, 14.0) - 14.0).max(4.0);
            let (iw, ih) = (((wf - 2.0 * by) * s) as u32, ((hf - 2.0 * by) * s) as u32);
            if let Some(mut inner) = tiny_skia::Pixmap::new(iw.max(1), ih.max(1)) {
                let mut m = inner.as_mut();
                let mut l = if v.tab == 9 { crate::wconvert::inside(p, &mut m, iw as f32, ih as f32, s, &n, crate::wconvert::MENU) }
                    else { crate::wdownload::inside(p, &mut m, iw as f32, ih as f32, s, &n, crate::wconvert::MENU_DOWN) };
                for b in &mut l { b.0 += by; b.1 += by; }
                *th.borrow_mut() = l;
                crate::draw::blit_over(pm, &inner, (by * s) as i32, ((y0 + by) * s) as i32, None);
            }
        }
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    if v.tab >= 4 {
        // (in from the panel's corner as far as it needs: Roundness)
        let t0 = (crate::draw::pad_in(16.0, wf, hf, PAD) + 8.0).max(19.0);
        if alone {
            Painter::pill(pm, t0 * s, (y0 + t0) * s, 32.0 * s, 32.0 * s, 8.0 * s, accent);
            glyph_f(p, pm, pic, t0 + 16.0, y0 + t0 + 16.0, 20.0, on_accent, s, true);
            p.text_k(pm, name, (t0 + 38.0) * s, (y0 + t0 + 16.0) * s, 18.0 * s, text, 0);
        }
        // (beside the list its name is lit there already: only over a page whose title row has buttons)
        else if matches!(v.tab, 4 | 7) { p.text_k(pm, name, t0 * s, (y0 + t0 + 16.0) * s, 18.0 * s, text, 5); }
    }
    // (the other menus' pages come in the same way: over the panel and its title as they are without them)
    let head_bg = if pg_moving && v.tab >= 5 { pm.data_mut().to_vec() } else { Vec::new() };
    if v.tab == 8 {
        if let Some((t, timer, notes, hov, th)) = &v.tools { *th.borrow_mut() = crate::toolspage::draw(p, pm, y0 + NAV_Y, s, wf, t, *timer, notes, *hov); }
        page_in(pm, &head_bg, y0 + NAV_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    if v.tab == 7 {
        if let Some((d, back, _, names, hov, wh)) = &v.well {
            let name = |id: &str| names.iter().find(|(k, _)| k.eq_ignore_ascii_case(&crate::appmatch::home(id))).map(|(_, n)| n.clone()).unwrap_or_else(|| pretty_id(id));
            *wh.borrow_mut() = crate::wellpage::draw(p, pm, y0 + NAV_Y, s, wf, d, *back, &name, *hov);
        }
        page_in(pm, &head_bg, y0 + NAV_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    if v.tab == 6 {
        if let Some((mv, mh)) = &v.media {
            let pos = v.motion.borrow_mut().to(crate::draw::mid("mediatab", 0), mv.tab as f32, 260.0, crate::draw::OUT_CUBIC);
            // (its controls as this picture has them: forgotten only here, where it's drawn. Forgotten
            // with every frame, a frame that only blends two pictures left none, and with the page
            // drawn once a second the equaliser's controls were mostly not there to press)
            let mut hh = mh.borrow_mut();
            hh.clear();
            crate::mediapage::draw(p, pm, y0 + NAV_Y, s, (wf, hf), mv, &mut hh, pos);
        }
        page_in(pm, &head_bg, y0 + NAV_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    if v.tab == 5 {
        // (the Network page draws itself, into its own hits; cut at the page's bottom)
        if let Some((d, st, nh, nhov)) = v.net {
            let ph = hf - (y0 + NAV_Y) - 10.0;
            if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                // (a tab picked: the highlight glides to it and its page slides in from that side; the
                // page before isn't shown under it, the two ran through each other)
                let pos = v.motion.borrow_mut().to(crate::draw::mid("nettab", 0), st.tab as f32, 260.0, crate::draw::OUT_CUBIC);
                let off = pos - st.tab as f32;
                let mut hh = nh.borrow_mut();
                hh.clear();
                // (scrolled: drawn from higher up, its hits only where it shows (#430))
                let sc = st.scroll.get().clamp(0.0, st.max_scroll.get());
                let full = crate::netpage::draw(p, &mut layer.as_mut(), y0 + NAV_Y - sc, s, wf - 2.0 * PAD, d, st, nhov, &mut hh, true, pos);
                st.max_scroll.set((full - ph).max(0.0));
                // (a row just opened: scrolled to show it whole, and drawn again there)
                if *st.open_seen.borrow() != st.open {
                    *st.open_seen.borrow_mut() = st.open.clone();
                    let (a, b) = st.open_span.get();
                    let want = if st.open.is_none() { sc } else if b - sc > ph { b - ph } else if a < sc { a } else { sc };
                    let want = want.clamp(0.0, st.max_scroll.get());
                    if (want - sc).abs() > 0.5 {
                        st.scroll.set(want);
                        layer.fill(tiny_skia::Color::TRANSPARENT);
                        hh.clear();
                        crate::netpage::draw(p, &mut layer.as_mut(), y0 + NAV_Y - want, s, wf - 2.0 * PAD, d, st, nhov, &mut hh, true, pos);
                    }
                }
                // (everywhere the keyboard can go, from the page's top; what it's on scrolled to, once)
                let mut top = y0 + NAV_Y - st.scroll.get().clamp(0.0, st.max_scroll.get());
                let keep = |hh: &Vec<crate::netpage::Spot>, top: f32| *st.spots.borrow_mut() = hh.iter().map(|t| (t.0, t.1 - top, t.2, t.3, t.4.clone())).collect();
                keep(&hh, top);
                if !st.focus_seen.replace(true) {
                    let at = st.focus.as_ref().and_then(|f| st.spots.borrow().iter().find(|t| &t.4 == f).map(|t| (t.1, t.1 + t.3)));
                    if let Some((a, b)) = at {
                        let sc = st.scroll.get();
                        let want = if b + 10.0 - sc > ph { b + 10.0 - ph } else if a - 10.0 < sc { a - 10.0 } else { sc }.clamp(0.0, st.max_scroll.get());
                        if (want - sc).abs() > 0.5 {
                            st.scroll.set(want);
                            top = y0 + NAV_Y - want;
                            layer.fill(tiny_skia::Color::TRANSPARENT);
                            hh.clear();
                            crate::netpage::draw(p, &mut layer.as_mut(), top, s, wf - 2.0 * PAD, d, st, nhov, &mut hh, true, pos);
                            keep(&hh, top);
                        }
                    }
                }
                crate::netpage::ring(p, &mut layer.as_mut(), st, top, wf - 2.0 * PAD, s);
                let (vt, vb) = (y0 + NAV_Y, y0 + NAV_Y + ph);
                hh.retain_mut(|t| { let (a, b) = (t.1.max(vt), (t.1 + t.3).min(vb)); t.3 = b - a; t.1 = a; b > a });
                if off.abs() > 0.004 {
                    let cut = y0 + NAV_Y + 46.0;
                    // (the page sliding in: its hits moved with it, a quick click on a moving switch
                    // missed it (#435))
                    for t in hh.iter_mut().filter(|t| t.1 >= cut) { t.0 -= off * 28.0; }
                    crate::draw::blit_clip(pm, &layer, 0.0, (y0 + NAV_Y) * s, pm.width() as f32, 46.0 * s);
                    crate::draw::blit_shift(pm, &layer, (0.0, cut * s, pm.width() as f32, (y0 + NAV_Y + ph) * s), -off * 28.0 * s, 1.0 - off.abs().min(1.0));
                } else {
                    crate::draw::blit_clip(pm, &layer, 0.0, (y0 + NAV_Y) * s, pm.width() as f32, ph * s);
                }
            }
        }
        page_in(pm, &head_bg, y0 + NAV_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    if v.tab == 4 {
        let bg = if pg_moving { pm.data_mut().to_vec() } else { Vec::new() };
        // (its look, at the title's other end (#78))
        let t0 = (crate::draw::pad_in(16.0, wf, hf, PAD) + 8.0).max(19.0);
        let left = crate::calpage::switch(p, pm, wf - t0, y0 + t0 + 16.0, s, v, &mut hits);
        let opening = progress < 0.999 || v.motion.borrow().instant;
        let q = v.cal.borrow_mut().morph_now(pg_moving || opening);
        if pg_moving || opening || q.is_some() { v.cal.borrow_mut().apart = false; }
        let orb = crate::calpage::orbit_on();
        let mut page = |p: &mut Painter, pm: &mut PixmapMut, orb: bool, wf: f32, hf: f32, left: f32, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| if orb {
            let t0 = (crate::draw::pad_in(16.0, wf, hf, PAD) + 8.0).max(19.0);
            let hx = if alone { t0 + 38.0 + p.width_k(name, 18.0 * s, 0) / s } else { t0 + p.width_k(name, 18.0 * s, 5) / s } + 22.0;
            crate::calpage::orbit(p, pm, (wf, hf, y0 + NAV_Y), hx, y0 + t0 + 16.0, left, s, v, opening, hits);
        } else { calendar(p, pm, y0 + NAV_Y, s, wf - 2.0 * PAD, v, opening, hits); };
        if let Some(q) = q {
            // (one look becoming the other: the page coming in and the one going, each at its own
            // size whatever the box is on its way there, and between them the days from their places
            // on the one to those on the other)
            use crate::calpage::Bare;
            let (gs, os) = (cal_size(false), cal_size(true));
            let lower = if alone { 0.0 } else { y0 };
            let of = |orb: bool| { let z = if orb { os } else { gs }; (z.0 as f32, z.1 as f32 + lower) };
            if v.cal.borrow().wants_old() {
                let (ow, oh) = of(!orb);
                if let Some(mut lay) = tiny_skia::Pixmap::new((ow * s).ceil() as u32, (oh * s).ceil() as u32) {
                    v.cal.borrow_mut().set_bare(Bare::Old);
                    crate::finish::glass_canvas(lay.width(), lay.height());
                    page(p, &mut lay.as_mut(), !orb, ow, oh, left, &mut Vec::new());
                    crate::finish::glass_canvas(w, h);
                    if let Some(o) = v.cal.borrow_mut().old() { *o = Some(lay); }
                }
            }
            v.cal.borrow_mut().set_bare(Bare::New);
            let under = pm.data_mut().to_vec();
            let (nw, nh) = of(orb);
            page(p, pm, orb, nw, nh, left + nw - wf, &mut hits);
            let (ka, kb) = if orb { (crate::calpage::orbit_a(q), crate::calpage::grid_a(q)) } else { (crate::calpage::grid_a(q), crate::calpage::orbit_a(q)) };
            // (nothing of either over the panel's rim, where the box isn't as big as they are)
            let rim = (8.0 * s).round() as usize;
            blend_from(pm, &under, ka, rim);
            // (Orbit's column goes along with the box's right side, and is gone before it's over the days)
            let (ow, col) = (of(!orb).0, crate::calpage::column_x(os.0 as f32));
            let split = if orb { None } else { Some((((col - 6.0) * s) as usize, ((ow - wf).max(0.0) * s).round() as usize, crate::calpage::grid_a((1.0 - q) * 1.7))) };
            if let Some(Some(o)) = v.cal.borrow_mut().old() { blit_faded(pm, o, kb, rim, split); }
            let pw = gs.0 as f32 - 2.0 * PAD;
            crate::calpage::days(p, pm, month_card(y0 + NAV_Y, pw), (os.0 as f32, os.1 as f32 + lower, y0 + NAV_Y), q, s, v.cal);
        } else { page(p, pm, orb, wf, hf, left, &mut hits); }
        page_in(pm, &bg, y0 + NAV_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    use crate::draw::{lerp, mid as id, OUT_BACK, OUT_CUBIC, SPRING};
    let mo = &mut *v.motion.borrow_mut();
    if pg_moving { mo.moving = true; }
    // the header: you, a hello, the time and the tabs in one row (#61)
    if alone && !fluid_controls { head_row(p, pm, v, s, y0, wf, hf, mo, &mut hits); }
    // the other tabs (the page: coming in over the panel as it is without it)
    let bg = if pg_moving { pm.data_mut().to_vec() } else { Vec::new() };
    if (1..=3).contains(&v.tab) {
        match v.tab { 1 => overview(p, pm, y0, s, v, mo, &mut hits), 2 => monitor(p, pm, y0, s, v), _ => game_tab(p, pm, y0, hf, s, v, mo, &mut hits) }
        page_in(pm, &bg, y0 + TOP_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    // the tiles (the concept's places (#61): Wi-Fi two by two, Bluetooth and Do not disturb beside
    // it, then two rows of three; each says its state in words)
    let tiles = tile_list(v);
    // (ui: hub/cc/Controls.qml's Tile. Its ink under the pointer, it gives when held; the icon's
    // box grows a little, goes from round to a squircle in the accent as it goes on)
    let tint = |c: Color, ink: Color, k: f32| lerp(c, Color::from_rgba(ink.red(), ink.green(), ink.blue(), 1.0).unwrap_or(ink), k);
    if fluid_controls {
        controls_fluid(p, pm, v, s, y0, &tiles, mo, &mut hits);
        page_in(pm, &bg, y0, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let on_error = p.colors.m("on_error", (255, 255, 255), 1.0);
    // (cards and tiles: the style's outline, else the thin hairline)
    let line = if crate::draw::look().outline > 0.0 { edge } else { p.colors.hair };
    let place = |i: usize| -> (f32, f32, f32, f32) {
        match i {
            0 => (LX, y0 + 90.0, 404.0, 168.0),
            1 | 2 => (438.0, y0 + 90.0 + (i - 1) as f32 * 90.0, 196.0, 78.0),
            _ => { let k = i - 3; (LX + (k % 3) as f32 * 208.0, y0 + 270.0 + (k / 3) as f32 * 90.0, 196.0, 78.0) }
        }
    };
    for (i, (ic, title, status, on)) in tiles.iter().enumerate() {
        let (x, y, w, h) = place(i);
        let hero = i == 0;
        // (a recording: the error colour, not the accent; it ends something)
        let rec = i == 8 && v.recording.is_some();
        let hov = v.hover == Some(Hit::Tile(i));
        let down = v.pressed == Some(Hit::Tile(i));
        let hk = mo.to(id("tileh", i), hov as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("tiled", i), down as u8 as f32, 160.0, OUT_CUBIC);
        let ok = mo.to(id("tileo", i), (*on && !rec) as u8 as f32, 280.0, crate::draw::STANDARD);
        // (a few px smaller held)
        let sc = 1.0 - dk * (6.0 / w).min(0.04);
        let (tw_, th_) = (w * sc, h * sc);
        let (tx_, ty_) = (x + (w - tw_) / 2.0, y + (h - th_) / 2.0);
        let ink = lerp(text, on_text, ok);
        crate::draw::capped(crate::draw::theme_corner(h, 4.0) * s, || edged(pm, tx_, ty_, tw_, th_, 14.0, s, tint(lerp(high, on_box, ok), ink, 0.08 * hk + 0.04 * dk), line));
        let isz = if hero { 48.0 } else { 32.0 };
        let (ix, iy) = if hero { (x + 16.0, y + 14.0) } else { (x + 12.0, y + (h - isz) / 2.0) };
        let bs = isz * mo.to(id("tileb", i), if down { 0.92 } else if hov { 1.05 } else { 1.0 }, 300.0, OUT_BACK);
        let br = mo.to(id("tiler", i), if *on { 0.3 } else { 0.5 }, 520.0, SPRING) * isz;
        let squ = if rec { danger } else { lerp(control, accent, ok) };
        Painter::pill(pm, (ix + (isz - bs) / 2.0) * s, (iy + (isz - bs) / 2.0) * s, bs * s, bs * s, br * bs / isz * s, squ);
        glyph_f(p, pm, ic, ix + isz / 2.0, iy + isz / 2.0, if hero { 24.0 } else { 18.0 }, if rec { on_error } else { lerp(text, on_accent, ok) }, s, *on);
        let st = if status.is_empty() { if *on { "On" } else { "Off" } } else { status.as_str() };
        let st_col = if rec { danger } else { lerp(sub, alpha(on_text, 0.8), ok) };
        if hero {
            // (the radio's bars, at the top right: up while it's on, down on the floor when off)
            for b in 0..4 {
                let full = 6.0 + 3.0 * b as f32;
                let bh = full * (0.25 + 0.75 * ok);
                Painter::pill(pm, (x + w - 41.0 + b as f32 * 7.0) * s, (y + 32.0 - bh) * s, 4.0 * s, bh * s, 1.5 * s, lerp(faint, on_text, ok));
            }
            let room = w - 32.0;
            let t = p.fit(title, 16.0 * s, 5, room * s);
            p.text_k(pm, &t, (x + 16.0) * s, (y + 102.0) * s, 16.0 * s, ink, 5);
            let t = p.fit(st, 12.0 * s, 0, room * s);
            p.text_k(pm, &t, (x + 16.0) * s, (y + 123.0) * s, 12.0 * s, st_col, 0);
            // (its page, Network, is a right click away: said where the network's name would be)
            glyph(p, pm, "lan", x + 22.0, y + 146.0, 12.0, lerp(sub, alpha(on_text, 0.65), ok), s);
            let t = p.fit("Right-click for networks", 11.0 * s, 0, (room - 16.0) * s);
            p.text_k(pm, &t, (x + 32.0) * s, (y + 146.0) * s, 11.0 * s, lerp(sub, alpha(on_text, 0.65), ok), 0);
        } else {
            let tx = x + 55.0;
            let room = (x + w - 10.0 - tx).max(10.0);
            let t = p.fit(title, 13.0 * s, 5, room * s);
            p.text_k(pm, &t, tx * s, (y + 31.0) * s, 13.0 * s, ink, 5);
            // (a recording's time in figures of one width: it doesn't shiver as it counts)
            let t = p.fit(st, 11.0 * s, 0, room * s);
            if rec { tnum(p, pm, &t, tx * s, (y + 47.0) * s, 11.0 * s, st_col, 0); } else { p.text_k(pm, &t, tx * s, (y + 47.0) * s, 11.0 * s, st_col, 0); }
        }
        hits.push((x, y, w, h, Hit::Tile(i)));
    }
    // the levels: the wave the whole way, the part up to the value in the accent, a knob at it
    let ly = y0 + 452.0;
    crate::draw::capped(crate::draw::theme_corner(166.0, 8.0).min(crate::draw::card_corner(22.0, 612.0, 166.0)) * s, || edged(pm, LX, ly, 612.0, 166.0, 22.0, s, container, line));
    let vol = match v.drag { Some((0, x)) => x, _ => d.volume.min(1.0) };
    let mic = match v.drag { Some((1, x)) => x, _ => d.mic.min(1.0) };
    let bri = match v.drag { Some((2, x)) => x, _ => v.brightness };
    let levels = [("Volume", if d.muted { "volume_off" } else { "volume_up" }, vol, d.muted),
                  ("Microphone", if d.mic_muted { "mic_off" } else { "mic" }, mic, d.mic_muted),
                  ("Brightness", "light_mode", bri, false)];
    for (i, (name, ic, val, muted)) in levels.iter().enumerate() {
        let mid = y0 + 484.0 + 50.0 * i as f32;
        let pct = format!("{}%", (val * 100.0).round());
        let (sx, sw) = (156.0, 410.0);
        // (wavy lines off: the shell's thick slider, the whole width to drag)
        if !crate::draw::look().wavy {
            p.text_k(pm, name, 40.0 * s, mid * s, 12.0 * s, sub, 0);
            thick(p, pm, sx, mid - 16.0, 460.0, 32.0, s, ic, *val, *muted, &pct);
            hits.push((sx, mid - 16.0, 32.0, 32.0, Hit::LevelIcon(i)));
            hits.push((sx, mid - 16.0, 460.0, 32.0, Hit::Level(i)));
            continue;
        }
        glyph_f(p, pm, ic, 47.0, mid, 18.0, if *muted { faint } else { text }, s, true);
        let t = p.fit(name, 12.0 * s, 0, 78.0 * s);
        p.text_k(pm, &t, 70.0 * s, mid * s, 12.0 * s, sub, 0);
        let held = matches!(v.drag, Some((j, _)) if j == i);
        let kk = mo.to(id("cclvk", i), (held || v.hover == Some(Hit::Level(i))) as u8 as f32, 150.0, OUT_CUBIC);
        wave_level(pm, sx, mid, sw, *val, s, if *muted { faint } else { accent }, control, 14.0 + 4.0 * kk);
        let tw = tnum_w(p, &pct, 11.0 * s, 0) / s;
        tnum(p, pm, &pct, (616.0 - tw) * s, mid * s, 11.0 * s, sub, 0);
        hits.push((34.0, mid - 18.0, 116.0, 36.0, Hit::LevelIcon(i)));
        hits.push((sx, mid - 18.0, sw, 36.0, Hit::Level(i)));
    }
    // the media card: the cover on its record, the song, where it is, the buttons
    let (mx, my, mw, mh) = (648.0, y0 + 90.0, 393.0, 448.0);
    crate::draw::capped(crate::draw::theme_corner(mh, 8.0).min(crate::draw::card_corner(22.0, mw, mh)) * s, || edged(pm, mx, my, mw, mh, 22.0, s, container, line));
    let playing = d.media.as_ref();
    let has = playing.is_some();
    // (what it is: a small tag at the top)
    let tag = crate::i18n::tr(if has { "Now playing" } else if crate::draw::look().chamfer { "Nothing on the radio" } else { "Nothing playing" }).caps();
    let tag_w = spaced_w(p, &tag, 10.0 * s, 5) / s + 18.0 + 6.0 + 20.0;
    Painter::outlined_plain(pm, 666.0 * s, (my + 16.0) * s, tag_w * s, 25.0 * s, 12.5 * s, Color::TRANSPARENT, s.max(1.0), p.colors.hair);
    glyph(p, pm, if has { "equalizer" } else { "music_off" }, 666.0 + 18.0, my + 28.5, 14.0, sub, s);
    spaced(p, pm, &tag, (666.0 + 30.0) * s, (my + 28.5) * s, 10.0 * s, sub, 5);
    // (nothing playing: the sleeve in the middle of the card, the record tucked away in it. A song
    // playing as the menu opens: the sleeve glides from the middle to the side and the record
    // comes out of it, turning slowly; paused, it runs down to a stop where it is)
    let (cvy, cv) = (my + 54.0, 204.0);
    let rd = 196.0;
    let song_now = playing.map(|m| (m.1.clone(), m.0));
    let (aside, k, turn) = disc_motion(mo, pg_moving, progress, song_now.as_ref());
    let cvx = crate::draw::lerp_f(mx + (mw - cv) / 2.0, 666.0, aside);
    let (rcx, rcy) = (cvx + cv / 2.0 + 124.0 * k, cvy + cv / 2.0);
    if k > 0.002 { record(p, pm, rcx, rcy, rd, turn, has, s, control, container); }
    DISC_BOX.with(|c| c.set([rcx - rd / 2.0 - 2.0, rcy - rd / 2.0 - 2.0, rd + 4.0, rd + 4.0]));
    crate::draw::capped(crate::draw::theme_corner(cv, 4.0) * s, || Painter::pill(pm, cvx * s, cvy * s, cv * s, cv * s, 14.0 * s, control));
    // (the song's cover in its square, as the bar and the Media page show it; the cover the shell
    // holds already, island's; its corners the square's)
    let covered = has && crate::island::with_art(|art| match art {
        Some(a) => {
            let r = crate::draw::capped(crate::draw::theme_corner(cv, 4.0) * s, || crate::draw::corner_now(14.0 * s, cv * s, cv * s));
            crate::wfaces::cover(pm, a, cvx * s, cvy * s, cv * s, cv * s, r, 1.0);
            true
        }
        None => false,
    });
    if !covered { glyph(p, pm, if has { "music_note" } else { "music_off" }, cvx + cv / 2.0, cvy + cv / 2.0, 48.0, faint, s); }
    let title = playing.map(|m| if m.1.is_empty() { "Unknown".to_string() } else { m.1.clone() }).unwrap_or_else(|| "Nothing playing".into());
    let artist = playing.map(|m| m.2.clone()).unwrap_or_default();
    let room = mw - 36.0;
    // (the words go with the sleeve: under its middle, then along the card's side)
    let t = p.fit(&title, 20.0 * s, 5, room * s);
    let tw = p.width_k(&t, 20.0 * s, 5) / s;
    p.text_k(pm, &t, crate::draw::lerp_f(mx + (mw - tw) / 2.0, 666.0, aside) * s, (my + 288.0) * s, 20.0 * s, text, 5);
    let t = p.fit(&artist, 12.0 * s, 0, room * s);
    let tw = p.width_k(&t, 12.0 * s, 0) / s;
    p.text_k(pm, &t, crate::draw::lerp_f(mx + (mw - tw) / 2.0, 666.0, aside) * s, (my + 312.0) * s, 12.0 * s, sub, 0);
    // (where the song is: shown, a line with a knob, and the times under it)
    let (pos, len) = song();
    let (sx, sy, sw) = (666.0, my + 342.0, 356.0);
    LINE_BOX.with(|c| c.set([sx - 8.0, sy - 10.0, sw + 16.0, 20.0]));
    if !(has && len > 0.0) { Painter::pill(pm, sx * s, (sy - 2.0) * s, sw * s, 4.0 * s, 2.0 * s, control); }
    else {
        let f = (pos / len).clamp(0.0, 1.0) as f32;
        crate::songline::line(pm, crate::songline::Of::Shell, sx, sy, sw, f, 4.0, s, accent, control);
        Painter::pill(pm, (sx + sw * f - 6.0) * s, (sy - 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, text);
    }
    let mmss = |t: f64| { let t = t.max(0.0) as u64; format!("{}:{:02}", t / 60, t % 60) };
    let (a, b) = if has && len > 0.0 { (mmss(pos), mmss(len)) } else { ("—".to_string(), "—".to_string()) };
    tnum(p, pm, &a, sx * s, (sy + 18.0) * s, 10.0 * s, sub, 0);
    let bw = tnum_w(p, &b, 10.0 * s, 0) / s;
    tnum(p, pm, &b, (sx + sw - bw) * s, (sy + 18.0) * s, 10.0 * s, sub, 0);
    // (previous, play/pause, next in the middle; open the Media page at the corner)
    let row = my + 406.0;
    for (ic, bx, bsz, hit, lead) in [("skip_previous", 771.0f32, 37.0f32, Hit::Prev, false), (if playing.is_some_and(|m| m.0) { "pause" } else { "play_arrow" }, 819.0, 51.0, Hit::Play, true),
                                     ("skip_next", 881.0, 37.0, Hit::Next, false)] {
        let a = if has { 1.0 } else { 0.4 };
        let hk = mo.to(id("ccmb", bx as usize), (v.hover == Some(hit) && has) as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("ccmd", bx as usize), (v.pressed == Some(hit) && has) as u8 as f32, 160.0, OUT_CUBIC);
        let body = tint(if lead { accent } else { high }, if lead { on_accent } else { text }, 0.08 * hk + 0.04 * dk);
        let d_ = bsz * (1.0 - 0.06 * dk);
        Painter::pill(pm, (bx + (bsz - d_) / 2.0) * s, (row - d_ / 2.0) * s, d_ * s, d_ * s, (if lead { 16.0 } else { 10.0 }) * s, alpha(body, a));
        glyph_f(p, pm, ic, bx + bsz / 2.0, row, if lead { 22.0 } else { 18.0 }, alpha(if lead { on_accent } else { text }, a), s, lead);
        if has { hits.push((bx, row - bsz / 2.0, bsz, bsz, hit)); }
    }
    let ek = mo.to(id("ccmb", 1004), (v.hover == Some(Hit::Expand)) as u8 as f32, 150.0, OUT_CUBIC);
    if ek > 0.003 { Painter::pill(pm, 988.0 * s, (row - 16.0) * s, 32.0 * s, 32.0 * s, 10.0 * s, alpha(text, 0.08 * ek)); }
    glyph(p, pm, "open_in_full", 1004.0, row, 18.0, sub, s);
    hits.push((988.0, row - 16.0, 32.0, 32.0, Hit::Expand));
    // the power row, icon over word (sleep, log out, restart and off are held to do; Lock a click)
    let (py, ph) = (y0 + 554.0, 64.0);
    let pw = (mw - 4.0 * 9.0) / 5.0;
    for (i, (ic, label)) in [("lock", "Lock"), ("bedtime", "Sleep"), ("logout", "Log out"), ("restart_alt", "Restart"), ("power_settings_new", "Shut down")].iter().enumerate() {
        let x = mx + i as f32 * (pw + 9.0);
        let hov = v.hover == Some(Hit::Power(i));
        let hk = mo.to(id("ccpw", i), hov as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("ccpd", i), (v.pressed == Some(Hit::Power(i))) as u8 as f32, 160.0, OUT_CUBIC);
        let body = if i == 4 { lerp(high, danger, 0.16 + 0.1 * hk) } else { tint(high, text, 0.08 * hk + 0.04 * dk) };
        let sc = 1.0 - dk * (6.0 / pw).min(0.08);
        let (fx, fy, fw, fh) = (x + pw * (1.0 - sc) / 2.0, py + ph * (1.0 - sc) / 2.0, pw * sc, ph * sc);
        crate::draw::capped(crate::draw::theme_corner(ph, 4.0) * s, || Painter::pill(pm, fx * s, fy * s, fw * s, fh * s, 14.0 * s, body));
        let level = v.hold.filter(|h| h.0 == i).map_or(0.0, |h| h.1);
        let say = if i > 0 && (level > 0.0 || v.hint == Some(i)) && level < 1.0 { "Hold…" } else { label };
        let ink = if i == 4 { danger } else { text };
        glyph_f(p, pm, ic, x + pw / 2.0, py + 22.0, 18.0, ink, s, hov);
        // (smaller when your language's word is wider than the button: "Herunterfahren")
        let fit = (11.0 * ((pw - 8.0) * s / p.width_k(say, 11.0 * s, 0).max(1.0)).min(1.0)).max(8.0);
        centered(p, pm, say, x + pw / 2.0, py + 42.0, fit, if i == 4 { danger } else { sub }, 0, s);
        // (held: the error colour sweeping across, the face in its ink over it)
        if level > 0.0 {
            if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                crate::draw::capped(crate::draw::theme_corner(ph, 4.0) * s, || Painter::pill(&mut lm, fx * s, fy * s, fw * s, fh * s, 14.0 * s, danger));
                glyph_f(p, &mut lm, ic, x + pw / 2.0, py + 22.0, 18.0, on_error, s, true);
                centered(p, &mut lm, say, x + pw / 2.0, py + 42.0, fit, on_error, 5, s);
                crate::draw::blit_clip(pm, &layer, fx * s, fy * s, (fw * level).max(0.5) * s, fh * s);
            }
        }
        hits.push((x, py, pw, ph, Hit::Power(i)));
    }
    page_in(pm, &bg, y0 + TOP_Y, s, pg_k);
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
}

/// Controls' nine tiles: icon, name, what it says ("": On or Off), on
fn tile_list(v: &View) -> [(&'static str, &'static str, String, bool); 9] {
    let d = v.data;
    let wifi = d.wifi.unwrap_or(false);
    let bt = d.bluetooth.unwrap_or(false);
    let prof = d.profile.clone();
    let prof_name = if prof.is_empty() { "—".to_string() } else { let mut c = prof.replace('-', " "); if let Some(f) = c.get_mut(0..1) { f.make_ascii_uppercase(); } c };
    [
        (if d.wifi == Some(false) { "wifi_off" } else { "wifi" }, "Wi-Fi", String::new(), wifi),
        ("bluetooth", "Bluetooth", if d.bluetooth.is_none() { "No adapter".into() } else { String::new() }, bt),
        ("do_not_disturb_on", "Do not disturb", String::new(), v.dnd),
        ("nightlight", "Night light", if v.night { "On".into() } else { "Off".into() }, v.night),
        ("coffee", "Stay awake", String::new(), v.awake),
        // (on only with a radio there to be off: no NetworkManager and no Bluetooth adapter is not airplane mode)
        ("airplanemode_active", "Airplane mode", String::new(), (d.wifi.is_some() || d.bluetooth.is_some()) && !wifi && !bt),
        (if prof == "performance" { "bolt" } else if prof == "power-saver" { "energy_savings_leaf" } else { "balance" }, "Power mode", prof_name, prof == "performance"),
        ("keyboard", "Keyboard", if !v.layout.is_empty() { v.layout.to_string() } else if d.layout.is_empty() { "—".into() } else { d.layout.clone() }, false),
        (if v.recording.is_some() { "stop_circle" } else { "screen_record" }, if v.recording.is_some() { "Recording" } else { "Record" },
            v.recording.map_or_else(|| if crate::capture::record_mode() == crate::capture::Mode::Region { "A region" } else { "Whole screen" }.into(), |t| format!("{}:{:02} · stop", t / 60, t % 60)), v.recording.is_some()),
    ]
}

thread_local! {
    /// the song's place and length (s), as the shell last knew them (set_song)
    static SONG: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((0.0, 0.0)) };
}
/// where the song is and how long it is, for the media card's line (the shell says it each drawing)
pub fn set_song(pos: f64, len: f64) { SONG.with(|c| c.set((song_held().map_or(pos, |f| f as f64 * len), len))); }
thread_local! { static HELD: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) }; }
/// the song's line while it's held under the pointer: how far along (0..1)
pub fn hold_song(f: Option<f32>) { HELD.set(f); }
pub fn song_held() -> Option<f32> { HELD.get() }
fn song() -> (f64, f64) { SONG.with(|c| c.get()) }

/// the record on Controls' media card: where it's turned to (degrees), when that was, the song it
/// was out for, the menu's last opening (`progress`), whether it's waiting to slide out (#61), how
/// fast it turns now (1 its playing speed), whether it's out at the side, a new song to slide out for
#[derive(Default)]
struct Disc { angle: f32, at: Option<std::time::Instant>, title: Option<String>, last_p: f32, pending: bool, speed: f32, out: bool, fresh: bool }
thread_local! {
    static DISC: std::cell::RefCell<Disc> = std::cell::RefCell::new(Disc { pending: true, ..Default::default() });
    /// where it was drawn last (logical): the box a turning-only picture damages
    static DISC_BOX: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
    static LINE_BOX: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0.0; 4]) };
}
/// the record turning by itself now (a song playing, out, animations on): the shell draws it
/// again a few times a second, only its box (DISC_BOX) damaged
static TURNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// set by the shell around a drawing made only for the record's turn; a timer for one is waiting
pub static SPIN_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static SPIN_WAIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn disc_turning() -> bool { TURNING.load(std::sync::atomic::Ordering::Relaxed) }
/// the menu's being opened: the sleeve in the middle again, to go from there once it's in (the
/// opening's picture is drawn whole, at its end: `progress` alone never told, and the record
/// came out only the first time the menu was opened)
pub fn disc_rest() { DISC.with(|d| d.borrow_mut().pending = true); }
/// the boxes a picture made only for the record's turn damages: the record, the song's line
pub fn turn_boxes() -> [[f32; 4]; 2] { [DISC_BOX.with(|c| c.get()), LINE_BOX.with(|c| c.get())] }
/// a turning-only picture may damage just the record's box: all but one a second (the clock or a
/// figure that changed meanwhile gets there with that one)
pub fn spin_partial() -> bool {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 30 != 0
}

/// how fast the record turns (1: its playing speed), `dt` seconds on: it runs up to its speed as a
/// song starts, and runs down to a stop as it's paused, as a real one does
fn disc_speed(now: f32, playing: bool, dt: f32) -> f32 {
    let (goal, tau) = if playing { (1.0, 0.35) } else { (0.0, 0.6) };
    let v = goal + (now - goal) * (-dt / tau).exp();
    if (v - goal).abs() < 0.015 { goal } else { v }
}

/// where the sleeve is (0 the middle of the card, 1 the side), how far out of it the record is (0
/// in it, 1 at its place) and how it's turned (degrees). In the middle with nothing playing. A song
/// playing: to the side and out, turning as it comes, when the menu opens or the page comes up
/// (`page_in`); another song: out of the sleeve again. Paused while it's out: it stays there and
/// runs down; the menu opened with the song paused: in the middle until it plays. Animations off
/// or reduced: just there, still
fn disc_motion(mo: &mut crate::draw::Motion, page_in: bool, progress: f32, song: Option<&(String, bool)>) -> (f32, f32, f32) {
    use std::sync::atomic::Ordering::Relaxed;
    let (id, aside) = (crate::draw::mid("ccdisc", 0), crate::draw::mid("ccdisc", 1));
    let calm = !crate::draw::animations_on() || crate::draw::motion().reduced;
    let playing = song.is_some_and(|s| s.1);
    DISC.with(|d| {
        let mut d = d.borrow_mut();
        // (opening: its progress rising; closing (falling) leaves it be)
        if (progress < 0.999 && progress >= d.last_p) || page_in { d.pending = true; }
        if d.pending { d.out = false; d.speed = playing as u8 as f32; }
        d.last_p = progress;
        if let Some((t, _)) = song { if d.title.as_ref() != Some(t) { d.fresh = d.title.is_some() && d.out; d.title = Some(t.clone()); } }
        d.out = song.is_some() && (playing || d.out);
        let goal = d.out as u8 as f32;
        let (a, k) = if calm { d.pending = false; d.fresh = false; mo.set(id, goal); mo.set(aside, goal); (goal, goal) }
            // (the menu still coming in, or its picture made for that: in the middle till it's in)
            else if d.pending && (mo.instant || progress < 0.999) { (0.0, 0.0) }
            else {
                if d.pending { mo.set(id, 0.0); mo.set(aside, 0.0); d.pending = false; d.fresh = false; }
                if std::mem::take(&mut d.fresh) { mo.set(id, 0.0); }
                (mo.to(aside, goal, 750.0, crate::draw::STANDARD), mo.to(id, goal, 750.0, crate::draw::STANDARD))
            };
        let now = std::time::Instant::now();
        let dt = d.at.map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
        d.at = Some(now);
        if !calm && !mo.instant {
            d.speed = disc_speed(d.speed, playing, dt);
            d.angle = (d.angle + dt * 36.0 * d.speed * crate::draw::anim_speed().max(0.2)) % 360.0;
        }
        // (running down counts as turning: drawn till it stands)
        let of = crate::songline::Of::Shell;
        TURNING.store((playing || d.speed > 0.0 || crate::songline::winding(of)) && !calm && k >= 0.999, Relaxed);
        // (sliding out: a turn more, unwinding to where it's been turning)
        (a, k, if calm { 0.0 } else { d.angle - 360.0 * (1.0 - k) - (crate::songline::wound(of) * 360.0 % 360.0) as f32 })
    })
}

/// the record (`d` across, centred at cx, cy): the song's cover cut round as its face, turned
/// `turn` degrees, a few grooves over it and the hole in the middle; a plain dark disc without one
#[allow(clippy::too_many_arguments)]
fn record(p: &mut Painter, pm: &mut PixmapMut, cx: f32, cy: f32, d: f32, turn: f32, has: bool, s: f32, control: Color, container: Color) {
    let r = d / 2.0;
    Painter::pill(pm, (cx - r) * s, (cy - r) * s, d * s, d * s, r * s, lerp_c(control, Color::BLACK, 0.35));
    if has {
        crate::island::with_art(|art| if let (Some(a), Some(path)) = (art, PathBuilder::from_circle(cx * s, cy * s, r * s)) {
            let (aw, ah) = (a.width() as f32, a.height() as f32);
            let k = d * s / aw.min(ah).max(1.0);
            let t = Transform::from_translate(-aw / 2.0, -ah / 2.0).post_scale(k, k).post_rotate(turn).post_translate(cx * s, cy * s);
            let mut paint = Paint::default();
            paint.anti_alias = true;
            paint.shader = tiny_skia::Pattern::new(a.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bilinear, 1.0, t);
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        });
    }
    // (the grooves: a few thin dark rings; the rim; the hole)
    let ring = |pm: &mut PixmapMut, rr: f32, col: Color| Painter::outlined_plain(pm, (cx - rr) * s, (cy - rr) * s, 2.0 * rr * s, 2.0 * rr * s, rr * s, Color::TRANSPARENT, s.max(1.0), col);
    for i in 0..3 { ring(pm, r - 14.0 - 15.0 * i as f32, alpha(Color::BLACK, 0.22)); }
    ring(pm, r - 0.5, p.colors.hair);
    Painter::pill(pm, (cx - 6.0) * s, (cy - 6.0) * s, 12.0 * s, 12.0 * s, 6.0 * s, container);
    ring(pm, 6.0, alpha(Color::BLACK, 0.3));
}
fn lerp_c(a: Color, b: Color, k: f32) -> Color { crate::draw::lerp(a, b, k) }

/// a path round a box with rounded corners
fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y); pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r); pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

/// the header of Controls, Overview, Monitor and Gaming, in one row (#61): your picture, the
/// page's name small over a hello; the time and the date with how long it's been up (a click: the
/// Calendar); the tabs, the picked one filled
#[allow(clippy::too_many_arguments)]
fn head_row(p: &mut Painter, pm: &mut PixmapMut, v: &View, s: f32, y0: f32, wf: f32, hf: f32, mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{mid as id, OUT_CUBIC, STANDARD};
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    // (in from the panel's corners as far as Roundness needs)
    let side = (crate::draw::pad_in(16.0, wf, hf, PAD) + 11.0).max(LX);
    // the tabs, at the right
    let (tw, th) = (415.0f32, 44.0f32);
    let tx = wf - side - tw;
    let ty = y0 + 27.0;
    let mid = ty + th / 2.0;
    let (_, oc) = crate::draw::outline(text, accent);
    crate::draw::capped(crate::draw::theme_corner(th, 4.0) * s, || edged(pm, tx, ty, tw, th, 22.0, s, container, if crate::draw::look().outline > 0.0 { oc } else { p.colors.hair }));
    let seg = (tw - 8.0) / 4.0;
    // (the picked tab's fill glides to where you pick, 280 ms)
    let gx = mo.to(id("cctab", 0), seg * v.tab.min(3) as f32, 280.0, STANDARD);
    crate::draw::capped(crate::draw::theme_corner(th - 8.0, 2.0) * s, || Painter::pill(pm, (tx + 4.0 + gx) * s, (ty + 4.0) * s, seg * s, (th - 8.0) * s, 18.0 * s, accent));
    for (i, (ic, label)) in [("tune", "Controls"), ("dashboard", "Overview"), ("monitoring", "Monitor"), ("sports_esports", "Gaming")].iter().enumerate() {
        let on = i == v.tab;
        let k = if on { 5 } else { 0 };
        let room = seg - 12.0 - 16.0 - 6.0;
        let px = fit_px_k(p, label, 12.5, room, s, k).max(9.0);
        let lw = (p.width_k(label, px * s, k) / s).min(room);
        let cx = tx + 4.0 + seg * i as f32 + (seg - (16.0 + 6.0 + lw)) / 2.0;
        let hk = mo.to(id("cctabh", i), (v.hover == Some(Hit::Tab(i)) && !on) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, (tx + 4.0 + seg * i as f32) * s, (ty + 4.0) * s, seg * s, (th - 8.0) * s, 18.0 * s, alpha(text, 0.08 * hk)); }
        let ink = if on { on_accent } else { sub };
        glyph_f(p, pm, ic, cx + 8.0, mid, 16.0, ink, s, on);
        let t = p.fit(label, px * s, k, room * s);
        p.text_k(pm, &t, (cx + 22.0) * s, mid * s, px * s, ink, k);
        hits.push((tx + 4.0 + seg * i as f32, ty + 4.0, seg, th - 8.0, Hit::Tab(i)));
    }
    // (a thin line between the time and the tabs)
    Painter::pill(pm, (tx - 20.0) * s, (ty + 8.0) * s, s.max(1.0), (th - 16.0) * s, 0.0, p.colors.hair);
    // the time and the date on a line, how long it's been up under them
    let ((hh, mm, _), _, _) = crate::stats::clock_parts();
    let time = crate::clockfmt::hm(hh, mm);
    let r = tx - 38.0;
    let time_w = tnum_w(p, &time, 25.0 * s, 0) / s;
    let date_w = p.width_k(v.date, 12.0 * s, 0) / s;
    let up = if v.uptime.is_empty() { String::new() } else { crate::i18n::trf("up {}", &[&v.uptime]) };
    let up_w = p.width_k(&up, 11.0 * s, 0) / s;
    let line_w = time_w + 8.0 + date_w;
    let base = y0 + 48.0;
    let x = r - line_w;
    let (a, dd) = p.metrics(25.0 * s, 0);
    tnum(p, pm, &time, x * s, base * s - (a + dd) / 2.0, 25.0 * s, text, 0);
    p.text_at(pm, v.date, (x + time_w + 8.0) * s, (base - 1.0) * s, 12.0 * s, sub, 0);
    if !up.is_empty() { p.text_k(pm, &up, (r - up_w) * s, (y0 + 61.0) * s, 11.0 * s, sub, 0); }
    let bw = line_w.max(up_w);
    hits.push((r - bw - 6.0, y0 + 22.0, bw + 12.0, 48.0, Hit::Calendar));
    // you: your picture, the page's name small over a hello
    let (ax, ay, asz) = (side, y0 + 24.0, 50.0);
    let rad = crate::draw::theme_corner(asz, 6.0);
    match v.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, rrect(ax * s, ay * s, asz * s, asz * s, rad * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
            let k = asz * s / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ax * s, ay * s), mask.as_ref());
        }
        None => { Painter::pill(pm, ax * s, ay * s, asz * s, asz * s, rad * s, control); glyph(p, pm, "person", ax + asz / 2.0, ay + asz / 2.0, 26.0, text, s); }
    }
    hits.push((ax, ay, asz, asz, Hit::Avatar));
    let gx = ax + asz + 14.0;
    let room = (r - bw - 20.0 - gx).max(40.0);
    let eyebrow = crate::i18n::tr("Control center").caps();
    let eyebrow = p.fit(&eyebrow, 10.0 * s, 5, (room - 20.0) * s);
    spaced(p, pm, &eyebrow, gx * s, (y0 + 34.0) * s, 10.0 * s, sub, 5);
    let hello = if hh < 5 { "Good night" } else if hh < 12 { "Good morning" } else if hh < 18 { "Good afternoon" } else { "Good evening" };
    // (the greeting in your language: whole, with your name in it, it had no translation (#44))
    // (Cyberpunk: as Night City says it)
    let greet = if crate::draw::look().chamfer { crate::wcyber::hail(hh, v.user, 1) } else { format!("{}, {}", crate::i18n::tr(hello), v.user) };
    let px = fit_px_k(p, &greet, 22.0, room, s, 5).max(16.0);
    let greet = p.fit(&greet, px * s, 5, room * s);
    p.text_k(pm, &greet, gx * s, (y0 + 57.0) * s, px * s, text, 5);
}

/// small words in capitals a little apart (device units, as text_k): a card's or a figure's heading
#[allow(clippy::too_many_arguments)]
fn spaced(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) {
    let gap = px * 0.1;
    let mut x = x;
    let mut buf = [0u8; 4];
    for ch in t.chars() {
        let c: &str = ch.encode_utf8(&mut buf);
        p.text_k(pm, c, x, mid, px, col, k);
        x += p.width_k(c, px, k) + gap;
    }
}
fn spaced_w(p: &mut Painter, t: &str, px: f32, k: u8) -> f32 {
    let mut buf = [0u8; 4];
    t.chars().map(|ch| p.width_k(ch.encode_utf8(&mut buf), px, k) + px * 0.1).sum()
}

/// the widest digit's width at `px` (device) and weight `k`
fn digit_w(p: &mut Painter, px: f32, k: u8) -> f32 {
    ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"].iter().map(|d| p.width_k(d, px, k)).fold(0.0, f32::max)
}

/// how wide `t` is drawn by tnum (device)
pub fn tnum_w(p: &mut Painter, t: &str, px: f32, k: u8) -> f32 {
    let dw = digit_w(p, px, k);
    let mut w = 0.0;
    let mut run = String::new();
    for ch in t.chars() {
        if ch.is_ascii_digit() { if !run.is_empty() { w += p.width_k(&run, px, k); run.clear(); } w += dw; } else { run.push(ch); }
    }
    if !run.is_empty() { w += p.width_k(&run, px, k); }
    w
}

/// a number in figures of one width (tabular numerals): each digit centred in the widest one's
/// room, so a value ticking over doesn't make the words around it shiver (#61). Device units, as
/// text_k; returns the x it ends at
#[allow(clippy::too_many_arguments)]
pub fn tnum(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, px: f32, col: Color, k: u8) -> f32 {
    let dw = digit_w(p, px, k);
    let mut x = x;
    let mut run = String::new();
    let mut buf = [0u8; 4];
    for ch in t.chars() {
        if ch.is_ascii_digit() {
            if !run.is_empty() { p.text_k(pm, &run, x, mid, px, col, k); x += p.width_k(&run, px, k); run.clear(); }
            let d: &str = ch.encode_utf8(&mut buf);
            let w = p.width_k(d, px, k);
            p.text_k(pm, d, x + (dw - w) / 2.0, mid, px, col, k);
            x += dw;
        } else { run.push(ch); }
    }
    if !run.is_empty() { p.text_k(pm, &run, x, mid, px, col, k); x += p.width_k(&run, px, k); }
    x
}

/// a level as a wave the whole way along (#61): up to the value in `col`, the rest thinner in
/// `track`, one wave through both; a round knob `knob` wide at the value. Wavy lines off: straight
#[allow(clippy::too_many_arguments)]
fn wave_level(pm: &mut PixmapMut, x: f32, mid: f32, len: f32, to: f32, s: f32, col: Color, track: Color, knob: f32) {
    let (amp, wl) = (if crate::draw::look().wavy { 3.2f32 } else { 0.0 }, 16.0f32);
    let hi = to.clamp(0.0, 1.0) * len;
    let gap = knob / 2.0 + 4.0;
    let seg = |pm: &mut PixmapMut, a: f32, b: f32, thick: f32, col: Color| {
        if b - a < 1.0 { return; }
        let edge = 8.0f32.min((b - a) / 2.0);
        let k2 = std::f32::consts::TAU / wl;
        let mut pb = PathBuilder::new();
        let mut xx = a;
        loop {
            let px = xx.min(b);
            let k = 1.0f32.min((px - a) / edge).min((b - px) / edge).max(0.0);
            let y = mid + amp * k * (px * k2).sin();
            if xx == a { pb.move_to((x + px) * s, y * s); } else { pb.line_to((x + px) * s, y * s); }
            if px >= b { break; }
            xx += 1.5;
        }
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(col);
            paint.anti_alias = true;
            pm.stroke_path(&path, &paint, &Stroke { width: thick * s, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
        }
    };
    seg(pm, (hi + gap).min(len), len, 2.0, track);
    seg(pm, 0.0, (hi - gap).max(0.0), 3.0, col);
    Painter::pill(pm, (x + hi - knob / 2.0) * s, (mid - knob / 2.0) * s, knob * s, knob * s, knob * 0.32 * s, col);
}

/// the Controls page in the Fluid style, as its concept: a big hello at the top left with the
/// tabs in a column under it, the nine tiles as pebbles in three rows that step to the left (the
/// one that's on a little bigger, in the accent), what's playing in a blob under them, the levels
/// in one beside it and the power buttons as round ones along the bottom right
#[allow(clippy::too_many_arguments)]
fn controls_fluid(p: &mut Painter, pm: &mut PixmapMut, v: &View, s: f32, y0: f32, tiles: &[(&str, &str, String, bool); 9], mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{blob, lerp, mid as id, OUT_CUBIC, STANDARD};
    let d = v.data;
    let (text, accent) = (p.colors.text, p.colors.accent);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let on_error = p.colors.m("on_error", (255, 255, 255), 1.0);
    let tint = |c: Color, ink: Color, k: f32| lerp(c, Color::from_rgba(ink.red(), ink.green(), ink.blue(), 1.0).unwrap_or(ink), k);
    // the hello, big, on two lines (smaller if your name is long: the tiles start at 372)
    let hr = crate::stats::clock_parts().0 .0;
    let hello = if hr < 5 { "Good night," } else if hr < 12 { "Good morning," } else if hr < 18 { "Good afternoon," } else { "Good evening," };
    let widest = p.width_k(hello, 30.0 * s, 3).max(p.width_k(v.user, 30.0 * s, 3)) / s;
    let px = (30.0 * (316.0 / widest.max(1.0)).min(1.0)).max(16.0);
    p.text_k(pm, hello, 44.0 * s, (y0 + 72.0) * s, px * s, text, 3);
    p.text_k(pm, v.user, 44.0 * s, (y0 + 72.0 + px * 1.3) * s, px * s, text, 3);
    let line2 = if v.uptime.is_empty() { v.date.to_string() } else { format!("{}  ·  {}", v.date, crate::i18n::trf("up {}", &[&v.uptime])) };
    p.text_k(pm, &line2, 44.0 * s, (y0 + 72.0 + px * 1.3 + px * 0.6 + 16.0) * s, 11.5 * s, sub, 0);
    // the tabs, in a column
    let (tx, ty, tw, row) = (40.0, y0 + 200.0, 150.0, 44.0);
    blob(pm, tx * s, ty * s, tw * s, (4.0 * row + 12.0) * s, 28.0 * s, container);
    let gy = mo.to(id("cctabv", 0), row * v.tab.min(3) as f32, 280.0, STANDARD);
    Painter::pill(pm, (tx + 6.0) * s, (ty + 6.0 + gy) * s, (tw - 12.0) * s, row * s, 22.0 * s, accent);
    for (i, label) in ["Controls", "Overview", "Monitor", "Gaming"].iter().enumerate() {
        let on = i == v.tab;
        let (rx, ry) = (tx + 6.0, ty + 6.0 + row * i as f32);
        let hk = mo.to(id("cctabh", i), (v.hover == Some(Hit::Tab(i)) && !on) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, rx * s, ry * s, (tw - 12.0) * s, row * s, 22.0 * s, alpha(text, 0.08 * hk)); }
        p.text_k(pm, label, (rx + 20.0) * s, (ry + row / 2.0) * s, 13.0 * s, if on { on_accent } else { text }, if on { 5 } else { 0 });
        hits.push((rx, ry, tw - 12.0, row, Hit::Tab(i)));
    }
    // the tiles: three rows, each starting further left
    let (tw_, th_, gap) = (146.0f32, 88.0f32, 14.0f32);
    for (i, (_ic, title, status, on)) in tiles.iter().enumerate() {
        let (c, r) = (i % 3, i / 3);
        let (x, y) = ([372.0, 324.0, 276.0][r.min(2)] + c as f32 * (tw_ + gap), y0 + 50.0 + r as f32 * (th_ + 13.0));
        let hk = mo.to(id("tileh", i), (v.hover == Some(Hit::Tile(i))) as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("tiled", i), (v.pressed == Some(Hit::Tile(i))) as u8 as f32, 160.0, OUT_CUBIC);
        let ok = mo.to(id("tileo", i), *on as u8 as f32, 240.0, OUT_CUBIC);
        // (on: a little bigger; held: it gives)
        let (kw, kh) = ((1.0 + 0.05 * ok) * (1.0 - 0.05 * dk), (1.0 + 0.05 * ok) * (1.0 - 0.05 * dk));
        let (bw, bh) = (tw_ * kw, th_ * kh);
        let (bx, by) = (x + (tw_ - bw) / 2.0, y + (th_ - bh) / 2.0);
        let ink = lerp(text, on_accent, ok);
        blob(pm, bx * s, by * s, bw * s, bh * s, bh * 0.46 * s, tint(lerp(high, accent, ok), ink, 0.08 * hk + 0.04 * dk));
        // (words of your language wider than the tile: smaller)
        let px = fit_px_k(p, title, 12.5, tw_ - 14.0, s, 5);
        centered(p, pm, title, x + tw_ / 2.0, y + th_ / 2.0 - 8.0, px, ink, 5, s);
        let st = if status.is_empty() { if *on { "On" } else { "Off" } } else { status.as_str() };
        let px = fit_px(p, st, 10.5, tw_ - 14.0, s);
        centered(p, pm, st, x + tw_ / 2.0, y + th_ / 2.0 + 10.0, px, lerp(sub, alpha(on_accent, 0.75), ok), 0, s);
        hits.push((x, y, tw_, th_, Hit::Tile(i)));
    }
    // what's playing
    let (mx, my, mw, mh) = (236.0, y0 + 362.0, 400.0, 240.0);
    blob(pm, mx * s, my * s, mw * s, mh * s, 58.0 * s, container);
    let playing = d.media.as_ref();
    let mid_x = mx + mw / 2.0;
    let fit = |p: &mut Painter, t: &str, px: f32, k: u8, room: f32| -> String {
        let mut t = t.to_string();
        if p.width_k(&t, px * s, k) / s <= room { return t; }
        while p.width_k(&format!("{t}…"), px * s, k) / s > room && t.chars().count() > 1 { t.pop(); }
        format!("{t}…")
    };
    match playing {
        Some(m) => {
            let title = fit(p, &format!("“{}”", if m.1.is_empty() { "Unknown" } else { m.1.as_str() }), 15.0, 5, mw - 90.0);
            let artist = fit(p, &m.2, 12.0, 0, mw - 110.0);
            centered(p, pm, &title, mid_x, my + 70.0, 15.0, text, 5, s);
            centered(p, pm, &artist, mid_x, my + 94.0, 12.0, sub, 0, s);
        }
        None => {
            glyph(p, pm, "music_off", mid_x, my + 52.0, 30.0, faint, s);
            centered(p, pm, "Nothing playing", mid_x, my + 88.0, 15.0, text, 5, s);
        }
    }
    let has = playing.is_some();
    let by_ = my + mh - 68.0;
    let mut bx = mid_x - (48.0 + 60.0 + 48.0 + 40.0 + 3.0 * 12.0) / 2.0;
    for (n, (ic, bw, hit, lead, enabled)) in [("skip_previous", 48.0f32, Hit::Prev, false, has), (if playing.is_some_and(|m| m.0) { "pause" } else { "play_arrow" }, 60.0, Hit::Play, true, has),
                                               ("skip_next", 48.0, Hit::Next, false, has), ("open_in_full", 40.0, Hit::Expand, false, true)].into_iter().enumerate() {
        let a = if enabled { 1.0 } else { 0.4 };
        let hk = mo.to(id("ccmb", n), (v.hover == Some(hit) && enabled) as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("ccmd", n), (v.pressed == Some(hit) && enabled) as u8 as f32, 160.0, OUT_CUBIC);
        let body = tint(if lead { accent } else { high }, if lead { on_accent } else { text }, 0.08 * hk + 0.04 * dk);
        let d_ = bw * (1.0 - 0.07 * dk);
        Painter::pill(pm, (bx + (bw - d_) / 2.0) * s, (by_ - d_ / 2.0) * s, d_ * s, d_ * s, d_ / 2.0 * s, alpha(body, a));
        glyph_f(p, pm, ic, bx + bw / 2.0, by_, if lead { 26.0 } else { 20.0 }, alpha(if lead { on_accent } else { text }, a), s, lead);
        if enabled { hits.push((bx, by_ - bw / 2.0, bw, bw, hit)); }
        bx += bw + 12.0;
    }
    // the levels
    let (lx, ly, lw, lh) = (660.0, y0 + 362.0, 376.0, 144.0);
    blob(pm, lx * s, ly * s, lw * s, lh * s, 46.0 * s, container);
    let vol = match v.drag { Some((0, x)) => x, _ => d.volume.min(1.0) };
    let mic = match v.drag { Some((1, x)) => x, _ => d.mic.min(1.0) };
    let bri = match v.drag { Some((2, x)) => x, _ => v.brightness };
    let levels = [("Volume", if d.muted { "volume_off" } else { "volume_up" }, vol, d.muted),
                  ("Microphone", if d.mic_muted { "mic_off" } else { "mic" }, mic, d.mic_muted),
                  ("Brightness", "light_mode", bri, false)];
    for (i, (name, ic, val, muted)) in levels.iter().enumerate() {
        let mid = ly + 32.0 + i as f32 * 40.0;
        glyph_f(p, pm, ic, lx + 34.0, mid, 17.0, if *muted { faint } else { text }, s, true);
        p.text_k(pm, name, (lx + 52.0) * s, mid * s, 11.5 * s, sub, 0);
        let (sx, sw) = (lx + 142.0, lw - 142.0 - 62.0);
        let held = matches!(v.drag, Some((j, _)) if j == i);
        let kk = mo.to(id("cclvk", i), (held || v.hover == Some(Hit::Level(i))) as u8 as f32, 150.0, OUT_CUBIC);
        wave_level(pm, sx, mid, sw, *val, s, if *muted { faint } else { accent }, control, 14.0 + 4.0 * kk);
        let pct = format!("{}%", (val * 100.0).round());
        let pw = tnum_w(p, &pct, 11.0 * s, 0) / s;
        tnum(p, pm, &pct, (lx + lw - 24.0 - pw) * s, mid * s, 11.0 * s, sub, 0);
        hits.push((lx + 16.0, mid - 18.0, 36.0, 36.0, Hit::LevelIcon(i)));
        hits.push((sx, mid - 18.0, sw, 36.0, Hit::Level(i)));
    }
    // the power buttons, round (sleep, log out, restart and off are held)
    let (py, ph) = (y0 + 522.0, 66.0);
    let pw = (lw - 4.0 * 8.0) / 5.0;
    for (i, label) in ["Lock", "Sleep", "Log out", "Restart", "Shut down"].iter().enumerate() {
        let x = lx + i as f32 * (pw + 8.0);
        let hk = mo.to(id("ccpw", i), (v.hover == Some(Hit::Power(i))) as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("ccpd", i), (v.pressed == Some(Hit::Power(i))) as u8 as f32, 160.0, OUT_CUBIC);
        // (Off in the accent, as the concept has it)
        let (body, ink) = if i == 4 { (tint(accent, on_accent, 0.08 * hk + 0.04 * dk), on_accent) } else { (tint(high, text, 0.08 * hk + 0.04 * dk), text) };
        let sc = 1.0 - 0.06 * dk;
        let (fx, fy, fw, fh) = (x + pw * (1.0 - sc) / 2.0, py + ph * (1.0 - sc) / 2.0, pw * sc, ph * sc);
        blob(pm, fx * s, fy * s, fw * s, fh * s, fh * 0.47 * s, body);
        let level = v.hold.filter(|h| h.0 == i).map_or(0.0, |h| h.1);
        let say = if i > 0 && (level > 0.0 || v.hint == Some(i)) && level < 1.0 { "Hold…" } else { label };
        let px = fit_px_k(p, say, 11.0, pw - 8.0, s, 5);
        centered(p, pm, say, x + pw / 2.0, py + ph / 2.0, px, ink, 5, s);
        // (held: the error colour sweeping across, its word in its ink over it)
        if level > 0.0 {
            if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                blob(&mut lm, fx * s, fy * s, fw * s, fh * s, fh * 0.47 * s, danger);
                centered(p, &mut lm, say, x + pw / 2.0, py + ph / 2.0, px, on_error, 5, s);
                crate::draw::blit_clip(pm, &layer, (fx - 6.0) * s, (fy - 6.0) * s, ((fw + 12.0) * level).max(0.5) * s, (fh + 16.0) * s);
            }
        }
        hits.push((x, py, pw, ph, Hit::Power(i)));
    }
}

/// how long the computer has been up ("5 h 18 min")
pub fn uptime() -> String {
    up_secs().map(|t| crate::faces::fmt(t as u64)).unwrap_or_default()
}

/// seconds since it started: /proc/uptime, or OpenBSD's kern.boottime
pub fn up_secs() -> Option<f64> {
    #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
    return crate::bsdsys::uptime_secs();
    #[allow(unreachable_code)]
    std::fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
}

/// a level with wavy lines off, as the shell's Slider: a thick track in the control colour, filled
/// with the accent up to the value (never less than its height), the icon inside at the left and
/// the percentage at the right, both on the accent's own colour where the fill is under them
#[allow(clippy::too_many_arguments)]
pub fn thick(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, ic: &str, value: f32, muted: bool, label: &str) {
    let mid = y + h / 2.0;
    let v = value.clamp(0.0, 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let fill = if muted { alpha(p.colors.text, 0.45) } else { p.colors.accent };
    let r = h / 2.0;
    Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, control);
    Painter::pill(pm, x * s, y * s, (w * v).max(h) * s, h * s, r * s, fill);
    if crate::draw::look().chamfer { crate::finish::cyber_cuts(pm, (x + h) * s, y * s, (w * v - h - 4.0) * s, h * s, s, control); }
    glyph_f(p, pm, ic, x + h / 2.0, mid, 20.0, if v > 0.08 && !muted { on_accent } else { p.colors.text }, s, true);
    let tw = p.width_k(label, 11.0 * s, 0) / s;
    p.text_k(pm, label, (x + w - 14.0 - tw) * s, mid * s, 11.0 * s, if v > 0.9 && !muted { on_accent } else { sub }, 0);
}

/// a level as the shell's Slider draws it with wavy lines: its icon in the first `h`, the wave,
/// the percentage at the right; returns the wave's box (logical: x, y, w, h) for dragging (with
/// wavy lines off: the thick track, the whole of it)
#[allow(clippy::too_many_arguments)]
pub fn slider(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, ic: &str, value: f32, muted: bool) -> (f32, f32, f32, f32) {
    let mid = y + h / 2.0;
    let accent = p.colors.accent;
    let faint = alpha(p.colors.text, 0.45);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let pct = format!("{}%", (value * 100.0).round());
    if !crate::draw::look().wavy { thick(p, pm, x, y, w, h, s, ic, value, muted, &pct); return (x, y, w, h); }
    glyph_f(p, pm, ic, x + h / 2.0, mid, 20.0, p.colors.text, s, true);
    let tw = p.width_k(&pct, 11.0 * s, 0) / s;
    let line_w = (w - h - tw.max(40.0) - 26.0).max(10.0);
    wavy(pm, x + h, mid, line_w, value.clamp(0.0, 1.0), s, if muted { faint } else { accent }, control);
    p.text_k(pm, &pct, (x + w - 14.0 - tw) * s, mid * s, 11.0 * s, sub, 0);
    (x + h, y, line_w, h)
}

// ── Overview and Monitor ──

/// a small heading in capitals, a little apart (a card's, a column's, a figure's)
#[allow(clippy::too_many_arguments)]
pub fn caps(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, room: f32, s: f32, col: Color) {
    let t = crate::i18n::tr(t).caps();
    // (a long word a little smaller first, then cut)
    let w = spaced_w(p, &t, 9.5 * s, 0) / s;
    let px = if w > room && w > 0.0 { (9.5 * room / w).max(8.0) } else { 9.5 };
    let t = if spaced_w(p, &t, px * s, 0) / s > room { p.fit(&t, px * s, 0, room * 0.9 * s) } else { t };
    spaced(p, pm, &t, x * s, mid * s, px * s, col, 0);
}

/// the same at a size of its own
#[allow(clippy::too_many_arguments)]
pub fn caps_px(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, room: f32, px: f32, s: f32, col: Color) {
    let t = crate::i18n::tr(t).caps();
    let t = if spaced_w(p, &t, px * s, 0) / s > room { p.fit(&t, px * s, 0, room * 0.88 * s) } else { t };
    spaced(p, pm, &t, x * s, mid * s, px * s, col, 0);
}

/// a hairline across (a card's foot, between rows)
fn hair(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, s: f32) {
    Painter::pill(pm, x * s, y * s, w * s, (1.0f32).max(s.floor()) , 0.0, p.colors.hair);
}

/// "6.2 GB"
fn gb(b: u64) -> String { format!("{:.1} GB", b as f64 / 1073741824.0) }

/// a CPU's model as people say it: "AMD Ryzen 7 9800X3D 8-Core Processor" → "Ryzen 7 9800X3D"
pub fn short_cpu(m: &str) -> String {
    let m = m.split(" @ ").next().unwrap_or(m).replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    m.split_whitespace().filter(|w| {
        let l = w.to_lowercase();
        !matches!(l.as_str(), "amd" | "intel" | "processor" | "cpu" | "core" | "with" | "radeon" | "graphics") && !l.ends_with("-core")
    }).take(4).collect::<Vec<_>>().join(" ")
}

/// a card as the concept draws them (#61): flat in the container colour, the style's thin edge or
/// the hairline, its corners the theme's
fn panel(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32) {
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let (ow, oc) = crate::draw::outline(p.colors.text, p.colors.accent);
    let edge = if ow > 0.0 { oc } else { p.colors.hair };
    crate::draw::capped(crate::draw::theme_corner(h.min(120.0), 8.0).min(crate::draw::card_corner(18.0, w, h)) * s, || edged(pm, x, y, w, h, 18.0, s, container, edge));
    if crate::draw::look().chamfer { crate::finish::cyber_card(pm, x * s, y * s, w * s, h * s, s, p.colors.accent); }
}

/// how far in a card's words keep: 16, more as Roundness cuts its corners in
fn inset(w: f32, h: f32) -> f32 { crate::draw::pad_in(20.0, w, h, 16.0) }

/// a card's head: its name in small capitals at the top left, a few quiet words at the right;
/// returns the left edge its content keeps to
#[allow(clippy::too_many_arguments)]
fn head(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), s: f32, name: &str, note: &str, mid: f32) -> f32 {
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let ins = inset(w, h);
    let nw = if note.is_empty() { 0.0 } else { (tnum_w(p, note, 11.0 * s, 0) / s).min(w * 0.6) };
    let room = w - 2.0 * ins - nw - 10.0;
    // (Cyberpunk: the name printed dark on a tag, as the game's screens label theirs)
    let tagged = crate::draw::look().chamfer;
    if tagged {
        let t = crate::i18n::tr(name).caps();
        let tw = (spaced_w(p, &t, 9.5 * s, 0) / s).min(room - 14.0) + 12.0;
        crate::finish::cyber_tag(pm, (x + ins - 6.0) * s, (y + mid - 8.0) * s, tw * s, 16.0 * s, p.colors.accent);
    }
    caps(p, pm, name, x + ins, y + mid, if tagged { room - 14.0 } else { room }, s, if tagged { crate::draw::c(10, 6, 8, 255) } else { sub });
    if !note.is_empty() {
        let t = p.fit(note, 11.0 * s, 0, (w * 0.6) * s);
        let tw = tnum_w(p, &t, 11.0 * s, 0) / s;
        tnum(p, pm, &t, (x + w - ins - tw) * s, (y + mid) * s, 11.0 * s, sub, 0);
    }
    x + ins
}

/// a figure with its unit after it, smaller: "6.2" "GB" (logical; returns where it ends)
#[allow(clippy::too_many_arguments)]
fn figure(p: &mut Painter, pm: &mut PixmapMut, num: &str, unit: &str, x: f32, mid: f32, px: f32, upx: f32, col: Color, ucol: Color, s: f32) -> f32 {
    let end = tnum(p, pm, num, x * s, mid * s, px * s, col, 0) / s;
    if unit.is_empty() { return end; }
    let (a, d) = p.metrics(px * s, 0);
    let base = mid * s + (a + d) / 2.0;
    // (a degree sign sits close; other units a little apart)
    let gap = if unit == "°" { 1.0 } else { 4.0 };
    p.text_at(pm, unit, (end + gap) * s, base, upx * s, ucol, 0);
    end + gap + p.width_k(unit, upx * s, 0) / s
}

/// a value split into its number and unit: "6.2 GB" → ("6.2", "GB")
fn split_unit(t: &str) -> (String, String) {
    match t.rsplit_once(' ') { Some((a, b)) if a.chars().any(|c| c.is_ascii_digit()) => (a.to_string(), b.to_string()), _ => (t.to_string(), String::new()) }
}

/// three small figures at a card's foot: a hairline, then each a heading over its value
#[allow(clippy::too_many_arguments)]
fn foot(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, colw: f32, s: f32, items: &[(&str, String)]) {
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    for (i, (label, val)) in items.iter().enumerate() {
        let fx = x + colw * i as f32;
        caps(p, pm, label, fx, y + 16.0, colw - 6.0, s, sub);
        let t = p.fit(val, 14.0 * s, 0, (colw - 6.0) * s);
        tnum(p, pm, &t, fx * s, (y + 35.0) * s, 14.0 * s, p.colors.text, 0);
    }
}

/// one figure's card on Overview, 300 × 258 (#61): its name and a note; its ring with the number in
/// it; its last minute beside it; three small figures at its foot
#[allow(clippy::too_many_arguments)]
fn metric(p: &mut Painter, pm: &mut PixmapMut, (x, y): (f32, f32), s: f32, (title, note, what): (&str, &str, &str), value: f32, num: &str, col: Color,
          hist: Option<&std::collections::VecDeque<f32>>, feet: &[(&str, String); 3]) {
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let (w, h) = (300.0, 258.0);
    panel(p, pm, x, y, w, h, s);
    let lx = head(p, pm, (x, y, w, h), s, title, note, 21.0);
    let rx = x + w - (lx - x);
    caps(p, pm, what, x + 158.0, y + 40.0, rx - x - 158.0, s, sub);
    // (the ring: 116 across, its number in the middle with what it counts under it)
    let (cx, cy, d, thick) = (x + 80.0, y + 104.0, 116.0, 10.0);
    ring(p, pm, cx, cy, d, thick, value, col, "", s);
    let (n, u) = split_unit(num);
    let (n, u) = if u.is_empty() && n.ends_with('%') { (n.trim_end_matches('%').to_string(), "%".to_string()) } else if u.is_empty() && n.ends_with('°') { (n.trim_end_matches('°').to_string(), "°".to_string()) } else { (n, u) };
    let tw = tnum_w(p, &n, 30.0 * s, 0) / s;
    tnum(p, pm, &n, (cx - tw / 2.0) * s, (cy - 4.0) * s, 30.0 * s, p.colors.text, 0);
    if !u.is_empty() { centered(p, pm, &u, cx, cy + 20.0, 11.0, sub, 0, s); }
    if let Some(hv) = hist { spark_line(pm, hv, x + 158.0, y + 125.0, rx - x - 158.0, 63.0, col, s); }
    hair(p, pm, lx, y + 202.0, rx - lx, s);
    foot(p, pm, lx, y + 202.0, 92.0, s, feet);
}

/// bytes for show: "612 MB", "4.8 GB", "1.2 TB"
pub fn bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1e12 { format!("{:.1} TB", b / 1099511627776.0) } else if b >= 1073741824.0 { format!("{:.1} GB", b / 1073741824.0) } else { format!("{} MB", (b / 1048576.0).round()) }
}

/// Overview (#61), as the concept lays it out: CPU, memory, GPU and the network as four cards
/// with a ring and their last minute; the weather with its next hours at the top right; this
/// session under it, with the battery and the disks
fn overview(p: &mut Painter, pm: &mut PixmapMut, y0: f32, s: f32, v: &View, mo: &mut crate::draw::Motion, _hits: &mut [(f32, f32, f32, f32, Hit)]) {
    use crate::draw::{mid as id, STANDARD};
    let e = &v.extra;
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let tertiary = p.colors.m("tertiary", (192, 192, 192), 1.0);
    let secondary = p.colors.m("secondary", (255, 255, 255), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let m = MON.lock().ok().and_then(|g| g.clone()).unwrap_or_default();
    // the four figures
    let none = crate::stats::Stats::default();
    let st = e.stats.unwrap_or(&none);
    let cpu_name = e.info.iter().find(|(k, _)| k == "cpu").map(|(_, v)| short_cpu(v)).unwrap_or_default();
    let ghz = if m.mhz > 0.0 { format!("{:.1} GHz", m.mhz / 1000.0) } else { "—".into() };
    let load = m.load.map_or("—".to_string(), |l| format!("{:.2}", l[0]));
    let (total, avail, free) = if m.mem[0] > 0 { (m.mem[0], m.mem[1].min(m.mem[0]), m.mem[2].min(m.mem[1])) } else { (st.mem_total, st.mem_total.saturating_sub(st.mem_used), st.mem_total.saturating_sub(st.mem_used)) };
    let swap = if m.mem[3] > 0 { bytes(m.mem[3].saturating_sub(m.mem[4])) } else { "0 GB".into() };
    let k0 = mo.to(id("ovring", 0), st.cpu as f32 / 100.0, 600.0, STANDARD);
    metric(p, pm, (LX, y0 + 90.0), s, ("CPU", &cpu_name, "Load · 60 s"), k0, &format!("{}%", st.cpu), accent, Some(&st.hist[0]),
           &[("Frequency", ghz), ("Temperature", crate::stats::temp_text(st.temp, " °C")), ("Load", load)]);
    let k1 = mo.to(id("ovring", 1), st.mem as f32 / 100.0, 600.0, STANDARD);
    metric(p, pm, (334.0, y0 + 90.0), s, ("Memory", &if total > 0 { format!("{} GB", (total as f64 / 1073741824.0).round()) } else { String::new() }, "Use · 60 s"), k1, &format!("{}%", st.mem), tertiary, Some(&st.hist[2]),
           &[("In use", gb(total - avail)), ("Cache", gb(avail.saturating_sub(free))), ("Swap", swap)]);
    let k2 = mo.to(id("ovring", 2), if st.gpu_seen { st.gpu as f32 / 100.0 } else { 0.0 }, 600.0, STANDARD);
    metric(p, pm, (LX, y0 + 360.0), s, ("GPU", &if st.vram_total > 0 { crate::i18n::trf("{} VRAM", &[&format!("{} GB", (st.vram_total as f64 / 1073741824.0).round())]) } else { String::new() }, "Load · 60 s"),
           k2, &if st.gpu_seen { format!("{}%", st.gpu) } else { "—".into() }, secondary, Some(&st.hist[1]),
           &[("Temperature", crate::stats::temp_text(st.gpu_temp, " °C")), ("VRAM", if st.vram_total > 0 { gb(st.vram_used) } else if st.gpu_inside { crate::i18n::tr("Shared").to_string() } else { "—".into() }), ("Clock", if st.gpu_clock > 0.0 { format!("{:.1} GHz", st.gpu_clock / 1000.0) } else { "—".into() })]);
    // the network: its speeds now beside its last minute
    let (x, y, w, h) = (334.0, y0 + 360.0, 300.0, 258.0);
    panel(p, pm, x, y, w, h, s);
    let lx = head(p, pm, (x, y, w, h), s, "Network", &m.iface_note(), 21.0);
    let rx = x + w - (lx - x);
    caps(p, pm, "Traffic · 60 s", x + 158.0, y + 40.0, rx - x - 158.0, s, sub);
    for (k, (ic, val)) in [("arrow_downward", m.rate.map(|r| r.0)), ("arrow_upward", m.rate.map(|r| r.1))].iter().enumerate() {
        let mid = y + 99.0 + 32.0 * k as f32;
        glyph(p, pm, ic, lx + 6.0, mid, 14.0, sub, s);
        let (n, u) = val.map_or(("…".to_string(), String::new()), |b| split_unit(&rate(b)));
        figure(p, pm, &n, &u, lx + 20.0, mid, 20.0, 10.0, text, sub, s);
    }
    let top = m.net.iter().map(|r| r.0.max(r.1)).fold(1.0f32, f32::max);
    let down: std::collections::VecDeque<f32> = m.net.iter().map(|r| r.0 / top).collect();
    spark_line(pm, &down, x + 160.0, y + 64.0, rx - x - 160.0, 125.0, secondary, s);
    hair(p, pm, lx, y + 202.0, rx - lx, s);
    let ping = match e.pings.last().copied() { _ if crate::net::off() => crate::i18n::tr("Off").to_string(), None => "…".to_string(), Some(v) if v < 0.0 => crate::i18n::tr("Offline").to_string(), Some(v) => format!("{} ms", v.round()) };
    foot(p, pm, lx, y + 202.0, 92.0, s, &[("Received", if m.total.0 > 0 { bytes(m.total.0) } else { "—".into() }), ("Sent", if m.total.1 > 0 { bytes(m.total.1) } else { "—".into() }), ("Latency", ping)]);
    // the weather: now, then the next hours as five chips
    let (x, y, w, h) = (648.0, y0 + 90.0, 393.0, 166.0);
    panel(p, pm, x, y, w, h, s);
    let ((hh, mm, _), _, _) = crate::stats::clock_parts();
    let note = e.weather.map(|w| w.city.clone()).filter(|c| !c.is_empty()).map_or(crate::clockfmt::hm(hh, mm), |c| format!("{c} · {}", crate::clockfmt::hm(hh, mm)));
    let lx = head(p, pm, (x, y, w, h), s, "Weather", &note, 21.0);
    let rx = x + w - (lx - x);
    match e.weather {
        Some(wt) => {
            crate::draw::capped(crate::draw::theme_corner(46.0, 4.0) * s, || Painter::pill(pm, lx * s, (y + 37.0) * s, 46.0 * s, 46.0 * s, 12.0 * s, control));
            glyph_f(p, pm, crate::desk::weather_icon(wt.code, wt.day), lx + 23.0, y + 60.0, 26.0, text, s, true);
            figure(p, pm, &format!("{}", wt.temp.round()), "°", lx + 58.0, y + 51.0, 28.0, 28.0, text, text, s);
            let d = format!("{} · {}", crate::i18n::tr(crate::desk::describe(wt.code)), crate::i18n::trf("Feels {}°", &[&wt.feels.round()]));
            let d = p.fit(&d, 11.0 * s, 0, (rx - lx - 58.0 - 120.0) * s);
            p.text_k(pm, &d, (lx + 58.0) * s, (y + 75.0) * s, 11.0 * s, sub, 0);
            if let Some((_, hi, lo, _)) = wt.days.first() {
                let t = crate::i18n::trf("High {}° · low {}°", &[&hi.round(), &lo.round()]);
                let tw = tnum_w(p, &t, 11.0 * s, 0) / s;
                tnum(p, pm, &t, (rx - tw) * s, (y + 52.0) * s, 11.0 * s, text, 0);
            }
            if let Some(r) = wt.rain.first() {
                let t = crate::i18n::trf("Rain {}%", &[r]);
                let tw = tnum_w(p, &t, 11.0 * s, 0) / s;
                tnum(p, pm, &t, (rx - tw) * s, (y + 68.0) * s, 11.0 * s, sub, 0);
            }
            // (now, then every second hour; now in a filled chip, the rest with an edge only)
            let gap = 7.0;
            let cw = (rx - lx - 4.0 * gap) / 5.0;
            let (cy, ch) = (y + 91.0, 61.0);
            // (by day or by night: every hour had the sun, 23:00 too)
            let mut chips: Vec<(String, u32, f32, bool)> = vec![(crate::i18n::tr("Now").to_string(), wt.code, wt.temp, wt.day)];
            chips.extend(wt.hours.iter().enumerate().filter(|(i, _)| i % 2 == 0).skip(1).take(4).map(|(_, h)| (crate::clockfmt::kept_hour(&h.0), h.2, h.1, by_day(&h.0))));
            for (k, (label, code, temp, day)) in chips.iter().enumerate() {
                let cx = lx + k as f32 * (cw + gap);
                if k == 0 { crate::draw::capped(crate::draw::theme_corner(ch, 4.0) * s, || Painter::pill(pm, cx * s, cy * s, cw * s, ch * s, 10.0 * s, high)); }
                crate::draw::capped(crate::draw::theme_corner(ch, 4.0) * s, || Painter::outlined_plain(pm, cx * s, cy * s, cw * s, ch * s, 10.0 * s, Color::TRANSPARENT, s.max(1.0), p.colors.hair));
                let lpx = fit_px(p, label, 10.0, cw - 6.0, s);
                centered(p, pm, label, cx + cw / 2.0, cy + 13.0, lpx, if k == 0 { text } else { sub }, 0, s);
                glyph(p, pm, crate::desk::weather_icon(*code, *day), cx + cw / 2.0, cy + 32.0, 15.0, text, s);
                let t = format!("{}°", temp.round());
                let tw = tnum_w(p, &t, 12.0 * s, 0) / s;
                tnum(p, pm, &t, (cx + (cw - tw) / 2.0) * s, (cy + 48.0) * s, 12.0 * s, text, 0);
            }
        }
        None => { p.text_k(pm, if crate::net::off() { crate::net::OFF } else { "Getting the weather…" }, lx * s, (y + 60.0) * s, 13.0 * s, sub, 0); }
    }
    // this session: how long it's been up, this computer, the battery and the disks
    let (x, y, w, h) = (648.0, y0 + 270.0, 393.0, 348.0);
    panel(p, pm, x, y, w, h, s);
    let desk = std::env::var("XDG_CURRENT_DESKTOP").ok().and_then(|d| d.split(':').next().map(String::from)).unwrap_or_default();
    let lx = head(p, pm, (x, y, w, h), s, "Session", &desk, 21.0);
    let rx = x + w - (lx - x);
    let iw = rx - lx;
    let up = if v.uptime.is_empty() { "—".to_string() } else { v.uptime.to_string() };
    let up = p.fit(&up, 30.0 * s, 0, (iw - 60.0) * s);
    let end = tnum(p, pm, &up, lx * s, (y + 53.0) * s, 30.0 * s, text, 0) / s;
    let (a, d) = p.metrics(30.0 * s, 0);
    p.text_at(pm, "up", (end + 6.0) * s, (y + 53.0) * s + (a + d) / 2.0, 12.0 * s, sub, 0);
    if let Some(t) = up_secs() {
        let boot = unsafe {
            let now = libc::time(std::ptr::null_mut()) - t as libc::time_t;
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now, &mut tm);
            crate::clockfmt::hm(tm.tm_hour as u32, tm.tm_min as u32)
        };
        let l = format!("{} · {}", v.date, crate::i18n::trf("Up since {}", &[&boot]));
        let l = p.fit(&l, 11.0 * s, 0, iw * s);
        tnum(p, pm, &l, lx * s, (y + 81.0) * s, 11.0 * s, sub, 0);
    }
    hair(p, pm, lx, y + 100.0, iw, s);
    for (i, (label, key)) in [("System", "os"), ("Kernel", "kernel"), ("Host", "host")].iter().enumerate() {
        let mid = y + 118.0 + i as f32 * 34.5;
        let lw = (p.width_k(label, 11.0 * s, 0) / s).min(iw * 0.4);
        let l = p.fit(label, 11.0 * s, 0, lw * s);
        p.text_k(pm, &l, lx * s, mid * s, 11.0 * s, sub, 0);
        let val = e.info.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).filter(|v| !v.is_empty()).unwrap_or("—");
        let t = p.fit(val, 12.0 * s, 0, (iw - lw - 12.0) * s);
        let tw = p.width_k(&t, 12.0 * s, 0) / s;
        p.text_k(pm, &t, (rx - tw) * s, mid * s, 12.0 * s, text, 0);
        hair(p, pm, lx, mid + 16.5, iw, s);
    }
    // (the battery: how full, how long; none: said so, the bar empty)
    let b = crate::wfaces::battery();
    let note = if !b.present { crate::i18n::tr("No battery").to_string() } else if b.full { crate::i18n::tr("Full").to_string() }
        else if b.secs > 0 { format!("{}% · {}", (b.level * 100.0).round(), crate::wfaces::hm(b.secs)) } else { format!("{}%", (b.level * 100.0).round()) };
    caps(p, pm, "Battery", lx, y + 246.0, iw * 0.5, s, sub);
    let tw = tnum_w(p, &note, 11.0 * s, 0) / s;
    tnum(p, pm, &note, (rx - tw) * s, (y + 246.0) * s, 11.0 * s, sub, 0);
    let track = alpha(text, 0.14);
    Painter::pill(pm, lx * s, (y + 262.0) * s, iw * s, 7.0 * s, 3.5 * s, track);
    if b.present { Painter::pill(pm, lx * s, (y + 262.0) * s, (iw * b.level.clamp(0.0, 1.0)).max(7.0) * s, 7.0 * s, 3.5 * s, if b.level < 0.15 && !b.charging { danger } else { accent }); }
    // (the disks: one bar, each disk's used part in its own colour, a word for each under it)
    let size: u64 = e.disks.iter().map(|d| d.1).sum();
    let used: u64 = e.disks.iter().map(|d| d.2).sum();
    caps(p, pm, "Storage", lx, y + 289.0, iw * 0.5, s, sub);
    let note = if size > 0 { crate::i18n::trf("{} of {}", &[&bytes(used), &bytes(size)]) } else { "…".into() };
    let tw = tnum_w(p, &note, 11.0 * s, 0) / s;
    tnum(p, pm, &note, (rx - tw) * s, (y + 289.0) * s, 11.0 * s, sub, 0);
    Painter::pill(pm, lx * s, (y + 304.0) * s, iw * s, 7.0 * s, 3.5 * s, track);
    let cols = [accent, tertiary, secondary, sub];
    let mut bx = lx;
    let mut legend = lx;
    for (i, (at, _, u)) in e.disks.iter().enumerate() {
        let sw = iw * *u as f32 / size.max(1) as f32;
        if sw >= 1.0 { Painter::pill(pm, bx * s, (y + 304.0) * s, (sw - 2.0).max(2.0) * s, 7.0 * s, 2.0 * s, cols[i % 4]); }
        bx += sw;
        let t = format!("{at} {}", bytes(*u));
        let tw = tnum_w(p, &t, 10.0 * s, 0) / s;
        if legend + 10.0 + tw > rx { continue; }
        Painter::pill(pm, legend * s, (y + 321.0) * s, 6.0 * s, 6.0 * s, 1.5 * s, cols[i % 4]);
        tnum(p, pm, &t, (legend + 10.0) * s, (y + 324.0) * s, 10.0 * s, sub, 0);
        legend += 10.0 + tw + 14.0;
    }
}

/// the calendars' weekday heads, Monday first, in the language picked: each day its own (the
/// same "T" went to the translator for Tuesday and Thursday, "S" for Saturday and Sunday, and a
/// language can't tell them apart from that (#333)). The short names' first letters when they're
/// all different, else their last ones (Chinese: 一 … 日), else the short names
/// whether the sun is up at an hour of the forecast ("23:00"), about
fn by_day(at: &str) -> bool { (6..20).contains(&at.get(0..2).and_then(|x| x.trim_end_matches(':').parse::<u32>().ok()).unwrap_or(12)) }
pub fn day_heads() -> [String; 7] {
    const SHORT: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let short: Vec<String> = SHORT.iter().map(|d| crate::i18n::tr(d).to_string()).collect();
    if short.iter().zip(SHORT).all(|(a, b)| a == b) { return ["M", "T", "W", "T", "F", "S", "S"].map(String::from); }
    let pick = |f: &dyn Fn(&str) -> Option<char>| -> Option<Vec<String>> {
        let l: Vec<String> = short.iter().map(|d| f(d).map(|c| c.to_uppercase().collect())).collect::<Option<_>>()?;
        let distinct = l.iter().enumerate().all(|(i, a)| l.iter().skip(i + 1).all(|b| a != b));
        distinct.then_some(l)
    };
    let l = pick(&|d: &str| d.chars().next()).or_else(|| pick(&|d: &str| d.chars().last())).unwrap_or_else(|| short.clone());
    std::array::from_fn(|i| l[i].clone())
}

/// a head's size: `px`, smaller when it's wider than `room` (logical)
pub fn fit_px(p: &mut Painter, t: &str, px: f32, room: f32, s: f32) -> f32 { fit_px_k(p, t, px, room, s, 0) }
fn fit_px_k(p: &mut Painter, t: &str, px: f32, room: f32, s: f32, k: u8) -> f32 {
    let w = p.width_k(t, px * s, k) / s;
    if w <= room || w <= 0.0 { px } else { (px * room / w).max(6.0) }
}

/// the ISO week of a day (`yd` 0-based day of the year, `wd` 0 Sunday) in year `y`: Monday first,
/// the first week the one with the year's first Thursday. The count before started weeks on
/// Sunday, and 3 and 4 January 2026, in one row of the Monday-first grid, were weeks 1 and 2 (#332)
#[cfg_attr(not(test), allow(dead_code))]
fn iso_week(y: i32, yd: i32, wd: i32) -> u32 {
    let jan1 = |y: i32| { let y = y - 1; (1 + 5 * (y % 4) + 4 * (y % 100) + 6 * (y % 400)) % 7 };
    let weeks = |y: i32| -> u32 { let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0; if jan1(y) == 4 || (leap && jan1(y) == 3) { 53 } else { 52 } };
    let w = (yd + 1 - (wd + 6) % 7 - 1 + 10) / 7;
    if w < 1 { weeks(y - 1) } else if w as u32 > weeks(y) { 1 } else { w as u32 }
}

/// a ring (ui/Ring.qml): the track all round, the value from the top, its number in the middle
#[allow(clippy::too_many_arguments)]
fn ring(p: &mut Painter, pm: &mut PixmapMut, cx: f32, cy: f32, d: f32, thick: f32, value: f32, col: Color, t: &str, s: f32) {
    let rad = d / 2.0 - thick / 2.0;
    let track = alpha(p.colors.text, 0.14);
    let arc = |from: f32, sweep: f32| {
        let n = ((sweep.abs() / 3.0).ceil() as usize).max(2);
        let mut pb = PathBuilder::new();
        for i in 0..=n {
            let a = (from + sweep * i as f32 / n as f32).to_radians();
            let (x, y) = ((cx + rad * a.cos()) * s, (cy + rad * a.sin()) * s);
            if i == 0 { pb.move_to(x, y); } else { pb.line_to(x, y); }
        }
        pb.finish()
    };
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let st = Stroke { width: thick * s, line_cap: LineCap::Round, ..Default::default() };
    if let Some(path) = arc(0.0, 360.0) { paint.set_color(track); pm.stroke_path(&path, &paint, &st, Transform::identity(), None); }
    if let Some(path) = arc(-90.0, 360.0 * value.clamp(0.005, 1.0)) { paint.set_color(col); pm.stroke_path(&path, &paint, &st, Transform::identity(), None); }
    let px = (d * 0.24).round();
    let tw = tnum_w(p, t, px * s, 3) / s;
    tnum(p, pm, t, (cx - tw / 2.0) * s, cy * s, px * s, p.colors.text, 3);
}

/// a rate for show: "640 B/s", "74 KB/s", "1.3 MB/s"
pub fn rate(b: f64) -> String {
    if b < 1024.0 { format!("{} B/s", b.round()) } else if b < 1048576.0 { format!("{} KB/s", (b / 1024.0).round()) } else { format!("{:.1} MB/s", b / 1048576.0) }
}

/// a few words in a thin pill (logical; right edge at `r`): returns its left edge
#[allow(clippy::too_many_arguments)]
fn chip(p: &mut Painter, pm: &mut PixmapMut, t: &str, r: f32, mid: f32, s: f32) -> f32 {
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let tw = tnum_w(p, t, 11.0 * s, 0) / s;
    let w = tw + 18.0;
    Painter::outlined_plain(pm, (r - w) * s, (mid - 10.0) * s, w * s, 20.0 * s, 10.0 * s, Color::TRANSPARENT, s.max(1.0), p.colors.hair);
    tnum(p, pm, t, (r - w + 9.0) * s, mid * s, 11.0 * s, sub, 0);
    r - w
}

/// Monitor (#61), as the concept lays it out: the processor over the last minute with its scale,
/// the load beside it and each core under it; memory in its parts; the network; the busiest processes
fn monitor(p: &mut Painter, pm: &mut PixmapMut, y0: f32, s: f32, v: &View) {
    let e = &v.extra;
    let accent = p.colors.accent;
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let tertiary = p.colors.m("tertiary", (192, 192, 192), 1.0);
    let secondary = p.colors.m("secondary", (255, 255, 255), 1.0);
    let track = alpha(text, 0.14);
    let m = MON.lock().ok().and_then(|g| g.clone()).unwrap_or_default();
    let none = crate::stats::Stats::default();
    let st = e.stats.unwrap_or(&none);
    // the processor
    let (x, y, w, h) = (LX, y0 + 90.0, 611.0, 235.0);
    panel(p, pm, x, y, w, h, s);
    let ins = inset(w, h);
    let (lx, rx) = (x + ins, x + w - ins);
    caps(p, pm, "CPU", lx, y + 31.0, 40.0, s, sub);
    let cw_ = spaced_w(p, &crate::i18n::tr("CPU").caps(), 9.5 * s, 0) / s;
    tnum(p, pm, &format!("{}%", st.cpu), (lx + cw_ + 10.0) * s, (y + 27.0) * s, 23.0 * s, text, 0);
    let threads = if m.cores.is_empty() { std::thread::available_parallelism().map_or(0, |n| n.get()) } else { m.cores.len() };
    let mut cores_note = crate::i18n::trf("{} threads", &[&threads]);
    if m.mhz > 0.0 { cores_note = format!("{cores_note} · {:.1} GHz", m.mhz / 1000.0); }
    let left = chip(p, pm, &cores_note, rx, y + 31.0, s);
    if st.temp > 0.5 { chip(p, pm, &crate::stats::temp_text(st.temp, "°C"), left - 7.0, y + 31.0, s); }
    // (the last minute, 0–100 %, with its scale, its times, and lines across at the half)
    let (gx, gy, gw, gh) = (x + 44.0, y + 55.0, 406.0, 117.0);
    for (k, l) in ["100%", "50%", "0%"].iter().enumerate() {
        let ly = gy + gh * k as f32 / 2.0;
        Painter::pill(pm, gx * s, ly * s, gw * s, s.max(1.0), 0.0, alpha(p.colors.hair, 0.6));
        let tw = tnum_w(p, l, 9.0 * s, 0) / s;
        tnum(p, pm, l, (gx - 4.0 - tw) * s, ly * s, 9.0 * s, faint, 0);
    }
    spark_line(pm, &st.hist[0], gx, gy, gw, gh, accent, s);
    for (k, l) in ["60 s ago", "30 s", "now"].iter().enumerate() {
        let tw = p.width_k(l, 9.5 * s, 0) / s;
        let lx_ = gx + gw * k as f32 / 2.0 - tw * k as f32 / 2.0;
        p.text_k(pm, l, lx_ * s, (gy + gh + 14.0) * s, 9.5 * s, faint, 0);
    }
    // (a line, then the load over 1, 5 and 15 minutes and the threads running)
    Painter::pill(pm, (x + 465.0) * s, (gy - 5.0) * s, s.max(1.0), (gh + 25.0) * s, 0.0, p.colors.hair);
    let loads = m.load.map(|l| l.map(|v| format!("{v:.2}"))).unwrap_or_else(|| ["—".into(), "—".into(), "—".into()]);
    let col_x = x + 478.0;
    for (k, (label, val)) in [("Load 1 min", loads[0].clone()), ("Load 5 min", loads[1].clone()), ("Load 15 min", loads[2].clone()), ("Threads", if m.threads > 0 { m.threads.to_string() } else { "—".into() })].iter().enumerate() {
        let ry = gy + k as f32 * 37.7;
        caps(p, pm, label, col_x, ry, rx - col_x, s, sub);
        tnum(p, pm, val, col_x * s, (ry + 17.0) * s, 13.0 * s, text, 0);
    }
    // (each core under it: eight across, more put together in eight)
    let n = m.cores.len();
    if n > 0 {
        let cells = n.min(8);
        let per = n.div_ceil(cells);
        let vals: Vec<(String, f32)> = (0..n.div_ceil(per)).map(|g| {
            let (a, b) = (g * per, ((g + 1) * per).min(n));
            let v = m.cores[a..b].iter().sum::<f32>() / (b - a) as f32;
            (if b - a == 1 { format!("c{a}") } else { format!("c{a}–{}", b - 1) }, v)
        }).collect();
        let gap = 8.0;
        let cell = (rx - lx - (vals.len() - 1) as f32 * gap) / vals.len() as f32;
        for (k, (label, val)) in vals.iter().enumerate() {
            let cx = lx + k as f32 * (cell + gap);
            tnum(p, pm, label, cx * s, (y + 206.0) * s, 9.5 * s, sub, 0);
            let t = format!("{}%", (val * 100.0).round());
            let tw = tnum_w(p, &t, 9.5 * s, 0) / s;
            tnum(p, pm, &t, (cx + cell - tw) * s, (y + 206.0) * s, 9.5 * s, text, 0);
            Painter::pill(pm, cx * s, (y + 218.0) * s, cell * s, 4.0 * s, 2.0 * s, track);
            Painter::pill(pm, cx * s, (y + 218.0) * s, (cell * val.clamp(0.0, 1.0)).max(4.0) * s, 4.0 * s, 2.0 * s, accent);
        }
    }
    // memory, in its parts: in use, the cache the system gives back when asked, free
    let (x, y, w, h) = (LX, y0 + 341.0, 299.0, 276.0);
    panel(p, pm, x, y, w, h, s);
    let ins = inset(w, h);
    let (lx, rx) = (x + ins, x + w - ins);
    let iw = rx - lx;
    caps(p, pm, "Memory", lx, y + 19.0, iw - 30.0, s, sub);
    glyph(p, pm, "memory", rx - 8.0, y + 19.0, 15.0, sub, s);
    let (total, avail, free) = match m.mem[0] {
        t if t > 0 => (t, m.mem[1].min(t), m.mem[2].min(m.mem[1].min(t))),
        _ => (st.mem_total, st.mem_total.saturating_sub(st.mem_used), st.mem_total.saturating_sub(st.mem_used)),
    };
    if total > 0 {
        let used = total - avail;
        let cache = avail - free;
        let (n, u) = split_unit(&gb(used));
        figure(p, pm, &n, &u, lx, y + 43.0, 30.0, 11.0, text, sub, s);
        let t = format!("{}%", 100 * used / total);
        let tw = tnum_w(p, &t, 15.0 * s, 0) / s;
        tnum(p, pm, &t, (rx - tw) * s, (y + 36.0) * s, 15.0 * s, text, 0);
        let uw = spaced_w(p, &crate::i18n::tr("Used").caps(), 9.5 * s, 0) / s;
        caps(p, pm, "Used", rx - uw, y + 51.0, 60.0, s, sub);
        let l = crate::i18n::trf("of {} · {} available", &[&gb(total), &gb(avail)]);
        let l = p.fit(&l, 11.0 * s, 0, iw * s);
        tnum(p, pm, &l, lx * s, (y + 68.0) * s, 11.0 * s, sub, 0);
        // (one bar in three parts; the cache a shade of the in-use colour, solid)
        let by_ = y + 87.0;
        let cache_col = crate::draw::lerp(tertiary, container, 0.55);
        Painter::pill(pm, lx * s, by_ * s, iw * s, 9.0 * s, 4.5 * s, track);
        let (a, b) = (iw * used as f32 / total as f32, iw * cache as f32 / total as f32);
        if a > 0.5 { Painter::pill(pm, lx * s, by_ * s, (a - 2.0).max(4.0) * s, 9.0 * s, 4.5 * s, tertiary); }
        if b > 0.5 { Painter::pill(pm, (lx + a) * s, by_ * s, (b - 2.0).max(4.0) * s, 9.0 * s, 4.5 * s, cache_col); }
        for (k, (label, val, col)) in [("In use", used, tertiary), ("Cache / buffers", cache, cache_col), ("Free", free, control)].iter().enumerate() {
            let ry = y + 118.0 + k as f32 * 37.5;
            Painter::pill(pm, lx * s, (ry - 3.0) * s, 6.0 * s, 6.0 * s, 1.5 * s, *col);
            p.text_k(pm, label, (lx + 14.0) * s, ry * s, 11.0 * s, sub, 0);
            let t = gb(*val);
            let tw = tnum_w(p, &t, 12.0 * s, 0) / s;
            tnum(p, pm, &t, (rx - tw) * s, ry * s, 12.0 * s, text, 0);
            if k < 2 { hair(p, pm, lx, ry + 18.5, iw, s); }
        }
        hair(p, pm, lx, y + 222.0, iw, s);
        let swap = if m.mem[3] > 0 { gb(m.mem[3].saturating_sub(m.mem[4])) } else { "0 GB".into() };
        foot(p, pm, lx, y + 222.0, iw / 3.0, s, &[("Available", gb(avail)), ("Committed", if m.mem[5] > 0 { gb(m.mem[5]) } else { "—".into() }), ("Swap", swap)]);
    }
    // the network: down and up now in two boxes, both over the last minute, then the totals and the ping
    let (x, y, w, h) = (334.0, y0 + 341.0, 299.0, 276.0);
    panel(p, pm, x, y, w, h, s);
    let lx = head(p, pm, (x, y, w, h), s, "Network", &m.iface_note(), 19.0);
    let rx = x + w - (lx - x);
    let iw = rx - lx;
    let bw = (iw - 9.0) / 2.0;
    for (k, (ic, label, val)) in [("arrow_downward", "Download", m.rate.map(|r| r.0)), ("arrow_upward", "Upload", m.rate.map(|r| r.1))].iter().enumerate() {
        let bx = lx + k as f32 * (bw + 9.0);
        crate::draw::capped(crate::draw::theme_corner(49.0, 4.0) * s, || Painter::outlined_plain(pm, bx * s, (y + 36.0) * s, bw * s, 49.0 * s, 10.0 * s, Color::TRANSPARENT, s.max(1.0), p.colors.hair));
        caps(p, pm, label, bx + 12.0, y + 48.0, bw - 20.0, s, sub);
        glyph(p, pm, ic, bx + 18.0, y + 67.0, 14.0, sub, s);
        let (n, u) = val.map_or(("…".to_string(), String::new()), |b| split_unit(&rate(b)));
        figure(p, pm, &n, &u, bx + 30.0, y + 67.0, 19.0, 10.0, text, sub, s);
    }
    let (gy, gh) = (y + 109.0, 101.0);
    let top = m.net.iter().map(|r| r.0.max(r.1)).fold(1.0f32, f32::max);
    let down: std::collections::VecDeque<f32> = m.net.iter().map(|r| r.0 / top).collect();
    let up: std::collections::VecDeque<f32> = m.net.iter().map(|r| r.1 / top).collect();
    spark_line(pm, &down, lx, gy, iw, gh, secondary, s);
    spark_plain(pm, &up, lx, gy, iw, gh, faint, s);
    hair(p, pm, lx, y + 222.0, iw, s);
    let ping = match e.pings.last().copied() { _ if crate::net::off() => crate::i18n::tr("Off").to_string(), None => "…".to_string(), Some(v) if v < 0.0 => crate::i18n::tr("Offline").to_string(), Some(v) => format!("{} ms", v.round()) };
    foot(p, pm, lx, y + 222.0, iw / 3.0, s, &[("Received", if m.total.0 > 0 { bytes(m.total.0) } else { "—".into() }), ("Sent", if m.total.1 > 0 { bytes(m.total.1) } else { "—".into() }), ("Latency", ping)]);
    // the busiest processes: the threads and their states, then a row each by CPU
    let (x, y, w, h) = (648.0, y0 + 90.0, 393.0, 527.0);
    panel(p, pm, x, y, w, h, s);
    let ins = inset(w, h).min(14.0);
    let (lx, rx) = (x + ins, x + w - ins - 9.0);
    let shown = m.procs.len().min(9);
    let note = if m.nprocs > 0 { crate::i18n::trf("showing {} of {}", &[&shown, &m.nprocs]) } else { String::new() };
    caps(p, pm, "Processes", lx, y + 21.0, 160.0, s, sub);
    let tw = tnum_w(p, &note, 11.0 * s, 0) / s;
    tnum(p, pm, &note, (x + w - ins - tw) * s, (y + 21.0) * s, 11.0 * s, sub, 0);
    for (k, (label, val)) in [("Threads", m.threads), ("Running", m.running), ("Sleeping", m.sleeping)].iter().enumerate() {
        let cx = lx + k as f32 * 124.0;
        caps(p, pm, label, cx, y + 54.0, 116.0, s, sub);
        let t = if m.nprocs > 0 { val.to_string() } else { "—".into() };
        tnum(p, pm, &t, cx * s, (y + 71.0) * s, 16.0 * s, text, 0);
    }
    hair(p, pm, lx, y + 90.0, x + w - ins - lx, s);
    let (name_x, cpu_r, ram_r) = (lx + 46.0, x + 300.0, rx);
    caps(p, pm, "Process", name_x, y + 108.0, 120.0, s, sub);
    let cl = format!("{} ↓", crate::i18n::tr("CPU").caps());
    let tw = p.width_k(&cl, 9.5 * s, 5) / s;
    p.text_k(pm, &cl, (cpu_r - tw) * s, (y + 108.0) * s, 9.5 * s, sub, 5);
    let rl = crate::i18n::tr("RAM").caps();
    let tw = p.width_k(&rl, 9.5 * s, 5) / s;
    p.text_k(pm, &rl, (ram_r - tw) * s, (y + 108.0) * s, 9.5 * s, sub, 5);
    if m.procs.is_empty() { p.text_k(pm, if cfg!(target_os = "linux") { "Reading…" } else { "Not on this system" }, name_x * s, (y + 140.0) * s, 12.0 * s, sub, 0); }
    let top_rss = m.procs.iter().map(|p| p.rss).max().unwrap_or(1).max(1);
    let (cpu_w, ram_w) = (59.0, 61.0);
    for (i, pr) in m.procs.iter().take(9).enumerate() {
        let mid = y + 138.0 + i as f32 * 43.5;
        // (its first letter in a small square; the colours stay the theme's)
        crate::draw::capped(crate::draw::theme_corner(28.0, 4.0) * s, || Painter::pill(pm, (lx + 8.0) * s, (mid - 8.0) * s, 28.0 * s, 28.0 * s, 8.0 * s, control));
        let letter: String = pr.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        centered(p, pm, &letter, lx + 22.0, mid + 6.0, 12.0, text, 5, s);
        let room = cpu_r - cpu_w - 10.0 - name_x;
        let name = p.fit(&pr.name, 13.0 * s, 0, room * s);
        p.text_k(pm, &name, name_x * s, mid * s, 13.0 * s, text, 0);
        let line = if pr.threads == 1 { crate::i18n::trf("{} · PID {} · 1 thread", &[&pr.user, &pr.pid]) } else { crate::i18n::trf("{} · PID {} · {} threads", &[&pr.user, &pr.pid, &pr.threads]) };
        let line = p.fit(&line, 10.0 * s, 0, room * s);
        tnum(p, pm, &line, name_x * s, (mid + 14.0) * s, 10.0 * s, sub, 0);
        let t = format!("{:.1}%", pr.cpu);
        let tw = tnum_w(p, &t, 11.0 * s, 0) / s;
        tnum(p, pm, &t, (cpu_r - tw) * s, (mid + 2.0) * s, 11.0 * s, text, 0);
        Painter::pill(pm, (cpu_r - cpu_w) * s, (mid + 14.0) * s, cpu_w * s, 3.0 * s, 1.5 * s, track);
        Painter::pill(pm, (cpu_r - cpu_w) * s, (mid + 14.0) * s, (cpu_w * (pr.cpu / 100.0).clamp(0.0, 1.0)).max(3.0) * s, 3.0 * s, 1.5 * s, accent);
        let t = if pr.rss >= 1073741824 { gb(pr.rss) } else { format!("{} MB", pr.rss / 1048576) };
        let tw = tnum_w(p, &t, 11.0 * s, 0) / s;
        tnum(p, pm, &t, (ram_r - tw) * s, (mid + 2.0) * s, 11.0 * s, text, 0);
        Painter::pill(pm, (ram_r - ram_w) * s, (mid + 14.0) * s, ram_w * s, 3.0 * s, 1.5 * s, track);
        Painter::pill(pm, (ram_r - ram_w) * s, (mid + 14.0) * s, (ram_w * pr.rss as f32 / top_rss as f32).max(3.0) * s, 3.0 * s, 1.5 * s, tertiary);
    }
}

/// the last minute as a line only
#[allow(clippy::too_many_arguments)]
fn spark_plain(pm: &mut PixmapMut, vals: &std::collections::VecDeque<f32>, x: f32, y: f32, w: f32, h: f32, col: Color, s: f32) {
    let mut v: Vec<f32> = vals.iter().copied().collect();
    if v.len() < 2 { return; }
    while v.len() < 60 { v.insert(0, v[0]); }
    let step = w / (v.len() - 1) as f32;
    let mut line = PathBuilder::new();
    for (i, val) in v.iter().enumerate() {
        let (a, b) = ((x + i as f32 * step) * s, (y + h - val.clamp(0.0, 1.0) * (h - 2.0) - 1.0) * s);
        if i == 0 { line.move_to(a, b); } else { line.line_to(a, b); }
    }
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(col);
    if let Some(pth) = line.finish() { pm.stroke_path(&pth, &paint, &Stroke { width: 1.5 * s, ..Default::default() }, Transform::identity(), None); }
}

// ── what Monitor reads while it shows (#61) ──

/// each core's use (0..1) and their clock (MHz, the average), the load, memory's parts (bytes:
/// total, available, free, swap total, swap free, committed), the network (its device and its
/// speed, down and up now, the last minute of both, all since start-up), the busiest processes,
/// how many there are, their threads, how many running and asleep
#[derive(Clone, Default)]
pub struct Mon {
    pub cores: Vec<f32>,
    pub mhz: f32,
    pub load: Option<[f32; 3]>,
    pub mem: [u64; 6],
    pub iface: String,
    pub link: Option<u32>,
    pub rate: Option<(f64, f64)>,
    pub total: (u64, u64),
    pub net: std::collections::VecDeque<(f32, f32)>,
    pub procs: Vec<Proc>,
    pub nprocs: usize,
    pub threads: usize,
    pub running: usize,
    pub sleeping: usize,
}

impl Mon {
    /// "enp5s0 · 1 Gb/s"
    fn iface_note(&self) -> String {
        match self.link { Some(l) if l >= 1000 => format!("{} · {} Gb/s", self.iface, (l as f32 / 1000.0 * 10.0).round() / 10.0), Some(l) => format!("{} · {l} Mb/s", self.iface), None => self.iface.clone() }
    }
}

/// a process: its name, its owner, its id, its threads, its share of all the CPU (%), memory (bytes)
#[derive(Clone, Default)]
pub struct Proc { pub name: String, pub user: String, pub pid: u32, pub threads: u32, pub cpu: f32, pub rss: u64 }

pub static MON: std::sync::Mutex<Option<Mon>> = std::sync::Mutex::new(None);

/// what the last look saw, to tell how much went by since
#[derive(Default)]
pub struct MonLast { cores: Vec<(u64, u64)>, procs: std::collections::HashMap<u32, u64>, net: Option<(std::time::Instant, u64, u64)>, at: Option<std::time::Instant>, hist: std::collections::VecDeque<(f32, f32)> }

/// read every 2 s on a thread of its own while `feed` stays on (Monitor showing); the page is drawn
/// again each second and takes the newest
pub fn mon_feed(feed: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::Ordering::Relaxed;
    std::thread::spawn(move || {
        let mut last = MonLast::default();
        let mut first = true;
        while feed.load(Relaxed) {
            let m = mon_read(&mut last, true);
            if let Ok(mut g) = MON.lock() { *g = Some(m); }
            // (the first look has nothing to compare with: another soon after)
            for _ in 0..if first { 5 } else { 20 } { if !feed.load(Relaxed) { return; } std::thread::sleep(std::time::Duration::from_millis(100)); }
            first = false;
        }
    });
}

/// (`procs_too`: the programs too, which is most of the work; the stats' drop-down goes without)
pub fn mon_read(last: &mut MonLast, procs_too: bool) -> Mon {
    let mut m = Mon::default();
    let now = std::time::Instant::now();
    let dt = last.at.map(|t| now.duration_since(t).as_secs_f64()).filter(|d| *d > 0.05);
    last.at = Some(now);
    // each core: its time not idle since the last look
    if let Ok(st) = std::fs::read_to_string("/proc/stat") {
        let mut cores = Vec::new();
        for l in st.lines().filter(|l| l.starts_with("cpu") && l.as_bytes().get(3).is_some_and(|b| b.is_ascii_digit())) {
            let n: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            if n.len() >= 5 { let total: u64 = n.iter().take(8).sum(); cores.push((total - (n[3] + n[4]).min(total), total)); }
        }
        if cores.len() == last.cores.len() {
            m.cores = cores.iter().zip(&last.cores).map(|(a, b)| { let t = a.1.saturating_sub(b.1); if t == 0 { 0.0 } else { a.0.saturating_sub(b.0) as f32 / t as f32 } }).collect();
        }
        last.cores = cores;
    }
    if let Ok(l) = std::fs::read_to_string("/proc/loadavg") {
        let v: Vec<f32> = l.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
        if v.len() == 3 { m.load = Some([v[0], v[1], v[2]]); }
    }
    if let Ok(mi) = std::fs::read_to_string("/proc/meminfo") {
        let get = |k: &str| mi.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1024;
        m.mem = [get("MemTotal:"), get("MemAvailable:"), get("MemFree:"), get("SwapTotal:"), get("SwapFree:"), get("Committed_AS:")];
    }
    // the network: the device the default route goes out of (else all but loopback)
    let iface = std::fs::read_to_string("/proc/net/route").ok().and_then(|r| r.lines().skip(1).find(|l| l.split_whitespace().nth(1) == Some("00000000")).and_then(|l| l.split_whitespace().next().map(String::from))).unwrap_or_default();
    if let Ok(dev) = std::fs::read_to_string("/proc/net/dev") {
        let (mut rx, mut tx) = (0u64, 0u64);
        for l in dev.lines().skip(2) {
            let Some((name, rest)) = l.split_once(':') else { continue };
            let name = name.trim();
            if name == "lo" || (!iface.is_empty() && name != iface) { continue; }
            let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if f.len() >= 9 { rx += f[0]; tx += f[8]; }
        }
        if let Some((t, r0, t0)) = last.net {
            let d = now.duration_since(t).as_secs_f64().max(0.05);
            let r = (rx.saturating_sub(r0) as f64 / d, tx.saturating_sub(t0) as f64 / d);
            m.rate = Some(r);
            last.hist.push_back((r.0 as f32, r.1 as f32));
            while last.hist.len() > 60 { last.hist.pop_front(); }
        }
        last.net = Some((now, rx, tx));
        m.total = (rx, tx);
    }
    // (its speed, where the device says one: a cable's)
    m.link = (!iface.is_empty()).then(|| std::fs::read_to_string(format!("/sys/class/net/{iface}/speed")).ok()).flatten().and_then(|t| t.trim().parse::<i64>().ok()).filter(|v| *v > 0).map(|v| v as u32);
    // (the cores' clock: their average now)
    let mhz: Vec<f32> = (0..last.cores.len()).filter_map(|i| std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq")).ok()?.trim().parse::<f32>().ok()).collect();
    if !mhz.is_empty() { m.mhz = mhz.iter().sum::<f32>() / mhz.len() as f32 / 1000.0; }
    m.iface = iface;
    m.net = last.hist.clone();
    // the processes: their CPU time since the last look, their memory (kernel threads counted, not listed)
    let (tick, page, ncpu) = unsafe { (libc::sysconf(libc::_SC_CLK_TCK).max(1) as f64, libc::sysconf(libc::_SC_PAGESIZE).max(1) as u64, last.cores.len().max(1) as f64) };
    let mut seen = std::collections::HashMap::new();
    let mut procs: Vec<Proc> = Vec::new();
    // (who owns each: the user names, from /etc/passwd)
    let names: std::collections::HashMap<u32, String> = std::fs::read_to_string("/etc/passwd").unwrap_or_default().lines()
        .filter_map(|l| { let f: Vec<&str> = l.split(':').collect(); Some((f.get(2)?.parse().ok()?, f[0].to_string())) }).collect();
    if let Some(dir) = procs_too.then(|| std::fs::read_dir("/proc").ok()).flatten() {
        for ent in dir.flatten() {
            let Some(pid) = ent.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Ok(st) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
            let (Some(a), Some(b)) = (st.find('('), st.rfind(')')) else { continue };
            let name = st[a + 1..b].to_string();
            let f: Vec<&str> = st[b + 1..].split_whitespace().collect();
            if f.len() < 22 { continue; }
            let num = |i: usize| f[i].parse::<u64>().unwrap_or(0);
            let (ticks, threads, rss) = (num(11) + num(12), num(17) as u32, num(21) * page);
            m.threads += threads as usize;
            match f[0] { "R" => m.running += 1, "S" | "D" | "I" => m.sleeping += 1, _ => {} }
            m.nprocs += 1;
            seen.insert(pid, ticks);
            if rss == 0 { continue; }
            let cpu = match (dt, last.procs.get(&pid)) { (Some(d), Some(t0)) => (ticks.saturating_sub(*t0) as f64 / tick / d / ncpu * 100.0) as f32, _ => 0.0 };
            use std::os::unix::fs::MetadataExt;
            let user = ent.metadata().ok().map(|md| md.uid()).map(|u| names.get(&u).cloned().unwrap_or_else(|| u.to_string())).unwrap_or_default();
            procs.push(Proc { name, user, pid, threads, cpu, rss });
        }
    }
    last.procs = seen;
    procs.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss.cmp(&a.rss)));
    procs.truncate(10);
    m.procs = procs;
    m
}

#[cfg(test)]
mod mon_tests {
    #[test]
    fn reads_this_computer() {
        let mut last = super::MonLast::default();
        let _ = super::mon_read(&mut last, true);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let m = super::mon_read(&mut last, true);
        if cfg!(target_os = "linux") {
            assert!(!m.cores.is_empty(), "each core read");
            assert!(m.mem[0] > 0 && m.mem[1] <= m.mem[0], "memory's parts read");
            assert!(m.load.is_some());
            assert!(!m.procs.is_empty() && m.nprocs > 0, "the programs read");
            assert!(m.cores.iter().all(|c| (0.0..=1.0).contains(c)));
        }
    }

    #[test]
    fn steam_files() {
        let t = "\"AppState\"\n{\n\t\"name\"\t\t\"Hades II\"\n\t\"x\"\t\t\"a \\\"b\\\" c\"\n}\n";
        assert_eq!(super::vdf_tokens(t), vec!["AppState", "{", "name", "Hades II", "x", "a \\\"b\\\" c", "}"]);
    }

    #[test]
    fn cpu_names_and_rates() {
        assert_eq!(super::short_cpu("AMD Ryzen 7 9800X3D 8-Core Processor"), "Ryzen 7 9800X3D");
        assert_eq!(super::short_cpu("Intel(R) Core(TM) i7-8700K CPU @ 3.70GHz"), "i7-8700K");
        assert_eq!(super::rate(512.0), "512 B/s");
        assert_eq!(super::rate(76_000.0), "74 KB/s");
        assert_eq!(super::rate(1_400_000.0), "1.3 MB/s");
    }
}

/// a wavy progress line (WavyBar, thick 5) `w` long, `to` filled
#[allow(clippy::too_many_arguments)]
pub fn wavy_line(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, to: f32, s: f32, col: Color, track: Color) { wavy_bar(pm, x, mid, w, to, s, 5.0, col, track) }

/// the same `thick` (the shell's WavyBar: a thicker line waves higher and longer)
#[allow(clippy::too_many_arguments)]
pub fn wavy_bar(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, to: f32, s: f32, thick: f32, col: Color, track: Color) {
    let (amp, wl) = (if crate::draw::look().wavy { (thick * 0.8).clamp(1.5, 4.0) } else { 0.0 }, (thick * 8.0).clamp(18.0, 36.0));
    let hi = to.clamp(0.0, 1.0) * w;
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let st = Stroke { width: thick * s, line_cap: LineCap::Round, ..Default::default() };
    if w - hi > 1.0 {
        let mut pb = PathBuilder::new();
        pb.move_to((x + hi) * s, mid * s); pb.line_to((x + w) * s, mid * s);
        if let Some(pth) = pb.finish() { paint.set_color(track); pm.stroke_path(&pth, &paint, &st, Transform::identity(), None); }
    }
    if hi >= 1.0 {
        let edge = 10.0f32.min(hi / 2.0);
        let k2 = std::f32::consts::TAU / wl;
        let mut pb = PathBuilder::new();
        let mut xx = 0.0f32;
        loop {
            let px = xx.min(hi);
            let k = 1.0f32.min(px / edge).min((hi - px) / edge);
            let y = mid + amp * k * (px * k2).sin();
            if xx == 0.0 { pb.move_to((x + px) * s, y * s); } else { pb.line_to((x + px) * s, y * s); }
            if px >= hi { break; }
            xx += 2.0;
        }
        if let Some(pth) = pb.finish() { paint.set_color(col); pm.stroke_path(&pth, &paint, &st, Transform::identity(), None); }
    }
}

/// what a thread read for the Overview's clipboard and the Monitor's disks, waiting to be shown
pub static FRESH: std::sync::Mutex<(Option<Vec<String>>, Option<Vec<(String, u64, u64)>>)> = std::sync::Mutex::new((None, None));


/// this computer: host, system, kernel, CPU, memory
pub fn info() -> Vec<(String, String)> {
    let os = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
    let pretty = os.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim_matches(|c| c == '"' || c == '\'').to_string()).unwrap_or_default();
    let host = std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default();
    #[cfg_attr(any(target_os = "openbsd", target_os = "freebsd"), allow(unused_variables))]
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_string()).unwrap_or_default();
    let cpu = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|s| s.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|v| v.trim().to_string())).unwrap_or_default();
    let mem = std::fs::read_to_string("/proc/meminfo").ok().and_then(|s| s.lines().find(|l| l.starts_with("MemTotal")).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())).map(|kb| format!("{:.0} GB", kb / 1048576.0)).unwrap_or_default();
    // (OpenBSD: no os-release, no /proc; uname and sysctl say it)
    #[cfg(any(target_os = "openbsd", target_os = "freebsd"))]
    let (host, pretty, kernel, cpu, mem) = {
        use crate::bsdsys::sysctl;
        let host = if host.is_empty() { sysctl("kern.hostname").unwrap_or_default() } else { host };
        let rel = sysctl("kern.osrelease").unwrap_or_default();
        let mem = sysctl("hw.physmem").and_then(|b| b.parse::<f64>().ok()).map(|b| format!("{:.0} GB", b / 1073741824.0)).unwrap_or(mem);
        (host, if pretty.is_empty() { format!("{} {rel}", sysctl("kern.ostype").unwrap_or_else(|| "BSD".into())) } else { pretty }, sysctl("kern.version").and_then(|v| v.lines().next().map(|l| l.trim().to_string())).unwrap_or(rel), sysctl("hw.model").unwrap_or(cpu), mem)
    };
    vec![("host".into(), host), ("os".into(), pretty), ("kernel".into(), kernel), ("cpu".into(), cpu), ("mem".into(), mem)]
}

/// the disks (df's real filesystems, 1 GB and up, each once), up to four: (where, size, used)
pub fn disks() -> Vec<(String, u64, u64)> {
    let out = std::process::Command::new("df").args(["-B1", "--output=target,size,used", "-x", "tmpfs", "-x", "devtmpfs", "-x", "efivarfs", "-x", "overlay"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    out.lines().skip(1).filter_map(|l| {
        let p: Vec<&str> = l.split_whitespace().collect();
        if p.len() != 3 { return None; }
        let (size, used) = (p[1].parse::<u64>().ok()?, p[2].parse::<u64>().ok()?);
        (size >= 1_000_000_000 && seen.insert((size, used))).then(|| (p[0].to_string(), size, used))
    }).take(4).collect()
}

/// one ping to 1.1.1.1 (ms), -1 when there's no answer
pub fn ping() -> f32 {
    // (its words in English: "time=" is "tiempo=" in Spanish, and the card said Offline on any
    // system in another language (#51))
    crate::reap::plain_words(&mut crate::net::program("ping")).args(["-c1", "-W2", "1.1.1.1"]).output().ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).split("time=").nth(1).and_then(|t| t.split_whitespace().next()?.parse::<f32>().ok())).unwrap_or(-1.0)
}

// ── the Gaming page ──

/// a switch (ui/Toggle.qml) at (x, y), 52 x 32
pub fn toggle(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, on: bool, s: f32) {
    let accent = p.colors.accent;
    if on {
        Painter::pill(pm, x * s, y * s, 52.0 * s, 32.0 * s, 16.0 * s, accent);
        let d = 24.0;
        Painter::pill(pm, (x + 52.0 - d - 4.0) * s, (y + 4.0) * s, d * s, d * s, d / 2.0 * s, p.colors.m("on_primary", (0, 0, 0), 1.0));
        glyph(p, pm, "check", x + 52.0 - 4.0 - d / 2.0, y + 16.0, 16.0, accent, s);
    } else {
        let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
        edged(pm, x, y, 52.0, 32.0, 16.0, s, control, alpha(p.colors.text, 0.45));
        // (a 2 px edge: the body drawn again 1 px further in)
        Painter::pill(pm, (x + 2.0) * s, (y + 2.0) * s, 48.0 * s, 28.0 * s, 14.0 * s, control);
        Painter::pill(pm, (x + 8.0) * s, (y + 8.0) * s, 16.0 * s, 16.0 * s, 8.0 * s, p.colors.m("on_surface_variant", (160, 160, 160), 1.0));
    }
}


/// a small switch as the concept draws them (#61), `w` × `h`: the accent's track with its knob at
/// the right when on; the quiet one, knob at the left, when off
#[allow(clippy::too_many_arguments)]
fn switch(p: &Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, k: f32, s: f32) {
    let accent = p.colors.accent;
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    Painter::pill(pm, x * s, y * s, w * s, h * s, h / 2.0 * s, crate::draw::lerp(control, accent, k));
    let d = h - 6.0;
    let kx = x + 3.0 + (w - 6.0 - d) * k;
    Painter::pill(pm, kx * s, (y + 3.0) * s, d * s, d * s, d / 2.0 * s, crate::draw::lerp(sub, on_accent, k));
}

/// a button drawn with an edge only, its words (and icon) in the middle; `hk` how far hovered
#[allow(clippy::too_many_arguments)]
fn obutton(p: &mut Painter, pm: &mut PixmapMut, (x, y, w, h): (f32, f32, f32, f32), ic: &str, t: &str, hk: f32, s: f32) {
    let text = p.colors.text;
    let hair_ = p.colors.hair;
    crate::draw::capped(crate::draw::theme_corner(h, 4.0) * s, || Painter::outlined_plain(pm, x * s, y * s, w * s, h * s, (h / 3.6).min(10.0) * s, alpha(text, 0.07 * hk), s.max(1.0), hair_));
    let px = if h < 26.0 { 10.0 } else { 12.0 };
    let tw = p.width_k(t, px * s, 0) / s;
    let gw = if ic.is_empty() { 0.0 } else { 14.0 + 6.0 };
    let cx = x + (w - gw - tw) / 2.0;
    if !ic.is_empty() { glyph_f(p, pm, ic, cx + 7.0, y + h / 2.0, 14.0, text, s, true); }
    p.text_k(pm, t, (cx + gw) * s, (y + h / 2.0) * s, px * s, text, 0);
}

/// a game Steam has installed and you played: its id, name, when last (Unix time), how long in
/// all (minutes), its cover
pub struct Game { pub id: String, pub name: String, pub last: i64, pub mins: u64, pub art: Option<tiny_skia::Pixmap> }

/// the recent games (newest four) and when they were read; read on a thread when Gaming shows
pub static GAMES: std::sync::Mutex<Option<(std::time::Instant, Vec<Game>)>> = std::sync::Mutex::new(None);
static GAMES_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Steam's games read again if a minute old (on a thread: the page draws what it has)
fn games_want() {
    use std::sync::atomic::Ordering::Relaxed;
    let fresh = GAMES.lock().ok().is_some_and(|g| g.as_ref().is_some_and(|(t, _)| t.elapsed().as_secs() < 60));
    if fresh || GAMES_BUSY.swap(true, Relaxed) { return; }
    std::thread::spawn(|| {
        let g = steam_games(4);
        if let Ok(mut l) = GAMES.lock() { *l = Some((std::time::Instant::now(), g)); }
        GAMES_BUSY.store(false, Relaxed);
    });
}

/// Steam's id of the `i`th recent game (its Play button)
pub fn game_id(i: usize) -> Option<String> { GAMES.lock().ok()?.as_ref()?.1.get(i).map(|g| g.id.clone()) }

/// the quoted words and braces of one of Steam's .vdf / .acf files, in order
fn vdf_tokens(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => { let start = i + 1; i += 1; while i < b.len() && b[i] != b'"' { if b[i] == b'\\' { i += 1; } i += 1; } out.push(&t[start..i.min(t.len())]); }
            b'{' => out.push("{"),
            b'}' => out.push("}"),
            _ => {}
        }
        i += 1;
    }
    out
}

/// the games Steam has installed that you played, newest first (`n` of them): names from the
/// libraries' app manifests, when and how long from each account's localconfig.vdf
pub fn steam_games(n: usize) -> Vec<Game> {
    let home = std::env::var("HOME").unwrap_or_default();
    let roots = [format!("{home}/.local/share/Steam"), format!("{home}/.steam/steam"), format!("{home}/.var/app/com.valvesoftware.Steam/.local/share/Steam")];
    let Some(root) = roots.iter().find(|r| std::path::Path::new(&format!("{r}/steamapps")).is_dir()) else { return Vec::new() };
    // (when and how long, each account's)
    let mut played: std::collections::HashMap<String, (i64, u64)> = std::collections::HashMap::new();
    for ent in std::fs::read_dir(format!("{root}/userdata")).into_iter().flatten().flatten() {
        let Ok(t) = std::fs::read_to_string(ent.path().join("config/localconfig.vdf")) else { continue };
        let toks = vdf_tokens(&t);
        let mut path: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < toks.len() {
            match toks[i] {
                "{" => {}
                "}" => { path.pop(); }
                k if toks.get(i + 1) == Some(&"{") => { path.push(k); i += 1; }
                k => {
                    let v = toks.get(i + 1).copied().unwrap_or("");
                    let n_ = path.len();
                    if n_ >= 3 && path[n_ - 2] == "apps" && path[n_ - 3].eq_ignore_ascii_case("steam") {
                        let e = played.entry(path[n_ - 1].to_string()).or_default();
                        if k == "LastPlayed" { e.0 = e.0.max(v.parse().unwrap_or(0)); }
                        if k == "Playtime" { e.1 = e.1.max(v.parse().unwrap_or(0)); }
                    }
                    i += 1;
                }
            }
            i += 1;
        }
    }
    // (the installed ones, by their manifests in each library)
    let libs: Vec<String> = std::fs::read_to_string(format!("{root}/steamapps/libraryfolders.vdf")).ok().map(|t| {
        let toks = vdf_tokens(&t);
        toks.windows(2).filter(|w| w[0] == "path").map(|w| w[1].replace("\\\\", "\\")).collect()
    }).unwrap_or_default();
    let mut games = Vec::new();
    for lib in std::iter::once(root.clone()).chain(libs) {
        for ent in std::fs::read_dir(format!("{lib}/steamapps")).into_iter().flatten().flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let Some(id) = name.strip_prefix("appmanifest_").and_then(|r| r.strip_suffix(".acf")) else { continue };
            let Some(&(last, mins)) = played.get(id) else { continue };
            if last <= 0 || games.iter().any(|g: &Game| g.id == id) { continue; }
            let Ok(t) = std::fs::read_to_string(ent.path()) else { continue };
            let toks = vdf_tokens(&t);
            let title = toks.windows(2).find(|w| w[0] == "name").map(|w| w[1].to_string()).unwrap_or_default();
            // (Proton, the runtimes and the redistributables are tools, not games)
            let l = title.to_lowercase();
            if title.is_empty() || l.starts_with("proton") || l.starts_with("steam linux runtime") || l.starts_with("steamworks") || l.contains("redistributable") { continue; }
            games.push(Game { id: id.to_string(), name: title, last, mins, art: None });
        }
    }
    games.sort_by_key(|g| std::cmp::Reverse(g.last));
    games.truncate(n);
    // (their covers, the library's tall picture, read only as big as the square shows it)
    for g in &mut games {
        let dir = std::path::PathBuf::from(format!("{root}/appcache/librarycache/{}", g.id));
        let mut pick = ["library_600x900.jpg", "header.jpg"].iter().map(|f| dir.join(f)).find(|p| p.is_file());
        if pick.is_none() {
            pick = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir())
                .flat_map(|d| ["library_600x900.jpg", "header.jpg"].map(|f| d.join(f))).find(|p| p.is_file());
        }
        g.art = pick.and_then(|p| crate::wall::decode_for(&p, 128, 128));
    }
    games
}

/// "today", "yesterday", "3 days ago", "2 weeks ago"
fn ago(t: i64) -> String {
    let now = unsafe { libc::time(std::ptr::null_mut()) } as i64;
    let days = ((now - t).max(0) / 86400) as u64;
    match days { 0 => crate::i18n::tr("today").to_string(), 1 => crate::i18n::tr("yesterday").to_string(), 2..=13 => crate::i18n::trf("{} days ago", &[&days]), 14..=59 => crate::i18n::trf("{} weeks ago", &[&(days / 7)]), _ => crate::i18n::trf("{} months ago", &[&(days / 30)]) }
}

const GAME_SETTINGS: [(&str, &str); 4] = [("Performance overlay", "Frame rate, CPU and GPU over everything"),
    ("Strip the shell down", "In game mode: no animations, blur, transparency, shadows or effects (Hyprland's too)"),
    ("Tuck the island away", "While game mode is on"),
    ("Keys on screen", "Your keys and how many a second")];

/// the Gaming tab: its row of pages, and the one picked. Play is the games and game mode; the others
/// are Settings → Gaming's own pages, drawn here: whatever is in Settings is here too
#[allow(clippy::too_many_arguments)]
fn game_tab(p: &mut Painter, pm: &mut PixmapMut, y0: f32, hf: f32, s: f32, v: &View, mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{mid as id, OUT_CUBIC, STANDARD};
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let (_, oc) = crate::draw::outline(text, accent);
    let (x, y, w, h) = (LX, y0 + 90.0, 1018.0, 40.0);
    crate::draw::capped(crate::draw::theme_corner(h, 4.0) * s, || edged(pm, x, y, w, h, 20.0, s, container, if crate::draw::look().outline > 0.0 { oc } else { p.colors.hair }));
    let seg = (w - 8.0) / GAME_PAGES.len() as f32;
    let now = v.game_page.min(GAME_PAGES.len() - 1);
    let gx = mo.to(id("gpage", 0), seg * now as f32, 280.0, STANDARD);
    crate::draw::capped(crate::draw::theme_corner(h - 8.0, 2.0) * s, || Painter::pill(pm, (x + 4.0 + gx) * s, (y + 4.0) * s, seg * s, (h - 8.0) * s, 16.0 * s, control));
    // (a dot on what's switched on)
    let lit = [v.gaming.active, v.gaming.overlay, v.gaming.keys, v.gaming.clips];
    for (i, (_, label, ic)) in GAME_PAGES.iter().enumerate() {
        let on = i == now;
        let k = if on { 5 } else { 0 };
        let left = x + 4.0 + seg * i as f32;
        let hk = mo.to(id("gpageh", i), (v.hover == Some(Hit::GamePage(i)) && !on) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { crate::draw::capped(crate::draw::theme_corner(h - 8.0, 2.0) * s, || Painter::pill(pm, left * s, (y + 4.0) * s, seg * s, (h - 8.0) * s, 16.0 * s, alpha(text, 0.06 * hk))); }
        // (long words in some languages: a little smaller before they're cut)
        let room = seg - 56.0;
        let px = fit_px_k(p, label, 12.5, room, s, k).max(10.0);
        let t = p.fit(label, px * s, k, room * s);
        let lw = p.width_k(&t, px * s, k) / s;
        let cx = left + (seg - (22.0 + lw)) / 2.0;
        let ink = if on { text } else { sub };
        glyph_f(p, pm, ic, cx + 8.0, y + h / 2.0, 16.0, ink, s, on);
        p.text_k(pm, &t, (cx + 22.0) * s, (y + h / 2.0) * s, px * s, ink, k);
        let dk = mo.to(id("gpaged", i), lit[i] as u8 as f32, 220.0, OUT_CUBIC);
        if dk > 0.01 { let d = 6.0 * dk; Painter::pill(pm, (cx + 22.0 + lw + 11.0 - d / 2.0) * s, (y + h / 2.0 - d / 2.0) * s, d * s, d * s, d / 2.0 * s, accent); }
        hits.push((left, y, seg, h, Hit::GamePage(i)));
    }
    if now > 0 && hublook::on(3) { return; }
    match v.guest.filter(|_| now > 0) {
        Some((st, at)) => {
            let mut st = st.borrow_mut();
            st.guest = Some((x, y + h + 10.0, w, hf - 14.0));
            st.motion.instant = mo.instant;
            let (cw, ch) = (pm.width(), pm.height());
            *at.borrow_mut() = crate::prefs::paint(p, pm.data_mut(), cw, ch, s, 1.0, &mut st);
            st.motion.instant = false;
            if st.motion.moving { mo.moving = true; }
        }
        None => gaming(p, pm, y0 + GAME_TABS, s, v, mo, hits),
    }
}

/// the Gaming tab's first page (#61), as the concept lays it out: game mode at the top with the power profile;
/// the games you played last, each with Play; how the computer is doing beside them; game mode's
/// settings under that
fn gaming(p: &mut Painter, pm: &mut PixmapMut, y0: f32, s: f32, v: &View, mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    use crate::draw::{mid as id, OUT_CUBIC, STANDARD};
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let g = v.gaming;
    games_want();
    // game mode
    let (x, y, w, h) = (LX, y0 + 90.0, 611.0, 151.0);
    panel(p, pm, x, y, w, h, s);
    let ins = inset(w, h).max(18.0);
    let (lx, rx) = (x + ins, x + w - ins);
    let ok = mo.to(id("gmode", 0), g.active as u8 as f32, 280.0, STANDARD);
    crate::draw::capped(crate::draw::theme_corner(40.0, 4.0) * s, || Painter::pill(pm, lx * s, (y + 15.0) * s, 40.0 * s, 40.0 * s, 12.0 * s, crate::draw::lerp(control, accent, ok)));
    glyph_f(p, pm, "sports_esports", lx + 20.0, y + 35.0, 22.0, crate::draw::lerp(text, on_accent, ok), s, g.active);
    let tx = lx + 54.0;
    let title = crate::i18n::tr("Game mode").to_string();
    let t_w = p.width_k(&title, 15.0 * s, 5) / s;
    p.text_k(pm, &title, tx * s, (y + 26.0) * s, 15.0 * s, text, 5);
    // (its state in a small pill: the accent's edge when on)
    let st_t = crate::i18n::tr(if g.active { "On" } else { "Off" }).to_string();
    let st_w = p.width_k(&st_t, 10.0 * s, 0) / s + 16.0;
    Painter::outlined_plain(pm, (tx + t_w + 8.0) * s, (y + 18.0) * s, st_w * s, 17.0 * s, 8.5 * s, Color::TRANSPARENT, s.max(1.0), if g.active { accent } else { p.colors.hair });
    centered(p, pm, &st_t, tx + t_w + 8.0 + st_w / 2.0, y + 26.5, 10.0, if g.active { accent } else { sub }, 0, s);
    let fast = crate::hub::profile_has(&v.data.profiles, "performance");
    let what = if g.active && !fast { "Do not disturb, the screen stays awake" } else if g.active { "Performance profile, do not disturb, the screen stays awake" } else { "Off: everything as you set it" };
    let t = p.fit(what, 11.0 * s, 0, (rx - 60.0 - tx) * s);
    p.text_k(pm, &t, tx * s, (y + 46.0) * s, 11.0 * s, sub, 0);
    switch(p, pm, rx - 46.0, y + 23.0, 46.0, 26.0, ok, s);
    hits.push((x, y, w, 70.0, Hit::GameMode));
    // (the power profile, as three segments; none to pick without power-profiles-daemon)
    let prof = v.data.profile.as_str();
    caps(p, pm, "Power", lx, y + 120.0, 60.0, s, sub);
    let pw_ = spaced_w(p, &crate::i18n::tr("Power").caps(), 9.5 * s, 0) / s;
    let names = ["Power saver", "Balanced", "Performance"];
    let segw: Vec<f32> = names.iter().map(|n| p.width_k(n, 11.0 * s, 0) / s + 28.0).collect();
    let (sx, sy, sh) = (lx + pw_ + 16.0, y + 103.0, 34.0);
    let total: f32 = segw.iter().sum::<f32>() + 8.0;
    crate::draw::capped(crate::draw::theme_corner(sh, 4.0) * s, || Painter::outlined_plain(pm, sx * s, sy * s, total * s, sh * s, 10.0 * s, Color::TRANSPARENT, s.max(1.0), p.colors.hair));
    let pick = crate::hub::PROFILES.iter().position(|q| *q == prof);
    let mut cx = sx + 4.0;
    for (i, n) in names.iter().enumerate() {
        let on = pick == Some(i);
        // (one this PC doesn't have: there, but faint and not to press)
        let can = pick.is_some() && crate::hub::profile_has(&v.data.profiles, crate::hub::PROFILES[i]);
        let hk = mo.to(id("gprof", i), (v.hover == Some(Hit::Profile(i)) && !on && can) as u8 as f32, 150.0, OUT_CUBIC);
        if on { crate::draw::capped(crate::draw::theme_corner(sh - 8.0, 2.0) * s, || Painter::pill(pm, cx * s, (sy + 4.0) * s, segw[i] * s, (sh - 8.0) * s, 7.0 * s, control)); }
        else if hk > 0.003 { Painter::pill(pm, cx * s, (sy + 4.0) * s, segw[i] * s, (sh - 8.0) * s, 7.0 * s, alpha(text, 0.06 * hk)); }
        centered(p, pm, n, cx + segw[i] / 2.0, sy + sh / 2.0, 11.0, if on { text } else if !can { faint } else { sub }, if on { 5 } else { 0 }, s);
        if can { hits.push((cx, sy, segw[i], sh, Hit::Profile(i))); }
        cx += segw[i];
    }
    if pick.is_none() || !fast {
        let t = p.fit(if pick.is_none() { "Needs power-profiles-daemon" } else { "This PC has no Performance mode" }, 10.0 * s, 0, (rx - sx - total - 12.0) * s);
        p.text_k(pm, &t, (sx + total + 12.0) * s, (sy + sh / 2.0) * s, 10.0 * s, faint, 0);
    }
    // the games you played last
    let games = GAMES.lock().ok().and_then(|g| g.as_ref().map(|(_, l)| l.iter().map(|g| (g.name.clone(), g.last, g.mins, g.art.clone())).collect::<Vec<_>>()));
    caps(p, pm, "Recent", LX, y0 + 263.0, 200.0, s, sub);
    if let Some(l) = &games {
        let t = if l.len() == 1 { crate::i18n::tr("1 game").to_string() } else { crate::i18n::trf("{} games", &[&l.len()]) };
        let tw = tnum_w(p, &t, 11.0 * s, 0) / s;
        tnum(p, pm, &t, (633.0 - tw) * s, (y0 + 263.0) * s, 11.0 * s, sub, 0);
    }
    let row = |i: usize| (LX, y0 + 280.0 + i as f32 * 87.0, 611.0, 76.0);
    let button = |p: &mut Painter, pm: &mut PixmapMut, r: (f32, f32, f32, f32), ic: &str, t: &str, hit: Hit, mo: &mut crate::draw::Motion, hits: &mut Vec<(f32, f32, f32, f32, Hit)>| {
        let hk = mo.to(id("gbtn", match hit { Hit::Game(i) => i, Hit::Steam => 10, Hit::Lact => 11, _ => 12 }), (v.hover == Some(hit)) as u8 as f32, 150.0, OUT_CUBIC);
        obutton(p, pm, r, ic, t, hk, s);
        hits.push((r.0, r.1, r.2, r.3, hit));
    };
    match &games {
        Some(l) if !l.is_empty() => for (i, (name, last, mins, art)) in l.iter().enumerate() {
            let (x, y, w, h) = row(i);
            panel(p, pm, x, y, w, h, s);
            crate::draw::capped(crate::draw::theme_corner(54.0, 4.0) * s, || Painter::pill(pm, (x + 12.0) * s, (y + 11.0) * s, 54.0 * s, 54.0 * s, 10.0 * s, control));
            match art {
                Some(a) => { let r = crate::draw::capped(crate::draw::theme_corner(54.0, 4.0) * s, || crate::draw::corner_now(10.0 * s, 54.0 * s, 54.0 * s)); crate::wfaces::cover(pm, a, (x + 12.0) * s, (y + 11.0) * s, 54.0 * s, 54.0 * s, r, 1.0); }
                None => { let l: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(); centered(p, pm, &l, x + 39.0, y + 38.0, 20.0, text, 5, s); }
            }
            let room = 543.0 - 12.0 - (x + 78.0);
            let t = p.fit(name, 13.0 * s, 0, room * s);
            p.text_k(pm, &t, (x + 78.0) * s, (y + 29.0) * s, 13.0 * s, text, 0);
            let line = format!("{} · {}", crate::i18n::trf("{} h", &[&format!("{:.1}", *mins as f32 / 60.0)]), ago(*last));
            let line = p.fit(&line, 11.0 * s, 0, room * s);
            tnum(p, pm, &line, (x + 78.0) * s, (y + 47.0) * s, 11.0 * s, sub, 0);
            button(p, pm, (543.0, y + 20.0, 78.0, 36.0), "play_arrow", "Play", Hit::Game(i), mo, hits);
        },
        // (none: said so in the first row's place, with Steam a click away)
        _ => {
            let (x, y, w, h) = row(0);
            panel(p, pm, x, y, w, h, s);
            crate::draw::capped(crate::draw::theme_corner(54.0, 4.0) * s, || Painter::pill(pm, (x + 12.0) * s, (y + 11.0) * s, 54.0 * s, 54.0 * s, 10.0 * s, control));
            glyph(p, pm, "stadia_controller", x + 39.0, y + 38.0, 24.0, sub, s);
            p.text_k(pm, if games.is_none() { "Looking for games…" } else { "No recent games" }, (x + 78.0) * s, (y + 29.0) * s, 13.0 * s, text, 5);
            let t = p.fit("Steam games you play show up here", 11.0 * s, 0, (543.0 - 12.0 - x - 78.0) * s);
            p.text_k(pm, &t, (x + 78.0) * s, (y + 47.0) * s, 11.0 * s, sub, 0);
            button(p, pm, (543.0, y + 20.0, 78.0, 36.0), "", "Steam", Hit::Steam, mo, hits);
        }
    }
    // how it's doing: three figures, the last minute, the program in front
    let (x, y, w, h) = (648.0, y0 + 90.0, 392.0, 239.0);
    panel(p, pm, x, y, w, h, s);
    let ins = inset(w, h);
    let (lx, rx) = (x + ins, x + w - ins);
    caps(p, pm, "Performance", lx, y + 21.0, 200.0, s, sub);
    // (the GPU's own settings: LACT, in the corner)
    let lw = p.width_k("LACT", 10.0 * s, 0) / s + 18.0;
    button(p, pm, (rx - lw, y + 11.0, lw, 20.0), "", "LACT", Hit::Lact, mo, hits);
    let none = crate::stats::Stats::default();
    let st = v.extra.stats.unwrap_or(&none);
    let tw_ = (rx - lx - 2.0 * 9.0) / 3.0;
    for (k, (num, unit, label)) in [(st.cpu.to_string(), "%", "CPU"), (if st.gpu_seen { st.gpu.to_string() } else { "—".into() }, "%", "GPU"),
                                    (if st.gpu_temp > 0.5 { format!("{}", st.gpu_temp.round()) } else { "—".into() }, "°C", "GPU temp")].iter().enumerate() {
        let fx = lx + k as f32 * (tw_ + 9.0);
        crate::draw::capped(crate::draw::theme_corner(75.0, 4.0) * s, || Painter::outlined_plain(pm, fx * s, (y + 39.0) * s, tw_ * s, 75.0 * s, 10.0 * s, Color::TRANSPARENT, s.max(1.0), p.colors.hair));
        tnum(p, pm, num, (fx + 10.0) * s, (y + 61.0) * s, 22.0 * s, text, 0);
        p.text_k(pm, unit, (fx + 10.0) * s, (y + 78.0) * s, 10.0 * s, sub, 0);
        caps(p, pm, label, fx + 10.0, y + 97.0, tw_ - 20.0, s, sub);
    }
    spark_line(pm, &st.hist[1], lx, y + 135.0, rx - lx, 65.0, accent, s);
    // (the program in front, and the button that ends it: a second click within 4 s)
    let front = if g.focused_app.is_empty() { crate::i18n::tr("No window in front").to_string() } else { g.focused_app.clone() };
    let kill = if g.armed { "Sure? Click again" } else { "End it" };
    let kw = p.width_k(kill, 11.0 * s, 0) / s + 20.0;
    let t = p.fit(&front, 11.0 * s, 0, (rx - lx - kw - 10.0) * s);
    p.text_k(pm, &t, lx * s, (y + 218.0) * s, 11.0 * s, sub, 0);
    if !g.focused_app.is_empty() {
        let hk = mo.to(id("gbtn", 13), (v.hover == Some(Hit::Kill)) as u8 as f32, 150.0, OUT_CUBIC);
        Painter::outlined_plain(pm, (rx - kw) * s, (y + 207.0) * s, kw * s, 22.0 * s, 11.0 * s, alpha(danger, 0.12 * hk), s.max(1.0), if g.armed { danger } else { p.colors.hair });
        centered(p, pm, kill, rx - kw / 2.0, y + 218.0, 11.0, if g.armed { danger } else { text }, 0, s);
        hits.push((rx - kw, y + 207.0, kw, 22.0, Hit::Kill));
    }
    // game mode's settings, a row each with its switch
    let (x, y, w, h) = (648.0, y0 + 345.0, 392.0, 272.0);
    panel(p, pm, x, y, w, h, s);
    let ins = inset(w, h);
    let (lx, rx) = (x + ins, x + w - ins);
    caps(p, pm, "While playing", lx, y + 19.0, 200.0, s, sub);
    for (i, (title, d)) in GAME_SETTINGS.iter().enumerate() {
        let ty = y + 63.0 + i as f32 * 56.0;
        if i > 0 { hair(p, pm, lx, ty - 27.0, rx - lx, s); }
        let hk = mo.to(id("gset", i), (v.hover == Some(Hit::GameSetting(i))) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, (lx - 8.0) * s, (ty - 22.0) * s, (rx - lx + 16.0) * s, 50.0 * s, 10.0 * s, alpha(text, 0.05 * hk)); }
        // (the two overlays: a button to what's on them)
        let edit = matches!(i, 0 | 3);
        let room = rx - lx - if edit { 98.0 } else { 60.0 };
        let t = p.fit(title, 13.0 * s, 0, room * s);
        p.text_k(pm, &t, lx * s, ty * s, 13.0 * s, text, 0);
        // ("(Hyprland's too)" only on Hyprland: cut off the translated words' last bracket elsewhere)
        let dt = crate::i18n::tr(d);
        let dt = if d.ends_with("(Hyprland's too)") && !crate::hypr::here() { dt.rfind(" (").filter(|_| dt.ends_with(')')).map_or(dt, |i| &dt[..i]) } else { dt };
        // (on: when it's there)
        let dt = match i { 0 if g.overlay => crate::i18n::tr(if g.overlay_game { "While game mode is on" } else { "Always" }), 3 if g.keys => crate::i18n::tr(if g.keys_game { "While game mode is on" } else { "Always" }), _ => dt };
        let dt = p.fit(dt, 10.5 * s, 0, room * s);
        p.text_k(pm, &dt, lx * s, (ty + 18.0) * s, 10.5 * s, sub, 0);
        let on = [g.overlay, g.lean, g.hide_island, g.keys][i];
        let k = mo.to(id("gsetk", i), on as u8 as f32, 220.0, STANDARD);
        switch(p, pm, rx - 44.0, ty - 3.0, 44.0, 24.0, k, s);
        if edit {
            let hit = Hit::HudEdit(i);
            let hk = mo.to(id("gedit", i), (v.hover == Some(hit)) as u8 as f32, 150.0, OUT_CUBIC);
            let bx = rx - 44.0 - 40.0;
            if hk > 0.003 { Painter::pill(pm, bx * s, (ty - 11.0) * s, 32.0 * s, 32.0 * s, 10.0 * s, alpha(text, 0.1 * hk)); }
            glyph_f(p, pm, "tune", bx + 16.0, ty + 5.0, 18.0, crate::draw::lerp(sub, text, hk), s, false);
            hits.push((bx, ty - 13.0, 36.0, 36.0, hit));
        }
        // (after the button: the first one under the pointer is the one clicked)
        hits.push((lx - 8.0, ty - 22.0, rx - lx + 16.0, 50.0, Hit::GameSetting(i)));
    }
    let _ = high;
}

/// the last minute as a filled line (Spark), unclipped
#[allow(clippy::too_many_arguments)]
fn spark_line(pm: &mut PixmapMut, vals: &std::collections::VecDeque<f32>, x: f32, y: f32, w: f32, h: f32, col: Color, s: f32) {
    let mut v: Vec<f32> = vals.iter().copied().collect();
    if v.len() > 1 && v[0] == 0.0 { v.remove(0); }
    if v.len() < 2 { return; }
    while v.len() < 60 { v.insert(0, v[0]); }
    let step = w / (v.len() - 1) as f32;
    let at = |i: usize| ((x + i as f32 * step) * s, (y + h - v[i].clamp(0.0, 1.0) * (h - 2.0) - 1.0) * s);
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let mut area = PathBuilder::new();
    area.move_to(x * s, (y + h) * s);
    for i in 0..v.len() { let (a, b) = at(i); area.line_to(a, b); }
    area.line_to((x + w) * s, (y + h) * s);
    area.close();
    if let Some(pth) = area.finish() { paint.set_color(alpha(col, 0.22)); pm.fill_path(&pth, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None); }
    let mut line = PathBuilder::new();
    for i in 0..v.len() { let (a, b) = at(i); if i == 0 { line.move_to(a, b); } else { line.line_to(a, b); } }
    if let Some(pth) = line.finish() { paint.set_color(col); pm.stroke_path(&pth, &paint, &Stroke { width: 2.0 * s, ..Default::default() }, Transform::identity(), None); }
}

// ── the Calendar page ──

/// the grid's card on its page (`pw` wide between the panel's sides)
fn month_card(top: f32, pw: f32) -> (f32, f32, f32, f32) { (PAD + 300.0 + 12.0, top, pw - 312.0, 330.0) }
fn calendar(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, pw: f32, v: &View, opening: bool, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let x0 = PAD;
    // the time and how far the day and the year are
    crate::draw::capped(crate::draw::card_corner(20.0, 300.0, 330.0) * s, || Painter::pill(pm, x0 * s, top * s, 300.0 * s, 330.0 * s, 20.0 * s, container));
    // (each card's content in from its corners as far as they need: Roundness)
    let lp = crate::draw::pad_in(20.0, 300.0, 330.0, 20.0);
    let (cx, cy) = (x0 + lp, top + lp);
    let (day, date) = crate::calpage::today_words();
    p.text_k(pm, day, cx * s, (cy + 8.5) * s, 13.0 * s, sub, 0);
    crate::calpage::clock(p, pm, cx, cy + 19.0 + 42.0, s, v);
    p.text_k(pm, &date, cx * s, (cy + 19.0 + 86.0 + 10.5) * s, 16.0 * s, text, 0);
    crate::calpage::bars(p, pm, cx, top + 330.0 - lp - 67.0, 300.0 - 2.0 * lp, s, 1.0);
    // the month
    let month = month_card(top, pw);
    crate::calpage::grid(p, pm, month, s, v, opening, hits);
    weather(p, pm, top, s, pw, v);
    crate::calpage::grid_tip(p, pm, (x0, top, pw, 490.0), month, s, v);
}

/// the grid page's weather, along its bottom
fn weather(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, pw: f32, v: &View) {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let x0 = PAD;
    // the weather: now, the next hours, the next days
    let wy = top + 330.0 + 10.0;
    crate::draw::capped(crate::draw::card_corner(20.0, pw, 150.0) * s, || Painter::pill(pm, x0 * s, wy * s, pw * s, 150.0 * s, 20.0 * s, container));
    let Some(w) = v.extra.weather else {
        let t = if crate::net::off() { crate::net::OFF } else { "Getting the weather…" };
        let tw = p.width_k(t, 13.0 * s, 0) / s;
        p.text_k(pm, t, (x0 + (pw - tw) / 2.0) * s, (wy + 75.0) * s, 13.0 * s, sub, 0);
        return;
    };
    let wp = crate::draw::pad_in(20.0, pw, 150.0, 16.0);
    let (wx, wyy) = (x0 + wp, wy + wp);
    let inner_h = 150.0 - 2.0 * wp;
    let col_h = 50.0 + 2.0 + 17.0 + 2.0 + 14.5;
    let ct = wyy + (inner_h - col_h) / 2.0;
    glyph_f(p, pm, crate::desk::weather_icon(w.code, w.day), wx + 22.0, ct + 25.0, 44.0, accent, s, true);
    p.text_k(pm, &format!("{}{}", w.temp.round(), crate::desk::unit()), (wx + 44.0 + 8.0) * s, (ct + 25.0) * s, 38.0 * s, text, 0);
    p.text_k(pm, crate::desk::describe(w.code), wx * s, (ct + 52.0 + 8.5) * s, 13.0 * s, text, 5);
    p.text_k(pm, &w.city, wx * s, (ct + 52.0 + 19.0 + 7.25) * s, 11.0 * s, sub, 0);
    let hx = wx + 170.0 + 16.0;
    let hw = pw - 2.0 * wp - 170.0 - 150.0 - 32.0;
    let fits = (((hw + 6.0) / 60.0).floor() as usize).clamp(1, 8);
    for (k, (i, h)) in w.hours.iter().enumerate().filter(|(i, _)| i % 3 == 0).take(fits).enumerate() {
        let x = hx + k as f32 * 60.0;
        let y = wyy + (inner_h - 112.0) / 2.0;
        Painter::pill(pm, x * s, y * s, 54.0 * s, 112.0 * s, 14.0 * s, high);
        let rain = w.rain.get(i).copied().unwrap_or(0);
        let col_h = 13.0 + 4.0 + 22.0 + 4.0 + 17.0 + if rain > 0 { 4.0 + 13.0 } else { 0.0 };
        let mut yy = y + (112.0 - col_h) / 2.0;
        let mid_x = x + 27.0;
        // (12-hour when the clock is (#72))
        let at = crate::clockfmt::kept_hour(&h.0);
        let tw = p.width_k(&at, 10.0 * s, 0) / s;
        p.text_k(pm, &at, (mid_x - tw / 2.0) * s, (yy + 6.5) * s, 10.0 * s, sub, 0);
        yy += 13.0 + 4.0;
        glyph(p, pm, crate::desk::weather_icon(h.2, by_day(&h.0)), mid_x, yy + 11.0, 22.0, text, s);
        yy += 22.0 + 4.0;
        let t = format!("{}°", h.1.round());
        let tw = p.width_k(&t, 13.0 * s, 5) / s;
        p.text_k(pm, &t, (mid_x - tw / 2.0) * s, (yy + 8.5) * s, 13.0 * s, text, 5);
        yy += 17.0 + 4.0;
        if rain > 0 {
            let t = format!("{rain}%");
            let tw = p.width_k(&t, 10.0 * s, 0) / s;
            p.text_k(pm, &t, (mid_x - tw / 2.0) * s, (yy + 6.5) * s, 10.0 * s, sub, 0);
        }
    }
    let dx = x0 + pw - wp - 150.0;
    let days_h = 4.0 * 18.0 + 3.0 * 4.0;
    let mut dy = wyy + (inner_h - days_h) / 2.0;
    const SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    for (date, hi, lo, code) in w.days.iter().skip(1).take(4) {
        // (the weekday of an ISO date: Zeller again)
        let parts: Vec<i32> = date.split('-').filter_map(|x| x.parse().ok()).collect();
        let wd = if parts.len() == 3 {
            let (y, m, d) = (parts[0], parts[1], parts[2]);
            let (yy, mm) = if m < 3 { (y - 1, m + 12) } else { (y, m) };
            ((d + 13 * (mm + 1) / 5 + yy + yy / 4 - yy / 100 + yy / 400) % 7 + 6) % 7
        } else { 0 };
        p.text_k(pm, SHORT[wd as usize], dx * s, (dy + 9.0) * s, 11.0 * s, sub, 0);
        glyph(p, pm, crate::desk::weather_icon(*code, true), dx + 44.0 + 9.0, dy + 9.0, 18.0, text, s);
        p.text_k(pm, &format!("{}° / {}°", hi.round(), lo.round()), (dx + 44.0 + 18.0 + 8.0) * s, (dy + 9.0) * s, 11.0 * s, text, 0);
        dy += 18.0 + 4.0;
    }
}

/// a divider as a gentle wave (wavy lines on): `len` pixels from `x`,`y`, down when `vertical`,
/// fading flat at its ends
pub fn wavy_divider(pm: &mut PixmapMut, x: f32, y: f32, len: f32, vertical: bool, s: f32, col: Color) {
    if len < 4.0 { return; }
    let (amp, wl) = (2.0 * s, 16.0 * s);
    let edge = (8.0 * s).min(len / 2.0);
    let mut pb = PathBuilder::new();
    let mut d = 0.0f32;
    loop {
        let at = d.min(len);
        let k = (at / edge).min((len - at) / edge).clamp(0.0, 1.0);
        let off = (at / wl * std::f32::consts::TAU).sin() * amp * k;
        let (px, py) = if vertical { (x + 0.5 + off, y + at) } else { (x + at, y + 0.5 + off) };
        if d == 0.0 { pb.move_to(px, py); } else { pb.line_to(px, py); }
        if d >= len { break; }
        d += 1.5 * s;
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &Stroke { width: 1.5 * s, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
    }
}

/// a thin wave `w` long from `x` (a time running out: the screenshot preview's line)
pub fn wavy_thin(pm: &mut PixmapMut, x: f32, mid: f32, w: f32, s: f32, col: Color) {
    if w < 2.0 { return; }
    let (amp, wl) = (2.0f32, 18.0f32);
    let mut pb = PathBuilder::new();
    let mut xx = 0.0f32;
    loop {
        let px = xx.min(w);
        let edge = 6.0f32.min(w / 2.0);
        let k = 1.0f32.min(px / edge).min((w - px) / edge).max(0.0);
        let py = mid + (px / wl * std::f32::consts::TAU).sin() * amp * k;
        if xx == 0.0 { pb.move_to((x + px) * s, py * s); } else { pb.line_to((x + px) * s, py * s); }
        if xx >= w { break; }
        xx += 1.5;
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(col);
        paint.anti_alias = true;
        pm.stroke_path(&path, &paint, &Stroke { width: 3.0 * s, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
    }
}

/// an app's id with no app entry to name it: a reverse-domain one's last part, capitalised
/// ("dev.negrel.wooz" → "Wooz"); any other as it is
fn pretty_id(id: &str) -> String {
    let parts: Vec<&str> = id.split('.').collect();
    if parts.len() < 3 || parts.iter().any(|p| p.is_empty()) { return id.to_string(); }
    let last = parts[parts.len() - 1];
    let mut c = last.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

#[cfg(test)]
mod pretty_tests {
    #[test]
    fn ids() {
        assert_eq!(super::pretty_id("dev.negrel.wooz"), "Wooz");
        assert_eq!(super::pretty_id("org.gnome.Nautilus"), "Nautilus");
        assert_eq!(super::pretty_id("firefox"), "firefox");
        assert_eq!(super::pretty_id("steam_app_123"), "steam_app_123");
    }
}

#[cfg(test)]
mod disc_tests {
    use super::*;

    /// the record runs down when the song's paused: never at once, never faster again, and to a
    /// standstill (nothing left drawing); and up to its speed again
    #[test]
    fn the_record_runs_down_and_up() {
        let (mut v, mut t, dt) = (1.0f32, 0.0f32, 1.0 / 30.0);
        while v > 0.0 { let n = disc_speed(v, false, dt); assert!(n < v && v - n < 0.12, "{v} → {n}"); v = n; t += dt; assert!(t < 4.0); }
        assert!(t > 1.0, "stopped in {t} s");
        t = 0.0;
        while v < 1.0 { let n = disc_speed(v, true, dt); assert!(n > v); v = n; t += dt; assert!(t < 3.0); }
    }

    /// where the sleeve and the record go: the middle with nothing playing, the side while a song
    /// plays, still there when it's paused, the middle again once it's gone
    #[test]
    fn the_sleeve_goes_to_the_side_and_back() {
        if !crate::draw::animations_on() || crate::draw::motion().reduced { return; }
        let mut mo = crate::draw::Motion::default();
        let wait = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
        let long = (crate::draw::ms(750.0) * 1000.0) as u64 + 60;
        let song = |playing| Some(("A song".to_string(), playing));
        let mut go = |mo: &mut crate::draw::Motion, p: f32, s: Option<(String, bool)>| disc_motion(mo, false, p, s.as_ref());
        // (the menu coming in with a song on: in the middle till it's there, then it goes)
        assert_eq!(go(&mut mo, 0.2, song(true)).0, 0.0);
        assert_eq!(go(&mut mo, 0.6, song(true)).1, 0.0);
        go(&mut mo, 1.0, song(true)); wait(long / 3);
        let (a, k, _) = go(&mut mo, 1.0, song(true));
        assert!(a > 0.0 && a < 1.0 && k > 0.0 && k < 1.0, "{a} {k}");
        wait(long);
        assert_eq!(go(&mut mo, 1.0, song(true)).0, 1.0);
        assert!(disc_turning());
        // (paused: there, and turning on for a moment)
        let (a, k, t0) = go(&mut mo, 1.0, song(false));
        assert!(a == 1.0 && k == 1.0 && disc_turning());
        wait(40);
        let t1 = go(&mut mo, 1.0, song(false)).2;
        assert!(t1 > t0, "{t0} {t1}");
        for _ in 0..80 { wait(33); go(&mut mo, 1.0, song(false)); }
        assert!(!disc_turning());
        let still = go(&mut mo, 1.0, song(false)).2;
        wait(40);
        assert_eq!(go(&mut mo, 1.0, song(false)).2, still);
        // (nothing playing any more: back to the middle)
        go(&mut mo, 1.0, None); wait(long);
        assert_eq!(go(&mut mo, 1.0, None).0, 0.0);
        // (opened again with a song on, its picture made whole first: from the middle again)
        go(&mut mo, 1.0, song(true)); wait(long); go(&mut mo, 1.0, song(true));
        mo.instant = true;
        assert_eq!(go(&mut mo, 1.0, song(true)).0, 1.0);
        disc_rest();
        assert_eq!(go(&mut mo, 1.0, song(true)).0, 0.0);
        mo.instant = false;
        assert!(go(&mut mo, 1.0, song(true)).0 < 0.1); wait(long);
        assert_eq!(go(&mut mo, 1.0, song(true)).0, 1.0);
        // (opened with it paused: in the middle; then played: off it goes)
        disc_rest(); go(&mut mo, 1.0, song(false)); wait(long);
        assert_eq!(go(&mut mo, 1.0, song(false)).0, 0.0);
        go(&mut mo, 1.0, song(true)); wait(long);
        assert_eq!(go(&mut mo, 1.0, song(true)).0, 1.0);
    }
}

#[cfg(test)]
mod week_test {
    #[test]
    fn iso_weeks() {
        // (2026-01-03 Saturday, -04 Sunday: both week 1; -05 Monday week 2 (#332))
        assert_eq!(super::iso_week(2026, 2, 6), 1);
        assert_eq!(super::iso_week(2026, 3, 0), 1);
        assert_eq!(super::iso_week(2026, 4, 1), 2);
        // (2027-01-01 Friday: week 53 of 2026; 2024-12-30 Monday: week 1 of 2025)
        assert_eq!(super::iso_week(2027, 0, 5), 53);
        assert_eq!(super::iso_week(2024, 364, 1), 1);
        // (2026-12-16 Wednesday: week 51)
        assert_eq!(super::iso_week(2026, 349, 3), 51);
    }
}

#[cfg(test)]
mod look_tests {
    /// (a look at the pages: Controls, Overview, Monitor and Gaming drawn to $CC_PNG/cc-N.png with
    /// made-up figures, over a dark backdrop (#61))
    #[test]
    #[ignore]
    fn draw_the_pages() {
        let Ok(dir) = std::env::var("CC_PNG") else { return };
        let s = 1.0;
        let mut p = crate::draw::Painter::new();
        let mut st = crate::stats::Stats::default();
        for _ in 0..3 { st.sample(); std::thread::sleep(std::time::Duration::from_millis(120)); }
        st.cpu = 23; st.mem = 41; st.gpu = 18; st.gpu_seen = true; st.temp = 52.0; st.gpu_temp = 61.0; st.gpu_clock = 2400.0; st.gpu_watts = 74.0;
        st.vram_total = 16 << 30; st.vram_used = 3 << 30; st.mem_total = 32 << 30; st.mem_used = 13 << 30;
        for (k, h) in st.hist.iter_mut().enumerate() { h.clear(); for i in 0..60 { h.push_back((0.3 + 0.2 * ((i as f32 / (6.0 + k as f32)).sin())).clamp(0.0, 1.0)); } }
        let mut w = crate::desk::Weather { temp: 24.0, code: 1, day: true, feels: 26.0, city: "Springfield".into(), ..Default::default() };
        w.hours = (0..24).map(|i| (format!("{:02}:00", (10 + i) % 24), 20.0 + (i % 5) as f32, [0, 1, 2, 3, 61][i % 5])).collect();
        w.days = (0..5).map(|i| (format!("2026-12-{:02}", 18 + i), 27.0 - i as f32, 18.0 - i as f32, [0, 2, 61, 3, 1][i])).collect();
        let mut last = super::MonLast::default();
        let _ = super::mon_read(&mut last, true);
        std::thread::sleep(std::time::Duration::from_millis(400));
        *super::MON.lock().unwrap() = Some(super::mon_read(&mut last, true));
        let info = super::info();
        // (the recent games as Steam's files in the scratch home say; the song 1:23 in)
        *super::GAMES.lock().unwrap() = Some((std::time::Instant::now(), super::steam_games(4)));
        super::set_song(83.0, 215.0);
        // (a made-up cover: four colours in quarters, so the record's turn shows)
        let mut art = tiny_skia::Pixmap::new(200, 200).unwrap();
        for (i, c) in [(230u8, 90u8, 70u8), (60, 140, 220), (240, 200, 60), (40, 170, 110)].iter().enumerate() {
            let r = tiny_skia::Rect::from_xywh((i % 2) as f32 * 100.0, (i / 2) as f32 * 100.0, 100.0, 100.0).unwrap();
            art.fill_rect(r, &tiny_skia::Paint { shader: tiny_skia::Shader::SolidColor(tiny_skia::Color::from_rgba8(c.0, c.1, c.2, 255)), ..Default::default() }, tiny_skia::Transform::identity(), None);
        }
        crate::island::set_art(Some(&art));
        let clips = vec!["1\tgit commit -m \"the control center, minimal\"".to_string(), "2\thttps://example.org/a/very/long/address/that/runs/on".into(), "3\t[[ binary data 12 KiB png ]]".into()];
        let disks = vec![("/".to_string(), 500u64 << 30, 212u64 << 30), ("/home".into(), 1000u64 << 30, 640u64 << 30), ("/mnt/games".into(), 256u64 << 30, 240u64 << 30)];
        let pings = vec![14.0, 15.0, 13.0, 22.0, 14.0, -1.0, 16.0, 15.0, 14.0];
        let data = crate::hub::Data { volume: 0.62, mic: 0.35, wifi: Some(true), bluetooth: Some(false), profile: "balanced".into(), layout: "English (US)".into(),
            // (CC_MODES="balanced power-saver": a PC without Performance)
            profiles: std::env::var("CC_MODES").map(|m| m.split(' ').map(String::from).collect()).unwrap_or_default(),
            media: Some((true, "Black Is the New Black".into(), "Some Artist".into())), ..Default::default() };
        let gaming = super::Gaming { active: true, overlay: true, lean: true, ..Default::default() };
        let (cv_o, cv_b) = (serde_json::json!({}), std::cell::RefCell::new(crate::faces::Buttons::new()));
        for tab in [0usize, 1, 2, 3, 9, 10] {
            let motion = std::cell::RefCell::new(crate::draw::Motion::default());
            motion.borrow_mut().instant = true;
            let extra = super::Extra { weather: Some(&w), clips: &clips, info: &info, stats: Some(&st), disks: &disks, pings: &pings };
            let v = super::View { motion: &motion, pressed: None, data: &data, dnd: false, hover: None, drag: None, brightness: 0.25, avatar: None, user: "user", date: "Friday 18 December",
                uptime: "5 h 18 min", layout: "", tab, extra, gaming: &gaming, game_page: 0, guest: None, awake: true, night: false, recording: if tab == 0 { Some(64) } else { None }, hold: None, hint: None, cal: &std::cell::RefCell::new(crate::calpage::Cal::off()),
                media: None, tool: (tab >= 9).then_some((&cv_o, None, &cv_b)), tools: None, well: None, net: None };
            let (w_, h_) = (((super::width(tab) as f32) * s) as u32, ((super::height(tab) as f32) * s) as u32);
            let mut buf = vec![0u8; (w_ * h_ * 4) as usize];
            super::paint(&mut p, &mut buf, w_, h_, s, 1.0, &v);
            // (Convert, Download: their buttons, all of them inside the menu)
            if tab >= 9 {
                let b = cv_b.borrow();
                assert!(b.len() > 5 && b.iter().all(|b| b.0 >= 0.0 && b.1 >= 0.0 && b.0 + b.2 <= w_ as f32 / s && b.1 + b.3 <= h_ as f32 / s), "{b:?}");
            }
            // (Controls: the record sliding out, a moment in and at its place)
            if tab == 0 {
                motion.borrow_mut().instant = false;
                for (name, wait) in [("cc-0-start", 0u64), ("cc-0-mid", 220), ("cc-0-end", 700)] {
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                    super::paint(&mut p, &mut buf, w_, h_, s, 1.0, &v);
                    tiny_skia::PixmapRef::from_bytes(&buf, w_, h_).unwrap().to_owned().save_png(format!("{dir}/{name}.png")).unwrap();
                }
            }
            let top = tiny_skia::PixmapRef::from_bytes(&buf, w_, h_).unwrap().to_owned();
            let mut out = tiny_skia::Pixmap::new(w_ + 40, h_ + 40).unwrap();
            out.fill(tiny_skia::Color::from_rgba8(30, 34, 44, 255));
            crate::draw::blit_over(&mut out.as_mut(), &top, 20, 20, None);
            out.save_png(format!("{dir}/cc-{tab}.png")).unwrap();
        }
    }
}
