//! What every layout of Settings but the list at the side has in common (Islands: prefisl.rs; Index
//! cards, Cross and Terminal: preflooks.rs, prefterm.rs): the search box and what it finds, a part's
//! pages as tabs, the flat rows, and which layout is on.

use tiny_skia::PixmapMut;

use crate::draw::{lerp, mid as id, Painter, OUT_CUBIC};
use crate::cc::glyph_f;
use crate::prefs::{alpha, boxed, glyph_turn, Cat, Hit, Prefs};

/// a group's name: how far down its words' middle is and how tall it is, at a page's start and
/// after a row
pub fn heading(first: bool) -> (f32, f32) { if isl() { crate::prefisl::HEADING } else if term() { if first { (11.0, 24.0) } else { (31.0, 44.0) } } else if first { (8.0, 21.0) } else { (25.0, 38.0) } }
/// a group's name: small capitals here, a word as it's written on a piece of its own
pub fn head_words(p: &mut Painter, pm: &mut PixmapMut, t: &str, x: f32, mid: f32, w: f32, s: f32, col: tiny_skia::Color) {
    if term() { crate::prefterm::heading(p, pm, x, mid, w, t, col.alpha() / p.colors.m("on_surface_variant", (160, 160, 160), 1.0).alpha().max(0.01), s); }
    else if isl() { let t = p.fit(t, 13.0 * s, 3, w * s); p.text_k(pm, &t, x * s, mid * s, 13.0 * s, col, 3); } else { crate::cc::caps_px(p, pm, t, x, mid, w, 11.0, s, col); }
}
fn term() -> bool { crate::preflooks::now() == Some(crate::preflooks::Look::Term) }
/// a switch: how wide, how tall
pub const SWITCH: (f32, f32) = (48.0, 28.0);
/// the found settings' card: how wide, and at most how tall
pub const FOUND_W: f32 = 400.0;
const FOUND_H: f32 = 446.0;

type Hits = Vec<(f32, f32, f32, f32, Hit)>;

/// this window has its pages on top (a page in another menu's box never has)
/// (Islands has them there too: what's the same in both asks this, where they differ prefisl::on)
pub fn on(st: &Prefs) -> bool { st.guest.is_none() && look(&st.v) != "list" }
/// the dimmer words (Islands: brighter the less there is behind them)
pub fn dim(c: &crate::palette::Colors) -> tiny_skia::Color {
    let sub = c.m("on_surface_variant", (160, 160, 160), 1.0);
    if isl() || crate::prefisl::behind() { crate::prefisl::dim(sub, c.text) } else { sub }
}
/// how the window is laid out: Islands unless another was picked
pub fn look(v: &serde_json::Value) -> &str {
    // (one that isn't there any more, Three panels or Pages on top: Islands)
    match v["menus"]["settingsLook"].as_str() { Some(l @ ("cards" | "list" | "terminal" | "cross")) => l, _ => "islands" }
}

