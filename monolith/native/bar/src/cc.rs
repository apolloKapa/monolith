//! The control center (hub/QuickPage.qml + hub/cc/Controls.qml, with your look): the header,
//! you and the time you've been up, the tabs, nine tiles (Wi-Fi, Bluetooth, Do not disturb,
//! Night light, Stay awake, Airplane mode, Power mode, Keyboard, Record), the levels (volume,
//! microphone, brightness: wavy), the media card and the power row. Sizes as the shell's.

use tiny_skia::{Color, LineCap, Paint, PathBuilder, PixmapMut, Stroke, Transform};

use crate::draw::Painter;
use crate::glyphs::icon;

pub const PAGE_W: f32 = 1040.0;
pub const PAD: f32 = 11.0;
pub const W: u32 = (PAGE_W + 2.0 * PAD) as u32 + 1;
const NAV_Y: f32 = 66.0;
const BODY_Y: f32 = NAV_Y + 52.0 + 10.0;
const TILE_H: f32 = 104.0;
const LEVELS_H: f32 = 3.0 * 36.0 + 2.0 * 8.0 + 28.0;
pub const H: u32 = (BODY_Y + 3.0 * TILE_H + 2.0 * 8.0 + 10.0 + LEVELS_H + 10.0) as u32;

/// its height on a tab (the shell's page grows and shrinks with what's on it)
pub fn height(tab: usize) -> u32 {
    match tab { 8 => (NAV_Y + crate::toolspage::H + 10.0) as u32, 7 => (NAV_Y + crate::wellpage::H + 10.0) as u32, 3 => 560, 4 => (NAV_Y + 490.0 + 10.0) as u32, 1 => (BODY_Y + 2.0 * 230.0 + 10.0 + 10.0) as u32, 2 => (BODY_Y + 200.0 + 10.0 + 210.0 + 10.0) as u32, _ => H }
}

/// what the Overview and Monitor tabs show
#[derive(Default)]
pub struct Extra<'a> {
    pub weather: Option<&'a crate::desk::Weather>,
    pub clips: &'a [String],
    pub info: &'a [(String, String)],
    pub stats: Option<&'a crate::stats::Stats>,
    pub disks: &'a [(String, u64, u64)],
    pub pings: &'a [f32],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit { Tile(usize), Level(usize), LevelIcon(usize), Tab(usize), Prev, Play, Next, Expand, Power(usize), Avatar, Clip(usize), Calendar,
    Back, GameMode, GameSetting(usize), Kill, Lact, Steam, MonthPrev, MonthNext }

/// the Gaming page's width (its own page in the shell, 960 wide)
pub const GAME_W: u32 = (960.0 + 2.0 * PAD) as u32 + 1;

/// a page's width (the shell's hub pages each have theirs): 3 Gaming, 4 Calendar
pub fn width(tab: usize) -> u32 { match tab { 8 => (crate::toolspage::W + 2.0 * PAD) as u32 + 1, 7 => (crate::wellpage::W + 2.0 * PAD) as u32 + 1, 3 => GAME_W, 4 => (780.0 + 2.0 * PAD) as u32 + 1, 5 => crate::netpage::W, 6 => crate::mediapage::W, _ => W } }

/// the Media page's height (with a song, or not)
pub fn media_height(playing: bool) -> u32 { (NAV_Y + crate::mediapage::page_h(playing) + 10.0).ceil() as u32 }

/// the Network page's height for its content (the shell caps the page at 600)
pub fn net_height(content: f32) -> u32 { (NAV_Y + content.min(600.0) + 10.0).ceil() as u32 }

/// game mode and its settings, as the Gaming page shows them
#[derive(Clone, Default)]
pub struct Gaming { pub active: bool, pub overlay: bool, pub lean: bool, pub hide_island: bool, pub armed: bool, pub focused_app: String }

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
    /// the stay-awake tile
    pub awake: bool,
    /// the night light on, a recording's seconds
    pub night: bool,
    pub recording: Option<u64>,
    /// a power button held (which, how far: 0..1), or one let go too soon (it says "Hold…")
    pub hold: Option<(usize, f32)>,
    pub hint: Option<usize>,
    /// the Calendar page's month (0: this one)
    pub month: i32,
    /// the Network page: its data, state, where its controls went, the one hovered
    /// the Media page: what it shows, where its controls went
    pub media: Option<(crate::mediapage::View<'a>, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::mediapage::Hit)>>)>,
    /// the Wellbeing page: the screen time, how many days back, the apps' names, the one hovered, where its controls went
    /// Tools: its state, the timer, the notes, what's under the pointer, its controls
    pub tools: Option<(&'a crate::toolspage::Tools, crate::toolspage::Timer, &'a [crate::toolspage::Note], Option<crate::toolspage::Hit>, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::toolspage::Hit)>>)>,
    pub well: Option<(&'a serde_json::Value, i64, &'a [(String, String)], Option<crate::wellpage::Hit>, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::wellpage::Hit)>>)>,
    pub net: Option<(&'a crate::netpage::Data, &'a crate::netpage::State, &'a std::cell::RefCell<Vec<(f32, f32, f32, f32, crate::netpage::Hit)>>, Option<&'a crate::netpage::Hit>)>,
}

fn alpha(col: Color, a: f32) -> Color { let mut x = col; x.set_alpha((x.alpha() * a).clamp(0.0, 1.0)); x }

fn clear(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32) {
    crate::draw::Painter::clear_box(pm, x, y, w, h, r);
}
/// a box with the style's 1 px edge
pub fn edged(pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, r: f32, s: f32, body: Color, edge: Color) {
    // (no outline in this style: the body right to the edge. Inset under a see-through outline it
    // left a 1 px ring the blur showed through, a light line along the window's straight edges)
    // (Windows → Borders off: no line around Monolith's windows either)
    if edge.alpha() <= 0.003 || !crate::draw::edges() { Painter::pill(pm, x * s, y * s, w * s, h * s, r * s, body); return; }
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
    use crate::draw::{mid as id, OUT_CUBIC};
    let mut mo = v.motion.borrow_mut();
    let was = LAST_TAB.with(|c| c.replace(v.tab));
    if was != v.tab && was != usize::MAX { mo.set(id("ccpg", 0), 0.0); }
    let k = mo.to(id("ccpg", 0), 1.0, 340.0, OUT_CUBIC);
    (k, k < 0.999)
}

