//! Settings with its pages on top (Appearance → Settings window): a slim floating rail with an icon
//! for each part, and over the page the part's name, the search and its pages as tabs. The list
//! down the side (prefs.rs) stays the one a new install has. Only where things sit differs: the
//! same parts, pages, rows, and every way in.

use tiny_skia::PixmapMut;

use crate::draw::{lerp, mid as id, Painter, OUT_BACK, OUT_CUBIC};
use crate::cc::glyph_f;
use crate::prefs::{alpha, boxed, glyph_turn, Cat, Hit, Prefs};

/// the rail: this far in from the window's side, this wide
pub const X: f32 = 10.0;
pub const W: f32 = 58.0;
/// everything left of here is the rail's
pub const EDGE: f32 = X + W;
/// a part's button, and the step from one to the next
const BTN: (f32, f32) = (42.0, 30.0);
const STEP: f32 = 32.0;
/// a gap between two groups of parts, with its little line in the middle
const GAP: f32 = 16.0;
/// the page: under the tabs' line
pub const PAGE_TOP: f32 = 106.0;
/// a page's first part, this far under it (a row, which has room of its own above: less)
pub const LEAD: (f32, f32) = (18.0, 8.0);
/// a group's name: how far down its words' middle is and how tall it is, at a page's start and
/// after a row
pub fn heading(first: bool) -> (f32, f32) { if first { (8.0, 21.0) } else { (25.0, 38.0) } }
/// a switch: how wide, how tall
pub const SWITCH: (f32, f32) = (48.0, 28.0);
/// the found settings' card: how wide, and at most how tall
pub const FOUND_W: f32 = 400.0;
const FOUND_H: f32 = 446.0;

type Hits = Vec<(f32, f32, f32, f32, Hit)>;

/// this window has its pages on top (a page in another menu's box never has)
pub fn on(st: &Prefs) -> bool { st.guest.is_none() && crate::prefs::get(&st.v, "menus.settingsLook").as_str() == Some("rail") }

thread_local! { static DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// this page is being drawn with its pages on top: its buttons, headings and picture are that
/// look's (kept while what's given back lives)
pub fn drawing(on: bool) -> Drawing { Drawing(DRAWN.with(|d| d.replace(on))) }
pub fn drawn() -> bool { DRAWN.with(|d| d.get()) }
pub struct Drawing(bool);
impl Drop for Drawing { fn drop(&mut self) { DRAWN.with(|d| d.set(self.0)); } }

/// a card on a page (a list's row, a box that says something): the look's one fill, a step above the
/// window; `list` in the list's look
pub fn card(p: &Painter, list: tiny_skia::Color) -> tiny_skia::Color { if drawn() { p.colors.m("surface_container", (20, 20, 20), 1.0) } else { list } }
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
    let (accent, on_accent, highest, sub, text) = (c.accent, c.m("on_primary", (0, 0, 0), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0), c.m("on_surface_variant", (160, 160, 160), 1.0), c.text);
    let (w, h) = SWITCH;
    let x = right - w;
    boxed(pm, x, mid - h / 2.0, w, h, h / 2.0, if on { accent } else { highest }, if on { 0.0 } else { 2.0 }, alpha(text, 0.45), s);
    let (d, cx) = if on { (22.0, right - h / 2.0) } else { (14.0, x + h / 2.0) };
    Painter::pill(pm, (cx - d / 2.0) * s, (mid - d / 2.0) * s, d * s, d * s, d / 2.0 * s, if on { on_accent } else { sub });
    if on { glyph_f(p, pm, "check", cx, mid, 16.0, accent, s, false); }
}
/// how far in from a page's edge its small words start: at the edge itself here, as the headings do
pub fn in_() -> f32 { if drawn() { 0.0 } else { 6.0 } }

/// the page's column in a window this wide: its left and width. 900 at most, in the middle of what
/// the rail leaves
pub fn column(wl: f32) -> (f32, f32) {
    let (a, b) = (EDGE + 24.0, wl - 28.0);
    let w = (b - a).min(900.0).max(200.0);
    (a + (b - a - w) / 2.0, w)
}