thread_local! { static DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; static ISL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// this page is being drawn with its pages on top: its buttons, headings and picture are that
/// look's (kept while what's given back lives)
pub fn drawing(on: bool, isl: bool) -> Drawing { Drawing(DRAWN.with(|d| d.replace(on)), ISL.with(|d| d.replace(isl))) }
/// this page is being drawn as islands
pub fn isl() -> bool { ISL.with(|d| d.get()) }
pub fn drawn() -> bool { DRAWN.with(|d| d.get()) }
pub struct Drawing(bool, bool);
impl Drop for Drawing { fn drop(&mut self) { DRAWN.with(|d| d.set(self.0)); ISL.with(|d| d.set(self.1)); } }

/// a card on a page (a list's row, a box that says something): the look's one fill, a step above the
/// window; `list` in the list's look
pub fn card(p: &Painter, list: tiny_skia::Color) -> tiny_skia::Color { if isl() { tiny_skia::Color::TRANSPARENT } else if drawn() { p.colors.m("surface_container", (20, 20, 20), 1.0) } else { seen(list) } }
/// a heading that is a whole sentence: said as it's written (a screen's name, make and size isn't one)
pub fn sentence(t: &str) -> bool { t.ends_with('.') || (t.chars().count() > 48 && !t.contains('·')) }
/// a card that's the same in the list's look and with the pages on top; Islands has it straight on
/// the piece it's in (no box in a box)
pub fn plain(list: tiny_skia::Color) -> tiny_skia::Color { if isl() { tiny_skia::Color::TRANSPARENT } else { seen(list) } }
/// the list's cards over the forest: as solid as you set them
fn seen(c: tiny_skia::Color) -> tiny_skia::Color { if crate::prefisl::behind() && !drawn() { alpha(c, c.alpha() * crate::prefisl::set_solid()) } else { c } }
/// a card's outline, where it's drawn at all
pub fn edge(ow: f32) -> f32 { if isl() { 0.0 } else { ow } }
/// a plain button: a step under what's lit, where that still shows on the window (Paper, Manga and
/// Cyberpunk have it the window's own shade: the brighter one there)
pub fn button_fill(p: &Painter) -> tiny_skia::Color {
    let c = &p.colors;
    let light = |c: tiny_skia::Color| 0.3 * c.red() + 0.59 * c.green() + 0.11 * c.blue();
    let high = c.m("surface_container_high", (26, 26, 26), 1.0);
    if (light(high) - light(c.m("surface", (19, 19, 19), 1.0))).abs() >= 0.05 { high } else { c.m("surface_container_highest", (42, 42, 42), 1.0) }
}
/// a list's own switch, its right end at `right`: as the rows' are
pub fn switch(p: &mut Painter, pm: &mut PixmapMut, right: f32, mid: f32, on: bool, s: f32) {
    let c = &p.colors;
    let (accent, on_accent, highest, sub, text) = (c.accent, c.m("on_primary", (0, 0, 0), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0), dim(c), c.text);
    let (w, h) = SWITCH;
    let x = right - w;
    boxed(pm, x, mid - h / 2.0, w, h, h / 2.0, if on { accent } else { highest }, if on { 0.0 } else { 2.0 }, alpha(text, 0.45), s);
    let (d, cx) = if on { (22.0, right - h / 2.0) } else { (14.0, x + h / 2.0) };
    Painter::pill(pm, (cx - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if on { on_accent } else { sub });
    if on { glyph_f(p, pm, "check", cx, mid, 16.0, accent, s, false); }
}
/// how far in from a page's edge its small words start: at the edge itself here, as the headings do
pub fn in_() -> f32 { if drawn() { 0.0 } else { 6.0 } }


/// which pages have a tab when they don't all fit: as many as do from the first on, the open one
/// always among them, and the rest go into "More". `each`: their widths, `gap` between two, `more`:
/// what "More" takes with its own gap
pub fn fit(each: &[f32], open: usize, room: f32, gap: f32, more: f32) -> Vec<usize> {
    let wide = |l: &[usize]| l.iter().map(|k| each[*k]).sum::<f32>() + gap * l.len().saturating_sub(1) as f32;
    let all: Vec<usize> = (0..each.len()).collect();
    if wide(&all) <= room { return all; }
    let room = room - more;
    let mut l: Vec<usize> = Vec::new();
    for k in all { l.push(k); if wide(&l) > room { l.pop(); break; } }
    if open < each.len() && !l.contains(&open) {
        l.push(open);
        while l.len() > 1 && wide(&l) > room { l.remove(l.len() - 2); }
    }
    l
}

/// "Monolith 8.2.0", read once
pub fn version() -> String {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let v = V.get_or_init(|| std::fs::read_to_string(crate::helper::shell_dir().map(|d| d.join("../version.txt")).unwrap_or_default()).unwrap_or_default().trim().to_string());
    crate::i18n::trf("Monolith {}", &[v])
}



/// the search's box, `at` (x, y, width, height)
pub fn find_box(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &mut Prefs, at: (f32, f32, f32, f32), container: tiny_skia::Color, hits: &mut Hits) {
    let (fx, fy, find_w, fh) = at;
    let c = &p.colors;
    let (text, sub, accent, hair) = (c.text, dim(c), c.accent, c.hair);
    let (ow, oc) = crate::draw::outline(text, accent);
    let (ow, oc) = if ow > 0.0 { (ow, oc) } else { (1.0, hair) };
    let fk = st.motion.to(id("findf", 0), st.searching as u8 as f32, 160.0, OUT_CUBIC);
    boxed(pm, fx, fy, find_w, fh, 10.0, container, ow + (2.0f32.max(ow) - ow) * fk, lerp(oc, accent, fk), s);
    let tk = st.motion.to(id("findx", 0), (!st.query.is_empty()) as u8 as f32, 200.0, OUT_CUBIC);
    glyph_f(p, pm, "search", fx + 21.0, fy + fh / 2.0, 16.0, lerp(sub, accent, fk), s, false);
    let tid = id("typed-find", 0);
    let shown = crate::typed::fit_end(p, &st.query, 13.0 * s, (find_w - 38.0 - 34.0) * s);
    let end = p.typed(pm, tid, &shown, (fx + 38.0) * s, (fy + fh / 2.0) * s, 13.0 * s, text, 0) / s;
    let ha = crate::typed::hint(tid, st.query.is_empty());
    if ha > 0.01 { let t = p.fit("Search settings", 13.0 * s, 0, (find_w - 48.0) * s); p.text_k(pm, &t, (fx + 38.0) * s, (fy + fh / 2.0) * s, 13.0 * s, crate::typed::faded(sub, ha), 0); }
    if st.searching { Painter::pill(pm, (end + 1.0 - ha) * s, (fy + 10.0) * s, 1.5 * s, 18.0 * s, 0.0, accent); }
    if tk > 0.01 {
        let (ix, iy) = (fx + find_w - 19.0, fy + fh / 2.0);
        glyph_turn(p, pm, "close", ix, iy, 17.0, alpha(sub, tk), s, false, -90.0 * (1.0 - tk), 0.5 + 0.5 * tk);
        hits.push((ix - 15.0, iy - 15.0, 30.0, 30.0, Hit::FindClear));
    }
    hits.push((fx, fy, find_w, fh, Hit::Search));
}

/// a part's pages as tabs, `at` (left, width, top, height), in `room`; those that don't fit are in a
/// list under "More"
#[allow(clippy::too_many_arguments)]
pub fn tabs(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &mut Prefs, cat: &'static Cat, ci: usize, at: (f32, f32, f32, f32), room: f32, hits: &mut Hits, over: &mut Hits) {
    let (px, pw, ty, th) = at;
    let c = &p.colors;
    let (text, sub, accent, hair, high) = (c.text, dim(c), c.accent, c.hair, c.m("surface_container_high", (26, 26, 26), 1.0));
    let solid = { let mut f = c.frame(); f.set_alpha(1.0); f };
    // (as wide as in the open one's weight, so picking another moves none)
    let each: Vec<f32> = cat.tabs.iter().map(|t| p.width_k(t.1, 13.0 * s, 3) / s).collect();
    let open = cat.tabs.iter().position(|t| t.0 == st.tab).unwrap_or(0);
    let gap = 26.0;
    let more_w = p.width_k("More", 13.0 * s, 5) / s + 20.0;
    let l = fit(&each, open, room, gap, more_w + gap);
    let mut x = px;
    let mut under = (px, each.get(open).copied().unwrap_or(0.0));
    for k in &l {
        let t = &cat.tabs[*k];
        let is = *k == open;
        let hk = st.motion.to(id("rlth", ci * 64 + k), (!is && st.hover == Some(Hit::Tab(t.0))) as u8 as f32, 160.0, OUT_CUBIC);
        let off = if is { 0.0 } else { (each[*k] - p.width_k(t.1, 13.0 * s, 0) / s) / 2.0 };
        p.text_k(pm, t.1, (x + off) * s, (ty + th / 2.0) * s, 13.0 * s, if is { text } else { lerp(sub, text, hk) }, if is { 3 } else { 0 });
        if is { under = (x, each[*k]); }
        hits.push((x - gap / 2.0, ty, each[*k] + gap, th, Hit::Tab(t.0)));
        x += each[*k] + gap;
    }
    // (the line under the open one: glides within a part, there at once in another)
    let (ux, uw) = (st.motion.to(id("rlux", ci), under.0, 300.0, OUT_CUBIC), st.motion.to(id("rluw", ci), under.1, 300.0, OUT_CUBIC));
    Painter::pill(pm, ux * s, (ty + th - 2.0) * s, uw * s, 3.0 * s, 1.5 * s, accent);
    let rest: Vec<usize> = (0..cat.tabs.len()).filter(|k| !l.contains(k)).collect();
    let more_x = x;
    if rest.is_empty() { st.more_tabs = false; } else {
        let hot = st.more_tabs || st.hover == Some(Hit::MoreTabs);
        let hk = st.motion.to(id("rlmh", 0), hot as u8 as f32, 160.0, OUT_CUBIC);
        let e = p.text_k(pm, "More", x * s, (ty + th / 2.0) * s, 13.0 * s, lerp(sub, text, hk), 0) / s;
        let rot = st.motion.to(id("rlmr", 0), if st.more_tabs { 180.0 } else { 0.0 }, 200.0, OUT_CUBIC);
        glyph_turn(p, pm, "expand_more", e + 11.0, ty + th / 2.0, 17.0, lerp(sub, text, hk), s, false, rot, 1.0);
        hits.push((x - gap / 2.0, ty, more_w + gap, th, Hit::MoreTabs));
    }

    // the pages that didn't fit, as a list under "More"
    let mk = st.motion.to(id("rlmo", 0), st.more_tabs as u8 as f32, 180.0, OUT_CUBIC);
    if mk > 0.01 && !rest.is_empty() {
        let lw = rest.iter().map(|k| each[*k]).fold(120.0, f32::max) + 40.0;
        let lh = rest.len() as f32 * 38.0 + 12.0;
        let (lx, ly) = (more_x.min(px + pw - lw), ty + th + 6.0);
        let hover = st.hover.clone();
        hung(pm, (lx, ly, lw, lh), mk, solid, hair, s, |t| {
            for (n, k) in rest.iter().enumerate() {
                let tab = &cat.tabs[*k];
                let y = 6.0 + n as f32 * 38.0;
                if hover == Some(Hit::Tab(tab.0)) { Painter::pill(t, 6.0 * s, y * s, (lw - 12.0) * s, 36.0 * s, 10.0 * s, high); }
                p.text_k(t, tab.1, 18.0 * s, (y + 18.0) * s, 13.0 * s, text, 0);
            }
        });
        if st.more_tabs { for (n, k) in rest.iter().enumerate() { over.push((lx + 6.0, ly + 6.0 + n as f32 * 38.0, lw - 12.0, 38.0, Hit::Tab(cat.tabs[*k].0))); } }
    }
}

/// what the search found, in a card under its box: `at` its right end, the box's foot, the window's height
pub fn found(p: &mut Painter, pm: &mut PixmapMut, s: f32, st: &mut Prefs, cats: &'static [Cat], at: (f32, f32, f32), over: &mut Hits) {
    let (right, foot, hl) = at;
    let c = &p.colors;
    let (text, sub, hair, high) = (c.text, dim(c), c.hair, c.m("surface_container_high", (26, 26, 26), 1.0));
    let solid = { let mut f = c.frame(); f.set_alpha(1.0); f };
    // what the search found, under its box
    let find = st.searching && !st.query.trim().is_empty();
    let fo = st.motion.to(id("rlfo", 0), find as u8 as f32, 180.0, OUT_CUBIC);
    if fo > 0.01 {
        let n = st.results.len();
        let full = if n == 0 { 52.0 } else { n as f32 * 48.0 + 10.0 };
        let lh = full.min(FOUND_H).min(hl - foot - 24.0);
        let (lx, ly) = (right - FOUND_W, foot + 6.0);
        st.max_res = (full - lh).max(0.0);
        if let Some(k) = st.res_show.take() { st.res_scroll = crate::prefs::reveal_to(k as f32 * 48.0, 58.0, st.res_scroll, lh); }
        st.res_scroll = st.res_scroll.min(st.max_res);
        if (st.res_glide.to - st.res_scroll).abs() > 0.01 { st.res_glide.go(st.res_scroll, false); }
        let now = st.res_glide.now();
        if st.res_glide.moving() { st.motion.moving = true; }
        let (hover, results) = (st.hover.clone(), st.results.clone());
        hung(pm, (lx, ly, FOUND_W, lh), fo, solid, hair, s, |t| {
            if results.is_empty() { let w = "Nothing found"; let tw = p.width(w, 13.0 * s) / s; p.text_k(t, w, (FOUND_W - tw) / 2.0 * s, 26.0 * s, 13.0 * s, sub, 0); }
            let cut = crate::draw::Outside::keep(t, 5.0 * s, (lh - 5.0) * s);
            for (i, (tab, title, wher)) in results.iter().enumerate() {
                let y = 6.0 + i as f32 * 48.0 - now;
                if y + 46.0 < 0.0 || y > lh { continue; }
                if hover == Some(Hit::Result(i)) { Painter::pill(t, 6.0 * s, y * s, (FOUND_W - 12.0) * s, 46.0 * s, 10.0 * s, high); }
                glyph_f(p, t, cats.iter().find(|c| c.tabs.iter().any(|x| x.0 == *tab)).map_or("tune", |c| c.icon), 27.0, y + 23.0, 19.0, sub, s, false);
                let room = (FOUND_W - 48.0 - 18.0) * s;
                let a = p.fit(title, 13.0 * s, 5, room);
                p.text_k(t, &a, 48.0 * s, (y + 16.0) * s, 13.0 * s, text, 5);
                let b = p.fit(wher, 11.0 * s, 0, room);
                p.text_k(t, &b, 48.0 * s, (y + 32.0) * s, 11.0 * s, sub, 0);
            }
            cut.back(t, 0.0, FOUND_W * s);
            // (more than fit: a thin bar for where it's scrolled to)
            if full > lh { let bh = (lh - 12.0) * lh / full; Painter::pill(t, (FOUND_W - 6.0) * s, (6.0 + (lh - 12.0 - bh) * now / (full - lh)) * s, 3.0 * s, bh * s, 1.5 * s, alpha(text, 0.35)); }
        });
        if find {
            for i in 0..n {
                let (a, b) = ((ly + 6.0 + i as f32 * 48.0 - now).max(ly), (ly + 52.0 + i as f32 * 48.0 - now).min(ly + lh));
                if b > a { over.push((lx + 6.0, a, FOUND_W - 12.0, b - a, Hit::Result(i))); }
            }
            // (the card itself: a press between two of them does nothing to the page under it)
            over.push((lx, ly, FOUND_W, lh, Hit::Set("noop", "")));
        }
    }
}

/// a card hanging under something (px, logical box), drawn in a picture of its own and faded in
fn hung(pm: &mut PixmapMut, at: (f32, f32, f32, f32), k: f32, fill: tiny_skia::Color, line: tiny_skia::Color, s: f32, draw: impl FnOnce(&mut PixmapMut)) {
    let (x, y, w, h) = at;
    let Some(mut tmp) = tiny_skia::Pixmap::new(((w * s).ceil() as u32).max(1), ((h * s).ceil() as u32).max(1)) else { return };
    let mut t = tmp.as_mut();
    crate::prefs::list_card(&mut t, w, h, fill, line, s);
    draw(&mut t);
    pm.draw_pixmap((x * s).round() as i32, ((y - 6.0 * (1.0 - k)) * s).round() as i32, tmp.as_ref(), &tiny_skia::PixmapPaint { opacity: k.clamp(0.0, 1.0), ..Default::default() }, tiny_skia::Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LOOK=list|rail|islands… LOOK_OUT=<folder> [LOOK_TABS=a,b] [LOOK_SCROLL=1] … --ignored settings_look_pictures :
    /// every page of Settings as a picture, to compare a look before and after a change
    #[test]
    #[ignore]
    fn settings_look_pictures() {
        let (Ok(look), Ok(dir)) = (std::env::var("LOOK"), std::env::var("LOOK_OUT")) else { return };
        let only: Vec<String> = std::env::var("LOOK_TABS").map(|t| t.split(',').map(String::from).collect()).unwrap_or_default();
        let s: f32 = std::env::var("LOOK_S").ok().and_then(|x| x.parse().ok()).unwrap_or(1.0);
        let mut p = crate::draw::Painter::new();
        let (w, h) = ((crate::prefs::W as f32 * s) as u32, (crate::prefs::H as f32 * s) as u32);
        for cat in crate::prefs_data::CATS { for t in cat.tabs {
            if !only.is_empty() && !only.iter().any(|o| o == t.0) { continue; }
            let mut st = Prefs::new(t.0);
            st.v["menus"]["settingsLook"] = serde_json::json!(look);
            // (LOOK_MENUS: more of the menus' settings, as JSON)
            if let Some(m) = std::env::var("LOOK_MENUS").ok().and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok()) { for (k, x) in m.as_object().unwrap() { st.v["menus"][k] = x.clone(); } }
            // (the rows this look has: some are only there in one)
            st.again();
            st.motion.instant = true;
            let mut buf = vec![0u8; (w * h * 4) as usize];
            for _ in 0..4 { crate::prefs::paint(&mut p, &mut buf, w, h, s, 1.0, &mut st); std::thread::sleep(std::time::Duration::from_millis(if only.is_empty() { 60 } else { 150 })); }
            if std::env::var_os("LOOK_SCROLL").is_some() { st.scroll = std::env::var("LOOK_SCROLL").ok().and_then(|x| x.parse::<f32>().ok()).filter(|x| *x > 1.0).map_or(st.max_scroll, |x| x.min(st.max_scroll)); st.pending_scroll = true; for _ in 0..2 { crate::prefs::paint(&mut p, &mut buf, w, h, s, 1.0, &mut st); } }
            // (the screen's order of colours: a picture file's is the other way round)
            for q in buf.chunks_exact_mut(4) { q.swap(0, 2); }
            tiny_skia::PixmapRef::from_bytes(&buf, w, h).unwrap().to_owned().save_png(format!("{dir}/{}.png", t.0)).unwrap();
        } }
    }

    /// a layout that isn't there any more is Islands, and every one there is can have the forest
    /// and the desert behind it, with what moves in their sky
    #[test]
    fn every_layout_has_the_drawings_and_the_old_ones_are_islands() {
        for (l, _) in crate::preflooks::LOOKS { let crate::prefs::Lit::S(l) = l else { panic!() }; assert_eq!(look(&serde_json::json!({ "menus": { "settingsLook": l } })), *l); }
        for old in ["panels", "rail", "", "something"] { assert_eq!(look(&serde_json::json!({ "menus": { "settingsLook": old } })), "islands"); }
        assert_eq!(look(&serde_json::Value::Null), "islands");
        let mut p = Painter::new();
        let (w, h) = (crate::prefs::W, crate::prefs::H);
        for (l, _) in crate::preflooks::LOOKS { let crate::prefs::Lit::S(l) = l else { panic!() }; for (back, sky) in [("forest", "rain"), ("desert", "stars")] {
            let mut st = Prefs::new("general");
            st.v["menus"] = serde_json::json!({ "settingsLook": l, "islandBack": back, "lookBack": back, "forestSky": sky, "desertSky": sky });
            st.again();
            st.motion.instant = true;
            assert!(crate::prefisl::scenic(&st) && crate::prefisl::mine(&st.v).sky != crate::sky::Mode::Still, "{l}");
            let mut one = vec![0u8; (w * h * 4) as usize];
            crate::prefs::paint(&mut p, &mut one, w, h, 1.0, 1.0, &mut st);
            // (its page over nothing, as the moving sky needs it: there's a hole in it to see it through)
            let mut two = vec![0u8; one.len()];
            let mut sky = crate::sky::Sky::default();
            sky.rest(&one, w as usize, |c| { crate::prefs::paint(&mut p, c, w, h, 1.0, 1.0, &mut st); two.copy_from_slice(c); });
            let open = two.chunks_exact(4).filter(|q| q[3] < 250).count();
            assert!(open > (w * h / 50) as usize, "{l} {back}: {open} px of the sky are to be seen");
            assert!(sky.on(), "{l}");
        } }
    }

    #[test]
    fn every_page_has_a_tab_or_is_under_more() {
        // (room for all: all of them, in order)
        assert_eq!(fit(&[50.0, 60.0, 70.0], 0, 400.0, 26.0, 80.0), vec![0, 1, 2]);
        // (not: as many as fit beside "More")
        let twelve = [100.0; 12];
        let l = fit(&twelve, 0, 760.0, 26.0, 80.0);
        assert_eq!(l, vec![0, 1, 2, 3, 4]);
        // (the open one is always in the row, and it still fits)
        for open in 0..12 {
            let l = fit(&twelve, open, 760.0, 26.0, 80.0);
            assert!(l.contains(&open), "{open}");
            assert!(l.iter().map(|k| twelve[*k]).sum::<f32>() + 26.0 * (l.len() - 1) as f32 <= 680.0);
            assert!(l.windows(2).all(|w| w[0] < w[1]), "in order");
        }
        // (one longer than the row itself: still there)
        assert_eq!(fit(&[900.0, 900.0], 1, 300.0, 26.0, 80.0), vec![1]);
    }


    #[test]
    fn groups_have_a_name_here_and_a_line_in_the_list() {
        use crate::prefs::{with_lines, Ctl, Row};
        let row = |ctl: Ctl| -> &'static Row { crate::prefs::intern_row(Row { page: "General", key: "", def: crate::prefs::Lit::Null, icon: "", title: if matches!(ctl, Ctl::Info) { "a" } else { "" }, desc: "", ctl, show: crate::prefs::Show::Always }) };
        let said = |l: Vec<&'static Row>| -> Vec<&'static str> { with_lines(l).iter().map(|r| if let Ctl::Custom(k) = r.ctl { k } else { "row" }).collect() };
        let (info, line, one, two, name) = (row(Ctl::Info), row(Ctl::Custom("line")), row(Ctl::Custom("line:One")), row(Ctl::Custom("line:Two")), row(Ctl::Custom("name:First")));
        // (a group none of whose rows are here gives its line's name to the next one; a line has no name of its own)
        assert_eq!(said(vec![name, info, one, two, info, line, info]), ["name:First", "row", "line:Two", "row", "line", "row"]);
        // (a name above everything is no reason for a line)
        assert_eq!(said(vec![name, one, info, two]), ["name:First", "row"]);
        // (each name is in the words there are to translate)
        let en: serde_json::Value = serde_json::from_str(include_str!("../../../shell/i18n/en.json")).unwrap();
        for (page, l) in crate::prefs_order::ORDER { for o in *l {
            if let Some(t) = o.strip_prefix("--- ").or_else(|| o.strip_prefix('+')) { assert!(en[t].is_string(), "{page}: {t}"); }
        } }
    }
}