/// the page drawn over `bg` (the panel as it was before the page) coming in: faint and a little
/// low at first, rising into place (as the shell's pages did, each part rising in)
fn page_in(pm: &mut PixmapMut, bg: &[u8], top: f32, s: f32, k: f32) {
    if k >= 0.999 || bg.len() != pm.data_mut().len() { return; }
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let row = w * 4;
    let y0 = (top * s).max(0.0) as usize;
    let off = ((1.0 - k) * 14.0 * s).round() as usize;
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
    canvas.fill(0);
    // (the Fluid style: its cards, tiles and buttons bubbles)
    let _bubbly = crate::draw::bubbly_for(p.colors.accent);
    crate::finish::glass_canvas(w, h);
    crate::draw::blob_canvas(w, h);
    let (pg_k, pg_moving) = page_k(v);
    let Some(mut pm) = PixmapMut::from_bytes(canvas, w, h) else { return Vec::new() };
    let pm = &mut pm;
    let (wf, hf) = (w as f32 / s, h as f32 / s);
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
    let selected = p.colors.m("secondary_container", (79, 79, 79), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    let dy = (1.0 - progress) * 14.0;
    // the panel
    // (out of the Frame's frame: in its colour, square and with no rim where they meet)
    if !crate::joined::lay(pm) { edged(pm, 0.0, dy, wf, hf - dy, 16.0, s, p.colors.card(), edge); }
    let (bx, by, bw, bh) = crate::joined::boxed(s, (dy + 1.0) * s, (wf - 2.0) * s, (hf - dy - 2.0) * s, 15.0 * s);
    crate::finish::panel(pm, bx, by, bw, bh, 15.0 * s, s, accent);
    crate::finish::glass_pane(pm, bx, by, bw, bh, 15.0 * s);
    crate::finish::lava(pm, bx, by, bw, bh, accent, crate::draw::clock_s());
    crate::finish::waves(pm, bx, by, bw, bh, accent, crate::draw::clock_s(), 1.0);
    let y0 = dy;
    // the header: the page's icon on the accent, its name
    let gaming_page = v.tab == 3;
    let (pic, name) = match v.tab { 3 => ("sports_esports", "Gaming"), 4 => ("calendar_month", "Calendar"), 5 => ("wifi", "Network"), 6 => ("music_note", "Media"), 7 => ("self_improvement", "Wellbeing"), 8 => ("handyman", "Tools"), _ => ("page_info", "Control center") };
    // (the Fluid style's Controls page is laid out as its concept: controls_fluid draws all of it)
    let fluid_controls = crate::draw::look().blobs && v.tab == 0;
    if !fluid_controls {
        // (in from the panel's corner as far as it needs: Roundness)
        let t0 = (crate::draw::pad_in(16.0, wf, hf, PAD) + 8.0).max(19.0);
        Painter::pill(pm, t0 * s, (y0 + t0) * s, 32.0 * s, 32.0 * s, 8.0 * s, accent);
        glyph_f(p, pm, pic, t0 + 16.0, y0 + t0 + 16.0, 20.0, on_accent, s, true);
        p.text_k(pm, name, (t0 + 38.0) * s, (y0 + t0 + 16.0) * s, 18.0 * s, text, 0);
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
        if let Some((d, back, names, hov, wh)) = &v.well {
            let name = |id: &str| names.iter().find(|(k, _)| k.eq_ignore_ascii_case(id) || k.to_lowercase().ends_with(&format!(".{}", id.to_lowercase()))).map(|(_, n)| n.clone()).unwrap_or_else(|| pretty_id(id));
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
    if gaming_page || v.tab == 4 {
        let bg = if pg_moving { pm.data_mut().to_vec() } else { Vec::new() };
        if gaming_page { gaming(p, pm, y0 + NAV_Y, s, wf - 2.0 * PAD, v, &mut hits); } else { calendar(p, pm, y0 + NAV_Y, s, wf - 2.0 * PAD, v, &mut hits); }
        page_in(pm, &bg, y0 + NAV_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    // you: your picture, a hello, the date and how long it's been up
    let ny = y0 + NAV_Y;
    if !fluid_controls {
    let (ax, ay) = (PAD + 4.0, ny + 4.0);
    match v.avatar {
        Some(a) => {
            let mut mask = tiny_skia::Mask::new(pm.width(), pm.height());
            if let (Some(m), Some(path)) = (&mut mask, PathBuilder::from_circle((ax + 22.0) * s, (ay + 22.0) * s, 22.0 * s)) { m.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity()); }
            let k = 44.0 * s / a.width().min(a.height()) as f32;
            pm.draw_pixmap(0, 0, a.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, Transform::from_row(k, 0.0, 0.0, k, ax * s, ay * s), mask.as_ref());
        }
        None => { Painter::pill(pm, ax * s, ay * s, 44.0 * s, 44.0 * s, 22.0 * s, control); glyph(p, pm, "person", ax + 22.0, ay + 22.0, 24.0, text, s); }
    }
    hits.push((ax, ay, 44.0, 44.0, Hit::Avatar));
    let hr = crate::stats::clock_parts().0 .0;
    let hello = if hr < 5 { "Good night" } else if hr < 12 { "Good morning" } else if hr < 18 { "Good afternoon" } else { "Good evening" };
    // (the greeting in your language: whole, with your name in it, it had no translation (#44))
    p.text_k(pm, &format!("{}, {}", crate::i18n::tr(hello), v.user), (ax + 44.0 + 12.0) * s, (ny + 17.5) * s, 16.0 * s, text, 5);
    let line2 = if v.uptime.is_empty() { v.date.to_string() } else { format!("{}  ·  {}", v.date, crate::i18n::trf("up {}", &[&v.uptime])) };
    p.text_k(pm, &line2, (ax + 44.0 + 12.0) * s, (ny + 37.0) * s, 12.0 * s, sub, 0);
    }
    // the tabs
    let (tx, ty, tw, th) = (PAD + PAGE_W - 580.0, ny + 4.0, 580.0, 44.0);
    if !fluid_controls { Painter::pill(pm, tx * s, ty * s, tw * s, th * s, 10.0 * s, container); }
    let seg = (tw - 8.0) / 4.0;
    use crate::draw::{lerp, mid as id, OUT_BACK, OUT_CUBIC, SPRING, STANDARD};
    let mo = &mut *v.motion.borrow_mut();
    if pg_moving { mo.moving = true; }
    if !fluid_controls {
    // (the picked tab's tile glides to where you pick, ui/IconTabs.qml)
    let gx = mo.to(id("cctab", 0), seg * v.tab.min(3) as f32, 380.0, STANDARD);
    Painter::pill(pm, (tx + 4.0 + gx) * s, (ty + 4.0) * s, seg * s, (th - 8.0) * s, 10.0 * s, selected);
    for (i, (ic, label)) in [("toggle_on", "Controls"), ("dashboard", "Overview"), ("monitoring", "Monitor"), ("sports_esports", "Gaming")].iter().enumerate() {
        let on = i == v.tab;
        let k = if on { 5 } else { 0 };
        let lw = p.width_k(label, 13.0 * s, k) / s;
        let total = 18.0 + 6.0 + lw;
        let cx = tx + 4.0 + seg * i as f32 + (seg - total) / 2.0;
        let mid = ty + th / 2.0;
        let hk = mo.to(id("cctabh", i), (v.hover == Some(Hit::Tab(i))) as u8 as f32, 150.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, (tx + 4.0 + seg * i as f32) * s, (ty + 4.0) * s, seg * s, (th - 8.0) * s, 10.0 * s, alpha(text, 0.08 * hk)); }
        glyph_f(p, pm, ic, cx + 9.0, mid, 18.0, text, s, on);
        p.text_k(pm, label, (cx + 24.0) * s, mid * s, 13.0 * s, text, k);
        hits.push((tx + 4.0 + seg * i as f32, ty + 4.0, seg, th - 8.0, Hit::Tab(i)));
    }
    }
    // the other tabs (the page: coming in over the panel as it is without it)
    let bg = if pg_moving { pm.data_mut().to_vec() } else { Vec::new() };
    if v.tab == 1 || v.tab == 2 {
        if v.tab == 1 { overview(p, pm, y0 + BODY_Y, s, &v.extra, &mut hits); } else { monitor(p, pm, y0 + BODY_Y, s, &v.extra); }
        page_in(pm, &bg, y0 + BODY_Y, s, pg_k);
        if progress < 0.999 {
            let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
            for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
        }
        return hits;
    }
    // the tiles
    let by = y0 + BODY_Y;
    let left_w = (PAGE_W - 10.0) * 620.0 / 1000.0;
    let right_x = PAD + left_w + 10.0;
    let right_w = PAGE_W - left_w - 10.0;
    let tile_w = (left_w - 16.0) / 3.0;
    let wifi = d.wifi.unwrap_or(false);
    let bt = d.bluetooth.unwrap_or(false);
    let prof = d.profile.clone();
    let prof_name = if prof.is_empty() { "—".to_string() } else { let mut c = prof.replace('-', " "); if let Some(f) = c.get_mut(0..1) { f.make_ascii_uppercase(); } c };
    let tiles: [(&str, &str, String, bool); 9] = [
        ("wifi", "Wi-Fi", String::new(), wifi),
        ("bluetooth", "Bluetooth", if d.bluetooth.is_none() { "No adapter".into() } else { String::new() }, bt),
        ("do_not_disturb_on", "Do not disturb", String::new(), v.dnd),
        ("nightlight", "Night light", if v.night { "On".into() } else { "Off".into() }, v.night),
        ("coffee", "Stay awake", String::new(), v.awake),
        // (on only with a radio there to be off: no NetworkManager and no Bluetooth adapter is not airplane mode)
        ("airplanemode_active", "Airplane mode", String::new(), (d.wifi.is_some() || d.bluetooth.is_some()) && !wifi && !bt),
        (if prof == "performance" { "bolt" } else if prof == "power-saver" { "energy_savings_leaf" } else { "balance" }, "Power mode", prof_name, prof == "performance"),
        ("keyboard", "Keyboard", if !v.layout.is_empty() { v.layout.to_string() } else if d.layout.is_empty() { "—".into() } else { d.layout.clone() }, false),
        (if v.recording.is_some() { "stop_circle" } else { "screen_record" }, if v.recording.is_some() { "Recording" } else { "Record" },
            v.recording.map_or("A region".into(), |t| format!("{}:{:02} · stop", t / 60, t % 60)), v.recording.is_some()),
    ];
    // (ui: hub/cc/Controls.qml's Tile. Its ink under the pointer, it gives when held; the icon's
    // bubble grows a little, goes from round to a squircle in the accent as it goes on; the dot
    // by it stretches)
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
    // (the Fluid style: the rows staggered, each a little further left, as its concept; the tiles a
    // touch narrower to make the room)
    let fluid = crate::draw::look().blobs;
    let full_w = tile_w;
    let tile_w = if fluid { full_w * 0.92 } else { full_w };
    for (i, (ic, title, status, on)) in tiles.iter().enumerate() {
        let (c, r) = (i % 3, i / 3);
        let lean = if fluid { [0.08, 0.04, 0.0][r.min(2)] * full_w } else { 0.0 };
        let (x, y) = (PAD + c as f32 * (full_w + 8.0) + lean, by + r as f32 * (TILE_H + 8.0));
        let hov = v.hover == Some(Hit::Tile(i));
        let down = v.pressed == Some(Hit::Tile(i));
        let hk = mo.to(id("tileh", i), hov as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("tiled", i), down as u8 as f32, 160.0, OUT_CUBIC);
        let ok = mo.to(id("tileo", i), *on as u8 as f32, 200.0, OUT_CUBIC);
        // (about 6 px smaller held)
        let sc = 1.0 - dk * (6.0 / tile_w).min(0.08);
        let (tw_, th_) = (tile_w * sc, TILE_H * sc);
        let (tx_, ty_) = (x + (tile_w - tw_) / 2.0, y + (TILE_H - th_) / 2.0);
        let ink = lerp(text, on_text, ok);
        crate::draw::capped(crate::draw::theme_corner(56.0, 8.0) * s, || Painter::pill(pm, tx_ * s, ty_ * s, tw_ * s, th_ * s, 18.0 * s, tint(lerp(high, on_box, ok), ink, 0.08 * hk + 0.04 * dk)));
        let bs = 40.0 * mo.to(id("tileb", i), if down { 0.9 } else if hov { 1.08 } else { 1.0 }, 260.0, OUT_BACK);
        let br = mo.to(id("tiler", i), if *on { 13.0 } else { 20.0 }, 520.0, SPRING);
        let (bx, byy) = (x + 14.0 + (40.0 - bs) / 2.0, y + 14.0 + (40.0 - bs) / 2.0);
        Painter::pill(pm, bx * s, byy * s, bs * s, bs * s, br * bs / 40.0 * s, lerp(control, accent, ok));
        glyph_f(p, pm, ic, x + 34.0, y + 34.0, 21.0, lerp(text, on_accent, ok), s, *on);
        let dw = mo.to(id("tilew", i), if *on { 22.0 } else { 8.0 }, 260.0, OUT_BACK);
        Painter::pill(pm, (x + tile_w - 16.0 - dw) * s, (y + 18.0) * s, dw * s, 8.0 * s, 4.0 * s, lerp(faint, accent, ok));
        p.text_k(pm, title, (x + 16.0) * s, (y + 67.5) * s, 13.0 * s, ink, 5);
        let st = if status.is_empty() { if *on { "On" } else { "Off" } } else { status.as_str() };
        p.text_k(pm, st, (x + 16.0) * s, (y + 84.0) * s, 11.0 * s, lerp(sub, alpha(on_text, 0.8), ok), 0);
        hits.push((x, y, tile_w, TILE_H, Hit::Tile(i)));
    }
    // the levels
    let ly = by + 3.0 * TILE_H + 2.0 * 8.0 + 10.0;
    crate::draw::capped(crate::draw::theme_corner(56.0, 8.0) * s, || edged(pm, PAD, ly, left_w, LEVELS_H, 18.0, s, container, edge));
    let vol = match v.drag { Some((0, x)) => x, _ => d.volume.min(1.0) };
    let mic = match v.drag { Some((1, x)) => x, _ => d.mic.min(1.0) };
    let bri = match v.drag { Some((2, x)) => x, _ => v.brightness };
    let levels = [("Volume", if d.muted { "volume_off" } else { "volume_up" }, vol, d.muted),
                  ("Microphone", if d.mic_muted { "mic_off" } else { "mic" }, mic, d.mic_muted),
                  ("Brightness", "light_mode", bri, false)];
    for (i, (name, ic, val, muted)) in levels.iter().enumerate() {
        let (rx, ry) = (PAD + 16.0, ly + 14.0 + i as f32 * 44.0);
        let mid = ry + 18.0;
        p.text_k(pm, name, rx * s, mid * s, 12.0 * s, sub, 0);
        let sx = rx + 84.0 + 12.0;
        let sw = left_w - 32.0 - 84.0 - 12.0;
        let pct = format!("{}%", (val * 100.0).round());
        // (wavy lines off: the shell's thick slider, the whole width to drag)
        if !crate::draw::look().wavy {
            thick(p, pm, sx, mid - 18.0, sw, 36.0, s, ic, *val, *muted, &pct);
            hits.push((sx, mid - 18.0, 36.0, 36.0, Hit::LevelIcon(i)));
            hits.push((sx, mid - 18.0, sw, 36.0, Hit::Level(i)));
            continue;
        }
        glyph_f(p, pm, ic, sx + 18.0, mid, 20.0, text, s, true);
        let pw = (p.width_k(&pct, 11.0 * s, 0) / s).max(40.0);
        let line_w = (sw - 36.0 - pw - 26.0).max(10.0);
        wavy(pm, sx + 36.0, mid, line_w, *val, s, if *muted { faint } else { accent }, control);
        let tw = p.width_k(&pct, 11.0 * s, 0) / s;
        p.text_k(pm, &pct, (sx + sw - 14.0 - tw) * s, mid * s, 11.0 * s, sub, 0);
        hits.push((sx, mid - 18.0, 36.0, 36.0, Hit::LevelIcon(i)));
        hits.push((sx + 36.0, mid - 18.0, line_w, 36.0, Hit::Level(i)));
    }
    // the media card
    let mh = 3.0 * TILE_H + 2.0 * 8.0 + 10.0 + LEVELS_H - 64.0 - 10.0;
    crate::draw::capped(crate::draw::theme_corner(56.0, 8.0) * s, || edged(pm, right_x, by, right_w, mh, 18.0, s, container, edge));
    let cw = (right_w - 36.0).min(mh - 190.0).max(80.0);
    let cx = right_x + (right_w - cw) / 2.0;
    crate::draw::capped(crate::draw::theme_corner(56.0, 6.0) * s, || Painter::pill(pm, cx * s, (by + 18.0) * s, cw * s, cw * s, 16.0 * s, control));
    let playing = d.media.as_ref();
    // (the song's cover in its square, as the bar and the Media page show it: the card only had
    // the note. The cover the shell holds already, island's; its corners the square's)
    let covered = playing.is_some() && crate::island::with_art(|art| match art {
        Some(a) => {
            let r = crate::draw::capped(crate::draw::theme_corner(56.0, 6.0) * s, || crate::draw::corner_now(16.0 * s, cw * s, cw * s));
            crate::wfaces::cover(pm, a, cx * s, (by + 18.0) * s, cw * s, cw * s, r, 1.0);
            true
        }
        None => false,
    });
    if !covered { glyph(p, pm, if playing.is_some() { "music_note" } else { "music_off" }, cx + cw / 2.0, by + 18.0 + cw / 2.0, 48.0, faint, s); }
    let title = playing.map(|m| if m.1.is_empty() { "Unknown".to_string() } else { m.1.clone() }).unwrap_or_else(|| "Nothing playing".into());
    let artist = playing.map(|m| m.2.clone()).unwrap_or_else(|| "Play something and it shows up here".into());
    let mid_x = right_x + right_w / 2.0;
    let bot = by + mh - 16.0;
    let btn_y = bot - 44.0;
    // (cut with "…" to the card: a long title ran out over the tiles beside it and past the card)
    let fit = |p: &mut Painter, t: &str, px: f32, k: u8, room: f32| -> String {
        let mut t = t.to_string();
        if p.width_k(&t, px * s, k) / s <= room { return t; }
        while p.width_k(&format!("{t}…"), px * s, k) / s > room && t.chars().count() > 1 { t.pop(); }
        format!("{t}…")
    };
    let (title, artist) = (fit(p, &title, 17.0, 5, right_w - 40.0), fit(p, &artist, 13.0, 0, right_w - 40.0));
    centered(p, pm, &title, mid_x, btn_y - 4.0 - 6.0 - 4.0 - 8.0 - 4.0 - 8.5 - 25.0, 17.0, text, 5, s);
    centered(p, pm, &artist, mid_x, btn_y - 4.0 - 6.0 - 4.0 - 8.0 - 4.0 - 8.5, 13.0, sub, 0, s);
    let has = playing.is_some();
    let total = 44.0 + 72.0 + 44.0 + 44.0 + 3.0 * 8.0;
    let mut bx = mid_x - total / 2.0;
    for (ic, bw, hit, lead, enabled) in [("skip_previous", 44.0, Hit::Prev, false, has), (if playing.is_some_and(|m| m.0) { "pause" } else { "play_arrow" }, 72.0, Hit::Play, true, has),
                                          ("skip_next", 44.0, Hit::Next, false, has), ("open_in_full", 44.0, Hit::Expand, false, true)] {
        let a = if enabled { 1.0 } else { 0.4 };
        let hov = v.hover == Some(hit) && enabled;
        let hk = mo.to(id("ccmb", bx as usize), hov as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("ccmd", bx as usize), (v.pressed == Some(hit) && enabled) as u8 as f32, 160.0, OUT_CUBIC);
        let body = tint(if lead { accent } else { high }, if lead { on_accent } else { text }, 0.08 * hk + 0.04 * dk);
        let bw: f32 = bw;
        let sc = 1.0 - dk * (6.0 / bw).min(0.08);
        Painter::pill(pm, (bx + bw * (1.0 - sc) / 2.0) * s, (btn_y + 22.0 * (1.0 - sc)) * s, bw * sc * s, 44.0 * sc * s, 10.0 * s, alpha(body, a));
        glyph_f(p, pm, ic, bx + bw / 2.0, btn_y + 22.0, if lead { 24.0 } else { 20.0 }, alpha(if lead { on_accent } else { text }, a), s, lead);
        if enabled { hits.push((bx, btn_y, bw, 44.0, hit)); }
        bx += bw + 8.0;
    }
    // the power row (sleep, log out, restart and off are held to do in the shell; here a click)
    let py = by + mh + 10.0;
    let pw = (right_w - 4.0 * 8.0) / 5.0;
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let on_error = p.colors.m("on_error", (255, 255, 255), 1.0);
    for (i, (ic, label)) in [("lock", "Lock"), ("bedtime", "Sleep"), ("logout", "Log out"), ("restart_alt", "Restart"), ("power_settings_new", "Shut down")].iter().enumerate() {
        let x = right_x + i as f32 * (pw + 8.0);
        let hov = v.hover == Some(Hit::Power(i));
        let hk = mo.to(id("ccpw", i), hov as u8 as f32, 150.0, OUT_CUBIC);
        let dk = mo.to(id("ccpd", i), (v.pressed == Some(Hit::Power(i))) as u8 as f32, 160.0, OUT_CUBIC);
        let body = if i == 4 { alpha(danger, 0.18 + 0.12 * hk) } else { tint(high, text, 0.08 * hk + 0.04 * dk) };
        let sc = 1.0 - dk * (6.0 / pw).min(0.08);
        crate::draw::capped(crate::draw::theme_corner(56.0, 4.0) * s, || Painter::pill(pm, (x + pw * (1.0 - sc) / 2.0) * s, (py + 32.0 * (1.0 - sc)) * s, pw * sc * s, 64.0 * sc * s, 14.0 * s, body));
        let level = v.hold.filter(|h| h.0 == i).map_or(0.0, |h| h.1);
        let say = if i > 0 && (level > 0.0 || v.hint == Some(i)) && level < 1.0 { "Hold…" } else { label };
        let ink = if i == 4 { danger } else { text };
        glyph_f(p, pm, ic, x + pw / 2.0, py + 24.0, 22.0, ink, s, hov);
        // (smaller when your language's word is wider than the button: "Herunterfahren")
        let fit = (11.0 * ((pw - 8.0) * s / p.width_k(say, 11.0 * s, 0).max(1.0)).min(1.0)).max(8.0);
        centered(p, pm, say, x + pw / 2.0, py + 46.0, fit, if i == 4 { danger } else { sub }, 0, s);
        // (held: the error colour sweeping across, the face in its ink over it)
        if level > 0.0 {
            if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                // (the red in the button's shape as it is: pressed, it's a little smaller)
                let (fx, fy, fw, fh) = (x + pw * (1.0 - sc) / 2.0, py + 32.0 * (1.0 - sc), pw * sc, 64.0 * sc);
                crate::draw::capped(crate::draw::theme_corner(56.0, 4.0) * s, || Painter::pill(&mut lm, fx * s, fy * s, fw * s, fh * s, 14.0 * s, danger));
                glyph_f(p, &mut lm, ic, x + pw / 2.0, py + 24.0, 22.0, on_error, s, true);
                centered(p, &mut lm, say, x + pw / 2.0, py + 46.0, 11.0, on_error, 5, s);
                crate::draw::blit_clip(pm, &layer, fx * s, fy * s, (fw * level).max(0.5) * s, fh * s);
            }
        }
        hits.push((x, py, pw, 64.0, Hit::Power(i)));
    }
    page_in(pm, &bg, y0 + BODY_Y, s, pg_k);
    if progress < 0.999 {
        let k = (progress.clamp(0.0, 1.0) * 255.0) as u32;
        for b in pm.data_mut().iter_mut() { *b = (*b as u32 * k / 255) as u8; }
    }
    hits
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
    let gy = mo.to(id("cctabv", 0), row * v.tab.min(3) as f32, 380.0, STANDARD);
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
        centered(p, pm, title, x + tw_ / 2.0, y + th_ / 2.0 - 8.0, 12.5, ink, 5, s);
        let st = if status.is_empty() { if *on { "On" } else { "Off" } } else { status.as_str() };
        centered(p, pm, st, x + tw_ / 2.0, y + th_ / 2.0 + 10.0, 10.5, lerp(sub, alpha(on_accent, 0.75), ok), 0, s);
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
            centered(p, pm, "Play something and it shows up here", mid_x, my + 110.0, 11.5, sub, 0, s);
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
        wavy(pm, sx, mid, sw, *val, s, if *muted { faint } else { accent }, control);
        let pct = format!("{}%", (val * 100.0).round());
        let pw = p.width_k(&pct, 11.0 * s, 0) / s;
        p.text_k(pm, &pct, (lx + lw - 24.0 - pw) * s, mid * s, 11.0 * s, sub, 0);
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
        centered(p, pm, say, x + pw / 2.0, py + ph / 2.0, 11.0, ink, 5, s);
        // (held: the error colour sweeping across, its word in its ink over it)
        if level > 0.0 {
            if let Some(mut layer) = crate::draw::scratch(pm.width(), pm.height()) {
                let mut lm = layer.as_mut();
                blob(&mut lm, fx * s, fy * s, fw * s, fh * s, fh * 0.47 * s, danger);
                centered(p, &mut lm, say, x + pw / 2.0, py + ph / 2.0, 11.0, on_error, 5, s);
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

/// a card (ui/Card.qml): its icon and title over what's in it; returns where that starts (logical)
/// how far a card's content keeps from its edges: 14, more as Roundness makes its corners cut in
fn card_pad(w: f32, h: f32) -> f32 { crate::draw::pad_in(20.0, w, h, 14.0) }

fn card(p: &mut Painter, pm: &mut PixmapMut, x: f32, y: f32, w: f32, h: f32, s: f32, ic: &str, title: &str) -> (f32, f32) {
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    edged(pm, x, y, w, h, 20.0, s, container, alpha(p.colors.accent, 0.5));
    // (in from the corners as far as they need: at a high Roundness the title sat on the curve)
    let pad = card_pad(w, h);
    if title.is_empty() { return (x + pad, y + pad); }
    let ty = y + (pad - 2.0).max(12.0);
    glyph_f(p, pm, ic, x + pad + 8.5, ty + 8.5, 17.0, p.colors.accent, s, true);
    p.text_k(pm, title, (x + pad + 17.0 + 7.0) * s, (ty + 8.5) * s, 12.0 * s, p.colors.text, 5);
    (x + pad, ty + 17.0 + 10.0)
}

fn overview(p: &mut Painter, pm: &mut PixmapMut, by: f32, s: f32, e: &Extra, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let cw = (PAGE_W - 10.0) / 2.0;
    let (lx, rx) = (PAD, PAD + cw + 10.0);
    let inner = cw - 2.0 * card_pad(cw, 230.0);
    // the weather
    let title = e.weather.map(|w| w.city.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| "Weather".into());
    let (x, y) = card(p, pm, lx, by, cw, 230.0, s, "partly_cloudy_day", &title);
    match e.weather {
        Some(w) => {
            // (the row: the icon centred on the temperature over its words, 67 tall)
            glyph_f(p, pm, crate::desk::weather_icon(w.code, w.day), x + 27.0, y + 33.5, 54.0, accent, s, true);
            p.text_k(pm, &format!("{}{}", w.temp.round(), crate::desk::unit()), (x + 54.0 + 14.0) * s, (y + 27.0) * s, 38.0 * s, text, 3);
            p.text_k(pm, crate::desk::describe(w.code), (x + 54.0 + 14.0) * s, (y + 58.5) * s, 13.0 * s, sub, 0);
            let row_y = y + 67.0 + 12.0;
            let col = inner / 6.0;
            for (k, h) in w.hours.iter().enumerate().filter(|(i, _)| i % 3 == 0).skip(1).take(6).enumerate().map(|(k, (_, h))| (k, h)) {
                let cx = x + col * k as f32 + col / 2.0;
                let tw = p.width_k(&h.0, 11.0 * s, 0) / s;
                p.text_k(pm, &h.0, (cx - tw / 2.0) * s, (row_y + 7.0) * s, 11.0 * s, sub, 0);
                glyph(p, pm, crate::desk::weather_icon(h.2, true), cx, row_y + 14.0 + 3.0 + 10.0, 20.0, sub, s);
                let t = format!("{}°", h.1.round());
                let tw = p.width_k(&t, 12.0 * s, 5) / s;
                p.text_k(pm, &t, (cx - tw / 2.0) * s, (row_y + 14.0 + 3.0 + 20.0 + 3.0 + 8.0) * s, 12.0 * s, text, 5);
            }
        }
        None => { p.text_k(pm, "Getting the weather…", x * s, (y + 9.0) * s, 13.0 * s, text, 0); }
    }
    // the month
    let (yy, mo, today, wday, first, days, week) = month();
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let (x, y) = card(p, pm, rx, by, cw, 230.0, s, "calendar_month", &format!("{} {yy}", crate::i18n::tr(MONTHS[mo])));
    hits.push((rx, by, cw, 230.0, Hit::Calendar));
    let d = today.to_string();
    p.text_k(pm, &d, x * s, (y + 37.0) * s, 52.0 * s, accent, 3);
    p.text_k(pm, crate::i18n::tr(DAYS[wday]), x * s, (y + 81.5) * s, 13.0 * s, text, 5);
    p.text_k(pm, &crate::i18n::trf("Week {}", &[&(week)]), x * s, (y + 99.0) * s, 11.0 * s, sub, 0);
    let gx = x + 92.0 + 16.0;
    let cell = (inner - 92.0 - 16.0) / 7.0;
    for (i, l) in day_heads().iter().enumerate() {
        let px = fit_px(p, l, 10.0, cell - 2.0, s);
        let tw = p.width_k(l, px * s, 0) / s;
        p.text_k(pm, l, (gx + cell * i as f32 + (cell - tw) / 2.0) * s, (y + 10.0) * s, px * s, sub, 0);
    }
    for i in 0..(first + days) {
        let day = i as i32 - first as i32 + 1;
        if day < 1 { continue; }
        let (c, r) = (i % 7, i / 7);
        let (cx, cy) = (gx + cell * c as f32 + cell / 2.0, y + 20.0 + r as f32 * 24.0 + 12.0);
        let on = day as u32 == today;
        if on { Painter::pill(pm, (cx - 12.0) * s, (cy - 12.0) * s, 24.0 * s, 24.0 * s, 12.0 * s, accent); }
        let t = day.to_string();
        let tw = p.width_k(&t, 11.0 * s, if on { 5 } else { 0 }) / s;
        p.text_k(pm, &t, (cx - tw / 2.0) * s, cy * s, 11.0 * s, if on { p.colors.m("on_primary", (0, 0, 0), 1.0) } else { text }, if on { 5 } else { 0 });
    }
    // the clipboard
    let by2 = by + 230.0 + 10.0;
    let (x, y) = card(p, pm, lx, by2, cw, 230.0, s, "content_paste", "Clipboard");
    if e.clips.is_empty() { p.text_k(pm, "Nothing copied yet", x * s, (y + 9.0) * s, 13.0 * s, sub, 0); }
    for (i, c) in e.clips.iter().take(4).enumerate() {
        let ry = y + i as f32 * 42.0;
        // (as many as fit above the card's bottom room)
        if ry + 36.0 > by2 + 230.0 - card_pad(cw, 230.0) + 6.0 { break; }
        Painter::pill(pm, x * s, ry * s, inner * s, 36.0 * s, 12.0 * s, high);
        // (cliphist lists "id<TAB>text")
        let body = c.split_once('\t').map_or(c.as_str(), |(_, t)| t);
        let shown = if body.starts_with("[[ binary data") { "Image".to_string() } else { body.split_whitespace().collect::<Vec<_>>().join(" ") };
        let mut t = shown.clone();
        while p.width_k(&t, 12.0 * s, 0) > (inner - 24.0) * s && t.chars().count() > 1 { t.pop(); }
        if t != shown { t.push('…'); }
        p.text_k(pm, &t, (x + 12.0) * s, (ry + 18.0) * s, 12.0 * s, text, 0);
        hits.push((x, ry, inner, 36.0, Hit::Clip(i)));
    }
    // this PC
    let (x, y) = card(p, pm, rx, by2, cw, 230.0, s, "computer", "This PC");
    for (i, (ic, label, key)) in [("dns", "Host", "host"), ("deployed_code", "System", "os"), ("memory", "Kernel", "kernel"), ("developer_board", "CPU", "cpu"), ("data_usage", "Memory", "mem")].iter().enumerate() {
        let mid = y + i as f32 * 28.0 + 13.5;
        glyph(p, pm, ic, x + 8.5, mid, 17.0, sub, s);
        p.text_k(pm, label, (x + 27.0) * s, mid * s, 12.0 * s, sub, 0);
        let val = e.info.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("…");
        let mut t = val.to_string();
        while p.width_k(&t, 12.0 * s, 0) > (inner - 107.0) * s && t.chars().count() > 1 { t.pop(); }
        if t != val { t.push('…'); }
        p.text_k(pm, &t, (x + 107.0) * s, mid * s, 12.0 * s, text, 0);
    }
}

/// the calendars' weekday heads, Monday first, in the language picked: each day its own (the
/// same "T" went to the translator for Tuesday and Thursday, "S" for Saturday and Sunday, and a
/// language can't tell them apart from that (#333)). The short names' first letters when they're
/// all different, else their last ones (Chinese: 一 … 日), else the short names
fn day_heads() -> [String; 7] {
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
fn fit_px(p: &mut Painter, t: &str, px: f32, room: f32, s: f32) -> f32 {
    let w = p.width_k(t, px * s, 0) / s;
    if w <= room || w <= 0.0 { px } else { (px * room / w).max(6.0) }
}

/// the ISO week of a day (`yd` 0-based day of the year, `wd` 0 Sunday) in year `y`: Monday first,
/// the first week the one with the year's first Thursday. The count before started weeks on
/// Sunday, and 3 and 4 January 2026, in one row of the Monday-first grid, were weeks 1 and 2 (#332)
fn iso_week(y: i32, yd: i32, wd: i32) -> u32 {
    let jan1 = |y: i32| { let y = y - 1; (1 + 5 * (y % 4) + 4 * (y % 100) + 6 * (y % 400)) % 7 };
    let weeks = |y: i32| -> u32 { let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0; if jan1(y) == 4 || (leap && jan1(y) == 3) { 53 } else { 52 } };
    let w = (yd + 1 - (wd + 6) % 7 - 1 + 10) / 7;
    if w < 1 { weeks(y - 1) } else if w as u32 > weeks(y) { 1 } else { w as u32 }
}

/// this month: (year, month 0-11, today, weekday 0=Sunday, the 1st's column (Monday first), days, ISO-ish week)
fn month() -> (i32, usize, u32, usize, usize, usize, u32) {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        let (y, m, d, wd, yd) = (tm.tm_year + 1900, tm.tm_mon as usize, tm.tm_mday as u32, tm.tm_wday as usize, tm.tm_yday as u32);
        let first_wd = ((wd as i32 - (d as i32 - 1)) % 7 + 7) % 7;
        let first = ((first_wd + 6) % 7) as usize;
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m];
        let week = iso_week(y, yd as i32, wd as i32);
        (y, m, d, wd, first, days, week)
    }
}

/// a ring (ui/Ring.qml): the track all round, the value from the top, its number and caption inside
#[allow(clippy::too_many_arguments)]
fn ring(p: &mut Painter, pm: &mut PixmapMut, cx: f32, cy: f32, d: f32, thick: f32, value: f32, col: Color, t: &str, cap: &str, s: f32) {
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
    let px = (d * 0.2).round();
    let tw = p.width_k(t, px * s, 3) / s;
    let cw = p.width_k(cap, 11.0 * s, 0) / s;
    let (a, dd) = p.metrics(px * s, 3);
    let lh = (a - dd) / s;
    let top = cy - (lh + 15.0) / 2.0;
    p.text_at(pm, t, (cx - tw / 2.0) * s, (top * s) + a, px * s, p.colors.text, 3);
    p.text_k(pm, cap, (cx - cw / 2.0) * s, (top + lh + 7.5) * s, 11.0 * s, p.colors.m("on_surface_variant", (160, 160, 160), 1.0), 0);
}

fn monitor(p: &mut Painter, pm: &mut PixmapMut, by: f32, s: f32, e: &Extra) {
    let accent = p.colors.accent;
    let text = p.colors.text;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let danger = p.colors.m("error", (255, 180, 171), 1.0);
    let gb = |b: u64| format!("{:.1} GB", b as f64 / 1073741824.0);
    // the rings
    card(p, pm, PAD, by, PAGE_W, 200.0, s, "", "");
    if let Some(st) = e.stats {
        let rings = [
            (st.cpu as f32 / 100.0, format!("{}%", st.cpu), "CPU".to_string(), accent),
            (st.mem as f32 / 100.0, format!("{}%", st.mem), "Memory".to_string(), p.colors.m("tertiary", (192, 192, 192), 1.0)),
            (st.gpu as f32 / 100.0, format!("{}%", st.gpu), if st.vram_total > 0 { crate::i18n::trf("GPU · {}", &[&(gb(st.vram_used))]) } else { "GPU".into() }, p.colors.m("secondary", (255, 255, 255), 1.0)),
            ((st.temp.max(st.gpu_temp) / 100.0).min(1.0), format!("{}°", st.temp.round()), if st.gpu_temp > 0.0 { crate::i18n::trf("CPU · GPU {}°", &[&(st.gpu_temp.round())]) } else { "CPU temp".into() }, if st.temp > 80.0 { danger } else { accent }),
        ];
        let pad = card_pad(PAGE_W, 200.0);
        let inner = PAGE_W - 2.0 * pad;
        let cell = (inner - 30.0) / 4.0;
        for (i, (v, t, cap, col)) in rings.iter().enumerate() {
            let cx = PAD + pad + i as f32 * (cell + 10.0) + cell / 2.0;
            ring(p, pm, cx, by + 100.0, 150.0, 12.0, *v, *col, t, cap, s);
        }
    }
    // the disks
    let ry = by + 200.0 + 10.0;
    let dw = (PAGE_W - 10.0) * 640.0 / 1000.0;
    let (x, y) = card(p, pm, PAD, ry, dw, 210.0, s, "hard_drive", "Disks");
    let inner = dw - 2.0 * card_pad(dw, 210.0);
    let control = alpha(text, 0.14);
    for (i, (at, size, used)) in e.disks.iter().take(4).enumerate() {
        let yy = y + i as f32 * 41.0;
        if yy + 30.0 > ry + 210.0 - card_pad(dw, 210.0) + 4.0 { break; }
        p.text_k(pm, at, x * s, (yy + 8.0) * s, 12.0 * s, text, 5);
        let r = format!("{} of {}", gb(*used), gb(*size));
        let rw = p.width_k(&r, 11.0 * s, 0) / s;
        p.text_k(pm, &r, (x + inner - rw) * s, (yy + 8.0) * s, 11.0 * s, sub, 0);
        let frac = *used as f32 / (*size).max(1) as f32;
        let mut wv = |to: f32| wavy_line(pm, x, yy + 17.0 + 5.0 + 4.0, inner, to, s, if frac > 0.9 { danger } else { accent }, control);
        wv(frac);
    }
    // the internet
    let nx = PAD + dw + 10.0;
    let nw = PAGE_W - dw - 10.0;
    let (x, y) = card(p, pm, nx, ry, nw, 210.0, s, "network_ping", "Internet");
    let last = e.pings.last().copied();
    let big = match last { None => "…".to_string(), Some(v) if v < 0.0 => "Offline".into(), Some(v) => format!("{} ms", v.round()) };
    p.text_k(pm, &big, x * s, (y + 18.0) * s, 28.0 * s, if last.is_some_and(|v| v < 0.0) { danger } else { text }, 0);
    let bar_y = y + 37.0 + 13.0;
    for (i, v) in e.pings.iter().enumerate() {
        let h = if *v < 0.0 { 54.0 } else { (v / 2.0).clamp(4.0, 54.0) };
        Painter::pill(pm, (x + i as f32 * 11.0) * s, (bar_y + 54.0 - h) * s, 8.0 * s, h * s, 3.0 * s, alpha(if *v < 0.0 { danger } else { accent }, 0.85));
    }
    p.text_k(pm, "To 1.1.1.1, every 3 s", x * s, (bar_y + 54.0 + 8.0 + 7.0) * s, 11.0 * s, sub, 0);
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

/// the clipboard's newest four (cliphist), the line each is listed by
/// what a thread read for the Overview's clipboard and the Monitor's disks, waiting to be shown
pub static FRESH: std::sync::Mutex<(Option<Vec<String>>, Option<Vec<(String, u64, u64)>>)> = std::sync::Mutex::new((None, None));

pub fn clips() -> Vec<String> {
    std::process::Command::new("cliphist").arg("list").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).lines().take(4).map(String::from).collect()).unwrap_or_default()
}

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
    crate::reap::plain_words(&mut std::process::Command::new("ping")).args(["-c1", "-W2", "1.1.1.1"]).output().ok()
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

/// lines of `t` that fit `room` at `px`
fn wrap(p: &mut Painter, t: &str, px: f32, room: f32, k: u8) -> Vec<String> {
    let t = crate::i18n::tr(t);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (sp, w) in crate::i18n::units(t) {
        let next = crate::i18n::join(&cur, (sp, w));
        if p.width_k(&next, px, k) <= room || cur.is_empty() { cur = next; } else { out.push(std::mem::take(&mut cur)); cur = w.to_string(); }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

const GAME_SETTINGS: [(&str, &str, &str); 3] = [("monitoring", "Performance overlay", "CPU and GPU in a corner, over everything"),
    ("bolt", "Strip the shell down", "In game mode: no animations, blur, transparency, shadows or effects (Hyprland's too)"),
    ("visibility_off", "Tuck the island away", "While game mode is on")];

fn gaming(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, pw: f32, v: &View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let on_box = p.colors.m("primary_container", (100, 100, 100), 1.0);
    let on_text = p.colors.m("on_primary_container", (0, 0, 0), 1.0);
    let on_accent = p.colors.m("on_primary", (0, 0, 0), 1.0);
    let edge = { let (ow, oc) = crate::draw::outline(text, accent); if ow > 0.0 { oc } else { tiny_skia::Color::TRANSPARENT } };
    let g = v.gaming;
    let x0 = PAD;
    let mut y = top;
    // back to the control center
    let lw = p.width_k("Control center", 12.0 * s, 5) / s;
    let bw = 18.0 + 8.0 + lw + 28.0;
    Painter::pill(pm, x0 * s, y * s, bw * s, 38.0 * s, 19.0 * s, if v.hover == Some(Hit::Back) { control } else { high });
    glyph(p, pm, "arrow_back", x0 + 14.0 + 9.0, y + 19.0, 18.0, text, s);
    p.text_k(pm, "Control center", (x0 + 14.0 + 26.0) * s, (y + 19.0) * s, 12.0 * s, text, 5);
    hits.push((x0, y, bw, 38.0, Hit::Back));
    y += 38.0 + 10.0;
    // game mode
    Painter::pill(pm, x0 * s, y * s, pw * s, 92.0 * s, 20.0 * s, if g.active { on_box } else { high });
    let r = if g.active { 20.0 } else { 32.0 };
    Painter::pill(pm, (x0 + 14.0) * s, (y + 14.0) * s, 64.0 * s, 64.0 * s, r * s, if g.active { accent } else { control });
    glyph_f(p, pm, "sports_esports", x0 + 46.0, y + 46.0, 34.0, if g.active { on_accent } else { text }, s, g.active);
    let desc = crate::i18n::trf("Performance power profile, do not disturb, the screen stays awake{}{}. Off puts it all back.", &[&(if g.lean { ", animations, blur, transparency, shadows and effects off" } else { "" }), &(if g.hide_island { ", the island tucked away" } else { "" })]);
    let tx = x0 + 14.0 + 64.0 + 16.0;
    let room = pw - (tx - x0) - 18.0 - 52.0 - 16.0;
    let lines = wrap(p, &desc, 11.0 * s, room * s, 0);
    let col_h = 24.0 + 3.0 + lines.len() as f32 * 15.0;
    let ct = y + (92.0 - col_h) / 2.0;
    p.text_k(pm, if g.active { "Game mode is on" } else { "Game mode" }, tx * s, (ct + 12.0) * s, 18.0 * s, if g.active { on_text } else { text }, 5);
    for (i, l) in lines.iter().enumerate() { p.text_k(pm, l, tx * s, (ct + 27.0 + 7.5 + i as f32 * 15.0) * s, 11.0 * s, if g.active { alpha(on_text, 0.8) } else { sub }, 0); }
    toggle(p, pm, x0 + pw - 18.0 - 52.0, y + 30.0, g.active, s);
    hits.push((x0, y, pw, 92.0, Hit::GameMode));
    y += 92.0 + 10.0;
    // CPU, GPU, memory
    let cw = (pw - 20.0) / 3.0;
    if let Some(st) = v.extra.stats {
        let tertiary = p.colors.m("tertiary", (192, 192, 192), 1.0);
        for (i, (ic, title, value, detail, hk, tint)) in [("memory", "CPU", format!("{}%", st.cpu), crate::stats::temp_text(st.temp, "°C"), 0usize, accent),
            ("videogame_asset", "GPU", format!("{}%", st.gpu), format!("{}°C   ·   {} MHz   ·   {} W", st.gpu_temp.round(), st.gpu_clock.round(), st.gpu_watts.round()), 1, tertiary)].iter().enumerate() {
            let cx = x0 + i as f32 * (cw + 10.0);
            let (ix, iy) = card(p, pm, cx, y, cw, 170.0, s, ic, title);
            p.text_k(pm, value, ix * s, (iy + 21.0) * s, 32.0 * s, text, 3);
            p.text_k(pm, detail, ix * s, (iy + 40.0 + 7.0) * s, 11.0 * s, sub, 0);
            let pad = card_pad(cw, 170.0);
            let sh = (170.0 - pad - (iy - y + 54.0)).clamp(28.0, 56.0);
            let sy = y + 170.0 - pad - sh;
            spark_line(pm, &st.hist[*hk], ix, sy, cw - 2.0 * pad, sh, *tint, s);
        }
        let cx = x0 + 2.0 * (cw + 10.0);
        let (ix, iy) = card(p, pm, cx, y, cw, 170.0, s, "data_usage", "Memory");
        let iw = cw - 2.0 * card_pad(cw, 170.0);
        let vr = if st.vram_total > 0 { st.vram_used as f32 / st.vram_total as f32 } else { 0.0 };
        let vtxt = if st.vram_total > 0 { format!("{:.1} / {:.0} GB", st.vram_used as f64 / 1073741824.0, st.vram_total as f64 / 1073741824.0) } else { "—".into() };
        for (k, (label, val, right)) in [("RAM", st.mem as f32 / 100.0, format!("{}%", st.mem)), ("VRAM", vr, vtxt)].iter().enumerate() {
            let ry = iy + k as f32 * (17.0 + 5.0 + 10.0 + 12.0);
            p.text_k(pm, label, ix * s, (ry + 8.0) * s, 12.0 * s, text, 5);
            let rw = p.width_k(right, 11.0 * s, 0) / s;
            p.text_k(pm, right, (ix + iw - rw) * s, (ry + 8.0) * s, 11.0 * s, sub, 0);
            Painter::pill(pm, ix * s, (ry + 22.0) * s, iw * s, 10.0 * s, 5.0 * s, alpha(text, 0.14));
            Painter::pill(pm, ix * s, (ry + 22.0) * s, (iw * val.clamp(0.0, 1.0)).max(10.0) * s, 10.0 * s, 5.0 * s, accent);
        }
    }
    y += 170.0 + 10.0;
    // the settings: as tall as their words, side by side
    let rows: Vec<(Vec<String>, f32)> = GAME_SETTINGS.iter().map(|(_, _, d)| {
        // ("(Hyprland's too)" only on Hyprland: cut off the translated words' last bracket elsewhere)
        let t = crate::i18n::tr(d);
        let t = if d.ends_with("(Hyprland's too)") && !crate::hypr::here() { t.rfind(" (").filter(|_| t.ends_with(')')).map_or(t, |i| &t[..i]) } else { t };
        let l = wrap(p, t, 11.0 * s, (cw - 62.0 - 12.0 - 52.0 - 14.0) * s, 0);
        let h = (17.0 + 2.0 + l.len() as f32 * 14.5 + 24.0).max(64.0);
        (l, h)
    }).collect();
    let row_h = rows.iter().map(|r| r.1).fold(0.0, f32::max);
    for (i, ((ic, title, _), (lines, h))) in GAME_SETTINGS.iter().zip(&rows).enumerate() {
        let cx = x0 + i as f32 * (cw + 10.0);
        let ry = y + (row_h - h) / 2.0;
        let hov = v.hover == Some(Hit::GameSetting(i));
        edged(pm, cx, ry, cw, *h, 12.0, s, if hov { control } else { high }, edge);
        let mid = ry + h / 2.0;
        Painter::pill(pm, (cx + 12.0) * s, (mid - 19.0) * s, 38.0 * s, 38.0 * s, 19.0 * s, control);
        glyph(p, pm, ic, cx + 31.0, mid, 18.0, text, s);
        let th = 17.0 + 2.0 + lines.len() as f32 * 14.5;
        let tt = mid - th / 2.0;
        p.text_k(pm, title, (cx + 62.0) * s, (tt + 8.5) * s, 13.0 * s, text, 5);
        for (k, l) in lines.iter().enumerate() { p.text_k(pm, l, (cx + 62.0) * s, (tt + 19.0 + 7.25 + k as f32 * 14.5) * s, 11.0 * s, sub, 0); }
        let on = [g.overlay, g.lean, g.hide_island][i];
        toggle(p, pm, cx + cw - 14.0 - 52.0, mid - 16.0, on, s);
        hits.push((cx, ry, cw, *h, Hit::GameSetting(i)));
    }
    y += row_h + 10.0;
    // the buttons, sharing the width as their words do
    let kill = if g.armed { crate::i18n::trf("Sure? Ends {}", &[&(if g.focused_app.is_empty() { "it" } else { &g.focused_app })]) } else { "End the focused program".into() };
    let items = [("dangerous", kill, Hit::Kill), ("tune", "GPU settings (LACT)".to_string(), Hit::Lact), ("stadia_controller", "Steam".to_string(), Hit::Steam)];
    let natural: Vec<f32> = items.iter().map(|(_, t, _)| (18.0 + 6.0 + p.width_k(t, 13.0 * s, 5) / s + 32.0).max(96.0)).collect();
    let k = (pw - 20.0) / natural.iter().sum::<f32>();
    let mut bx = x0;
    for ((ic, t, hit), nat) in items.iter().zip(&natural) {
        let w = nat * k;
        Painter::pill(pm, bx * s, y * s, w * s, 40.0 * s, 10.0 * s, if v.hover == Some(*hit) { high } else { control });
        let tw = p.width_k(t, 13.0 * s, 5) / s;
        let cx = bx + (w - (18.0 + 6.0 + tw)) / 2.0;
        glyph(p, pm, ic, cx + 9.0, y + 20.0, 18.0, text, s);
        p.text_k(pm, t, (cx + 24.0) * s, (y + 20.0) * s, 13.0 * s, text, 5);
        hits.push((bx, y, w, 40.0, *hit));
        bx += w + 10.0;
    }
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

/// the days on a month's page: 42 from the Monday on or before its 1st (y, m 0-11, d), and its name
fn month_cells(offset: i32) -> (Vec<(i32, i32, i32)>, String, (i32, i32, i32)) {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (ty, tm, td) = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (tm.tm_year + 1900, tm.tm_mon, tm.tm_mday)
    };
    let mi = ty * 12 + tm + offset;
    let (y, m) = (mi.div_euclid(12), mi.rem_euclid(12));
    let dim = |y: i32, m: i32| { let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0; [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize] };
    // (the 1st's weekday, Monday 0: Zeller's way)
    let (yy, mm) = if m < 2 { (y - 1, m + 13) } else { (y, m + 1) };
    let h = (1 + 13 * (mm + 1) / 5 + yy + yy / 4 - yy / 100 + yy / 400) % 7; // 0 Saturday
    let start = (h + 5) % 7;
    let mut out = Vec::new();
    for i in 0..42 {
        let mut d = 1 - start + i;
        let (mut cy, mut cm) = (y, m);
        if d < 1 { cm -= 1; if cm < 0 { cm = 11; cy -= 1; } d += dim(cy, cm); }
        else if d > dim(y, m) { d -= dim(y, m); cm += 1; if cm > 11 { cm = 0; cy += 1; } }
        out.push((cy, cm, d));
    }
    (out, format!("{} {y}", crate::i18n::tr(MONTHS[m as usize])), (ty, tm, td))
}

fn calendar(p: &mut Painter, pm: &mut PixmapMut, top: f32, s: f32, pw: f32, v: &View, hits: &mut Vec<(f32, f32, f32, f32, Hit)>) {
    let text = p.colors.text;
    let accent = p.colors.accent;
    let sub = p.colors.m("on_surface_variant", (160, 160, 160), 1.0);
    let faint = alpha(text, 0.45);
    let container = p.colors.m("surface_container", (5, 5, 5), 1.0);
    let control = p.colors.m("surface_container_highest", (42, 42, 42), 1.0);
    let high = p.colors.m("surface_container_high", (26, 26, 26), 1.0);
    let x0 = PAD;
    // the time and how far the day and the year are
    Painter::pill(pm, x0 * s, top * s, 300.0 * s, 330.0 * s, 20.0 * s, container);
    let (hms, _, _) = crate::stats::clock_parts();
    let (cells, title, today) = month_cells(v.month);
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (wday, yday) = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        (tm.tm_wday as usize, tm.tm_yday as u32 + 1)
    };
    // (each card's content in from its corners as far as they need: Roundness)
    let lp = crate::draw::pad_in(20.0, 300.0, 330.0, 20.0);
    let (cx, mut cy) = (x0 + lp, top + lp);
    p.text_k(pm, crate::i18n::tr(DAYS[wday]), cx * s, (cy + 8.5) * s, 13.0 * s, sub, 0);
    cy += 17.0 + 2.0;
    // (12-hour when the bar's clock is: "8:33" with a small PM after it)
    let h12 = crate::settings::current()["bar"]["clock"]["hour12"].as_bool().unwrap_or(false);
    if h12 {
        let t = format!("{}:{:02}", if hms.0 % 12 == 0 { 12 } else { hms.0 % 12 }, hms.1);
        // (its digits fade as they change, the menu drawn each frame meanwhile)
        crate::digitfade::scoped(Some(crate::digitfade::HUB), || crate::digitfade::text_k(p, pm, 0, &t, (cx - 2.0) * s, (cy + 42.0) * s, 64.0 * s, text, 0));
        let tw = p.width_k(&t, 64.0 * s, 0) / s;
        // (sitting low, on the line of the big digits)
        p.text_k(pm, if hms.0 < 12 { "AM" } else { "PM" }, (cx - 2.0 + tw + 8.0) * s, (cy + 58.0) * s, 20.0 * s, sub, 0);
    } else {
        crate::digitfade::scoped(Some(crate::digitfade::HUB), || crate::digitfade::text_k(p, pm, 1, &format!("{:02}:{:02}", hms.0, hms.1), (cx - 2.0) * s, (cy + 42.0) * s, 64.0 * s, text, 0));
    }
    if crate::digitfade::moving() { v.motion.borrow_mut().moving = true; }
    cy += 84.0 + 2.0;
    p.text_k(pm, &format!("{} {} {}", today.2, crate::i18n::tr(MONTHS[today.1 as usize]), today.0), cx * s, (cy + 10.5) * s, 16.0 * s, text, 0);
    let leap = (today.0 % 4 == 0 && today.0 % 100 != 0) || today.0 % 400 == 0;
    let ydays = if leap { 366 } else { 365 };
    let dayf = (hms.0 * 3600 + hms.1 * 60 + hms.2) as f32 / 86400.0;
    let bars = [("Day", dayf, format!("{}%", (dayf * 100.0).round())), ("Year", yday as f32 / ydays as f32, format!("{yday} / {ydays}"))];
    let mut by = top + 330.0 - lp - 2.0 * (6.0 + 14.5 + 4.0 + 6.0) - 6.0;
    let iw = 300.0 - 2.0 * lp;
    for (label, val, note) in bars.iter() {
        by += 6.0 + 2.0;
        p.text_k(pm, label, cx * s, (by + 7.0) * s, 11.0 * s, sub, 0);
        let nw = p.width_k(note, 11.0 * s, 0) / s;
        p.text_k(pm, note, (cx + iw - nw) * s, (by + 7.0) * s, 11.0 * s, sub, 0);
        by += 14.5 + 4.0;
        Painter::pill(pm, cx * s, by * s, iw * s, 6.0 * s, 3.0 * s, control);
        Painter::pill(pm, cx * s, by * s, (iw * val).max(1.0) * s, 6.0 * s, 3.0 * s, accent);
        by += 6.0;
    }
    // the month
    let mx = x0 + 300.0 + 12.0;
    let mw = pw - 312.0;
    Painter::pill(pm, mx * s, top * s, mw * s, 330.0 * s, 20.0 * s, container);
    let mp = crate::draw::pad_in(20.0, mw, 330.0, 14.0);
    let (ix, iy, iw) = (mx + mp, top + mp, mw - 2.0 * mp);
    p.text_k(pm, &title, (ix + 6.0) * s, (iy + 17.0) * s, 16.0 * s, text, 5);
    for (k, (ic, hit)) in [("chevron_left", Hit::MonthPrev), ("chevron_right", Hit::MonthNext)].iter().enumerate() {
        let bx = ix + iw - 72.0 + k as f32 * 38.0;
        Painter::pill(pm, bx * s, iy * s, 34.0 * s, 34.0 * s, 10.0 * s, if v.hover == Some(*hit) { control } else { high });
        glyph(p, pm, ic, bx + 17.0, iy + 17.0, 20.0, text, s);
        hits.push((bx, iy, 34.0, 34.0, *hit));
    }
    let gy = iy + 34.0 + 6.0;
    let gh = 330.0 - 2.0 * mp - 34.0 - 6.0;
    let cw = (iw - 12.0) / 7.0;
    let head = 14.5;
    let rh = (gh - head - 6.0 * 2.0) / 6.0;
    for (i, l) in day_heads().iter().enumerate() {
        let px = fit_px(p, l, 11.0, cw - 2.0, s);
        let lw = p.width_k(l, px * s, 0) / s;
        p.text_k(pm, l, (ix + i as f32 * (cw + 2.0) + (cw - lw) / 2.0) * s, (gy + head / 2.0) * s, px * s, sub, 0);
    }
    for (i, (y, m, d)) in cells.iter().enumerate() {
        let (c, r) = (i % 7, i / 7);
        let (x, yy) = (ix + c as f32 * (cw + 2.0), gy + head + 2.0 + r as f32 * (rh + 2.0));
        let is_today = (*y, *m, *d) == today;
        let in_month = *m == cells[15].1;
        if is_today { Painter::pill(pm, x * s, yy * s, cw * s, rh * s, (rh / 2.0).min(12.0) * s, accent); }
        let t = d.to_string();
        let tw = p.width_k(&t, 13.0 * s, if is_today { 5 } else { 0 }) / s;
        p.text_k(pm, &t, (x + (cw - tw) / 2.0) * s, (yy + rh / 2.0) * s, 13.0 * s, if is_today { p.colors.m("on_primary", (0, 0, 0), 1.0) } else if in_month { text } else { faint }, if is_today { 5 } else { 0 });
    }
    // the weather: now, the next hours, the next days
    let wy = top + 330.0 + 10.0;
    Painter::pill(pm, x0 * s, wy * s, pw * s, 150.0 * s, 20.0 * s, container);
    let Some(w) = v.extra.weather else {
        let t = "Getting the weather…";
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
        let tw = p.width_k(&h.0, 10.0 * s, 0) / s;
        p.text_k(pm, &h.0, (mid_x - tw / 2.0) * s, (yy + 6.5) * s, 10.0 * s, sub, 0);
        yy += 13.0 + 4.0;
        glyph(p, pm, crate::desk::weather_icon(h.2, true), mid_x, yy + 11.0, 22.0, text, s);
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