/// where the rail's parts scroll: from under your picture to its rounded foot
fn span(hl: f32, wm: f32) -> (f32, f32) { (wm + 10.0 + 32.0 + 8.0, hl - wm - 8.0) }

/// each part's top in the rail, from the first's, and how tall they all are
fn seats(gaps: &[bool]) -> (Vec<f32>, f32) {
    let mut y = 0.0;
    let mut out = Vec::with_capacity(gaps.len());
    for (k, g) in gaps.iter().enumerate() {
        if *g && k > 0 { y += GAP; }
        out.push(y);
        y += STEP;
    }
    (out, (y - (STEP - BTN.1)).max(0.0))
}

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

/// the rail's panel, drawn once with the window's own background
pub fn panel(p: &Painter, pm: &mut PixmapMut, wl: f32, hl: f32, wm: f32, s: f32) {
    // (its rows have no boxes of their own: on a see-through window (Liquid Glass, Transparency)
    // they get a soft backing, as much as the window itself lacks, or a white widget behind
    // it went right through the words. A solid window has none)
    let lack = (0.62 - p.colors.frame().alpha()).max(0.0);
    if lack > 0.01 {
        let mut f = p.colors.m("surface", (19, 19, 19), 1.0);
        f.set_alpha(lack);
        let r = crate::draw::drawn_corner(20.0, wl, hl);
        crate::draw::exact(|| Painter::pill_plain(pm, 2.0 * s, 2.0 * s, (wl - 4.0) * s, (hl - 4.0) * s, r * s, f));
    }
    let (ow, oc) = crate::draw::outline(p.colors.text, p.colors.accent);
    crate::draw::capped(crate::draw::theme_corner(56.0, 6.0) * s, || boxed(pm, X, wm, W, hl - 2.0 * wm, 18.0, p.colors.m("surface_container", (20, 20, 20), 1.0), ow, oc, s));
}

/// the rail: your picture, then a button for each part. Gives back where its parts scroll
pub fn rail(p: &mut Painter, pm: &mut PixmapMut, hl: f32, wm: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], hits: &mut Hits) -> (f32, f32) {
    let c = &p.colors;
    let (text, sub, accent, hair) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent, c.hair);
    let (on_accent, highest) = (c.m("on_primary", (0, 0, 0), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0));
    let cx = X + W / 2.0;
    let sc = st.motion.to(id("rlme", 0), if st.hover == Some(Hit::Me) { 1.08 } else { 1.0 }, 260.0, OUT_BACK);
    crate::pages::avatar(p, pm, cx, wm + 26.0, 32.0 * sc, s);
    hits.push((cx - 20.0, wm + 6.0, 40.0, 40.0, Hit::Me));

    let (top, bottom) = span(hl, wm);
    let gaps: Vec<bool> = cats.iter().map(|c| c.gap).collect();
    let (seat, tall) = seats(&gaps);
    let cur = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab));
    st.max_side = (tall - (bottom - top)).max(0.0);
    st.side_scroll = st.side_scroll.min(st.max_side);
    // (a short window: the open part always in sight when it changes)
    if let Some(at) = cur.filter(|c| st.rail_at != Some(*c)).and_then(|c| seat.get(c)) {
        st.rail_at = cur;
        if *at < st.side_scroll { st.side_scroll = *at; } else if at + BTN.1 > st.side_scroll + bottom - top { st.side_scroll = (at + BTN.1 - (bottom - top)).min(st.max_side); }
    }
    if (st.side_glide.to - st.side_scroll).abs() > 0.01 { st.side_glide.go(st.side_scroll, false); }
    let now = st.side_glide.now();
    if st.side_glide.moving() { st.motion.moving = true; }
    let cut = (st.max_side > 0.0).then(|| crate::draw::Outside::keep(pm, top * s, bottom * s));
    let x = cx - BTN.0 / 2.0;
    // (the open part's button glides to the one picked)
    if let Some(at) = cur.and_then(|c| seat.get(c)) {
        let y = top - now + st.motion.to(id("rlon", 0), *at, 260.0, OUT_CUBIC);
        Painter::pill(pm, x * s, y * s, BTN.0 * s, BTN.1 * s, 10.0 * s, accent);
    }
    for (k, cat) in cats.iter().enumerate() {
        let y = top - now + seat[k];
        if y + BTN.1 < top - GAP || y > bottom { continue; }
        if cat.gap && k > 0 { crate::draw::divider(pm, (cx - 12.0) * s, (y - GAP / 2.0 - 1.0) * s, 24.0 * s, s, lerp(hair, sub, 0.35)); }
        let hit = Hit::Cat(k);
        let is = cur == Some(k);
        let hk = st.motion.to(id("rlh", k), (!is && st.hover.as_ref() == Some(&hit)) as u8 as f32, 160.0, OUT_CUBIC);
        let ck = st.motion.to(id("rlc", k), is as u8 as f32, 220.0, OUT_CUBIC);
        if hk > 0.003 { Painter::pill(pm, x * s, y * s, BTN.0 * s, BTN.1 * s, 10.0 * s, alpha(highest, hk)); }
        let sz = st.motion.to(id("rls", k), if st.pressed.as_ref() == Some(&hit) { 0.88 } else { 1.0 }, 200.0, OUT_BACK);
        glyph_f(p, pm, cat.icon, cx, y + BTN.1 / 2.0, 18.0 * sz, lerp(lerp(sub, text, hk), on_accent, ck), s, is);
        hits.push((x, y, BTN.0, STEP, hit));
    }
    if let Some(c) = cut { c.back(pm, 0.0, EDGE * s); }
    (top, bottom)
}

/// what's over the page: the open part's name, the search, its pages as tabs, and what hangs from
/// them (the found settings, the pages under "More", a part's name beside the rail). Drawn after
/// the page; its hits come before every other
#[allow(clippy::too_many_arguments)]
pub fn top(p: &mut Painter, pm: &mut PixmapMut, wl: f32, hl: f32, s: f32, st: &mut Prefs, cats: &'static [Cat], rail: (f32, f32)) -> Hits {
    let mut hits: Hits = Vec::new();
    let c = &p.colors;
    let (text, sub, accent, hair) = (c.text, c.m("on_surface_variant", (160, 160, 160), 1.0), c.accent, c.hair);
    let (container, high, highest, frame) = (c.m("surface_container", (20, 20, 20), 1.0), c.m("surface_container_high", (26, 26, 26), 1.0), c.m("surface_container_highest", (42, 42, 42), 1.0), c.frame());
    let solid = { let mut f = frame; f.set_alpha(1.0); f };
    let (ow, oc) = crate::draw::outline(text, accent);
    let (ow, oc) = if ow > 0.0 { (ow, oc) } else { (1.0, hair) };
    let (px, pw) = column(wl);
    let ci = cats.iter().position(|c| c.tabs.iter().any(|t| t.0 == st.tab)).unwrap_or(0);
    let cat = &cats[ci];

    // the part: its icon, its name and what it's about
    let find_w = 260.0f32.min(pw * 0.4);
    let pop = st.motion.arrive(id("rlcat", ci), 0.0, 1.0, 0.0, 320.0, OUT_CUBIC);
    if st.rail_cat != Some(ci) { st.motion.set(id("rlcat", ci), 0.0); st.rail_cat = Some(ci); st.motion.moving = true; }
    Painter::pill(pm, px * s, 15.0 * s, 38.0 * s, 38.0 * s, 10.0 * s, high);
    glyph_f(p, pm, cat.icon, px + 19.0, 34.0, 20.0, text, s, false);
    let tx = px + 50.0 + 10.0 * (1.0 - pop);
    let room = (pw - find_w - 50.0 - 20.0) * s;
    let t = p.fit(cat.title, 18.0 * s, 3, room);
    p.text_k(pm, &t, tx * s, 25.0 * s, 18.0 * s, alpha(text, pop), 3);
    let t = p.fit(cat.desc, 12.0 * s, 0, room);
    p.text_k(pm, &t, tx * s, 45.0 * s, 12.0 * s, alpha(sub, pop), 0);

    // the search
    let (fx, fy, fh) = (px + pw - find_w, 15.0, 38.0);
    {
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

    // its pages, the version at the row's end
    let (ty, th) = (62.0, 42.0);
    let ver = version();
    let vw = p.width_k(&ver, 12.0 * s, 0) / s;
    p.text_k(pm, &ver, (px + pw - vw) * s, (ty + th / 2.0) * s, 12.0 * s, sub, 0);
    Painter::pill_plain(pm, px * s, (ty + th) * s, pw * s, s.max(1.0), 0.0, hair);
    // (as wide as in the open one's weight, so picking another moves none)
    let each: Vec<f32> = cat.tabs.iter().map(|t| p.width_k(t.1, 13.0 * s, 3) / s).collect();
    let open = cat.tabs.iter().position(|t| t.0 == st.tab).unwrap_or(0);
    let gap = 26.0;
    let more_w = p.width_k("More", 13.0 * s, 5) / s + 20.0;
    let l = fit(&each, open, pw - vw - gap, gap, more_w + gap);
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

    let mut over: Hits = Vec::new();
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
    // what the search found, under its box
    let find = st.searching && !st.query.trim().is_empty();
    let fo = st.motion.to(id("rlfo", 0), find as u8 as f32, 180.0, OUT_CUBIC);
    if fo > 0.01 {
        let n = st.results.len();
        let full = if n == 0 { 52.0 } else { n as f32 * 48.0 + 10.0 };
        let lh = full.min(FOUND_H).min(hl - fy - fh - 24.0);
        let (lx, ly) = (px + pw - FOUND_W, fy + fh + 6.0);
        st.max_res = (full - lh).max(0.0);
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
    // a part's name beside its button
    let at = if let Some(Hit::Cat(k)) = st.hover { Some(k) } else { None };
    let nk = st.motion.to(id("rlnk", 0), at.is_some() as u8 as f32, 120.0, OUT_CUBIC);
    if at.is_some() { st.rail_name = at; }
    if let (true, Some(k)) = (nk > 0.02, st.rail_name.filter(|k| *k < cats.len())) {
        let gaps: Vec<bool> = cats.iter().map(|c| c.gap).collect();
        let y = rail.0 - st.side_glide.now() + seats(&gaps).0[k] + BTN.1 / 2.0;
        let w = p.width_k(cats[k].title, 12.0 * s, 0) / s + 20.0;
        let x = X + W / 2.0 + BTN.0 / 2.0 + 10.0;
        let fill = { let mut f = highest; f.set_alpha(1.0); f };
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to((x - 5.0) * s, y * s); pb.line_to((x + 1.0) * s, (y - 5.0) * s); pb.line_to((x + 1.0) * s, (y + 5.0) * s); pb.close();
        if let Some(path) = pb.finish() { crate::faces::fill(pm, &path, alpha(fill, nk)); }
        crate::draw::exact(|| Painter::pill_plain(pm, x * s, (y - 14.0) * s, w * s, 28.0 * s, if crate::draw::look().square { 0.0 } else { 8.0 * s }, alpha(fill, nk)));
        p.text_k(pm, cats[k].title, (x + 10.0) * s, y * s, 12.0 * s, alpha(text, nk), 0);
    }
    over.extend(hits);
    over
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
    fn the_column_is_in_the_middle_and_inside() {
        let (x, w) = column(1160.0);
        assert_eq!(w, 900.0);
        assert!(x >= EDGE + 24.0 && x + w <= 1132.0);
        assert!(((x - (EDGE + 24.0)) - (1132.0 - x - w)).abs() < 0.01);
        let (x, w) = column(700.0);
        assert!(x == EDGE + 24.0 && x + w == 672.0);
    }

    #[test]
    fn all_parts_fit_the_rail_of_a_whole_window() {
        let gaps: Vec<bool> = crate::prefs_data::CATS.iter().map(|c| c.gap).collect();
        let (seat, tall) = seats(&gaps);
        assert_eq!(seat.len(), gaps.len());
        let (a, b) = span(crate::prefs::H as f32, 10.0);
        assert!(tall <= b - a, "{tall} in {}", b - a);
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
